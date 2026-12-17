---

description: "Task list for Local Activity Log"
---

# Tasks: Local Activity Log

**Input**: Design documents from `/specs/014-activity-log/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (activity-log-format.md, activity-log-recording.md), quickstart.md

**Tests**: Requested. The spec (FR-001 to FR-021, SC-001 to SC-008, A-12) and the constitution (II, test-first) require them. In each story, write the test tasks first and see them fail before the implementation tasks. The exception is the guard and absence tests marked "passes when written": they are the Principle II deviation recorded in plan.md Complexity Tracking (first row).

**Organization**: Tasks are grouped by user story. Every story is independently testable.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5, from spec.md
- Paths are relative to the repository root.
- `data-model.md` citations use the form `Entity.field`. The canonical constraint lives there. Tasks do not repeat it.
- Hook point ids (C1 to C6, S1 to S5, D1 to D7, W1, W2, U1 to U4, P1 to P9, T1 to T4) are the rows of contracts/activity-log-recording.md §2.

## Path Conventions

Single Rust crate (library plus binary): `src/`, `tests/`. One new module directory, `src/activity/` (3 files), and one new test file, `tests/activity_log.rs`. No new crate, setting, key, view, or saved-state field (FR-021). `state.json` keeps its format version.

---

## Phase 1: Setup

**Purpose**: Know the baseline before any change.

- [X] T001 Run the four gates from quickstart.md §1 at the repository root (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). All four must exit 0 before any edit. If one fails, stop and report it.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The time formatter, the closed `Entry` type and the `ActivityLog` trait, the pure encoder, a basic append-only `FileLog`, and the wiring into `Services` and `LaunchDeps`. Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T002 [P] Write the `rfc3339_millis_*` table tests in `src/clock.rs` (`mod tests`): the epoch, a leap day (2000-02-29 and 2024-02-29), the year end (1999-12-31 and 2000-01-01), milliseconds rounded down (not up), and a time before the epoch written as the epoch (R-13). Expected shape `YYYY-MM-DDTHH:MM:SS.mmmZ`. They must fail to compile before T003.
- [X] T003 Implement `pub fn format_rfc3339_millis(time: SystemTime) -> String` in `src/clock.rs`, reusing `civil_from_days` and the pre-epoch rule of `format_utc_timestamp` (R-13). No new date code. Depends on T002.
- [X] T004 [P] Create `src/activity/mod.rs` and add `pub mod activity;` to `src/lib.rs`. Define per data-model.md §2 to §5: `pub enum Entry` (all 9 variants; fields per `Entry.session`, `Entry.project`, `Entry.tool`, `Entry.from`, `Entry.to`, `Entry.branch`, `Entry.path`), `DeletedWorkspace` (`DeletedWorkspace.outcome`, `DeletedWorkspace.branch`, `DeletedWorkspace.path`), `WorkspaceOutcome` (`WorkspaceOutcome.Removed`, `WorkspaceOutcome.PartlyRemoved`, `WorkspaceOutcome.Kept` with their written names), `Subject` (`Subject.session`, `Subject.project`, `Subject.branch`, `Subject.path`), `ErrorAction` (`ErrorAction.CreateSession` to `ErrorAction.RemoveWorkspace`, with `as_str`), `PromptFailure` (`PromptFailure.reason`: the 6 fixed `&'static str` texts), `trait ActivityLog: Debug` with `record(&mut self, at: SystemTime, entry: &Entry)` returning `()` (R-02), `MemoryLog` (shared `Rc<RefCell<Vec<(SystemTime, Entry)>>>`, `entries()` returns a copy, public like `FixedClock`), and `NoActivityLog`. No variant may hold a `PromptText`, a screen, a preview, or a `HostFailure` (R-03). Unit tests in the same file: `MemoryLog` keeps order and clones share storage, `NoActivityLog` records nothing, and a table of the 6 `PromptFailure` reason texts.
- [X] T005 Write the encoder tests in `src/activity/encode.rs` (`mod tests`): `time_and_kind_come_first`, `field_order_is_fixed_per_kind` (all 9 variants, optional fields left out and never `null` or `""`), `escape_table_covers_c0_del_c1_and_line_separators` (every row of contracts/activity-log-format.md §2 Escaping), and `every_line_parses_back_with_serde_json` (compare values with `serde_json::from_str::<serde_json::Value>`). Also assert a line ends with exactly one `\n` (`Log.Layout`), writes the fixed `kind` value of its variant (`Entry.kind`), and holds no raw character of the escaped rows. They must fail before T006. Depends on T003, T004.
- [X] T006 Implement `pub fn encode(at: SystemTime, entry: &Entry) -> Vec<u8>` in `src/activity/encode.rs` per research R-04: an ordered list of `(name, value)` string pairs, then the escaping table, as one line ending with `\n` (`Log.Layout`). Write `kind` with the fixed value of each variant (`Entry.kind`). Write `Entry.tool` through `ToolId::as_str()`, `Entry.from` and `Entry.to` through `SessionStatus::as_str()`, and `Entry.path` and `DeletedWorkspace.path` through `Path::to_string_lossy()`. Declare `MAX_ENTRY` and `TRUNCATION_MARK` constants (`LogLimit.MAX_ENTRY`, `LogLimit.TRUNCATION_MARK`), but do not cut yet (T029). Declare `mod encode;` in `src/activity/mod.rs`. No `unwrap`, `expect`, `panic`, or `unsafe`. Depends on T005.
- [X] T007 Write the basic `FileLog` tests in `src/activity/file.rs` (`mod tests`, `tempfile::TempDir`): two entries append as two lines in order, `deleted_file_is_created_again`, `unwritable_path_drops_the_entry_without_panic` (`activity.log` is a directory, and a later entry after the directory is removed is written), and `new_file_has_mode_0600` (the first entry creates the file with mode `0600`; `Log.Mode`). They must fail before T008. Depends on T006.
- [X] T008 Implement `FileLog::new(dir: PathBuf)` and `impl ActivityLog for FileLog` in `src/activity/file.rs` per research R-10 steps 1, 2, and 6: encode, open `dir/activity.log` (`Log.Location`) with read, append, create, and `mode(0o600)` (`Log.Mode`), `write_all` once, drop the handle. Every `io::Error` ends the entry silently, so the next entry starts again (FR-018). No buffer, no fsync per append. Declare `mod file;` and re-export `FileLog` in `src/activity/mod.rs`. Depends on T007.
- [X] T009 In `src/ui/mod.rs`, add `pub activity: Box<dyn ActivityLog>` to `Services` and the helpers `App::record(services, entry)` (reads `services.clock.now()`) and `App::record_at(services, at, entry)` (R-02). Add `activity: Box::new(NoActivityLog)` to `services_for`. Call nothing yet. Depends on T004.
- [X] T010 [P] In `src/launch.rs`, add `pub activity: fn(&StateLocation) -> Box<dyn ActivityLog>` to `LaunchDeps` with the default `file_activity_log` (`Box::new(FileLog::new(location.dir.clone()))`), the same pattern as `sink`. Build it in `run_launch` and put it in `Services.activity`. Add `activity: Box::new(NoActivityLog)` or the `NoActivityLog` function to the `LaunchDeps` literals in the `src/launch.rs` test helpers. `tests/common/mod.rs` needs no edit (`..LaunchDeps::default()`). Depends on T008, T009.
- [X] T011 [P] In `src/ui/testing.rs`, add `activity: Box::new(NoActivityLog)` to every `Services` builder, and add a builder variant that takes a `MemoryLog` clone so rig tests can read `entries()` afterwards. Depends on T009.
- [X] T012 [P] In `tests/budgets.rs`, add `activity: Box::new(NoActivityLog)` to the `Services` literal. No assertion changes. Depends on T009.

