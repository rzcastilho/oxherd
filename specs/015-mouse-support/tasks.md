---

description: "Task list for 015-mouse-support: Mouse Support"
---

# Tasks: Mouse Support

**Input**: Design documents from `/specs/015-mouse-support/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (`main-screen-mouse.md`, `terminal-mouse.md`, `settings-screen.md`, `state-store.md`), quickstart.md

**Tests**: INCLUDED. Constitution II requires tests written first and failing first. Each phase lists its tests before its implementation. Test names are the plan's proposals (quickstart.md §2 maps every FR, SC, and US scenario to a named check); a task may rename a test but MUST keep one named check per row of that table.

**Organization**: Tasks are grouped by user story. Phase 1 and Phase 2 come first and block every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5 (maps to spec.md user stories)
- Citations `data-model.md` `Entity.field` point to the canonical field definition (type, default, rule). The task adds no constraint beyond it unless it says so.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`. The only new file is `src/ui/mouse.rs`; no new directory. Inline unit tests (`#[cfg(test)]`) live in the same file as the code under test, so a test task and its implementation task for one file are never `[P]` with each other. Tasks that edit `src/ui/mod.rs` or `tests/tui_e2e.rs` are never `[P]` with each other.

Gates (quickstart.md §1), run after each phase: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`.

No new crate, no `unsafe`, no `unwrap`/`expect`/`panic` in library code, no `cfg(target_os)`, and no change under `src/session_host/` (the private tmux server keeps `mouse off`).

---

## Phase 1: Setup

**Purpose**: Confirm the baseline and register the new module.

- [X] T001 Run the gates of quickstart.md §1 on the unchanged branch and confirm they pass (baseline before any change). Nothing to edit.
- [X] T002 Register the new module in `src/ui/mod.rs` (`pub mod mouse;`) and create `src/ui/mouse.rs` with only a module doc comment, so later tasks edit a file that already exists. The crate must still build.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The `Settings.mouse_enabled` domain value and saved-state format 10; the terminal request plumbing; the hit geometry that `render` records; and the run-loop request. Every story reads or writes these.

**⚠️ CRITICAL**: No user story starts until this phase is complete.

### Setting and saved-state format 10

- [X] T003 [P] Write a failing unit test in `src/settings.rs`: `Settings::default()` has `mouse_enabled` on (`data-model.md` `Settings.mouse_enabled`) and the other five fields keep their defaults.
- [X] T004 Add `mouse_enabled: bool` to `Settings` in `src/settings.rs` (`data-model.md` `Settings.mouse_enabled`; default on). Fix every existing `Settings { .. }` construction site in `src/` and `tests/` so the crate compiles (use `..Settings::default()` where the mouse does not matter). Depends on T003.
- [X] T005 [P] Write failing unit tests in `src/store/mod.rs` for format 10 per `contracts/state-store.md` §1, §2, §5 (`data-model.md` `StoredSettings.mouse_enabled`): byte-stable round trip with `mouse_enabled = false`; version 1 to 8 load with mouse on and are not rewritten; a version-9 file with all five fields loads with its five values and mouse on, and a `mouse_enabled` already inside a version-9 file is replaced by the default; a version-9 file lacking a field stays damaged with the same message as before; a version-10 file without `mouse_enabled` is damaged with ``missing field `mouse_enabled` ``; a version-10 file with `"mouse_enabled": "no"` is damaged.
- [X] T006 Implement format 10 in `src/store/mod.rs` per research MS-12: `CURRENT_VERSION = 10`; `StoredSettings.mouse_enabled` declared after `theme`, required in version 10 (`data-model.md` `StoredSettings.mouse_enabled`); `insert_new_setting_defaults` also inserts `mouse_enabled: true` for versions 1 to 8 (values from `StoredSettings::default()`, still keeping only `bell_enabled` from the file); a step of its own for version 9 that inserts only `mouse_enabled: true` and leaves the five version-9 fields as the file has them; conversion to `Settings`. Update the changed checks in this file: `DEFAULT_TEXT`, the written-version assertions `9` → `10`, and the compact settings JSON (around line 2241) gains `"mouse_enabled":true`. Depends on T004, T005.
- [X] T007 [P] Extend `tests/state_store.rs` per `contracts/state-store.md` §5: version 9 with all five fields → mouse on and no rewrite; version 9 lacking `session_limit` stays damaged; version 10 without `mouse_enabled` and with `"mouse_enabled": "no"` → damaged; the newer-version fixture `{"version":10}` → `{"version":11}` with `supported: 9` → `10` (changed check). Depends on T006 to pass.
- [X] T008 Update the changed checks in `src/launch.rs` tests: the default state text (version 10 with `"mouse_enabled": true`), the written-version assertions `9` → `10`, and the newer-version fixture `{"version":10}` → `{"version":11}` with `supported: 9` → `10`. Depends on T006.

### Terminal mouse reporting

- [X] T009 [P] Write failing unit tests in `src/ui/terminal.rs` per `contracts/terminal-mouse.md` §3, §6. First give the test `Recorder` the two mouse steps (allowed harness edit; labels `mouse on` and `mouse off`). Tests: `set_mouse_reports` writes once per change and nothing when unchanged; nothing while suspended or restored; `suspend_releases_mouse_first` (order `mouse off`, `paste off`, `alt off`, `cursor show`); `resume_does_not_request_mouse`; `restore_releases_mouse_first` (order `mouse off`, `paste off`, `alt off`, `raw off`, `cursor show`); restore after suspend is `raw off` only; `failing_mouse_steps_are_ignored` (everything else still restores); the `CrosstermControl` writer helper emits exactly `\x1b[?1000h\x1b[?1006h` and `\x1b[?1006l\x1b[?1000l` on a `Vec<u8>` writer, like `ring_on`.
- [X] T010 Implement in `src/ui/terminal.rs` per research MS-01, MS-03, MS-04: `TerminalControl::{enable,disable}_mouse_reports`; `CrosstermControl` writes the MS-01 bytes and flushes; `TerminalSession.mouse: Arc<AtomicBool>` starting off (`data-model.md` `TerminalSession.mouse`); `TerminalSession::set_mouse_reports(on)` (write only on change, ignore errors, flag takes the requested value); `suspend` and `restore` release first when on; `resume` never requests; `Screen::set_mouse_reports(&self, on: bool)` with `NoScreen` doing nothing. Depends on T009.
- [X] T011 [P] In `src/ui/testing.rs`, make `RecordingScreen` record `"mouse on"` and `"mouse off"` in its call log on every call, including no-change calls (allowed harness edit, `contracts/terminal-mouse.md` §2). Depends on T010.
- [X] T012 [P] Add `mouse_sequences_written_only_in_ui_terminal` to `tests/architecture.rs`: the `?1000` and `?1006` byte strings appear only in `src/ui/terminal.rs`, and `?1002`, `?1003`, `?1005`, `?1015` appear nowhere in `src/`. Passes once T010 lands.

### Hit geometry

- [X] T013 [P] Write failing unit tests in `src/ui/mouse.rs`: the `MouseIntent` table (every `MouseEventKind` × modifiers; `Down(Left)` → `LeftPress { row }`, `Down(Right | Middle)` → `OtherPress`, `ScrollDown`/`ScrollUp` → `Wheel { down }`, `Up`, `Drag`, `Moved`, `ScrollLeft`, `ScrollRight` → `Inert`; modifiers ignored) and the `hit` table (row above the list, inside, below the lines, a `Preview` line, `UnassignedHeader`, empty list).
- [X] T014 Implement in `src/ui/mouse.rs` per research MS-05, MS-14: `DrawnList { top, height, lines }` (`data-model.md` `DrawnList.top`, `DrawnList.height`, `DrawnList.lines`), `DrawnLine::{Row(ListRow), Preview}`, `ClickPair { target, at }` (`data-model.md` `ClickPair.target`, `ClickPair.at`), `DOUBLE_CLICK` (500 ms), `WHEEL_STEP` (3), `MouseIntent`, `intent(&MouseEvent)`, `hit(&DrawnList, row) -> Option<&DrawnLine>` (column ignored; hits only when `top <= row < top + lines.len()`). Derive `Default`, `Clone`, `PartialEq`, `Eq` where `App` needs them. Depends on T013.
- [X] T015 [P] Write failing unit tests in `src/ui/render.rs`: `render` records `App.drawn` (top, height, one `DrawnLine` per drawn line, at most `height`), including preview lines under the selected session when the list fits; and leaves it empty for Settings, the final-output view, the "Add a project" hint, and a zero-height list (A-MS7).
- [X] T016 Add `App.drawn: DrawnList` and `App.click: Option<ClickPair>` to `App` in `src/ui/mod.rs` (`App` stays `Default + Clone + PartialEq + Eq`), and make `render` reset `app.drawn` on every call and `render_rows` fill it, in `src/ui/render.rs`. Depends on T014, T015.

### Run-loop request

- [X] T017 Write failing unit tests in `src/ui/mod.rs` with `RecordingScreen` per `contracts/terminal-mouse.md` §4, §6: `App::wants_mouse()` is `mouse_enabled` and not Settings and not FinalOutput; `loop_requests_mouse_only_when_on_and_list_shown` (`mouse on` before the first draw, `mouse off` while Settings or FinalOutput is shown, `mouse on` again back in Browse, `mouse on` kept under forms, inputs, and confirmations per A-MS5); `mouse_off_never_requests` (no `mouse on` in a whole run with the setting off, T1). Depends on T004, T011, T016.
- [X] T039 Write the failing unit test `attach_releases_mouse_and_rerequests_only_if_on` in `src/ui/mod.rs` with a scripted host and `RecordingScreen` (US5 scenario; mouse off at `suspend` in both settings; after `resume`, `mouse on` only when the setting is on; T2, SC-003, US3-9, US5-2). It fails before T018 because the run loop never requests the mouse after `resume`. Depends on T017 (same file, sequential).
- [X] T041 Add the failing end-to-end test `quit_releases_mouse_reporting` in `tests/tui_e2e.rs`, quickstart.md §3 scenario E (US5 scenario): on the list the outer pane `#{mouse_standard_flag}` and `#{mouse_sgr_flag}` are `1`; after `q` both are `0` and the existing `assert_terminal_restored` passes (FR-011, US5-3). It fails before T018 because the list never requests the mouse. First task of the `tests/tui_e2e.rs` chain.
- [X] T018 Implement `App::wants_mouse()` and call `screen.set_mouse_reports(app.wants_mouse())` before every `terminal.draw` in `run_with_screen` in `src/ui/mod.rs`. `perform` and `perform_unassigned` stay unchanged. Depends on T010, T017, T039, T041.

**Checkpoint**: Setting and format 10 are in place, the terminal request follows `wants_mouse()`, and `render` records the hit geometry. `cargo test --all-targets` passes.

---

## Phase 3: User Story 1 - Select, fold, and open sessions by click (Priority: P1) 🎯 MVP

**Goal**: With mouse on, a left press on a session row selects it, a press on a project header selects it and folds or unfolds it once, and a double-click on a session attaches exactly as Enter does.

**Independent Test**: In a `TestBackend` run with seeded sessions and a `FakeTimer`, feed `Event::Mouse` left presses at computed rows and assert the selection, the fold state, and the attach effect. Feed pairs inside and outside 500 ms.

### Tests for User Story 1 (write first, confirm they fail) ⚠️

- [X] T019 [US1] Write failing unit tests in `src/ui/mod.rs`: `left_press_on_a_session_row_selects_it_and_nothing_else`; `modifiers_do_not_change_a_press`; `left_press_on_a_header_selects_and_toggles_fold`; `header_press_on_a_missing_project_folds`; `header_press_save_failure_keeps_fold_and_raises_notice` (same `save_failed` notice as the fold key); `presses_outside_rows_do_nothing` (notice rows, key summary, blank space below the rows, a preview line, the Unassigned header: no change and no notice dismissed, A-MS2, A-MS3); an acting press dismisses next-key notices (MS-10).
- [X] T020 [US1] Write failing unit tests in `src/ui/mod.rs` with `FakeTimer` (G5: no sleep, no wall clock): `pair_within_500_ms_attaches`; `pair_at_500_ms_attaches_501_does_not`; `press_on_other_row_between_breaks_the_pair`; `key_between_breaks_the_pair` (A-MS1); `resize_between_breaks_the_pair`; `third_press_is_a_single_click`; `pair_on_a_header_toggles_once`; `pair_on_ended_session_opens_final_output`; `pair_on_stopping_session_shows_stopping_notice`; `pair_on_unassigned_row_attaches_like_enter`; `pair_survives_a_redraw_that_moves_the_row`; `attach_clears_the_pending_click` (a press sets `click`; `after_attach` and `after_attach_unassigned` leave it `None`, so a press on the same row after return only selects; FR-003).
- [X] T021 [P] [US1] Add a failing snapshot test in `src/ui/render.rs`: a folded project header still shows its status counts after a header click (US1-2).
- [X] T037 [P] [US1] Add the failing budget test `mouse_click_within_100_milliseconds_with_10_sessions` to `tests/budgets.rs` (SC-001, SC-008): with 10 sessions, a click on a row, a click on a header, and the second press of a double-click on a session each show their result within 100 ms, handled and drawn (the selection, the fold, and `App.effect` holding `Effect::Attach` for that session). Each step asserts its result as well as its time, so the test fails before T023, when a click does nothing.
- [X] T022 [US1] Add the first end-to-end test in `tests/tui_e2e.rs`, quickstart.md §3 scenario A: `double_click_attaches_and_detach_returns_selected` plus click-to-select and header fold and unfold. SGR bytes go through `send-keys -l`; a key (`Escape`) breaks the pending pair so the step does not depend on real time. The double-click attach is timed with the file's `ATTACH_BUDGET` (500 ms, SC-001, SC-008). Depends on T019 to T021 being written and on T041 (same file, sequential); passes after T023.

### Implementation for User Story 1

- [X] T023 [US1] Implement `App::handle_mouse` and its `Event::Mouse` arm in `src/ui/mod.rs` per `contracts/main-screen-mouse.md` §1 to §4 and research MS-06, MS-07, MS-09, MS-10: act only in `Mode::Browse` (any other mode clears `click` and does nothing); classify with `mouse::intent`; map a left press to a row with `mouse::hit`; on a selectable row dismiss notices, set `selected`, and on a project header call `toggle_fold`; a second press on the same `Selected` within `DOUBLE_CLICK` of `services.timer.now()` consumes the pair and calls `request_attach` on a session or Unassigned row (nothing more on a header); otherwise set `click = Some(ClickPair { target, at })`; a press on a non-row or an other-button press clears the pair; clear `click` on key presses, `Event::Resize`, `after_attach`, and `after_attach_unassigned`. Update the `App::handle_event` doc comment ("mouse … events are ignored", changed check). Depends on T014, T016, T018, T019, T020, T037.

**Checkpoint**: User Story 1 works on its own: click, fold, and double-click pass in unit tests, and scenario A passes in `cargo test --test tui_e2e`.

---

## Phase 4: User Story 2 - Scroll the list with the wheel (Priority: P1)

**Goal**: A wheel notch scrolls the list by 3 rows, stops at the first and last row, never scrolls a list that fits, and always leaves the selected row in view.

**Independent Test**: Seed 25 sessions on a short `TestBackend` screen, feed wheel events, and assert the offset and the selected row after each notch; the selected row is in view after every notch.

### Tests for User Story 2 (write first, confirm they fail) ⚠️

- [X] T024 [P] [US2] Write failing unit tests in `src/ui/mouse.rs` for `scroll(offset, selected, rows, height, down) -> Option<Scrolled>` per `contracts/main-screen-mouse.md` §5 and `data-model.md` §6: list fits → `None`; edges → `None`; step of 3 and clamping; selection moved down and up to the nearest selectable row; the Unassigned header skipped; `selection_stays_in_view_for_every_notch_sequence` (SC-002, property-style loop over all notch sequences of length ≤ 12 on 25 rows).
- [X] T025 [US2] Write failing unit tests in `src/ui/mod.rs`: `wheel_scrolls_three_rows_and_moves_selection_into_view`; `wheel_on_a_list_that_fits_does_nothing`; `wheel_then_j_moves_one_row` (US2-5); a burst of notches ends in the same offset and selection as the same notches one at a time; a notch that scrolls dismisses notices and a notch that does nothing does not. Depends on T023 (same file, sequential).
- [X] T026 [US2] Add the end-to-end test `wheel_scrolls_a_long_list` in `tests/tui_e2e.rs`, quickstart.md §3 scenario B: 80×10 with 25 sessions in 3 projects, five wheel-down notches (`\x1b[<65;5;3M`), wheel up to the first header, then `j` moves one row. Depends on T022 (same file, sequential).

### Implementation for User Story 2

- [X] T027 [US2] Implement `scroll` and `Scrolled` in `src/ui/mouse.rs` per research MS-08 (`WHEEL_STEP`; `data-model.md` `DrawnList.height` is the window `h`). Depends on T024.
- [X] T028 [US2] Wire `MouseIntent::Wheel` into `App::handle_mouse` in `src/ui/mod.rs`: read `drawn.height`, `display_rows()`, `offset`, and `selected`; on `Some(Scrolled)` dismiss notices, set `offset`, and apply `select`; the pointer position is not checked (A-MS4); the pending click is kept. Depends on T023, T025, T027.

**Checkpoint**: User Stories 1 and 2 both work; SC-002 holds.

---

## Phase 5: User Story 3 - Turn mouse support off and on in Settings (Priority: P1)

**Goal**: Settings lists six items with `Mouse` second. Enter or Space toggles it, saved at once and in force only on a successful save. With mouse off the manager asks for no reports and the mouse does nothing. The choice survives restart.

**Independent Test**: With a `TestBackend` run and a temporary state file, turn mouse off in Settings, close it, feed a click, and assert the selection is unchanged and no `mouse on` was recorded. Assert `state.json` holds mouse off and a new manager starts with it off.

### Tests for User Story 3 (write first, confirm they fail) ⚠️

- [X] T029 [P] [US3] Write failing unit tests in `src/ui/settings_screen.rs`: `all_has_six_items_with_mouse_second` (`[Theme, Mouse, Bell, DefaultTool, DefaultIsolation, SessionLimit]`); `label` is `Mouse`, `saved_name` is `mouse`, value text is `on` or `off`; `enter_and_space_toggle_mouse` (each returns `Change` with `mouse_enabled` flipped and every other field equal, `data-model.md` `Settings.mouse_enabled`). Fix tests that step through items by index and rely on positions (shift by one).
- [X] T030 [P] [US3] In `src/ui/render.rs` tests, replace `settings_replaces_the_list_and_has_no_mouse_or_key_binding_item` with `settings_lists_six_items_with_mouse_second_and_no_key_binding_item` (the `Mouse` line is in second position and the text holds no key-binding item), and add the `Mouse` line to the Settings snapshots at 80×24 (changed checks, `contracts/settings-screen.md` §4).
- [X] T031 [US3] Write failing unit tests in `src/ui/mod.rs` with `MemorySink` and `RecordingScreen`: `mouse_toggle_is_saved_and_in_force`; `mouse_toggle_save_failure_keeps_old_value` (value unchanged on screen and in force; M-SET-SAVE text with item `mouse` and `{old}`); toggle off then Esc → the next draw records `mouse off` and a click and a wheel notch change nothing (US3-3, US3-4); toggle on again → clicks work from the next draw (US3-5); fix position-dependent Settings tests that shift by one item. Depends on T028 (same file, sequential).
- [X] T032 [P] [US3] Extend `tests/settings.rs` with `mouse_off_survives_restart`: turn mouse off, quit, start again on the same state directory, Settings shows `Mouse off` and the mouse does nothing (US3-6, SC-007).
- [X] T033 [US3] Add the end-to-end test `outer_pane_mouse_flags_follow_the_setting` in `tests/tui_e2e.rs`, quickstart.md §3 scenario C: outer pane `#{mouse_standard_flag}` and `#{mouse_sgr_flag}` are `1` and `#{mouse_any_flag}` is `0` on the list; `s`, Down, Enter makes them `0` while Settings is open and after Esc; a press on a row changes nothing; after `q` and a restart the flags stay `0`, `s` shows `Mouse off`, and `state.json` holds `"version": 10` and `"mouse_enabled": false`. Depends on T026 (same file, sequential).

### Implementation for User Story 3

- [X] T034 [US3] Implement `SettingsItem::Mouse` in `src/ui/settings_screen.rs`, second in `ALL`, copying the `Bell` toggle (`next.mouse_enabled = !settings.mouse_enabled`, `data-model.md` `Settings.mouse_enabled`), with label `Mouse`, save name `mouse`, and values `on` and `off`. The key summary text is unchanged. Depends on T029.
- [X] T035 [US3] In `src/ui/mod.rs`, route the `Mouse` change through `App::commit_settings` like `Bell` (applied only after a committed save; a failed save raises `Notice::setting_save_failed` with item `mouse` and the old value, per `contracts/settings-screen.md` §3), and make `handle_mouse` ignore every event while `settings.mouse_enabled` is off (`contracts/main-screen-mouse.md` §1). Depends on T028, T031, T034.

**Checkpoint**: User Stories 1 to 3 work; mouse off is honored and kept across restart; scenario C passes.

---

## Phase 6: User Story 4 - Keyboard-only developers lose nothing (Priority: P1)

**Goal**: Every action stays available from the keyboard with the key it has today, no mouse hint or error ever appears, and mouse input does nothing in every state other than the main list, including every confirmation.

**Independent Test**: Replay the existing keyboard scenarios with mouse on and off and assert identical `App` state; run a session with no mouse event and assert no notice; feed a press and a wheel notch in each non-Browse mode and assert nothing changes and no gateway is called.

T036 holds regression guards: they guard rules that US1 to US3 already implement (the gating of `handle_mouse` and the unchanged key paths), so they may pass on first run. This deviation from constitution II is recorded in plan.md Complexity Tracking. To prove each guard is real, run the mutation check: temporarily break the guarded rule locally, confirm the test fails, then restore the rule. The click budget test (T037) moved to US1, before its implementation (T023).

- [X] T036 [US4] Write the guard unit tests in `src/ui/mod.rs`: `keyboard_results_equal_with_mouse_on_and_off` (replays a key script under both settings and compares `App`, FR-007, SC-004); `run_without_mouse_events_shows_no_notice` (a scripted run with no `Event::Mouse` and a `TerminalControl` whose mouse steps fail: no notice, no error, Settings shows the saved value; FR-012, SC-005, T4); `mouse_does_nothing_in_every_other_mode` (one table over all 11 non-Browse modes — `Input`, `NewSession`, `QuickPrompt`, `ConfirmRemove`, `ConfirmStop`, `ConfirmDelete`, `ConfirmStopUnassigned`, `ConfirmDeleteUnassigned`, `CreateFailed`, `FinalOutput`, `Settings` — × left press and wheel down, with recording gateways; G1, FR-006, SC-006); `inert_mouse_events_change_nothing_and_keep_notices` (release, drag, move, right, middle, horizontal wheel; G3, US4-4). Depends on T035.
- [X] T038 [US4] Confirm the unchanged checks stay green and unedited: `mouse_focus_and_paste_are_ignored`, `release_repeat_resize_mouse_focus_and_paste_do_not_dismiss`, the three `…mouse…keep_the_confirmation` tests, and the `mouse off` assertion in `src/session_host/config.rs` (T5). Run `cargo test --lib` and read the results; edit nothing unless one fails, and then fix the implementation, not the check. Depends on T036.

**Checkpoint**: Keyboard parity and inertness outside Browse are verified.

---

## Phase 7: User Story 5 - The agent tool gets the mouse while attached (Priority: P2)

**Goal**: Before every attach the manager releases its mouse reporting (setting on or off), reads and requests nothing while attached, asks again on return only if the setting is on, and releases on quit.

**Independent Test**: With a scripted host and `RecordingScreen`, attach with the setting on and off and assert the log. In the end-to-end harness, a fake agent that asks for the mouse receives a scripted press while attached and the manager does not act on it.

The unit test for the attach release (T039) and the quit test (T041) moved to Phase 2, before T018, so they fail first. T040 is a regression guard: the release it checks lands in T010 and T018, and the passthrough is tmux behavior. This deviation is recorded in plan.md Complexity Tracking. Run the mutation check on T040: temporarily remove the release from `suspend`, confirm the test fails, then restore it.

- [X] T040 [US5] Add the end-to-end test for scenario D in `tests/tui_e2e.rs`: a fake agent writes `\x1b[?1000h\x1b[?1006h` and then logs its input; while attached the outer flags follow the agent, a scripted press reaches the agent's log, and the manager does not act on it; `C-]` returns with the selection unchanged and the flags following the setting; repeat with the setting off and with an agent that never asks for the mouse (outer flags `0` while attached). If tmux in the container does not forward mouse input with `mouse off`, STOP and escalate; do not change tmux's `mouse` setting (FR-010, research MS-15). Depends on T033 (same file, sequential).

**Checkpoint**: All five user stories work; scenarios A to E pass (scenario E by T041 in Phase 2).

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Final verification of the gates and the requirement map.

- [X] T042 Run the gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) and the residue check that follows them. Fix any failure in the code that caused it.
- [X] T043 Verify against the plan: every row of quickstart.md §2 names an existing test that passes (renames allowed, one named check per row); `tests/architecture.rs` is green (`dependencies_are_exactly_the_planned_set`, `no_network_code_in_src`, `mouse_sequences_written_only_in_ui_terminal`); the diff has no `unsafe`, no `unwrap`/`expect`/`panic` in library code, no `cfg(target_os)`, no new key binding, and no change under `src/session_host/`, `src/workspace/`, `src/adapters/`, or `src/status/`. Report the operator-only checks of plan.md "Out of autonomous scope" (feel on real terminals, agent mouse passthrough, macOS CI) as not done by this task list. Depends on T042.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies.
- **Foundational (Phase 2)**: depends on Setup; BLOCKS all user stories.
- **User Stories (Phases 3 to 7)**: depend on Phase 2. Because `src/ui/mod.rs` and `tests/tui_e2e.rs` are shared, they run in priority order (US1 → US2 → US3 → US4 → US5). The pure-logic and other-file tasks (T024, T027, T029, T030, T032, T034) can run earlier or in parallel with them.
- **Polish (Phase 8)**: depends on all stories.

### Within Phase 2

- Settings chain: T003 → T004; T005 → T006 (needs T004); T007 and T008 need T006.
- Terminal chain: T009 → T010 → T011; T012 needs T010.
- Geometry chain: T013 → T014; T015 → T016 (needs T014).
- Loop chain: T017 (needs T004, T011, T016) → T039 → T041 → T018 (needs T010).
- The four chains touch different files until T016, T039, and T018 (all edit `src/ui/mod.rs`); run them in that order.

### User Story Dependencies

- **US1 (P1)**: after Phase 2. No dependency on other stories. This is the MVP. The click budget test (T037) is written before T023.
- **US2 (P1)**: after Phase 2; `handle_mouse` wiring (T028) extends US1's T023. `scroll` (T024, T027) is independent.
- **US3 (P1)**: after Phase 2; the toggle (T034, T035) is independent of US1 and US2, but T035 edits `handle_mouse` from T023.
- **US4 (P1)**: guard tests; after US1 to US3 so the guarded behavior exists.
- **US5 (P2)**: its failing-first tests (T039, T041) run in Phase 2 before T018; T040 is a regression guard for the terminal release (T010) and run loop (T018) end to end.

### Within Each Story

- Tests are written and shown failing before their implementation. Exceptions: the regression guards T036 and T040, each proved by a mutation check (plan.md Complexity Tracking).
- Pure logic (`src/ui/mouse.rs`) before `App` wiring.
- Story complete before moving to the next priority.

---

## Parallel Example: Phase 2

```text
# Start the four independent chains together:
Task: "T003 Failing test for Settings.mouse_enabled default in src/settings.rs"
Task: "T005 Failing format-10 tests in src/store/mod.rs"
Task: "T009 Failing terminal mouse tests in src/ui/terminal.rs"
Task: "T013 Failing intent and hit tests in src/ui/mouse.rs"
Task: "T015 Failing App.drawn tests in src/ui/render.rs"
```

## Parallel Example: User Stories 2 and 3 (other-file work)

```text
Task: "T024 Failing scroll tests in src/ui/mouse.rs"
Task: "T029 Failing SettingsItem tests in src/ui/settings_screen.rs"
Task: "T030 Settings snapshot and six-item test in src/ui/render.rs"
Task: "T032 mouse_off_survives_restart in tests/settings.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1: Setup.
2. Complete Phase 2: Foundational (blocks all stories).
3. Complete Phase 3: User Story 1.
4. **STOP and VALIDATE**: unit tests plus e2e scenario A. With the setting at its default (on), click, fold, and double-click work.
5. Note: the off switch is US3. Until it lands, ship nothing; mouse-on without a way to turn it off breaks the promise of FR-008.

### Incremental Delivery

1. Setup + Foundational → format 10 and the terminal request are in place.
2. US1 → click, fold, double-click (MVP).
3. US2 → wheel.
4. US3 → the off switch and restart persistence (release gate with US1 and US2).
5. US4 → keyboard and inertness guards.
6. US5 → agent passthrough end to end (attach and quit release tests run in Phase 2).
7. Polish → gates and requirement map.

### Parallel Team Strategy

After Phase 2, one developer takes the `src/ui/mod.rs` chain (T019 → T023 → T025 → T028 → T031 → T035 → T036). A second developer takes the other-file work (T037 before T023, T024/T027, T029/T030/T034, T032). `tests/tui_e2e.rs` tasks (T041 in Phase 2, then T022, T026, T033, T040) go to whoever is free, in that order.

---

## Notes

- [P] tasks = different files, no dependency on an unfinished task.
- [Story] label maps a task to its user story for traceability.
- Operator-only work (feel on real terminals, agent passthrough on a real terminal, macOS CI) is not a task (plan.md "Out of autonomous scope").
- Commit after each task or logical group.
- Avoid: vague tasks, same-file conflicts, and changing tmux's `mouse off` or any key binding.
