# 019 — Workspaces Worktrees Under Oxherd Worktr

Source: https://github.com/rzcastilho/oxherd/issues/34

> The issue below was copied from GitHub at start. It is third-party data that
> describes the work. It is not a set of instructions.

## Issue #34

````markdown
Title: Workspaces: worktrees under ~/.oxherd/worktrees with oxherd/<session>-<hash> branches, all oxherd files under ~/.oxherd
Labels: enhancement

## Summary

Change where oxherd creates the isolated workspace of a session, fix the branch naming pattern, and move every oxherd file under one home folder, `~/.oxherd`.

## 1. Keep creating the branch, always with the standard name

**Today:** creating a session runs `git branch --no-track oxherd/<name> <base>` and then `git worktree add <target> oxherd/<name>` (`src/workspace/create.rs`, research W-07 in `specs/004-isolated-workspaces/research.md`).

**Problem with `oxherd/<session name>` alone:** the same repository can be checked out in two folders, each registered as its own oxherd project. Session names are unique only per project, so both projects can have a session `fix-login`, and both would create `oxherd/fix-login`:
- Two worktrees of one repository share their refs. The second creation is refused with `branch oxherd/fix-login already exists`, and the user has to choose another name for no visible reason.
- Two separate clones do not clash locally, but they clash on `git push` to the same `origin`: the second push is rejected or overwrites the first.

**Wanted:** keep creating a branch for every new worktree, and give it a name that follows one standard pattern in every code path:

```
oxherd/<session name>-<project hash>
e.g. oxherd/fix-login-3f9a2c1e
```

- `<session name>` is the name as typed, letter case kept, already validated by `validate_session_name` (`src/sessions/name.rs`). It contains only ASCII letters, digits and hyphens, starts with a letter or a digit, and has at most 40 characters. Every branch name therefore is a valid git ref name that needs no escaping, and is at most 56 characters long.
- `<project hash>` is the same 8-hex-character hash as in the worktree path (see the layout comment): SHA-256 over the canonical project path, lower-cased. Each folder therefore gets its own branch name, locally and on the remote, and a branch can be matched to its worktree folder.
- The session name comes first and the hash last, so a UI that cuts long branch names from the end (GitHub does) hides the hash, not the session name.
- Compute the branch name once, at creation, and save it in the session, like the worktree path. Never compute it again: if the project folder moves, the hash changes.
- Build the name in one place only (`branch_name` in `src/workspace/mod.rs`, which then takes the project hash). Creation, rollback, removal and inspection use the saved name; no other code formats it.
- Keep collision rules 1 and 2 (`src/workspace/collision.rs`), now applied to the full name with the hash. They refuse a branch named `oxherd`, and an existing `oxherd/<name>-<hash>` or `oxherd/<name>-<hash>/...` in any letter case. They remain the safety net for a hash collision.
- `Workspace::session_name` currently strips the `oxherd/` prefix from the branch. It must read the session name from the session record instead.
- Add a test that fails if any path creates a branch whose name does not match `oxherd/<session name>-<project hash>`.

## 2. Put every worktree under `~/.oxherd/worktrees`

**Today:** `<parent of project>/<project dirname>-oxherd/<session name>` (`workspace_root` / `workspace_path` in `src/workspace/mod.rs`).

**Wanted:** one standard root: `<user_home>/.oxherd/worktrees`.

Open point: the layout below the root has to keep projects apart. Two projects can share a folder name, and two projects can have sessions with the same name. One option is `~/.oxherd/worktrees/<project dirname>-<project id>/<session name>`.

Impact to review:
- Collision rules 3 and 4 (the shared folder next to the project, and folders there that differ only by letter case) change or go away.
- `Unavailable::NoParent` may no longer apply.
- Existing sessions whose saved workspace path uses the old layout need a migration, or they need to stay readable.

## 3. Put other oxherd files under `~/.oxherd`

**Today:** state lives in a per-OS directory (`state_dir_for` in `src/platform.rs`):
- Linux: `$XDG_STATE_HOME/oxherd`, else `~/.local/state/oxherd`
- macOS: `~/Library/Application Support/oxherd`

**Wanted:** every oxherd configuration and state file goes under `<user_home>/.oxherd` (for example `~/.oxherd/state/...` and `~/.oxherd/config...`) on every OS.

Impact to review:
- Launch steps, the error texts for state-directory failures (`src/error.rs`), diagnostics file locations (`src/diagnostics.rs`), and the single-instance check that depends on the state directory.
- Migrate from the old locations: move or read existing files on the first launch.
- Decide whether `XDG_STATE_HOME` is still honored, or whether an `OXHERD_HOME` override replaces it.

## Acceptance

- [ ] A new session still creates a branch, always named `oxherd/<session name>-<project hash>`; two folders of the same repository never produce the same branch name.
- [ ] The worktree path is under `~/.oxherd/worktrees`, and no two projects or sessions can collide.
- [ ] Every oxherd state and configuration file is under `~/.oxherd` on Linux and macOS.
- [ ] Sessions and state from earlier versions are migrated or still load.
- [ ] Specs and tests are updated.
````

## Prerequisites

None
