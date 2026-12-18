# Data Model: Main Session

Phase 1 of [plan.md](./plan.md). The decisions are in [research.md](./research.md) (MS-*). Field
names are Rust names. The saved names are in [contracts/state-format.md](./contracts/state-format.md).

## 1. `MainSession` (in memory, `src/main_session.rs`)

The one global agent. It is held as `App.main: Option<MainSession>`. When the value is `None`,
no Main row is shown.

| Field | Type | Rule |
|---|---|---|
| `tool` | `ToolId` | Set at create from `choose_tool` (§5). For a reused session it comes from the saved record, or from `choose_tool` when there is no record (C-27). It does not change while the session lives. |
| `status` | `SessionStatus` | `Starting`, `Working`, `Waiting`, `Idle` or `Exited`, from the same detection as project sessions (MS-13). |
| `status_since` | `Option<u64>` | Seconds since the epoch of the last status change (injected clock). |
| `created_at` | `u64` | Seconds since the epoch of the create. For a reused session with no record, it is the time of the launch that adopted it. |

The handle is always `Handle::main()` = `oxherd-main` (`MAIN_HANDLE`, `src/session_host/mod.rs`).
It is not a field.

Relations:
- No `ProjectId`, no workspace, no branch, no `SessionId`.
- Not in `SessionList`. So it is never in `live_count()` (the limit), `SessionCounts`, the
  Waiting flag of a project, the `list` document, or the activity log (C-4, C-30).
- At most one per manager. The exclusive instance lock (`InstanceGuard`) prevents a second
  manager.

### Validation

- `tool` must be a `ToolId`. A saved `tool` string that `ToolId::parse` rejects drops the record
  (§2).
- `status` must be one of the five values.

## 2. `StoredMain` (saved, `src/store/mod.rs`)

| Field | Type | Rule |
|---|---|---|
| `tool` | `String` | `ToolId::as_str()` (`"claude"` or `"antigravity"`). |
| `status` | `String` | The same status names as `StoredSession.status`. |
| `status_since` | `Option<u64>` | Present; may be `null`. |
| `created_at` | `u64` | |

`SavedState.main_session: Option<StoredMain>` sits at the top level, outside `sessions`. The key
must be present in a v15 file and may be `null`. A record that fails validation is dropped with
no notice, and the rest of the file loads (MS-03).

The record is written when:
- a create succeeds (status `starting`);
- a status changes;
- a reused session without a record gets its tool (C-27).

It is never written for a reuse that changes nothing (C-23 concerns the folder; the state is
written only on a change). When the setting is off, the record is not changed.

## 3. Setting `main_session`

| Field | Type | Default | Rule |
|---|---|---|---|
| `Settings.main_session` | `bool` | `true` | Saved as `settings.main_session`. Read once at launch; a change applies at the next launch (C-15). |

`Settings` stays `Copy`. The settings screen shows it as item 9 (MS-18).

## 4. Main folder (`StateLocation.main`)

Path: `<root>/main`, where `<root>` is `$HOME/.oxherd` (`platform::oxherd_home`). The folder mode
is `0700`. Files are written with mode `0600`.

| File | Kind | Written | Content |
|---|---|---|---|
| `CLAUDE.md` | managed | at every create, atomically, replacing | `instructions(oxherd)` ([contracts/main-folder.md](./contracts/main-folder.md) §3) |
| `AGENTS.md` | managed | same as `CLAUDE.md`, same bytes | same |
| `POLICY.md` | kept | at a create, only when missing (link no-replace) | `policy_default()` (§4.1 of the contract) |
| `LEARNINGS.md` | kept | at a create, only when missing | `learnings_header()` (§4.2 of the contract) |
| `.claude/settings.json` | managed, per tool | at every create, when the chosen tool's adapter returns `Some(FolderFile)` | permission JSON (§5 of the contract) |

Nothing in the folder is written when a running main session is reused (C-23). Nothing is ever
deleted from the folder by the manager, except its own `*.tmp` files.

## 5. Tool choice (`main_session::choose_tool`)

```
choose_tool(default: Option<ToolId>, installed: &[ToolId]) -> Option<ToolId>
  = default.filter(|t| installed.contains(t)).or_else(|| installed.first().copied())
```

`installed` is in `SESSION_TOOLS` order (`src/adapters/mod.rs:136`). `None` means that no tool
is installed (C-5).

## 6. Launch decision (`main_session::plan_launch`)

Inputs: one `Liveness`, the loaded `Option<StoredMain>`, `settings.main_session`, the installed
tools, the default tool, and `now`.

| Setting | Liveness of `oxherd-main` | Installed tool | Result | Notice |
|---|---|---|---|---|
| off | `Alive` | any | `Off { live_notice: true }`: no row, nothing created | `main_live_while_off` (one) |
| off | `Ended` (dead pane) or absent | any | `Off { live_notice: false }` | none |
| on | host `Unknown` | any | `HostUnknown`: no row, no create this launch | only the existing host-query notice |
| on | `Alive` | record exists | `Reuse(record's tool)` | none |
| on | `Alive` | no record, some installed | `Reuse(choose_tool)`; record saved | none |
| on | `Alive` | no record, none installed | `NoTool`: no row; the session is left alone and not listed | the existing missing-tools notice (P-A5) |
| on | `Ended` (dead pane) | some installed | `Create { replace: true }` | none, unless the create fails |
| on | absent / `NoServer` | some installed | `Create { replace: false }` | none, unless the create fails |
| on | `Ended` or absent | none installed | `NoTool`: no row, nothing created | the existing missing-tools notice |

In every row, the main handle is excluded from Unassigned (MS-05).

## 7. State machine of the Main row

```
           launch: Create ─────────────┐
                                        ▼
 (no row) ──create ok──▶ Starting ──observe──▶ Working ⇄ Waiting ⇄ Idle
    ▲                       │                    │         │        │
    │                       └────────── pane dead / session gone ───┘
    │                                            ▼
 create failed at launch                       Exited
 (one notice, no row)                            │ Enter / double-click
                                                 ▼
                                        start_main(Restart)
                                        ok ──▶ Starting
                                        failed ──▶ Exited + one notice
```

- Reuse at launch enters `Starting` and moves on with the first observation.
- Nothing leaves `Exited` by itself. There is no automatic retry (C-24).
- Stop and Delete never change the state (C-13).
- Host lost (no server): the row goes to `Exited`. The existing host-lost notice covers it,
  because Main counts in `live_at_last_check`.

## 8. Control failure value

`ControlFailure::MainSession` → `"main_session"` (`src/activity/mod.rs`). It is written in the
`control_request` entry for `send` and `stop`, with outcome `failed`. No other activity entry
is written for the main session (C-30).

## 9. v14 → v15 migration

For a file with `found <= 14`, `insert_main_session_defaults(value)` runs:
- `settings.main_session` is set to `true` with `or_insert`;
- the top-level `main_session` is set to `null` with `or_insert`.

It runs after the existing chain (`insert_animation_default` for `found <= 13`). The file is not
rewritten on load. The first save writes `"version": 15`.
