# Contract: Status Bar Range Markup, feature 028 changes

This contract builds on `specs/026-show-all-sessions-in-the/contracts/status-bar.md`. The visible text, the colours and the window are unchanged (FR-012). Only range markup is added, and only when `SessionBar.clickable` is true.

## 1. Which entries get a range

| Bar part | Range |
|----------|-------|
| Hints (`<detach> Detach  <prev> Prev  <next> Next  `) | none |
| `<N ` and ` N>` counters | none |
| The two spaces between entries | none |
| The attached entry (pill, or `[ ]` at Mono) | none (C-2) |
| An entry whose session is outside the switch cycle (Exited, stop running, Unassigned not Working) | none (C-2) |
| Any other visible entry | `#[range=user\|<token>]` … `#[norange]` |

## 2. Markup per depth (unattached entry with token `s3`)

| Depth | Entry text written to `@oxherd_bar` |
|-------|--------------------------------------|
| Rgb / Indexed256 | `#[range=user\|s3]#[fg=<role colour>]<escaped name>#[default]#[norange]` |
| Mono | `#[range=user\|s3]<escaped name>#[norange]` |

- `<escaped name>` is the existing escaping (`#` → `##`); the trailing `;` is escaped by `escape_arg` when the whole value becomes an argument.
- The range opens before the style and closes after `#[default]`, so it covers the whole drawn entry (C-19).
- With `clickable = false`, the output equals the output of feature 026 byte for byte. The existing snapshot tests stay unchanged (SC-005).

## 3. Tokens

The forms are defined in [../data-model.md](../data-model.md) (`RegionToken`). A token is only `[0-9a-z]`, so it cannot end the range markup, start a format, or hold name text (FR-011).

## 4. Invariants checked by unit tests

- Removing every `#[range=user|…]` and `#[norange]` from a clickable render gives the non-clickable render (FR-012).
- Each `#[range=user|t]` encloses exactly one entry text, and `t` is the token of that entry's session.
- The hints, the counters, the gaps and the attached entry lie outside every range.
- A name such as `a#b`, `#{x}`, `#[bg=red]`, `x;`, or an Unassigned host name with `|`, `]` or `,` adds no `#[range` of its own (SC-006).
