# Quickstart: Validating the Acting Verbs

How to prove feature 022 works end to end inside the `autonomous` container, with no person.
Contracts: [cli.md](./contracts/cli.md), [documents.md](./contracts/documents.md),
[control-channel.md](./contracts/control-channel.md), [activity-log.md](./contracts/activity-log.md).
Entities: [data-model.md](./data-model.md). Decisions: [research.md](./research.md).

## 1. Prerequisites and gates

- Toolchain from `mise.toml` (Rust 1.100.1); `tmux` and `git` from `.autonomous.toml`.
- From the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four MUST exit 0. Tests create and remove their own temporary `HOME`, tmux servers, and git
repositories.

## 2. Focused runs

```bash
cargo test --lib control::                 # args, prompt rules, request parsing, resolve_project, documents, client
cargo test --lib store::control            # 256 KiB + 1 read bound, discard
cargo test --lib ui::control_actions       # send / spawn / stop serving, every manager state, log entries
cargo test --lib ui::tests                 # existing key-path tests: Quick prompt, form, stop unchanged after extraction
cargo test --lib activity::                # new verbs and failure codes encode as in the contract
cargo test --test control_cli              # built binary: forms, usage, action timeout, end to end
cargo test --test quick_prompt --test sessions --test workspaces   # main-screen behavior unchanged
cargo test --test architecture             # no socket, no new crate, adapters not named in src/control
cargo test --test budgets                  # 2 s answer end to end for send and spawn; idle CPU
```

## 3. Scenario map

