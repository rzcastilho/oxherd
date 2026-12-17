# Contract: Themes, Painting, and the Terminal Signal

> **Amended by 020** (`specs/020-modern-interface/contracts/theme-roles.md`): §1 palettes are now
> the thirteen roles of 020 at `Rgb` and `Indexed256`; §2 painting applies per-span styles by
> `ColorDepth`; the Mono pairs (§1 four gray pairs) and rules T2, T3, P1 to P3 are unchanged for
> `Mono` and carried by 020 for the other depths. Read 020 first where the two differ.

**Feature**: `014-settings-screen`. Covers FR-006 to FR-009, SC-002, SC-003, SC-006. Research:
ST-01, ST-02, ST-03, ST-07.

## 1. Palettes

Every color is `Color::Indexed(n)` with `n` in 16..=255. RGB is the xterm formula: cube index
`16 + 36r + 6g + b` with levels `[0, 95, 135, 175, 215, 255]`; grayscale `232 + i` is
`8 + 10i`. Contrast is the WCAG 2.x ratio `(L1 + 0.05) / (L2 + 0.05)` of relative luminances.

| Theme | Role | Foreground | Background | Ratio |
|---|---|---|---|---|
| Dark | `base` | 252 (208,208,208) | 234 (28,28,28) | 11.05 |
| Dark | `selected` | 255 (238,238,238) | 238 (68,68,68) | 8.39 |
| Dark | `summary` | 234 (28,28,28) | 250 (188,188,188) | 8.97 |
| Dark | `notice` | 217 (255,175,175) | 234 (28,28,28) | 9.74 |
| Light | `base` | 235 (38,38,38) | 255 (238,238,238) | 13.04 |
| Light | `selected` | 232 (8,8,8) | 252 (208,208,208) | 12.98 |
| Light | `summary` | 255 (238,238,238) | 238 (68,68,68) | 8.39 |
| Light | `notice` | 88 (135,0,0) | 255 (238,238,238) | 8.92 |

Guarantees:

- T1: every pair of both palettes has a ratio of at least 4.5 (unit test computes it from the
  indices, not from this table).
- T2: no color outside 16..=255 is used (unit test over both palettes).
- T3: no text modifier (bold, italic, reverse, …) is set by the theme; text attributes never carry
  meaning.

## 2. Painting

`render::render(frame, app, services) -> PaintPlan` draws plain text, as today. Then
`theme::paint(buffer, area, &plan, palette)`:

1. sets `base` (fg and bg) on every cell of `area`;
2. sets `notice` on every cell of the rows in `plan.notice_rows`;
3. sets `selected` on every cell of `plan.selected_row` (the selected list row, or the selected
   Settings item);
4. sets `summary` on every cell of `plan.summary_row`.

Guarantees:

- P1: after a themed draw of any screen (list, empty hint, header, key summary, forms, every
  confirmation, Quick prompt, final output, notices, Settings, Settings with entry), every cell's
  `(fg, bg)` is one of the four pairs of the active palette (SC-002, FR-008).
- P2: `render` alone still produces cells with the default style, so existing `render` snapshots
  are unchanged.
- P3: the selected row still starts with `> `, and every status row still holds its symbol and
  label (`◌ Starting`, `● Working`, `◆ Waiting`, `◇ Idle`, `○ Exited`) in both themes (FR-009,
  SC-003). Painting changes styles only, never symbols.
- P4: the run loop draws with `render` then `paint` in one `terminal.draw` closure, so a theme
  change shows at the next draw (SC-001).

## 3. Terminal signal

`trait ThemeSignal: Debug { fn read(&self) -> Option<Brightness>; }`

Production `ColorFgBg { value: Option<OsString> }`, built in launch from the `COLORFGBG` entry of
`LaunchEnv.agent_env` (no new `std::env` read). `read` parses the last `;`-separated field:

| Last field | Result |
|---|---|
| `0`–`6`, `8` | `Some(Dark)` |
| `7`, `9`–`15` | `Some(Light)` |
| absent variable, empty, not a number, `default`, a number above 15, non-UTF-8 | `None` |

Examples: `15;0` → Dark; `0;15` → Light; `12;default;0` → Dark; `0;7` → Light; `default` → None.

Test fake `ScriptedSignal { answer: Cell<Option<Brightness>>, reads: Cell<usize> }` in
`src/ui/testing.rs`.

## 4. Resolution

| Chosen | Signal | Drawn with |
|---|---|---|
| light | — (not read) | Light |
| dark | — (not read) | Dark |
| system | Light | Light |
| system | Dark | Dark |
| system | None | Dark |

- R1: the signal is read once at launch when the saved theme is `system`, and once per commit
  that sets the theme to `system`. It is never read on a timer or a draw (test counts reads).
- R2: Settings shows the chosen value (`system`), never the resolved one.

## 4a. Session host status line (amendment 2026-12-17)

The tmux status line inside a session takes the `summary` pair of the resolved theme, so the bar
of an attached session looks like the key summary row of the list.

- H1: the host configuration chain of every create and attach sets
  `status-style fg=colour<summary.fg>,bg=colour<summary.bg>` (Dark: `fg=colour234,bg=colour250`;
  Light: `fg=colour255,bg=colour238`) in place of `status-style default`.
- H2: when a committed Settings change alters the resolved theme, the manager sends one
  `set-option -g status-style …` to its private host. One global option restyles every running
  session at once; a running client redraws its bar without a re-attach.
- H3: no call is sent when the resolved theme is unchanged (for example `system` resolving to the
  theme already drawn), or when the manager knows no session. No server running is not an error.
- H4: a failed push keeps the new theme and raises one session notice that the bar takes the new
  theme at the next attach (the chain of H1 applies it then).
- The hint text of the status line does not change.

## 5. Tests

| Test | Where |
|---|---|
| T1, T2, T3 over both palettes | `src/ui/theme.rs` unit |
| `COLORFGBG` table above | `src/ui/theme.rs` unit |
| Resolution table and R1 read count | `src/ui/theme.rs` unit, `src/ui/mod.rs` unit with `ScriptedSignal` |
| P1 over every screen kind, both themes | `src/ui/render.rs` unit (themed draw helper) |
| P2 | existing `render.rs` snapshots, unchanged |
| P3: one row per status, both themes, symbols and labels present | `src/ui/render.rs` unit |
| Light/dark switch redraws at once (US2-1, US2-7) | `src/ui/mod.rs` unit through `run_with_screen` and `TestBackend` |
| Launch with `COLORFGBG` light / dark / unset and theme `system` | `src/launch.rs` unit (env injected through `LaunchEnv`) |
| H1: chain style per theme | `src/session_host/config.rs` unit |
| H2–H4: one push per resolved change, none without sessions, failure notice | `src/ui/mod.rs` unit with `ScriptedHost` |
| H2 on a real host: `show-options -gv status-style` follows the push | `tests/sessions.rs` |
