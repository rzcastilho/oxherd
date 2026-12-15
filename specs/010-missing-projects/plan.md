# Implementation Plan: Missing Project Directories

**Branch**: `feature/010-missing-projects` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/010-missing-projects/spec.md` (breakdown id 003,
`specs/autonomous/breakdown/002-resilience/003-missing-projects.md`)

## Summary

A project whose directory disappears must be marked "missing" within seconds, must refuse new
sessions with a clear reason, must still let its sessions be deleted without the git checks, and
must clear the mark when the directory returns. Nothing is ever created or removed on its behalf.

Most of the building blocks exist (research, "What already holds today"): the read-only
`DirProbe`, the launch flag re-check `ProjectList::with_rechecked_flags`, the confirm-time
directory check in `start_session`, the 004 Delete decisions with removal-time re-inspection, and
the notice area. This feature adds:

1. **One availability rule** (R-01, R-03): a pure `dir_state` classifier (Present / Missing /
   Inconclusive) and a `ProjectList::checked` pass in a new `src/projects/availability.rs`. One
   pass recomputes repository flags and the missing set together. Launch uses it before the first
   frame (R-04).
2. **A derived mark and its own schedule** (R-02, R-05 to R-08): `App.missing` (never saved),
   `App.next_check`, and `SessionTiming.project_check` (2 s). `App::check_projects` runs from the
   run loop only, never while attached, and once right after a detach before the draw. Flag
   changes are written once per pass; a failed write keeps the flags in memory and raises the
   existing M-RECHECK-SAVE notice.
3. **Refusals** (R-09 to R-11): `n` and `p`-on-header refuse a marked project first, with the
   exact C-8 text (M-P-MISSING). Confirm in the form probes again; a fresh Missing marks the
   project and shows the same line inline, with nothing created.
4. **Delete without the checks** (R-12 to R-14): two new `DeleteDecision` variants
   (`ProjectMissing`, `PlainProjectMissing`), a new `DeleteChoice::KeepUnchecked`, the C-13
   notice, a removal-time probe that re-asks instead of removing, and no untouched-workspace
   removal for a missing project.
5. **Header word** (R-15): `missing` right after the project name, folded and unfolded.

No state format change, no new crate, no platform code (R-19).

Assumptions taken in this phase, where the spec left the choice to the plan (each is the
conservative option; rejected alternatives are in [research.md](./research.md) and under
Complexity Tracking):

- **Mark versus fresh probe** (R-09): opening a question or form reads the mark (≤ 2 s old);
  every point of no return (confirm, removal, untouched removal) probes again. A fresh Present
  never clears a mark; only a full pass does.
- **`p` with an inconclusive probe** (R-10): keeps today's M-S-NO-DIR with the OS error; only a
  Missing result shows the new M-P-MISSING text. C-6 is read as replacing the notice for the
  missing case only.
- **Confirm-time order** (R-11): name → limit → directory, unchanged. C-7's "missing first"
  governs only the refusals at open time.
- **Running clause in the Delete questions** (R-16): the existing sentence `Its agent is still
  running and will be ended first.` is used, triggered by `status.is_live()` as in every existing
  delete question, rather than only for Working.
- **Exact text of the C-10 a question** (M-P-MISSING-DELETE) is authored in
  [contracts/main-screen.md](./contracts/main-screen.md) §4a from the content C-10 requires; the
  spec fixed only its content.
- **Inconclusive in untouched-workspace removal** (R-14): skipped, like Missing (never remove
  what cannot be verified).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (R-19).

- Existing crates: `ratatui 0.30` (crossterm backend, `TestBackend`), `serde 1`, `serde_json 1`,
  `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged; no new tmux or git command. A pass uses only
  `std::fs::metadata` and the existing `.git` entry check.

**Storage**: `state.json` is unchanged (same format version and fields).

