# Implementation Plan: Sleep, Wake, and Machine Restart

**Branch**: `feature/009-sleep-wake-and-reboot` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/009-sleep-wake-and-reboot/spec.md` (breakdown id 002,
`specs/autonomous/breakdown/002-resilience/002-sleep-wake-and-reboot.md`)

## Summary

A laptop that sleeps and a machine that restarts must both leave the list honest. The bell must
not burst, and no work may be lost.

Most of the behavior already exists (research, "What already holds today"):

- the wall-gap wake rule and the same-tick refresh (005);
- wall-clock time in status with saturating subtraction (005);
- Stop deadlines on the monotonic timer (008);
- the attached loop running the same tick (006);
- launch reconciliation that marks gone records Exited at the launch second (008).

This feature adds two small pieces of logic and pins the rest with tests:

1. **Wake bell window** (FR-005 to FR-008), in the pure `BellState`:
   - At the wake check, `woke(now, wake_window)` clears `last_rung` and opens a 2 s window on the
     poll timer, bound included.
   - Inside the window, only the first tick with a ringing (non-quiet) change rings.
   - After the window, the 006 rules apply unchanged (R-04, R-05).
2. **Wake start rule** (FR-011):
   - A new pure `src/status/wake.rs` holds `WakeSpan { before, at }` and a shared
     `bounded_start` clamp. `launch_status_start` delegates to the same clamp.
   - `App` marks every live, listed session as `woken` at the wake check.
   - A woken session's first change starts at the host's last-output time, clamped into
     `[before, at]` for Waiting or Idle, else at `at` (R-06, R-07).
3. **Pinned tests**:
   - unit tests for the wake path in `src/ui/mod.rs`, `src/status/bell.rs`,
     `src/status/wake.rs`, and `src/status/elapsed.rs`;
   - a new real-tmux and real-git integration file, `tests/machine_restart.rs`, for the restart
     and Delete scenarios (R-08 to R-11).

A restart is not detected and has no message. No state format change, no new crate, and no
platform code are added.

Assumptions taken in this phase, where the spec left the choice to the plan. Each is the
conservative option. Rejected alternatives are in [research.md](./research.md) and under
Complexity Tracking.

- The poll timer (`Instant`) does not advance during sleep on Linux or macOS (R-02). The rules do
  not depend on it for correctness. Only the "Stop does not escalate because of the sleep"
  guarantee depends on it on real hardware. The pinned toolchain fixes the behavior.
- A woken session keeps the wake start rule until its first change or until `HOLD` agreeing
  observations, not only for the 2 s bell window (R-07).
- The wake start rule wins over the launch start rule for a session in both sets (R-07).
- The bell window length is an injected `SessionTiming.wake_window` (default 2 s), not a constant
  (R-05).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (R-13).

- Existing crates: `ratatui 0.30` (crossterm backend, `TestBackend`), `serde 1`, `serde_json 1`,
  `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x (container 3.3a, macOS Homebrew) and `git`. No new tmux or git feature is
  used. The wake start reads the existing `#{window_activity}` field from the per-tick listing.

**Storage**: `state.json` is unchanged at format version 7.

