# 007-main-session / 002 — Events and heartbeat for the main session

**Source:** [§ How Agent Deck does it](../../main-session.md#how-agent-deck-does-it), [§ Mapping to oxherd](../../main-session.md#mapping-to-oxherd), [§ 3. Events to the main session (notifier and heartbeat)](../../main-session.md#3-events-to-the-main-session-notifier-and-heartbeat), [§ 4. Interface](../../main-session.md#4-interface), [§ Known risks](../../main-session.md#known-risks), [§ Verification](../../main-session.md#verification)

**Prerequisites:** 007-main-session/001-main-session.md. It builds on live status (001-mvp/005-live-status-claude-code.md, 003-antigravity/002-antigravity-status.md) and the attention bell (001-mvp/006-attention-bell.md).

## Prompt

> The main session learns what happens to the other sessions without the developer telling it, so it can react: answer a routine question, start the next task, or bring a decision to the developer. The manager does this itself while it runs, with no background service.
>
> When a session goes from Working to Waiting, Idle or Exited, the manager queues one line for the main session: `[EVENT] <project>/<session>: working -> waiting`. On a fixed interval (15 minutes by default) it also builds a heartbeat: what changed since the last one, that is sessions started, sessions ended, and sessions still Waiting with how long. A heartbeat with nothing to report is not sent. Messages are delivered only when the main session is Idle and the developer is not attached to it, so nothing is ever typed into a prompt the developer is writing. While that is not the case the lines wait, and are sent together as one message, starting with `[EVENT]` or `[HEARTBEAT]`, at the next chance. Lines that wait are kept in memory only; after a restart the next heartbeat covers the gap. Changes of the main session itself produce no event.
>
> When the main session needs the developer, its instructions tell it to end its reply with a line starting `NEED:`. The manager then shows the "Main" row as Waiting and rings the bell under the existing bell rules. The instructions written for the main session describe the two message formats and this rule.
>
> Settings: events on or off (on), heartbeat interval in minutes (15; 0 turns it off).
>
> Acceptance scenarios: when a session goes Working to Waiting while the main session is Idle and not attached, the main session receives exactly one `[EVENT]` line for it. When three sessions change while the developer is attached to the main session, nothing is typed; after detach, with the main session Idle, one message carries the three lines. When nothing changed in an interval, no heartbeat is sent. When the main session's last line is `NEED: approve the migration?`, its row shows Waiting and the bell rings once.

## Scope boundary

No delivery outside the manager: no chat bridge, no desktop notification, no background service that runs while the manager is closed.

## Open questions

- Events cost agent tokens. Whether events should be limited to Waiting only is not decided; the current choice is Waiting, Idle and Exited, with one setting to turn all of them off.
- Whether a `NEED:` line should be detected for Antigravity as well depends on how reliably its last reply line can be read (related to Q-7).
