# Research: Local Activity Log

**Feature**: `specs/014-activity-log/spec.md` | **Date**: 2026-12-17

The spec and its clarifications fix the file name, layout, limits, and privacy rules. This file
records the design decisions that the spec leaves to planning. Each decision gives what was
chosen, why, and the alternatives that were rejected. Decision ids are `R-01` to `R-14`.

The Technical Context of plan.md had no `NEEDS CLARIFICATION` item left after reading the
codebase. The open points were design choices, settled below.

---

## R-01 Module and ownership

**Decision**: A new top-level library module `src/activity/` with three files:

- `mod.rs`: the `Entry` type, the `ActivityLog` trait, `NoActivityLog`, and `MemoryLog`.
- `encode.rs`: one entry to one JSON line (field order, escaping, truncation).
- `file.rs`: `FileLog`, the production writer (append, mode, trim).

`src/lib.rs` declares `pub mod activity;`. The writer reuses `store::write_atomic`,
`store::no_hook`, and `store::WriteStep` for the trim rewrite.

**Rationale**:

- The log is a separate concern from saved state. It has its own format, its own failure policy
  (failures are swallowed, FR-018), and its own size bound. Putting it in `src/store/` would mix
  two failure policies in one module.
- Reusing `write_atomic` gives the trim the same crash safety as saved state (Constitution III,
  FR-013) with no new code path. That function also removes a leftover temp file, and the
  architecture guard `files_are_deleted_only_under_src_store_and_workspace_fs` allows
  deletion only there. The new module therefore never calls `remove_file`.

**Alternatives considered**:

- `src/store/activity.rs`: rejected because it mixes the swallowed-failure policy into the module
  whose failures must always reach the user.
- A logging crate (`log`, `tracing`, `tracing-appender`): rejected. Constitution VI requires every
  new crate to be justified, and `dependencies_are_exactly_the_planned_set` fixes the set. These
  crates add log levels and global state, which FR-021 forbids, and none gives the size bound,
  the 4,096-byte entry cut, or the `0600` rule.

## R-02 Recording interface and injection

**Decision**:

- `trait ActivityLog: Debug { fn record(&mut self, at: SystemTime, entry: &Entry); }`
- `record` returns nothing. A failure is handled inside the implementation and never reaches the
  caller (FR-018).
- `Services` gets the field `pub activity: Box<dyn ActivityLog>`.
- The time comes from the existing `Services.clock`, read by the caller. A helper
  `App::record(services, entry)` reads `services.clock.now()` and calls `record`.
- `LaunchDeps` gets `pub activity: fn(&StateLocation) -> Box<dyn ActivityLog>`. The default is
  `file_activity_log`, which builds `FileLog::new(location.dir.clone())`. This follows the
  existing `sink: fn(&StateLocation) -> Box<dyn StateSink>` pattern.

**Rationale**:

- The return type `()` makes FR-018 hold by construction: no call site can turn a log failure into
  a notice, a different result, or a panic.
- The time is a parameter, so the workspace-created entry can carry the time the workspace was
  made even though it is written after the session record commits (R-06).
- The injected `Clock` already exists (`src/clock.rs`, `FixedClock`), so tests control the time.

**Alternatives considered**:

- `record(..) -> io::Result<()>` with the result dropped at each call site: rejected. Every call
  site would have to remember to drop it, and a review would have to check each one.
- A global or thread-local logger: rejected. It breaks test isolation (Constitution II) and adds
  hidden state.

## R-03 Entry type: privacy by construction

**Decision**: `Entry` is a closed enum. Each variant holds only the fields its kind allows
(data-model.md §2):

- No variant holds a `PromptText`, a screen, a preview, or a `String` taken from agent output.
- A failed prompt delivery is the separate variant `Entry::PromptFailed`. It holds a
  `PromptFailure` reason enum, whose text is a fixed `&'static str`. It has no message field.
- Status fields hold `SessionStatus`, and the tool field holds `ToolId`. They are written through
  `as_str()`.

A new architecture guard `activity_never_names_prompt_or_screen_types` checks that production code
under `src/activity/` never names `PromptText`, `Screen`, `Preview`, or `HostFailure`.

