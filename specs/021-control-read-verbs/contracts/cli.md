# Contract: Command Line

The external interface of the `oxherd` executable after this feature. Types are in
[data-model.md](../data-model.md) §1; rationale in [research.md](../research.md) CR-01, CR-02, CR-11.

## 1. Argument forms

| Arguments | Behavior | Exit |
|---|---|---|
| (none) | Opens the manager exactly as before (FR-001); every launch failure keeps the texts of feature 001 `contracts/cli.md`. | as before |
| `ctl list` | Prints the list document (FR-002). | 0 / 1 |
| `ctl output <session>` | Prints the output document of one session (FR-005). | 0 / 1 |
| `--version` (the only argument) | Prints `oxherd <version>` on standard output (added by 025, C-17). | 0 |
| anything else | Prints the usage text to stderr; does not open the manager; touches no file. | 1 |

"Anything else" includes: `ctl`, `ctl output` (no session), `ctl output ""`, `ctl list x`,
`ctl output a b`, `ctl stop x`, `--help`, `-h`, `-V`, `--version x`, `list`, and any argument that is not
valid UTF-8 (C-15, FR-009).

> **Superseded in part by 025 C-17**: `oxherd --version` (the only argument) is no longer usage; it
> prints the version and exits 0. See `specs/025-ci-build-and-attach-per/contracts/cli-version.md`.

## 2. Streams

- Success: standard output receives exactly one JSON document (compact, one line) followed by
  `\n`; standard error is empty; exit 0 (C-3, FR-022).
- Failure: standard output is empty; standard error receives one message in the three-part form
  (§4); exit 1 (FR-008).
- Usage: standard output is empty; standard error receives the usage text (§3); exit 1.
- A write to standard output that fails (closed pipe): one message on stderr
  (`error: the answer could not be written to standard output`), exit 1. The manager is not
  affected.

## 3. Usage text (exact)

```text
usage: oxherd                        open the manager
       oxherd --version              print the version
       oxherd ctl list               print every project and session as JSON
       oxherd ctl output <session>   print the screen or final output of a session as JSON
<session> is a session name, <project>/<session>, or <project directory>/<session>.
```

## 4. Error messages

Each message is rendered by `UserMessage::render`:
`error: <failed>\nunchanged: <unchanged>\nnext: <next>\n` plus optional `detail:\n<detail>\n`.
`unchanged` is always `nothing was changed` for these errors.

| Case | `failed` | `next` | `detail` |
|---|---|---|---|
| No answer in 10 s (FR-016) | `the manager is not running` | `start oxherd in a terminal, then run the command again` | — |
| `HOME` unusable | `the oxherd folder could not be determined` | `set HOME to your home directory, then run the command again` | `HOME is not set` / `HOME is empty` / `HOME is not an absolute path: …` |
| Control folder cannot be prepared or the request cannot be written | `the request could not be handed to the manager` | `check that <root>/control is a folder you own, then run the command again` | OS error text |
| Answer unreadable (bad JSON, id mismatch) | `the answer of the manager could not be read` | `run the command again` | — |
| Unknown session (FR-007) | `no session matches "<argument>"` | `run oxherd ctl list to see the session names` | — |
| Ambiguous session (FR-006) | `"<argument>" matches more than one session` | `name it as <project>/<session> or <project directory>/<session>` | one line per candidate: `<project>/<session> (<project directory>)` |
| Screen unreadable (C-8) | `the screen of <session> could not be read` | `run the command again` | — |
| Final output gone (C-7) | `the final output of <session> is no longer available` | `run oxherd ctl list to see the current sessions` | — |
| Malformed request (C-12) | `malformed request` | `write the request as described in contracts/control-channel.md` | — |
| Unknown verb | `unknown verb "<verb>"` | `use list or output` | — |

`<session>` in messages is the resolved full name (`<project>/<name>` or the Unassigned handle).
`<argument>` is the argument as given, with control characters removed.

## 5. Exit codes

| Code | Meaning |
|---|---|
| 0 | One document was printed. |
| 1 | Usage, any failure in §4, or a broken standard output. |

## 6. What the ctl command never does (FR-010, FR-023)

- Takes the instance guard or any lock; reads `state.json`; runs tmux or git; starts, stops, or
  sends input to a session.
- Writes anywhere except `<root>/control/` (folders created when missing, one request file, and
  the deletion of its own request and answer).
