# Implementation Plan: Walking Skeleton — Launch, Environment Check, Empty List

**Branch**: `feature/001-walking-skeleton` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/001-walking-skeleton/spec.md`

## Summary

Build the first runnable `oxherd`: a single Rust binary that, on launch, runs seven ordered steps
(tmux probe → state directory → instance guard → interactive-terminal check → saved state → agent
tool detection → main screen) and then shows a ratatui main screen with an empty list, the centered
hint `Add a project to begin`, optional notices, and the bottom line `q Quit`. `q` or `Ctrl+C`
restores the terminal and exits 0. Every launch failure writes a three-part message
(`error:` / `unchanged:` / `next:`, plus verbatim `detail:`) to standard error and exits 1.

Technical approach (details in [research.md](./research.md)):

- **Session host**: `tmux -V` probe with a 2 s timeout, run through a `ProcessRunner` trait. Only
  `src/session_host.rs` names tmux; it owns `SOCKET_NAME = "oxherd"` for every later server
  command (`-L oxherd`). No tmux server is started in this slice.
- **State store**: `state.json` (`{"version": 1}`) in the platform state directory (XDG state on
  Linux, `~/Library/Application Support` on macOS), directory `0700`, files `0600`. Writes use
  temp file → fsync → rename → directory fsync, with a step hook that lets tests stop the write
  after any step. Damaged files are renamed aside with a UTC timestamp. A newer format version is
  left untouched and launch fails.
- **Instance guard**: `std::fs::File::try_lock` (`flock`) on `oxherd.lock`; the OS releases it on
  any process end.
- **Agent tools**: identity-only adapters (`ClaudeCode` → `claude`, `Antigravity` →
  `antigravity`) behind one `AgentTool` trait. Detection is a `PATH` lookup with
  `access(X_OK)`; tools are never run.
- **UI**: ratatui + crossterm (through ratatui's re-export), blocking event loop, RAII terminal
  guard plus panic hook. Rendering is tested against `TestBackend` with expected screens written
  from [contracts/main-screen.md](./contracts/main-screen.md).
- **Tests**: fake `/bin/sh` executables on a controlled `PATH`, temp `HOME` / `XDG_STATE_HOME`,
  binary-level tests with piped stdio for steps 1–4, in-process tests for steps 5–7, and
  end-to-end tests inside a throwaway tmux server (socket `oxherd-test-…`, never `oxherd`).

Assumptions taken in this phase (each conservative, none blocking; full list under Complexity
Tracking): arguments are ignored; relative `PATH` entries are skipped; directory-fsync
`ENOTSUP`/`EINVAL` is ignored; notices show commands without backticks; no colors in this slice.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: `ratatui 0.30` (`default-features = false`, feature `crossterm`; crossterm 0.29 used through `ratatui::crossterm`), `serde 1` (`derive`), `serde_json 1`, `rustix 1` (feature `fs`). Dev: `tempfile 3`. Each is justified in [research.md](./research.md) R-02, R-08, R-11, R-17.

**Storage**: Local files in the per-user state directory: `state.json` (JSON, versioned), `oxherd.lock`, transient `state.json.tmp`, preserved `state.json.damaged-*` copies ([contracts/state-store.md](./contracts/state-store.md))

**Testing**: `cargo test --all-targets`: unit tests in modules; integration tests in `tests/` using the built binary (`CARGO_BIN_EXE_oxherd`), ratatui `TestBackend`, fake `/bin/sh` executables, `tempfile` directories, and throwaway tmux servers per test

**Target Platform**: Linux (the `autonomous` container) and macOS (CI provider's default runner); no minimum OS version enforced in code

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**: Main screen interactive ≤ 1 s after launch (SC-001); Quit ends the process ≤ 100 ms (SC-002); idle CPU < 2% of one core (constitution budget)

**Constraints**: No network listener, no telemetry, no credentials stored (FR-016); `unsafe` forbidden; no `unwrap`/`expect`/`panic!` in library code; single self-contained binary whose runtime dependencies are tmux (checked), git and the agent tools (not checked in this slice); tests need no person, real TTY, real agent tool, or network

**Scale/Scope**: One user, one instance per state directory; one screen; about 15 source modules and 5 integration-test files; 0 sessions in this slice

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Initial check: passed before Phase 0. Post-design re-check (after research, data model, and
contracts): passed, no violations. Each gate below states how the design satisfies it.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container — the design needs only cargo, tmux, `/bin/sh`, and temp dirs, all declared in `.autonomous.toml`.
- [x] Every acceptance criterion maps to an exit-code check — see the test map in [quickstart.md](./quickstart.md) §2; each US scenario and SC has a named test file.
- [x] No real TTY, real agent tool, network (beyond dependency fetch), credentials, or GUI — steps 1–4 use piped stdio; steps 5–7 use injected probes and `TestBackend`; pseudo-terminals come from throwaway tmux servers; agent tools are fake scripts.
- [x] Toolchain and system dependencies declared in `.autonomous.toml` — Rust via mise, `tmux` and `pkg-config` via apt already present; no new system package needed.
- [x] Ambiguities settled by recorded assumptions — listed under Complexity Tracking with the rejected alternative.
- [x] Human-only work kept out of tasks — listed under "Out of autonomous scope" below.

### II. Test-First, Deterministic Verification

- [x] Tests written before or with code and fail first — expected screens and messages come from the contracts, not from running code (no `insta` auto-accept, R-03).
- [x] Deterministic: time, process spawning, events injected — `Clock`, `ProcessRunner`, `PollTimer`, `EventSource`, `TerminalProbe`, and `TerminalControl` traits; the write-step hook replaces crash timing. Budget tests (R-19) measure upper bounds only and live in `tests/budgets.rs`.
- [x] TUI testable without a terminal — `TestBackend::assert_buffer_lines` for rendering; events fed directly.
- [x] Status detection against recorded samples — N/A: this slice has no status detection (arrives in slice 005).
- [x] tmux tests on a private throwaway server, git in temp repos — e2e tests use `tmux -L oxherd-test-<pid>-<n> -f /dev/null` with `TMUX_TMPDIR` in the test's temp dir and `kill-server` on drop; git is not used in this slice.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in the oxherd process — N/A for sessions (none in this slice); the design starts no session and no server, so a crash can affect none.
- [x] Private tmux namespace — `SOCKET_NAME = "oxherd"`; the only call is `tmux -V`; the fake-tmux log test enforces "`-V` or `-L oxherd`".
- [x] Only the session host gateway talks to tmux — `tests/architecture.rs` asserts the `"tmux"` literal only in `src/session_host.rs` and `Command::new` only in `src/process.rs`.
- [x] Atomic state writes; unreadable state preserved aside, defaults loaded — R-07 / R-09 protocol; interruption tests at all five steps; rediscovery from tmux is N/A (no sessions yet).

### IV. Isolated and Safe Workspaces

- [x] N/A — this slice creates no worktree or branch and runs no git command; it deletes only its own `state.json.tmp`, and it renames only its own `state.json`, both inside its own state directory.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait — `AgentTool` with `ClaudeCode` and `Antigravity`; command names live only in each adapter file.
- [x] Fake adapter exists and is the test default — `FakeTool` (`#[cfg(test)]`) is used in detection unit tests; the scripted-output fake for status arrives with status detection.
- [x] Unknown status → Working — N/A: no status classification in this slice.
- [x] No private tool APIs, no tool config changes — detection is a `PATH` lookup only; tools are never executed.