- `App.missing` and `App.next_check` are in memory only (FR-001, A-3).
- Repository flags changed by a runtime pass are written with the existing atomic sink, one write
  per pass with a change (C-5).

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/projects/availability.rs` (new): `dir_state` table, one-pass probe counts, flag and
    missing-set rules, real temp dirs with `StdDirProbe` for removed / file / dangling link;
  - `src/projects/mod.rs`: existing `with_rechecked_flags` tests keep passing over the wrapper;
  - `src/launch.rs`: mark before the first frame; inconclusive launch shows no mark;
  - `src/ui/mod.rs`, new `mod missing` in the tests: schedule, attach/detach, saves, refusals,
    confirm-time refusal, Delete variants, both C-11 orders, C-12, notices, with `ScriptedHost`,
    `FakeTimer`, `ScriptedClient`, the recording workspace fake, and the new `PathProbe`;
  - `src/ui/render.rs`: header snapshots (folded and unfolded), Delete question snapshots, key
    summary unchanged.
- Integration tests: **new** `tests/missing_projects.rs` with real temp directories, real git
  worktrees, and a throwaway tmux socket (scenarios A to C in quickstart §3); two new SC-006
  budgets in `tests/budgets.rs` with a missing project (idle CPU over several passes, ten-session
  launch).
- Updated tests: the `SessionTiming` struct literals (`src/sessions/stop.rs`, `tests/sessions.rs`,
  `tests/workspaces.rs`) gain `project_check`; `next_wake` tests that assumed `None` with projects
  and nothing live now expect the check's due time (R-06); the existing test asserting the old
  `p` notice text (`src/ui/mod.rs`, "does not exist or is not a directory") changes to M-P-MISSING.
- Test double: `PathProbe` in the `#[cfg(test)]` fake module of `src/projects/probe.rs` (R-17).

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Mark within 5 s** (FR-003, SC-001, SC-002): a pass every 2 s of the poll timer, so a change
  shows within one interval while the list is shown.
- **Probe cost per pass**: one `stat` per project and one `.git` check per present project; no
  host call and no git process (C-3, contracts/availability.md §4).
- **Interactive within 1 s with 10 sessions; key feedback within 100 ms**: unchanged; the launch
  pass replaces the existing re-check loop with the same number of probe calls.
- **Idle CPU under 2% of one core** (SC-006): the loop now wakes every 2 s for one pass and one
  redraw when projects exist. The existing idle CPU test starts with no project, so the pass never
  runs there; a new budget in `tests/budgets.rs`
  (`idle_cpu_with_a_missing_project_stays_under_two_percent`) idles the run loop over several
  passes with one present and one missing project, and
  `ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second` covers the launch
  with a missing project.
- **Memory flat**: one `BTreeSet<ProjectId>` bounded by the project count.

**Constraints**:

- **Never touch disk for a missing project** (FR-006, FR-016, A-4, constitution IV): no
  `WorkspaceGateway` call in either missing Delete question, no removal for `KeepUnchecked`, no
  untouched removal; verified with call-counting fakes and `snapshot_dir` / `git branch`.
- **Never act on sessions because of a mark** (FR-008): the pass does not call `SessionGateway`.
- **No check while attached** (C-4): `wait_for_client` never calls `check_projects` and sleeps on
  `next_poll_wake`, so it cannot busy-loop on a past check deadline (R-06).
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new
  `cfg(target_os)` (`io::ErrorKind::NotADirectory` is portable).
- **One module talks to tmux**: `src/session_host/` only; no change there.

**Scale/Scope**:

- One user, up to 10 live sessions; the 50-project launch budget in `tests/budgets.rs` still
  applies to the launch pass.
- Spec size: 4 user stories, 21 FRs, 7 SCs, 17 clarifications.
- New code (estimates): `src/projects/availability.rs` (about 80 lines plus tests), about 150
  lines in `src/ui/mod.rs` (fields, `check_projects`, refusals, Delete variants, notices), about
  30 lines in `src/ui/render.rs`, about 10 lines in `src/launch.rs`, one
  field in `SessionTiming`, `PathProbe`, and `tests/missing_projects.rs`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations
are recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: cargo, git, tmux, and temp dirs are
  already declared in `.autonomous.toml` or the base image.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-021, SC-001 to SC-007, and the user stories to named tests.
- [x] No real TTY, agent tool, network, credentials, or GUI: `TestBackend`, `ScriptedHost`,
  `ScriptedClient`, fake tool executables, temp dirs, and a throwaway tmux socket replace them.
- [x] Toolchain and system dependencies are declared; nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions (Summary, research R-09 to R-11, R-14,
  R-16, Complexity Tracking).
- [x] Human-only work is kept out of tasks: listed under "Out of autonomous scope" below.

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first: the exact texts and rules come from the
  contracts, not from running code; today's code has no mark, opens the form on `n`, and calls
  `inspect` for a missing project, so every new test fails before the change. Each test is
  written in a test task placed before the code it covers. Mark clearing (FR-009, US4) is written
  in T004 and T013, so its tests are in T004, T009, T011, and T017; the US4 phase only runs them.
  The new SC-006 budgets assert the `missing` header, so they fail before the pass exists.
