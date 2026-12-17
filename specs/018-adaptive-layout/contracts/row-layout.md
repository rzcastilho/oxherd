# Contract: Row Layout at Every Width from the Minimum Up

> **Amended by 020** (`specs/020-modern-interface/contracts/chrome.md` and
> `contracts/two-pane.md`): the row rules below still describe the Compact tier and the one-pane
> framed tier (the rows lose two columns to the pane border). From 100 columns with a non-empty
> list, the two-pane tier replaces the project header and session rows by the sidebar and card
> layouts of two-pane §2 and §3.

**Feature**: `specs/018-adaptive-layout` | Makes the 005 narrowing rules (FR-020, FR-021 of 005)
a verified contract and adds the FR-004 steps. Decisions AL-xx are in
[../research.md](../research.md). `cells(s)` is the display width defined in
[../data-model.md](../data-model.md) §6.

## 1. Width measure

- Every width below is `cells`: grapheme clusters, each measured as the ratatui buffer draws it
  (wide character 2, combining mark 0 inside its cluster, ZWJ emoji sequence one cluster,
  halfwidth sound marks U+FF9E/U+FF9F 1 each, control characters skipped).
- A cut is made between clusters only. When the next cluster would cross the limit, the cut is
  made before it and `…` follows; a wide character is never split.

## 2. Session row

Parts (data-model.md §7): `head = marker + "    " + symbol + " " + label + flag + "  "`,
`tool = "  " + tool name`, `location = "  " + (project dir | branch | workspace removed)`,
`stop = "  stopping…"` or empty, `time = "  " + time in status`.

The first step whose text has `cells(text) <= W` is drawn. Each row decides alone (FR-003).

| Step | Text | Condition to reach it |
|---|---|---|
| 1 | `head name tool location stop time` | — |
| 2 | `head name tool location stop` | step 1 too wide |
| 3 | `head name location stop` | step 2 too wide |
| 4 | `head name stop` | step 3 too wide |
| 5 | `head cut(name, W - cells(head) - cells(stop)) stop` | step 4 too wide and `W >= cells(head) + cells(stop) + 1` |
| 6 | `head cut(name, W - cells(head))` (stop dropped) | `stop` is not empty and step 5 is unreachable, and `W >= cells(head) + 1` |
| 7 | `head' cut(name, W - cells(head'))`, `head'` = head without ` reduced status` (stop dropped) | the flag is ` reduced status` and steps 5–6 are unreachable |
| — | the step-5 text, clipped at the right edge | none of the above fits (only below 30 columns, where Browse shows the message instead) |

`cut(name, n)` is `name` when `cells(name) <= n`; else its longest cluster prefix of at most
`n - 1` columns followed by `…`; `…` alone when `n < 2`.

Head widths (`marker` is two columns whether selected or not):

| Status | No flag | ` ?` | ` slow start` | ` reduced status` |
|---|---|---|---|---|
| `◌ Starting` | 18 | — | 29 | — |
| `● Working` | 17 | 19 | — | 32 |
| `◆ Waiting` | 17 | — | — | — |
| `◇ Idle` | 14 | — | — | — |
| `○ Exited` | 16 | — | — | — |

`stop` is 11 columns. Consequences at the minimum width (W = 30):

- Every session row fits: the widest head kept is `Starting slow start` (29) plus `…` = 30.
- `Working reduced status`: step 7 (`head'` 17, name gets 13 columns), with or without stop.
- `Starting slow start` with stop: step 6 (29 + `…`).
- `Working ?` with stop: step 5 (19 + 11 = 30, so `available` = 0 and step 5 is unreachable) →
  step 6 (19 + name in 11 columns). `?` stays.

Guaranteed at every `W >= 30` (FR-001, FR-002, SC-001, SC-002):

1. The status symbol, the label, and at least `…` of the name are shown.
2. `cells(row) <= W`.
3. The row is one line; nothing wraps.
4. As `W` decreases, time disappears before tool, tool before location, location before any cut
   of the name; a dropped part never comes back at a smaller `W`.
5. ` ?` and ` slow start` are never dropped; `  stopping…` drops before ` reduced status`, and
   both only after the name is `…`.

Worked example (selected, Working, Claude Code, name `payments-api`, branch `oxherd/payments`,
time `12m`; full row 64 columns):

| Width | Row |
|---|---|
| 80 | `>     ● Working  payments-api  Claude Code  oxherd/payments  12m` |
| 60 | `>     ● Working  payments-api  Claude Code  oxherd/payments` |
| 58 … 46 | `>     ● Working  payments-api  oxherd/payments` |
| 45 … 30 | `>     ● Working  payments-api` |

Name cut example at W = 30, name `a-very-long-session-name-here` (29): step 5, `available` = 13,
row `>     ● Working  a-very-long-…` (30 columns).

## 3. Unassigned row

Text steps: `head name stop time`, then `head name stop`, then
`head cut(name, W - cells(head) - cells(stop)) stop`. `head` is 17 (`● Working`) or 16
(`○ Exited`). The widest last step is 17 + 1 + 11 = 29 columns, so it fits at every `W >= 30`.
No extra step.

## 4. Project header and Unassigned header

- Project header: `marker + fold + " " + cut(name, W - 4 - cells(tail)) + tail`. The tail keeps its
  order and content (`  missing`, five counts, `  ! waiting`, `  no isolation`,
  `  no sessions · <key> New session`). When the tail alone is wider than `W - 5`, the name is
  `…` and the tail is clipped at the right edge. Never wrapped (FR-005).
- Unassigned header: `cut("    Unassigned  <count>", W)`.

## 5. Preview lines

Each preview line of the selected session: 8 spaces + `cut(line, W - 8)`. One screen line per
preview line; never wrapped (FR-006). At most the rows the list does not use (contracts/
enlarge-message.md §8).

## 6. Wide text (FR-007, FR-008)

- A project `日本語プロジェクト` (18 columns) and a session `設計レビュー` (12 columns) at 80, 60, 45,
  and 30 columns: every row has `cells <= W`, no wide character is split, and the columns after
  the name start at `cells(head) + cells(name)`.
- Two sessions with the same parts except the name, where the names have equal `cells` (for
  example `設計レビュー` and `design-rev12`), produce rows of equal `cells` and take the same step
  at every width.
- Corpus for the property tests: ASCII, CJK, Hangul, emoji with VS16, a ZWJ family emoji,
  combining accents (`é` as `e` + U+0301), and halfwidth katakana with sound marks (`ｶﾞｲﾄﾞ`, 5
  columns).

## 7. Key summary

The key summary line is drawn on the last row and clipped at the right edge; it never wraps
(unchanged; contracts of 016 and 017 define its text).
