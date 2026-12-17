# Contract: Recording Interface and Hook Points

This is the internal contract between the manager's flows (`src/ui/mod.rs`) and the log module
(`src/activity/`). Types are in [data-model.md](../data-model.md), and the line format is in
[activity-log-format.md](./activity-log-format.md).

## 1. Interface

```rust
// src/activity/mod.rs
pub trait ActivityLog: Debug {
    /// Records `entry` at `at`. Never fails and never panics; a write failure is dropped and the
    /// next call tries again (FR-018).
    fn record(&mut self, at: SystemTime, entry: &Entry);
}

// src/ui/mod.rs
pub struct Services {
    // … existing fields …
    /// Where the manager's own actions are written (feature 014). Never fails.
    pub activity: Box<dyn ActivityLog>,
}

// src/launch.rs
pub struct LaunchDeps {
    // … existing fields …
    /// Builds the activity log over the state directory.
    pub activity: fn(&StateLocation) -> Box<dyn ActivityLog>,
}
// Default: file_activity_log(location) = Box::new(FileLog::new(location.dir.clone()))
```

The rules:

- R1: Only `src/ui/mod.rs` calls `record`. `src/activity/` never calls a gateway, and gateways
  never call `record`.
- R2: `time` is `services.clock.now()` read at the step the entry describes (R-06).
- R3: An entry is recorded only after its action took effect. That is after the save committed,
  or after the gateway answered. A failed step records its `error` entry instead.
- R4: Production code under `src/activity/` never names `PromptText`, `Screen`, `Preview`, or
  `HostFailure` (architecture guard).
- R5: Recording never changes a notice, a status, a saved state, a selection, or a mode (FR-020).

## 2. Hook points

All hook points are in `src/ui/mod.rs`. "Lines" means the notice or inline lines that the same
branch already shows, joined with `\n`.

### Session create (`confirm_session`, `start_session`, `start_agent`)

| # | Branch | Entries, in order |
|---|---|---|
| C1 | `start_agent` save `Ok` or committed, no workspace | `session_created` |
| C2 | Same, with a workspace | `workspace_created` (time when `create` returned), then `session_created` |
| C3 | `start_session` `Err(Inline)`, no workspace (tool missing, directory missing or inconclusive, query, host, or save failure) | `error` `create_session`, message = lines |
| C4 | `start_agent` failed with a workspace, rollback ran | `error` `create_session` (lines with the rollback outcome), then one `error` `rollback_workspace` per `rollback.remaining` |
| C5 | `start_agent` failed with a workspace and `agent_may_run` (workspace left in place) | `workspace_created`, then `error` `create_session` |
| C6 | `StartError::Workspace(error)` | `error` `create_workspace`, message = `CreateFailure::lines()`, then one `error` `rollback_workspace` per `error.rollback.remaining` |
| — | Name refused, or session limit reached | nothing (input refused before any action) |

### Stop (`stop_confirmed`, `advance_stops`)

| # | Branch | Entries |
|---|---|---|
| S1 | `stop_confirmed`: the agent already ended | `session_stopped`, then `status_changed` to `exited` through `apply_tick` when the displayed value changes |
| S2 | `advance_stops`: `StopStep::Ended` with `StopThen::MarkExited` | `session_stopped`. The Exited change follows through `apply_tick`. |
| S3 | `stop_confirmed`: the hang-up could not be sent | `error` `stop_session`, message = kill-failed lines |
| S4 | `advance_stops`: `SendKill` error or `Failed`, with `then == MarkExited` | `error` `stop_session`, message = kill-failed lines |
| S5 | `stop_confirmed`: `AgentState::Unknown` with a failed query | `error` `stop_session`, message = host-query lines |
| — | Session already Exited, or already stopping | nothing |

### Delete (`delete_confirmed`, `advance_stops`, `finish_delete`)

