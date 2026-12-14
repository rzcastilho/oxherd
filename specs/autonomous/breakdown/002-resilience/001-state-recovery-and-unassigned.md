# 002-resilience / 001 — State recovery and Unassigned sessions

**Source:** [FR § FR-7 Persistence](../../oxherd/03-functional-requirements.md#fr-7--persistence), [Journeys § J-4 Close and reopen](../../oxherd/02-user-journeys.md#j-4--close-and-reopen-the-manager), [Integrations § INT-2 Session host](../../oxherd/05-integrations.md#int-2--session-host), [NFR § Reliability](../../oxherd/06-non-functional-requirements.md#reliability), [Edge cases § EC-1 Startup](../../oxherd/08-edge-cases-and-error-handling.md#ec-1--startup-and-environment), [Edge cases § EC-4 Prompts and status](../../oxherd/08-edge-cases-and-error-handling.md#ec-4--prompts-and-status)

**Prerequisites:** 001-mvp (all files)

## Prompt

> The developer can trust that no running agent is ever lost from view, even after a manager crash, a damaged saved-state file, or a running session the manager has no record of. A crash of the manager never stops, corrupts, or detaches an agent.
>
> On launch the manager already matches saved records against running sessions in its private `oxherd` namespace. This slice handles what falls outside that match. A running session in the namespace with no saved record is listed under a special "Unassigned" group, where the user can attach to it, stop it, or delete it. If saved state cannot be read, the manager starts with default settings, moves the unreadable copy aside without deleting it, tells the user once where it was kept, and lists every rediscovered running session under "Unassigned". If the session host disappears while the manager runs, every session shows Exited and the manager explains that there is no automatic recovery. When a session changed status while the manager was closed, the row shows the correct time in status where it can be determined, otherwise time since launch, and no bell sounds.
>
> Acceptance scenarios: when the saved-state file holds invalid content, the manager opens with defaults, reports once that the damaged copy was preserved, and shows two running sessions under "Unassigned". When the manager process is killed while three agents work, relaunching shows all three still running with live status. When the session host is ended while the manager is open, all rows change to Exited and a message says what happened and what the user can do next.

## Scope boundary

Does not move Unassigned sessions back into a project and does not restart lost sessions.
