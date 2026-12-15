---

description: "Task list for State Recovery and Unassigned Sessions (feature 008)"
---

# Tasks: State Recovery and Unassigned Sessions

**Input**: Design documents from `/specs/008-state-recovery-and-unassigned/`

**Prerequisites**: plan.md, spec.md, research.md (R-01 to R-18), data-model.md, contracts/ (session-host, recovery, main-screen), quickstart.md

**Tests**: Included. The constitution (II, Test-First) requires tests before or with code, and quickstart.md §2 fixes the test names. Each test task below must be written first and seen to fail before its implementation task.

**Organization**: Tasks are grouped by user story so each story can be implemented and tested on its own.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 to US5, from spec.md
- Paths are relative to the repository root. Single Rust package: library in `src/`, integration tests in `tests/`.

## Conventions

- `data-model.md` is the canonical source for every field and invariant. Tasks cite it as ``data-model.md `Entity.field` `` and do not restate it.
- Test names are the ones in quickstart.md §2. Unit tests are `#[cfg(test)]` in the named file. "Real tmux" tests use `TempEnv`, `HostGuard`, and `TmuxTestServer`, wait with `wait_until`, and never use fixed sleeps.
- Code rules for every task: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new `cfg(target_os)`; tmux is named only under `src/session_host/`; no new crate; `state.json` stays at format version 7 (R-17).
- `src/ui/mod.rs` is one file. Tasks that edit it are never marked [P] against each other.

---

## Phase 1: Setup

**Purpose**: Confirm the baseline and fix the shared test helper that launch-always-queries (R-06) would break.

- [X] T001 Run the four gates from quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) on the unchanged branch and confirm all exit 0, so later failures are attributable to this feature
- [X] T002 Change `TempEnv::fake_tmux_ok` in `tests/common/mod.rs` to print the `tmux 3.x` version line only for `-V` and print nothing (exit 0) for every other command, which reads as an empty listing (R-06). Then fix every test in `tests/launch_cli.rs`, `tests/tui_e2e.rs`, `tests/live_status.rs`, `tests/sessions.rs`, and the launch tests in `src/launch.rs` that count or match fake-tmux log lines, so they expect the one extra `list-panes` line at launch

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The host-side changes (empty server stays up, activity field, empty-server answer, listed handles) and the pure Unassigned model. Every story depends on these.

**CRITICAL**: No user story work starts until this phase is complete.

