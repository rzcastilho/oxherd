# Contract: Help overlay

**Feature**: 017 help overlay | **Modules**: `src/ui/help_screen.rs` (new), `src/ui/mod.rs`,
`src/ui/render.rs`, `src/ui/keys.rs` | **Decisions**: HO-01 … HO-13 ([research.md](../research.md))

This is the user-visible contract of the overlay. Tests assert the texts below byte for byte.

## 1. Opening

- In `Mode::Browse`, a press whose `action_for` is `Help` removes the notices that go on the next
  key (existing rule) and opens the overlay with `top = 0`. This holds in every browse state:
  empty list, project header, live session, exited session, Unassigned rows, with or without a
  Waiting session.
- In every other mode the Help key does what it did before: typed text in an input or the Quick
  prompt; "any other key cancels" in a confirmation; nothing in Settings, the key-bindings
  section, and the final-output views. While attached, keys go to the agent. (FR-001)
- The overlay is never opened by background work.

## 2. Keys while open

Checked in this order; the first match wins.

| # | Press | Effect |
|---|---|---|
| 1 | `Ctrl+C` | quits the manager, as on the list; sessions keep running (handled before the mode) |
| 2 | any key of the Help action (016 normalization), even when it is also a scroll key | close |
| 3 | `Esc` with no modifiers | close |
| 4 | `Up` / `Down` with no modifiers | scroll one line up / down |
| 5 | `PageUp` / `PageDown` with no modifiers | scroll `page` lines up / down |
| 6 | `Home` / `End` with no modifiers | scroll to the top / to the largest position |
| 7 | anything else: other action keys (Stop, Delete, Attach, Quit, New session, …), unbound keys, characters, `Tab`, modified arrows, a modifier alone | nothing |

- Every press in rows 2–7 first removes the notices that go on the next key (existing rule). The
  overlay itself adds no notice and no message.
- Scrolling stays within `0..=last`; a scroll key at an end, or when all content fits, changes
  nothing and shows nothing.
- `Release` and `Repeat` events do nothing (never reach the mode).
- Mouse events (press, double press, wheel) and pastes do nothing. Mouse reports stay as the
  setting says (unchanged `wants_mouse`).
- Closing returns to `Mode::Browse` with `selected`, every project's `folded`, and `offset` as
  they are at that moment; the overlay never changes them (FR-006). Background updates made while
  open (status, selection repair of a session that went away) are kept.

## 3. Content

`help_lines(bindings, W)` for inner width `W`:

1. For each group of `HELP_GROUPS` in order: an empty line before every group but the first; the
   heading on its own line; then its entries.
2. After the last group: one empty line, then `MACOS_NOTE` wrapped at `W`.

**Entry, wide layout** (when `W − D ≥ 20`): `K` = widest key text over the fifteen entries, `N` =
20 (widest name, `Jump to next Waiting`), `D = K + 2 + N + 2`. First line:
`format!("{keys:<K$}  {name:<N$}  {piece}")` where the pieces are the description wrapped at
`W − D` (`render::wrap`); each further piece is `D` spaces then the piece.

**Entry, narrow layout** (when `W − D < 20`): `keys  name` wrapped at `W`, then the description
wrapped at `W − 2` with two leading spaces (no indent when `W ≤ 2`).

No line is wider than `W`; no word is dropped (a word wider than its column is split, as `wrap`
does).

### 3.1 Default bindings, `W` = 78 (80×24 terminal) — exact lines

```text
List
Up / k    Move up               Select the row above
Down / j  Move down             Select the row below
a         Add project           Add a project from a directory
w         Jump to next Waiting  Select the next session that is waiting for
                                you
s         Settings              Open Settings
?         Help                  Show or hide this help
q         Quit                  Quit the manager; sessions keep running

Project header
f         Fold                  Fold or unfold the selected project
r         Rename                Rename the selected project
n         New session           Start a session in the selected project (or
                                its project, from a session row)
p         Quick prompt          Start a session with a prompt, or send a
                                prompt to the selected session

Session
Enter     Attach                Attach to the selected session
S         Stop                  Stop the selected session (asks first)
X         Delete                Delete the selected session, or remove an
                                empty project (asks first)

Attached session
Ctrl+]    Detach                Leave the attached session and return to the
                                list

On macOS, some modifier keys (for example Option as Alt) need terminal
configuration before they reach oxherd.
```

30 lines (trailing spaces are not drawn). At 80×24 with no notice: `page` = 21, `last` = 9.
The snapshot tests pin this text; if the greedy wrap of `render::wrap` places a break
differently, the snapshot is the authority and this listing is updated with it.

### 3.2 Remapped example

With Attach on `a`, Add project on `A`, Detach on `Ctrl+\`, and Help on `H`: the Attach entry
reads `a`, Add project `A`, Detach `Ctrl+\`, Help `H`; no entry shows `Enter`, `?`, or `Ctrl+]`.
Move up remapped to `i` shows `i` only (no `/`).

## 4. Drawing

- The overlay is drawn in the `list` slot of the main layout (every row above the notice rows and
  the input slot, which is empty in this mode), so notices raised while it is open push it up.
- A `Block` with `Borders::ALL` and the title `Help` on the top border; the inside gets
  `lines[top .. top + page]`, unwrapped by ratatui (lines are already fitted).
- `page = inner height` (area height − 2, saturating); `W = area width − 2` (saturating). Every
  draw calls `view.fit(page, lines.len())` before slicing.
- With an area under 3×3 the block draws what fits and the content may be empty; no panic, and
  closing still works.
- The list is not drawn, `scroll_to_selection` is not called, and `app.drawn` stays empty for the
  draw.
- Paint: `selected_row = None`; everything in the overlay takes the `base` role; notice rows and
  the summary row keep their roles. No new color and no new setting.
- No scroll bar.

## 5. Key summary

The bottom row shows `↑↓ Scroll  <Help>/Esc Close`, `<Help>` = `first_key(Help).describe()`:
default `↑↓ Scroll  ?/Esc Close`; Help on `H`: `↑↓ Scroll  H/Esc Close`. (FR-009)

## 6. What the overlay never does

No write to saved state, no tmux call, no session/project/workspace change, no notice, no timer
wake (`next_wake` unchanged), no network, no external documentation link, no search, no binding
edit. (FR-007, FR-011, FR-014)
