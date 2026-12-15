# Quickstart: Validating State Recovery and Unassigned Sessions

**Feature**: 008 | **Plan**: [plan.md](./plan.md) | **Contracts**: [session-host](./contracts/session-host.md), [recovery](./contracts/recovery.md), [main-screen](./contracts/main-screen.md)

Everything here runs in the `autonomous` container with no human, no real agent tool, and no
network. Tests use fake agents, `ScriptedHost`, `FakeTimer`, `FixedClock`, `TestBackend`, and
throwaway tmux servers (`TmuxTestServer`, `HostGuard`).

## 1. Gates (all must exit 0)

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (constitution, "no residue"). With `exit-empty off` (R-01) a
private server no longer exits after its last session, so the check covers every socket the tests
use: `oxherd-test-*` (`TmuxTestServer`), `oxherd-t-*` (`HostGuard::new` and
`HostGuard::with_tmux_tmpdir`), and `oxherd` inside a per-test `TMUX_TMPDIR` under
`/tmp/oxherd-` (`HostGuard::for_binary` and every server the built binary starts in a test). A
server on the socket `oxherd` with any other `TMUX_TMPDIR` belongs to the operator and is not
residue. The `[t]` keeps `pgrep` from matching the shell that runs this check.

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

## 2. Requirement → test map

Test names are the intended names. `tasks.md` may refine them but must keep one exit-code check per
row. "unit" means `#[cfg(test)]` in the named file. "real" means a real tmux server on a private
socket.

