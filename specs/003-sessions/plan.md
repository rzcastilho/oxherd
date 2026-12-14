# Implementation Plan: Create, Attach, Detach, Stop, and Delete Sessions

**Branch**: `feature/003-sessions` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/003-sessions/spec.md`

## Summary

Make the manager useful: from a project (or one of its sessions) `n` opens a form (tool = Claude
Code when installed, proposed name `session-<N>`, isolated switch off and disabled); `Enter`
starts the tool in the project directory inside oxherd's private tmux namespace, records the
session, and shows a `● Working  <name>  Claude Code  project dir` row under the project.
`Enter` on a running row attaches the real terminal to the agent; `Ctrl+]` (the only key the
private host intercepts, shown on a bottom hint line) returns to the list. `S` stops (hang-up,
then kill after 5 s, failure reported after 2 more), `X` deletes (stopping first when needed).
Agents outlive the manager; at launch and every second while any agent runs, one tmux listing
decides which sessions are Exited.

Technical approach (details in [research.md](./research.md)):

- **Saved state v3** (S-01): adds `next_session_id` and an ordered `sessions` array; v1/v2 load as
  zero sessions without a rewrite; invalid v3 bodies go through the 001 damaged-copy path
  ([contracts/state-store.md](./contracts/state-store.md)).
- **Sessions domain** (`src/sessions/`): `SessionList` pure operations and counts (replaces 002's
  `NoSessions`), name rules and proposal (S-15), and the stop escalation as a pure state machine
  (S-11).
- **Session host gateway** (`src/session_host/`, S-19): `SessionGateway` trait with `TmuxGateway`
  over `ProcessRunner`. Handles `oxherd-<id>` from a never-reused counter, always exact targets
  `=h` / `=h:` (S-02, S-07). The tool runs as `/bin/sh -c 'exec "$0"' <path>` so the pane pid is
  the agent's process group (S-04). The environment reaches the agent through
  `update-environment <names>` with values only in the tmux client's `envp`; stale server globals
  are unset (S-05). Every create/attach applies a fixed configuration with `-f /dev/null`: no
  prefix, no bindings except `C-] detach-client`, a status line carrying the hint (S-06, S-14).
  Liveness = one `list-panes -a`; only a listing or a "no server" answer can mark Exited (S-09).
- **Ending agents** (S-10): `SIGHUP` then `SIGKILL` to the pane's process group through
  `rustix::process::kill_process_group` (existing crate, `process` feature added).
- **Creation order** (S-03): host first, then the atomic save; an uncommitted save kills the new
  agent and removes its host entry, so the record and the agent exist together or not at all.
- **Event loop** (S-12): `EventSource::next(timeout)`; the loop wakes only for the 1 s poll while
  sessions run or for stop deadlines, on the injected monotonic `PollTimer`.
- **Attach** (S-13): the run loop suspends the terminal (raw mode kept), runs `tmux attach-session`
  in the foreground with inherited stdio and without `TMUX`, then resumes, repaints, and re-checks
  the session.
- **Launch** (S-18): new step 5b reconciles recorded sessions with the host once, writing at most
  once; failures are notices, never launch failures.
- **Tests**: unit tests with `ScriptedHost`, `RecordingSignals`, fake timer, and `MemorySink`;
  `tests/sessions.rs` drives `App` against a real throwaway tmux server with fake `claude` scripts;
  `tests/tui_e2e.rs` runs the binary in a throwaway pane for attach/detach, `Ctrl+C`, resize,
  nested `TMUX`, quit/kill survival; budgets in `tests/budgets.rs`.

No new crate dependency.

Assumptions taken in this phase where the spec left the choice to the plan (each conservative;
rejected alternatives under Complexity Tracking): host-first creation order; failures at confirm
stay inline in the open form; `●`/`○` status symbols; host-query and session-save texts
(M-S-HOST-QUERY, M-S-SAVE-STATUS, M-S-SAVE-DELETE, M-S-START-*, M-S-ROLLBACK); `escape-time 10` in
the private host; a launch-time snapshot of the environment as "the environment at confirm time".

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: unchanged crates — `ratatui 0.30` (crossterm backend), `serde 1`, `serde_json 1`, `rustix 1` (now with features `fs` + `process`); dev `tempfile 3`. Runtime: `tmux` (container 3.3a; options used exist since 3.2) and `/bin/sh`. No new crate (research S-21)

**Storage**: Per-user state directory from 001; `state.json` format version 3 (`next_session_id`, `sessions[]`), atomic writes, `0600`/`0700`, damaged copies ([contracts/state-store.md](./contracts/state-store.md))

**Testing**: `cargo test --all-targets` — unit tests in `src/` (`ScriptedHost`, `RecordingSignals`, fake `PollTimer`, `FixedClock`, `MemorySink`, `TestBackend` snapshots); new `tests/sessions.rs` (in-process `App` + real throwaway tmux server per test + fake `claude` scripts); `tests/tui_e2e.rs` (binary in a throwaway pane, per-test `TMUX_TMPDIR`); `tests/state_store.rs`, `tests/budgets.rs`, `tests/architecture.rs`, `tests/projects.rs` updated

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**: With 10 sessions: interactive ≤ 1 s after launch including reconciliation (FR-028); Exited shown ≤ 2 s (FR-014); attach and detach ≤ 500 ms (FR-015/016); key feedback ≤ 100 ms; idle CPU < 2 % of one core (one `tmux list-panes` per second only while sessions run; no wake-ups otherwise) (research S-23)

**Constraints**: Sessions live only in tmux (`-L oxherd`), never in the oxherd process; no environment value in argv or files; exact tmux targets only; never signal a process group ≤ 1; nothing outside the state directory is created, changed, or deleted; no `unsafe`; no `unwrap`/`expect`/`panic` in library code; identical keys and texts on Linux and macOS; plain-text rendering

**Scale/Scope**: One user; up to 10 live sessions (fixed limit), any number of Exited records; 5 user stories, 35 FRs, 11 SCs; about 9 new source files, 1 new integration-test file, ~12 changed source files

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Initial check: passed before Phase 0. Post-design re-check (after research, data model, and
contracts): passed, no violations. Each gate states how the design satisfies it.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container — needs cargo, tmux, `/bin/sh`, temp dirs; all present via `.autonomous.toml` and the base image.
- [x] Every acceptance criterion maps to an exit-code check — [quickstart.md](./quickstart.md) §2 maps US1–US5, FR-001…FR-035, SC-001…SC-010 to named tests; SC-011 is the existing CI matrix.
- [x] No real TTY, real agent tool, network, credentials, or GUI — fake `claude` shell scripts (S-20); in-process `TestBackend`; attach is exercised inside a throwaway tmux pane, which provides the pty.
- [x] Toolchain and system dependencies declared — nothing new: `tmux` and mise are declared, `/bin/sh` is in the base image; rustix gains a feature, not a crate.
- [x] Ambiguities settled by recorded assumptions — every plan-level choice is an `S-xx` decision with its rejected alternative, summarized under Complexity Tracking.
- [x] Human-only work kept out of tasks — see "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests before/with code and fail first — expected screens, argv lists, JSON, and messages come from the contracts (exact strings), not from running code.
- [x] Deterministic: time, polling, grace period, and processes injected — `PollTimer` (monotonic), `Clock`, `SessionTiming`, `SessionGateway`, `GroupSignals`, `ProcessRunner`, `EventSource::next(timeout)`; real-host tests wait with `wait_until` polling a condition, never a bare sleep as the assertion.
- [x] TUI testable without a terminal — rows, form, confirmations, and notices are `TestBackend` snapshots; attach is an `Effect` the run loop performs, so `App` logic is tested without a terminal.
- [x] Status detection against recorded samples — N/A: this slice detects only liveness (running vs. ended) from tmux's listing; output-based Working/Waiting/Idle classification is slice 005.
- [x] tmux tests on a private throwaway server — `HostGuard` per test (unique `-L` socket or `TMUX_TMPDIR`), on drop also on panic `SIGKILL` to each pane's process group then `kill-server`; git is not used in this slice.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd — agents are children of the tmux server; quit, crash, and kill send nothing (FR-025), tested by `quit_and_kill_leave_agents_running`.
- [x] Private tmux namespace; user's sessions untouched — every command passes `-L <socket>` and `-f /dev/null`; attach removes `TMUX` only from its own child; nothing is sent to the user's server.
- [x] Only the session host gateway talks to tmux — architecture test updated to `src/session_host/`; `Command::new` stays only in `src/process.rs`.
- [x] Atomic state writes; damaged state preserved; rediscovery from tmux — v3 writes use 002's `StateSink`; invalid v3 is preserved aside; liveness comes only from tmux; listing unrecorded sessions is deferred to 002-resilience/001 per spec (FR-029), and they are never touched.

### IV. Isolated and Safe Workspaces

- [ ] Worktree per session — **deviation, recorded under Complexity Tracking**: isolated workspaces are slice 004; in this slice the switch is shown off and disabled, every session runs in the project directory (FR-008), several live sessions may share it, and the shared-files warning (FR-007) states the consequence.
- [x] All-or-nothing creation — host-first, save-second with rollback (S-03); tested for host refusal, save failure, and rollback failure.
- [x] Never delete outside own workspaces; no merge/rebase/push — Stop and Delete touch only processes and `state.json`; project directories are snapshot-compared (SC-007); deletion calls stay under `src/store/` (architecture test); no git command runs.
- [x] Names differing only by case are the same — session-name uniqueness compares ASCII-lower-cased names (S-15); handles never derive from names.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait — `AgentTool` gains `id()`; the launch command stays the adapter's `command()`; `SESSION_TOOLS = [ClaudeCode]` is the only list the form uses. Readiness and status classification are added by 005, not here.
- [x] Fake adapter is the default in tests — unit tests use the existing test-only `FakeTool`; integration tests put fake `claude` executables on `PATH`.
- [x] Unknown status resolves to Working — a live agent is always Working; an `Unknown` host answer never marks Exited (S-09).
- [x] Status from observable output and liveness only; tool config untouched — liveness from tmux; the tool runs with no arguments and oxherd reads none of its files.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry — no networking code (`no_network_code_in_src` stays); tmux uses a local Unix socket it owns.
- [x] No credentials, prompts, or agent output stored or logged — `state.json` adds only id, project, name, tool, isolated, handle, status, created_at; environment values go only into the tmux client's `envp` and are never logged; `show-environment -g` output is parsed for names and dropped; sentinel test scans argv and the state dir.
- [x] Saved state owner-only — unchanged modes, re-asserted after a session write.
- [x] Quick prompt via literal input — N/A: no quick prompt in this slice (007); nothing is typed into a pane by oxherd.
- [x] Scope fenced; new crates justified — no new crate; rustix `process` feature justified in S-10/S-21; `nix`, `tmux_interface`, `uuid`, `tokio` rejected.

### VII. Portable, Disciplined Rust

- [x] Stable Rust, pinned edition and toolchain — unchanged.
- [x] Linux and macOS; platform differences in one module — tmux, `/bin/sh`, `SIGHUP`/`SIGKILL`, and process groups behave the same on both; no new `cfg(target_os)` in `src/`; the CPU budget test reads `/proc` only on Linux and skips with a printed reason elsewhere (test code).
- [x] No `unsafe` — `unsafe_code = "forbid"` unchanged; rustix's safe `kill_process_group` is used.
- [x] No panics on expected failures; typed errors with three-part messages — `HostFailure`, `SessionNameError`, `SaveError`, signal errors; every M-S-* text states failed / unchanged / next with verbatim detail; no-crash unit tests for vanishing agents and hostile input.
- [x] Single self-contained binary — still pure Rust crates; runtime needs tmux, git, and agent tools only (`/bin/sh` is part of the OS).

### Quality gates and workflow

- [x] Mandatory gates runnable by the agent — the four commands in [quickstart.md](./quickstart.md) §1.
- [x] macOS verification in CI, not a task — existing `.github/workflows/ci.yml` matrix; observing it is out of autonomous scope.
- [x] Tests leave no residue — `TempDir` for every directory; on drop (also on panic) `HostGuard` lists its server's pane pids, sends `SIGKILL` to each pane's process group (so an agent ignoring hang-up, research S-10, cannot outlive a failed test), then runs `kill-server`; each test checks only the process groups its own guard recorded, never host-wide state; fake-agent directories carry the prefix `oxherd-fake-agent` so the post-run quickstart residue check (`pgrep`, procps declared in `.autonomous.toml`) can find stragglers.

## Project Structure

### Documentation (this feature)

```text
specs/003-sessions/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions S-01 … S-23 (several verified on tmux 3.3a)
├── data-model.md           # Phase 1: Session, SessionList, Liveness, Stopping, form, App/Services deltas
├── quickstart.md           # Phase 1: gates, requirement → test map, scripted smoke run
├── contracts/
│   ├── state-store.md      # state.json v3, load classification and reasons, write table
│   ├── session-host.md     # SessionGateway, exact tmux argv, answers, process primitives
│   └── main-screen.md      # session rows, form, keys, summaries, messages, loop and lifecycle
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
Cargo.toml                  # CHANGED: rustix features ["fs", "process"]

