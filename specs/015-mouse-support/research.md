# Research: Mouse Support

**Feature**: `015-mouse-support` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

The Technical Context of [plan.md](./plan.md) leaves no unknown open. Each decision below settles
one design question the spec leaves to planning. Decisions have the form
Decision / Rationale / Alternatives considered. They are numbered MS-01 to MS-15.

## What already holds today

Read from the code on `feature/015-mouse-support` (base: 014 merged).

| Fact | Where | Consequence for this feature |
|---|---|---|
| `App::handle_event` ignores every `Event::Mouse` and `Event::FocusGained/Lost`; only key presses and pastes act. | `src/ui/mod.rs` `handle_event` | A new `Event::Mouse` arm is the only entry point. Existing tests `mouse_focus_and_paste_are_ignored`, `release_repeat_resize_mouse_focus_and_paste_do_not_dismiss`, and the confirmation tests send `MouseEventKind::Moved`, which stays inert (FR-005). |
| The terminal guard opens raw mode, the alternate screen, a hidden cursor, and bracketed paste. It never asks for mouse reports. | `src/ui/terminal.rs` `TerminalSession`, `TerminalControl` | No mouse report reaches the manager today. Mouse reporting is a new pair of `TerminalControl` steps. |
| `Screen::suspend` runs before every attach and `Screen::resume` after it. No event is read while attached. | `src/ui/mod.rs` `perform`, `perform_unassigned`, `wait_for_client` | The manager already consumes no input while attached (FR-010). Releasing mouse reporting goes into `suspend`. |
| The private tmux server is configured with `set-option -g mouse off`, and a unit test asserts it. | `src/session_host/config.rs:33`, `:139` | No session-host change. With `mouse off`, tmux mirrors the active pane's own mouse modes to the outer terminal, so an agent that asks for mouse reports gets them (spec A-4). |
| The run loop draws, waits for one event, handles it, ticks, and performs the effect. It draws after every event. | `src/ui/mod.rs` `run_with_screen` | The mouse request can be set right before each draw (FR-011), and hit geometry recorded by the draw is current for the next event. |
| `render` already mutates `App` (`scroll_to_selection` sets `app.offset`). The list area is the top `Min(0)` rectangle; notices, input, and the key summary follow below it. The selected session's preview lines are drawn under its row only when the rows leave free space. | `src/ui/render.rs` `render`, `scroll_to_selection`, `render_rows` | Screen positions depend on notice wrapping, the input panel, and preview lines. Recording the drawn rows is safer than recomputing them (MS-05). Preview lines exist only when the list fits, so they never interact with scrolling (MS-08). |
| `ListRow::UnassignedHeader` is drawn but never selectable (`selection()` returns `None`). | `src/ui/mod.rs` `ListRow` | A press on it cannot select it (MS-07). |
| `toggle_fold` acts on the selected row's project: a header folds or unfolds; a session row folds its project and selects the header; an Unassigned row does nothing. A failed save keeps the list and raises `save_failed`. | `src/ui/mod.rs` `toggle_fold` | A header click calls the same function after selecting the header (FR-002). |
| `request_attach` acts on the selection: records, Unassigned rows, ended sessions (read-only last output), and stopping sessions each have their refusal or path. | `src/ui/mod.rs` `request_attach` | A double-click calls the same function after selecting the row (FR-003). |
| `PollTimer::now()` is the injected monotonic clock; tests drive it with `FakeTimer`. | `src/process.rs` `PollTimer` | The double-click window reads `services.timer.now()` (FR-013). |
| Saved state is format 9. Its `settings` record has five required fields. Older files get missing settings from `insert_new_setting_defaults`. | `src/store/mod.rs` | Format 10 adds `mouse_enabled`; the same insertion fills it for versions 1 to 9 (MS-12). |
| `SettingsItem::ALL` has five items. Bell toggles with Enter or Space through `App::commit_settings`. | `src/ui/settings_screen.rs`, `src/ui/mod.rs` | Mouse is a sixth item that copies the bell's toggle and commit path (MS-13). |
| No dedicated "terminal too small" message exists. A small window gives the list area zero or few rows. | `src/ui/render.rs` | The spec's "too-small-terminal message" state is covered by the hit-test rule: a list with no drawn rows has nothing to hit (MS-05). |
| `RecordingScreen` (test double for `Screen`) and `RecordingBell` exist. `tests/architecture.rs` has `bell_byte_written_only_in_ui_terminal`. | `src/ui/testing.rs`, `tests/architecture.rs` | Mouse requests are recorded the same way; an analogous architecture rule fences the escape sequences to `src/ui/terminal.rs` (MS-03). |
| crossterm 0.29 (through `ratatui 0.30`'s `crossterm` feature) parses SGR (`CSI < … M/m`) and normal (`CSI M …`) mouse reports into `Event::Mouse` with `MouseEventKind::{Down, Up, Drag, Moved, ScrollUp, ScrollDown, ScrollLeft, ScrollRight}` and `MouseButton::{Left, Right, Middle}`. | `Cargo.lock` (`crossterm 0.29.0`) | No new crate. Events arrive through the existing `CrosstermEvents`. |

## MS-01 Which terminal modes to request

- **Decision**: Ask for exactly two DEC private modes: `?1000` (normal tracking: button press and
  release, wheel as buttons 4 to 7) and `?1006` (SGR extended coordinates). On: write
  `ESC [ ? 1000 h ESC [ ? 1006 h`. Off: write `ESC [ ? 1006 l ESC [ ? 1000 l`. Flush after each.
- **Rationale**: The feature needs only left presses and wheel notches. `?1000` reports both and
  no pointer motion, so moving the pointer causes no event and no redraw (idle CPU budget, SC-008).
  `?1006` makes columns and rows above 223 work and is what crossterm parses best.
- **Alternatives considered**:
  - crossterm `EnableMouseCapture`: it also sets `?1002` (drag), `?1003` (any motion), and
    `?1015` (urxvt). `?1003` sends an event for every pointer move, and the run loop redraws after
    every event. That is wasted work for events FR-005 ignores. Rejected.
  - `?1002` (button-event tracking): adds drag reports that FR-005 ignores. Rejected.

## MS-02 When the manager asks for mouse reports

- **Decision**: Before every draw, the run loop computes `App::wants_mouse()` and passes it to
  `Screen::set_mouse_reports(on)`. `wants_mouse()` is true only when `settings.mouse_enabled` is on
  and the mode shows the list: `Browse` and the overlay modes drawn over the list (inputs, the
  form, Quick prompt, confirmations, workspace-creation-failed). It is false in `Settings` and
  `FinalOutput`, which replace the list. `TerminalSession` writes a sequence only when the wanted
  state differs from its current state.
- **Rationale**: FR-010 says "while it shows the list". FR-011 says the setting is read at each
  draw. Writing only on change keeps output quiet. Releasing reports in `FinalOutput` lets the
  terminal's text selection copy the ended session's last output. Releasing them in `Settings`
  makes turning the setting off visible at once. Overlays keep reports on so the mode switch does
  not toggle the terminal on every key; FR-006 already makes mouse input inert there.
- **Alternatives considered**:
  - Request whenever the setting is on, whatever the mode: blocks text selection in
    `FinalOutput`, and the spec ties the request to the list. Rejected.
  - Request only in `Browse`: toggles the terminal mode on every confirmation and form, for no
    user benefit. Rejected.
  - Enable at `TerminalSession::open`: the setting is not known to the guard, and a request
    before the first draw serves nothing. Rejected.

## MS-03 Where the escape sequences live

- **Decision**: `TerminalControl` gains `enable_mouse_reports` and `disable_mouse_reports`.
  `CrosstermControl` writes the MS-01 bytes to standard output and flushes. `TerminalSession`
  keeps a `mouse: AtomicBool` and gains `set_mouse_reports(on)`. The `Screen` trait gains
  `set_mouse_reports(&self, on: bool)`: `NoScreen` does nothing, `RecordingScreen` records
  `"mouse on"` and `"mouse off"`. A new rule in `tests/architecture.rs`,
  `mouse_sequences_written_only_in_ui_terminal`, fences the `?1000` and `?1006` sequences to
  `src/ui/terminal.rs`.
- **Rationale**: It follows the bracketed-paste steps and the bell's single-module rule. The
  recorder tests in `terminal.rs` can assert order without a terminal (constitution II).
- **Alternatives considered**: a crossterm `Command` type for the two modes. It is more code for
  the same bytes, and crossterm's `Command` adds a Windows-only method this project never builds.
  Rejected.

## MS-04 Release before attach, re-request after, release on exit

- **Decision**:
  - `TerminalSession::suspend` first releases mouse reports when they are on, then runs its
    existing steps.
  - `resume` does not ask for them again. The next draw of the run loop asks only if
    `wants_mouse()` is true (FR-011).
  - `restore` (drop, panic hook, normal exit) releases them first when they are on.
  - `set_mouse_reports` while suspended or restored does nothing.
  - A failed write is ignored and the flag still takes the new value; no notice, no error (FR-012,
    A-7).
- **Rationale**: FR-011 requires release before the handover "in either state" and on every
  normal exit. Putting it in `suspend` and `restore` covers both attach paths (`perform`,
  `perform_unassigned`), quit, and panic in one place.
- **Alternatives considered**: release in `perform` before `screen.suspend()`. That duplicates the
  step in two attach paths and misses panic and exit. Rejected.

## MS-05 How a screen position maps to a row

- **Decision**: `render` records what it drew in `App.drawn: DrawnList`. `DrawnList` holds the top
  row of the list area, its height, and one `DrawnLine` per drawn line (`Row(ListRow)` or
  `Preview`). It is empty when the list is not drawn (Settings, final output, the "Add a project"
  hint) or the list area has no rows. A press maps to a line by `row - top`, and only when
  `top <= row < top + lines.len()`. Every column of a drawn line hits it, so a click after a short
  name still selects the row.
- **Rationale**: Positions depend on wrapped notices, the input panel height, Quick prompt layout,
  and preview lines. Recording the draw gives one source of truth. The run loop draws after every
  event, so the record is always the last frame the user saw. A tick between two events redraws
  too, so a moved row is hit where it is now (spec edge case).
- **Alternatives considered**: recompute the layout in the event handler. That duplicates the
  layout rules and breaks silently when they change. Rejected.

## MS-06 Which events act

- **Decision**: In `Mode::Browse` only:
  - `MouseEventKind::Down(MouseButton::Left)` on a drawn row acts (MS-07, MS-09).
  - `ScrollDown` and `ScrollUp` act on a list that does not fit (MS-08). The pointer position is
    not checked: a notch anywhere in the window scrolls the list, because the list is the only
    scrollable thing on the main screen.
  - Every other kind does nothing: `Up`, `Drag`, `Moved`, `Down(Right | Middle)`, `ScrollLeft`,
    `ScrollRight`. Modifiers are ignored (FR-001).
  - In any other mode, every mouse event does nothing and clears a pending click (FR-006).
- **Rationale**: FR-005 and FR-006 list exactly this. Ignoring the pointer position for the wheel
  makes a notch over the notice or summary row scroll the list. That is the usual terminal
  behavior and is not a press outside the rows, which FR-005 lists separately.
- **Alternatives considered**: a wheel acts only over the list area. A notch over the one-line
  summary would then do nothing, which feels broken, and the spec does not ask for it. Rejected.

## MS-07 Click on a row

- **Decision**:
  - A left press on a `Row(ListRow::Session | Project | Unassigned)` dismisses next-key notices,
    selects the row, and then:
    - on a project header (missing or not), calls `toggle_fold` (FR-002);
    - on a session or Unassigned row, does nothing more unless the press completes a pair (MS-09).
  - A left press on `Row(ListRow::UnassignedHeader)`, a `Preview` line, or anywhere outside the
    drawn lines does nothing and dismisses nothing.
- **Rationale**: FR-001 and FR-002. The Unassigned header is not selectable today (R-14 of 008),
  so "only select" from the clarification cannot happen there. Treating it as a non-row keeps
  every selectable-row rule as it is. Preview lines are content, not rows (FR-005 "outside the
  list rows").
- **Alternatives considered**:
  - A press on the Unassigned header selects the first Unassigned row: it invents a behavior the
    keyboard does not have (FR-007 parity). Rejected.
  - A press on a preview line counts as a press on its session: double-clicking the preview would
    attach. That is not in the spec, and it makes stray double-clicks on text more likely.
    Rejected.

## MS-08 Wheel scroll

- **Decision**: With `n = display_rows().len()` and `h = drawn.height`:
  - If `n <= h`, nothing happens.
  - Otherwise `next = clamp(offset ± 3, 0, n - h)`. If `next == offset` (already at an edge),
    nothing happens.
  - Else `offset = next`, notices are dismissed, and when the selected row's display index is
    outside `[next, next + h)`, the selection moves to the nearest selectable row inside the
    window: the first one at or after `next` when it was above, the last one before `next + h`
    when it was below. The non-selectable Unassigned header is skipped.
  - `render`'s `scroll_to_selection` then leaves `offset` alone because the selection is in view.
- **Rationale**: FR-004 and US2. The step of 3 is spec A-2. Preview lines are drawn only when
  `n < h` (`free = h - n`), so a list that scrolls has no preview lines and display index equals
  screen line. The final state after a burst equals the same notches one at a time because each
  notch is a pure function of `(offset, selection, n, h)` (spec edge case).
- **Alternatives considered**: scroll without moving the selection and let `scroll_to_selection`
  snap back. The view would jump back to the selection at the next draw. Rejected.

## MS-09 Double-click

- **Decision**: `App.click: Option<ClickPair>`, where `ClickPair { target: Selected, at: Duration }`
  and `at` is `services.timer.now()`. On a left press on a selectable row `r` at time `t`:
  - If `click == Some(p)` with `p.target == r` and `t - p.at <= 500 ms`, the pair completes:
    `click = None`. On a session or Unassigned row, call `request_attach(services)`. On a header,
    do nothing more, because the first press already toggled the fold.
  - Otherwise `click = Some(ClickPair { target: r, at: t })` and the single-click action runs
    (MS-07).
  - `click` is cleared by:
    - any other mouse press (right, middle, a left press on a non-row);
    - any key press;
    - `Event::Resize`;
    - a mouse event in a mode other than `Browse`;
    - `after_attach` and `after_attach_unassigned`.

  Wheel notches, moves, releases, drags, and ticks keep it. The constant is
  `DOUBLE_CLICK: Duration = 500 ms` in `src/ui/mouse.rs`.
- **Rationale**: FR-003 and FR-013. Identity by `Selected` makes a redraw between presses
  harmless (spec edge case). The pair is consumed, so a third press starts a new pair. The window
  is inclusive: 500 ms counts and 501 ms does not.
- **Assumption A-MS1 (stricter than the spec)**: a key press between two presses also breaks the
  pair. The spec lists only mouse presses, attach, screens, and resize. A key can move the
  selection or open and close a screen in between, and a stale pair would then attach to a row
  the user did not just click twice. Breaking the pair is the conservative choice (constitution
  I). Rejected alternative: keys keep the pair, as the spec's minimum list allows.

## MS-10 Notices

- **Decision**: An event that acts (a left press on a selectable row, a wheel notch that moves the
  offset) calls `dismiss_notices()` before acting, exactly as a browse key does. An event that does
  nothing dismisses nothing.
- **Rationale**: Clarification "Does a mouse action dismiss the notices" and FR-005.
- **Alternatives considered**: none. The clarification fixes this.

## MS-11 Terminal without mouse reporting, or that refuses it

- **Decision**: Nothing is detected. If no `Event::Mouse` ever arrives, no code path runs. A
  failed write of the request is ignored (MS-04). Settings shows the saved value.
- **Rationale**: FR-012. Detecting support would need a terminal round trip, and the spec forbids
  a notice anyway.
- **Alternatives considered**: a DECRQM query (`CSI ? 1000 $ p`). It needs a timed raw read and
  its reply arrives through the event stream. That is the same problem 014 rejected for OSC 11.
  Rejected.

## MS-12 Saved-state format 10

- **Decision**: `CURRENT_VERSION = 10`. `StoredSettings` gains `mouse_enabled: bool`, required in
  version 10.
  - Versions 1 to 8 get `mouse_enabled: true` through the existing `insert_new_setting_defaults`,
    which takes its values from `StoredSettings::default()`.
  - Version 9 gets a step of its own that inserts only `mouse_enabled: true`. Its five fields stay
    as the file has them, so a damaged version-9 file is still damaged.
  - Older files are not rewritten until the first change.
  - A version-11 file is `Newer`.
- **Rationale**: FR-009 and the clarification follow the 014 precedent (006, 012, 014).
- **Alternatives considered**:
  - `#[serde(default = "true")]` without a version step: a version-9 build reading a file that
    a newer build wrote would silently drop the field on its next write. Rejected.
  - Keep format 9 and make the field optional: breaks the "a version-N file requires the field"
    rule every earlier step kept. Rejected.

## MS-13 The Settings item

- **Decision**: `SettingsItem::Mouse` goes between `Theme` and `Bell`. `ALL` becomes six items.
  The label is `Mouse`, the save name is `mouse`, the values are `on` and `off`, and Enter or Space
  toggles it through `commit_settings`, the same path as `Bell`. `apply_settings` needs nothing
  new: the next draw reads `settings.mouse_enabled` (MS-02). A failed save raises
  `Notice::setting_save_failed` with item `mouse`, as for every item.
- **Rationale**: FR-008 and FR-009. Copying the bell keeps the screen's behavior uniform. Six
  items plus the title, blank lines, and error line fit at 80×24 (10 lines).
- **Alternatives considered**: none. The clarification fixes position, values, and keys.

## MS-14 Module placement

- **Decision**: A new `src/ui/mouse.rs` holds the pure parts:
  - `DrawnList` and `DrawnLine`;
  - `ClickPair`, `DOUBLE_CLICK`, and `WHEEL_STEP`;
  - `fn hit(&DrawnList, row: u16) -> Option<&DrawnLine>`;
  - `fn scroll(offset, selected_index, rows, height, down) -> Option<Scrolled>`;
  - the `MouseIntent` classification of a crossterm `MouseEvent` (`LeftPress { row }`,
    `Wheel { down }`, `OtherPress`, `Inert`).

  `App::handle_mouse` in `src/ui/mod.rs` applies them, because selection, fold, attach, and
  notices are `App` methods.
- **Rationale**: `src/ui/mod.rs` is already over 20,000 lines. Pure, table-testable logic in a
  peer module follows `settings_screen.rs` and `form.rs`.
- **Alternatives considered**: everything in `mod.rs`. It works, but it grows the largest file
  and mixes pure geometry with stateful dispatch. Rejected.

## MS-15 End-to-end verification without a person

- **Decision**: Extend `tests/tui_e2e.rs`, which already runs the built binary in a pane of a
  throwaway outer tmux server, which is a real pseudo-terminal. Mouse behavior is checked in
  three ways:
  - **What the manager asked for**: the outer pane's format variables `#{mouse_standard_flag}`
    (`?1000`), `#{mouse_sgr_flag}` (`?1006`), and `#{mouse_any_flag}` (`?1003`, must stay 0), read
    with the existing `server.display(SESSION, …)`.
  - **Clicks and wheel**: SGR mouse reports written as input with `send-keys -l`:
    - left press at column `x`, row `y` (1-based): `\x1b[<0;x;yM`;
    - release: `\x1b[<0;x;ym`;
    - wheel up: `\x1b[<64;x;yM`;
    - wheel down: `\x1b[<65;x;yM`.

    crossterm parses them as it would from a real terminal.
  - **While attached**: a fake agent script writes `\x1b[?1000h\x1b[?1006h` and then logs its
    input, like `fake_agent_record`.

  Double-click timing in the e2e test uses the real clock only to send two presses back to back,
  well inside 500 ms. The window edges (500 and 501 ms) are covered by unit tests with
  `FakeTimer`, not end to end.
- **Rationale**: Constitution I and II. Every check has an exit code, needs no person and no real
  terminal emulator, and uses the existing harness and its cleanup.
- **Risk recorded**: spec A-4 says tmux with `mouse off` forwards mouse input to a pane that asked
  for it. The e2e test is written first (constitution II). If tmux in the container does not
  forward it, the agent-receipt assertion fails. The implementer then escalates, because the
  behavior is tmux's and FR-010 forbids turning tmux `mouse on`. The assertions about the
  manager stay valid in either case: it releases reports, reads nothing while attached, and acts
  on nothing.
- **Alternatives considered**: a new `tests/mouse.rs`. It would duplicate the `AttachRun`
  harness that lives in `tests/tui_e2e.rs`. Rejected.

## Out of autonomous scope (operator)

- Wheel direction and double-click feel on real terminals (macOS Terminal.app, iTerm2, GNOME
  Terminal, Konsole, Alacritty, kitty), and inside a user's own tmux. Spec A-8.
- That an agent tool that asks for mouse reports receives them through the private tmux server
  with `mouse off` on a real terminal. The automated test checks that the manager reads no event
  and writes no mouse request while attached. It checks tmux's `mouse off` configuration, not a
  real terminal's passthrough.
