# 001-mvp / 004 — Isolated workspaces with safe cleanup

**Source:** [FR § FR-5 Isolated workspaces](../../oxherd/03-functional-requirements.md#fr-5--isolated-workspaces), [Journeys § J-2 Spawn](../../oxherd/02-user-journeys.md#j-2--spawn-a-session-with-a-prompt), [Journeys § J-5 Finish and clean up](../../oxherd/02-user-journeys.md#j-5--finish-and-clean-up), [Data model § DM-3 Workspace](../../oxherd/04-data-model.md#dm-3--workspace), [Integrations § INT-3 Version control](../../oxherd/05-integrations.md#int-3--version-control-git), [NFR § Reliability](../../oxherd/06-non-functional-requirements.md#reliability), [NFR § Portability](../../oxherd/06-non-functional-requirements.md#portability), [Edge cases § EC-3 Session creation](../../oxherd/08-edge-cases-and-error-handling.md#ec-3--session-creation), [Edge cases § EC-5 Stop and delete](../../oxherd/08-edge-cases-and-error-handling.md#ec-5--stop-and-delete)

**Prerequisites:** 001-mvp/003-sessions.md

## Prompt

> The developer can start every agent in its own git branch and worktree, so parallel agents never overwrite each other's files, and can later delete a finished session without losing unmerged work by accident.
>
> The isolated-workspace switch in the new-session form becomes active, defaulting to on, and stays disabled for projects that are not git repositories or have no commits yet. When on, the manager creates branch `oxherd/<session-name>` from the project's currently checked-out commit and a worktree for it in a folder named `<project>-oxherd` beside the project directory, one subfolder per session; then it starts the agent there. The row shows the branch name. When the project directory has uncommitted changes, the form notes they are not carried into the workspace. Creation is all-or-nothing: on failure (existing branch or folder, repository error, full disk) the manager shows the underlying git message verbatim beneath its own summary, leaves the repository as it was, and offers a different name, running in the project directory, or cancel. If the agent exits immediately, the untouched workspace is removed automatically. Names that differ only by letter case collide on both platforms.
>
> On Delete the manager checks the workspace for uncommitted changes and for commits contained in no other branch. Clean: one confirmation, then it removes worktree and branch. Otherwise it states the changed-file count and unmerged-commit count and offers keep workspace and branch, delete everything, or cancel, defaulting to cancel. The manager never commits, merges, rebases, pushes, pulls, fetches, stashes, or resets, and never deletes files outside workspaces it created.
>
> Acceptance scenarios: when the worktree folder was removed by hand, Delete removes the record, cleans the leftover branch, and reports what it did. When branch deletion fails because it is checked out elsewhere, the session leaves the list and the manager reports exactly what remains for manual cleanup.

## Scope boundary

Does not choose a base branch, does not show diffs, and does not make the worktree location or branch prefix configurable.

## Open questions

- Q-1: a minimal read-only changed-files summary per session is undecided.
- Q-2: choosing a base branch in the form is undecided; this slice starts from the current commit.
- Q-6: configurable worktree location and branch prefix are undecided; fixed here.
