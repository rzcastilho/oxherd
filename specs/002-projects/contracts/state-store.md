# Contract: On-disk state store (version 2)

Covers: FR-006, FR-013, FR-016, FR-017, FR-018, SC-003, SC-004, US1 scenario 6, US2 scenario 4.

Delta over [001 state-store contract](../../001-walking-skeleton/contracts/state-store.md).
Location, directory contents, file modes, the atomic write protocol, damaged-copy naming, and the
instance guard are unchanged. The format stays internal (not a user contract).

## `state.json` format (version 2)

UTF-8 JSON object, pretty-printed (`serde_json::to_vec_pretty`), trailing newline. Fields in this
order:

```json
{
  "version": 2,
  "next_project_id": 3,
  "projects": [
    {
      "id": 1,
      "name": "api",
      "path": "/home/dev/code/api",
      "repository": true,
      "folded": false
    },
    {
      "id": 2,
      "name": "notes",
      "path": "/home/dev/notes",
      "repository": false,
      "folded": true
    }
  ]
}
```

Default (first launch, or after a damaged file is preserved):

```json
{
  "version": 2,
  "next_project_id": 1,
  "projects": []
}
```

| Field | Type | Required | Rule |
|---|---|---|---|
| `version` | unsigned integer | yes | `2` when written by this build |
| `next_project_id` | unsigned integer | yes (v2) | `≥ 1`; greater than every project `id` |
| `projects` | array | yes (v2) | Order = order of addition (oldest first) |
| `projects[].id` | unsigned integer | yes | `≥ 1`, unique |
| `projects[].name` | string | yes | Equal to its own trim, non-empty, no Cc character, ≤ 255 scalar values |
| `projects[].path` | string | yes | Absolute; unique after Unicode lower-casing |
| `projects[].repository` | boolean | yes | — |
| `projects[].folded` | boolean | yes | — |
| any other field (top level or project) | any | no | Ignored on load, not written back |

Never stored: session counts, selection, scroll position, credentials, prompts, agent output.

## Load classification (replaces the 001 table)

| Input | Outcome |
|---|---|
| file absent | `Missing` → write the version-2 default |
| read error other than not-found | `Damaged` |
| zero bytes; not JSON; not an object; `version` missing / not an unsigned integer / `0` | `Damaged` (001 reasons, unchanged) |
| `version == 1` | `Valid`, zero projects, `next_project_id = 1`; other fields ignored; **file not rewritten** |
| `version == 2`, body deserializes and every rule above holds | `Valid` → no write |
| `version == 2`, body does not deserialize | `Damaged`, reason = serde error verbatim |
| `version == 2`, a rule above fails | `Damaged`, reason names the entry (examples below) |
| `version > 2` | `Newer` → file untouched, exit 1 (001 message, `supported` = 2) |

Validation reasons (exact):

| Rule broken | Reason text |
|---|---|
| `next_project_id == 0` | `"next_project_id" is 0` |
| id 0 | `projects[<i>]: "id" is 0` |
| id ≥ `next_project_id` | `projects[<i>]: "id" <id> is not below "next_project_id" <n>` |
| duplicate id | `projects[<i>]: "id" <id> duplicates projects[<j>]` |
| relative path | `projects[<i>]: "path" is not absolute: <path>` |
| duplicate path key | `projects[<i>]: "path" duplicates projects[<j>] (<path of j>)` |
| bad name | `projects[<i>]: "name" is empty`, `… contains control characters`, `… is longer than 255 characters`, `… has surrounding whitespace` |

`<j>` is the earlier index; the first broken rule in array order is reported.

## When the file is written

| Event | Write | On failure |
|---|---|---|
| Launch, `Missing` or `Damaged` | default (001 behavior) | launch fails `StateUnusable` (001) |
| Launch, re-check changed ≥ 1 repository flag | full state, once | flags kept in memory, `StateWrite` notice, launch continues |
| Add (new path) | full state | not applied; input stays open with inline save error |
| Add (duplicate) | none | — |
| Rename (changed name) | full state | not applied; input stays open with inline save error |
| Rename (unchanged after trim) | none | — |
| Fold toggle | full state | not applied; `StateWrite` notice |
| Remove (confirmed with `y`) | full state | not applied; `StateWrite` notice |
| Cancel, refusal, navigation, Quit, Ctrl+C | none | — |

Every write is a full `write_atomic` of `state.json` (temp → fsync → rename → dir fsync). The
rename is the commit point:

| Failure point | `SaveError.committed` | In memory | Message |
|---|---|---|---|
| before or at temp create / write / fsync / rename | `false` | old list kept | save-failed text ([main-screen.md](./main-screen.md) M-SAVE) |
| directory fsync after rename (error kind other than `Unsupported`/`InvalidInput`) | `true` | new list applied | unconfirmed-save text (M-SAVE-UNCONFIRMED) |

## Interruption guarantee (SC-004)

For each of add, rename, fold, remove and for each `WriteStep` (`TempCreated`, `TempWritten`,
`TempFlushed`, `Renamed`, `DirFlushed`), a hook error after that step leaves `state.json`
loadable as `Valid`: the previous state if the stop came before `Renamed`, the new state from
`Renamed` on. Verified with `FileSink::with_hook` in `tests/projects.rs`.

## Files outside the state directory (FR-016, FR-022, SC-005)

The manager never creates, modifies, renames, or deletes anything outside its state directory.
Project directories are only read (`realpath`, `stat`, `opendir`/`readdir` of the first entry,
`stat` of `.git`). Verified by a recursive snapshot (paths, types, modes, bytes) of each project
directory before and after add, re-check, and remove, and by the architecture guard that keeps
file-deletion calls inside `src/store/`.
