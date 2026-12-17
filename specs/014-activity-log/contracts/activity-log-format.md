# Contract: Activity Log File Format

This is the external interface of the feature: the file a developer reads with ordinary text
tools (SC-008). The format is the same on Linux and macOS (FR-015). Types are in
[data-model.md](../data-model.md), and the rationale is in [research.md](../research.md).

## 1. Location and access

| Item | Contract |
|---|---|
| Path | `<state dir>/activity.log`. The state dir is the one `state.json` lives in. |
| Linux state dir | `$XDG_STATE_HOME/oxherd` when that variable is an absolute path, otherwise `$HOME/.local/state/oxherd` |
| macOS state dir | `$HOME/Library/Application Support/oxherd` |
| Mode | `0600` before every entry is written. A wider mode is narrowed. |
| Network | None. The file is never sent anywhere, and nothing listens (FR-017). |
| Writer | Only the running manager. Nothing is written while it is closed. |

## 2. Line layout

- The file is UTF-8 text made of lines, and each line ends with `\n` (U+000A).
- Each line is one JSON object (JSON Lines). A complete line is at most **4,096 bytes**, including
  its `\n`.
- Field order is fixed: `time`, `kind`, then the fields of that kind in the order of §3. An
  optional field that has no value is left out. It is never written as `null` or `""`.
- Every value is a JSON string.
- `time` is UTC, RFC 3339, with milliseconds and a `Z` suffix, for example
  `2026-12-16T23:54:08.123Z`. The time comes from the injected clock.
- Lines are in the order the actions happened. Two lines with the same `time` are in action order.

### Escaping

Inside every string value:

| Character | Written as |
|---|---|
| `"` | `\"` |
| `\` | `\\` |
| U+0008, U+0009, U+000A, U+000C, U+000D | `\b`, `\t`, `\n`, `\f`, `\r` |
| Other U+0000 to U+001F | `\u00XX` (lower-case hex) |
| U+007F, U+0080 to U+009F | `\u007f`, `\u0080` to `\u009f` |
| U+2028, U+2029 | ` `, ` ` |
| Anything else | Literal UTF-8 |

No raw character from the escaped rows ever appears in the file. A logged value therefore can
never start a second line (FR-011).

### Truncation

When a line would be longer than 4,096 bytes:

- The value with the longest encoded length is cut first. On a tie, the later field is cut first.
- The cut is at a UTF-8 character boundary, and the value then ends with `…[truncated]`.
- Then the next longest value is cut, if the line is still too long.
- `time` and `kind` are never cut. The line is always valid JSON (FR-012).

## 3. Kinds

`?` marks an optional field.

| `kind` | Fields after `time`, `kind` |
|---|---|
| `session_created` | `session`, `project`, `tool` |
| `session_stopped` | `session`, `project`? |
| `session_deleted` | `session`, `project`?, `workspace`?, `branch`?, `path`? |
| `workspace_created` | `session`, `project`, `branch`, `path` |
| `workspace_removed` | `session`, `project`, `branch`, `path` |
| `prompt_sent` | `session`, `project` |
| `status_changed` | `session`, `project`, `from`, `to` |
| `error` | `action`, `session`?, `project`?, `branch`?, `path`?, `message` |
| `error` (prompt) | `action` = `send_prompt`, `session`, `project`, `reason` |

Field values:

| Field | Values |
|---|---|
| `tool` | `claude`, `antigravity` |
| `from`, `to` | `starting`, `working`, `waiting`, `idle`, `exited` (never equal) |
| `workspace` | `removed`, `kept`, `partly_removed`. When it is present, `branch` and `path` are present too. |
| `action` | `create_session`, `create_workspace`, `rollback_workspace`, `stop_session`, `delete_session`, `remove_workspace`, `send_prompt` |
| `reason` | One of the six fixed texts in [data-model.md §4](../data-model.md#4-promptfailure) |
| `project` | Absent only for an Unassigned session (a tmux session with no record) |

Never present in any line (FR-006 to FR-008):

- prompt text, or any part, length, or hash of it;
- agent output, screen content, or preview text;
- the underlying message of a prompt-delivery failure.

### Example lines

```text
{"time":"2026-12-16T23:54:08.120Z","kind":"workspace_created","session":"fix-login","project":"api","branch":"oxherd/fix-login","path":"/home/u/src/api-oxherd/fix-login"}
{"time":"2026-12-16T23:54:08.123Z","kind":"session_created","session":"fix-login","project":"api","tool":"claude"}
{"time":"2026-12-16T23:54:10.500Z","kind":"status_changed","session":"fix-login","project":"api","from":"starting","to":"working"}
{"time":"2026-12-16T23:55:00.000Z","kind":"prompt_sent","session":"fix-login","project":"api"}
{"time":"2026-12-16T23:55:03.000Z","kind":"error","action":"send_prompt","session":"fix-login","project":"api","reason":"the session host refused the input"}
{"time":"2026-12-16T23:58:41.010Z","kind":"session_deleted","session":"fix-login","project":"api","workspace":"partly_removed","branch":"oxherd/fix-login","path":"/home/u/src/api-oxherd/fix-login"}
{"time":"2026-12-16T23:58:41.200Z","kind":"workspace_removed","session":"fix-login","project":"api","branch":"oxherd/fix-login","path":"/home/u/src/api-oxherd/fix-login"}
{"time":"2026-12-16T23:58:41.230Z","kind":"error","action":"remove_workspace","session":"fix-login","project":"api","branch":"oxherd/fix-login","message":"error: the branch 'oxherd/fix-login' is not fully merged.\nIf you are sure you want to delete it, run 'git branch -D oxherd/fix-login'."}
{"time":"2026-12-16T23:59:00.000Z","kind":"session_stopped","session":"oxherd-7"}
```

## 4. Size bound

| Rule | Contract |
|---|---|
| Limit | 1,048,576 bytes (a fixed constant, not a setting) |
| After every write | File size ≤ limit (FR-013) |
| When an append would exceed the limit, or the file is already over it | Keep the newest whole lines that fit in 786,432 bytes together with the new line, and drop the rest |
| Rewrite | Temp file `activity.log.tmp` (mode `0600`), fsync, rename, directory fsync. An interrupted trim leaves the previous `activity.log` readable. |
| Partial last line (interrupted append) | A `\n` is written before the next entry. The partial line is then an ordinary line, and a trim drops it, oldest first. |
| Unknown content (another build, hand edits, non-UTF-8) | Treated as ordinary lines. It never stops the manager. |
| Archives | None. There is a single file (A-4). |

## 5. Failure behavior

If the file cannot be written (disk full, directory unwritable, path is a directory, file deleted):

- the action being logged completes exactly as it would without the log;
- no notice is shown and nothing about the failure is logged;
- the manager does not exit;
- the next entry tries again and creates the file again if it is missing (FR-018).

## 6. Out of contract

There is no in-manager viewer, verbosity level, export, rotation setting, or remote reporting
(FR-021). The diagnostic command that prints the log path is feature observability 002 (A-11).
