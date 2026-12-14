# 003-antigravity / 001 — Run Antigravity sessions

**Source:** [Overview § Hard constraints](../../oxherd/00-overview.md#hard-constraints), [FR § FR-8 Supported agent tools](../../oxherd/03-functional-requirements.md#fr-8--supported-agent-tools), [FR § Creation](../../oxherd/03-functional-requirements.md#creation), [Integrations § INT-1 Agent tools](../../oxherd/05-integrations.md#int-1--agent-tools-claude-code-antigravity), [Edge cases § EC-1 Startup](../../oxherd/08-edge-cases-and-error-handling.md#ec-1--startup-and-environment)

**Prerequisites:** 001-mvp (all files)

## Prompt

> The developer can run Antigravity agents beside Claude Code agents in the same list, choosing the tool per session, so each task goes to the tool that suits it.
>
> When Antigravity is installed, the new-session form's tool field offers it next to Claude Code; only installed supported tools are offered. The manager starts Antigravity exactly as the user would by hand, in the session's workspace, with the user's existing environment, login, and configuration, and passes and stores no credentials. Everything already built works for Antigravity sessions unchanged: isolated workspaces, attach and detach, stop, delete, quick prompt, pending prompts, Exited output. Support for Antigravity is a second tool adapter behind the same contract as Claude Code, so the rest of the manager does not know which tool a session runs. In this slice the adapter recognizes launch readiness and liveness; until the next slice adds full detection, a running Antigravity session shows Working with the low-confidence marker.
>
> Acceptance scenarios: when only Claude Code is installed, the tool field offers only Claude Code. When both are installed, the user picks Antigravity, and the row shows tool "Antigravity". When Antigravity is uninstalled while recorded Antigravity sessions exist, those sessions show Exited at next launch and the form no longer offers the tool. When a prompt is sent to an Antigravity session still Starting, it is held and delivered once the tool is ready.

## Scope boundary

Does not add Working/Waiting/Idle detection for Antigravity (002) and supports no third tool.
