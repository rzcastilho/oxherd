# Contract: Main screen with live status

Covers: FR-001 … FR-006, FR-010, FR-011, FR-015 … FR-022, FR-027, US1, US2, US3-2/5, US4-2,
US5, SC-005, SC-006, SC-007, SC-009. Research: L-09, L-10, L-11, L-12, L-14.

Delta over [004 main-screen contract](../../004-isolated-workspaces/contracts/main-screen.md) and
[003 main-screen contract](../../003-sessions/contracts/main-screen.md). Forms, dialogs, Stop,
Delete, attach, and notices are unchanged unless stated. Rendering stays plain text (no colors or
styles), verified with `TestBackend::assert_buffer_lines`. All widths are display widths;
truncation never splits a grapheme cluster.

## Session row

```text
<marker>    <symbol> <label>[<flag>]  <name>  <tool>  <location>[  stopping…]  <time>
```

| Part | Text |
|---|---|
| `<marker>` | `> ` on the selected row, two spaces otherwise (003) |
| `<symbol> <label>` | `◌ Starting`, `● Working`, `◆ Waiting`, `◇ Idle`, `○ Exited` |
| `<flag>` | ` ?` with Working and low confidence; ` slow start` with Starting for more than 30 s; otherwise empty |
| `<name>` | Session name as typed |
| `<tool>` | Tool display name |
| `<location>` | `project dir`, the branch, or `workspace removed` (004) |
| `  stopping…` | While Stop or Delete is in progress (003); the label keeps updating |
| `<time>` | Time in status: `<n>s`, `<n>m`, `<n>h`, `<n>d` (single largest unit, integer division, never negative) |

Narrowing when the row is wider than the list area (FR-020), the same for every row:

1. drop `  <time>`;
2. drop `  <tool>`;
3. drop `  <location>` (`  stopping…` stays);
4. cut the name to its longest grapheme prefix that fits followed by `…` (just `…` when nothing
   fits);
5. the paragraph clips at the right edge.

Marker, symbol, label, flag, and name (at least `…`) are never dropped. Rows never wrap. This
replaces 004's two narrowing orders.

## Preview

Drawn directly under the selected session row when the selected session is not Exited:

```text
        <preview line 1>
        <preview line 2>
        …
```

| Rule | Value |
|---|---|
| Indent | 8 spaces |
| Lines (Waiting) | From the dialog's question row: it and the following non-empty rows, up to 5 |
| Lines (other statuses, or Waiting without a question row) | Last 3 non-empty rows of the visible screen |
| Empty row | Only spaces and box-drawing characters U+2500–U+257F |
| Width | Each line cut with `…` to `list width − 8` (grapheme-safe); never wrapped |
| Text | Sanitized: no control or escape characters (FR-016) |
| Height | `min(lines, list_height − visible_rows)`; lines are dropped from the bottom; `0` ⇒ no preview |
| Not shown | Header selected, nothing selected, Exited session, no free rows, no observation yet |

The preview follows the selection on the next draw (previews are kept for every live session).

## Header row

```text
<marker><fold> <name>  Starting <s>  Working <w>  Waiting <a>  Idle <i>  Exited <e>[  ! waiting][  no isolation][  no sessions · n New session]
```

All five counts are live (FR-005). `  ! waiting` appears only on a **folded** header with at least
one Waiting session. The name is cut first so counts and marker stay visible (003 rule).

## Keys

| Key | Action | Where |
|---|---|---|
| `w` | Next waiting (FR-018) | Browse mode, any selection |

`w` behavior:

1. Order: every session in list order (projects in order, sessions in creation order), folded
   groups included.
2. Start after the selected session; with a header selected, start before that project's first
   session; with nothing selected, start at the top. Wrap around once.
3. First Waiting session found ≠ selected ⇒ unfold its project if folded (002 fold save), select
   it, scroll it into view.
4. Only Waiting session is the selected one ⇒ nothing changes, no notice.
5. No Waiting session ⇒ selection unchanged, `Session` notice M-L-NONE-WAITING.

## Key summaries

While at least one session is Waiting, the three browse summaries start with `w Next waiting  `;
otherwise they are exactly the 003/004 texts. `BrowseWorking` is renamed `BrowseRunning` and is
used for Starting, Working, Waiting, and Idle selections.

| State | Text (no session Waiting) | Text (≥ 1 Waiting) |
|---|---|---|
| Header / nothing selected | `a Add project  n New session  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` | `w Next waiting  a Add project  n New session  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` |
| Running session selected | `n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit` | `w Next waiting  n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit` |
| Exited session selected | `n New session  X Delete  ↑↓ Select  f Fold  q Quit` | `w Next waiting  n New session  X Delete  ↑↓ Select  f Fold  q Quit` |

Clipped at the right edge as before.

## Messages

| Id | Kind | Text |
|---|---|---|
| M-L-NONE-WAITING | `Session` | `No session is waiting.` |
| M-L-SCREENS | `HostQuery` | `Could not read the agents' screens from the session host. Session statuses were left unchanged. oxherd tries again every half second; if this keeps happening, quit and restart oxherd.` + `<detail>` |
| M-S-HOST-QUERY (003, changed) | `HostQuery` | `… oxherd asks again every half second; …` (was `every second`; the rest unchanged) |

## Refresh

The screen redraws after every observation tick (every 500 ms while any session is not Exited),
so statuses, counts, `slow start`, and time in status update with no key press. After detach the
next tick runs at once.

## Example (80×24): two projects, `api` unfolded, Waiting session selected

```text
  ▾ api  Starting 0  Working 1  Waiting 1  Idle 1  Exited 0
      ● Working  fix-login  Claude Code  oxherd/fix-login  12m
>     ◆ Waiting  add-tests  Claude Code  oxherd/add-tests  45s
        Do you want to proceed?
        ❯ 1. Yes
          2. Yes, and don't ask again for cargo test commands in /work/api
          3. No, and tell Claude what to do differently (esc)
      ◇ Idle  docs  Claude Code  project dir  3h
  ▸ web  Starting 0  Working 0  Waiting 1  Idle 0  Exited 0  ! waiting
(14 empty rows)
w Next waiting  n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold
```

(Preview lines longer than 72 columns would be cut with `…`; the summary is clipped at 80 columns,
so `  q Quit` falls off the right edge.)

## Example (30 columns): narrowing

```text
>     ● Working ?  a-very-lon…
```

Time, tool, and location are dropped; the name is cut; `?` stays.
