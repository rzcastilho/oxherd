# Data Model: Control Interface — Send Prompts, Start and Stop Sessions

Phase 1 of [plan.md](./plan.md). Wire shapes are in [contracts/documents.md](./contracts/documents.md);
rationale is in [research.md](./research.md). Entities of
`specs/021-control-read-verbs/data-model.md` are unchanged unless listed here. This feature adds
no field to `state.json`: the pending prompt, the session record, and the workspace record are the
existing ones.

## 1. Invocation (`src/control/args.rs`)

`CtlVerb` gains three variants (CA-01):

| Variant | From arguments | Notes |
|---|---|---|
| `Send { session, prompt }` | `ctl send <session> <prompt>` | `session` non-empty; `prompt` any UTF-8, may be empty or start with `-` |
| `Spawn { project, name, tool, isolation, prompt }` | `ctl spawn <project> <name> [--tool <t>] [--no-isolation] [--prompt <text>]` | options in any order, each at most once; `isolation` is `false` only with `--no-isolation`; `tool`/`prompt` are `None` when the option is absent |
| `Stop { session }` | `ctl stop <session>` | `session` non-empty |

`CtlVerb::acts()` is `true` for the three variants above and `false` for `List` and `Output`.
Every other shape is `Usage` (FR-007): missing or extra positional arguments, a repeated option,
`--tool` or `--prompt` as the last argument, any unknown argument beginning with `-` after the
names, an empty `session`/`project`/`name`, any non-UTF-8 argument, and `delete`, `cleanup`,
`settings`.

## 2. Request (`src/control/mod.rs`)

`Request { version: u64, verb: RequestVerb }`, with

| `RequestVerb` | Required fields | Optional fields | Size limit |
|---|---|---|---|
| `List` | — | — | 64 KiB |
| `Output { session }` | `session: string` | — | 64 KiB |
| `Send { session, prompt }` | `session: string`, `prompt: string` | — | 256 KiB |
| `Spawn { project, name, tool, isolation, prompt }` | `project: string`, `name: string` | `tool: string`, `isolation: bool` (default `true`), `prompt: string` | 256 KiB |
| `Stop { session }` | `session: string` | — | 64 KiB |

Validation, first failure wins (C-15): more than 262,144 bytes → malformed; not UTF-8 →
malformed; not a JSON object → malformed; `verb` missing or not a string → malformed; verb not
`send`/`spawn` and more than 65,536 bytes → malformed; a required field missing, or any listed
field of the wrong type → malformed; verb not one of the five → unknown verb. A `tool` string that
names no tool, an empty `prompt`, and an empty `name` are **not** malformed: they are checked by
the verb's rules and get a normal error answer.

Constants: `MAX_REQUEST_BYTES = 65_536`, `MAX_ACTION_REQUEST_BYTES = 262_144`. The manager reads
at most `MAX_ACTION_REQUEST_BYTES + 1` bytes of any request file.

## 3. Accepted prompt (`src/control/prompt.rs`)

`accept(raw: &str) -> Result<PromptText, PromptRefusal>` (CA-05):

1. `\r\n` → `\n`, then lone `\r` → `\n`;
2. remove each `\n` after the last character that is not ` `, `\t`, or `\n`;
3. `PromptText::parse`: refuse empty or whitespace-only (`is empty`), more than 50,000 scalars
   (`is longer than 50000 characters`), any control character other than `\n`/`\t`
   (`contains a control character`).

`PromptRefusal(PromptTextError)`: `Debug` and `Display` never hold the text. The `PromptText`
value flows only to `SessionGateway::send_text` or into `Session.pending_prompt`.

## 4. Spawn decision (manager, `src/ui/control_actions.rs`)

`StartSpec { tool: ToolId, isolated: bool, prompt: Option<PromptText> }`, shared with the form
path (CA-07). Derived for a control request in the order of C-21:

| Step | Input | Rule | Failure code |
|---|---|---|---|
| 1 | `project` | `resolve_project`: display name (ASCII case ignored) or path by `PathKey` (letter case ignored, one trailing `/` stripped) | `unknown_project`, `ambiguous_project` |
| 2 | `prompt` (when present) | `prompt::accept` | `bad_prompt` |
| 3 | project path | `dir_state` is `Present` | `project_missing` |
| 4 | `tool` | installed list non-empty; `ToolId::parse(tool)` and installed; default: `settings.default_tool` if installed, else first installed | `tool_unavailable` |
| 5 | session count | `sessions.live_count() < settings.session_limit` | `session_limit` |
| 6 | `name` | `validate_session_name(name, names in project)` (trimmed; ≤ 40; `[A-Za-z0-9-]`; no leading `-`; unique ignoring ASCII case incl. Exited) | `invalid_name` |
| 7 | `isolation` | `isolated = isolation && settings.default_isolation && availability == Available` | — |
| 7 | creation | `start_session(spec, Origin::Control)`: workspace → agent → save | `workspace_failed`, `host_failed`, `not_saved` |

