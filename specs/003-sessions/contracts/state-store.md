# Contract: On-disk state store (version 3)

Covers: FR-010, FR-013, FR-014, FR-023, FR-025, FR-027, FR-028, US3 scenarios 3–6, US5 scenario 2.

Delta over [002 state-store contract](../../002-projects/contracts/state-store.md). Location,
directory contents, file modes (`0700` directory, `0600` files), the atomic write protocol, the
commit point (rename), damaged-copy naming, and the instance guard are unchanged. The format stays
internal (not a user contract).

## `state.json` format (version 3)

UTF-8 JSON object, pretty-printed, trailing newline. Fields in this order:

```json
{
  "version": 3,
  "next_project_id": 2,
  "projects": [
    {
      "id": 1,
      "name": "api",
      "path": "/home/dev/code/api",
      "repository": true,
      "folded": false
    }
  ],
  "next_session_id": 3,
  "sessions": [
    {
      "id": 1,
      "project_id": 1,
      "name": "fix-login",
      "tool": "claude",
      "isolated": false,
      "handle": "oxherd-1",
      "status": "exited",
      "created_at": 1797239287
    },
    {
      "id": 2,
      "project_id": 1,
      "name": "session-1",
      "tool": "claude",
      "isolated": false,
      "handle": "oxherd-2",
      "status": "working",
      "created_at": 1797239300
    }
  ]
}
```

Default (first launch, or after a damaged file is preserved):

```json
{
  "version": 3,
  "next_project_id": 1,
  "projects": [],
  "next_session_id": 1,
  "sessions": []
}
```

| Field | Type | Required | Rule |
|---|---|---|---|
| `version` | unsigned integer | yes | `3` when written by this build |
| `next_project_id`, `projects[]` | — | yes | 002 rules, unchanged |
| `next_session_id` | unsigned integer | yes (v3) | `≥ 1`; greater than every session `id`; never decreases |
| `sessions` | array | yes (v3) | Order = order of creation (oldest first), all projects mixed |
| `sessions[].id` | unsigned integer | yes | `≥ 1`, unique |
| `sessions[].project_id` | unsigned integer | yes | Equal to the `id` of an entry of `projects` |
| `sessions[].name` | string | yes | 1–40 characters of `[A-Za-z0-9-]`, first not `-`; unique within its project after ASCII lower-casing |
| `sessions[].tool` | string | yes | `"claude"` |
| `sessions[].isolated` | boolean | yes | `false` |
| `sessions[].handle` | string | yes | Exactly `"oxherd-<id>"` |
| `sessions[].status` | string | yes | `"working"` or `"exited"` |
| `sessions[].created_at` | unsigned integer | yes | Seconds since the Unix epoch |
| any other field | any | no | Ignored on load, not written back |

Never stored: environment names or values, credentials, prompts, agent output, pane pids,
selection, stop progress.

## Load classification (replaces the 002 table)

| Input | Outcome |
|---|---|
| file absent | `Missing` → write the version-3 default |
| unreadable / empty / not JSON / bad `version` | `Damaged` (001 reasons, unchanged) |
| `version == 1` | `Valid`, zero projects and sessions; **not rewritten** |
| `version == 2`, valid by 002 rules | `Valid`, its projects, zero sessions, `next_session_id = 1`; **not rewritten**; a `sessions` field, if any, is ignored |
| `version == 2`, invalid by 002 rules | `Damaged` (002 reasons) |
| `version == 3`, body deserializes and every rule holds | `Valid` → no write at load (reconciliation may write, see below) |
| `version == 3`, body does not deserialize | `Damaged`, reason = serde error verbatim |
| `version == 3`, a rule fails | `Damaged`, reason below |
| `version > 3` | `Newer` → file untouched, exit 1 (001 message, `supported` = 3) |

Validation reasons (exact; `<i>` is the index in `sessions`), checked after the 002 project
rules, in this order, first failure reported:

| Rule broken | Reason text |
|---|---|
| `next_session_id == 0` | `"next_session_id" is 0` |
| id 0 | `sessions[<i>]: "id" is 0` |
| id ≥ counter | `sessions[<i>]: "id" <id> is not below "next_session_id" <n>` |
| duplicate id | `sessions[<i>]: "id" <id> is used twice` |
| unknown project | `sessions[<i>]: "project_id" <p> is not a registered project` |
| invalid name | `sessions[<i>]: "name" is invalid: <name rule text from main-screen contract M-S-NAME-*>` |
| duplicate name | `sessions[<i>]: "name" "<name>" is used twice in project <p> (names ignore letter case)` |
| tool | `sessions[<i>]: "tool" "<tool>" is not a supported tool` |
| isolated | `sessions[<i>]: "isolated" is true, which this version does not support` |
| handle | `sessions[<i>]: "handle" "<handle>" is not "oxherd-<id>"` |
| status | `sessions[<i>]: "status" "<status>" is not "working" or "exited"` |

A damaged file is preserved aside and the default is loaded (001). Agents still running in the
namespace are not listed and not touched (FR-029); their handles are skipped by later creations
(research S-02).

## Writes

Every write serializes the whole state (both lists) through 002's `StateSink`. The rename is the
commit point; `SaveError { committed: true }` applies the change and raises the 002 unconfirmed
notice.

| Trigger | Content change | On a failure before the commit point |
|---|---|---|
| Create confirmed (host accepted) | append session (`working`), `next_session_id = id + 1`, project `folded = false` | agent killed and host entry removed; nothing applied; inline M-S-START-SAVE |
| Liveness poll / after attach found ≥ 1 ended | those sessions → `exited`, one write per poll | statuses applied in memory; `StateWrite` notice M-S-SAVE-STATUS |
| Stop ended | session → `exited` | same as above |
| Delete ended | session removed | record kept in memory (status `exited` if it ended); `StateWrite` notice M-S-SAVE-DELETE |
| Launch reconciliation (step 5b) changed ≥ 1 status | those sessions → `exited`, one write | statuses applied in memory; M-S-SAVE-STATUS |
| Project add / rename / fold / remove (002) | as 002, sessions carried unchanged | as 002 |
| Quit, crash, kill | none | — |

Remove project (002) stays refused while `sessions` holds any entry with that `project_id`,
including `exited` ones.

## Verification

`tests/state_store.rs`: default v3 bytes; v1 and v2 files load with zero sessions and their bytes
are unchanged after launch; every reason row above with an exact damaged-copy reason; `version: 4`
is newer; `0600` after a session write; no environment value of the test process (a sentinel)
appears in `state.json` after creating a session.
