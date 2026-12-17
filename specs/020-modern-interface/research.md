# Research: Modern, Colorful Interface

**Feature**: `020-modern-interface` | **Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Decisions are numbered MI-xx. Each gives the decision, why, and the alternatives rejected. The
spec's Clarifications settled every product question; this file settles the technical ones. No
item is left as NEEDS CLARIFICATION.

## MI-01 Styles are a plan of spans, applied after the text is drawn

**Decision**: `render` keeps drawing plain text with the default style. It also records, in the
returned `PaintPlan`, a list of `StyledSpan { row, cols, role, attrs }` (data-model.md §4).
`theme::paint` fills the area with the base pair of the draw, then applies each span in order, last
one wins. Color depth is applied only inside `paint`, through `ResolvedPalette::color(role)`.

**Rationale**: Contract 014 P2 keeps holding: `render` alone produces default-styled cells, so the
text-snapshot tests stay valid as the proof of SC-002 (0 changed characters in Story 1). Depth and
monochrome logic live in one function instead of in every line builder. A span list is cheap
(fewer than 300 spans at 120×30) and is rebuilt every draw, like the rest of `PaintPlan`.

**Alternatives rejected**:
- Styled `ratatui::text::Span`s inside `render`: every line builder would need the palette and the
  depth, and P2 would break for every screen at once.
- A second pass that re-parses the drawn text to find statuses and keys: fragile (names may hold
  `Working`), and it guesses what `render` already knows.

## MI-02 Color depth is read once at launch from `LaunchEnv`

**Decision**: `ColorDepth::detect(env: &[(OsString, OsString)]) -> ColorDepth` reads `NO_COLOR` and
`COLORTERM` from `LaunchEnv.agent_env`, the snapshot launch already takes (as `COLORFGBG` is in
contract 014 §3). Rule (spec Clarifications): `NO_COLOR` present and non-empty → `Mono`; else
`COLORTERM` equal to `truecolor` or `24bit`, ASCII case ignored → `Rgb`; else `Indexed256`. A
non-UTF-8 value of `NO_COLOR` counts as non-empty; a non-UTF-8 `COLORTERM` counts as absent. The
value is stored in `App.depth` and never recomputed.

**Rationale**: no new `std::env` read (014 ST-03 pattern); one launch-time read meets FR-002; the
table is unit-testable with injected pairs.

**Alternatives rejected**: terminfo `colors` / `RGB` capability (needs a new crate or a `tput`
process, and is often wrong under tmux); reading at every draw (violates FR-002).

## MI-03 Thirteen roles, RGB per theme, nearest 256 index computed at resolve time

**Decision**: `Role` is a 13-variant enum (FR-001). `RolePalette` holds one `[u8; 3]` per role per
theme as constants (contracts/theme-roles.md §1). `ResolvedPalette::new(theme, depth)` builds a
`[Color; 13]` once: `Color::Rgb` at `Rgb`, `Color::Indexed(nearest(rgb))` at `Indexed256`, and, at
`Mono`, the gray-pair mapping of MI-06. It is rebuilt only when the theme or depth changes (launch,
committed theme change). `nearest` scans 16..=255 with squared RGB distance; ties take the lower
index (spec Clarifications), using the existing `theme::rgb` cube/gray formula.

The values were checked during planning with the WCAG formula of contract 014 §1 at both depths:
every text role on background, surface and alternate surface is at least 4.5:1, and border,
focused border and danger on the same three backgrounds are at least 3:1. The unit test recomputes
this from the constants (FR-005, edge case "nearest 256 index fails": the build fails).

**Rationale**: fixed constants keep the build deterministic; computing the index from RGB (not a
second hand-written table) makes FR-004 true by construction.

**Alternatives rejected**: a hand-written 256 table (can drift from the RGB table); runtime contrast
adjustment (the spec forbids it).

## MI-04 Keycap and mode-pill ink is the background role, not the text role

**Decision**: a keycap (FR-008) and the mode pill (FR-013) draw their text in the **background**
role on the accent background. Every other "text on accent" in the spec reads the same way.

**Rationale**: FR-005 (4.5:1 for every text on every background it is drawn on) and FR-007 (project
names in accent on background) cannot both hold with the text role as keycap ink. With WCAG
luminance `L`, accent on a dark background needs `L(accent) ≥ 0.21`, while light text on accent
needs `L(accent) ≤ 0.14`; the light theme gives `≥ 0.27` and `≤ 0.16`. No accent color meets both.
Measured with the planned palette: text on accent is 1.85:1 (Dark) and 1.52:1 (Light, 256), while
background on accent is 7.9:1 and 10.0:1. The spec's goal (a readable, colored keycap) is kept;
only the ink role changes. Recorded as assumption A-MI1 in plan.md; the spec was amended after
`/speckit-analyze` to say "background role" (FR-008, FR-013).

