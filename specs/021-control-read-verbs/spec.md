# Feature Specification: Control Interface — List Sessions and Read Output

**Feature Branch**: `feature/021-control-read-verbs`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/006-control-interface/001-control-read-verbs.md (id 001, control-read-verbs). Use SPECIFY_FEATURE_DIRECTORY=specs/021-control-read-verbs. Use GIT_BRANCH_NAME=feature/021-control-read-verbs — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-17 (clarify reviewer)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional choice recorded as an assumption (Constitution I). The requirements below are aligned with these items.

- **C-1 Control folder** [derived: main-session.md §1]: the control folder is `~/.oxherd/control/`, with the subfolders `requests/` and `responses/`. Folders are mode `0700` and files mode `0600`. The manager creates the folders at start when they are missing and sets the modes again when they are wrong. Both sides write each file atomically (temp file, fsync, rename; reuse `src/store/atomic.rs`). Each side reads only completed `<id>.json` names and ignores temp names.
- **C-2 Request id** [default]: each request has a unique id built from the client process id, the time, and a counter or random part. The id contains only `[A-Za-z0-9-]`. A file in `requests/` whose name is not `<valid id>.json` gets no answer: the manager deletes it and adds one failed activity-log entry (verb `unknown`).
- **C-3 Standard output and standard error** [derived: A-1, User Story 2]: on success, the command writes exactly one JSON document and a newline to standard output and exits with 0. On failure, standard output stays empty, one human-readable message goes to standard error, and the command exits with 1. Usage text goes to standard error with exit code 1. SC-008 applies to successful answers.
- **C-4 List document** [default; the plan finalizes the exact contract under `contracts/`]: top level `{"version": 1, "projects": [...], "unassigned": [...]}`.
  - Project entry: `{"name", "path", "missing", "sessions": [...]}`, in the order the main screen shows.
  - Session entry: `{"name", "project", "tool", "status", "status_seconds", "location"}`.
  - `status` is one of `starting`, `working`, `waiting`, `idle`, `exited`.
  - `status_seconds` is whole seconds in that status, from the injected clock, the same value the main screen uses. It is `null` when the time the status began is unknown.
  - `location` is `{"kind": "directory", "path": ...}` or `{"kind": "workspace", "branch": ..., "path": ...}`.
  - Unassigned entry: `name` is the exact host handle; `project`, `tool`, and `location` are `null`; `status` is `working` or `exited`.
  - Field names are snake_case. `version` lets later waves add fields without breaking callers.
- **C-5 Output document** [default]: `{"version": 1, "session": "<project>/<name>", "status": ..., "source": "screen" | "final", "lines": [...]}`. For an Unassigned session, `session` is its handle. `lines` holds the rows as plain text without escape sequences: the visible screen for a session that is not Exited, the final output for an Exited one.
- **C-6 Session naming** [derived: breakdown open question (`<project>/<session>`) and code facts: session names hold only ASCII letters, digits, and `-`, are unique per project ignoring letter case, and never contain `/`; project display names may contain `/` and are not unique]:
  - An argument without `/` is a bare session name. It matches every session of that name in any project, ignoring ASCII case, and an Unassigned session whose handle equals the argument.
  - An argument with `/` is split at the last `/`. The part after it is the session name (ignoring ASCII case). The part before it matches a project whose display name equals it ignoring case, or whose directory path equals it.
  - Exactly one match: that session is used. More than one match: exit 1, and the error lists every candidate as `<project>/<session>` with its project directory. No match: exit 1, and the error quotes the argument as given.
