# Contract: On-disk state store (version 4)

Covers: FR-011, FR-012, FR-024, FR-025, clarification "Which saved-state version does this slice
write?".

Delta over [003 state-store contract](../../003-sessions/contracts/state-store.md). Location,
modes (`0700` / `0600`), atomic write protocol, commit point, damaged-copy naming, and instance
guard are unchanged. The format stays internal.

> **Superseded by 019 (2026-12-17)**: for `workspace.path` and `workspace.branch` the validation below accepts
> the layout shown (old) or the 019 layout (`<home>/.oxherd/worktrees/<project folder name>-<hash>/<name>`
> and `oxherd/<name>-<hash>`); anything else is damaged state. The saved-state version is raised by 019.
> See the [019 state-store contract](../../019-workspaces-worktrees-under-oxherd-worktr/contracts/). The text below is kept as history.

## `state.json` format (version 4)

Fields in this order; each session gains `workspace` after `isolated`:

```json
{
  "version": 4,
  "next_project_id": 2,
  "projects": [
    { "id": 1, "name": "api", "path": "/home/dev/code/api", "repository": true, "folded": false }
  ],
  "next_session_id": 3,
  "sessions": [
    {
      "id": 1,
      "project_id": 1,
      "name": "notes",
      "tool": "claude",
      "isolated": false,
      "workspace": null,
      "handle": "oxherd-1",
      "status": "exited",
      "created_at": 1797239287
    },
    {
      "id": 2,
      "project_id": 1,
      "name": "fix-login",
      "tool": "claude",
      "isolated": true,
      "workspace": {
        "path": "/home/dev/code/api-oxherd/fix-login",
        "branch": "oxherd/fix-login",
        "base": "55100d24a492c8a038d7c2018ce0d40b09876d31",
        "removed": false
      },
      "handle": "oxherd-2",
      "status": "working",
      "created_at": 1797239300
    }
  ]
}
```

Default: as 003 with `"version": 4`.

| Field | Type | Required | Rule |
|---|---|---|---|
| `version` | unsigned integer | yes | `4` when written by this build |
| `sessions[].isolated` | boolean | yes | `true` iff `workspace` is an object |
| `sessions[].workspace` | object or `null` | yes (v4) | `null` for a non-isolated session |
| `workspace.path` | string | yes | Exactly `<parent of project path>/<final component of project path>-oxherd/<name>` |
| `workspace.branch` | string | yes | Exactly `oxherd/<name>` |
| `workspace.base` | string | yes | 40 or 64 characters of `[0-9a-f]` |
| `workspace.removed` | boolean | yes | `true` after the automatic removal (FR-012) |
| other fields | — | — | 003 rules unchanged |

Never stored: changed-file counts, unmerged-commit counts, availability, the uncommitted note,
the "not yet observed" set, delete choices in progress (FR-025).

## Load classification (replaces the 003 table)

| Input | Outcome |
|---|---|
| file absent | `Missing` → write the version-4 default |
| unreadable / empty / not JSON / bad `version` | `Damaged` (001) |
| `version == 1` / `version == 2` | as 003 (zero sessions); **not rewritten** |
| `version == 3`, valid by 003 rules | `Valid`; every session `workspace = None`; **not rewritten** until the first change, which writes version 4 |
| `version == 3`, invalid | `Damaged` (003 reasons) |
| `version == 4`, every rule holds | `Valid`, no write at load |
| `version == 4`, body does not deserialize | `Damaged`, serde error verbatim |
| `version == 4`, a rule fails | `Damaged`, reason below |
| `version > 4` | `Newer` → file untouched, exit 1 (001 message, `supported` = 4) |

Validation reasons for version 4: the 003 table with the `isolated` row replaced by these rows,
checked in this position (after `tool`, before `handle`), first failure reported:

| Rule broken | Reason text |
|---|---|
| `isolated` true, `workspace` null | `sessions[<i>]: "isolated" is true but "workspace" is null` |
| `isolated` false, `workspace` object | `sessions[<i>]: "isolated" is false but "workspace" is set` |
| path | `sessions[<i>]: "workspace.path" "<path>" is not "<expected>"` |
| branch | `sessions[<i>]: "workspace.branch" "<branch>" is not "oxherd/<name>"` |
| base | `sessions[<i>]: "workspace.base" "<base>" is not a full hexadecimal commit id` |

A damaged file is preserved aside and the default is loaded (001). Workspaces of a preserved file
are not touched (they become untracked leftovers; a later session with the same name meets a
collision, spec Assumptions "Interrupted operations").

## Writes (additions to the 003 table)

| Trigger | Content change | On a failure before the commit point |
|---|---|---|
| Create confirmed with isolation (workspace created, host accepted) | append session with `isolated: true` and `workspace` | agent killed, host entry removed, workspace rolled back; inline 003 M-S-START-SAVE + ` The isolated workspace was removed again.` |
| Poll found an unobserved isolated session ended and untouched, removal succeeded | status `exited` and `workspace.removed = true`, in the poll's single write | applied in memory; M-S-SAVE-STATUS (files already removed; next Delete takes the FR-021 "already gone" path) |
| Delete (any choice) after the re-check | session removed — **before** any git removal | nothing removed; record kept; M-S-SAVE-DELETE |

## Verification

`tests/state_store.rs`: version-4 default bytes; a version-3 file loads with zero isolated sessions
and its bytes unchanged until the first change; a version-5 file is `Newer` with `supported 4`;
one fixture per new reason row; round trip of an isolated session; `src/store/mod.rs` unit tests
for `ObjectId` length and case rules (40 and 64 accepted, 39, 41, upper case, non-hex refused).
