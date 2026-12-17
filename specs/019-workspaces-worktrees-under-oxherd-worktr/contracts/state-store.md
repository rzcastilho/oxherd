# Contract: Saved-State Format 13 and Workspace Record Validation

This contract supersedes the `workspace` validation rule of 004 `contracts/state-store.md` and
raises the format number from 12 (the Diagnostics key binding) to 13. Every other rule of the earlier state-store
contracts is unchanged.

## 1. Format number

- Every write is `"version": 13`. The schema is identical to version 12.
- A file of version 1 to 12 loads exactly as before. It is not rewritten until the first change,
  which writes version 13.
- A file of version 14 or more is `Newer { found }`: the launch stops with the existing message,
  and the file is untouched.

## 2. `workspace` record rule (every version from 4 on)

For session `i` with `isolated: true`, `project_id` → `Project.path` = `p`, `name` = `n`, and the
launch's worktrees root `W` (`$HOME/.oxherd/worktrees` built from the `HOME` text), the record is
valid only if **one** of these holds, as exact text:

| Layout | `workspace.path` | `workspace.branch` |
|--------|------------------|--------------------|
| current | `W/<dirname(p) or "">-<hash(p)>/<n>` | `oxherd/<n>-<hash(p)>` |
| earlier (004) | `<parent(p)>/<dirname(p)>-oxherd/<n>`, only when `p` has a parent and a final component | `oxherd/<n>` |

- `hash(p)` is [workspace-naming.md](./workspace-naming.md) §1.
- A mixed record, for example a current path with an earlier branch, matches neither layout.
- The check is `workspace::layout_matches`. The store does not format branch or path text.
- On a mismatch, the damage reason is:

  ```text
  sessions[<i>]: "workspace" (path "<path>", branch "<branch>") matches neither the current nor the earlier layout
  ```

  The existing damaged-state path follows: the file is renamed to `state.json.damaged-<ts>[-N]`,
  defaults are written, and running sessions are rediscovered.
- `workspace.base` and `workspace.removed` rules are unchanged.

## 3. Loader signature

```text
store::load(state_file: &Path, worktrees: &Path) -> LoadOutcome
store::load_or_create(location: &StateLocation, clock: &dyn Clock) -> Result<LoadedState, LaunchError>
    // passes location.worktrees
store::import_legacy(location: &StateLocation, legacy_dir: Option<&Path>)
    -> Result<Option<PathBuf>, LaunchError>
    // oxherd-home.md §3
```

## 4. Examples

`HOME=/home/u`, project `/work/app`, session `fix-login`:

| path | branch | result |
|------|--------|--------|
| `/home/u/.oxherd/worktrees/app-70467eff/fix-login` | `oxherd/fix-login-70467eff` | valid (current) |
| `/work/app-oxherd/fix-login` | `oxherd/fix-login` | valid (earlier) |
| `/work/app-oxherd/fix-login` | `oxherd/fix-login-70467eff` | damaged (mixed) |
| `/home/u/.oxherd/worktrees/app-70467eff/fix-login` | `oxherd/fix-login` | damaged (mixed) |
| `/home/u/.oxherd/worktrees/app-70467eff/fix-login` | `oxherd/other-70467eff` | damaged |
| `/home/link/.oxherd/worktrees/app-70467eff/fix-login` (written under another `HOME` text) | `oxherd/fix-login-70467eff` | damaged (accepted edge case) |
