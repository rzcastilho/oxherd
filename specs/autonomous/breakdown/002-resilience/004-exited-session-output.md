# 002-resilience / 004 — View an Exited session's last output

**Source:** [FR § Interaction](../../oxherd/03-functional-requirements.md#interaction), [Integrations § INT-1 Agent tools](../../oxherd/05-integrations.md#int-1--agent-tools-claude-code-antigravity), [Edge cases § EC-3 Session creation](../../oxherd/08-edge-cases-and-error-handling.md#ec-3--session-creation)

**Prerequisites:** 001-mvp (all files)

## Prompt

> The developer can find out why an agent ended — a crash, a failed launch, a missing login — by looking at its final output, before deciding to delete it.
>
> An Exited session supports only viewing its last output and Delete; it cannot be restarted, revived, or forked. Attaching to an Exited session opens its final captured output read-only, when still available, with the same detach key to return to the list. When the output is no longer available (for example after a machine restart), Attach states that and offers Delete. When a tool fails to start, the session becomes Exited and its last output is viewable this way. Exited sessions stay in the list until the user deletes them; there is no automatic cleanup. The manager does not store conversation content: the output shown is whatever the session host still holds.
>
> Acceptance scenarios: when Claude Code exits with a login error, the row shows Exited and Attach shows the error text read-only; typing does nothing except the detach key. When the session host no longer holds the output, Attach shows "final output no longer available" and the Delete key. When the user presses Quick prompt on an Exited session, the send is refused as before.

## Scope boundary

No scrollback search, no export of the output, and no automatic hiding of old Exited sessions.

## Open questions

- Q-9: whether Exited sessions older than some age should be hidden or cleaned up automatically is undecided.