**Alternatives rejected**: a dark accent (then FR-007 names fail on the dark background); a
separate "on-accent" 14th role (FR-001 fixes the count at 13; the background role already is that
color).

## MI-05 Contrast is checked per drawn cell in tests

**Decision**: a test helper `assert_contrast(buffer: &Buffer)` in `src/ui/testing.rs` walks every
cell of a painted buffer. Cells whose symbol is a space are skipped (no text). Cells whose symbol is
a box-drawing character (`╭╮╰╯─│▌`) need 3:1 between `fg` and `bg`; every other cell needs 4.5:1.
It reads `Color::Rgb` or `Color::Indexed` and computes the WCAG ratio with the same luminance
function as `theme.rs`. It runs over every screen kind × 2 themes × 3 depths (SC-001), and is also
a property test over random lists at 30–200 columns.

**Rationale**: SC-001 says "over every drawn cell"; a role-pair table alone could miss a span drawn
on an unexpected background (for example a status on the selection surface, or the wordmark
gradient).

## MI-06 Monochrome maps roles to today's four gray pairs

**Decision**: at `Mono`, `paint` ignores roles and attributes and uses the 014 four-pair plan:
`base` everywhere; `selected` on the selected row; `summary` on the footer row; `notice` on toast
rows. Spans are skipped except for the row kinds that select a pair. Borders, header and modal
frames are characters drawn in `base`. No `Modifier` is set (FR-003, SC-004). The spinner is off
(FR-025).

**Rationale**: FR-003 and SC-004 ask for exactly today's pairs; reusing `Theme::palette()` keeps
contract 014 §1 tables and their tests unchanged. Monochrome is also the depth tests use by
default (MI-15), so the existing 014 P1 tests stay valid as the monochrome proof.

## MI-07 Three screen tiers chosen from the size on every draw

**Decision**: `Tier::of(area)`: below 30×6 → `TooSmall` (the 018 enlarge message, unchanged);
below 60 columns or 12 rows → `Compact`; else `Framed`; and `Framed` with at least 100 columns
becomes `TwoPane` for the main list in Browse (FR-018, FR-020). Modal modes over a two-pane list
draw the two-pane list dimmed behind the modal.

`render` is split: `render_content(frame, rect, app, services, spans)` is today's layout (list,
notices, input rows, key summary) on any `Rect`; `render` picks the tier and wraps it with chrome.
`Compact` = `render_content` on the full area, with the mode pill prepended to the key-summary row.

**Rationale**: one decision point per draw (spec: "decided on every draw from the size alone");
`render_content` keeps today's text and lets the existing text-snapshot helpers keep testing it
(MI-15).

## MI-08 Framed layout geometry

**Decision** (contracts/chrome.md): row 0 header; last row footer; toast rows directly above the
footer; the rest is the body. In Browse the body holds the list pane: a rounded `Block` in the
border role, title ` Sessions ` (one pane) or ` Projects ` / ` Sessions ` (two pane), content
inside it. The selected row gets `▌` at column 0 of the pane content in place of `> `; the text
after it is unchanged (FR-016). The list content width is `pane width − 2`, so the 018 narrowing
steps run at that width.

**Rationale**: ratatui's `Block::bordered().border_type(BorderType::Rounded)` draws `╭╮╰╯─│`
without a new crate. Keeping 018's per-width steps and running them at the inner width avoids a
second narrowing rule.

## MI-09 Modals: today's content, re-wrapped, inside a centered rounded box

**Decision**: in `Framed`/`TwoPane`, every non-Browse mode first draws the Browse body (one or two
panes), records one span that sets the muted role on every body cell, then clears and draws the
modal box. Short modals (New session, text entry, confirmations, create failure, Quick prompt) are
`min(body width − 4, 72)` wide and `content rows + 2` high, centered; long modals (Help, Settings
with bindings, Diagnostics, final output) are the body minus 2 columns per side and 1 row top and
bottom (spec Clarifications). Content is produced by today's line builders at the modal's inner
width, so wrapping follows that width; the order of lines is today's. When content is taller than
the body, the box takes the whole body and content clips or scrolls by today's rules. The border
is `danger` for the five delete/stop confirmations (`ConfirmRemove`, `ConfirmStop`,
`ConfirmDelete`, `ConfirmStopUnassigned`, `ConfirmDeleteUnassigned`), `focused border` otherwise.
`DrawnList` is emptied while a modal is open, so no press can hit the dimmed list (FR-019).