| Story / requirement | Scenario | Test location | Expected outcome |
|---|---|---|---|
| US1-1, FR-001/010 | Waiting / Idle / Working target | `ui::control_actions` | `ScriptedHost` gets one `SendText` with the exact text; document `delivery: "sent"`; `PromptSent` entry |
| US1-2, FR-011 | Starting target | `ui::control_actions` | no host send; `MemorySink` saved `pending_prompt`; `delivery: "held"`; later Idle tick delivers |
| US1-3, C-5 | Exited target | `ui::control_actions` | `session_ended`, no send, `PromptFailed{SessionGone}` |
| US1-4 | Starting target with a held prompt | `ui::control_actions` | `prompt_already_held`; held prompt unchanged |
| US1-5 | Target in `stopping` | `ui::control_actions` | `session_stopping`, no send |
| US1-6, US1-10, C-4 | empty, whitespace, 50,001 chars, `\u001b` | `control::prompt`, `ui::control_actions` | `bad_prompt`; message holds the rule, not the text |
| US1-7, FR-012 | quotes, `$(…)`, backticks, line breaks, non-ASCII | `control::prompt`, `control_cli` end to end | text received unchanged by the fake agent |
| US1-8, FR-004 | unknown / ambiguous name | `ui::control_actions` | 021 messages, exit 1 |
| US1-9, C-4 | `"a\r\nb\n\n"` | `control::prompt`, `ui::control_actions` | host receives `"a\nb"` |
| US1-11 | liveness `Ended` / `Unknown` | `ui::control_actions` | `session_ended` / `host_failed` with host reason; nothing sent |
| US1-12 | Unassigned handle | `ui::control_actions` | `unassigned_session`, no host call |
| US2-1, FR-002/015 | git repo with commit, `--prompt` | `ui::control_actions` (fake workspace gateway), `control_cli` (real git, private tmux) | exit 0; Starting row with branch; prompt delivered at first Idle |
| US2-2, FR-016, SC-003 | limit reached; two spawns for one free place | `ui::control_actions` | `session_limit`; live count never above limit; no `create` call |
| US2-3 | `--no-isolation` | `ui::control_actions` | `location.kind: "directory"`; no workspace call |
| US2-4, C-10 | not a repo / no commits / default isolation off | `ui::control_actions` | runs in project directory |
| US2-5, C-9 | taken (case), space, leading `-`, 41 chars | `ui::control_actions` | `invalid_name` with the rule text |
| US2-6, US2-13, C-9 | `--tool antigravity` not installed; `--tool Claude`; `--tool vim` | `ui::control_actions` | `tool_unavailable` listing installed values |
| US2-7, FR-014, SC-005 | workspace create fails (fake gateway error); host create fails after workspace | `ui::control_actions`, `control_cli` (branch exists) | `workspace_failed` / `host_failed`; `MemorySink` unchanged; rollback called; repo snapshot identical |
| US2-8, C-8 | unknown / ambiguous / missing project | `control::resolve`, `ui::control_actions` | `unknown_project` / `ambiguous_project` with paths / `project_missing` |
| US2-9, FR-021, SC-008 | overlay open, other row selected, project folded | `ui::control_actions` | `mode`, `selected`, fold state, `notices` equal before and after |
| US2-10, C-20 | `--prompt ""`, `--prompt "   "` | `ui::control_actions` | `bad_prompt`, nothing created |
| US2-11 | default tool set but not installed | `ui::control_actions` | first installed tool; document `tool` names it |
| US2-12, C-21 | limit reached and bad name | `ui::control_actions` | `session_limit` |
| US2-14, C-12 | success answer | `control::documents`, `ui::control_actions` | all six fields present |
| US3-1, FR-017 | live session, `FakeTimer` | `ui::control_actions` | hang-up sent; `outcome: "stopping"`; kill after 5 s of timer time; Exited |
| US3-2, SC-004 | repeat during grace; stop started by Delete | `ui::control_actions` | `already_stopping`, exit 0, one hang-up only |
| US3-3 | Exited | `ui::control_actions` | `session_ended` |
| US3-4 | Starting with held prompt | `ui::control_actions` | pending prompt cleared and saved |
| US3-6 | liveness `Unknown`; signal error | `ui::control_actions` | `host_failed` / `signal_failed`; no `Stopping` entry |
| US3-7 | liveness `Ended` | `ui::control_actions` | `outcome: "exited"`; status Exited; `SessionStopped` entry |
| US3-9, C-14 | Working Unassigned; Exited Unassigned | `ui::control_actions` | `stopping`; `session_ended` |
| US4, FR-020, SC-002 | attached (`ScriptedClient`), each overlay `Mode` | `ui::control_actions` | each verb answered ≤ 2 s of timer time; still attached; `mode` unchanged |
| US4-3 | several requests | `ui::control_actions` | oldest first, one answer each |
| US5, FR-023, SC-006 | send + spawn + stop + failed spawn | `ui::control_actions`, `activity::encode` | one control entry each, main-screen entries present; a marker prompt string found in no log line, answer, or message |
| US6, FR-007, SC-007 | every form of [cli.md](./contracts/cli.md) §1 | `control::args`, `control_cli` | usage / request as documented; `HOME` snapshot unchanged for usage |
| US6-4, FR-008 | usage text | `control::args` | equals the contract text |
| US6-5, FR-009, SC-010 | no manager, `FakeTimer`; real binary once | `control::client`, `control_cli` | action timeout message, exit 1, `requests/` empty |
| US6-6 | `list` / `output` no manager | `control::client` | `the manager is not running` |
| US7-1/2/4, FR-022 | missing fields, wrong types, 256 KiB + 1 `send`, 64 KiB + 1 `stop`, 100 KiB `list` | `control`, `store::control`, `ui::control_actions` | `malformed request`; ≤ 262,145 bytes read; next valid request answered |
| US7-3 | control character in prompt | `ui::control_actions` | `bad_prompt` |
| C-19 | encoded request > 256 KiB | `control::client` | `the prompt is too large to send`; no submit |
| CA-20 | answer write fails for `send` | `ui::control_actions` (`MemoryInbox::fail_answers`) | request discarded; one host send only across two checks |
| FR-025 | no socket, no crate, no delete verbs | `architecture`, `control::args` | rules pass; `ctl delete x` is usage |

## 4. Manual smoke run (optional, outside the pipeline)

With a manager open in a terminal and a registered repository project `api`:

```bash
oxherd ctl spawn api smoke --prompt "say hello"   # {"version":1,"session":"api/smoke",…,"prompt_pending":true}
oxherd ctl send api/smoke "and goodbye"          # {"version":1,"session":"api/smoke","delivery":"sent"}
oxherd ctl stop api/smoke                        # {"version":1,"session":"api/smoke","outcome":"stopping"}
oxherd ctl list                                  # api/smoke reaches "exited"
```
