# 002-resilience / 002 — Sleep, wake, and machine restart

**Source:** [FR § FR-7 Persistence](../../oxherd/03-functional-requirements.md#fr-7--persistence), [Persona § Edge variants of P-1](../../oxherd/01-personas-and-jobs.md#edge-variants-of-p-1), [Journeys § J-4 Close and reopen](../../oxherd/02-user-journeys.md#j-4--close-and-reopen-the-manager), [Edge cases § EC-1 Startup](../../oxherd/08-edge-cases-and-error-handling.md#ec-1--startup-and-environment)

**Prerequisites:** 002-resilience/001-state-recovery-and-unassigned.md

## Prompt

> The developer can close a laptop lid with agents running and open it later to an accurate list without a burst of bells, and can recover cleanly after a machine restart.
>
> Sessions survive machine sleep. On wake, the manager detects the gap, refreshes every session's status immediately, and rings at most one bell for all transitions that completed during sleep. Time in status counts wall-clock time, including the time asleep. If an agent lost its network connection during sleep, the agent tool reports its own error and the row shows whatever state the tool lands in, usually Idle or Waiting.
>
> Sessions do not survive a machine restart. After a reboot every recorded session shows Exited, and its workspace and branch remain intact on disk. The user deletes those sessions through the normal Delete flow, keeping or removing each workspace, and spawns new ones. There is no revive.
>
> Acceptance scenarios: when the lid closes with two sessions Working and both finish while asleep, on wake both rows show Idle within 2 seconds and exactly one bell sounds. When a session has been Waiting for 40 minutes, 30 of them asleep, the row shows 40 minutes. When the machine reboots and the user launches the manager, all five recorded sessions show Exited and their worktree folders still exist.

## Scope boundary

Does not offer to start a new session in an Exited session's workspace.

## Open questions

- Q-3: whether an Exited session should offer "start a new session in the same workspace" after a restart is undecided.
