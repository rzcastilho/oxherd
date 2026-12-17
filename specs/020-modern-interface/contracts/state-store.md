# Contract: Saved State Version 14

**Feature**: `020-modern-interface`. Covers FR-026, FR-027, US3-8. Research: MI-17. Extends the
store contracts of 014 and 019; every earlier guarantee (atomic write, owner-only mode, damaged
file aside, newer file untouched) is unchanged.

## 1. Format

Version 14 is the version-13 schema plus one field:

```json
"settings": {
  "theme": "system",
  "mouse_enabled": true,
  "bell_enabled": true,
  "animation": true,
  "default_tool": null,
  "default_isolation": true,
  "session_limit": 10,
  "key_bindings": { "…": "…" }
}
```

`animation` is a JSON boolean.

## 2. Load classification

| File | Result |
|---|---|
| version 1–13 | loads as before; `animation = true`; the file is not rewritten at load |
| version 14, `animation` present | loads it |
| version 14, `animation` absent | damaged, as an absent required field is today (set aside, defaults loaded) |
| version 14, `animation` not a boolean | damaged, handled as today (set aside, defaults loaded) |
| version > 14 | newer file, left untouched, as today |

- S1: every write is version 14 and carries `animation`.
- S2: a version-13 file loaded and then changed (any change) is written as version 14 with
  `animation: true` unless the change set it.

## 3. Settings item

- `Animation` sits between `Bell` and `DefaultTool`; it shows `on` / `off`; Enter or Space toggles
  it like Mouse and Bell; the change is committed and saved as other items are (contract 014
  `settings-screen.md`).
- The next draw after the commit uses the new value (SC-007).

## 4. Tests

| Case | Where |
|---|---|
| §2 table, S1, S2 | `src/store/mod.rs` unit and `tests/state_store.rs` |
| Toggle, save, reload shows off (US3-8) | `src/ui/mod.rs` unit with `FileSink` in a temp dir; `tests/settings.rs` |
| Settings row order and text | `src/ui/settings_screen.rs` unit |
