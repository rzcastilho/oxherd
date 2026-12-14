# 004-personalization / 001 — Settings screen and themes

**Source:** [FR § FR-9 Settings and personalization](../../oxherd/03-functional-requirements.md#fr-9--settings-and-personalization), [Journeys § J-7 Adjust settings](../../oxherd/02-user-journeys.md#j-7--adjust-settings), [Data model § DM-4 Settings](../../oxherd/04-data-model.md#dm-4--settings), [Integrations § INT-4 Terminal](../../oxherd/05-integrations.md#int-4--terminal), [NFR § Usability and accessibility](../../oxherd/06-non-functional-requirements.md#usability-and-accessibility), [Edge cases § EC-6 Settings](../../oxherd/08-edge-cases-and-error-handling.md#ec-6--settings)

**Prerequisites:** 001-mvp (all files), 003-antigravity/001-antigravity-sessions.md

## Prompt

> The developer can tune the manager to their day — light or dark theme, bell on or off, the tool and isolation they usually want, and how many agents their machine can bear — from a settings screen inside the manager, with every change taking effect immediately and without restart.
>
> Settings opens from the main screen and lists: theme (light, dark, or follow the system, default system), bell (on/off, default on), default tool for new sessions (default the first installed supported tool), default isolation (on/off, default on), and session limit (whole number, minimum 1, default 10). Each change applies at once and persists. Both themes meet a text contrast ratio of at least 4.5:1, and status stays readable by symbol and label in either. "Follow the system" uses the terminal's light/dark signal where exposed, and dark otherwise. Lowering the session limit below the current count stops nothing; it only blocks new sessions until the count falls. The limit-reached message now points to this screen.
>
> Acceptance scenarios: when the user switches theme to light, the list redraws in light colors immediately. When the user sets the limit to 3 with 5 sessions running, all 5 keep running and New session is refused with the limit and count. When the terminal exposes no theme preference and theme is "system", the manager uses dark. When the user sets the default tool to Antigravity, the next new-session form preselects it.

## Scope boundary

Mouse and key-binding settings come in 002 and 003 of this wave; no per-project defaults.

## Open questions

- Q-5: a per-project default tool is undecided; this slice offers one global default.