- `WakeWindow`, `WakeSpan`, and `woken` are in memory only.
- Atomic writes and file modes are unchanged.
- The restart path writes at most the one save that 008 launch reconciliation already makes.

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/status/bell.rs`: window cases B1 to B13 from [contracts/wake.md](./contracts/wake.md) §4;
  - `src/status/wake.rs` (new): `bounded_start` and `WakeSpan::start` boundaries;
  - `src/status/elapsed.rs`: future start, 3 days, `u32::MAX`;
  - `src/ui/mod.rs`, in a new `mod wake` in the tests: end-to-end wake ticks with `ScriptedHost`,
    `FakeTimer`, `RecordingBell`, and `SharedClock`. They cover lid close, N sessions, attached
    wake, held prompt, Stop, host calls, notices, and saved keys.
- Integration tests:
  - **new** `tests/machine_restart.rs`: restart with no server and with an empty server, five
    records, real worktrees, relaunch, a missing folder, Delete keep/remove, and a new session;
  - existing `tests/state_recovery.rs`, `tests/budgets.rs`, and `tests/architecture.rs` guard
    against regression.
- Updated helpers:
  - `SharedClock` in `src/ui/testing.rs`;
  - `wake_window` added to the `SessionTiming` literals in `src/sessions/stop.rs`,
    `tests/sessions.rs`, and `tests/workspaces.rs`.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Status visible within 2 s of the wake check** (FR-003): a change shows one poll interval
  after the wake check, about 0.5 s (R-03).
- **Host calls per tick**: unchanged, one `liveness()` plus at most one `screens()`. The wake check
  adds no host call (spec assumption, FR-022).
- **Key feedback within 100 ms, interactive within 1 s with 10 sessions**: unchanged. The new
  per-tick work is O(sessions) set operations.
- **Idle CPU under 2% of one core**: unchanged. With nothing live, no poll runs, and
  `last_tick_wall` is reset, so a sleep with nothing live is not a wake.
- **Memory flat**: one `Option<WakeWindow>`, one `Option<WakeSpan>`, and a `woken` set that only
  shrinks between wakes.

**Constraints**:

- **Never act on a session because of a wake** (FR-001): the wake path calls only `liveness()` and
  `screens()`. This is enforced by a host-call test.
- **No message** for a wake or a restart (FR-013a, FR-017).
- **Never destroy** (FR-015, constitution IV): the restart path removes nothing. This is verified
  with `snapshot_dir` and git branch listings.
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code (the wake span is
  built with `if let Some(before)`); no new `cfg(target_os)`.
- **One module talks to tmux**: `src/session_host/` only. No change there.

**Scale/Scope**:

- One user, up to 10 recorded live sessions (SC-002 tests N = 2, 5, and 10).
- Spec size: 5 user stories, 23 FRs (FR-001 to FR-022 plus FR-013a), 10 SCs, and 14
  clarifications.
- New code:
  - `src/status/wake.rs` (about 60 lines plus tests);
  - about 30 lines in `src/status/bell.rs`;
  - about 40 lines in `src/ui/mod.rs`;
  - one field in `SessionTiming`;
  - `SharedClock`;
  - `tests/machine_restart.rs`.
- About 6 changed source files and 3 changed test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations
are recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container. It needs cargo, tmux, git, and temp dirs,
  all already declared in `.autonomous.toml` or the base image.
- [x] Every acceptance criterion maps to an exit-code check. [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-022, FR-013a, and the user stories to named tests. The SCs are covered by
  the same rows.
- [x] No real TTY, agent tool, network, credentials, or GUI is needed. These replace them:
  - a wall-clock jump (`FixedClock` swap or `SharedClock`) for sleep;
  - an empty or absent throwaway tmux server for a reboot;
  - `ScriptedHost` for agent screens;
  - `RecordingBell` for the bell.
- [x] Toolchain and system dependencies are declared. Nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions. They are R-02, R-05, and R-07 in Summary
  and Complexity Tracking.
- [x] Human-only work is kept out of tasks. Real lid close, real reboot, and macOS CI are listed
  under "Out of autonomous scope" below.

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first. Bell cases B1 to B13 and the start table
  come from [contracts/wake.md](./contracts/wake.md), not from running code. Today's code fails
  B3 (second bell at W + 2.0, 1.5 s after the wake bell), B6 (the pre-sleep ring absorbs the wake
  bell), and the activity-clamp rows.
- [x] Time, polling, and processes are injected. Sleep is a jump of the injected `Clock`. The
  window and deadlines run on `FakeTimer`. No real sleep is used anywhere (SC-009).
- [x] The TUI is testable without a terminal. The time-in-status rows are checked with
  `TestBackend` render, and the attached wake uses `ScriptedClient`.
- [x] Status detection is checked against recorded samples. The network-error screen (US5) uses a
  recorded sample under `tests/samples/claude_code/`, or a scripted screen through the ordinary
  classifier. No detection rule changes.
- [x] tmux tests use private throwaway servers. `tests/machine_restart.rs` uses `HostGuard` with
  no server, and `HostGuard` with an empty server killed on drop. Git repos are `tempfile`
  directories.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd. Unchanged. A wake never stops, restarts, resizes, or
  sends input (FR-001, host-call test).
- [x] The private namespace is used and the user's tmux is untouched. Unchanged. Tests use
  throwaway sockets.
- [x] Only the session host gateway talks to tmux. No change in `src/session_host/`. The wake
  logic reads only the `Liveness` and `Screens` answers.
- [x] State writes are atomic, damaged state is preserved, and running sessions are rediscovered.
  Unchanged. The restart relies on 008's atomic single save, and damaged state after a power loss
  stays 008's path (spec edge case).

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch. N/A: no workspace is created by this feature.
  New sessions after a restart use the existing create path.
- [x] Creation and deletion stay all-or-nothing. Unchanged. Delete after a restart is the existing
  flow, which is only pinned by tests.
- [x] Nothing is deleted outside own workspaces, and nothing merges, rebases, or pushes. The
  restart launch removes nothing. This is verified by `snapshot_dir` and branch listings
  (FR-015).
- [x] Names that differ only by case are the same. N/A: no path or name handling is added.

### V. Self-Contained Tool Adapters

- [x] Each tool has one adapter behind one trait. N/A: no adapter changes. The wake uses the
  existing `classify`.
- [x] A fake adapter is the default in tests. Unchanged (`ScriptedTool`).
- [x] Unknown status resolves to Working. Unchanged, and pinned after a wake (US5-2).
- [x] Status comes from observable output and liveness only. The wake is derived from the wall
  clock. The start uses tmux's `#{window_activity}`, which is already read.

