# 001-mvp / 003 — Create, attach, detach, stop, and delete sessions

**Source:** [FR § FR-2 Sessions](../../oxherd/03-functional-requirements.md#fr-2--sessions), [FR § Creation](../../oxherd/03-functional-requirements.md#creation), [FR § Interaction](../../oxherd/03-functional-requirements.md#interaction), [FR § FR-7 Persistence](../../oxherd/03-functional-requirements.md#fr-7--persistence), [FR § FR-10 Input](../../oxherd/03-functional-requirements.md#fr-10--input), [FR § Default actions](../../oxherd/03-functional-requirements.md#default-actions), [Journeys § J-6 Stop](../../oxherd/02-user-journeys.md#j-6--stop-a-running-agent), [Journeys § J-4 Close and reopen](../../oxherd/02-user-journeys.md#j-4--close-and-reopen-the-manager), [Data model § DM-2 Session](../../oxherd/04-data-model.md#dm-2--session), [Data model § Lifecycle](../../oxherd/04-data-model.md#lifecycle), [Integrations § INT-1 Agent tools](../../oxherd/05-integrations.md#int-1--agent-tools-claude-code-antigravity), [Edge cases § EC-3 Session creation](../../oxherd/08-edge-cases-and-error-handling.md#ec-3--session-creation), [Edge cases § EC-5 Stop and delete](../../oxherd/08-edge-cases-and-error-handling.md#ec-5--stop-and-delete)

**Prerequisites:** 001-mvp/002-projects.md

## Prompt

> The developer can start a Claude Code agent inside a project from one form, step into its full interface, step back out to the list, and later stop or delete it — all without opening another terminal tab. Agents keep running when the manager closes and reappear when it reopens.
>
> With a project or one of its sessions selected, New session opens a form with tool (only installed supported tools; Claude Code for now), a proposed unique short name, and an isolated-workspace switch that is off and disabled in this slice. Names are unique within a project ignoring letter case, and limited to letters, digits, and hyphens. The manager refuses to create a session when the count of non-Exited sessions equals the session limit (default 10), stating the limit and where it will be changed. The tool starts exactly as the user would start it by hand, in the project directory, with the user's environment, login, and configuration; the manager passes and stores no credentials. The row shows the session name, tool, and "project dir". Creating a second session in the same project directory warns that the two agents share files.
>
> Attach hands the whole terminal to the agent; it receives all input except the detach key. Detach returns to the list with the same session selected. Stop ends the agent after a confirmation that defaults to the non-destructive choice, escalating to a forced end after a short grace period; the session becomes Exited and supports only Delete. Delete confirms, stops the agent if needed, and removes the record without touching files. Session records persist; on launch, recorded sessions still running are shown live and those with no process show as Exited.
>
> Acceptance scenarios: when the user creates "fix-login" and "Fix-Login" exists, the name field shows an inline error. When the agent exits immediately, the session becomes Exited. When the user quits and relaunches, a running session reappears and Attach works.

## Scope boundary

No isolated workspaces (004), no automatic status detection beyond running/Exited (005), and no initial prompt (007).
