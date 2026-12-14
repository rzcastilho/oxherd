# 09 — Assumptions and Open Questions

## Assumptions

| ID | Assumption | Affects |
|---|---|---|
| A-1 | Diff review with line comments is out of scope. It was not selected as a feature to keep, and it was not confirmed as cut either. | 00, FR scope |
| A-2 | There is no scripting or command-line interface beyond launching the interactive manager. The reference product has one mainly to serve saved prompts and orchestration, both cut. | 00 |
| A-3 | When status is uncertain, showing Working is preferable to a possibly false Waiting or Idle. | FR-3.8, AD-3 |
| A-4 | Only one manager instance runs at a time. | FR-7.5 |
| A-5 | Both supported tools can be told apart as Working / Waiting / Idle from their visible terminal output alone. This is unverified for Antigravity. | INT-1, FR-8.3 |
| A-6 | "Follow system" theme falls back to dark when the terminal exposes no preference. | FR-9.1, EC-6.5 |
| A-7 | Quick prompt may be sent to a session showing a choice dialog, after a warning. | EC-4.2 |
| A-8 | "10 by default" means a configurable limit on concurrent non-Exited sessions, default 10. | C-6, FR-2.5, FR-9.5 |
| A-9 | Projects are the only grouping level; no nested groups, no manual reordering. | FR-1 |
| A-10 | New isolated branches start from the project's currently checked-out commit, not from a chosen base branch. | FR-5.1 |
| A-11 | The bell rings for both Waiting and Idle transitions, not only Waiting. | FR-6.1 |
| A-12 | Sessions lost to a machine restart are acceptable, since revive is out of scope. | FR-7.6 |
| A-13 | English-only interface. | NFR-6.1 |
| A-15 | The launch command is `oxherd` (no shorter alias), the branch prefix is `oxherd/`, the worktree folder is `<project>-oxherd`, and the private session namespace is `oxherd`. | C-7, FR-5.2, FR-5.3, INT-2 |
| A-16 | macOS support means full feature parity, not a reduced mode. Windows stays out of scope. | C-1, NFR-9 |
| A-17 | Both supported agent tools and the session host are available on macOS and behave the same there as on Linux. | INT-1, INT-2 |
| A-18 | Saved state does not need to move between a Linux machine and a macOS machine. | NFR-9.5 |
| A-14 | Exited sessions stay in the list until the user deletes them; there is no automatic cleanup. | FR-2.10 |

## Open questions

| ID | Question | Why it matters |
|---|---|---|
| Q-1 | Should diff review come back in a minimal form (for example, a read-only summary of changed files per session)? | Without it the user needs another tool to see what each agent changed |
| Q-2 | Should the new-session form let the user choose the base branch? | Starting from the current commit is simplest but wrong when the project directory sits on a feature branch |
| Q-3 | After a restart, should an Exited session offer "start a new session in the same workspace"? | Strictly this is not revive, but it avoids recreating workspaces after every reboot |
| Q-4 | Should the bell distinguish Waiting from Idle (for example, ring only for Waiting, or ring twice)? | Idle after a long task and a blocking question have different urgency |
| Q-5 | Is a per-project default tool wanted, or is one global default enough? | Some repositories may consistently suit one tool |
| Q-6 | Should the worktree location and branch prefix be configurable? | Fixed values are simpler; some repository layouts make a sibling folder inconvenient |
| Q-7 | Does Antigravity expose reliable visible cues for the Waiting state? | Determines whether A-5 holds or whether that tool gets reduced status (Working / Exited only) |
| Q-8 | Should the manager offer a one-key "open workspace in my editor or a shell"? | Embedded shell is cut, but jumping to the workspace is a frequent need during review |
| Q-10 | Which macOS and Linux versions are the minimum supported? | Sets the test matrix in NFR-9.6 |
| Q-9 | Should Exited sessions older than some age be hidden or cleaned up automatically? | Keeps the list short over weeks of use |