**Checkpoint**: `cargo build --all-targets` and `cargo test --all-targets` are green. Nothing writes an entry yet, and no existing behavior changed (FR-020).

---

## Phase 3: User Story 1 - Find out afterward which sessions and workspaces the manager touched (Priority: P1) 🎯 MVP

**Goal**: The log has one entry per session created, stopped, and deleted, and per workspace created and removed, with name, project, tool, branch, path, and the workspace outcome of a deleted session.

**Independent Test**: With the real tmux host, a fake `claude`, and a temp git repository, create the isolated session "fix-login", stop it, and delete it. The log has `workspace_created`, `session_created`, `session_stopped`, `session_deleted`, and `workspace_removed` in this order, each with a time and the session name (quickstart scenario A).

### Tests for User Story 1 (write first, they must fail)

- [X] T013 [US1] Rig tests in `src/ui/mod.rs` (test module with `MemoryLog` and `FixedClock`) for create: `activity_session_entries_carry_name_and_project`, `activity_isolated_create_logs_workspace_then_session` (C2: branch `oxherd/<name>`, the worktree path, and the time of `create`), `activity_create_without_workspace_logs_no_workspace_entry` (C1), and `activity_left_workspace_gets_workspace_created` (the `workspace_created` entry of C5). Depends on T011.
- [X] T014 [US1] Rig tests in `src/ui/mod.rs` for stop, delete, and removal: `activity_stop_logs_session_stopped_when_it_finishes` (S1, S2: not at the hang-up), `activity_delete_states_workspace_outcome` (D1 absent, D2 `removed`, D3 `partly_removed`, D4 `kept` for `Keep` and `KeepUnchecked`; the order `session_deleted`, then `workspace_removed`; branch and path on all three outcomes), `activity_auto_removal_logs_workspace_removed_without_session_deleted` (W1), `activity_unassigned_stop_and_delete_have_no_project` (U1, U2), and `activity_same_time_entries_keep_action_order` (`FixedClock`, FR-010). Depends on T013.
- [X] T015 [P] [US1] Create `tests/activity_log.rs` (real tmux on a private socket, temp git repository, `TempEnv`, fake `claude`, launched through `LaunchDeps::default()`): `create_stop_delete_isolated_session_logs_each_action_in_order` (quickstart scenario A). Read `<state dir>/activity.log` with `BufRead::lines`. Keep only the lines whose `kind` is not `status_changed` or `error`, and assert the order `workspace_created`, `session_created`, `session_stopped`, `session_deleted` (`workspace` = `removed`), `workspace_removed`. Assert every line parses as JSON, has `time` matching `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$`, `kind`, and `session`, and that `branch` is `oxherd/fix-login` (SC-008). Depends on T010.

