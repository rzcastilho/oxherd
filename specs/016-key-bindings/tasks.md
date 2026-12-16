---

description: "Task list for 016-key-bindings: Remappable Key Bindings"
---

# Tasks: Remappable Key Bindings

**Input**: Design documents from `/specs/016-key-bindings/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (`key-identity.md`, `key-bindings-screen.md`, `main-screen-keys.md`, `session-host-detach.md`, `state-store.md`), quickstart.md

**Tests**: INCLUDED. Constitution II requires tests written first and failing first. Each phase lists its tests before its implementation. Test names are the plan's proposals (quickstart.md §2 maps every FR, SC, and US scenario to a named check); a task may rename a test but MUST keep one named check per row of that table. The SC-008 regression guards (existing exact-text tests, the default rows of `every_rebound_action_acts_on_new_key_not_old`, and the version-10 "older file" checks of T011 and T013) pass on first run by design (plan Complexity Tracking); T051 proves each with a mutation check.

**Organization**: Tasks are grouped by user story. Phase 1 and Phase 2 come first and block every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5 (maps to spec.md user stories)
- Citations `data-model.md` `Entity.field` point to the canonical field definition (type, default, rule). The task adds no constraint beyond it unless it says so.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`. The only new file is `src/ui/bindings_screen.rs`; no new directory. Inline unit tests (`#[cfg(test)]`) live in the same file as the code under test, so a test task and its implementation task for one file are never `[P]` with each other. Tasks that edit `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/render.rs`, `src/ui/bindings_screen.rs`, or `tests/tui_e2e.rs` are never `[P]` with each other.

