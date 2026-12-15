# Quickstart: Validating Sleep, Wake, and Machine Restart

**Feature**: 009 | **Plan**: [plan.md](./plan.md) | **Contracts**: [wake](./contracts/wake.md), [restart](./contracts/restart.md) | **Data model**: [data-model.md](./data-model.md)

Everything here runs in the `autonomous` container. Nothing needs a human, a real sleep, a real
reboot, a real agent tool, or the network (SC-009). The tests replace them as follows:

- **Sleep**: an injected wall clock that jumps (`FixedClock` swap, or the new `SharedClock`).
- **Poll timer**: `FakeTimer`.
- **Agent screens**: `ScriptedHost` scripted screens and listings.
- **Bell**: `RecordingBell`.
- **Reboot**: a private throwaway tmux socket with no server, or with an empty server, plus real
  temporary git repositories and worktrees.

## 1. Gates (all must exit 0)

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run. It is the same check as in 008 quickstart §1 and covers every
throwaway tmux socket:

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

Run only this feature's tests while iterating:

```sh
cargo test --lib status::wake
cargo test --lib status::bell
cargo test --lib status::elapsed
cargo test --lib ui::tests::wake
cargo test --test machine_restart
```

## 2. Requirement → test map

Test names are the intended names. `tasks.md` may refine them, but it must keep one exit-code
check per row. "unit" means `#[cfg(test)]` in the named file. "real" means a real tmux server on
a private throwaway socket.

| Requirement | Test (file) | Kind |
|---|---|---|
| FR-001, SC-003: no input, create, remove, or attach because of a wake | `wake_calls_only_liveness_and_screens` (`src/ui/mod.rs`, `mod wake`) | unit |
| FR-002: gap rule 2 s / 3 s / 1 h / backward | `wall_gap_clears_pending` (existing, `src/status/mod.rs`) | unit |
| FR-002, FR-003: refresh in the same tick, shown on the next | `wake_check_observes_every_screen_in_the_same_tick`, `change_found_at_wake_shows_on_the_next_tick` (`src/ui/mod.rs`) | unit |
| FR-004: a frozen pre-sleep screen cannot confirm | `a_long_wall_gap_restarts_the_hold` (existing), `pre_sleep_sighting_does_not_count_after_wake` (`src/ui/mod.rs`) | unit |
| FR-005, FR-006: one bell in the window, first non-quiet change | `wake_window_rings_once_for_changes_on_different_ticks` (B2), `wake_window_bound_is_inclusive` (B3), `quiet_change_does_not_use_up_wake_bell` (B7, B13) (`src/status/bell.rs`) | unit |
| FR-007, SC-008: after the window, ordinary rules; a new wake opens a new window | `after_window_ordinary_rules_apply` (B4, B5), `second_wake_opens_a_new_window` (`src/status/bell.rs`) | unit |
| FR-008, SC-010: a pre-sleep ring does not absorb the wake bell; bell off; baseline; Exited | `pre_sleep_ring_does_not_absorb_wake_bell` (B6), `wake_with_bell_off_rings_nothing` (B10), `undecided_baseline_stays_silent_at_wake` (B12) (`src/status/bell.rs`); `exited_during_sleep_is_silent` (B11, `src/ui/mod.rs`) | unit |
| FR-009: rows update individually | `wake_rows_update_individually_bell_merged` (`src/ui/mod.rs`) | unit |
| FR-010, SC-004: time counts sleep; unchanged keeps start | `waiting_forty_minutes_thirty_asleep_shows_40m`, `unchanged_status_keeps_start_across_wake` (`src/ui/mod.rs`) | unit + render snapshot |
| FR-011: wake start clamp | `bounded_start_*` (inside, below, above, none, Working) (`src/status/wake.rs`); `changed_during_sleep_starts_at_activity_clamped`, `woken_launch_record_uses_wake_rule` (`src/ui/mod.rs`) | unit |
| FR-011: launch rule unchanged | existing `launch_status_start` tests (`src/ui/mod.rs`) | unit |
| FR-012, SC-005: backward clock, multi-day, overflow | `future_start_shows_zero_seconds`, `three_day_gap_shows_3d`, `u32_max_gap_does_not_panic` (`src/status/elapsed.rs`); `backward_clock_is_not_a_wake_and_shows_0s` (`src/ui/mod.rs`) | unit |
| FR-013, US5: network error screen gets ordinary status, no extra action | `network_error_screen_after_wake_shows_ordinary_status` (`src/ui/mod.rs`, fixture `tests/samples/claude_code/` connection-error screen, or a scripted screen) | unit |
| FR-013a: no wake notice | `wake_calls_only_liveness_and_screens` (asserts `notices` unchanged) | unit |
| FR-013a: held prompt delivered under the 007 rule | `held_prompt_sent_at_first_idle_after_wake` (`src/ui/mod.rs`) | unit |
| FR-013a: Stop continues on the poll timer | `stop_in_progress_does_not_escalate_because_of_sleep` (`src/ui/mod.rs`) | unit |
| FR-013a, US1-6: wake while attached | `wake_while_attached_keeps_attached_quiet_and_rings_once` (`src/ui/mod.rs`, `ScriptedClient` + `SharedClock`) | unit |
| US1-1, SC-001: two Working, both Idle, one bell | `lid_close_two_working_both_idle_one_bell` (`src/ui/mod.rs`) | unit |
| US1-2, SC-002: Idle and Waiting; 2..10 sessions | `wake_with_n_sessions_changing_rings_once` (N = 2, 5, 10, staggered settle) (`src/ui/mod.rs`) | unit |
| FR-014, FR-016, SC-006: five records Exited, `status_since` rule | `restart_shows_every_record_exited_no_server`, `restart_shows_every_record_exited_empty_server` (`tests/machine_restart.rs`); existing `reconcile` tests (`src/launch.rs`) | real |
| FR-015, US3-3: nothing on disk changes | `restart_launch_changes_no_workspace_or_branch` (`tests/machine_restart.rs`, `snapshot_dir` + `git branch --list`) | real |
| FR-017: no bell, no message | `restart_launch_rings_no_bell_and_shows_no_notice` (`tests/machine_restart.rs`) | real |
| US3-5: second launch same rows | `relaunch_after_restart_shows_same_rows` (`tests/machine_restart.rs`) | real |
| US3-6: folder removed by hand | `restart_with_missing_workspace_launches_exited` (`tests/machine_restart.rs`) | real |
| FR-018, SC-007: Delete keep/remove, then a new session | `restart_then_delete_keep_and_remove_then_new_session` (`tests/machine_restart.rs`) | real |
| US4-4, US4-5: Exited row offers Delete only; Stop notice | existing `stop on exited` test (`src/ui/mod.rs`, text `"… has exited; only Delete (X) is available."`); existing `BrowseExited` summary test (`src/ui/keys.rs`) | unit |
| FR-019: no regression of 008 | the full existing suite: `tests/state_recovery.rs`, `src/launch.rs` tests | unit + real |
| FR-020: nothing new saved | `wake_saves_no_new_field` (`src/ui/mod.rs`: saved JSON keys equal before and after a wake) | unit |
| FR-021: no platform code | `tests/architecture.rs` (existing rules; no new `cfg(target_os)`) | integration |
| FR-022: budgets with 10 sessions | `tests/budgets.rs` (existing: `ten_sessions_launch_is_interactive_within_one_second`; the wake path adds no host call) | integration |