- [x] Time, polling, and processes are injected: `SessionTiming.project_check`, `FakeTimer`, and
  an explicit `now` for `check_projects`; no sleep in any test.
- [x] The TUI is testable without a terminal: header and question snapshots on `TestBackend`;
  keys fed directly; the detach case uses `ScriptedClient`.
- [x] Status detection against recorded samples: N/A — no detection rule changes; sessions of a
  missing project are classified by the unchanged adapters.
- [x] tmux and git tests use private throwaway servers and temp repos: `tests/missing_projects.rs`
  uses the existing host guard helpers and `tempfile` repositories.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged; a missing mark never stops, detaches, or
  sends input (FR-008, host-call test).
- [x] Private namespace, user's tmux untouched: unchanged; tests use throwaway sockets.
- [x] Only the session host gateway talks to tmux: no change in `src/session_host/`; the pass uses
  only `DirProbe`.
- [x] Atomic state writes, damaged state preserved, sessions rediscovered: the runtime flag save
  uses the existing atomic sink; availability is never saved, so a relaunch recomputes it.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: unchanged for available projects; no session
  can be created in a missing one (FR-010, FR-011).
- [x] Creation and deletion stay all-or-nothing: the confirm-time refusal happens before any
  workspace or host action, so there is nothing to roll back.
- [x] Never delete outside own workspaces; never merge, rebase, or push: a missing project's
  Delete removes no file, worktree, or branch; untouched removal is skipped (FR-016, C-12).
- [x] Names that differ only by case are the same: N/A — no new path comparison; the existing
  `PathKey` registry is unchanged (A-8).

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A — no adapter changes.
- [x] A fake adapter is the default in tests: unchanged (`ScriptedTool`).
- [x] Unknown status resolves to Working: unchanged; a missing project does not affect status.
- [x] Status from observable output and liveness only: unchanged; availability comes from the
  filesystem, not from tool APIs.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry: nothing added.
- [x] No credentials, prompt history, or agent output stored or logged: the new messages contain
  only names and paths (FR-019); the form keeps the typed prompt in memory only, as today.
- [x] Saved state owner-only: unchanged; no new saved field.
- [x] Quick prompt uses literal input: unchanged; Quick prompt to a running session of a missing
  project works as before.
- [x] Scope fenced, new crates justified: no new crate; re-pointing a project, automatic removal,
  and file watching stay out (A-5, FR-013).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS, platform differences in one module: no `cfg(target_os)` added;
  `ErrorKind::NotFound` / `NotADirectory` are portable (FR-020, R-19).
- [x] No `unsafe`: `unsafe_code = "forbid"` unchanged.
- [x] No panics on expected failures, typed errors, three-part messages: probe errors are values
  (`DirState`); every new message states what happened, what was left unchanged, and the next
  step (contracts/main-screen.md).
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task: the existing `.github/workflows/ci.yml` matrix.
- [x] Tests leave no residue: `tempfile` directories, host guards that kill their server on drop,
  and the `pgrep` residue check in quickstart §1.

## Project Structure

### Documentation (this feature)

```text
specs/010-missing-projects/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: what already holds; decisions R-01 … R-19
├── data-model.md           # Phase 1: DirState, ProjectCheck, SessionTiming, App, DeleteDecision, DeleteChoice, Notice
├── quickstart.md           # Phase 1: gates, requirement → test map, scenarios A–D
├── contracts/
│   ├── availability.md     # probe rule, pass schedule, writes, "never" list, fresh probes
│   └── main-screen.md      # header word, refusal texts, Delete questions, notices, keys
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no `contracts/state-store.md` or `contracts/session-host.md`: neither `state.json` nor
the session-host gateway changes (R-19).

### Source Code (repository root)

```text
src/
├── projects/
│   ├── mod.rs              # CHANGED: declare `availability`; with_rechecked_flags wraps `checked`
│   ├── availability.rs     # NEW: DirState, dir_state, ProjectCheck, ProjectList::checked (pure, unit-tested)
│   └── probe.rs            # CHANGED: test-only PathProbe in the `fake` module
├── sessions/
│   └── stop.rs             # CHANGED: SessionTiming.project_check (default 2 s)
├── launch.rs               # CHANGED: step 5a uses `checked`; sets app.missing before the first frame
└── ui/
    ├── mod.rs              # CHANGED: App.missing / App.next_check; check_projects; next_wake / next_poll_wake;
    │                       #          after_attach(_unassigned) schedules a check; run_with_screen calls it;
    │                       #          open_session_form / start_session refusals; DeleteDecision::ProjectMissing,
    │                       #          PlainProjectMissing; DeleteChoice::KeepUnchecked, removes_workspace();
    │                       #          finish_delete removal-time probe; remove_untouched_workspaces skip;
    │                       #          Notice::project_missing / deleted_project_missing and line builders;
    │                       #          tests `mod missing`
    └── render.rs           # CHANGED: header_line `missing` word; missing Delete question lines; the two new
                            #          Delete variants map to the existing ConfirmDeleteUnverified / ConfirmDelete
                            #          summary states (src/ui/keys.rs texts unchanged); snapshots