src/
├── main.rs                 # CHANGED: capture env snapshot into LaunchEnv; run loop with timeouts
├── lib.rs                  # CHANGED: declare `sessions`
├── launch.rs               # CHANGED: LaunchEnv.agent_env; LaunchDeps.socket_name/signals/timer/timing; step 5b reconciliation; Services wiring
├── error.rs                # CHANGED: `supported` = 3 in the newer-version message
├── process.rs              # CHANGED: ChildEnv, run(…, env, …), ForegroundRunner, GroupSignals (rustix)
├── clock.rs                # unchanged (Clock, FixedClock reused for created_at)
├── session_counts.rs       # CHANGED: NoSessions removed; StatusCounts/SessionCounts kept
├── adapters/
│   ├── mod.rs              # CHANGED: AgentTool::id(); SESSION_TOOLS; ToolLookup
│   ├── claude_code.rs      # CHANGED: id "claude"
│   └── antigravity.rs      # CHANGED: id "antigravity" (not offered for sessions yet)
├── session_host.rs         # REMOVED: becomes the directory below
├── session_host/           # NEW directory (moved + extended)
│   ├── mod.rs              # probe (unchanged behavior), SOCKET_NAME, Handle, SessionGateway, TmuxGateway
│   ├── config.rs           # S-06 chain, S-08/S-14 escaping, hint text
│   ├── listing.rs          # S-09 parsing into Liveness
│   └── fake.rs             # #[cfg(test)] ScriptedHost
├── sessions/               # NEW directory
│   ├── mod.rs              # SessionId, ToolId, SessionStatus, Session, SessionList (+ SessionCounts impl)
│   ├── name.rs             # validate_session_name, propose_name, SessionNameError texts
│   └── stop.rs             # Stopping, SessionTiming, step()
├── projects/               # unchanged
├── store/
│   ├── mod.rs              # CHANGED: CURRENT_VERSION 3, StoredSession, v2 acceptance, v3 validation reasons
│   ├── sink.rs             # unchanged
│   ├── atomic.rs           # unchanged
│   └── guard.rs            # unchanged
└── ui/
    ├── mod.rs              # CHANGED: App.sessions/selected/stopping/next_poll/effect; modes; tick, next_wake, after_attach; Services; run loop
    ├── form.rs             # NEW: SessionForm (focus, tool choice, name input, errors)
    ├── input.rs            # unchanged (reused by the form)
    ├── keys.rs             # CHANGED: Attach, Stop, Delete actions; S bindings; per-state summaries
    ├── render.rs           # CHANGED: visible rows, session row truncation, form, confirmations, notice order
    ├── terminal.rs         # CHANGED: suspend()/resume()
    └── testing.rs          # CHANGED: services with ScriptedHost, RecordingSignals, fake timer; FakeCounts removed

