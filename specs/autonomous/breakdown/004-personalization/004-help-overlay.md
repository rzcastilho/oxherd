# 004-personalization / 004 — Help overlay

**Source:** [FR § FR-10 Input](../../oxherd/03-functional-requirements.md#fr-10--input), [Persona § Edge variants of P-1](../../oxherd/01-personas-and-jobs.md#edge-variants-of-p-1), [Edge cases § EC-6 Settings](../../oxherd/08-edge-cases-and-error-handling.md#ec-6--settings)

**Prerequisites:** 004-personalization/003-key-bindings.md

## Prompt

> A developer returning after days away can see every action and its current key in one place, without leaving the list or reading documentation.
>
> The Help key opens an overlay above the list showing all actions with their current bindings, grouped by scope (list, project header, session, attached session), with a one-line description each. The overlay reflects remapped keys. It notes that some modifier keys need terminal configuration on macOS. It closes with the Help key or Escape and returns focus to the same selection. It is readable at 80 columns by 24 rows, scrolling if needed.
>
> Acceptance scenarios: when the user remapped Attach to a new key, the overlay shows the new key for Attach. When the user opens the overlay with a session selected and closes it, the same session is still selected. When the terminal is 80×24, every entry is reachable by scrolling. When the user presses an action key while the overlay is open, nothing happens except closing keys and scrolling.

## Scope boundary

No searchable help, no tutorial, and no external documentation.
