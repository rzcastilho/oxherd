# Phase 7 report: Polish and cross-cutting concerns

Run on tmux 3.3a (container), Rust 1.100.1.

## T044
- `tests/budgets.rs`: `ten_sessions_attached_idle_cpu_under_two_percent_with_mouse_on` (SC-007). It shares its body with the 026 test through `attached_idle_budget(clickable)`, sets Mouse on and `host_status_clicks`, and asserts `effective_mouse() == On`, no bar write, CPU under 2%.
- `src/ui/mod.rs` (`mod attached`): `ten_idle_polls_with_clickable_bars_write_no_bar`. At least 9 polls, every host mouse `On`, no `set_bars`.

## T045 gates
- `cargo fmt --check`: exit 0.
- `cargo clippy --all-targets --all-features -- -D warnings`: exit 0.
- `cargo test --all-targets`: exit 0, 3139 lib tests and every integration target passed, 0 failed.
- `cargo build --release`: exit 0.

## T046 residue
`pgrep -x tmux` finds no process. The literal `pgrep -af 'tmux -L'` matches only its own shell command line (it contains the pattern), not a tmux server.

## T047 scenario map (quickstart §3)
| Line | Tests |
|------|-------|
| 3.1 click switches | `ui::tests::attached::a_click_that_switches_to_the_third_session_keeps_the_bars_clickable`; `session_host::bar::a_clickable_bar_wraps_each_tokened_entry_in_a_range`; `ui::session_bar::two_sessions_with_one_name_get_two_tokens_each_for_its_own_handle`; `tests/sessions.rs::the_click_binding_reaches_the_session_each_token_names`; `tests/tui_e2e.rs::a_click_on_an_entry_of_the_bar_switches_to_it` |
| 3.2 Mouse off | `session_host::config::mouse_off_gives_the_feature_026_chain_and_table_even_with_clicks`; `ui::tests::attached::mouse_off_in_the_settings_writes_bars_that_take_no_click`; `tests/sessions.rs::an_attach_with_mouse_off_after_one_with_on_removes_the_binding`; `tests/state_store.rs` unchanged |
| 3.3 inert clicks | `session_host::bar::a_range_never_covers_the_hints_the_attached_entry_or_an_untokened_entry`; `ui::session_bar::only_a_switchable_entry_gets_a_token`; `tests/sessions.rs::a_click_on_an_unmapped_or_stale_token_runs_no_switch_and_no_error`; `tests/tui_e2e.rs::clicks_that_must_do_nothing_leave_the_session_and_the_agent_alone` |
| 3.4 version gate | `session_host::tests::host_version_parses_the_numbered_forms`, `host_version_refuses_every_other_form`, `status_clicks_need_tmux_3_4_or_newer`, `the_probe_keeps_the_version_of_the_output`; `ui::tests::attached::a_host_without_status_clicks_gives_off_bars_and_no_error`; `tests/tui_e2e.rs` click test fallback branch |
| 3.5 pane and names | `tests/sessions.rs::the_only_mouse_key_bound_is_the_status_click_in_the_session_tables`, `odd_session_names_stay_text_and_click_to_the_right_session`; `tests/tui_e2e.rs::a_pane_that_asked_for_the_mouse_gets_press_release_and_wheel`, `a_pane_without_mouse_mode_gets_nothing_from_the_mouse`; `session_host::bar::odd_names_render_as_text_and_add_no_range_of_their_own` |
| 3.6 architecture and docs | `tests/architecture.rs::mouse_option_and_click_binding_written_only_in_session_host_config`, `mouse_sequences_written_only_in_ui_terminal`; `ui::help_screen::the_attached_group_ends_with_the_mouse_line`; `tests/release_docs.rs::readme_mouse_row_describes_the_bar_click_and_the_inert_mouse` |

No gap found.

## Real click coverage
The container has tmux 3.3a, so the real-click tests in `tests/tui_e2e.rs` ran their fallback branch (`mouse off`, no `MouseDown1Status`, session unchanged). The real click ran only where tmux is 3.4 or newer (CI). This is Out of autonomous scope per plan.md.