| Requirement | Test (file) | Kind |
|---|---|---|
| FR-001 group, header, order, absent when empty | `unassigned_group_renders_after_projects_80x24`, `no_group_without_rows` (`src/ui/render.rs`); `natural_order_sorts_digit_runs_numerically` (`src/sessions/unassigned.rs`) | unit snapshot |
| FR-001 / C-3 match by any record status | `a_record_of_any_status_claims_its_handle` (`src/sessions/unassigned.rs`) | unit |
| FR-001 / C-8 header not selectable | `selection_moves_from_last_project_row_to_first_unassigned_row` (`src/ui/mod.rs`) | unit |
| FR-002 found at launch and on poll; checks keep running | `launch_lists_running_unmatched_sessions` (`src/launch.rs`); `poll_discovers_new_unassigned_session`, `live_unassigned_keeps_polling` (`src/ui/mod.rs`) | unit |
| FR-002 / C-12 recheck after failed rollback or remove | `failed_rollback_removal_rechecks_at_once`, `failed_delete_removal_rechecks_at_once` (`src/ui/mod.rs`) | unit |
| FR-003 name, Working/Exited only, stays until deleted | `ended_row_stays_exited_until_deleted`, `no_server_marks_every_row_exited`, `unknown_changes_nothing`, `exited_name_running_again_is_a_new_row` (`src/sessions/unassigned.rs`) | unit |
| FR-003 / C-9 display name | `display_host_name_replaces_control_and_format_chars` (`src/sessions/unassigned.rs`); `unassigned_row_with_control_chars_renders_question_marks` (`src/ui/render.rs`) | unit |
| FR-004 only Attach, Stop, Delete; summaries | `new_prompt_fold_rename_do_nothing_on_unassigned`, `unassigned_summaries` (`src/ui/mod.rs`, `src/ui/keys.rs`) | unit |
| FR-005 attach and return to same row | `attach_unassigned_uses_listed_handle_and_hint`, `detach_keeps_unassigned_row_selected` (`src/ui/mod.rs`) | unit |
| FR-006 stop with confirm, escalation | `stop_unassigned_defaults_to_cancel`, `stop_unassigned_hangs_up_then_kills_after_grace` (`src/ui/mod.rs`) | unit |
| FR-007 delete with confirm, no files | `delete_unassigned_running_ends_then_removes`, `delete_unassigned_exited_removes_row`, `delete_unassigned_never_calls_workspaces_or_saves` (`src/ui/mod.rs`) | unit |
| FR-008 never saved, rediscovered | `unassigned_rows_never_reach_saved_state` (`src/ui/mod.rs`); `unassigned_relisted_after_relaunch` (`tests/state_recovery.rs`) | unit + real |
| FR-009 names not reused | `new_session_skips_names_of_unassigned_rows` (`src/ui/mod.rs`) | unit |
| FR-010 limit ignores Unassigned | `limit_counts_records_only` (`src/ui/mod.rs`) | unit |
| FR-011 discovery sends nothing | `discovery_tick_records_only_liveness` (`src/ui/mod.rs`) | unit |
| FR-012 / FR-013 damaged state notice once, copy kept | `a_damaged_state_is_preserved_replaced_and_reported_once` (updated text), `an_existing_damaged_copy_is_never_overwritten` (`tests/state_store.rs`) | integration |
| FR-014 rename failure | `a_failed_rename_leaves_the_file_unchanged` (`src/store/mod.rs`); `a_read_only_state_dir_with_damage_exits_unchanged` (`tests/state_store.rs`, skips under permission bypass) | unit + integration |
| FR-015 / SC-002 damaged + N sessions under Unassigned (N = 0, 2, 10) | `damaged_state_lists_running_sessions_unassigned` (`tests/state_recovery.rs`) | real |
| FR-016 / SC-001 crash safety | `dropping_the_manager_touches_no_session` (`src/ui/mod.rs`); `killed_manager_leaves_agents_running` (`tests/state_recovery.rs`) | unit + real |
| FR-017 atomic writes | existing `FileSink::with_hook` tests (`src/store/sink.rs`, `tests/state_store.rs`) | unit + integration |
| FR-018 / FR-019 / SC-004 host lost | `host_lost_marks_every_row_exited_at_check_time`, `host_lost_notice_text` (`src/ui/mod.rs`); `killed_host_shows_message_once` (`tests/state_recovery.rs`) | unit + real |
| FR-018a / C-4 last agent ends on its own | `last_agent_exit_is_not_host_loss` (`src/ui/mod.rs`); `last_agent_exit_keeps_host_and_shows_no_message` (`tests/state_recovery.rs`) | unit + real |
| FR-020 / C-5 once per loss, re-arm | `host_lost_not_repeated`, `host_lost_rearms_after_running_listing`, `host_lost_after_create_before_poll` (`src/ui/mod.rs`) | unit |
| FR-021 records and workspaces kept, create works after | `host_lost_keeps_records_and_workspaces`, `create_after_host_lost_starts_fresh_host` (`src/ui/mod.rs`) | unit |
| FR-022 failed query changes nothing | `unknown_answer_keeps_statuses_and_host_watch` (`src/ui/mod.rs`) | unit |
| FR-023 / C-13 time from host activity | `launch_idle_uses_clamped_activity`, `launch_waiting_without_activity_uses_launch_time`, `launch_working_change_uses_launch_time`, `activity_clamped_to_saved_start_and_launch` (`src/ui/mod.rs`) | unit |
| FR-024 equal status keeps saved start | `launch_equal_status_keeps_saved_start` (`src/ui/mod.rs`) | unit |
| FR-025 / SC-005 no bell for launch differences or discovery | `five_launch_differences_ring_no_bell`, `unassigned_discovery_rings_no_bell` (`src/ui/mod.rs`) | unit |
| FR-026 message rules | the verbatim text assertions above, plus `confirm_delete_unassigned_texts` (`src/ui/render.rs`) | unit |
| FR-027 keyboard only, Linux and macOS | every UI test feeds keys only; macOS runs in CI | unit + CI |
| C-14 Unassigned time | `unassigned_since_is_discovery_time` (`src/sessions/unassigned.rs`) | unit |
| R-01 host config | `host_config_keeps_empty_server` (`src/session_host/config.rs`); the exact-argv create test (`src/session_host/mod.rs`) | unit |
| R-02 empty server | `no_current_target_is_an_empty_listing` (`src/session_host/listing.rs`); `empty_private_host_lists_empty` (`tests/state_recovery.rs`) | unit + real |
| R-03 activity field | `activity_is_parsed`, `bad_activity_is_none`, `name_with_tab_is_read_whole` (`src/session_host/listing.rs`); `window_activity_tracks_last_output` (`tests/state_recovery.rs`) | unit + real |
| SC-003 at most 3 keys | `attach_stop_delete_unassigned_in_three_keys` (`src/ui/mod.rs`) | unit |
| SC-006 no file removed | `recovery_paths_remove_no_file` (`tests/state_recovery.rs`, `snapshot_dir` before and after) | real |
| SC-007 launch with 10 sessions within 1 s | `launch_with_ten_mixed_sessions_within_1s` (`tests/budgets.rs`, judged on Linux like the other seconds-scale budgets) | integration |
| Edge: damaged state and missing host | existing `a_missing_session_host_stops_launch_before_anything_touches_the_disk` (`src/launch.rs`), extended to assert a damaged file is untouched | unit |
| Edge: newer version lists nothing | `newer_state_lists_no_unassigned` (`src/launch.rs`) | unit |
| Edge: recorded and unmatched share the host | `recorded_and_unmatched_shown_once_each` (`src/launch.rs`) | unit |
| Edge: reboot (records, no host) | existing `ended_sessions_of_every_live_status_become_exited_since_launch_time` plus "no group" assertion (`src/launch.rs`) | unit |
| Edge: narrow window | `unassigned_rows_truncate_without_wrapping_40x10` (`src/ui/render.rs`) | unit snapshot |

