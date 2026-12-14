# 005-observability / 002 — Diagnostics view

**Source:** [NFR § Observability](../../oxherd/06-non-functional-requirements.md#observability), [Integrations § INT-2 Session host](../../oxherd/05-integrations.md#int-2--session-host), [Integrations § INT-4 Terminal](../../oxherd/05-integrations.md#int-4--terminal)

**Prerequisites:** 005-observability/001-activity-log.md

## Prompt

> The developer can see in one screen why the manager behaves as it does on this machine: which agent tools it found, whether the session host is healthy, what the terminal supports, and where its files are.
>
> A diagnostics view, opened from the main screen, reports: each supported agent tool (Claude Code, Antigravity) as installed or missing, and for each the detection mode its adapter is using (full or reduced); the session host's availability and the number of sessions in the `oxherd` namespace; terminal capabilities the manager detected (color, mouse reporting, theme signal); and the paths of saved state and the activity log. It closes back to the list with the same selection. It shows no credentials and no agent output.
>
> Acceptance scenarios: when Antigravity is not installed, the view lists it as missing. When the Antigravity adapter is in reduced mode, the view says so. When the terminal exposes no theme preference, the view shows "theme signal: none (using dark)". When the user closes the view, the list returns with the same session selected.

## Scope boundary

No in-place repair actions; the view only reports.