### VI. Local, Private, and Minimal

- [x] No network listener, no off-machine data, no telemetry — no networking code or crate; Linux e2e test inspects `/proc` for listeners (R-18).
- [x] No credentials, prompts, or agent output stored — `state.json` is exactly `{"version": 1}`; no log file in this slice.
- [x] Saved state readable only by owner — directory `0700`, files `0600`, group/other bits cleared on existing directory; asserted by `tests/state_store.rs`.
- [x] Quick prompt literal input — N/A: no quick prompt in this slice.
- [x] Scope fenced; each new crate justified — scope limited to the spec; four runtime crates and one dev crate justified in research R-02, R-08, R-11, R-17; `insta`, `thiserror`, `dirs`, `which`, `fs4`, `clap`, date crates explicitly rejected.

### VII. Portable, Disciplined Rust

- [x] Stable Rust, edition in `Cargo.toml`, toolchain in `mise.toml` — edition 2024; Rust 1.100.1 via mise.
- [x] Linux and macOS behavior; platform differences in one module — only `src/platform.rs` has `cfg(target_os)`; both branches unit-tested on Linux through `Os` as a value; other targets fail with `compile_error!`.
- [x] No `unsafe` — `[lints.rust] unsafe_code = "forbid"`; `access(2)` via safe `rustix`, locking via std.
- [x] No panics on expected failures; typed errors with three-part messages — clippy `unwrap_used`/`expect_used`/`panic` denied outside tests; `LaunchError` enum with `user_message()` (R-15, [contracts/cli.md](./contracts/cli.md)).
- [x] Single self-contained binary; runtime deps tmux, git, agent tools — pure Rust crates, no C libraries linked beyond the system libc.

