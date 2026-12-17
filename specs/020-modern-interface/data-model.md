# Data Model: Modern, Colorful Interface

**Feature**: `020-modern-interface` | Decisions MI-xx are in [research.md](./research.md).

All types are in-process except §10 (saved state). Nothing here is logged.

## 1. ColorDepth (`src/ui/theme.rs`)

| Variant | Drawn colors | Attributes | Spinner |
|---|---|---|---|
| `Rgb` | `Color::Rgb(r, g, b)` | bold, dim, italic allowed | on when `animation` |
| `Indexed256` | `Color::Indexed(n)`, `n` in 16..=255 | allowed | on when `animation` |
| `Mono` | the four 014 gray pairs | none | off |

- Chosen once by `ColorDepth::detect(&LaunchEnv.agent_env)` (MI-02); stored in `App.depth`.
- Never changes during a run.

## 2. Role (`src/ui/theme.rs`)

13 variants, in this order: `Background`, `Surface`, `AltSurface`, `Border`, `FocusedBorder`,
`Text`, `Muted`, `Accent`, `AltAccent`, `Success`, `Warning`, `Danger`, `Info`.

- `Role::ALL: [Role; 13]`.
- Text roles (need 4.5:1 on the background roles they are drawn on): `Text`, `Muted`, `Accent`,
  `AltAccent`, `Success`, `Warning`, `Danger`, `Info`, and `Background` when used as keycap ink
  (MI-04).
- Border roles (need 3:1): `Border`, `FocusedBorder`, and `Danger` when used as a border.
- Background roles: `Background`, `Surface`, `AltSurface`, and `Accent` under keycaps and the pill.

Status → role (FR-006): Starting `Info`; Working `Warning`; Waiting `Danger` + bold; Idle
`Success`; Exited `Muted` + dim.

## 3. RolePalette and ResolvedPalette (`src/ui/theme.rs`)

- `RolePalette { rgb: [[u8; 3]; 13] }`: constant per `Theme` (values in
  [contracts/theme-roles.md](./contracts/theme-roles.md) §1).
- `ResolvedPalette { theme: Theme, depth: ColorDepth, colors: [Color; 13], mono: Palette }`:
  built by `ResolvedPalette::new(theme, depth)`; `color(role) -> Color`. `mono` is the 014
  `Theme::palette()` used at `Mono`.
- Stored in `App.palette`; rebuilt when `App.theme` changes (launch and committed theme change),
  never per draw.
- Validation (unit tests, build fails on violation): the pairs of
  [contracts/theme-roles.md](./contracts/theme-roles.md) C1–C4, at `Rgb` and at `Indexed256`, both
  themes: C1 every text role on `Background`, `Surface` and `AltSurface` ≥ 4.5:1; C2 `Background`
  ink on `Accent` (keycap and pill only) ≥ 4.5:1; C3 every border role on `Background`, `Surface`
  and `AltSurface` ≥ 3:1; C4 every `Indexed256` color is `nearest(rgb)` in 16..=255. `Accent` is a
  background only under keycaps and the pill; no other text role is drawn on it.

## 4. StyledSpan and PaintPlan (`src/ui/theme.rs`)

```text
Attrs     { bold: bool, dim: bool, italic: bool }          // decoration only (FR-010)
StyledSpan{ row: u16, cols: Range<u16>, fg: Option<Role>, bg: Option<Role>, attrs: Attrs }
PaintPlan { selected_row: Option<u16>,        // unchanged (014)
            notice_rows: Range<u16>,          // unchanged (014); toast rows in Framed
            summary_row: Option<u16>,         // unchanged (014); the footer row
            spans: Vec<StyledSpan> }          // new; applied in order, last wins
```

- `cols` are absolute frame columns, clipped to the area by `paint`.
- `fg: None` / `bg: None` keep what is already in the cell.
- At `Mono`, `spans` are ignored; the four 014 rows decide the pairs (MI-06).
- At other depths `paint` fills the area with `Text` on `Background`, sets `Surface` background on
  the selected row, header row, footer row and toast rows, then applies `spans`.

## 5. Tier (`src/ui/render.rs`)

