# 006-control-interface / 002 — Control interface: send prompts, start and stop sessions

**Source:** [§ Context](../../main-session.md#context), [§ 1. Control channel](../../main-session.md#1-control-channel), [§ Known risks](../../main-session.md#known-risks), [§ Verification](../../main-session.md#verification)

**Prerequisites:** 006-control-interface/001-control-read-verbs.md. It reuses the behavior of quick prompt (001-mvp/007-quick-prompt.md), session creation and stop (001-mvp/003-sessions.md) and isolated workspaces (001-mvp/004-isolated-workspaces.md).

## Prompt

> A script, or an agent running in a shell, can now act on sessions through the running manager: send a prompt, start a session, stop a session. Each action behaves exactly as the same action taken on the main screen, so there is one set of rules and one result in the list, whoever asked.
>
> `oxherd ctl send <session> <prompt>` types the prompt into the session and submits it. A session that is still Starting keeps the prompt as pending and receives it at its first Idle, as on the main screen. `oxherd ctl spawn <project> <name>` starts a session in a registered project, with options for the tool (Claude Code or Antigravity), for turning isolation off, and for an initial prompt. It applies the same name rules, the same tool checks, the same isolation rules and the same session limit as the new-session form. `oxherd ctl stop <session>` stops a session with the same polite-then-forced sequence as the stop key. Every command prints one machine-readable answer and exits with 0 or 1. Deleting sessions, removing workspaces and changing settings are not offered: they stay with the user on the main screen.
>
> Each served action adds one entry to the activity log that says it came through the control interface; prompt text is never logged. The answer of `send` means "the session host accepted the input", not "the agent read it"; the usage text says so and tells the caller to confirm with `oxherd ctl output`.
>
> Acceptance scenarios: when the session limit is reached, `oxherd ctl spawn` exits with 1, names the limit, and creates neither a session nor a workspace. When the target is Exited, `oxherd ctl send` exits with 1 and says the session has ended. When `oxherd ctl spawn api fix-login --prompt "fix the login test"` succeeds, the list shows `fix-login` under `api` on its own branch and the agent receives the prompt at its first Idle. When `oxherd ctl stop` is given a session that is already stopping, it answers with success and does not start a second stop.

## Scope boundary

No delete, no workspace cleanup, no settings changes, and no main session yet; the main session is in 007-main-session/001-main-session.md.

## Open questions

- The product spec lists "Agent-to-agent orchestration" as out of scope. An agent that calls these commands is orchestration; the product spec needs an amendment.
- A sent prompt can stay unsubmitted in the target's input box. Whether `send` should check the screen afterwards and report "not submitted" is not decided; the current choice is to report acceptance only.
