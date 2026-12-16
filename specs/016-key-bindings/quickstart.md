# Quickstart: Validating Remappable Key Bindings

**Feature**: `016-key-bindings` | Contracts: [key-identity](./contracts/key-identity.md),
[key-bindings-screen](./contracts/key-bindings-screen.md),
[main-screen-keys](./contracts/main-screen-keys.md),
[session-host-detach](./contracts/session-host-detach.md),
[state-store](./contracts/state-store.md) | Data model: [data-model.md](./data-model.md)

Everything here runs in the `autonomous` container, with no person and no real terminal
(constitution I). Test names are the planned names; `tasks.md` may refine them, but every row
must keep at least one exit-code check.

## 1. Gates

Run from the repository root (the toolchain comes from `mise.toml`):

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (the same as in the 008 to 015 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

All of these must succeed. `cargo test` also proves that no crate was added
(`tests/architecture.rs::dependencies_are_exactly_the_planned_set`) and that `keys.rs` has no
platform branch (`keys::tests::bindings_are_identical_on_both_platforms`). While iterating:
`cargo test --lib keys bindings_screen settings_screen config store` and
`cargo test --test settings --test state_store --test tui_e2e --test sessions`.

## 2. Requirement → test map

| Requirement | Checked by |
|---|---|
| FR-001 section, rows, keys, summaries | `src/ui/settings_screen.rs`: `all_has_seven_items_with_key_bindings_last`, `enter_and_space_open_key_bindings`, `esc_in_key_bindings_returns_with_it_selected`; `src/ui/bindings_screen.rs`: `rows_are_the_fifteen_actions_then_reset`, `selection_starts_on_move_up_and_stops_at_ends`, `other_keys_do_nothing_outside_a_capture`; `src/ui/render.rs`: `key_bindings_section_snapshot_80x24`, `capture_shows_press_a_key`; `src/ui/keys.rs`: `key_bindings_summaries_are_exact`; `src/ui/mod.rs`: `mouse_and_paste_do_nothing_in_key_bindings` |
| FR-002 remap takes effect and saves | `src/ui/mod.rs`: `remap_stop_to_x_is_saved_and_in_force`, `remap_replaces_both_default_keys_of_move_up`; `src/ui/bindings_screen.rs`: outcome C7 |
| FR-003 conflict, own key | `src/ui/bindings_screen.rs`: `conflict_names_the_holder_and_changes_nothing`, `own_key_is_accepted_without_change` (incl. `k` on `Up / k`), `every_pair_of_main_list_actions_conflicts` (15×14 table); `src/ui/mod.rs`: `conflict_writes_nothing` (recording sink) |
| FR-004 Detach scope and set | `src/ui/keys.rs`: `detach_set_table` (every class of key-identity §4, accepted and refused); `src/ui/bindings_screen.rs`: `detach_refuses_agent_keys_with_message`, `detach_may_share_a_main_list_key`, `detach_accepts_ctrl_backslash_alt_d_f5` |
| FR-005 Ctrl+C and Esc | `src/ui/bindings_screen.rs`: `ctrl_c_in_capture_is_reserved`, `esc_and_ctrl_bracket_cancel_silently`; `src/ui/mod.rs`: `ctrl_c_in_capture_does_not_quit`, `ctrl_c_outside_capture_does_nothing_in_section` |
| FR-006 timeout | `src/ui/mod.rs` with `FakeTimer`: `capture_times_out_at_five_seconds`, `capture_open_at_4999_ms`, `ignored_events_do_not_extend_the_deadline`, `next_wake_includes_the_capture_deadline` |
| FR-007 never unbound | `src/ui/bindings_screen.rs`: `clear_attempts_are_refused_for_every_action` (Backspace and Del × 15 rows, exact M-KB-CLEAR), `backspace_and_del_can_be_bound_during_capture`, `no_key_sequence_unbinds_an_action` (seeded random sequences over the section's keys, asserting `validate` after each step) |
| FR-008 reset | `src/ui/mod.rs`: `reset_restores_every_default_and_the_first_run_hint_line`, `reset_on_defaults_writes_nothing`, `reset_save_failure_keeps_bindings` |
| FR-009 defaults | `src/ui/keys.rs`: `defaults_are_the_fr009_table`, existing `browse_keys_map_to_their_actions`, `upper_case_x_removes_with_or_without_shift`, `the_six_browse_summaries_list_settings_before_quit` (unchanged), `bindings_are_identical_on_both_platforms` |
| FR-010 texts follow the bindings | `src/ui/keys.rs`: `summaries_follow_remapped_keys`, `select_pair_is_arrows_only_with_both_defaults`; `src/ui/mod.rs`: `limit_message_names_the_settings_key`, `no_tool_message_names_the_new_session_key`, `ended_and_delete_failed_messages_name_the_delete_key`; `src/ui/render.rs`: `final_output_texts_name_current_delete_and_detach`; `src/session_host/config.rs`: `hint_text_names_the_detach_key` |
| FR-011 Detach at next attach | `src/ui/mod.rs`: `attach_and_create_pass_the_current_detach_key` (recording gateway); `src/session_host/config.rs`: `host_config_binds_only_the_given_key`, `host_config_default_equals_the_former_chain`; `tests/sessions.rs`: `every_detach_key_binds_on_a_private_host`; `tests/tui_e2e.rs`: `remapped_detach_detaches_and_the_old_key_reaches_the_agent` |
| FR-012 main list only | `src/ui/mod.rs`: `remapped_keys_do_nothing_in_forms_inputs_confirmations`, `final_output_delete_and_detach_follow_bindings`, `shared_delete_and_detach_key_leaves_output_gone`, `help_key_does_nothing` |
| FR-013 save failure | `src/ui/mod.rs`: `remap_save_failure_keeps_old_binding_and_shows_message` (failing sink; exact M-KB-SAVE; hint line unchanged) |
| FR-014 persistence, format 11 | `src/store/mod.rs`: `default_text_is_version_11`, `version_10_loads_with_default_bindings_and_is_not_rewritten`, `version_9_and_3_to_8_load_with_default_bindings`, `version_11_requires_key_bindings`, `damaged_key_bindings_table` (each rule of state-store §3), `newer_than_11_is_left_untouched`; `tests/state_store.rs`: format-11 round trip; `tests/settings.rs`: `remapped_stop_survives_restart` |
| FR-015 keyboard only, 80×24, resize | `src/ui/render.rs`: `key_bindings_scrolls_with_selection_in_view` (80×10 and 80×24), `resize_keeps_selection_and_capture` |
| FR-016 observation continues | `src/ui/mod.rs`: `statuses_update_and_bell_rings_during_capture`, `section_never_calls_the_host_or_workspace` (recording gateways) |
| FR-017 key identity | `src/ui/keys.rs`: `normalization_table` (key-identity §1), `describe_parse_round_trip_over_the_vocabulary`, `parse_rejects_non_canonical_texts`, `matching_uses_the_same_rule_as_capture` |
| FR-018 scope fence | `tests/architecture.rs`: existing `no_network_code_in_src`, `dependencies_are_exactly_the_planned_set`, `tmux_is_named_only_under_session_host` |
| SC-001, SC-010 budgets | `tests/budgets.rs`: `remapped_key_feedback_within_100_milliseconds_with_10_sessions`; existing attach/detach budget tests in `tests/tui_e2e.rs` stay green |
| SC-002 | `bindings_screen.rs`: `every_pair_of_main_list_actions_conflicts` |
| SC-003 | `bindings_screen.rs`: `no_key_sequence_unbinds_an_action`, `clear_attempts_are_refused_for_every_action` |
| SC-004 | `src/ui/mod.rs`: `reset_restores_every_default_and_the_first_run_hint_line` |
| SC-005 | `src/ui/mod.rs`: `every_rebound_action_acts_on_new_key_not_old` (one row per main-list action); `tests/tui_e2e.rs`: `remapped_detach_detaches_and_the_old_key_reaches_the_agent` |
| SC-006 | `tests/settings.rs`: `remapped_stop_survives_restart`; `src/ui/mod.rs`: `remap_save_failure_keeps_old_binding_and_shows_message` |
| SC-007 | `src/ui/mod.rs`: `capture_times_out_at_five_seconds` |
| SC-008 | every existing exact-text and key test in `keys.rs`, `render.rs`, `mod.rs`, `tests/*.rs` passes unchanged except the changed checks listed in plan.md |
| SC-009 | `src/ui/mod.rs`: `no_visible_text_names_a_removed_key` (remaps Settings, New session, Attach, Delete, Detach; renders every state and message of main-screen-keys §3–§4; asserts the new keys appear and the old keys do not) |

## 3. End-to-end scenarios

Each runs the real binary in a throwaway outer tmux pane (`tests/tui_e2e.rs` harness), with a
temporary state directory and fake agents, all removed on drop.

### A. Remap Stop to `x` and use it (US1)

1. Start with one project and one running fake-agent session.
2. Send `s`, select `Key bindings` (Down ×6), Enter; select `Stop` (Down ×9), Enter; send `x`.
3. Expect the row `Stop                  x`. Send Esc twice.
4. Expect the hint line to contain `x Stop` and not `S Stop`.
5. Send `S`: no confirmation appears. Send `x`: the stop confirmation appears; send any other
   key to cancel.
6. Quit with `q`; read `state.json`: `"version": 11` and `"stop": ["x"]`.
7. Restart: the hint line still shows `x Stop`.

### B. Detach through the session host (US4)

1. Seed a version-11 state file with `"detach": ["Ctrl+\\"]` and a recording fake agent.
2. Attach with Enter. Expect the status line `Ctrl+\ Detach  session-1 · api`.
3. Send `C-]` to the outer pane: the agent's record holds byte `0x1D`; the status line is still
   shown.
4. Send `C-\`: the list is back with `session-1` selected, within `ATTACH_BUDGET`.
5. Shared key (spec US4 AS4): seed `"stop": ["F5"]` and `"detach": ["F5"]`, attach with Enter,
   send `F5`: the list is back with `session-1` selected, within `ATTACH_BUDGET`, and no stop
   confirmation appears.

### C. Refusals (US2), in the unit layer

Run `cargo test --lib bindings_screen` — the outcome table C1–C7 and every message of
key-bindings-screen §5 are asserted with exact text. The timeout is driven by `FakeTimer`
(`cargo test --lib capture_times_out`).

### D. Expected outcomes

- All gates of §1 pass.
- The residue check prints nothing and exits 0.
- No file outside the temporary directories changes.