- [X] T003 [P] In `src/session_host/config.rs`, add the failing unit test `host_config_keeps_empty_server`, then add `"set-option", "-s", "exit-empty", "off", ";"` to `HOST_CONFIG` right after the `remain-on-exit` entry, keeping the order of the other entries (contracts/session-host.md §1, R-01)
- [X] T004 In `src/session_host/mod.rs`, add `PaneInfo.activity: Option<u64>` per ``data-model.md `PaneInfo.activity` `` and `Handle::listed(name: &str) -> Handle` per ``data-model.md `Handle` `` (`Handle::of` unchanged), fix every existing `PaneInfo` construction site, and update the exact-argv create test to include the `exit-empty` entry from T003 (depends on T003)
- [X] T005 In `src/session_host/listing.rs`, add the failing unit tests `activity_is_parsed`, `bad_activity_is_none`, `name_with_tab_is_read_whole`, and `no_current_target_is_an_empty_listing` (contracts/session-host.md §2 and §3) (depends on T004)
- [X] T006 In `src/session_host/listing.rs`, make T005 pass: append `#{window_activity}` to `LIST_FORMAT`; make `parse_panes` read lines with `rsplitn(4, '\t')` with `pid` and `dead` strict and `activity` advisory (``data-model.md `PaneInfo.activity` ``); make `interpret` return `Liveness::Listing(empty)` for a non-zero exit whose stderr starts with `no current target`, checked after the existing `NO_SERVER_PREFIXES` (R-02, R-03) (depends on T005)
- [X] T007 [P] In `src/session_host/fake.rs`, add `fake::listing_named(&[(&str, u32, bool, Option<u64>)])` for arbitrary names and activity times, and make `fake::listing` set `activity: None` (contracts/session-host.md §4) (depends on T004)
- [X] T008 [P] In `src/sessions/unassigned.rs` (new) and `src/sessions/mod.rs` (declare `unassigned`), add the failing unit tests `natural_order_sorts_digit_runs_numerically`, `a_record_of_any_status_claims_its_handle`, `ended_row_stays_exited_until_deleted`, `no_server_marks_every_row_exited`, `unknown_changes_nothing`, `exited_name_running_again_is_a_new_row`, `display_host_name_replaces_control_and_format_chars`, and `unassigned_since_is_discovery_time`, using `fake::listing_named` for scripted `Liveness` values (R-05, R-14, C-3, C-9, C-14) (depends on T004, T007)
- [X] T009 In `src/sessions/unassigned.rs`, make T008 pass: `UnassignedSession` and `UnassignedList` with the fields, invariants, and operations (`observed`, `holds`, `get`, `with_exited`, `without`, `any_live`, `rows`) of ``data-model.md `UnassignedSession.handle` ``, ``data-model.md `UnassignedSession.pid` ``, ``data-model.md `UnassignedSession.status` ``, ``data-model.md `UnassignedSession.since` ``, and ``data-model.md `UnassignedList.rows` ``; plus `natural_cmp` and `display_host_name` per data-model.md §4 and the R-14 character set. The module only reads `Liveness`, `PaneInfo`, and `Handle` and runs nothing (contracts/session-host.md §6) (depends on T008)
- [X] T010 [P] In `src/ui/testing.rs`, add helpers for scripting named listings and building an `App` with Unassigned rows, for use by the UI tests of all stories (depends on T007, T009)
- [X] T011 [P] Create `tests/state_recovery.rs` with the real-tmux tests `empty_private_host_lists_empty` (the private host stays up after its last agent exits, `list-sessions` exits 0, and `list-panes -a` reads as an empty listing) and `window_activity_tracks_last_output` (quickstart §3 scenario 7), each owning and killing its server on drop (depends on T003, T006)

**Checkpoint**: The host reports activity and empty servers correctly, and `UnassignedList::observed` is unit-tested. User stories can start.

---

## Phase 3: User Story 1 - Never lose a running agent after damaged saved state (Priority: P1) 🎯 MVP

**Goal**: After damaged saved state, launch opens with defaults, keeps the damaged copy, shows one notice, and lists every running unmatched session in an Unassigned group.

**Independent Test**: With a fake host holding two running sessions and a `state.json` of `not json`, launch and assert: the damaged file is preserved byte for byte, defaults loaded, one notice names the copy, the list shows an Unassigned group with exactly the two sessions, and the fake sessions received no input and were not ended (quickstart §3 scenario 1).

### Tests for User Story 1 (write first, confirm they fail)

- [X] T012 [P] [US1] In `src/launch.rs`, add the unit tests `launch_lists_running_unmatched_sessions`, `newer_state_lists_no_unassigned` (C-2), and `recorded_and_unmatched_shown_once_each`. Extend the existing missing-host test to assert a damaged file is byte-identical, and add the "no group" assertion to `ended_sessions_of_every_live_status_become_exited_since_launch_time` (contracts/recovery.md §1)
- [X] T013 [P] [US1] In `src/store/mod.rs`, add the unit test `a_failed_rename_leaves_the_file_unchanged`, which passes a failing rename through the new private seam `load_or_create_with(location, clock, rename)` and asserts `StateUnusable`, a byte-identical file, and no default or temp file written (FR-014, R-12). Add the seam in the same task, with `load_or_create` delegating to it with `std::fs::rename`
- [X] T014 [P] [US1] In `tests/state_store.rs`, update the expected notice text in `a_damaged_state_is_preserved_replaced_and_reported_once` and `an_existing_damaged_copy_is_never_overwritten` to the text in contracts/recovery.md §2. Add `a_read_only_state_dir_with_damage_exits_unchanged`, which skips itself under a permission bypass as `read_only_parent_fails` does
- [X] T015 [P] [US1] In `src/ui/render.rs`, add the `TestBackend` tests `unassigned_group_renders_after_projects_80x24`, `no_group_without_rows`, `unassigned_row_with_control_chars_renders_question_marks`, and `unassigned_rows_truncate_without_wrapping_40x10`, asserting the header and row layout of contracts/main-screen.md §1
- [X] T016 [P] [US1] In `tests/state_recovery.rs`, add real-tmux tests `damaged_state_lists_running_sessions_unassigned` (N = 0, 2, 10: copy named `state.json.damaged-<UTC>` with identical contents, exactly one `DamagedState` notice whose first line names that path, N Working rows in natural order, no byte sent to the agents) and `unassigned_relisted_after_relaunch` (no new notice, no new `damaged-*` file, same rows) (quickstart §3 scenarios 1 and 2; FR-008, FR-013, FR-015, SC-002) (depends on T011 for the file)
- [X] T017 [P] [US1] In `tests/budgets.rs`, add `launch_with_ten_mixed_sessions_within_1s`, judged on Linux only like the other seconds-scale budgets (SC-007)
- [X] T018 [US1] In `src/ui/mod.rs`, add the unit test `selection_moves_from_last_project_row_to_first_unassigned_row` (C-8) using the T010 helpers

