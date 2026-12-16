# Research: Adaptive Layout for Small Terminals

**Feature**: `specs/018-adaptive-layout` | **Date**: 2026-12-16 | **Plan**: [plan.md](./plan.md)

Phase 0 of the plan. It records what the code already does, the decisions taken (AL-01 … AL-16),
and the unknowns that were resolved. Every decision lists the rejected alternatives.

## 1. What already holds (read from the code)

| Rule | Where | State today |
|---|---|---|
| Column drop order: time, tool, location; then name cut | `src/ui/render.rs::session_line` | Built (005 FR-020). Variants are nested, so the drop order is monotone in the width. |
| `  stopping…` and the status flag stay when the name is cut | `session_line` | Built. No step after the name is cut to `…`: a row that still does not fit is clipped by the `Paragraph`. FR-004 adds two steps. |
| Unassigned row: time dropped, then name cut | `src/ui/render.rs::unassigned_line` | Built. Widest head + `…` + `  stopping…` is 29 columns, so it always fits at 30. |
| Project header: name cut first, tail clipped at the right edge | `src/ui/render.rs::header_line` | Built (005, 010). Unchanged by this slice (FR-005). |
| Unassigned header cut with `…` | `unassigned_header_line` | Built. |
| Cut on grapheme clusters, never split a wide character | `truncate_name` | Built, but measured with `Span::width` (see §3, U-2). |
| Preview lines indented 8, cut with `…`, at most the rows the list does not use | `preview_lines`, `render_rows` (`free`) | Built (005 FR-017). |
| Selected row kept on screen | `scroll_to_selection` | Built. Runs on every list draw, so a resize is covered. |
| Key summary never wraps | `render` (`Paragraph` without `Wrap`) | Built: clipped at the right edge. |
| Notices take the rows they need | `render` (`Constraint::Length(notice_height)` under `Constraint::Min(0)`) | Built, but notices can push the list to zero rows at small heights (FR-017 gap). |
| Word wrap of notices and dialogs | `wrap`, `split_at_width` | Built; `split_at_width` steps by `char`, not by grapheme cluster (U-3). |
| Resize forwarded to the attached agent | tmux client of `services.host.attach` | Built (003 FR-015). The manager draws nothing while attached (`perform` suspends the screen and waits for the client). Test: `tests/tui_e2e.rs::resize_while_attached_reaches_the_agent`. |
| Re-layout on detach | `perform`: `screen.resume()`, `terminal.clear()`, then the next `terminal.draw` autoresizes to the current size | Built. |
| Minimum-size message | — | **Missing** (005 deferred EC-2.5). |

## 2. Decisions

### AL-01 — One place for the minimum size

- **Decision**: `src/ui/render.rs` gains `pub(super) const MIN_WIDTH: u16 = 30;`,
  `pub(super) const MIN_HEIGHT: u16 = 6;` and `fn below_minimum(area: Rect) -> bool`
  (`area.width < MIN_WIDTH || area.height < MIN_HEIGHT`). The message text reads the same two
  constants, so the numbers in the text cannot drift from the check (FR-016).
- **Rationale**: the size rule is a drawing rule. `render.rs` already owns the other layout
  constants (`PANEL_LIST_ROWS`, `PREVIEW_INDENT`, `HINT`).
- **Alternatives rejected**: a field in `Settings` (the spec forbids a setting, FR-020); a new
  module for two constants and one predicate (more files for no gain).

### AL-02 — The message is decided in `render`, for `Mode::Browse` only

- **Decision**: at the top of `render`, before notices are wrapped, when `app.mode == Mode::Browse`
  and `below_minimum(frame.area())`, the frame shows only the enlarge message and `render`
  returns early. Every other mode takes the existing path unchanged (FR-015). The empty-state hint
  is part of the Browse path, so it is replaced too.
- **Rationale**: the decision needs only the frame size and the mode, both known in `render`, on
  every draw (FR-020: derived from the size on every draw, nothing kept).
- **Alternatives rejected**: a new `Mode::TooSmall` (render would have to change the mode on a
  resize, and every Browse-only path and background transition would have to know the new mode);
  deciding in the run loop (the in-memory tests call `render` directly, not the loop).

### AL-03 — Input gate: `App.too_small`, written by the draw

- **Decision**: new field `App.too_small: bool` (never saved), set by every `render` call: `true`
  when the enlarge message was drawn, else `false`. In `handle_key`, the Browse arm keeps the
  existing Quit check first, then returns at once when `too_small` is set, before
  `dismiss_notices` (FR-013: nothing changes, no notice). `handle_mouse` returns at once in Browse
  when `too_small` is set. `Ctrl+C` is handled before the mode match and is unchanged. Paste
  already does nothing in Browse.
- **Rationale**: this follows the existing pattern of `App.drawn`: the draw records what the user
  saw, and the next event is judged against it. The run loop always draws before it reads an
  event, so a key is judged against the screen the user saw.
- **Alternatives rejected**: storing the terminal size from `Event::Resize` (crossterm sends no
  resize event at start-up, so the first size would need an extra query; unit tests that never
  send a resize would need one); filtering in `handle_event` (would also block `Ctrl+C` handling
  order and paste rules that already work).

