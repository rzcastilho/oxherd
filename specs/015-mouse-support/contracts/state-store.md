# Contract: Saved State — Format Version 10

**Feature**: `015-mouse-support`. Amends
[014 contracts/state-store.md](../../014-settings-screen/contracts/state-store.md) (format 9).
Covers FR-009, US3-1, US3-6, US3-8, SC-007. Research: MS-12.

## 1. Format

- `CURRENT_VERSION = 10`. Every write is version 10, through the existing `write_atomic`: temp
  file, fsync, rename, mode 0600. Projects and sessions keep the version-9 rules.
- The top-level `settings` object holds exactly these six fields, all required in version 10:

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

The default file written on first run:

```text
{
  "version": 10,
  "next_project_id": 1,
  "projects": [],
  "next_session_id": 1,
  "sessions": [],
  "settings": {
    "theme": "system",
    "mouse_enabled": true,
    "bell_enabled": true,
    "default_tool": null,
    "default_isolation": true,
    "session_limit": 10
  }
}
```

Field order follows the `StoredSettings` declaration: `mouse_enabled` is declared after `theme`.
Fields this build does not know are ignored on load and not written back (unchanged rule).

## 2. Load classification (amended)

| File | Result |
|---|---|
| version 1 to 5 | loads with all six defaults (mouse on); not rewritten until the first change |
| version 6 to 8, valid under its version's rules | loads with its `bell_enabled` and the defaults of the other five; not rewritten |
| version 9, valid under the version-9 rules | loads with its five values and `mouse_enabled = true`. A `mouse_enabled` already in a version-9 file is replaced by the default, because a version-9 file cannot hold it. Not rewritten until the first change. |
| version 9, a version-9 damaged case (014 §2) | damaged, the same message as before |
| version 10 with all six fields valid | loads |
| version 10, `mouse_enabled` absent | damaged: ``missing field `mouse_enabled` `` (serde error) |
| version 10, `mouse_enabled` not a boolean | damaged: the serde error |
| version 10, any other 014 damaged case | damaged, the same message as for version 9 |
| version > 10 | `Newer`: left untouched; launch fails with the existing message (`supported: 10`) |

Implementation note:

- For versions 1 to 8 nothing changes in the code path. `insert_new_setting_defaults` takes its
  defaults from `StoredSettings::default()`, so it now inserts `mouse_enabled: true` as well, and
  it still keeps only `bell_enabled` from the file.
- Version 9 gets a step of its own: it inserts only `mouse_enabled: true` into the `settings`
  object and leaves the five version-9 fields as the file has them. Serde therefore still reports
  a missing or mistyped version-9 field, and `validate` still checks the values.

## 3. Write rules

- W1 to W4 of 014 are unchanged. A Mouse change writes the whole state once through
  `StateSink::save`, and is in force only when the save committed.
- W2: an older file is not rewritten at load, and not by opening Settings, moving between items,
  closing Settings, or any mouse event. Only a committed change writes.
- Mouse events never write saved state. A header click writes through `toggle_fold`, as the fold
  key does (unchanged fold format).

## 4. Changed checks

- `DEFAULT_TEXT` in `src/store/mod.rs` and the default-text assertion in `src/launch.rs` gain
  `"mouse_enabled": true` and `"version": 10`.
- Written-version assertions change from `9` to `10` in `src/store/mod.rs` and `src/launch.rs`.
- Newer-version fixtures change from `{"version":10}` to `{"version":11}`, and `supported: 9`
  changes to `10`, in `tests/state_store.rs` and `src/launch.rs`.
- The compact settings JSON in `src/store/mod.rs` (around line 2241) gains
  `"mouse_enabled":true`.

## 5. Tests

| Test | Where |
|---|---|
| Default file text (first run, US3-1) | `src/store/mod.rs` unit, `src/launch.rs` unit (changed checks) |
| Version-10 round trip with `mouse_enabled = false`, byte-stable | `src/store/mod.rs` unit |
| Version 9 with all five fields → mouse on, other five kept, no rewrite (US3-8) | `src/store/mod.rs` unit, `tests/state_store.rs` |
| Version 9 lacking `session_limit` stays damaged | `tests/state_store.rs` |
| Version 1 to 8 → mouse on | `src/store/mod.rs` unit |
| Version 10 without `mouse_enabled` / with `"mouse_enabled": "no"` → damaged | `tests/state_store.rs` |
| Version 11 is `Newer`; `supported: 10` | `tests/state_store.rs`, `src/launch.rs` unit |
| Restart keeps mouse off (US3-6, SC-007) | `tests/settings.rs` |
