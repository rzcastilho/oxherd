# Data Model: Settings Screen and Themes

**Feature**: `014-settings-screen` | **Spec**: [spec.md](./spec.md) | **Research**: [research.md](./research.md)

Entities are listed with fields, validation, defaults, and state transitions. "Saved" means held in
`state.json`; "never saved" means it lives only in the running manager.

## 1. Settings (saved) — `src/settings.rs`

The user's choices. One value per manager, held in `App.settings`, carried by every write of
saved state (unchanged rule), and written as the top-level `settings` record of format 9
([contracts/state-store.md](./contracts/state-store.md)).

| Field | Rust type | Saved as | Valid values | Default |
|---|---|---|---|---|
| `theme` | `ThemeChoice` | `"system"`, `"light"`, `"dark"` | exactly these three | `System` |
| `bell_enabled` | `bool` | `true` / `false` | both | `true` |
| `default_tool` | `Option<ToolId>` | `null` or a session tool id (`"claude"`, `"antigravity"`) | `None` or any `ToolId` that `ToolId::parse` accepts | `None` |
| `default_isolation` | `bool` | `true` / `false` | both | `true` |
| `session_limit` | `SessionLimit` | whole number | 1 to 9999 | 10 |

Rules:

- `Settings::default()` gives the defaults above. A first run, and every file of version 1 to 5,
  loads all five defaults. A file of version 6 to 8 loads its `bell_enabled` and the other four
  defaults.
- `default_tool == None` means "not chosen". It never is stored once a tool was chosen (FR-011):
  no transition leads back to `None`.
- Nothing else joins this record in this slice (FR-005 "no more than the five settings").

### ThemeChoice

`enum ThemeChoice { System, Light, Dark }` with `as_str`, `parse`, and `next`:
`System → Light → Dark → System` (FR-003).

### SessionLimit

`struct SessionLimit(u16)`; constructed only by `SessionLimit::parse(&str)` or `Default` (10).

- `parse` accepts a non-empty string of ASCII digits whose value is 1 to 9999 (leading zeros
  allowed). Everything else — empty, `0`, above 9999, any non-digit, an overflowing number — is
  `Err(LimitError)`.
- `get() -> usize` is the number compared with the count of sessions that are not Exited.

## 2. Theme (never saved) — `src/ui/theme.rs`

| Item | Definition |
|---|---|
| `Theme` | `enum Theme { Light, Dark }`: the resolved theme the manager draws with. Held in `App.theme`. |
| `Brightness` | `enum Brightness { Light, Dark }`: what the terminal reports. |
| `Palette` | four `Pair { fg: Color, bg: Color }` roles: `base`, `selected`, `summary`, `notice`. `Theme::palette()` returns the fixed palette ([contracts/theme.md](./contracts/theme.md) §1). |
| `PaintPlan` | what `render` reports for painting: `selected_row: Option<u16>`, `notice_rows: Range<u16>`, `summary_row: u16`. Rebuilt every draw. |
| `ThemeSignal` | trait: `fn read(&self) -> Option<Brightness>`. Production `ColorFgBg { value: Option<OsString> }`; tests `ScriptedSignal`. Held in `Services.theme_signal`. |

Resolution (`theme::resolve(choice, signal) -> Theme`):

| `ThemeChoice` | Signal | `Theme` |
|---|---|---|
| `Light` | not read | `Light` |
| `Dark` | not read | `Dark` |
| `System` | `Some(Light)` | `Light` |
| `System` | `Some(Dark)` | `Dark` |
| `System` | `None` (absent or unclear) | `Dark` |

The signal is read only at launch and when a commit sets the theme to `System`.

## 3. SettingsView (never saved) — `src/ui/settings_screen.rs`

The open Settings screen, held in `Mode::Settings(SettingsView)`.

| Field | Type | Meaning |
|---|---|---|
| `selected` | `SettingsItem` | `Theme`, `Bell`, `DefaultTool`, `DefaultIsolation`, `SessionLimit`, in that order. Starts on `Theme` at every open. |
| `entry` | `Option<TextInput>` | the session-limit entry while open, prefilled with the current limit. |
| `error` | `Option<String>` | M-SET-LIMIT after a rejected entry; cleared by the next key. |
| `installed` | `Vec<ToolId>` | the session tools installed when Settings opened or after the last tool change (research ST-14). |

State transitions (keys per [contracts/settings-screen.md](./contracts/settings-screen.md) §3):

```text
Browse ──s──▶ Settings(browsing) ──Esc──▶ Browse (selection and folds unchanged)
                 │   ▲
   Enter/Space   │   │ Enter (valid → save) / Enter (invalid → error, stays) / Esc (discard)
 on SessionLimit ▼   │
             Settings(entry open)

Settings(browsing) ──Enter/Space on other items──▶ commit_settings(next)
        ├─ Applied / AppliedUnconfirmed ─▶ new value shown and in force
        └─ NotApplied ─▶ old value shown and in force + M-SET-SAVE notice
```

A resize keeps `selected` and `entry` (they live in the mode, not in the layout).

## 4. Session form (changed) — `src/ui/form.rs`

| Field | Change |
|---|---|
| `tool` | at open: index of `Settings.default_tool` in `tools` when that tool is installed, else 0 (the first installed session tool). |
| `isolated` | at open: `isolation_enabled() && Settings.default_isolation`. Space in the form still toggles it when enabled; no form action writes `Settings`. |

## 5. Services and App (changed) — `src/ui/mod.rs`

| Struct | Field | Change |
|---|---|---|
| `Services` | `limit` | removed; the limit is `App.settings.session_limit`. |
| `Services` | `theme_signal: Box<dyn ThemeSignal>` | new; the only way the terminal's preference is read. |
| `App` | `theme: Theme` | new, never saved; set at launch and on every committed theme change. |
| `Mode` | `Settings(SettingsView)` | new variant. |

## 6. Saved-state format 9 (changed) — `src/store/mod.rs`

`StoredSettings { theme: String, bell_enabled: bool, default_tool: Option<String>,
default_isolation: bool, session_limit: u64 }`, every field required in version 9. Conversion to
`Settings` happens only after `validate` accepted the values. Full rules:
[contracts/state-store.md](./contracts/state-store.md).
