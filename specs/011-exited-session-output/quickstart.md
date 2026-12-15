# Quickstart: Validating the Exited Session Output View

**Feature**: 011 (breakdown 002-resilience/004) | **Plan**: [plan.md](./plan.md) | **Contracts**: [session-host](./contracts/session-host.md), [main-screen](./contracts/main-screen.md) | **Data model**: [data-model.md](./data-model.md)

Everything here runs in the `autonomous` container. Nothing needs a human, a real agent tool, a
real terminal, or the network (constitution I). The tests replace them as follows:

- **Agent tool**: fake executables written by `tests/common/mod.rs`. They print a known line, for
  example `Error: not logged in (sentinel-7f3a)`, and exit with a chosen status. A missing program
  path stands in for a failed launch.
- **Session host**: `ScriptedHost` with `push_final_output` / `push_detach` (unit tests), or a
  private throwaway tmux socket through the existing host guard (integration).
- **Terminal**: ratatui `TestBackend` snapshots (unit). The tmux-driven terminal of
  `tests/tui_e2e.rs` (`AttachRun`) for the live-attach case.
- **Time**: `FakeTimer`. "Days pass" means the timer and the wall clock are advanced by 7 × 24 h.

## 1. Gates (all must exit 0)

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (the same as in the 008/009/010 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

Held dead panes now stay in a test's server until the test ends. The host guard's `kill-server` on
drop still removes them, so the residue check is unchanged.

Run only this feature's tests while iterating:

```sh
cargo test --lib session_host::output
cargo test --lib session_host::config
cargo test --lib sessions::unassigned
cargo test --lib ui::keys
cargo test --lib ui::tests::final_output
cargo test --lib ui::render
cargo test --test exited_output
cargo test --test tui_e2e agent_ending_while_attached
cargo test --test budgets final_output
```

## 2. Requirement → check map

Test names are the intended names. The tasks phase may adjust them, but each row must keep an
exit-code check.

| Requirement | Check (file → test) |
|---|---|
| FR-001, US1-1 | `src/ui/mod.rs` `final_output::enter_on_exited_row_opens_the_read_only_view`; snapshot in `src/ui/render.rs` |
| FR-002, US1-2, SC-002 | `final_output::keys_paste_and_resize_in_the_view_do_nothing_and_reach_no_host` (feeds letters, Enter, Esc, `q`, `X`, arrows, Tab, a paste, and a resize, and asserts that the only recorded `HostCall` is the one `FinalOutput`) |
| FR-003, US1-5 | `src/session_host/output.rs` `trailing_blank_rows_are_removed_and_the_last_rows_kept`; render snapshot `view_shows_the_end_of_a_long_output` |
| FR-004, US1-3, SC-004 | `final_output::detach_key_returns_to_the_same_row` (both `Ctrl+]` and `Ctrl+5`); budget `final_output_view_opens_within_500_ms` also times the detach |
| FR-005, US2-1, US2-4, SC-003 | `final_output::gone_shows_the_message_and_the_delete_key` (scripted `Gone`); `output.rs` `a_failed_command_is_gone` (no server, can't find session), `a_spawn_error_and_a_timeout_are_gone`, `a_frame_that_does_not_parse_is_gone`, `a_live_pane_is_gone`; `tests/exited_output.rs` scenario C |
| FR-006 | `output.rs` `only_the_dead_pane_line_is_empty_output`; `final_output::empty_output_says_so_and_is_not_gone` |
| FR-007, US2-2 | `final_output::delete_from_gone_opens_the_same_question_as_the_list` (for `Plain`, `Clean`, and `ProjectMissing`, and for an Unassigned row) |
| US2-3 | `final_output::esc_and_detach_leave_the_gone_message_other_keys_do_nothing` |
| FR-008, US3-1, US3-2 | `tests/exited_output.rs` scenario A (failed launch, isolated project, untouched workspace removed, output still shown) |
| FR-009, US4-3 | `final_output::no_key_creates_or_changes_a_session` (asserts no `Create`, `Attach`, `SendText`, or `Remove`, and that statuses and saved bytes are unchanged) |
| FR-010, US4-2 | the existing Quick prompt refusal tests, updated to the new M-S-EXITED text; `final_output::quick_prompt_on_exited_row_sends_nothing` |
| FR-011, US4-1, SC-006 | `final_output::exited_rows_stay_across_days` (FakeTimer + wall clock advanced 7 days, with ticks and availability passes) |
| FR-012, SC-007 | `final_output::viewing_writes_nothing_and_keeps_nothing_after_close`; `tests/exited_output.rs` scenario B greps the state directory for the sentinel |
| FR-013 | the same as FR-009, plus `final_output::enter_on_exited_row_does_not_touch_the_workspace` (recording workspace fake: zero calls) |
| FR-014 | `output.rs` `escape_sequences_never_survive` (rows with ESC, CSI, OSC, and C1 bytes); render snapshot with sanitized rows |
| FR-015 | `final_output::unassigned_exited_row_gets_the_same_view_and_message`; `sessions::unassigned::dead_unrecorded_pane_is_an_exited_row` |
| FR-016, US4-4 | `src/ui/keys.rs` `the_summaries_are_exact` (`BrowseExited`), `unassigned_summaries` (`BrowseUnassignedExited`), `the_final_output_summary_is_the_detach_key`, and `the_output_gone_summary_lists_the_keys_that_act`; `final_output::stop_on_exited_row_shows_the_new_text` |
| FR-017 | render snapshots at width 20 (`narrow_view_clips_rows_and_keeps_the_summary`, `narrow_messages_wrap_above_the_summary`) |
| FR-018 | `config.rs` `remain_on_exit_is_on`; `tests/exited_output.rs` scenarios A, B, and D (held across a manager restart, released by Delete, Stop keeps it) |
| FR-019 | `final_output::ended_while_attached_detaches_and_says_so` (ScriptedHost: the tick sees Ended, one `Detach` call, M-S-ENDED shown); `failed_detach_waits_for_the_user`; the existing `tests/tui_e2e.rs::agent_ending_while_attached_returns_with_notice` (real tmux) |
| FR-020 | `output.rs` `dead_pane_line_is_dropped_only_from_the_last_row` (also clipped at width 20) |
| SC-001 | `tests/budgets.rs` `final_output_view_opens_within_500_ms` |
| SC-005 | `tests/exited_output.rs` scenarios A (failed launch), B (login error), and C (machine restart) |

## 3. Integration scenarios (`tests/exited_output.rs`, real tmux, throwaway socket)

Each scenario creates its own `TempEnv`, git repositories, and host guard, and drops them at the
end. Each one drives the in-process launch (`launch_in_process`) with keys fed as events.

**A — Failed launch in an isolated project (US3, FR-008).** Register an isolated git project. The
fake tool path points to a script that prints `fatal: bad install (sentinel-A)` and exits 1. Create
a session and tick until the row is Exited.

- Expect: the workspace was removed as untouched (004 rule).
- Expect: `Enter` shows `"session-1" — final output (read-only)` and a row containing
  `sentinel-A`.
- Expect: `Ctrl+]` returns with `session-1` selected.

**B — Login error, nothing stored, Delete releases (US1, FR-012, FR-018, SC-007).** The fake tool
prints `Error: not logged in (sentinel-B)` and exits 1. When the row is Exited, press `Enter`.

- Expect: the sentinel is visible.
- Type `abc`, Enter, and `q`. Expect: the view is still open and the fake agent's input log is
  empty (no `send-keys`).
- `Ctrl+]`, then restart the manager on the same socket. Expect: the row is Exited and `Enter`
  shows the sentinel again.
- `grep -r sentinel-B <state dir>` exits 1.
- `X`, `y`. Expect: `tmux list-sessions` no longer lists the handle.

**C — Machine restart (US2, FR-005).** Create a session. Its fake agent exits. Kill the server
(`kill-server`, as `tests/machine_restart.rs` does) and restart the manager.

- Expect: the row is Exited, and `Enter` shows `"session-1": final output no longer available.
  Press X to delete it, or Ctrl+] to go back.`
- `X` opens the Delete question. `y` removes the row.

**D — Stop keeps the output; an unrecorded dead pane is an Unassigned row (FR-018, FR-015,
E-16).** Start a fake agent that prints `still here (sentinel-D)` and then sleeps. Stop it with
`S`, `y`. Expect: the row is Exited and `Enter` shows the sentinel. Then create a host session on
the socket with no record, whose program prints `orphan (sentinel-E)` and exits. Restart the
manager.

- Expect: an Exited Unassigned row for it, and `Enter` shows `sentinel-E`.

## 4. Live attach (FR-019)

`tests/tui_e2e.rs::agent_ending_while_attached_returns_with_notice` stays unchanged and must pass.
With `remain-on-exit on` it passes only if the manager's `detach` call ends the client. An extra
assertion is added after the notice: pressing `Enter` on the row opens the final output view, and
`Ctrl+]` returns.
