# Research: Help Overlay

**Feature**: `017-help-overlay` (breakdown `004-personalization/004-help-overlay.md`, id 004) |
**Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

The Technical Context of the plan had no open unknown left after reading the code: the
stack, crates, test harness, and budgets are the ones 014 to 016 already use. This file records
what already holds in the code, then one decision per open design point (HO-01 … HO-14), each as
Decision / Rationale / Alternatives considered.

## What already holds today

Read from the code on branch `feature/017-help-overlay` (commit `54dce2f`):

- **Help is a bindable action with no effect.** `Action::Help` (default `?`) is in
  `Action::ALL`, `is_main_list()` is true, and `App::handle_key`'s `Mode::Browse` arm falls
  through `_ => {}` for it (`src/ui/mod.rs` `handle_key`). The 016 contract
  `main-screen-keys.md` §1 lists `Help → nothing` and §3 says "Help is never in a summary".
- **Key presses only.** `App::handle_event` passes only `KeyEventKind::Press` to `handle_key`;
  `Release` and `Repeat` are dropped before any mode sees them.
- **`Ctrl+C` first.** `handle_key` checks `is_force_quit` before any mode; every mode other than
  `Mode::Settings` quits.
- **Notice rule.** Every key press other than Quit and `Ctrl+C` calls `dismiss_notices()` before
  it acts (the Browse arm does it before the action match).
- **Mouse is inert outside Browse.** `App::handle_mouse` returns at once when
  `self.mode != Mode::Browse` (and ends a pending double-click). `wants_mouse()` turns reports off
  only for `Mode::Settings` and `Mode::FinalOutput`; overlays drawn over the list keep them
  (research MS-02 of 015).
- **The list state lives on `App`, not in the mode.** `selected`, each project's `folded`, and
  `offset` (list scroll) are `App` fields. A mode change touches none of them.
- **Only the list draw moves `offset`.** `render::render` calls `scroll_to_selection` only on
  the branch that draws the list; Settings and the final output skip it.
- **Ticks run in every mode.** `run_with_screen` calls `tick` and `check_projects` after every
  event or wake; observation, status, the bell, and selection repair do not look at the mode.
- **Background code does not replace a non-Browse mode.** The two places that open a question
  from background work (`finish_delete` re-asking on a changed or missing workspace) are guarded
  by `if self.mode == Mode::Browse`; with any other mode open the question is not raised and the
  user asks again with Delete ("A form or input the user has open is not replaced").
- **Layout slots.** `render` splits the frame into `list`, `notices`, `input`, and `summary`
  (`Constraint::Min(0)`, notice height, input height, 1). Settings and the final output draw into
  `list`, so they already shrink by the notice rows.
- **Paint roles.** `PaintPlan { selected_row, notice_rows, summary_row }` and four palette roles
  (`base`, `selected`, `summary`, `notice`), painted per row (`theme::paint`).
- **Wrapping.** `render::wrap(text, width)` is a greedy word wrap that splits a word wider than
  the width and never drops text.
- **Key texts.** `Keys::describe()` writes one key or two joined by `" / "`
  (`Up / k`, `Down / j`); `Key::describe()` follows the 016 naming rules with no platform branch.
- **Reserved keys.** `KeyBindings::validate` refuses `Esc` and `Ctrl+C` on every action, so the
  Help key can never be `Esc`. Help may hold `Up`, `Down`, `PageUp`, `PageDown`, `Home`, or `End`
  once Move up/Move down no longer hold them (016 FR-003).
- **Bindings cannot change while the list is shown.** Bindings change only in the Settings key
  section, which the overlay cannot reach.

## Decisions

### HO-01 — The overlay is a new `Mode::Help(HelpView)` variant

- **Decision**: add `Mode::Help(HelpView)`. The Browse arm of `handle_key` maps
  `Some(Action::Help)` to `self.mode = Mode::Help(HelpView::new())`; a new `Mode::Help` arm
  routes every other press to the view; closing sets `Mode::Browse`.
- **Rationale**: every "not Browse" rule already in the code then holds by construction:
  mouse inert (`handle_mouse`), background questions not raised (`finish_delete` guards), no
  action dispatch, Ctrl+C quits, ticks continue. The list state lives on `App`, so it survives the
  round trip with no copy (FR-006, SC-003). The compiler lists every exhaustive `match` on `Mode`
  that must gain the arm (render's `input_lines`, `input_height`, the input-area draw, and
  `summary_state`).