**Rationale**:

- FR-006, FR-007, and FR-008 become type facts rather than conventions. Code that tried to log a
  prompt or the underlying message of a prompt-delivery failure would not compile.
- The clarification rejects searching messages for prompt text. The type split is the
  conservative alternative it asks for.

**Alternatives considered**:

- A generic `Entry { kind, fields: Vec<(String, String)> }`: rejected. Any string could reach the
  file, and privacy would depend on every caller.
- Filtering the prompt out of messages: rejected by the spec (a partial echo cannot be caught).

## R-04 JSON encoding

**Decision**: `src/activity/encode.rs` has its own small encoder. It does not use
`serde_json::to_string`.

- Each entry becomes an ordered list of `(name, value)` string pairs. The order is `time`, `kind`,
  then the fields of that kind in the order of contracts/activity-log-format.md §3. Absent optional
  fields are left out.
- Strings are escaped by these rules:
  - `"` becomes `\"` and `\` becomes `\\`;
  - U+0008, U+000C, U+000A, U+000D, and U+0009 become `\b`, `\f`, `\n`, `\r`, and `\t`;
  - every other character below U+0020, and U+007F, U+0080 to U+009F, U+2028, and U+2029, become
    `\u` followed by 4 lower-case hex digits;
  - every other character is written as UTF-8.
- Paths are written with `Path::to_string_lossy()`. Every project path is valid UTF-8
  (`Project.path` doc), and a non-UTF-8 byte in a worktree path becomes U+FFFD.
- Tests parse every encoded line back with `serde_json::from_str::<serde_json::Value>` (already a
  dependency) and compare the values. The encoder is therefore checked against a real JSON parser.

**Rationale**:

- `serde_json` escapes only `"`, `\`, and characters below U+0020. FR-011 also requires U+007F,
  U+0080 to U+009F, U+2028, and U+2029. A custom `serde_json::ser::Formatter` could do it, but
  the fixed field order with optional fields and the truncation loop (R-05) need control of every
  byte anyway.
- The encoder is about 60 lines, pure, and fully tested by tables.

**Alternatives considered**:

- `#[derive(Serialize)]` with a custom `Formatter`: rejected. Truncation would have to encode,
  measure, mutate, and encode again through serde, and the field order would depend on struct
  declaration order across variants.

## R-05 Truncation to 4,096 bytes

**Decision**:

- `MAX_ENTRY = 4096` bytes, including the trailing `\n`.
- The mark is `…[truncated]` (U+2026 followed by `[truncated]`; 14 bytes in UTF-8).
- Steps:
  1. Encode the entry. If the line is at most `MAX_ENTRY` bytes, it is done.
  2. Otherwise take the cuttable fields: every field except `time` and `kind`. Order them by
     encoded value length, longest first. On a tie, the field that comes later in the entry goes
     first.
  3. For the first field, compute the excess, which is the line length minus `MAX_ENTRY`. Keep
     the longest prefix of the raw value that ends at a UTF-8 character boundary and whose encoded
     length plus the encoded mark is at most the encoded value length minus the excess. Append the
     mark.
  4. If even the empty prefix plus the mark does not fit, the value becomes the mark alone. Then
     continue with the next field.
- Fields are cut at the raw (unescaped) character level, so an escape sequence is never split and
  the line stays valid JSON.

**Rationale**:

- This follows the clarification ("longest string value cut first … then the next longest").
- Length is measured encoded, because the encoded bytes count toward 4,096.
- `time` (24 bytes) plus `kind` plus the field names stay well under 4,096, so the loop always
  ends with a line that fits.

**Alternatives considered**:

- Cutting the whole line at byte 4,095: rejected, because the line would not be valid JSON
  (FR-012).
- Dropping fields: rejected, because the required fields of a kind must stay present.

## R-06 Where entries are recorded (hook points)

**Decision**: Every entry is recorded from `src/ui/mod.rs`, at the points listed in
contracts/activity-log-recording.md §2. These are the only places where the manager performs the
logged actions. The main choices:

- **Session created**: in `App::start_agent`, after the save of the new record succeeded or
  committed. When the session has a workspace, `workspace_created` is written first, with the time
  read when `WorkspaceGateway::create` returned. Then `session_created` is written. A workspace
  that is rolled back after a failed start gets no `workspace_created` entry (FR-003).
