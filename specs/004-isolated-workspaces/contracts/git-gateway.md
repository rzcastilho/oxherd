# Contract: Workspace gateway (git)

Covers: FR-002, FR-003, FR-005…FR-009, FR-012, FR-014, FR-017, FR-019, FR-021…FR-024a, SC-003,
SC-006…SC-009, US2 scenario 9.

The boundary between oxherd and git. Decisions are in [research.md](../research.md) (W-01…W-19);
types in [data-model.md](../data-model.md).

> **Superseded by 019 (2026-12-17)**: every `oxherd/<n>` below is now the saved branch name
> `oxherd/<n>-<hash>`, passed in by the caller (the gateway formats no branch name); the `<root>` and
> `<parent>` collision inputs are `<home>/.oxherd/worktrees/<folder>-<hash>` and its siblings. The argv
> shapes are unchanged. See the [019 contracts](../../019-workspaces-worktrees-under-oxherd-worktr/contracts/). The text below is kept
> as history.

## Ownership rules

- Only `src/workspace/` names the `"git"` program (architecture test). Processes are still
  spawned only by `src/process.rs` (`ProcessRunner`).
- Only `src/store/` and `src/workspace/fs.rs` call `remove_file`, `remove_dir`, or
  `remove_dir_all` (architecture test, widened from `src/store/` only).
- git is looked up on `PATH` (launch value) at the start of every gateway method; never cached.
- Every git child runs with `ChildEnv::Exactly(<launch environment snapshot> minus GIT_DIR,
  GIT_WORK_TREE, GIT_INDEX_FILE, GIT_OBJECT_DIRECTORY, GIT_ALTERNATE_OBJECT_DIRECTORIES,
  GIT_COMMON_DIR, GIT_CEILING_DIRECTORIES)`, stdin closed, and a 30-second deadline.
- Every argv starts with `-C <dir>`; `<dir>` is the project directory unless stated.
- A `Worktrees` record is *at* a path when the record's path and that path are equal after
  `WorkspaceFs::canonical_location` and Unicode lower-casing (W-05), never by comparing the raw
  strings; git records real paths (symlinks resolved, `/var` → `/private/var` on macOS). A command
  that names a registered worktree passes the record's path as git listed it.

## Allowed operations (`GitOp`, the complete set)

Exact argv after the git executable. `<p>` project directory, `<w>` worktree folder, `<n>` session
name, `<oid>` full object id. This table is the allow-list of SC-007; no other git argv exists in
the code.

| `GitOp` | Argv | Success | Parsed output |
|---|---|---|---|
| `TopLevel` | `-C <p> rev-parse --show-toplevel` | exit 0 | one path line |
| `HeadCommit(dir)` | `-C <dir> rev-parse --verify --quiet HEAD^{commit}` | exit 0 | one `<oid>` line; exit ≠ 0 = no commit |
| `Branches` | `-C <p> for-each-ref --format=%(objectname) %(refname) refs/heads` | exit 0 | `<oid> refs/heads/<short>` per line |
| `Worktrees` | `-C <p> worktree list --porcelain -z` | exit 0 | NUL-separated fields; `worktree <path>` starts a record, `branch refs/heads/<short>` names its branch, an empty field ends it |
| `Status(dir)` | `-C <dir> --no-optional-locks status --porcelain=v2 -z --untracked-files=all` | exit 0 | porcelain v2 entries (W-08) |
| `UnmergedCount(tips, n)` | `-C <p> rev-list --count <tip>… --not --exclude=oxherd/<n> --branches --remotes` | exit 0 | one integer line |
| `CreateBranch(n, oid)` | `-C <p> branch --no-track oxherd/<n> <oid>` | exit 0 | — |
| `AddWorktree(w, n)` | `-C <p> worktree add <w> oxherd/<n>` | exit 0 | — |
| `RemoveWorktree(w, force)` | `-C <p> worktree remove <w>` / `-C <p> worktree remove --force <w>` | exit 0 | — |
| `DeleteBranch(n)` | `-C <p> branch -D oxherd/<n>` | exit 0 | — |

Forbidden in every flow (FR-019): commit, merge, rebase, push, pull, fetch, stash, reset — and,
additionally by this plan, prune, clean, checkout, submodule, and any `--force` other than the one
in `RemoveWorktree` for "delete everything" and rollback.

## Answers

- **Failure detail** (`String`): git's stderr verbatim, trimmed of one trailing newline; if stderr
  is empty, stdout; if both are empty, `git <subcommand> exited with status <code>.`
- **Spawn failure**: the OS error text verbatim (`std::io::Error` display).
- **Timeout**: `git <subcommand> did not finish within 30 seconds and was stopped.`
- **git missing**: `git was not found on the search path.`

## Methods

### `availability(p) -> Availability` (W-04)

1. git missing → `Unavailable(GitMissing)`.
2. `TopLevel`: exit ≠ 0, or the printed path is not the same directory as `<p>` (device + inode)
   → `Unavailable(NotTopFolder)`.