### Implementation for User Story 1

- [X] T019 [US1] In `src/ui/mod.rs`, replace the `Notice::damaged_state` text with the exact first line of contracts/recovery.md §2, keeping the `DamagedCopy.error` lines verbatim after it (FR-012, FR-026, R-12)
- [X] T020 [US1] In `src/ui/mod.rs`, add the `App.unassigned: UnassignedList` field (``data-model.md `UnassignedList.rows` ``) and `Selected::Unassigned(Handle)`. Make `visible_rows()` append the Unassigned rows after all projects. Add `display_rows()` returning the new `ListRow` enum (`Project`, `Session`, `UnassignedHeader`, `Unassigned`) with the non-selectable header. Make `selected_project()` return `None` for an Unassigned selection, and make scrolling and selection use `display_rows()` and `visible_rows()` as in contracts/main-screen.md §1 (R-14) (depends on T009)
- [X] T021 [P] [US1] In `src/launch.rs`, make launch always call `host.liveness()` once, even with no live record. On `Unknown`, raise the existing `Notice::host_query` (R-07). On `Listing`, set `app.unassigned = UnassignedList::default().observed(&liveness, &sessions, launched_at)`. Never save Unassigned rows (contracts/recovery.md §1 step 7) (depends on T020)
- [X] T022 [P] [US1] In `src/ui/render.rs`, draw `display_rows()`: the header `"    Unassigned  {count}"` and the row `"{marker}    {symbol} {label}  {name}{stopping}  {time}"` of contracts/main-screen.md §1. Use `display_host_name` and `truncate_name`, drop the time first and then cut the name with `…` when narrow, and never wrap (depends on T020)

**Checkpoint**: Damaged or missing records leave every running agent visible under Unassigned. This is the MVP.

---

## Phase 4: User Story 2 - Act on a running session the manager has no record of (Priority: P1)

**Goal**: Attach, Stop, and Delete work on Unassigned rows from the keyboard. Discovery continues on every poll. No file is touched and nothing is saved.

**Independent Test**: With a fake host holding one running unrecorded session and valid state, assert the group lists it, Attach calls the host with that session, Stop + confirm ends it and shows Exited, and Delete + confirm removes it from the host and the list, with no file or directory removed (quickstart §3 scenario 3).

### Tests for User Story 2 (write first, confirm they fail)