- **Workspace left in place** (`agent_may_run`, the agent may still use the folder): the workspace
  exists on disk with no record. It gets `workspace_created` and then the `create_session` error,
  so the log explains the leftover folder. This is the case Story 1 exists for.
- **Session stopped**: written when a user-requested stop finishes. That is
  `advance_stops` reaching `StopStep::Ended` with `StopThen::MarkExited`, or `stop_confirmed`
  finding the agent already ended. A stop that fails writes an `error` entry instead, so the log
  never claims a stop that did not happen.
- **Session deleted**: in `App::finish_delete`, after the record removal committed and after the
  workspace removal ran. The entry order is `session_deleted`, then `workspace_removed`, then one
  `error` per remaining part. Each entry carries the time of its own step.
- **Automatic workspace removal** (`remove_untouched_workspaces`, feature 004 FR-012):
  `workspace_removed`, then one `error` per remaining part. There is no `session_deleted`, because
  the session stays as Exited.
- **Prompt sent**: `confirm_quick_prompt` on `Ok`, and `apply_tick` on each delivered held or
  initial prompt (the initial prompt is a held prompt from the start, feature 007).
- **Status changed**: `apply_tick`, the single point where displayed statuses are applied (R-07).
  `finish_delete` also shows a status when its save fails, and writes the entry there.

**Rationale**:

- Recording after the commit keeps the log equal to what happened. A save that did not commit
  leaves no record, and its failure is logged as an error instead.
- All hook points are in one file and in the flows the existing tests already drive with the
  scripted host and the fake git runner. Each hook point gets a rig test with `MemoryLog`.

**Alternatives considered**:

- Recording inside the gateways (`WorkspaceGateway`, `SessionGateway`): rejected. A gateway does
  not know the session name, the project name, or whether the create is later rolled back.
- Logging `session_stopped` when the hang-up is sent: rejected, because a stop that then fails
  would show as done.

## R-07 Status changes and the relaunch baseline

**Decision**:

- `apply_tick(changes, removed, liveness, services)` gains one parameter,
  `baseline: &[SessionId]`.
- For each `(id, status, _)` in `changes`, it reads the stored value displayed before the change.
  If the value differs and `id` is not in `baseline`, it writes `status_changed` with `from` and
  `to` (the `SessionStatus::as_str` values).
- `App::observe` fills `TickChanges.baseline` with the ids whose change is the first after launch.
  These are the ids where `at_launch && next.change.is_some()`, the same condition that already
  ends the launch rule (`found_at_launch`, feature 009).
- `poll_host` passes `seen.baseline`, and `mark_ended` passes `&[]`.
- A change that only moves the low-confidence mark (`Working` to `Working ?`) has the same stored
  value and is not logged.
- `Starting` at creation is the first displayed status of a new session, so it is not a change
  (FR-004). `Starting` to `Working` is a change.

**Rationale**:

- This writes exactly one entry per displayed change, after the existing hold (A-6). A refresh
  with no change writes nothing (FR-019), because `changes` is empty then.
- The first classification of a session found alive at launch corrects a possibly stale saved
  status. It is the "first seen after a relaunch" case that FR-004 excludes.
- An agent that ends after the relaunch, before its first classification, becomes Exited through
  `ended_by`. That is a real event, so it is logged. Only the observation-based first change is
  part of the baseline.

**Alternatives considered**:

- Diffing the whole session list before and after each tick: rejected. It cannot tell a relaunch
  correction from a change, and it would also catch statuses set by launch reconciliation.
- Logging in `App::observe`: rejected. It misses the Exited changes from `ended_by`, `mark_exited`,
  and `after_attach`.

## R-08 Errors: scope, message, and once per occurrence

**Decision**:

- The error entries are the failures listed in A-7, with the actions in data-model.md §3
  (`create_session`, `create_workspace`, `rollback_workspace`, `stop_session`, `delete_session`,
  `remove_workspace`, `send_prompt`).
