# Quickstart: Validating Feature 026

Run every command from the repository root. No step needs a person, a real terminal, or a real agent tool. The interfaces are specified in [contracts/](./contracts/), and the entities in [data-model.md](./data-model.md).

## 1. Prerequisites and mandatory gates

```bash
mise install                      # Rust 1.100.1 from mise.toml; tmux and git from the container
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four gates must exit 0. The real tmux tests use private `HostGuard` servers and remove them on drop.

## 2. Focused runs

```bash
cargo test --lib session_bar                 # bar list, cycle, entry text, suffixes, window, counts
cargo test --lib session_host::bar           # styles per depth, escaping, per-session chain
cargo test --lib session_host::config        # three root bindings, status-left = #{@oxherd_bar}
cargo test --lib keys                        # actions, defaults, validate host rules
cargo test --lib bindings_screen             # rows after Detach, refusals, C-22 accept
cargo test --lib help_screen                 # Attached session group of three
cargo test --lib store                       # v17, insert_switch_keys, newer = 18
cargo test --lib attached                    # switch follow, bell, selection, write-on-change
cargo test --test sessions                   # real tmux: bindings, key tables, list-keys
cargo test --test tui_e2e                    # status row; Next/Prev, ordinary key, no-op, manager killed
cargo test --test state_store                # v16 file migrates with Detach on Alt+.
cargo test --test budgets                    # attached idle CPU with ten sessions
```

## 3. Scenario map (spec → automated check)

| Spec item | Check | Expected outcome |
|-----------|-------|------------------|
| US1-1, FR-001, FR-003 | `session_bar` table test with three sessions, attached second | bar starts `Ctrl+] Detach  Alt+, Prev  Alt+. Next  `; three entries in order; second highlighted |
| US1-2/3, FR-007, SC-002 | `attached` rig: status change, create, delete, rename while attached; `FakeTimer` | one `HostCall::SetBars` with the new text within 2 s of fake time |
| FR-008, SC-009 | `attached` rig with no change over 10 polls; `tests/budgets.rs` | 0 `SetBars` calls; CPU < 2 % of one core |
| US1-4/5/6, FR-002 | `session_bar` with Main, a folded project, Unassigned, Exited | order Main, project, Unassigned; folded and Exited entries present |
| US1-7, FR-004/005 | `session_host::bar` render at Rgb, Indexed256, Mono | role colours and pill; Mono has no `#[` and has `[entry]` |
| US2-1/2, FR-010, SC-003 | `tests/sessions.rs`: `list-keys` shows `switch-client -t =<target>` per table; `tests/tui_e2e.rs`: three sessions, `M-.` and `M-,` sent to the outer pane reach the nested client | client session moves along the cycle and wraps; no main-list frame drawn; < 500 ms |
| US2-3/4, FR-012, SC-004 | `attached` rig with `ScriptedClient::switching_to` | `App.attached`, bell quiet ringer, `main_attached`, and selection after Detach are those of the new session |
| US2-5, FR-011, SC-005 | `session_bar` cycle with one live session; `tests/sessions.rs` table shows `refresh-client -S`; `tests/tui_e2e.rs` presses the key | no switch; pane receives nothing |
| US2-6/7, FR-017 | existing Detach tests (updated to three bindings); `tests/tui_e2e.rs`: an ordinary key sent to the outer pane while attached | Detach as today; other keys reach the pane |
| US2-8/9/10, FR-010 | `session_bar` cycle with Exited, Exited Main, stopping, non-Working Unassigned | each passed over; Main never restarted |
| US3-1/5, FR-014 | bindings screen change, then `ScriptedHost::host_keys()` on the next attach | new key recorded; no create or remove of a running session |
| US3-2/3, FR-016, SC-007 | bindings screen with an agent key and with Detach's key | refusal message; settings unchanged |
| US3-4, FR-015 | help overlay line snapshot | three rows in Attached session |
| US3-6, FR-018 | `tests/state_store.rs` v16 file with Detach `Alt+.` | Next `Alt+>`, Previous `Alt+,`; all else kept; file not rewritten at load |
| US3-7, FR-019 | `ScriptedHost` create and attach records | `HostKeys` on every call |
| US3-8, C-22 | bindings screen sets Next to `n` | accepted; `n` still runs its main-list action |
| US4-1/2/5, FR-006, SC-001 | `session_bar` window for 20 sessions at widths 40…200 | attached visible; left + visible + right = 20; one-sided counts at the ends |
| US4-3/4, FR-009, SC-006 | `session_host::bar` with `a #{x} #[bold] b` and a trailing `;`; real tmux capture of the status row | text drawn as typed; no style change |
| FR-020, C-13 | `tests/tui_e2e.rs`: kill the manager process while a client is attached, then press Next on the outer pane | sessions alive; switch still works; Detach works |
| FR-021 | none needed | no jump-to-N action exists in `Action::ALL` |
| FR-023 | existing `ended_while_attached_detaches_and_says_so` | unchanged notice; no automatic switch |

## 4. Out of autonomous scope

- A visual check of the colours on a physical terminal or on macOS hardware. The produced text is verified instead, and macOS runs in CI.