### Quality gates and workflow

- [x] Mandatory gates runnable by the agent — `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1).
- [x] macOS verification in CI, not a task — `.github/workflows/ci.yml` matrix (`ubuntu-latest`, `macos-latest`, R-20); observing its result is out of autonomous scope.
- [x] Tests leave no residue — `tempfile::TempDir` and a tmux `kill-server` drop guard clean up even on failure.

## Project Structure

### Documentation (this feature)

```text
specs/001-walking-skeleton/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions R-01 … R-22
├── data-model.md           # Phase 1: entities, load outcomes, launch state machine
├── quickstart.md           # Phase 1: validation guide and test map
├── contracts/
│   ├── cli.md                          # Invocation, exit codes, stderr message format and texts
│   ├── state-store.md                  # On-disk layout, state.json v1, atomic write, lock
│   ├── main-screen.md                  # Layout, notice texts, keys, terminal lifecycle
│   └── session-host-and-adapters.md    # tmux probe and socket rule, PATH lookup, AgentTool
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
Cargo.toml                  # package oxherd, edition 2024, lints (unsafe forbid, clippy denies)
Cargo.lock                  # committed
clippy.toml                 # allow unwrap/expect/panic in tests
mise.toml                   # existing: Rust 1.100.1 + rustfmt + clippy
.autonomous.toml            # existing: container tools (mise, tmux, pkg-config)
.github/workflows/ci.yml    # Linux + macOS matrix running the four gates

src/
├── main.rs                 # capture LaunchEnv, run launch, print error / run UI, exit code
├── lib.rs                  # module declarations
├── launch.rs               # ordered launch steps 1–6 (FR-006); TerminalProbe trait
├── error.rs                # LaunchError, UserMessage, stderr rendering
├── platform.rs             # Os, state_dir_for(): the only cfg(target_os) module
├── process.rs              # ProcessRunner trait + std impl with timeout (only Command::new)
├── search_path.rs          # find_executable(): PATH walk + access(X_OK)
├── session_host.rs         # SOCKET_NAME, SessionHost::probe (only "tmux" literal)
├── clock.rs                # Clock trait, UTC YYYYMMDDTHHMMSSZ formatting
├── adapters/
│   ├── mod.rs              # AgentTool trait, SUPPORTED_TOOLS, detect(), FakeTool (test)
│   ├── claude_code.rs
│   └── antigravity.rs
├── store/
│   ├── mod.rs              # StateLocation, prepare_dir, SavedState, load/classify, damaged handling
│   ├── atomic.rs           # write_atomic with WriteStep hook
│   └── guard.rs            # InstanceGuard (File::try_lock)
└── ui/
    ├── mod.rs              # App state, EventSource trait, event loop, notice dismissal
    ├── keys.rs             # Action, KeyChord, KeyBindings, key summary
    ├── render.rs           # main screen layout and notices
    └── terminal.rs         # TerminalControl trait, TerminalSession guard, panic hook

