# 001-mvp / 007 — Quick prompt and spawn with prompt

**Source:** [FR § FR-4 Quick prompt](../../oxherd/03-functional-requirements.md#fr-4--quick-prompt), [FR § Creation](../../oxherd/03-functional-requirements.md#creation), [Journeys § J-2 Spawn](../../oxherd/02-user-journeys.md#j-2--spawn-a-session-with-a-prompt), [Journeys § J-3 Notice and answer](../../oxherd/02-user-journeys.md#j-3--notice-and-answer-a-waiting-agent), [Data model § DM-2 Session](../../oxherd/04-data-model.md#dm-2--session), [Data model § Data not stored](../../oxherd/04-data-model.md#data-not-stored), [NFR § Security and privacy](../../oxherd/06-non-functional-requirements.md#security-and-privacy), [Edge cases § EC-3 Session creation](../../oxherd/08-edge-cases-and-error-handling.md#ec-3--session-creation), [Edge cases § EC-4 Prompts and status](../../oxherd/08-edge-cases-and-error-handling.md#ec-4--prompts-and-status)

**Prerequisites:** 001-mvp/004-isolated-workspaces.md, 001-mvp/005-live-status-claude-code.md

## Prompt

> The developer can answer a waiting agent, give an idle agent its next instruction, or fan out new tasks — all from the list, without attaching and without losing their place.
>
> With a session selected, Quick prompt opens a text input that accepts multiple lines and paste. On confirm the manager delivers the text to that session exactly as if the user had typed and submitted it there; the text is never interpreted as a command by the manager. Focus returns to the list and the status updates normally. Cancel discards the text. A prompt to a Working session is delivered immediately and the agent decides how to handle it. A prompt to a Starting session is held as a pending prompt and delivered once the agent is ready, never typed into a login or first-run screen. The manager keeps no prompt history.
>
> The new-session form gains its fourth field, an optional initial prompt. With a project header selected, Quick prompt opens that form with the cursor in the prompt field, so spawning a task takes seconds: the session appears as Starting, then Working once the prompt is delivered, or Idle without a prompt.
>
> Acceptance scenarios: when the user sends "yes, run the tests" to a Waiting session, the agent receives it and the row moves to Working. When the session exits between opening the input and confirming, the send is refused with a message and the text stays in the input to copy. When the user confirms an empty prompt, nothing is sent and the input closes. When the agent shows a selection dialog instead of a text field, the manager warns that the session is asking for a selection and suggests Attach, but still lets the user send.

## Scope boundary

No saved prompt library and no prompt history.