- **C-7 Exited session without output** [default]: when the session host no longer holds the final output of an Exited session, the command exits with 1 and says the final output of `<session>` is no longer available and nothing was changed.
- **C-8 Unreadable screen** [default]: when the visible screen of a session that is not Exited cannot be read, the command exits with 1 and says the screen of `<session>` could not be read and nothing was changed. The manager does not retry.
- **C-9 Large output** [default]: the answer carries the full text the session host returns; the host's own history limit bounds it. No truncation is added. The document is always valid JSON.
- **C-10 Stale requests** [default, extends FR-019]: on every scan, the manager deletes request files older than the expiry (A-6) without answering them and without a log entry, because no command waits for them.
- **C-11 Timeout race** [default]: when the command reaches its timeout, it deletes its request. If its answer is already present, it uses the answer and exits with 0. An answer that arrives later and is never collected is removed by the expiry.
- **C-12 Malformed request** [default]: a request is malformed when the file is larger than 64 KiB, is not UTF-8, is not a JSON object, lacks `verb`, or lacks `session` for `output`. The manager reads at most 64 KiB of any request. It answers with the error "malformed request", adds one failed activity-log entry with verb `unknown`, and never panics (Constitution VII). A well-formed request with an unknown verb gets an error answer that names the verb.
- **C-13 Manager states that answer** [derived: main-session.md §1 "the attached loop ticks too"; default for overlays]: the manager answers in every state where its tick runs: the main screen, any overlay or dialog (help, settings, diagnostics, confirmations), and while the user is attached. The two-second budget is measured with the injected clock from the moment the request file is complete. Pending requests are answered oldest first.
- **C-14 No-manager detection** [derived: main-session.md §1, FR-011]: the command detects "the manager is not running" only through the ten-second timeout. It does not read the single-instance guard, saved state, or the session host, and it takes no lock.
- **C-15 Other arguments** [derived: breakdown "Any other argument prints a short usage text and exits with 1"]: `--help`, `-h`, `--version`, and every other argument not listed in FR-009 print the usage text to standard error and exit with 1.
- **C-16 Activity-log entry** [derived: breakdown + `src/activity/`]: one new entry kind, "control request". It holds the verb (`list`, `output`, or `unknown`), the session argument when one was given, and the outcome (`ok`, or `failed` with a fixed short reason). It never holds screen text, output, or the raw request body.
- **C-17 Privacy exception** [derived: Constitution VI and Governance]: the `output` answer is the only place oxherd writes agent output. The answer file is owner-only, and the command deletes it right after reading it; uncollected answers expire (A-6). The plan MUST record this exception in Complexity Tracking.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A script lists every project and session (Priority: P1)

A developer, a script, or an agent running in a shell wants to know what the sessions are doing without opening the interactive screen. They run `oxherd ctl list` and read one machine-readable document on standard output. It holds every project and every session: the session name, its project, its tool, its status (Starting, Working, Waiting, Idle, or Exited), how long it has had that status, and where it runs (the project directory, or the branch of its isolated workspace). The command exits with 0 and changes nothing.

**Why this priority**: This is the first step toward an agent that manages the other agents, and the base of the whole control interface. Without a way to ask "what is going on", no other control verb is useful.

**Independent Test**: With a fake session host holding two sessions, one Working and one Waiting, run the manager and `oxherd ctl list`. Assert the document holds both with those statuses, the exit code is 0, and a snapshot of saved state taken before and after is identical.

**Acceptance Scenarios**:

1. **Given** two sessions, one Working and one Waiting, **When** `oxherd ctl list` runs, **Then** both sessions are printed with those statuses and the command exits with 0.
2. **Given** a session in an isolated workspace and a session in the project directory, **When** `oxherd ctl list` runs, **Then** each entry states where its session runs: the branch for the first, the project directory for the second.
3. **Given** a registered project with no sessions, **When** `oxherd ctl list` runs, **Then** the project appears with an empty session list and the command exits with 0.
4. **Given** a session that has been Waiting for 90 seconds, **When** `oxherd ctl list` runs, **Then** the entry states how long it has had that status, matching the time the main screen shows.
5. **Given** any state, **When** `oxherd ctl list` runs, **Then** no session starts, stops, or receives input, and saved state is unchanged.

---

### User Story 2 - A script reads what a session shows on screen (Priority: P1)

The developer or agent wants to see what one session is showing now. They run `oxherd ctl output <session>`. For a live session, they get the visible screen. For an Exited session, they get its final output. The answer is one machine-readable document on standard output, the command exits with 0, and nothing changes. If the name matches no session, the command names the unknown session on standard error and exits with 1.

**Why this priority**: Listing says a session is Waiting; reading the output says what it waits for. Together the two verbs let a caller decide what to do next.

**Independent Test**: With a fake session host that returns scripted screen text for a live session and a recorded final output for an Exited one, run `oxherd ctl output` against each. Assert the document carries that text and the exit code is 0. Run it with a name that matches nothing and assert the name appears in the error and the exit code is 1.

