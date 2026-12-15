# Contract: Saved State — Format Version 7

**Feature**: `007-quick-prompt` | Extends [006 state-store](../../006-attention-bell/contracts/state-store.md).
Research: Q-08.

## 1. Schema (version 7)

The top-level keys and their order are unchanged:

`version` (7), `next_project_id`, `projects`, `next_session_id`, `sessions`, `settings`.

The session record has one new required key, `pending_prompt`, after `created_at`:

```json
{
  "id": 3,
  "project_id": 1,
  "name": "fix-login",
  "tool": "claude",
  "isolated": true,
  "workspace": { "path": "…", "branch": "…", "base": "…", "removed": false },
  "handle": "oxherd-3",
  "status": "starting",
  "status_since": 1765700000,
  "created_at": 1765700000,
  "pending_prompt": "run the tests and fix what fails"
}
```

- `pending_prompt` is a **required** key in version 7. Its value is `null` when nothing is held,
  which is the normal case.
- A non-null value is a JSON string that satisfies the `PromptText` invariants (data-model §1):
  - not whitespace-only;
  - ≤ 50,000 Unicode scalar values;
  - no control character other than `\n` and `\t`;
  - no `\n` after the last non-whitespace character.
- It is the only place where prompt text is ever written (FR-020, SC-006).
- File and directory modes are unchanged (`0600` / `0700`), and writes stay atomic.

## 2. Load classification

| File | Outcome |
|---|---|
| Version 1–2 | As before (no sessions). Valid. |
| Version 3–6, valid | Valid. Each session gets `pending_prompt: null`, plus the 004, 005, and 006 insertions. The file is **not rewritten** until the first change. |
| Version 7, valid | Valid, as stored. |
| Version 7, a session without `pending_prompt` | Damaged: serde's text verbatim (``missing field `pending_prompt` ``). |
| Version 7, `pending_prompt` not a string or null | Damaged: serde's text verbatim (for example `invalid type: integer `5`, expected a string`). |
| Version 7, `pending_prompt` violates an invariant | Damaged: `sessions[<i>]: "pending_prompt" <reason>`, where `<reason>` is one of `is empty`, `is longer than 50000 characters`, `contains a control character`, `ends with a line break`. The reason never quotes the value. |
| Version 7, `pending_prompt` non-null on an `exited` session | Valid. The prompt is dropped in memory, never delivered, and removed by the next write. |
| Version ≥ 8 | Newer: launch stops, the file is untouched, and the message says `this build supports 7`. |
| Damaged (any version) | Existing rule: preserved aside, defaults loaded, running sessions rediscovered. The held prompt in it is lost and never sent. |

## 3. Writes

- Every write is version 7, and every session record carries `pending_prompt`.
- **When the prompt is set**:
  - in the creation save of a session made with an initial prompt (all-or-nothing with the
    session);
  - in the save of a Quick prompt held for a Starting session.
- **When it is cleared to `null`**:
  - in the tick save that precedes its delivery, which runs strictly before the send;
  - in the save of an Exited change;
  - in the save at Stop or Delete confirmation.
- **When it is set again**: only after a failed send, in a second save of the same tick.
- A tick still writes at most once, unless a held-prompt send failed in that tick.
- The settings record and every other key are unchanged.

## 4. Invariant for at-most-once (FR-012)

A `pending_prompt` found in the file at launch has never been sent. A sequence that could send it
twice is impossible, because the send happens only after a successful save that cleared it.