| # | Branch | Entries, in order |
|---|---|---|
| D1 | `finish_delete`: the record save succeeded, no tracked workspace | `session_deleted` without `workspace` |
| D2 | Same, workspace removed, `remaining` empty | `session_deleted` `workspace=removed`, then `workspace_removed` |
| D3 | Same, removal left parts | `session_deleted` `workspace=partly_removed`, then `workspace_removed`, then one `error` `remove_workspace` per `Remaining` (folder: `path` and detail; branch: `branch` and git's detail) |
| D4 | Same, the choice keeps the workspace (`Keep`, `KeepUnchecked`) | `session_deleted` `workspace=kept` with `branch` and `path` |
| D5 | `finish_delete`: the record save failed | `error` `delete_session`, message = delete-failed lines, then `status_changed` to `exited` if the displayed value changed |
| D6 | `delete_confirmed`: hang-up error; `advance_stops`: kill failure with `then == Delete` | `error` `delete_session`, message = kill-failed lines |
| D7 | `delete_confirmed`: `AgentState::Unknown` with a failed query | `error` `delete_session`, message = host-query lines |
| — | The question was asked again (`exceeds`, project went missing) | nothing (nothing was removed) |

### Automatic workspace removal (`remove_untouched_workspaces`)

| # | Branch | Entries |
|---|---|---|
| W1 | Removal ran, nothing remains | `workspace_removed` |
| W2 | Removal ran, parts remain | `workspace_removed`, then one `error` `remove_workspace` per `Remaining` |

### Unassigned sessions (`end_unassigned`, `advance_unassigned_stops`, `finish_unassigned`)

| # | Branch | Entries (no `project`) |
|---|---|---|
| U1 | `finish_unassigned` with `MarkExited` | `session_stopped` |
| U2 | `finish_unassigned` with `Delete` | `session_deleted` |
| U3 | Kill failure, or hang-up not sent | `error` `stop_session` or `delete_session` (by `then`), message = kill-failed lines |
| U4 | `end_unassigned`: `AgentState::Unknown` with a failed query | `error` `stop_session` or `delete_session`, message = host-query lines |

### Prompts (`confirm_quick_prompt`, `check_prompt_target`, `hold_quick_prompt`, `apply_tick`)

| # | Branch | Entry |
|---|---|---|
| P1 | Quick prompt `send_text` `Ok` | `prompt_sent` |
| P2 | Quick prompt `send_text` `Err` | `error` `send_prompt` `HostRefused` |
| P3 | `check_prompt_target`: stopping | `error` `send_prompt` `Stopping` |
| P4 | `check_prompt_target`: vanished, Exited, ended, or state unknown | `error` `send_prompt` `SessionGone` |
| P5 | `check_prompt_target`: liveness query failed | `error` `send_prompt` `HostUnreachable` |
| P6 | `hold_quick_prompt`: already held | `error` `send_prompt` `AlreadyHeld` |
| P7 | `hold_quick_prompt`: save not committed | `error` `send_prompt` `NotSaved` |
| P8 | `apply_tick`: held or initial prompt delivered `Ok` | `prompt_sent` |
| P9 | `apply_tick`: delivery `Err` and `held_failures.insert(id)` is `true` | `error` `send_prompt` `HostRefused` (once per occurrence) |
| — | Empty Quick prompt, prompt held (`prompt_held`), held prompt discarded by Stop or Delete | nothing |

### Status (`apply_tick`, `finish_delete`)

| # | Branch | Entry |
|---|---|---|
| T1 | `apply_tick`: each `(id, to)` in `changes` where the displayed stored value before was `from != to`, and `id ∉ baseline` | `status_changed` |
| T2 | `apply_tick`: `id ∈ baseline` (first change after launch) | nothing |
| T3 | `changes` empty (a refresh with no change) | nothing |
| T4 | Low-confidence mark only (`Working` and `Working ?` have the same stored value) | nothing |

Entries in T1 are written in `changes` order, before the save and before prompt delivery in the
same tick. The changes were displayed when the observation decided them, and the entries follow
the action order (FR-010).

## 3. Test doubles

| Double | Where | Use |
|---|---|---|
| `MemoryLog` | `src/activity/mod.rs` (public) | Rig tests in `src/ui/mod.rs` read `entries()` and assert kinds, fields, and order |
| `NoActivityLog` | `src/activity/mod.rs` (public) | Default in `ui::testing` service builders, `tests/budgets.rs`, and the `src/launch.rs` test deps |
| `FileLog::with_limit` and `FileLog::with_hook` | `src/activity/file.rs` | Size bound and interrupted-trim tests |
