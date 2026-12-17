# Implementation Plan: Local Activity Log

**Branch**: `feature/014-activity-log` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/014-activity-log/spec.md` (breakdown
`specs/autonomous/breakdown/005-observability/001-activity-log.md`, id 001)

## Summary

The manager writes a local, size-bounded, owner-only activity log of its own actions. The log is
`activity.log` in the per-user state directory, in JSON Lines. It records:

- sessions created, stopped, and deleted;
- workspaces created and removed;
- prompts sent (never their text);
- displayed status changes;
- errors.

A developer can then find out afterwards which session or workspace the manager touched, and why
a branch is left over. The log never contains prompt text or agent output.

The technical approach ([research.md](./research.md)) has these parts:

1. **New module `src/activity/`** (R-01):
   - `mod.rs`: the closed `Entry` enum, the `ActivityLog` trait, `MemoryLog`, and `NoActivityLog`.
   - `encode.rs`: a pure JSON-line encoder with fixed field order, the extra escapes of FR-011,
     and the 4,096-byte cut of FR-012.
   - `file.rs`: `FileLog`, which opens the file for each entry, enforces mode `0600`, starts a new
     line after a partial one, and trims to 75% through the existing `store::write_atomic`.
2. **Never-failing interface** (R-02): `record(&mut self, at: SystemTime, entry: &Entry)` returns
   `()`, so a log failure cannot change, delay, or fail an action (FR-018). The log is injected as
   `Services.activity`, and `LaunchDeps.activity` builds it, like the existing `sink`.
3. **Privacy by construction** (R-03, R-09):
   - No `Entry` variant can hold a `PromptText`, a screen, a preview, or a host failure.
   - A failed prompt delivery is `Entry::PromptFailed` with a fixed `PromptFailure` reason. It has
     no message field.
   - A new architecture guard keeps those types out of `src/activity/`.
4. **Hook points in `src/ui/mod.rs`** (R-06, R-08, R-14): about 30 branches of the existing create,
   stop, delete, automatic-removal, Unassigned, prompt, and tick flows record an entry after their
   action took effect ([contracts/activity-log-recording.md](./contracts/activity-log-recording.md)).
   Error messages reuse the lines already shown to the user. A per-part removal error holds git's
   or the OS's text verbatim.
5. **Status changes at one point** (R-07): `apply_tick` logs each displayed change whose stored
   value differs. It skips the first classification of a session found alive at launch
   (`TickChanges.baseline`), as FR-004 requires.
6. **RFC 3339 times** (R-13): `clock::format_rfc3339_millis` reuses the existing `civil_from_days`.

The feature adds no crate, no setting, no key, no view, and no saved-state field. `state.json`
keeps its format version.

These assumptions were taken in planning. Each is the conservative or most defensible option,
and the rejected alternatives are in research.md:

- **A-P1** (R-06): `session_stopped` is written when a user-requested stop finishes, not when the
  hang-up is sent. A failed stop writes an `error` entry instead.
  - *Rejected*: logging at the hang-up, which would claim stops that then fail.
- **A-P2** (R-06): For an isolated session, `workspace_created` is written just before
  `session_created`, after the record committed, with the time the workspace was made. A workspace
  left in place because the agent may still run (`agent_may_run`) gets a `workspace_created` entry,
  so the leftover folder is explained.
- **A-P3** (spec US1 scenario 5): `session_deleted` carries `branch` and `path` next to
  `workspace`, because the acceptance scenario asks for them with a kept workspace. This extends the
  field list in the spec's Key Entities by two optional fields.
- **A-P4** (R-08): The `message` of an action error is the lines the manager showed, joined with
  `\n`. These lines contain the underlying text verbatim.
  - *Rejected*: threading raw details out of `StartError`.
- **A-P5** (R-08): Name validation, the session limit, save-status warnings, poll host-query and
  screen-capture warnings, and host-lost are not logged. They are conditions or refused input, not
  failed actions (A-7).
- **A-P6** (R-14): Stop and Delete of an Unassigned session are logged without a `project` field,
  because such a session has none. Unassigned rows get no `status_changed`.
  - *Rejected*: not logging them, which contradicts FR-001 "whatever flow triggered them".
- **A-P7** (R-12): `LogLimit::new` raises an injected limit below 8,192 bytes to 8,192, so the
  newest entry always fits after a trim.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`.

