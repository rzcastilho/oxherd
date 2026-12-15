# Contract: Project Availability Check

The internal contract of the availability pass: what it reads, when it runs, what it writes, and
what it must never do. Types are in [../data-model.md](../data-model.md); decisions in
[../research.md](../research.md).

## 1. Probe rule (C-1, FR-001, FR-005)

For a project path `P`, one call `metadata_is_dir(P)` (symlinks followed):

| Probe answer | State | Mark | Repository flag |
|---|---|---|---|
| `Ok(true)` | Present | cleared | recomputed by one `git_entry(P)`; a `git_entry` error keeps it |
| `Ok(false)` | Missing | set | unchanged |
| `Err(NotFound)` | Missing | set | unchanged |
| `Err(NotADirectory)` | Missing | set | unchanged |
| any other `Err` | Inconclusive | unchanged | unchanged |

No message is raised by a pass for any state (FR-005; the mark itself is not a message).

## 2. When a pass runs

| Moment | Pass? | Notes |
|---|---|---|
| Launch, before the first frame | yes (`run_launch` step 5a) | input set empty; Inconclusive → available (C-2) |
| Run loop, `now >= next_check` | yes | every `SessionTiming.project_check` (default 2 s) of the poll timer (C-3) |
| Run loop, no projects | no | `next_check = None` |
| Run loop, nothing live, projects exist | yes | independent of `has_live_work` (C-3) |
| Attached (`wait_for_client`) | no | C-4 |
| First run-loop iteration after a detach | yes, before the draw | `after_attach*` sets `next_check = now` (C-4) |

Timing bound: a change at timer time T is marked at the first pass at or after T, so by
T + `project_check` (2 s) while the list is shown, within the 5 s user contract (FR-003, SC-001,
SC-002).

## 3. Writes (C-5, FR-004)

| Pass outcome | Write to `state.json` | Notice |
|---|---|---|
| No flag changed (marks may have changed) | none | none |
| ≥ 1 flag changed, save ok | one atomic write of the whole state with all new flags | none |
| ≥ 1 flag changed, save failed after the rename (`committed`) | the one write (in place) | M-SAVE-UNCONFIRMED |
| ≥ 1 flag changed, save failed before the rename | none committed; new flags kept in memory | M-RECHECK-SAVE, once; later passes with no new flag change write nothing and raise nothing |

`App.missing` is never part of `SavedState`.

## 4. Never (FR-006, FR-008, constitution III/IV)

A pass, and every fresh probe of research R-09, MUST NOT:

- create, modify, rename, or remove any file or directory;
- call `SessionGateway` (no liveness query, no input, no resize, no stop, no attach);
- call `WorkspaceGateway` (no `inspect`, `create`, `remove`, `rollback`);
- check or mark the Unassigned group (C-15).

## 5. Fresh probes outside a pass (research R-09)

| Where | On Missing | On Inconclusive |
|---|---|---|
| `p` on a project header (`open_session_form` with `check_dir`) | add mark; M-P-MISSING notice; no form | existing M-S-NO-DIR with the OS error lines; mark unchanged |
| Confirm in the new-session form (`start_session`) | add mark; M-P-MISSING inline in the open form; nothing created | existing M-S-NO-DIR inline with the OS error; mark unchanged |
| Removal time in `finish_delete`, for a choice that removes the workspace | add mark; re-ask as `ProjectMissing`; nothing removed | existing re-inspection runs (its failure re-asks as `Unverified`) |
| `remove_untouched_workspaces` | add mark; skip (no git call) | skip (no git call) |

A fresh Present never clears a mark; only a pass does, so flags and marks change together.

## 6. Test hooks

- `SessionTiming.project_check` is injected; `App::check_projects(now, services)` takes the time
  as an argument, so unit and integration tests drive passes without sleeping.
- `PathProbe` (test fake, `src/projects/probe.rs`) answers per path, can be changed between
  passes, and counts `metadata_is_dir` and `git_entry` calls.
