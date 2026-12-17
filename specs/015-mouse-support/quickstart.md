# Quickstart: Validating Mouse Support

**Feature**: `015-mouse-support` | Contracts: [main-screen-mouse](./contracts/main-screen-mouse.md),
[terminal-mouse](./contracts/terminal-mouse.md), [settings-screen](./contracts/settings-screen.md),
[state-store](./contracts/state-store.md) | Data model: [data-model.md](./data-model.md)

Everything here runs in the `autonomous` container, with no person and no real terminal
(constitution I).

## 1. Gates

Run from the repository root (the toolchain comes from `mise.toml`):

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (the same as in the 008 to 014 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

All of these must succeed. `cargo test` also proves that no new crate was added
(`tests/architecture.rs::dependencies_are_exactly_the_planned_set`). While iterating:
`cargo test --lib mouse settings terminal` and `cargo test --test tui_e2e --test settings --test state_store`.

## 2. Requirement → test map

| Requirement | Checked by |
|---|---|
| FR-001 click selects | `src/ui/mod.rs`: `left_press_on_a_session_row_selects_it_and_nothing_else`, `modifiers_do_not_change_a_press` |
| FR-002 header fold | `src/ui/mod.rs`: `left_press_on_a_header_selects_and_toggles_fold`, `header_press_on_a_missing_project_folds`, `header_press_save_failure_keeps_fold_and_raises_notice`, `pair_on_a_header_toggles_once`; `src/ui/render.rs`: folded header snapshot with counts |
| FR-003 double-click | `src/ui/mod.rs`: `pair_within_500_ms_attaches`, `pair_at_500_ms_attaches_501_does_not`, `press_on_other_row_between_breaks_the_pair`, `key_between_breaks_the_pair`, `resize_between_breaks_the_pair`, `third_press_is_a_single_click`, `pair_on_ended_session_opens_final_output`, `pair_on_stopping_session_shows_stopping_notice`, `pair_on_unassigned_row_attaches_like_enter`, `pair_survives_a_redraw_that_moves_the_row`; `tests/tui_e2e.rs`: `double_click_attaches_and_detach_returns_selected` |
| FR-004 wheel | `src/ui/mouse.rs`: `scroll` table and `selection_stays_in_view_for_every_notch_sequence`; `src/ui/mod.rs`: `wheel_scrolls_three_rows_and_moves_selection_into_view`, `wheel_on_a_list_that_fits_does_nothing`, `wheel_then_j_moves_one_row`; `tests/tui_e2e.rs`: `wheel_scrolls_a_long_list` |
| FR-005 inert events | `src/ui/mouse.rs`: `intent` table; `src/ui/mod.rs`: `inert_mouse_events_change_nothing_and_keep_notices`, `presses_outside_rows_do_nothing` |
| FR-006 only on the list | `src/ui/mod.rs`: `mouse_does_nothing_in_every_other_mode` (one table over all 11 non-Browse modes × press and wheel, with recording gateways) |
| FR-007 keyboard parity | Existing key tests pass unchanged. `src/ui/mod.rs`: `keyboard_results_equal_with_mouse_on_and_off` (replays a key script under both settings and compares `App`) |
| FR-008 Settings item | `src/ui/settings_screen.rs`: `all_has_six_items_with_mouse_second`, `enter_and_space_toggle_mouse`; `src/ui/render.rs`: `settings_lists_six_items_with_mouse_second_and_no_key_binding_item` |
| FR-009 commit and save | `src/ui/mod.rs`: `mouse_toggle_is_saved_and_in_force`, `mouse_toggle_save_failure_keeps_old_value`; `src/store/mod.rs` and `tests/state_store.rs`: format-10 cases |
| FR-010 request rules | `src/ui/mod.rs`: `loop_requests_mouse_only_when_on_and_list_shown`, `mouse_off_never_requests`; `tests/tui_e2e.rs`: `outer_pane_mouse_flags_follow_the_setting`; `src/session_host/config.rs`: existing `mouse off` assertion |
| FR-011 handover and exit | `src/ui/terminal.rs`: `suspend_releases_mouse_first`, `resume_does_not_request_mouse`, `restore_releases_mouse_first`; `src/ui/mod.rs`: `attach_releases_mouse_and_rerequests_only_if_on`; `tests/tui_e2e.rs`: `quit_releases_mouse_reporting` |
| FR-012 no support or refused | `src/ui/terminal.rs`: `failing_mouse_steps_are_ignored`; `src/ui/mod.rs`: `run_without_mouse_events_shows_no_notice` |
| FR-013 deterministic | All double-click tests use `FakeTimer`. `tests/architecture.rs`: `mouse_sequences_written_only_in_ui_terminal` |
| FR-014 scope fence | `tests/architecture.rs`: existing `no_network_code_in_src`, `dependencies_are_exactly_the_planned_set`; `src/ui/mouse.rs`: `intent` table (only three kinds act) |
| SC-001, SC-008 budgets | `tests/budgets.rs`: `mouse_click_within_100_milliseconds_with_10_sessions` (row click, header click, double-click); `tests/tui_e2e.rs`: `double_click_attaches_and_detach_returns_selected` (attach within `ATTACH_BUDGET`) |
| SC-002 | `src/ui/mouse.rs`: `selection_stays_in_view_for_every_notch_sequence` (25 rows) |
| SC-003 | `src/ui/mod.rs`: `mouse_off_never_requests`, `attach_releases_mouse_and_rerequests_only_if_on` |
| SC-004 | `src/ui/mod.rs`: `keyboard_results_equal_with_mouse_on_and_off` |
| SC-005 | `src/ui/mod.rs`: `run_without_mouse_events_shows_no_notice` |
| SC-006 | `src/ui/mod.rs`: `mouse_does_nothing_in_every_other_mode` |
| SC-007 | `tests/settings.rs`: `mouse_off_survives_restart`; `src/ui/mod.rs`: `mouse_toggle_save_failure_keeps_old_value` |

Test names are the plan's proposal. `/speckit-tasks` may rename them, but must keep one named
check per row.

## 3. End-to-end scenarios

All scenarios use the existing `tests/tui_e2e.rs` harness. It runs the built binary in a
throwaway outer tmux pane, uses fake agents, and uses a temporary state directory. Mouse input is
sent as SGR bytes with `send-keys -l` (research MS-15). `(x, y)` are 1-based pane coordinates.

### A. Click, fold, double-click (US1)

1. Start at 120×12 with project `api` and two sessions, so the list fits.
2. Send `\x1b[<0;10;3M\x1b[<0;10;3m` (press and release on row 3, the second session).
   Expect the `>` marker on that row.
3. Send a press on row 1 (the `api` header). Expect the header to be selected and the sessions to
   be hidden, with the counts still on the header.
4. Send `Escape`. In Browse it does nothing except break a pending pair (A-MS1). Send a press on
   row 1 again. Expect the sessions shown again. Breaking the pair with a key keeps this step
   independent of real time. The 500 ms edges are unit-tested with `FakeTimer`.
5. Send two presses on a Working session row in one `send-keys -l` call. Expect the detach hint.
   Send `C-]`. Expect the list with that row selected.

### B. Wheel (US2)

1. Start at 80×10 with 25 sessions in 3 projects.
2. Send `\x1b[<65;5;3M` (wheel down) five times. After each, the screen shows a `>` row.
3. Send wheel up until the first header shows. Send `j`. Expect the selection to move one row.

### C. Setting off, restart (US3)

1. Start. Expect outer `#{mouse_standard_flag}` = `1` and `#{mouse_sgr_flag}` = `1`.
2. Press `s`, Down, Enter (Mouse → off). Expect the flags to be `0` while Settings is open.
3. Press Esc. Expect the flags still `0`. A press on a session row changes nothing on screen.
4. Press `q`. Restart on the same state directory. Expect the flags `0`. `s` shows `Mouse off`.
5. `state.json` holds `"version": 10` and `"mouse_enabled": false`.

### D. Attach gives the mouse to the agent (US5)

1. A fake agent writes `\x1b[?1000h\x1b[?1006h` and then logs its input.
2. Attach. Expect the outer flags to be `1`, set by the agent through the private tmux client,
   not by the manager.
3. Send a press at row 2. Expect the agent's log to contain an SGR press report.
4. Detach with `C-]`. Expect the selection to be unchanged and the flags to follow the setting.
5. Repeat with the setting off, and with an agent that never asks for the mouse. The outer flags
   are then `0` while attached.

### E. Quit (US5-3)

Press `q`. Expect the outer pane's mouse flags `0` and the terminal restored (existing
`assert_terminal_restored`).

## 4. Expected outcome

All gates in §1 pass. Every row of §2 names a test that passes after the change. Each new test
failed before the change, except the regression guards T036 and T040 (tasks.md), which are
proved by a mutation check instead (plan.md Complexity Tracking). Scenarios A to E pass in `cargo test --test tui_e2e` on Linux. macOS runs the same
suite in CI.