- [X] T023 [P] [US2] In `src/sessions/stop.rs`, add the unit tests for the pure `decide(now, state, phase, deadline)` and for `UnassignedStop::requested` and `forced`, plus a test that the existing `step` wrapper still behaves as before (R-08, ``data-model.md `UnassignedStop.deadline` ``)
- [X] T024 [P] [US2] In `src/ui/keys.rs`, add `unassigned_summaries`, asserting the two texts of contracts/main-screen.md §3 and the `w Next waiting  ` prefix rule
- [X] T025 [P] [US2] In `src/ui/render.rs`, add `confirm_delete_unassigned_texts` for the exact Stop and Delete confirm lines, Working and Exited, of contracts/main-screen.md §5, and a test for the `stopping…` suffix on a row
- [X] T026 [US2] In `src/ui/mod.rs`, add the unit tests `poll_discovers_new_unassigned_session`, `live_unassigned_keeps_polling`, `failed_rollback_removal_rechecks_at_once`, `failed_delete_removal_rechecks_at_once`, and `discovery_tick_records_only_liveness` (the tick records exactly `[HostCall::Liveness]`) (FR-002, FR-011, C-12)
- [X] T027 [US2] In `src/ui/mod.rs`, add the unit tests `new_prompt_fold_rename_do_nothing_on_unassigned`, `attach_unassigned_uses_listed_handle_and_hint`, `detach_keeps_unassigned_row_selected`, `stop_unassigned_defaults_to_cancel`, `stop_unassigned_hangs_up_then_kills_after_grace`, `delete_unassigned_running_ends_then_removes`, `delete_unassigned_exited_removes_row`, and `delete_unassigned_never_calls_workspaces_or_saves` (FR-004 to FR-007; contracts/main-screen.md §2, §4, §5)
- [X] T028 [US2] In `src/ui/mod.rs`, add the unit tests `new_session_skips_names_of_unassigned_rows`, `limit_counts_records_only`, `unassigned_rows_never_reach_saved_state`, and `attach_stop_delete_unassigned_in_three_keys` (FR-008 to FR-010, SC-003)
- [X] T029 [P] [US2] In `tests/state_recovery.rs`, add the real-tmux test for quickstart §3 scenario 3: Stop + `y` ends a running unrecorded agent within the grace period and the row is Exited; Delete + `y` removes the row and `list-sessions` no longer shows it; `snapshot_dir` of the project directory is unchanged (depends on T016 for the shared file)

### Implementation for User Story 2

- [X] T030 [P] [US2] In `src/sessions/stop.rs`, extract the pure `decide(now, state, phase, deadline) -> StopStep` from `step` (which becomes a wrapper) and add `UnassignedStop` with `requested`, `forced`, and `StopThen::{MarkExited, Delete}` per data-model.md §5, citing ``data-model.md `UnassignedStop.handle` ``, ``data-model.md `UnassignedStop.pid` ``, ``data-model.md `UnassignedStop.phase` ``, ``data-model.md `UnassignedStop.deadline` ``, and ``data-model.md `UnassignedStop.then` `` (R-08)
- [X] T031 [P] [US2] In `src/ui/keys.rs`, add `SummaryState::{BrowseUnassigned, BrowseUnassignedExited}` with texts built from `pair(..)` (contracts/main-screen.md §3), and make `summary_state(app)` choose them for `Selected::Unassigned` with a Working or Exited row (R-15)
- [X] T032 [US2] In `src/ui/mod.rs`, add `App.unassigned_stops: BTreeMap<Handle, UnassignedStop>` and `App.recheck: bool`. Extend `has_live_work()` and `next_wake()` as in data-model.md §7. Make `poll_host` set `app.unassigned = app.unassigned.observed(..)` from the tick's liveness without passing Unassigned handles to `screens()`. Set `recheck` plus `next_poll = Some(now)` when a create rollback in `start_agent` or `host.remove` in `finish_delete` fails, and clear it in `poll_host` (R-05, R-06; FR-002, FR-011) (depends on T020, T030)
- [X] T033 [US2] In `src/ui/mod.rs`, add `Mode::{ConfirmStopUnassigned(Handle), ConfirmDeleteUnassigned(Handle)}` and `Effect::AttachUnassigned(Handle)`. Dispatch Enter, `S`, and `X` on an Unassigned row per contracts/main-screen.md §2: the exited-row notice, `n`, `p`, `f`, and `r` doing nothing, and `Notice::session_stopping` while a stop runs. Attach calls `host.attach(&handle, &hint_text(<display name>, "Unassigned"))`, then one `liveness()` call on detach, marking the row Exited and pushing `Notice::session_ended` if it ended, without changing the selection (FR-004, FR-005, R-15) (depends on T031, T032)
- [X] T034 [US2] In `src/ui/mod.rs`, implement the confirm handlers (`y` with no modifier confirms, any other key cancels) and the on-confirm table of contracts/main-screen.md §5: one `liveness()` call, `Alive(pid)` hangs up the process group and starts an `UnassignedStop`, `Ended` marks Exited or removes the host entry then the row, `Unknown` raises `raise_host_query`. Advance `unassigned_stops` in `advance_stops` next to recorded stops, use `Notice::kill_failed(<name>, detail)` when the forced kill fails, and apply `UnassignedList::with_exited` and `without` (``data-model.md `UnassignedStop.then` ``). Delete calls only `host.remove`: no workspace service and no save (FR-006, FR-007, FR-008, R-08) (depends on T033)
- [X] T035 [US2] In `src/ui/mod.rs`, make `start_agent` allocate ids with `first_free_id(|id| listed(id) || app.unassigned.holds(Handle::of(id).as_str()))` (R-09, FR-009), and confirm `live_count()` counts records only (FR-010) (depends on T034)
- [X] T036 [P] [US2] In `src/ui/render.rs`, render the `ConfirmStopUnassigned` and `ConfirmDeleteUnassigned` lines and summaries (reusing the `ConfirmStop` and `ConfirmDelete` summaries), and the `  stopping…` row suffix, per contracts/main-screen.md §1 and §5 (depends on T033)

