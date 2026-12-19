# Contract: Saved State Format v17

File: `~/.oxherd/state/state.json` (mode `0600`). It is written atomically through `store::atomic::write_atomic`.

## 1. Change from v16

- `"version": 17`.
- `settings.key_bindings` gains two required entries:

```json
"next_session": ["Alt+."],
"previous_session": ["Alt+,"]
```

Each entry is a list of exactly one key: a host action has no second key. Nothing else changes.

## 2. Loading

| Found version | Result |
|---------------|--------|
| `3..=8`, `9 \| 10` | existing full-default insert covers the new ids |
| `11..=16` | existing inserts, then `insert_switch_keys` |
| `17` | read as is |
| `≥ 18` | `LoadOutcome::Newer`: the launch fails with `StateFromNewerVersion { found, supported: 17 }`, and the file is left byte-for-byte unchanged |

`insert_switch_keys(bindings)` does nothing for an id that is already present. Otherwise:

1. Next session takes the first key of `Alt+.`, `Alt+>`, `F12` that is not the saved Detach key.
2. Previous session takes the first key of `Alt+,`, `Alt+<`, `F11` that is not the saved Detach key and not the Next session key.

A key held by a main-list action is **not** a conflict (C-22).

- The migrated state is not written at load. The first change writes v17.
- All projects, sessions, settings and the developer's own keys are kept (FR-018).

Example: in a v16 file with `"detach": ["Alt+."]`, the result is `next_session = Alt+>` and `previous_session = Alt+,`.

## 3. Tests that move

- `DEFAULT_TEXT` (in `src/store/mod.rs` and `tests/state_store.rs`) becomes v17 with the two entries.
- The "newer" fixtures move from 17 to 18: `a_newer_version_is_newer_whatever_else_the_file_holds`, `a_newer_file_fails_launch_and_stays_exactly_as_it_was`, and `version_17_is_newer` (renamed `version_18_is_newer`).
- Every `version: 16` literal in the test fixtures becomes 17.
