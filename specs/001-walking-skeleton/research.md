# Research: Walking Skeleton (001)

Phase 0 output for [plan.md](./plan.md). Each entry resolves one open technical choice in the
Technical Context. Crate versions were checked against crates.io on 2026-12-14 from the
`autonomous` container (`rustc 1.100.1`, `tmux 3.3a`).

Every new crate dependency is justified here, as constitution Principle VI requires. The final
runtime dependency set is **four crates**: `ratatui`, `serde`, `serde_json`, and `rustix`. The
only dev-dependency is `tempfile`.

---

## R-01 Toolchain, edition, crate layout

- **Decision**: Rust `1.100.1` pinned in `mise.toml` (already present). `Cargo.toml` pins
  `edition = "2024"` and `rust-version = "1.100"`. One package named `oxherd` at the repository
  root with a library target (`src/lib.rs`) and a binary target (`src/main.rs`). `Cargo.lock` is
  committed (binary crate).
- **Rationale**: Edition 2024 is the current stable edition. A library target lets integration
  tests drive the launch sequence and the UI loop in-process with injected dependencies, while the
  binary stays a thin shell. Edition 2024 makes `std::env::set_var` `unsafe`, so the design never
  mutates the process environment: the environment is captured once in `main` into a plain
  `LaunchEnv` value and passed down (tests build `LaunchEnv` directly, or set env on a child
  `Command`).
- **Alternatives considered**: Cargo workspace with several crates (rejected: one binary with a
  handful of modules does not need it; YAGNI). `rust-toolchain.toml` (rejected: constitution VII
  names `mise.toml` as the pin).

## R-02 Terminal UI library

- **Decision**: `ratatui = { version = "0.30", default-features = false, features = ["crossterm"] }`
  and use its re-export `ratatui::crossterm` for raw mode, alternate screen, cursor, and events.
  No direct `crossterm` dependency.
- **Rationale**: The constitution's stack names ratatui. It ships `TestBackend`, an in-memory
  backend whose `assert_buffer_lines` compares the full rendered screen against expected lines,
  which satisfies "rendering verified against an in-memory backend with snapshot assertions"
  (Principle II). Using the re-export guarantees the crossterm version matches the one ratatui was
  built against. Disabling default features drops the calendar widget (and its `time`
  dependency), macros, and layout cache that this slice does not use.
