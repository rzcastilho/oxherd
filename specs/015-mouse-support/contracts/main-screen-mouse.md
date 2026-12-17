# Contract: Mouse Input on the Main List

> **Amended by 020** (`specs/020-modern-interface/contracts/chrome.md` §7 and
> `contracts/two-pane.md` §6): the hit geometry is column- and row-aware. The framed screen
> shifts the list by the pane border and header, a border, header or footer press hits nothing,
> and the two-pane tier hits sidebar rows and card rows by their own rectangles; the wheel acts on
> the pane under the pointer. Compact (below 60×12) keeps the geometry written here.

**Feature**: `015-mouse-support`. Covers FR-001 to FR-007, FR-013, FR-014, SC-001, SC-002, SC-004,
SC-006. Research: MS-05 to MS-10, MS-14.

## 1. Where mouse input can act

Mouse input acts only when **all** of these hold:

1. `settings.mouse_enabled` is on. When it is off, the manager asks for no reports, so normally
   no event arrives. An event that arrives anyway is ignored.
2. `app.mode == Mode::Browse`.
3. For a press: the press row hits a drawn line of the list (§2).

In every other mode, every mouse event does nothing and clears a pending click. These modes are
`Input` (add, rename), `NewSession`, `QuickPrompt`, `ConfirmRemove`, `ConfirmStop`,
`ConfirmDelete`, `ConfirmStopUnassigned`, `ConfirmDeleteUnassigned`, `CreateFailed`,
`FinalOutput`, and `Settings`. A list area with no rows (small window) or the "Add a project" hint
has no drawn lines, so presses hit nothing.

## 2. Hit test

`App.drawn` (data-model §3) is the last frame's list. A `LeftPress { row }` hits
`drawn.lines[row - drawn.top]` when `drawn.top <= row < drawn.top + drawn.lines.len()`. The
column is ignored. Otherwise it hits nothing.

| Hit | Kind |
|---|---|
| `Row(ListRow::Project(id))` | header (selectable) |
| `Row(ListRow::Session(id))` | session row (selectable) |
| `Row(ListRow::Unassigned(handle))` | Unassigned row (selectable) |
| `Row(ListRow::UnassignedHeader)` | not a row: nothing |
| `Preview` | not a row: nothing |
| nothing (notice rows, input panel, key summary, blank space below the rows) | nothing |

## 3. Event table (in `Mode::Browse`, mouse on)

| Event | Effect | Notices dismissed | Pending click |
|---|---|---|---|
| Left press on a selectable row `r`, no pair | select `r`; header → `toggle_fold` (same save, same notices) | yes | set to `(r, now)` |
| Left press on `r` completing a pair (§4) | session or Unassigned row → `request_attach` (same refusals, final output, Effect); header → nothing | yes | cleared |
| Left press on a non-row | nothing | no | cleared |
| Right or middle press | nothing | no | cleared |
| Wheel down or up, list does not fit, offset moves | scroll by 3 (§5) | yes | kept |
| Wheel down or up, list fits or already at the edge | nothing | no | kept |
| Release, drag, move, horizontal wheel | nothing | no | kept |
| Ctrl, Alt, or Shift on any of the above | same as without | — | — |

"Select `r`" sets `app.selected = Some(r)` and nothing else. `offset` is not touched by the
handler. The next draw's `scroll_to_selection` keeps the offset because `r` is already drawn.

## 4. Double-click

- Two left presses on the same selectable row, by `Selected` identity, with
  `second.at - first.at <= 500 ms` (`services.timer.now()`), and nothing in between that clears
  the pending click.
- The following clear the pending click:
  - any other press;
  - any key press (A-MS1);
  - `Event::Resize`;
  - any mouse event outside `Browse`;
  - `after_attach` and `after_attach_unassigned`;
  - completing a pair.
- A completed pair is consumed: the third press starts a new pair.
- On a header the pair toggles once in total (the first press toggled; the second does nothing).
- After an attach and detach, the list returns with that session selected (existing
  `after_attach` behavior).

## 5. Wheel

With `n` drawn-list rows (`display_rows().len()`), `h = drawn.height`, and `o = app.offset`:

- `n <= h`: nothing.
- down: `o' = min(o + 3, n - h)`; up: `o' = o.saturating_sub(3)`. `o' == o`: nothing.
- Else `offset = o'`. When the selected display index `i` is outside `[o', o' + h)`, select:
  - when `i < o'`: the first selectable row at index `>= o'`;
  - when `i >= o' + h`: the last selectable row at index `< o' + h`.

  The Unassigned header is skipped. A missing selection is left as it is.
- Invariant (SC-002): after every notch, the selected row's index is in `[offset, offset + h)`.

## 6. Guarantees

- G1 (FR-006, SC-006): no mouse event in a non-`Browse` mode changes `mode`, `selected`, `offset`,
  `projects`, `sessions`, `settings`, or `notices`, or calls any gateway (recording fakes).
- G2 (FR-007): no `KeyBindings` entry, browse summary, or key behavior changes. Every existing key
  test passes unchanged, with mouse on and with mouse off.
- G3 (FR-005): no mouse event that does nothing pushes or removes a notice.
- G4 (FR-014): no drag, hover, context menu, or reorder exists. Only `Down(Left)`, `ScrollUp`,
  and `ScrollDown` reach an action.
- G5 (FR-013): no test of this contract sleeps or reads the wall clock. Time comes from
  `FakeTimer`.

## 7. Tests

| Test | Where |
|---|---|
| `MouseIntent` table (every `MouseEventKind` × modifiers) | `src/ui/mouse.rs` unit |
| `hit` table: above, inside, below, preview, Unassigned header, empty | `src/ui/mouse.rs` unit |
| `scroll` table: fits, edges, step clamps, selection moved down and up, Unassigned header skipped, 25-row burst keeps selection in view (SC-002, property-style loop over all notch sequences of length ≤ 12) | `src/ui/mouse.rs` unit |
| Click selects a session (US1-1); header folds and unfolds, counts still shown (US1-2/3); missing project header folds; save failure → `save_failed`, fold unchanged | `src/ui/mod.rs` unit, `src/ui/render.rs` snapshot |
| Double-click attaches (Effect set), 500 ms counts, 501 ms does not, other row between, key between, resize between, third press single (US1-4/5, FR-003) | `src/ui/mod.rs` unit with `FakeTimer` |
| Double-click on a header toggles once (US1-6) | `src/ui/mod.rs` unit |
| Double-click on an ended session opens final output; on a stopping session shows the stopping notice (US1-7) | `src/ui/mod.rs` unit |
| Presses on notice rows, the summary row, blank space, a preview line, the Unassigned header: no change, no notice dismissed (US1-8) | `src/ui/mod.rs` unit |
| Every non-`Browse` mode × {left press on a row position, wheel down}: state unchanged, no gateway call (US4-3, G1) | `src/ui/mod.rs` unit (one table test) |
| Release, drag, move, right, middle, horizontal wheel: nothing (US4-4) | `src/ui/mod.rs` unit |
| Mouse off: click and wheel change nothing (US3-4) | `src/ui/mod.rs` unit |
| Notices: acting event dismisses next-key notices; inert event does not | `src/ui/mod.rs` unit |
| Wheel then `j` moves one row from the new selection (US2-5) | `src/ui/mod.rs` unit |
| Click feedback within 100 ms with 10 sessions (SC-001, SC-008) | `tests/budgets.rs` |
