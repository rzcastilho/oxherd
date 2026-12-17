# Implementation Plan: Control Interface — List Sessions and Read Output

**Branch**: `feature/021-control-read-verbs` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/021-control-read-verbs/spec.md`

## Summary

`oxherd ctl list` and `oxherd ctl output <session>` let a script or an agent ask the running
manager what its sessions are doing, without opening the interactive screen. The manager stays
the only process that reads saved state and talks to tmux: the `ctl` command writes one request
file into `~/.oxherd/control/requests/`, waits up to ten seconds for `responses/<id>.json`,
prints the JSON document it holds, deletes it, and exits 0 or 1.

Technical approach (details in [research.md](./research.md)):

- `src/main.rs` stops ignoring arguments (reverses R-22 of feature 001). A new pure parser,
  `src/control/args.rs`, maps the argument list to *open the manager* (no arguments),
  *run a ctl verb* (`ctl list`, `ctl output <session>`), or *print usage and exit 1*
  (everything else). The ctl branch runs before `run_launch`, so it never takes the instance
  guard, never needs a terminal, and never reads saved state (FR-023).
- The transport is plain files, written with the existing `store::atomic::write_atomic`
  (temp `<name>.tmp`, mode `0600`, fsync, rename). All control-folder file I/O, including
  every deletion, lives in a new `src/store/control.rs`, because `tests/architecture.rs` allows
  `remove_file` only under `src/store/` and in `src/workspace/fs.rs`.
- The manager serves requests from `App::tick` (`src/ui/mod.rs`), which already runs on every
  iteration of the main loop, whatever overlay is open, and every ≤ 50 ms inside the attached
  loop (`wait_for_client`). A new `SessionTiming.control_check` (500 ms) schedules the check, and
  `App::next_wake` includes it, because today the main loop blocks on input forever when nothing
  is live. That keeps the 2 s answer budget in every manager state (FR-014, FR-015, C-13).
- Answers reuse exactly what the main screen reads: project order of `ProjectList`, sessions in
  `App::list_order()` order, `App.missing`, `Session::location()`, `status::status_start` for the
  time in status, `UnassignedList::rows()`, and the host's `screens` / `final_output` calls.
- Each answered request adds one `control_request` line to the activity log; the entry type has
  no field that can hold screen text (FR-020, SC-006).
- No new crate, no socket, no network (FR-013); `serde`/`serde_json` encode the documents.

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1** A workspace that was removed automatically is reported as
  `{"kind": "workspace", "branch", "path", "removed": true}`; C-4 does not cover it. Rejected:
  a third `kind`, which callers would have to learn for a rare case.
- **P-A2** `status_seconds` is `null` only when `status_start` has no source and falls back to
  *now* (no `status_since`, not Starting, no first observation). Rejected: `null` whenever
  `status_since` is unset, which would differ from the time the main screen shows (SC-001).
- **P-A3** The `ctl` command creates the control folders (mode `0700`) when they are missing, so a
  missing manager is still detected only by the timeout (C-14). Rejected: failing at once when the
  folder is absent, which adds a second detection path the spec forbids.
- **P-A4** The manager answers at most 16 requests per control check, oldest first; the rest wait
  for the next check (500 ms later). Rejected: unbounded batches, which could stall the attached
  loop behind a flood of files.
- **P-A5** A control folder that cannot be prepared at launch fails launch step 2 like the state
  folder does (`StateDirUnusable`). Rejected: a notice and a manager without a control channel,
  which leaves callers timing out with no explanation.

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only — `ratatui` 0.30 (crossterm), `serde` 1 (derive), `serde_json` 1, `rustix` 1; dev: `tempfile`, `sha2`. No new crate (FR-013, `tests/architecture.rs` `dependencies_are_exactly_the_planned_set`).

**Storage**: files under `~/.oxherd/control/{requests,responses}/` (folders `0700`, files `0600`, atomic writes). Saved state (`~/.oxherd/state/state.json`) is not written by this feature; the activity log (`~/.oxherd/state/activity.log`) gains one entry kind.

**Testing**: `cargo test --all-targets`. Unit tests with `ScriptedHost`, `FakeTimer`, `SharedClock`, `MemoryLog`, `MemorySink` (`src/ui/testing.rs`, `src/session_host/fake.rs`); temp directories for `src/store/control.rs`; binary tests in a new `tests/control_cli.rs` with `TempEnv` and a private tmux server (`tests/common/mod.rs`); `tests/budgets.rs` keeps the idle-CPU check.

**Target Platform**: Linux and macOS terminals (FR-021); macOS verified by the CI matrix.

**Project Type**: single Rust crate: library `oxherd` + binary `oxherd` (CLI/TUI).

**Performance Goals**: answer within 2 s of the request file being complete, in every manager state (FR-015); "manager is not running" after 10 s ± 1 s (FR-016, A-5); idle CPU stays under 2 % of one core with the extra 500 ms wake (constitution budget).

**Constraints**: no socket or listener (`std::net`, `UnixListener` forbidden by `tests/architecture.rs`); request read capped at 64 KiB (C-12); uncollected files expire after 60 s (A-6); no `unwrap`/`expect`/`panic` in library code; deletions only under `src/store/`; `".oxherd"` spelled only in `src/platform.rs`; `cfg(target_os` only in `src/platform.rs`.

**Scale/Scope**: one user, one manager, a handful of concurrent `ctl` callers; up to the manager's session limit (tens of sessions); answers up to 500 screen rows × 1,000 characters.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- [x] **I. Autonomous-executable** — every FR/SC maps to an automated test listed in [quickstart.md](./quickstart.md) §3; no task needs a person; the macro-spec amendment (A-3) and macOS checks are under *Out of autonomous scope*.
- [x] **II. Test-first, deterministic** — the 2 s budget, the 10 s timeout, the 60 s expiry, and oldest-first order are verified with `FakeTimer`/`SharedClock` and file mtimes set by the test (`File::set_modified`); the only wall-clock assertions stay in `tests/budgets.rs`. The binary no-manager test asserts the outcome, not the elapsed time.
- [x] **II. tmux/git tests isolated** — the end-to-end test runs the manager in a private tmux server (`TmuxTestServer`) with a temporary `HOME`, removed on drop.
- [x] **III. Sessions outlive the manager** — both verbs are read-only; the only host calls are the existing `screens` and `final_output` through `SessionGateway`; no tmux call outside `src/session_host/`.
- [x] **III. Atomic writes** — request and answer files use `store::atomic::write_atomic`; saved state is not written (SC-004).
- [x] **IV. Isolated and safe workspaces** — N/A: the feature creates, inspects, and removes no workspace and runs no git command; it only reports the workspace branch and path already in memory.
- [x] **IV. Case-insensitive names** — session names and project display names are matched ignoring ASCII case (C-6).
- [x] **V. Self-contained adapters** — N/A: no adapter changes and no new status detection (A-9); statuses come from the existing tracker.
- [x] **VI. No network, no telemetry** — file transport only; no listener, no socket (FR-013).
- [x] **VI. No agent output stored or logged** — deviation recorded in Complexity Tracking: the `output` answer file briefly holds screen text (owner-only, deleted by the client right after reading, expired after 60 s). The activity log never holds it (closed `Entry` type, architecture rule 17).
- [x] **VI. State readable only by the owner** — control folders `0700`, files `0600`, modes repaired at launch.
- [x] **VI. Scope fence / YAGNI** — deviation recorded in Complexity Tracking: the macro-spec lists "Scripting interface" as out of scope; this feature is the spec-approved reversal (spec A-3). Only `list` and `output` are built; acting verbs wait for 006/002. No new crate.
- [x] **VII. Portable Rust** — std file APIs only, same on Linux and macOS; no `cfg(target_os)` outside `src/platform.rs`; no `unsafe`.
- [x] **VII. No panics on expected failures** — malformed, oversized, non-UTF-8, unknown-verb requests, unreadable folders, and a broken stdout are typed errors; a parse failure answers "malformed request" (C-12).
- [x] **VII. User-facing errors** — every ctl failure prints the existing three-part `error:` / `unchanged:` / `next:` message (`UserMessage::render`).
- [x] **Performance budgets** — 2 s answer budget verified with injected clocks and once end-to-end in `tests/budgets.rs`; idle-CPU test re-run with the 500 ms control wake.
- [x] **Quality gates** — `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1).