- **Alternatives considered**:
  - A `help: Option<HelpView>` flag on `App` beside `Mode::Browse`: every Browse-only check
    (`handle_mouse`, the `finish_delete` guards, the action dispatch) would need a second
    condition, and a missed one lets a key or a question through the overlay (US4).
  - A sub-view of Settings (as 016's key section): the overlay is opened from the list, not from
    Settings, and must keep `Ctrl+C` quitting; Settings deliberately swallows it.

### HO-02 — Pure logic in a new `src/ui/help_screen.rs`

- **Decision**: a new module beside `settings_screen.rs` and `bindings_screen.rs` holds the
  group table, the descriptions, the macOS note, the content builder `help_lines`, `HelpView`,
  and the key outcome `HelpKey`. `render.rs` only draws (border, title, the visible slice).
  `render::wrap` becomes `pub(super)` so `help_lines` reuses it.
- **Rationale**: the 014/016 precedent (pure, table-testable view logic in `*_screen.rs`, drawing
  in `render.rs`). `src/ui/mod.rs` (23 600 lines) and `render.rs` (6 500 lines) do not grow by
  logic that can be tested without a frame. Reusing `wrap` keeps one wrapping rule on screen.
- **Alternatives considered**: everything in `render.rs` (no unit seam for the key and scroll
  tables); a second wrap function in `help_screen.rs` (two wrapping rules that can drift).

### HO-03 — Group table and descriptions are fixed data keyed by `Action`

- **Decision**: `HELP_GROUPS: [(&str, &[Action]); 4]` in the FR-002 order, and
  `description(action) -> &'static str` with the fifteen texts of the Clarifications. Names come
  from `Action::row_name()`; keys come from `bindings.keys_of(action).describe()` at draw time.
- **Rationale**: names stay identical to the key-bindings section (FR-003) with no second copy.
  Keys are read from the binding set in force on every draw, so a remap shows at once (FR-004,
  SC-002) and no key text is stored in the view. A unit test asserts that the table holds each of
  `Action::ALL` exactly once (FR-002).
- **Alternatives considered**: storing descriptions on `Action` in `keys.rs` (that module is the
  binding model; help text is presentation); caching the rendered lines in `HelpView` (stale
  after a resize; no gain at ~30 lines).

### HO-04 — Content layout: three aligned columns, wrapping to the description column

- **Decision**: content width `W` = overlay inner width (area width − 2). `K` = widest key text
  shown, `N` = widest action name (20, "Jump to next Waiting"), description column `D = K + 2 +
  N + 2`. Each entry's first line is `key` padded to `K`, two spaces, `name` padded to `N`, two
  spaces, then the first wrapped piece of the description at width `W − D`; continuation pieces
  start at column `D`. Groups: heading line, entries, one empty line between groups; then one
  empty line and the note wrapped at `W`. With defaults at 80×24: `K` = 8 (`Down / j`), `D` = 32,
  30 content lines, 21 visible rows, largest scroll position 9 (see
  [contracts/help-overlay.md](./contracts/help-overlay.md) §3 for the exact lines).
- **Rationale**: this is the Clarifications layout; `wrap` already guarantees no text is lost.
- **Alternatives considered**: a two-line entry (key + name, then description) at every width
  (needs ~45 lines at 80×24, three pages instead of two); clipping long descriptions (forbidden by
  FR-003).

### HO-05 — Narrow fallback layout when the description column has no room

- **Decision**: when `W − D < 20` (the inner width is under 52 at defaults), each entry is
  drawn stacked: `key  name` wrapped at `W`, then the description wrapped at `W − 2` with a
  two-space indent (no indent when `W ≤ 2`). Headings and the note are unchanged. At `W = 0` the
  content is empty.
- **Rationale**: FR-003 says an entry is never cut off; FR-008 requires the overlay to draw,
  scroll, and close below 80×24 without panic. With the three-column layout a 40-column terminal
  leaves the description 6 columns, and a custom long key (two keys such as `Ctrl+PageDown /
  Alt+F12`) can push `D` past `W`, which would make `wrap` width zero and drop the text. 20 is the
  smallest width where the longest description word still fits with room for a second word.
- **Alternatives considered**: shrinking `N` (names would be cut); clipping at narrow widths
  (contradicts FR-003, and the no-loss property test would fail).

### HO-06 — Scroll geometry is recorded by the draw, keys use it

- **Decision**: `HelpView { top, page, last }`. `top` is the index of the content line on the
  first visible row; `page` is the number of visible content rows; `last` is the largest scroll
  position (`lines − page`, saturating). Every draw calls `view.fit(page, lines)`, which stores
  both and clamps `top` to `last`. Keys use the stored values: `Up`/`Down` ±1, `PageUp`/
  `PageDown` ±`page`, `Home` → 0, `End` → `last`, all clamped to `0..=last`. A fresh view has
  `top = page = last = 0`.
- **Rationale**: the key handler has no frame; the run loop always draws before reading the next
  event, so the geometry is the one the user sees. This is the `app.drawn` precedent (015: the
  draw records what the mouse hits). Scrolling past an end is a no-op, never an error (FR-008).
- **Alternatives considered**: recomputing the content in the key handler from a stored terminal
  size (two places compute the layout); scrolling unbounded and clamping only at draw (End would
  need a sentinel, and PageUp after an overshoot would appear to do nothing).

### HO-07 — Resize keeps the line index, clamped

- **Decision**: on resize nothing happens in `handle_event` (as today); the next draw calls
  `fit` with the new page and line count, which keeps `top` when it is still valid and clamps it
  to the new `last` otherwise (FR-010, US3 scenario 3).
- **Rationale**: the spec asks for "the same content line at the top, clamped". The line index is
  the only position the view holds, so this is exact when the width is unchanged (height-only
  resize) and "as near as the new size allows" when wrapping changes the line count.
- **Alternatives considered**: anchoring to an entry and its wrapped piece (more state and a
  mapping step for a case the spec allows to be approximate).

### HO-08 — Close and scroll key precedence

- **Decision**: in `HelpView::key`, a press is matched in this order: (1) any key of the Help
  action (`bindings.keys_of(Help).contains(Key::from_event(press))`) → `Close`; (2) plain `Esc`
  → `Close`; (3) plain `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End` → scroll; (4)
  everything else → `Nothing`. The scroll keys match on `KeyCode` with no modifiers.
- **Rationale**: FR-006/FR-007 and the "Help key wins" clarification: a Help key that is also a
  scroll key closes and does not scroll. `Key::from_event` is the 016 normalization used by every
  other match, so a remapped Help key closes in every encoding that opens it. Help may hold two
  keys only through a hand-edited file; either closes, and the key summary names the first
  (as every `pair` does).
- **Alternatives considered**: matching Help through `action_for` (it returns the first holder,
  which is the same here because main-list keys are unique, but `keys_of(Help)` states the intent
  and needs no scan); letting modified arrows scroll (not in the fixed set of the spec).

### HO-09 — Hint lines: Help pair first in the five browse summaries and BrowseEmpty

- **Decision**: in `KeyBindings::summary_for`, every browse state (`BrowseEmpty`, `Browse`,
  `BrowseRunning`, `BrowseExited`, `BrowseUnassigned`, `BrowseUnassignedExited`) is prefixed with
  `P(Help)` + two spaces, before the Waiting jump pair. New `SummaryState::Help` returns
  `↑↓ Scroll  <first Help key>/Esc Close`. `summary_state` maps `Mode::Help(_)` to it.
- **Rationale**: FR-009, FR-012, SC-008. Help first is the only place visible at 80 columns in
  every browse state (spec A-6, measured: project header 103 cells, running 100, Waiting 119).
  `Action::label(Help)` is already `"Help"`.
- **Changed checks**: every exact-equality assertion of a browse summary or of a screen that
  holds one. Found with `grep` on the summary texts: `src/ui/keys.rs` (20 lines), `src/ui/render.rs`
  (26), `src/ui/mod.rs` (1), `src/launch.rs` (1), `tests/projects.rs` (`SUMMARY_BROWSE`,
  `SUMMARY_EMPTY`), `tests/tui_e2e.rs` (5), and `tests/common/mod.rs` (`SCREEN_40X7`,
  `SCREEN_50X7`; at 40 columns the empty-list line `? Help  a Add project  s Settings  q Quit` is
  41 cells and clips to `… q Qui`). Assertions written with `contains` on the old text stay
  green because the old line is a suffix of the new one.
- **Alternatives considered**: Help before Quit (as Settings in 014): off screen at 80 columns on
  three rows (spec A-6); a fixed `? Help` text (wrong after a remap, against 016 FR-010).

### HO-10 — Mouse reports stay on while the overlay is open

- **Decision**: `wants_mouse()` is unchanged, so with the setting on the terminal keeps sending
  mouse reports while the overlay is open; `handle_mouse` drops them because the mode is not
  Browse. `app.drawn` is reset by the draw (as every non-list draw does), so nothing can be hit.
- **Rationale**: the 015 rule is "Settings and the final output replace the list, so they ask
  for none; forms, inputs, and confirmations are drawn over the list and keep them". The overlay
  is drawn over the list. Keeping reports on also makes the wheel truly inert: with reports off,
  many terminals turn the wheel into `Up`/`Down` presses on the alternate screen, which would
  scroll the overlay against US4 scenario 3. Opening and closing send no terminal mode change.
- **Alternatives considered**: turning reports off like Settings (wheel becomes arrow keys in
  "alternate scroll" terminals; two extra mode switches per open).

### HO-11 — Paint: base role only, no selected row

- **Decision**: in `Mode::Help`, `render` returns `selected_row: None`; the box, title,
  headings, keys, and descriptions take the `base` role. Notice rows and the summary row keep
  their roles.
- **Rationale**: the spec allows only existing roles and no new color. Painting is per row, and
  the `selected` role on a heading would read as a selection the overlay does not have.
- **Alternatives considered**: `summary` role on headings (looks like a second key summary);
  a styled span per key column (a new style outside the theme's role model).

### HO-12 — Key repeat and legacy terminals

- **Decision**: no new code. `Repeat` and `Release` events never reach `handle_key` (already
  true); a unit test pins that a `Repeat` of the Help key while the overlay is open does not close
  it.
- **Rationale**: the edge case "only the first press counts". On terminals without the kitty
  keyboard protocol a held key arrives as repeated `Press` events, indistinguishable from real
  presses; the manager does not enable the protocol today, and enabling it is outside this
  slice. This is recorded as assumption A-HO4 in the plan.
- **Alternatives considered**: a time-based debounce (needs a timer read on every key and
  contradicts "every press of the Help key closes").

### HO-13 — Background work while the overlay is open

- **Decision**: no new code. Ticks, status, the bell, selection repair, and notices keep running
  (FR-011). The guarded re-ask in `finish_delete` treats the overlay like every other non-Browse
  mode: the overlay is not replaced by a question.
- **Rationale**: the overlay must stay open until the user closes it (US1, US4), and the existing
  rule already covers forms and inputs. The delete itself is not delayed by the overlay: the
  re-ask path is the one that already ends without deleting when a form is open.
- **Alternatives considered**: letting the question replace the overlay (closes the help under
  the user's eyes and makes the next key answer a question they did not see).

### HO-14 — Budgets and verification

- **Decision**: one new budget test, `tests/budgets.rs::help_keys_within_100_milliseconds_with_10_sessions`
  (open, PageDown, End, Home, close, each handled and drawn under 100 ms with ten sessions whose
  screens change), modelled on `settings_keys_within_100_milliseconds_with_10_sessions`. One new
  end-to-end scenario in `tests/tui_e2e.rs` against the real binary in a throwaway tmux pane.
- **Rationale**: SC-001 and SC-007 must have an automated check (constitution, Technology Stack).
  The content builder is ~30 short lines per draw; the cost is dominated by the existing draw.
- **Alternatives considered**: no budget test ("obviously fast"): the constitution requires a
  check for every budget measurable in the container.

## Operator notes (out of autonomous scope)

- Whether a physical macOS terminal (Terminal.app, iTerm2) delivers `?`, `Esc`, `PageUp`,
  `PageDown`, `Home`, and `End` to the manager unchanged, and whether "Option as Alt" must be set
  for the `Alt+x` keys the overlay names (spec A-9).
- Whether the overlay is pleasant to read (subjective UX).
