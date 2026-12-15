# Contract: Main Screen Changes for Missing Projects

The user-visible contract: header mark, refusals, Delete questions, notices, and keys. Message
texts are exact; tests assert them verbatim. `<name>` is the project or session name as stored,
`<path>` the project path as stored, `<folder>` the session's `Workspace.path`.

## 1. Group header (C-14, FR-007)

The literal word `missing` is the first item after the name, unfolded and folded. Session rows
are unchanged. Other tags keep their order after the counts.

```text
> ▾ api  missing  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0
    Working  build-fix   …
    Working  docs        …
  ▸ web  missing  Starting 0  Working 0  Waiting 1  Idle 0  Exited 0  ! waiting
  ▾ notes  missing  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session
```

- Narrow terminal: the name is cut first (`truncate_name`), so `missing` stays visible as long as
  the counts do.
- The position of the group (order of addition) and selection are unchanged.
- The Unassigned header never shows the mark (C-15).
- The key summary for a missing project's header or session rows is unchanged (C-16, FR-012).

## 2. New session refusal (FR-010, C-6, C-7, C-8)

Trigger: `n` with a missing project's header or one of its session rows selected, or `p` with a
missing project's header selected.

Order of refusals at open time: **missing** → no tool → session limit. The missing check uses
the mark; `p` on a header also probes again (contracts/availability.md §5).

**M-P-MISSING** (one line, in the notice area, dismissed by the next key that is not Quit):

```text
Cannot create a session in "<project name>": its directory <path> no longer exists. Nothing was created. Restore or rename the directory back to <path> and the "missing" mark clears, or, once the project has no sessions, remove it from the list and add it again at its new location.
```

Effects: no form opens; no `SessionGateway` or `WorkspaceGateway` call; no write.

Not refused: `p` on a running session row of a missing project opens the Quick prompt input
(FR-008); Attach and Stop behave as for any session.

## 3. Confirm-time refusal (FR-011, C-9)

Enter in an open new-session form, after name validation and the limit re-check:

| Fresh probe | Result |
|---|---|
| Present | creation continues as today |
| Missing | form stays open with every field kept; M-P-MISSING shown as the form's inline error line; project marked at once; no workspace, no host session, no record, no write |
| Inconclusive | existing M-S-NO-DIR inline with the OS error lines; mark unchanged; nothing created |

## 4. Delete questions (FR-014, FR-015, C-10)

Chosen by `X` on a session row when the session's project is marked missing. No
`WorkspaceGateway` call is made to build either question.

### 4a. `ProjectMissing` — isolated workspace not recorded as removed

**M-P-MISSING-DELETE**:

```text
Could not check "<name>" for uncommitted changes or unmerged commits, because the project directory <path> is missing. Deleting removes the session from the list and leaves its workspace folder <folder> and branch oxherd/<name> in place.
```

While the agent runs (`status.is_live()`), the existing clause is appended to the same line:
` Its agent is still running and will be ended first.`

Keys: `k` → delete the record, keep workspace and branch; every other key cancels.
Key summary: `k Remove session, keep workspace  any other key Cancel` (the existing unverified
summary).

### 4b. `PlainProjectMissing` — no workspace, or workspace recorded as removed

The existing M-S-CONFIRM-DELETE / M-S-CONFIRM-DELETE-RUNNING line, then one added line,
**M-P-MISSING-PLAIN**:

```text
Delete "<name>"? Files are not touched.
The project directory <path> is missing; Delete removes no files.
```

Running variant of the first line: `Delete "<name>"? Its agent is still running and will be ended first. Files are not touched.`

Keys: `y` → delete; every other key cancels. Key summary: the existing
`y Delete  any other key Cancel`.

### 4c. Project available

Unchanged (`Plain`, `Clean`, `Dirty`, `Unverified`, existing texts and keys) (FR-017).

## 5. After confirmation (FR-015, FR-016, C-11, C-12, C-13)

- A running agent is ended first (hang-up, then the existing Stop escalation); then the record is
  removed from the list and from saved state with one write; the host entry is removed if listed.
- No file, directory, worktree, or branch is removed for either question.
- For 4a, after the record is removed, **M-P-MISSING-DELETED** (notice area, next non-Quit key):

```text
Deleted session "<name>". Its workspace folder <folder> and branch oxherd/<name> were not cleaned up because the project directory <path> is missing; remove them yourself if you no longer need them.
```

- For 4b, the existing completion (no extra notice).
- A question answered from 4a or 4b removes only the record even if the directory came back.
- A normal question (4c) answered with a removing choice (`y` on Clean, `d`, `y`) whose project is
  missing at removal time: nothing is removed; the question is asked again as 4a (when the list
  is in Browse mode; an open form or input is not replaced).
- An isolated session of a missing project that ends before it was seen running keeps its
  workspace record; no automatic removal and no git call (C-12).
- After the last session of a missing project is deleted, the group stays, still marked, and
  Remove follows the existing zero-session rule (FR-013, C-17).

## 6. Messages reused unchanged

M-RECHECK-SAVE and M-SAVE-UNCONFIRMED (runtime flag save, contracts/availability.md §3), M-S-NO-DIR
(inconclusive probe on `p` and confirm), M-S-NO-TOOL, M-S-LIMIT (after the missing check).

## 7. Keyboard and key counts (SC-005, FR-020)

| Flow | Keys |
|---|---|
| Refusal | `n` (refused) → any non-Quit key (dismissed): 2 |
| Delete, isolated | `X` → `k`: 2 (plus one key to dismiss the notice: 3) |
| Delete, plain | `X` → `y`: 2 |
