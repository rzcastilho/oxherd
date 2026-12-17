# Data Model: Isolated Workspaces

Phase 1 output for [plan.md](./plan.md). Delta over
[003 data-model](../003-sessions/data-model.md); everything not named here is unchanged.
Decisions referenced as `W-xx` are in [research.md](./research.md).

## Workspace (`src/workspace/mod.rs`) — stored

> **Superseded by 019 (2026-12-17)**: `Workspace.path`, `Workspace.branch`, and the derived helpers below changed.
> New records: `path` = `<home>/.oxherd/worktrees/<project folder name>-<hash>/<session name>`, `branch` =
> `oxherd/<session name>-<hash>`, built by one builder in `src/workspace/mod.rs`; `workspace_root` and
> `NoParent` no longer exist (no parent folder is needed). Records in the layout below still load as valid
> (`Workspace::matches` accepts the old or the new layout exactly). See the
> [019 data model](../019-workspaces-worktrees-under-oxherd-worktr/data-model.md). The text below is kept as history.

The isolated copy of the project for one session.

| Field | Type | Rule |
|---|---|---|
| `path` | `PathBuf` (stored as string) | Exactly `<parent of project path>/<final component of project path>-oxherd/<session name>`; absolute |
| `branch` | `String` | Exactly `oxherd/<session name>` (typed case of the name) |
| `base` | `ObjectId` | Full lower-case hexadecimal object id: 40 characters (SHA-1) or 64 (SHA-256) |
| `removed` | `bool` | `true` only after the automatic removal of FR-012 succeeded |

Relationships: belongs to exactly one `Session` (field `Session.workspace`); one workspace per
session; never shared. Released (no longer tracked) when its session is deleted with any choice.

Derived helpers (pure, no I/O):

- `workspace_root(project_path) -> Option<PathBuf>`: `<parent>/<final component>-oxherd`; `None`
  when the path has no parent (the `NoParent` reason).
- `workspace_path(project_path, name) -> Option<PathBuf>`: `workspace_root(..)/<name>`.
- `branch_name(name) -> String`: `oxherd/<name>`.
- `Workspace::matches(project_path, name) -> bool`: path and branch equal the derived values; used
  by load validation.

### Lifecycle

```text
          create (W-07) succeeds
(none) ───────────────────────────► Present (removed = false)
                                       │
       agent ended before first        │  Delete with any choice:
       observed alive AND untouched    │  record removed; workspace either removed by git
       AND removal succeeded (W-12)    │  (y / d) or released as is (k)
                                       ▼
                               Removed (removed = true) ──► Delete: 003 behavior, no git
```

A creation that fails never produces a `Workspace` value (the ledger is rolled back, W-07).

## ObjectId (`src/workspace/mod.rs`)

Newtype over `String`; `ObjectId::parse(text)` accepts exactly 40 or 64 characters of
`[0-9a-f]`. Produced only from git's output (`rev-parse`, `for-each-ref`) or from saved state.

## Session (extended, `src/sessions/mod.rs`)

| Field | Change |
|---|---|
| `isolated: bool` | Now `true` for sessions created with the switch on; invariant `isolated == workspace.is_some()` |
| `workspace: Option<Workspace>` | **New** |

Display location (pure): `Location::ProjectDir` (no workspace), `Location::Branch(&str)`
(workspace present, `removed == false`), `Location::Removed` (`removed == true`).

`SessionList` gains:

- `with_workspace_removed(id) -> SessionList` (sets `removed = true`; no-op for other ids).
- `shares_project_dir(project) -> bool`: some session of the project is non-Exited and has no
  workspace (FR-004).

Unchanged: id allocation, name rules, handle, status lifecycle, `live_count` (isolated sessions
count toward the limit like any other).

## Isolation availability (`src/workspace/mod.rs`) — derived, never stored

```rust
enum Availability {
    Available { base: ObjectId },
    Unavailable(Unavailable),
}
enum Unavailable { GitMissing, NotTopFolder, NoCommits, NoParent }
```

