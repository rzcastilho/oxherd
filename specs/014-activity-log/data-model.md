# Data Model: Local Activity Log

**Feature**: `specs/014-activity-log/spec.md` | **Date**: 2026-12-17

All types are in the new module `src/activity/`, except the time formatter in `src/clock.rs`. No
type is saved in `state.json`. The state format and its version are unchanged.

## 1. Log (file)

| Attribute | Value | Source |
|---|---|---|
| Location | `<state dir>/activity.log`. The state dir is `platform::state_dir_for`: `$XDG_STATE_HOME/oxherd` or `~/.local/state/oxherd` on Linux, and `~/Library/Application Support/oxherd` on macOS. | FR-015, A-3 |
| Mode | `0600`, set again before each entry when it differs | FR-016 |
| Layout | JSON Lines: one entry per line, each line ends with `\n` | FR-009, FR-011 |
| Size limit | `LogLimit`, 1,048,576 bytes by default. The file is at or below it after every write. | FR-013, A-1 |
| Trim target | `limit * 3 / 4`. For the default limit, that is 786,432 bytes including the new entry. | FR-013 |
| Temp file | `<state dir>/activity.log.tmp`, mode `0600`, used only by the trim | FR-013 |
| Writers | One, the running manager (single-instance guard) | A-5 |

**States of the file** that the writer handles:

| State found | Writer action |
|---|---|
| Absent | Created with mode `0600` |
| Present, mode other than `0600` | Set to `0600`, then append |
| Last byte is not `\n` (partial line) | `\n` written before the entry |
| `len + entry > limit`, including a file already over the limit | Trim, then the entry |
| Path cannot be opened or written (a directory, unwritable, disk full) | Entry dropped silently. The next entry tries again. |
| Holds bytes that are not UTF-8 or not JSON | Treated as ordinary lines |

## 2. Entry

`pub enum Entry`: one logged action. It is closed, and no variant can hold prompt text or agent
output (research R-03).

| Variant | `kind` | Fields (in written order after `time`, `kind`) |
|---|---|---|
| `SessionCreated { session: String, project: String, tool: ToolId }` | `session_created` | `session`, `project`, `tool` |
| `SessionStopped { session: String, project: Option<String> }` | `session_stopped` | `session`, `project`? |
| `SessionDeleted { session: String, project: Option<String>, workspace: Option<DeletedWorkspace> }` | `session_deleted` | `session`, `project`?, `workspace`?, `branch`?, `path`? |
| `WorkspaceCreated { session: String, project: String, branch: String, path: PathBuf }` | `workspace_created` | `session`, `project`, `branch`, `path` |
| `WorkspaceRemoved { session: String, project: String, branch: String, path: PathBuf }` | `workspace_removed` | `session`, `project`, `branch`, `path` |
| `PromptSent { session: String, project: String }` | `prompt_sent` | `session`, `project` |
| `StatusChanged { session: String, project: String, from: SessionStatus, to: SessionStatus }` | `status_changed` | `session`, `project`, `from`, `to` |
| `Failed { action: ErrorAction, subject: Subject, message: String }` | `error` | `action`, `session`?, `project`?, `branch`?, `path`?, `message` |
| `PromptFailed { session: String, project: String, reason: PromptFailure }` | `error` | `action` (always `send_prompt`), `session`, `project`, `reason` |

`?` marks a field left out when its value is `None`.

**Validation rules**:

- `session` is `Session.name`, or the displayed host name for an Unassigned session (R-14).
- `project` is `Project.name`. It is `None` only for an Unassigned session.
- `tool` is `ToolId::as_str()`: `claude` or `antigravity`.
- `from` and `to` are `SessionStatus::as_str()`: `starting`, `working`, `waiting`, `idle`, or
  `exited`. `from != to` always holds; equal values are never recorded (R-07).
- `branch` is `Workspace.branch`, which is `oxherd/<session>`. `path` is `Workspace.path`, written
  with `to_string_lossy`.
- `PromptSent` and `PromptFailed` have no field derived from the prompt: no text, no length, no
  hash (FR-006, A-10).

### DeletedWorkspace

| Field | Type | Rule |
|---|---|---|
| `outcome` | `WorkspaceOutcome` | `Removed`, `Kept`, or `PartlyRemoved` |
| `branch` | `String` | The workspace branch |
| `path` | `PathBuf` | The worktree folder |

`DeletedWorkspace` is present when the deleted session had a workspace that was not removed
already (`workspace.removed == false`), whatever the user chose. The branch and path are written
for all three outcomes (User Story 1, scenario 5).

### WorkspaceOutcome

| Variant | Written as | When |
|---|---|---|
| `Removed` | `removed` | The removal ran and `RemovalReport.remaining` is empty |
| `PartlyRemoved` | `partly_removed` | The removal ran and something remains |
| `Kept` | `kept` | The choice kept the workspace (`DeleteChoice::Keep` or `KeepUnchecked`) |