**Checkpoint**: Unassigned sessions can be attached, stopped, and deleted. US1 and US2 together cover the full recovery loop.

---

## Phase 5: User Story 3 - A crash of the manager never affects agents (Priority: P1)

**Goal**: Pin the existing crash safety (R-16). No production change is expected.

**Independent Test**: Kill the manager abruptly with three agents running and assert the agents are alive with no input recorded, and that a relaunch shows three live rows, no Unassigned group, and no bell.

- [X] T037 [US3] In `src/ui/mod.rs`, add the unit test `dropping_the_manager_touches_no_session`: drop `App` and `Services` mid-run without a clean shutdown and assert the scripted host saw no `Remove`, `SendText`, or `Attach` (FR-016)
- [X] T038 [P] [US3] In `tests/state_recovery.rs`, add `killed_manager_leaves_agents_running` (quickstart §3 scenario 4): three recorded `fake_agent_screens_recording` sessions with oxherd in a `TmuxTestServer` pane, `SIGKILL` the oxherd process, assert the agents are alive with zero input bytes, then relaunch and assert three rows following the scripted screens, no Unassigned group, and `RecordingBell` rung zero times (FR-016, SC-001) (depends on T016)
- [X] T039 [US3] Run the existing `FileSink::with_hook` atomic-write tests in `src/store/sink.rs` and `tests/state_store.rs` and confirm they pass unchanged, as the FR-017 check. Add no new code unless one fails (R-16)

**Checkpoint**: Crash safety is a pinned, tested guarantee.

---

## Phase 6: User Story 4 - Be told when the session host disappears (Priority: P2)

**Goal**: When the host disappears while something was live, every row becomes Exited and one message explains it, once per loss. The last agent ending on its own never triggers it.

**Independent Test**: With recorded and Unassigned sessions live, make the liveness answer `NoServer`. Assert every row is Exited on that tick, one `HostLost` notice appears, and later ticks add nothing (quickstart §3 scenarios 5 and 6).

### Tests for User Story 4 (write first, confirm they fail)

- [X] T040 [US4] In `src/ui/mod.rs`, add the unit tests `host_lost_marks_every_row_exited_at_check_time`, `host_lost_notice_text` (verbatim text of contracts/recovery.md §3), `last_agent_exit_is_not_host_loss`, `host_lost_not_repeated`, `host_lost_rearms_after_running_listing`, `host_lost_after_create_before_poll`, `host_lost_keeps_records_and_workspaces`, `create_after_host_lost_starts_fresh_host`, and `unknown_answer_keeps_statuses_and_host_watch` (FR-018 to FR-022)
- [X] T041 [P] [US4] In `tests/state_recovery.rs`, add `killed_host_shows_message_once` (two recorded sessions, `FakeTimer` ticks, `kill-server`; after the next tick every row is Exited and exactly one `HostLost` notice shows, still one after more ticks) and `last_agent_exit_keeps_host_and_shows_no_message` (the row becomes Exited, no `HostLost` notice, `list-sessions` exits 0) (quickstart §3 scenarios 5 and 6; SC-004) (depends on T029 for the shared file)

