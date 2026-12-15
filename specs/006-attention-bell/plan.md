# Implementation Plan: Attention Bell

**Branch**: `feature/006-attention-bell` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/006-attention-bell/spec.md`

## Summary

Sound one terminal bell (the BEL byte) when a session's displayed status goes from Working to
Waiting or from Working to Idle. The bell is fed only by the displayed changes that 005's tracker
already computes, so it adds no host call and no smoothing of its own. Four rules keep it quiet:

- the first status this run decides for a session (its baseline);
- a session whose Stop or Delete is in progress;
- the session the user is attached to, and that session for 1 s after the list comes back;
- any ringing change within 1 s (inclusive) of the previous bell, on the monotonic clock, which
  is dropped rather than queued.

The bell keeps working while the user is attached, so a change in another session rings. A
`settings.bell_enabled` flag in saved state version 6 turns it off; it is on by default, and
nothing in this slice changes it.

Technical approach (details in [research.md](./research.md)):

- **Decision** (B-01, B-02, B-03, B-09): new pure module `src/status/bell.rs`.
  - `qualifies(from, to)`.
  - `BellState { last_rung, attached }` with one `decide(...)` call per observation tick, made in
    `App::poll_host` after `observe` and before `apply_displayed`.
  - The baseline is two new plain fields on `Observation`: `agreeing` and `decided`. A session is
    decided after `HOLD` agreeing observations or its first applied change.
- **Observing while attached** (B-04, B-05): the attach no longer blocks.
  - `ForegroundRunner::spawn_foreground` returns a child, and `SessionGateway::attach` returns an
    `AttachClient`.
  - `perform` runs an attached loop: `try_wait`, then `App::tick`, then
    `timer.sleep(≤ 50 ms)`. It reads no events and draws nothing.
  - `BellState.attached` is `Now(id)` during the attach and `Until(id, t + 1 s)` after the list
    comes back.
- **Output** (B-06): injected `Services.bell: Box<dyn BellOutput>`.
  - `TerminalBell` writes `0x07` to stdout and flushes, ignoring errors.
  - `RecordingBell` counts rings for tests and doubles as the "terminal that discards the bell".
- **Saved state v6** (B-07, B-08): `settings.bell_enabled` is required in version 6, and versions
  1–5 load with `true`. The new `Settings` type is held in `App.settings`. The write conversion
  becomes `From<(&ProjectList, &SessionList, &Settings)>`, so every write carries the loaded
  value.
- **Timing constants** (data-model): `SessionTiming` gains `coalesce = 1 s`,
  `detach_quiet = 1 s`, and `attach_check = 50 ms`. They are injected, not settings, and never
  saved.

Assumptions taken in this phase, where the spec left the choice to the plan. Each is the
conservative option; the rejected alternatives are under Complexity Tracking.

- A saved status confirmed by `HOLD` agreeing observations counts as decided by this run (B-02).
- Observation continues during an attach through a polled child, not a thread (B-04).
- The detach window starts when the main screen is resumed (B-05).
- A failed attach start is treated as an attach for the quiet window (B-05).
- Stops keep their deadlines during an attach (B-04).
- Damaged reasons for `settings` are serde's verbatim text (state-store contract).
- The bell shares the terminal with the tmux client while attached; an operator check covers it
  (B-06).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (B-11).

- Existing crates: `ratatui 0.30` (crossterm backend, `TestBackend`), `serde 1`, `serde_json 1`,
  `rustix 1`, and dev `tempfile 3`.
- From std: `std::process::Child::try_wait` and `std::io::Write`.
- Runtime: `tmux` (container 3.3a, attach argv unchanged) and `/bin/sh` for fake agents.

**Storage**: `state.json` in the per-user state directory moves to format version 6.

- It adds the required top-level `settings` record with `bell_enabled`.
- Versions 1–5 load with `bell_enabled = true` and are not rewritten until a change.
- Writes stay atomic, with modes `0600`/`0700`.
- Bell state (last ring, attach window, baseline) lives only in memory.
- Contract: [contracts/state-store.md](./contracts/state-store.md).

**Testing**: `cargo test --all-targets`.

- Unit tests:
  - `src/status/bell.rs`: matrix, quiet rules, coalescing and window edges, 400 ms stream;
  - `src/status/mod.rs`: `agreeing`/`decided`;
  - `src/ui/mod.rs`: `ScriptedHost`, `ScriptedClient`, `FakeTimer`, `ScriptedEvents`,
    `RecordingBell`, `TestBackend` snapshots;
  - `src/ui/terminal.rs`: `TerminalBell` bytes;
  - `src/store/mod.rs`: v6;
  - `src/process.rs`: `spawn_foreground`/`try_wait`;
  - `src/session_host/`: attach argv and client.
- Integration tests:
  - `tests/live_status.rs` gains three real-tmux bell scenarios;
  - `tests/state_store.rs`: v6 load classification and writes;
  - `tests/architecture.rs`: the BEL byte is written only in `src/ui/terminal.rs`;
  - `tests/budgets.rs`: the existing 2 s status budget also checks the ring;
  - `tests/tui_e2e.rs`: idle CPU < 2 % of one core while attached (real tmux attach).
- Updated: every `Services` and `SessionTiming` literal in `tests/common/mod.rs`,
  `tests/sessions.rs`, `tests/workspaces.rs`, `tests/budgets.rs`, `tests/tui_e2e.rs`, and
  `tests/projects.rs` (new fields, three-tuple `SavedState::from`).

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner, Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- The bell sounds on the same tick that displays the change, so within 2 s of the screen change
  (005 FR-004).
- Detach latency gains at most 50 ms; the 500 ms attach/detach budget still holds.
- Key feedback stays ≤ 100 ms.
- Idle CPU stays < 2 % of one core. While attached, the loop adds about 20 `waitpid(WNOHANG)`
  calls per second and nothing else. `tests/tui_e2e.rs::attached_idle_cpu_under_two_percent`
  measures this budget over 2 s of a real attach (Linux, `/proc`).
- Host calls per tick are unchanged (2).

**Constraints**:

- One BEL byte per bell, with nothing else in the same flush; never during a `draw`.
- The bell's write result is ignored, and the bell is never retried or reported.
- Coalescing uses only the monotonic `PollTimer`; the wall clock is never used.
- No agent output is stored or logged; no network.
- No `unsafe`; no `unwrap`/`expect`/`panic` in library code; no `cfg(target_os)`.
- The manager reads no input while the agent's client owns the terminal.

**Scale/Scope**:

- One user, up to 10 live sessions.
- Spec size: 5 user stories, 21 FRs, 10 SCs.
- New code:
  - `src/status/bell.rs` (about 150 lines plus tests);
  - `src/settings.rs` (small);
  - the attached loop in `src/ui/mod.rs`;
  - `ForegroundChild`/`AttachClient` in `src/process.rs` and `src/session_host/`.
- About 12 changed source files and about 8 changed test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check (after
research, data model, and contracts) also passed. Plan-level interpretations are recorded under
Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container. It needs cargo, tmux, `/bin/sh`, `sleep`, and temp dirs, all declared in `.autonomous.toml` or the base image.
- [x] Every acceptance criterion maps to an exit-code check. [quickstart.md](./quickstart.md) §2 maps FR-001…FR-021, every user story, and SC-001…SC-010 to named tests. SC-010's human part is explicitly the 2 s bound, which is checked.
- [x] No real TTY, speaker, real agent tool, network, credentials, or GUI is needed. `RecordingBell` replaces the terminal bell, `TestBackend` the screen, `ScriptedClient` the attached tmux client, fake agents Claude Code, and `FakeTimer` the clock.
- [x] Toolchain and system dependencies are declared. Nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions. Every plan-level choice is a `B-xx` decision in research.md with its rejected alternative, summarized in Complexity Tracking.
- [x] Human-only work is kept out of tasks. Hearing the bell in real terminals and watching an attached agent while a bell rings are listed under "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first. Expected bells, bytes, and state JSON come from [contracts/bell.md](./contracts/bell.md) and [contracts/state-store.md](./contracts/state-store.md), not from running code.
- [x] Time, polling, and processes are injected. Coalescing and the detach window use `PollTimer` (`FakeTimer` in tests). The attached loop sleeps through `PollTimer::sleep`, and the attach client is the scripted `ScriptedClient`. Wall-clock checks stay limited to budgets: `tests/budgets.rs`, and the existing attach/detach budget plus the new attached idle-CPU budget in `tests/tui_e2e.rs` (which owns the real-attach rig).
- [x] The TUI is testable without a terminal. Bell-vs-no-bell snapshots use `TestBackend`, and keys are fed as events. `TerminalBell` is tested by writing to an in-memory writer behind the same function.
- [x] Status detection is checked against recorded samples. Unchanged; the real-tmux bell tests replay 005's `tests/samples/claude_code/` screens.
- [x] tmux and git tests run on private throwaway servers and temporary repositories. `tests/live_status.rs` uses `TmuxTestServer` and `TempEnv` as in 005.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd. Unchanged. The attach client is still the tmux client, and dropping its handle does not kill it.
- [x] The private tmux namespace is kept and the user's sessions are untouched. The attach argv is unchanged (`tmux -L oxherd … attach-session -t =oxherd-<id>`).
- [x] Only the session host gateway talks to tmux. `AttachClient` is returned by `SessionGateway::attach` in `src/session_host/`, and spawning stays in `src/process.rs`; both architecture tests stay.
- [x] State writes are atomic and damaged state is preserved. Version 6 uses the same `StateSink`. A bad `settings` record is damaged under the existing rule: the copy is kept aside and defaults are loaded, so the bell is on.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch. N/A: the bell creates no workspace.
- [x] Creation and deletion stay all-or-nothing. N/A: no workspace operation is added or changed. Deletes that finish during an attach use the unchanged `finish_delete`.
- [x] Nothing is deleted outside own workspaces, and nothing merges, rebases, or pushes. N/A: no file deletion or git operation is added.
- [x] Names that differ only by case are the same. N/A: no name or path handling is added.

### V. Self-Contained Tool Adapters

- [x] Each tool has one adapter behind one trait. Unchanged. The bell consumes displayed statuses and never reads screens or adapters.
- [x] A fake adapter is the default in tests. Unchanged. `ScriptedTool` stays the `Services.adapter` in UI tests.
- [x] Unknown status resolves to Working. Unchanged. Working `?` is Working for the bell, so an undecidable screen never rings by itself.
- [x] Status comes from observable output and liveness only, and tool config is untouched. The bell adds no input. While attached, the agent's own output passes through tmux unchanged (FR-018).

### VI. Local, Private, and Minimal

- [x] No network and no telemetry. The bell is one byte to the local terminal (FR-020), and `no_network_code_in_src` stays.
- [x] No credentials, prompts, or agent output is stored or logged. Only `bell_enabled` is saved, and nothing about bells is logged (FR-015, FR-020).
- [x] Saved state is owner-only. Modes are unchanged.
- [x] Quick prompt uses literal input. N/A: no quick prompt in this slice (007), and nothing is sent to sessions.
- [x] Scope is fenced and new crates are justified. No new crate (B-11). Desktop notifications, per-status sounds, the settings screen, and sleep suppression stay out (spec Assumptions "Scope").

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain. Unchanged.
- [x] Linux and macOS, with platform differences in one module. `Child::try_wait`, BEL on stdout, and `Instant` behave the same on both, and no `cfg(target_os)` is added (B-12).
- [x] No `unsafe`. `unsafe_code = "forbid"` is unchanged. A `SIGCHLD`/`pidfd` approach that would need it was rejected (B-04).
- [x] No panics on expected failures, and errors are typed. Bell write errors are dropped by design (FR-017). A `try_wait` error falls back to `wait`, and a spawn failure is the existing `HostFailure` with the 003 attach message.
- [x] Single self-contained binary. Runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task. The existing `.github/workflows/ci.yml` matrix covers it, and observing it is out of autonomous scope.
- [x] Tests leave no residue. tmux servers are killed by `TmuxTestServer` on drop. Children spawned by the `spawn_foreground` test are waited for, and temp state dirs are removed by `TempEnv`.

## Project Structure

### Documentation (this feature)

```text
specs/006-attention-bell/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions B-01 … B-12
├── data-model.md           # Phase 1: Settings, candidate, Observation baseline, BellState, timing, collaborators
├── quickstart.md           # Phase 1: gates, requirement → test map, real-tmux bell scenarios
├── contracts/
│   ├── bell.md             # trigger matrix, quiet rules, coalescing, output bytes, worked examples
│   ├── state-store.md      # state.json v6: settings.bell_enabled, load classification, writes
│   └── session-host.md     # non-blocking attach: ForegroundChild, AttachClient, attached loop
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── lib.rs                  # CHANGED: declare `settings`
├── settings.rs             # NEW: Settings { bell_enabled } (Default = on)
├── process.rs              # CHANGED: ForegroundChild, ForegroundRunner::spawn_foreground (run_foreground removed)
├── session_host/
│   ├── mod.rs              # CHANGED: AttachClient; SessionGateway::attach returns it; TmuxGateway spawns
│   └── fake.rs             # CHANGED: ScriptedClient, push_attach(Result<ScriptedClient, _>)
├── sessions/
│   └── stop.rs             # CHANGED: SessionTiming.coalesce, detach_quiet, attach_check
├── status/
│   ├── mod.rs              # CHANGED: declare `bell`; Observation.agreeing / decided
│   └── bell.rs             # NEW: qualifies, Candidate, Attached, BellState::decide (pure)
├── store/
│   ├── mod.rs              # CHANGED: CURRENT_VERSION 6, StoredSettings, v1–v5 insertion, 3-tuple From
│   └── sink.rs             # CHANGED: 3-tuple From at its write sites
├── error.rs                # CHANGED: newer-version text (supports 6)
├── launch.rs               # CHANGED: App.settings from loaded state; Services.bell = TerminalBell; 3-tuple writes
└── ui/
    ├── mod.rs              # CHANGED: App.settings, App.bell, Services.bell; candidates in poll_host; attached loop in perform; 3-tuple writes
    ├── terminal.rs         # CHANGED: BellOutput, TerminalBell (BEL only), RecordingBell
    └── testing.rs          # CHANGED: services with RecordingBell; ScriptedClient helpers

