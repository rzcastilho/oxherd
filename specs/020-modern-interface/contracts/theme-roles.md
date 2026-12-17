# Contract: Color Roles, Color Depth, and Painting

**Feature**: `020-modern-interface`. Covers FR-001 to FR-011, SC-001 to SC-004, SC-007. Research:
MI-01 to MI-06, MI-18. **Amends** contract 014 `theme.md` §1, §2, T2, T3, P1, P2, P3. Contract
014 §3 (terminal signal), §4 (resolution) and §4a H1–H4 stay in force.

## 1. Roles

RGB is fixed per theme. The 256 index is `nearest(rgb)` over 16..=255 (squared RGB distance, tie →
lower index), computed in code; the column below is what the formula gives today and is checked
by a test, not copied into code.

| Role | Dark RGB | Dark 256 | Light RGB | Light 256 |
|---|---|---|---|---|
| `Background` | `#14161F` | 234 | `#FAFAFC` | 231 |
| `Surface` | `#262A3D` | 236 | `#E6E8F2` | 255 |
| `AltSurface` | `#1D2030` | 235 | `#EFF0F6` | 255 |
| `Border` | `#7A82AA` | 103 | `#7C8296` | 102 |
| `FocusedBorder` | `#8AA4FF` | 111 | `#3E5FD6` | 62 |
| `Text` | `#E4E7F2` | 255 | `#1E2130` | 235 |
| `Muted` | `#A3AAC6` | 146 | `#4E5468` | 240 |
| `Accent` | `#B79CFF` | 147 | `#5528C2` | 55 |
| `AltAccent` | `#6FD3F2` | 81 | `#00728F` | 24 |
| `Success` | `#8FDB8A` | 114 | `#17672B` | 22 |
| `Warning` | `#F2C46B` | 221 | `#8A5600` | 94 |
| `Danger` | `#FF7F96` | 210 | `#AE1C38` | 125 |
| `Info` | `#82AFFF` | 111 | `#2453C8` | 26 |

Guarantees (unit tests in `src/ui/theme.rs`, computed from the constants):

- C1: at `Rgb` and at `Indexed256`, both themes, every text role (`Text`, `Muted`, `Accent`,
  `AltAccent`, `Success`, `Warning`, `Danger`, `Info`) on each of `Background`, `Surface`,
  `AltSurface` is ≥ 4.5:1.
- C2: `Background` on `Accent` (keycap and pill ink, MI-04) is ≥ 4.5:1 at both depths.
- C3: `Border`, `FocusedBorder` and `Danger` on each of `Background`, `Surface`, `AltSurface` are
  ≥ 3:1 at both depths.
- C4: every `Indexed256` color is in 16..=255 and equals `nearest(rgb)` (FR-004).
- C5 (replaces 014 T2): colors outside 16..=255 are used only as `Color::Rgb` at `Rgb` depth.
- C6 (replaces 014 T3): modifiers are set only by spans, only bold, dim, italic, and never at
  `Mono`. Every fact a cell shows is also in its text (FR-010).

## 2. Color depth

`ColorDepth::detect(env)` over the launch environment pairs:

| `NO_COLOR` | `COLORTERM` | Depth |
|---|---|---|
| set, non-empty (any bytes) | any | `Mono` |
| unset or empty | `truecolor` / `24bit`, ASCII case ignored | `Rgb` |
| unset or empty | anything else, unset, or non-UTF-8 | `Indexed256` |

- D1: detection runs once in launch; the result is never recomputed (FR-002). Test: launch unit
  with injected env; `App.depth` has no setter outside construction.

## 3. Monochrome mapping

At `Mono`, `paint` is the 014 §2 algorithm unchanged: `base` on every cell, `notice` on
`notice_rows`, `selected` on `selected_row`, `summary` on `summary_row`. `spans` are ignored. So:

| Drawn thing | Mono pair |
|---|---|
| list rows, header bar, borders, modal frame and content, dimmed list | `base` |
| selected row | `selected` |
| footer row (pill and hints) | `summary` |
| toast rows | `notice` |

