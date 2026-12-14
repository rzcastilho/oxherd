# 001-mvp / 005 — Live status for Claude Code sessions

**Source:** [FR § FR-3 Session list and live status](../../oxherd/03-functional-requirements.md#fr-3--session-list-and-live-status), [FR § FR-8 Supported agent tools](../../oxherd/03-functional-requirements.md#fr-8--supported-agent-tools), [FR § FR-1 Projects](../../oxherd/03-functional-requirements.md#fr-1--projects), [Journeys § J-3 Notice and answer](../../oxherd/02-user-journeys.md#j-3--notice-and-answer-a-waiting-agent), [Data model § Lifecycle](../../oxherd/04-data-model.md#lifecycle), [Integrations § INT-1 Agent tools](../../oxherd/05-integrations.md#int-1--agent-tools-claude-code-antigravity), [NFR § Performance](../../oxherd/06-non-functional-requirements.md#performance), [NFR § Scale](../../oxherd/06-non-functional-requirements.md#scale), [NFR § Usability and accessibility](../../oxherd/06-non-functional-requirements.md#usability-and-accessibility), [NFR § Internationalization](../../oxherd/06-non-functional-requirements.md#internationalization), [NFR § Maintainability](../../oxherd/06-non-functional-requirements.md#maintainability), [Edge cases § EC-2 Layout states](../../oxherd/08-edge-cases-and-error-handling.md#ec-2--empty-loading-and-layout-states), [Edge cases § EC-4 Prompts and status](../../oxherd/08-edge-cases-and-error-handling.md#ec-4--prompts-and-status)

**Prerequisites:** 001-mvp/003-sessions.md

## Prompt

> The developer sees, in one list, which Claude Code agent is working, which is waiting for them, and which has finished, without visiting any session. This is the core of the product: knowing where attention is needed at a glance.
>
> Each session shows one of five statuses: Starting (launching, not ready for input), Working (producing output or running actions), Waiting (blocked on a permission request, question, or choice), Idle (finished its turn, accepts a new prompt), and Exited (process ended). The manager infers status only from the agent's visible terminal output and liveness, through a tool adapter for Claude Code that sits behind one common contract so other tools can be added in one place. Detection is verifiable against recorded output samples. A status must hold briefly before it is shown, so Working/Idle flicker is smoothed. When the manager cannot decide with confidence it shows Working with a subtle low-confidence marker, never a guessed Waiting or Idle; Attach always still works.
>
> Each row shows status symbol and text label (never color alone), name, tool, branch or "project dir", and time in current status. Changes appear within 2 seconds without user action; key presses respond within 100 milliseconds; with 10 idle sessions the manager uses under 2% of one core, and its memory does not grow with agent output. Project headers show per-status counts, and a folded header flags any Waiting session. The selected session shows a short preview of its latest output lines. One key jumps to the next Waiting session across all projects. Long names and previews truncate with an ellipsis and handle wide Unicode characters; the list stays usable at 80×24.
>
> Acceptance scenarios: when Claude Code asks for permission, the row shows Waiting within 2 seconds and the preview shows the question. When a session is Starting for over 30 seconds, the row adds "slow start". When Claude Code's output changes shape after an update, the row shows Working with the low-confidence marker.

## Scope boundary

Claude Code only; Antigravity detection comes in 003-antigravity, and the bell comes in 006.
