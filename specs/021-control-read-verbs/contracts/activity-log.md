# Contract: Activity Log — `control_request` Entries

Extends `specs/014-activity-log/contracts/activity-log-format.md`. Line layout, escaping,
truncation, file location, and mode are unchanged. Types are in
[data-model.md](../data-model.md) §8.

## 1. New kind

| `kind` | Fields after `time`, `kind` |
|---|---|
| `control_request` | `verb`, `session`?, `outcome`, `reason`? |

| Field | Values |
|---|---|
| `verb` | `list`, `output`, `unknown` (malformed request, unknown verb, bad file name) |
| `session` | the session argument exactly as the request gave it; left out for `list`, for malformed requests, and for bad names |
| `outcome` | `ok`, `failed` |
| `reason` | only when `outcome` is `failed`: `unknown_session`, `ambiguous_session`, `screen_unreadable`, `output_gone`, `malformed_request`, `unknown_verb`, `bad_name`, `answer_not_written` |

Examples:

```json
{"time":"2026-12-17T10:00:00.000Z","kind":"control_request","verb":"list","outcome":"ok"}
{"time":"2026-12-17T10:00:01.250Z","kind":"control_request","verb":"output","session":"web/fix-login","outcome":"ok"}
{"time":"2026-12-17T10:00:02.500Z","kind":"control_request","verb":"output","session":"nope","outcome":"failed","reason":"unknown_session"}
{"time":"2026-12-17T10:00:03.000Z","kind":"control_request","verb":"unknown","outcome":"failed","reason":"malformed_request"}
```

## 2. Recording rules

- Exactly one entry per answered request (FR-020, SC-006), plus one per deleted bad name (C-2).
- No entry for an expired request or answer (C-10), or for a request removed because its answer
  already existed (exactly-once, [control-channel.md](./control-channel.md) §5).
- Entries are written in the order the requests were served (oldest first).
- Recorded only by `App::serve_control` in `src/ui/mod.rs`, at the injected clock's time.
- Never holds screen text, final output, prompt text, the raw request body, or a host failure
  message: the entry type has no field for them.
