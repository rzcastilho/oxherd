# 004-personalization / 003 — Remappable key bindings

**Source:** [FR § FR-9 Settings and personalization](../../oxherd/03-functional-requirements.md#fr-9--settings-and-personalization), [FR § Default actions](../../oxherd/03-functional-requirements.md#default-actions), [Journeys § J-7 Adjust settings](../../oxherd/02-user-journeys.md#j-7--adjust-settings), [Data model § DM-5 Key binding](../../oxherd/04-data-model.md#dm-5--key-binding), [Edge cases § EC-6 Settings](../../oxherd/08-edge-cases-and-error-handling.md#ec-6--settings)

**Prerequisites:** 004-personalization/001-settings-screen.md

## Prompt

> The developer can move every action to the keys that fit their keyboard and muscle memory, on Linux and macOS alike, without editing a file.
>
> The settings screen gains a key-bindings section listing every main-screen action — move up and down, fold, add project, new session, quick prompt, attach, jump to next Waiting, stop, delete, settings, help, quit — plus the detach key. The user selects an action and presses the new key; the binding applies at once and persists. A key already used by another action in the same scope is rejected with a message naming that action. If the terminal never delivers the pressed key, the capture step times out with an explanation and the old binding stays. Quit and Detach can be changed but never left unbound. A reset restores the defaults, which are identical on both platforms. The always-visible key hint line reflects current bindings.
>
> Acceptance scenarios: when the user binds Stop to the key already used by Delete, the manager rejects it and says "used by Delete". When the user tries to clear the Detach binding, the manager refuses. When the user presses a modifier combination that the macOS terminal intercepts, the capture times out and the old binding stays. When the user resets to defaults, every action returns to its original key and the hint line updates.

## Scope boundary

No import or export of binding sets and no per-project bindings.
