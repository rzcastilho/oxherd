# Quickstart: Validating the Control Interface

How to prove feature 021 works end to end, inside the `autonomous` container, with no person.
Contracts: [cli.md](./contracts/cli.md), [control-channel.md](./contracts/control-channel.md),
[documents.md](./contracts/documents.md), [activity-log.md](./contracts/activity-log.md).
Entities: [data-model.md](./data-model.md).

## 1. Prerequisites and gates

- Toolchain from `mise.toml` (Rust 1.100.1), `tmux` and `git` from `.autonomous.toml`.
- Run from the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four MUST exit 0. Tests create and remove their own temporary `HOME`, tmux servers, and
repositories.

## 2. Focused runs

```bash
cargo test --lib control::            # args, ids, request parsing, resolution, documents, client loop
cargo test --lib store::control       # folders, modes, atomic files, expiry, exactly-once
cargo test --lib ui::tests::control   # serving in every manager state, budget, activity entries
cargo test --test control_cli         # the built binary: arguments, no manager, end to end
cargo test --test launch_cli          # no-argument launch unchanged
cargo test --test architecture        # deletions only under src/store, no socket, deps unchanged
cargo test --test budgets             # answer within 2 s end to end; idle CPU under 2 %
```

The no-manager binary test waits the real 10 s timeout once; it asserts the outcome, not the time.

## 3. Scenario map (every acceptance scenario has an automated check)

| Story / requirement | Scenario | Test location | Expected outcome |
|---|---|---|---|
| US1, FR-002/003, SC-001 | One Working and one Waiting session | `ui::tests::control` | document lists both with `working` / `waiting`; equals the main-screen rows of the same `App` |
| US1-2 | Workspace session and directory session | `ui::tests::control` | `location.kind` `workspace` with branch, and `directory` with project path |
| US1-3, FR-004 | Project with no sessions | `ui::tests::control` | project present with `sessions: []` |
| US1-4 | Waiting for 90 s (`SharedClock`) | `ui::tests::control` | `status_seconds: 90`, same as the row's `1m` source value |
| US1-5, FR-010, SC-004 | Any request | `ui::tests::control` | `MemorySink.saved()` empty; host calls only `Screens`/`FinalOutput` |
| US2-1/2, FR-005 | Live screen; Exited with `FinalOutput::Held` | `ui::tests::control` | `source: "screen"` / `"final"`, lines equal to the scripted rows |
| US2-3, FR-007 | Unknown name | `ui::tests::control`, `control_cli` | exit 1, stderr `error: no session matches "<arg>"` |
| US2-4, FR-006 | Same name in two projects (also same display name) | `control::resolve` | bare name ambiguous with both candidates; `<project>/name` and `<directory>/name` resolve one |
| US2-5, C-8 | `Screens::Failed` | `ui::tests::control` | error `the screen of <session> could not be read` |
| US2-6, C-7 | `FinalOutput::Gone` | `ui::tests::control` | error `the final output of <session> is no longer available` |
| US3, FR-014/015, SC-002 | Attached (`ScriptedClient::after(n)` + `FakeTimer`) | `ui::tests::control` | answer written ≤ 2 s of timer time; client still attached; no key read |
| US3-2, C-13 | Each overlay `Mode` (Help, Settings, Diagnostics, confirmations, forms) | `ui::tests::control` | answer ≤ 2 s; `app.mode` unchanged |
| US3, budget | Manager on the main screen in tmux | `budgets` | `oxherd ctl list` answers within 2 s wall time |
| US4, FR-016, SC-003 | No manager (fake `Mailbox` + `FakeTimer`) | `control::client` | message at exactly 10 s, exit 1, request withdrawn |
| US4-3, C-11 | Answer appears at the deadline | `control::client` | answer used, exit 0 |
| US4, binary | No manager, real binary | `control_cli` | exit 1, stdout empty, `error: the manager is not running`, `requests/` empty |
| US5, FR-001/009, SC-007 | `[]`, `ctl`, `ctl list x`, `ctl output`, `ctl stop x`, `--help`, `-h`, `--version`, `foo` | `control::args`, `control_cli`, `launch_cli` | usage on stderr, exit 1, `HOME` snapshot unchanged; no arguments still launches |
| US6, FR-017, SC-005 | Truncated JSON, > 64 KiB, non-UTF-8, array, missing `verb`, `output` without `session`, unknown verb | `control`, `ui::tests::control` | error answer; next valid request answered; state unchanged; no panic |
| US7, FR-020, SC-006 | list + output + failed output | `ui::tests::control` | `MemoryLog` gains exactly 3 `ControlRequest` entries in order; none holds screen text |
| C-2 | Bad file name in `requests/` | `store::control`, `ui::tests::control` | file deleted, one failed `unknown` entry, no answer |
| C-10, FR-019 | Request and answer with mtime 61 s old | `store::control` | both deleted, no answer, no entry |
| FR-018 | Answer exists, request still present (crash between steps) | `store::control` | request deleted, no second answer |
| FR-012, C-1 | Folder and file modes; wider modes at launch | `store::control`, `store` | `0700` folders, `0600` files, modes narrowed |
| FR-024, C-17 | Client reads answer | `control::client`, `control_cli` | `responses/` empty after exit 0 |
| SC-008, edge cases | Names/lines with quotes, newlines, control and non-ASCII characters | `control::documents`, `control_cli` | `serde_json` round-trip yields identical strings |
| Edge: broken pipe | stdout closed | `control::client` | exit 1, message on stderr |
| FR-013 | No socket, no new crate | `architecture` | existing rules pass unchanged |
| End to end | Manager in private tmux with fake agents; `oxherd ctl list`, `oxherd ctl output <name>` | `control_cli` | exit 0, parseable JSON with the seeded sessions; activity log gains the entries |

## 4. Manual smoke run (optional, outside the pipeline)

```bash
cargo build --release
./target/release/oxherd            # terminal 1: the manager
./target/release/oxherd ctl list | python3 -m json.tool          # terminal 2
./target/release/oxherd ctl output <session> | python3 -c 'import json,sys; print("\n".join(json.load(sys.stdin)["lines"]))'
./target/release/oxherd ctl bogus; echo "exit=$?"                # usage, exit=1
```

Expected: the list mirrors the main screen; the output shows the session's screen; the activity
log (`~/.oxherd/state/activity.log`) gains one `control_request` line per call.
