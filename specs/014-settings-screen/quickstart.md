# Quickstart: Validate Settings Screen and Themes

**Feature**: `014-settings-screen` | **Plan**: [plan.md](./plan.md)

Every check below is headless and decided by an exit code. No real terminal, no real agent tool,
no network, and no person is needed (constitution I). Behavior details live in the contracts:
[settings-screen.md](./contracts/settings-screen.md), [theme.md](./contracts/theme.md),
[state-store.md](./contracts/state-store.md), [main-screen.md](./contracts/main-screen.md).

## 1. Prerequisites and gates

- The container toolchain from `.autonomous.toml`: mise with the Rust version pinned in
  `mise.toml`, tmux, git, and procps. Nothing new is needed.
- Run from the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (the same as in the 008 to 013 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

All of these must succeed. While iterating, run only this feature's tests:
`cargo test --lib settings theme` and `cargo test --test settings --test state_store`.

## 2. Requirement → check map

Test names are indicative; the tasks phase fixes them. "NEW" unless marked.

| Requirement | Check (file :: test) |
|---|---|
| FR-001, US1-1, US1-4 | `src/ui/keys.rs` :: `plain_s_opens_settings_and_upper_case_s_stays_stop`; `src/ui/mod.rs` :: `s_opens_settings_with_theme_selected`, `esc_closes_settings_keeping_selection_and_folds` |
| FR-002 | `src/ui/render.rs` :: `settings_lists_exactly_five_items_snapshot` |
| FR-003, SC-008 | `src/ui/settings_screen.rs` :: key table tests (movement bounds, theme cycle, toggles, tool step, entry edit/confirm/cancel, other keys inert, Ctrl+C inert) |
| FR-004, US1-2, US1-7, SC-004 | `src/ui/mod.rs` :: `settings_change_is_saved_and_in_force`, `settings_save_failure_keeps_old_value_and_says_so`, `settings_unconfirmed_save_applies_with_notice` |
| FR-005, US1-3, US1-6 | `src/store/mod.rs` :: format-9 round trip, version 1–5 and 6–8 defaults, no rewrite on load; `tests/state_store.rs` :: damaged version-9 cases; `tests/settings.rs` :: `values_survive_restart` |
| FR-006, US2-1, US2-6 | `src/ui/mod.rs` :: `theme_change_redraws_in_new_palette_at_once`; `src/launch.rs` :: `first_run_theme_is_system` |
| FR-007, US2-4, US2-5, US2-7, SC-006 | `src/ui/theme.rs` :: `colorfgbg_table`, `resolve_table`; `src/ui/mod.rs` :: `selecting_system_reads_signal_once_and_shows_system`; `src/launch.rs` :: `system_theme_follows_colorfgbg_at_launch` (light, dark, unset) |
| FR-008, US2-2, SC-002 | `src/ui/theme.rs` :: `every_pair_meets_4_5_to_1`, `palette_uses_only_indexed_16_to_255`; `src/ui/render.rs` :: `themed_cells_use_only_palette_pairs` (every screen kind, both themes) |
| FR-009, US2-3, SC-003 | `src/ui/render.rs` :: `status_symbol_and_label_present_in_both_themes`, `selected_row_keeps_marker_when_themed` |
| FR-010, US1-5 | `src/ui/mod.rs` :: `bell_off_from_settings_silences_next_transition`, `bell_on_again_rings_next_transition` (existing 006 bell tests unchanged) |
| FR-011, US4-1, US4-2, US4-6, US4-7, SC-007 | `src/ui/mod.rs` :: `form_preselects_default_tool`, `form_falls_back_when_default_tool_missing`, `form_tool_change_keeps_saved_default`; `src/ui/settings_screen.rs` :: `tool_values_automatic_not_installed_unavailable` |
| FR-012, US4-3, US4-4, US4-5 | `src/ui/form.rs` :: `isolated_default_applies_only_when_available`; `src/ui/mod.rs` :: `form_switch_change_keeps_saved_default` |
| FR-013, US3-5 | `src/settings.rs` :: `session_limit_parse_accepts_one_to_9999_with_leading_zeros`, `session_limit_parse_rejects_out_of_range_and_non_digits`; `src/ui/settings_screen.rs` :: `invalid_limit_entry_shows_message_and_keeps_limit` |
| FR-014, FR-015, US3-1–US3-3, US3-7, SC-005 | `src/ui/mod.rs` :: `limit_from_settings_blocks_and_unblocks`, `lowering_limit_stops_nothing`, `both_tools_count_toward_limit`; `tests/settings.rs` :: `limit_three_with_five_running` (real tmux, fake agents) |
| FR-016, US3-4 | `src/ui/mod.rs` :: `limit_message_points_to_settings` (changed check: old text) |
| FR-017 | `src/ui/mod.rs` :: `ticks_continue_while_settings_open`, `settings_keys_never_call_gateways` |
| FR-018 | `src/ui/render.rs` :: `settings_at_80x24`, `settings_clips_at_40x10_and_20x6`, `settings_resize_keeps_entry` |
| FR-019 | `tests/architecture.rs` (existing, unchanged): dependency set, no network, `cfg(target_os` only in `platform.rs`, tool names only in adapters |
| SC-001, SC-009 | `tests/budgets.rs` :: `settings_keys_within_100_milliseconds_with_10_sessions` |
| US3-6 | `src/settings.rs` :: `defaults_are_system_bell_on_no_tool_isolation_on_limit_10`; existing limit tests with the default settings |

## 3. End-to-end scenarios (`tests/settings.rs`)

Each scenario uses the existing launch rig of `tests/common/mod.rs`: a temporary state directory,
a private tmux socket, fake agent executables on a temporary `PATH`, scripted key events, and a
`TestBackend` terminal. Each cleans up on drop.

- **A — Survives restart**: launch; `s`; Down; Enter (bell off); Down×3 (Session limit); Enter;
  Backspace×2; type `7`; Enter; Up; Enter (default isolation off); Esc; `q`. Expect
  `state.json` version 9 with `bell_enabled: false`, `session_limit: 7`, `default_isolation:
  false`. Launch again on the same directory; `s`; the Settings screen shows `off`, `off`, `7`.
- **B — Limit below count**: start five fake sessions; set the limit to 3; expect all five rows
  still live and the host still listing five; `n` shows M-S-LIMIT with `5 of 3`; delete three;
  `n` opens the form.
- **C — Save failure**: covered at unit level only (`src/ui/mod.rs` with
  `MemorySink::failing(false, …)`): change the theme; expect the old value on screen and in force,
  the M-SET-SAVE notice, and no saved state. A read-only directory is not used end to end, because
  a privileged test user can still write it.
- **D — Older file**: seed a version-8 `state.json` with `bell_enabled: false`; launch and quit
  without changes; expect the file byte-identical; Settings shows bell `off`, theme `system`,
  limit `10`.

## 4. Expected outcomes

- All gates of §1 pass and the residue check finds nothing.
- `state.json` written by this build has `"version": 9` and the five settings fields.
- No test reads a real terminal's colors; the theme signal comes from `ScriptedSignal` or from a
  `COLORFGBG` value placed in `LaunchEnv`.
