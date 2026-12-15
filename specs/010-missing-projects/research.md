# Research: Missing Project Directories

**Feature**: `specs/010-missing-projects` (breakdown id 003, `specs/autonomous/breakdown/002-resilience/003-missing-projects.md`)
**Date**: 2026-12-15

The spec left no open clarification markers after the clarify step (C-1 to C-17). This phase answers
the design questions the spec delegates to the plan, and maps every behavior to the code that
exists today. Each decision is recorded as Decision, Rationale, and Alternatives considered.

## What already holds today

Read from the code on branch `feature/010-missing-projects` (commit `eb116ed`):

| Concern | Where | What it does now |
|---|---|---|
| Read-only directory probe | `src/projects/probe.rs` `DirProbe` / `StdDirProbe` | `metadata_is_dir` follows symlinks (`fs::metadata`); `git_entry` answers `Ok(false)` for an absent `.git`. Never writes. |
| Launch flag re-check | `src/projects/mod.rs` `ProjectList::with_rechecked_flags`, called from `src/launch.rs` step 5a | One pass: `metadata_is_dir`, then `git_entry` only for a directory. A changed flag is saved once; a failed save raises `Notice::recheck_save_failed` (M-RECHECK-SAVE) and keeps the new flags for the run. |
| Probe in the running app | `Services.dirs: Box<dyn DirProbe>` (`src/ui/mod.rs`), built from the launch `Arc<dyn DirProbe>` | Already available to `App` methods; unit tests inject `ScriptedProbe`. |
| Poll schedule | `App::tick`, `App::next_wake`, `App.next_poll`, `SessionTiming.poll` | Runs only while `has_live_work()`; dropped when nothing is live. |
| Run loop | `run_with_screen` in `src/ui/mod.rs` | draw → wait `next_wake` → event → `tick` → `perform(effect)`. |
| Attached loop | `wait_for_client` | Calls `tick` and sleeps `min(next_wake, attach_check)`. No draw, no event. |
| After a detach | `App::after_attach` | Sets `next_poll = now` so the next tick runs at once. |
| New session refusals | `App::open_session_form` | no tool → limit → (only for `p` on a header) directory check with M-S-NO-DIR (`no_dir_lines`). |
| Confirm-time directory check | `App::start_session` | `metadata_is_dir` before any workspace or host action; failure is `StartError::Inline(no_dir_lines…)`, shown in the still-open form. |
| Delete question | `App::request_delete`, `DeleteDecision` (`Plain`, `Clean`, `Dirty`, `Unverified`) | Isolated, not removed: `workspaces.inspect` → decision. Otherwise `Plain`. |
| Removal-time re-inspection | `App::finish_delete`, `DeleteDecision::exceeds` | For a choice other than Keep, inspects again; if more would be lost, asks again and removes nothing. |
| Untouched workspace removal | `App::remove_untouched_workspaces` | Calls `workspaces.inspect` then `remove` for early-exited isolated sessions. |
| Group header | `render::header_line` | `{marker}{fold} {name}  Starting …  Exited …[  ! waiting][  no isolation][  no sessions · n New session]`. |

## Decisions

### R-01 Classification of one probe answer

- **Decision**: A new pure function `dir_state(probe, path) -> DirState` in
  `src/projects/availability.rs`, with `DirState::{Present, Missing, Inconclusive(io::Error)}` (the error is kept for the paths
  that show it verbatim):
  `Ok(true)` → Present; `Ok(false)` → Missing; `Err` with `io::ErrorKind::NotFound` or
  `io::ErrorKind::NotADirectory` → Missing; every other error → Inconclusive.