### Implementation for User Story 1

- [X] T016 [US1] In `src/ui/mod.rs` `App::start_agent`, record C1 and C2: after the new record's save succeeded or committed, `workspace_created` (through `record_at`, with the time read when `WorkspaceGateway::create` returned) and then `session_created` (`Entry.tool` from the session's `ToolId`). Also record the `workspace_created` of C5 (the workspace left in place because `agent_may_run`). A rolled-back workspace gets none (FR-003). No notice, status, saved state, or selection changes (R5). Depends on T013.
- [X] T017 [US1] In `src/ui/mod.rs`, record S1 and S2 (`session_stopped` in `stop_confirmed` when the agent already ended, and in `advance_stops` at `StopStep::Ended` with `StopThen::MarkExited`) and U1 (`finish_unassigned` with `MarkExited`, `Entry.project` `None`). Depends on T014, T016.
- [X] T018 [US1] In `src/ui/mod.rs` `App::finish_delete`, record D1 to D4 after the record removal committed and after the workspace removal ran: `session_deleted` (with `DeletedWorkspace` per `DeletedWorkspace.outcome`, `DeletedWorkspace.branch`, `DeletedWorkspace.path` when `workspace.removed == false`, outcome per `WorkspaceOutcome`), then `workspace_removed` for D2 and D3. Record U2 (`finish_unassigned` with `Delete`, `Entry.project` `None`). The per-part `error` entries of D3 come in T032. Depends on T017.
- [X] T019 [US1] In `src/ui/mod.rs` `App::remove_untouched_workspaces`, record W1: `workspace_removed` when the removal ran. There is no `session_deleted`, because the session stays Exited (R-06). The per-part `error` entries of W2 come in T032. Depends on T018.