Computed by `WorkspaceGateway::availability(project_path)` (W-04) at form open, at form reopen,
and at confirm. `Unavailable::reason_line(path)` returns the exact spec text
([contracts/main-screen.md](./contracts/main-screen.md) M-W-UNAVAILABLE-*).

## Workspace inspection (`src/workspace/inspect.rs`) — derived, never stored

```rust
enum Inspection {
    Present { changed: u64, unmerged: u64, branch_tip: Option<ObjectId>, head: ObjectId },
    FolderGone { branch_tip: Option<ObjectId>, unmerged: u64, registered: bool },
    Unverified { detail: String },
}
```

- `changed` per W-08, `unmerged` per W-09; `branch_tip` is `None` when the branch is gone.
- `FolderGone.registered`: the worktree list still has a record at `path` (stale registration;
  canonical-location match, research W-05).
- `Unverified.detail`: the verbatim git or OS text, or the plan text for git missing / timeout.
- `Inspection::is_untouched(base)`: `Present` with `changed == 0`, `branch_tip == Some(base)`,
  `head == base` (FR-012).

## Creation (`src/workspace/create.rs`) — transient

```rust
struct CreatePlan { project: PathBuf, name: String }       // input
struct Ledger { root_created: bool, target_existed: bool,
                branch_created: bool, worktree_added: bool,
                root: PathBuf, target: PathBuf, branch: String }
enum CreateStep { Availability, Collision, SharedFolder, Branch, Worktree }
struct CreateError { step: CreateStep, what: String, detail: Option<String>, ledger: Ledger }
```

- `create(plan) -> Result<(Workspace, Ledger), CreateError>`; on `Err`, the gateway has already
  run `rollback(&ledger)` and puts its result in `CreateError` (see `RollbackReport`).
- `rollback(&Ledger) -> RollbackReport` undoes in reverse order (W-07). `RollbackReport` lists
  what could not be removed (path or branch with its verbatim text); empty means "repository
  unchanged".
- `what` is the `<what failed>` clause of FR-009 (collision texts of W-06, or e.g.
  `the branch could not be created`); `detail` is the verbatim message (`None` for a pre-check
  collision, which has no git message).

## Creation failure (`src/ui/mod.rs`) — transient UI state

```rust
struct CreateFailure { form: SessionForm, name: String, what: String,
                       detail: Option<String>, leftovers: RollbackReport }
```

Held by `Mode::CreateFailed`. Keys: `n` different name, `p` run in project directory, anything
else cancel (FR-009, FR-010). With non-empty `leftovers` the summary is M-W-ROLLBACK instead of
M-W-CREATE-FAILED.

## Delete decision (`src/ui/mod.rs`) — transient UI state

```rust
enum DeleteDecision {
    Plain { id: SessionId },                                  // no workspace, or removed: 003
    Clean { id: SessionId },                                  // both counts 0 (incl. FolderGone with 0)
    Dirty { id: SessionId, changed: u64, unmerged: u64 },     // FR-016 / FR-021 commit count only
    Unverified { id: SessionId, detail: String },             // FR-023
}
enum DeleteChoice { Delete, DeleteEverything, Keep }
struct DeleteIntent { choice: DeleteChoice, told_changed: u64, told_unmerged: u64 }
```

- Held by `Mode::ConfirmDelete(DeleteDecision)` (replaces `ConfirmDelete(SessionId)`).
- Keys: `Plain`/`Clean` → `y` = `Delete`; `Dirty` → `k` = `Keep`, `d` = `DeleteEverything`;
  `Unverified` → `k` = `Keep`; every other key cancels with nothing changed.
- `App.pending_delete: BTreeMap<SessionId, DeleteIntent>` keeps the choice while the 003 stop
  (`StopThen::Delete`) runs; `Stopping` itself stays `Copy` and unchanged.
- Re-check rule (FR-018, W-11): for `Delete` and `DeleteEverything`, a new inspection whose
  `changed > told_changed` or `unmerged > told_unmerged`, or which is `Unverified`, reopens the
  decision with the new values; nothing is removed.

