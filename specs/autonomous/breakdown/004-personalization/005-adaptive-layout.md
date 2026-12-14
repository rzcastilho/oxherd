# 004-personalization / 005 — Adaptive layout for small terminals

**Source:** [NFR § Usability and accessibility](../../oxherd/06-non-functional-requirements.md#usability-and-accessibility), [NFR § Internationalization](../../oxherd/06-non-functional-requirements.md#internationalization), [Persona § Edge variants of P-1](../../oxherd/01-personas-and-jobs.md#edge-variants-of-p-1), [Edge cases § EC-2 Layout states](../../oxherd/08-edge-cases-and-error-handling.md#ec-2--empty-loading-and-layout-states)

**Prerequisites:** 001-mvp (all files)

## Prompt

> The developer can keep the manager in a narrow side pane or a short window and still read every session's status.
>
> The list is fully usable at 80 columns by 24 rows. In narrower windows it drops lower-priority columns in a fixed order — time in status first, then tool, then branch — while status symbol, label, and name always remain. Below a minimum size the manager replaces the list with a single message asking the user to enlarge the window, and restores the list as soon as there is room. Long names and preview lines truncate with an ellipsis and never wrap; wide Unicode characters, such as CJK project names, never break alignment. When the terminal is resized while attached, the agent tool receives the new size, and the list re-lays out on detach.
>
> Acceptance scenarios: when the window shrinks from 80 to 60 columns, the time-in-status column disappears first. When it shrinks further, tool disappears, then branch. When it falls below the minimum, the enlarge message appears; when widened, the list returns with the same selection. When a project is named with wide characters, row columns stay aligned.

## Scope boundary

No user-configurable column choice or order.
