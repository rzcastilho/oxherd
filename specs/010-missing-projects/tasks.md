---

description: "Task list for Missing Project Directories"
---

# Tasks: Missing Project Directories

**Input**: Design documents from `/specs/010-missing-projects/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/availability.md, contracts/main-screen.md, quickstart.md

**Tests**: Included. Constitution II requires tests first, and [quickstart.md](./quickstart.md) §2 maps every requirement to a named test. Write each test task before its implementation task and confirm it fails.

**Organization**: Tasks are grouped by user story so each story can be implemented and tested on its own.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: User story the task belongs to (US1 to US4)
- Paths are relative to the repository root. Single Rust package: library in `src/`, integration tests in `tests/`.
- Field citations name `data-model.md` and the exact `Entity.field`. Message ids (M-P-MISSING, …) and their exact texts are in [contracts/main-screen.md](./contracts/main-screen.md).
- Many tasks edit `src/ui/mod.rs`. They are not marked [P] against each other.

---

## Phase 1: Setup

**Purpose**: Known-good baseline and the shared test double.

- [X] T001 Run the gates of `specs/010-missing-projects/quickstart.md` §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`) and confirm exit 0 before any edit, so later failures are attributable.
- [X] T002 [P] Add the `#[cfg(test)]` fake `PathProbe` to the `fake` module of `src/projects/probe.rs` (research R-17): per-path `metadata_is_dir` and `git_entry` answers in a `RefCell<BTreeMap<PathBuf, …>>`, a `set` method to flip a path between passes, counters for both calls, and `Fault::denied()` for the permission-denied case.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The single availability rule, the timing field, the `App` state, and the refusal text. Every story reads these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T003 Create `src/projects/availability.rs` and declare `mod availability` in `src/projects/mod.rs`. Tests first, in the same file: `dir_state_classifies_each_probe_answer` (via `PathProbe`) and `a_removed_a_file_and_a_dangling_link_are_missing` (real `tempfile` dirs with `StdDirProbe`). Then implement `DirState` and `dir_state(probe, path)` as in data-model.md `DirState` (variants `Present`, `Missing`, `Inconclusive(io::Error)` and the probe answer each one is produced from).
- [X] T004 Add `ProjectCheck` and `ProjectList::checked(&self, probe, missing)` to `src/projects/availability.rs` (depends on T002, T003). Tests first: `a_pass_probes_each_project_once_in_order`, `an_inconclusive_probe_keeps_mark_and_flag`, `a_directory_without_git_updates_the_flag_and_stays_available`, `a_present_project_leaves_the_missing_set` (FR-009: a project in the input set whose probe answers Present is absent from `ProjectCheck.missing`, and its flag follows the `.git` answer). Fields per data-model.md `ProjectCheck.projects`, `ProjectCheck.flags_changed`, `ProjectCheck.missing`; probe-call counts per data-model.md validation rules for `ProjectCheck`.
- [X] T005 Make `ProjectList::with_rechecked_flags` in `src/projects/mod.rs` a thin wrapper over `checked` with an empty set, as data-model.md `ProjectCheck` validation rules state (depends on T004). The five existing `with_rechecked_flags` tests must pass unchanged.
- [X] T006 [P] Add `SessionTiming.project_check` to `src/sessions/stop.rs` (type and default from data-model.md `SessionTiming.project_check`). Add the field to every `SessionTiming` literal in `src/sessions/stop.rs` tests, `tests/sessions.rs`, and `tests/workspaces.rs`.
- [X] T007 Add `App.missing` and `App.next_check` to `src/ui/mod.rs`, initialised empty and `None` (types and meaning from data-model.md `App.missing`, `App.next_check`; never part of `SavedState`). Add `project_missing_line(name, path)` and `Notice::project_missing(name, path)` (M-P-MISSING, session notice, dismissed by the next non-Quit key) with a unit test asserting the exact contract text including the path.

**Checkpoint**: Foundation ready. `cargo test --lib projects` passes; user stories can start.

---

## Phase 3: User Story 1 - See that a project's directory is gone (Priority: P1) 🎯 MVP

**Goal**: A project whose directory disappears is marked `missing` in the list within seconds, and its sessions keep running untouched.