**Rationale**: the existing line builders already take a width, so reuse is direct; the dimmed
list behind keeps context, as the spec asks.

**Alternatives rejected**: drawing modals over a blank body (spec says list stays visible, dimmed);
a modal at a fixed size at every window (breaks short windows).

## MI-10 Key summary as segments; footer = mode pill + keycaps

**Decision**: `KeyBindings::summary_segments(state, any_waiting) -> Vec<SummarySegment { key,
label }>` returns what `summary_for` joins today; `summary_for` becomes `join(segments)` so its
text is unchanged (Story 1 SC-002). `render` records, per segment, a keycap span over the key text
(`background` ink on `accent`) and a muted span over the label. In Story 2 the footer row starts
with the mode pill ` BROWSE ` and one space, then the same segments; text past the width is cut as
today. `ModeLabel::of(&Mode)` gives the pill text (data-model.md §6).

**Rationale**: span columns come from the same segments that build the text, so keycaps can never
drift from the drawn keys.

## MI-11 Header bar

**Decision**: row 0 (Framed only): ` oxherd ` wordmark from column 1; at `Rgb` each of the six
letters takes a linear interpolation from accent to alternate accent (`i / 5`), else accent; bold.
Then, two spaces apart, one chip per status with a count above zero in status order (Starting,
Working, Waiting, Idle, Exited): `<symbol> <count> <lowercase label>` in that status's role. The
version `v{CARGO_PKG_VERSION}` is right-aligned with one column of margin, muted. Chips that do not
fit before the version are dropped from the right; the wordmark and version always stay at ≥ 60
columns. The Starting chip symbol is the static `◌` (no spinner in the header). Header background:
surface.

**Rationale**: `env!("CARGO_PKG_VERSION")` is the build version (spec Assumptions) with no new
dependency. Interpolated colors are checked per cell by MI-05.

## MI-12 Toasts

**Decision**: `NoticeKind::level()` → `Error` (DamagedState, HostLost, StateWrite, HostQuery),
`Warning` (MissingTools), `Info` (Session, Project). Notice lines are produced in today's kind
order; the first line of each notice starts with `<icon> ` and is wrapped at `width − 2`; every
other line (wrapped or a following line of the same notice) starts with 2 spaces and is wrapped at
`width − 2`. The icon cell takes the level's role; the rest of the row is text on surface. The
018 Browse cap on notice rows (`height − 2`) becomes `body rows − 1` in Framed so the list keeps one
row. Add and clear rules are untouched (no timer).

**Rationale**: spec Clarifications fix level, icon, indent; the 2-column indent keeps wrapped text
aligned under the text after the icon.

## MI-13 Two-pane list

**Decision** (contracts/two-pane.md): the sidebar is `clamp(width × 30 / 100, 24, 40)` columns,
the Sessions pane the rest. The selection model is unchanged: `App.selected` and today's tree
order (`display_rows`) drive movement (FR-024). The sidebar lists project rows and the Unassigned
entry in tree order; it marks the project that holds the selection. The Sessions pane shows the
cards of that project (or Unassigned). Each pane has its own scroll offset (`App.sidebar_offset`,
`App.card_offset`, in rows), kept so the selected row is in view after every movement and after a
layout switch. `App.offset` (one-pane) is kept and re-derived from the selection when the layout
switches, so FR-024's "selected row stays on screen" holds both ways.

The preview box (FR-023) sits under the cards: `alt surface` background, rounded border, at most
today's preview lines, cut by today's `preview_lines` at the box's inner width. It is drawn only
when a session is selected and has preview lines, and only when the pane keeps at least one card
above it.

**Rationale**: no new key and no new selection state; the second layout is a different drawing of
the same tree.

## MI-14 Mouse hits by column and row

**Decision**: `MouseIntent::LeftPress { row }` and `Wheel { down }` gain `column` (and `row` for the
wheel). `DrawnList` stays for the one-pane list; it gains `left` and `width` so a press on a pane
border or outside the pane content hits nothing. Two-pane draws record `DrawnPanes { sidebar:
DrawnList, cards: DrawnCards }` where `DrawnCards` maps each drawn row to `(SessionId or
Unassigned handle)` so both card rows hit the card. A wheel notch is routed to the pane whose
content rect holds the pointer; elsewhere (header, preview box, footer, toasts) it does nothing.
`mouse::scroll` is reused per pane over that pane's rows (cards count 2 rows each); "visible"
means every row of the card is in the window. Double-click pairing is unchanged (it is by target
identity, contract 015).

