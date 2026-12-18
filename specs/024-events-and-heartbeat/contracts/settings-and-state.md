# Contract: Settings and Saved State

Decisions EH-16, EH-17.

## 1. Settings screen items

Appended after item 9 "Main session":

| # | Label | Saved name | Value text | Edit |
|---|-------|------------|------------|------|
| 10 | `Main events` | `main_events` | `on` / `off` | Enter or Space toggles |
| 11 | `Heartbeat` | `heartbeat_minutes` | `15 min`, or `0 (off)` | Enter opens a number entry with the current value; Enter saves; Esc cancels |

Both apply at the next poll, with no restart and no "applies at next launch" text.

## 2. Refusal message (M-SET-HEARTBEAT)

Shown under the entry when the text is not a whole number from 0 to 1440; the old value stays:

```text
Heartbeat must be a whole number of minutes from 0 to 1440. It stays <old>. Type a number from 0 to 1440 and press Enter, or press Esc to cancel.
```

`<old>` is the current number of minutes. Any next key clears the message (existing rule).

## 3. Saved state v16

- `version`: 16.
- `settings.main_events`: boolean, required in v16.
- `settings.heartbeat_minutes`: integer, required in v16; valid 0..=1440.
- No other change. The queue, ledger, gate and waiting times are never saved.

Default settings block (new lines marked):

```json
"settings": {
  "theme": "system",
  "mouse_enabled": true,
  "bell_enabled": true,
  "animation": true,
  "default_tool": null,
  "default_isolation": true,
  "session_limit": 10,
  "main_session": true,
  "main_events": true,          // new
  "heartbeat_minutes": 15,      // new
  "key_bindings": { … }
}
```

(The real file has no comments; key order follows `StoredSettings` field order.)

## 4. Loading rules

| File | Result |
|------|--------|
| v1 … v15 | migrated: `main_events: true`, `heartbeat_minutes: 15` added with `or_insert`; next save writes v16 |
| v16 with both keys valid | loaded as is |
| any version, `heartbeat_minutes` not an integer in 0..=1440 (e.g. `2000`, `-1`, `"15"`, `1.5`) | value replaced by 15; rest of the file kept; no notice |
| v16 missing `main_events` or `heartbeat_minutes` | damaged (existing rule for missing required keys) |
| v16, `main_events` not a boolean | damaged (existing serde rule) |
| version 17 or higher | newer: launch fails unchanged (existing rule) |