**Checkpoint**: User Story 1 is complete. `cargo test --lib activity_` and `cargo test --test activity_log` pass. The MVP is the session and workspace record.

---

## Phase 4: User Story 2 - Trust that the log never holds prompts or agent output (Priority: P1)

**Goal**: `prompt_sent` is written for a Quick, initial, and held prompt, and a failed delivery is an `error` with a fixed reason and no message. No marker string from a prompt or a screen reaches the file.

**Independent Test**: Send a Quick, an initial, and a held prompt that contain unique markers, to sessions whose screens also contain markers. Fail a delivery with a host whose error echoes the prompt. No marker is in the log, and there is at least one `prompt_sent` line (quickstart scenario B).

### Tests for User Story 2 (write first, they must fail)

- [X] T020 [US2] Rig tests in `src/ui/mod.rs`: `activity_prompt_sent_for_quick_initial_and_held_prompts` (P1, P8), `activity_held_prompt_logged_when_delivered_not_typed`, `activity_prompt_failures_use_fixed_reasons` (P2 `HostRefused`, P3 `Stopping`, P4 `SessionGone`, P5 `HostUnreachable`, P6 `AlreadyHeld`, P7 `NotSaved`, each with the text of `PromptFailure.reason`), `activity_prompt_failure_never_holds_the_echoed_prompt` (a scripted host whose `send_text` error echoes the prompt: no part of the prompt is in any entry), and `activity_held_failure_logged_once_per_occurrence` (P9 follows `held_failures.insert(id)`: logged again only after the failure cleared). Depends on T018.
- [X] T021 [P] [US2] In `tests/architecture.rs`, add the guard `activity_never_names_prompt_or_screen_types`: production code under `src/activity/` (excluding `#[cfg(test)]`) never names `PromptText`, `Screen`, `Preview`, or `HostFailure` (R-03). Use the same source-scan helpers as the existing guards. The guard passes when written (plan.md Complexity Tracking, first row). Add to `scanner_helpers_behave` a negative self-check: `contains_word` finds each of the four names in a sample line such as `fn f(p: PromptText)`, and does not find them inside a longer word such as `PromptTextBox`, so the guard is shown to fail on a violating source. Depends on T004.
- [X] T022 [P] [US2] In `tests/activity_log.rs`, add `no_prompt_or_screen_marker_reaches_the_log` (quickstart scenario B): a Quick prompt `MARKER-QUICK-7f3a`, an initial prompt `MARKER-INIT-91c2`, a held prompt `MARKER-HELD-0b5e` for a Starting session, and a fake tool that prints `MARKER-SCREEN-44d1`. Assert the log file holds no `MARKER` substring and has at least one `prompt_sent` line. Depends on T015.

### Implementation for User Story 2

- [X] T023 [US2] In `src/ui/mod.rs`, record P1 to P7: `prompt_sent` in `confirm_quick_prompt` on `Ok`, and `Entry::PromptFailed` (`PromptFailed.action` is always `send_prompt`) with the matching `PromptFailure` variant for `send_text` `Err` (P2), `check_prompt_target` (P3, P4, P5), and `hold_quick_prompt` (P6, P7). Never pass the `HostFailure` or the prompt into an entry. `Entry.session` and `Entry.project` come from the session. Depends on T020.
- [X] T024 [US2] In `src/ui/mod.rs` `App::apply_tick`, record P8 (`prompt_sent` for each held or initial prompt delivered `Ok`) and P9 (`PromptFailed` `HostRefused` only when `held_failures.insert(id)` is `true`). Entries are written after the delivery result is known and do not change the delivery, its retry, or its notice (FR-020). Depends on T023.

**Checkpoint**: User Stories 1 and 2 work. `cargo test --lib activity_prompt`, `cargo test --test architecture activity_`, and `cargo test --test activity_log no_prompt` pass.

---

## Phase 5: User Story 3 - See status changes and errors in the order they happened (Priority: P2)

**Goal**: One `status_changed` per displayed change (never for the first classification after launch), and an `error` entry for each failed action with the underlying message, including git's message for a failed branch deletion. Long entries are cut to 4,096 bytes.

