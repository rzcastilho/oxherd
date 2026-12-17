# Data Model: Workspaces and State Under One Home Folder

**Feature**: `specs/019-workspaces-worktrees-under-oxherd-worktr/spec.md` | **Date**: 2026-12-17

This feature adds no field to `state.json`. It changes the values that new workspace records hold,
the rule that validates them, the format number, and where the files live. Decision numbers
(R-xx) refer to [research.md](./research.md).

## ProjectHash (new, `src/workspace/mod.rs`)

An 8-character lower-case hexadecimal identifier of a project path.

| Field | Type | Rule |
|-------|------|------|
| (inner) | `String` | exactly 8 characters of `[0-9a-f]` |

- **Derivation** (FR-002): `hex(digest(utf8(lowercase(project_path))))[0..8]`, where:
  - `digest` is `src/workspace/sha256.rs` (R-01);
  - `lowercase` is `str::to_lowercase`;
  - `project_path` is `Project.path` as saved: canonical, absolute, valid UTF-8, no trailing
    separator.
- **Reference values**: `/work/app` → `70467eff`; `/Work/App` → `70467eff`;
  `/home/dev/code/api` → `46dad666`.
- **Lifetime**: computed in `Ledger::for_plan` at creation and in the load check. It is never
  stored on its own. It lives only inside the saved branch and path.
- **Display**: `Display` writes the 8 characters.

## Workspace (changed, `src/workspace/mod.rs`; saved as `StoredWorkspace`)

| Field | Type | New-layout value | Legacy value (loaded only) |
|-------|------|------------------|----------------------------|
| `path` | `PathBuf` / `String` | `<worktrees>/<dirname>-<hash>/<session name>` | `<parent of project>/<dirname>-oxherd/<session name>` |
| `branch` | `String` | `oxherd/<session name>-<hash>` | `oxherd/<session name>` |
| `base` | `ObjectId` | unchanged | unchanged |
| `removed` | `bool` | unchanged | unchanged |

- `<worktrees>` is `StateLocation.worktrees`, `<HOME>/.oxherd/worktrees` built from the `HOME` text
  as given.
- `<dirname>` is the final component of the project path, or `""` for `/`.
- `<session name>` keeps its typed case. `<hash>` is `ProjectHash::of(project path)`.
- **Validation at load** (FR-012): `layout_matches(path, branch, worktrees, project path, session
  name)` must be true. It compares exact text, against either layout, for every format version from
  4 on (R-08). Anything else is damaged state (preserve aside, load defaults, rediscover).
- **Removed API**: `Workspace::session_name()` (FR-004), `workspace_root`, `workspace_path`, and the
  one-argument `branch_name`.
- **Invariant**: after creation, `path` and `branch` are only read. No operation rebuilds them
  (FR-003). Git operations receive `branch` as text (R-03).

## Name builders (`src/workspace/mod.rs`, the only place that spells `oxherd/`)

| Function | Result | Visibility |
|----------|--------|------------|
| `ProjectHash::of(project: &Path)` | `ProjectHash` | `pub` |
| `project_folder(worktrees: &Path, project: &Path)` | `<worktrees>/<dirname>-<hash>` | `pub` |
| `worktree_path(worktrees, project, name)` | `project_folder(..)/<name>` | `pub` |
| `branch_name(name: &str, hash: &ProjectHash)` | `oxherd/<name>-<hash>` | `pub` |
| `legacy_path(project, name)` | `Option<PathBuf>`, `<parent>/<dirname>-oxherd/<name>` | private |
| `legacy_branch(name)` | `oxherd/<name>` | private |
| `layout_matches(path, branch, worktrees, project, name)` | `bool` | `pub` |

## CreatePlan (changed, `src/workspace/create.rs`)

| Field | Type | Change |
|-------|------|--------|
| `project` | `PathBuf` | unchanged |
| `name` | `String` | unchanged |
| `worktrees` | `PathBuf` | **new**: `services.location.worktrees` (R-04) |

## Ledger (changed, `src/workspace/create.rs`)

| Field | Meaning after this feature |
|-------|----------------------------|
| `project`, `name` | unchanged |
| `worktrees` | **new**: the worktrees root. It is created on demand |
| `worktrees_created` | **new**: this attempt created `worktrees`; the rollback removes it only then, with `remove_empty_dir`, after `root` |
| `root` | the per-project folder `<worktrees>/<dirname>-<hash>` (was the shared `-oxherd` folder) |
| `target` | `root/<name>` |
| `branch` | `branch_name(name, ProjectHash::of(project))`, computed once in `for_plan` |
| `root_created` | this attempt created `root`; the rollback removes it only then, with `remove_empty_dir` |
| `target_existed`, `branch_created`, `worktree_added` | unchanged |

## CreateStep (changed)

`Availability`, `Collision`, **`ProjectFolder`** (renamed from `SharedFolder`; it covers creating
`<worktrees>` and `root`), `Branch`, `Worktree`.

