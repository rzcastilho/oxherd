# 001-mvp / 006 — Attention bell

**Source:** [FR § FR-6 Attention cue](../../oxherd/03-functional-requirements.md#fr-6--attention-cue), [Journeys § J-3 Notice and answer](../../oxherd/02-user-journeys.md#j-3--notice-and-answer-a-waiting-agent), [Integrations § INT-4 Terminal](../../oxherd/05-integrations.md#int-4--terminal), [Edge cases § EC-4 Prompts and status](../../oxherd/08-edge-cases-and-error-handling.md#ec-4--prompts-and-status)

**Prerequisites:** 001-mvp/005-live-status-claude-code.md

## Prompt

> The developer is alerted when an agent needs them, even while working in another window, so no agent sits idle unnoticed. The target is that the user notices an agent needing input in under 10 seconds while the manager is visible or audible.
>
> The manager emits one terminal bell when a session changes from Working to Waiting or from Working to Idle. No bell sounds for the session the user is currently attached to. Several transitions within a short interval produce a single bell, so many sessions finishing at once ring once while each row still updates individually. The bell only sounds while the manager is running; transitions that happen while it is closed are visible in the list on the next launch without a bell. The bell is on by default and controlled by a stored bell setting; the settings screen to change it arrives later, so for now the stored value is the default. If the terminal silences the bell, attention falls back to the list alone.
>
> Acceptance scenarios: when a detached session goes from Working to Waiting, exactly one bell sounds. When the user is attached to session A and A goes Working to Idle, no bell sounds; when session B does the same at that moment, one bell sounds. When four sessions go Idle within one second, one bell sounds. When Starting turns into Idle or Working, no bell sounds.

## Scope boundary

No desktop notifications, no distinct sounds per status, and no bell for transitions that completed during sleep (002-resilience).

## Open questions

- Q-4: whether the bell should distinguish Waiting from Idle is undecided; this slice rings the same for both.
