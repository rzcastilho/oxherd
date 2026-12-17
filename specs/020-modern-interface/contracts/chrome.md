# Contract: Screen Chrome (Header, Panes, Footer, Modals, Toasts)

**Feature**: `020-modern-interface`. Covers FR-012 to FR-019, US2-1 to US2-8, SC-005. Research:
MI-07 to MI-12, MI-14. **Amends** contract 015 `main-screen-mouse.md` (hit geometry) and contract
018 `row-layout.md` / `enlarge-message.md` (chrome rows). Colors are in
[theme-roles.md](./theme-roles.md) §4.

## 1. Tiers

| Tier | Size | Drawn |
|---|---|---|
| `TooSmall` | `w < 30` or `h < 6` (Browse) | 018 enlarge message, unchanged (FR-018) |
| `Compact` | otherwise `w < 60` or `h < 12` | today's layout; footer = mode pill + hints |
| `Framed` | `w ≥ 60` and `h ≥ 12` | §2–§6 |
| `TwoPane` | `Framed` and `w ≥ 100`, main list | §2–§6 plus [two-pane.md](./two-pane.md) |

The tier is computed from the frame size on every draw. Non-Browse modes below 30×6 keep their
018 behavior (laid out as today, no message).

## 2. Framed rows

```text
row 0          header bar (§3)
rows 1..t      body: list pane (§4) or dimmed list + modal (§5)
rows t..h-1    toasts (§6), 0 or more rows
row h-1        footer (§7)
```

Worked example, 80×24, Dark, 3 Working and 1 Waiting, project `api` selected (text only):

```text
 oxherd  ● 3 working  ◆ 1 waiting                                       v0.1.0
╭ Sessions ────────────────────────────────────────────────────────────────────╮
│▌▾ api  Starting 0  Working 3  Waiting 1  Idle 0  Exited 0                    │
│      ● Working  fix-login  Claude Code  oxherd/fix-login  4m                 │
│ …                                                                            │
╰──────────────────────────────────────────────────────────────────────────────╯
 BROWSE  ? Help  n New session  …
```

## 3. Header (FR-012)

- `" oxherd "` from column 0 (wordmark at columns 1–6), bold; colors theme-roles §4.
- Then, separated by two spaces, one chip per status whose count is > 0, in the order Starting,
  Working, Waiting, Idle, Exited: `<symbol> <count> <label>` with label `starting`, `working`,
  `waiting`, `idle`, `exited`; the chip takes the status role. The Starting chip uses `◌`.
- `v<CARGO_PKG_VERSION>` ends one column before the right edge, muted.
- Chips that would reach within 2 columns of the version are dropped, rightmost first.
- No mode pill in the header.
- H-1: no chip for a zero count (US2-1). H-2: at 60 columns, wordmark and version are always
  drawn.

## 4. List pane (FR-014, FR-016)

- A rounded border (`╭ ╮ ╰ ╯ ─ │`) in `Border` around the body, title ` Sessions ` at column 2 of
  the top edge.
- Content rect = body minus the border; the 018 row rules (narrowing steps, cut, preview) run at
  the content width.
- The selected row's first column is `▌` (accent) in place of `>`; column 1 stays a space, so the
  rest of the row's text is unchanged from `render_content`'s text at that width (FR-016).
- Empty list: the 018 centered hint `Add a project to begin`, centered in the content rect.

## 5. Modals (FR-015, FR-019)

| Kind | Modes | Size | Border |
|---|---|---|---|
| short | `NewSession`, `Input`, `CreateFailed`, `QuickPrompt`, `ConfirmRemove`, `ConfirmStop`, `ConfirmDelete`, `ConfirmStopUnassigned`, `ConfirmDeleteUnassigned` | width `min(body_w − 4, 72)`, height content + 2, centered in the body | `Danger` for the five `Confirm*` modes; `FocusedBorder` otherwise |
| long | `Help`, `Settings` (and its key-bindings section), `Diagnostics`, `FinalOutput` | body minus 2 columns each side and 1 row top and bottom | `FocusedBorder` |

- The Browse body (one or two panes, §4 / two-pane.md) is drawn first and covered by a `Muted` on
  `Background` span over every body cell; then the modal rect is cleared and drawn.
- Content: today's line builders at the modal's inner width, in today's order, with today's
  cursor rules (the form and input cursors are placed inside the modal). Text is the same lines,
  re-wrapped at the inner width.
- Short content taller than the body: the box takes the whole body; content clips or scrolls by
  today's rules.
- Title: the mode pill text in sentence case at column 2 of the top edge (for example
  ` Delete session `, ` Settings `). The title is decoration; the content keeps today's question.
- M-1: while a modal is open, `App.drawn` and `App.drawn_panes` are empty, and every mouse event
  does nothing and ends a pending double-click (contract 015, unchanged).

## 6. Toasts (FR-017)

- Rows directly above the footer, in today's kind order.
- First line of a notice: `<icon> ` + text, wrapped at `w − 2`; every other line of that notice
  (wrapped or not): two spaces + text, wrapped at `w − 2`.
- Icons: `✖` (`Danger`) Error, `⚠` (`Warning`) Warning, `ℹ` (`Info`) Info (data-model §9).
- Browse cap: at most `body rows − 1` toast rows, so the pane keeps one content row (018 FR-017
  rule, moved inside the frame). Other modes keep their layout.
- No timer; add and clear rules unchanged.
- In `Compact`, toasts use the same icon and indent rules (the icon is text, not chrome).

## 7. Footer (FR-013)

- Last row at every tier from 30×6 up: ` <PILL> ` (data-model §6) + one space + today's key
  summary text; cut at the right edge as today.
- Keycap and label spans come from `summary_segments` (research MI-10).

## 8. Mouse hit geometry (FR-019, SC-005; amends 015)

- `LeftPress { column, row }`: hits a line only when `row` is a drawn content row of the list
  pane and `left ≤ column < left + width` of the content rect. Border, header, toasts and footer
  hit nothing.
- A press that hits nothing ends a pending double-click, as a press on an empty row does today.
- Double-click: same target identity within 500 ms (015, unchanged).
- Wheel: one-pane — over the content rect only, as today; elsewhere nothing.
- `Compact`: today's geometry (whole row width, `top = 0`).

## 9. Tests

| Case | Where |
|---|---|
| US2-1 header chips, no pill in header | `src/ui/render.rs` `mod chrome` |
| US2-2 corners and footer pill at 80×24 | `mod chrome` |
| US2-3 delete confirmation: centered, `Danger` border, question text, muted body | `mod chrome` |
| US2-4 every modal kind at 80×24: centered rounded box, today's lines in order | `mod chrome` (one test per modal mode, lines compared with `render_content` output re-wrapped at the inner width) |
| US2-5 toast icons and roles | `mod chrome` |
| US2-6 59×20 and 80×11: no header, border, edge; footer pill present | `mod chrome` |
| US2-7 below 30×6: enlarge message only | existing 018 tests |
| US2-8, SC-005 press and double-click every drawn row at 80×24 and 60×12 | `src/ui/mod.rs` through `handle_mouse` after a draw |
| M-1 modal swallows mouse | `src/ui/mod.rs` |
| Property: 60–200 × 12–60, every painted cell passes `assert_contrast`; every list row text equals `render_content`'s at the inner width | `mod chrome` |
| End-to-end: framed screen and a click in a real tmux pane | `tests/tui_e2e.rs` |