## 5. Send decision (manager)

| Step | Rule | Outcome |
|---|---|---|
| 1 | `resolve(session)` | `unknown_session`, `ambiguous_session` |
| 2 | target is a record, not `Target::Unassigned` | `unassigned_session` |
| 3 | `prompt::accept(prompt)` | `bad_prompt` |
| 4 | `check_prompt_target`: not stopping or pending delete | `session_stopping` |
| 4 | … record present and not Exited; host liveness `Alive` | `session_ended`; `host_failed` when liveness is `Unknown` |
| 5 | status Starting and `pending_prompt` is `None` → save pending | `held`; `prompt_already_held`; `not_saved` |
| 5 | any other live status → `send_text` | `sent`; `host_failed` |

Activity entries of the main screen are written along the way: `PromptFailed{reason}` for the
failures of steps 4 and 5 (`Stopping`, `SessionGone`, `HostUnreachable`, `AlreadyHeld`,
`NotSaved`, `HostRefused`), `PromptSent` for `sent`. A hold writes no main-screen entry (as today);
the held prompt's later delivery writes `PromptSent` or `PromptFailed` from `apply_tick`.

## 6. Stop decision (manager)

| Target state | Result | Exit |
|---|---|---|
| record Exited / Unassigned not Working and not stopping | `session_ended` | 1 |
| record in `App.stopping` / Unassigned in `App.unassigned_stops` | outcome `already_stopping` | 0 |
| host liveness `Unknown` | `host_failed` (records `Failed{StopSession}`) | 1 |
| host liveness `Ended` | mark Exited, record `SessionStopped`, outcome `exited` | 0 |
| `Alive(pid)`, hang-up sent | insert `Stopping::requested(…, MarkExited)` / `UnassignedStop`, discard held prompt, outcome `stopping` | 0 |
| `Alive(pid)`, hang-up fails | `signal_failed` (records `Failed{StopSession}`) | 1 |

State transitions of a record after `stopping` follow the existing machine in
`src/sessions/stop.rs`: `Requested` → (grace 5 s) → `Forced` → (kill wait 2 s) → ended or
`kill_failed` notice (C-22).

## 7. Answer documents

| Verb | Document | Fields |
|---|---|---|
| `send` | `SendDocument` | `version`, `session`, `delivery` ∈ {`sent`, `held`} |
| `spawn` | `SpawnDocument` | `version`, `session` (`<project>/<name>`), `project` (display name), `project_path`, `tool` (`claude`/`antigravity`), `location` (021 `Location`), `prompt_pending` (bool) |
| `stop` | `StopDocument` | `version`, `session`, `outcome` ∈ {`stopping`, `already_stopping`, `exited`} |

Errors use the 021 `Answer { ok: false, error: ErrorMessage }` unchanged; texts in
[contracts/cli.md](./contracts/cli.md) §4. No answer field ever holds prompt text.

## 8. Activity entry (`src/activity/mod.rs`)

`Entry::ControlRequest { verb, session, outcome }` is unchanged in shape.

- `ControlVerb` += `Send`, `Spawn`, `Stop`.
- `session` = the argument as given for `send` and `stop`; `"<project>/<name>"` as given for
  `spawn`.
- `ControlFailure` += `SessionEnded`, `SessionStopping`, `PromptAlreadyHeld`, `UnassignedSession`,
  `BadPrompt`, `UnknownProject`, `AmbiguousProject`, `ProjectMissing`, `ToolUnavailable`,
  `SessionLimit`, `InvalidName`, `WorkspaceFailed`, `HostFailed`, `SignalFailed`, `NotSaved`
  (codes in [contracts/activity-log.md](./contracts/activity-log.md)).

## 9. Lifecycle of a request file holding prompt text

```text
client: write requests/<id>.json.tmp (0600) → fsync → rename to <id>.json
manager: read ≤ 256 KiB + 1 → serve → write responses/<id>.json → delete requests/<id>.json
client: read and delete responses/<id>.json
timeout: client deletes requests/<id>.json (withdraw); if the manager never read it, nothing happens
crash: any file older than 60 s is deleted by the manager's next check (021 A-6)
```

The prompt exists on disk only between the client's rename and the manager's deletion (or the
withdrawal, or the expiry). It is never copied to the answer or the log (FR-024).
