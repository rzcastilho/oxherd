# Contract: Main screen with isolated workspaces

Covers: FR-001…FR-004, FR-009…FR-012, FR-015…FR-018, FR-020…FR-023, FR-026, US1–US5.

Delta over [003 main-screen contract](../../003-sessions/contracts/main-screen.md). Everything not
named here (browse keys, attach, stop, notices order, 003 messages) is unchanged. Texts marked
(spec) are copied from the spec; the others are plan-defined and follow FR-026 (what happened,
what was left unchanged, what to do next, verbatim underlying text).

Placeholders: `<name>` session name; `<path>` project path; `<root>` `<parent>/<dirname>-oxherd`;
`<target>` `<root>/<name>`; `<branch>` `oxherd/<name>`; `<os>` verbatim git or OS text on its own
line(s); `<n>`, `<m>` counts.

## Session row

```text
<marker>    <symbol> <Status>  <name>  <tool>  <location>[  stopping…]
```

| Session | `<location>` |
|---|---|
| no workspace | `project dir` |
| workspace present (`removed == false`) | `oxherd/<name>` |
| workspace removed automatically | `workspace removed` |

Narrowing (W-20): rows with `oxherd/<name>` or `workspace removed` drop the tool column, then the
location column, then truncate the name with `…`. Rows with `project dir` keep the 003 order.

Example (100 columns):

```text
  ▾ api  Starting 0  Working 1  Waiting 0  Idle 0  Exited 2
>     ● Working  fix-login  Claude Code  oxherd/fix-login
      ○ Exited  quick  Claude Code  workspace removed
      ○ Exited  notes  Claude Code  project dir
```

## New-session form

```text
New session in "<project name>"
  Tool: Claude Code
> Name: <text>
  Isolated workspace: on
[Uncommitted changes in <path> are not carried into the workspace.]
[Another agent is running in <path>; both agents will share its files.]
[<inline error lines>]
```

| Line | When | Text |
|---|---|---|
| switch, enabled | isolation available | `<focus>Isolated workspace: on` or `<focus>Isolated workspace: off`; `<focus>` is `> ` when focused, else two spaces |
| switch, disabled | isolation unavailable | `  Isolated workspace: off` (never focused) |
| M-W-UNAVAILABLE-GIT (spec) | under the disabled switch | `Isolation unavailable: git was not found on the search path.` |
| M-W-UNAVAILABLE-TOP (spec) | same | `Isolation unavailable: <path> is not the top folder of a git repository.` |
| M-W-UNAVAILABLE-COMMITS (spec) | same | `Isolation unavailable: the repository has no commits yet.` |
| M-W-UNAVAILABLE-PARENT (spec) | same | `Isolation unavailable: <path> has no parent folder for the workspace folder.` |
| M-W-UNCOMMITTED | switch on and the open-time check found changes | `Uncommitted changes in <path> are not carried into the workspace.` |
| M-S-SHARED (003, spec) | switch off or disabled, and `shares_project_dir` | unchanged 003 text |

### Form keys (replaces the 003 table where they differ)

| Key | Effect |
|---|---|
| `Tab` / `Shift+Tab` | Next / previous enabled field, cycling Tool → Name → Isolated (Isolated skipped when disabled) |
| `Space` on Isolated | Toggle the switch; the note and the shared-files warning follow at once |
| `Space` on Name | Types a space (002 input) |
| `Enter` | Confirm (sequence below) |
| `Esc`, `Ctrl+C` | 003, unchanged |

Key summary in the form: `Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel` when
isolation is available; the 003 text when it is not.

### Confirm sequence

1. Name rules, limit, tool, project directory — 003, unchanged (inline lines, form stays open).
2. Switch off or disabled → 003 creation in the project directory, unchanged.
3. Switch on → gateway `create` ([git-gateway.md](./git-gateway.md)). Failure → `CreateFailed`
   dialog (below); form closes.
4. Host query, host create, save — 003; any failure: agent ended as 003, workspace rolled back,
   form stays open with the 003 inline lines, the summary line ending in
   ` The isolated workspace was removed again.` (spec) — or M-W-ROLLBACK if the rollback left
   something.
5. Success: session selected, row shows `oxherd/<name>`, form closes.

## Creation-failure dialog (`Mode::CreateFailed`)

```text
Could not create an isolated workspace for "<name>": <what failed>. Nothing was created and the repository is unchanged.
<os>
n Different name  p Run in project directory  any other key Cancel
```

| Id | Text |
|---|---|
| M-W-CREATE-FAILED (spec) | `Could not create an isolated workspace for "<name>": <what failed>. Nothing was created and the repository is unchanged.` + `<os>` when there is one |
| M-W-ROLLBACK | `Could not create an isolated workspace for "<name>": <what failed>. Undoing the attempt also failed; these remain: <comma-separated paths and branches>. Remove them yourself, or press n or p to continue without them.` + `<os>` of each failed undo step |

`<what failed>` values: [git-gateway.md](./git-gateway.md) `create` table.