**Primary Dependencies**: no new or changed crates (Constitution VI).

- Existing crates: `ratatui 0.30`, `serde 1`, `serde_json 1` (used only in tests of the encoder to
  parse lines back), and `rustix 1`. The dev dependency `tempfile 3` is unchanged.
- File work uses `std::fs`, `std::os::unix::fs::{OpenOptionsExt, PermissionsExt, FileExt}`, and
  the existing `store::write_atomic`.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux or git command.

**Storage**:

- New file `<state dir>/activity.log`, JSON Lines, mode `0600`, at most 1,048,576 bytes. A trim
  uses the temp file `activity.log.tmp`.
- `state.json` is unchanged: same format version, and no field added.

**Testing**: `cargo test --all-targets`. The full map is in [quickstart.md](./quickstart.md) §2.

Unit tests:

- `src/activity/encode.rs`: field order per kind, the escape table, a serde_json round trip,
  truncation, and the 4,096-byte bound.
- `src/activity/file.rs`:
  - mode `0600`, and narrowing of a wider mode;
  - a newline after a partial line;
  - the size bound across ten limits of entries;
  - trimming of an oversized file;
  - an interrupted trim, stopped by a hook after each `WriteStep`;
  - an unwritable path, a deleted file, and non-UTF-8 lines.
- `src/activity/mod.rs`: `MemoryLog` and `NoActivityLog`.
- `src/clock.rs`: `rfc3339_millis_*` tables (epoch, leap days, millisecond rounding down, before
  the epoch).
- `src/ui/mod.rs`: `activity_*` rig tests with `MemoryLog` and `FixedClock` for every hook point
  (C1 to C6, S1 to S5, D1 to D7, W1, W2, U1 to U4, P1 to P9, T1 to T4).

Integration tests:

- New `tests/activity_log.rs` (real tmux on a private socket, temp git repositories, `TempEnv`):
  - Scenario A: create, stop, and delete in order;
  - Scenario B: markers;
  - Scenario C.2: the failed branch deletion;
  - Scenario E.3: an unwritable log;
  - an idle manager writes nothing;
  - the file is in the state directory.
- `tests/architecture.rs`: two new guards.
  - `activity_never_names_prompt_or_screen_types`: no `PromptText`, `Screen`, `Preview`, or
    `HostFailure` in production `src/activity/`.
  - `activity_log_named_only_in_activity`: the `"activity.log"` literal appears in production
    code only in `src/activity/file.rs`.

**Changed checks**: no existing assertion changes. These constructors gain the field
`activity: Box::new(NoActivityLog)`:

- `Services` in `src/ui/testing.rs`, `src/ui/mod.rs::services_for`, and `tests/budgets.rs`;
- `LaunchDeps` in the `src/launch.rs` test helpers.

`tests/common/mod.rs` uses `..LaunchDeps::default()` and `..services`, so it gets the production
`FileLog` in its temporary state directory with no edit. The calls of `apply_tick` inside
`src/ui/mod.rs` pass the new `baseline` argument.

**Target Platform**: Linux (the `autonomous` container) and macOS (the CI `macos-latest`
runner). The only platform-specific part, the state directory, already exists behind `cfg` in
`src/platform.rs`. The new code uses Unix APIs that are common to both platforms.

**Project Type**: a single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- **Idle CPU under 2% and memory flat**: an idle manager records nothing (FR-019), and `FileLog`
  holds no buffer. A trim reads at most `keep` bytes (786,432) and runs once per about 256 KiB of
  entries.
