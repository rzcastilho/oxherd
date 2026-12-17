# Contract: Diagnostics View (screen and keys)

**Feature**: `specs/015-diagnostics-view/spec.md` | Covers FR-001 to FR-003, FR-007 to FR-009,
FR-011, FR-012, FR-017, and US1 to US4.

This is the user-facing contract of the view. Tests assert these strings exactly.

> **Superseded by 019 (2026-12-17)**: the state paths move to `<home>/.oxherd/state/`, and the `Files` block gets a
> third line after the activity log: `  worktrees: <home>/.oxherd/worktrees` (built from the same location the
> code uses; not opened or checked; shown even if the folder does not exist yet). Example below, now:
> `saved state: /home/dev/.oxherd/state/state.json`, `activity log: /home/dev/.oxherd/state/activity.log`,
> `worktrees: /home/dev/.oxherd/worktrees`. The text below is kept as history.

## 1. Opening and closing

| Screen | Key | Effect |
|--------|-----|--------|
| Browse (any browse summary state, including `BrowseEmpty`) | a key bound to Diagnostics (`i` by default) | Gather facts once ([diagnostics-sources.md](./diagnostics-sources.md) §1). Set `Mode::Diagnostics` with `scroll = 0`. Draw in the same event-loop turn. |
| Browse | `i` with a modifier, when not bound | Nothing new. Existing behavior. |
| Input, QuickPrompt, NewSession form | `i` | Typed as text, as today. |
| ConfirmRemove, ConfirmStop, ConfirmDelete, ConfirmStopUnassigned, ConfirmDeleteUnassigned, CreateFailed | `i` | "Any other key" behavior, as today: cancel. |
| FinalOutput | `i` | Nothing, as today. |
| Diagnostics | `Esc` (no modifier) or a key bound to Diagnostics | `Mode::Browse`. `selected`, `offset`, and every project's fold state are unchanged. |
| Diagnostics | `↑` or `k` | Scroll up one wrapped line (saturating at 0). |
| Diagnostics | `↓` or `j` | Scroll down one wrapped line (clamped at render). |
| Diagnostics | `PgUp` | Scroll up one page (`page` = rows of the last drawn content area). |
| Diagnostics | `PgDn` | Scroll down one page (clamped at render). |
| Diagnostics | `Ctrl+C` | Force-quit, as in every screen. |
| Diagnostics | any other key (`q`, Enter, `S`, `X`, `n`, `p`, `f`, `r`, `a`, `w`, `Ctrl+]`, …) | Nothing. The view stays open, notices stay, and no host call, save, or log entry happens. |

The view offers no action that repairs, installs, restarts, or edits anything (FR-013, US4
scenario 4).

## 2. Content lines (before wrapping)

`DiagnosticsReport::lines()` returns exactly these lines, in this order. Two spaces indent a fact,
and four spaces indent a tool's detection line. `""` is an empty line.

```text
Diagnostics
""
Agent tools
  <display_name>: <tool state>
    status detection: <mode>
  … one pair per tool, in SESSION_TOOLS order (Claude Code, then Antigravity)
""
Session host
  availability: <availability>
  sessions: <count>
""
Terminal
  color: <color>
  mouse reporting: <mouse>
  theme signal: <theme>
""
Files
  saved state: <state dir>/state.json
  activity log: <state dir>/activity.log
```

Value table:

| Placeholder | Case | Text |
|-------------|------|------|
| `<tool state>` | installed | `installed at <resolved executable path>` |
| | missing | `missing (<command> not found on PATH)`, where `<command>` is `claude` or `agy` |
| `<mode>` | adapter recognizes Idle | `full` |
| | otherwise | `reduced (no Waiting or Idle)` |
| `<availability>` | probe `Available { program }` | `available at <program>` |
| | probe `Unavailable { reason, .. }` | `unavailable (<reason>)` |
| `<count>` | `Listing(m)` | `<m.len()>` (for example `3`, or `0`) |
| | `NoServer` | `0 (no server running)` |
| | `Unknown(_, cause)` or host unavailable | `unknown (<reason>)` |
| `<color>` | `Available` / `Unavailable` / `NotChecked` | `available` / `unavailable` / `not checked (oxherd draws with 256 colors)` |
| `<mouse>` | `On` / `Off` | `on` / `off (keyboard only)` |
| `<theme>` | `Light` / `Dark` / `None` | `light` / `dark` / `none (using dark)` |
| `<reason>` | closed set (FR-016) | `not found on PATH`, `timed out`, `could not be run`, `exited with code N`, `exited abnormally` |

