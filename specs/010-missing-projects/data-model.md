# Data Model: Missing Project Directories

All new values are in memory only. `state.json` keeps its current format version and fields;
`Project`, `StoredProject`, `Session`, and `Workspace` do not change.

## DirState (new, `src/projects/availability.rs`)

What one read-only probe of a project directory found (research R-01).

| Variant | Produced when `probe.metadata_is_dir(path)` returns |
|---|---|
| `Present` | `Ok(true)` |
| `Missing` | `Ok(false)` (a file is there), `Err(NotFound)` (removed, renamed, missing parent, dangling link), `Err(NotADirectory)` (a parent is a file) |
| `Inconclusive(io::Error)` | any other error, e.g. `PermissionDenied`; the error is kept so the confirm-time and `p` paths can show it verbatim (C-9) |

`fn dir_state(probe: &dyn DirProbe, path: &Path) -> DirState`. Pure apart from the probe call;
never writes.

## ProjectCheck (new, `src/projects/availability.rs`)

The result of one availability pass over the project list (research R-03).

| Field | Type | Meaning |
|---|---|---|
| `projects` | `ProjectList` | The input list with each Present project's `repository` flag recomputed from `git_entry`. A Missing or Inconclusive project, or a Present one whose `git_entry` failed, keeps its flag. Order, ids, names, fold state unchanged. |
| `flags_changed` | `bool` | Whether any `repository` flag differs from the input. Decides the single write (C-5). |
| `missing` | `BTreeSet<ProjectId>` | Present → not in the set; Missing → in the set; Inconclusive → as in the input set. Only ids of listed projects. |

`fn ProjectList::checked(&self, probe: &dyn DirProbe, missing: &BTreeSet<ProjectId>) -> ProjectCheck`

Validation rules:

- Exactly one `metadata_is_dir` call per project, in list order; one `git_entry` call only for a
  Present project (C-3).
- No write, rename, or delete (FR-006); the probe trait has no such method.
- `with_rechecked_flags(probe)` = `(checked(probe, &∅).projects, checked(…).flags_changed)`
  computed from one pass (kept for its existing callers and tests).

## SessionTiming (changed, `src/sessions/stop.rs`)

| Field | Type | Default | Meaning |
|---|---|---|---|
| `project_check` (new) | `Duration` | 2 s | Interval of the availability pass on the poll timer (C-3). |

Existing struct literals in `src/sessions/stop.rs` tests, `tests/sessions.rs`, and
`tests/workspaces.rs` gain the field.

## App (changed, `src/ui/mod.rs`)

| Field | Type | Meaning |
|---|---|---|
| `missing` (new) | `BTreeSet<ProjectId>` | The projects currently marked "missing". Set at launch (FR-002), updated by each pass, and by a fresh Missing at confirm, removal, or untouched-removal time (R-09). Never saved. |
| `next_check` (new) | `Option<Duration>` | When the next availability pass is due on the poll timer's clock. `None` when there are no projects or before the first schedule. |

State transitions of one project's mark:

```text
            pass: Present                  pass / fresh probe: Missing
 (available) <-------------------------------------------------> (missing)
      ^  |                                                         |  ^
      |  +-- Inconclusive: unchanged                Inconclusive --+  |
      +------------------------------------------------------------+--+
 launch: Present or Inconclusive -> available; Missing -> missing
 project removed -> id leaves the set
```

Schedule transitions of `next_check` (research R-05 to R-07):

| Situation | `check_projects(now)` does |
|---|---|
| no projects | `next_check = None`; no pass |
| `next_check == None`, projects exist | `next_check = now + project_check`; no pass |
| `now >= next_check` | one pass; `next_check = now + project_check` |
| `now < next_check` | nothing |
| `after_attach` / `after_attach_unassigned` | `next_check = Some(now)` when projects exist, so the pass runs before the next draw |
| attached (`wait_for_client`) | never called |

`next_wake(now)` = min(today's poll/stop wake, check due) where check due = `next_check`, or `now`
when unscheduled and projects exist. `next_poll_wake(now)` = today's `next_wake` body, used only
by `wait_for_client`.

## DeleteDecision (changed, `src/ui/mod.rs`)

| Variant | New? | Chosen when | Answer key → choice | `exceeds` |
|---|---|---|---|---|
| `Plain { id }` | no | no workspace or removed, project available | `y` → `Delete` | false |
| `Clean`, `Dirty`, `Unverified` | no | isolated, project available (from `inspect`) | unchanged | unchanged |
| `ProjectMissing { id, path: String }` | yes | isolated workspace not removed, project in `App.missing`; also the re-ask of `finish_delete` (C-11) | `k` → `KeepUnchecked` | false |
| `PlainProjectMissing { id, path: String }` | yes | no workspace or removed, project in `App.missing` | `y` → `Delete` | false |

`path` is the project path when the question opened, so the shown text never changes while open
(C-11). Every other key, and any key with a modifier, cancels (as today).

## DeleteChoice (changed)

| Variant | New? | Removes workspace (`removes_workspace()`) | After the record is removed |
|---|---|---|---|
| `Delete` | no | yes, when a tracked workspace exists | existing `workspace_deleted` notice rules |
| `DeleteEverything` | no | yes (force) | same |
| `Keep` | no | no | nothing |
| `KeepUnchecked` | yes | no | M-P-MISSING-DELETED notice (C-13) when the session had a workspace not recorded as removed |

## Notice (changed: new constructors, `src/ui/mod.rs`)

| Id | Constructor | Kind / dismissal |
|---|---|---|
| M-P-MISSING | `Notice::project_missing(name, path)` | session notice, `Dismiss::OnNextNonQuitKey` |
| M-P-MISSING-DELETED | `Notice::deleted_project_missing(name, workspace, path)` | session notice, `Dismiss::OnNextNonQuitKey` |

Line builders (`pub fn`, used by render and tests): `project_missing_line(name, path)`,
`missing_delete_lines(name, workspace, path, running)` (M-P-MISSING-DELETE), and
`missing_plain_line(path)` (M-P-MISSING-PLAIN). Texts are in
[contracts/main-screen.md](./contracts/main-screen.md).

## Relationships

- `App.missing` ⊆ ids of `App.projects`. The Unassigned group is not a project and is never in
  it (C-15).
- A session's availability is its project's: `App.missing.contains(&session.project)`.
- `ProjectCheck.projects` replaces `App.projects` only through the single write of R-08 (or in
  memory after a failed write).