- M1 (SC-004, replaces 014 P1 at `Mono`): every cell's `(fg, bg)` is one of the four 014 pairs and
  no cell has a modifier.

## 4. Painting at `Rgb` and `Indexed256`

`paint(buffer, area, &plan, &palette)`:

1. every cell of `area`: fg `Text`, bg `Background`, no modifier;
2. bg `Surface` on `selected_row`, `summary_row`, and `notice_rows`;
3. every `StyledSpan` in order (fg, bg, attrs; `None` keeps the cell's value); last wins.

Spans `render` records:

| What | fg | bg | attrs |
|---|---|---|---|
| status symbol + label (`◌ Starting` …) | status role (data-model §2) | — | Waiting bold, Exited dim |
| project name | `Accent` | — | bold |
| tool, location, time in status, header counts | `Muted` | — | — |
| flags `?`, ` slow start`, ` reduced status`, `missing`, `no isolation`, `! waiting` | `Warning` | — | — |
| keycap (key text of a summary segment) | `Background` | `Accent` | bold |
| summary label | `Muted` | — | — |
| mode pill | `Background` | `Accent` | bold |
| selected row edge `▌` (Framed) | `Accent` | — | — |
| pane border | `Border` | — | — |
| modal border | `FocusedBorder` or `Danger` (chrome.md §5) | — | — |
| dimmed body behind a modal | `Muted` | `Background` | — |
| toast icon | level role | — | — |
| wordmark letters | gradient `Accent` → `AltAccent` at `Rgb`, `Accent` at 256 | — | bold |
| preview box | — | `AltSurface` | — |

- P1' (SC-001): after a painted draw of any screen, every non-space cell meets 4.5:1 (3:1 for a
  box-drawing cell) between its fg and bg — `assert_contrast` (research MI-05), over every screen
  kind × 2 themes × 3 depths.
- P2 (kept): `render` alone produces cells with the default style; text-snapshot tests are
  unchanged by this feature's Story 1.
- P3' (SC-003): every status row keeps its symbol and label; the selected row starts with `> `
  in `Compact` and Story 1, and with `▌` in `Framed`/`TwoPane` (FR-016). Painting never changes a
  symbol.
- P4 (kept): a theme change commits, `App.palette` is rebuilt, and the next draw uses it
  (SC-007).

## 5. Status line of an attached session (FR-011)

`status_style(theme, depth)`:

| Depth | Value |
|---|---|
| `Mono` | 014 §4a H1 unchanged: Dark `fg=colour234,bg=colour250`, Light `fg=colour255,bg=colour238` |
| `Indexed256` | `fg=colour<nearest(Text)>,bg=colour<nearest(Surface)>` (Dark `fg=colour255,bg=colour236`) |
| `Rgb` | `fg=#RRGGBB,bg=#RRGGBB` of `Text` on `Surface` (Dark `fg=#E4E7F2,bg=#262A3D`) |

H1–H4 of 014 §4a hold with this value in place of the summary pair. H3 compares the style string,
so no push is sent when it is unchanged.

## 6. Tests

| Guarantee | Where |
|---|---|
| C1–C5, nearest tie rule, table of §1 | `src/ui/theme.rs` unit |
| §2 detection table (incl. both set, empty `NO_COLOR`, case, non-UTF-8) | `src/ui/theme.rs` unit; `src/launch.rs` unit for the wiring |
| M1 over every screen kind, both themes | `src/ui/render.rs` (existing 014 themed tests at `Mono`, plus framed screens) |
| P1' over every screen kind × themes × depths | `src/ui/render.rs` `mod roles` with `assert_contrast` |
| Status spans, name, metadata, flags, keycaps (US1-1, US1-2, US1-5) | `src/ui/render.rs` `mod roles` |
| C6: no modifier at `Mono`; only bold/dim/italic otherwise | `src/ui/theme.rs` unit |
| Theme switch repaints at once (US1-7) | `src/ui/mod.rs` through `run_with_screen` |
| §5 per depth, H2/H3 | `src/session_host/config.rs` unit, `src/ui/mod.rs` with `ScriptedHost` |