**Rationale**: FR-019/FR-024a; reuses MS-08 logic per pane.

## MI-15 Tests: content snapshots keep their meaning; new tests cover chrome

**Decision**:
- Existing text-snapshot helpers in `render.rs` (`draw`, `draw_with`, `draw_text`, `screen_rows`)
  switch to `render_content` on the full area. Their expected text stays unchanged; this is the
  SC-002 proof and the guard that chrome did not alter content.
- `App` built for tests takes `ColorDepth::Mono` (production takes the detected depth), so every
  014 themed test (P1: four pairs only) keeps passing unchanged and doubles as the SC-004 proof.
- Tests that go through `run_with_screen` or the full `render` and assert rows or press rows
  (mouse tests in `mod.rs`, `tests/tui_e2e.rs`) are updated in Story 2 to the framed geometry, or
  sized below 60×12 where the test's intent is not about chrome. Each moved test keeps its
  assertion of what is selected or shown.
- New tests: a `mod roles` (Story 1), `mod chrome` (Story 2), `mod two_pane` (Story 3) in
  `render.rs`; depth table in `theme.rs`; v14 load/save in `store`; status-style per depth in
  `session_host/config.rs`; animation in Settings in `mod.rs`.

**Rationale**: Principle II; keeps the large existing suite meaningful while the screen gains a
frame.

## MI-16 Spinner from the injected monotonic timer

**Decision**: the frame is `SPINNER[(services.timer.now().as_millis() / 100) % 10]` with
`SPINNER = ['⠋','⠙','⠹','⠸','⠼','⠴','⠦','⠧','⠇','⠏']`, chosen in the session line builder when
status is Starting, `settings.animation` is on, and depth is not `Mono`; else `◌`. `next_wake` is
not changed, so no draw is added (SC-008). `PollTimer` is already injected (`FakeTimer` in tests),
so a test sets the time and checks the frame. A clock that goes back gives an earlier frame
(edge case).

**Rationale**: spec Clarifications; no new trait. The symbol keeps one column, so 018 head widths
are unchanged.

## MI-17 Animation setting and saved state v14

**Decision**: `Settings.animation: bool` (default `true`), `StoredSettings.animation:
Option<bool>` with `#[serde(default)]`, required in a version-14 file like the other settings fields; `CURRENT_VERSION = 14`. A file of version ≤ 13 loads with
`true`; it is not rewritten at load (existing rule). Settings gains `SettingsItem::Animation`,
placed after `Bell` and before `DefaultTool`, toggled like Mouse and Bell, shown `on`/`off`. A
committed change takes effect at the next draw (the run loop draws after each event, P4).

**Rationale**: follows the 014 → 016 precedent for new settings; toggles reuse the boolean item
code path.

## MI-18 tmux status line per depth

**Decision**: `status_style(theme, depth)`: `Mono` → today's value (`colour<summary.fg>,…`, H1
strings unchanged); `Indexed256` → `fg=colour<n(text)>,bg=colour<n(surface)>`; `Rgb` →
`fg=#RRGGBB,bg=#RRGGBB` of text on surface. The H2 push compares the resolved `(theme, depth)`
style string, so H3 ("no call when unchanged") holds; depth never changes during a run, so only
theme changes push.

**Rationale**: FR-011; tmux 3.x accepts `#RRGGBB` in styles. The footer row's own background is
`surface`, so the bar of an attached session matches it.

## MI-19 No new crate; widths

**Decision**: everything is built on ratatui 0.30 (`Block`, `BorderType::Rounded`, `Clear`,
`Color::Rgb`, `Modifier`). No dependency is added (Principle VI). The new glyphs (`╭╮╰╯─│▌✖⚠ℹ`
and the braille spinner) are measured with the existing `cells()` function; they are one column in
the buffer, as the spec assumes. `⚠` and `ℹ` are written without the emoji variation selector so
they stay one column.

## MI-20 Performance

**Decision**: the span list is a `Vec` reused per draw; palette resolution happens off the draw
path; the gradient is 6 interpolations. The existing budget tests in `tests/budgets.rs` (draw time
with 10 sessions, key feedback, attach) must keep passing unchanged (SC-008). One new budget case
draws the two-pane layout at 200×60 with 10 sessions and asserts the same draw budget.
