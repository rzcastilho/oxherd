# Data Model: Adaptive Layout for Small Terminals

**Feature**: `specs/018-adaptive-layout` | **Date**: 2026-12-16 | **Plan**: [plan.md](./plan.md)

Everything here is in memory and derived on each draw. Nothing is saved: `state.json` keeps its
format version and fields (FR-020). Decisions referenced as AL-xx are in
[research.md](./research.md).

## 1. Window size (existing, read only)

| Field | Type | Source | Notes |
|---|---|---|---|
| `width` | `u16` | `frame.area().width` | Read by every `render` call. |
| `height` | `u16` | `frame.area().height` | Read by every `render` call. |

- Never stored on `App` and never saved (spec Key Entities).
- Ratatui's `Terminal::draw` autoresizes to the backend size before each frame, so the size after
  a detach or a resize is always the current one.

## 2. Minimum size (new constants, `src/ui/render.rs`)

| Item | Value | Rule |
|---|---|---|
| `MIN_WIDTH` | `30` | FR-009, FR-016 |
| `MIN_HEIGHT` | `6` | FR-009, FR-016 |
| `below_minimum(area: Rect) -> bool` | `area.width < MIN_WIDTH \|\| area.height < MIN_HEIGHT` | 30×6 → `false`; 29×6, 30×5, 1×1, 0×0 → `true` |

The message text formats these constants; no other file repeats the numbers in code.

## 3. Enlarge message (new, derived)

| Part | Type | Rule |
|---|---|---|
| text | `String` | `enlarge_message(width, height, quit)`: `Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit> to quit.` |
| `quit` | `String` | `bindings.key_for(Action::Quit).unwrap_or_default()`: the first key of Quit as the key summary names it (default `q`). |
| lines | `Vec<String>` | `wrap(text, width)`; empty when `width == 0`. |
| top | `u16` | `(height - lines) / 2` when `lines <= height`, else `0`. |
| column of line `i` | `u16` | `(width - cells(line_i)) / 2`, saturating. |
| drawn lines | — | Lines `0 .. min(lines, height)`; each clipped to the area. |

Shown only when `app.mode == Mode::Browse && below_minimum(area)`. Replaces the list, the
empty-state hint, the notice area, and the key summary. Contract:
[contracts/enlarge-message.md](./contracts/enlarge-message.md).

## 4. `App.too_small` (new field, `src/ui/mod.rs`)

| Field | Type | Written by | Read by |
|---|---|---|---|
| `too_small` | `bool`, default `false` | every `render` call: `true` if the enlarge message was drawn, else `false` | `handle_key` (Browse arm, after the Quit check), `handle_mouse` (Browse) |

- Not saved; not part of any `Debug`-based snapshot of saved state.
- States and transitions (draw-driven, no timer):

  ```text
  list shown (too_small = false) --draw below 30×6 in Browse--> message shown (too_small = true)
  message shown --draw at ≥ 30×6, or any draw in a non-Browse mode--> list or other screen (false)
  ```

- While `true`: Quit and `Ctrl+C` act; every other key returns before `dismiss_notices`; mouse
  events return at once. `app.drawn` is reset to the empty `DrawnList` by the draw, so no press
  can hit a row. `selected`, `offset`, project `folded` flags, notices, and all background state
  are untouched (FR-012, FR-014).

## 5. `PaintPlan` (changed, `src/ui/theme.rs`)

| Field | Before | After |
|---|---|---|
| `selected_row` | `Option<u16>` | unchanged |
| `notice_rows` | `Range<u16>` | unchanged |
| `summary_row` | `u16` | `Option<u16>`; `None` only for the enlarge message (AL-05) |

`theme::paint` paints `base` on every cell, then `notice` on `notice_rows`, `selected` on
`selected_row`, and `summary` on `summary_row` when it is `Some`.

## 6. Width measure (new helper, `src/ui/render.rs`)

| Function | Rule |
|---|---|
| `cells(text: &str) -> usize` | Sum of `CellWidth::cell_width` over the grapheme clusters of `text`, control characters skipped: exactly what `Buffer::set_stringn` uses (AL-06). |

Properties (tested): wide character = 2; combining mark = 0 (part of its base cluster); ZWJ emoji
sequence = one cluster; U+FF9E/U+FF9F = 1 each; for every corpus string, `cells(s)` equals the
columns the `TestBackend` buffer fills when `s` is drawn in a wide enough area.

## 7. Session row parts (existing, narrowing extended)

A session row is the concatenation of parts. Droppable parts are marked.

| Part | Text | Droppable | Drop step |
|---|---|---|---|
| marker | `> ` (selected) or two spaces | no | — |
| indent | four spaces | no | — |
| status | `<symbol> <label>` | no | — |
| flag | ` reduced status`, ` ?`, ` slow start`, or empty | ` reduced status` only | 7 |
| gap | two spaces | no | — |
| name | session name | no (cut with `…`) | cut at 5, 6, 7 |
| tool | two spaces + tool display name | yes | 3 |
| location | two spaces + `project dir`, branch, or `workspace removed` | yes | 4 |
| stop | `  stopping…` or empty | yes | 6 |
| time | two spaces + time in status | yes | 2 |

Step order and exact widths: [contracts/row-layout.md](./contracts/row-layout.md) §2. The choice
is made per row (FR-003).

## 8. Unassigned row and headers (existing, unchanged)

- Unassigned row: marker, indent, status, gap, host name, stop, time. Steps: time dropped, then
  the name cut. Widest form at its last step is 29 columns, so it fits at 30.
- Project header: marker, fold sign and space (4 columns), name, tail (`  missing`, the five
  counts, `  ! waiting`, `  no isolation`, `  no sessions · <key> New session`). The name is cut
  first; the tail is clipped at the right edge (FR-005).
- Unassigned header: `    Unassigned  <count>`, cut with `…`.

## 9. Main screen row budget in Browse (changed)

| Area | Rows at height `H ≥ 6` |
|---|---|
| list | `H - 1 - notices`, at least 1 |
| notices | `min(notice lines, H - 2)`: first lines in kind order |
| input | 0 in Browse |
| key summary | 1, the last row, clipped at the right edge |

Other modes keep their existing budget (FR-015).
