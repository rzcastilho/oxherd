# Data Model: Control Interface — List Sessions and Read Output

Phase 1 of [plan.md](./plan.md). Wire shapes are in [contracts/documents.md](./contracts/documents.md);
rationale is in [research.md](./research.md). Nothing here is saved in `state.json`.

## 1. Invocation (`src/control/args.rs`)

| Variant | From arguments | Effect |
|---|---|---|
| `Manager` | none | `run_launch` + main screen, as before (FR-001) |
| `Ctl(CtlVerb::List)` | `ctl list` | client, verb `list` |
| `Ctl(CtlVerb::Output { session })` | `ctl output <session>` (`session` non-empty UTF-8) | client, verb `output` |
| `Usage` | anything else, incl. `ctl`, `ctl output`, extra arguments, `--help`, `-h`, `--version` | usage on stderr, exit 1, no disk access |

## 2. RequestId (`src/control/mod.rs`)

- Text matching `^[A-Za-z0-9-]{1,64}$`; built as `<pid>-<unix-nanos>-<4 hex>` (CR-05).
- File names: request `requests/<id>.json`, answer `responses/<id>.json`, temps `<id>.json.tmp`.

## 3. Request

| Field | Type | Rule |
|---|---|---|
| `id` | `RequestId` | the file name; not repeated in the body |
| `version` | integer | `1`; other values are read as version 1 (unknown fields ignored) |
| `verb` | string | required; `list` or `output` are known; any other string → unknown verb |
| `session` | string | required for `output`; ignored for `list` |

Validation (C-12), first failure wins: size > 65,536 bytes → malformed; not UTF-8 → malformed;
not a JSON object → malformed; `verb` missing or not a string → malformed; verb `output` with
`session` missing or not a string → malformed; verb not `list`/`output` → unknown verb.

## 4. Answer

| Field | Type | Rule |
|---|---|---|
| `version` | integer | `1` |
| `id` | `RequestId` | equals the request's id; the client rejects a mismatch |
| `ok` | bool | `true` with `document`, `false` with `error` |
| `document` | `ListDocument` or `OutputDocument` | present only when `ok` |
| `error` | `ErrorMessage` | present only when not `ok` |

`ErrorMessage { failed, unchanged, next, detail? }` mirrors `error::UserMessage`; texts are in
[contracts/cli.md](./contracts/cli.md) §4.

## 5. ListDocument

`{ version: 1, projects: [ProjectEntry], unassigned: [UnassignedEntry] }`

- **ProjectEntry** `{ name, path, missing, sessions: [SessionEntry] }` — `ProjectList.projects`
  order; `missing` = `App.missing` contains the id; a project with no sessions has `sessions: []`
  (FR-004).
- **SessionEntry** `{ name, project, tool, status, status_seconds, location }`
  - `project`: the project's display name.
  - `tool`: `claude` | `antigravity`.
  - `status`: `starting` | `working` | `waiting` | `idle` | `exited`.
  - `status_seconds`: non-negative integer or `null` (P-A2, CR-12).
  - `location`: `Location`.
- **Location**
  - `{ kind: "directory", path }` — no workspace; `path` = project directory.
  - `{ kind: "workspace", branch, path, removed }` — `Session.workspace`; `removed` is `true` for an
    automatically removed workspace (P-A1).
- **UnassignedEntry** `{ name, project: null, tool: null, status, status_seconds, location: null }`
  — `name` is the raw host handle; `status` is `working` | `exited`.

## 6. OutputDocument

`{ version: 1, session, status, source, lines }`

- `session`: `<project display name>/<session name>` for a record; the raw handle for Unassigned.
- `status`: as in SessionEntry.
- `source`: `screen` (not Exited) | `final` (Exited).
- `lines`: array of strings, rows oldest/top first, no escape sequences (host-sanitized).

## 7. Target and resolution (`src/control/resolve.rs`)

- `Target::Record(SessionId)` | `Target::Unassigned(Handle)`.
- `ResolveError::Unknown { argument }` | `ResolveError::Ambiguous { argument, candidates:
  Vec<Candidate { project, session, path }> }`.
- Rules in [research.md](./research.md) CR-14.

## 8. Control activity entry (`src/activity/mod.rs`)

`Entry::ControlRequest { verb: ControlVerb, session: Option<String>, outcome: ControlOutcome }`

| Type | Values |
|---|---|
| `ControlVerb` | `List`, `Output`, `Unknown` |
| `ControlOutcome` | `Ok`, `Failed(ControlFailure)` |
| `ControlFailure` | `UnknownSession`, `AmbiguousSession`, `ScreenUnreadable`, `OutputGone`, `MalformedRequest`, `UnknownVerb`, `BadName`, `AnswerNotWritten` |

Never holds screen text, output, prompt text, or the raw request body (FR-020).

## 9. Control folder (`src/store/control.rs`, `StateLocation`)

| Path | Mode | Created by |
|---|---|---|
| `<root>/control/` | `0700` | launch step 2 (`prepare_dir`), or the client when missing |
| `<root>/control/requests/` | `0700` | same |
| `<root>/control/responses/` | `0700` | same |
| `*.json`, `*.json.tmp` | `0600` | `write_atomic` |

`StateLocation` gains `control`, `requests`, `responses`, joined only in `StateLocation::new`.
Wider folder modes are narrowed at launch (existing `prepare` rule).

Traits:

- `ControlInbox` (manager side): `check(now: SystemTime, max: usize) -> InboxScan` (expire,
  delete bad names, return up to `max` pending requests oldest first, each with its bytes or a
  read problem, plus the count of bad names removed) and `answer(id, bytes) -> io::Result<()>`
  (write answer, then delete request). Real: `ControlDir`; test: `MemoryInbox`.
- `Mailbox` (client side): `prepare()`, `submit(id, bytes)`, `take_answer(id) ->
  io::Result<Option<Vec<u8>>>` (read then delete), `withdraw(id)`. Real: `ClientMailbox`; test:
  in-memory fake.

## 10. File lifecycle

Request file:

```text
(absent) --client submit (temp, fsync, rename)--> PENDING
PENDING --manager answers (answer written first)--> ANSWERED --manager deletes--> (absent)
PENDING --client timeout withdraw--> (absent)
PENDING --age > 60 s at a manager check--> (absent, no answer, no entry)
PENDING + answer already present --manager check--> (absent, no second answer)
```

Answer file:

```text
(absent) --manager writes--> READY --client take_answer (read, delete)--> (absent)
READY --age > 60 s at a manager check--> (absent)
```

Bad name in `requests/` → deleted at the next check, one failed `unknown` entry. A `*.tmp` file is
left alone until it is older than 60 s.

## 11. Timing values

| Name | Value | Where |
|---|---|---|
| `SessionTiming.control_check` | 500 ms | manager check interval |
| `CONTROL_BATCH` | 16 | requests per check |
| `MAX_REQUEST_BYTES` | 65,536 | request read cap |
| `CONTROL_EXPIRY` | 60 s | requests and answers |
| `CTL_TIMEOUT` | 10 s | client wait |
| `CTL_POLL` | 100 ms | client poll interval |