Gates (quickstart.md §1), run after each phase: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`.

No new crate, no `unsafe`, no `unwrap`/`expect`/`panic` in library code, no `cfg(target_os)`, no new tmux command (only the key argument of the existing `bind-key` chain changes), and no change under `src/workspace/`, `src/adapters/`, or `src/status/`. The tmux key name is written only in `src/session_host/config.rs`.

---

## Phase 1: Setup

**Purpose**: Confirm the baseline and register the new module.

- [X] T001 Run the gates of quickstart.md §1 on the unchanged branch and confirm they pass (baseline before any change). Nothing to edit.
- [X] T002 Register the new module in `src/ui/mod.rs` (`pub mod bindings_screen;`) and create `src/ui/bindings_screen.rs` with only a module doc comment, so later tasks edit a file that already exists. The crate must still build.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The key identity, the 15-action binding set held in `Settings`, saved-state format 11, and the compile-through of every reader of the old bindings. With default bindings, every behavior and text stays byte-identical (SC-008). Every story reads or writes these.

**⚠️ CRITICAL**: No user story starts until this phase is complete.

### Key identity and binding set (`src/ui/keys.rs`)

- [X] T003 Write failing unit tests in `src/ui/keys.rs` for `Key` per `contracts/key-identity.md` §1 to §4: `normalization_table` (every row of §1, including `Ctrl+4/5/6/7` folds, `BackTab`, `Shift+Space`, `Shift+Up` stays distinct, `x` ≠ `X`, releases/repeats/`F13`/`CapsLock`/`Modifier(_)` → `None`); `describe_parse_round_trip_over_the_vocabulary` (every named key × every modifier subset, ASCII printable × `{none, Ctrl, Alt, Ctrl+Alt}`); `parse_rejects_non_canonical_texts` (`Shift+X`, `Ctrl+A`, `Ctrl+5`, `Page Up`, `Return`, empty); `detach_set_table` (every class of §4, accepted and refused, enumerated); reserved keys `Key::CTRL_C` and `Key::ESC`.
- [X] T004 Implement `Key` in `src/ui/keys.rs`: rename `KeyChord` to `Key` in place (`data-model.md` `Key.code`, `Key.modifiers`) and add `Key::from_event`, `Key::describe`, `Key::parse`, `Key::is_detach_capable`, `Key::CTRL_C`, `Key::ESC` per research KB-03, KB-04, KB-11. No `cfg(`. Fix every `KeyChord` use in `src/` so the crate compiles. Depends on T003.
- [X] T005 Write failing unit tests in `src/ui/keys.rs` for the binding set per `data-model.md` and `contracts/main-screen-keys.md` §3: `Action::ALL` has 15 entries in row order with `index`, `row_name`, `stored_id`, `is_main_list` (false only for Detach); `defaults_are_the_fr009_table`; `Keys::describe` joins with ` / `; `KeyBindings::validate` rejects a key on two main-list actions, a Detach outside the Detach set, `Ctrl+c`, and `Esc`; `action_for` never returns Detach and matches through `Key::from_event` (`matching_uses_the_same_rule_as_capture`); `holder_of`, `with` (action holds exactly one key), `detach()`; `select_pair_is_arrows_only_with_both_defaults`; `summaries_follow_remapped_keys` (every browse state, `FinalOutput`, `OutputGone`, with Delete shown as `Remove` on project rows); `key_bindings_summaries_are_exact` (`↑↓ Select  Enter/Space Change  Esc Back` and `Press the new key  Esc Cancel`); `to_stored`/`from_stored` round trip. Rewrite `detach_key_is_ctrl_right_bracket_in_both_encodings` against the set (same keys and text asserted). Depends on T004.
- [X] T006 Implement in `src/ui/keys.rs` per research KB-02, KB-05, KB-12: `Action` gains `Help` and `Detach` with `ALL`, `index`, `row_name`, `stored_id`, `is_main_list`; `Keys` (`data-model.md` `Keys.first`, `Keys.second`); `KeyBindings { keys: [Keys; 15] }`, `Copy` (`data-model.md` `KeyBindings.keys`) with `Default`, `keys_of`, `first_key`, `detach`, `action_for`, `holder_of`, `with`, `validate`, `select_label`, `to_stored`, `from_stored`; `summary_for` reads every key from the set (including `↑↓ Select` rule and `<Delete> Delete`); `SummaryState` gains `KeyBindings` and `KeyBindingsCapture`. Keep every item that code outside `keys.rs` calls today (`summary_for`, `key_for`, `action_for`, `is_detach`, `DETACH_LABEL`) with its current signature and default behavior, so the crate and every test target still compile and pass after this task; `is_detach` and `DETACH_LABEL` are removed in T017, after T015 and T016 remove their last callers. Existing exact-text tests stay unchanged and green except those listed in T005. Depends on T005.

### Setting and saved-state format 11

- [X] T007 [P] Write a failing unit test in `src/settings.rs`: `Settings::default().key_bindings == KeyBindings::default()` and the other six fields keep their defaults (`data-model.md` `Settings.key_bindings`). Depends on T006.
- [X] T008 Add `key_bindings: KeyBindings` to `Settings` in `src/settings.rs` (`data-model.md` `Settings.key_bindings`; default `KeyBindings::default()`; `Settings` stays `Copy`, `PartialEq`, `Eq`). Fix every `Settings { .. }` construction site in `src/` and `tests/` so the crate compiles (use `..Settings::default()` where bindings do not matter). Depends on T007.
- [X] T009 [P] Write failing unit tests in `src/store/mod.rs` for format 11 per `contracts/state-store.md` §1 to §3 (`data-model.md` `StoredSettings.key_bindings`): `default_text_is_version_11`; byte-stable round trip with a remapped Stop; `version_10_loads_with_default_bindings_and_is_not_rewritten`; `version_9_and_3_to_8_load_with_default_bindings`; versions 1 and 2 load with defaults; `version_11_requires_key_bindings` (``missing field `key_bindings` ``); `damaged_key_bindings_table` (one case per rule 2 to 9 of §3 with its exact reason text); `newer_than_11_is_left_untouched`. Depends on T006.
- [X] T010 Implement format 11 in `src/store/mod.rs` per research KB-14: `CURRENT_VERSION = 11`; `StoredSettings.key_bindings: BTreeMap<String, Vec<String>>` required in version 11 (`data-model.md` `StoredSettings.key_bindings`, validated in `SavedState::validate` by `KeyBindings::from_stored` and the nine rules of `contracts/state-store.md` §3); `insert_new_setting_defaults` also inserts `key_bindings` for versions 3 to 8; version 9 inserts `mouse_enabled` and `key_bindings`; a new version-10 arm inserts `key_bindings` only and still reports any missing or mistyped version-10 field; conversion to and from `Settings`. Update the changed checks in this file: `DEFAULT_TEXT`, the written-version assertions `10` → `11`, the newer fixtures `{"version":11}` → `{"version":12}` and `supported: 10` → `11`, and the settings literals that gain the `key_bindings` object. Depends on T008, T009, T011, T012, T013.
- [X] T011 [P] Write failing tests in `tests/state_store.rs` per `contracts/state-store.md` §2 to §4: format-11 round trip with a non-default set; version 10 with all fields loads with default bindings and is not rewritten; version 11 without `key_bindings` is damaged; one damaged case (two actions on one key); newer fixture `{"version":11}` → `{"version":12}` with `supported: 10` → `11` (changed check). Write it before T010 and run it to confirm it fails (the store still writes and supports version 10). Depends on T008, T009.
- [X] T012 [P] Write the changed checks in `src/launch.rs` tests as failing tests: the default state text (version 11 with the default `key_bindings` object), the written-version assertions `10` → `11`, and the newer-version fixture `{"version":11}` → `{"version":12}` with `supported: 10` → `11`. Write them before T010 and run them to confirm they fail (the store still writes and supports version 10). Depends on T008, T009.
- [X] T013 [P] Write the changed checks in `tests/tui_e2e.rs` as failing tests: rename `the_state_file_exists_with_version_10_before_quitting` to `…_version_11_…` and assert version 11; version-10 fixtures that were "current" become "older" files (they load with default bindings and are not rewritten). Write them before T010 and run them to confirm the version-11 assertion fails (the store still writes version 10); the "older file" checks are regression guards (plan Complexity Tracking, proved in T051). Depends on T008, T009.

### Compile-through of the old readers (defaults keep every text and behavior)

- [X] T014 Write failing tests in `src/ui/mod.rs`: `every_rebound_action_acts_on_new_key_not_old` (one row per main-list action: set the binding through `app.settings.key_bindings.with(action, key)`, assert the new key acts and the old key does nothing; the default rows are SC-008 guards), `help_key_does_nothing` (dismisses notices, nothing else, KB-18), `final_output_delete_and_detach_follow_bindings`, `shared_delete_and_detach_key_leaves_output_gone` (Detach wins, KB-13). Existing tests that read `app.bindings` now read `app.settings.key_bindings`. Depends on T008.
- [X] T015 Implement in `src/ui/mod.rs` per research KB-05, KB-13, KB-18: remove `App.bindings`; every reader uses `app.settings.key_bindings`; Browse dispatch uses `action_for` (`Help` dispatches to nothing); `Mode::FinalOutput` leaves on the Detach key first and starts the delete on a Delete key only in the "no longer available" view and only when it is not the Detach key (`contracts/main-screen-keys.md` §2); drop the `is_detach` import. Depends on T014.
- [X] T016 [P] Write failing test and implement in `src/ui/render.rs` (`contracts/main-screen-keys.md` §4): `final_output_texts_name_current_delete_and_detach` (empty view `Press <Detach> to go back.`, gone view `Press <Delete> to delete it, or <Detach> to go back.`, with a remapped set; the default texts are byte-identical to today's); `render_final_output` reads both keys from the set and the `DETACH_LABEL` import is removed. Depends on T006.
- [X] T017 Write failing test and implement in `src/session_host/config.rs`: `hint_text_names_the_detach_key` — `hint_text(session, project, detach: Key)` writes `<Key::describe(detach)> Detach  <session> · <project>` then `escape_hint` as today (`Ctrl+\` and `Alt+#` → `##`); the default output equals the former text. Fix the callers in `src/ui/mod.rs` to pass `app.settings.key_bindings.detach()` (make this edit in T015's file only after T015 is complete). Then remove `is_detach` and `DETACH_LABEL` from `src/ui/keys.rs` (no caller is left after T015, T016, and this task). Depends on T006, T015, T016.
- [X] T018 [P] Add key-press helpers to `src/ui/testing.rs` (harness only; `key_with(code, modifiers)` and `char_key(c)` if no equivalent already exists) used by the capture tests of US1 and US2. Depends on T006.

**Checkpoint**: The crate builds, every existing test passes with default bindings, and the gates pass. Saved state is format 11. User stories can start.

---

## Phase 3: User Story 1 - Move an action to another key and use it at once (Priority: P1) 🎯 MVP

**Goal**: Settings has a seventh item, `Key bindings`. The user selects an action, presses a free key, and the binding is in force, shown in the hint line, saved, and kept after restart. A failed save changes nothing.

**Independent Test**: With a `TestBackend` and a temporary state file, open Settings → Key bindings, select Stop, press `x`; assert the row, the hint line, that `x` stops and `S` does nothing, and the saved file. Start a new manager on the same file and assert `x` is still Stop.

### Tests for User Story 1 ⚠️ write first, they must fail

- [X] T019 [P] [US1] Write failing tests in `src/ui/bindings_screen.rs` per `contracts/key-bindings-screen.md` §3, §4 (rows C1, C2, C5, C7): `rows_are_the_fifteen_actions_then_reset` (`data-model.md` `BindingsView.selected`: 16 rows, starts on Move up), `selection_starts_on_move_up_and_stops_at_ends`, `other_keys_do_nothing_outside_a_capture` (`k`, `j`, `q`, a remapped main-list key, modified keys), `enter_and_space_start_a_capture_with_a_five_second_deadline` (`data-model.md` `Capture.deadline`), `ignored_keys_keep_the_capture_and_deadline` (C1: modifier alone, `F13`, release, repeat), `esc_and_ctrl_bracket_cancel_silently` (C2), `own_key_is_accepted_without_change` (C5, including `k` on `Up / k` keeps both), outcome C7 (`SettingsKey::Change` with exactly one key), `remap_replaces_both_default_keys_of_move_up`, `every_press_clears_a_shown_message`.
- [X] T020 [P] [US1] Write failing tests in `src/ui/settings_screen.rs`: `all_has_seven_items_with_key_bindings_last` (label `Key bindings`, saved name `key bindings`, empty value), `enter_and_space_open_key_bindings` (`data-model.md` `SettingsView.bindings` is `Some`), `esc_in_key_bindings_returns_with_it_selected`, other Settings keys unchanged. Update the six-item assertions to seven (changed check). Depends on T006.
- [X] T021 [P] [US1] Write failing tests in `src/ui/render.rs`: `key_bindings_section_snapshot_80x24` (layout of `contracts/key-bindings-screen.md` §2, rows padded to 22 columns, `Reset to defaults` has no key column, summary `↑↓ Select  Enter/Space Change  Esc Back`), `capture_shows_press_a_key` (`press a key…` and `Press the new key  Esc Cancel`), `key_bindings_scrolls_with_selection_in_view` (80×10 and 80×24), `resize_keeps_selection_and_capture`; the Settings snapshots gain the `Key bindings` line (changed check). Depends on T006.
- [X] T022 [P] [US1] Write failing tests in `src/ui/mod.rs`: `remap_stop_to_x_is_saved_and_in_force` (row, hint line `x Stop` not `S Stop`, `x` starts the stop confirmation, `S` does nothing, saved set holds `x`), `remap_save_failure_keeps_old_binding_and_shows_message` (failing sink; the row and hint line still show the old key; exact M-KB-SAVE text with the OS lines as `setting_save_failed`), `mouse_and_paste_do_nothing_in_key_bindings` (also during a capture, without ending it), `statuses_update_and_bell_rings_during_capture` (FR-016), `section_never_calls_the_host_or_workspace` (recording gateways). Depends on T015, T018.
- [X] T023 [P] [US1] Write failing tests in `tests/settings.rs`: `remapped_stop_survives_restart` (change Stop, quit, start a new manager on the same file, `x` is still Stop); Settings has seven items (changed check). Depends on T010.
- [X] T024 [US1] Add scenario A of quickstart.md §3 to `tests/tui_e2e.rs` (remap Stop to `x`, hint line, `S` inert, `x` confirms, `"version": 11` and `"stop": ["x"]` in `state.json`, restart keeps it). Depends on T013.
- [X] T025 [US1] Write `remapped_key_feedback_within_100_milliseconds_with_10_sessions` in `tests/budgets.rs` (SC-001, SC-010): with 10 sessions a capture outcome plus redraw stays within the 100 ms key-feedback budget. Depends on T010.

### Implementation for User Story 1

- [X] T026 [US1] Implement the section in `src/ui/bindings_screen.rs` per research KB-06, KB-07, KB-08: `BindingsRow` (`Action(Action)` ×15 then `Reset`, `ALL` of 16), `BindingsView { selected, capture, message }` (`data-model.md` `BindingsView.selected`, `BindingsView.capture`, `BindingsView.message`), `Capture { action, deadline }` (`data-model.md` `Capture.action`, `Capture.deadline`), `CAPTURE_LIMIT = 5 s`, `BindingsView::key(&KeyEvent, now, &Settings) -> SettingsKey`, `deadline()`; outside a capture the keys of `contracts/key-bindings-screen.md` §3; during a capture outcomes C1, C2, C5, C7 (the refusal rows C3, C4, C6, timeout, and clear attempts arrive in US2; Reset arrives in US3, so Enter/Space on the Reset row does nothing for now). Depends on T019.
- [X] T027 [US1] Implement in `src/ui/settings_screen.rs`: `SettingsItem::KeyBindings` as the seventh and last item (`label()` `Key bindings`, `saved_name()` `key bindings`, empty `value_text`); `SettingsView.bindings: Option<BindingsView>` (`data-model.md` `SettingsView.bindings`); Enter/Space on the item opens the section with `selected == KeyBindings`; while open every key goes to the section; Esc outside a capture closes it. Depends on T020, T026.
- [X] T028 [US1] Implement the section drawing in `src/ui/render.rs` per research KB-17: header and blank line (height ≥ 3), marker, name padded to 22 columns, keys joined by ` / `, `press a key…` on the selected row during a capture, scrolling with the same `first` rule as `render_settings`, summary state `KeyBindings` or `KeyBindingsCapture`; Settings shows the new item. Depends on T021, T027.
- [X] T029 [US1] Wire the section in `src/ui/mod.rs`: `handle_settings_key` commits `SettingsKey::Change` through the existing `commit_settings` (saves first, applies only when the write committed, FR-013); on a failed save with `selected == KeyBindings` push `Notice::key_bindings_save_failed` (M-KB-SAVE, the form of `setting_save_failed` naming key bindings); mouse and paste stay inert in `Mode::Settings`; the section never touches a session. Depends on T022, T027, T028.

**Checkpoint**: US1 works alone. A remap is saved, shown in the hint line, acts on the new key, survives restart, and a failed save changes nothing. T023, T024, and T025 pass.

---

## Phase 4: User Story 2 - Unusable keys are refused, with a reason (Priority: P1)

**Goal**: A key used by another action, a reserved key, a key the agent needs for Detach, a clear attempt, and a silent terminal are each refused or ended with an exact message, and the binding stays.

**Independent Test**: With a `TestBackend` and `FakeTimer`, feed each case and assert the message text, that the binding is unchanged, and that nothing was saved. Advance the clock past 5 seconds with no key and assert the timeout message.

### Tests for User Story 2 ⚠️ write first, they must fail

- [X] T030 [US2] Write failing tests in `src/ui/bindings_screen.rs` (exact texts of `contracts/key-bindings-screen.md` §5, plain without back-quotes): `conflict_names_the_holder_and_changes_nothing` (`X is used by Delete. Stop keeps S. Choose another key, or give Delete a different key first.`), `every_pair_of_main_list_actions_conflicts` (the 15×14 table: each main-list action against every other), `ctrl_c_in_capture_is_reserved` (M-KB-RESERVED, capture ends), `detach_refuses_agent_keys_with_message` (every refused class of `contracts/key-identity.md` §4, M-KB-DETACH), `detach_may_share_a_main_list_key`, `detach_accepts_ctrl_backslash_alt_d_f5`, `clear_attempts_are_refused_for_every_action` (Backspace and Del × 15 rows, exact M-KB-CLEAR; nothing on the Reset row), `backspace_and_del_can_be_bound_during_capture`, `timeout_message_names_the_action_and_old_key` through `expire(now, &Settings)` (M-KB-TIMEOUT), `a_new_capture_starts_after_any_outcome`, `no_key_sequence_unbinds_an_action` (fixed seed, seeded random sequences over the section's keys, `KeyBindings::validate` after each step, `Quit` and `Detach` always keep a key).
- [X] T031 [US2] Write failing tests in `src/ui/mod.rs` with `FakeTimer`, `MemorySink`, and a failing sink: `conflict_writes_nothing` (recording sink sees no write), `ctrl_c_in_capture_does_not_quit`, `ctrl_c_outside_capture_does_nothing_in_section`, `capture_times_out_at_five_seconds`, `capture_open_at_4999_ms`, `ignored_events_do_not_extend_the_deadline`, `next_wake_includes_the_capture_deadline`. Depends on T029, T030 (same-file sequencing with T022).
- [X] T032 [P] [US2] Write a failing test in `src/ui/render.rs`: `section_message_is_drawn_wrapped_under_the_rows` (`contracts/key-bindings-screen.md` §2; also at 80×10 with the selected row in view). Depends on T028.

### Implementation for User Story 2

- [X] T033 [US2] Extend `src/ui/bindings_screen.rs` with the refusal outcomes C3, C4, C6 and the five messages M-KB-CONFLICT, M-KB-TIMEOUT, M-KB-RESERVED, M-KB-CLEAR, M-KB-DETACH (research KB-08, KB-15), the clear attempt on every action row (Backspace/Del outside a capture, nothing on the Reset row), `BindingsView::expire(now, &Settings)` ending an expired capture with M-KB-TIMEOUT, and the Detach check against `Key::is_detach_capable` only (`data-model.md` `KeyBindings.keys`: Detach is not checked against main-list keys). Outcome order is exactly `contracts/key-bindings-screen.md` §4. Depends on T030.
- [X] T034 [US2] Implement in `src/ui/render.rs`: draw `BindingsView.message` wrapped under the rows, kept inside the area at 80×24 and smaller. Depends on T032, T033.
- [X] T035 [US2] Implement in `src/ui/mod.rs` per research KB-07, KB-08: in `Mode::Settings` route `Ctrl+C` to the section (it never quits there; reserved only during a capture); `next_wake` also returns the time left to an open capture's deadline; `tick` calls `expire` before its live-work early return and redraws. Depends on T031, T033, T034.

**Checkpoint**: US1 and US2 work. No sequence of keys leaves an action unbound or puts one key on two main-list actions, and a silent terminal ends with an explanation within 5 seconds.

---

## Phase 5: User Story 3 - Reset every binding to the defaults (Priority: P2)

**Goal**: `Reset to defaults` restores all 15 actions, including Detach, with no confirmation, and saves the result.

**Independent Test**: Remap several actions and Detach, run the reset, and assert every key equals the FR-009 default, the hint line equals the first-run hint line, and the saved file holds the defaults.

### Tests for User Story 3 ⚠️ write first, they must fail

- [X] T036 [P] [US3] Write failing tests in `src/ui/bindings_screen.rs`: `reset_row_changes_to_defaults_with_no_message` (Enter and Space produce `SettingsKey::Change` of defaults), `reset_on_defaults_changes_nothing` (no `Change`, no message), `backspace_and_del_on_reset_do_nothing`, `first_run_shows_every_default_key` (the rows show the FR-009 table). Depends on T033.
- [X] T037 [US3] Write failing tests in `src/ui/mod.rs`: `reset_restores_every_default_and_the_first_run_hint_line` (SC-004: remap several actions and Detach, reset, assert every action and the hint line equal a first-run app), `reset_on_defaults_writes_nothing` (recording sink; a version-10 file stays unrewritten), `reset_save_failure_keeps_bindings` (exact M-KB-SAVE, previous bindings on screen and in force). Depends on T035, T036.

### Implementation for User Story 3

- [X] T038 [US3] Implement Reset in `src/ui/bindings_screen.rs` per research KB-16: Enter or Space on `Reset` returns `SettingsKey::Change` with `KeyBindings::default()` (`data-model.md` `Settings.key_bindings`) only when it differs from the current set; no message; no confirmation. Depends on T036.
- [X] T039 [US3] Confirm in `src/ui/mod.rs` that the Reset change goes through the same `commit_settings` path and M-KB-SAVE as a remap (T029); change the code only where T037 shows a gap. Depends on T037, T038.

**Checkpoint**: US1 to US3 work. The reset restores the first-run keys and hint line and writes nothing when already at the defaults.

---

## Phase 6: User Story 4 - Choose the key that leaves a session (Priority: P2)

**Goal**: The Detach key reaches every session at its next attach: the new key detaches, the old key reaches the agent, and the status line names the new key. No session is restarted and nothing runs while in Settings.

**Independent Test**: Rebind Detach, attach to a recording fake agent, send the new key and the old key, assert the new key detaches, the old key reaches the agent, and the status line names the new key. The tmux chain is also checked against a private throwaway server.

### Tests for User Story 4 ⚠️ write first, they must fail

- [X] T040 [US4] Write failing unit tests in `src/session_host/config.rs` per `contracts/session-host-detach.md` §1, §2, §4: `host_config_default_equals_the_former_chain` (word for word equal to the current `HOST_CONFIG`), `host_config_binds_only_the_given_key` (for a sample of each class D1, D1′, D2, D3: every table is still bound then cleared and the last `bind-key` names the mapped key), `tmux_key_name_is_some_exactly_for_the_detach_set` (enumerated, `None` for every refused class), `tmux_key_name_escapes_a_trailing_semicolon` (`M-;` → `M-\;`). Update the existing `HOST_CONFIG` tests to call `host_config(default)` (changed check). Depends on T006.
- [X] T041 [P] [US4] Write failing tests in `src/session_host/mod.rs` and `src/session_host/fake.rs`: `create_args_use_the_given_detach_key`, `attach_args_use_the_given_detach_key`, and the fake gateway records the `detach` key of every create and attach (`data-model.md` `CreateRequest.detach`). Update `create`/`attach` call sites in the existing tests to pass the Detach argument (changed check). Depends on T006.
- [X] T042 [US4] Write a failing test in `src/ui/mod.rs`: `attach_and_create_pass_the_current_detach_key` (recording gateway; remap Detach, then attach, create, and attach to an unassigned session, and assert each call carries the current key). Depends on T035 (same-file sequencing), T041.
- [X] T043 [P] [US4] Write `every_detach_key_binds_on_a_private_host` in `tests/sessions.rs` (private socket, removed on drop): for every key of the Detach set, apply `host_config(k)` to a throwaway server and assert `list-keys -T root` lists exactly one binding, `detach-client`, on that key. A failing class is removed from the Detach set in `src/ui/keys.rs` and `contracts/key-identity.md` §4 (the set only shrinks, research KB-11). Write it before T045 and run it to confirm it fails (`host_config(k)` does not exist yet). Depends on T040, T041.
- [X] T044 [US4] Add scenario B of quickstart.md §3 to `tests/tui_e2e.rs` as `remapped_detach_detaches_and_the_old_key_reaches_the_agent`: a version-11 state file with `"detach": ["Ctrl+\\"]` and a recording fake agent; status line `Ctrl+\ Detach  session-1 · api`; `C-]` reaches the agent (byte `0x1D`) and the user stays attached; `C-\` returns to the list with `session-1` selected within `ATTACH_BUDGET`. Repeat with `M-d` and `F5` for one attach each. Shared key (spec US4 AS4): a version-11 state file with `"stop": ["F5"]` and `"detach": ["F5"]`; attach with Enter, send `F5`: the list is back with `session-1` selected within `ATTACH_BUDGET`, and no stop confirmation appears. Write it before T045 and T047 and run it to confirm it fails (the host still binds `C-]`). Depends on T013, T024 (same-file sequencing).

### Implementation for User Story 4

- [X] T045 [US4] Implement in `src/session_host/config.rs` per research KB-09: `host_config(detach: Key) -> Vec<String>` replaces `HOST_CONFIG` (same words, same order, every `C-]` replaced by the mapped name, passed through `escape_arg`); `tmux_key_name(Key) -> Option<String>` per `contracts/session-host-detach.md` §2, the only place that writes a tmux key name. Depends on T040, T043, T044.
- [X] T046 [US4] Implement in `src/session_host/mod.rs` and `src/session_host/fake.rs`: `CreateRequest.detach: Key` (`data-model.md` `CreateRequest.detach`); `SessionGateway::attach(&self, handle, hint, detach: Key)`; the three chain sites (`create_args`, `attach`, and the unassigned create at the third `HOST_CONFIG` use) call `host_config(detach)`; `FakeGateway` records the key. Depends on T041, T045.
- [X] T047 [US4] Pass `app.settings.key_bindings.detach()` in `src/ui/mod.rs` at every create and attach call site (`perform`, `perform_unassigned`, session creation). Fix the attach/create call sites in `tests/common/mod.rs` and `tests/exited_output.rs`, `tests/sessions.rs`, and `tests/tui_e2e.rs` helpers (harness only; asserted keys and texts unchanged). Depends on T042, T044, T046.

**Checkpoint**: US4 works. The remapped Detach acts at the next attach, the old key reaches the agent, and `attach_sends_every_key_but_detach_and_returns` stays green.

---

## Phase 7: User Story 5 - Every message names the keys that are in force (Priority: P2)

**Goal**: Every visible text that names a remappable key shows the key in force. Forms, text entries, confirmations, and Settings keep their fixed keys.

**Independent Test**: Remap Settings, New session, Attach, Delete, and Detach; trigger every message and state that names a key; assert the new key appears and the old key does not.

### Tests for User Story 5 ⚠️ write first, they must fail

- [X] T048 [US5] Write failing tests in `src/ui/mod.rs`: `limit_message_names_the_settings_key` (M-S-LIMIT), `no_tool_message_names_the_new_session_key` (M-S-NO-TOOL), `ended_and_delete_failed_messages_name_the_delete_key` (M-S-ENDED, M-S-SAVE-DELETE), `workspace_auto_remains_names_the_delete_key` (M-W-AUTO-REMAINS), `exited_message_names_attach_and_delete_keys` (M-S-EXITED), `remapped_keys_do_nothing_in_forms_inputs_confirmations` (`y`, `n`, `p`, `k`, `d`, Enter, Tab, Space, Esc, `Ctrl+J` keep their fixed meanings in forms, text inputs, confirmations, the Quick prompt, and Settings; FR-012), `no_visible_text_names_a_removed_key` (SC-009: remap Settings, New session, Attach, Delete, Detach; render every state and message of `contracts/main-screen-keys.md` §3 and §4; assert the new keys appear and the old keys do not). Depends on T047 (same-file sequencing).

### Implementation for User Story 5

- [X] T049 [US5] Implement in `src/ui/mod.rs` per research KB-10: `limit_line` (Settings key), `Notice::no_tool` (New session key), `Notice::session_ended`, `Notice::delete_failed`, and `Notice::workspace_auto_remains` (Delete key) take the key in force through `Key::describe` of the first key; every call site passes `app.settings.key_bindings`. With the default bindings each text is byte-identical to today's (SC-008). The new-session hint in `src/ui/render.rs` already reads the set; confirm and leave it. Depends on T048.
- [X] T050 [P] [US5] Grep `src/` for any remaining literal that names a remappable key (`"press s"`, `"press n"`, `"press X"`, `Press X`, `Ctrl+]`, `DETACH_LABEL`) outside tests, fixtures, and default tables; fix each in the file where it lives using the set. Depends on T049.

**Checkpoint**: All five stories work. SC-009 is proved by `no_visible_text_names_a_removed_key`.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Gates, regression proof, and the fences.

- [X] T051 Run the mutation checks for the SC-008 regression guards (plan Complexity Tracking): for each guard (the existing exact summary and message tests in `keys.rs`, `render.rs`, `mod.rs`, `tests/exited_output.rs`, `tests/settings.rs`, `tests/tui_e2e.rs`, the default rows of `every_rebound_action_acts_on_new_key_not_old`, and the version-10 "older file" checks of `tests/state_store.rs` and `tests/tui_e2e.rs`), break the rule locally (for example change one default key or one summary word), confirm the test fails, then restore it. Leave no edit behind (`git diff` shows only the intended changes). Depends on T050.
- [X] T052 [P] Confirm the unchanged checks stay green without edits other than the changed checks in plan.md: `bindings_are_identical_on_both_platforms`, `attach_sends_every_key_but_detach_and_returns`, the existing `Ctrl+C` tests, `tests/architecture.rs` (`dependencies_are_exactly_the_planned_set`, `tmux_is_named_only_under_session_host`, `no_network_code_in_src`). No edit unless one fails. Depends on T050.
- [X] T053 [P] Add `tests/architecture.rs` assertion only if it does not already cover it: no `cfg(target_os` and no `unsafe` in `src/ui/keys.rs` and `src/ui/bindings_screen.rs`, and no tmux key name outside `src/session_host/config.rs`. Skip if the existing tests already fail on these. Depends on T050.
- [X] T054 Run the four mandatory gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) and fix every failure. Depends on T051, T052, T053.
- [X] T055 Run the residue check of quickstart.md §1 (no `tmux -L oxherd-t` server, no `oxherd` server with a `TMUX_TMPDIR=/tmp/oxherd-` environment left after the run) and confirm no file outside the temporary directories changed (`git status`). Depends on T054.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies.
- **Foundational (Phase 2)**: depends on Setup; BLOCKS all user stories.
- **User Stories (Phase 3 to 7)**: all depend on Foundational.
  - US1 builds the section and the capture. US2 and US3 extend `src/ui/bindings_screen.rs` and the `src/ui/mod.rs` wiring that US1 adds, so they follow US1.
  - US4 depends only on Foundational (host chain, plumbing) and on the capture only through T044's state file, but it starts after US3 (T039) and runs T040 to T047 with no task of another story in between: T040, T041, and T043 call `host_config` and the new `create`/`attach` signatures, so the test targets do not compile (their red state) until T045 and T046 land, and no other story's red/green is observable meanwhile.
  - US5 depends on Foundational; its `src/ui/mod.rs` tasks follow T047.
- **Polish (Phase 8)**: depends on all stories.

### Within Phase 2

- T003 → T004 → T005 → T006 (all `src/ui/keys.rs`).
- T006 → T007 → T008 (settings), T006 → T009 → T010 (store, also needs T008).
- T008, T009 → T011, T012, T013 → T010 (tests written and failing before the store change; T011, T012, T013 in parallel, different files).
- T008 → T014 → T015 (`src/ui/mod.rs`); T015 → T017.
- T016, T018 depend only on T006.

### Within Each User Story

- Tests are written first and must fail.
- `src/ui/bindings_screen.rs` before `src/ui/settings_screen.rs` before `src/ui/render.rs` before `src/ui/mod.rs`.
- Core before integration.

### Parallel Opportunities

- After T006: T007, T009, T016, T018 (different files).
- After T008 and T009: T011, T012, T013.
- US1 tests T019, T020, T021, T022, T023 (different files).
- US4 tests T040 and T041 run in parallel after T039; T043 and T044 are written and seen failing before T045.

---

## Parallel Example: User Story 1

```bash
# Launch the US1 tests together (different files):
Task: "T019 bindings_screen tests in src/ui/bindings_screen.rs"
Task: "T020 seven-item tests in src/ui/settings_screen.rs"
Task: "T021 section snapshots in src/ui/render.rs"
Task: "T023 remapped_stop_survives_restart in tests/settings.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 and User Story 2)

1. Phase 1 Setup, then Phase 2 Foundational (key identity, binding set, format 11, compile-through).
2. Phase 3 US1: remap, hint line, save, restart.
3. Phase 4 US2: conflict, reserved key, Detach guard, clear attempts, timeout. US1 alone lets a user bind any key, including a key held by another action, only until US2 lands, so ship US1 and US2 together (both are P1).
4. **STOP and VALIDATE**: US1 and US2 independent tests, then the gates.

### Incremental Delivery

1. Setup + Foundational → defaults identical, format 11.
2. US1 + US2 → remapping with safe refusals (MVP).
3. US3 → reset.
4. US4 → Detach through the session host.
5. US5 → every message names the key in force.
6. Polish → mutation checks and the gates.

### Out of autonomous scope (not tasks)

Real-terminal key delivery on physical macOS and Linux terminals, the feel of the 5-second capture limit, and confirming the macOS CI job (plan "Out of autonomous scope").

---

## Notes

- [P] tasks = different files, no dependencies.
- [Story] label maps a task to its user story for traceability.
- Commit after each task or logical group.
- With default bindings no text or behavior may change (SC-008); the existing exact-text tests are the proof.
- Avoid: a second copy of the bindings (`App.bindings` is removed), a tmux key name outside `src/session_host/config.rs`, any new crate.
