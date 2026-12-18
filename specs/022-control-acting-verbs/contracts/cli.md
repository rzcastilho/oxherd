# Contract: Command Line (send, spawn, stop)

Extends `specs/021-control-read-verbs/contracts/cli.md`. Sections not repeated here (streams,
`HOME` errors, hand-over errors, broken standard output) are unchanged. Types are in
[data-model.md](../data-model.md) §1; rationale in [research.md](../research.md) CA-01, CA-02,
CA-04, CA-14, CA-15.

## 1. Argument forms

| Arguments | Behavior | Exit |
|---|---|---|
| (none) | Opens the manager, unchanged. | as before |
| `ctl list`, `ctl output <session>` | Unchanged (021). | 0 / 1 |
| `ctl send <session> <prompt>` | Sends or holds the prompt (FR-001). | 0 / 1 |
| `ctl spawn <project> <name> [--tool <claude\|antigravity>] [--no-isolation] [--prompt <text>]` | Starts a session (FR-002). Options in any order, each at most once. | 0 / 1 |
| `ctl stop <session>` | Starts the stop sequence (FR-003). | 0 / 1 |
| anything else | Usage text on stderr; no request is written. | 1 |

"Anything else" now includes: `ctl send`, `ctl send x` (no prompt), `ctl send x a b`,
`ctl send "" p`, `ctl stop`, `ctl stop a b`, `ctl stop ""`, `ctl spawn`, `ctl spawn p`,
`ctl spawn p n extra`, `ctl spawn "" n`, `ctl spawn p ""`, `ctl spawn p n --tool`,
`ctl spawn p n --prompt`, `ctl spawn p n --tool claude --tool claude`,
`ctl spawn p n --no-isolation --no-isolation`, `ctl spawn p n --verbose`, `ctl delete x`,
`ctl cleanup`, `ctl settings`, and any non-UTF-8 argument.

Valid and passed to the manager: `ctl send x ""` (refused there as empty, C-4),
`ctl send x --help` (the prompt is the text `--help`), `ctl spawn p n --prompt ""` (refused
there, C-20), `ctl spawn p n --prompt --no-isolation` (the prompt is the text
`--no-isolation`), `ctl spawn p n --tool vim` (refused there, C-9).

## 2. Request size check in the client

Before writing, the client encodes the request (raw UTF-8, CA-04). When the encoding is larger
than 262,144 bytes it prints the message "prompt too large" (§4), exits 1, and writes no file.

## 3. Usage text (exact)

```text
usage: oxherd                                  open the manager
       oxherd ctl list                         print every project and session as JSON
       oxherd ctl output <session>             print the screen or final output of a session as JSON
       oxherd ctl send <session> <prompt>      type a prompt into a session and submit it
       oxherd ctl spawn <project> <name> [--tool <claude|antigravity>] [--no-isolation] [--prompt <text>]
                                               start a session in a registered project
       oxherd ctl stop <session>               end a session (polite first, forced after a grace period)
<session> is a session name, <project>/<session>, or <project directory>/<session>.
<project> is a project name or a project directory.
send answers when the session host accepted the input, not when the agent read it;
confirm with oxherd ctl output <session>.
```

## 4. Error messages

Rendered by `UserMessage::render`. `<session>` is the resolved full name (`<project>/<name>` or
the Unassigned handle); `<argument>` is the argument as given with control characters removed.
No message ever holds prompt text.

### 4.1 Client-side

| Case | `failed` | `unchanged` | `next` |
|---|---|---|---|
| Action, no answer in 10 s (FR-009) | `the manager did not answer` | `the action may still have been carried out` | `run oxherd ctl list to check, then run the command again if needed` |
| Read, no answer in 10 s | `the manager is not running` (unchanged) | `nothing was changed` | `start oxherd in a terminal, then run the command again` |
| Encoded request > 256 KiB (C-19) | `the prompt is too large to send` | `nothing was sent` | `shorten the prompt to at most 50000 characters` |

### 4.2 `send`

`unchanged` is `nothing was sent` for every row.

