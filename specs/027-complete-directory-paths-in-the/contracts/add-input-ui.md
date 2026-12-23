# Contract: Add project input — keys, rows, summary, help, mouse

Applies to `Mode::Input(Prompt { kind: PromptKind::AddPath, .. })` only. `PromptKind::Rename`
and every other input are unchanged (FR-016). State machine: [data-model.md](../data-model.md) §5.

## 1. Keys (C-5, C-6, C-15, FR-006, FR-008, FR-009)

Matched as literal key codes in `handle_input_key`, before any key-binding lookup.

| Key | No list (`Idle`) | `Pending` | `Listing` |
|---|---|---|---|
| Tab | complete (contracts/completion.md); if the reader is still busy after a timeout: timeout message again, no read | nothing | next candidate, wraps |
| Shift+Tab (`BackTab`) | nothing | nothing | previous candidate, wraps |
| Down | nothing | nothing | next candidate, wraps |
| Up | nothing | nothing | previous candidate, wraps |
| char, Backspace, paste, Left, Right | edit as today | edit; read abandoned → `Idle` | edit; list ends → `Idle` |
| Enter | confirm as today | confirm; read abandoned | confirm the text as is |
| Esc | close as today | close; read abandoned | close |

- First selection move from a fresh list (`selected: None`): next → index 0, previous → last.
- Selecting writes `dir_part + name + "/"` into the text; the cursor goes to the end.
- An action bound to Tab in the key bindings screen never acts in this input.

## 2. Candidate rows (C-1, C-2, C-3, FR-010)

Layout (`render`): `[list (Min 0), notices, input (errors + 1), candidates (rows), summary (1)]`.

- `free = height − 1 − notices − error lines − 1` (saturating). `R = min(8, free)`. Error lines
  are kept before candidate rows when the height is short.
- `n` candidates, `rows`:
  - `n ≤ R` → `n` rows, one per candidate.
  - `n > R ≥ 2` → `R − 1` candidate rows (a window holding `selected`, or starting at 0) and the row
    `+N more`, `N = n − (R − 1)`.
  - `R == 1` → one row `N candidates`, `N = n`.
  - `R == 0` → no row; the input label reads `Add project path (N): `.
- Row text: `> <name>/` (selected) or `  <name>/`, then ` · added` when marked. The name is cut
  with `truncate_name` so the whole row fits the width; a row never wraps. The selected row also
  gets the theme's selection style; at the Mono depth the `> ` marker alone carries it.
- Window rule: the window is the smallest scroll offset change that keeps `selected` visible
  (stable while the selection stays inside it).

Snapshots required: 80×24 with 3 candidates (rows between input and summary; Mono shows
`> code-b/` and `  code-a/`), and 12 candidates at 80×24, 30×6, 30×3, 30×2.

## 3. Key summary (C-14)

| State | Summary |
|---|---|
| Add input, no list | `Enter Confirm  Tab Complete  Esc Cancel` |
| Add input, `Listing` | `Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel` |
| Rename input | `Enter Confirm  Esc Cancel` (unchanged) |

## 4. Help overlay (C-14)

One fixed note after `MACOS_NOTE`, independent of bindings:

`In the Add project path input, Tab completes a directory name. With candidates shown, Tab or Down selects the next one, and Shift+Tab or Up the previous one.`

## 5. Mouse (C-16, FR-015)

| Mouse setting | Event | Effect |
|---|---|---|
| on | left press on a drawn candidate row | select it (as the keys); input stays open |
| on | double press on a candidate | select only; never confirms |
| on | press on `+N more` / `N candidates`, wheel, other rows | nothing |
| off | any | nothing (as today) |