### Implementation for User Story 4

- [X] T042 [US4] In `src/ui/mod.rs`, add `HostWatch` (``data-model.md `HostWatch.live_at_last_check` ``) and `App.host_watch`, `NoticeKind::HostLost` ordered after `DamagedState` in the notice area (contracts/main-screen.md §6), and `Notice::host_lost()` with the exact text of contracts/recovery.md §3, dismissed by the next non-Quit key (FR-019, C-7)
- [X] T043 [US4] In `src/launch.rs`, set the initial `host_watch.live_at_last_check` to true only when the launch answer was `Listing` and any record is live or `unassigned.any_live()` (contracts/recovery.md §1 step 7) (depends on T042)
- [X] T044 [US4] In `src/ui/mod.rs`, implement the table of data-model.md §6 in `poll_host`: after a `Listing` tick set the flag to whether anything is live. On `NoServer` with the flag true, make every live record and every Working Unassigned row Exited with `since` = this check's wall time, push exactly one `Notice::host_lost()`, set the flag false, and do one save of the record changes. On `NoServer` with the flag false, push no notice. On `Unknown`, leave the flag and statuses alone. Set the flag true after a successful `host.create` in `start_agent` (FR-018, FR-018a, FR-020, FR-021, FR-022, R-13) (depends on T042)

**Checkpoint**: Host loss is reported once and honestly, and normal agent exit never raises it.

---

## Phase 7: User Story 5 - Correct times and no false bell for changes made while closed (Priority: P2)

**Goal**: A status found at launch that differs from the saved one gets an honest time in status and never rings the bell.

**Independent Test**: Save a session as Working since a known time, script a host whose pane now shows Idle with a known activity time, launch at a later injected time, and assert the row shows Idle with the clamped activity time (or launch time without one) and the bell counter is zero.

### Tests for User Story 5 (write first, confirm they fail)

- [X] T045 [US5] In `src/ui/mod.rs`, add the unit tests `launch_idle_uses_clamped_activity`, `launch_waiting_without_activity_uses_launch_time`, `launch_working_change_uses_launch_time`, `activity_clamped_to_saved_start_and_launch`, `launch_equal_status_keeps_saved_start`, `five_launch_differences_ring_no_bell`, and `unassigned_discovery_rings_no_bell` (FR-023 to FR-025, SC-005; contracts/recovery.md §4 and §5)

### Implementation for User Story 5

- [X] T046 [US5] In `src/ui/mod.rs`, add `App.launched_at: u64` and `App.found_at_launch: BTreeSet<SessionId>`. In `observe`, on the first applied status change of an id in that set: for a new Waiting or Idle status with an `activity` for its handle in the current listing (``data-model.md `PaneInfo.activity` ``) use `clamp(activity, status_since.unwrap_or(created_at), launched_at)`, otherwise `launched_at`. Remove the id from the set at that change or when its observation is decided with no change, so an equal status keeps the saved start (R-10, R-11). Make no change to the bell mechanism (depends on T044)
- [X] T047 [US5] In `src/launch.rs`, record `launched_at` (the same wall value reconcile uses) and fill `found_at_launch` with the live records that are `Alive` in the launch listing (contracts/recovery.md §1 step 7) (depends on T046)