## Unavailable (changed, `src/workspace/mod.rs`)

`GitMissing`, `NotTopFolder`, `NoCommits`. **`NoParent` is removed** along with its reason line
(FR-007, R-10).

## GitOp (changed, `src/workspace/git.rs`)

| Variant | Before | After |
|---------|--------|-------|
| `UnmergedCount` | `{ project, tips, name }` | `{ project, tips, branch }` |
| `CreateBranch` | `{ project, name, base }` | `{ project, branch, base }` |
| `AddWorktree` | `{ project, worktree, name }` | `{ project, worktree, branch }` |
| `DeleteBranch` | `{ project, name }` | `{ project, branch }` |

`Git::unmerged(project, tips, branch)` likewise. The argv is otherwise identical (see
[contracts/workspace-naming.md](./contracts/workspace-naming.md) §4).

## StateLocation (changed, `src/store/mod.rs`)

| Field | Value |
|-------|-------|
| `root` | **new**: `<HOME>/.oxherd` |
| `dir` | `root/state` (was the per-OS folder) |
| `state_file` | `dir/state.json` |
| `temp_file` | `dir/state.json.tmp` |
| `lock_file` | `dir/oxherd.lock` |
| `worktrees` | **new**: `root/worktrees` |

- Constructor: `StateLocation::new(root)` (R-06).
- Modes: `root` and `dir` are `0700` (created exactly, or group and other bits removed). Files in
  `dir` are `0600`. `worktrees` and the per-project folders use the default mode, and they are
  created by the first creation that needs them.
- The activity log stays `activity::file::log_path(&dir)`, so it is `dir/activity.log`. Damaged
  copies stay `dir/state.json.damaged-<ts>[-N]`.

## Legacy location (new concept, `src/platform.rs`)

`legacy_state_dir(os, env) -> Option<PathBuf>`, with exactly the old rules:

- Linux: `$XDG_STATE_HOME/oxherd` when that variable is set, non-empty, and absolute; otherwise
  `$HOME/.local/state/oxherd`.
- macOS: `$HOME/Library/Application Support/oxherd`.
- `None` when neither base applies.

It is read once per launch, and only when `<dir>/state.json` is absent. It is never written.

## Saved-state format

`CURRENT_VERSION` goes from 12 to **13**. The schema is unchanged.

| Found version | Load behavior |
|---------------|---------------|
| 1–11 | as today (fills in what the file lacks) |
| 12 | as today (default arm); not rewritten until the first change |
| 13 | default arm |
| > 13 | `Newer { found }`: launch stops and the file is untouched |

A version-12 build that meets a version-13 file stops with "written by a newer version". It never
treats the new-layout records as damaged.

## LaunchError (changed, `src/error.rs`)

| Variant | Failed line | Unchanged line | Next line | Detail |
|---------|-------------|----------------|-----------|--------|
| `StateDirUndetermined { detail }` | `cannot determine the oxherd folder ~/.oxherd` | `nothing was created or changed` | `set HOME to your home directory (an absolute path), then run oxherd again` | `HOME is not set` / `HOME is empty` / `HOME is not an absolute path: <v>` |
| `StateDirUnusable { path, source }` | `cannot use the oxherd folder <path>` | `nothing else was created or changed` | `check that the directory can be created and written by your user, then run oxherd again` | OS error |
| **`StateCopyFailed { from, to_dir, source }`** (new) | `cannot copy the saved state from <from> to <to_dir>` | `<from> was not changed and no saved state was written to <to_dir>` | `check that <to_dir> can be written and has free space, then run oxherd again` | OS error |

## FileLocations (changed, `src/diagnostics.rs`)

| Field | Value |
|-------|-------|
| `state` | `location.state_file` |
| `activity_log` | `activity::file::log_path(&location.dir)` |
| `worktrees` | **new**: `location.worktrees` |

## State transitions

### Launch (FR-016)

```text
resolve HOME ──fail──▶ StateDirUndetermined (nothing created)
   │
prepare ~/.oxherd, ~/.oxherd/state ──fail──▶ StateDirUnusable(<folder>)
   │
acquire guard in ~/.oxherd/state ──held──▶ AlreadyRunning (nothing copied)
   │
terminal check (existing step 4) ──fail──▶ NotATerminal
   │
state.json in new dir? ──yes──────────────────────────────┐
   │ no                                                    │
legacy state.json is a file? ──no─────────────────────────┤
   │ yes                                                   │
copy atomically ──fail──▶ StateCopyFailed (tmp removed;   │
   │                      old file untouched)             │
   ▼                                                       ▼
load_or_create(location) (existing: Valid / Missing / Damaged / Newer)
```

### Workspace record lifecycle

```text
(create) ── Ledger::for_plan computes hash, root, target, branch once
   └─▶ saved { path, branch } ── load: layout_matches(new ∨ legacy) ──false──▶ damaged state
         └─▶ inspect / remove / keep / display use saved path and branch only
```