- **`message`** is the text the manager showed the user for that failure (the notice or inline
  lines), joined with `\n`. These lines already contain the underlying git, tmux, or OS text
  verbatim (`with_detail_lines`, `with_os_lines`, `remaining_detail_lines`).
- **Per-part errors** (`remove_workspace` and `rollback_workspace`, one for each `Remaining`) hold
  the part's `path` or `branch` and its `detail`, exactly as git or the OS gave it. A failed
  branch deletion therefore shows git's message alone (FR-005, SC-004).
- Not logged:
  - name validation and the session limit (input refused before any action);
  - the save-status notice (`raise_save_status_failed`);
  - the host-query and screen-capture notices raised by the poll;
  - the host-lost notice.
  These are conditions, not failures of a logged action (A-7).
- A host query that fails inside a user's stop or delete (`AgentState::Unknown`) is logged as
  `stop_session` or `delete_session`, because that action failed.
- **Once per occurrence**: every error in scope comes from one user action or one tick event,
  except a failed held-prompt delivery, which is retried at every observation. That one is logged
  only when `held_failures.insert(id)` returns `true`, which is the existing rule that already
  shows its notice once (FR-005).

**Rationale**:

- The user's lines are the existing, tested text. Reusing them adds no new message, contains the
  underlying text unchanged, and the existing test `no_message_contains_prompt_text` already
  proves they hold no prompt text.
- The per-part entries satisfy the clarification on partial removal, and they give the plain git
  message that SC-004 asks for.

**Alternatives considered**:

- Threading raw `detail` strings out of `StartError`: rejected. It is a large refactor of
  existing error types for no gain, because the lines already contain the detail verbatim.

## R-09 Prompt-failure reasons

**Decision**: `PromptFailure` has these variants, each with a fixed text:

| Variant | Raised when | Text |
|---|---|---|
| `HostRefused` | `send_text` returned `Err` (Quick, held, or initial) | `the session host refused the input` |
| `SessionGone` | the target is Exited, vanished, or its pane ended | `the session no longer exists` |
| `HostUnreachable` | the liveness query failed in `check_prompt_target` | `the session host could not be asked whether the session runs` |
| `Stopping` | a Stop or Delete of the target is under way | `the session is being stopped` |
| `AlreadyHeld` | a second prompt for a Starting session | `a prompt is already held for the session` |
| `NotSaved` | the save that holds a prompt did not commit | `the prompt could not be saved` |

**Rationale**: These cover every branch of `confirm_quick_prompt`, `check_prompt_target`,
`hold_quick_prompt`, and `apply_tick` that shows a prompt failure. The underlying message is never
written (FR-008).

**Alternatives considered**: A single "prompt could not be sent" reason. It was rejected because
FR-008 asks for a reason that names the kind of failure.

## R-10 File writer: append path

**Decision**: `FileLog::record` does the following for each entry:

1. Encode the line (R-04, R-05).
2. Open `dir/activity.log` with `read + append + create` and `mode(0o600)`.
3. Run `fstat` on the open file. If `mode & 0o777 != 0o600`, call `set_permissions(0o600)` on the
   open file (FR-016). This catches a pre-existing file with wider permissions, and a file created
   under an unusual umask.
4. If the length is greater than 0, read the last byte with `FileExt::read_at`. If it is not
   `\n`, prefix the line with `\n` (FR-014).
5. If `length + prefix + line > limit`, trim (R-11). Otherwise write the prefix and the line in
   one `write_all` to the `O_APPEND` file.
6. The file is closed when the handle drops. There is no in-process buffer and no fsync per append
   (clarification).

Any `io::Error` in these steps ends this entry silently. The next entry starts again at step 2,
so a deleted file is created again and a failed write is retried (FR-018).

**Rationale**:

- Opening the file for each entry costs a few syscalls per entry. It handles a file that was
  deleted, replaced, or made unwritable while the manager runs, with no state to repair.
- Entries are rare: user actions and status changes only, at most 10 sessions.
- `O_APPEND` with one `write_all` keeps an entry contiguous. The single-instance guard means there
  is one writer (A-5).

**Alternatives considered**:

- Keeping the file open: rejected. A deleted file would swallow entries into an unlinked inode
  until restart.