### VI. Local, Private, and Minimal

- [x] No network and no telemetry. Nothing is added (FR-020).
- [x] No credentials, prompt history, or agent output is stored or logged. The wake values are
  times and session ids only, and are never saved.
- [x] Saved state is owner-only. Unchanged. No new saved field (FR-020, test
  `wake_saves_no_new_field`).
- [x] Quick prompt uses literal input. Delivery is unchanged. A held prompt is still sent under
  the 007 rule after a wake.
- [x] Scope is fenced and new crates are justified. No new crate. Q-3 (start a session in an
  Exited workspace), revive, reboot detection, and a wake notice stay out.

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain. Unchanged.
- [x] Linux and macOS, with platform differences in one module. No OS sleep notification and no
  `cfg(target_os)` are added. The rule uses only the injected clocks (FR-021).
- [x] No `unsafe`. `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, and errors are typed. Saturating arithmetic is used for
  times. The clamp has no panic path. No new error type is needed, because the wake path adds
  no fallible call.
- [x] Single self-contained binary. Runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task. The existing `.github/workflows/ci.yml` matrix
  covers it. The new tests have no seconds-scale wall budget.
- [x] Tests leave no residue. `HostGuard` kills its server on drop, git repos are `tempfile`
  directories, and the `pgrep` residue check is in quickstart §1.

## Project Structure

### Documentation (this feature)

```text
specs/009-sleep-wake-and-reboot/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: what already holds; decisions R-01 … R-14
├── data-model.md           # Phase 1: WakeSpan, bounded_start, WakeWindow, BellState, SessionTiming, App
├── quickstart.md           # Phase 1: gates, requirement → test map, scenarios A–D
├── contracts/
│   ├── wake.md             # wake gap, wake check order, bell window B1–B13, wake start table
│   └── restart.md          # launch after restart: Exited rows, status_since, no side effects, Delete
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no `contracts/state-store.md` or `contracts/session-host.md`, because neither `state.json`
nor the session-host gateway changes (R-13).

### Source Code (repository root)