**Independent Test**: Launch with two running sessions in a temp-dir project, rename the directory, run one pass after `project_check`. The header shows `missing`, both rows keep status and time in status, no input was sent, and nothing was written. (quickstart scenario A steps 1–4)

### Tests for User Story 1 ⚠️ write first, confirm they fail

- [X] T008 [P] [US1] In `src/launch.rs` tests add `launch_marks_a_missing_project_before_the_first_frame` and `launch_with_inconclusive_probe_shows_no_mark` (FR-002, C-2).
- [X] T009 [US1] In `src/ui/mod.rs` add the `mod missing` tests block with the US1 tests: `check_runs_every_interval_without_live_sessions`, `no_check_is_scheduled_without_projects`, `removed_directory_is_marked_within_two_seconds`, `next_wake_includes_the_project_check`, `attached_sleep_ignores_the_project_check`, `no_check_runs_while_attached`, `list_after_detach_already_shows_the_mark` (`ScriptedClient`), `flag_change_is_saved_once`, `mark_change_alone_never_writes`, `failed_flag_save_raises_one_notice`, `inconclusive_pass_raises_no_notice`, `unassigned_group_is_never_checked_or_marked`, `session_exit_in_missing_project_shows_exited_and_keeps_mark` (US1-4: project marked, `ScriptedHost` reports one session gone on the next poll, the row's status becomes Exited, and the following pass leaves the project in `App.missing`), `restored_directory_clears_the_mark_and_opens_the_form` (FR-009, US4-1/2: marked project, `PathProbe` flipped to Present, one pass after `project_check`: mark gone, flag updated when `.git` is gone, `n` opens the form). Use `FakeTimer`, `PathProbe`, `ScriptedHost`; zero `SessionGateway` calls in every case (FR-008).
- [X] T010 [P] [US1] In `src/ui/render.rs` tests add snapshots `missing_header_unfolded_and_folded` and `key_summary_unchanged_for_missing_project` (contracts/main-screen.md §1).
- [X] T011 [P] [US1] Create `tests/missing_projects.rs` with `renamed_project_is_marked_and_its_sessions_keep_running` (quickstart scenario A steps 1–4: real git repo, two sessions on a throwaway tmux socket, `snapshot_dir`, `state.json` bytes unchanged, empty send-keys log). Add `restored_directory_clears_the_mark_and_new_session_works` (scenario A step 5: rename back, next pass, no `missing` in the rendered header, `n` opens the form). Reuse the host guard helpers in `tests/common/mod.rs`; add a helper there only if one is missing.
- [X] T011b [P] [US1] In `tests/budgets.rs` add the SC-006 budgets for the new pass, each asserting the mark so it fails before T013/T014: `idle_cpu_with_a_missing_project_stays_under_two_percent` (Linux only, like `ten_sessions_idle_cpu_under_two_percent`: two saved projects, one directory present and one never created, zero sessions, `run_launch` then `run` with `IdleFor` over a 6 s window so at least two passes run; thread CPU under 2% of the window, and the missing project's header shows `missing` at the end) and `ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second` (`SessionRig` with ten `sleep` sessions in `api` plus a second saved project whose path is never created; first draw within 1 s and its header shows `missing`). Extend `SessionRig` with the extra project; keep the existing budget tests unchanged.

### Implementation for User Story 1

- [X] T012 [P] [US1] In `src/launch.rs` step 5a call `checked(probe, &BTreeSet::new())` instead of `with_rechecked_flags`, keep the existing save and M-RECHECK-SAVE / M-SAVE-UNCONFIRMED handling, and set `app.missing = check.missing` before the first frame (R-04).
- [X] T013 [US1] Add `App::check_projects(now, services)` in `src/ui/mod.rs` with the schedule table of data-model.md `App.next_check`. It calls `checked` with the current `App.missing`, writes flags at most once per pass through `services.sink`, applies the flags in memory on a failed write, and raises M-RECHECK-SAVE or M-SAVE-UNCONFIRMED per contracts/availability.md §3. It never calls `SessionGateway` or `WorkspaceGateway` (R-05, R-08).
- [X] T014 [US1] In `src/ui/mod.rs` extend `next_wake` with the check due time and add `next_poll_wake` (today's `next_wake` body) for `wait_for_client` (R-06). Call `check_projects` from `run_with_screen` after `tick` and after `perform(effect)`. Make `after_attach` and `after_attach_unassigned` set `next_check = Some(now)` when projects exist (R-07). Update existing `next_wake` tests that expected `None` with projects and nothing live to expect the check's due time.
- [X] T015 [P] [US1] In `src/ui/render.rs` give `header_line` a `missing: bool` argument that prepends `  missing` to the tail, folded and unfolded, never for the Unassigned header (R-15, C-14, C-15). Pass `App.missing` membership at the call sites.
- [X] T016 [US1] Run `cargo test --lib projects`, `cargo test --lib ui::tests::missing`, `cargo test --lib ui::render`, `cargo test --lib launch`, `cargo test --test missing_projects`, and `cargo test --test budgets missing_project`. All US1 tests pass.

**Checkpoint**: User Story 1 works on its own and is the MVP.

---

## Phase 4: User Story 2 - Refuse new sessions in a missing project, with a reason (Priority: P1)

**Goal**: New session and Quick prompt on a missing project refuse with the exact C-8 text and create nothing.

**Independent Test**: Launch with a project whose path does not exist, press `n`. No form opens, one M-P-MISSING notice with the path is shown, zero host or workspace calls, no write. Any non-Quit key dismisses it. (quickstart scenario B)

### Tests for User Story 2 ⚠️ write first, confirm they fail

- [X] T017 [US2] In `src/ui/mod.rs` `mod missing` add: `new_session_on_missing_project_is_refused` (header, session row, and zero-session project), `quick_prompt_on_missing_header_is_refused`, `quick_prompt_on_running_row_of_missing_project_opens`, `attach_on_running_row_of_missing_project_attaches` (US2-5: `Enter` yields the same attach effect as for an available project, no notice), `stop_on_running_row_of_missing_project_stops` (US2-5: `S` asks the existing stop question and confirming sends the same stop request to `ScriptedHost` as for an available project, no notice), `missing_refusal_comes_before_limit_and_no_tool`, `missing_refusal_is_dismissed_by_the_next_key`, `confirm_in_vanished_directory_is_refused_inline`, `confirm_with_inconclusive_probe_keeps_os_error`, `refusal_notice_stays_after_the_mark_clears` (US4-3: refuse `n`, flip `PathProbe` to Present, one pass: the M-P-MISSING notice is still shown until the next non-Quit key). Change the existing test asserting the old `p` text "does not exist or is not a directory" to assert M-P-MISSING.
- [X] T018 [P] [US2] In `tests/missing_projects.rs` add the scenario B test (`new_session_on_missing_project_is_refused_without_side_effects`: path never created, `Mode::Browse`, notice equals M-P-MISSING, no host create request, `state.json` unchanged).

### Implementation for User Story 2

- [X] T019 [US2] In `App::open_session_form` (`src/ui/mod.rs`) refuse first when `self.missing` holds the selected project (push `Notice::project_missing`, open no form), then keep no-tool and limit checks in order. In the `check_dir` branch (`p` on a header) use `dir_state`: Missing adds the mark and pushes M-P-MISSING; Inconclusive keeps today's M-S-NO-DIR; Present opens the form (R-10, contracts/availability.md §5).
- [X] T020 [US2] In `App::start_session` (`src/ui/mod.rs`) replace the directory check with `dir_state`: Missing inserts the project id into `App.missing` and returns `StartError::Inline(vec![project_missing_line(…)])` before any workspace or host action; Inconclusive keeps `no_dir_lines(path, Some(&error))` and leaves the mark unchanged (R-11, C-9).
- [X] T021 [US2] Run `cargo test --lib ui::tests::missing` and `cargo test --test missing_projects`. All US2 tests pass.

**Checkpoint**: User Stories 1 and 2 both work independently.

---

## Phase 5: User Story 3 - Delete a session of a missing project without being blocked (Priority: P2)

**Goal**: Delete in a missing project names the skipped checks, ends the agent if running, removes only the record, and touches no file.

**Independent Test**: Real repo, one isolated Exited session, rename the project directory, run a pass, press `X`. M-P-MISSING-DELETE is shown with no counts. `k` removes the record from the list and `state.json`. Worktree folder and `oxherd/<name>` branch remain, and M-P-MISSING-DELETED names them. (quickstart scenario C)

### Tests for User Story 3 ⚠️ write first, confirm they fail

- [X] T022 [US3] In `src/ui/mod.rs` `mod missing` add (recording workspace fake, zero `WorkspaceGateway` calls asserted): `missing_isolated_delete_needs_k`, `missing_delete_keeps_workspace_and_says_so`, `untouched_workspace_of_missing_project_is_kept`, `missing_question_answered_after_directory_returns_touches_nothing`, `removing_choice_reasks_when_project_goes_missing`, `last_session_deleted_project_stays_marked_and_removable`, plus a plain-variant (`y`) confirm test.
- [X] T023 [P] [US3] In `src/ui/render.rs` tests add snapshots `missing_isolated_delete_question` (Working and not Working, no counts) and `missing_plain_delete_question` (running and not running) from contracts/main-screen.md §4a and §4b.
- [X] T024 [P] [US3] In `tests/missing_projects.rs` add `delete_in_missing_project_leaves_worktree_and_branch` (scenario C, `snapshot_dir` and `git branch` before and after).

### Implementation for User Story 3

- [X] T025 [US3] In `src/ui/mod.rs` add `DeleteDecision::ProjectMissing { id, path }` and `PlainProjectMissing { id, path }` (data-model.md `DeleteDecision` rows: `ProjectMissing`, `PlainProjectMissing`; `exceeds` false), `DeleteChoice::KeepUnchecked` and `DeleteChoice::removes_workspace()` (data-model.md `DeleteChoice`), `Notice::deleted_project_missing(name, workspace, path)` (M-P-MISSING-DELETED), and the line builders `missing_delete_lines`, `missing_plain_line` (running clause on `status.is_live()`, R-16).
- [X] T026 [US3] In `App::request_delete` (`src/ui/mod.rs`) choose the new variants when `self.missing` holds the session's project, with no `workspaces.inspect` call; otherwise run the existing logic unchanged. Wire keys: `k` → `KeepUnchecked` for `ProjectMissing`, `y` → `Delete` for `PlainProjectMissing`, every other key or modifier cancels (R-12).
- [X] T027 [US3] In `App::finish_delete` (`src/ui/mod.rs`) replace `!= DeleteChoice::Keep` tests with `removes_workspace()`. Before re-inspection, `dir_state` Missing adds the mark and, in Browse mode only, re-asks as `ProjectMissing` with nothing removed. After a `KeepUnchecked` removal of a session whose workspace was not recorded as removed, push M-P-MISSING-DELETED (R-13, C-11, C-13).
- [X] T028 [US3] In `App::remove_untouched_workspaces` (`src/ui/mod.rs`) call `dir_state` before `workspaces.inspect`: Missing adds the mark and skips, Inconclusive skips; the workspace record is kept (R-14, C-12).
- [X] T029 [US3] In `src/ui/render.rs` render the two new decisions: question lines from the builders of T025, and map them to the existing `ConfirmDeleteUnverified` and `ConfirmDelete` key-summary states so `src/ui/keys.rs` texts stay unchanged.
- [X] T030 [US3] Run `cargo test --lib ui`, `cargo test --test missing_projects`, and the existing 004 delete tests in `tests/workspaces.rs` (FR-017: unchanged behavior for available projects). All pass.

**Checkpoint**: User Stories 1 to 3 work independently.

---

## Phase 6: User Story 4 - The mark clears when the directory returns (Priority: P2)

**Goal**: Restoring the directory clears the mark within one interval, and New session works again without a restart.

**Independent Test**: From a marked project, recreate the directory with a `.git` entry, run one pass. The mark and the repository flag are correct, `n` opens the form, and nothing was written. (quickstart scenario A step 5)

### Tests for User Story 4 ⚠️ written earlier, before the code they cover

The code that clears the mark is written in T004 and T013, and the refusal in T019. So the US4 tests are written in the test tasks before that code, where each one fails first: `a_present_project_leaves_the_missing_set` (T004), `restored_directory_clears_the_mark_and_opens_the_form` (T009), `restored_directory_clears_the_mark_and_new_session_works` (T011), `refusal_notice_stays_after_the_mark_clears` (T017). This phase adds no test.

### Verification for User Story 4

- [X] T031 [US4] Run `cargo test --lib projects::availability` and `cargo test --lib ui::tests::missing` and confirm `a_present_project_leaves_the_missing_set`, `restored_directory_clears_the_mark_and_opens_the_form`, and `refusal_notice_stays_after_the_mark_clears` pass.
- [X] T032 [US4] Run `cargo test --test missing_projects` and confirm `restored_directory_clears_the_mark_and_new_session_works` passes.
- [X] T033 [US4] No new code is expected. If a test of T031 or T032 fails, fix `check_projects` in `src/ui/mod.rs` so that Present clears the mark and updates the flag in one pass.

**Checkpoint**: All four user stories work independently.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T034 [P] Run `cargo test --test budgets`: the new SC-006 budgets of T011b (`idle_cpu_with_a_missing_project_stays_under_two_percent`, `ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second`) and the existing ones, unchanged. Fix the schedule if any fails.
- [X] T035 Run the four gates of `specs/010-missing-projects/quickstart.md` §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). All exit 0.
- [X] T036 Run the tmux residue check from `specs/010-missing-projects/quickstart.md` §1 and confirm it exits 0 (no leaked `oxherd-t` or `oxherd` servers).
- [X] T037 Walk quickstart scenarios A to D (`specs/010-missing-projects/quickstart.md` §3) against the named tests and confirm each row of the §2 requirement map has a passing test. Confirm no `unwrap`/`expect`/`panic`/`unsafe`/`cfg(target_os)` was added in the changed files.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T002 can run parallel to T001.
- **Foundational (Phase 2)**: after Setup. Blocks all user stories. Order: T003 → T004 → T005; T006 and T007 are independent of that chain (T007 only needs T006 if the `App` constructor reads `SessionTiming`).
- **User Stories (Phase 3 to 6)**: after Foundational.
  - US1 and US2 are both P1. US2 is independent of US1 in behavior, but both edit `src/ui/mod.rs`, so run them one after the other.
  - US3 needs only Foundational (it uses `App.missing`; a test marks a project by setting the set directly or by a pass from US1). Run it after US1 for the simplest path.
  - US4 needs the pass of US1 (T013).
- **Polish (Phase 7)**: after the desired stories are complete.

### Within Each Story

- Tests are written first and must fail.
- Data types before behavior (T025 before T026 to T028).
- `src/ui/mod.rs` tasks run in the order listed; render and integration-test tasks marked [P] run beside them.

### Parallel Opportunities

- T001 and T002.
- T006 beside the T003 to T005 chain.
- US1 tests: T008, T010, T011, T011b (T009 edits `src/ui/mod.rs`, so it is not parallel with other `src/ui/mod.rs` tasks). US1 implementation: T012 and T015 beside T013 and T014.
- US2: T018 beside T017.
- US3: T023 and T024 beside T022.
- US4: none; T031 and T032 both run cargo.
- T034 beside T035 only if the machine has room; both run cargo, so prefer sequential.

---

## Parallel Example: User Story 1

```bash
# Different files, launch together:
Task: "launch tests in src/launch.rs"                         # T008
Task: "header snapshots in src/ui/render.rs"                  # T010
Task: "integration test in tests/missing_projects.rs"         # T011
Task: "SC-006 budgets in tests/budgets.rs"                     # T011b

# After tests exist, different files:
Task: "launch step 5a in src/launch.rs"                       # T012
Task: "header_line missing word in src/ui/render.rs"          # T015
# T013 then T014 edit src/ui/mod.rs in order
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1 and Phase 2.
2. Complete Phase 3 (US1).
3. **Stop and validate**: scenario A steps 1–4, `cargo test --lib ui::tests::missing`.

The mark alone is useful, but the refusal of US2 is the safety promise. Ship US1 and US2 together when possible (both P1).

### Incremental Delivery

1. Setup + Foundational → foundation ready.
2. US1 → mark visible (MVP).
3. US2 → creation refused with a reason.
4. US3 → Delete works in a missing project.
5. US4 → recovery verified.
6. Polish gates.

---

## Notes

- [P] tasks touch different files and have no dependency on an incomplete task.
- Never touch disk for a missing project: no `WorkspaceGateway` call for either missing Delete question, no removal for `KeepUnchecked`, no untouched removal (FR-006, FR-016).
- A pass never calls `SessionGateway` (FR-008). Availability is never saved (FR-001).
- macOS verification is CI only (`.github/workflows/ci.yml`); the real unmounted drive and case-insensitive volume checks are out of autonomous scope (plan.md).
- Commit after each task or logical group.
