# Quickstart: Validate the sessions slice

Runnable validation guide for [plan.md](./plan.md). Formats and texts are in
[contracts/](./contracts/); entities in [data-model.md](./data-model.md). Every check is decided
by an exit code; no person, real terminal, real agent tool, credentials, or network is needed.

## 0. Prerequisites

- The `autonomous` container (or any Linux/macOS machine) with the tools of `.autonomous.toml`:
  Rust 1.100.1 through mise, `tmux` (3.3a in the container), `git`, `/bin/sh`, `pgrep` (procps,
  declared in `.autonomous.toml`; used only by the post-run residue check below, never by tests).
- No real `claude` is used: tests put fake agents named `claude` (shell scripts, research S-20) on
  a temporary `PATH`.
- Every test that touches tmux uses its own socket (`oxherd-t-<pid>-<n>`) or its own
  `TMUX_TMPDIR`, and kills its server on drop.

## 1. Mandatory gates

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four exit 0. After `cargo test`, no `oxherd-t-*` socket, no fake-agent process, and no temp
directory created by the tests remains:

```sh
pgrep -f 'oxherd-fake-agent' ; test $? -eq 1
```

## 2. Scenario map (requirement → automated check)

| Requirement / scenario | Check | Kind |
|---|---|---|
| US1-1, FR-001, FR-003, FR-005 form content | `tests/sessions.rs::form_opens_with_tool_proposed_name_and_disabled_switch` | in-process, `TestBackend` snapshot |
| US1-2, FR-008, FR-010, SC-001 create runs agent in project dir | `tests/sessions.rs::confirm_starts_the_agent_in_the_project_dir_and_selects_the_row` (real throwaway host; fake agent writes `pwd`) | in-process + real tmux |
| US1-3, SC-002, FR-004 case collision | `src/sessions/name.rs` unit tests + `tests/sessions.rs::fix_login_collides_with_Fix_Login` | unit + in-process |
| US1-4 name rules | `src/sessions/name.rs` table test (empty, 41 chars, leading `-`, `_`, non-ASCII, spaces trimmed) | unit |
| US1-5, FR-006, SC-008 limit | `src/ui` unit: 10 Working → `n` shows M-S-LIMIT, no form; Exited not counted; re-check at confirm | unit (ScriptedHost) |
| US1-6, FR-007 shared-files warning | `src/ui` unit snapshot of the form | unit |
| US1-7, SC-002 agent exits at once | `tests/sessions.rs::an_agent_that_exits_at_once_becomes_exited` (fake `exit 0`, ticks with real timer ≤ 2 s) | in-process + real tmux |
| US1-8 Esc | `src/ui` unit: `Esc` → no `create`, no save | unit |
| FR-002 tool removed at confirm | `src/ui` unit: lookup empty at confirm → M-S-START-TOOL, no host call | unit |
| FR-009 directory missing / host refuses / save fails | `src/ui` units: M-S-NO-DIR; ScriptedHost create error → M-S-START-HOST; failing `MemorySink` → `kill(pid)` + `remove(handle)` + M-S-START-SAVE; `kill` error → M-S-ROLLBACK | unit |
| FR-008 environment, no leak | `tests/sessions.rs::agent_gets_the_sentinel_and_no_argv_or_file_holds_it` (recording runner; scan every argv and every file under the state dir) and `…_stale_global_is_not_inherited` | in-process + real tmux |
| FR-026 handles, exact match | `tests/sessions.rs::session_1_and_session_10_are_independent`; `src/session_host` unit: argv uses `=oxherd-1` / `=oxherd-1:` | in-process + unit |
| FR-026 skip present handle | `tests/sessions.rs::a_present_handle_is_skipped_and_left_running` | in-process + real tmux |
| FR-011, FR-013 rows and counts | `src/ui/render.rs` snapshots (110×12 example, 30-column truncation, folded counts) | unit |
| FR-014, US3-5, SC-005 exit detected ≤ 2 s | `tests/sessions.rs::ended_agent_shows_exited_within_two_seconds` | in-process + real tmux |
| FR-014 Unknown never marks Exited | `src/ui` unit: ScriptedHost `Unknown` → statuses unchanged, one M-S-HOST-QUERY | unit |
| US2-1…3, FR-015, FR-016, SC-003 attach / keys / detach ≤ 500 ms | `tests/tui_e2e.rs::attach_sends_every_key_but_detach_and_returns` (binary in throwaway pane; fake agent `stty raw; cat > out`; `send-keys` text, `C-c`, `C-]`) | e2e |
| US2-4 resize | `tests/tui_e2e.rs::resize_while_attached_reaches_the_agent` (`resize-window`, fake agent prints `stty size` on `SIGWINCH`) | e2e |
| US2-5, FR-017 agent ends while attached | `tests/tui_e2e.rs::agent_ending_while_attached_returns_with_notice` | e2e |
| US2-6, FR-018 attach Exited | `src/ui` unit: M-S-EXITED, no `attach` call | unit |
| US2-7, FR-016 hint line | `tests/tui_e2e.rs` capture shows `Ctrl+] Detach  session-1 · api`; project name with `#` and trailing `;` shown literally | e2e |
| FR-015 nested in user tmux | `tests/tui_e2e.rs::attach_works_with_TMUX_set` (binary started with `TMUX=/dummy,1,0`) | e2e |
| FR-015 user config ignored | `tests/sessions.rs::private_host_has_only_the_detach_binding` (`HOME` with a `.tmux.conf` binding `C-a`; `list-keys` on the test socket) | in-process + real tmux |
| US3-1, US3-2, FR-025, SC-004 quit / kill keeps agents | `tests/tui_e2e.rs::quit_and_kill_leave_agents_running` (`q`, then relaunch; `kill -9` of the binary) | e2e |
| US3-3, US3-4, FR-028 reconciliation | `tests/sessions.rs::relaunch_shows_live_and_exited` (via `run_launch`) | in-process + real tmux |
| US3-6 v2 state loads | `tests/state_store.rs::v2_file_loads_with_zero_sessions_and_is_not_rewritten` | integration |
| US4-1, FR-019 Stop confirm keys | `src/ui` unit: every key but `y` cancels | unit |
| US4-2…4, FR-020, SC-006 escalation | `src/sessions/stop.rs` table tests; `src/ui` unit with fake timer + RecordingSignals (hang-up, kill after 5 s, failure after 2 s); `tests/sessions.rs::stop_escalates_for_an_agent_ignoring_hangup` (short injected timing) | unit + in-process |
| US4-5, FR-021 Stop Exited | `src/ui` unit: M-S-EXITED | unit |
| US4-6 responsive during grace | `src/ui` unit: keys move selection while stopping | unit |
| US5-1…3, US5-5, FR-022, FR-023 Delete | `src/ui` units (texts, selection after delete); `tests/sessions.rs::delete_running_and_exited` | unit + in-process |
| US5-4, FR-024, SC-007 files untouched | `tests/sessions.rs` snapshots of the project dir (`snapshot_dir`) before/after Stop and Delete | in-process |
| US5-6 delete fails | `src/ui` unit: kill failure → record kept + M-S-KILL-FAILED; save failure → M-S-SAVE-DELETE | unit |
| US5-7 remove project gate | `src/ui` unit: Exited session blocks Remove; after delete Remove asks | unit |
| FR-030 key summaries | `src/ui/keys.rs` exact-string tests per state | unit |
| FR-031 navigation and fold | `src/ui` units over rows | unit |
| FR-032, SC-010 message texts | `src/ui` exact-text tests for every M-S-* | unit |
| FR-033 no crash | `src/ui` unit: 1 MiB paste, control chars, every key in every mode, host vanishing between steps | unit |
| FR-035 no residue | `HostGuard` drop + `tests/common` asserts the socket is gone | integration |
| SC-009 budgets | `tests/budgets.rs::ten_sessions_*` | integration |
| SC-011 macOS | CI matrix (out of autonomous scope) | CI |

## 3. Manual-free smoke run (optional, scripted)

```sh
cargo build --release
T=$(mktemp -d); mkdir -p "$T/bin" "$T/state" "$T/proj"
printf '#!/bin/sh\nexec sleep 600\n' > "$T/bin/claude"; chmod +x "$T/bin/claude"
tmux -L smoke new-session -d -x 110 -y 20 \
  "env TMUX_TMPDIR=$T PATH=$T/bin:/usr/bin:/bin XDG_STATE_HOME=$T/state $PWD/target/release/oxherd"
# add the project, then n, Enter; expect a "● Working  session-1" row
tmux -L smoke send-keys a "$T/proj" Enter n Enter
sleep 1; tmux -L smoke capture-pane -p | grep -q '● Working  session-1'
tmux -L smoke kill-server; TMUX_TMPDIR=$T tmux -L oxherd kill-server; rm -rf "$T"
```

Expected: the `grep` exits 0. This is the same flow `tests/tui_e2e.rs` automates.