### Subject (error context)

| Field | Type |
|---|---|
| `session` | `Option<String>` |
| `project` | `Option<String>` |
| `branch` | `Option<String>` |
| `path` | `Option<PathBuf>` |

## 3. ErrorAction

| Variant | Written as | Failure |
|---|---|---|
| `CreateSession` | `create_session` | `start_session` returned an inline failure (tool, directory, host, or save) |
| `CreateWorkspace` | `create_workspace` | `WorkspaceGateway::create` failed (`StartError::Workspace`) |
| `RollbackWorkspace` | `rollback_workspace` | One part that a rollback could not remove |
| `StopSession` | `stop_session` | A user-requested stop failed: kill failed, kill not sent, or host query failed |
| `DeleteSession` | `delete_session` | A delete failed: kill failed, host query failed, or record save failed |
| `RemoveWorkspace` | `remove_workspace` | One part of a workspace removal that remains (folder or branch) |

`send_prompt` is not an `ErrorAction`. It is written only by `Entry::PromptFailed`, which has no
message field (FR-008).

**`message` rule** (R-08):

- For `CreateSession`, `CreateWorkspace`, `StopSession`, and `DeleteSession`, the message is the
  lines shown to the user, joined with `\n`.
- For `RemoveWorkspace` and `RollbackWorkspace`, the message is `Remaining::{Folder, Branch}.detail`
  verbatim. The `path` (folder) or `branch` (branch) is set in the subject.

## 4. PromptFailure

Each variant has a fixed reason text (research R-09):

| Variant | `reason` |
|---|---|
| `HostRefused` | `the session host refused the input` |
| `SessionGone` | `the session no longer exists` |
| `HostUnreachable` | `the session host could not be asked whether the session runs` |
| `Stopping` | `the session is being stopped` |
| `AlreadyHeld` | `a prompt is already held for the session` |
| `NotSaved` | `the prompt could not be saved` |

## 5. ActivityLog and implementations

```text
trait ActivityLog: Debug
    record(&mut self, at: SystemTime, entry: &Entry)   // never fails, never panics
```

| Type | Use | Behavior |
|---|---|---|
| `FileLog` | Production (built by `LaunchDeps.activity`) | Encodes the entry and appends it to `activity.log` (R-10). Trims when needed (R-11). Swallows every `io::Error`. |
| `MemoryLog` | Unit and rig tests | Shared `Rc<RefCell<Vec<(SystemTime, Entry)>>>`. `entries()` returns a copy. Public, like `FixedClock`, so integration tests can use it. |
| `NoActivityLog` | Test services that do not look at the log | Does nothing |

`FileLog` fields: `dir: PathBuf`, `limit: LogLimit`, `hook: Option<Box<dyn FnMut(WriteStep) -> io::Result<()>>>`.

Constructors:

- `FileLog::new(dir)`: the default limit.
- `FileLog::with_limit(dir, limit)`.
- `FileLog::with_hook(dir, limit, hook)`.

## 6. LogLimit

| Item | Value |
|---|---|
| `LogLimit::DEFAULT` | 1,048,576 bytes |
| `MIN_LIMIT` | 8,192 bytes. `LogLimit::new` raises smaller values to it. |
| `keep()` | `bytes * 3 / 4` |
| `MAX_ENTRY` (constant in `encode.rs`) | 4,096 bytes including `\n` |
| `TRUNCATION_MARK` | `…[truncated]` (14 bytes) |

## 7. Changes to existing types

| Type | Change |
|---|---|
| `ui::Services` | New field `activity: Box<dyn ActivityLog>` |
| `launch::LaunchDeps` | New field `activity: fn(&StateLocation) -> Box<dyn ActivityLog>`. The default is `file_activity_log`. |
| `ui::TickChanges` | New field `baseline: Vec<SessionId>`: the first changes after launch, which are not logged (R-07) |
| `App::apply_tick` | New parameter `baseline: &[SessionId]` |
| `clock` | New `pub fn format_rfc3339_millis(SystemTime) -> String` |

`SessionStatus`, `ToolId`, `Workspace`, `RemovalReport`, `RollbackReport`, `CreateError`, the
notices, and `SavedState` are unchanged.

## 8. Relationships

```text
Services ──owns──▶ Box<dyn ActivityLog> ◀──impl── FileLog ──writes──▶ <state dir>/activity.log
   │                                         └─── MemoryLog / NoActivityLog (tests)
   └──clock──▶ SystemTime ──format_rfc3339_millis──▶ "time"
App flows (src/ui/mod.rs) ──build──▶ Entry ──encode──▶ one JSON line ≤ 4,096 B
```
