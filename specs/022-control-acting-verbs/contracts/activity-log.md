# Contract: Activity Log — `control_request` Entries for Actions

Extends `specs/021-control-read-verbs/contracts/activity-log.md`. Line layout, field order, and the
recording place (`App::serve_control`) are unchanged. Types are in
[data-model.md](../data-model.md) §8.

## 1. Values

| Field | Values |
|---|---|
| `verb` | `list`, `output`, `send`, `spawn`, `stop`, `unknown` |
| `session` | `send`, `stop`: the session argument as given. `spawn`: `<project argument>/<name argument>`, both as given. |
| `outcome` | `ok`, `failed` |
| `reason` | only when `failed`; the complete list below |

Failure codes (snake_case, fixed):

| Code | Verbs | Meaning |
|---|---|---|
| `unknown_session` | output, send, stop | no session matches |
| `ambiguous_session` | output, send, stop | more than one session matches |
| `screen_unreadable` | output | (021) |
| `output_gone` | output | (021) |
| `malformed_request` | unknown | (021; now also the per-verb size rule and action field rules) |
| `unknown_verb` | unknown | (021) |
| `bad_name` | unknown | request **file** name is not a request id (021) |
| `answer_not_written` | any | (021) |
| `unassigned_session` | send | target is an Unassigned session |
| `bad_prompt` | send, spawn | prompt refused by C-4 / C-20 |
| `session_stopping` | send | target is being stopped or deleted |
| `session_ended` | send, stop | target is Exited, or its agent has ended (send) |
| `prompt_already_held` | send | Starting target already holds a prompt |
| `not_saved` | send, spawn | the held prompt or the new session could not be saved |
| `host_failed` | send, spawn, stop | the session host could not be asked, or refused the input / creation |
| `unknown_project` | spawn | no project matches |
| `ambiguous_project` | spawn | more than one project matches |
| `project_missing` | spawn | project directory missing or cannot be checked |
| `tool_unavailable` | spawn | no tool installed, or the requested tool is unknown or not installed |
| `session_limit` | spawn | the session limit is reached |
| `invalid_name` | spawn | the session name breaks a name rule (incl. taken) |
| `workspace_failed` | spawn | the workspace could not be created |
| `signal_failed` | stop | the polite end signal could not be sent |

Examples:

```json
{"time":"2026-12-17T10:00:00.000Z","kind":"control_request","verb":"send","session":"fix-login","outcome":"ok"}
{"time":"2026-12-17T10:00:01.000Z","kind":"control_request","verb":"spawn","session":"api/fix-login","outcome":"ok"}
{"time":"2026-12-17T10:00:02.000Z","kind":"control_request","verb":"spawn","session":"api/x y","outcome":"failed","reason":"session_limit"}
{"time":"2026-12-17T10:00:03.000Z","kind":"control_request","verb":"stop","session":"fix-login","outcome":"ok"}
{"time":"2026-12-17T10:00:04.000Z","kind":"control_request","verb":"send","session":"old","outcome":"failed","reason":"session_ended"}
```

## 2. Recording rules

- Exactly one `control_request` entry per served request (FR-023).
- The entries the same action writes on the main screen are written before it, by the shared
  cores: `prompt_sent`; `error` with `action: send_prompt` (`PromptFailed`); `session_created`;
  `workspace_created`; `session_stopped`; `error` with `action` `create_session`,
  `create_workspace`, `rollback_workspace`, or `stop_session`.
- A refusal before any main-screen step (project, prompt, limit, name, unknown session,
  Unassigned target) adds only the control entry (US5-2).
- `already_stopping` is `ok` and adds no `session_stopped` entry.
- No entry holds prompt text, screen text, the raw request, a host failure message, or any free
  text: the entry type has no field for them (architecture rule
  `activity_never_names_prompt_or_screen_types`).