- **Key feedback within 100 ms and attach within 500 ms**: one entry costs about 5 syscalls (open,
  fstat, pread, write, close), which is microseconds. A trim adds at most one fsync of a file under
  1 MiB.
- **Status change visible within 2 s**: the entry is written in the same tick as the change and
  does not delay its display.
- The existing `tests/budgets.rs` checks are the automated measure, and they run with a real
  `FileLog` in a temporary state directory where they use `run_launch`.

**Constraints**:

- No prompt text or agent output in the log (Constitution VI, FR-006 to FR-008). This is enforced
  by the types and by a guard.
- No network (`no_network_code_in_src`).
- The log never fails an action (FR-018). Only `src/ui/mod.rs` records entries.
- No `unsafe`, and no `unwrap`, `expect`, or `panic` in library code.
- No `remove_file` outside `src/store/`, because the trim reuses `write_atomic`.

**Scale/Scope**: up to 10 sessions (`Services.limit`). The change spans:

- 3 new source files (`src/activity/`);
- 5 changed source files: `src/lib.rs`, `src/clock.rs`, `src/launch.rs`, `src/ui/mod.rs`, and
  `src/ui/testing.rs`;
- 1 new test file, and 2 changed test files (`tests/architecture.rs` and `tests/budgets.rs`).

## Constitution Check

*GATE: checked before Phase 0 research and re-checked after Phase 1 design. Result: PASS on both
passes, with one recorded deviation from Principle II (Complexity Tracking, first row).*

### I. Autonomous-Executable Work

- [x] Every check runs in the container without a person. It uses fake tools, the scripted host,
  temp git repositories, temp state directories, and `FixedClock`.
- [x] Every FR and SC maps to an automated check whose result is an exit code (quickstart §2).
- [x] There is no real TTY, authenticated tool, network, credential, or GUI in any test.
- [x] There is no new toolchain or system dependency, so `.autonomous.toml` is unchanged.
- [x] Open points are settled by the recorded assumptions A-P1 to A-P7. Nothing blocks a task.
- [x] No work needs a human. The "Out of autonomous scope" section below says so explicitly.

### II. Test-First, Deterministic Verification

- [x] Each behavior that adds an entry, a format, or a file rule has a test that fails before the
  change. Today the log file does not exist, `Services` has no log, and the encoder and the
  formatter are missing. The guard and absence tests that pass when written are a recorded
  deviation (Complexity Tracking, first row).
- [x] Time comes from the injected `Clock` (`FixedClock` in tests), and the size limit is
  injected (`FileLog::with_limit`). There is no sleep or wall-clock assertion.
- [x] No UI change. The rig tests drive keys and ticks directly, and the screen snapshots are
  unchanged.
- [x] Status detection is unchanged. `status_changed` tests reuse the existing scripted screens
  and samples.
- [x] Real-tmux tests use the existing private socket, `TempEnv`, and temporary repositories, all
  removed on drop.

### III. Sessions Outlive the Manager

- [x] Logging never touches tmux and runs no command. A log failure cannot crash the manager,
  because `record` returns `()`.
- [x] The trim rewrite uses `store::write_atomic`, so an interrupted trim leaves the previous log
  readable. `state.json` handling is unchanged.
- [x] Only the session host gateway still talks to tmux. `src/activity/` uses no gateway.

### IV. Isolated and Safe Workspaces

- [x] Workspace creation, rollback, inspection, and removal are unchanged. Entries are recorded
  only after the existing gateway calls returned (FR-020).
- [x] Nothing is deleted. The log module never calls `remove_file`, and the trim replaces the file
  by rename.
- [x] N/A for case-insensitive path handling: the log writes paths as the gateway reports them and
  compares no paths.

### V. Self-Contained Tool Adapters

- [x] N/A: no adapter or detection change. The tool is written through `ToolId::as_str()`, so
  `adapters_named_only_where_allowed` stays unchanged and passes.
