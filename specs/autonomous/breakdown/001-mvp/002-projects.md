# 001-mvp / 002 — Register and organize projects

**Source:** [FR § FR-1 Projects](../../oxherd/03-functional-requirements.md#fr-1--projects), [Journeys § J-1 First run](../../oxherd/02-user-journeys.md#j-1--first-run-and-first-project), [Data model § DM-1 Project](../../oxherd/04-data-model.md#dm-1--project), [FR § FR-3 Session list](../../oxherd/03-functional-requirements.md#fr-3--session-list-and-live-status), [Edge cases § EC-2 Empty states](../../oxherd/08-edge-cases-and-error-handling.md#ec-2--empty-loading-and-layout-states), [Edge cases § EC-5 Stop and delete](../../oxherd/08-edge-cases-and-error-handling.md#ec-5--stop-and-delete)

**Prerequisites:** 001-mvp/001-walking-skeleton.md

## Prompt

> The developer can register the repositories they work in as projects, so every agent later has a home and the main list is organized by repository. The main screen becomes a single list of projects, each shown as a foldable group header; sessions will nest beneath them in later slices.
>
> The user triggers Add project and types or pastes a directory path. The manager checks that the directory exists and is readable and detects whether it is a git repository. The project's display name defaults to the directory name and can be edited. A project records its name, path (unique across projects), whether it is a repository, whether it is folded, and its position in order of addition. Projects appear in the order they were added; there is no manual reordering and no nested grouping. Each header shows the project name and a count of sessions per status (all zero for now). The user can fold and unfold a group, and the folded state persists across restarts. A project with no sessions shows "no sessions" and the New session key. A project that is not a git repository is accepted but marked "no isolation".
>
> Removing a project is allowed only when it has no sessions, and never touches files on disk. Projects persist across manager restarts.
>
> Acceptance scenarios: when the path does not exist, an inline error appears and the input stays open. When the path is already registered, the manager selects the existing group instead of adding a duplicate. When the user adds `~/code/api`, a group named "api" appears unfolded at the bottom of the list. When the user tries to remove a project holding three sessions, the manager refuses and names the count.

## Scope boundary

Does not create sessions and does not handle a project directory that disappears later (002-resilience).
