# Contract: Saved-state format 11

**Feature**: 016 key bindings | **Module**: `src/store/mod.rs` | **Amends**: 015
`contracts/state-store.md` (format 10) | **Decision**: KB-14

## 1. Shape

`CURRENT_VERSION = 11`. The `settings` object gains `key_bindings`: an object from stored action
id to a list of key texts (key-identity §2). Written by `serde_json` from a `BTreeMap`, so the ids
are in alphabetical order.

Default text of a first write (`DEFAULT_TEXT` in the store tests):

```json
{
  "version": 11,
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
    "session_limit": 10,
    "key_bindings": {
      "add_project": ["a"],
      "attach": ["Enter"],
      "delete": ["X"],
      "detach": ["Ctrl+]"],
      "fold": ["f"],
      "help": ["?"],
      "move_down": ["Down", "j"],
      "move_up": ["Up", "k"],
      "new_session": ["n"],
      "next_waiting": ["w"],
      "quick_prompt": ["p"],
      "quit": ["q"],
      "rename": ["r"],
      "settings": ["s"],
      "stop": ["S"]
    }
  }
}
```

The exact pretty-printed layout is whatever the existing writer produces for this value; the
`DEFAULT_TEXT` constant is regenerated from it once and then asserted.

Every write holds the full set of 15, defaults included.

## 2. Load classification

| Found version | Result |
|---|---|
| 0, missing, not an integer | `Damaged` (unchanged) |
| 1, 2 | unchanged rules; settings are defaults, so bindings are defaults |
| 3–8 | `insert_new_setting_defaults` inserts every default of `StoredSettings` except `bell_enabled`, which now includes `key_bindings` |
| 9 | inserts `mouse_enabled` (as today) and `key_bindings` defaults |
| 10 *(new arm)* | inserts `key_bindings` defaults only; any missing or mistyped version-10 field is still reported |
| 11 | `key_bindings` required; validated (§3) |
| ≥ 12 | `Newer { found }`: left untouched, as today |

Files of versions 1 to 10 are not rewritten until the first change (unchanged rule); the next
write is version 11.

## 3. Validation of `key_bindings` (version 11)

Inside `SavedState::validate`; the first failure becomes the `Damaged` reason:

1. Missing field → serde error (`missing field \`key_bindings\``).
2. An id that is not one of the 15 → `settings.key_bindings has an unknown action "<id>"`.
3. One of the 15 ids missing → `settings.key_bindings has no keys for "<id>"`.
4. An empty list, or more than 2 texts → `settings.key_bindings."<id>" must hold 1 or 2 keys`.
5. A text that `Key::parse` rejects → `settings.key_bindings."<id>" has an unknown key "<text>"`.
6. The same key twice in one list → `settings.key_bindings."<id>" lists "<key>" twice`.
7. A key on two main-list actions → `settings.key_bindings: "<key>" is on both "<id1>" and "<id2>"`.
8. `detach` holds a key outside the Detach set, or two keys → `settings.key_bindings.detach "<key>" cannot be Detach`.
9. Any key equal to `Ctrl+c` or `Esc` → `settings.key_bindings."<id>" uses the reserved key "<key>"`.

A `Damaged` file goes through the existing path: kept aside, defaults loaded, running sessions
rediscovered (Constitution III). Nothing is half-applied.

## 4. Changed checks (only what this feature changes)

- `DEFAULT_TEXT` and every written-version assertion `10` → `11` in `src/store/mod.rs`,
  `src/launch.rs`, `tests/state_store.rs`, `tests/tui_e2e.rs`
  (`the_state_file_exists_with_version_10_before_quitting` is renamed to `…_version_11_…`).
- Newer-version fixtures `{"version":11}` → `{"version":12}` and `supported: 10` → `11`.
- Settings literals in store tests gain the `key_bindings` object.
- Version-10 files that were "current" in 015 tests become "older": they now load with default
  bindings and are not rewritten.