**Independent Test**: Drive a session Working, Waiting, Idle, Exited with scripted screens: 4 `status_changed` lines and 0 for an unchanged tick. Delete an isolated session whose branch git refuses to delete: an `error` with `action` `remove_workspace`, `branch`, and git's message (quickstart scenario C).

### Tests for User Story 3 (write first, they must fail)

- [X] T025 [US3] Rig tests in `src/ui/mod.rs` for status: `activity_each_displayed_change_is_logged_once` (T1, several sessions in one tick give one entry each, in `changes` order), `activity_refresh_without_change_writes_nothing` (T3), `activity_first_change_after_launch_is_not_logged` (T2), `activity_ended_after_launch_is_logged` (an `ended_by` change is not baseline), `activity_low_confidence_mark_is_not_a_change` (T4), and `activity_self_exit_is_a_status_change_not_a_stop` (no `session_stopped`). `Entry.from` and `Entry.to` are never equal. The four tests that assert no entry (T2, T3, T4, self-exit) pass when written (plan.md Complexity Tracking, first row); the others must fail before T030. Depends on T024.
- [X] T026 [US3] Rig tests in `src/ui/mod.rs` for errors: C3 and C4 (`activity_rolled_back_workspace_gets_no_created_entry`, then `error` `create_session` with the rollback lines and one `rollback_workspace` per `rollback.remaining`), C5 (the `create_session` error after the `workspace_created` entry), C6 (`create_workspace` with `CreateFailure::lines()`), S3 to S5, D5 (`delete_session` and then the `status_changed` to `exited` when the displayed value changed), D6, D7, U3, U4, `activity_partial_removal_logs_one_error_per_remaining_part` (D3 and W2: folder with `path` and detail, branch with `branch` and git's detail, verbatim), and `activity_refused_input_logs_nothing` (name refused, session limit, save-status warning, poll warnings, host-lost: A-P5). `activity_rolled_back_workspace_gets_no_created_entry` and `activity_refused_input_logs_nothing` pass when written (plan.md Complexity Tracking, first row); the others must fail before T031 and T032. Depends on T025.
- [X] T027 [P] [US3] Truncation tests in `src/activity/encode.rs`: `long_message_is_cut_at_a_char_boundary_with_the_mark`, `longest_value_is_cut_first_then_the_next`, `tie_cuts_the_later_field_first`, `time_and_kind_are_never_cut`, and `truncated_line_is_valid_json_and_at_most_4096_bytes` (multi-byte characters at the cut, and values full of escapes so an escape sequence is never split). Depends on T006.
- [X] T028 [P] [US3] In `tests/activity_log.rs`, add `failed_branch_deletion_logs_gits_message` (quickstart scenario C.2: a temp repo where `oxherd/fix-login` is checked out in a second worktree; delete with "delete everything"; assert `session_deleted` `workspace` = `partly_removed`, `workspace_removed`, and an `error` with `action` = `remove_workspace`, `branch`, and `message` equal to git's stderr; SC-004), `idle_manager_writes_no_entries` (FR-019, SC-007; passes when written, plan.md Complexity Tracking, first row), and extend `create_stop_delete_isolated_session_logs_each_action_in_order` so it first waits (`wait_until`) for a displayed status other than Starting before the stop, and the unfiltered order also holds the `status_changed` entries of quickstart scenario A (`starting` to a later status before `session_stopped`, and `… → exited` after the stop). Depends on T022.

### Implementation for User Story 3

- [X] T029 [US3] In `src/activity/encode.rs`, implement the cut of research R-05 inside `encode`: when the line is longer than `LogLimit.MAX_ENTRY`, cut the longest encoded value first (the later field on a tie) at a raw character boundary, end it with `LogLimit.TRUNCATION_MARK`, then the next longest, until the line fits. `time` and `kind` are never cut. Depends on T027.
- [X] T030 [US3] In `src/ui/mod.rs`, add `baseline: Vec<SessionId>` (`TickChanges.baseline`) to `TickChanges` and the parameter `baseline: &[SessionId]` to `App::apply_tick` (R-07). `App::observe` fills it with the ids where `at_launch && next.change.is_some()`. `poll_host` passes `seen.baseline`, and `mark_ended` and the other callers pass `&[]`. In `apply_tick`, for each `(id, to)` whose stored displayed value before differs and `id ∉ baseline`, record `status_changed` in `changes` order, before the save and before prompt delivery (T1 to T4). Update every existing `apply_tick` call in `src/ui/mod.rs`. Depends on T025, T029.
- [X] T031 [US3] In `src/ui/mod.rs`, add a private helper that builds `Entry::Failed` from an `ErrorAction`, a `Subject` (`Subject.session`, `Subject.project`, `Subject.branch`, `Subject.path`), and the notice or inline lines joined with `\n` (`Failed.message`; A-P4, R-08). Record C3 to C6 with it: `start_session` `Err(Inline)`, the failed `start_agent` (rollback ran: one `rollback_workspace` per `rollback.remaining`; `agent_may_run`: the `create_session` error after the `workspace_created` of T016), and `StartError::Workspace` (`create_workspace`). The message of a part is `Remaining::{Folder, Branch}.detail` verbatim (`Failed.message`). Depends on T026, T030.
- [X] T032 [US3] In `src/ui/mod.rs`, record the remaining errors with the helper of T031: S3 to S5 (`stop_session`), D5 (in `finish_delete`, then the `status_changed` when the displayed value changed), D6 and D7 (`delete_session`), D3 and W2 (one `remove_workspace` per `Remaining` after `workspace_removed`, folder with `path` and detail, branch with `branch` and git's detail), and U3 and U4 (no `project`, `stop_session` or `delete_session` by `then`). Name refused, session limit, save-status, poll, and host-lost warnings stay unlogged (A-P5). Depends on T031.

**Checkpoint**: User Stories 1 to 3 work. `cargo test --lib activity_`, `cargo test --lib clock`, `cargo test --lib encode`, and `cargo test --test activity_log` pass.

---

## Phase 6: User Story 4 - Keep disk use bounded without maintenance (Priority: P2)

**Goal**: The file is at or below the limit after every write. The oldest whole lines go first, and the newest fit in 75% of the limit. A partial last line never joins a new entry. An interrupted trim leaves the previous log readable.

**Independent Test**: With a small injected limit, write ten times the limit in entries. After every write the file is at or below the limit, the newest entry is last, the oldest are gone, and every line is whole (quickstart scenario D).

### Tests for User Story 4 (write first, they must fail)

- [X] T033 [US4] In `src/activity/file.rs` `mod tests`: `log_limit_below_the_minimum_is_raised` (`LogLimit.MIN_LIMIT`), `ten_limits_of_entries_stay_bounded_after_every_write` (limits 8,192 and 16,384; assert `len ≤ limit`, the last line is the entry just written, every line parses as JSON, and the first line is newer than before whenever a trim happened; SC-003), `trim_keeps_newest_whole_lines_within_three_quarters` (`LogLimit.keep()`), `oversized_existing_file_is_trimmed_at_next_write` (seed 100 KiB: at most 6,144 bytes and ends with the new entry), `partial_last_line_gets_a_newline_before_the_entry`, `partial_line_at_the_cut_is_never_kept`, `non_utf8_and_non_json_lines_are_ordinary_lines`, and `interrupted_trim_leaves_previous_log_readable` (a hook from `FileLog::with_hook` returns an error after each `WriteStep`; the file is the old content before `Renamed` and the new content from `Renamed` on, never a mix). Depends on T008.

### Implementation for User Story 4

- [X] T034 [US4] In `src/activity/file.rs`, add `pub struct LogLimit(u64)` (`Log.Size limit`) with `LogLimit::DEFAULT`, `MIN_LIMIT`, `LogLimit::new` (raises smaller values, never panics), and `keep()` (`LogLimit.keep()`, A-P7). Give `FileLog` the fields `limit` and `hook` and the constructors `FileLog::with_limit` and `FileLog::with_hook` (`new` uses the default). In `record`, per research R-10 steps 4 and 5 and R-11: write `\n` first when the last byte (read with `FileExt::read_at`) is not `\n` (FR-014), and when `length + prefix + line > limit` rewrite with `store::write_atomic(dir, "activity.log", bytes, hook)` using the temp file of `Log.Temp file`, keeping the newest whole lines up to `Log.Trim target` including the new line (read at most `keep` bytes; drop a cut first line). Never call `remove_file` (the architecture guard allows it only under `src/store/`). Depends on T033.

**Checkpoint**: User Stories 1 to 4 work. `cargo test --lib activity::file` passes.

---

## Phase 7: User Story 5 - Keep the log local, private, and in the usual place (Priority: P2)

**Goal**: The log is `activity.log` in the per-user state directory with mode `0600`, a wider mode is narrowed before the next entry, and an unwritable log changes no action.

**Independent Test**: Write against a temporary state directory: the file is there with mode `0600`, a `0644` file is narrowed, and with `activity.log` made a directory the same actions give the same results (quickstart scenario E).

### Tests for User Story 5 (write first; T035 must fail, T037 and T038 pass when written)

- [X] T035 [US5] In `src/activity/file.rs` `mod tests`: `wider_mode_is_narrowed_before_the_next_entry` (`chmod 0644`, then record: mode `0600`; `Log.Mode`). It must fail before T036. `new_file_has_mode_0600` is written in T007. Depends on T034.
- [X] T036 [US5] In `src/activity/file.rs` `record`, per research R-10 step 3: after the open, `fstat` the handle and call `set_permissions(0o600)` on it when the mode is not `0o600`, before any write. The trim's temp file keeps `0600` through `write_atomic`. Depends on T035.
- [X] T037 [P] [US5] In `tests/architecture.rs`, add the guard `activity_log_named_only_in_activity`: the literal `"activity.log"` appears in production code only in `src/activity/file.rs`. The guard passes when written (plan.md Complexity Tracking, first row). Add to `scanner_helpers_behave` a negative self-check: `strip_line_comments` keeps `"activity.log"` in code and drops it from a `//` comment, so a violating source is shown to fail the guard. Confirm `no_network_code_in_src`, `dependencies_are_exactly_the_planned_set`, and `files_are_deleted_only_under_src_store_and_workspace_fs` still pass unchanged (FR-017). Depends on T008.
- [X] T038 [P] [US5] In `tests/activity_log.rs`, add `log_is_created_in_the_state_dir` (the first entry creates `<state dir>/activity.log` with mode `0600`; FR-015, FR-016) and `unwritable_log_changes_no_action` (quickstart scenario E.3: `activity.log` is a directory; create and delete a session through real tmux; the notices, statuses, and saved state equal those with a writable log, no panic, and no notice mentions the log; SC-006). Both pass when written, because T010, T016, and T008 already create the file and drop write errors (plan.md Complexity Tracking, first row). Depends on T028.

**Checkpoint**: All five stories work.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Prove the whole feature and the unchanged parts.

- [X] T039 Run the four gates from quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). All four must exit 0. Fix any warning at its cause, with no `#[allow]`. Depends on T038.
- [X] T040 Confirm no residue after `cargo test --all-targets`: `pgrep -f 'tmux -L oxherd-t-'` finds nothing, and no temporary directory of the tests remains (quickstart §1). Depends on T039.
- [X] T041 Run each group of the requirement map in quickstart.md §2 with its `cargo test <filter>` (activity, clock, encode, file, architecture, `--test activity_log`, `--test budgets`) and confirm each named test exists and passes. Add a missing test, or correct the name in quickstart.md if the final name differs. Depends on T039.
- [X] T042 Confirm the scope (FR-020, FR-021): `git diff main --stat` shows no change to `Cargo.toml` dependencies, `Cargo.lock`, `.autonomous.toml`, `src/store/`, `src/workspace/`, `src/session_host/`, `src/adapters/`, `src/status/`, or `tests/samples/`, and `state.json` keeps its format version. No new key, setting, or view exists. Depends on T039.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup. Blocks all stories.
- **US1 (Phase 3)**: after Foundational. No dependency on other stories.
- **US2 (Phase 4)**: after US1 (T020 builds on the delete tests and hooks in `src/ui/mod.rs`; the file is shared). The entry types it needs exist from T004.
- **US3 (Phase 5)**: after US2 in `src/ui/mod.rs` order. T027 and T029 (encoder cut) are independent of the UI work.
- **US4 (Phase 6)**: depends only on Foundational (T008). It can run in parallel with US1 to US3 (only `src/activity/file.rs`).
- **US5 (Phase 7)**: T035 and T036 follow US4 (same file). T037 and T038 follow Foundational and the earlier `tests/activity_log.rs` edits.
- **Polish (Phase 8)**: after all stories.

### Within Each Story

- Tests are written first and fail before implementation.
- Types (T004) before encoder (T006) before `FileLog` (T008) before wiring (T010).
- All edits of `src/ui/mod.rs` are sequential. It is one very large file, so no task that edits it is [P].

### Parallel Opportunities

- T002 and T004 (different files).
- T010, T011, and T012 after T009.
- T013/T014 (`src/ui/mod.rs`) with T015 (`tests/activity_log.rs`).
- T021 and T022 with T020.
- T027 and T028 with T025/T026.
- US4 (`src/activity/file.rs`) in parallel with US1 to US3 for a second developer.
- T037 and T038 together.

---

## Parallel Example: Foundational

```text
Task: "Write the rfc3339_millis_* tests in src/clock.rs"
Task: "Create src/activity/mod.rs with Entry, ActivityLog, MemoryLog, NoActivityLog"
```

```text
Task: "LaunchDeps.activity in src/launch.rs"
Task: "ui/testing.rs service builders with activity"
Task: "tests/budgets.rs Services literal"
```

### User Story 3 tests (different files)

```text
Task: "Truncation tests in src/activity/encode.rs"
Task: "failed_branch_deletion_logs_gits_message in tests/activity_log.rs"
```

### Two developers

```text
Developer A: US1 -> US2 -> US3 (src/ui/mod.rs hook points)
Developer B: US4 -> US5 (src/activity/file.rs trim and mode)
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2 (the tree stays green, nothing is recorded yet).
2. Phase 3: US1 (session and workspace entries).
3. **Stop and validate**: `cargo test --lib activity_`, `cargo test --test activity_log`.

Note: US2 is also P1. The log must not ship before it, because the privacy promise holds "from the first entry" (spec US2). Treat US1 and US2 as the first release.

### Incremental Delivery

1. Setup and Foundational: types, encoder, append-only `FileLog`, wiring.
2. US1: the record of what the manager touched.
3. US2: prompts, with privacy proven (first release point).
4. US3: status changes and errors, with the cut of long entries.
5. US4: the size bound and the trim.
6. US5: owner-only mode, location, and failure isolation.
7. Polish: gates, residue, requirement map, scope.

### Parallel Team Strategy

After Phase 2, one developer takes US1 to US3 in `src/ui/mod.rs`, and a second takes US4 and US5 in `src/activity/file.rs`.

---

## Out of autonomous scope

Nothing. Every requirement is verified by automated tests in the container. macOS runs the same suite in the CI matrix (`.github/workflows/ci.yml`), which is not a task.

## Notes

- [P] tasks touch different files and have no dependency on an unfinished task.
- `src/ui/mod.rs` is one very large file. Its tasks (T009, T013, T014, T016 to T020, T023 to T026, T030 to T032) are never [P].
- Only `src/ui/mod.rs` calls `record`. `src/activity/` never calls a gateway, and gateways never call `record` (contract R1).
- Record an entry only after its action took effect (contract R3), and never change a notice, status, saved state, selection, or mode (contract R5).
- No prompt text, screen, preview, or `HostFailure` reaches an `Entry` (FR-006 to FR-008).
- No `unsafe`, and no `unwrap`, `expect`, or `panic` in library code. No new crate, setting, key, or saved-state field (FR-021).
- Commit after each task or logical group.
