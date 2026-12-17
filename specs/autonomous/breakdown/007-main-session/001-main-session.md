# 007-main-session / 001 — Main session: an always-on agent that manages the others

**Source:** [§ Context](../../main-session.md#context), [§ How Agent Deck does it](../../main-session.md#how-agent-deck-does-it), [§ Mapping to oxherd](../../main-session.md#mapping-to-oxherd), [§ 2. Main session](../../main-session.md#2-main-session), [§ 4. Interface](../../main-session.md#4-interface), [§ Known risks](../../main-session.md#known-risks), [§ Verification](../../main-session.md#verification)

**Prerequisites:** 006-control-interface/001-control-read-verbs.md and 006-control-interface/002-control-acting-verbs.md. It builds on the settings screen (004-personalization/001-settings-screen.md) and on state recovery and Unassigned sessions (002-resilience/001-state-recovery-and-unassigned.md).

## Prompt

> When the developer opens the manager, one agent is already there to run the others. The developer attaches to it and says what they want in plain language ("start a session in api to fix the login test", "what is blocked?", "stop the idle ones"), and the agent does it through the control interface.>
> At launch the manager makes sure the main session exists. If it runs from an earlier launch, it is reused; if not, it is started with the default tool from settings, or the first installed tool when none is chosen. It belongs to no project, does not count against the session limit, and is never listed as Unassigned. It is one pinned row named "Main" above all projects, with live status. Enter or double-click attaches. Stop and delete do nothing on it and the status line says why. If its agent ends, the row shows Exited and Enter starts it again.
>
> The main session runs in a folder of its own inside the manager's folder. The manager writes the agent's instructions there in the file names both tools read (`CLAUDE.md` and `AGENTS.md`, same text): its role, every control command with an example, and the full path of the running `oxherd`. These two are rewritten at each start. It also writes `POLICY.md` (what the agent may answer alone and what it must bring to the developer) and `LEARNINGS.md` (notes the agent appends) only when they are missing, so edits survive. For Claude Code it writes a permission list in that folder only: read commands run without asking, `spawn` and `stop` ask. The developer's own tool configuration is never touched. A setting turns the main session off.
>
> Acceptance scenarios: when the manager starts with one tool installed, the "Main" row appears and reaches Idle without any key press. When the manager is closed and opened again, there is still exactly one main session. When ten sessions run and the limit is ten, the main session still starts. When no tool is installed, the manager opens with one notice and no "Main" row. When the developer has edited `POLICY.md`, a restart keeps the edit. When saved state from the previous format is loaded, it opens without loss.

## Scope boundary

The main session acts only when the developer talks to it: no automatic events, no heartbeat, no escalation cue (007-main-session/002-events-and-heartbeat.md); one global main session only, no chat bridge.

## Open questions

- The control commands refuse to send to or stop the main session itself. Whether another session may send a prompt to the main session is not decided; the current choice is no.
- Whether the main session's tool gets its own setting, separate from the default tool. The current choice is to reuse the default tool.
- Antigravity has no known equivalent of the per-folder permission list; with Antigravity the agent may ask before each control command.
