# Implementation Plan: Mouse Support

**Branch**: `feature/015-mouse-support` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/015-mouse-support/spec.md` (breakdown
`specs/autonomous/breakdown/004-personalization/002-mouse-support.md`, id 002)

## Summary

The main list gains three mouse actions:

- A left click selects a row. On a project header, it also folds or unfolds the project.
- A double-click on a session attaches to it.
- The wheel scrolls the list 3 rows per notch and keeps the selection in view.

A sixth Settings item, `Mouse` (default on, second after Theme), turns the feature off. With it
off, the manager never asks the terminal for mouse reports, so the terminal's own text selection
works. Before every attach the manager releases mouse reporting, so the agent tool gets the mouse
exactly as in its own terminal. Quit and panic release it too.

Some parts already hold today (research, "What already holds today"):

- `handle_event` ignores mouse events.
- The run loop reads no event while attached.
- The private tmux server runs with `mouse off`.
- `Screen::suspend` and `Screen::resume` frame every attach.
- `toggle_fold` and `request_attach` act on the selection.
- `PollTimer` is injected.

This feature adds:

1. **Terminal requests** (`src/ui/terminal.rs`, MS-01 to MS-04):
   - `TerminalControl::{enable,disable}_mouse_reports`, writing only `?1000` and `?1006`;
   - `TerminalSession` tracks the request, releases it first in `suspend` and `restore`, and does
     not re-request it in `resume`;
   - `Screen::set_mouse_reports(on)`, called by the run loop before every draw with
     `App::wants_mouse()`. That is true when the setting is on and the list is shown: not in
     Settings and not in the final-output view.
2. **Hit geometry** (`src/ui/mouse.rs` new, `src/ui/render.rs`, MS-05, MS-14): `render` records
   the drawn list lines in `App.drawn`, and a press row maps to a `DrawnLine`.
3. **Mouse dispatch** (`src/ui/mod.rs` `App::handle_mouse`, MS-06 to MS-10), only in
   `Mode::Browse`:
   - a left press selects the row; on a header it also calls `toggle_fold`;
   - a pair on the same `Selected` within 500 ms (`FakeTimer`-driven) calls `request_attach`;
   - a wheel notch calls the pure `scroll`;
   - everything else is inert.
4. **Setting** (`src/settings.rs`, `src/ui/settings_screen.rs`, MS-13): `mouse_enabled`, and
   `SettingsItem::Mouse` toggled like Bell through `commit_settings`.
5. **Saved-state format 10** (`src/store/mod.rs`, MS-12): `settings.mouse_enabled`, required in
   version 10. Versions 1 to 9 load with mouse on and are not rewritten.

No new crate, no session-host change, no new key, no `unsafe`, no `cfg(target_os)`.

Assumptions taken in planning (conservative options; rejected alternatives in
[research.md](./research.md) and Complexity Tracking):

- **A-MS1**: a key press between two clicks breaks the pair. The spec lists only mouse presses,
  attach, screens, and resize.
- **A-MS2**: a press on the Unassigned group header does nothing. The header has never been
  selectable (R-14), so the clarification's "only selects" cannot happen there.
- **A-MS3**: a press on a preview line under the selected session does nothing. Preview lines are
  not list rows.
- **A-MS4**: a wheel notch anywhere in the window scrolls the list. The pointer position is not
  checked.
- **A-MS5**: mouse reports are also released while Settings or the final-output view replaces the
  list. They stay requested under the overlays that keep the list on screen (forms, inputs,
  confirmations), where mouse input is inert by FR-006.
- **A-MS6**: only `?1000` and `?1006` are requested, never `?1003`, so a pointer move causes no
  event and no redraw.
- **A-MS7**: the spec's "too-small-terminal message" has no separate screen in the code. A list
  area without rows records no drawn lines, so every press there hits nothing.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates. `tests/architecture.rs` fixes the set.

- Existing crates: `ratatui 0.30` (with `crossterm 0.29`: `Event::Mouse`, `MouseEventKind`,
  `MouseButton`, and the SGR parser), `serde 1`, `serde_json 1`, `rustix 1`, and dev
  `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux or git command.

