# Contract: Workspace Naming, Location, Collisions, and Git Commands

This contract supersedes the parts of 004 `contracts/git-gateway.md` and 004 `data-model.md` that
fix the workspace path, the branch name, and the `NoParent` reason. Everything not named here is
unchanged from 004.

## 1. Project hash

```text
hash(project) = lower_hex( SHA-256( UTF-8( to_lowercase(Project.path) ) ) )[0..8]
```

- The input is the saved `Project.path` text: no trailing `/`, no added newline. The lower-casing
  is Rust `str::to_lowercase`.
- Known answers, which tests MUST assert:

| `Project.path` | hash |
|----------------|------|
| `/work/app` | `70467eff` |
| `/Work/App` | `70467eff` |
| `/home/dev/code/api` | `46dad666` |

- `src/workspace/sha256.rs::digest` MUST equal the FIPS 180-4 known answers:
  - `""` → `e3b0c442…b855`;
  - `"abc"` → `ba7816bf…15ad`;
  - the 448-bit message `abcdbcde…nopq` → `248d6a61…06c1`;
  - one million `a` → `cdc76e5c…c7d0`.

  It MUST also equal the `sha2` dev-dependency for every message length from 0 to 130 bytes.

## 2. Names built at creation (only in `src/workspace/mod.rs`)

| Value | Format | Example (`HOME=/home/u`, project `/work/app`, name `Fix-Login`) |
|-------|--------|------------------------------------------------------------------|
| worktrees root | `<HOME>/.oxherd/worktrees` (from `StateLocation.worktrees`) | `/home/u/.oxherd/worktrees` |
| project folder | `<worktrees>/<final component of project or "">-<hash>` | `/home/u/.oxherd/worktrees/app-70467eff` |
| worktree path | `<project folder>/<session name>` | `/home/u/.oxherd/worktrees/app-70467eff/Fix-Login` |
| branch | `oxherd/<session name>-<hash>` | `oxherd/Fix-Login-70467eff` |

- The session name keeps its typed case. The hash is always lower-case.
- A project at `/` gives the project folder `<worktrees>/-<hash>`. The path is absolute, so git
  never reads it as an option.
- These values are computed once in `Ledger::for_plan` and copied into the `Workspace` that
  `create` returns. No other code computes them.
- **Source rule** (FR-020): outside `#[cfg(test)]` code and `//` comments, the text `oxherd/`
  appears in no `.rs` file under `src/` except `src/workspace/mod.rs`. The text `".oxherd"` appears
  only in `src/platform.rs`.

## 3. Collision pre-check (in order; the first match refuses, and nothing is created)

All comparisons are made after `to_lowercase`. `B` is the branch from §2, `R` the worktrees root,
`P` the project folder, `T` the worktree path. The decisions use `git for-each-ref` and
`git worktree list --porcelain -z` output only.

| # | Condition | `<what failed>` text |
|---|-----------|----------------------|
| 1 | a local branch equals `oxherd` | `branch <existing> already exists` |
| 2 | a local branch equals `B`, or starts with `B/` | `branch <existing> already exists` |
| 3 | `P` exists and is not a folder | `folder <P> already exists` |
| 4 | an entry of `R` equals `P`'s name after lower-casing and is not `P` itself (case-sensitive volume) | `folder <R>/<entry> already exists` |
| 5 | an entry of `P` equals the session name | `folder <P>/<entry> already exists` |
| 6 | git lists a worktree whose canonical location equals `T`'s, whether or not its folder exists | `git already has a worktree registered at <listed path>` |

- `R` absent: rule 4 has no entries to check. `P` absent: rule 5 has no entries to check.
- `R` or `P` unreadable: the step `Collision` fails with `the folder <path> could not be read` and
  the OS text.
- A legacy branch `oxherd/<name>` does **not** match rule 2 for `oxherd/<name>-<hash>`. The
  duplicate-name check of the session form (per project) still refuses a name already in use.

## 4. Git argument vectors (changed rows only)

Every vector still starts with `-C <dir>`. `<branch>` is the saved `Workspace.branch` or
`Ledger.branch`. It is never rebuilt from the session name.

| Operation | argv after `-C <dir>` |
|-----------|-----------------------|
| `CreateBranch { project, branch, base }` | `branch --no-track <branch> <base>` |
| `AddWorktree { project, worktree, branch }` | `worktree add <worktree> <branch>` |
| `DeleteBranch { project, branch }` | `branch -D <branch>` |
| `UnmergedCount { project, tips, branch }` | `rev-list --count <tips…> --not --exclude=<branch> --branches --remotes` |

There is no new operation. The forbidden set (merge, rebase, push, pull, fetch, stash, reset) is
unchanged, and the guard `workspace_never_names_forbidden_git_ops` still holds.

## 5. Creation and rollback

The order is: availability, collision pre-check (§3), `ProjectFolder`, `Branch`, `Worktree`.

`ProjectFolder`:

1. If `R` is absent, `create_dir(R)` and `ledger.worktrees_created = true`.
2. If `P` is absent, `create_dir(P)` and `ledger.root_created = true`.

A failure of either step gives `the folder <path> could not be created` plus the OS text.

The rollback runs in reverse: the worktree, a partial `T` that this attempt made, the branch
(`DeleteBranch { branch: ledger.branch }`), then `P` with `remove_empty_dir`, only if
`root_created`, then `R` with `remove_empty_dir`, only if `worktrees_created`. A failed attempt
therefore leaves no folder it made (SC-007). An `R` that existed before the attempt, and
`~/.oxherd`, are never removed by rollback. Delete never removes `P`, `R`, or `~/.oxherd`.

## 6. Availability

The checks run in order, and the first failure is the answer:

1. `GitMissing`: `Isolation unavailable: git was not found on the search path.`
2. `NotTopFolder`: `Isolation unavailable: <path> is not the top folder of a git repository.`
3. `NoCommits`: `Isolation unavailable: the repository has no commits yet.`

`NoParent` and its line `… has no parent folder for the workspace folder.` no longer exist. A
project at `/` that is a repository with a commit is `Available`.

## 7. Removal, inspection, display

- `remove` and `inspect` use `workspace.path` and `workspace.branch` exactly as saved. A legacy
  record removes `<parent>/<dirname>-oxherd/<name>` and `oxherd/<name>`. The empty legacy
  `-oxherd` folder is left in place, as in 004.
- The Delete question, the workspace column, and the keep/stale flows show `workspace.branch` as
  saved.
- `Remaining::Branch.name` is the saved branch.
