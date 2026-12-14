---

description: "Task list for Walking Skeleton — Launch, Environment Check, Empty List"
---

# Tasks: Walking Skeleton — Launch, Environment Check, Empty List

**Input**: Design documents from `/specs/001-walking-skeleton/`

**Prerequisites**: plan.md, spec.md, research.md (R-01 … R-22), data-model.md, contracts/ (cli, state-store, main-screen, session-host-and-adapters), quickstart.md

**Tests**: REQUIRED. Constitution II (test-first) and FR-019 make every behavior verifiable by automated checks. Within each story, test tasks come first and MUST fail before the implementation tasks that satisfy them. Expected screens and messages are written from `contracts/`, never copied from program output (R-03). Unit tests live in the module they test (`#[cfg(test)]`), written first inside the same task.

**Organization**: Tasks are grouped by user story. Paths are relative to the repository root. `data-model.md` is the canonical source for field rules; tasks cite it as `data-model.md` `Entity.field` and restate nothing unless they add to it.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1–US4 from spec.md
- Exact texts: `contracts/cli.md` (stderr messages), `contracts/main-screen.md` (screens, notices), `contracts/state-store.md` (disk), `contracts/session-host-and-adapters.md` (tmux, PATH lookup, adapters)

## Conventions that apply to every task

- Code style: `unsafe` forbidden; no `unwrap`/`expect`/`panic!` outside tests (R-16); typed errors only. Integration-test files start with `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
- Tests never use the process environment: build `LaunchEnv` directly, or `env_clear()` on a child `Command` (R-01, R-17). Fake executables are `#!/bin/sh` scripts in a per-test temp `bin/` used as the whole `PATH`.
- tmux only ever as a throwaway server `-L oxherd-test-<pid>-<n>` with `TMUX_TMPDIR` in the test temp dir and `kill-server` on drop; never the socket `oxherd`.
- Wall-clock assertions (`Instant`, elapsed bounds) appear only in `tests/budgets.rs` (R-19); every other test asserts outcomes, never durations.
- E2E synchronization uses only `common::wait_until` (T005): it re-checks a predicate (pane text equals an expected screen, exit file exists, process gone) every 20 ms and returns as soon as it holds. Its deadline (10 s) is a liveness guard that fails the test on expiry; it is not a budget and is never asserted. No test sleeps to wait for a state.
- Shared files (`src/launch.rs`, `src/ui/mod.rs`, `src/ui/render.rs`, `src/store/mod.rs`, `tests/launch_cli.rs`, `tests/tui_e2e.rs`, `tests/budgets.rs`) are edited by several phases, so tasks touching the same file never run in parallel.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Cargo package, lints, CI, test helpers.

