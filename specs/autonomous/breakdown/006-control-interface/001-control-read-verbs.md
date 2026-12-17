# 006-control-interface / 001 — Control interface: list sessions and read output

**Source:** [§ Context](../../main-session.md#context), [§ Mapping to oxherd](../../main-session.md#mapping-to-oxherd), [§ 1. Control channel](../../main-session.md#1-control-channel), [§ Verification](../../main-session.md#verification)

**Prerequisites:** All of waves 001–005, delivered. It builds on live status (001-mvp/005-live-status-claude-code.md), the view of an Exited session's output (002-resilience/004-exited-session-output.md) and the activity log (005-observability/001-activity-log.md).

## Prompt

> A script, or an agent running in a shell, can ask the running manager what its sessions are doing, without opening the interactive screen. Today the manager has one interactive entry point and ignores its arguments; this feature deliberately changes that rule, and it is the first step toward an agent that manages the other agents.
>
> `oxherd` with no arguments still opens the manager. `oxherd ctl list` prints every project and every session: name, project, tool, status (Starting, Working, Waiting, Idle, Exited), how long it has had that status, and where it runs (project directory or branch). `oxherd ctl output <session>` prints the visible screen of a live session, or the final output of an Exited one. Both print one machine-readable document on standard output, exit with 0 on success and 1 on failure, and never change anything. Any other argument prints a short usage text and exits with 1.
>
> Constraints: the manager stays the only process that reads or writes saved state and the only one that talks to the session host, because it holds the single-instance guard. The command only hands a request to the running manager and waits for the answer. Requests and answers travel as files in the manager's own folder, readable by the user only. No network service, no socket, no new dependency. The manager answers while the main screen is shown and also while the user is attached to a session. Each answered request adds one entry to the activity log.
>
> Acceptance scenarios: when two sessions exist, one Working and one Waiting, `oxherd ctl list` prints both with those statuses and exits with 0. When the user is attached to a session and runs `oxherd ctl list` inside it, the answer arrives within two seconds. When no manager runs, the command prints "the manager is not running" within about ten seconds and exits with 1. When the session name matches nothing, `oxherd ctl output` names the unknown session and exits with 1. When a request file is malformed, the manager answers with an error and keeps running.

## Scope boundary

Read-only: no command here sends a prompt, starts or stops a session; those are in 006-control-interface/002-control-acting-verbs.md.

## Open questions

- The product spec lists "Scripting interface" as out of scope (assumption A-2) and states that arguments are ignored. This feature reverses both; the product spec needs an amendment.
- How a session is named on the command line when two projects hold a session of the same name: `<project>/<session>` is assumed.