- [x] `status_changed` records the statuses the pipeline displays. It does not read screens, so
  "unknown resolves to Working" is untouched.

### VI. Local, Private, and Minimal

- [x] No network, listener, or telemetry. The log is a local file only (FR-017), and the existing
  guards stay green.
- [x] No prompt text or agent output. The types exclude them, and a fixed-reason variant handles
  prompt failures (FR-006 to FR-008). The log is size-bounded at 1 MiB (FR-013).
- [x] The log file is mode `0600` inside the `0700` state directory (FR-016).
- [x] Quick prompt delivery is unchanged (literal tmux input in `session_host/send.rs`).
- [x] No new crate. Scope stays within the spec: no viewer, level, export, or setting (FR-021).

### VII. Portable, Disciplined Rust

- [x] The toolchain stays pinned in `mise.toml`, and the edition stays pinned in `Cargo.toml`.
- [x] No new `cfg(target_os)`. The state directory comes from the existing `src/platform.rs`, and
  the Unix file APIs behave the same on Linux and macOS (CI matrix).
- [x] No `unsafe` (`unsafe_code = "forbid"`).
- [x] No `unwrap` or `expect` in library code. Every `io::Error` in `FileLog` is handled. The
  limit constructor clamps instead of panicking.
- [x] The deliverable stays a single binary.

### Quality gates

- [x] `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-targets`, and `cargo build --release` are the done criteria (quickstart §1).
- [x] Tests leave no residue. File tests use `tempfile::TempDir`, and real-tmux tests use the
  existing `TempEnv` and host guards, which clean up on drop.

**Post-design re-check (after Phase 1)**: PASS.

- The contracts add one file format and one internal trait, and neither touches tmux, git, or
  saved state.
- The design adds two architecture guards and changes no existing guard.
- No dependency is added.
- One deviation from Principle II is recorded in Complexity Tracking (first row): guard and
  absence tests that pass when written. The other rows are design choices with rejected
  alternatives, recorded for review.

## Project Structure

### Documentation (this feature)

```text
specs/014-activity-log/
├── plan.md              # This file
├── research.md          # Phase 0: decisions R-01..R-14, out-of-scope note
├── data-model.md        # Phase 1: Log, Entry, ErrorAction, PromptFailure, ActivityLog, LogLimit
├── quickstart.md        # Phase 1: gates, requirement→check map, scenarios A–E
├── contracts/
│   ├── activity-log-format.md     # the file: location, mode, JSON Lines, kinds, escaping, cut, trim
│   └── activity-log-recording.md  # ActivityLog trait, Services/LaunchDeps fields, hook-point tables
├── checklists/          # (from specify/clarify)
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── activity/            # NEW module
│   ├── mod.rs           # Entry, DeletedWorkspace, WorkspaceOutcome, Subject, ErrorAction,
│   │                    # PromptFailure, ActivityLog, MemoryLog, NoActivityLog + unit tests
│   ├── encode.rs        # encode(at, &Entry) -> Vec<u8>: field order, escaping, 4,096-byte cut + tables
│   └── file.rs          # FileLog, LogLimit: open/0600/newline/append, tail-read trim via write_atomic + tests
├── clock.rs             # + format_rfc3339_millis + tables
├── launch.rs            # LaunchDeps.activity (default file_activity_log); Services.activity wired
├── lib.rs               # + pub mod activity;
├── store/               # unchanged; write_atomic / no_hook / WriteStep reused
└── ui/
    ├── mod.rs           # Services.activity; App::record; hook points; TickChanges.baseline;
    │                    # apply_tick(baseline); activity_* rig tests
    └── testing.rs       # service builders get activity: NoActivityLog (MemoryLog where asserted)

tests/
├── activity_log.rs      # NEW: real tmux + temp git: scenarios A, B, C.2, E.3, idle, location
├── architecture.rs      # + activity_never_names_prompt_or_screen_types, activity_log_named_only_in_activity
└── budgets.rs           # Services literal gains activity: NoActivityLog
```

