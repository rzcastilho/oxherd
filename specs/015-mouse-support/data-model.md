# Data Model: Mouse Support

**Feature**: `015-mouse-support` | **Date**: 2026-12-16 | **Research**: [research.md](./research.md)

Only one entity is persisted: `Settings.mouse_enabled`. Everything else lives in memory for one run.

## 1. Settings (persisted) — `src/settings.rs`

| Field | Type | Default | Change in this feature |
|---|---|---|---|
| `theme` | `ThemeChoice` | `System` | unchanged |
| `mouse_enabled` | `bool` | `true` | **NEW** (FR-008) |
| `bell_enabled` | `bool` | `true` | unchanged |
| `default_tool` | `Option<ToolId>` | `None` | unchanged |
| `default_isolation` | `bool` | `true` | unchanged |
| `session_limit` | `SessionLimit` | `10` | unchanged |

- Validation: none beyond the JSON type (a boolean).
- Lifecycle: loaded at launch; changed only by the Settings item `Mouse` through
  `App::commit_settings`, so it is in force only after a successful or committed save (FR-009).
- Read by: `App::wants_mouse()` before every draw, and `App::handle_mouse()` on every mouse event.

### Stored form — `StoredSettings` in `src/store/mod.rs`

```json
"settings": {
  "theme": "system",
  "mouse_enabled": true,
  "bell_enabled": true,
  "default_tool": null,
  "default_isolation": true,
  "session_limit": 10
}
```

Format version 10. The full load table is in [contracts/state-store.md](./contracts/state-store.md).

## 2. Mouse request state (in memory) — `src/ui/terminal.rs`

`TerminalSession.mouse: Arc<AtomicBool>`: whether the terminal was last asked for mouse reports.

```text
          set_mouse_reports(true)  [write ?1000h ?1006h]
   Off ─────────────────────────────────────────────────▶ On
    ▲                                                      │
    │  set_mouse_reports(false)  [write ?1006l ?1000l]     │
    │  suspend()                 [write ?1006l ?1000l]     │
    │  restore() / drop / panic  [write ?1006l ?1000l]     │
    └──────────────────────────────────────────────────────┘
```

- Starts `Off` at `open`.
- A call that asks for the current state writes nothing.
- While suspended or restored, `set_mouse_reports` writes nothing and does not change the flag.
- A failed write is ignored. The flag takes the requested value, so a refused request is not
  retried at every draw (FR-012).

## 3. DrawnList (in memory) — `src/ui/mouse.rs`, field `App.drawn`

What the last draw put in the list area. `render` writes it and `handle_mouse` reads it.

| Field | Type | Meaning |
|---|---|---|
| `top` | `u16` | Frame row of the first list line |
| `height` | `u16` | Rows of the list area (the scroll window, `h`) |
| `lines` | `Vec<DrawnLine>` | One per drawn line, top to bottom; at most `height` |

`DrawnLine` is one of:

- `Row(ListRow)`: a header, session, Unassigned header, or Unassigned row.
- `Preview`: a preview line under the selected session.

Rules:

- `render` resets it to empty on every call. It is filled only by `render_rows`, so Settings, the
  final output, the "Add a project" hint, and a zero-height list leave it empty.
- `App` derives `Default`, `Clone`, `PartialEq`, and `Eq`. `DrawnList` derives the same, so `App`
  stays a plain comparable value.

## 4. ClickPair (in memory) — `src/ui/mouse.rs`, field `App.click: Option<ClickPair>`

| Field | Type | Meaning |
|---|---|---|
| `target` | `Selected` | The row of the first press, by identity (project id, session id, or Unassigned handle) |
| `at` | `Duration` | `services.timer.now()` at that press |

State transitions (`r` is the selectable row under a left press, `t` its time):

| Current | Event | Next | Action |
|---|---|---|---|
| `None` | left press on `r` | `Some(r, t)` | select `r`; on a header, `toggle_fold` |
| `Some(p)`, `p.target == r`, `t - p.at <= 500 ms` | left press on `r` | `None` | on a session or Unassigned row, `request_attach`; on a header, nothing |
| `Some(p)`, other target or late | left press on `r` | `Some(r, t)` | as from `None` |
| any | left press on a non-row, right or middle press | `None` | nothing |
| any | key press, `Resize`, any mouse event outside `Browse` | `None` | (the key acts as today) |
| any | `after_attach` or `after_attach_unassigned` | `None` | (as today) |
| any | wheel, move, release, drag, tick, paste, focus | unchanged | (wheel may scroll) |

Constants: `DOUBLE_CLICK = Duration::from_millis(500)` and `WHEEL_STEP = 3` (spec A-2).

## 5. MouseIntent (transient) — `src/ui/mouse.rs`

The classification of one `crossterm::event::MouseEvent`. Modifiers are ignored.

| crossterm kind | Intent |
|---|---|
| `Down(Left)` | `LeftPress { row }` |
| `Down(Right)`, `Down(Middle)` | `OtherPress` (clears the pair, acts on nothing) |
| `ScrollDown` | `Wheel { down: true }` |
| `ScrollUp` | `Wheel { down: false }` |
| `Up(_)`, `Drag(_)`, `Moved`, `ScrollLeft`, `ScrollRight` | `Inert` |

## 6. Scroll (pure function) — `src/ui/mouse.rs`

`scroll(offset, selected, rows: &[ListRow], height, down) -> Option<Scrolled { offset, select }>`

- `None` when `rows.len() <= height`, or when the clamped offset equals `offset`.
- `select` is `Some(selection)` only when the selected display index falls outside the new
  window. It is the nearest selectable row inside the window, skipping `UnassignedHeader`.

## 7. Settings screen item — `src/ui/settings_screen.rs`

`SettingsItem::Mouse`, second in `ALL`:
`[Theme, Mouse, Bell, DefaultTool, DefaultIsolation, SessionLimit]`.

| Property | Value |
|---|---|
| `label()` | `Mouse` |
| `saved_name()` | `mouse` |
| value text | `on` / `off` |
| Enter, Space | `next.mouse_enabled = !settings.mouse_enabled` → `SettingsKey::Change(next)` |

## Relationships

```text
Settings.mouse_enabled ──read before draw──▶ App::wants_mouse ──▶ Screen::set_mouse_reports
                       └─read on event────▶ App::handle_mouse
render ──writes──▶ App.drawn ──read by──▶ App::handle_mouse ──uses──▶ App.click, App.offset, App.selected
```