- [X] T001 Create `Cargo.toml` (package `oxherd`, `edition = "2024"`, `rust-version = "1.100"`, lib target `src/lib.rs` + bin target `src/main.rs`) with dependencies exactly per plan.md Technical Context: `ratatui 0.30` (`default-features = false`, feature `crossterm`), `serde 1` (`derive`), `serde_json 1`, `rustix 1` (feature `fs`); dev-dependency `tempfile 3`. Add `[lints.rust] unsafe_code = "forbid"` and `[lints.clippy] unwrap_used/expect_used/panic = "deny"` (R-16). Add `.gitignore` containing `/target`.
- [X] T002 Create the source skeleton so the crate compiles: `src/lib.rs` declaring every module in plan.md "Source Code" (`launch`, `error`, `platform`, `process`, `search_path`, `session_host`, `clock`, `adapters`, `store`, `ui`; submodules `adapters::{claude_code, antigravity}`, `store::{atomic, guard}`, `ui::{keys, render, terminal}`), each as a file containing only a `//!` doc line; `src/main.rs` with an empty `fn main() {}`. Delete `src/.gitkeep`. Run `cargo build` to generate and keep `Cargo.lock` (committed, R-01).
- [X] T003 [P] Create `clippy.toml` with `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests` = true (R-16).
- [X] T004 [P] Create `.github/workflows/ci.yml` per R-20: matrix `ubuntu-latest` / `macos-latest`; steps checkout, `jdx/mise-action` (toolchain from `mise.toml`), install tmux (`apt` / `brew`), then the four gates: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`.
- [X] T005 [P] Create `tests/common/mod.rs` (delete `tests/.gitkeep`): `TempEnv` (a `tempfile::TempDir` with `bin/` and `home/`, helpers for the `LaunchEnv`-style `PATH`/`HOME`/`XDG_STATE_HOME` values), builders for fake executables (tmux ok that logs `"$*"` to `$OXHERD_FAKE_TMUX_LOG` and prints `tmux 3.4` as in contracts/session-host-and-adapters.md; tmux failing with stderr; tmux slow `exec sleep 30`; tmux with mode `0644`; tmux with bad interpreter; `claude` / `antigravity` `exit 0`; symlink to the real `tmux`), a binary runner (`env!("CARGO_BIN_EXE_oxherd")`, `env_clear()`, piped stdio, returns status/stdout/stderr), a directory snapshot helper (names + modes + bytes), and a `TmuxTestServer` drop guard (unique `oxherd-test-<pid>-<n>` socket, `TMUX_TMPDIR` in temp dir, `kill-server` on drop, helpers for `new-session -d -x -y`, `capture-pane -p`, `send-keys`, `display -p`), and `wait_until(what: &str, predicate: impl FnMut() -> bool)` per the E2E synchronization convention (20 ms poll, 10 s liveness deadline, panics naming `what` and the last observed value on expiry).

**Checkpoint**: `cargo build` and `cargo test --all-targets` pass on the empty skeleton.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: error model, environment capture, per-user state directory (launch step 2), launch driver, architecture guard. All user stories depend on these.

**⚠️ CRITICAL**: No user story work starts until this phase is complete.

- [X] T006 [P] Implement `src/error.rs`: `HostUnavailableReason` (`NotFound`, `SpawnFailed`, `NonZeroExit(Option<i32>)`, `TimedOut`, per `data-model.md` `SessionHostStatus`), `LaunchError` with every variant of `data-model.md` `LaunchError` (`SessionHostUnavailable`, `StateDirUndetermined`, `StateDirUnusable`, `AlreadyRunning`, `GuardFailed`, `NotATerminal`, `StateFromNewerVersion`, `StateUnusable`) and their typed fields per `data-model.md` `LaunchError.SessionHostUnavailable.reason`, `LaunchError.SessionHostUnavailable.detail`, `LaunchError.StateDirUndetermined.detail`, `LaunchError.StateDirUnusable.path`, `LaunchError.StateDirUnusable.source`, `LaunchError.AlreadyRunning.lock_path`, `LaunchError.GuardFailed.lock_path`, `LaunchError.GuardFailed.source`, `LaunchError.NotATerminal.stdin_is_tty`, `LaunchError.NotATerminal.stdout_is_tty`, `LaunchError.StateFromNewerVersion.path`, `LaunchError.StateFromNewerVersion.found` (`u64`), `LaunchError.StateFromNewerVersion.supported` (`u32`), `LaunchError.StateUnusable.path`, `LaunchError.StateUnusable.source`, `UserMessage { failed, unchanged, next, detail: Option<String> }`, `LaunchError::user_message()` producing the exact texts of the table in contracts/cli.md, a renderer producing the `error:` / `unchanged:` / `next:` (+ `detail:`) stderr text (detail verbatim, one trailing newline trimmed), and a `terminal_failure(io::Error) -> UserMessage` for the runtime failure block of contracts/cli.md. Unit tests first: one test per variant asserting the three required lines in order (SC-009), the detail rules (probe stderr, else stdout, else omitted; `not a terminal` one line per stream), and the exact strings from contracts/cli.md.
- [X] T007 [P] Implement `LaunchEnv` in `src/launch.rs` per `data-model.md` `LaunchEnv.path`, `LaunchEnv.home`, `LaunchEnv.xdg_state_home`, with `LaunchEnv::from_process()` reading only `PATH`, `HOME`, `XDG_STATE_HOME` (called only from `main`, R-01). No other content yet.
- [X] T008 Implement `src/platform.rs` (depends on T007): `Os { Linux, MacOs }`, `Os::current()` by `cfg(target_os)` with `compile_error!("oxherd supports Linux and macOS only")` for other targets, and pure `state_dir_for(os, &LaunchEnv) -> Result<PathBuf, String>` returning the directory of contracts/state-store.md "Location" (honoring `data-model.md` `LaunchEnv.home` and `LaunchEnv.xdg_state_home` rules; error text names which variable is unset, empty, or relative). This is the only file with `cfg(target_os)` (R-10). Unit tests first: both `Os` branches on Linux — XDG set / empty / relative / absent, `HOME` unset / empty / relative, macOS path with a space.
- [X] T009 Implement `src/store/mod.rs` part 1 (depends on T006, T008): `StateLocation` with `data-model.md` `StateLocation.dir`, `StateLocation.state_file`, `StateLocation.temp_file`, `StateLocation.lock_file` (names `state.json`, `state.json.tmp`, `oxherd.lock`), and `prepare_dir(&StateLocation) -> Result<(), LaunchError>` per R-10 and the `data-model.md` `StateLocation.dir` validation: create missing parents (default modes), create the directory, mode `0700` when created, clear group/other bits when it already exists, verify directory + `access(W_OK|X_OK)` via `rustix`; any failure → `LaunchError::StateDirUnusable`. Unit tests first (temp dirs): created `0700`; existing `0755` becomes `0700`; a file in place of the directory fails; read-only parent fails.
- [X] T010 Implement `run_launch` skeleton in `src/launch.rs` (depends on T009): `run_launch(&LaunchEnv, &LaunchDeps) -> Result<Launched, LaunchError>` where `LaunchDeps` is a struct later tasks extend; for now it performs only step 2 (resolve via `platform::state_dir_for(Os::current(), env)`, mapping the `Err(String)` to `StateDirUndetermined`, then `prepare_dir`) and returns the `StateLocation`. Comment the seven-step order of FR-006 as the target structure so later tasks insert their step in order.
- [X] T011 Implement `src/main.rs` (depends on T010, T006): capture `LaunchEnv`, call `run_launch`, on `Err` write the contracts/cli.md stderr text and `std::process::exit(1)` (nothing on stdout), on `Ok` exit 0. Arguments are ignored (R-22).
- [X] T012 [P] Create `tests/architecture.rs` (R-13, R-18): read `src/**/*.rs` and assert `Command::new` appears only in `src/process.rs`; the literal `"tmux"` only in `src/session_host.rs`; no `std::net`, `TcpListener`, `UdpSocket`, `UnixListener` in `src/`; `Cargo.toml` `[dependencies]` is exactly `ratatui`, `serde`, `serde_json`, `rustix`; `cfg(target_os` only in `src/platform.rs`; no `unsafe` token in `src/`.

**Checkpoint**: Foundation ready — `cargo test --all-targets` green; user stories can begin.

---

## Phase 3: User Story 1 - Launch the manager and see the empty main screen (Priority: P1) 🎯 MVP

**Goal**: `oxherd` opens a ratatui main screen with an empty list, the centered hint `Add a project to begin`, and the bottom line `q Quit`; `q` / `Ctrl+C` restore the terminal and exit 0.

**Independent Test**: Render the main screen to a `TestBackend` and assert the contract buffer; feed scripted key events and assert Quit; run the binary in a throwaway tmux pane and check the screen, `exit=0`, and the restored terminal.

### Tests for User Story 1 ⚠️ (write first, must fail)

- [X] T013 [P] [US1] Create `tests/tui_e2e.rs` (use `tests/common`): in a throwaway tmux server, run the binary at 40×7 with the symlinked real `tmux` plus fake `claude` and `antigravity` on `PATH` and a temp `HOME`; `wait_until` `capture-pane -p` equals the 40×7 example of contracts/main-screen.md; resize the window (`resize-window -x 50`) and `wait_until` the hint is re-centered and `q Quit` is still the last row (US1 scenario 2); `send-keys q`, `wait_until` the exit file exists, and assert it contains `exit=0`, `#{alternate_on}` is `0` and `#{cursor_flag}` is `1`. Repeat the quit check with `C-c`. Also create `tests/launch_cli.rs` with the step-4 base case: the built binary with piped stdio, the fake ok tmux on `PATH` and a temp `HOME` → exit 1, empty stdout, `error: oxherd needs an interactive terminal`, `unchanged:`, `next:`, and `detail:` listing both `standard input is not a terminal` and `standard output is not a terminal` (FR-017a); the terminal is never put into raw mode.
- [X] T014 [P] [US1] Create `tests/budgets.rs` (R-19), the only test file with wall-clock assertions: interactive screen shows the hint ≤ 1 s after pane spawn (poll `capture-pane` every 20 ms, SC-001); in-process through the public `oxherd::ui` API (compiles once T017 exists), feeding `q` from a scripted `EventSource` sets Quit with elapsed < 100 ms (`Instant`, SC-002); `q` ends the process and the exit file appears within 1 s of `send-keys` (loose e2e bound); Linux-only (`cfg(target_os = "linux")`) idle CPU `utime+stime` from `/proc/<pid>/stat` over a 2 s idle window < 2% of elapsed ticks, and after that window `capture-pane -p` still equals the 40×7 example of contracts/main-screen.md (hint centered, `q Quit` last row; US1 scenario 2 "time passes with no input"). Budgets are upper bounds, no sleep-based synchronization.

### Implementation for User Story 1

- [X] T015 [P] [US1] Implement `src/ui/keys.rs`: `Action { Quit }`, `KeyChord`, `KeyBindings` per `data-model.md` `Action`, `KeyBindings`, `KeyChord.code`, `KeyChord.modifiers`, with the default bindings (`q`, no modifiers → `Quit`), `KeyBindings::summary()` building `<key> <label>` pairs separated by two spaces (`q Quit`), `KeyBindings::action_for(&KeyEvent)`, and the fixed `is_force_quit(&KeyEvent)` for `Ctrl+C` (not in the bindings and not in the summary). Unit tests first: summary is exactly `q Quit`; `Q` (Shift) is not Quit; `Ctrl+C` is force-quit; non-press kinds do nothing; the file contains no `cfg(` (identical on both platforms, US1 scenario 4 / FR-005).
- [X] T016 [P] [US1] Implement `src/ui/terminal.rs` per R-04 and the "Terminal lifecycle" table of contracts/main-screen.md: `TerminalControl` trait (enable raw mode, enter alternate screen, hide cursor, and the three inverses), a crossterm implementation through `ratatui::crossterm`, `TerminalSession` RAII guard (open order: install panic hook → raw mode → alternate screen → hide cursor; restore order: leave alternate screen → raw mode off → show cursor), idempotent restore via an `AtomicBool`, and a panic hook that restores then calls the previous hook. Unit tests first with a recording fake `TerminalControl`: call order on open, on drop, restore-twice-is-once, panic-hook path.
- [X] T017 [US1] Implement `src/ui/mod.rs` part 1 (depends on T015): `Notice`, `NoticeKind` (`MissingTools`, `DamagedState`), `Dismiss` (`Never`, `OnNextNonQuitKey`) per `data-model.md` `Notice.kind`, `Notice.lines`, `Notice.dismiss`; `App` per `data-model.md` Main screen state (`notices`, `bindings`, `should_quit`); `EventSource` trait (`fn next(&mut self) -> io::Result<Event>`, R-05); `App::handle_event` per the "Event handling" paragraph of `data-model.md` (Ctrl+C or bound `q` sets `should_quit`; Resize → redraw only; mouse/focus/paste ignored; only `KeyEventKind::Press` acts). Unit tests first with a `VecDeque<Event>` source: `q`, `Ctrl+C`, `Q`, release events, resize, Quit works while a notice is present, Quit after exactly one event with no further reads (SC-002; the elapsed-time bound is in `tests/budgets.rs`, T014).
- [X] T018 [US1] Implement `src/ui/render.rs` (depends on T015, T017): `render(frame, &App)` per the Layout table of contracts/main-screen.md — list area with the hint `Add a project to begin` at row `floor((list_height-1)/2)` and column `floor((width-22)/2)`, notice area of wrapped lines (word-boundary wrap, `DamagedState` before `MissingTools`; zero rows when no notices), key summary as the last row at column 0; no colors or styles. Tests first with `TestBackend::assert_buffer_lines`: the 40×7 example, a second width/height (resize, US1 scenario 2), hint stays centered and `q Quit` stays on the last row.
- [X] T019 [US1] Implement the run loop in `src/ui/mod.rs` (depends on T016, T017, T018): `CrosstermEvents` (`ratatui::crossterm::event::read`, blocking, no timer, R-05), and `run(app, events, terminal)` that draws, reads one event, handles it, redraws until `should_quit`, then restores via the `TerminalSession` drop; an I/O error restores first and is returned. Unit test over `TestBackend` + scripted events: resize → redraw, `q` → loop ends with no further draw.
- [X] T020 [US1] Wire launch steps 4 and 7 in `src/launch.rs` and `src/main.rs` (depends on T010, T019): `TerminalProbe` trait (`stdin_is_tty`, `stdout_is_tty`; std implementation via `std::io::IsTerminal`) injected through `LaunchDeps`; step 4 after step 2 → `LaunchError::NotATerminal` with `data-model.md` `LaunchError.NotATerminal.stdin_is_tty` and `LaunchError.NotATerminal.stdout_is_tty`, before any terminal setup; after step 4, `run_launch` builds `App` (no notices yet) and `main` calls `ui::run` over the real terminal; Quit → exit 0; a terminal I/O error → `error::terminal_failure` text on stderr after restore, exit 1. Make T013 and T014 pass.

**Checkpoint**: US1 independently functional — `oxherd` shows the empty screen and quits with 0 (MVP).

---

## Phase 4: User Story 2 - Environment check at launch (Priority: P1)

**Goal**: Step 1 session-host probe (`tmux -V`, 2 s) stops launch before anything touches disk; step 6 detects `claude` and `antigravity` and shows missing-tool notices; tmux is only ever invoked as `-V` or `-L oxherd …`.

**Independent Test**: Run the binary and in-process launch with combinations of fake/absent `tmux`, `claude`, `antigravity` on a controlled `PATH`; assert stderr parts, exit codes, notice buffers, and a byte-identical state dir when the host is missing.

### Tests for User Story 2 ⚠️ (write first, must fail)

- [X] T021 [P] [US2] Add to `tests/launch_cli.rs` (created in T013) the step-1 cases from contracts/cli.md run through the built binary with piped stdio: tmux absent; tmux present with mode `0644` (not executable → not found); tmux with a bad interpreter (`SpawnFailed`, detail = OS error); tmux exits 1 with stderr (detail verbatim); tmux exits non-zero with empty stderr and stdout text (detail falls back to stdout); tmux slow (`exec sleep 30`, `TimedOut`, no detail; no elapsed-time assertion here); each asserts exit 1, empty stdout, the three lines in order with the contract texts (SC-009), and that the directory snapshot of `HOME` (including "no directory created") is identical before and after (SC-004). Add the invocation-rule test: with the logging fake tmux, after a launch that reaches step 4, every logged line equals `-V` or starts with `-L oxherd` (US2 scenario 5). Add to `tests/budgets.rs` the upper bound for the slow-tmux binary run: it returns in < 5 s (`Instant`, R-19).
- [X] T022 [P] [US2] Add to `tests/tui_e2e.rs`: 60×8 pane with `claude` present and `antigravity` absent → `wait_until` `capture-pane -p` equals the "60×8, Antigravity missing" example of contracts/main-screen.md.

### Implementation for User Story 2

- [X] T023 [P] [US2] Implement `src/process.rs` per R-12: `ProcessRunner` trait (`run(&self, program, args, timeout) -> Result<ProcessOutput, RunError>`), `ProcessOutput { status, stdout, stderr }`, `RunError { Spawn(io::Error), TimedOut }`, a `PollTimer` trait (`now()` monotonic, `sleep(Duration)`; std implementation over `Instant` / `thread::sleep`) injected into the std runner, and the std implementation (stdin null, stdout/stderr piped and drained on two threads, `try_wait` poll every 10 ms through the `PollTimer`, kill + wait on deadline, reader threads not joined on timeout). This is the only file with `Command::new`. Unit tests first with `/bin/sh` scripts: exit 0 with output, exit 3, signal exit, bad interpreter → `Spawn`; `exec sleep 30` with a fake `PollTimer` whose `sleep` records the call and advances virtual time without sleeping → `RunError::TimedOut`, the recorded virtual time reached the deadline, and the call returned only after kill + wait (no wall-clock assertion).
- [X] T024 [P] [US2] Implement `src/search_path.rs` per contracts/session-host-and-adapters.md "Executable lookup": `find_executable(name, path: Option<&OsStr>) -> Option<PathBuf>` skipping empty and relative entries, accepting the first candidate whose `fs::metadata` (symlinks followed) is a regular file and `rustix::fs::access(.., Access::EXEC_OK)` succeeds; never executes. Result feeds `data-model.md` `ToolPresence.found`. Unit tests first: executable, mode `0644`, directory with the name, symlink to executable, dangling symlink, relative entry skipped, empty entry skipped, `path = None`, first accepted entry wins.
- [X] T025 [P] [US2] Implement `src/adapters/claude_code.rs` (`ClaudeCode`: `display_name` `Claude Code`, `command` `claude`) and `src/adapters/antigravity.rs` (`Antigravity`: `Antigravity`, `antigravity`) per `data-model.md` `AgentTool.display_name`, `AgentTool.command` — each command name appears only in its own file.
- [X] T026 [US2] Implement `src/adapters/mod.rs` (depends on T024, T025): `AgentTool` trait per `data-model.md` `AgentTool.display_name`, `AgentTool.command`, `SUPPORTED_TOOLS` (Claude Code then Antigravity), `ToolPresence { display_name, command, found }` per `data-model.md` `ToolPresence.display_name`, `ToolPresence.command`, `ToolPresence.found`, `detect(tools, path) -> Vec<ToolPresence>` in `SUPPORTED_TOOLS` order (`data-model.md` `EnvironmentReport.tools`), and the `#[cfg(test)]` `FakeTool` with constructor arguments. Unit tests first: the six rows of the Detection matrix in contracts/session-host-and-adapters.md, using temp dirs and `FakeTool`.
- [X] T027 [US2] Implement `src/session_host.rs` (depends on T006, T023, T024): `pub const SOCKET_NAME: &str = "oxherd"`, a private helper building `["-L", "oxherd", …]` argument vectors for future server commands, `SessionHostStatus` (`Available { program }`, `Unavailable { reason, detail }`) per `data-model.md` `SessionHostStatus.Available.program`, `SessionHostStatus.Unavailable.reason`, `SessionHostStatus.Unavailable.detail`, `SessionHost::new(runner, timeout)` and `probe(path)` per the "Probe behavior" of contracts/session-host-and-adapters.md (lookup → `tmux -V` → map result; production timeout 2 s). This is the only file with the `"tmux"` literal. Unit tests first with a fake `ProcessRunner`: not found, spawn error, exit 0, exit 1 with stderr, exit by signal, timed out.
- [X] T028 [US2] Implement the `MissingTools` notice in `src/ui/mod.rs` (depends on T017, T026): `Notice::missing_tools(&[ToolPresence]) -> Option<Notice>` with `Notice.kind` `MissingTools` and `Notice.dismiss` `Never`, one-tool and neither-tool texts exactly as in contracts/main-screen.md "Notice texts", none when both are found. Unit tests first: the four detection outcomes produce exactly the contract strings.
- [X] T029 [US2] Add notice rendering tests to `src/ui/render.rs` (depends on T018, T028): snapshot tests with `assert_buffer_lines` for the 60×8 Antigravity-missing example, the Claude-Code-missing notice, the neither-tool notice wrapped at 60 columns, and "no notice → no extra rows"; fix `render` if a test shows a layout deviation from the contract.
- [X] T030 [US2] Wire steps 1 and 6 in `src/launch.rs` (depends on T027, T028): extend `LaunchDeps` with the `ProcessRunner` and tool list, run the session-host probe as the first step (before `prepare_dir`, so a failure touches nothing on disk), map `Unavailable` to `LaunchError::SessionHostUnavailable`, and after step 4 detect tools and queue the `MissingTools` notice into the `App` built for step 7 (`data-model.md` `EnvironmentReport.session_host`, `EnvironmentReport.tools`). Make T021 and T022 pass.

**Checkpoint**: US1 and US2 work — missing tmux fails safely, tool notices appear.

---

## Phase 5: User Story 3 - Only one manager controls the session set (Priority: P2)

**Goal**: Step 3 takes an exclusive non-blocking `flock` on `oxherd.lock`; a second instance exits 1 with "already running"; a leftover lock file never blocks.

**Independent Test**: Hold the lock from the test process with `File::try_lock`, run a second binary, assert exit 1 and the message; release/leave the file and assert launch gets past step 3.

### Tests for User Story 3 ⚠️ (write first, must fail)

- [X] T031 [P] [US3] Add to `tests/launch_cli.rs`: (a) lock held by the test (`File::try_lock` on `<state dir>/oxherd.lock`) → binary exits 1 with `error: another oxherd is already running for this user (lock <path>)`, `unchanged:`, `next:`, empty stdout, no `detail:`; `state.json` bytes unchanged/not created (step 3 does not read or write it); (b) lock file left on disk with no holder → exit 1 from step 4 (`oxherd needs an interactive terminal`), not from step 3 (US3 scenario 2); (c) `oxherd.lock` replaced by a directory → `GuardFailed` message with `detail:` = OS error and not the "already running" text (FR-012).
- [X] T032 [P] [US3] Add to `tests/tui_e2e.rs`: first instance running in pane A (`wait_until` its main screen shows); a second instance started in pane B against the same `HOME` exits 1 with the "already running" message (`wait_until` pane B's exit file exists), and pane A still shows the main screen unchanged (US3 scenario 1).

### Implementation for User Story 3

- [X] T033 [P] [US3] Implement `src/store/guard.rs` per contracts/state-store.md "Instance guard" and R-06: `InstanceGuard { file, path }` per `data-model.md` `InstanceGuard.file`, `InstanceGuard.path`; `InstanceGuard::acquire(&StateLocation) -> Result<InstanceGuard, LaunchError>` opening `oxherd.lock` read+write, create, no truncate, mode `0600`; `File::try_lock()` success → keep the handle; `TryLockError::WouldBlock` → `AlreadyRunning`; any other error or open failure → `GuardFailed`. The file is never removed. Unit tests first: second `acquire` on the same path while the first is alive → `AlreadyRunning`; after drop → succeeds; leftover file succeeds; directory at the path → `GuardFailed`; created with mode `0600`.
- [X] T034 [US3] Wire step 3 in `src/launch.rs` (depends on T033): acquire the guard right after step 2 (before the step 4 of T020) and keep it in `Launched` for the whole run (held until process end). Make T031 and T032 pass.

**Checkpoint**: US1–US3 work — one instance per state directory.

---

## Phase 6: User Story 4 - Safe, private saved-state location (Priority: P2)

**Goal**: Saved-state load/create (step 5) behind the interactive-terminal check (step 4, wired in T020): private `0700`/`0600` layout, atomic writes with interruption safety, damaged copies preserved with a one-time notice, newer versions left untouched, no listeners, no credentials.

**Independent Test**: Launch against empty / valid / damaged / newer state in temp dirs and assert files, modes, names, bytes, notices and exit codes; inject a stop after each write step and reload.

### Tests for User Story 4 ⚠️ (write first, must fail)

- [X] T035 [P] [US4] Create `tests/state_store.rs` through `launch::run_launch` in-process with a test terminal probe reporting "interactive" and `clock::FixedClock` in `LaunchDeps` (so every damaged-copy name is `state.json.damaged-` + `format_utc_timestamp` of the fixed time, known before launch): first launch creates the directory `0700` and `state.json` `0600` whose parsed content is exactly `{"version": 1}` (no credentials, US4 scenario 6); pre-existing `0755` directory is reduced to `0700` (scenario 5); valid state → no write (mtime/bytes unchanged); damaged inputs — zero bytes, `not json`, `[]`, `{}`, `{"version":"1"}`, `{"version":0}`, `{"version":-1}`, `state.json` is a directory — each renames to `state.json.damaged-<ts>` with the original bytes, writes default state, returns the `DamagedState` notice with the absolute path and verbatim error, and a second launch has no notice (scenario 3); an existing `…damaged-<ts>` forces `-2`, then `-3`, never overwritten; `{"version":2}` and `{"version":99,"x":1}` → `StateFromNewerVersion`, bytes and names unchanged, no damaged copy (scenario 4); leftover `state.json.tmp` is ignored on load and replaced by the next write; unknown fields in a version-1 file are accepted.
- [X] T036 [P] [US4] Add to `tests/launch_cli.rs`: with the fake tmux on `PATH` and piped stdio, launch stops at step 4 (the message case of T013) after steps 1–3 — directory `0700`, `oxherd.lock` `0600`, and no `state.json` read or created (FR-017a, US4 scenario 1); unusable state directory (`HOME` points at a file, `HOME` relative, `HOME` unset) → exit 1 with the `StateDirUnusable` / `StateDirUndetermined` contract texts and no panic (FR-017b).
- [X] T037 [P] [US4] Add to `tests/tui_e2e.rs`: (a) damaged `state.json` before launch → `wait_until` the pane shows the damaged-state notice with the preserved path, a non-Quit key press removes it, `q` still exits 0; a relaunch shows no notice; (b) Linux-only (`cfg(target_os = "linux")`) listener check of R-18: collect socket inodes from `/proc/<pid>/fd` and assert none is in `/proc/net/{tcp,tcp6,udp,udp6}` nor a listening (`0x00010000`) entry of `/proc/net/unix` (US4 scenario 6); (c) `state.json` exists with `"version": 1` before quit.

### Implementation for User Story 4

- [X] T038 [P] [US4] Implement `src/clock.rs` per R-09: `Clock` trait (`now() -> SystemTime`), `SystemClock`, public `FixedClock(SystemTime)` (not `#[cfg(test)]`: integration tests pass it through `LaunchDeps`, T035), and `format_utc_timestamp(SystemTime) -> String` returning `YYYYMMDDTHHMMSSZ` with the days-to-civil-date algorithm (no date crate). Unit tests first: epoch, a leap day (`2000-02-29`, `2024-02-29`), year boundary, `2026-12-14T09:08:07Z`.
- [X] T039 [P] [US4] Implement `src/store/atomic.rs` per contracts/state-store.md "Atomic write protocol" and R-07: `WriteStep` (`TempCreated`, `TempWritten`, `TempFlushed`, `Renamed`, `DirFlushed`, per `data-model.md` `WriteStep`) and `write_atomic(dir, name, bytes, hook: &mut dyn FnMut(WriteStep) -> io::Result<()>)` — remove leftover `<name>.tmp`, `create_new` mode `0600`, write, `sync_all`, rename, directory `sync_all` ignoring only `Unsupported`/`InvalidInput`; a hook error returns immediately with no cleanup. Unit tests first (SC-005): for a pre-existing valid `state.json`, stop after each of the five steps, then run the loader — previous state before `Renamed`, new state from `Renamed` on, never damaged (loader from T040; write the test, it compiles once T040 exists); leftover temp is replaced with mode `0600`.
- [X] T040 [US4] Implement `src/store/mod.rs` part 2 (depends on T038, T039): `SavedState { version }` per `data-model.md` `SavedState.version` (`CURRENT_VERSION = 1`, unknown fields ignored), `LoadOutcome` (`Missing`, `Valid`, `Damaged { error }`, `Newer { found }`) per `data-model.md` `LoadOutcome.Damaged.error`, `LoadOutcome.Newer.found`, classified exactly as the `data-model.md` `LoadOutcome` table and contracts/state-store.md "Load classification" (read `version` from a `serde_json::Value` first, R-08), `DamagedCopy` per `data-model.md` `DamagedCopy.path` and `DamagedCopy.error` with the free-name search `-2`, `-3`, … (R-09), and `load_or_create(&StateLocation, &dyn Clock) -> Result<LoadedState, LaunchError>` implementing the "Damaged handling" sequence (rename aside → `write_atomic` default → report the copy) and `Missing` → write default; `Newer` → `StateFromNewerVersion` (`data-model.md` `LaunchError.StateFromNewerVersion.found` from `LoadOutcome.Newer.found`, `LaunchError.StateFromNewerVersion.supported` = `CURRENT_VERSION`) without touching the file; any rename/write failure → `StateUnusable`. Default content is pretty-printed `{"version": 1}` plus a trailing newline. Make T035 pass at the store level.
- [X] T041 [US4] Add the `DamagedState` notice to `src/ui/mod.rs` (depends on T028, T040): `Notice::damaged_state(&DamagedCopy)` with `Notice.kind` `DamagedState`, `Notice.dismiss` `OnNextNonQuitKey`, first line `Saved state could not be read; defaults were loaded. Damaged copy kept at <absolute path>` and the verbatim error lines beneath (contracts/main-screen.md); `App::handle_event` removes `OnNextNonQuitKey` notices on any key press that is not Quit (`Ctrl+C` and `q` do not dismiss, they exit). Unit tests first: dismissal on an ordinary key, not on release/resize, `MissingTools` survives, order `DamagedState` then `MissingTools`.
- [X] T042 [P] [US4] Add a damaged-notice snapshot test to `src/ui/render.rs` (depends on T041): damaged + missing-tool notices together at 60 columns, wrapped, `DamagedState` above `MissingTools`, `q Quit` last row; fix `render` on deviation.
- [X] T043 [US4] Wire step 5 in `src/launch.rs` (depends on T034, T040, T041): extend `LaunchDeps` with the `Clock` (`main` passes `SystemClock`; tests pass `FixedClock`); step 5 `load_or_create` with that injected clock, between step 4 (T020, using the injected `TerminalProbe`) and step 6; queue the `DamagedState` notice before the `MissingTools` one. Add in-process tests for steps 5–7 (`run_launch` with an "interactive" probe, fake tmux, scripted events over `TestBackend`): the whole ordered sequence stops at the first failure and later steps do not run (FR-006). Make T035, T036 and T037 pass.

**Checkpoint**: All four stories work independently and together.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Whole-slice verification against quickstart.md and the constitution gates.

- [X] T044 Run the quickstart.md §3 smoke checks (3a–3d) against the release binary in a scratch `mktemp -d` environment and fix any drift between the observed output and contracts/cli.md / contracts/main-screen.md; delete the scratch directory and any tmux test server afterwards.
- [X] T045 Run the four mandatory gates from the repository root and fix every failure: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` (quickstart.md §1). Report any failing test with its output rather than skipping it.
- [X] T046 Verify tests leave no residue (constitution quality gate): after `cargo test --all-targets`, `ls "${TMPDIR:-/tmp}" | grep oxherd-test` shows nothing new, no tmux server named `oxherd-test-*` remains, and `tmux -L oxherd ls` was never used (the real `oxherd` socket does not exist because of this slice).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T001 → T002; T003, T004, T005 parallel after T002 (T005 needs `tempfile`).
- **Foundational (Phase 2)**: after Setup. T006, T007 parallel → T008 (needs T007) → T009 (needs T006, T008) → T010 → T011; T012 parallel with any of them. Blocks all stories.
- **US1 (Phase 3)**, **US2 (Phase 4)**, **US3 (Phase 5)**, **US4 (Phase 6)**: all need Phase 2. Because every story adds a step to `src/launch.rs` and extends `ui` and the shared test files, execute them in priority order US1 → US2 → US3 → US4 in a single stream; only the [P] tasks inside one phase are safe to run concurrently. Each story's *tests* are independent (they use their own fakes and temp dirs).
- **Polish (Phase 7)**: after all stories; T044 → T045 → T046.

### Within Each Story

- Test tasks first and failing; then leaf modules ([P]); then modules that depend on them; the `launch.rs` wiring task last (it turns the tests green).
- US4 cross-reference: T039's interruption test needs the loader of T040 — write the test in T039, expect it to compile only after T040.

### Dependency graph

```text
Setup ─▶ Foundational ─▶ US1 ─▶ US2 ─▶ US3 ─▶ US4 ─▶ Polish
                          (MVP)  │      (step 3)  (step 5)
                    (steps 4 + 7)│
                                 └─ steps 1 + 6; process, search_path, adapters, session_host
```

---

## Parallel Execution Examples

```text
# Setup after T002:
T003 clippy.toml   |  T004 .github/workflows/ci.yml  |  T005 tests/common/mod.rs

# Foundational start:
T006 src/error.rs  |  T007 LaunchEnv in src/launch.rs   (T012 tests/architecture.rs any time)

# US1 tests, then leaf modules:
T013 tests/tui_e2e.rs | T014 tests/budgets.rs
T015 src/ui/keys.rs   | T016 src/ui/terminal.rs

# US2 tests, then leaf modules:
T021 tests/launch_cli.rs | T022 tests/tui_e2e.rs
T023 src/process.rs | T024 src/search_path.rs | T025 src/adapters/{claude_code,antigravity}.rs

# US3:  T031 tests/launch_cli.rs | T032 tests/tui_e2e.rs | T033 src/store/guard.rs
# US4:  T035 tests/state_store.rs | T036 tests/launch_cli.rs | T037 tests/tui_e2e.rs
#       T038 src/clock.rs | T039 src/store/atomic.rs
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Setup → Foundational.
2. US1 (T013–T020): interactive-terminal check, empty screen, hint, `q Quit`, quit/restore, budgets.
3. **Stop and validate**: `cargo test --all-targets` green for US1 tests; run the binary in a throwaway tmux pane.

### Incremental Delivery

1. US1 → shell runs and quits.
2. US2 → environment check, missing-tool notices, tmux namespace rule.
3. US3 → single instance.
4. US4 → private atomic saved state, damaged/newer handling, no listeners.
5. Polish gates; hand the macOS CI result and the visual review to the operator (plan.md "Out of autonomous scope"): these are not tasks.

---

## Notes

- Coverage: FR-001–FR-005 (US1), FR-006–FR-010 (US2, wiring across stories per FR-006 order), FR-011–FR-012 (US3), FR-013–FR-017b (Foundational + US4; FR-017a step 4 wired in US1, T013/T020), FR-018 (T001, T012, T045), FR-019 (all tests); SC-001/002 (T014, T017), SC-003 (T013, T021, T031), SC-004 (T021), SC-005 (T039), SC-006 (T035, T037), SC-007 (T004, plus no platform-specific expectations in tests), SC-008 (T001, T045), SC-009 (T006, T021, T031, T036).
- Commit after each task or logical group. Do not create other branches.
