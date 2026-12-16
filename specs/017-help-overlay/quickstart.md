# Quickstart: Validating the Help Overlay

**Feature**: `017-help-overlay` | Contracts: [help-overlay](./contracts/help-overlay.md),
[main-screen-keys](./contracts/main-screen-keys.md) | Data model: [data-model.md](./data-model.md)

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

Residue check after the test run (the same as in the 008 to 016 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

All of these must succeed. `cargo test` also proves that no crate was added
(`tests/architecture.rs::dependencies_are_exactly_the_planned_set`), that nothing opens a network
socket (`no_network_code_in_src`), and that only the session host names tmux. While iterating:
`cargo test --lib help_screen keys render ui::tests` and
`cargo test --test tui_e2e --test budgets --test projects`.

## 2. Requirement → test map

Unit tests live in the `#[cfg(test)]` module of the file named; `mod.rs` tests use the existing
in-module `Rig` helpers and the harness of `src/ui/testing.rs` (scripted events, `FakeTimer`,
`MemorySink`, scripted host). `render` snapshots are drawn with ratatui's `TestBackend`.

| Requirement | Check (file → test) |
|---|---|
| FR-001 opens from every browse state | `mod.rs` → `help_key_opens_the_overlay_in_every_browse_state` (empty, header, running, exited, Unassigned, Unassigned exited, with a Waiting session) |
| FR-001 not from other modes | `mod.rs` → `help_key_keeps_its_old_meaning_outside_the_list` (Input types `?`, Quick prompt types `?`, confirmations cancel, NewSession form, Settings, key section, FinalOutput: mode is not `Help`) |
| FR-002 groups, order, each action once | `help_screen.rs` → `groups_hold_every_action_once_in_order`; `render.rs` → `help_overlay_at_80x24_top` snapshot |
| FR-003 entry form, two keys, no cut | `help_screen.rs` → `default_lines_at_width_78_are_the_contract_text`, `two_keys_are_joined_by_slash`, `no_text_is_lost_at_any_width_1_to_120`, `no_line_is_wider_than_the_width` |
| FR-004 bindings in force | `help_screen.rs` → `remapped_keys_show_and_old_keys_do_not`; `mod.rs` → `overlay_shows_bindings_changed_in_settings_without_restart` |
| FR-005 macOS note last, every platform | `help_screen.rs` → `the_macos_note_ends_the_content`; no `cfg` in `help_screen.rs` (`help_screen_has_no_platform_branch`, source scan) |
| FR-006 close keys, same state | `help_screen.rs` → `help_key_and_esc_close`; `mod.rs` → `closing_keeps_selection_folds_and_list_offset` |
| FR-007 inert keys, no message | `help_screen.rs` → `every_other_key_does_nothing` (table: all 14 other action defaults, `Tab`, chars, modified arrows, `F5`); `mod.rs` → `action_keys_do_nothing_while_the_overlay_is_open` (mode, selection, sessions, sink writes, gateway calls, notices unchanged), `mouse_and_paste_do_nothing_while_the_overlay_is_open`, `ctrl_c_quits_from_the_overlay`, `keys_in_the_overlay_dismiss_next_key_notices`, `help_press_that_opens_dismisses_next_key_notices` |
| FR-007 Help key that is also a scroll key | `help_screen.rs` → `a_help_key_that_is_a_scroll_key_closes_and_does_not_scroll` (Help on `Down`, `End`, … after moving Move down) |
| FR-008 80×24 reachability and bounds | `render.rs` → `help_overlay_80x24_scrolls_to_every_line` (union of seen rows = all 30 lines), `help_overlay_at_80x24_end` snapshot; `help_screen.rs` → `scroll_keys_move_and_stop_at_both_ends` |
| FR-008 large and small sizes | `render.rs` → `help_overlay_at_120x50_shows_everything_and_scroll_keys_do_nothing`, `help_overlay_draws_at_small_sizes_without_panic` (40×10, 20×5, 10×3, 1×1, 0-height list with many notices) |
| FR-009 key summary | `keys.rs` → `help_summary_names_the_current_help_key`; `render.rs` snapshots show `↑↓ Scroll  ?/Esc Close` |
| FR-010 start at top, resize | `mod.rs` → `reopening_starts_at_the_top`; `render.rs` → `resize_keeps_the_top_line_clamped` |
| FR-011 background updates continue | `mod.rs` → `status_and_bell_update_while_the_overlay_is_open`, `a_selected_session_that_goes_away_is_repaired_under_the_overlay` |
| FR-012 hint lines start with Help | `keys.rs` → `every_browse_summary_starts_with_the_help_pair` (defaults and Help on `H`); `render.rs` → `help_hint_is_visible_at_80_columns_in_every_browse_state`; updated exact-text tests (contracts/main-screen-keys.md §4) |
| FR-013 keyboard only, ≤ 100 ms | `tests/budgets.rs` → `help_keys_within_100_milliseconds_with_10_sessions` |
| FR-014 nothing saved, no scope creep | `mod.rs` → `the_overlay_writes_nothing` (`MemorySink::saved()` empty across open/scroll/close); `tests/architecture.rs` existing network and crate checks |
| SC-001 | `tests/tui_e2e.rs` → `help_overlay_opens_and_closes_in_the_real_terminal` + budget test |
| SC-002 | `mod.rs` → `every_help_entry_key_triggers_its_action` (for defaults and a remapped set: the key shown for each main-list action, pressed after closing, does that action; Detach's key equals `bindings.detach()`) |
| SC-003 | `mod.rs` → `closing_keeps_selection_folds_and_list_offset` (long list scrolled, a folded project) |
| SC-004 | `render.rs` → `help_overlay_80x24_scrolls_to_every_line` |
| SC-005 | `mod.rs` → `action_keys_do_nothing_while_the_overlay_is_open` |
| SC-006 | `help_screen.rs` → `help_screen_has_no_platform_branch`; existing `keys::tests::bindings_are_identical_on_both_platforms` |
| SC-007 | `tests/budgets.rs` new test; existing `status_change_visible_within_two_seconds` and idle CPU tests stay green |
| SC-008 | `render.rs` → `help_hint_is_visible_at_80_columns_in_every_browse_state` |

Edge cases: `Repeat`/`Release` of the Help key while open → `mod.rs`
`key_repeat_does_not_close_the_overlay`; Detach sharing a key with a main-list action → both
entries show it (`help_screen.rs` `shared_detach_key_shows_on_both_entries`); damaged state with
defaults loaded → covered by FR-004 with `KeyBindings::default()`; mouse setting on and off →
`mouse_and_paste_do_nothing_while_the_overlay_is_open` runs with both; `wants_mouse()` unchanged
in `Mode::Help` → `wants_mouse_is_the_setting_and_not_settings_or_the_final_output` gains the
`Help` case (returns the setting).

## 3. End-to-end scenario (real binary, throwaway tmux pane)

`tests/tui_e2e.rs::help_overlay_opens_and_closes_in_the_real_terminal`, using the existing
`TmuxTestServer` / `TempEnv` guards (private socket, `kill-server` on drop):

1. Launch `oxherd` at 80×24 with one registered project (temp git repo) and the fake agent tool.
2. Wait for the browse summary `? Help  a Add project  n New session  …` on the last row.
3. `send-keys ?` → the pane shows `Help` on the top border, `List` as the first content line,
   and `↑↓ Scroll  ?/Esc Close` on the last row.
4. `send-keys End` → the pane shows `configuration before they reach oxherd.`
5. `send-keys X` then `q` → the pane still shows the overlay; the process is alive; no
   confirmation text appears.
6. `send-keys Escape` → the browse summary is back and the project header is still the selected
   row.
7. `send-keys q` → the process exits with status 0 and the terminal is restored
   (`assert_terminal_restored`).

Expected: every step's wait succeeds within the existing e2e timeouts; the test leaves no tmux
server or temp directory behind.

## 4. Manual smoke (operator only, not a task)

`cargo run --release`, press `?`, scroll with `PageDown`/`End`, close with `?` or `Esc`. On macOS,
check that `PageUp`/`PageDown`/`Home`/`End` reach the manager (spec A-9).