3. `HeadCommit(p)`: exit ≠ 0 → `Unavailable(NoCommits)`; else `base`.
4. `<p>` has no parent → `Unavailable(NoParent)`.
5. → `Available { base }`.

### `has_uncommitted(p) -> Result<bool, String>`

`Status(p)`; `Ok(entries > 0)`; any failure → `Err(detail)` (the form then shows no note).

### `create(plan) -> Result<(Workspace, Ledger), CreateError>` (W-06, W-07)

| Step | Action | Failure → `CreateError.what` (the `<what failed>` clause) | `detail` |
|---|---|---|---|
| Availability | `availability(p)` must be `Available` | `isolation is no longer available (<reason line without the "Isolation unavailable: " prefix and final period>)` | none |
| Collision | `Branches`, `Worktrees`, fs state of `<root>`, entries of `<parent>` (a case-only variant of `<dirname>-oxherd` other than `<root>` itself collides); `find_collision` | `branch <existing> already exists` / `folder <path> already exists` / `git already has a worktree registered at <path>` | none; a failed listing → `the repository could not be read` + detail |
| SharedFolder | `create_dir(<root>)` when absent | `the folder <root> could not be created` | OS text |
| Branch | `CreateBranch(n, base)` | `the branch oxherd/<n> could not be created` | git text |
| Worktree | `AddWorktree(<target>, n)` | `the worktree <target> could not be created` | git text |

On any failure the gateway runs `rollback(ledger)` before returning; `CreateError` carries the
`RollbackReport`.

Success returns `Workspace { path: <target>, branch: "oxherd/<n>", base, removed: false }`.

### `rollback(ledger) -> RollbackReport`

Reverse order, each step attempted even if an earlier one failed:

1. `worktree_added` or a `Worktrees` record at `<target>` → `RemoveWorktree(<record path, or <target> without a record>, force = true)`.
2. `!target_existed` and `<target>` exists → `WorkspaceFs::remove_created_tree(<target>)`.
3. `branch_created` → `DeleteBranch(n)`.
4. `root_created` → `WorkspaceFs::remove_empty_dir(<root>)`.

Every failure becomes a `Remaining` entry with its verbatim text.

### `inspect(p, workspace) -> Inspection` (W-08, W-09)

1. git missing → `Unverified { "git was not found on the search path." }`.
2. `Branches` (failure → `Unverified`): `branch_tip` = oid of `refs/heads/oxherd/<n>` if listed.
3. `<w>` absent (fs) → `Worktrees` (failure → `Unverified`) for `registered`;
   `unmerged = UnmergedCount([branch_tip])` or 0 without a tip → `FolderGone`.
4. `<w>` present → `HeadCommit(<w>)`, `Status(<w>)`, `UnmergedCount([branch_tip, head])`; any
   failure → `Unverified { detail }`; else `Present`.

### `remove(p, workspace, force) -> RemovalReport` (W-10)

1. `<w>` present → `RemoveWorktree(<w>, force)`; failure → `Remaining::Folder`.
   `<w>` absent → `folder_already_gone = true`; if `Worktrees` has a record at `<w>`,
   `RemoveWorktree(<record path>, false)` → `stale_registration_removed = true` (failure →
   `Remaining::Folder` with the registration's path).
2. Branch listed → `DeleteBranch(n)`; failure → `Remaining::Branch` with `checked_out_at` from the
   `Worktrees` record whose `branch` is `refs/heads/oxherd/<n>`. Branch not listed →
   `branch_already_gone = true`.

No retry, no second `--force` (FR-022).

## Test doubles and isolation

- `ScriptedWorkspaces` (`#[cfg(test)]`, `src/workspace/fake.rs`): implements `WorkspaceGateway`
  with scripted answers per method and records each call; the default in `src/ui/` tests.
- `ScriptedGitRunner` (`#[cfg(test)]`): a `ProcessRunner` returning one scripted
  `ProcessOutput` per call and recording argv and env; drives `GitWorkspaces` unit tests,
  including one injected failure per creation step.
- `FaultyFs` (`#[cfg(test)]`): a `WorkspaceFs` failing a chosen call with a chosen
  `io::ErrorKind` (`PermissionDenied`, `StorageFull`), optionally rewriting a path prefix in
  `canonical_location` (`/var/` → `/private/var/`) so macOS path resolution is tested on Linux.
- Integration: real git in `TempDir` repositories (the `TempDir` is the project's parent, so
  `<project>-oxherd` is removed with it); a recording `git` shim first on `PATH`
  (`tests/common/mod.rs`) logs each argv line and `exec`s the real git; with
  `OXHERD_TEST_GIT_FAIL=<subcommand>` it prints `fatal: could not write: No space left on device`
  and exits 128 for that subcommand. Every test asserts all logged subcommands are in the
  allowed table above.
