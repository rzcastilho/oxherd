# Contract: Two-Pane Layout, Session Cards, and Spinner

**Feature**: `020-modern-interface`. Covers FR-020 to FR-025, US3-1 to US3-9, SC-005, SC-006.
Research: MI-13, MI-14, MI-16. Builds on [chrome.md](./chrome.md).

## 1. Geometry

At `w ≥ 100` and `h ≥ 12`, the main-list body (chrome.md §2) splits into:

| Pane | Columns | Title |
|---|---|---|
| Projects | `clamp(w × 30 / 100, 24, 40)` (integer division) | ` Projects ` |
| Sessions | the rest | ` Sessions · <project name> ` (name cut by 018 `cut`) |

Both are rounded boxes in `Border`; the pane holding the selected row uses `FocusedBorder`.

Worked example, 120×30: Projects 36 columns (content 34), Sessions 84 columns (content 82).

## 2. Projects pane (FR-021)

One row per project, then `Unassigned` when it has sessions, in tree order:

`<edge><fold> <name>  <counts>  <badges>`

- `<edge>` is `▌` when the selection is this project or one of its sessions, else a space.
- `<fold>` `▾` / `▸` as today; Unassigned has no fold sign (two spaces).
- `<counts>`: `◌n ●n ◆n ◇n ○n` (symbol and count, each in its status role, one space apart).
- `<badges>`: `missing`, `no isolation`, `! waiting` (folded with a Waiting session) in `Warning`.
- Narrowing: badges drop first (right to left), then counts drop whole, then the name is cut with
  018 `cut`. The fold sign and at least `…` of the name always show.

## 3. Sessions pane (FR-022)

For the project that holds the selection:

- Not folded, with sessions: one card per session, in tree order, each two rows:
  - row 1: `<edge> <symbol> <label><flag>  <name>` — edge `▌` when selected; symbol/label/flag
    as 018 head; name cut by 018 `cut`.
  - row 2: four spaces, then `<tool>  <location>  <time>` in `Muted`, parts dropped from the
    right (time, then location, then tool) when they do not fit. `  stopping…` follows the name on
    row 1 when stopping.
- Not folded, no sessions: today's hint `no sessions · <key> New session`.
- Folded: `Folded. Press <key> to unfold.` with the key bound to the fold action (US3-7).
- Unassigned: cards with name `display_host_name`, row 2 holds the time only (no tool, no branch).

## 4. Preview box (FR-023)

Under the cards, inside the Sessions pane: a rounded box in `Border` with `AltSurface` background,
title ` Preview `, holding today's preview lines of the selected session cut at the box's inner
width. Height = preview lines + 2, at most `pane content rows − 2` (at least one card stays above).
Not drawn when a project row is selected, the session has no preview lines, or there is no room.

## 5. Selection and movement (FR-024)

- Up/Down and every other movement action move `App.selected` in today's tree order; no key is
  added. Moving down from a project's last session selects the next project header (US3-3).
- After every draw, the selected row is inside its pane window: sidebar row for a project
  selection, card for a session selection. `sidebar_offset` and `card_offset` follow it.
- Crossing 100 columns (either way) keeps `App.selected`, and the next draw scrolls the new
  layout so the selected row is on screen (edge case).

## 6. Mouse (FR-019, FR-024a)

| Event | Over | Result |
|---|---|---|
| left press | a project row of the Projects pane | select that project |
| left press | the `Unassigned` entry | nothing, as a press on the Unassigned header today (it has no selection); its sessions are reached by keys or by their cards |
| left press | either row of a card | select that card's session |
| second press ≤ 500 ms on same target | card | attach, as a double-click today; on a project row, today's double-click action on a header |
| left press | border, title, preview box, header, toasts, footer | nothing; ends a pending double-click |
| wheel notch | Projects content | scroll Projects by 3 rows; Sessions pane unchanged |
| wheel notch | Sessions content (cards) | scroll Sessions by 3 rows; Projects unchanged |
| wheel notch | elsewhere | nothing |

Wheel rule per pane (015 MS-08 applied per pane): the selection stays unless the selected row
leaves that pane's window. Then: Sessions pane → nearest card with both rows in the window;
Projects pane → when the project holding the selection leaves, select the nearest project row in
the window.

## 7. Spinner (FR-025)

`SPINNER = ⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`. For a Starting session, in every layout (one-pane rows and
cards):

| animation | depth | symbol |
|---|---|---|
| on | `Rgb` or `Indexed256` | `SPINNER[(timer.now().as_millis() / 100) % 10]` |
| off | any | `◌` |
| any | `Mono` | `◌` |

The label stays `Starting`. The spinner adds no wake-up and no draw (SC-008). The header chip and
the Projects counts keep `◌`.

## 8. Tests

| Case | Where |
|---|---|
| US3-1 two panes, 3 cards × 2 rows at 120×30 | `src/ui/render.rs` `mod two_pane` |
| US3-2 one pane at 99×30 | `mod two_pane` |
| US3-3 move down across projects | `src/ui/mod.rs` key event, then draw |
| US3-4, SC-005 press each sidebar row and each card row at 120×30; double-click attaches | `src/ui/mod.rs` |
| US3-5, SC-006 ten clock values 100 ms apart | `src/ui/render.rs` with `FakeTimer` |
| US3-6 animation off → `◌`; `Mono` → `◌` | `mod two_pane` |
| US3-7 folded project message | `mod two_pane` |
| US3-8 persisted off | [state-store.md](./state-store.md) §4 |
| US3-9 per-pane wheel | `src/ui/mod.rs` |
| Edge: no sessions, Unassigned, 100-column crossing with selection kept and visible | `mod two_pane` |
| Narrowing of sidebar rows at 24–40 columns; card row 2 drop order | `mod two_pane` property tests |
| Budget: two-pane at 200×60, 10 sessions, within the draw budget | `tests/budgets.rs` |