**Structure Decision**: This is the existing single-crate layout: the `src/` library plus binary,
and the `tests/` integration tests. The feature adds one module directory, `src/activity/`, under
the existing `src/`. It adds one integration test file under the existing `tests/`. It changes
these existing files: `src/lib.rs`, `src/clock.rs`, `src/launch.rs`, `src/ui/mod.rs`,
`src/ui/testing.rs`, `tests/architecture.rs`, and `tests/budgets.rs`.

These directories are not touched:

- `src/store/`, which is reused as is;
- `src/workspace/`, `src/session_host/`, `src/adapters/`, and `src/status/`;
- `tests/samples/`.

## Out of autonomous scope

Nothing. Every requirement is verified by automated tests in the container. macOS runs the same
suite in the CI matrix (`.github/workflows/ci.yml`), which is not a task.

## Complexity Tracking

One deviation from Principle II ("MUST fail before the change"), in the first row. The other rows
are design choices recorded because simpler alternatives were rejected:

| Choice | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **Deviation (Principle II)**: guard and absence tests that pass when written. They are the architecture guard `activity_never_names_prompt_or_screen_types` (T021) and `activity_log_named_only_in_activity` (T037). They are also `log_is_created_in_the_state_dir` and `unwritable_log_changes_no_action` (T038), and `idle_manager_writes_no_entries` (T028). The rig tests that assert no entry are the last group: `activity_refresh_without_change_writes_nothing`, `activity_first_change_after_launch_is_not_logged`, `activity_low_confidence_mark_is_not_a_change`, and `activity_self_exit_is_a_status_change_not_a_stop` (T025), plus `activity_rolled_back_workspace_gets_no_created_entry` and `activity_refused_input_logs_nothing` (T026). | Each asserts an absence or an invariant (a forbidden name, a literal kept in one file, no entry, no changed action) that holds before the code that could break it exists. They guard R-03, FR-003, FR-004, FR-015 to FR-019, A-P5, SC-006, and SC-007 against later regressions. Each architecture guard gets a negative self-check in `scanner_helpers_behave` that fails when the scanner misses a violating sample (T021, T037). | Dropping them: the absence requirements would have no automated check. Writing a stub that logs wrong entries only so the tests fail first: it adds production code that no requirement asks for and is deleted again. |
| Own JSON-line encoder in `src/activity/encode.rs` (R-04) | FR-011 requires escapes for U+007F, U+0080 to U+009F, U+2028, and U+2029. FR-012 requires cutting the longest value at a character boundary. FR-011 also requires a fixed field order with optional fields. | `serde_json::to_string`: it escapes only C0, `"`, and `\`. A custom serde `Formatter` still needs an encode, measure, and re-encode loop for truncation, and it ties field order to struct layout. |
| `record` returns `()` and failures are handled inside `FileLog` (R-02) | FR-018: a log failure must never change, delay, or fail an action, nor show a notice. | `io::Result` dropped at each call site: about 30 call sites would each have to remember to ignore it. |
| `apply_tick` gains a `baseline` parameter (R-07) | FR-004 and A-6: the first classification after launch is not a change, but an Exited state reached after launch is. | Diffing the whole list each tick: it cannot tell a launch correction from a change. Logging in `observe`: it misses the Exited changes from `ended_by`, `mark_exited`, and `after_attach`. |
| `session_deleted` gains optional `branch` and `path` (A-P3) | User Story 1 scenario 5 requires the branch and path of a kept workspace in the log. | Only `workspace`: the kept branch and path would appear nowhere, because no `workspace_removed` entry is written for a kept workspace. |
| Unassigned Stop and Delete are logged without `project` (A-P6, R-14) | FR-001 requires every deletion, whatever flow triggered it. An Unassigned session has no project. | Skipping them: a vanished tmux session, the exact case of Story 1, would leave no trace. |