**Post-design re-check (after Phase 1)**: all gates still pass. The design adds two documented
deviations (Complexity Tracking rows 1 and 2) and one budget-relevant change (row 3); none is
unjustified.

## Project Structure

### Documentation (this feature)

```text
specs/021-control-read-verbs/
├── plan.md              # This file
├── research.md          # Phase 0: decisions CR-01 … CR-16
├── data-model.md        # Phase 1: entities, validation, file lifecycle
├── quickstart.md        # Phase 1: validation guide and test map
├── contracts/
│   ├── cli.md               # arguments, streams, exit codes, usage and error texts
│   ├── control-channel.md   # folders, file names, atomic protocol, serving and expiry rules
│   ├── documents.md         # request, answer, list and output JSON documents
│   └── activity-log.md      # the new `control_request` log line
├── checklists/requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── main.rs                  # CHANGED: dispatch on control::args::parse (manager | ctl | usage)
├── lib.rs                   # CHANGED: `pub mod control;`
├── control/                 # NEW: protocol, argument parsing, client, answers (no file deletion)
│   ├── mod.rs               #   constants (timeout, expiry, caps), RequestId, Request parsing, Answer codec
│   ├── args.rs              #   Invocation parser + USAGE text
│   ├── documents.rs         #   ListDocument / OutputDocument (serde) and their builders
│   ├── resolve.rs           #   session-name resolution (C-6)
│   └── client.rs            #   the ctl client loop over a Mailbox trait and a PollTimer
├── store/
│   ├── mod.rs               # CHANGED: StateLocation gains control/requests/responses; prepare_dir prepares them
│   ├── atomic.rs            # reused unchanged
│   └── control.rs           # NEW: ControlDir (manager inbox) and ClientMailbox: scan, read ≤64 KiB, write, delete, expire
├── activity/
│   ├── mod.rs               # CHANGED: Entry::ControlRequest + ControlVerb/ControlOutcome/ControlFailure
│   └── encode.rs            # CHANGED: `control_request` line
├── sessions/stop.rs         # CHANGED: SessionTiming.control_check (500 ms)
├── launch.rs                # CHANGED: LaunchDeps.control builder; Services.control
└── ui/
    ├── mod.rs               # CHANGED: App.next_control, App::serve_control, next_wake, Services.control
    └── testing.rs           # CHANGED: MemoryInbox fake and services builders

tests/
├── control_cli.rs           # NEW: binary argument forms, no-manager timeout, end-to-end list/output
├── launch_cli.rs            # CHANGED: no-argument launch unchanged; unknown argument prints usage
├── architecture.rs          # CHANGED: args read only in main.rs; control paths joined only in StateLocation::new
├── budgets.rs               # CHANGED: end-to-end answer ≤ 2 s; idle CPU re-verified
└── common/mod.rs            # CHANGED: helpers to run `oxherd ctl …` against a TempEnv
```