| Tier | Condition (`w` × `h` of the frame) | Chrome |
|---|---|---|
| `TooSmall` | `w < 30` or `h < 6`, in Browse | 018 enlarge message only |
| `Compact` | not `TooSmall`, and `w < 60` or `h < 12` | footer mode pill only (FR-018) |
| `Framed` | `w ≥ 60` and `h ≥ 12`, and (`w < 100` or not the main list) | header, pane border, `▌` edge, modals, toasts |
| `TwoPane` | `w ≥ 100` and `h ≥ 12`, main list (Browse, or behind a modal) | `Framed` + Projects and Sessions panes |

`Tier::of(area, mode)` is computed at the start of every draw; nothing about it is stored except
`App.layout_was_two_pane` (see §8), used to re-derive offsets when the tier changes.

## 6. ModeLabel (`src/ui/render.rs`)

| Mode | Pill text |
|---|---|
| `Browse` | `BROWSE` |
| `Input(_)` | `INPUT` |
| `NewSession(_)` | `NEW SESSION` |
| `QuickPrompt(_)` | `QUICK PROMPT` |
| `ConfirmRemove`, `ConfirmStop`, `ConfirmDelete`, `ConfirmStopUnassigned`, `ConfirmDeleteUnassigned` | `CONFIRM` |
| `CreateFailed(_)` | `CREATE FAILED` |
| `FinalOutput(_)` | `OUTPUT` |
| `Settings(_)` | `SETTINGS` |
| `Help(_)` | `HELP` |
| `Diagnostics(_)` | `DIAGNOSTICS` |

Drawn as ` <TEXT> ` (one space each side) in `Background` on `Accent`, bold, then one space.

## 7. SummarySegment (`src/ui/keys.rs`)

`SummarySegment { key: String, label: String }`. `summary_segments(state, any_waiting)` returns
the segments `summary_for` used to join; `summary_for` = segments joined exactly as today (its
output text is unchanged, MI-10). A keycap span covers `key`; a muted span covers `label`.

## 8. App additions (`src/ui/mod.rs`)

| Field | Type | Meaning |
|---|---|---|
| `depth` | `ColorDepth` | From launch; `Mono` in the test constructor (MI-15). |
| `palette` | `ResolvedPalette` | Rebuilt with `theme`. |
| `sidebar_offset` | `usize` | First drawn row of the Projects pane. |
| `card_offset` | `usize` | First drawn row of the Sessions pane (rows, 2 per card). |
| `layout_was_two_pane` | `bool` | Tier of the last draw; a change re-derives `offset` or the pane offsets from the selection (FR-024). |
| `drawn` | `DrawnList` | Gains `left: u16`, `width: u16`; empty while a modal is open. |
| `drawn_panes` | `Option<DrawnPanes>` | Set only by a two-pane draw. |

`DrawnPanes { sidebar: DrawnList, cards: DrawnCards, preview: Option<Rect> }`;
`DrawnCards { top, left, width, height, rows: Vec<CardRow> }` with
`CardRow { target: Selected, first: bool }` (both rows of a card hit the same `target`).

## 9. Notice level (`src/ui/mod.rs`)

`NoticeLevel { Error, Warning, Info }` from `NoticeKind::level()`:

| Kind | Level | Icon | Role |
|---|---|---|---|
| `DamagedState`, `HostLost`, `StateWrite`, `HostQuery` | Error | `✖` | `Danger` |
| `MissingTools` | Warning | `⚠` | `Warning` |
| `Session`, `Project` | Info | `ℹ` | `Info` |

`Notice` and `Dismiss` are unchanged.

## 10. Settings and saved state

- `Settings.animation: bool`, default `true` (`src/settings.rs`).
- `SettingsItem::Animation` between `Bell` and `DefaultTool`; `SettingsItem::ALL` grows to 8.
- `StoredSettings.animation: Option<bool>` (`#[serde(default)]`): required when the file is version 14 (absent → damaged, as other required fields), `None` → `true` for version 1 to 13.
- `CURRENT_VERSION = 14`. Load classification gains: a file of version 1 to 13 loads with
  `animation = true` and is not rewritten at load. Version 14 has the version-13 schema plus
  `settings.animation`. See [contracts/state-store.md](./contracts/state-store.md).

State transitions: `animation` changes only through a committed Settings change; the next write
of saved state carries it (atomic write, unchanged).
