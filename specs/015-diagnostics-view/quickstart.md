# Quickstart: Diagnostics View validation

**Feature**: `specs/015-diagnostics-view/spec.md` | **Date**: 2026-12-17

This guide proves the feature end to end inside the `autonomous` container. Every check is
decided by an exit code. No human, real agent tool, credential, network, or GUI is needed.

## 0. Prerequisites

- The Rust toolchain from `mise.toml` (1.100.1, with rustfmt and clippy) and `tmux` 3.x. Both are
  declared in `.autonomous.toml`, and nothing new is added.
- Run every command from the repository root.

## 1. Gates (feature is done only when all pass)

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run. It must print nothing:

```bash
pgrep -af 'tmux.*oxherd-(t|test)-' || true
```

## 2. Requirement → check map

| Requirement | Check (file → test name prefix) |
|-------------|----------------------------------|
| FR-001 open key, empty list, summaries | `src/ui/keys.rs` → `i_is_bound_to_diagnostics`, `browse_summaries_show_diagnostics_before_settings`; `src/ui/mod.rs` rig → `diagnostics_opens_from_every_browse_state`, `diagnostics_key_is_inert_outside_browse` |
| FR-002 installed / missing via `ToolLookup` | `src/diagnostics.rs` → `gather_tools_*` (fake executables in a `TempDir` PATH, all four presence combinations, a non-executable file is missing) |
| FR-003 full / reduced, missing tools too | `src/diagnostics.rs` → `gather_detection_mode_*` (injected `ToolLookup::new` with a reduced Antigravity) |
| FR-004 availability from the launch probe | `src/diagnostics.rs` → `gather_host_available_*`, `gather_host_unavailable_*` (`FixedProbe`); `src/session_host/mod.rs` → `path_probe_matches_session_host_probe` (`ScriptedRunner`) |
| FR-005 count / no server / unknown | `src/diagnostics.rs` → `gather_count_*` (`ScriptedHost` liveness for each variant and cause); `tests/diagnostics.rs` → `counts_sessions_on_the_private_socket`, `no_server_reads_zero_no_server_running` |
| FR-006 namespace only | `tests/diagnostics.rs` → `sessions_on_another_socket_are_not_counted` |
| FR-007 to FR-009 terminal facts | `src/diagnostics.rs` → `terminal_lines_*` (every variant), `shipped_terminal_facts_report_the_given_mouse_and_theme`; rig → `terminal_lines_show_the_mouse_setting_and_the_theme_signal` |
| FR-010 file paths | `src/diagnostics.rs` → `file_paths_equal_sink_and_log_paths`; `src/activity/file.rs` → `file_log_writes_to_log_path` |
| FR-011 close keeps place | rig → `diagnostics_close_keeps_selection_offset_and_folds` (with both `Esc` and `i`), `diagnostics_close_after_selected_session_removed` |
| FR-012 only close and scroll keys act | rig → `diagnostics_ignores_other_keys`, `diagnostics_ctrl_c_quits`; `src/ui/render.rs` → `diagnostics_summary_row` |
| FR-013 read-only, host calls | rig → `diagnostics_makes_only_probe_and_listing_calls`, `diagnostics_writes_no_state_and_no_activity` (`MemorySink`, `MemoryLog`) |
| FR-014 no secrets / output | `tests/architecture.rs` → `diagnostics_reads_no_secrets_or_output`; `tests/diagnostics.rs` → `view_shows_no_env_values_or_agent_output` |
| FR-015 synchronous, timeouts | rig → `diagnostics_drawn_in_same_turn` (render right after `handle_key`); `tests/budgets.rs` → `diagnostics_view_opens_within_100ms` (real `tmux -V` and `list-panes`, timed); `src/diagnostics.rs` → `timed_out_probe_and_listing_read_unknown_timed_out` (`ScriptedRunner` returning `RunError::TimedOut` at once) |
| FR-016 failure isolation, closed reasons | `src/diagnostics.rs` → `unknown_reason_text_*`, `one_failed_fact_leaves_the_rest`; `src/session_host/listing.rs` → `failure_cause_*` |
| FR-017 sizes, wrap, scroll | `src/ui/render.rs` → `diagnostics_snapshot_80x24`, `diagnostics_snapshot_40x10_*`, `diagnostics_scroll_clamps`, `diagnostics_resize_rewraps` |
| FR-018 Linux and macOS, no network | the CI matrix (`.github/workflows/ci.yml`); `tests/architecture.rs` → `no_network_code_in_src`, `target_os_cfg_is_only_in_platform_rs` (unchanged) |
| FR-019 background polls continue | rig → `diagnostics_tick_applies_while_open` (a status change and a save happen while the mode stays `Diagnostics`) |
| SC-001 / SC-004 one screen, same turn, within 100 ms | `diagnostics_drawn_in_same_turn`; `tests/budgets.rs` → `diagnostics_view_opens_within_100ms` (key handling plus first draw at 80×24, real tmux, fastest of three); `tests/tui_e2e.rs` → `i_opens_diagnostics_and_esc_returns` |
| SC-002 combinations | `gather_tools_*` × `gather_detection_mode_*` table (8 cases) |
| SC-003 open / close sequences | `diagnostics_close_keeps_selection_offset_and_folds` table (selected session, project header, Unassigned row, empty list) |
| SC-005 0 leaked values | `view_shows_no_env_values_or_agent_output` |
| SC-006 identical paths | `file_paths_equal_sink_and_log_paths`, `file_log_writes_to_log_path` |
| SC-007 exact theme line | `terminal_lines_show_the_mouse_setting_and_the_theme_signal`, `diagnostics_snapshot_80x24` |