**Acceptance Scenarios**:

1. **Given** a live session showing known text, **When** `oxherd ctl output <session>` runs, **Then** the document holds that visible screen and the command exits with 0.
2. **Given** an Exited session whose final output the session host still holds, **When** `oxherd ctl output <session>` runs, **Then** the document holds that final output with `"source": "final"` and the command exits with 0.
3. **Given** no session matches the name, **When** `oxherd ctl output <session>` runs, **Then** the error names the unknown session and the command exits with 1.
4. **Given** two projects that each hold a session called "fix-login", **When** `oxherd ctl output fix-login` runs, **Then** the command exits with 1 and the error lists `<project>/fix-login` with the project directory for both; running it with `<project>/fix-login` answers with that one session. If the two projects also share a display name, `<project directory>/fix-login` answers with that one session (C-6).
5. **Given** a session that is not Exited and whose screen cannot be read at that moment, **When** `oxherd ctl output <session>` runs, **Then** the command says the screen could not be read and exits with 1 (C-8).
6. **Given** an Exited session whose final output the session host no longer holds, **When** `oxherd ctl output <session>` runs, **Then** the command says the final output is no longer available and exits with 1 (C-7).

---

### User Story 3 - The manager answers while the user is attached (Priority: P1)

The user is attached to a session, and an agent in that session runs `oxherd ctl list`. The answer must arrive while the user is still attached, as when the main screen is shown. The user does not detach first.

**Why this priority**: The main use of the control interface is an agent running inside a session and asking about its siblings. If the answer waits until the user detaches, that agent is stuck.

**Independent Test**: With the manager in the attached state and an injected clock, submit a list request and assert the answer is written within two seconds of simulated time, and the user stays attached.

**Acceptance Scenarios**:

1. **Given** the user is attached to a session, **When** `oxherd ctl list` runs inside it, **Then** the answer arrives within two seconds.
2. **Given** the main screen is shown, or an overlay or dialog is open on it (C-13), **When** `oxherd ctl list` or `oxherd ctl output` runs, **Then** the answer arrives within two seconds.
3. **Given** the user is attached, **When** a request is answered, **Then** the user stays attached and their keystrokes and the session screen are unaffected.

---

### User Story 4 - A clear failure when no manager is running (Priority: P2)

A script runs `oxherd ctl list` while the manager is not running. The command must not hang. Within about ten seconds it prints "the manager is not running" and exits with 1, so the script can decide to start the manager or give up.

**Why this priority**: The control interface depends on a running manager. A caller that cannot tell "not running" from "slow" cannot be automated.

**Independent Test**: With no manager and an injected clock, run `oxherd ctl list`. Assert the message is printed once the timeout of simulated time passes, the exit code is 1, and no request file is left behind.

**Acceptance Scenarios**:

1. **Given** no manager runs, **When** `oxherd ctl list` runs, **Then** the command prints "the manager is not running" within about ten seconds and exits with 1.
2. **Given** no manager runs, **When** the command gives up, **Then** it removes the request it wrote, so a manager that starts later does not answer a request nobody waits for.
3. **Given** the manager starts while the command is waiting, **When** the manager reads the request, **Then** the command receives the answer and exits with 0.

---

### User Story 5 - Arguments are handled on purpose (Priority: P2)

`oxherd` with no arguments opens the manager, exactly as today. Today the manager ignores its arguments; this feature deliberately changes that rule. `oxherd ctl` followed by `list` or `output` is the control interface. Any other argument prints a short usage text and exits with 1, and does not open the manager.

**Why this priority**: A mistyped verb must not silently open a full-screen interface inside a script. The usage text tells the caller what is valid.

**Independent Test**: Run the executable with no arguments, with `ctl list`, with `ctl output`, with `ctl` alone, with an unknown verb, and with an unrelated argument. Assert which of them opens the manager, which print usage, and each exit code.

**Acceptance Scenarios**:

