---

description: "Task list for Sleep, Wake, and Machine Restart"
---

# Tasks: Sleep, Wake, and Machine Restart

**Input**: Design documents from `/specs/009-sleep-wake-and-reboot/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/wake.md, contracts/restart.md, quickstart.md

**Tests**: Included. The plan and constitution II require test-first work, and the spec (SC-009) requires an injected clock, a fake host, and no real sleep. Test names are taken from [quickstart.md](./quickstart.md) §2. Write each test group first and see it fail (or, for pinned behavior that already holds, see it pass for the right reason) before the matching implementation task.

**Organization**: Tasks are grouped by user story. US1 and US2 both edit `src/ui/mod.rs`, so their `src/ui/mod.rs` tasks are not marked [P] against each other.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: User story of spec.md (US1 to US5)
- Field citations use `data-model.md` and the exact `Entity.field`. The canonical rule is there; a task states only what it adds.

## Path Conventions

Single Rust package. Library in `src/`, integration tests in `tests/`, shared helpers in `tests/common/mod.rs`. Gates: the four commands in [quickstart.md](./quickstart.md) §1.

---

## Phase 1: Setup

**Purpose**: Know the baseline before any change

- [X] T001 Run the four gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) on the unchanged branch. Confirm exit 0 so later failures belong to this feature.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Shared types and test doubles that every story uses

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [X] T002 Add the field `wake_window: Duration` to `SessionTiming` in `src/sessions/stop.rs` with default `2 s` in `impl Default`, as `data-model.md` `SessionTiming.wake_window` defines it. Add `wake_window: Duration::from_secs(2)` to the `TIMING` literal in the `tests` module of the same file. `tests/sessions.rs`, `tests/workspaces.rs`, and `tests/budgets.rs` use `SessionTiming::default()` or helpers, so no literal there needs the field. Run `cargo build --all-targets` to confirm no other literal is missing it.
- [X] T003 [P] Add `SharedClock` to `src/ui/testing.rs`: a `Clock` over `Rc<Cell<SystemTime>>` with `set(SystemTime)` and `advance(Duration)`, placed next to `FakeTimer` (research R-12, data-model.md "SharedClock"). Do not change `FixedClock` in `src/clock.rs`.
- [X] T004 [P] Create `src/status/wake.rs` and declare `pub mod wake;` in `src/status/mod.rs`. Write the unit tests first: `bounded_start_*` for Waiting/Idle with activity inside, below (`< lower`), and above (`> upper`) the span, with no activity, and for Working, Exited, and Starting; plus `WakeSpan::start` at both bounds and a damaged pair `lower > upper` that returns `upper` with no panic. Then implement `WakeSpan { before: u64, at: u64 }` (`data-model.md` `WakeSpan.before`, `WakeSpan.at`) and `bounded_start(status, activity, lower, upper) -> u64` (`a.max(lo).min(hi)` order, no panic path) and `WakeSpan::start(status, activity)` per `contracts/wake.md` §5.
- [X] T005 Make `launch_status_start` in `src/ui/mod.rs` delegate to `crate::status::wake::bounded_start(status, activity, saved_start, launched_at)`. Keep its signature and doc comment. The existing `launch_status_start` tests must pass unchanged (FR-011, research R-06). Depends on T004.

**Checkpoint**: `cargo test --lib` is green and `SessionTiming.wake_window`, `SharedClock`, `bounded_start` exist.

---

## Phase 3: User Story 1 - Close the lid, open it later, see an accurate list with one bell (Priority: P1) 🎯 MVP

**Goal**: After a wake, every row refreshes from the current screens and at most one bell sounds for the changes found, with no input sent to any session.

**Independent Test**: Scenario A in quickstart.md §3 (`lid_close_two_working_both_idle_one_bell`): two Working sessions, wall clock +3600 s, both screens go Idle, first tick after the gap shows Working and no bell, the next tick shows both Idle and exactly one bell.

### Tests for User Story 1 ⚠️ Write first, see them fail

- [X] T006 [P] [US1] In the `tests` module of `src/status/bell.rs`, add the pure `BellState` cases of `contracts/wake.md` §4, using plain `Duration`s and `woke(now, 2 s)`: `wake_window_rings_once_for_changes_on_different_ticks` (B1, B2), `wake_window_bound_is_inclusive` (B3), `after_window_ordinary_rules_apply` (B4, B5), `second_wake_opens_a_new_window`, `pre_sleep_ring_does_not_absorb_wake_bell` (B6), `quiet_change_does_not_use_up_wake_bell` (B7, B8, B13), `wake_with_bell_off_rings_nothing` (B10), `undecided_baseline_stays_silent_at_wake` (B12), and an Exited-only case (B11) and a no-change case (B9) that return false. Today's code fails B3, B4's window part, and B6.
- [X] T007 [US1] In a new `mod wake` inside the `tests` module of `src/ui/mod.rs`, add the end-to-end wake tests built on `Rig`, `ScriptedHost`, `FakeTimer`, `RecordingBell`, and `SharedClock`: `lid_close_two_working_both_idle_one_bell` (scenario A, US1-1, SC-001), `wake_with_n_sessions_changing_rings_once` (N = 2, 5, 10 with staggered settle, Idle and Waiting mixed, SC-002, US1-2), `no_change_during_sleep_rings_nothing` (US1-3, US1-4, SC-003), `wake_check_observes_every_screen_in_the_same_tick` and `change_found_at_wake_shows_on_the_next_tick` (FR-002, FR-003), `pre_sleep_sighting_does_not_count_after_wake` (FR-004), `wake_rows_update_individually_bell_merged` (FR-009), `exited_during_sleep_is_silent` (B11, US1 edge case), `bell_off_wake_rings_nothing` (US1-7), `after_window_change_rings_on_its_own` (SC-008, US1-5), and `ring_just_before_sleep_does_not_absorb_wake_bell` (SC-010). Run only after T006 is written; they fail until T009 and T010 are done.
- [X] T008 [US1] In `mod wake` of `src/ui/mod.rs`, add the safety and continuity tests: `wake_calls_only_liveness_and_screens` (asserts every recorded `HostCall` is `Liveness` or `Screens` and `notices` is unchanged; FR-001, FR-013a), `held_prompt_sent_at_first_idle_after_wake` (never on the wake check itself), `stop_in_progress_does_not_escalate_because_of_sleep` (a Stop started at timer T plus a long wall gap sends no kill before T + grace by `FakeTimer`), `wake_while_attached_keeps_attached_quiet_and_rings_once` (`ScriptedClient` + `SharedClock`, B7, US1-6), and `wake_saves_no_new_field` (saved JSON keys equal before and after a wake; FR-020). Same file as T007, so run after it.

### Implementation for User Story 1

- [X] T009 [US1] In `src/status/bell.rs`, add `WakeWindow { until: Duration, rung: bool }` (`data-model.md` `WakeWindow.until`, `WakeWindow.rung`), the field `BellState.wake: Option<WakeWindow>` (`data-model.md` `BellState.wake`), and `BellState::woke(&mut self, now: Duration, window: Duration)`, which clears `last_rung` and replaces any open window with `until = now + window`, bound included. Change `decide` in the order of `data-model.md` "Changed method": bell-off first with no state change, expire `attached`, expire the window when `now > until`, compute ringing candidates (unchanged), then the window step (first ringing tick sets `rung` and `last_rung` and rings, later ticks return false and do not touch `last_rung`), else ordinary coalescing. Make T006 pass.
- [X] T010 [US1] In `App::poll_host` of `src/ui/mod.rs`, call `self.bell.woke(now, services.timing.wake_window)` when `is_wall_gap(before, wall, timing.poll)` is true, after `forget_pending()` and before `ring_bell` of the same tick (`contracts/wake.md` §2 steps 2 and 3). Add no host call and no notice. Make T007 and T008 pass. Depends on T009.

**Checkpoint**: US1 works alone. Rows refresh, one bell sounds per wake window, and the wake path calls only `Liveness` and `Screens`.

---

## Phase 4: User Story 2 - Time in status counts the time asleep (Priority: P1)

**Goal**: Time in status is wall-clock time across a sleep. A status that changed during sleep starts inside `[last tick before the gap, wake check]`. A status that did not change keeps its start.

**Independent Test**: With an injected wall clock and a Waiting screen, a session Waiting for 40 minutes (30 asleep) shows `40m` after the wake check and was not reset (`waiting_forty_minutes_thirty_asleep_shows_40m`).

### Tests for User Story 2 ⚠️ Write first

- [X] T011 [P] [US2] In the `tests` module of `src/status/elapsed.rs`, add `future_start_shows_zero_seconds` (start = now + 60 shows `0s`), `three_day_gap_shows_3d`, `u32_max_gap_does_not_panic` (`u32::MAX` seconds shows `49710d`), and `u64_max_does_not_panic` for `format_elapsed(u64::MAX)` (research R-08, FR-012, SC-005). No code change is expected.
- [X] T012 [US2] In `mod wake` of `src/ui/mod.rs` (after T008), add: `waiting_forty_minutes_thirty_asleep_shows_40m` (render snapshot with `TestBackend`), `unchanged_status_keeps_start_across_wake` (US2-3, FR-010), `changed_during_sleep_starts_at_activity_clamped` (activity inside, below, above, and absent for Waiting/Idle, and Working at `at`; FR-011, `contracts/wake.md` §5), `woken_launch_record_uses_wake_rule` (a session in both `found_at_launch` and `woken` takes the wake start; R-07), `woken_leaves_after_hold_agreeing_observations` and `woken_leaves_when_session_ends`, `slow_settle_after_window_still_uses_wake_start` (a change after the 2 s window but before `HOLD` agreement), and `backward_clock_is_not_a_wake_and_shows_0s` (US2-4). The wake-start tests fail until T013.

### Implementation for User Story 2

- [X] T013 [US2] In `src/ui/mod.rs`, add `App.wake: Option<WakeSpan>` and `App.woken: BTreeSet<SessionId>` (`data-model.md` `App.wake`, `App.woken`), both empty at construction. In `poll_host`, when the wake gap is seen, build the span with `if let Some(before)` from the previous `last_tick_wall` and `at = wall` (`data-model.md` `WakeSpan.before`, `WakeSpan.at`; no `unwrap`), set `woken` to the records that are live and listed Alive in this tick's liveness answer, and replace any earlier span and set. In `observe`, for a change with a new start of a session in `woken`, take `span.start(shown.status, activity)` (activity from this tick's listing, as the launch path does), remove it from `woken`, and let this rule win over `found_at_launch` (R-07). After `advance()`, remove a woken session with `observation.agreeing >= HOLD`. Drop ended sessions from `woken`, and set `wake = None` when `woken` is empty. A marker-only change (`change.since == None`) must not touch `woken`. Make T012 pass. Depends on T004 and T010 (same function).

**Checkpoint**: US1 and US2 both pass. Times are honest across sleep.

---

## Phase 5: User Story 3 - After a machine restart every session shows Exited and the workspaces are intact (Priority: P1)

**Goal**: Pin the existing launch reconciliation for a restart, with real worktrees and a private throwaway tmux socket. No product code change is expected.

**Independent Test**: Scenario C in quickstart.md §3: five records on real worktrees, launch against a socket with no server, all five rows Exited, workspaces and branches intact.

### Tests for User Story 3 ⚠️

- [X] T014 [US3] Create `tests/machine_restart.rs` with the shared rig, following `tests/state_recovery.rs` (`HostGuard`, `run_launch`, `FixedClock` at `FIXED_SECONDS`, `seed_state`, `snapshot_dir`, `git_init`, `git_worktree_add`, `serialized`). The rig makes a `tempfile` git project, five worktrees on `oxherd/<name>` branches, and a saved state of five records (Working, Waiting, Idle, Starting, and an Exited one with `status_since = None`) written through the store API. Add helpers for rows, branch listings (`git branch --list`), and a recording bell.
- [X] T015 [US3] In `tests/machine_restart.rs`, add `restart_shows_every_record_exited_no_server` and `restart_shows_every_record_exited_empty_server` (a server started on the socket with no sessions, killed on drop). Assert five Exited rows, `status_since = FIXED_SECONDS` for the four that were not Exited and `None` for the saved Exited one, and project, name, branch, and tool unchanged (FR-014, FR-016, SC-006, `contracts/restart.md` §2). Depends on T014.
- [X] T016 [US3] In `tests/machine_restart.rs`, add `restart_launch_changes_no_workspace_or_branch` (`snapshot_dir` before and after equal except the state file, all five branches still listed, no record dropped; FR-015) and `restart_launch_rings_no_bell_and_shows_no_notice` (the host-lost message is not shown; FR-017). Depends on T014.
- [X] T017 [US3] In `tests/machine_restart.rs`, add `relaunch_after_restart_shows_same_rows` (second launch, same rows, no second save; US3-5) and `restart_with_missing_workspace_launches_exited` (one worktree folder removed by hand, launch does not fail, row still Exited; US3-6). Depends on T014.

**Checkpoint**: US3 pinned. The product code needs no change. If any test fails, treat it as a regression of 008 and fix it in `src/launch.rs` (FR-019).

---

## Phase 6: User Story 4 - Clean up after a restart with the normal Delete flow and start over (Priority: P2)

**Goal**: After a restart, Delete keep and Delete remove work as today, a new session starts normally, and no action reuses an Exited workspace.

**Independent Test**: Scenario D in quickstart.md §3.

### Tests for User Story 4 ⚠️

- [X] T018 [US4] In `tests/machine_restart.rs`, add `restart_then_delete_keep_and_remove_then_new_session` using the workspace rig pattern of `tests/workspaces.rs` (`ask_to_delete`, `wait_for_deletion`, `oxherd_branches`, `worktree_paths`): delete row 1 keeping its workspace (folder and branch stay, row gone), delete row 2 removing it with an uncommitted file (warning text shows, then folder and branch go after confirmation), then create a new session whose name does not collide with the kept workspace (FR-018, SC-007, US4-1 to US4-3). Depends on T015.
- [X] T019 [P] [US4] In `src/ui/mod.rs` and `src/ui/keys.rs`, verify that the existing tests cover US4-4 and US4-5: the Stop-on-Exited notice `"<name>" has exited; only Delete (X) is available.` and the `BrowseExited` key summary with no "start in same workspace" action. If a test is missing, add `stop_on_exited_shows_only_delete_notice` in the `tests` module of `src/ui/mod.rs` and `exited_summary_offers_no_new_session_in_workspace` in `src/ui/keys.rs`. Add no product code.

**Checkpoint**: US4 passes. The restart recovery path is complete with no new concept.

---

## Phase 7: User Story 5 - An agent that lost its network during sleep shows whatever state it lands in (Priority: P3)

**Goal**: Pin the boundary that the manager shows only what ordinary detection gives, with no added status, notice, retry, or input.

**Independent Test**: A connection-error screen with an input prompt after the gap shows the ordinary status, and no extra host call.

### Tests for User Story 5 ⚠️

- [X] T020 [P] [US5] If no connection-error sample exists in `tests/samples/claude_code/`, add `idle-network-error.screen` there (an error line above the input prompt, no secrets), following the format of `tests/samples/claude_code/idle-empty.screen`. Register it in the sample table of `tests/detection_samples.rs` (entries like `("idle-empty", "idle")`, which also checks that every file in the directory is listed) with the status the ordinary classifier returns, and add no detection rule.
- [X] T021 [US5] In `mod wake` of `src/ui/mod.rs`, add `network_error_screen_after_wake_shows_ordinary_status` (US5-1: the row shows the ordinary status and the wake bell rules apply), `ambiguous_screen_after_wake_shows_working` (US5-2), and an assertion that the host calls hold only `Liveness` and `Screens`, with no `SendText` or retry (US5-3, FR-013). Depends on T020 and T012.

**Checkpoint**: All five stories pass.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Gates and regression checks across stories

- [X] T022 [P] Confirm `tests/architecture.rs` passes with no new `cfg(target_os)`, no `unsafe`, and no `unwrap`/`expect`/`panic` in the new library code of `src/status/wake.rs`, `src/status/bell.rs`, and `src/ui/mod.rs` (FR-021, constitution VII).
- [X] T023 [P] Confirm `tests/budgets.rs` (`ten_sessions_launch_is_interactive_within_one_second`) still passes, and that the wake path adds no host call beyond one `liveness()` and at most one `screens()` per tick (FR-022).
- [X] T024 Run the four gates of quickstart.md §1, the per-area commands (`cargo test --lib status::wake`, `status::bell`, `status::elapsed`, `ui::tests::wake`, and `cargo test --test machine_restart`), and the residue check of quickstart.md §1. All must exit 0.
- [X] T025 Walk the requirement → test map in quickstart.md §2 and confirm every named test exists. Rename any test that was renamed, in quickstart.md, so each row keeps one exit-code check.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup. Blocks every story.
- **US1 (Phase 3)**: after Phase 2. MVP.
- **US2 (Phase 4)**: after Phase 2. T013 edits `poll_host`, so it follows T010 (same function).
- **US3 (Phase 5)**: after Phase 2 only. It needs no product code and can run in parallel with US1 and US2 (separate file, `tests/machine_restart.rs`).
- **US4 (Phase 6)**: T018 after T015. T019 is independent.
- **US5 (Phase 7)**: T021 after T012 (same test module, wake start in place).
- **Polish (Phase 8)**: after all wanted stories.

### Within Each Story

- Tests first, and see them fail (or pass for the right reason where behavior already exists).
- Pure types before `App` wiring (`bell.rs`, `wake.rs` before `ui/mod.rs`).
- A story is done when its Independent Test passes.

### Task-level notes

- T002 → T009, T010 (`wake_window` is read in `poll_host`).
- T004 → T005, T013.
- T006 → T009. T007, T008 → T010. T012 → T013.
- T014 → T015, T016, T017. T015 → T018.
- T007, T008, T012, T021 share `src/ui/mod.rs` (one `mod wake`) and run in that order.

## Parallel Opportunities

- Phase 2: T003 and T004 in parallel after T002 is started (different files).
- Phase 3: T006 (`src/status/bell.rs`) in parallel with T011 (`src/status/elapsed.rs`) and with T014 to T017 (`tests/machine_restart.rs`).
- US3 can be staffed by one developer while another does US1 then US2.
- T019, T020, T022, and T023 are independent of each other.

### Parallel Example: after Phase 2

```text
Task: "T006 bell window unit tests in src/status/bell.rs"
Task: "T011 elapsed edge tests in src/status/elapsed.rs"
Task: "T014 restart rig in tests/machine_restart.rs"
Task: "T020 network-error sample in tests/samples/claude_code/"
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Phase 1 and Phase 2.
2. Phase 3 (US1): the wake bell window. This ends the bell burst after a wake.
3. **Stop and validate**: scenario A and `cargo test --lib status::bell ui::tests::wake`.

### Incremental Delivery

1. Setup + Foundational.
2. US1: one bell per wake.
3. US2: honest time in status across sleep.
4. US3 and US4: restart behavior pinned end to end (tests only).
5. US5: network-error boundary pinned.
6. Polish gates.

Each story adds value without breaking the previous ones. US3 and US4 add no product code, so they can land at any point after Phase 2.

## Out of autonomous scope (not tasks)

Operator checks from plan.md: a real lid close on Linux and macOS, a real reboot with Claude Code sessions, and the macOS CI job.

## Notes

- Constrained fields are cited from `data-model.md`: `SessionTiming.wake_window` (T002), `WakeSpan.before` and `WakeSpan.at` (T004, T013), `WakeWindow.until` and `WakeWindow.rung` (T009), `BellState.wake` (T009), `App.wake` and `App.woken` (T013).
- No `state.json` change, no new crate, no `cfg(target_os)`.
- Commit after each task or logical group.