## 3. Real-tmux scenarios (`tests/state_recovery.rs`)

Each scenario creates its own `TempEnv`, its own private host (`HostGuard`) and, where the binary
runs in a pane, a `TmuxTestServer`. All of them are dropped even on failure.

1. **Damaged state with N running sessions** (N = 0, 2, 10)
   - Setup: start N fake agents (`fake_agent_sleep`) directly on the private host with
     names `oxherd-1` … `oxherd-N`, and write `not json` to `state.json`.
   - Action: launch in-process.
   - Expect:
     - `state.json.damaged-20261214T090807Z` holds `not json`;
     - exactly one `DamagedState` notice, whose first line names that path;
     - `app.unassigned` has N Working rows, in natural order;
     - the fake agents received no byte and are still alive.
2. **Relaunch after damage**
   - Action: relaunch (`restart`) after scenario 1 with N = 2.
   - Expect: no damaged notice, the same two Unassigned rows, and no new `damaged-*` file.
3. **Act on an Unassigned session**
   - Setup: valid state with one project and no record; one running fake agent `scratch` on the
     private host.
   - Expect:
     - Stop + `y` ends it within the grace period and the row is Exited;
     - Delete + `y` removes the row, and `list-sessions` no longer shows it;
     - `snapshot_dir` of the project directory is unchanged.
4. **Manager killed**
   - Setup: three recorded sessions running `fake_agent_screens_recording` (Working screens);
     oxherd started in a `TmuxTestServer` pane.
   - Action: `SIGKILL` the oxherd process.
   - Expect:
     - the three agents are alive and recorded zero input bytes;
     - after relaunch, all three rows follow their scripted screens, there is no Unassigned
       group, and `RecordingBell` has rung zero times.
5. **Host killed while running**
   - Setup: two recorded sessions, in-process app driven by `FakeTimer` ticks.
   - Action: `kill-server` on the private host.
   - Expect: after the next tick, every row is Exited and exactly one `HostLost` notice is shown;
     after further ticks, still one notice.
6. **Last agent exits on its own**
   - Setup: one recorded fake agent, which then exits by itself (`request_exit`).
   - Expect:
     - the row becomes Exited and no `HostLost` notice appears;
     - `tmux -L <socket> list-sessions` exits 0 (the empty host stays up), and `list-panes -a`
       reads as an empty listing.
7. **Activity time**
   - Action: a fake agent prints, sleeps, and prints again.
   - Expect: the listed `activity` advances to the second print's epoch second.

## 4. Manual smoke run (operator only, not a task)

```sh
cargo run --release
```

Outside the pipeline, an operator may launch oxherd, start an agent, `tmux -L oxherd kill-server`
from another shell, and read the host-lost message. This is listed under "Out of autonomous scope"
in the plan. The automated scenarios above are the gate.
