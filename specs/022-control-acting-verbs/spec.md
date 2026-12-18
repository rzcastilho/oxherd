# Feature Specification: Control Interface — Send Prompts, Start and Stop Sessions

**Feature Branch**: `feature/022-control-acting-verbs`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/006-control-interface/002-control-acting-verbs.md (id 002, control-acting-verbs). Use SPECIFY_FEATURE_DIRECTORY=specs/022-control-acting-verbs. Use GIT_BRANCH_NAME=feature/022-control-acting-verbs — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-17 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The requirements below are aligned with these items. Items C-1 to C-17 of `specs/021-control-read-verbs/spec.md` (control folder, request ids, standard streams, session naming, stale requests, malformed requests, manager states that answer, no-manager detection) apply to the new verbs unchanged unless an item below says otherwise.

- **C-1 Verbs** [derived: breakdown]: the new verbs are `send`, `spawn`, and `stop`. Deleting a session, removing a workspace, and changing settings are not offered; their names are unknown verbs and print the usage text (021 C-15).
- **C-2 Same action, same rules** [derived: breakdown]: each verb takes the same checks and the same steps as the matching action on the main screen: Quick prompt for `send`, the new-session form for `spawn`, the stop key for `stop`. There is one set of rules. The control interface adds only what a command line needs: a way to name the target and a one-line answer.
- **C-3 No side effect on the user's screen** [default]: serving an action MUST NOT change what the user is doing in the manager: the open overlay or dialog, the selected row, the folded or unfolded projects, and the notices stay as they were. The new session or the stop becomes visible only as a changed list. The same holds while the user is attached.
- **C-4 Prompt rules** [derived: 007-quick-prompt FR-005 and FR-006, `Editor::submission` and `PromptText::parse`; default for control characters; refined by the clarify reviewer]: the manager checks the prompt of `send` and of `spawn --prompt`, in this order:
  1. Each `\r\n` and each lone `\r` becomes one `\n`, as a pasted line ending does in the Quick prompt input.
  2. Every line break after the last character that is not a space, a tab, or a line break is removed. Trailing spaces and tabs are kept. This matches what the Quick prompt input submits.
  3. The result is refused when it is empty or holds only spaces, tabs, and line breaks; when it has more than 50,000 Unicode scalar values; or when it holds any control character other than `\n` and `\t`.
  The Quick prompt input silently drops control characters as they are typed or pasted. The control interface refuses the whole prompt instead, because a caller cannot see a silent edit. The refusal message names the rule that failed and never quotes the text. The `ctl` command passes the argument as given (C-19); the manager is the one place that applies these rules. Text that passes reaches the agent verbatim and is never interpreted as a command.
- **C-5 `send` targets** [default; refined by the clarify reviewer from `check_prompt_target` and `hold_quick_prompt` in `src/ui/mod.rs` and 007 clarifications]: a target that is Working, Waiting, or Idle receives the text at once. A target that is Starting keeps it as the pending prompt and gets it at its first Idle, exactly as on the main screen. `send` refuses, with exit 1 and a message that says nothing was sent: an Exited target ("the session has ended"), a target that is being stopped, a Starting target that already holds a pending prompt, and an Unassigned session (oxherd knows neither its tool nor when it is ready). An Unassigned session can match through 021 C-6 naming; the match is then refused as above. Further rules:
  - A session of a tool without a detection adapter (Antigravity) never shows Starting, so `send` delivers to it at once.
  - A session that has left Starting but still holds a pending prompt takes the `send` at once. Its pending prompt is unaffected and is still delivered at the next Idle.
  - Before it writes anything, the manager asks the session host whether the agent still runs, as the Quick prompt does. An agent that has ended gives "the session has ended". When the host cannot be asked, the command exits with 1 and says the prompt could not be sent, with the host's own reason. Nothing is sent in either case.
  - When the pending prompt of a Starting target cannot be saved, the command exits with 1, says nothing was held, and the saved state is unchanged.
