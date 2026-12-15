# Quickstart: Validating the Attention Bell

**Feature**: `006-attention-bell` | **Plan**: [plan.md](./plan.md)

Everything here runs in the `autonomous` container with no human, no speaker, no real terminal,
and no real Claude Code: a recording bell, fake agent scripts replaying 005's samples, an
in-memory terminal, injected clocks, and a private throwaway tmux server per test (constitution
I, II).

## 1. Prerequisites and gates

Toolchain from `mise.toml` (Rust 1.100.1); `tmux` and `procps` from `.autonomous.toml`. No new
crate (research B-11).

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four exit 0. Afterwards no tmux server or temp directory from the tests remains:

```bash
pgrep -u "$(id -u)" -f 'tmux.*oxherd-test' || echo "no residue"
```

## 2. Requirement → automated check map

Test names are the intended names; tasks create them. "unit" = `#[cfg(test)]` in the named
module; files under `tests/` are integration tests. Bell rules: [contracts/bell.md](./contracts/bell.md).

| Requirement | Check |
|---|---|
| FR-001, FR-003, US1-1, US1-2, US1-5 | unit `status::bell::tests::working_to_waiting_and_idle_ring` (incl. Working `?`); unit `ui::tests::bell_rings_on_the_tick_that_displays_idle`; `tests/live_status.rs::detached_working_to_idle_rings_once` (real tmux) |
| FR-002, US4-1…4, US4-8, SC-002 | unit `status::bell::tests::every_other_pair_is_silent` (5 × 5 matrix, marker gain/loss) |
| FR-002, US4-9 | unit `ui::tests::no_bell_while_stopping` (Stop and Delete in progress) |
| FR-004, US1-3, SC-001, SC-010 | unit `ui::tests::bell_rings_on_the_tick_that_displays_idle` (same tick as the row, FakeTimer); budget `tests/budgets.rs::status_change_visible_within_two_seconds` also asserts one ring by then |
| US1-4 | unit `ui::tests::working_waiting_working_idle_rings_twice` |
| US4-6 | unit `ui::tests::flicker_never_rings` (alternating screens faster than the hold) |
| FR-005, US2-1, US2-3, SC-004 | unit `ui::tests::attached_session_is_silent_and_detach_adds_none` (scripted attach client) |
| FR-006, US2-2, US2-5 | unit `ui::tests::other_session_rings_while_attached`; `ui::tests::attached_loop_reads_no_event_and_draws_nothing` |
| FR-007, US2-4 | unit `status::bell::tests::detach_window_is_inclusive` (exactly 1 s silent, 1 s + 1 ms rings); unit `ui::tests::detached_session_rings_after_the_window` |
| FR-008, US3-1…3, US3-5, SC-003, SC-008 | unit `status::bell::tests::coalescing_edges` (1 s silent, 1.5 s rings), `status::bell::tests::stream_every_400ms_for_10s`; `tests/live_status.rs::four_sessions_finishing_together_ring_once` (real tmux, 4 fake agents) |
| FR-009, US3-4 | unit `status::bell::tests::attached_change_does_not_touch_the_interval` |
| FR-010, SC-003 | unit `ui::tests::coalesced_rows_update_individually` (rows, counts, time in status) |
| FR-011, FR-012, US4-7, SC-005 | unit `ui::tests::first_decision_after_launch_is_silent`; unit `ui::tests::confirmed_saved_working_then_idle_rings` (B-02); `tests/live_status.rs::relaunch_rings_nothing` |
| EC host failure | unit `ui::tests::failed_capture_rings_nothing_and_restarts_baseline_count` |
| FR-013, US5-2, SC-006 | unit `ui::tests::bell_off_never_rings` (every scenario above replayed with `bell_enabled = false`) |
| FR-014, US5-1, US5-4 | unit `store::tests::v6_*`; `tests/state_store.rs::{v1_to_v5_load_with_bell_on, v6_missing_settings_is_damaged, v6_bad_bell_enabled_is_damaged, writes_keep_the_loaded_bell_setting, version_7_is_newer}` |
| FR-015 | `tests/state_store.rs::written_state_has_only_bell_enabled_in_settings` |
| FR-016, SC-009 | unit `ui::tests::snapshot_identical_with_and_without_bell` (TestBackend); unit `ui::tests::bell_keeps_open_form_and_selection`; unit `ui::terminal::tests::terminal_bell_writes_nothing_but_bel` (writer under test) |
| FR-017, US5-3, SC-007 | unit `ui::tests::discarded_bell_changes_nothing` (RecordingBell writes nothing; same notices, lists, counts); unit `ui::terminal::tests::terminal_bell_ignores_write_errors` |
| FR-018, SC-009 | 005 `render::tests` sanitizer tests keep passing; `tests/architecture.rs::bell_byte_written_only_in_ui_terminal` |
| FR-019 | unit `ui::tests::bell_adds_no_host_call` (ScriptedHost call log equal with bell on and off) |
| FR-020 | `tests/architecture.rs::no_network_code_in_src` (unchanged); state privacy sentinel of 005 |
| FR-021 | existing key, attach, stop, delete, create, and limit tests pass with `RecordingBell`; unit `ui::tests::keys_answer_after_a_ring` |
| Plan budget: idle CPU < 2 % while attached | `tests/tui_e2e.rs::attached_idle_cpu_under_two_percent` (Linux, `/proc`; real tmux attach) |
| Attach plumbing (B-04) | unit `process::tests::spawn_foreground_try_wait_then_exit` (child held on a gate file: `Ok(false)` before the file exists, then `Ok(true)`; `/bin/sh -c 'exit 3'`: final `Ok(true)` and `wait` returns); unit `session_host::tests::attach_spawns_the_same_argv`; unit `ui::tests::try_wait_error_falls_back_to_wait` |

## 3. Scripted end-to-end run (automated in `tests/live_status.rs`)

Prerequisite: the test helpers of 005 (`TmuxTestServer`, `TempEnv`, `fake_agent_with_screens`,
`set_screen`, `wait_until`). The test builds `Services` with `RecordingBell` and drives
`ui::run` with a scripted event source.

Three independent tests, each on its own tmux server and temp state dir. Waits use `wait_until`
on row text, never a fixed sleep; no wall-clock bound is asserted here.

1. `detached_working_to_idle_rings_once`: one session whose fake agent shows
   `working-thinking.screen`. Wait until the row shows Working and the bell count is 0 (Starting →
   Working never rings). Switch the agent to `idle-empty.screen`. Wait until the row shows Idle.
   Bell count: 1.
2. `four_sessions_finishing_together_ring_once`: four sessions showing `working-thinking.screen`,
   all Working. The test sets `services.timing.coalesce` to 60 s, so the count does not depend on
   how far apart in real time the rows are displayed (coalescing edges are covered by `FakeTimer`
   unit tests). Switch all four to `idle-empty.screen` in one loop. Wait until all four rows show
   Idle. Bell count: 1; each row shows Idle and its own time in status.
3. `relaunch_rings_nothing`: state saved with one Working session; while no manager runs, switch
   its agent to `idle-empty.screen`. Launch, wait until the row shows Idle. Bell count: 0.

Expected: the counts above; no notice mentions the bell. Afterwards the tmux servers are gone.

## 4. Manual check by hand-free command

```bash
cargo test --all-targets bell
```

Runs every test whose name contains `bell` (unit and integration) and exits 0.
