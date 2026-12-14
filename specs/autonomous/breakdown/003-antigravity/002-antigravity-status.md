# 003-antigravity / 002 — Live status for Antigravity sessions

**Source:** [FR § FR-8 Supported agent tools](../../oxherd/03-functional-requirements.md#fr-8--supported-agent-tools), [FR § FR-3 Session list and live status](../../oxherd/03-functional-requirements.md#fr-3--session-list-and-live-status), [Integrations § INT-1 Agent tools](../../oxherd/05-integrations.md#int-1--agent-tools-claude-code-antigravity), [NFR § Maintainability](../../oxherd/06-non-functional-requirements.md#maintainability), [Edge cases § EC-4 Prompts and status](../../oxherd/08-edge-cases-and-error-handling.md#ec-4--prompts-and-status), [Assumptions § Assumptions](../../oxherd/09-assumptions-and-open-questions.md#assumptions)

**Prerequisites:** 003-antigravity/001-antigravity-sessions.md

## Prompt

> The developer sees Antigravity agents' Working, Waiting, and Idle states in the list and hears the bell for them, exactly as for Claude Code, so the attention loop covers every agent regardless of tool.
>
> The Antigravity adapter learns to recognize Starting, Working, Waiting (a permission request, question, or choice), and Idle from Antigravity's visible terminal output alone, using no private interface. Its rules live entirely inside that adapter and are verified against recorded samples of Antigravity output. Smoothing, the low-confidence fallback to Working, the bell rules, the preview, and jump-to-next-Waiting all apply unchanged. If Antigravity does not expose a reliable visible cue for Waiting, the adapter reports a reduced status set — Starting, Working, Exited — and the row says so, rather than guessing; the session stays fully usable through Attach.
>
> Acceptance scenarios: when Antigravity asks for approval to run a command, the row shows Waiting within 2 seconds and one bell sounds. When Antigravity finishes its turn, the row shows Idle. When a recorded Antigravity sample of an unknown shape is replayed, the detector returns Working with low confidence. When the adapter runs in reduced mode, the row shows Working while the process lives and never shows Waiting or Idle.

## Scope boundary

Does not change Claude Code detection or the common adapter contract.

## Open questions

- Q-7: whether Antigravity exposes reliable visible cues for Waiting decides between full and reduced status for this tool (assumption A-5 is unverified).
