# Contract: Saved state version 5

Covers: FR-024, FR-025, FR-026, US6, SC-009, SC-010. Research: L-13.

Delta over [004 state-store contract](../../004-isolated-workspaces/contracts/state-store.md).
Location, file modes (`0600`/`0700`), atomic write, damaged copies, the instance guard, and the
newer-version refusal are unchanged.

## Format

`version` is `5`. Each session object gains `status_since`:

```json
{
  "version": 5,
  "next_project_id": 2,
  "projects": [{"id": 1, "name": "api", "path": "/home/u/api", "repository": true, "folded": false}],
  "next_session_id": 3,
  "sessions": [
    {"id": 1, "project_id": 1, "name": "fix-login", "tool": "claude", "isolated": false,
     "workspace": null, "handle": "oxherd-1", "status": "waiting", "status_since": 1797239287,
     "created_at": 1797239000},
    {"id": 2, "project_id": 1, "name": "docs", "tool": "claude", "isolated": false,
     "workspace": null, "handle": "oxherd-2", "status": "exited", "status_since": null,
     "created_at": 1797239100}
  ]
}
```

| Field | Type | Required | Values |
|---|---|---|---|
| `sessions[].status` | string | yes | `"starting"`, `"working"`, `"waiting"`, `"idle"`, `"exited"` |
| `sessions[].status_since` | integer ≥ 0 or `null` | yes in v5 (may be `null`) | Wall-clock seconds the status began |

Never saved: the low-confidence flag, previews, screen text or hashes, pending verdicts, any agent
output (FR-024, FR-025).

## Load classification

| File version | Result |
|---|---|
| 1, 2 | Unchanged (003/004) |
| 3 | Unchanged, plus every session gets `status_since = null`; not rewritten until the first change |
| 4 | Every session gets `status_since = null`; not rewritten until the first change |
| 5 | Validated as below |
| ≥ 6 | Newer: launch refused, file untouched; message says `this build supports 5` |

## Validation reasons (new or changed)

| Rule | Reason text |
|---|---|
| status | `sessions[<i>]: "status" "<status>" is not "starting", "working", "waiting", "idle" or "exited"` |
| status_since missing (v5) | serde's `missing field \`status_since\`` text (as for `workspace` in v4) |
| status_since type | serde's type error text |

The five statuses are accepted for every version ≥ 3. An unsupported `tool` value stays damaged
(003 rule, research L-15).

## Writes

| Trigger | Written | On failure |
|---|---|---|
| Observation tick in which ≥ 1 displayed status changed (detected change and/or Exited from liveness) | One write with all of that tick's changes | Statuses kept in memory; `StateWrite` notice M-S-SAVE-STATUS (003) |
| Tick with only marker, preview, or time changes | Nothing | — |
| Session created | Record with `status: "starting"`, `status_since: created_at` (003 creation write) | 003 rules |
| `w` unfolds a folded project | 002 fold write | 002 rules |
| Launch reconciliation (003 step 5b) found ended sessions | One write, as in 003, `status_since` = launch time for those | M-S-SAVE-STATUS |

At most one write per tick (FR-025).

## Privacy check (SC-009)

Integration test: a fake agent screen contains the sentinel `OXHERD-SENTINEL-7f3a` and raw
escape sequences; after observing it, no file under the state directory contains the sentinel or
byte `0x1b`.
