# Contract: JSON Documents

All documents are UTF-8 JSON, field names in snake_case, `version` 1. Callers MUST ignore fields
they do not know, so later waves can add fields. Entities are in
[data-model.md](../data-model.md); the channel is in [control-channel.md](./control-channel.md).

## 1. Request (`requests/<id>.json`, written by the client)

```json
{"version": 1, "verb": "list"}
{"version": 1, "verb": "output", "session": "web/fix-login"}
```

Validation, first failure wins (C-12):

| Condition | Result |
|---|---|
| more than 65,536 bytes | `malformed request` |
| not UTF-8 | `malformed request` |
| not a JSON object | `malformed request` |
| `verb` missing or not a string | `malformed request` |
| `verb` = `output` and `session` missing or not a string | `malformed request` |
| `verb` not `list` or `output` | `unknown verb "<verb>"` |

Unknown fields are ignored; `version` is not checked in version 1.

## 2. Answer (`responses/<id>.json`, written by the manager)

Success:

```json
{"version": 1, "id": "4242-1797239287000000000-a1b2", "ok": true, "document": { … }}
```

Failure:

```json
{"version": 1, "id": "4242-1797239287000000000-a1b2", "ok": false,
 "error": {"failed": "no session matches \"fix-logn\"",
           "unchanged": "nothing was changed",
           "next": "run oxherd ctl list to see the session names"}}
```

`error.detail` (string) is present only when the message has detail lines
([cli.md](./cli.md) §4). The client prints `document` to stdout, or renders `error` to stderr.

## 3. List document (stdout of `oxherd ctl list`)

```json
{
  "version": 1,
  "projects": [
    {
      "name": "web",
      "path": "/home/u/src/web",
      "missing": false,
      "sessions": [
        {"name": "fix-login", "project": "web", "tool": "claude", "status": "waiting",
         "status_seconds": 90,
         "location": {"kind": "workspace", "branch": "oxherd/fix-login",
                      "path": "/home/u/.oxherd/worktrees/web-1a2b/fix-login", "removed": false}},
        {"name": "docs", "project": "web", "tool": "antigravity", "status": "working",
         "status_seconds": 12,
         "location": {"kind": "directory", "path": "/home/u/src/web"}}
      ]
    },
    {"name": "api", "path": "/home/u/src/api", "missing": false, "sessions": []}
  ],
  "unassigned": [
    {"name": "oxherd-17", "project": null, "tool": null, "status": "working",
     "status_seconds": 300, "location": null}
  ]
}
```

| Field | Type | Values / rule |
|---|---|---|
| `projects[]` | array | main-screen project order |
| `projects[].name` | string | display name (may contain `/`, not unique) |
| `projects[].path` | string | project directory |
| `projects[].missing` | bool | directory found missing by the latest check |
| `projects[].sessions[]` | array | creation order; `[]` when none |
| `…sessions[].name` | string | session name |
| `…sessions[].project` | string | project display name |
| `…sessions[].tool` | string | `claude`, `antigravity` |
| `…sessions[].status` | string | `starting`, `working`, `waiting`, `idle`, `exited` |
| `…sessions[].status_seconds` | integer or null | whole seconds in the status, same as the main screen; `null` when unknown |
| `…sessions[].location.kind` | string | `directory` or `workspace` |
| `location.path` | string | directory: project directory; workspace: workspace directory |
| `location.branch` | string | workspace only |
| `location.removed` | bool | workspace only; `true` when it was removed automatically |
| `unassigned[]` | array | host sessions with no record, main-screen order |
| `unassigned[].name` | string | exact host handle |
| `unassigned[].project`, `.tool`, `.location` | null | always null |
| `unassigned[].status` | string | `working` or `exited` |

## 4. Output document (stdout of `oxherd ctl output <session>`)

```json
{"version": 1, "session": "web/fix-login", "status": "waiting", "source": "screen",
 "lines": ["Do you want to run this command?", "❯ 1. Yes", "  2. No"]}
```

| Field | Type | Values / rule |
|---|---|---|
| `session` | string | `<project>/<session>`, or the Unassigned handle |
| `status` | string | as in §3 |
| `source` | string | `screen` (visible screen of a session that is not Exited), `final` (final output of an Exited session) |
| `lines` | array of string | rows top to bottom, plain text without escape sequences; full text the host returns, no extra truncation (C-9) |

## 5. Encoding guarantees

- Quotes, backslashes, line breaks, control characters, and non-ASCII text in names or lines are
  escaped by `serde_json`; a JSON parser reads back the identical strings (SC-008, edge cases).
- The printed document is one line followed by `\n`.
