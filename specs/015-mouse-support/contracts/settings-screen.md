# Contract: Settings Screen — Mouse Item (amends 014)

**Feature**: `015-mouse-support`. Amends
[014 contracts/settings-screen.md](../../014-settings-screen/contracts/settings-screen.md). Covers
FR-008, FR-009, FR-014 (replacing the 014 rule "Settings lists no mouse item"), US3-2, US3-3,
US3-7. Research: MS-13.

Everything in the 014 contract stays as it is, except for the changes below.

## 1. Layout (§2 of 014, amended)

```text
Settings

> Theme             system
  Mouse             on
  Bell              on
  Default tool      Claude Code (automatic)
  Default isolation on
  Session limit     10

```

- Six items. `Mouse` is second, between `Theme` and `Bell`.
- Line format is unchanged: a marker, the label padded to 18 columns, then the value.
- At 80×24 every line, the notices, and the key summary stay visible (SC-008 of 014).

| Item | Values |
|---|---|
| Mouse | `on`, `off` |

## 2. Keys (§3 of 014, amended)

| Key | Action |
|---|---|
| Enter, Space on Mouse | `on ↔ off`, saved through `commit_settings` |

- Movement keys now cover six items: Down from `Theme` reaches `Mouse`, and Down from `Mouse`
  reaches `Bell`.
- The key summary text is unchanged: `↑↓ Select  Enter/Space Change  Esc Back`.
- K1 of 014 still holds: the Mouse item calls no gateway.

## 3. Effects (§4 of 014, amended)

| Change committed | Takes effect |
|---|---|
| Mouse | `App::wants_mouse()` reads it at the next draw, so reports stay released while Settings is open (MS-02). After Esc, the first list draw asks for reports only if the value is on (FR-011). Nothing is restarted. |

A save that fails leaves `settings.mouse_enabled` and the shown value unchanged. It raises
M-SET-SAVE with `{item}` = `mouse`:

`Could not save the mouse setting to {state_file}. Nothing was changed: mouse stays {old}. Free disk space or fix permissions on {state_dir}, then try again.`

This is followed by the OS error lines, as for every item. `{old}` is `on` or `off`.

## 4. Changed checks

- `src/ui/render.rs::settings_replaces_the_list_and_has_no_mouse_or_key_binding_item` is replaced
  by `settings_lists_six_items_with_mouse_second_and_no_key_binding_item`. It asserts that the
  `Mouse` line exists in second position and that the text holds no key-binding item.
- Tests in `src/ui/settings_screen.rs` and `src/ui/mod.rs` that step through items by index
  (for example "Down twice reaches Default tool") shift by one where they rely on positions. The
  `select(&mut view, SettingsItem::…)` helper is position-independent and needs no change.
- Settings snapshots in `src/ui/render.rs` gain the `Mouse` line.

## 5. Tests

| Test | Where |
|---|---|
| `ALL` order, `label`, `saved_name`, value text `on`/`off` | `src/ui/settings_screen.rs` unit |
| Enter and Space on Mouse each return `Change` with `mouse_enabled` flipped; other fields equal | `src/ui/settings_screen.rs` unit |
| Snapshot at 80×24 with six items (US3-2) | `src/ui/render.rs` unit |
| Toggle commits and saves `mouse_enabled`; failing sink → value unchanged, M-SET-SAVE text with `mouse` (US3-7) | `src/ui/mod.rs` unit with `MemorySink` / `MemorySink::failing` |
| Toggle off then Esc → next draw records `mouse off`, and a click changes nothing (US3-3, US3-4) | `src/ui/mod.rs` unit with `RecordingScreen` |
| Toggle on again → clicks work at the next draw (US3-5) | `src/ui/mod.rs` unit |
| Quit and relaunch keeps `off` (US3-6, SC-007) | `tests/settings.rs` (extended) |