1. **Given** no arguments, **When** `oxherd` runs, **Then** it opens the manager as before.
2. **Given** an unknown verb or any other argument, **When** `oxherd` runs, **Then** it prints a short usage text, exits with 1, and does not open the manager.
3. **Given** `oxherd ctl` with no verb, or `oxherd ctl output` with no session name, **When** the command runs, **Then** it prints the usage text and exits with 1.
4. **Given** `oxherd ctl list` with an extra argument, **When** the command runs, **Then** it prints the usage text and exits with 1.

---

### User Story 6 - A malformed request does not hurt the manager (Priority: P2)

Something other than the command writes a file into the manager's request folder: a truncated file, text that is not a request, a verb the manager does not know. The manager answers with an error and keeps running. The user's sessions and the main screen are not affected.

**Why this priority**: The manager outlives its clients and is the only holder of saved state. A bad file must never be able to stop it.

**Independent Test**: Place a malformed request file in the request folder of a running manager. Assert an error answer is written for it, the manager still answers a valid request afterward, and saved state is unchanged.

**Acceptance Scenarios**:

1. **Given** a request file that is not valid, **When** the manager reads it, **Then** it writes an answer that states the request is malformed and keeps running.
2. **Given** a request that names a verb the manager does not know, **When** the manager reads it, **Then** it answers with an error naming the verb and keeps running.
3. **Given** a malformed request, **When** the manager answers, **Then** the sessions, saved state, and main screen are unchanged.

---

### User Story 7 - Every answered request is recorded in the activity log (Priority: P3)

The developer later wants to know that an agent or script asked about their sessions. Each request the manager answers adds one entry to the activity log. The entry says which verb was asked and for which session. It never holds the answer: no screen text, no output.

**Why this priority**: The log is how the user audits what the manager did and what asked it to. It matters, but the verbs deliver value without it.

**Independent Test**: Answer one list request, one output request, and one failed output request. Assert the log gained exactly three entries, in order, each with the verb, and that no entry holds screen text.

**Acceptance Scenarios**:

1. **Given** a list request, **When** the manager answers it, **Then** the activity log gains one entry that records the verb.
2. **Given** an output request, **When** the manager answers it, **Then** the log gains one entry with the verb and the session, and no screen text.
3. **Given** a request that fails (unknown session or malformed), **When** the manager answers with an error, **Then** the log gains one entry for it, marked as failed.

---

### Edge Cases

- Two projects hold a session of the same name: the full name is `<project>/<session>`. A bare name works only when it is unambiguous; otherwise the command exits with 1 and lists the candidates.
- Two projects share a display name: `<project>/<session>` may still match more than one session; the error lists each candidate with its project directory, and `<project directory>/<session>` names exactly one (C-6).
- A request file nobody answered is older than the expiry (A-6): the manager deletes it without answering and without a log entry (C-10).
- A session exits between `ctl list` and `ctl output`: the output verb returns the final output if one exists, or an error that says so.
- Several commands run at once: each gets its own answer, and no command reads another's answer.
- A command is killed while waiting: its request or answer file is left behind. The manager removes request and answer files that nobody collected after a fixed expiry, so the folder does not grow.
- The manager crashes after reading a request and before answering: the command times out as in User Story 4. Nothing else is affected.
- A request or answer file written by another user: the control folder and its files are readable and writable only by the owning user, so no other user can read or plant them.
- A very large screen or final output: the answer carries the full text the session host returns, and the document stays valid JSON (C-9).
- A session the manager found but has no project (Unassigned): it appears in the `unassigned` list with `project`, `tool`, and `location` set to null and status `working` or `exited`, and can be read by its exact host handle (C-4, C-6).
- Screen text or session names with quotes, line breaks, control characters, or non-ASCII characters: the document stays valid and the text reads back identically.
- Standard output is closed or a pipe breaks: the command exits with 1 and the manager is unaffected.

## Requirements *(mandatory)*

### Functional Requirements

**Command line**