- **Rationale**: C-1 fixes these exact rules. `ErrorKind::NotADirectory` is stable since Rust
  1.83 and maps `ENOTDIR` on Linux and macOS, so no `cfg` is needed (FR-020). `fs::metadata`
  follows links, so a dangling link is `NotFound` (edge case "symbolic link whose target is
  gone"). Every caller (launch, periodic check, `p`, confirm, delete, untouched removal) uses the
  same function, so the rule exists once.
- **Alternatives considered**: Matching on raw `errno` (needs `rustix`, platform-specific);
  treating every error as Missing (violates FR-005); a new `DirProbe` method (widens a trait
  every fake must implement, for no gain).

### R-02 Where availability lives

- **Decision**: `App.missing: BTreeSet<ProjectId>`, never saved, like `App.unobserved` and
  `App.woken`. `Project` and `StoredProject` do not change.
- **Rationale**: FR-001, A-3: availability is derived and never saved. A set on `App` cannot leak
  into `SavedState::from((&ProjectList, …))`, which is built from `ProjectList` in many places (14 in `src/ui/mod.rs`, 3 in `src/launch.rs`).
  It keeps `Project: PartialEq` comparisons in existing tests unchanged.
- **Alternatives considered**: A `missing: bool` field on `Project` (needs `#[serde(skip)]`-style
  care in the `StoredProject` conversion and touches every `Project` literal in tests);
  a `BTreeMap<ProjectId, DirState>` (Inconclusive must never be stored as a state, C-2/FR-005,
  so a set of Missing ids is all that is needed).

### R-03 One pass for flags and availability

- **Decision**: `ProjectList::checked(&self, probe, missing: &BTreeSet<ProjectId>) -> ProjectCheck`
  returns the list with recomputed flags, whether any flag changed, and the new missing set.
  Per project, in list order: one `dir_state`; only for Present, one `git_entry`. Present
  removes the id from the set; Missing adds it; Inconclusive keeps whatever the input set said.
  Ids of removed projects drop out. `with_rechecked_flags` becomes a thin wrapper
  (`checked(probe, &BTreeSet::new())`, flags and `changed` only), so its five tests keep passing.
- **Rationale**: C-3 fixes the per-pass probe calls. FR-004 says the same re-check keeps flags
  current; reusing one pass at launch and at runtime makes the launch mark (FR-002) and the
  runtime mark the same code. A Missing or Inconclusive project keeps its flag (FR-004 last
  sentence), which `with_rechecked_flags` already does.
- **Alternatives considered**: A second probe loop next to `with_rechecked_flags` (doubles the
  stat calls at launch and splits the rule); running `git_entry` on Inconclusive (would change a
  flag on an uninspectable directory, forbidden by FR-004).

### R-04 Launch

- **Decision**: `run_launch` step 5a calls `checked(probe, &BTreeSet::new())` instead of
  `with_rechecked_flags`, saves exactly as today when a flag changed, and sets
  `app.missing = check.missing` before the first frame. Inconclusive at launch is "not in the
  set" (available).
- **Rationale**: FR-002, C-2; the launch notice path (M-RECHECK-SAVE, M-SAVE-UNCONFIRMED) is
  unchanged.
- **Alternatives considered**: Leaving the first mark to the first periodic check (violates
  Story 1 scenario 2, "no waiting for a later check").

### R-05 Own schedule, outside `tick`

- **Decision**: A new field `SessionTiming.project_check: Duration` (default 2 s) and
  `App.next_check: Option<Duration>` on the poll timer's clock. A new method
  `App::check_projects(now, services)`:
  - no projects → `next_check = None`, nothing runs (C-3 "no check is scheduled");
  - `next_check == None` → schedule `now + project_check`, no pass (the launch pass already ran,
    mirroring how `tick` schedules the first poll);
  - due → one pass, then `next_check = now + project_check`.
  `run_with_screen` calls it after `tick` and after `perform(effect)`. `wait_for_client` never
  calls it.
- **Rationale**: C-3 says the check must not depend on the status poll, which `tick` drops when
  nothing is live. C-4 says no check runs while attached; only `wait_for_client` runs then, so not
  calling it there is enough. Keeping it out of `tick` leaves every existing `tick` test valid.
  The interval is injected (constitution II), so tests set it and pass any `now`.
- **Alternatives considered**: Running the pass inside `tick` (would need an "attached" flag in
  `App` and would change the early return that many tests pin); a wall-clock schedule (not
  deterministic); a constant interval (tests could not vary it; it does not match the other
  `SessionTiming` values).

### R-06 Waking the loop for the check

- **Decision**: `App::next_wake(now)` returns the earliest of the existing poll/stop wake and the
  check due time (`next_check`, or `now` when unscheduled and projects exist). The attached loop
  uses a new private `App::next_poll_wake(now)`, which is today's `next_wake` body unchanged.
- **Rationale**: Without the change, an idle manager with no live session blocks on input
  forever and the mark never appears (FR-003, "with zero live sessions the check still runs").
  The attached loop must not include the check deadline: once it passes while attached, the loop
  would sleep zero every round (a busy loop) because nothing runs the check there.
- **Alternatives considered**: Scheduling only at launch and when a project is added (fragile:
  every path that adds a project must remember); a separate thread (shared state, not
  deterministic, violates constitution II).

### R-07 First check after a detach

- **Decision**: `App::after_attach` and `App::after_attach_unassigned`
  sets `next_check = Some(now)` when projects exist. Since `run_with_screen` calls
  `check_projects` right after `perform` returns, the pass runs before the next `terminal.draw`.
- **Rationale**: C-4: "the list shown right after the detach already has the right mark".
- **Alternatives considered**: Calling the pass from `perform` directly (spreads App logic into
  the screen code); drawing first (violates C-4).

### R-08 Saving flags found by the running check

- **Decision**: When a pass changes a flag, write `SavedState::from((&next, &self.sessions,
  &self.settings))` once through `services.sink`. Success → apply. `committed` error → apply and
  raise M-SAVE-UNCONFIRMED (as launch does). Other error → still apply the flags in memory and
  raise M-RECHECK-SAVE (C-5). A pass with no flag change writes nothing; a mark change never
  writes.
- **Rationale**: C-5. "Raised once" falls out without extra state: after a failed write the flags
  in memory are the new ones, so the next pass sees no difference and writes nothing. Only
  another real flag change writes again (and may raise again), which is what C-5 says.
- **Alternatives considered**: `App::commit` (keeps the old list on failure, contradicting
  C-5); a `recheck_failed_once` flag (unneeded; would also wrongly suppress a notice for a later,
  different change).

### R-09 "Read the mark" versus "probe again"

- **Decision**: Decisions that only open a question or a form read the mark (`App.missing`):
  `n` / `p` refusal and the Delete question. Points of no return probe again with `dir_state`:
  confirm in the form (`start_session`), removal time in `finish_delete`, and the untouched
  workspace removal. A fresh Missing there also adds the mark at once (C-9). A fresh Present
  does not clear the mark; only a full pass does (so flags and marks change together).
- **Rationale**: The mark is at most one interval (2 s) old, which is the spec's contract
  (FR-003). Probing again before anything is created or removed closes the window for the
  destructive paths (FR-011, FR-018, C-12) at the cost of one `stat`.
- **Alternatives considered**: Probe on every key press (more I/O on the key path, and a probe
  without the flag update would make marks and flags disagree); mark only everywhere (a session
  could be created in a directory that vanished 1 s ago, violating FR-011).

### R-10 Refusal order and the `p` path

- **Decision**: In `open_session_form`, the first check after resolving the selected project is
  `self.missing.contains(&project)` → push `Notice::project_missing(name, path)` (M-P-MISSING,
  C-8 text) and return. Then no tool, then limit, as today. In the `check_dir` branch (`p` on a
  header): `dir_state` Missing → add the mark and push M-P-MISSING; Inconclusive → keep today's
  M-S-NO-DIR with the OS error lines; Present → open the form.
- **Rationale**: C-7 puts the missing refusal first. C-6 replaces the old notice on the `p` path
  with the FR-010 text for the missing case; for an inconclusive check the spec's general rule
  (C-9: keep the existing OS-error refusal, never mark) is the defensible reading.
- **Alternatives considered**: Removing the `p` probe because the mark exists (would let `p`
  open a form on a directory that vanished since the last pass, with the prompt focus; the
  existing feature-007 reason for the probe still holds).

### R-11 Confirm-time refusal

- **Decision**: In `start_session`, `dir_state(project.path)`: Missing →
  `self.missing.insert(project.id)` and `Err(StartError::Inline(vec![project_missing_line(…)]))`,
  which `confirm_session` already shows inline with every field kept; Inconclusive → today's
  `no_dir_lines(path, Some(&error))`; Present → continue. The check keeps its place: after name
  validation and the limit re-check in `confirm_session`, before any workspace or host action.
- **Rationale**: FR-011, C-9. The order of the confirm-time checks (name, limit, directory) is
  unchanged; C-7 only governs the refusals at open time. Nothing is created because the check
  precedes `workspaces.create` and `host.create`.
- **Alternatives considered**: Closing the form with a notice (loses the typed prompt,
  contradicts C-9).

### R-12 Delete question variants

- **Decision**: Two new `DeleteDecision` variants, each carrying the project path as it was when
  the question opened:
  - `ProjectMissing { id, path }` for a session with an isolated workspace not recorded as
    removed (C-10 a). Only `k` answers, with the new choice `DeleteChoice::KeepUnchecked`. No
    `workspaces.inspect` call.
  - `PlainProjectMissing { id, path }` for a session with no workspace or a removed one (C-10 b).
    `y` answers with `DeleteChoice::Delete`, as `Plain` does.
  `request_delete` picks them when `self.missing` holds the session's project; otherwise the
  existing logic runs unchanged (FR-017).
- **Rationale**: Carrying `path` in the decision freezes the question text: C-11 says a question
  already shown is not rewritten when the directory returns. A separate choice tells
  `finish_delete` to raise the C-13 notice for exactly the answer the user gave, even if the
  directory came back meanwhile. `exceeds` is `false` for both variants: neither choice removes
  anything, so there is nothing to re-check.
- **Alternatives considered**: Reusing `Unverified { detail }` with a synthetic detail (its text,
  M-W-UNVERIFIED, does not name the two checks, FR-014); a `project_missing: bool` on `Plain`
  (changes 15 existing `Plain { id … }` literals in `src/ui/`); rendering from the live mark
  (rewrites an open question, violating C-11).

### R-13 Removal-time path in `finish_delete`

- **Decision**: Introduce `DeleteChoice::removes_workspace()` (true only for `Delete` and
  `DeleteEverything`) and use it where `finish_delete` tests `choice != DeleteChoice::Keep`.
  Before the re-inspection, `dir_state(project)` Missing → add the mark; if `mode == Browse`, set
  `Mode::ConfirmDelete(ProjectMissing { id, path })`; return with nothing removed (C-11 second
  order). For `KeepUnchecked`, after the record is removed, push
  `Notice::deleted_project_missing(name, workspace, path)` (M-P-MISSING-DELETED, C-13).
- **Rationale**: FR-016, FR-018. `!= Keep` would treat the new `KeepUnchecked` as "remove";
  `removes_workspace()` names the intent and protects against that mistake. The re-ask path
  reuses the existing "form or input open → not replaced" rule.
- **Alternatives considered**: Letting the existing re-inspection run and fail (it would call
  git in a missing directory and ask the `Unverified` question, not the missing-project one).

### R-14 Untouched workspace removal

- **Decision**: In `remove_untouched_workspaces`, before `workspaces.inspect`, `dir_state(project)`
  Missing → add the mark, skip; Inconclusive → skip. The record keeps its workspace (not marked
  removed).
- **Rationale**: C-12: no git command for a missing project. Skipping on Inconclusive is the
  conservative choice (constitution IV: never remove what cannot be verified).
- **Alternatives considered**: Mark only (a project that vanished in the same tick would still
  get one git call).

### R-15 Header presentation

- **Decision**: `header_line` gains a `missing: bool` argument; when set, the tail starts with
  `"  missing"`, so the header reads `> ▾ api  missing  Starting 0  Working 2 …`. Plain text, no
  colour, same in folded and unfolded headers. The name is truncated first, as today, so the word
  stays visible in narrow terminals.
- **Rationale**: C-14 fixes the word and its place; styling is the plan's choice. Plain text
  matches the existing `! waiting` and `no isolation` tags and keeps snapshot assertions on text
  only (constitution II).
- **Alternatives considered**: A coloured style (adds style assertions to snapshots for no
  requirement); replacing the counts (FR-008 needs the counts).

### R-16 Messages

- **Decision**: New message ids, all built in `src/ui/mod.rs` next to the existing ones:
  M-P-MISSING (refusal, C-8 verbatim), M-P-MISSING-DELETE (C-10 a question),
  M-P-MISSING-PLAIN (C-10 b added line), M-P-MISSING-DELETED (C-13 notice). The running clause
  reuses the existing sentence `Its agent is still running and will be ended first.`, added when
  `session.status.is_live()`, as every existing delete question does. Exact texts are in
  [contracts/main-screen.md](./contracts/main-screen.md).
- **Rationale**: FR-019 and constitution VII (what happened, what was left unchanged, what to
  do). C-10 refers to "the existing 'agent is mid-task and will be stopped' line"; in code that
  line is the running clause, keyed on `is_live()`, not only on Working. Keeping the existing
  trigger avoids two different rules for the same sentence.
- **Alternatives considered**: Showing the clause only for Working (a running Idle agent would
  be ended without the question saying so).

### R-17 Test doubles

- **Decision**: A new `#[cfg(test)]` fake `PathProbe` in `src/projects/probe.rs`'s `fake` module:
  per-path `metadata_is_dir` and `git_entry` answers in a `RefCell<BTreeMap<PathBuf, …>>`, with a
  `set` method so a test can flip a path between passes, and counters of `metadata_is_dir` and
  `git_entry` calls. The permission-denied case uses `Fault::denied()`. Integration tests use
  real temporary directories with the production `StdDirProbe`, real `git`, and a throwaway tmux
  socket through the existing helpers.
- **Rationale**: `ScriptedProbe` answers the same for every path, which cannot express "one
  project missing, one present". Integration tests cannot rely on `chmod 000` for the
  inconclusive case, because the container may run as root, where permission checks pass; that
  case is unit-tested with the fake (SC-007).
- **Alternatives considered**: `chmod`-based integration tests (flaky as root); extending
  `ScriptedProbe` (changes every existing call site).

### R-18 Performance

- **Decision**: No new measurement harness. A pass is one `stat` per project plus one
  `lstat`/`stat` of `.git` per present project, every 2 s; the loop wakes and redraws once per
  pass. The existing idle CPU test `idle_cpu_stays_under_two_percent_and_the_screen_holds` starts
  with no project, and the pass is never scheduled without projects (FR-003), so it does not
  measure the pass. Two budgets are added to `tests/budgets.rs` with the existing helpers
  (`IdleFor`, `thread_cpu_ticks`, `SessionRig`): `idle_cpu_with_a_missing_project_stays_under_two_percent`
  (one present and one missing project, zero sessions, run loop idle over at least two passes)
  and `ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second`. A unit test
  pins the probe call count per pass (C-3).
- **Rationale**: SC-006 names idle CPU with the re-check and launch with missing projects; only a
  budget that has projects, one of them missing, exercises the 2 s pass.
- **Alternatives considered**: Relying on the existing budgets (no project in the idle test, no
  missing project in the launch test, so neither measures the pass).

### R-19 Dependencies and platform

- **Decision**: No new crate, no `cfg(target_os)`, no `unsafe`, no `state.json` change (format
  version unchanged).
- **Rationale**: Constitution VI and VII. `std::io::ErrorKind::NotADirectory` and `fs::metadata`
  behave the same on Linux and macOS for these cases; case-insensitive volumes are handled by the
  existing path registry (A-8).
- **Alternatives considered**: `notify`-style file watching (new crate, platform backends, and
  still needs a fallback poll for unmounted drives).
