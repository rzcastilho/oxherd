# Feature Specification: Local Activity Log

**Feature Branch**: `feature/014-activity-log`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/005-observability/001-activity-log.md (id 001, activity-log). Use SPECIFY_FEATURE_DIRECTORY=specs/014-activity-log. Use GIT_BRANCH_NAME=feature/014-activity-log — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

Resolved by the clarify reviewer. "Derived" items cite a source; "Default" items are assumed conventional choices, recorded under the constitution's rule to settle ambiguity with an explicit, conservative assumption (Constitution I). The requirement text below is aligned with each item.

- Q: Which time zone and precision do entry times use? → A (Default): UTC, written as RFC 3339 with millisecond precision and a `Z` suffix, for example `2026-12-16T23:54:08.123Z`. UTC is the only zone that cannot shift with daylight saving, and the codebase already formats times in UTC (`src/clock.rs`). The time comes from the injected `Clock`. When two entries have the same time, their order in the file is the order of the actions (FR-009, FR-010).
- Q: What is the file name and the entry layout? → A (Default): The file is `activity.log` in the per-user state directory. Each entry is one JSON object on one line (JSON Lines), with the fields in a fixed order: `time`, `kind`, then the fields of that kind. JSON Lines is a conventional log layout, readable with `grep` and `less`, it quotes names with spaces or quotes so they read back unambiguously, and it needs no new crate (`serde_json` is already a dependency, Constitution VI). The `kind` values are `session_created`, `session_stopped`, `session_deleted`, `workspace_created`, `workspace_removed`, `prompt_sent`, `status_changed`, and `error` (FR-015, Key Entities).
- Q: Do entries other than session entries carry the project? → A (Default): Yes. Every entry about a session carries the `project` field, including workspace, prompt, status-change, and error entries. The Edge Cases section requires that two sessions with the same name in different projects can be told apart, and that is only true if every entry carries the project (FR-002 to FR-006).
- Q: How are Unassigned sessions (feature 008: a session in the manager's private namespace with no record and no project) logged? → A (Derived from plan A-P6, research R-14): A user-requested Stop or Delete of an Unassigned session is logged as `session_stopped` or `session_deleted`, and a failed one as an `error` entry, because FR-001 requires every deletion whatever flow triggered it. These entries have no `project` field, because the session has no project, and the `session` field holds the displayed name. Unassigned rows show only whether the session runs, not a classified status, so they get no `status_changed` entry (FR-002, FR-004, FR-005).
- Q: What does "session stopped" cover? → A (Default): Only a stop the user asks for. A session that exits on its own is recorded as a status change to Exited, not as a stop (FR-002, FR-004).
- Q: Which triggers produce session-deleted and workspace-removed entries? → A (Default): Every session deletion and every workspace removal the manager performs, whatever started it (a delete from the list or any other existing flow that removes a session or its workspace). A workspace rolled back during a failed creation gets no workspace-created entry. It gets an error entry for the failed creation, and one error entry for each part the rollback could not remove (FR-001, FR-003, FR-005).
- Q: What does the log record when a workspace removal is partial (for example the folder is removed and git refuses to delete the branch)? → A (Derived from `src/workspace/remove.rs`, `RemovalReport.remaining`): One `workspace_removed` entry for the removal, then one `error` entry for each part that remains (folder or branch), holding the path or branch name and the git or OS message for that part as the existing code reports it. The session-deleted entry states the workspace as `removed`, `kept` (the user chose to keep it), or `partly_removed` (a part remains) (FR-002, FR-003, FR-005).
- Q: How is prompt text kept out of an error entry whose underlying message may echo the prompt? → A (Default, conservative): Searching a message for the prompt text cannot catch a partial echo, so it is not used. A failed prompt delivery (Quick prompt, initial prompt, or held prompt) is logged as an `error` entry with `action` `send_prompt`, the session and project, and a fixed reason that says what kind of failure it was (for example "the session host refused the input" or "the session no longer exists"). The underlying message of a prompt-delivery failure is never written. Prompts are delivered through the tmux paste buffer on standard input (`src/session_host/send.rs`), not on a command line, so no other failure path carries the prompt text. This is the conservative option of Constitution I and satisfies Constitution VI ("Logs … MUST NOT contain prompt text") (FR-005, FR-008).
- Q: Which status labels are logged, and is the first status of a new session a change? → A (Default): The `from` and `to` fields hold the stored value of the displayed status (`starting`, `working`, `waiting`, `idle`, `exited`), the same words saved state uses (`SessionStatus::as_str` in `src/sessions/mod.rs`). The first status displayed for a newly created session, or for a session first seen after a relaunch, has no earlier status and is not a change; the session-created entry covers a new session (FR-004, A-6).
- Q: Is an error that persists across refreshes logged on every refresh? → A (Default): No. Error entries follow the same rule as status changes: an error is logged when the manager reports it. A condition that the manager shows continuously across refreshes is logged once when it is first reported, and again only after it cleared and came back. This keeps FR-019 true when nothing new happens (FR-005, FR-019).
- Q: How are control characters escaped? → A (Default): By the JSON string rules (`\n`, `\r`, `\t`, and `\uXXXX` for other characters below U+0020), plus `\uXXXX` for U+007F, U+0080 to U+009F, U+2028, and U+2029. No raw character in these ranges ever appears in the file (FR-011).
- Q: How is an over-long entry cut? → A (Default): An entry, including its line break, is at most 4,096 bytes. When it would be longer, the longest string value is cut first, at a UTF-8 character boundary, and ends with the mark `…[truncated]`; the next longest value follows if needed. `time` and `kind` are never cut. The entry stays valid JSON (FR-012, A-2).
- Q: How much does trimming remove, and how is the file rewritten? → A (Default): When an append would take the file above the 1 MiB limit, the manager keeps the newest whole lines that fit in 75% of the limit (786,432 bytes) including the new entry, and discards all older lines. Trimming to a lower mark means the file is rewritten once per about 256 KiB of entries, not on every write. The trimmed file is written atomically (temporary file in the same directory with owner-only permissions, fsync, rename), as saved state is (Constitution III), so an interrupted trim leaves the previous log readable (FR-013, FR-014).
- Q: What happens to a partial last line left by an interrupted write? → A (Default): Before appending, if the file does not end with a line break, the manager writes a line break first, so the new entry starts on its own line and is never joined to the partial one. The partial line is then an ordinary line that trimming discards, oldest first, like any other line (Edge Cases, FR-013).
- Q: What does "readable and writable only by the owning user" mean on disk? → A (Default): File mode `0600`, on Linux and macOS. A file with any other mode is set to `0600` before the next entry is written (FR-016).
- Q: Is an entry buffered in memory before it reaches the file? → A (Default): No. Each entry is written to the file when the action is logged, with no in-process buffer that a crash could lose. There is no fsync for each append; only the trimming rewrite is synced (FR-009, FR-020).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find out afterward which sessions and workspaces the manager touched (Priority: P1)

A developer notices a leftover branch, or a session that vanished, and wants to know what the manager did. They open the activity log and read, in time order, which sessions the manager created, stopped, and deleted, and which workspaces it created and removed, with the branch names and folder paths involved. They can tell which action produced the leftover without guessing.

**Why this priority**: This is the feature. Without a record of the manager's own actions, surprising behavior such as a leftover branch cannot be diagnosed after the fact.

**Independent Test**: With a fake session host and a temporary git repository, create an isolated session "fix-login", stop it, and delete it. Read the log file and assert one entry per action, in order, each with a time, the session name, and (for the workspace entries) the branch `oxherd/fix-login` and the worktree path.

**Acceptance Scenarios**:

1. **Given** a registered project, **When** the user creates an isolated session "fix-login", **Then** the log records the session creation (name, project, tool) and the workspace creation with the branch `oxherd/fix-login` and the worktree path.
2. **Given** a session in the project directory with no isolated workspace, **When** the user creates it, **Then** the log records the session creation and no workspace entry.
3. **Given** a running session, **When** the user stops it, **Then** the log records the stop with the session name.
4. **Given** a session with an isolated workspace, **When** the user deletes it and the workspace is removed, **Then** the log records the session deletion and the workspace removal with the branch name and path.
5. **Given** a session with an isolated workspace that holds unmerged work, **When** the user deletes it and chooses to keep the workspace, **Then** the log records the session deletion and states that the workspace was kept, with the branch name and path.
6. **Given** any entry, **When** the developer reads the log, **Then** the entry carries the time at which the action happened, so entries can be placed against other events on the machine.

---

### User Story 2 - Trust that the log never holds prompts or agent output (Priority: P1)

A developer sends a quick prompt such as "deploy with token abc", spawns a session with an initial prompt, and lets agents print code, paths, and secrets in their output. They need to know none of that ends up in a file on disk. The log records that a prompt was sent to a session, and nothing about its text, and it never records anything an agent printed.

**Why this priority**: A log that leaks a pasted token or an agent's output breaks the product's privacy promise. It is as important as the log itself, and it must hold from the first entry.

**Independent Test**: Send a quick prompt, an initial prompt, and a held prompt, each containing a unique marker string, to sessions whose scripted screens also contain unique marker strings. Fail a prompt delivery with a fake host whose error message echoes the prompt. Assert that no marker string appears anywhere in the log file, and that the log has an entry saying a prompt was sent to the session.

**Acceptance Scenarios**:

1. **Given** a running session, **When** the user quick-prompts "deploy with token abc", **Then** the log records that a prompt was sent to that session, and the text "deploy with token abc", and any part of it, is not in the log.
2. **Given** the user spawns a session with an initial prompt, **When** the prompt is sent to the session, **Then** the log records that a prompt was sent and not its text.
3. **Given** a session whose screen shows agent output, **When** its status changes, **Then** the status entry holds the session name and the two statuses only, and no screen content.
4. **Given** sending a prompt fails and the underlying error message contains the prompt text, **When** the error is logged, **Then** the entry says the prompt could not be sent, with a fixed reason naming the kind of failure, and neither the underlying message nor any part of the prompt text is in the entry (FR-008).

---

### User Story 3 - See status changes and errors in the order they happened (Priority: P2)

A developer missed a bell, or a session seemed stuck on Working. They read the log and see each status change the manager displayed, with the session name and the old and new status, and each error the manager hit, with the underlying message. When a branch deletion failed, the entry holds the message git gave, so they know why the branch is still there.

**Why this priority**: This answers the two diagnostic questions the feature exists for (the missed bell, the leftover branch). It builds on the entries of Story 1, so it follows them.

**Independent Test**: With scripted screens, drive a session Working, Waiting, Idle, and Exited, and assert one entry per displayed change with the right names and statuses. With a temporary git repository where deleting the branch fails, delete the session and assert an error entry holding git's message. Assert a refresh with no change writes no entry.

**Acceptance Scenarios**:

1. **Given** a session shows Working, **When** it is displayed as Waiting, **Then** the log records the change with the session name, the old status Working, and the new status Waiting.
2. **Given** a session shows Idle, **When** the manager refreshes and nothing changed, **Then** nothing is written to the log.
3. **Given** the user deletes an isolated session and git refuses to delete its branch, **When** the failure is reported, **Then** the log records an error entry that names the action and holds git's message as git gave it.
4. **Given** any other failed action the manager reports to the user, as A-7 defines it (for example a session that could not be created), **When** it happens, **Then** the log records an error entry with the action and the underlying message.
5. **Given** several sessions change status at the same moment, **When** the changes are displayed, **Then** the log has one entry per session, each with its own session name and statuses.

---

### User Story 4 - Keep disk use bounded without maintenance (Priority: P2)

A developer runs the manager for months. They never rotate, prune, or clean up the log, and it never fills their disk. When the log reaches its size limit, the oldest entries are discarded and the newest are kept.

**Why this priority**: An unbounded log on a long-running personal tool is a slow failure the user finds too late. The bound is required, but it matters only once the entries of Stories 1 to 3 exist.

**Independent Test**: With a small injected size limit, write many times the limit's worth of entries. After every write assert the file is at or below the limit, the newest entry is present, the oldest entries are gone, and the file holds only whole entries.

**Acceptance Scenarios**:

1. **Given** the log is just under its size limit, **When** a new entry would take it over the limit, **Then** the oldest entries are discarded so that the newest entries, including the new one, fit in 75% of the limit, and the file stays at or below the limit.
2. **Given** entries were dropped, **When** the developer reads the log, **Then** the remaining entries are the newest ones, in order, and each is complete.
3. **Given** a log file larger than the limit already exists (for example after the limit was lowered), **When** the manager next writes an entry, **Then** the file is brought to or below the limit.

---

### User Story 5 - Keep the log local, private, and in the usual place (Priority: P2)

A developer on Linux or macOS expects the log beside the manager's other saved files, in the conventional per-user location of their platform. Other users on the machine cannot read it, and nothing about it leaves the machine.

**Why this priority**: The log holds session names, branch names, and folder paths. That is mildly sensitive, and the product promises local-only, owner-only storage.

**Independent Test**: Run the manager's logging against a temporary per-user directory. Assert the log file sits in that directory with owner-only permissions, that a pre-existing file with wider permissions is tightened, and that the process opens no network connection while logging.

**Acceptance Scenarios**:

1. **Given** no log exists, **When** the first entry is written, **Then** the log file is created in the manager's per-user state directory for the platform, readable and writable by the owning user only.
2. **Given** a log file exists with permissions that let other users read it, **When** the manager next writes, **Then** the permissions are narrowed to the owning user only.
3. **Given** the manager runs and logs, **When** its network activity is observed, **Then** it opens no listener and sends nothing off the machine.

---

### Edge Cases

- **Log cannot be written** (disk full, directory unwritable, file removed while the manager runs): the action being logged still completes exactly as it would otherwise, the manager does not crash or show a failure for the log, and the next entry tries again. A failure to write the log is not itself written to the log.
- **Log file deleted while the manager runs**: the next entry creates it again.
- **Interrupted write** (crash or kill mid-entry): the log may end in one partial entry. The manager never fails to start or write because of it. The next append starts on a new line (FR-014), and trimming discards the partial line, oldest first, like any other line, never keeping half of it at the cut point. An interrupted trim leaves the previous log readable (FR-013).
- **Multi-line or very long underlying messages** (git often returns several lines): the message is kept as one entry, with line breaks and control characters written as JSON escapes, so one action is always one line and no text can forge a second entry. A message that would make the entry longer than 4,096 bytes is cut and ends with `…[truncated]` (FR-012).
- **Names with spaces, quotes, or unusual characters** (session, project, branch): written so the entry stays one line and the name can be read back unambiguously.
- **Two sessions with the same name in different projects**: entries carry the project name too, so the sessions can be told apart.
- **A flood of entries** (many sessions changing status, repeated errors): each is one entry, and the size bound still holds; older entries are discarded as usual.
- **Log exists but holds text this version cannot read** (written by another build, or hand-edited): the manager never fails because of it. Trimming treats it as ordinary lines, oldest first.
- **Prompt delivery held for later** (the session is not ready yet): the log records the prompt as sent when it is delivered, not when it was typed, and never records its text.
- **Manager is closed**: nothing is written while it is closed. The log records only what the manager itself did.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The manager MUST write a log entry for each of these actions, at the time it happens: session created, session stopped, session deleted, workspace created, workspace removed, prompt sent to a session, status change displayed for a session, and error reported. Session deletion and workspace removal are logged whatever flow triggered them.
- **FR-002**: Every entry about a session MUST hold the session name and its project. The only exception is an Unassigned session, which has no project: its entries leave the `project` field out. A `session_created` entry MUST also hold its tool. A `session_stopped` entry is written only for a stop the user asked for; a session that exits on its own is a status change to `exited`. A `session_deleted` entry for a session with an isolated workspace MUST hold a `workspace` field with the value `removed`, `kept` (the user chose to keep it), or `partly_removed` (a folder or branch remains); for a session with no isolated workspace the field is absent.
- **FR-003**: A `workspace_created` or `workspace_removed` entry MUST hold the session name, the project, the branch name, and the worktree path. For an isolated session "fix-login" the branch is `oxherd/fix-login`. A workspace rolled back during a failed creation gets no `workspace_created` entry. When a removal leaves a folder or branch behind, the `workspace_removed` entry is followed by one `error` entry for each part that remains.
- **FR-004**: A `status_changed` entry MUST hold the session name, the project, the old status, and the new status, as the stored values `starting`, `working`, `waiting`, `idle`, or `exited`. It MUST be written once for each change the manager displays for a session in a project. An Unassigned row shows only whether its session runs, not a classified status, so it gets no `status_changed` entry. It MUST NOT be written when a refresh finds the displayed status unchanged, nor for the first status displayed for a session that has no earlier displayed status (a new session, or a session first seen after a relaunch).
- **FR-005**: An `error` entry MUST hold the action that failed, the session and project (and the branch name or path when the failure concerns one), and the underlying message of the failure, kept as the underlying component gave it except as FR-008, FR-011, and FR-012 require. A failure to delete a branch MUST record git's message. A failure the manager shows continuously across refreshes MUST be logged once when it is first reported, and again only after it cleared and was reported again.
- **FR-006**: A `prompt_sent` entry MUST say that a prompt was sent to the named session in its project, and MUST NOT hold the prompt text, a part of it, or any value derived from its content (no length, no hash). This holds for a Quick prompt, an initial prompt, and a held prompt; a held prompt is logged when it is delivered, not when it was typed.
- **FR-007**: The log MUST NOT contain agent output, terminal screen content, or preview text in any entry.
- **FR-008**: The log MUST NOT contain prompt text in any entry, including inside the underlying message of an error. A failed prompt delivery (Quick, initial, or held) MUST be logged as an `error` entry with action `send_prompt`, the session, the project, and a fixed reason that names the kind of failure (for example that the session host refused the input, or that the session no longer exists). The underlying message of a prompt-delivery failure MUST NOT be written, in whole or in part.
- **FR-009**: Every entry MUST carry the time of the action, in UTC, as RFC 3339 with millisecond precision and a `Z` suffix (for example `2026-12-16T23:54:08.123Z`), taken from the injected clock. Every entry MUST be one self-contained line, readable with ordinary text tools. Each entry is written to the file when the action is logged, with no in-process buffer.
- **FR-010**: Entries MUST be written in the order the actions happened. When two entries carry the same time, their order in the file is the order of the actions.
- **FR-011**: Every entry MUST be one JSON object on one line, with the fields `time`, `kind`, then the fields of that kind, in a fixed order. Line breaks and other control characters in any logged value MUST be written as JSON escapes (`\n`, `\r`, `\t`, `\uXXXX`), including U+007F, U+0080 to U+009F, U+2028, and U+2029, so one entry is always one line and no logged value can create a second entry.
- **FR-012**: An entry, including its line break, MUST NOT exceed 4,096 bytes. When it would, the longest string value MUST be cut first, at a UTF-8 character boundary, and end with the mark `…[truncated]`, then the next longest if needed, until the entry fits. `time` and `kind` are never cut, and the entry stays valid JSON.
- **FR-013**: The log MUST be size-bounded. After every write the file MUST be at or below the size limit. When a new entry would take the file over the limit, the manager MUST discard the oldest lines, whole lines only, keeping the newest lines that fit in 75% of the limit including the one just written. The trimmed file MUST be written atomically (temporary file in the same directory with owner-only permissions, fsync, rename), so an interrupted trim leaves the previous log readable.
- **FR-014**: A log file already above the limit when the manager starts writing MUST be brought to or below the limit at the next write, by the same trimming as FR-013. Before an append, if the file does not end with a line break, the manager MUST write a line break first, so a partial line left by an interrupted write is never joined to the new entry.
- **FR-015**: The log MUST be the file `activity.log` in the manager's per-user state directory, which is the conventional per-user location for the platform, on both Linux and macOS. Its name and format are the same on both platforms.
- **FR-016**: The log file MUST have mode `0600` (readable and writable only by the owning user). When the file exists with any other mode, the manager MUST set it to `0600` before the next entry is written.
- **FR-017**: The log MUST NOT be sent off the machine. Writing the log MUST NOT open a network listener or any network connection, and the manager MUST have no telemetry.
- **FR-018**: Failing to write the log MUST NOT stop, delay, change, or fail the action being logged, MUST NOT crash the manager, and MUST NOT be reported as an error to the user. The next entry MUST attempt to write again.
- **FR-019**: The manager MUST NOT write to the log when nothing happened: an idle manager with no actions and no status changes writes no entries.
- **FR-020**: Logging MUST NOT change the behavior of any existing function: statuses, the bell, prompt delivery, workspace safety checks, and saved state behave exactly as before, and the existing performance budgets still hold.
- **FR-021**: This feature MUST NOT add a log viewer inside the manager, a log-level or verbosity setting, log export, or remote reporting.

### Key Entities

- **Log**: The single local file of entries for the current user on the current machine. It has a size limit, owner-only access, and holds the newest entries that fit.
- **Entry**: One line holding one JSON object that describes one action: `time` (UTC, RFC 3339, milliseconds), `kind`, and the fields for that kind. It is complete on its own, at most 4,096 bytes, and ends at the line break.
- **Entry kinds** (`kind` value: fields):
  - `session_created`: session, project, tool.
  - `session_stopped`: session, project.
  - `session_deleted`: session, project, workspace (`removed`, `kept`, or `partly_removed`; absent with no isolated workspace).
  - `workspace_created`: session, project, branch, path.
  - `workspace_removed`: session, project, branch, path.
  - `prompt_sent`: session, project. No text, length, or hash.
  - `status_changed`: session, project, from, to.
  - `error`: action, the session and project (and branch or path) it concerned when there is one, and the underlying message, except for `send_prompt`, which holds a fixed reason instead of the message.
- **Size limit**: The upper bound on the log file's size in bytes, which the file never exceeds after a write.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a scripted run that creates (isolated and not isolated), stops, and deletes sessions and changes their statuses, 100% of the actions of FR-001 have an entry with every field their kind requires, in the order they happened.
- **SC-002**: Across scripted runs that send Quick prompts, initial prompts, and held prompts, and that show agent screens, containing unique marker strings, 0 marker strings appear anywhere in the log file, including after a failed prompt delivery whose error echoes the prompt.
- **SC-003**: After writing at least ten times the size limit in entries, the file is at or below the limit after every single write, the most recent entry is always present, and 100% of the lines are whole entries.
- **SC-004**: When a branch deletion fails, the developer finds git's message in the log without running anything else; the entry names the action and holds the message in 100% of such failures.
- **SC-005**: The log file has owner-only access in 100% of runs, including when a file with wider permissions existed before, and no network connection or listener is opened by the manager's logging.
- **SC-006**: With the log directory unwritable, 100% of the session and workspace actions give the same result as with a writable one, and the manager does not exit or show an error because of the log.
- **SC-007**: An idle manager (no actions, no status changes) writes 0 entries over a run of any length, and all existing automated performance checks still pass.
- **SC-008**: A developer can answer "what did the manager do to session X, and when" by reading the log with an ordinary text viewer, because every entry is one line holding its time, kind, and session name.

## Assumptions

- **A-1 (size limit)**: The log's size limit is 1 MiB (1,048,576 bytes), a conservative default that holds many thousands of entries. It is a fixed constant of the product in this slice, not a setting. Tests inject a smaller limit. *(Source: the macro-spec requires a size-bounded log without naming a size; a user setting is out of scope by FR-021.)*
- **A-2 (entry limit)**: The per-entry maximum length is 4,096 bytes including the line break, so one entry can never exceed the size limit and trimming always has whole entries to discard.
- **A-3 (location and name)**: The log is the file `activity.log` in the per-user state directory that feature 001 created (`src/platform.rs`): on Linux `$XDG_STATE_HOME/oxherd` or `~/.local/state/oxherd`, on macOS `~/Library/Application Support/oxherd`. That directory already has owner-only access. The entry layout is JSON Lines (FR-011).
- **A-4 (single file)**: The log is one file. Bounding by dropping the oldest entries rules out keeping rotated archives, since archives would raise disk use above one bound.
- **A-5 (one writer)**: The existing single-instance guard means only one manager writes the log at a time, so no cross-process locking is needed.
- **A-6 (what "displayed" means for status)**: A status-change entry is written for the status the list displays, after the existing holding time, not for each raw reading. A change seen only after a relaunch, with no earlier status known for that session, is not logged as a change.
- **A-7 (errors in scope)**: "Errors" means the failures the manager reports to the user or handles as a failed action (creating, stopping, or deleting a session; creating or removing a workspace, including parts a rollback could not remove; sending a prompt, logged with a fixed reason per FR-008; deleting a branch). Internal conditions that are not failures are not logged. Refused input and warnings about conditions are not failed actions and are not logged, even when shown to the user: a refused session name, the session limit, a failure to save statuses, a failed host query or screen capture during a refresh, and a lost session host (plan A-P5). A failure shown continuously is logged once per occurrence (FR-005).
- **A-8 (not logged)**: Manager start and exit, key presses, project registration changes, and settings changes are not logged. They are not in the source and are not needed to diagnose the two named cases. Adding them later is a separate feature.
- **A-9 (sensitive names)**: Session, project, and branch names and folder paths are user-chosen labels, not prompt text or agent output, so they are logged. The developer owns the machine and the file is owner-only.
- **A-10 (no prompt-derived values)**: Because even a length or a hash of a prompt reveals something about it, none is recorded. "A prompt was sent" is the whole record.
- **A-11 (diagnostic view)**: A diagnostic command that reports the log's location is the next feature (observability 002) and is out of scope here. There is no in-manager viewer; the developer reads the file directly.
- **A-12 (verification)**: Every requirement is verified by automated tests against a fake session host, temporary git repositories, and a temporary per-user directory, with an injected clock and an injected size limit. No real agent tool and no network are needed.
- **A-13 (dependencies)**: Requires the existing features of this repository (001 to 013) for sessions, workspaces, status, and prompts; the log is added to those existing actions without changing them.