- `BufWriter`: rejected by the clarification (no in-process buffer).

## R-11 File writer: trim

**Decision**:

- `keep = limit * 3 / 4`. For the default limit of 1,048,576 bytes, that is 786,432 bytes.
- Budget for old lines: `keep - line.len()`, minus 1 when the kept tail does not end with `\n`.
- Read only the last `min(len, budget)` bytes of the file with `read_at`. If the read did not
  start at offset 0 and the byte before it is not `\n`, drop the bytes up to and including the
  first `\n`. A cut line is never kept.
- The new content is the kept tail, then the separator `\n` if needed, then the line. It is
  written with `write_atomic(dir, "activity.log", bytes, hook)`: the temp file
  `activity.log.tmp` gets mode `0600`, then fsync, rename, and a directory fsync.
- The work is byte-level only. A line that is not UTF-8, not JSON, or a partial line from an
  interrupted write is an ordinary line (Edge Cases).
- `FileLog::with_hook(dir, limit, hook)` passes a `WriteStep` hook to `write_atomic`, as
  `FileSink::with_hook` does, so tests can stop a trim after any step.

**Rationale**:

- Memory stays bounded by `keep`, even when a much larger file exists already (FR-014,
  User Story 4 scenario 3).
- After the trim, the file is at most `keep`, which is below the limit. After an append that does
  not trim, the file is at most `limit` by the check in R-10 step 5. So the file is at or below
  the limit after every write (FR-013, SC-003).
- Trimming to 75% rewrites the file about once per 256 KiB of entries, not on every append.

**Alternatives considered**:

- Reading the whole file: rejected, because memory would grow with a hand-made large file.
- Truncating in place: rejected, because it is not crash-safe (Constitution III).

## R-12 Size limit and test injection

**Decision**:

- `pub struct LogLimit(u64)` with `LogLimit::DEFAULT = 1_048_576`.
- `LogLimit::new(bytes)` raises any value below `MIN_LIMIT = 8_192` to 8,192. It never panics.
- `FileLog::new(dir)` uses the default. `FileLog::with_limit(dir, limit)` is the injection point
  for tests.

**Rationale**: With 8,192 as the minimum, `keep` is at least 6,144, which is more than
`MAX_ENTRY`. So the newest entry always fits after a trim (A-2). Tests use 8,192 or 16,384 bytes,
so writing ten times the limit (SC-003) takes a few hundred entries.

**Alternatives considered**: Returning `Option` from `new`. It was rejected because it adds a
failure path for a constant.

## R-13 Time format

**Decision**: `clock::format_rfc3339_millis(SystemTime) -> String` returns
`YYYY-MM-DDTHH:MM:SS.mmmZ` in UTC. It reuses the existing `civil_from_days`, so there is no new
date code. A time before the epoch is written as the epoch, as `format_utc_timestamp` already does.

**Rationale**: This is FR-009, and it is consistent with the existing UTC formatting.

**Alternatives considered**: A date crate (`time`, `chrono`). It was rejected under
Constitution VI.

## R-14 Unassigned sessions

**Decision**:

- A Stop or Delete of an Unassigned session (feature 008: a tmux session in the private namespace
  with no record) writes `session_stopped` or `session_deleted`. The `session` value is the
  displayed host name, and there is no `project` field.
- A kill that fails writes an `error` entry with the action and no project.
- Unassigned rows get no `status_changed` entries. Their status is liveness only (Working or
  Exited), not a classified displayed status of a session in a project.

**Rationale**:

- FR-001 requires deletions to be logged "whatever flow triggered them". An Unassigned session has
  no project, so the project field of FR-002 cannot apply, and leaving it out is the honest record.
- The convention for missing data is omission, as with the `workspace` field.

**Alternatives considered**:

- Not logging Unassigned sessions: rejected, because a vanished tmux session is exactly what
  Story 1 diagnoses.
- `"project": null`: rejected, to keep one convention for absent fields.

---

## Out of autonomous scope

- No human-only work is needed. macOS runs the same tests in the CI matrix
  (`.github/workflows/ci.yml`, `macos-latest`). The macOS log location is already covered by the
  `state_dir_for` unit tests in `src/platform.rs`.
