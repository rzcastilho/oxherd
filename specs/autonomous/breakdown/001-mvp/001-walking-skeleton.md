# 001-mvp / 001 — Walking skeleton: launch, environment check, empty list

**Source:** [Overview § Hard constraints](../../oxherd/00-overview.md#hard-constraints), [Journeys § J-1 First run](../../oxherd/02-user-journeys.md#j-1--first-run-and-first-project), [FR § FR-7 Persistence](../../oxherd/03-functional-requirements.md#fr-7--persistence), [FR § FR-8 Supported agent tools](../../oxherd/03-functional-requirements.md#fr-8--supported-agent-tools), [Integrations § INT-2 Session host](../../oxherd/05-integrations.md#int-2--session-host), [Integrations § INT-4 Terminal](../../oxherd/05-integrations.md#int-4--terminal), [NFR § Reliability](../../oxherd/06-non-functional-requirements.md#reliability), [NFR § Security and privacy](../../oxherd/06-non-functional-requirements.md#security-and-privacy), [NFR § Maintainability](../../oxherd/06-non-functional-requirements.md#maintainability), [NFR § Portability](../../oxherd/06-non-functional-requirements.md#portability), [Edge cases § EC-1 Startup](../../oxherd/08-edge-cases-and-error-handling.md#ec-1--startup-and-environment), [Edge cases § Error message standard](../../oxherd/08-edge-cases-and-error-handling.md#error-message-standard)

**Prerequisites:** None — first slice of the MVP.

## Prompt

> A solo developer who runs several AI coding agents in parallel can type `oxherd` in any terminal on Linux or macOS and get the manager's main screen: one list, empty for now, with a centered hint "Add a project to begin" and a one-line summary of the primary keys that is always visible. This slice proves the whole product can be built, installed as a single self-contained program, launched, and quit on both platforms with identical behavior.
>
> On launch the manager checks its environment. It confirms the session host is available and uses only its own private namespace called `oxherd`, so it never lists or disturbs terminals the user created for other purposes. It detects which of the two supported agent tools — Claude Code and Antigravity — are installed and reports any that are missing, saying how that limits the manager. It ensures only one manager instance controls the session set. It creates its saved-state location in the conventional per-user place for each platform, readable only by the owning user, written so an interrupted write always leaves the previous valid state readable. It stores no credentials and opens no network listener. Quitting needs no confirmation. Default keys are the same on Linux and macOS and use only keys both platforms' common terminals deliver without extra configuration.
>
> Constraints: implemented in Rust with tmux as the session host; no other runtime dependency beyond git and the agent tools.
>
> Acceptance scenarios: when the session host is not installed, the manager states what is missing, that saved state was left unchanged, and exits. When neither agent tool is installed, the manager opens, explains that no sessions can be created, and names the tools it looks for. When a second `oxherd` is launched while one runs, the second explains that one is already running and exits. When the user presses the Quit key, the manager exits immediately.

## Scope boundary

No projects, sessions, or status detection yet — only the launchable shell, environment checks, single-instance guard, and the state store.

## Open questions

- Q-10: minimum supported macOS and Linux versions are undecided; this sets the build and test matrix.
