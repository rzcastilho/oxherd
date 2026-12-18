# Quickstart: Validating the Main Session

This guide shows how to prove the feature works. It refers to the
[contracts](./contracts/) and the [data model](./data-model.md) and does not repeat them. Every
check runs in the `autonomous` container. None needs a real agent tool, a person at a terminal,
or the network (Constitution I; spec A-1).

## 1. Prerequisites and gates

```bash
mise install                       # Rust 1.100.1 with rustfmt and clippy (mise.toml)
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

tmux must be on `PATH`. The integration tests start their own private tmux server and remove
it afterwards.

## 2. Focused runs

```bash
cargo test --lib main_session                 # pure: plan_launch table, choose_tool, file texts, permission JSON
cargo test --lib store::main_folder           # folder mode 0700, atomic managed files, link-no-replace kept files
cargo test --lib store::                      # v14 -> v15 migration, default text, newer-version refusal
cargo test --lib ui::                         # Main row, keys, notices, restart, observe, settings item 9, help note
cargo test --lib ui::control_actions          # send/stop refusal of oxherd-main, activity entry
cargo test --test main_session                # end to end with a private tmux host and fake tools
cargo test --test control_cli                 # ctl send/stop oxherd-main exit 1
cargo test --test state_store                 # v14 sample opens without loss, saved as v15
cargo test --test architecture                # "oxherd-main" literal only in src/session_host/mod.rs
cargo test --test budgets                     # ten sessions + Main within the existing budgets
```

## 3. End-to-end scenarios (`tests/main_session.rs`)

Each scenario uses a `TempEnv` (temporary `HOME` and `PATH`), a `FakeAgentDir` whose `claude` or
`agy` script sleeps until it is killed, a `HostGuard` private tmux server, and an in-process
launch. Tests opt in to the main session (`with_main_session()`); every other test seeds
`main_session: false` (research MS-19).

| # | Setup | Action | Expected |
|---|---|---|---|
| E1 | fake `claude` installed, empty state | launch, one tick | host lists `oxherd-main` alive; `App.main` is `Some`; the first row is `Main`; `~/.oxherd/main/` is `0700` and holds the four `.md` files and `.claude/settings.json` (main-folder.md) |
| E2 | after E1 | drop the manager, launch again | one `oxherd-main`; same pane pid (not restarted); file mtimes unchanged (C-23) |
| E3 | ten project sessions, limit 10 | launch | Main created; `oxherd ctl spawn` answers `session_limit` |
| E4 | no tool on `PATH` | launch | exactly one notice (missing tools); no Main row; host has no `oxherd-main` |
| E5 | `oxherd-main` with a dead pane in the host | launch | it is replaced: a new live pane with the same name, and exactly one session |
| E6 | damaged `state.json`; live `oxherd-main` in the host | launch | reused (same pid); not under Unassigned; tool recorded in state |
| E7 | `~/.oxherd/main` pre-created as a regular file (works under root too, unlike a mode change) | launch | one notice M-MAIN-START-FAILED; no Main row; host has no `oxherd-main`; no record |
| E8 | sentinel `~/.claude/settings.json` and `~/.claude.json` | E1, a restart, then E2 | sentinel bytes unchanged; no new file outside `~/.oxherd/` |
| E9 | `POLICY.md` edited, `LEARNINGS.md` appended | the agent exits, then Enter on Exited Main | edits kept; `CLAUDE.md` rewritten |
| E10 | Antigravity as the only tool | launch | instruction files exist; no `.claude/` folder |
| E11 | Main running | `oxherd ctl send oxherd-main hi`, `oxherd ctl stop oxherd-main` | both exit 1; the pane received no input; still alive; two `control_request` entries with `reason` `main_session` |
| E12 | project `api` with a session named `oxherd-main` | `ctl send api/oxherd-main hi` | served as in 022 |
| E13 | setting off, live `oxherd-main` | launch | no row; not Unassigned; pane alive; exactly one notice M-MAIN-LIVE-OFF |
| E14 | v14 state sample with projects, sessions and settings | launch, then trigger a save | every item present; file says `"version": 15` with `main_session` keys |
| E15 | program path with a space and `é` (injected `LaunchEnv.program`) | launch | `CLAUDE.md` holds the path verbatim; `settings.json` parses and holds it |

## 4. Scenario → test map (spec acceptance scenarios)

| Spec scenario | Automated check |
|---|---|
| US1-1, SC-001 | E1; unit `start_main_creates_after_first_tick` |
| US1-2, SC-002 | E2, repeated five times; unit `plan_launch` row "on/Alive/record" |
| US1-3, SC-003 | E3; unit `main_is_not_in_live_count` |
| US1-4, SC-004 | E4; unit `plan_launch` "none installed" rows |
| US1-5 | unit `choose_tool` table (default installed / not installed / none) |
| US1-6 | E5; unit `exited_main_is_not_retried_by_itself` |
| US1-7, SC-012 | E6; unit `unassigned_never_lists_main` |
| US1-8 | E7; unit tests per failing step (folder, file, host, save) |
| US1-9 | unit `main_not_in_counts_or_waiting_flag`; `list` document test |
| US1-10, SC-010 | unit: `ScriptedHost.sent()` holds nothing for `oxherd-main` across launch, tick, observe; activity `MemoryLog` holds no entry |
| US2-1 | render snapshots: Compact, Framed, TwoPane, folded projects, no projects |
| US2-2 | unit `enter_on_live_main_attaches`; e2e double-click in `tests/tui_e2e.rs` (opt-in) |
| US2-3, SC-008 | unit `stop_and_delete_on_main_change_nothing` (key and remapped key) |
| US2-4 | unit `enter_on_exited_main_restarts_without_final_output` |
| US2-5 | unit `restart_without_tool_gives_one_notice_and_stays_exited` |
| US2-6 | render snapshots at Compact width; unit `left_press_selects_main_sidebar_entry` |
| US2-7 | `help_screen` `CONTRACT_LINES` includes `MAIN_NOTE`; no text lost at widths 1–120 |
| US3-1 | unit golden `instructions_text`; E1 byte-equality of the two files |
| US3-2 | unit `managed_files_rewritten_on_create_not_on_reuse`; E2 |
| US3-3, US3-4, SC-005 | unit `kept_files_written_only_when_missing`; E9 |
| US3-5 | adapter unit `claude_code_folder_permissions_json`; E1 |
| US3-6, SC-006 | E8 |
| US3-7 | adapter unit `antigravity_has_no_folder_permissions`; E10 |
| US3-8 | unit: create with a new `program` path rewrites both files and the JSON |
| US3-9 | unit: the written files hold only fixed text and the path (no env values, no screen text) |
| US4-1..3, SC-009 | `control_actions` units; E11; `tests/control_cli.rs` |
| US4-4 | `list` document unit with a live Main |
| US4-5 | E12; unit `qualified_oxherd_main_resolves` |
| US4-6 | unit: refusal with `App.main == None` |
| US5-1 | `settings_screen` units (nine items, value text) |
| US5-2 | unit `plan_launch` "off" rows; in-process launch with setting off |
| US5-3 | E13 |
| US5-4 | unit: toggling back on, then a relaunch, creates |
| US6-1..3, SC-007 | `tests/state_store.rs` v14 sample; `version_16_is_newer`; E14 |
| SC-011 | `tests/budgets.rs` ten sessions + Main |
| Edge: path with spaces / non-ASCII | E15; unit backtick-fence case |
| Edge: killed mid-write | `store::main_folder` unit with a failing `WriteStep` hook: no final-name partial file |

## 5. Manual look (optional, outside the gates)

`cargo run --release` in a terminal with a real `claude` on `PATH` shows the Main row. The first
time, Claude Code asks its folder-trust question for `~/.oxherd/main` (Main shows Waiting until it
is answered, C-28). This is not a gate; see *Out of autonomous scope* in [plan.md](./plan.md).