```text
src/
├── status/
│   ├── mod.rs              # CHANGED: declare `wake`
│   ├── wake.rs             # NEW: WakeSpan, bounded_start (pure, unit-tested)
│   ├── bell.rs             # CHANGED: WakeWindow, BellState.wake, woke(), window step in decide()
│   └── elapsed.rs          # CHANGED: tests only (future start, 3d, u32::MAX)
├── sessions/
│   └── stop.rs             # CHANGED: SessionTiming.wake_window (default 2 s)
└── ui/
    ├── mod.rs              # CHANGED: App.wake / App.woken; poll_host wake check calls bell.woke and
    │                       #          marks woken; observe applies WakeSpan::start; launch_status_start
    │                       #          delegates to bounded_start; tests `mod wake`
    └── testing.rs          # CHANGED: SharedClock (settable wall clock for tests)

tests/
├── machine_restart.rs      # NEW: restart (no server / empty server), relaunch, missing folder,
│                           #      Delete keep/remove, new session (quickstart scenarios C, D)
├── sessions.rs             # CHANGED: SessionTiming literal gains wake_window
└── workspaces.rs           # CHANGED: SessionTiming literal gains wake_window
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/status/`,
`src/sessions/`, `src/ui/`, `tests/`, and `tests/common/`. The pure wake rules go into
`src/status/`, next to the bell and the status tracker they extend. The `App` wiring stays in
`src/ui/mod.rs`, where `poll_host` and `observe` live. The restart scenarios get their own
integration file, because they need real git worktrees and a throwaway tmux socket. No new crate
or directory is created.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Real lid close**: on a Linux laptop and a MacBook with real Claude Code sessions, close the lid
  for some minutes while agents finish. Confirm one bell on wake and honest times. This also
  confirms R-02 (the monotonic timer stops in sleep) on hardware.
- **Real reboot**: with real sessions recorded, reboot, launch, and confirm the Exited rows and
  intact worktrees.
- **macOS CI**: confirm that the macOS job in `.github/workflows/ci.yml` passes with Homebrew tmux.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Wake bell window inside the pure `BellState` (`woke`, `WakeWindow`) (R-04) | FR-005 to FR-008 need "first non-quiet change rings, later ones in 2 s do not", and a pre-sleep ring must not absorb it. | Widening coalescing to 2 s counts from the ring, not the wake, so it can ring twice in the window. Ringing once at window close delays the bell. Counting in `App` splits the bell rule. |
| `woke` clears `last_rung` (R-02, R-04) | The poll timer stops in sleep, so a ring 0.3 s of timer time before the sleep would absorb the wake bell (SC-010). | Keeping `last_rung` loses the wake bell in exactly the lid-close-right-after-a-bell case. |
| `SessionTiming.wake_window` instead of a constant (R-05) | It matches `coalesce` and `detach_quiet`, and tests can pin it. | A constant cannot be varied by tests and does not match the existing timing values. Cost: three struct literals gain one field. |
| Shared `bounded_start` for launch and wake, in a new `src/status/wake.rs` (R-06) | FR-011 is the 008 launch rule applied to the gap. One clamp gives one set of boundary tests. | A second copy of the clamp duplicates the logic and its boundary cases. |
| `woken` lasts until the first change or `HOLD` agreeing sightings, not only the 2 s window (R-07) | A slow settle after the window must still get a start inside the span. | Window-only membership would fall back to `first_seen`, which ignores the activity time with no reason. |
| The wake rule wins over the launch rule for the start (R-07) | The wake span is later and narrower. The previous status began before `before`, so US2-2 still holds. | Letting the launch rule win could date a change before the sleep began. |
| Restart is not detected; tests pin the 008 reconciliation (R-09) | FR-017 and FR-019: no message, no regression. | Boot-time detection (`/proc/stat`, `sysctl`) adds platform code for a message the spec forbids. |
| `SharedClock` test double (R-12) | The attached-wake test must move the wall clock while `services` is borrowed by `wait_for_client`. | Making the public `FixedClock` mutable changes a type that integration tests use as a value. |
| Reliance on `Instant` not counting suspend (R-02) | FR-013a: a Stop must not escalate because of the sleep. | A `CLOCK_BOOTTIME` timer would make the sleep escalate Stops, and it needs platform code. The risk of a std change is fixed by the pinned toolchain and is listed under Out of autonomous scope. |