### AL-04 — Message text, wrap, placement, clipping

- **Decision**: `fn enlarge_message(width: u16, height: u16, quit: &str) -> String` returns
  `Window too small. Enlarge it to at least {MIN_WIDTH}×{MIN_HEIGHT} (now {width}×{height}). Press {quit} to quit.`
  `quit` is `bindings.key_for(Action::Quit).unwrap_or_default()` (the same idiom as the New session
  key in `header_line`; Quit always has a key, 016 FR-007). `fn render_enlarge(frame, area, text)`
  wraps with `wrap(text, width)`, places line `i` at column `(width - cells(line)) / 2` and row
  `top + i` with `top = (height - lines) / 2` when the lines fit, else `top = 0` and only the first
  `height` lines are drawn. Each line is a `Paragraph` in a one-row `Rect` intersected with the
  area, so nothing is drawn outside the window. Width or height 0: `wrap` returns no line or no
  row is free; nothing is drawn, nothing fails (FR-011). `×` is U+00D7, one column wide.
- **Rationale**: reuses the notice wrap (clarification "same rule as notices") and the clipping
  that every other line of the screen already uses.
- **Alternatives rejected**: a `Paragraph` with `Wrap` and `Alignment::Center` (ratatui's wrapper
  differs from `wrap` in how it splits long words, so the spec's exact formula would not hold).

### AL-05 — Painting the message: `PaintPlan.summary_row` becomes `Option<u16>`

- **Decision**: `PaintPlan.summary_row: Option<u16>`; `theme::paint` paints the summary role only
  when it is `Some`. The message draw returns `PaintPlan { selected_row: None, notice_rows: 0..0,
  summary_row: None }`, so every cell takes the `base` role ("plain text in the theme's normal text
  role"). All other draws return `Some(summary.y)`.
- **Rationale**: makes "no key summary on this screen" explicit in the type.
- **Alternatives rejected**: pointing `summary_row` at a row outside the area (works only because
  `row_of` intersects; an implicit rule a later change can break).

### AL-06 — One width measure that equals what the buffer draws

- **Decision**: `fn cells(text: &str) -> usize` in `render.rs`: the sum of
  `ratatui::buffer::CellWidth::cell_width` over `Span::raw(text).styled_graphemes(..)` (grapheme
  clusters, control characters skipped). `fits`, `truncate_name` (per-grapheme width and total),
  `header_line`, `wrap`, `split_at_width`, `render_hint`, and the message centering all use it.
  `split_at_width` steps over grapheme clusters instead of `char`s, still taking at least one
  cluster so the caller progresses.
- **Rationale**: `Buffer::set_stringn` (ratatui-core 0.1.2) draws each grapheme cluster with
  `CellWidth::cell_width` and skips zero-width clusters, while `Span::width` is
  `UnicodeWidthStr::width` of the whole string. The two differ: halfwidth sound marks U+FF9E and
  U+FF9F measure 0 with `Span::width` but take one cell in the buffer. A name such as `ｶﾞｲﾄﾞ`
  measures 3 and draws 5, so a row could exceed the area (FR-001, FR-008) and a cut could land on
  the wrong column (FR-007). One measure equal to the buffer's removes the gap for every script.
- **Alternatives rejected**: keep `Span::width` (fails FR-008 for halfwidth katakana); add
  `unicode-width` or `unicode-segmentation` as direct dependencies (both are already reachable
  through ratatui's public API; a new crate needs a justification it does not have, Constitution
  VI). `src/ui/input.rs` (the text editor) keeps its own measure: it is not a list row and is out
  of scope.

### AL-07 — FR-004: two more narrowing steps in `session_line`

- **Decision**: after the existing ladder (full, without time, without tool, without location,
  name cut), when the name cut to `…` still does not fit (`width < cells(head) + cells(stop) + 1`),
  drop `  stopping…` and cut the name again; when that still does not fit and the flag is
  ` reduced status`, drop the flag and cut the name again. ` ?` and ` slow start` are never
  dropped. The exact table is in [contracts/row-layout.md](./contracts/row-layout.md) §2.
- **Rationale**: the clarification's order. At 30 columns every session row then fits; the widest
  head kept (`Starting slow start`, 29 columns) plus `…` is exactly 30.
- **Alternatives rejected**: dropping the flag before `stopping…` (the clarification orders
  `stopping…` first); shortening `reduced status` to an abbreviation (changes row contents,
  FR-021).

### AL-08 — Project and Unassigned headers unchanged

- **Decision**: no change to `header_line` or `unassigned_header_line` except the width measure
  (AL-06). New tests pin FR-005: name cut down to `…` first, then the tail clipped at the right
  edge, never wrapped.
- **Alternatives rejected**: compacting the counts at narrow widths (spec A-9 leaves it to a later
  slice).

### AL-09 — Row budget in short windows (FR-017)

- **Decision**: in `Mode::Browse`, at or above the minimum, the notice lines are truncated to
  `area.height - 2` (one row for the list, one for the key summary) before the layout is built.
  The first lines in the existing kind order stay; the rest are not drawn until there is room.
  The notices themselves are not changed, so they show in full when the window grows. Other modes
  keep today's layout (FR-015).
- **Rationale**: today `Constraint::Min(0)` lets notices take the list's last row; at 6 rows with
  five notice lines the selected row disappears.
- **Alternatives rejected**: applying the cap to every mode (changes form and confirmation
  layouts, against FR-015); dropping whole notices instead of lines (the spec says first lines).

### AL-10 — Short-window scrolling and preview: contract tests only

- **Decision**: `scroll_to_selection` and the `free` rule of `preview_lines` already meet FR-017
  (selected row on screen after every selection change and resize; preview cut from the bottom,
  never a row). With AL-09 the list keeps at least one row, so the selected row is on screen at 6
  rows. Only tests are added (US3).

### AL-11 — Resize while attached: no new mechanism

- **Decision**: the tmux client resizes the pane and the agent gets `SIGWINCH`; the manager is
  suspended and draws nothing, so the enlarge message cannot appear while attached (FR-018). On
  detach `perform` clears the terminal and the next draw autoresizes to the current size, so the
  list or the message follows the size at that moment (FR-019). Tests are extended in
  `tests/tui_e2e.rs` (attach at 80×24, resize to 100×30 then 50×20, detach; and a detach below the
  minimum, then a widening).
- **SC-005 timing**: the test takes `Instant::now()` before `resize-window`, waits with the
  existing bounded helper `wait_until` (20 ms polls, 10 s liveness deadline, no fixed sleep), then
  asserts the elapsed time is at most the existing `ATTACH_BUDGET` (500 ms).
- **Alternatives rejected**: sending the size from the manager (tmux already does it; a second path
  could disagree).

### AL-12 — Existing tests that draw Browse below 30×6

- **Decision**: per spec A-2, tests that draw the main list in Browse below 30 columns or 6 rows
  and assert list, notice, or summary content are moved to the smallest size that keeps their
  intent at or above 30×6 (for example 110×4 → 110×6 with the same rows checked), or, when the
  test is about a too-small window, changed to expect the enlarge message. Tests of other modes at
  small sizes stay as they are (FR-015 keeps those layouts). The list is in the plan, Testing.

### AL-13 — Background mode changes are unchanged

- **Decision**: a mode change not caused by a key (for example a background question that opens
  from Browse) happens as today. Once the mode is not Browse, that screen's own layout applies
  (FR-015), also below the minimum. The gate of AL-03 only applies in Browse.
- **Rationale**: changing when background questions open is not in this slice; the question text
  names its target, so no action is taken on a row the user cannot see.

### AL-14 — Branches in session rows are dropped, never cut

- **Decision**: interpretation of FR-006 for branches: in a session row the location column
  (branch, `project dir`, `workspace removed`) drops whole before the name is cut (FR-002), so a
  branch is never shown partly and needs no `…`. This is the shipped rule (FR-021).
- **Alternatives rejected**: cutting the branch with `…` before dropping it (changes the shipped
  drop order and the row contents).

### AL-15 — Sizes down to 0×0

- **Decision**: `below_minimum` is true for every size under 30×6, including 0×0, 0×h, and w×0.
  `render_enlarge` uses saturating arithmetic and draws nothing when width or height is 0. When a
  size comes back, the next draw follows it (edge case "zero-width or zero-height window").

### AL-16 — No state, setting, log, or crate

- **Decision**: `App.too_small` is not saved; `state.json` keeps its format version; no setting,
  no log line, no new crate (FR-020; Constitution VI). `tests/architecture.rs` keeps the crate set
  fixed.

## 3. Unknowns resolved

| ID | Unknown | Resolution |
|---|---|---|
| U-1 | Where the window size is known when a key arrives | The draw records `App.too_small` (AL-03); no size is stored. |
| U-2 | Does `Span::width` equal the drawn width for every script? | No: halfwidth sound marks differ (ratatui-core `cell_width.rs`). One `cells` measure (AL-06). |
| U-3 | Can `wrap` split a cluster? | Yes, `split_at_width` steps by `char` and can split a combining sequence or a ZWJ emoji. It steps by cluster after AL-06. |
| U-4 | How the message avoids the key summary role | `PaintPlan.summary_row: Option<u16>` (AL-05). |
| U-5 | Is anything drawn while attached? | No: `perform` suspends the screen and blocks in `wait_for_client`; there is no draw to replace (AL-11). |
| U-6 | How to check the 500 ms budget without a sleep race | Elapsed time around the existing `wait_until` (AL-11). |
| U-7 | Which existing tests break | Tests that draw Browse below 30×6 (AL-12; list in plan.md). |

## 4. Operator notes (out of autonomous scope)

- On physical terminals (macOS Terminal.app and iTerm2, common Linux terminals), drag-resize the
  window across 30×6 and check the message and the list swap without flicker that hides text.
- Whether the message reads well at 29×6 and at 10×2 (subjective review).
- The macOS CI job runs the whole suite, including the new e2e tests.