Production terminal lines (US3 scenario 4, SC-007): color is always `not checked (oxherd draws with 256 colors)`. Mouse reporting follows the mouse setting when the view opens. The theme signal follows `COLORFGBG`, the signal the System theme reads. With the mouse on and no signal:

```text
  color: not checked (oxherd draws with 256 colors)
  mouse reporting: on
  theme signal: none (using dark)
```

Example at 80×24 (Claude Code installed, Antigravity missing, 2 sessions; the list area is 23
rows, and the summary is on row 24):

```text
Diagnostics

Agent tools
  Claude Code: installed at /home/dev/.local/bin/claude
    status detection: full
  Antigravity: missing (agy not found on PATH)
    status detection: full

Session host
  availability: available at /usr/bin/tmux
  sessions: 2

Terminal
  color: not checked (oxherd draws with 256 colors)
  mouse reporting: on
  theme signal: none (using dark)

Files
  saved state: /home/dev/.local/state/oxherd/state.json
  activity log: /home/dev/.local/state/oxherd/activity.log


↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back
```

## 3. Drawing

- The view replaces the list area. The notices area, the input area (height 0), and the one-row
  summary keep the existing layout of `render`.
- Each line of §2 is wrapped with the existing `wrap(text, width)` of `src/ui/render.rs`. It breaks
  at spaces and splits a word wider than the width. Nothing is truncated (FR-017, edge case "very
  long path"). An empty line stays one empty line.
- Rows `scroll .. scroll + height` of the wrapped lines are drawn, where `height` is the content
  area's row count. Before drawing, `scroll` is clamped to `wrapped.len().saturating_sub(height)`,
  and `page` is set to `max(height, 1)`.
- A resize re-wraps at the new width and re-clamps `scroll`. Closing still returns the same
  selection (edge case "resized while open").
- Plain text. The active theme paints it like every other screen.

## 4. Bottom row (key summary)

| State | Text |
|-------|------|
| `SummaryState::Diagnostics` | `↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back` (`i` is the first key bound to Diagnostics) |
| `BrowseEmpty` | `a Add project  i Diagnostics  q Quit` |
| `Browse` | `a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  q Quit` |
| `BrowseRunning` | `n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnostics  q Quit` |
| `BrowseExited` | `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  i Diagnostics  q Quit` |
| `BrowseUnassigned` | `Enter Attach  S Stop  X Delete  ↑↓ Select  i Diagnostics  q Quit` |
| `BrowseUnassignedExited` | `Enter Attach  X Delete  ↑↓ Select  i Diagnostics  q Quit` |

While a session is Waiting, the five non-empty browse summaries keep the `w Next waiting  ` prefix,
as today. All other summaries are unchanged.

After the rebase onto main (spec amendment 2026-12-17), every browse summary also has `? Help` first and `s Settings` between `i Diagnostics` and `q Quit`, and each pair shows the action's first bound key. For example, `BrowseEmpty` reads `? Help  a Add project  i Diagnostics  s Settings  q Quit`.

## 5. Snapshot sizes

Render snapshots are taken on the in-memory `TestBackend`:

- **80×24**: the whole report fits, as in the example above.
- **40×10**: lines wrap, and the content area is 9 rows. The snapshots show the first page, the
  page after one `PgDn`, and the clamped last page after repeated `PgDn`. Every line of §2 is
  reachable by scrolling, and `Esc` closes the view at this size.