- **C-6 `send` answer** [default]: the answer states whether the text was delivered now (`sent`) or kept as pending (`held`). It means "the session host accepted the input", not "the agent read it". The usage text says so and tells the caller to confirm with `oxherd ctl output`. This feature does not check the screen afterwards (the source's open question is settled as "report acceptance only").
- **C-7 `spawn` arguments** [derived: breakdown]: `oxherd ctl spawn <project> <name>` with the options `--tool <claude|antigravity>`, `--no-isolation`, and `--prompt <text>`. Options may appear in any order after the two names. An option repeated, an option missing its value, or an unknown option prints the usage text and exits with 1.
- **C-8 `spawn` project** [default]: `<project>` matches a registered project by display name (ignoring ASCII case) or by directory path compared ignoring letter case (the rule the project list uses for duplicates, constitution IV), as in 021 C-6. The `<project>/<session>` form of 021 C-6 uses the same rule, so its directory part also ignores letter case. More than one match: exit 1 and list every candidate by directory path. No match: exit 1 and quote the argument as given. A project whose directory is missing, or cannot be checked, exits with 1 and creates nothing (C-21 step 3).
- **C-9 `spawn` name and tool** [derived: new-session form]: the name rules of the form apply (required, at most 40 characters, ASCII letters, digits, and hyphens, no leading hyphen, unique in the project ignoring case, Exited sessions count). Without `--tool`, the tool is the user's default tool, and when none is set, the first installed one. A tool that is unknown or not installed: exit 1, and the error names the tools that are installed. No tool installed: exit 1. Refinements by the clarify reviewer, from `SessionForm::with_tool`, `ToolId::as_str`, and `validate_session_name`:
  - A default tool that is set but not installed falls back to the first installed tool, as the form does.
  - `--tool` accepts exactly `claude` or `antigravity`. These are the values of the `tool` field in the list document, and they are case-sensitive. Any other value exits with 1, and the error lists the installed tools by these values.
  - Spaces around the name are trimmed before the name rules apply, as in the form.
- **C-10 `spawn` isolation** [derived: 004 isolated workspaces; default for ctl]: without `--no-isolation`, the session gets its own branch and workspace when the form would offer and pre-select isolation (the user's default is on, and the project is a repository top folder with at least one commit). When the form would show the switch off or disabled, the session runs in the project directory, as the form does. `--no-isolation` always runs in the project directory. If the workspace cannot be created, `spawn` exits with 1, shows the underlying reason, and leaves the repository, the saved state, and the host as before. The command never falls back to the project directory on its own after a failure, and no recovery dialog exists.
- **C-11 `spawn` limit** [derived: breakdown + 003 sessions]: when the number of sessions that are not Exited equals the session limit, `spawn` exits with 1, names the limit, and creates neither a session nor a workspace. The message does not name a key; it tells the caller that the limit is a setting the user changes on the main screen.
- **C-12 `spawn` answer** [default]: the answer holds the full session name (`<project>/<name>`), the tool, where the session runs (project directory, or workspace branch and path), and whether an initial prompt is pending. The answer also holds the project directory path, so the caller can name the session without ambiguity as `<project directory>/<name>` (021 C-6). The form's warning that a session shares the project directory is not repeated; the location in the answer shows where the session runs. The session appears as Starting in the list; the initial prompt, when given, is delivered at the first Idle, as on the main screen.
- **C-13 `stop` behavior** [derived: breakdown]: `stop` starts the same polite-then-forced sequence as the stop key and answers when the sequence has started, not when the session has ended. The caller confirms the end with `oxherd ctl list`. A held pending prompt is discarded, as with the stop key. Refinements by the clarify reviewer, from `stop_confirmed` in `src/ui/mod.rs` (default: there is no confirmation question):
  - The stop key asks a confirmation question. `stop` asks none; running the command is the confirmation.
  - The answer carries one outcome. `stopping` means the sequence started now. `already_stopping` means a stop was already in progress (C-14). `exited` means the host reported that the agent had already ended.
  - For `exited`, the session is marked Exited at once and the session-stopped entry is written, as the stop key does. The command exits with 0.
  - When the host cannot be asked, or the polite signal cannot be sent, the command exits with 1, says the stop did not start, and the session is unchanged.
- **C-14 `stop` repeat** [derived: breakdown; Unassigned rule derived from `request_unassigned`]: a session that is already being stopped, whether the stop came from the stop key, from delete, or from an earlier `stop`, gets an answer of success and no second stop. An Exited session gets exit 1 and "the session has ended". An Unassigned session can be stopped as the stop key does, which means only while it is Working. An Exited Unassigned session gets exit 1 and "the session has ended".
- **C-15 Request size** [default, extends 021 C-12; read bound refined by the clarify reviewer]: a request for `send` or `spawn` may be up to 256 KiB, because a prompt of 50,000 characters can exceed 64 KiB once encoded. Requests for `list`, `output`, and `stop` keep the 64 KiB limit. The manager cannot know the verb before it reads the file, so it reads at most 256 KiB plus one byte of any request file, whatever the verb. A request is malformed when it is larger than 256 KiB, or when it is larger than 64 KiB and its verb is not `send` or `spawn`. A request is also malformed when `send` lacks `session` or `prompt`, `spawn` lacks `project` or `name`, or a field has the wrong type; an unknown option value (for example a tool name) is a normal error answer, not a malformed request.
- **C-16 Activity-log entry** [derived: breakdown + 021 C-16]: each served action adds one entry of the kind "control request", whose verb is `send`, `spawn`, or `stop`, whose session is the argument as given, and whose outcome is `ok` or `failed` with a fixed short reason. The entry never holds prompt text, the raw request, or any free text. The entries that the same action writes on the main screen (session created, workspace created, prompt sent, session stopped, and their failures) are written as well, so the log shows both what happened and that the control interface asked for it. Refinements by the clarify reviewer:
  - The entry has one session field. For `spawn`, that field is `<project argument>/<name argument>`, both as given.
  - The verb values `send`, `spawn`, and `stop` are added to `list`, `output`, and `unknown`.
  - The failure reasons are fixed snake_case codes. The plan's activity-log contract lists them all. Examples: `session_ended`, `session_stopping`, `prompt_already_held`, `bad_prompt`, `session_limit`, `bad_name`, `tool_unavailable`, `unknown_project`, `ambiguous_project`, `project_missing`, `workspace_failed`, `host_failed`, `not_saved`.
- **C-17 Timeout for actions** [default, extends 021 C-11 and C-14]: reads change nothing, so "the manager is not running" is safe to say after the timeout. An action may have been carried out even when its answer arrives late. When an action command reaches its timeout, it withdraws its request, and if the manager has not read the request yet, nothing happens. The message then says the manager did not answer, that the action may still have been carried out, and tells the caller to check with `oxherd ctl list`. If the answer is already present at the timeout, the command uses it (021 C-11).
- **C-18 Privacy exception** [derived: Constitution VI and Governance]: `send` and `spawn --prompt` put prompt text in the request file for a short time, and in the arguments of the command while it runs. The request folder and files are owner-only; the manager deletes the request when it answers; the command withdraws it on timeout; any request left behind expires (021 A-6). Prompt text is never logged, never part of an answer, and never part of an error message. The plan MUST record this exception in Complexity Tracking, as feature 021 did for the output answer.

### Session 2026-12-17 (clarify reviewer)

The clarify reviewer compared the spec with the constitution, the breakdown, `specs/autonomous/main-session.md`, features 003, 004, 007, and 021, and the code. The reviewer refined C-4, C-5, C-9, C-12 to C-16 in place, added the items below, and realigned the requirement and scenario text to match. No question needs a human:
- The scope reversal for orchestration was approved in `main-session.md` (§ Delivery, step 4) and is a release dependency (A-2).
- "Report acceptance only" for `send` is the choice the source records (C-6).
- The idempotent `stop` is a breakdown acceptance scenario (C-14).

- **C-19 Checks in the `ctl` command** [default, follows 021 `args::parse`]: the command checks only what needs no manager. A wrong argument shape (FR-007) prints the usage text, exits with 1, and writes no request. So does an argument that is not valid UTF-8, or an empty session, project, or name argument. The command writes non-ASCII text as raw UTF-8, not as escape sequences, so every prompt that obeys C-4 fits in 256 KiB. If the encoded request would still be larger than 256 KiB, the command exits with 1, says the prompt is too large to send, and writes no request. Every other rule, the prompt rules included, is checked by the manager.
- **C-20 Empty `--prompt`** [default]: a `--prompt` value that is empty, or holds only spaces, tabs, and line breaks, is refused by C-4 with exit 1, and nothing is created. On the form, an empty field means "no initial prompt". On the command line, you say that by leaving the option out. An explicit empty value is most often an unset shell variable. Refusing it creates nothing and is safe to retry.
- **C-21 Order of the `spawn` checks** [default, follows the order of `open_session_form` and `confirm_session`]: the manager checks in this order:
  1. Project resolution (C-8).
  2. Prompt rules, when `--prompt` is given (C-4).
  3. The project directory is present. It may be missing, or the check may be inconclusive; either way the command exits with 1 and gives the operating-system reason.
  4. A tool is installed, and the requested tool is installed (C-9).
  5. The session limit (C-11).
  6. The name rules (C-9).
  7. Creation: workspace, agent, saved record (C-10, FR-014).
  Only the first failure is reported. Nothing is created before step 7.
- **C-22 Later effects follow the main screen** [default]: C-3 covers the serving of the request. What the session does afterwards follows the main-screen rules unchanged: the notice that a held prompt was delivered or could not be delivered (007 FR-013 and FR-025), the notice when a stopped session does not end, and status changes in the list. A failure of the served action itself raises no notice. It goes only to the answer and the activity log.
- **C-23 Requests and the user's open dialogs** [default]: the manager serves a request against the state at that moment. An open dialog of the user, such as the Quick prompt input, the stop question, or the new-session form, is not checked again until the user confirms it. On confirm, the user gets the usual main-screen result: for example "is being stopped", "already has a held prompt", or "name taken".

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A script types a prompt into a session (Priority: P1)

A developer, a script, or an agent running in a shell wants to give an agent its next instruction, or answer the question it waits on, without attaching. They run `oxherd ctl send <session> <prompt>`. The text arrives in that session as if it had been typed and submitted there, and the command prints one machine-readable answer and exits with 0. The same text sent from the Quick prompt on the main screen gives the same result.

**Why this priority**: Sending a prompt is the core action of the control interface. Together with `list` and `output` it closes the loop: see that a session waits, read what it asks, answer it.

**Independent Test**: With a fake session host holding one Waiting session, run the manager and `oxherd ctl send <session> "yes, run the tests"`. Assert the host received exactly that text once, the answer says `sent`, the exit code is 0, and the list shows no other change.

**Acceptance Scenarios**:

1. **Given** a Waiting or Idle or Working session, **When** `oxherd ctl send <session> "yes, run the tests"` runs, **Then** the session host receives exactly that text, the answer says it was sent, and the command exits with 0.
2. **Given** a session that is still Starting, **When** `oxherd ctl send` runs, **Then** the answer says the prompt is held, the host receives nothing yet, and the text is delivered at the session's first Idle; the command exits with 0.
3. **Given** a session that is Exited, **When** `oxherd ctl send` runs, **Then** the command says the session has ended, sends nothing, and exits with 1.
4. **Given** a Starting session that already holds a pending prompt, **When** `oxherd ctl send` runs, **Then** the command exits with 1, says the session already holds a prompt, and keeps the first prompt unchanged.
5. **Given** a session that is being stopped, **When** `oxherd ctl send` runs, **Then** the command exits with 1 and says nothing was sent.
6. **Given** a prompt that is empty, only whitespace, longer than 50,000 characters, or holds a control character, **When** `oxherd ctl send` runs, **Then** the command exits with 1, says why the prompt is refused without repeating it, and sends nothing.
7. **Given** a prompt with quotes, `$(...)`, backticks, line breaks, and non-ASCII characters, **When** `oxherd ctl send` runs, **Then** the session receives the text unchanged and nothing is interpreted by the manager.
8. **Given** an unknown or ambiguous session name, **When** `oxherd ctl send` runs, **Then** the error follows 021 C-6 (names the unknown session, or lists every candidate) and exits with 1.
9. **Given** the prompt `"a\r\nb\n\n"`, **When** `oxherd ctl send` runs for a Waiting session, **Then** the session receives exactly `"a\nb"` followed by one submit (C-4).
10. **Given** a prompt that holds an escape character (`\u001b`), **When** `oxherd ctl send` runs, **Then** the whole prompt is refused with exit 1, and nothing is sent (C-4).
11. **Given** a session whose agent has ended since the last observation, or a session host that cannot be asked, **When** `oxherd ctl send` runs, **Then** the command exits with 1. The message says the session has ended, or gives the host's reason. Nothing is sent (C-5).
12. **Given** an Unassigned session named by its exact handle, **When** `oxherd ctl send` runs, **Then** the command exits with 1 and nothing is sent (C-5).

---

### User Story 2 - A script starts a session in a project (Priority: P1)

The developer or agent wants a new session for a task. They run `oxherd ctl spawn <project> <name>`, optionally with `--tool`, `--no-isolation`, and `--prompt`. The manager starts the session under the same rules as the new-session form: same name rules, same tool checks, same isolation rules, same session limit. The list shows the new session under its project, and the initial prompt, if any, reaches the agent at its first Idle.

**Why this priority**: Spawning a task is what lets one agent fan work out to others. It is only safe if it cannot do more than the form can.

**Independent Test**: With a fake host, a fake tool, a temporary git repository registered as project `api`, run `oxherd ctl spawn api fix-login --prompt "fix the login test"`. Assert exit 0, the list shows `fix-login` under `api` on its own branch, and the fake agent receives the prompt at its first Idle.

**Acceptance Scenarios**:

1. **Given** a registered project that is a repository with a commit, **When** `oxherd ctl spawn api fix-login --prompt "fix the login test"` runs, **Then** the command exits with 0, the list shows `fix-login` under `api` on its own branch, and the agent receives the prompt at its first Idle.
2. **Given** the session limit is reached, **When** `oxherd ctl spawn` runs, **Then** it exits with 1, names the limit, and creates neither a session nor a workspace.
3. **Given** `--no-isolation`, **When** `oxherd ctl spawn api quick-look` runs, **Then** the session runs in the project directory and no branch or workspace is created.
4. **Given** a project that is not a repository or has no commits, **When** `oxherd ctl spawn` runs without `--no-isolation`, **Then** the session runs in the project directory, as the form shows its isolation switch off and disabled.
5. **Given** a name that is taken in the project ignoring case, or has a space, a leading hyphen, or more than 40 characters, **When** `oxherd ctl spawn` runs, **Then** the command exits with 1, says which name rule failed, and creates nothing.
6. **Given** `--tool antigravity` while only Claude Code is installed, **When** `oxherd ctl spawn` runs, **Then** the command exits with 1, names the installed tools, and creates nothing.
7. **Given** a workspace that cannot be created (for example, the branch already exists), **When** `oxherd ctl spawn` runs, **Then** the command exits with 1, shows the underlying reason, and the repository, saved state, and host are as before.
8. **Given** an unknown project, a project name shared by two projects, or a project whose directory is missing, **When** `oxherd ctl spawn` runs, **Then** the command exits with 1 with the matching message (C-8) and creates nothing.
9. **Given** the user has an overlay open or a different row selected, **When** `oxherd ctl spawn` is served, **Then** the overlay stays open and the selection stays on the same row (C-3).
10. **Given** `--prompt ""` or a `--prompt` of only spaces, **When** `oxherd ctl spawn` runs, **Then** the command exits with 1, says the prompt is empty, and creates nothing (C-20).
11. **Given** a default tool that is set but not installed, and another tool that is installed, **When** `oxherd ctl spawn` runs without `--tool`, **Then** the session starts with the first installed tool, and the answer names that tool (C-9).
12. **Given** the session limit is reached and the name is invalid, **When** `oxherd ctl spawn` runs, **Then** the error names the limit and not the name rule, because the limit is checked first (C-21).
13. **Given** `--tool Claude` (wrong case) or `--tool vim`, **When** `oxherd ctl spawn` runs, **Then** the command exits with 1, lists the installed tools as `claude` or `antigravity`, and creates nothing (C-9).
14. **Given** a successful spawn, **When** the caller reads the answer, **Then** it holds `<project>/<name>`, the project directory path, the tool, the location, and whether a prompt is pending (C-12).

---

### User Story 3 - A script stops a session (Priority: P1)

The developer or agent wants to end a session that is no longer needed. They run `oxherd ctl stop <session>`. The manager starts the same polite-then-forced sequence as the stop key and answers at once. A second `stop` of a session that is already stopping answers success and does not start another sequence.

**Why this priority**: A caller that can start sessions must be able to end them, or the session limit fills up and stays full.

**Independent Test**: With a fake host and an injected clock, run `oxherd ctl stop <session>` for a live session. Assert exit 0, the polite signal is sent at once, the forced end follows after the grace period of simulated time, and the session shows Exited. Run it again during the grace period and assert exit 0 and no second signal.

**Acceptance Scenarios**:

1. **Given** a live session, **When** `oxherd ctl stop <session>` runs, **Then** the polite end is requested, the command exits with 0, and the session ends as with the stop key (forced after the grace period if it does not end).
2. **Given** a session that is already being stopped, **When** `oxherd ctl stop <session>` runs, **Then** the answer is success, the command exits with 0, and no second stop starts.
3. **Given** a session that is Exited, **When** `oxherd ctl stop <session>` runs, **Then** the command says the session has ended and exits with 1.
4. **Given** a session that holds a pending prompt, **When** it is stopped, **Then** the pending prompt is discarded, as with the stop key.
5. **Given** an unknown or ambiguous session name, **When** `oxherd ctl stop` runs, **Then** the error follows 021 C-6 and the command exits with 1.
6. **Given** a stop that cannot start because the session host cannot be asked, or the polite signal cannot be sent, **When** `oxherd ctl stop` runs, **Then** the command exits with 1, says the stop did not start, and the session is unchanged.
7. **Given** a session whose agent has already ended but which is not yet shown as Exited, **When** `oxherd ctl stop` runs, **Then** the command exits with 0, the answer outcome is `exited`, the session is Exited at once, and the session-stopped entry is written (C-13).
8. **Given** a live session, **When** `oxherd ctl stop` runs, **Then** no confirmation is asked, and the answer outcome is `stopping`. A repeat during the grace period gives the outcome `already_stopping` (C-13, C-14).
9. **Given** a Working Unassigned session named by its exact handle, **When** `oxherd ctl stop` runs, **Then** its stop starts as with the stop key and the command exits with 0. **Given** an Exited Unassigned session, **Then** the command exits with 1 and says the session has ended (C-14).

---

### User Story 4 - Actions are served in every manager state (Priority: P1)

An agent runs inside a session and the user is attached to it. The agent calls `oxherd ctl spawn` or `oxherd ctl send` for a sibling. The action must be served while the user stays attached, in the same two seconds as the read verbs, and without moving the user out of what they are doing.

**Why this priority**: The main use of acting verbs is an agent in a session managing its siblings. An action that waits until the user detaches leaves that agent stuck.

**Independent Test**: With the manager in the attached state and an injected clock, submit a spawn request and a send request and assert each is answered within two seconds of simulated time, the user stays attached, and the keystrokes and the session screen are unaffected.

**Acceptance Scenarios**:

1. **Given** the user is attached to a session, **When** a `send`, `spawn`, or `stop` runs, **Then** it is answered within two seconds and the user stays attached.
2. **Given** the main screen is shown, or an overlay or dialog is open on it, **When** an action runs, **Then** it is answered within two seconds and the overlay or dialog stays open and unchanged (C-3).
3. **Given** several requests wait, **When** the manager serves them, **Then** each is answered exactly once, oldest first, and no command reads another's answer.

---

### User Story 5 - Every action is recorded as coming from the control interface (Priority: P2)

The developer later wants to know that an agent or script started, stopped, or typed into a session. Each served action adds one entry to the activity log that says it came through the control interface. The entry names the verb and the session. It never holds prompt text.

**Why this priority**: The log is how the user audits what the manager did and what asked it to. This matters more once commands can change things, but the verbs deliver their value without it.

**Independent Test**: Serve one `send`, one `spawn`, one `stop`, and one failed `spawn` (limit reached). Assert the log holds one control entry per request with the right verb and outcome, the main-screen entries for the same actions are present, and no entry holds the prompt text.

**Acceptance Scenarios**:

1. **Given** a successful `send`, `spawn`, or `stop`, **When** the manager serves it, **Then** the log gains one control entry with the verb, the session argument, and outcome `ok`.
2. **Given** a refused action (limit reached, session ended, bad name), **When** the manager answers with an error, **Then** the log gains one control entry marked failed with a fixed short reason, and no session or workspace entry is added for it.
3. **Given** a `send` or `spawn --prompt` with a distinctive prompt text, **When** the action is served, **Then** no entry of the log, and no file other than the request file, contains that text.

---

### User Story 6 - The command line is strict and honest (Priority: P2)

`oxherd ctl send`, `spawn`, and `stop` are valid forms. Anything else under `ctl`, including `delete`, `cleanup`, and `settings`, prints the usage text and exits with 1. The usage text states that the answer of `send` means "the session host accepted the input", not "the agent read it", and tells the caller to confirm with `oxherd ctl output`. When an action command gets no answer in time, it does not claim that nothing happened.

**Why this priority**: A script cannot tell "accepted" from "read" unless the tool says so, and cannot retry safely unless it knows whether an action may have run.

**Independent Test**: Run the executable with each valid form, each form with a missing or extra argument, an unknown option, and `ctl delete x`. Assert which are accepted, which print usage, and each exit code. With no manager and an injected clock, run `ctl stop x` and assert the timeout message says the action may still have been carried out.

**Acceptance Scenarios**:

1. **Given** `oxherd ctl send <session> <prompt>`, `oxherd ctl spawn <project> <name> [options]`, or `oxherd ctl stop <session>`, **When** the command runs, **Then** it is served as a request.
2. **Given** a missing session, prompt, project, or name; an extra positional argument; a repeated option, an option without its value, or an unknown option, **When** the command runs, **Then** it prints the usage text on standard error, exits with 1, and writes no request.
3. **Given** `oxherd ctl delete <session>`, `oxherd ctl cleanup`, or `oxherd ctl settings`, **When** the command runs, **Then** it prints the usage text and exits with 1.
4. **Given** the usage text, **When** a caller reads it, **Then** it lists the five verbs and states what the answer of `send` means and how to confirm delivery.
5. **Given** no manager runs, **When** an action command waits for ten seconds, **Then** it prints that the manager did not answer and that the action may still have been carried out, tells the caller to check `oxherd ctl list`, exits with 1, and leaves no request file behind.
6. **Given** `oxherd ctl list` or `oxherd ctl output` with no manager, **When** the command waits for ten seconds, **Then** it prints "the manager is not running" as before.

---

### User Story 7 - A malformed action request does not hurt the manager (Priority: P3)

Something other than the command writes a bad file into the request folder: an action request with a missing field, a prompt that is not text, a request larger than the limit. The manager answers with an error, does nothing else, and keeps running.

**Why this priority**: The manager outlives its clients and is the only holder of saved state. The larger request limit for `send` and `spawn` must not open a way to harm it.

**Independent Test**: Place each malformed action request in the folder of a running manager. Assert an error answer for each, no session started, stopped, or typed into, saved state unchanged, and a valid request answered afterwards.

**Acceptance Scenarios**:

1. **Given** a `send` request without `prompt`, a `spawn` request without `name`, or a field of the wrong type, **When** the manager reads it, **Then** it answers "malformed request" and changes nothing.
2. **Given** a `send` request larger than 256 KiB, or a `stop` request larger than 64 KiB, **When** the manager reads it, **Then** it answers "malformed request", reads no more than 256 KiB plus one byte of the file, and keeps running (C-15).
4. **Given** a `list` request of 100 KiB, **When** the manager reads it, **Then** it answers "malformed request", because only `send` and `spawn` may exceed 64 KiB (C-15).
3. **Given** a request whose prompt text holds a control character, **When** the manager reads it, **Then** it answers with the prompt error (C-4), sends nothing, and keeps running.

---

### Edge Cases

- The target exits between `ctl list` and `ctl send`: the answer is the "session has ended" error, exit 1, and nothing is sent (C-5).
- The target exits while the manager serves the request, the host cannot be asked, or the host refuses the input: exit 1, and a message says the input was not accepted and nothing was changed. The message gives the host's reason when there is one (C-5). The activity log records a prompt failure, as on the main screen.
- The user has the Quick prompt input, the stop question, or the new-session form open for the target of an action. The action is served, and the open dialog stays as it is. When the user confirms it, the user gets the usual main-screen result (C-23).
- A `send` argument that is not valid UTF-8, or an empty session, project, or name argument: usage text, exit 1, no request (C-19).
- Two `send` requests for the same Starting session arrive together: the first is held, the second gets the "already holds a prompt" error. Order is oldest first.
- Two `spawn` requests with the same name arrive together: the first creates the session, the second gets the "name taken" error.
- Two `spawn` requests arrive when only one place is left under the session limit: the first succeeds, the second names the limit. The limit is never exceeded.
- A `stop` and a `send` for the same session arrive together: they are served in order, and the later one sees the state the earlier one left (a `send` after a `stop` is refused as "being stopped").
- The agent for a spawned session exits at once: the session becomes Exited as on the main screen, and an untouched workspace is removed automatically, as the form does.
- The host or the repository fails halfway through `spawn`: nothing is left (no session record, no workspace, no branch), as for the form. If something cannot be removed, the message states exactly what remains.
- The manager is stopped between reading a request and answering: the command times out (C-17) and tells the caller to check the list. No half-created session remains because creation is all-or-nothing.
- A prompt that looks like an option (for example `--help`): after the session name it is the prompt, not an option; a prompt that starts with `-` is accepted as text. `--prompt` takes the next argument as its value even when it starts with `-`.
- A session or project name with quotes, spaces, or non-ASCII characters in the argument: the document stays valid JSON, and the text reads back identically (021 edge case).
- Standard output is closed or a pipe breaks: the command exits with 1, and the manager is unaffected. The action, if already served, is not undone.
- The main screen offers the Quick prompt warning "the session is asking for a selection". The control interface does not warn and sends; the caller can read the screen with `oxherd ctl output`.

## Requirements *(mandatory)*

### Functional Requirements

**Command line**

- **FR-001**: `oxherd ctl send <session> <prompt>` MUST deliver the prompt to the named session and print one machine-readable document on standard output, and exit with 0 on success (C-5, C-6).
- **FR-002**: `oxherd ctl spawn <project> <name>` MUST start a session in the named registered project, with the optional `--tool <claude|antigravity>`, `--no-isolation`, and `--prompt <text>`, print one machine-readable document, and exit with 0 on success (C-7, C-12).
- **FR-003**: `oxherd ctl stop <session>` MUST start the stop sequence for the named session, print one machine-readable document, and exit with 0 on success (C-13).
- **FR-004**: Sessions MUST be named as in 021 C-6 (bare name, `<project>/<session>`, `<project directory>/<session>`, or the exact handle of an Unassigned session; `send` then refuses an Unassigned session (C-5), and `stop` follows C-14). The command MUST use the session only when exactly one matches; with more than one match it MUST exit with 1 and list every candidate with its project directory; with no match it MUST exit with 1 and name the unknown session.
- **FR-005**: The project of `spawn` MUST be resolved as in C-8.
- **FR-006**: Every failure MUST exit with 1, leave standard output empty, and print on standard error a message that says what happened and what was left unchanged. Every success MUST exit with 0 and write exactly one JSON document and a newline to standard output (021 C-3).
- **FR-007**: Any other argument form under `ctl`, including `delete`, `cleanup`, `settings`, a missing or extra argument, and a repeated, unknown, or valueless option, MUST print the usage text on standard error, exit with 1, and write no request. `oxherd` with no arguments and the verbs `list` and `output` MUST behave as before this feature.
- **FR-008**: The usage text MUST list `list`, `output`, `send`, `spawn`, and `stop`, MUST state that the answer of `send` means "the session host accepted the input" and not "the agent read it", and MUST tell the caller to confirm with `oxherd ctl output`.
- **FR-009**: When an action command gets no answer within about ten seconds, it MUST withdraw its request, say that the manager did not answer and that the action may still have been carried out, tell the caller to check `oxherd ctl list`, and exit with 1. If its answer is present at that moment, it MUST use the answer (C-17).

**`send`**

- **FR-010**: `send` MUST apply the prompt rules of C-4 and the target rules of C-5, with the same results as the Quick prompt on the main screen: deliver at once, hold as the pending prompt of a Starting session, or refuse.
- **FR-011**: A prompt held for a Starting session MUST be delivered at the session's first Idle, by the same delivery as on the main screen. A stop, a delete, or the end of the session MUST discard it.
- **FR-012**: The text MUST reach the session verbatim. The manager MUST NOT interpret it as a command or expand it.

**`spawn`**

- **FR-013**: `spawn` MUST apply the name rules, the tool checks, the isolation rules, the project-directory check, and the session limit of the new-session form, with the same results (C-9, C-10, C-11). The checks MUST run in the order of C-21, and only the first failure is reported. An explicit empty `--prompt` MUST be refused (C-20).
- **FR-014**: When any step of `spawn` fails, the result MUST be all-or-nothing: no session record, no workspace, and no branch remain; when something cannot be removed, the message MUST state exactly what remains (004 isolated workspaces).
- **FR-015**: The session started by `spawn` MUST appear in the list as Starting under its project, with its workspace branch when it has a workspace. An initial prompt MUST be delivered at the first Idle (FR-011).
- **FR-016**: `spawn` MUST NOT exceed the session limit under any order of requests.

**`stop`**

- **FR-017**: `stop` MUST use the same sequence as the stop key: a polite end first, a forced end after the same grace period, and the same handling of a session that does not end (C-13).
- **FR-018**: A session that is already being stopped MUST get a success answer and no second stop; an Exited session MUST get an error (C-14). The answer MUST carry the outcome `stopping`, `already_stopping`, or `exited`, and no confirmation is asked (C-13).

**Manager and control channel**

- **FR-019**: The manager MUST remain the only process that reads or writes saved state, the session host, or workspaces. The `ctl` command MUST only hand a request to the running manager and wait for its answer (021 FR-011, FR-023). Before writing, it checks only the argument shape, UTF-8, empty arguments, and the encoded request size (C-19).
- **FR-020**: The manager MUST serve actions in every state in which it serves reads: the main screen, any overlay or dialog, and while the user is attached. An answer MUST arrive within two seconds of the request. Requests MUST be served oldest first, one at a time, and each answered exactly once (021 FR-014, FR-015, FR-018).
- **FR-021**: Serving an action MUST NOT change the user's open overlay or dialog, selected row, folded projects, or notices (C-3).
- **FR-022**: A request that is malformed (C-15), or that names an unknown verb, MUST get an error answer and change nothing; the manager MUST keep running. The manager MUST read at most 256 KiB plus one byte of any request file. It MUST treat a request as malformed when the request is larger than 256 KiB, or larger than 64 KiB with a verb other than `send` or `spawn` (C-15).
- **FR-023**: Each served action MUST add exactly one control entry to the activity log (C-16), and MUST NOT put prompt text, screen text, the raw request, or any free text in it. A request that fails because the host refuses the input or the session cannot be started MUST also add the same failure entries as the main screen.
- **FR-024**: Prompt text MUST appear only in the request file and in the target session's input. It MUST NOT appear in any answer, error message, log, or debug output (C-18). The request file MUST be removed when the request is answered or withdrawn, or when it expires.
- **FR-025**: The feature MUST NOT open a network service or a socket, MUST NOT add a dependency, MUST NOT delete sessions or workspaces, and MUST NOT change settings.
- **FR-026**: The feature MUST work on Linux and macOS.

### Key Entities

- **Action request**: One ask from a command to the manager, for `send`, `spawn`, or `stop`. Holds an identifier, the verb, and the arguments: the session and prompt for `send`; the project, name, and optional tool, isolation switch, and initial prompt for `spawn`; the session for `stop`. Lives as an owner-only file until answered.
- **Action answer**: The manager's reply. Holds the identifier, whether the action succeeded, and the result: `sent` or `held` for `send`; the session name, project directory path, tool, location, and pending-prompt flag for `spawn`; the outcome `stopping`, `already_stopping`, or `exited` for `stop`; or an error message.
- **Pending prompt**: Text kept for a Starting session until its first Idle. At most one per session. Never logged.
- **Stop in progress**: A session whose polite or forced end has begun and has not finished. A second stop request for it changes nothing.
- **Control entry**: The activity-log entry that records the verb, the session argument (`<project>/<name>` as given for `spawn`), and the outcome of one served action, with a fixed reason code on failure, without prompt text (C-16).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For each verb and each scenario above, the result in the list, in the session, and in the activity log is the same as the matching action on the main screen (100% match).
- **SC-002**: While the user is attached to a session, 100% of `send`, `spawn`, and `stop` requests are answered within two seconds.
- **SC-003**: When the session limit is reached, `spawn` exits with 1 in 100% of cases and creates no session and no workspace; under any order of simultaneous requests the number of sessions that are not Exited never exceeds the limit.
- **SC-004**: A `stop` for a session that is already being stopped answers success in 100% of cases and never starts a second stop.
- **SC-005**: After any failed `spawn`, saved state, the host, and the repository are identical to before (zero leftovers).
- **SC-006**: Across all tested actions, the prompt text is found in zero log entries, zero answers, and zero error messages.
- **SC-007**: Every documented argument form (each verb, each option, and each invalid form) gives the documented behavior and exit code, and `delete`, `cleanup`, and `settings` always print the usage text.
- **SC-008**: Serving an action leaves the user's open overlay, selected row, and notices unchanged in 100% of tested states.
- **SC-009**: A caller can read every successful answer with a standard JSON parser in a shell script with no further text cleaning.
- **SC-010**: When no answer arrives, 100% of action commands report that the action may still have been carried out, and leave no request file behind.

## Assumptions

- **A-1 (document format)**: As in 021 A-1, a machine-readable document is one JSON document on standard output, and errors are text on standard error. The exact shapes of the three answers are fixed in the plan under `contracts/`, with a `version` field as in 021.
- **A-2 (product spec amendment)**: The product specification lists "Agent-to-agent orchestration" as out of scope and says that agents do not spawn, message, or wait for other agents. An agent that calls these commands is exactly that, so the product spec needs an amendment. As in 021 A-3, this feature does not edit the product spec; the amendment is a dependency of the release, not a blocker of the work.
- **A-3 (acceptance, not reading)**: The source records "whether `send` should check the screen afterwards and report not submitted" as undecided. The conservative choice, recorded in C-6, is to report acceptance only and tell the caller to confirm with `oxherd ctl output`.
- **A-4 (privacy, Constitution VI)**: oxherd stores no prompt history. A prompt must travel to the manager as a file, so the narrow exception of C-18 applies: owner-only folder and file, deleted at answer or withdrawal, expiry as backstop, never logged. The plan MUST record it under Complexity Tracking. The prompt is also visible in the process arguments of the command while it runs; reading it from standard input is not offered in this feature.
- **A-5 (timing)**: As in 021 A-5, "about ten seconds" is ten seconds with a tolerance of one second, and the two-second budget runs from the moment the request file is complete. A `spawn` that includes a workspace creation is expected to finish within that budget on an ordinary repository; a slower one falls under C-17. Tests use an injected clock (Constitution II).
- **A-6 (expiry)**: As in 021 A-6, uncollected files expire after one minute.
- **A-7 (main session)**: The main session does not exist yet. The rule that `send` and `stop` refuse the main session, and the permission lists that ask before `spawn` and `stop`, belong to `007-main-session/001-main-session.md`.
- **A-8 (callers)**: The caller is a script or an agent in a shell on the same machine and as the same user as the manager. Remote and multi-user callers are out of scope.
- **A-9 (list)**: The `list` document of 021 is not changed here. The stopping state is not a status in it; a caller sees a stop through the status reaching Exited.
- **A-10 (testing)**: Every scenario is verified without a terminal, a real agent tool, or the network: a fake session host, fake agent tools, a temporary manager folder, temporary git repositories, and an injected clock (Constitution I and II).

## Scope Boundary

No delete, no workspace cleanup, no settings changes, no stdin prompt, no waiting for an agent's answer, and no main session yet; the main session is in `007-main-session/001-main-session.md`. Also out of scope: any network or socket transport, repeat-safe request keys, and editing the product spec.

## Dependencies

- `006-control-interface/001-control-read-verbs.md` (feature 021): the control channel, session naming, the manager states that answer, and the activity-log kind.
- Quick prompt (007), sessions and stop (003), isolated workspaces (004), live status (005 and 012-013), and the activity log (014).