tests/
├── missing_projects.rs     # NEW: real dirs, git worktrees, throwaway tmux (quickstart scenarios A–C)
├── budgets.rs              # CHANGED: SC-006 budgets with a missing project (idle CPU with the pass, 10-session launch)
├── common/mod.rs           # CHANGED only if a helper is missing (e.g. rename-and-tick helper)
├── sessions.rs             # CHANGED: SessionTiming literal gains project_check
└── workspaces.rs           # CHANGED: SessionTiming literal gains project_check
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/projects/`,
`src/sessions/`, `src/ui/`, `tests/`, and `tests/common/`. The pure availability rule goes into
`src/projects/`, next to the probe and the project list it reads. The `App` wiring stays in
`src/ui/mod.rs`, where the run loop, refusals, and Delete flow live. The new scenarios get their
own integration file because they need real directories, git worktrees, and a throwaway tmux
socket. No new crate or directory is created.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Real unmounted drive**: on Linux and macOS, unmount an external drive holding a project with
  a live Claude Code session, confirm the mark appears and clears on remount. The container
  cannot mount volumes; the rule is the same `stat` result the tests use.
- **Case-insensitive volume on macOS**: rename a project directory by case only and confirm no
  mark appears (A-8). The macOS CI job runs the unit and integration tests, but not on a volume
  chosen by the test.
- **macOS CI**: confirm the macOS job in `.github/workflows/ci.yml` passes.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| `App.missing` set instead of a field on `Project` (R-02) | FR-001, A-3: derived, never saved. | A `Project` field risks reaching `SavedState` through the many `SavedState::from` sites and changes every `Project` literal in tests. |
| One `checked` pass for flags and marks, used at launch and at runtime (R-03, R-04) | C-3 fixes the probe calls per pass; FR-002 and FR-003 must agree. | A second loop doubles launch stat calls and splits the rule. |
| Own schedule outside `tick` (R-05) | C-3: independent of the status poll, which stops when nothing is live; C-4: none while attached. | Inside `tick` needs an "attached" flag and changes the early return many tests pin. |
| `next_wake` includes the check; `wait_for_client` uses `next_poll_wake` (R-06) | An idle loop must wake for the check; the attached loop must not busy-wait on it. | Scheduling only at launch / on add misses paths; one shared wake function would busy-loop while attached. |
| Mark for questions and forms, fresh probe at points of no return (R-09) | FR-011, FR-018, C-12 need certainty before creating or removing; opening a question needs no I/O. | Probing on every key adds I/O to the key path; mark-only leaves a 2 s window before creation or removal. |
| Two new `DeleteDecision` variants carrying `path`, plus `DeleteChoice::KeepUnchecked` (R-12, R-13) | C-10 texts, C-11 "not rewritten", C-13 notice tied to the answer given. | Reusing `Unverified` cannot name the two checks; a flag on `Plain` changes 15 test literals; rendering from the live mark rewrites an open question. |
| `DeleteChoice::removes_workspace()` replaces `!= Keep` tests (R-13) | A new non-removing choice must not be treated as removing. | Comparing against two Keep variants at each site is easy to get wrong. |
| `p` with an inconclusive probe keeps M-S-NO-DIR (R-10) | FR-005 / C-9: never claim "missing" on an uninterpretable failure. | Showing M-P-MISSING would state "no longer exists" without knowing it. |
| Running clause keyed on `is_live()` (R-16) | Matches every existing delete question. | Working-only would end a running Idle agent without saying so. |
| Untouched removal skipped on Inconclusive too (R-14) | Constitution IV: never remove what cannot be verified. | Proceeding would run git in a directory that could not be read. |
| `PathProbe` test fake; inconclusive tested in unit tests only (R-17) | Per-path answers and a permission fault are needed; the container may run as root. | `chmod 000` integration tests pass as root and would be flaky. |
