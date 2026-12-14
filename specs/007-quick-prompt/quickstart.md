# Quickstart: Validating Quick Prompt and Spawn with Prompt

**Feature**: `007-quick-prompt` | **Plan**: [plan.md](./plan.md)

Everything here runs in the `autonomous` container. It needs no human, no real terminal, and no
real Claude Code. The tests use:

- fake agent scripts that draw recorded screens and record every byte they receive;
- an in-memory terminal (`TestBackend`);
- injected clocks (`FakeTimer`);
- `ScriptedHost` / `MemorySink` doubles;
- a private, throwaway tmux server per integration test (constitution I and II).

## 1. Prerequisites and gates

The toolchain comes from `mise.toml` (Rust 1.100.1). `tmux` and `procps` come from
`.autonomous.toml`. No crate is added (research Q-16).

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four exit 0. Afterwards, no tmux server or temp directory from the tests remains:

```bash
pgrep -u "$(id -u)" -f 'tmux.*oxherd-test' || echo "no residue"
```

## 2. Requirement → automated check map

Test names are the intended names; the tasks create them.

- "unit" means `#[cfg(test)]` in the named module.
- Files under `tests/` are integration tests. `tests/quick_prompt.rs` is new and uses real tmux
  with the recording fake agent of research Q-15.

The rules behind the checks are in the contracts:

- [main-screen](./contracts/main-screen.md)
- [session-host](./contracts/session-host.md)
- [delivery](./contracts/delivery.md)
- [state-store](./contracts/state-store.md)
- [tool-adapter](./contracts/tool-adapter.md)

