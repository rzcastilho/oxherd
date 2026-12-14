# 05 — Integrations

All integrations are local to the user's machine. The manager makes no network calls of its own.

## INT-1 — Agent tools (Claude Code, Antigravity)

| Aspect | Description |
|---|---|
| Purpose | The actual coding agents. The manager launches and observes them; it adds no agent capability |
| Direction | Out: launch command, typed input (prompts). In: terminal output, used for display and status detection |
| Frequency | Continuous observation while a session runs |
| Coupling | The manager depends on each tool's visible terminal behavior to tell Working, Waiting, and Idle apart. It uses no private interface of either tool *[Assumption A-5]* |
| Ownership boundary | Login, subscription, configuration, extensions, model choice, and conversation history remain entirely with the tool |
| Failure handling | Tool not installed: not offered in the new-session form. Tool fails to start: session becomes Exited with the tool's last output viewable. Status undetectable: session shows Working and stays usable through Attach |

Both tools are pinned by constraint C-2. Each has its own detection rules behind one common contract, so the rest of the manager is unaware of which tool a session runs.

## INT-2 — Session host

| Aspect | Description |
|---|---|
| Purpose | A long-lived local service that keeps each agent's terminal alive independently of the manager's own lifetime |
| Direction | Out: create, attach, send input, end, list. In: output content, liveness |
| Frequency | Polled or pushed often enough to meet the 2-second status requirement |
| Isolation | The manager uses a private namespace in the host, named `oxherd`, so it never lists or disturbs terminals the user created for other purposes |
| Failure handling | Host unavailable at launch: the manager explains and exits. Host lost while running: all sessions show Exited and the manager offers no automatic recovery |

## INT-3 — Version control (git)

| Aspect | Description |
|---|---|
| Purpose | Per-session isolation through a branch plus a worktree |
| Operations used | Detect repository, read current commit, create branch, create worktree, check for uncommitted changes, check for unmerged commits, remove worktree, delete branch |
| Operations never used | Commit, merge, rebase, push, pull, fetch, stash, reset |
| Frequency | On session create, on delete, on demand for the delete safety check |
| Failure handling | Any failure surfaces the underlying message unchanged and leaves the repository as it was (FR-5.6) |

## INT-4 — Terminal

| Aspect | Description |
|---|---|
| Purpose | The manager's only user interface surface |
| Used capabilities | Color, mouse reporting, audible bell, window resize events, light/dark preference where the terminal exposes it |
| Platforms | Works in the common terminals of Linux and macOS, including the one shipped with macOS |
| Failure handling | Missing capability degrades the matching feature only: no mouse reporting means keyboard only; no theme signal means "system" behaves as dark *[Assumption A-6]*; bell silenced by the terminal means list-only attention |

## Explicitly absent integrations

Desktop notification service, issue trackers, code hosting platforms, chat tools, telemetry endpoints, update services.
