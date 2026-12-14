# 005-observability / 001 — Local activity log

**Source:** [NFR § Observability](../../oxherd/06-non-functional-requirements.md#observability), [NFR § Security and privacy](../../oxherd/06-non-functional-requirements.md#security-and-privacy), [NFR § Portability](../../oxherd/06-non-functional-requirements.md#portability)

**Prerequisites:** 001-mvp (all files)

## Prompt

> The developer can find out afterward what the manager did and when — which sessions it created, stopped, or deleted, which workspaces it touched, which statuses changed, and which errors occurred — to diagnose surprising behavior, such as a missed bell or a leftover branch.
>
> The manager writes a local log of its own actions: session create, stop, and delete; workspace create and remove, with branch names and paths; status transitions with session name and old and new status; and errors with the underlying message. The log never contains prompt text or agent output. It lives in the conventional per-user location of each platform, readable only by the owning user, and is size-bounded: when it reaches its limit, the oldest entries are discarded, so disk use never grows without bound. Nothing is sent off the machine.
>
> Acceptance scenarios: when the user creates an isolated session "fix-login", the log records the branch `oxherd/fix-login` and the worktree path. When the user quick-prompts "deploy with token abc", the log records that a prompt was sent to the session but not its text. When a branch deletion fails, the log records the git message. When the log reaches its size bound, older entries are dropped and the file stays under the bound.

## Scope boundary

No in-manager log viewer and no remote telemetry.
