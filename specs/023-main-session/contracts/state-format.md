# Contract: Saved State Format, Version 15

This contract changes `~/.oxherd/state/state.json`. Everything not named here is unchanged from
version 14. The decisions are in [../research.md](../research.md) MS-03, and the model is in
[../data-model.md](../data-model.md) §2, §3 and §9.

## 1. Changes from version 14

| Path | Change |
|---|---|
| `version` | `15` |
| `main_session` | **new**, top level, between `sessions` and `settings`. It is an object (§2) or `null`, and must be present. |
| `settings.main_session` | **new** boolean, between `session_limit` and `key_bindings`. It must be present. The default is `true`. |

`serde` writes the fields in declaration order, so the order in the file follows the order above.

## 2. `main_session` object

```json
"main_session": {
  "tool": "claude",
  "status": "idle",
  "status_since": 1797239287,
  "created_at": 1797239200
}
```

| Key | Type | Values |
|---|---|---|
| `tool` | string | `"claude"` or `"antigravity"`, as in `sessions[].tool` |
| `status` | string | the status names used by `sessions[].status` |
| `status_since` | number or `null` | seconds since the epoch |
| `created_at` | number | seconds since the epoch |

There is no handle field: the handle is always `oxherd-main`. No prompt text, no output, and no
path is stored.

## 3. Default state (new file, version 15)

This is the default state of version 14, with the version bumped and the two new keys added. The
`key_bindings` block is unchanged and abbreviated here.

```json
{
  "version": 15,
  "next_project_id": 1,
  "projects": [],
  "next_session_id": 1,
  "sessions": [],
  "main_session": null,
  "settings": {
    "theme": "system",
    "mouse_enabled": true,
    "bell_enabled": true,
    "animation": true,
    "default_tool": null,
    "default_isolation": true,
    "session_limit": 10,
    "main_session": true,
    "key_bindings": { "...": "unchanged from version 14" }
  }
}
```

## 4. Loading rules

| File version | Result |
|---|---|
| 1 to 13 | The existing chain runs. Then `main_session` gets `null` and `settings.main_session` gets `true`. The file is not rewritten on load. |
| 14 | `main_session` gets `null` and `settings.main_session` gets `true`. Every project, session and setting is kept (SC-007). |
| 15 | Both keys must be present. A missing key makes the file damaged (the existing damaged path: the file is kept aside, defaults are loaded, one notice). A `main_session` object that fails validation (unknown tool or status) is dropped silently, and the rest of the file loads. |
| ≥ 16 | `LaunchError::StateFromNewerVersion { found, supported: 15 }`. The launch fails and the file is left byte-for-byte unchanged (C-25). |

Every write is atomic: temp file, fsync, rename, then directory fsync. The file mode is `0600`.
