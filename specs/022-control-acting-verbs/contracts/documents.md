# Contract: JSON Documents (send, spawn, stop)

Extends `specs/021-control-read-verbs/contracts/documents.md`. All documents are UTF-8 JSON,
snake_case field names, `version` 1; callers MUST ignore unknown fields. Entities are in
[data-model.md](../data-model.md) §2 and §7.

## 1. Requests (`requests/<id>.json`)

```json
{"version": 1, "verb": "send", "session": "api/fix-login", "prompt": "yes, run the tests"}
{"version": 1, "verb": "spawn", "project": "api", "name": "fix-login"}
{"version": 1, "verb": "spawn", "project": "/home/u/src/api", "name": "quick-look",
 "tool": "antigravity", "isolation": false, "prompt": "read the README"}
{"version": 1, "verb": "stop", "session": "fix-login"}
```

Field rules:

| Verb | Field | Type | Required | Default |
|---|---|---|---|---|
| `send` | `session` | string | yes | — |
| `send` | `prompt` | string | yes | — |
| `spawn` | `project` | string | yes | — |
| `spawn` | `name` | string | yes | — |
| `spawn` | `tool` | string | no | user's default tool, else first installed |
| `spawn` | `isolation` | boolean | no | `true` |
| `spawn` | `prompt` | string | no | no initial prompt |
| `stop` | `session` | string | yes | — |

Validation, first failure wins (C-15):

| Condition | Result |
|---|---|
| more than 262,144 bytes | `malformed request` |
| not UTF-8 | `malformed request` |
| not a JSON object | `malformed request` |
| `verb` missing or not a string | `malformed request` |
| `verb` not `send` or `spawn`, and more than 65,536 bytes | `malformed request` |
| a required field missing, or a listed field of the wrong type | `malformed request` |
| `verb` not `list`, `output`, `send`, `spawn`, `stop` | `unknown verb "<verb>"` |

The writer encodes non-ASCII as raw UTF-8 (no `\u` escapes for non-ASCII).

## 2. Answers

The envelope is unchanged: `{"version":1,"id":…,"ok":true,"document":{…}}` or
`{"version":1,"id":…,"ok":false,"error":{"failed","unchanged","next","detail"?}}`. The client
prints `document` as one compact line to stdout.

## 3. `send` document

```json
{"version": 1, "session": "api/fix-login", "delivery": "sent"}
{"version": 1, "session": "api/new-task", "delivery": "held"}
```

| Field | Type | Meaning |
|---|---|---|
| `session` | string | resolved full name `<project>/<name>` |
| `delivery` | `"sent"` \| `"held"` | `sent`: the session host accepted the input now. `held`: kept as the pending prompt of a Starting session, delivered at its first Idle. Neither means the agent read it (C-6). |

## 4. `spawn` document

```json
{"version": 1, "session": "api/fix-login", "project": "api", "project_path": "/home/u/src/api",
 "tool": "claude",
 "location": {"kind": "workspace", "branch": "oxherd/fix-login-1a2b3c",
              "path": "/home/u/.oxherd/worktrees/api/fix-login", "removed": false},
 "prompt_pending": true}
{"version": 1, "session": "api/quick-look", "project": "api", "project_path": "/home/u/src/api",
 "tool": "antigravity", "location": {"kind": "directory", "path": "/home/u/src/api"},
 "prompt_pending": false}
```

| Field | Type | Meaning |
|---|---|---|
| `session` | string | `<project display name>/<name>`; `<name>` is the trimmed name as saved |
| `project` | string | project display name |
| `project_path` | string | project directory; `<project_path>/<name>` names the session without ambiguity |
| `tool` | `"claude"` \| `"antigravity"` | the tool started (C-9) |
| `location` | object | 021 `location` (`directory` with `path`, or `workspace` with `branch`, `path`, `removed`) |
| `prompt_pending` | boolean | an initial prompt is held for the first Idle |

## 5. `stop` document

```json
{"version": 1, "session": "api/fix-login", "outcome": "stopping"}
{"version": 1, "session": "api/fix-login", "outcome": "already_stopping"}
{"version": 1, "session": "oxherd-7", "outcome": "exited"}
```

| Field | Type | Meaning |
|---|---|---|
| `session` | string | `<project>/<name>`, or the handle of an Unassigned session |
| `outcome` | `"stopping"` \| `"already_stopping"` \| `"exited"` | the sequence started now / was already running / the agent had already ended and the session is now Exited (C-13) |

## 6. Guarantees

- No answer, document, or error ever contains prompt text (FR-024, SC-006).
- Names with quotes, spaces, or non-ASCII characters read back identically through a standard
  JSON parser (SC-009).