tests/
├── live_status.rs          # CHANGED: detached_working_to_idle_rings_once, four_sessions_finishing_together_ring_once, relaunch_rings_nothing
├── state_store.rs          # CHANGED: v6 load classification, writes keep bell setting, version 7 newer
├── architecture.rs         # CHANGED: bell_byte_written_only_in_ui_terminal
├── budgets.rs              # CHANGED: status-change budget also checks the ring; Services.bell
├── common/mod.rs           # CHANGED: v6 state helpers, RecordingBell in services
├── tui_e2e.rs              # CHANGED: attached_idle_cpu_under_two_percent; Services/SessionTiming fields
└── sessions.rs, workspaces.rs, projects.rs  # CHANGED: Services/SessionTiming fields, 3-tuple SavedState::from
```

**Structure Decision**: Keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. That layout exists today: `src/`, `src/status/`,
`src/session_host/`, `src/sessions/`, `src/store/`, `src/ui/`, `tests/`, `tests/common/`. This
feature adds two files:

- `src/status/bell.rs`, the pure bell decision. It sits next to the status tracker it consumes and
  does no I/O.
- `src/settings.rs`, the saved-settings domain type that the settings slice extends.

The only byte-level terminal write lives in `src/ui/terminal.rs`, the module that already owns
stdout control. The attach change stays inside the process layer (`src/process.rs`) and the
session-host gateway (`src/session_host/`), as constitution III requires. No new crate or
directory is created.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Hear the bell in real terminals: GNOME Terminal, iTerm2, Terminal.app, and inside tmux and
  screen used as the user's own multiplexer. Confirm that one BEL is one sound (or flash) and
  that a terminal with the bell disabled shows nothing odd.
- While attached to a real Claude Code session, let another session finish and confirm the bell
  sounds and the agent's interface is not disturbed. This covers the residual OSC-interleave risk
  of research B-06, which cannot be reproduced in the container.
- Confirm the macOS job in `.github/workflows/ci.yml` passes with the new `try_wait` attach path.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives rejected (Governance; constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| The attach no longer blocks: `SessionGateway::attach` returns an `AttachClient`, and `perform` loops `try_wait` → `tick` → `sleep(≤ 50 ms)` (B-04) | US2-2 and FR-006 need a bell for session B while the user is attached to A, so observations must continue during the attach. The manager is single-threaded and its fakes are `!Send`. | A background observer thread needs `Send` services and shared locked state. Pausing observation until detach breaks US2-2. tmux bell monitoring reacts to the agent's bell, not to 005's statuses. |
| A saved status confirmed by `HOLD` agreeing observations counts as "decided by this run" (B-02) | FR-012 says the first verdict that held is the baseline, and an equal verdict that held is such a verdict. Without this, a relaunch over a still-working agent never rings for its finish. | "Only a displayed change decides" silences the first finish after every relaunch. "The first observation decides" lets a stale saved status ring for a change made while the manager was closed (FR-011). |
| The detach window starts at `timer.now()` right after `screen.resume()` + `terminal.clear()` (B-05) | The list is drawn on the next loop step with no wait in between, so this is the "list is shown again" moment of FR-005. | Stamping at the draw needs the renderer to report back to `App`. |
| A failed attach start still sets the 1 s quiet window for that session (B-05) | It keeps one code path, and the user just asked to look at that session. Conservative: fewer bells, never more. | Clearing the state at once adds a branch for a rare failure, with a bell the user would not need. |
| Stops in progress keep advancing during an attach (side effect of B-04) | The attached loop runs the normal tick. Before this slice, a stop whose grace ended during an attach sent its kill only after detach. The kill now goes out on time, as 003 specifies. | Skipping stop steps while attached adds a special mode to `tick` to preserve a delay that was never specified. |
| `SavedState::from` takes `(&ProjectList, &SessionList, &Settings)` at all 22 write sites (B-08) | FR-014 and US5-4 require every write to carry the loaded `bell_enabled`. A wider tuple makes the compiler find every site. | A two-tuple defaulting to `true` overwrites a hand-edited `false` on the first write. |
| Damaged reasons for `settings` are serde_json's text verbatim (state-store contract) | This is the same rule as every other field of the file. | Custom reason strings for one record add a second validation style. |
| Timing constants (`coalesce`, `detach_quiet`, `attach_check`) live in the injected `SessionTiming` | The spec calls the interval "an injected constant … so tests control it". `SessionTiming` is already injected through `Services`. | Module `const`s cannot be shortened in integration tests. A setting is forbidden by FR-008. |
| While attached, the BEL is written to the same terminal the tmux client draws on (B-06) | This is the only way to reach the user's terminal from the manager during an attach. A lone BEL draws nothing. | Writing through tmux (`display-message`, hooks) cannot produce a terminal bell for a manager event. Opening `/dev/tty` is the same terminal with an extra file. The tiny risk of splitting a tmux OSC write is left to an operator check ("Out of autonomous scope"). |
| `RecordingBell` counts rings instead of recording times | Each test knows the `FakeTimer` time of each tick it drives and reads the count after it. Integration tests cannot reach the crate-private `FakeTimer`. | Passing the timer into the bell output couples a terminal writer to the clock for tests only. |