**Structure Decision**: single crate, existing layout. New code goes in a new `src/control/`
module (pure protocol, parsing, client loop, document builders) and a new `src/store/control.rs`
(all control-folder file I/O, because deletions are allowed only under `src/store/`). Serving
lives in `src/ui/mod.rs` as one entry method, `App::serve_control`, because `App` owns the
in-memory state and is the only recorder of activity entries; the method delegates to
`src/control/` builders so the large UI file grows only by the scheduling and recording glue.
Existing directories touched: `src/`, `src/store/`, `src/activity/`, `src/sessions/`, `src/ui/`,
`tests/`, `tests/common/`.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Constitution VI "stores and transmits no agent output": the `output` answer file holds screen text or final output on disk (spec C-17, A-4) | The ctl command is a separate process; the only channel allowed (no socket, FR-013) is a file in the manager's folder | Streaming over a pipe or socket needs a listener (forbidden, FR-013). Mitigation: folder `0700`, file `0600`, deleted by the client right after reading (FR-024), expired by the manager after 60 s, never logged. |
| Constitution VI scope fence: the macro-spec lists "Scripting interface" as out of scope, and feature 001 R-22 says arguments are ignored | Spec A-3 and the 006 breakdown deliberately reverse both; this is the first step toward the main session | Keeping arguments ignored would make a mistyped `ctl` verb open a full-screen TUI inside a script (US5). The macro-spec text is amended outside this run (see *Out of autonomous scope*). |
| New 500 ms manager wake while nothing is live (control check in `next_wake`) | Without it the main loop blocks on input forever and never answers (FR-014) | A wake only on file events needs `inotify`/`kqueue` (new crate or `cfg` code, both rejected); a 2 s wake would break the 2 s budget. The existing idle-CPU budget test is re-run to prove < 2 %. |

## Out of autonomous scope

- Amending the macro-spec (`specs/autonomous/oxherd/`) to move "Scripting interface" out of the
  out-of-scope list and drop "arguments are ignored" (spec A-3; release dependency, not a task).
- Running the feature on physical macOS hardware: covered by the CI macOS runner, not by a task.
