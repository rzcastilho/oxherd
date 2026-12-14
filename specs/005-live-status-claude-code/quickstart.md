# Quickstart: Validating Live Status for Claude Code Sessions

**Feature**: `005-live-status-claude-code` | **Plan**: [plan.md](./plan.md)

Everything here runs in the `autonomous` container with no human, no real Claude Code, no network,
and no real terminal: fake agent scripts, recorded samples, an in-memory terminal, injected clocks,
and a private throwaway tmux server per test (constitution I, II).

## 1. Prerequisites and gates

Toolchain from `mise.toml` (Rust 1.100.1); `tmux` and `procps` from `.autonomous.toml`. No new
crate (research L-18).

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
module; files under `tests/` are integration tests.

| Requirement | Check |
|---|---|
| FR-001, US1-1…4 | unit `ui::tests::observation_*` (ScriptedHost screens → row status); `tests/live_status.rs::rows_follow_fake_agent_screens` (real tmux) |
| FR-002, US1-5 | unit `render::tests::five_distinct_symbols_and_labels` |
| FR-003, US1-7 | unit `status::elapsed::tests::*` (45s, 12m, 3h, 2d, boundaries, backward clock ⇒ 0s) |
| FR-004, US1-6, SC-001 | unit `ui::tests::change_is_displayed_on_the_second_tick` (FakeTimer: ≤ 1 s + draw); budget `tests/budgets.rs::status_change_visible_within_two_seconds` (the only wall-clock check) |
| FR-005, US1-8, US2-5 | unit `render::tests::header_counts_all_five` and `folded_header_shows_waiting_marker` |
| FR-006 | unit `sessions::tests::status_change_keeps_order` |
| FR-007 | `tests/architecture.rs::detection_reads_only_screens` (no file/env reads under `src/adapters/`, no `send-keys` anywhere) |
| FR-008 | unit `adapters::tests::tool_id_maps_to_its_adapter`, `scripted_tool_answers_from_its_map`; `tests/architecture.rs::adapters_named_only_where_allowed` (concrete tool identifiers in production code only in `src/adapters/` and `src/sessions/mod.rs`) |
| FR-009, US3-1, SC-003 | unit `status::tests::hold_*` (alternation never displays, two equal observations apply, failed observation restarts the hold, unchanged hash counts) |
| FR-010, US3-2/4/6, SC-004 | unit `status::tests::undecidable_*` (Working ?, never Waiting/Idle, marker cleared, time not restarted) |
| FR-011, US4-1/2/4, SC-007 | unit `status::tests::starting_*`; `render::tests::slow_start_after_30_seconds` (FixedClock) |
| FR-012, US4-3/5 | unit `status::tests::no_detection_is_working_marked_at_once`, `ui::tests::no_detection_tool_is_working_marked_from_first_tick`, `starting_to_waiting_on_dialog`, `starting_ends_exited` |
| FR-013 | unit `status::tests::waiting_to_idle_directly`, `idle_to_waiting_directly`, `never_back_to_starting`, `exited_is_terminal` |
| FR-014, SC-002 | `tests/detection_samples.rs::every_sample_classifies_as_recorded`, `samples_have_required_fields`, `required_sample_set_present` |
| FR-015, US2-1/2/3 | unit `status::preview::tests::*`; `render::tests::preview_under_selected_row`, `waiting_preview_starts_at_question` |
| FR-016, US5-4, SC-009 | unit `status::sanitize::tests::*` (CSI, OSC BEL/ST, DCS, C1, BEL, DEL, TAB); `tests/detection_samples.rs::raw_samples_sanitize_to_their_screen`; `render::tests::no_control_character_reaches_the_buffer` |
| FR-017 | unit `render::tests::preview_shrinks_before_rows_hide`, `no_preview_for_exited_or_header` |
| FR-018, FR-019, US2-6…9, SC-005 | unit `ui::tests::next_waiting_*` (wraps, unfolds and saves, from header, none ⇒ notice, only-selected ⇒ silent); `keys::tests::w_is_free_and_bound`, `summaries_start_with_next_waiting_only_while_waiting` |
| FR-020, FR-021, US5-1/2/3/5, SC-006 | unit `render::tests::narrowing_order_*`, `wide_and_combining_never_split`, `snapshot_80x24_ten_sessions`, `resize_keeps_selection` |
| FR-022 | `tests/budgets.rs::ten_sessions_key_feedback_within_100ms` (now with changing screens) |
| FR-023, SC-008 | unit `ui::tests::tick_host_calls_do_not_grow` (1 vs 10 sessions ⇒ 2 calls); `status::tests::retained_bytes_flat_1mb_vs_100mb`; `tests/budgets.rs::ten_sessions_idle_cpu_under_two_percent` (Linux `/proc`) |
| FR-024, SC-009 | `tests/live_status.rs::agent_output_never_written` (sentinel and ESC absent under the state dir) |
| FR-025, US6-2/3 | `tests/state_store.rs::v5_*`, `v4_loads_with_null_since_not_rewritten`, `status_values_all_five`; unit `ui::tests::one_write_per_tick_only_on_status_change` |
| FR-026, US6-1/4, SC-010 | `tests/live_status.rs::relaunch_shows_current_screens` (Waiting that began while closed; since kept when same status) |
| FR-027, US3-5 | existing 003/004 suites unchanged and passing; unit `ui::tests::low_confidence_row_attach_stop_delete` |
| Edge: observation fails | unit `ui::tests::failed_capture_changes_nothing_and_raises_notice`; `session_host::screens::tests::*` (non-zero, timeout, malformed frames, stdout never in detail) |
| Edge: sleep | unit `status::tests::wall_gap_clears_pending` |
| Edge: Exited preview, stopping | unit `render::tests::stopping_marker_with_live_label` |
| Session host argv | unit `session_host::tests::screens_argv_is_exact`, `empty_request_runs_nothing` |

## 3. Scripted end-to-end smoke run (automated in `tests/live_status.rs`)

Setup done by the test (no manual steps):

1. `TempEnv` with real `tmux`, a fake `claude` from `fake_agent_with_screens` (research L-17), and
   one registered project in a temp directory.
2. `launch_in_process` with a `TmuxTestServer` (private socket, killed on drop).
3. Create session `alpha`; the fake shows `starting-welcome-loading`.

Expected outcomes, each awaited with `wait_until` (10 s guard). These steps assert no time
bound; the 2 s bound of SC-001 is checked only by the budget test
`tests/budgets.rs::status_change_visible_within_two_seconds`:

| Step | Screen file | Row shows | Header |
|---|---|---|---|
| a | `starting-welcome-loading` | `◌ Starting` | `Starting 1` |
| b | `idle-empty` | `◇ Idle` | `Idle 1` |
| c | `working-thinking` | `● Working` | `Working 1` |
| d | `waiting-permission-bash` | `◆ Waiting`; preview starts with `Do you want to proceed?` | `Waiting 1` |
| e | fold the project | header ends with `! waiting` | — |
| f | press `w` | `alpha` selected, project unfolded | — |
| g | `unrecognized-updated-layout` | `● Working ?` | `Working 1` |
| h | create `exit` file | `○ Exited` at the next tick | `Exited 1` |

Then: quit, change a second session's screen to `waiting-question` while closed, relaunch ⇒ that
row shows `◆ Waiting` (US6-1). Finally assert the state directory contains neither the sentinel
nor `0x1b` (SC-009) and `state.json` has `"version": 5`.

## 4. Sample check by hand-free command

```bash
cargo test --test detection_samples
```

Fails naming the sample file on any mismatch or missing header field.
