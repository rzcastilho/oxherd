# Quickstart: Validating Events and Heartbeat

This guide shows how to prove the feature works. It refers to the [contracts](./contracts/) and
the [data model](./data-model.md) and does not repeat them. Every check runs in the `autonomous`
container. None needs a real agent tool, a person at a terminal, or the network (Constitution I;
spec A-1, C-18).

## 1. Prerequisites and gates

```bash
mise install                       # Rust 1.100.1 with rustfmt and clippy (mise.toml)
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

tmux must be on `PATH`. Integration tests start their own private tmux server and remove it.

## 2. Focused runs

```bash
cargo test --lib main_feed                 # pure: event filter, queue cap, gate, heartbeat text, truncation, cue matcher, settings transitions
cargo test --lib adapters::claude_code     # last_reply_line on unit screens
cargo test --lib status::bell              # Ringer::Main attached/baseline/interval/off
cargo test --lib ui::main_feed_tests       # App scenarios US1–US6 with ScriptedHost and fake clocks
cargo test --lib ui::settings_screen       # items 10 and 11, heartbeat refusal message
cargo test --lib store::                   # v15 -> v16 migration, invalid heartbeat -> 15, version 17 newer
cargo test --test detection_samples        # last-reply: header on recorded Claude Code samples
cargo test --test main_feed                # end to end with a private tmux host and a recording fake claude
cargo test --test settings --test state_store --test main_session --test budgets
```

## 3. End-to-end scenarios (`tests/main_feed.rs`)

Each uses a private `HostGuard`, a temporary `HOME` with `main_session` on, and a fake `claude`
that prints an idle Claude Code frame, then runs `stty raw -echo; exec cat > "$OUT"`. Project
sessions use a fake tool whose screen the test rewrites.

| # | Setup | Action | Expected |
|---|-------|--------|----------|
| F1 | Main Idle, not attached; one project session Working | session screen → Waiting; tick until decided | `$OUT` holds exactly `[EVENT] <p>/<s>: working -> waiting` + one Enter |
| F2 | session named with `$(touch x); "'` characters | same as F1 | bytes in `$OUT` equal the line; no file `x` created |
| F3 | test holds an attach to Main through the manager | three sessions → Waiting; then detach | `$OUT` empty while attached; after detach one message with three lines in row order |
| F4 | Main absent (`main_session` off) | session → Waiting | no `send_text`; no notice |
| F5 | lines queued, manager closed and relaunched | tick after relaunch | `$OUT` gets nothing from before the restart |

## 4. Scenario → test map

| Spec item | Test (file :: name pattern) |
|-----------|-----------------------------|
| US1-1, SC-001 | `ui::main_feed_tests::working_to_waiting_sends_one_event`; F1 |
| US1-2 | `ui::main_feed_tests::working_to_idle_and_exited_send_events` |
| US1-3, US1-4, US1-5, US1-6, SC-006 | `main_feed::tests::event_filter_matrix`; `ui::main_feed_tests::{main_change_gives_no_event, stop_and_delete_give_no_event}` |
| US1-7 | `ui::main_feed_tests::launch_baseline_gives_no_event` |
| US1-8, US6-2, SC-007 | `ui::main_feed_tests::events_off_keeps_heartbeat` |
| US1-9 | `ui::main_feed_tests::no_main_queues_nothing`; F4 |
| US1-10 | F2 |
| US2-1, SC-002 | `ui::main_feed_tests::attached_holds_then_one_message`; F3 |
| US2-2, US2-3, US2-4 | `ui::main_feed_tests::{working_main_holds, cue_waiting_holds, starting_and_exited_hold}` |
| US2-5 | F5 |
| US2-6, SC-009 | `main_feed::tests::queue_keeps_last_100_of_1000` |
| US2-7, US2-10, SC-003 | `main_feed::tests::message_layout_and_order`; `ui::main_feed_tests::three_changes_one_poll_row_order` |
| US2-8, US2-9 | `main_feed::tests::gate_states`; `ui::main_feed_tests::{no_second_message_on_stale_idle, sixty_seconds_reopen}` |
| US3-1, US3-3, SC-004 | `ui::main_feed_tests::heartbeat_lists_started_and_waiting` |
| US3-2 | `ui::main_feed_tests::empty_interval_sends_nothing` |
| US3-4, US6-3 | `ui::main_feed_tests::heartbeat_zero_keeps_events` |
| US3-5, US3-6 | `ui::main_feed_tests::{held_heartbeat_folds, held_heartbeat_rebuilt}` |
| US3-7 | `ui::main_feed_tests::sleep_gives_one_heartbeat` (wall clock jump) |
| US3-8 | `ui::main_feed_tests::first_heartbeat_after_relaunch` |
| US3-9, US3-12 | `ui::main_feed_tests::{started_and_ended_in_one_window, stop_counts_as_ended}` |
| US3-10 | `ui::main_feed_tests::heartbeat_skips_main_and_unassigned` |
| US3-11 | `ui::main_feed_tests::waiting_at_launch_counts_from_launch` |
| US3-13, US6-4 | `main_feed::tests::{events_on_to_off_drops_the_event_lines_only, minutes_to_zero_drops_the_heartbeat_and_clears_the_deadline, minutes_from_zero_restart_the_deadline_and_the_ledger, events_off_to_on_restart_the_deadline_and_the_ledger, a_new_interval_moves_the_deadline_and_keeps_the_ledger}`; `ui::main_feed_tests::interval_change_applies_at_once` |
| US4-1, US4-3, US4-4, SC-005 | `detection_samples::last_reply_line_matches_recorded_samples`; `ui::main_feed_tests::{need_cue_waits_and_rings_once, cue_clears_on_working, need_not_last_stays_idle, idle_without_need_does_not_ring}` |
| US4-2, US4-6 | `status::bell::tests::main_attached_quiet`; `ui::main_feed_tests::cue_with_bell_off` |
| US4-5 | `ui::main_feed_tests::antigravity_need_is_ignored` |
| US4-7, US4-8 | `ui::main_feed_tests::{cue_holds_events, cue_with_events_off}` |
| US5-1 … US5-4, SC-012 | `main_session::tests::instructions_hold_formats_and_need_rule`; `tests/main_session.rs` E9 updated |
| US6-1 | `tests/settings.rs::eleven_items_with_event_settings` |
| US6-5 | `ui::settings_screen::tests::invalid_heartbeat_entry_keeps_value`; `tests/settings.rs` |
| US6-6, SC-011 | `tests/state_store.rs::v15_file_migrates_with_event_defaults` |
| US6-7 | `ui::main_feed_tests::both_off_sends_nothing` |
| SC-008 | `ui::main_feed_tests::setting_change_within_one_poll` |
| SC-010, FR-022 | `tests/budgets.rs::ten_sessions_plus_main_with_ten_changes_keep_budgets` |
| FR-020, SC-012 | `ui::main_feed_tests::no_activity_entries` (`MemoryLog` empty of event entries) |
| FR-023 | `ui::help_screen::tests::main_note_mentions_need_cue` |

## 5. Expected outcome

All four gates pass; every row of §4 maps to a passing test; no test needs a real tool, a
terminal, or the network.