- **Alternatives considered**: Direct crossterm only (rejected: no layout engine, no test
  backend). `cursive` (rejected: own event loop, harder to test without a terminal). `termion`
  (rejected: ratatui's default and best-tested backend is crossterm).

## R-03 Snapshot assertions

- **Decision**: Hand-written expected screens with `TestBackend::assert_buffer_lines([...])`.
  No `insta`.
- **Rationale**: Expected lines are written from the UI contract before the code exists, so the
  test fails first and passes after (Principle II). `insta` creates snapshots from the current
  output and needs a review/accept step (`cargo insta review`) that an unattended agent would
  rubber-stamp; that weakens the gate.
- **Alternatives considered**: `insta` with `INSTA_UPDATE=always` (rejected: accepts whatever the
  code renders).

## R-04 Terminal setup, restore, and panic safety

- **Decision**: A `TerminalSession` RAII guard in `src/ui/terminal.rs`. On enter: enable raw mode,
  enter the alternate screen, hide the cursor. On drop and from a panic hook (installed before
  entering, chaining the previous hook): leave the alternate screen, disable raw mode, show the
  cursor. Restore is idempotent (an `AtomicBool` "active" flag) so drop-after-panic-hook is
  harmless. The terminal operations sit behind a small `TerminalControl` trait so a fake records
  the call order in unit tests. The release profile keeps `panic = "unwind"` (the default) so
  drops run.
- **Rationale**: FR-004 requires restoring three things (alternate screen, raw mode, cursor).
  `ratatui::init()`/`ratatui::restore()` exist, but making the three steps explicit and testable
  through a fake is cheaper than verifying exactly what the helper restores across versions.
- **Alternatives considered**: `ratatui::init`/`restore` (rejected for testability, see above).
  `panic = "abort"` (rejected: skips drop-based cleanup).
- **Out of scope**: Restore after an external kill signal (spec edge case).

## R-05 Event loop and key handling

- **Decision**: An `EventSource` trait with `fn next(&mut self) -> io::Result<Event>`. Production
  implementation calls `crossterm::event::read()`, which blocks until input arrives (no timer, no
  polling). Tests feed a `VecDeque<Event>`. The loop redraws after every event, including
  `Event::Resize`. Only `KeyEventKind::Press` events are actions. Quit: `KeyCode::Char('q')` with
  `KeyModifiers::NONE`. Fixed quit: `KeyCode::Char('c')` with `KeyModifiers::CONTROL` (raw mode
  delivers `Ctrl+C` as a key, not `SIGINT`). `q` with Shift (`Q`) is not Quit.
- **Rationale**: Blocking reads keep idle CPU near zero (NFR budget < 2% of one core). Feeding
  events directly makes key handling testable without a terminal (Principle II). Plain `q` and
  `Ctrl+C` are delivered identically by the default terminals of Linux and macOS (FR-005).
- **Alternatives considered**: `event::poll` with a tick (rejected: wakes the CPU for nothing in
  this slice; later slices that need periodic status refresh add a tick behind the clock trait).

## R-06 Instance guard

- **Decision**: `std::fs::File::try_lock()` (exclusive, non-blocking; stable since Rust 1.89) on
  `<state_dir>/oxherd.lock`, opened with `create(true).read(true).write(true).truncate(false)` and
  mode `0600`. `TryLockError::WouldBlock` maps to `LaunchError::AlreadyRunning`; any other error
  (open failure, `TryLockError::Error`) maps to `LaunchError::GuardFailed` with the OS error
  verbatim. The `InstanceGuard` value owns the `File` for the process lifetime. The lock file is
  never deleted.
- **Rationale**: std uses `flock(2)` on Linux and macOS. The kernel drops the lock when the last
  descriptor closes, which happens on any process end, including crash or `SIGKILL` (FR-012). A
  leftover file without a holder never blocks. No new dependency.
- **Alternatives considered**: `fs4` / `fd-lock` crates (rejected: std now covers it). PID file
  with liveness check (rejected: stale-PID and PID-reuse races; the spec forbids "presence means
  running").
- **Test note**: a test can hold the lock in-process with `File::try_lock` on the same path; a
  child `oxherd` process then sees `WouldBlock`, because `flock` locks belong to the open file
  description.

## R-07 Atomic state write and interruption injection

- **Decision**: `store::atomic::write_atomic(dir, name, bytes, hook)` performs, in order:
  1. remove a leftover `<name>.tmp` if present, then create `<name>.tmp` with
     `create_new(true)` and mode `0600` → hook(`TempCreated`)
  2. write all bytes → hook(`TempWritten`)
  3. `File::sync_all()` → hook(`TempFlushed`)
  4. `rename(<name>.tmp, <name>)` → hook(`Renamed`)
  5. open the directory and `sync_all()` → hook(`DirFlushed`)

  The hook is `&mut dyn FnMut(WriteStep) -> io::Result<()>`. Production passes a no-op. A test
  hook returns an error at a chosen step; the writer then returns at once **without cleanup**,
  which reproduces the on-disk state of a crash at that step. The test then runs the loader.
  Expected: before `Renamed` the loader returns the previous state; from `Renamed` on it returns
  the new state; in no case is the state damaged.
- **Directory flush on macOS**: std's `sync_all` uses `fcntl(F_FULLFSYNC)` on macOS. Its behavior
  on a directory descriptor depends on the file system. To stay safe, a directory-flush error of
  kind `Unsupported` or `InvalidInput` (`ENOTSUP`/`EINVAL`) is treated as "not supported here" and
  ignored; any other error is returned. This is an explicit assumption; the rename itself is
  already atomic.
- **Rationale**: This is the sequence the constitution (III) and FR-014 prescribe. A fixed temp
  name is safe because the instance guard guarantees one writer. Removing the leftover first
  guarantees the new temp file gets mode `0600` (an existing file keeps its old mode).
- **Alternatives considered**: `tempfile::NamedTempFile::persist` (rejected: random names leave
  undetectable leftovers, and the step hook would need to wrap a foreign API). `atomicwrites`
  crate (rejected: no step injection; extra dependency).

## R-08 Saved-state format

- **Decision**: JSON file `state.json`, written with `serde_json::to_vec_pretty` plus a trailing
  newline. This slice's content is exactly `{"version": 1}`. Loading:
  1. read bytes; `NotFound` → `Missing` (first launch); other read error → `Damaged(err)`
  2. empty → `Damaged`
  3. parse as `serde_json::Value`; failure or not an object → `Damaged`
  4. `version` absent, not an unsigned integer, or `0` → `Damaged`
  5. `version > 1` → `Newer { found }` (file untouched, launch fails)
  6. `version == 1` → deserialize `SavedState`; failure → `Damaged`. Unknown fields are ignored.
- **Rationale**: Later slices add projects, sessions, and settings; serde gives typed structs and
  versioned migration at low cost. Reading the version from a `Value` first lets a newer file be
  recognized even when its shape is unknown. `serde` (with `derive`) and `serde_json` are the de
  facto standard.
- **Alternatives considered**: TOML (rejected: a second format crate gains nothing; the file is
  internal). Binary formats (rejected: not inspectable when debugging damaged copies).
  Hand-rolled parser (rejected: would have to grow with every later slice).

## R-09 Damaged-copy naming and the UTC clock

- **Decision**: A `Clock` trait (`fn now(&self) -> SystemTime`) is injected through `LaunchDeps`
  (`main` passes `SystemClock`; tests pass the public `FixedClock`). The timestamp
  `YYYYMMDDTHHMMSSZ` is computed from seconds since the Unix epoch with the standard
  days-to-civil-date algorithm (about 20 lines, unit-tested against known dates including leap
  years and 2000-02-29). Target name: `state.json.damaged-<ts>`; if it exists, try `-2`, `-3`, …
  until a free name is found, then `rename`. The check-then-rename is race-free in practice
  because the instance guard is held.
- **Rationale**: Deterministic tests (fixed clock) per Principle II; no date crate for one format.
- **Alternatives considered**: `time` / `chrono` / `jiff` (rejected: a dependency for one
  timestamp). `renameat2(RENAME_NOREPLACE)` (rejected: Linux-only; macOS uses `renamex_np`; two
  `cfg` paths for a race the guard already excludes).

## R-10 State directory resolution

- **Decision**: Own resolution in `src/platform.rs`, the single platform module. A pure function
  `state_dir_for(os: Os, env: &LaunchEnv) -> Result<PathBuf, StateDirError>` handles both
  platforms; `Os::current()` is chosen by `cfg(target_os)`. Linux: `XDG_STATE_HOME` if set,
  non-empty, and absolute, then `/oxherd`; otherwise `$HOME/.local/state/oxherd`. macOS:
  `$HOME/Library/Application Support/oxherd`. `HOME` unset, empty, or relative → error "cannot
  determine the per-user state directory". Other targets fail to compile with
  `compile_error!("oxherd supports Linux and macOS only")`.
- **Preparation**: create missing parents with default permissions (`create_dir_all` on the
  parent), create the `oxherd` directory, then `set_permissions` so its mode is exactly `0700` when
  newly created; for an existing directory, clear group/other bits (`mode & !0o077`). Verify it is
  a directory and writable with `rustix::fs::access(dir, WRITE_OK | EXEC_OK)`. Any failure →
  `LaunchError::StateDirUnusable { path, source }` (FR-017b).
- **Rationale**: Both `Os` branches run as unit tests on Linux (constitution: platform-neutral
  logic covered by unit tests). Only `HOME`/`XDG_STATE_HOME` are consulted, so tests redirect the
  location with a temp directory (FR-019).
- **Alternatives considered**: `dirs` / `directories` crates (rejected: `dirs::state_dir()` is
  `None` on macOS, and both fall back to `getpwuid` when `HOME` is missing, which makes test
  redirection leaky).

## R-11 Executable lookup on `PATH`

- **Decision**: `src/search_path.rs`: split `PATH` with `std::env::split_paths`, skip empty and
  relative entries, and for each candidate `dir/name` accept the first where `fs::metadata`
  (follows symlinks) is a regular file and `rustix::fs::access(path, Access::EXEC_OK)` succeeds.
  Used for `tmux`, `claude`, and `antigravity`. Agent tools are never executed.
- **Rationale**: `access(X_OK)` answers "executable by the current user" exactly (owner, group,
  other bits against the real IDs), which a mode-bit check cannot. `rustix` exposes it as a safe
  function, so `unsafe` stays forbidden.
- **Dependency**: `rustix = { version = "1", features = ["fs"] }`. Justification: one safe syscall
  wrapper; it is already in the dependency graph of `tempfile`.
- **Alternatives considered**: `which` crate (rejected: larger API than needed, and its rules for
  relative `PATH` entries differ from ours). Mode bits `& 0o111` (rejected: wrong for files owned
  by another user). `libc::access` (rejected: needs `unsafe`).
- **Assumption**: Relative `PATH` entries (including empty entries, which POSIX treats as `.`) are
  skipped. This is the conservative choice: a file in the current directory never counts as an
  installed tool.

## R-12 Running the `tmux -V` probe with a timeout

- **Decision**: `src/process.rs` holds the only `std::process::Command::new` in the crate, behind
  a `ProcessRunner` trait: `fn run(&self, program: &Path, args: &[&OsStr], timeout: Duration) ->
  Result<ProcessOutput, RunError>`. The std implementation spawns with stdin null and
  stdout/stderr piped, drains both pipes on two reader threads, and polls `Child::try_wait()` every
  10 ms until exit or deadline. The poll clock and sleep come from an injected `PollTimer` trait
  (`now()`, `sleep(Duration)`; std implementation over `Instant` / `thread::sleep`), so unit tests
  drive the deadline with a fake timer that advances virtual time and never assert elapsed time.
  On deadline it calls `Child::kill()` and `wait()`, returns `RunError::TimedOut`, and does not
  join the reader threads (they end when the pipe closes).
  `SessionHost::probe()` uses a 2-second timeout; the timeout is a constructor parameter so tests
  can use a short one.
- **Rationale**: std only; the poll loop is bounded and runs only during launch. Not joining the
  readers avoids a hang when a killed child left a grandchild holding the pipe. Test fakes use
  `exec sleep 30` so `kill` reaches the sleeping process itself.
- **Alternatives considered**: `wait-timeout` crate (rejected: extra dependency for one call
  site). Thread + channel around `wait_with_output` (rejected: consumes the `Child`, so it cannot be
  killed on timeout).

## R-13 Session host gateway and the private namespace

- **Decision**: `src/session_host.rs` is the only module that names `tmux`. It exports
  `SOCKET_NAME = "oxherd"` and a private helper that builds the argument vector for every future
  server command as `["-L", "oxherd", ...]`. In this slice the only call is the probe `tmux -V`,
  which needs no server and starts none.
- **Verification**: (a) Binary-level test with a fake `tmux` on `PATH` that appends `"$@"` to a log
  file: every recorded invocation is exactly `-V` or starts with `-L oxherd`. (b) Architecture
  test (`tests/architecture.rs`) reads `src/**/*.rs` and asserts that `Command::new` appears only in
  `src/process.rs` and the string literal `"tmux"` appears only in `src/session_host.rs`.
- **Rationale**: FR-008 and constitution III ("only the session host gateway talks to tmux").

## R-14 Agent tool adapters (identity only in this slice)

- **Decision**: `src/adapters/mod.rs` defines `trait AgentTool { fn display_name(&self) ->
  &'static str; fn command(&self) -> &'static str; }` with `ClaudeCode` (`"Claude Code"`,
  `"claude"`) and `Antigravity` (`"Antigravity"`, `"antigravity"`). `SUPPORTED_TOOLS` lists both.
  `detect(tools, path) -> Vec<ToolPresence>` uses R-11. A `FakeTool` adapter with configurable name
  and command lives under `#[cfg(test)]` and is the default in detection unit tests.
- **Rationale**: Constitution V puts each tool's knowledge in one adapter behind one trait. This
  slice needs only the identity (name and command); launch, readiness, and status classification
  are added to the trait by the slices that use them (YAGNI, Principle VI).

## R-15 Error model and message format

- **Decision**: One `LaunchError` enum (no `thiserror`); a method `user_message(&self) ->
  UserMessage { failed, unchanged, next, detail: Option<String> }` produces the three parts.
  `main` writes it to stderr in the fixed format defined in
  [contracts/cli.md](./contracts/cli.md) and exits 1. The UI's notices use the same three-part
  idea in one line.
- **Rationale**: SC-009 requires three parts in every launch-time message; a fixed labeled format
  makes that mechanically checkable. A hand-written `Display`/`Error` impl for one enum is a few
  lines, so the derive crate is not justified.
- **Alternatives considered**: `anyhow` (rejected: untyped; the constitution requires typed
  errors). `thiserror` (rejected: small benefit for one enum).

## R-16 Lints and safety settings

- **Decision**: In `Cargo.toml`: `[lints.rust] unsafe_code = "forbid"`; `[lints.clippy]
  unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`. `clippy.toml`:
  `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`, `allow-panic-in-tests = true`.
  Integration-test crates under `tests/` start with
  `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` because their helpers are
  not `#[test]` functions.
- **Rationale**: Enforces constitution VII mechanically through the mandatory clippy gate. No
  `unsafe` is needed anywhere in this design.

## R-17 Test strategy and fakes

- **Fake executables**: Tests write `#!/bin/sh` scripts into a per-test temp `bin/` directory and
  run the code under test with `PATH=<that dir>` only. Fake `tmux` variants: ok (records args,
  prints `tmux 3.4`, exit 0), failing (prints to stderr, exit 1), slow (`exec sleep 30`),
  non-executable (mode `0644`). Fake `claude` / `antigravity`: `exit 0` (never run by the code).
- **Environment isolation**: `HOME` and `XDG_STATE_HOME` point into a `tempfile::TempDir`, removed
  on drop even when a test fails. Library-level tests build `LaunchEnv` directly; binary-level
  tests set env on the child `Command` with `env_clear()` first.
- **Binary tests**: `env!("CARGO_BIN_EXE_oxherd")` with stdin/stdout piped, so step 4 (interactive
  terminal) fails deterministically after steps 1–3. This covers every exit-1 path through step 4
  without a terminal.
- **Steps 5–7**: tested in-process via `launch::run_launch(&env, &deps)` with an injected
  `TerminalProbe` that reports "interactive", then `ui::App` driven by a scripted `EventSource`
  over `TestBackend`.
- **End-to-end with a real pseudo-terminal**: a throwaway tmux server per test
  (`tmux -L oxherd-test-<pid>-<n> -f /dev/null`, with `TMUX_TMPDIR` set to the test's temp dir so
  the socket lives there). The test server's socket name is never `oxherd`, so it cannot touch a
  real oxherd namespace on the host. A `Drop` guard runs `kill-server`. The pane runs
  `oxherd; echo "exit=$?" > <tmp>/exit` with `PATH`, `HOME`, `XDG_STATE_HOME` set. The test uses
  `capture-pane -p` to see the screen, `send-keys q` to quit, and
  `display -p '#{alternate_on} #{cursor_flag}'` to confirm the terminal was restored. Inside the
  pane, `oxherd` probes `tmux -V` through the per-test `PATH` (a symlink to the real `tmux`, or the
  fake), and starts no server.
- **Rationale**: Satisfies FR-019 and Principles I and II: no person, no real agent tool, no
  network, no residue.

## R-18 Verifying "no network listener"

- **Decision**: (a) Architecture test: no `std::net`, `TcpListener`, `UdpSocket`, or `UnixListener`
  in `src/`, and `Cargo.toml` declares no networking crate. (b) Linux-only e2e test
  (`cfg(target_os = "linux")`): while `oxherd` runs in the tmux pane, collect the socket inodes
  from `/proc/<pid>/fd`. Assert none appears in `/proc/net/{tcp,tcp6,udp,udp6}`, and that no
  matching entry in `/proc/net/unix` has the listening flag (`__SO_ACCEPTCON`, `0x00010000`).
- **Rationale**: crossterm's signal wake-up may use a Unix socket pair. That is a socket but not a
  listener, so a naive "no sockets" assertion would be wrong. macOS is covered by (a) and by the
  same code path.
- **Credentials**: the state-content test asserts the file parses to exactly `{"version": 1}`.

## R-19 Performance budgets

| Budget (source) | Applies here | Check |
|---|---|---|
| Interactive within 1 s (SC-001, NFR) | Yes | e2e: time from pane spawn until `capture-pane` shows the hint ≤ 1 s, polled every 20 ms |
| Key feedback / quit within 100 ms (SC-002) | Yes | `tests/budgets.rs`, in-process through the public `oxherd::ui` API: feeding `q` sets Quit with elapsed < 100 ms (`Instant`); e2e: after `send-keys q`, the exit file appears within 1 s (loose bound, tmux adds latency). The functional unit test in `src/ui/mod.rs` asserts only "Quit after exactly one event, no further reads" |
| Probe timeout (R-12) | Yes | `tests/budgets.rs`: the binary with the slow fake `tmux` (`exec sleep 30`) returns in < 5 s; the functional test in `tests/launch_cli.rs` asserts only the `TimedOut` message |
| Idle CPU < 2% of one core (NFR) | Yes | Linux e2e: `utime+stime` from `/proc/<pid>/stat` over a 2 s idle window < 2% of elapsed ticks |
| Flat memory over days (NFR) | Not measurable in a run | Documented: no timers, no growing buffers; blocking read loop |
| Status within 2 s, attach/detach 500 ms | No (later slices) | — |

- **Note on Principle II**: functional tests never depend on timing. The budget tests above
  measure time because the constitution requires an automated check for budgets that can be
  measured in the container. They use the budget as an upper bound, not as a sleep-based
  synchronization, and they sit in their own test file `tests/budgets.rs`. No other test file
  asserts a duration. E2E tests synchronize with `tests/common` `wait_until`, which re-checks a
  predicate every 20 ms; its 10 s deadline is only a liveness guard that fails a hung test.

## R-20 CI matrix (open question Q-10)

- **Decision**: `.github/workflows/ci.yml` with a matrix `ubuntu-latest`, `macos-latest`. Steps:
  checkout, install the toolchain from `mise.toml` with `jdx/mise-action`, install tmux (`apt` on
  Ubuntu, `brew` on macOS), then run the four mandatory gates (`cargo fmt --check`,
  `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`,
  `cargo build --release`). No minimum OS version is enforced in code.
- **Rationale**: Constitution: macOS verification runs in CI, never as a task in a run. The
  workflow file is created by a task; observing its macOS result is listed in the plan under
  "Out of autonomous scope".

## R-21 User-visible text decisions

- **Decision**: Notices render tool commands without backticks, because a terminal shows them
  literally: `Antigravity (antigravity) not found: sessions using Antigravity cannot be created;
  install it and restart oxherd`. Exact strings are fixed in
  [contracts/main-screen.md](./contracts/main-screen.md).
- **Rationale**: The backticks in the spec's example are Markdown formatting, not screen text.

## R-22 Command-line arguments

- **Decision**: This slice parses no arguments; any arguments are ignored. No `clap`.
- **Rationale**: The spec defines no flags (YAGNI). Rejecting unknown arguments was considered and
  rejected for now: it adds an error path and message that no requirement asks for. The slice that
  introduces the first flag adds parsing.
