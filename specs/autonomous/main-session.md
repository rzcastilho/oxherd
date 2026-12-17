# Feature 021: main session ("conductor") built the Agent Deck way

## Context

Goal: when oxherd starts, it starts one **main session**. It is an ordinary agent (Claude Code or
Antigravity). From it, the user manages the other sessions by talking to the agent.

The user asked to build it the way Agent Deck builds its "conductor". Decisions already given:
one global main session, always on; full control (list, status, output, send, spawn, stop; delete
stays with the user).

## How Agent Deck does it

Source: Agent Deck README, `conductor/README.md`, `docs/guide/conductor.md`,
`skills/agent-deck/SKILL.md`, first third of `internal/session/conductor.go`.

1. **Conductor = normal session.** tmux session titled `conductor-<name>`, in group `conductor`,
   flagged `IsConductor`. Created by `agent-deck conductor setup <name>`.
2. **Own folder with instruction files.** `CLAUDE.md` / `AGENTS.md` (identity: "You are ops, a
   conductor for the work profile"), `POLICY.md` (what to auto-answer, what to escalate),
   `LEARNINGS.md` (written once, the agent appends), `<name>/meta.json`, `<name>/task-log.md`,
   and `.claude/settings.json` with a permission allowlist for the control commands.
3. **Control = CLI only, no MCP.** The agent runs `agent-deck session send`, `session output`,
   `launch … -m "<prompt>"`, `session start|stop|restart`, `status`.
4. **Transition notifier.** A daemon nudges the conductor when a child goes
   `running -> waiting | error | idle`.
5. **Heartbeat.** A systemd/launchd timer (default 15 min) runs `conductor heartbeat-tick`, which
   prints a delta of what changed, or nothing. Only a non-empty delta is sent, prefixed
   `[HEARTBEAT]`, and only when the conductor sits at its input prompt.
6. **Reply tiers.** `NEED:` (escalate to the user now), `[info]`, `[STATUS]` / `AUTO:` (kept local).
7. **Bridge.** A Python daemon relays Telegram/Slack messages to and from the conductor.

Not found in the pages read: how the Agent Deck CLI shares state with its running TUI, and
whether the conductor auto-starts with the TUI (docs show an explicit `session start`).

## Mapping to oxherd

| Agent Deck | oxherd | Note |
|---|---|---|
| Conductor session in group `conductor` | Main session, handle `oxherd-main`, pinned group "Main" at the top | Same idea |
| `conductor setup` + `session start` | Created at launch when missing | User request: always on |
| `CLAUDE.md`, `AGENTS.md`, `POLICY.md`, `LEARNINGS.md`, `task-log.md` | Same files in `~/.oxherd/main/` | `POLICY.md` and `LEARNINGS.md` written only if absent, so user edits survive |
| `.claude/settings.json` allowlist | Same, in `~/.oxherd/main/` only: allows `oxherd ctl` read verbs, asks for `spawn` and `stop` | In oxherd's own folder, so the user's tool configuration stays untouched (C-4) |
| CLI control | `oxherd ctl list|output|send|spawn|stop` | No MCP |
| Transition notifier daemon | Inside the manager's tick | oxherd already detects every status change; no daemon |
| Heartbeat timer | Inside the manager's tick, default 15 min, delta-only | Works while oxherd runs, which is when the main session is used |
| Reply tiers | `NEED:` line from the main session rings the bell and marks its row Waiting | Other tiers stay in the session |
| Telegram/Slack bridge | **Left out** | Breaks C-5 (no network, single machine) |
| Several conductors, profiles | **Left out** | One global |

## Design

### 1. Control channel

The running manager holds an exclusive lock (`src/store/guard.rs`) and owns the state in memory,
so a second process must not write `state.json` or drive tmux. `oxherd ctl` asks; the manager acts.

- `oxherd ctl <verb>` writes `~/.oxherd/control/requests/<id>.json` atomically
  (reuse `src/store/atomic.rs`), waits for `responses/<id>.json`, prints it as JSON, exits 0 or 1.
  About 10 s timeout gives "manager is not running".
- The manager reads the folder in `App::tick` (`src/ui/mod.rs:1721`). The attached loop ticks too
  (tests `mod attached`, `src/ui/mod.rs:16455`), so requests are served while the user sits in the
  main session.
- No socket, no new dependency. Folder `0700`, files `0600`.
- New module `src/control/`. `src/main.rs`: no argument starts the manager as today, `ctl` runs
  the client, anything else prints usage. This replaces R-22.

| Verb | Reuses |
|---|---|
| `ctl list` | `SessionList`, `ProjectList`, status tracker (`src/status/`) |
| `ctl output <session>` | `SessionGateway::screens`, `final_output` (`src/session_host/mod.rs:261`) |
| `ctl send <session> <prompt>` | `PromptText::parse` (`src/sessions/prompt.rs`), `send_text`, pending prompt when Starting |
| `ctl spawn <project> <name> [--tool] [--no-isolation] [--prompt]` | `App::start_session` (`src/ui/mod.rs:3547`), same checks, same session limit |
| `ctl stop <session>` | stop state machine (`src/sessions/stop.rs`), as `request_stop` (`src/ui/mod.rs:3879`) |

Each served request writes one activity-log entry (`src/activity/`). `send` and `stop` refuse the
main session itself.

### 2. Main session

- New optional `main` record in `SavedState` (`src/store/mod.rs`), outside `SessionList`: no
  project, no id, not counted in the session limit. State version 14 to 15, with migration.
- Folder `~/.oxherd/main/` with the files in the mapping table. `CLAUDE.md` and `AGENTS.md` carry
  the same text: role, the `ctl` verbs with examples, absolute path of the binary
  (`std::env::current_exe`), the `[EVENT]` / `[HEARTBEAT]` message formats, the `NEED:` rule,
  and "read `POLICY.md` and `LEARNINGS.md` first". Rewritten at each create, so they follow the
  installed version.
- Tool: `Settings.default_tool`, else first installed (`ToolLookup::installed`,
  `src/adapters/mod.rs`). None installed: no main session, one notice.
- Launch: new step after step 6 in `run_launch` (`src/launch.rs:271`). Alive from an earlier run:
  reuse. Not alive: create through `SessionGateway::create`. A failed create is a notice, never a
  failed launch.
- `src/session_host/listing.rs`: `oxherd-main` is never Unassigned.
- Agent ended (`/exit`): row shows Exited; Enter starts it again.

### 3. Events to the main session (notifier and heartbeat)

New module `src/control/notify.rs`, called from the tick with the status changes it already has.

- **Transition event.** A session goes Working to Waiting, Idle or Exited: queue
  `[EVENT] <project>/<session>: working -> waiting`.
- **Heartbeat.** Every `heartbeat_minutes` (default 15, 0 = off): build a delta since the last
  heartbeat (sessions created, ended, still waiting and for how long). Empty delta: send nothing.
- **Delivery rule, as Agent Deck's `--require-input-prompt`.** Send only when the main session is
  Idle (adapter verdict) and the user is not attached to it. Otherwise keep the queue and fold the
  events into one message at the next chance. This avoids typing into the user's draft.
- Queue is in memory only; lost events are covered by the next heartbeat delta.

### 4. Interface

- Pinned group "Main" above all projects, one row, own status. Enter or double-click attaches.
  Stop and delete do nothing on it and say so in the status line.
- `NEED:` as the last line of an Idle main session shows the row as Waiting and rings the bell
  under the existing bell rules (`src/status/bell.rs`).
- Files: `src/ui/render.rs`, `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/mouse.rs`,
  `src/ui/help_screen.rs`.
- Settings (`src/settings.rs`, `src/ui/settings_screen.rs`): `main_session` (on),
  `main_events` (on), `heartbeat_minutes` (15).

## Known risks

- A sent prompt can stay unsubmitted in the target's input box (reported for Gas Town). `send`
  answers "accepted by the host". The instructions tell the agent to confirm with `ctl output`.
- An agent that spawns agents can fill the session limit. The limit still holds; `spawn` is in the
  "ask" list of the allowlist by default.
- Events cost tokens. Delta-only heartbeat, folding, and the two settings bound it.
- `src/ui/mod.rs` is 1.1 MB: keep the logic in `src/control/`, call `App` through few methods.

## Delivery: wave breakdown (what approval of this plan executes)

User instruction: pass this plan to `/spec-wave-breakdown`. Mode: **append** (waves 001–005 exist
in `specs/autonomous/breakdown/`, from the macro-spec). Cut chosen by the user: two waves.
No code is written in this step; only the files below.

1. Copy this plan to `specs/autonomous/main-session.md` (the source the spec files link to).
2. Add two wave folders, existing waves untouched:

   ```
   specs/autonomous/breakdown/
   ├── 006-control-interface/
   │   ├── 001-control-read-verbs.md     # `oxherd ctl list|output`, mailbox, argument handling
   │   └── 002-control-acting-verbs.md   # `ctl send|spawn|stop`, activity-log entries
   └── 007-main-session/
       ├── 001-main-session.md           # created at launch, folder and instruction files
       │                                 # (CLAUDE.md, AGENTS.md, POLICY.md, LEARNINGS.md,
       │                                 # allowlist), pinned row, state version 15, setting
       └── 002-events-and-heartbeat.md   # transition events, heartbeat, `NEED:` cue, settings
   ```

   Each file follows the existing format (Source, Prerequisites, Prompt of 150–350 words with
   2–4 acceptance scenarios, Scope boundary, Open questions). Wave 006 ships alone as a
   scripting interface; wave 007 needs 006.
3. Update `specs/autonomous/breakdown/README.md`: new Sources row, two wave sections, a new
   coverage-map subsection for `main-session.md` (every heading of this plan, sliced or with a
   reason), open questions. Existing rows stay as they are.
4. Scope reversal (orchestration, scripting interface, "arguments are ignored") is stated in the
   prompt of `006/001` and listed as an open question in the README; the macro-spec copy is not
   edited by the breakdown.
5. Verify: `python3 ~/.claude/skills/spec-wave-breakdown/scripts/check_numbering.py --single .`
   exits 0; every Source link resolves; no existing wave file changed (`git status`).

Not in this step: commit, `/speckit-specify`, implementation.

## Verification

- Gates: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test`.
- New tests: `tests/control.rs` (each verb against the fake host `src/session_host/fake.rs`;
  malformed request; unknown session; timeout with no manager), `tests/main_session.rs` (created
  at launch, reused on relaunch, not Unassigned, not counted in the limit, user-edited `POLICY.md`
  kept), notifier tests (event queued, folded, held while attached or not Idle, empty heartbeat
  sends nothing), state-store tests for version 15 and the migration, `tests/launch_cli.rs` for
  arguments, `tests/tui_e2e.rs` for the pinned row.
- By hand, real tmux: start `oxherd`; Main row appears and becomes Idle; attach; ask the agent to
  list sessions, spawn one with a prompt, read its output, stop it; detach; let a worker reach
  Waiting and confirm the main session receives one `[EVENT]` message; check the activity log.
  Quit and reopen: main session reused, not duplicated. Repeat once with Antigravity as default.
