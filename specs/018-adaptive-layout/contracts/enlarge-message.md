# Contract: Enlarge Message and Main-Screen Size Rules

**Feature**: `specs/018-adaptive-layout` | Amends the main-screen contracts of 001, 005, 015, 016,
and 017 for windows below the minimum size and for short windows. Decisions AL-xx are in
[../research.md](../research.md).

## 1. When the message is shown

| Mode | Window | Screen |
|---|---|---|
| `Browse` (list or empty-state hint) | width ≥ 30 and height ≥ 6 | list (or hint), notices, key summary, as today |
| `Browse` | width < 30 or height < 6 | enlarge message only |
| any other mode (`Input`, `NewSession`, `QuickPrompt`, every `Confirm*`, `CreateFailed`, `Settings` with or without the key-bindings section, `Help`, `FinalOutput`) | any | that mode's existing layout (FR-015) |
| attached to a session | any | the agent's screen; the manager draws nothing (FR-018) |

Boundary table (FR-009, US2-6):

| Size | Browse shows |
|---|---|
| 30×6 | list |
| 29×6 | message |
| 30×5 | message |
| 200×60 | list, no stretching or centering of rows |
| 1×1, 10×0, 0×10, 0×0 | message (clipped; nothing drawn when width or height is 0) |

The decision is made on every draw from the frame size alone; nothing is stored except
`App.too_small` for the next event (AL-03).

## 2. Text

```text
Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit> to quit.
```

- `<w>`, `<h>`: the frame size of this draw, in decimal.
- `30`, `6`: `MIN_WIDTH`, `MIN_HEIGHT`.
- `×`: U+00D7 (one column).
- `<quit>`: the first key bound to Quit as the key summary names it (`KeyBindings::key_for`).
  Default `q`; after rebinding Quit to `x` and `F10` it is `x`.
- English only; no other text on the screen.

## 3. Placement

1. `lines = wrap(text, width)` (the notice rule: break at spaces; a word wider than the window is
   split by display width on grapheme-cluster boundaries).
2. `top = (height - lines.len()) / 2` when `lines.len() <= height`; else `top = 0`.
3. Line `i` (for `i < min(lines.len(), height)`) is drawn at row `top + i`, column
   `(width - cells(line_i)) / 2`. Integer division rounds down.
4. Each line is clipped to the frame; nothing is drawn outside it; the draw never fails.

Exact screens (default bindings; `·` marks a blank cell only in this document):

**29×24** — three lines, `top = 10`:

| Row | Column | Text |
|---|---|---|
| 10 | 0 | `Window too small. Enlarge it` |
| 11 | 0 | `to at least 30×6 (now 29×24).` |
| 12 | 6 | `Press q to quit.` |

All other rows blank.

**30×5** — three lines, `top = 1`:

| Row | Column | Text |
|---|---|---|
| 1 | 1 | `Window too small. Enlarge it` |
| 2 | 1 | `to at least 30×6 (now 30×5).` |
| 3 | 7 | `Press q to quit.` |

**10×2** — nine wrapped lines, more than the rows, so `top = 0`:

| Row | Column | Text |
|---|---|---|
| 0 | 0 | `Window too` |
| 1 | 2 | `small.` |

**1×1** — row 0 column 0: `W`.

## 4. Painting

- `PaintPlan { selected_row: None, notice_rows: 0..0, summary_row: None }`.
- Every cell takes the theme's `base` role. No row takes `selected`, `notice`, or `summary`.
  Nothing in the message depends on color.

## 5. Input while the message is shown (`Mode::Browse`, `App.too_small == true`)

| Input | Effect |
|---|---|
| a key bound to Quit | quits exactly as from the list; sessions keep running |
| `Ctrl+C` | quits (unchanged force-quit path) |
| any other key press (bound or not), including Help, Settings, Attach, Stop, Delete, New session, Quick prompt, Move up/down, Fold, Next waiting | nothing: no mode change, no selection change, no notice dismissed or added, no host call |
| key release or repeat | nothing (unchanged `Press` filter) |
| any mouse event (press, wheel, drag, move) | nothing; no pending double-click is created; `offset` and `selected` unchanged |
| paste | nothing (unchanged: Browse ignores paste) |
| resize | redraw; the message or the list follows the new size |
| focus events | nothing (unchanged) |

## 6. Background work while the message is shown

Unchanged from the list (FR-014): status polling and classification, the Waiting bell (as the
bell setting allows), time in status, session discovery, availability checks, notice expiry,
and state writes run exactly as with the list visible. A session added or ended while the message
shows appears or disappears when the list returns. A background change from Browse to another
mode opens that mode, which keeps its own layout (AL-13).

## 7. Restoring the list

The first draw at ≥ 30×6 shows the list with the same `selected` row, the same folded projects,
and the same `offset`; `scroll_to_selection` runs as on every list draw, so the selected row is on
screen (FR-012).

## 8. Short windows (height ≥ 6, `Mode::Browse`)

| Area | Rows |
|---|---|
| key summary | the last row; clipped at the right edge, never wrapped |
| list | at least 1 row; holds the selected row |
| notices | `min(wrapped notice lines, height - 2)` rows; the first lines in kind order (`DamagedState`, `HostLost`, `StateWrite`, `HostQuery`, `Session`, `Project`, `MissingTools`); the rest are not drawn until there is room |
| preview of the selected session | only rows the list does not use; cut from the bottom; never hides a session row |

Example at 80×6 with five notice lines: rows 0 = list (selected row), rows 1–4 = the first four
notice lines, row 5 = key summary.

## 9. Resize while attached

- Each window resize reaches the agent as width `W` and height `H - 1` (the attach status line
  takes one row), at any size, including below 30×6 (FR-018).
- On detach the next draw uses the size at that moment: the list laid out for it, or the
  enlarge message when it is below 30×6, with the same selection (FR-019).