## 3. Scenarios

Each scenario is an automated test. The steps describe what the test does, not manual actions.

### A. Tools and modes (US1)

1. Create a `TempDir` with an executable `claude` and no `agy`. Build `ToolLookup::new(SESSION_TOOLS,
   Some(dir))`.
2. Call `gather` with `FixedProbe` set to available, `ScriptedHost` set to `Listing(empty)`,
   `shipped_terminal_facts()`, and a temporary `StateLocation`.
3. Expect the lines `  Claude Code: installed at <dir>/claude`, `  Antigravity: missing (agy not
   found on PATH)`, and `    status detection: full` twice.
4. Repeat with a reduced Antigravity adapter. Expect the second detection line to read
   `    status detection: reduced (no Waiting or Idle)`, with the tool still missing.
5. Add `agy` with mode `0644`. Expect it to stay missing.

### B. Session host (US2)

1. In `tests/diagnostics.rs`, use `TmuxTestServer` on a private socket. Create 3 sessions there,
   and 2 on a second private socket.
2. Gather with a `TmuxGateway` on the first socket and a `PathProbe` on the `TempEnv` PATH that
   holds the real tmux.
3. Expect `  availability: available at <tmux path>` and `  sessions: 3`.
4. Kill the server. Expect `  sessions: 0 (no server running)`.
5. In unit tests, set `FixedProbe` to `Unavailable(TimedOut)`. Expect `  availability: unavailable
   (timed out)` and `  sessions: unknown (timed out)`, and expect no `Liveness` call in
   `ScriptedHost::calls()`.
6. Script `Unknown(_, Exited(Some(1)))`. Expect `  sessions: unknown (exited with code 1)`, and
   expect no `detail` text anywhere in the lines.

### C. Terminal and files (US3)

1. With injected facts `{Available, On, Light}`, expect `color: available`, `mouse reporting: on`,
   and `theme signal: light`.
2. In the rig, set the mouse setting and a scripted theme signal, then open the view. Expect
   `mouse reporting: on` or `off (keyboard only)`, and `theme signal: light`, `dark`, or
   `none (using dark)` to match.
3. With an empty state directory, the file lines equal `location.state_file` and
   `activity::file::log_path(&location.dir)`. The directory stays empty after `gather`.

### D. Open and close without losing place (US4)

1. In the rig, set up two projects, the second folded, and three sessions. Select the second
   session and scroll so `offset > 0`.
2. Press `i`. Expect `Mode::Diagnostics`, and the summary `↑↓ Scroll  PgUp PgDn Page  i Back  Esc
   Back`.
3. Press Enter, `S`, `X`, `n`, `p`, `q`, and `Ctrl+]`. Expect the mode unchanged, no host call
   beyond the first `Liveness`, no save, and no activity entry.
4. Press `Esc`. Expect `selected`, `offset`, and the folds equal to step 1. Repeat with `i` as
   the close key.
5. With the view open, run one tick in which the selected session's listing shows it ended. Expect
   the session Exited, saved, and logged. After close, the selection follows the existing list
   rules.

### E. No secrets (US5)

1. In `tests/diagnostics.rs`, build a `LaunchEnv` for `TempEnv` whose `agent_env` holds
   `OXHERD_TEST_TOKEN=sk-test-SECRET-123`. Do not call `std::env::set_var`: it is `unsafe` in
   edition 2024, and `unsafe_code` is forbidden.
2. Call `run_launch` with that environment on a private socket. Start one session through the
   returned `Services.host`, with a fake tool that prints `MARKER-OUTPUT-42` and sleeps.
3. Call `diagnostics::gather` with the returned `Services` fields, which is the call the open key
   makes. Join `lines()` into one string. Drawing those lines is covered by the in-crate render
   snapshots.
4. Expect neither string in the result.

### F. End to end (real binary)

1. In `tests/tui_e2e.rs`, start the built binary in a throwaway tmux server at 80×24.
2. Send `i`. Wait for a pane that contains `Diagnostics` and `↑↓ Scroll  PgUp PgDn Page  i Back
   Esc Back`.
3. Send `Escape`. Wait for the main screen again, with the `i Diagnostics  q Quit` summary.
4. Send `q`. Expect exit status 0.