Keys: `n` reopens the form with the same tool, name, and switch state, focus on Name, availability
and the uncommitted check run again; `p` creates a non-isolated session with the same name and
tool (003 sequence; on failure the form reopens with switch off and the 003 inline lines);
`Enter`, `Esc`, and every other key cancel with nothing created or written. `Ctrl+C` quits.

Key summary: `n Different name  p Run in project directory  any other key Cancel`.

## Delete decisions (`Mode::ConfirmDelete(DeleteDecision)`)

| Decision | Text (input area) | Keys | Key summary |
|---|---|---|---|
| `Plain` (no workspace, or removed) | 003 M-S-CONFIRM-DELETE / M-S-CONFIRM-DELETE-RUNNING (spec) | `y` | `y Delete  any other key Cancel` |
| `Clean`, Exited | M-W-CONFIRM-CLEAN (spec): `Delete "<name>"? Its workspace and branch oxherd/<name> will be removed.` | `y` | same |
| `Clean`, not Exited | M-W-CONFIRM-CLEAN-RUNNING: `Delete "<name>"? Its agent is still running and will be ended first. Its workspace and branch oxherd/<name> will be removed.` | `y` | same |
| `Dirty` | M-W-DIRTY (spec): `"<name>" has <n> changed files and <m> unmerged commits that exist nowhere else.` (singular `1 changed file`, `1 unmerged commit`; a clause with count 0 omitted, with its `and`) — followed by ` Its agent is still running and will be ended first.` when not Exited | `k` keep, `d` delete everything | `k Keep workspace and branch  d Delete everything  any other key Cancel` |
| `Unverified` | M-W-UNVERIFIED: `Could not verify the workspace of "<name>", so it will not be deleted. Its folder <target> and branch oxherd/<name> are left as they are.` + `<os>` | `k` remove session, keep workspace | `k Remove session, keep workspace  any other key Cancel` |

Only the listed key (no modifiers) acts; `Enter`, `Esc`, and every other key cancel with nothing
changed. Paste, mouse, focus, resize keep the dialog.

Exact composition of M-W-DIRTY (the spec template with the zero-count clause removed; the
trailing `that exist nowhere else` always stays):

| changed | unmerged | Text |
|---|---|---|
| 3 | 0 | `"fix-login" has 3 changed files that exist nowhere else.` |
| 0 | 2 | `"fix-login" has 2 unmerged commits that exist nowhere else.` |
| 1 | 1 | `"fix-login" has 1 changed file and 1 unmerged commit that exist nowhere else.` |

## Delete effects

| Choice | Effect |
|---|---|
| `y` (Plain) | 003, unchanged; no git, no file removal |
| `y` (Clean) / `d` (Dirty) | agent alive → 003 stop with `StopThen::Delete`; when ended (or at once): re-check (FR-018) → if more than told or unverifiable, reopen the decision with the new values; else save without the session (failure → M-S-SAVE-DELETE, nothing removed) → `remove(force = false for y, true for d)` → report |
| `k` (Dirty / Unverified) | agent alive → stop first; then save without the session (failure → M-S-SAVE-DELETE); workspace untouched; no notice |

## Messages after Delete (`Session` notices)

| Id | When | Text |
|---|---|---|
| M-W-GONE-BRANCH (spec) | folder gone, leftover branch removed | `Deleted "<name>". Its workspace folder <target> was already gone; removed the stale registration and the leftover branch oxherd/<name>.` (`the stale registration and ` dropped when git had none) |
| M-W-GONE-ALL (spec) | folder and branch gone | `Deleted "<name>". Its workspace folder <target> and branch oxherd/<name> were already gone; removed the stale registration.` (`; removed the stale registration` dropped when git had none) |
| M-W-REMAINS | any removal step failed | `Deleted "<name>", but part of its workspace could not be removed. Still on disk: <items>. Nothing else was changed. Remove them yourself when you no longer need them.` + `<os>` per failed step; `<items>` is a comma-separated list of `folder <path>` and `branch oxherd/<name> (checked out at <path>)` / `branch oxherd/<name>` |
| M-W-AUTO-REMAINS | automatic removal step failed | `The agent in "<name>" ended before it changed anything, but its workspace could not be removed. Still on disk: <items>. The session is Exited; press X to delete it.` + `<os>` |

A clean Delete where everything was present and removed shows no notice (spec clarification).
The automatic removal that succeeds shows no notice; the row says `workspace removed`.

## Browse keys (changes)

| Key | Isolated session, workspace present | Isolated session, workspace removed |
|---|---|---|
| `X` | inspect → decision as above | `Plain` decision (003 text, no git) |
| `Enter` (Exited) | 003 M-S-EXITED | 003 M-S-EXITED |
| `S` | 003, unchanged — the workspace is never touched by Stop | 003 |

## Verification

`TestBackend` snapshots in `src/ui/render.rs` for: each row location at 100, 40, and 24 columns;
the form with switch on, off, disabled (one per reason), with and without the note and warning;
the creation-failure dialog with and without `<os>` and with M-W-ROLLBACK; each delete decision;
each Delete notice. Key tables are tested by feeding `KeyEvent`s in `src/ui/mod.rs` tests.