tests/
├── common/mod.rs           # TempEnv, fake executable builders, binary runner, tmux test server guard
├── launch_cli.rs           # binary: steps 1–4 failures, stderr format, untouched-disk checks, tmux arg log
├── state_store.rs          # dir/file modes, default content, damaged copies, newer version, leftover temp
├── tui_e2e.rs              # throwaway tmux pane: screen, quit, restore, second live instance, /proc listeners
├── budgets.rs              # only wall-clock checks: SC-001 ≤ 1 s, SC-002 quit < 100 ms, probe timeout < 5 s, idle CPU < 2% (Linux)
└── architecture.rs         # Command::new / "tmux" / std::net placement checks
```

**Structure Decision**: Single Rust package at the repository root (next to the existing
`mise.toml` and `.autonomous.toml`), with a library target in `src/` and integration tests in
`tests/`. Both directories exist in the repository (created empty, with a `.gitkeep`, during this
plan step; implementation replaces the `.gitkeep` files with the modules above).
`.github/workflows/` does not exist yet and is created by the CI task. A workspace or multi-crate
layout was rejected: one binary with these modules does not need it. Module boundaries follow the
macro-spec architecture components that this slice touches: Interface (`ui/`), Session host
gateway (`session_host.rs`), Tool adapters (`adapters/`), Settings and state store (`store/`).

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Confirm the macOS job in `.github/workflows/ci.yml` passes on the CI provider.
- Subjective review of the main screen's look and wording.
- Memory staying flat over days (NFR): not measurable in a run; the design has no timers and no
  growing buffers.

## Complexity Tracking

No constitution violations; no deviation needs justification.

Assumptions recorded under constitution I (conservative option chosen; rejected alternative kept
for reviewers):

| Decision / assumption | Why | Rejected alternative |
|---|---|---|
| Command-line arguments are ignored in this slice | Spec defines no flags (YAGNI) | Reject unknown arguments with an error (adds an unrequested error path) |
| Relative and empty `PATH` entries are skipped in executable lookup | A file in the current directory never counts as installed | POSIX "empty entry = `.`" (could detect a stray local file as a tool) |
| Directory fsync errors `ENOTSUP`/`EINVAL` are ignored | Some file systems (and macOS `F_FULLFSYNC` on directories) do not support it; rename is already atomic | Fail the write (would make launch fail on such file systems) |
| Damaged-copy name chosen by check-then-rename | Instance guard excludes concurrent writers; portable | `renameat2(RENAME_NOREPLACE)` / `renamex_np` (two `cfg` paths) |
| `HOME` unset/empty/relative is a launch error | Tests redirect only through `HOME`/`XDG_STATE_HOME`; predictable | `getpwuid` fallback via `dirs` (leaky in tests) |
| Notices print tool commands without backticks; no colors | Terminal shows backticks literally; themes come later | Copy the spec's Markdown literally |
| Runtime terminal I/O failure after the screen opened exits 1 with a three-part message | Spec defines exit 0 only for Quit | Exit 0 (would hide a failure) |
| Budget tests measure wall-clock upper bounds in a separate file | Constitution requires automated checks for measurable budgets; functional tests stay timing-free | Skip budget checks (violates the stack constraint) |
| Ctrl+C via raw-mode key event, not a signal handler | Raw mode delivers it as a key; no `signal-hook` dependency | SIGINT handler (extra crate, restore-from-signal is out of scope) |
