# Contract: Saved State — Format Version 9

**Feature**: `014-settings-screen`. It amends the state-store contracts of 003 to 012 (latest
format 8, from 012). Covers FR-005, SC-004. Research: ST-09.

## 1. Format

- `CURRENT_VERSION = 9`. Every write is version 9, through the existing `write_atomic` (temp
  file, fsync, rename, mode 0600). Projects and sessions keep the version-8 rules.
- The top-level `settings` object holds exactly these five fields, all required:

```json
"settings": {
  "theme": "system",
  "bell_enabled": true,
  "default_tool": null,
  "default_isolation": true,
  "session_limit": 10
}
```

The default file written on first run (pretty-printed, as today):

```text
{
  "version": 9,
  "next_project_id": 1,
  "projects": [],
  "next_session_id": 1,
  "sessions": [],
  "settings": {
    "theme": "system",
    "bell_enabled": true,
    "default_tool": null,
    "default_isolation": true,
    "session_limit": 10
  }
}
```

Fields this build does not know are ignored on load and not written back (unchanged rule).

## 2. Load classification (amended)

| File | Result |
|---|---|
| version 1 to 5 | loads with all five defaults; not rewritten until the first change |
| version 6 to 8, valid under its version's rules | loads with its `bell_enabled` and the defaults of the other four (any other settings field in the file is ignored); not rewritten until the first change |
| version 9 with all five fields valid | loads |
| version 9, a settings field absent | damaged: the serde error naming the missing field (for example ``missing field `session_limit` ``) |
| version 9, a field of the wrong JSON type | damaged: the serde error |
| version 9, `theme` not one of `light`, `dark`, `system` | damaged: `settings: "theme" "<value>" is not light, dark, or system` |
| version 9, `default_tool` a string that is not a session tool id | damaged: `settings: "default_tool" "<value>" is not a supported tool` |
| version 9, `session_limit` 0 or above 9999 | damaged: `settings: "session_limit" <value> is not between 1 and 9999` |
| version > 9 | `Newer`: left untouched; launch fails with the existing message (`supported: 9`) |

Damaged files are moved aside, defaults are loaded, and running sessions are rediscovered, as
today (constitution III).

## 3. Write rules

- W1: a Settings change writes the whole state (projects, sessions, settings) once, through
  `StateSink::save`. The new values are in force only when the save succeeded or committed
  (research ST-06).
- W2: an older file is not rewritten at load, nor by opening or closing Settings, nor by moving
  between items; only a committed change writes.
- W3: the file holds the five settings values and nothing derived (no resolved theme, no
  installed-tool list, no terminal signal).
- W4: owner-only mode is unchanged (constitution VI).

## 4. Tests

| Test | Where |
|---|---|
| Default file text above (first run) | `src/store/mod.rs` unit (`DEFAULT_TEXT` changes: changed check) and `src/launch.rs` unit (default text: changed check) |
| Version-9 round trip of non-default values, byte-stable | `src/store/mod.rs` unit |
| Version 1 to 5 → all defaults; version 6 to 8 with `bell_enabled` false → bell off and four defaults; no rewrite | `src/store/mod.rs` unit, `tests/state_store.rs` |
| Each damaged row of §2 | `tests/state_store.rs` (new cases) |
| Version 10 is `Newer`; `supported: 9` | `tests/state_store.rs`, `src/launch.rs` unit (fixture `{"version":9}` → `{"version":10}`, `supported: 8` → `9`: changed checks) |
| Written-version assertions `version: 8` → 9 | `src/store/mod.rs` unit (changed checks) |
| Save failure leaves the file and the in-memory settings unchanged | `src/ui/mod.rs` unit with `MemorySink::failing(false, …)` |
| Restart keeps all five values (SC-004) | `tests/settings.rs` (new), two launches on one temporary state directory |
