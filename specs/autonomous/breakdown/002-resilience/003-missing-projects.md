# 002-resilience / 003 — Missing project directories

**Source:** [FR § FR-1 Projects](../../oxherd/03-functional-requirements.md#fr-1--projects), [Data model § DM-1 Project](../../oxherd/04-data-model.md#dm-1--project), [Edge cases § EC-5 Stop and delete](../../oxherd/08-edge-cases-and-error-handling.md#ec-5--stop-and-delete)

**Prerequisites:** 001-mvp/004-isolated-workspaces.md

## Prompt

> The developer keeps a coherent list when a registered repository is moved or deleted outside the manager, and is never misled into creating sessions in a directory that no longer exists.
>
> Each project carries a derived availability flag: whether its directory currently exists. The manager re-checks availability and whether the directory is still a git repository at launch and while running. When a project's directory disappears, its group stays in the list, is marked "missing", and refuses new sessions with a message that says why and what the user can do. Sessions already running in it continue or exit on their own. Deleting a session in a missing project skips workspace checks that can no longer run, says so, and still removes the record. When the directory comes back, the "missing" mark clears.
>
> Acceptance scenarios: when the user renames `~/code/api` while two sessions run, the "api" group shows "missing" within a few seconds and both sessions keep their status. When the user triggers New session on a missing project, the manager refuses and explains. When the user deletes a session of a missing project, the confirmation states that the uncommitted-changes and unmerged-commits checks could not run, and the record is removed. When the directory is restored, the mark disappears and New session works again.

## Scope boundary

Does not let the user re-point a project to a new path.