| Code | `failed` | `next` | `detail` |
|---|---|---|---|
| `unknown_session` | `no session matches "<argument>"` (021) | `run oxherd ctl list to see the session names` | — |
| `ambiguous_session` | `"<argument>" matches more than one session` (021) | `name it as <project>/<session> or <project directory>/<session>` | candidates |
| `unassigned_session` | `<session> was not started by oxherd` | `send the prompt from inside the session; oxherd does not know when it is ready` | — |
| `bad_prompt` | `the prompt <rule>` — `is empty`, `is longer than 50000 characters`, `contains a control character` | `fix the prompt, then run the command again` | — |
| `session_stopping` | `<session> is being stopped` | `start a new session with oxherd ctl spawn` | — |
| `session_ended` | `the session <session> has ended` | `run oxherd ctl list to see the live sessions` | — |
| `prompt_already_held` | `<session> already holds a prompt for when it is ready` | `wait until the session is idle, then run the command again` | — |
| `not_saved` | `the prompt for <session> could not be held` | `check the oxherd folder, then run the command again` | save error text |
| `host_failed` | `the prompt could not be sent to <session>` | `run the command again; if it keeps failing, restart oxherd` | host reason |

### 4.3 `spawn`

`unchanged` is `nothing was created`, except for `workspace_failed` and `host_failed` with
leftovers, where it is the main screen's sentence that names what remains (FR-014).

| Code | `failed` | `next` | `detail` |
|---|---|---|---|
| `unknown_project` | `no project matches "<argument>"` | `run oxherd ctl list to see the project names` | — |
| `ambiguous_project` | `"<argument>" matches more than one project` | `name the project by its directory` | one candidate directory per line |
| `bad_prompt` | `the initial prompt <rule>` | `fix the prompt, or leave out --prompt` | — |
| `project_missing` | `the directory of project <project> is missing` / `could not be checked` | `restore the directory, or remove the project on the main screen` | OS reason |
| `tool_unavailable` | `no agent tool is installed` / `the tool "<argument>" is not installed` | `use --tool with one of: <installed values>` / `install Claude Code or Antigravity` | — |
| `session_limit` | `the session limit of <n> is reached` | `stop a session, or raise the session limit in the settings on the main screen` | — |
| `invalid_name` | `the name <rule>` (the `SessionNameError` text) | `choose another name` | — |
| `workspace_failed` | `the workspace for <project>/<name> could not be created` | `fix the cause, or run again with --no-isolation` | `CreateFailure` lines |
| `host_failed` | `the session <project>/<name> could not be started` | `run the command again; if it keeps failing, restart oxherd` | host reason and rollback lines |
| `not_saved` | `the session <project>/<name> could not be saved` | `check the oxherd folder, then run the command again` | save error and rollback lines |

### 4.4 `stop`

`unchanged` is `the session is unchanged` for every row.

| Code | `failed` | `next` | `detail` |
|---|---|---|---|
| `unknown_session`, `ambiguous_session` | as 021 | as 021 | as 021 |
| `session_ended` | `the session <session> has ended` | `run oxherd ctl list to see the live sessions` | — |
| `host_failed` | `the stop of <session> did not start: the session host could not be asked` | `run the command again; if it keeps failing, restart oxherd` | host reason |
| `signal_failed` | `the stop of <session> did not start: the end signal could not be sent` | `run the command again` | OS reason |

### 4.5 Manager-side, any verb

| Case | `failed` | `next` |
|---|---|---|
| Malformed request | `malformed request` (021) | unchanged |
| Unknown verb | `unknown verb "<verb>"` | `use list, output, send, spawn, or stop` |

## 5. Exit codes

| Code | Meaning |
|---|---|
| 0 | One document was printed: `sent`, `held`, a spawned session, `stopping`, `already_stopping`, or `exited`. |
| 1 | Usage, any failure in §4, or a broken standard output. |

## 6. What the ctl command never does

Unchanged from 021 §6, and also: it never checks the prompt rules, the session limit, the name
rules, or the tool list — the manager does (C-19, FR-019).