**Checkpoint**: All five stories work independently.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [X] T048 [P] In `tests/state_recovery.rs`, add `recovery_paths_remove_no_file`: compare `snapshot_dir` before and after an Unassigned Delete, a damaged-state launch, and a host loss, and assert no file, directory, worktree, or branch was removed (SC-006, FR-007, FR-021)
- [X] T049 [P] Run `tests/architecture.rs` and confirm it passes unchanged. Grep the diff for `unwrap(`, `expect(`, `panic!`, `unsafe`, and new `cfg(target_os` in library code and fix any hit (constitution VII)
- [X] T050 Check the requirement → test map of quickstart.md §2: for every row, confirm the named test exists and is not `#[ignore]`d, and add any missing one
- [X] T051 Run the four gates of quickstart.md §1, then the residue check of quickstart.md §1 (sockets `oxherd-test-*`, `oxherd-t-*`, and `oxherd` in a per-test `TMUX_TMPDIR`), and confirm all pass with no leftover tmux server

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies.
- **Foundational (Phase 2)**: depends on Setup. Blocks all stories.
- **US1 (Phase 3)**: depends on Foundational.
- **US2 (Phase 4)**: depends on Foundational and on T020 from US1 (the `Selected::Unassigned` and `display_rows` plumbing). It is independently testable once that is in.
- **US3 (Phase 5)**: depends on Foundational and T016 (shared test file). No production code.
- **US4 (Phase 6)**: depends on Foundational and on T020/T021 from US1 (Unassigned rows and the launch listing). It can run in parallel with US2 except for the shared `src/ui/mod.rs`.
- **US5 (Phase 7)**: depends on Foundational, and on T044 only for sequential edits of `src/ui/mod.rs`. Its logic does not use host-lost.
- **Polish (Phase 8)**: depends on all stories.

### Story order

US1 and US2 (P1) first, then US3 (P1, verification only), then US4 and US5 (P2). Because most tasks edit `src/ui/mod.rs`, a single developer works the stories in that order. Two developers can split on file lines, for example one on `src/sessions/stop.rs`, `src/ui/keys.rs`, `src/ui/render.rs` and the other on `src/ui/mod.rs`.

### Within each story

- Tests first, and confirm they fail.
- Pure model and gateway code before `src/ui/mod.rs`, and `src/ui/mod.rs` before `src/ui/render.rs` and `src/launch.rs` where they use its new types.

### Parallel Opportunities

- **Phase 2**: T003, and then T007, T008, and T011 once their inputs exist, since they touch different files.
- **US1 tests**: T012, T013, T014, T015, T016, and T017 are in six different files.
- **US1 implementation**: T021 (`src/launch.rs`) and T022 (`src/ui/render.rs`) after T020.
- **US2 tests**: T023, T024, T025, and T029 in four different files.
- **US2 implementation**: T030 (`src/sessions/stop.rs`) and T031 (`src/ui/keys.rs`) together, and T036 (`src/ui/render.rs`) alongside T034 and T035.

### Parallel Example: User Story 1

```text
# Launch all US1 test tasks together (different files):
Task: "launch tests in src/launch.rs"                       (T012)
Task: "rename-seam test in src/store/mod.rs"                (T013)
Task: "damaged text tests in tests/state_store.rs"          (T014)
Task: "group snapshots in src/ui/render.rs"                 (T015)
Task: "real-tmux scenarios 1-2 in tests/state_recovery.rs"  (T016)
Task: "launch budget in tests/budgets.rs"                   (T017)

# After T020, launch both consumers together:
Task: "launch discovery in src/launch.rs"                   (T021)
Task: "group rendering in src/ui/render.rs"                 (T022)
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1: Setup.
2. Phase 2: Foundational (blocks everything).
3. Phase 3: User Story 1.
4. **Stop and validate**: run `damaged_state_lists_running_sessions_unassigned` and the US1 unit tests. Every running agent is now visible after damaged state, which is the product promise.

### Incremental Delivery

1. Setup + Foundational gives the host and model base.
2. Add US1 for visibility (MVP).
3. Add US2 so the user can act on what is visible.
4. Add US3 to pin crash safety, with no code risk.
5. Add US4 for honest host loss.
6. Add US5 for honest times at launch.
7. Polish and run the full gates.

---

## Notes

- [P] tasks touch different files and have no incomplete dependency.
- Every story keeps `state.json` at version 7 and writes nothing for Unassigned rows.
- No task removes a file, directory, worktree, or branch (constitution IV, SC-006).
- Items in plan.md "Out of autonomous scope" (upgrade window, real Claude Code activity, macOS CI result, subjective layout review) are operator work and have no task.
- Commit after each task or logical group.
