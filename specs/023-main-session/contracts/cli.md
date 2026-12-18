# Contract: `oxherd ctl` and the Main Session

The command forms, the usage text and the exit codes of
`specs/022-control-acting-verbs/contracts/cli.md` are unchanged. This contract adds the refusal of
the main session's handle (spec C-16, C-26; [../research.md](../research.md) MS-14).

## 1. Refusal rule

| Verb | Session argument | Result |
|---|---|---|
| `send` | `oxherd-main`, ignoring ASCII case (`OXHERD-MAIN`, `Oxherd-Main`, …) | refused (§2); nothing is typed into any session |
| `stop` | `oxherd-main`, ignoring ASCII case (`OXHERD-MAIN`, `Oxherd-Main`, …) | refused (§2); no signal is sent |
| `send` / `stop` | `<project>/oxherd-main` or `<project dir>/oxherd-main` | resolved and served as in 022 |
| `output` | `oxherd-main` | `unknown_session` (021), because the main session is never Unassigned |
| `list` | — | unchanged; the document never holds the main session |
| `spawn` | — | unchanged; the main session takes no place in the session limit |

The check runs in the manager before name resolution, in the same way whether or not the main
session exists or runs.

## 2. Messages

They are rendered by the existing `UserMessage::render`. They hold no prompt text.

| Verb | `failed` | `unchanged` | `next` |
|---|---|---|---|
| `send` | `oxherd-main is the main session; it cannot be sent to through the control interface` | `nothing was sent` | `attach to Main in oxherd to talk to the main session` |
| `stop` | `oxherd-main is the main session; it cannot be stopped through the control interface` | `the session is unchanged` | `attach to Main in oxherd and exit its agent, or turn main_session off in Settings` |

The answer document is the failed answer of 022 (`ok: false`, `error` with the three parts above).
The client prints the message to stderr and exits with **1**.

## 3. Activity log

One entry is written per refused request. It is the existing `control_request` kind:

```text
{"time":"2026-12-18T10:00:00.000Z","kind":"control_request","verb":"send","session":"oxherd-main","outcome":"failed","reason":"main_session"}
{"time":"2026-12-18T10:00:00.000Z","kind":"control_request","verb":"stop","session":"oxherd-main","outcome":"failed","reason":"main_session"}
```

`reason` is the new fixed value `main_session` (`ControlFailure::MainSession`). The complete list
of `reason` values is the list in `specs/022-control-acting-verbs/contracts/activity-log.md` plus
`main_session`.

## 4. Instruction-file examples

The instruction files of [main-folder.md](./main-folder.md) §3 name the commands with the full
program path. The forms they show are exactly the forms of §1 of the 022 contract.
