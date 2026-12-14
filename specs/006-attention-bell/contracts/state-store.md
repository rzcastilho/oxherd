# Contract: Saved state version 6

**Feature**: `006-attention-bell` | Research: B-07, B-08 | Previous: [005 state-store](../../005-live-status-claude-code/contracts/state-store.md)

Everything from version 5 is unchanged (atomic write, modes `0600`/`0700`, project and session
rules, damaged-copy naming, the newer-version refusal). This contract lists only what version 6
adds.

## Format

```json
{
  "version": 6,
  "next_project_id": 2,
  "projects": [ … as in version 5 … ],
  "next_session_id": 3,
  "sessions": [ … as in version 5 … ],
  "settings": {
    "bell_enabled": true
  }
}
```

- `settings` — required object in version 6. Later settings (DM-4) join this record.
- `settings.bell_enabled` — required, JSON `true` or `false`.
- Unknown fields, inside `settings` too, are ignored when loading and not written back.
- Key order in writes: `version`, `next_project_id`, `projects`, `next_session_id`, `sessions`,
  `settings` (serde field order of `SavedState`).

## Load classification

| File | Outcome | `bell_enabled` | Rewritten at load? |
|---|---|---|---|
| none | `Missing` → default written (version 6) | `true` | yes (as today) |
| version 1–5, valid by its own rules | `Valid` | `true` (inserted before deserializing) | no; the first change writes version 6 |
| version 6, valid | `Valid` | as stored | no |
| version 6, `settings` absent | `Damaged` | `true` (defaults) | copy kept aside, default written |
| version 6, `settings.bell_enabled` absent | `Damaged` | `true` | as above |
| version 6, `bell_enabled` not a boolean (`"yes"`, `1`, `null`, …) or `settings` not an object | `Damaged` | `true` | as above |
| version 7 or more | `Newer` → launch refuses, file untouched | — | no |
| unreadable / not JSON / other damage | `Damaged` (existing rule) | `true` | as today |

## Damaged reasons

The reason shown in the damaged-state notice is serde_json's message, verbatim, as for every other
field of the session and project records:

- absent record: ``missing field `settings` ``
- absent value: ``missing field `bell_enabled` ``
- wrong type: e.g. `invalid type: string "yes", expected a boolean`, `invalid type: null, expected a boolean`

Tests assert the `Damaged` outcome, that the copy exists, and that the reason contains
`settings` or `bell_enabled` for the two missing cases and `expected a boolean` for a wrong type.

## Writes

- Every write is version 6 and holds `settings.bell_enabled` equal to the value loaded at launch
  (`App.settings`), for every write site: project changes, session creation, status changes,
  delete, the launch recheck and reconcile writes (FR-014, US5-4).
- No other bell data is written: no last-bell time, interval, attach state, or baseline
  (FR-015). The privacy sentinel test of 005 keeps passing: no agent output in the state directory.
- The bell itself never causes a write. A tick that rings and changes statuses writes once, as in
  005; a tick that rings nothing writes the same bytes.

## Error text

`LaunchError::StateFromNewerVersion` names supported version 6 (the 005 text with `5` → `6`).