tests/
├── common/mod.rs           # CHANGED: HostGuard, fake agent writers, state_json v3 helper, seed sessions
├── sessions.rs             # NEW: US1–US5 in-process against a real throwaway host
├── tui_e2e.rs              # CHANGED: attach/detach, Ctrl+C, resize, hint, TMUX set, quit/kill survival
├── state_store.rs          # CHANGED: v3 default and reasons; v1/v2 not rewritten; version 4 newer
├── projects.rs             # CHANGED: counts from seeded session records instead of FakeCounts; v3 bytes
├── budgets.rs              # CHANGED: 10-session launch, key feedback, idle CPU
├── launch_cli.rs           # unchanged (steps 1–4)
└── architecture.rs         # CHANGED: "tmux" allowed only under src/session_host/
```

**Structure Decision**: Keep the single Rust package at the repository root, library in `src/`
and integration tests in `tests/` — the layout that exists today (`src/`, `src/adapters/`,
`src/projects/`, `src/store/`, `src/ui/`, `tests/`, `tests/common/`, `.github/workflows/`). This
feature adds `src/sessions/` for the session half of the macro-spec's "Session manager" component
(mirroring `src/projects/`), and turns `src/session_host.rs` into `src/session_host/` because the
gateway grows from a probe into the full tmux boundary (commands, configuration, listing parser,
test fake) — keeping every tmux string in one directory that the architecture test can fence. A
workspace or extra crate was rejected: the code shares the binary's lifetime and is a few thousand
lines.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Confirm the macOS job in `.github/workflows/ci.yml` passes on the CI provider (SC-011).
- Subjective review of how the attached agent, the hint line, the `●`/`○` symbols, and the message
  wording look in real terminals; behavior with the real Claude Code (login, its own key use of
  `Ctrl+]`).
- Terminals other than tmux as the outer terminal (only a tmux pane provides the pty in the
  container); macOS terminal behavior beyond the CI runner.
- Flat memory over days (macro-spec budget): needs a multi-day run; the design keeps no growing
  buffers (no output is read, notices are bounded, `HostQuery` is deduplicated).

## Complexity Tracking

Constitution deviations (Governance: each recorded with its justification):

| Violation | Why needed | Simpler alternative rejected because |
|---|---|---|
| Principle IV "Each session gets its own git worktree and branch. Agents never share a working directory." — every session in this slice runs in the project directory, and several live sessions of one project share it (spec FR-007, FR-008, US1-6) | The breakdown delivers isolated workspaces in slice 004; this slice ships the session lifecycle (create, attach, stop, delete) first so 004 adds only workspace creation on top. The isolated switch is shown off and disabled, `Session.isolated` is stored as `false`, and FR-007 warns the user before a second agent shares the directory. Removed when slice 004 makes isolation available. | Blocking a second live session per project (or building worktrees here) either removes a spec'd capability (US1-6) or pulls slice 004's scope into this slice |

Assumptions recorded under constitution I (conservative option chosen; rejected alternative kept
for reviewers):

| Decision / assumption | Why | Rejected alternative |
|---|---|---|
| Version 3 adds `next_session_id` + top-level `sessions`; v1/v2 load as zero sessions, not rewritten (S-01) | An older binary refuses the file instead of dropping sessions | Optional fields in v2 (data loss on downgrade) |
| Handle `oxherd-<id>` from a never-reused counter; present handles skipped (S-02) | Exact, name-independent, reproducible | Name-based or random handles |
| Host first, save second; uncommitted save kills the new agent and removes its entry (S-03) | One commit point; no record of an agent that never ran; nothing orphaned | Record first (needs an undo write that can fail) |
| Confirm-time failures shown inline, form kept open | Matches 002 inputs; the typed name survives | Close the form with a notice |
| Tool launched as `/bin/sh -c 'exec "$0"' <path>` (S-04) | No shell quoting of the path; pane pid = agent pgid (verified) | Single-string command through `$SHELL -c` |
| Environment snapshot in `main` = environment at confirm time; names via `update-environment`, values via the tmux client's `envp`; stale globals unset (S-05) | No values in argv or files; wildcard not supported by tmux 3.3a (verified); keeps env reads in `main` | `new-session -e` (values in argv); `update-environment "*"` (does not work) |
| `-f /dev/null` + configuration chain on every create and attach; `escape-time 10` (S-06) | User config never applies; detach key is the only binding; `Esc` reaches the agent without 500 ms lag | Config file in the state dir; leaving tmux defaults |
| `#{@oxherd_hint}` per-session option with `#`→`##`, trailing `;`→`\;` (S-08, S-14) | Hint names session and project, immune to tmux format and separator parsing (verified for `;`) | Global status text |
| Exited only on a listing or "no server" answer (S-09) | Exited is irreversible; transient failures must not cause it | Per-session `has-session`; `kill(pid, 0)` |
| `SIGHUP`/`SIGKILL` to the pane's process group via rustix `process` feature; pid ≤ 1 refused (S-10) | Matches "closing the terminal" without destroying the host entry; safe API in an existing crate | `kill-session` (orphans an agent ignoring hang-up); spawning `/bin/kill` |
| `EventSource::next(timeout)` and wake-ups only while sessions run or stop (S-12) | Deterministic tests; zero idle wake-ups with no live sessions | Background thread; fixed 100 ms tick |
| Raw mode kept on across attach; alternate screen left and re-entered (S-13) | No `SIGINT` window; tmux restores the mode it found | Full terminal restore before attach |
| Selection by id (`Selected::Project`/`Session`) (S-16) | Survives insertions and removals | Index into visible rows |
| `●` Working / `○` Exited symbols; row drops tool, then truncates name, then clips | Symbol plus text, no color (FR-011) | Color-only status; wrapping |
| Plan-defined texts M-S-HOST-QUERY, M-S-SAVE-STATUS, M-S-SAVE-DELETE, M-S-START-TOOL/QUERY/HOST/SAVE, M-S-ROLLBACK (S-17) | Spec fixes the template, not every instance; each states failed / unchanged / next | Generic error text |
| At most one `HostQuery` notice; it goes on the next key | A 1 s poll failing repeatedly must not flood the screen | One notice per failed poll |
| `created_at` as Unix seconds from the injected clock (S-22) | Trivial to validate; nothing shows it yet | RFC 3339 string |
| Delete of an Exited session also removes a leftover host entry under its handle (clarification) | Keeps the namespace clean; touches only that exact handle | Leave leftovers |