- **FR-001**: `oxherd` with no arguments MUST open the manager exactly as before this feature.
- **FR-002**: `oxherd ctl list` MUST print every project and every session in one machine-readable document on standard output, and exit with 0 on success.
- **FR-003**: Each session entry in the list MUST carry its name, its project, its tool, its status (Starting, Working, Waiting, Idle, or Exited), how long it has had that status, and where it runs (the project directory, or the branch of its isolated workspace). The list document follows C-4; the time in status is whole seconds and is null when unknown. Unassigned sessions appear in a separate `unassigned` list. The output document follows C-5.
- **FR-004**: A project with no sessions MUST still appear in the list, with an empty session list.
- **FR-005**: `oxherd ctl output <session>` MUST print the visible screen of a live session, or the final output of an Exited session, in one machine-readable document on standard output, and exit with 0 on success.
- **FR-006**: A session MUST be named as in C-6. An argument without `/` is a bare session name, or the exact handle of an Unassigned session. An argument with `/` is split at the last `/` into a project part and a session name. The project part matches a project display name (ignoring case) or a project directory path. Session names compare ignoring ASCII case. The command MUST use the session only when exactly one matches. When more than one matches, the command MUST exit with 1 and list every candidate as `<project>/<session>` with its project directory.
- **FR-007**: When the name matches no session, `oxherd ctl output` MUST name the unknown session in its error message and exit with 1.
- **FR-008**: Every failure MUST exit with 1 and print a message that says what happened and what was left unchanged; a successful command MUST exit with 0.
- **FR-009**: Any other argument, `oxherd ctl` with a missing or unknown verb, a missing session name, or an extra argument MUST print a short usage text and exit with 1, and MUST NOT open the manager. This includes `--help`, `-h`, and `--version` (C-15).
- **FR-010**: Neither verb MUST change anything: no session started, stopped, deleted, or sent input; no change to saved state, workspaces, or projects.

**Manager and control channel**

- **FR-011**: The manager MUST remain the only process that reads or writes saved state and the only one that talks to the session host. The `ctl` command MUST only hand a request to the running manager and wait for the answer.
- **FR-012**: Requests and answers MUST travel as files in `~/.oxherd/control/requests/` and `~/.oxherd/control/responses/`. Folders MUST be mode `0700` and files mode `0600`. Every request and answer file MUST be written atomically (temp file, fsync, rename), and only completed `<id>.json` files are read (C-1, C-2).
- **FR-013**: The feature MUST NOT open a network service or a socket, and MUST NOT add a dependency.
- **FR-014**: The manager MUST answer requests while the main screen is shown and also while the user is attached to a session.
- **FR-015**: While the user is attached, an answer MUST arrive within two seconds of the request.
- **FR-016**: When no manager answers, the command MUST print "the manager is not running" within about ten seconds and exit with 1. It MUST remove its own request before it exits. If its answer is present when the timeout is reached, the command MUST use that answer instead (C-11).
- **FR-017**: When a request file is malformed, or names an unknown verb, the manager MUST write an answer that states the error and MUST keep running with sessions and saved state unchanged. A request is malformed when it is larger than 64 KiB, not UTF-8, not a JSON object, lacks `verb`, or lacks `session` for `output`. The manager MUST read at most 64 KiB of any request (C-12).
- **FR-018**: The manager MUST answer each request exactly once, and each command MUST read only its own answer.
- **FR-019**: The manager MUST remove request and answer files that were answered but not collected after a fixed expiry (A-6), so the control folder does not grow without limit. It MUST also delete unanswered request files older than the expiry, without answering them and without a log entry (C-10).
- **FR-020**: Each answered request MUST add exactly one entry to the activity log, which records the verb (`list`, `output`, or `unknown` for a malformed request), the session argument when one was given, and whether the request succeeded. The entry MUST NOT hold screen text, session output, prompt text, or the raw request body (C-16).
- **FR-021**: The feature MUST work on Linux and macOS.
- **FR-022**: On success the command MUST write exactly one JSON document and a newline to standard output. On failure, standard output MUST stay empty and one message MUST go to standard error. Usage text MUST go to standard error (C-3).
- **FR-023**: The `ctl` command MUST NOT read saved state, take the single-instance guard or any lock, or call the session host; it detects a missing manager only through the timeout of FR-016 (C-14).
- **FR-024**: The command MUST delete the answer file right after reading it (C-17).

### Key Entities