## Removal report (`src/workspace/remove.rs`) — transient

```rust
struct RemovalReport {
    folder_already_gone: bool, branch_already_gone: bool, stale_registration_removed: bool,
    remaining: Vec<Remaining>,
}
enum Remaining {
    Folder { path: PathBuf, detail: String },
    Branch { name: String, checked_out_at: Option<PathBuf>, detail: String },
}
```

`remaining` empty and both `already_gone` false → no notice (clean Delete). Otherwise one
`Session` notice with M-W-GONE-* or M-W-REMAINS ([contracts/main-screen.md](./contracts/main-screen.md)).
`checked_out_at` comes from the worktree list (`branch refs/heads/oxherd/<name>` field of another
record).

## Session form (extended, `src/ui/form.rs`)

| Field | Type | Rule |
|---|---|---|
| `isolation` | `FormIsolation` | **New**: `Available { base, uncommitted: Option<bool> }` or `Unavailable(Unavailable)`; set at open/reopen |
| `isolated` | `bool` | **New**: the switch; `true` at open when available, forced `false` when unavailable |
| `focus` | `FormFocus` | Gains `Isolated`; `Tab`/`Shift+Tab` cycle enabled fields Tool → Name → Isolated |
| `shared_warning` | `bool` | Now `SessionList::shares_project_dir(project)`; rendered only when `!isolated` |

`uncommitted`: `Some(true)` shows the note while `isolated`; `Some(false)` or `None` (check failed)
shows nothing.

## App state changes (`src/ui/mod.rs`)

| Field / variant | Change |
|---|---|
| `Mode::ConfirmDelete(DeleteDecision)` | Replaces `ConfirmDelete(SessionId)` |
| `Mode::CreateFailed(CreateFailure)` | **New** |
| `pending_delete: BTreeMap<SessionId, DeleteIntent>` | **New**; dropped (not finished) on quit |
| `unobserved: BTreeSet<SessionId>` | **New**; isolated sessions created in this run not yet seen alive (W-12); never saved |

## Services changes (`src/ui/mod.rs`)

| Field | Change |
|---|---|
| `workspaces: Box<dyn WorkspaceGateway>` | **New**; production `GitWorkspaces` built in `launch.rs` from the `PATH` value and the launch environment snapshot (W-02, W-03) |

## WorkspaceGateway (`src/workspace/mod.rs`)

```rust
trait WorkspaceGateway: Debug {
    fn availability(&self, project: &Path) -> Availability;
    fn has_uncommitted(&self, project: &Path) -> Result<bool, String>;
    fn create(&self, plan: &CreatePlan) -> Result<(Workspace, Ledger), CreateError>;
    fn rollback(&self, ledger: &Ledger) -> RollbackReport;
    fn inspect(&self, project: &Path, workspace: &Workspace) -> Inspection;
    fn remove(&self, project: &Path, workspace: &Workspace, force: bool) -> RemovalReport;
}
```

Exact git argv per method: [contracts/git-gateway.md](./contracts/git-gateway.md).

## Saved state (`src/store/mod.rs`)

`CURRENT_VERSION = 4`; `StoredSession` gains `workspace: Option<StoredWorkspace>` with
`path`, `branch`, `base`, `removed`. Rules and reasons:
[contracts/state-store.md](./contracts/state-store.md).

## Validation summary

| Rule | Where enforced | Requirement |
|---|---|---|
| `isolated == workspace.is_some()` | load validation | FR-024 |
| path / branch exactly derived from project path and session name | load validation (`Workspace::matches`) | FR-024 |
| `base` is a full hex object id | `ObjectId::parse` at load and from git output | FR-024 |
| collisions compared after Unicode lower-casing, including `<dirname>-oxherd` against the parent's entries | `find_collision` | FR-008, constitution IV |
| changed / unmerged never stored | `Inspection` only in memory | FR-025 |
| only `GitOp` variants reach git | `src/workspace/git.rs` | FR-019, SC-007 |