| Requirement | Check |
|---|---|
| FR-001, US1-1, SC-002 | unit `ui::tests::p_on_running_session_opens_input_named_after_it` (TestBackend snapshot); `tests/quick_prompt.rs::waiting_session_receives_prompt_and_one_enter` (real tmux) |
| FR-002 | unit `ui::editor::tests::{enter_confirms_ctrl_j_breaks_line, crlf_and_cr_become_lf, tab_typed_does_nothing_tab_pasted_kept, ctrl_and_alt_chords_do_nothing, up_down_keep_char_column_clamped, home_end_current_line, left_right_cross_line_breaks, delete_and_backspace}` |
| FR-003, US1-2, SC-001 | `tests/quick_prompt.rs::{multi_line_prompt_arrives_as_one_paste_and_one_enter, plain_agent_receives_text_then_cr}` (bytes compared exactly, with and without bracketed paste) |
| FR-004, US1-3, SC-001 | `tests/quick_prompt.rs::shell_and_slash_characters_arrive_unchanged` (`$HOME`, backticks, `;`, `&&`, `*`, quotes, leading `/` and `!`, a 50,000-character prompt); unit `session_host::send::tests::argv_never_contains_text` |
| FR-005, US1-7 | unit `ui::editor::tests::{whitespace_only_is_no_submission, trailing_line_breaks_dropped_spaces_kept}`; unit `ui::tests::empty_confirm_closes_and_sends_nothing` |
| FR-006, EC control, EC large paste | unit `ui::editor::tests::{control_chars_dropped_on_type_and_paste, limit_counts_scalars_after_normalization, over_limit_refused_whole}`; unit `ui::tests::over_limit_paste_shows_limit_message_text_unchanged` |
| FR-007, US1-4 | unit `ui::tests::esc_discards_and_next_input_is_empty` |
| FR-008, US1-1, US1-5 | unit `ui::tests::sent_notice_closes_input_and_keeps_selection`; `tests/quick_prompt.rs::waiting_session_receives_prompt_and_one_enter` (the row follows the fake agent's next screen to Working) |
| FR-009, US1-6 | unit `ui::tests::working_low_confidence_waiting_idle_send_at_once` |
| FR-010, US3-1, US3-5, clarification | unit `ui::tests::{starting_session_holds_prompt_and_sends_nothing, second_hold_refused_text_kept, left_starting_with_hold_takes_immediate_prompt}` |
| FR-011, US2-8, US3-2, US2-4, SC-004 | unit `ui::tests::held_through_waiting_and_working_delivered_at_first_idle` (delivery G6); `tests/quick_prompt.rs::{starting_login_screen_receives_zero_bytes, held_prompt_reaches_agent_after_idle}` |
| FR-012, US3-3, US3-4, SC-005 | unit `ui::tests::{save_failure_sends_nothing_and_retries, crash_between_save_and_send_never_doubles, exited_stop_delete_discard_held}` (delivery G1, G2, G5); `tests/quick_prompt.rs::relaunch_while_held_delivers_once` |
| FR-013 | unit `ui::tests::held_send_failure_retries_with_one_notice` (delivery G3) |
| FR-014, US4-1, US4-2, US4-6 | unit `ui::tests::{exited_after_open_refused_no_host_write, exited_row_opens_no_input, stopping_row_opens_no_input, unknown_liveness_at_confirm_is_host_failure}`; `tests/quick_prompt.rs::agent_exits_while_input_open_keeps_text` |
| FR-015, US4-3, US4-4, SC-008 | `tests/detection_samples.rs::selection_dialog_matches_waiting_samples`; unit `adapters::tests::fake_detection_scripts_selection`; unit `ui::tests::{selection_warning_follows_screen_and_keeps_text, warning_never_blocks_send}` (snapshots) |
| FR-016, US4-5, SC-007 | unit `ui::tests::host_send_failure_keeps_text_and_shows_error_verbatim`; unit `session_host::send::tests::{load_failure_skips_paste, paste_failure_deletes_buffer}` |
| FR-017, US2-1, US2-5 | unit `ui::form::tests::{prompt_field_is_last_in_tab_cycle, paste_goes_to_focused_text_field}`; unit `ui::tests::{p_on_header_opens_form_focused_on_prompt, n_keeps_focus_on_name}` (snapshots) |
| FR-018, US2-2, US2-3, US2-6 | unit `ui::tests::{create_with_prompt_holds_it_in_creation_save, create_without_prompt_sends_nothing}`; `tests/quick_prompt.rs::spawn_with_prompt_starting_then_working` |
| FR-019, US2-7, EC limit, EC missing dir | unit `ui::tests::{failed_creation_keeps_prompt_and_holds_nothing, recovery_choices_keep_prompt, p_on_header_refused_at_limit, p_on_header_missing_dir_opens_no_form}` |
| FR-020, US1-8, SC-006 | unit `sessions::prompt::tests::debug_is_redacted`; `tests/quick_prompt.rs::prompt_text_absent_from_state_after_delivery` (greps the state dir for a sentinel prompt); unit `ui::tests::no_message_contains_prompt_text` (sentinel through every message path) |
| FR-021 | unit `store::tests::v7_*`; `tests/state_store.rs::{v3_to_v6_load_without_pending_prompts_not_rewritten, v7_round_trips_pending_prompt, v7_missing_pending_prompt_is_damaged, v7_invalid_pending_prompt_is_damaged, v7_exited_with_prompt_drops_it, version_8_is_newer}` |
| FR-022 | unit `ui::keys::tests::the_summaries_are_exact` (updated); `ui::keys::tests::ctrl_c_is_force_quit_and_not_a_binding` (now "no `Ctrl+C` in summaries") |
| FR-023, FR-025 | unit `ui::tests::messages_are_exact` (every FR-025 text, verbatim) |
| FR-024 | unit `ui::keys::tests::bindings_are_identical_on_both_platforms` (unchanged); unit `ui::tests::p_with_no_projects_does_nothing` |
| FR-026, EC 80×24 | unit `ui::render::tests::{quick_prompt_panel_80x24_snapshot, panel_scrolls_vertically_and_horizontally, form_prompt_field_three_lines}` |
| EC Ctrl+C | unit `ui::tests::ctrl_c_in_input_and_form_quits_writing_nothing` |
| EC status flicker, EC selection change | unit `ui::tests::status_changes_never_close_input_or_touch_text` |
| EC two prompts in a row | unit `ui::tests::two_prompts_are_two_sends_in_order` |
| EC damaged state | `tests/state_store.rs::v7_invalid_pending_prompt_is_damaged` (preserved aside, nothing sent) |
| SC-003 | unit `ui::tests::held_through_waiting_and_working_delivered_at_first_idle` (the send is in the tick that first displays Idle); `tests/quick_prompt.rs::held_prompt_reaches_agent_after_idle` (no wall-clock bound) |
| SC-009 | `tests/budgets.rs::prompt_keys_within_100ms` (10 sessions, a 50,000-character editor, 80×24) |
| Plumbing (Q-02, Q-03) | unit `process::tests::run_with_input_feeds_stdin_and_ignores_broken_pipe`; unit `session_host::tests::send_text_argv_and_stdin`; `tests/architecture.rs::input_is_sent_only_by_session_host_send` |
| Every key in every mode | unit `ui::tests::every_key_in_every_mode_and_a_huge_paste_do_not_crash` (extended with `QuickPrompt` and the form prompt focus) |

## 3. Real-tmux scenarios (`tests/quick_prompt.rs`)

Each scenario creates a `TempEnv` and a `TmuxTestServer`. It puts
`fake_agent_screens_recording(env, "claude", out, bracketed)` on `PATH` and launches oxherd in
process against them. Keys go in as events, and the screen is drawn on `TestBackend`.

1. **Answer a Waiting session**:
   - Seed one session on `waiting-question`, then press `p`, type `yes, run the tests`, and press
     `Enter`.
   - Expect: `out` == `ESC[200~` + `yes, run the tests` + `ESC[201~` + `\r` (bracketed on); the
     notice
     `Prompt sent to "<name>".`; the same row is selected.
   - Then set the screen to `working-thinking`: the row shows Working within 2 s.
2. **Plain agent bytes**: the same as 1 with bracketed paste off and a two-line prompt. Expect
   `out` == `line one\nline two\r`.
3. **Spawn with a prompt**:
   - Select the header, then press `p`, type the task, and press `Enter`. The screen shows
     `starting-login`.
   - Expect: the row is Starting, the notice says it is held, and `out` is empty after several
     ticks.
   - Then set the screen to `idle-empty`. Expect `out` == the task bytes + `\r` exactly once,
     sent in the tick that first shows Idle, and the saved state has `"pending_prompt": null`.
4. **Relaunch while held**:
   - Run scenario 3 up to the held state, then quit oxherd. The session keeps running in tmux.
   - Relaunch, then set the screen to `idle-empty`. Expect exactly one delivery.
   - Relaunch again. Expect no second delivery.
5. **Exit during input**:
   - Press `p` on a Waiting session, type text, then call `request_exit` on the fake agent and
     wait for the pane to end.
   - Press `Enter`. Expect the exited message, the text still in the panel (snapshot), and `out`
     unchanged.
6. **Privacy**: after scenario 3, the state directory contains no occurrence of the prompt's
   sentinel string.

## 4. Out of autonomous scope (operator only)

These are listed in [plan.md](./plan.md) and are not tasks:

- With real Claude Code: check that a multi-line Quick prompt arrives as one paste and that the
  single Enter submits it.
- Check the same in a terminal without bracketed paste.
- Confirm that the macOS CI job passes.