## 3. Scenario walkthroughs

### Scenario A: lid close with two agents (US1-1, SC-001)

1. Build a `Rig` with two records, both shown Working and decided. Script a listing with both
   Alive and Working screens. Tick until both baselines are decided.
2. Advance the wall clock by 3600 s. Advance `FakeTimer` by one poll interval only, because the
   timer does not move in sleep. Script both screens to show Idle.
3. Tick once. This is the wake check. Expect: both rows still Working, 0 bells.
4. Tick once more, one interval later. Expect: both rows Idle, exactly 1 `RecordingBell` ring,
   and each `status_since` inside `[pre-gap wall, wake wall]`.

### Scenario B: staggered settle and the window bound (contracts/wake.md B2 to B5)

1. Run the pure `BellState` with `woke(W, 2 s)`.
2. Feed ringing candidates at W + 0.5, W + 1.5, and W + 2.0. Expect 1 ring.
3. Feed W + 2.5 with the last ring at W + 0.5. Expect a ring.
4. Repeat with the wake bell at W + 2.0 and a change at W + 2.5. Expect no ring (coalesced).

### Scenario C: machine restart (US3, SC-006)

1. In a temp dir, `git init` a project. Add five worktrees with branches `oxherd/<name>`.
2. Write `state.json` through the store API, with five records: Working, Waiting, Idle,
   Starting, and Exited (`status_since = None`).
3. Take `snapshot_dir` of the project and worktrees.
4. Run `run_launch` against a `HostGuard` socket with no server. Expect:
   - 5 Exited rows;
   - `status_since = FIXED_SECONDS` for 4 of them, and `None` for the Exited one;
   - the snapshot is unchanged;
   - all 5 branches are listed;
   - no notice and no bell.
5. Launch again. Expect the same rows.
6. Repeat step 4 with an empty server started on the socket. The results are the same.

### Scenario D: cleanup after restart (US4, SC-007)

From Scenario C:

1. Delete row 1 and keep its workspace. Expect the folder and branch to exist and the row to be
   gone.
2. Delete row 2 and remove its workspace, with an uncommitted file in it. Expect the warning text,
   then the folder and branch to be removed after confirmation.
3. Create a new session in the project. Expect it to start with a name that does not collide with
   the kept workspace.

## 4. Out of autonomous scope

These are operator checks, not tasks:

- a real lid close and lid open on Linux and macOS hardware, with Claude Code running;
- a real reboot with Claude Code sessions;
- the macOS CI job passing (`.github/workflows/ci.yml`).