- **Request**: One ask from a command to the manager. Holds an identifier, the verb (`list` or `output`), and for `output` the session name. Lives as a file until answered.
- **Answer**: The manager's reply to one request. Holds the same identifier, whether the request succeeded, and the payload (the list document, the screen text, or an error message). Lives as a file until the command collects it.
- **Session entry (in the list)**: Name, project, tool, status, time in that status (`status_seconds`, nullable), and where it runs (`location`: directory, or workspace branch and path). Mirrors what the main screen shows for the session.
- **Project entry (in the list)**: Project name, directory path, whether the directory is missing, and its session entries; may be empty.
- **Unassigned entry (in the list)**: A host session without a record: host handle as name, status `working` or `exited`, time in that status; project, tool, and location are null.
- **Output document**: Session full name, status, source (`screen` or `final`), and the rows as plain text (C-5).
- **Control folder**: `~/.oxherd/control/` with `requests/` and `responses/`. Owner-only (C-1).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For every state tested, `oxherd ctl list` reports the same projects, sessions, and statuses as the main screen, with no missing or extra rows (100% match).
- **SC-002**: While the user is attached to a session, 100% of list and output requests are answered within two seconds.
- **SC-003**: When no manager runs, the command reports "the manager is not running" and exits with 1 within ten seconds in every run, and leaves no request file behind.
- **SC-004**: After any number of list and output requests, saved state, sessions, and workspaces are identical to before (zero changes).
- **SC-005**: A malformed request leaves the manager running and able to answer the next valid request in 100% of cases.
- **SC-006**: Each answered request adds exactly one activity-log entry, and no log entry holds screen text or output (zero leaks).
- **SC-007**: Every documented argument form (none, `ctl list`, `ctl output <session>`, and each invalid form) gives the documented behavior and exit code.
- **SC-008**: A caller can read every answer with a standard JSON parser in a shell script with no further text cleaning.

## Assumptions

- **A-1 (document format)**: "Machine-readable document" means one JSON document on standard output, with errors printed as text on standard error. JSON is the conservative choice: the project already parses it and a shell caller can read it with common tools. The exact stream and exit-code rules are in C-3; the document shapes are in C-4 and C-5.
- **A-2 (session naming)**: The source records the naming of sessions that share a name as an open question and assumes `<project>/<session>`. This spec adopts it with the full resolution rule in C-6 and FR-006. Project display names are not unique, so the project part also accepts the project directory path.
- **A-3 (product spec amendment)**: The product specification lists "Scripting interface" as out of scope and states that arguments are ignored. This feature reverses both on purpose. The macro-spec copy is amended separately; this feature does not edit it, and it is recorded here as a dependency of the release, not a blocker of the work.
- **A-4 (privacy, Constitution VI)**: oxherd stores no agent output, but an `output` answer must travel as a file. The conservative handling is: the answer file is owner-only, lives in an owner-only folder, is deleted by the command right after it reads the file, or removed by the manager when it expires, and is never copied to the activity log or any other log. The plan MUST record this narrow, short-lived exception under Complexity Tracking.
- **A-5 (timing)**: "About ten seconds" for the no-manager message is ten seconds with tolerance of one second either way. The two-second answer budget is measured from the moment the request file is complete. Tests use an injected clock and do not depend on wall-clock timing (Constitution II).
- **A-6 (expiry)**: Uncollected files expire after one minute. This is longer than the ten-second wait, so a live command never loses its answer, and short enough that the folder stays small. The same expiry applies to unanswered requests (C-10).
- **A-7 (main session)**: The main session ("conductor") does not exist yet; it arrives in a later wave. The list covers ordinary sessions only.
- **A-8 (callers)**: The caller is a script or an agent in a shell on the same machine, running as the same user as the manager. Remote and multi-user callers are out of scope.
- **A-9 (statuses)**: Statuses and the time in each come from the same live status the main screen shows (the status detection already in place); this feature adds no new status detection.
- **A-10 (testing)**: Every scenario is verified without a terminal, a real agent tool, or the network: a fake session host, a temporary manager folder, and an injected clock (Constitution I and II).

## Scope Boundary

Read-only. No command here sends a prompt, starts a session, or stops one; those belong to `006-control-interface/002-control-acting-verbs.md`. Also out of scope: the main session and event notifications (wave 007), any network or socket transport, and editing the macro-spec.

## Dependencies

All of waves 001–005, delivered. In particular: live status (001-mvp/005-live-status-claude-code), the view of an Exited session's output (002-resilience/004-exited-session-output), and the activity log (005-observability/001-activity-log).
