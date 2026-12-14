# 004-personalization / 002 — Mouse support

**Source:** [FR § FR-10 Input](../../oxherd/03-functional-requirements.md#fr-10--input), [FR § FR-9 Settings and personalization](../../oxherd/03-functional-requirements.md#fr-9--settings-and-personalization), [Persona § Edge variants of P-1](../../oxherd/01-personas-and-jobs.md#edge-variants-of-p-1), [Integrations § INT-4 Terminal](../../oxherd/05-integrations.md#int-4--terminal)

**Prerequisites:** 004-personalization/001-settings-screen.md

## Prompt

> A developer who leans on the mouse can select, fold, and open sessions by click and scroll, while a keyboard-only developer loses nothing.
>
> With mouse support on, a click selects a row, a click on a project header folds or unfolds it, a double-click on a session attaches to it, and the wheel scrolls the list. While attached, the agent tool receives mouse input as it would in its own terminal. Mouse support is on by default and has an on/off switch in the settings screen; turning it off returns all mouse input to the terminal immediately. If the terminal does not report mouse events, the manager works keyboard-only with no error. Every action remains available from the keyboard.
>
> Acceptance scenarios: when the user clicks the "api" header, the group folds and still shows its status counts. When the user double-clicks a Waiting session, the agent interface opens, and the detach key returns to the list with that session selected. When the user turns mouse support off, clicking a row no longer changes the selection and the terminal's own text selection works. When the user scrolls with 25 sessions listed, the list scrolls without moving the selection off-screen.

## Scope boundary

No drag-and-drop and no mouse-driven reordering of projects.