**Storage**: `state.json` format version 9 → **10**. `settings.mouse_enabled` is added
([contracts/state-store.md](./contracts/state-store.md)). Writes go through the existing atomic,
owner-only `write_atomic`.

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/ui/mouse.rs` (new): the `MouseIntent` table, `hit`, `scroll`, and the SC-002 property
    loop over notch sequences on 25 rows.
  - `src/ui/terminal.rs`: the recorder order for mouse on and off with suspend, resume, and
    restore, failing mouse steps, and the exact bytes on a `Vec<u8>` writer.
  - `src/ui/mod.rs`:
    - click, header fold, double-click with `FakeTimer`;
    - wheel and notices;
    - every non-Browse mode inert, with recording gateways;
    - mouse off;
    - loop requests with `RecordingScreen`;
    - attach release and re-request;
    - keyboard parity on and off.
  - `src/ui/settings_screen.rs`, `src/ui/render.rs`: the sixth item and the snapshots.
  - `src/store/mod.rs`, `src/launch.rs`: format 10.
- Integration tests:
  - `tests/tui_e2e.rs`: scenarios A to E of [quickstart.md](./quickstart.md) §3. They run the real
    binary in a throwaway outer tmux pane. SGR input is sent with `send-keys -l`, and the pane's
    `mouse_*_flag` variables are read.
  - `tests/settings.rs`: mouse off survives restart.
  - `tests/state_store.rs`: format-10 cases, newer fixture 10 → 11.
  - `tests/budgets.rs`: a click within 100 ms with 10 sessions.
  - `tests/architecture.rs`: the new `mouse_sequences_written_only_in_ui_terminal`.
- **Changed checks**: only rules this feature changes:
  - `render.rs::settings_replaces_the_list_and_has_no_mouse_or_key_binding_item` is replaced by
    the six-item assertion (FR-014 replaces the 014 rule);
  - Settings snapshots gain the `Mouse` line;
  - position-dependent Settings tests shift by one item;
  - `DEFAULT_TEXT`, the written-version assertions (`9` → `10`), and the newer-version fixtures
    (`{"version":10}` → `{"version":11}`, `supported: 9` → `10`) in `src/store/mod.rs`,
    `src/launch.rs`, and `tests/state_store.rs`;
  - the `App::handle_event` doc comment ("mouse … events are ignored").
- **Unchanged checks that must stay green**: `mouse_focus_and_paste_are_ignored`,
  `release_repeat_resize_mouse_focus_and_paste_do_not_dismiss`, the three
  `…mouse…keep_the_confirmation` tests (they send `Moved`, which stays inert), and
  `session_host/config.rs` (`mouse off`).
- **Allowed harness edits** (not changed checks):
  - `RecordingScreen` gains `set_mouse_reports` logging;
  - the test `Recorder` in `src/ui/terminal.rs` (the only other `TerminalControl`) gains the two
    mouse steps.

  `RecordingScreen`, `NoScreen`, and `TerminalSession` are the only `Screen` implementations
  today, so no integration test harness needs a change for the trait method.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux). Mouse reports are the same xterm protocol on both.

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Key and click feedback within 100 ms** (SC-001, SC-008). A click does at most one state write
  (a header fold) and one redraw. The second press of a double-click sets the attach effect.
  Measured for a row click, a header click, and a double-click by
  `tests/budgets.rs::mouse_click_within_100_milliseconds_with_10_sessions`.
- **Attach and detach within 500 ms** (SC-001, SC-008). One extra 16-byte write in `suspend`. The
  existing `tui_e2e` attach budget assertions run with mouse on (the new default), and
  `double_click_attaches_and_detach_returns_selected` times the double-click attach with
  `ATTACH_BUDGET`.
- **Idle CPU under 2%** (constitution budgets). `?1003` is never requested, so pointer motion
  produces no event. The existing `attached_idle_cpu_under_two_percent` test stays green.
- **Status change visible within 2 s**: unchanged. Ticks are not affected by mouse handling.

**Constraints**:

- **No input consumed while attached** (FR-010). This is structural: `wait_for_client` reads no
  event and does not draw, so no request is made.
- **Only the session host gateway talks to tmux**. No session-host change; e2e tests use the
  outer test server's own helpers.
- **Atomic, owner-only saved state** (constitution III, VI). The setting is written only through
  `StateSink`. Mouse events never write, except a header click through the existing
  `toggle_fold` save.
- **Determinism** (constitution II). The double-click window reads `services.timer.now()`. Unit
  tests use `FakeTimer`, and the e2e test avoids timing edges (quickstart §3 A).
- **Code rules**: no `unsafe`. No `unwrap`, `expect`, or `panic` in library code. Mouse write
  errors are ignored by design (FR-012, spec A-7).

**Scale/Scope**:

- One user. Wheel and selection are verified at 25 sessions (SC-002). Budgets are measured at 10
  sessions.
- Spec size: 5 user stories, 14 FRs, 8 SCs, 12 clarifications.
- New code (estimates):
  - about 180 lines in `src/ui/mouse.rs`;
  - about 120 lines in `src/ui/mod.rs`;
  - about 60 lines in `src/ui/terminal.rs`;
  - about 25 lines in `src/ui/render.rs`;
  - about 30 lines in `src/store/mod.rs`;
  - about 15 lines in `src/ui/settings_screen.rs`;
  - about 5 lines in `src/settings.rs`;
  - tests on top of these.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check before Phase 0 passed with no violation. The re-check after research, data
model, contracts, and quickstart also passed with no violation. Plan-level interpretations are in
Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: cargo, tmux, git, and procps are already
  declared in `.autonomous.toml`; nothing new is needed.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-014 and SC-001 to SC-008 to named tests.
- [x] No real TTY attached to a person, agent tool, network, credentials, or GUI. Tests use:
  - `TestBackend`, `FakeTimer`, `RecordingScreen`, the recorder `TerminalControl`, and
    `MemorySink`;
  - fake agent scripts;
  - a throwaway outer tmux pane as the pseudo-terminal, with SGR bytes sent by
    `send-keys -l`.
- [x] Toolchain and system dependencies are declared: no change to `.autonomous.toml`.
- [x] Ambiguities settled by recorded assumptions: A-MS1 to A-MS7 (Summary, research,
  Complexity Tracking).
- [x] Human-only work kept out of tasks: see "Out of autonomous scope" below (feel on real
  terminal emulators, spec A-8).

### II. Test-First, Deterministic Verification

- [x] Tests are written first and fail before the change. Today:
  - a click does nothing;
  - no mouse request is written;
  - Settings has five items;
  - the format is 9.

  Every new test fails first, except the regression guards T036 and T040 (tasks.md), which
  guard rules that earlier tasks implement. Each guard is proved by a mutation check. The
  deviation is recorded in Complexity Tracking.
- [x] Time is injected: the double-click window reads `services.timer.now()`, and the window
  edges are tested with `FakeTimer` (FR-013). No sleep-based race. The e2e double-click uses one
  `send-keys` call, far inside the window. The pair-breaking step uses a key, not a delay.
- [x] The TUI is testable without a terminal. Hit tests read `App.drawn` recorded from a
  `TestBackend` draw. Events are fed directly as `Event::Mouse`.
- [x] Status detection verified against recorded samples: N/A. Detection and samples are
  untouched; the mouse never reaches an adapter.
- [x] tmux and git tests use private throwaway servers and temp repositories. `tests/tui_e2e.rs`
  uses its existing outer test server and host guard (dedicated sockets, `kill-server` on drop).

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged. A double-click calls the same
  `request_attach` as Enter.
- [x] Private namespace, user's tmux untouched: no new tmux usage. The private server keeps
  `mouse off` (FR-010).
- [x] Only the session host gateway talks to tmux: no change in `src/session_host/`.
  `tests/architecture.rs::tmux_is_named_only_under_session_host` keeps guarding it.
- [x] Atomic state writes; damaged state preserved; sessions rediscovered. Format 10 writes go
  through `write_atomic`. A version-10 file without `mouse_enabled` is damaged and goes through
  the existing kept-aside path. The release on panic runs in the existing panic hook and never
  touches sessions.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: N/A. Mouse input never creates a session.
- [x] Creation and deletion stay all-or-nothing: N/A. No click reaches create or remove, and
  FR-006 makes every confirmation mouse-inert.
- [x] Never delete outside own workspaces; never merge, rebase, or push: N/A. No workspace code
  changes.
- [x] Names that differ only by case are the same: N/A. No naming code changes.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A. No adapter changes. The agent receives the mouse
  through tmux, not through the adapter.
- [x] A fake adapter is the default in tests: unchanged (`FakeDetection`). The e2e tests use fake
  agent scripts.
- [x] Unknown status resolves to Working: N/A. Classification is unchanged.
- [x] Status from observable output and liveness only: unchanged. The tools' own configuration is
  not touched; an agent's own mouse requests pass through.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry: nothing added; `no_network_code_in_src` stays green.
- [x] No credentials, prompt history, or agent output stored or logged. Only one boolean is
  added to saved state. Mouse events are read and never stored (spec Key Entities).
- [x] Saved state owner-only: the writer and permissions are unchanged.
- [x] Quick prompt uses literal input: N/A. The Quick prompt is untouched, and mouse input is
  inert while it is open.
- [x] Scope fenced, new crates justified. No new crate. No drag, hover, context menu, reorder,
  key-binding setting, or help overlay (FR-014). Only the minimal tracking modes are requested
  (A-MS6).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS: the xterm mouse protocol is the same on both. No `cfg(target_os)` is
  added. macOS CI runs the whole suite, including `tui_e2e`.
- [x] No `unsafe`: `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, typed errors, three-part messages:
  - mouse write errors are ignored by design (FR-012);
  - the store returns typed `Damaged` errors;
  - a failed toggle save uses M-SET-SAVE ("Could not save the mouse setting … Nothing was changed
    … then try again").
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands and the residue check in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task: the existing `.github/workflows/ci.yml`
  matrix.
- [x] Tests leave no residue: the outer tmux server, the private host, and the temporary state
  directories are removed on drop by the existing guards.

## Project Structure

### Documentation (this feature)

```text
specs/015-mouse-support/
├── spec.md                     # Feature specification (specify + clarify)
├── plan.md                     # This file
├── research.md                 # Phase 0: what already holds; decisions MS-01 … MS-15; operator notes
├── data-model.md               # Phase 1: Settings.mouse_enabled, mouse request state, DrawnList, ClickPair, MouseIntent, scroll, Settings item
├── quickstart.md               # Phase 1: gates, requirement → test map, end-to-end scenarios A–E
├── contracts/
│   ├── main-screen-mouse.md    # where mouse acts, hit test, event table, double-click, wheel, guarantees G1–G5
│   ├── terminal-mouse.md       # bytes, TerminalControl/Screen interfaces, TerminalSession rules, run-loop rules, T1–T5
│   ├── settings-screen.md      # amends 014: sixth item Mouse, keys, effects, M-SET-SAVE for mouse
│   └── state-store.md          # amends 014: format version 10, load classification, changed checks
├── checklists/
│   └── requirements.md         # Spec quality checklist (from specify)
└── tasks.md                    # Phase 2 (/speckit-tasks; not created here)
```

There is no session-host or tool-adapter contract, because neither changes.

### Source Code (repository root)

```text
src/
├── settings.rs                 # CHANGED: Settings.mouse_enabled (default true); unit tests
├── store/
│   └── mod.rs                  # CHANGED: CURRENT_VERSION = 10; StoredSettings.mouse_enabled; version-9 insertion step;
│                               #          DEFAULT_TEXT; conversions; tests
├── launch.rs                   # CHANGED: default-text, written-version and newer-version assertions (changed checks only)
└── ui/
    ├── mod.rs                  # CHANGED: `pub mod mouse`; App.drawn, App.click; App::wants_mouse; App::handle_mouse
    │                           #          (Event::Mouse arm); pair cleared on keys, resize, non-Browse, after_attach*;
    │                           #          run loop calls screen.set_mouse_reports before draw; tests
    ├── mouse.rs                # NEW: DrawnList, DrawnLine, ClickPair, DOUBLE_CLICK, WHEEL_STEP, MouseIntent, hit, scroll; unit tests
    ├── terminal.rs             # CHANGED: TerminalControl mouse steps; CrosstermControl bytes; TerminalSession mouse flag,
    │                           #          set_mouse_reports; suspend/restore release first; Screen::set_mouse_reports; tests
    ├── render.rs               # CHANGED: render resets and render_rows fills app.drawn; Settings snapshots; tests
    ├── settings_screen.rs      # CHANGED: SettingsItem::Mouse (second of six); toggle; value text; tests
    └── testing.rs              # CHANGED: RecordingScreen records set_mouse_reports

tests/
├── tui_e2e.rs                  # CHANGED: e2e scenarios A–E (SGR input via send-keys -l, outer pane mouse flags)
├── settings.rs                 # CHANGED: mouse off survives restart
├── state_store.rs              # CHANGED: format-10 cases; newer fixture 10 → 11
├── budgets.rs                  # CHANGED: click budget with 10 sessions
└── architecture.rs             # CHANGED: mouse_sequences_written_only_in_ui_terminal
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/`,
`src/store/`, `src/ui/`, and `tests/`. No new directory is created.

- The one new file, `src/ui/mouse.rs`, sits next to its peers `src/ui/form.rs` and
  `src/ui/settings_screen.rs`. It holds pure, table-testable logic that `App` applies.
- Escape sequences stay in `src/ui/terminal.rs`, the module that already owns every terminal mode
  and the bell byte.
- Nothing goes into `src/session_host/`, `src/workspace/`, `src/adapters/`, or `src/status/`.

## Out of autonomous scope

Operator work, not tasks (constitution I, spec A-8):

- **Feel on real terminals**: on a real Linux terminal and a real macOS terminal (for example
  Terminal.app, iTerm2, GNOME Terminal, Konsole, Alacritty, kitty), and inside a user's own tmux,
  check:
  - wheel direction and the 3-row step;
  - that 500 ms feels right for a double-click;
  - that Shift-click text selection still works with mouse on, where the terminal supports it.
- **Agent mouse passthrough on a real terminal**: with an agent tool that uses the mouse, check
  that clicks and the wheel reach it while attached. The automated e2e check proves this through
  tmux in the container (research MS-15). If tmux there does not forward mouse input with
  `mouse off`, the implementer escalates instead of changing tmux's setting (FR-010).
- **macOS CI**: confirm that the macOS job passes, including the new `tui_e2e` scenarios.

## Complexity Tracking

One deviation from constitution II is recorded: the regression guards (last row). The table
also records plan-level interpretations and the simpler alternatives that were rejected
(Governance; constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Request `?1000` + `?1006` only (MS-01, A-MS6) | Left press and wheel are all FR-001 to FR-004 need. No motion events, no redraw per pointer move. | crossterm `EnableMouseCapture` adds `?1003` (all motion) and `?1015`: an event and a redraw for every pointer move that FR-005 then ignores. |
| `render` records `App.drawn` (MS-05) | Row positions depend on notices, panels, and preview lines. The run loop draws after every event, so the record matches what the user saw. | Recomputing the layout in the handler duplicates `render`'s rules and drifts silently when they change. |
| Release in `suspend` and `restore`, re-request only at the next draw (MS-04) | FR-011: release before every handover and on every exit, re-request only if on. One place covers both attach paths, quit, and panic. | Releasing in `perform` misses `perform_unassigned`, quit, and panic, and repeats the step. |
| Reports released in Settings and final output (MS-02, A-MS5) | FR-010 ties the request to "while it shows the list". Text in the final-output view becomes copyable. | Requesting whenever the setting is on blocks text selection in screens that are not the list. Requesting only in `Browse` toggles the terminal on every confirmation. |
| A key press breaks a pending pair (A-MS1) | A key can move the selection or open a screen between presses, so a stale pair could attach to a row the user did not double-click. | The spec's minimum list (mouse press, attach, screen, resize) allows that case. The conservative option attaches less. |
| Unassigned header and preview lines are not rows (A-MS2, A-MS3) | The Unassigned header has never been selectable (R-14), and preview lines are content. | Mapping them to a nearby row invents behavior with no keyboard equivalent (FR-007) and makes accidental attaches more likely. |
| Wheel ignores pointer position (A-MS4) | The list is the only scrollable thing on the main screen. A notch over the summary row should not be silently lost. | Checking the list rectangle adds a rule that the spec does not ask for, and it feels broken. |
| Format 9 → 10 for one boolean (MS-12) | The "a version-N file requires its fields" rule of 006, 012, and 014. A newer file is left untouched by older builds. | `#[serde(default)]` without a version step lets an older build drop the field silently on its next write. |
| Regression guards that may pass on first run (constitution II deviation: tasks.md T036, T040) | T036 checks keyboard parity, inertness outside the list, and no notice without mouse events. These rules come from the gating that US1 to US3 add. T040 checks the agent passthrough end to end; the release it relies on lands in T010 and T018, and the passthrough itself is tmux behavior. Each guard is proved by a mutation check: break the guarded rule locally, confirm the test fails, restore the rule. Every other new test, including the click budget (T037), the attach release (T039), and the quit release (T041), is ordered before its implementation and fails first. | Writing the guards before US1 to US3 makes them fail for the wrong reason (no mouse handling at all), which proves nothing about the guarded rule. Dropping them leaves FR-006, FR-007, FR-010, and FR-012 without a check. |
| New `src/ui/mouse.rs` (MS-14) | Keeps the pure hit, scroll, and intent logic table-testable outside the 20,000-line `src/ui/mod.rs`. | Everything in `mod.rs` works, but it mixes geometry with stateful dispatch in the largest file. |
| No "too small" screen handled separately (A-MS7) | The code has no such screen. A list area without rows records no lines, so FR-006 holds by construction. | Adding a dedicated too-small mode is outside this slice (breakdown 005, adaptive layout). |
