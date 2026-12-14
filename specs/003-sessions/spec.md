# Feature Specification: Create, Attach, Detach, Stop, and Delete Sessions

**Feature Branch**: `feature/003-sessions`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/003-sessions.md (id 003, sessions). Use SPECIFY_FEATURE_DIRECTORY=specs/003-sessions. Use GIT_BRANCH_NAME=feature/003-sessions — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

Resolved by the clarify reviewer. "Source" items come from the constitution, the macro-spec, the breakdown file, or the code and contracts of 001 and 002. "Default" items are conventional choices recorded under constitution Principle I ("settle ambiguity by an explicit assumption and proceed with the conservative option"). No item needed a human decision. The requirement text below has been realigned to these answers.

- Q: How do the macro-spec's "tool fails to start → session becomes Exited" (INT-1) and this spec's "creation is all-or-nothing" (FR-009) fit together? → A (source: INT-1, EC-3.6, breakdown acceptance "when the agent exits immediately, the session becomes Exited"): The boundary is the session host. If any pre-check fails (no supported tool found at confirm time, project directory missing or not a directory, limit reached) or the session host refuses to create the session's terminal, nothing is created (FR-009). Once the host has accepted the session, the record exists; if the agent then ends at once, the session becomes Exited (US1 scenario 7) and stays listed until deleted.
- Q: When is tool installation checked? → A (default; source for "executable found": 001 detection): The executable lookup of 001 runs again each time New session is triggered and again on confirm, so a tool installed or removed while the manager runs is noticed without a restart. Nothing is cached between those checks.
- Q: How does a session's agent get "the user's environment" without leaking it? → A (source: constitution VI "stores and transmits no credentials"; default for the mechanism boundary): The agent's environment equals the manager process's environment at confirm time, except variables the session host sets for its own terminals (`TERM`, `TMUX`, `TMUX_PANE`). Environment values MUST NOT be written to any file and MUST NOT appear in the command-line arguments of any process the manager starts (other local users can read command lines); variable names may. Test: a sentinel variable with a unique value reaches the fake agent, and the value appears in no recorded argument list and no file under the state directory.
- Q: Does the user's own session-host configuration (key bindings, prefix key, status line, mouse) apply to the private namespace? → A (source: FR-015 "receives all input except the detach key", constitution III "MUST NOT touch the user's other tmux sessions"; default for the mechanism): No. The private host is started without reading the user's configuration, its prefix key and every default key binding are disabled, and the only binding is the detach key. The manager applies this host configuration every time it starts or reuses the host, so a host started by an earlier build is brought in line. The user's other host sessions and configuration are never changed.
- Q: What exactly reaches the agent while attached? → A (source: FR-2.6; default): Every key except the detach key, every paste, and every resize. Mouse input reaches the agent as the session host forwards it when the agent requests mouse reporting; the manager adds no mouse handling of its own in this slice.
- Q: Does Attach work when the manager itself runs inside another session-host terminal (for example the user's own tmux)? → A (default; nested use is common for terminal users): Yes. The attach step runs without the outer host's marker variable (`TMUX`) in its own environment, so the host does not refuse nesting; the agent's environment is unaffected. Test: launch with `TMUX` set to a dummy value and assert Attach and detach work.
- Q: What does the on-screen detach hint look like? → A (default; satisfies FR-016 "never trapped"): While attached, one line at the bottom of the terminal is reserved for the hint and reads `Ctrl+] Detach  <session name> · <project name>`; the agent gets the remaining rows. The line is drawn by the session host, so it stays visible whatever the agent draws.
- Q: How are session handles formed, and how are they looked up? → A (source: FR-026 "distinct, independent of name"; default for the form): Each session gets a numeric id from a counter in saved state that never decreases and is never reused, even after Delete. The handle is derived from that id, not the name. Every host operation addresses a handle by exact match (never by prefix or pattern), so session 1 is never confused with session 10. If the derived handle is already present in the host (for example a running session left over from damaged state that was replaced), the counter advances past it; the existing entry is not touched (FR-029).
- Q: When does the manager conclude an agent has ended? → A (source: constitution III "tmux is the source of truth", FR-014 "Exited is terminal"; default for transient failures): Only on a definitive answer from the session host: a successful listing in which the handle is absent or its process is dead, or the host's answer that no host server is running (the host ends itself when its last session ends, so this is the normal state with zero live sessions). Any other failure to ask the host (timeout, spawn error, unexpected output) changes no status and shows an error notice; it never marks a session Exited, because Exited cannot be undone. Explaining a host lost while the manager runs is a later slice (002-resilience/001).
- Q: EC-1.2 says sessions of a tool that is not installed show as Exited. Does a running agent whose executable was removed show Exited? → A (source: constitution III "tmux is the source of truth for what is running" outranks EC-1.2; default): No. Liveness alone decides. A running agent stays live and attachable even if its executable is no longer found; only new sessions need the executable.
- Q: How are "ask to end" and "force end" delivered, and when has the forced end failed? → A (source: FR-2.8, EC-5.6, J-6; default for the signals and timing): The end request is the hang-up signal a terminal close delivers, sent to the agent's process group; the forced end is the kill signal sent to the same process group. The session's host entry stays in place until the agent has ended, so an agent that ignores the request is never orphaned outside the private namespace and remains reachable for the forced end. The forced end counts as failed when the agent is still running 2 seconds after it (injected duration). Grace period and this window are measured on the injected clock.
- Q: What happens to a session while its Stop or Delete is in progress? → A (default): The row keeps its status label and adds the marker `stopping…`. Attach, Stop, and Delete on that session show the notice `"<name>" is being stopped; wait until it shows Exited.` and change nothing. Other sessions and all other keys work normally. Several sessions may be stopping at once.
- Q: What happens if the user quits while a Stop or Delete is in progress? → A (source: FR-7.1 "quitting does not stop any session and requires no confirmation"; default): The manager quits at once. The pending escalation is abandoned (the request already sent is not undone), no record is removed, and nothing more is written. At the next launch, reconciliation shows the session Exited if its agent ended, or live if it did not, so the user can Stop or Delete again.
- Q: Does Delete of an Exited session touch the session host? → A (default; keeps the namespace free of leftovers): Yes, defensively: if anything is still present in the host under that session's handle, Delete ends it as in Stop before removing the record. Nothing outside that handle is touched.
- Q: Does the manager show a notice when an agent ends while the user is in the list (not attached)? → A (source: FR-6 bell is slice 006, breakdown "no bell, no notice" for exits while closed; default): No notice; the row changes to Exited and the header counts update. The notice of FR-017 is only for an agent that ends while attached.
- Q: How does the saved-state format change? → A (source: 002 state-store contract pattern; default): The format version becomes 3. It adds a session id counter (starts at 1, greater than every session id) and the ordered list of session records of FR-027. Versions 1 and 2 load as valid with zero sessions and are not rewritten until the first change; a version above 3 is treated as written by a newer build (001 behavior). A version-3 body that breaks a rule (unknown project id, duplicate session id, names equal without regard to letter case within a project, invalid name, unknown tool or status) is damaged and handled by the 001 preserve-aside path. Status changes found in one liveness poll are saved in one write.
- Q: How does the namespace override for tests work without adding a user-facing option? → A (source: 001 CLI contract "environment variables read: PATH, HOME, XDG_STATE_HOME"; default): The namespace name is a parameter of the library entry point that in-process tests set per test. Tests that run the built binary isolate the host by pointing the session host's own temporary-directory variable (`TMUX_TMPDIR`) at a per-test directory; oxherd itself reads no new variable, flag, or file for this.
- Q: How does the form behave as an input? → A (source: 002 text-input rules; default): `Tab` and `Shift+Tab` move focus between the tool field and the name field; the disabled isolated-workspace switch is never focused. With one tool offered, the tool field has nothing to change. The name field edits like the 002 text inputs (printable characters, paste, `Backspace`, `←`/`→`; `q` is text). `Enter` from any field confirms; `Esc` cancels.
- Q: What do the session messages say? → A (source: 001/002 error message standard and exact-text convention; default for wording): Exact texts, with `<os>` the underlying message verbatim on the following lines where one exists:
  - Limit refusal: `Cannot create a session: <count> of <limit> sessions are not Exited (limit <limit>). Nothing was created. Stop or delete a session first; the limit will be adjustable in Settings in a later release.`
  - No tool installed: `Cannot create a session: no supported agent tool is installed (looked for: claude). Nothing was created. Install Claude Code, then press n again.`
  - Project directory missing: `Cannot create a session: <path> does not exist or is not a directory. Nothing was created. Restore the directory, then try again.` + `<os>`
  - Start or save failure: `Could not create session "<name>": <what failed>. Nothing was created and no agent is left running. <next action>` + `<os>`
  - Shared-files warning (in the form): `Another agent is running in <path>; both agents will share its files.`
  - Name errors (inline): `Name is required.` · `Name must be at most 40 characters.` · `Name may contain only letters, digits, and hyphens.` · `Name must start with a letter or a digit.` · `"<existing name>" already exists in this project (names ignore letter case).`
  - Stop confirmation: `Stop "<name>"? Its agent will be ended. Files are not touched.`
  - Delete confirmation: `Delete "<name>"? Files are not touched.`, and for a non-Exited session `Delete "<name>"? Its agent is still running and will be ended first. Files are not touched.`
  - Exited refusal (Attach or Stop): `"<name>" has exited; only Delete (X) is available.`
  - Agent ended while attached: `The agent in "<name>" ended. The session is now Exited; press X to delete it.`
  - Forced end failed: `Could not end the agent in "<name>". The session was left running. Try Stop again, or end the process yourself.` + `<os>`

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start an agent in a project (Priority: P1)

A developer selects a project (or one of its sessions) and triggers **New session**. A form opens with the tool (only installed supported tools; Claude Code for now), a proposed unique short name, and an isolated-workspace switch that is off and disabled in this slice. The developer accepts or edits the name and confirms. The agent tool starts in the project directory exactly as if the developer had started it by hand, and a new session row appears under the project showing its name, its tool, and "project dir".

**Why this priority**: Without a running agent there is nothing to attach to, stop, or delete. This is the smallest slice that makes the manager useful: one form, one running agent, visible in the list.

**Independent Test**: Seed saved state with one project in a temporary directory, put a fake agent executable on the search path, launch the manager against a private session host and a temporary state directory, feed the New session key and the name as key events, render to an in-memory terminal, and assert the form content, the new row, the saved state, and that the fake agent runs in the project directory with the test's environment.

**Acceptance Scenarios**:

1. **Given** a project is selected and Claude Code is installed, **When** the user triggers New session, **Then** a form opens showing the tool "Claude Code", a proposed name not used by any session of that project, and an isolated-workspace switch shown off and disabled.
2. **Given** the form is open with the proposed name, **When** the user confirms, **Then** a session row appears under the project, selected, showing the session name, the tool, and "project dir", and the agent is running in the project directory.
3. **Given** the project already has a session named "fix-login", **When** the user enters "Fix-Login" as the name and confirms, **Then** an inline error appears on the name field, the form stays open with the text intact, and no session is created.
4. **Given** the form is open, **When** the user enters a name that is empty, longer than 40 characters, starts with a hyphen, or contains anything other than letters, digits, and hyphens, **Then** an inline error states the rule, the form stays open, and nothing is created.
5. **Given** the number of non-Exited sessions equals the session limit (10 by default), **When** the user triggers New session, **Then** no form opens and the manager states the limit, the current count, and where the limit will be changed.
6. **Given** the project already has a non-Exited session, **When** the user opens the New session form, **Then** the form warns that the two agents will share files in the project directory; the user can still create the session.
7. **Given** the agent exits immediately after starting, **When** the manager observes it, **Then** the session row shows Exited and the session supports only Delete.
8. **Given** the form is open, **When** the user presses `Esc`, **Then** the form closes and nothing is created or written.

---

### User Story 2 - Step into an agent and back out (Priority: P1)

The developer selects a running session and triggers **Attach**. The whole terminal now belongs to the agent tool: every key it receives is the one the developer typed, except the detach key. Pressing the detach key returns to the list with the same session selected. The agent keeps running while detached.

**Why this priority**: Talking to the agent is the point of the product. Together with Story 1 it forms the minimum useful loop: create, interact, return.

**Independent Test**: With a fake agent that echoes the bytes it receives to a file, drive Attach through the test harness, send a mix of ordinary keys, `Ctrl+C`, and the detach key, and assert the fake agent received every byte except the detach key, the list is shown again with the same row selected, and the agent process is still alive.

**Acceptance Scenarios**:

1. **Given** a running session is selected, **When** the user triggers Attach, **Then** the agent's full interface fills the terminal within 500 milliseconds.
2. **Given** the user is attached, **When** the user types text, `Ctrl+C`, or any other key except the detach key, **Then** the agent receives exactly those inputs and the manager does not act on them (`Ctrl+C` does not quit the manager).
3. **Given** the user is attached, **When** the user presses the detach key, **Then** the list is shown within 500 milliseconds with the same session selected and the agent still running.
4. **Given** the user is attached and the terminal is resized, **When** the resize happens, **Then** the agent receives the new size, and after detaching the list is laid out for the new size.
5. **Given** the user is attached, **When** the agent process ends, **Then** the manager returns to the list, the session shows Exited, and a notice says the agent ended.
6. **Given** an Exited session is selected, **When** the user triggers Attach, **Then** nothing is attached and the manager shows a notice that Exited sessions support only Delete.
7. **Given** the user is attached, **Then** the detach key is visible on screen so the user is never trapped.

---

### User Story 3 - Sessions survive closing the manager (Priority: P2)

The developer quits the manager with sessions running. Nothing stops and no confirmation is asked. Later they launch the manager again. Sessions that are still running appear live and can be attached; sessions whose process is gone appear as Exited.

**Why this priority**: Surviving the manager is the product's core promise (constitution III), but it depends on Story 1 to have sessions at all.

**Independent Test**: Create two sessions with a fake agent, quit the manager, assert both fake agents are still alive, end one fake agent by hand, relaunch against the same state and private session host, and assert one row is live and attachable and the other is Exited.

**Acceptance Scenarios**:

1. **Given** running sessions, **When** the user quits the manager (`q` or `Ctrl+C`), **Then** it exits immediately with no confirmation and every agent keeps running.
2. **Given** the manager process is killed abruptly or crashes, **When** the agents are inspected, **Then** every agent is still running, unmodified and attached to nothing it depended on.
3. **Given** a recorded session whose agent is still running, **When** the manager launches, **Then** the row is shown live and Attach works.
4. **Given** a recorded session whose agent process no longer exists (it ended meanwhile, or the machine restarted), **When** the manager launches, **Then** the row shows Exited.
5. **Given** an agent ends while the manager is running, **When** at most 2 seconds pass, **Then** its row shows Exited without any user action.
6. **Given** saved state from the previous slice (projects, no sessions), **When** the manager launches, **Then** it loads with zero sessions and no damaged-state notice.

---

### User Story 4 - Stop a running agent (Priority: P2)

An agent goes off track or the developer wants its resources back. They select the session and trigger **Stop**. A confirmation that defaults to cancelling appears. On confirm, the manager asks the agent to end; if it has not ended after a short grace period, the manager forces it to end. The session becomes Exited and supports only Delete.

**Why this priority**: Needed to reclaim resources and to get under the session limit, but the product is usable for a while without it.

**Independent Test**: Use a fake agent that ends on request and another that ignores the request; drive Stop with a controllable clock and assert the first ends immediately, the second is forcibly ended after the grace period, both rows become Exited, and the project directory is unchanged.

**Acceptance Scenarios**:

1. **Given** a running session is selected, **When** the user triggers Stop, **Then** a confirmation names the session and states that the agent will be ended; only `y` confirms and every other key (including `Enter` and `Esc`) cancels with nothing changed.
2. **Given** the user confirmed Stop and the agent ends on request, **When** it ends, **Then** the row shows Exited.
3. **Given** the user confirmed Stop and the agent ignores the request, **When** the grace period elapses, **Then** the manager forces the agent to end and the row shows Exited.
4. **Given** even the forced end fails, **When** the manager observes that the agent is still running, **Then** the session stays non-Exited and an error notice says what failed, that the session was left running, and what to do next.
5. **Given** an Exited session is selected, **When** the user triggers Stop, **Then** the manager shows a notice that the session has already ended and Delete is the only action left.
6. **Given** Stop is in progress, **Then** the list stays responsive to keys.

---

### User Story 5 - Delete a session (Priority: P3)

The developer selects a session and triggers **Delete**. A confirmation that defaults to cancelling appears. On confirm, the manager stops the agent if it is still running, removes the session record, and leaves every file untouched. Deleting the last session of a project lets that project be removed again.

**Why this priority**: Housekeeping that completes the lifecycle; the list would clutter without it.

**Independent Test**: Seed a project directory with known files and byte-for-byte checksums, create a session, delete it while running and again while Exited, and assert the row disappears, the record is gone from saved state after a restart, the agent is no longer running, and the checksums are unchanged.

**Acceptance Scenarios**:

1. **Given** a running session is selected, **When** the user triggers Delete, **Then** a confirmation states the agent is still running and will be stopped, and names the session; only `y` confirms.
2. **Given** the user confirmed Delete of a running session, **When** the agent has ended, **Then** the row is gone, the selection moves to a neighbouring row, and saved state no longer holds the session.
3. **Given** an Exited session is selected, **When** the user triggers Delete and confirms, **Then** the row is removed without stopping anything.
4. **Given** any Delete, **Then** no file or directory outside the manager's saved state is created, modified, or deleted.
5. **Given** the confirmation is showing, **When** the user presses any key other than `y`, **Then** the session and saved state are unchanged.
6. **Given** the agent cannot be ended during Delete, **When** the forced end fails, **Then** the record is kept, an error notice says what failed and what remains, and nothing else changes.
7. **Given** a project whose only session was deleted, **When** the user triggers Remove on the project, **Then** the project can be removed (002 behavior), and while it still has any session (including an Exited one) Remove is refused with the session count.

---

### Edge Cases

- **Session limit**: counted over non-Exited sessions of all projects. Exited sessions do not count. The check runs when New session is triggered and again before the agent starts.
- **Name rules**: trimmed of surrounding whitespace first; 1–40 characters; ASCII letters, digits, hyphens; must start with a letter or digit. Uniqueness is within the project and ignores letter case, including against Exited sessions that still exist. The same name may exist in different projects.
- **Proposed name**: `session-<N>` with the smallest positive integer not already taken in the project (compared without regard to letter case).
- **Agent tool not installed**: the tool list is empty, New session is refused with a notice that restates that no supported agent tool is installed; nothing opens.
- **Agent tool removed from the machine after launch**: creation fails with an error that names the missing executable; nothing is created. Sessions already running with that tool stay live (liveness alone decides).
- **Project directory missing at creation time**: creation fails with an error naming the path; nothing is created. (Marking projects "missing" is a later slice.)
- **Session host fails to start the agent** (host error, no space): the error is shown verbatim, no session record remains, and nothing is left running.
- **Saved state cannot be written when creating**: the agent that was just started is ended, no row appears, and an error says nothing was created and what to do next.
- **Saved state cannot be written when stopping, deleting, or noticing an exit**: Stop and Exited detection keep the new status in memory and show an error notice; Delete is not applied (record stays) and says so.
- **Agent ends while the manager is closed**: shown as Exited at next launch; no bell, no notice.
- **Machine restarted**: every recorded session shows Exited; the user can delete them.
- **Agent ends between selecting Stop or Delete and confirming**: the action completes as if it had ended; Stop reports the session already ended; Delete removes the record.
- **Running agent the manager has no record of** (for example, saved state was damaged and replaced): not listed, not stopped, not disturbed; a new session whose derived handle collides with it takes the next free id instead. Listing such sessions is a later slice.
- **Session host cannot be queried** (timeout, spawn error, unexpected output) during reconciliation or polling: statuses stay as they were and an error notice is shown; nothing is marked Exited.
- **Manager runs inside the user's own tmux**: Attach and detach work; the user's tmux and its configuration are not changed.
- **Quit while a Stop or Delete is in progress**: the manager quits at once; the next launch shows the session's real state.
- **Two managers**: prevented by the walking skeleton's instance guard; unchanged.
- **Names of different sessions or projects that look alike** (same name in different projects, or differing only in letter case): each session is independently addressable; one never affects another's agent.
- **Creating from a folded project**: the group unfolds so the new row is visible and selected.
- **Terminal too narrow for a session row**: the row drops the tool column first, then truncates the name with an ellipsis, then clips at the right edge; it never wraps.
- **Terminal resized while the list is shown**: re-laid out; no new minimum size is added by this slice.
- **`Ctrl+C` while a form or confirmation is open**: quits the manager from there, discarding pending input and writing nothing (002 behavior); sessions keep running.
- **`Ctrl+C` while attached**: delivered to the agent; the manager does not quit.
- **Isolated workspaces, an initial prompt, automatic status beyond running/Exited**: not part of this slice; the isolated switch is off and disabled, the form has no prompt field, and every live session shows as Working.

## Requirements *(mandatory)*

### Functional Requirements

**Creation**

- **FR-001**: With a project header or one of its sessions selected, **New session** (`n`) MUST open one form with three fields: tool, name, and isolated workspace. Focus starts on the name field. `Tab` and `Shift+Tab` move focus between the tool and name fields (the disabled isolated-workspace switch is never focused); the name field edits like the 002 text inputs; `Enter` from any field confirms; `Esc` closes the form with nothing created or written. With no row selected (no projects), `n` does nothing.
- **FR-002**: The tool field MUST offer only supported tools that are installed. In this slice the only supported tool offered is Claude Code, installed when its executable is found as established by the walking skeleton. The lookup MUST run each time New session is triggered and again on confirm (nothing cached). When no supported tool is installed, New session MUST be refused with a notice and no form opens; when the tool is gone at confirm, creation fails with an error naming the missing executable and nothing is created.
- **FR-003**: The form MUST propose a name `session-<N>`, where N is the smallest positive integer for which no session of that project already has that name (compared without regard to letter case). The user MAY replace it.
- **FR-004**: After trimming surrounding whitespace, a session name MUST be 1 to 40 characters, consisting only of ASCII letters, digits, and hyphens, and MUST start with a letter or digit. Names MUST be unique within a project when compared without regard to letter case, counting Exited sessions. A violation MUST show an inline error on the name field naming the rule, MUST keep the form open with the text intact, and MUST create nothing. The name keeps the letter case the user typed.
- **FR-005**: The isolated-workspace switch MUST be shown off and disabled and MUST NOT accept input in this slice. The form has no prompt field.
- **FR-006**: The manager MUST refuse to create a session when the number of non-Exited sessions across all projects equals or exceeds the session limit (10; no setting exists yet, so the value is fixed). The refusal MUST state the limit, the current count, that nothing was created, and that the limit is changed in Settings (which arrives in a later release), and MUST open no form. The limit MUST be checked again just before the agent starts.
- **FR-007**: When the project already has at least one non-Exited session, the form MUST show a warning that the two agents will work in the same directory and share files. The warning MUST NOT block creation.
- **FR-008**: On confirm, the manager MUST start the agent tool exactly as the user would start it by hand: the tool's ordinary command with no extra arguments, with the project directory as its working directory, and with the environment of the manager process at confirm time (except `TERM`, `TMUX`, and `TMUX_PANE`, which the session host sets for its own terminals). Environment values MUST NOT be written to any file and MUST NOT appear in the command-line arguments of any process the manager starts. The manager MUST NOT pass, store, or read credentials; login and configuration remain the tool's own.
- **FR-009**: Creation MUST be all-or-nothing from the user's point of view. If the agent cannot be started, or the session record cannot be saved, no record remains, no agent is left running, and an error states what failed, that nothing was created, and what to do next, with the underlying message verbatim beneath. Before starting, the manager MUST check that the project directory exists and is a directory. The all-or-nothing boundary is the session host: once the host has accepted the session, the record exists, and an agent that then ends at once makes the session Exited (US1 scenario 7).
- **FR-010**: A successful creation MUST add the session to the end of its project's sessions (ordered by creation time), select it, unfold its project group if folded, and write saved state before showing the session as created. The session starts running and is shown as Working.

**Session rows and counts**

- **FR-011**: Sessions MUST be shown nested under their project header, indented, in order of creation. Each row MUST show, in order: a status symbol and label, the session name, the tool, and "project dir". Status MUST be conveyed by symbol and text, not by color alone. Rows MUST NOT wrap: they drop the tool column first, then truncate the name with an ellipsis, then clip.
- **FR-012**: In this slice a session is either Working (its agent is running) or Exited (it is not). Starting, Waiting, and Idle are not produced. Time in status is not shown.
- **FR-013**: The project header counts MUST come from the session records (non-zero for Working and Exited as applicable), replacing the zero-only provider of 002, and MUST be shown for folded groups as well. "No sessions" and the New session hint MUST appear only when the project has no sessions at all. Removing a project with any session, Exited included, MUST remain refused with the session count (002 behavior).
- **FR-014**: The manager MUST detect that an agent has ended and show the session as Exited within 2 seconds, without user action. A session that has become Exited never returns to running (no restart, revival, or fork). A session MUST be marked Exited only on a definitive answer from the session host (a successful listing in which its handle is absent or its process is dead, or the host's answer that no host server is running). Any other failure to query the host MUST change no status and MUST show an error notice. Liveness alone decides: a running agent stays live even if its tool's executable is no longer found. No notice is shown when an agent ends while the user is in the list; the row and header counts change.

**Attach and detach**

- **FR-015**: **Attach** (`Enter` on a running session row) MUST give the whole terminal to the agent within 500 milliseconds. The agent MUST receive all keyboard input (including `Ctrl+C`), every paste, and every terminal resize, except the detach key; mouse input reaches it as the session host forwards it. The private host MUST be run without the user's host configuration, with its prefix key and every default binding disabled, so the detach key is the only key it intercepts. The manager MUST NOT act on any input while attached other than the detach key. Attach MUST also work when the manager itself runs inside another session-host terminal (`TMUX` set).
- **FR-016**: The default detach key is `Ctrl+]`. While attached, a bottom line drawn by the session host MUST read `Ctrl+] Detach  <session name> · <project name>`; the agent gets the remaining rows. Pressing the detach key MUST return to the list within 500 milliseconds, with the same session selected, the terminal restored to the manager's screen, the list laid out for the current terminal size, and the agent still running.
- **FR-017**: When the agent ends while attached, the manager MUST return to the list with the session shown as Exited and a notice stating that the agent ended.
- **FR-018**: Attach on an Exited session MUST do nothing except show a notice that Exited sessions support only Delete. `Enter` on a project header does nothing.

**Stop**

- **FR-019**: **Stop** (`S`, Shift+s) on a running session MUST show a confirmation naming the session and stating that its agent will be ended. Only `y` confirms; every other key, including `n`, `Enter`, and `Esc`, MUST cancel with nothing changed.
- **FR-020**: On confirm, the manager MUST ask the agent to end the way closing its terminal would (the hang-up signal to the agent's process group), keeping the session's host entry in place until the agent has ended. If the agent is still running after a grace period of 5 seconds, the manager MUST force it to end (the kill signal to the same process group). If it is still running 2 seconds after the forced end, the session MUST stay non-Exited and an error notice MUST say what failed, that the session was left running, and what to do next. The list MUST stay responsive during the grace period. While a session is being stopped (by Stop or Delete), its row adds the marker `stopping…`, and Attach, Stop, and Delete on it show a notice and change nothing. Quitting during a Stop or Delete abandons the escalation, removes no record, and writes nothing more.
- **FR-021**: Stop MUST NOT change any file. An Exited session MUST refuse Stop with a notice that Delete is the only action left.

**Delete**

- **FR-022**: **Delete** (`X`, Shift+x, on a session row; on a project header `X` keeps its 002 meaning) MUST show a confirmation naming the session; for a running session it MUST also state that the agent is still running and will be ended first. Only `y` confirms; every other key cancels with nothing changed.
- **FR-023**: On confirm the manager MUST stop the agent if it is still running (as in FR-020) and, for an Exited session, end anything still present in the host under its handle, then remove the session record, write saved state, and move the selection to the next row in the list, or the previous one if none follows. If the agent cannot be ended or saved state cannot be written, the record MUST stay and an error notice MUST say what failed, what was left unchanged, and what to do next.
- **FR-024**: Delete MUST NOT create, modify, or delete any file or directory outside the manager's saved state. Isolated workspaces do not exist in this slice, so there are none to remove.

**Persistence and reconciliation**

- **FR-025**: Quitting the manager MUST NOT stop, signal, or alter any session and MUST NOT ask for confirmation. A manager crash, kill, or panic MUST NOT stop, corrupt, or detach any session.
- **FR-026**: Sessions MUST run only inside the manager's private session-host namespace introduced in the walking skeleton. The manager MUST NOT list, modify, or end anything outside it. Every session MUST have its own distinct handle in the host, derived from a numeric session id that is never reused (not from its name), and every host operation MUST address a handle by exact match, never by prefix or pattern. A derived handle already present in the host is skipped, not touched. The namespace name MUST be overridable by tests (a library parameter; binary-level tests use a per-test `TMUX_TMPDIR`) without adding any environment variable, flag, or file that oxherd itself reads.
- **FR-027**: Each session MUST be recorded with: a stable identifier, its project, its name, its tool, whether it is isolated (always no here), the handle linking it to the running agent, its last known status (Working or Exited), and its creation time. Saved state MUST NOT hold credentials, environment contents, prompt text, or agent output. Sessions MUST persist across restarts through the walking skeleton's saved-state mechanism (atomic writes, owner-only permissions, preserve-aside on damage). The format version becomes 3 and adds a never-decreasing session id counter; files of versions 1 and 2 MUST load as zero sessions and are not rewritten until the first change; a version-3 body that breaks a session rule (unknown project, duplicate id, case-insensitive duplicate name in a project, invalid name, unknown tool or status) is damaged. Status changes found in one liveness poll are saved in one write.
- **FR-028**: At launch, the manager MUST reconcile every recorded session with the agents actually running: running ones are shown live and can be attached; those with no process are shown Exited. If any status changed, saved state is written once; if that write fails, the reconciled statuses stay in memory and an error notice is shown. Reconciliation with 10 sessions MUST NOT delay interactivity beyond 1 second.
- **FR-029**: Running agents in the manager's namespace that have no record are neither listed nor touched in this slice.

**Keys, summary, and errors**

- **FR-030**: The one-line key summary MUST read exactly:
  - no projects: `a Add project  q Quit` (unchanged);
  - project header selected: `a Add project  n New session  ↑↓ Select  f Fold  r Rename  X Remove  q Quit`;
  - running session selected: `n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit`;
  - Exited session selected: `n New session  X Delete  ↑↓ Select  f Fold  q Quit`;
  - new-session form open: `Enter Create  Tab Next field  Esc Cancel`;
  - Stop confirmation: `y Stop  any other key Cancel`; Delete confirmation: `y Delete  any other key Cancel`;
  - text inputs and the Remove confirmation: unchanged from 002.
- **FR-031**: The selection MUST move through session rows as well as project headers with `↑`/`k` and `↓`/`j` (no wrap), and `f` on a session row MUST fold its project group and select that group's header. `r` on a session row does nothing. `n` on a session row opens the form for its project. `Ctrl+C` quits from every screen except while attached, and `q` typed into the name field is text, not Quit. Default keys MUST be identical on Linux and macOS and deliverable by common terminals without extra configuration.
- **FR-032**: Every user-facing error, refusal, and warning in this slice MUST state what failed, what was left unchanged, and the next available action, with underlying system messages verbatim beneath. The exact texts are those listed under Clarifications ("What do the session messages say?"). Notices (refusals, "already ended", "agent ended") disappear at the next key press other than Quit, as in 002.
- **FR-033**: The manager MUST NOT crash on any input to the form, on any failure of the session host, or on any state in which an agent vanishes at any moment; each case yields an error notice or a successful operation.
- **FR-034**: Session-host details stay out of the user's way: the manager MUST NOT change the user's other terminal sessions, MUST NOT store agent output, and MUST NOT log prompt text or agent output.
- **FR-035**: All behaviors above MUST be verifiable by automated checks decided by exit code, using fake agent executables, a throwaway session host per test, temporary directories, temporary state directories, and no person, no real terminal, no real agent tool, and no network. Clock, polling, and the grace period are controllable by tests. Tests leave no residue (no leftover hosts, processes, or directories).

### Key Entities *(include if feature involves data)*

- **Session**: One running or ended agent inside a project. Attributes: stable identifier; project; name (unique within the project without regard to letter case; ASCII letters, digits, hyphens); tool; isolated (always no in this slice); handle to the running agent; last known status (Working or Exited in this slice); creation time. Terminal state: Exited; the only remaining action is Delete.
- **Session handle**: The identifier linking a record to the agent running in the session host. Distinct for every session, derived from a numeric session id that is never reused, never from the name; always looked up by exact match.
- **Session form**: The transient input for New session: tool, name, isolated-workspace switch (disabled), plus the shared-files warning and inline name error.
- **Session limit**: The maximum number of non-Exited sessions across all projects; 10 in this slice.
- **Session row**: The list line of one session: status symbol and label, name, tool, "project dir".
- **Saved state (extended)**: The per-user saved state, format version 3, now also holding a never-decreasing session id counter and the ordered list of sessions; files of versions 1 and 2 load as zero sessions.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A developer can start an agent, from triggering New session to seeing the running row, in under 5 seconds by accepting the proposed name (two key presses).
- **SC-002**: The three stated acceptance scenarios (a name colliding only by letter case, an agent that exits immediately, quit and relaunch with a running session that can be attached) pass as automated checks in 100% of runs.
- **SC-003**: Attach and detach each complete within 500 milliseconds, and in 100% of automated runs the agent receives every input byte except the detach key, in order.
- **SC-004**: After the manager is quit or killed at any moment, 100% of running agents are still running, and after relaunch each shows the correct status (running, or Exited) with 10 sessions present, interactive within 1 second.
- **SC-005**: An agent that ends is shown as Exited within 2 seconds in 100% of automated runs.
- **SC-006**: An agent that ignores the end request is forcibly ended once the grace period elapses in 100% of automated runs; every refusal or failed end leaves the session list unchanged.
- **SC-007**: Stop and Delete leave every file in the project directory byte-for-byte unchanged in 100% of automated runs.
- **SC-008**: No two sessions in a project share a name when compared without regard to letter case, and no session can be created beyond the limit, in 100% of automated runs.
- **SC-009**: With 10 sessions, key feedback stays within 100 milliseconds and idle processor use stays under 2% of one core on average.
- **SC-010**: Every error, refusal, and warning in the stated scenarios contains what failed, what was left unchanged, and what to do next.
- **SC-011**: The same automated checks pass on Linux in the `autonomous` build container and on the CI macOS runner, with no platform-specific expected output for user-visible behavior.

## Assumptions

- **Scope**: No isolated workspaces (004), no automatic status detection beyond running/Exited (005), no initial prompt (007), no bell (006), no settings screen, no mouse, no "Unassigned" group, no view of an Exited session's last output, no "missing project" marking. Each of these is later work; this slice must not block it.
- **Status mapping**: A live agent is shown as Working because the product rule is that an unknown status resolves to Working, never Waiting. Starting, Waiting, and Idle counts stay zero until 005.
- **Detach key**: `Ctrl+]` is the conservative default (delivered by terminals on Linux and macOS and not used by the supported tool). Remapping arrives with settings. While attached the key is shown on screen so a user cannot be trapped.
- **Keys**: `n` New session, `Enter` Attach, `S` Stop, `X` Delete or Remove (upper case so a slip does not start a destructive action), `y` the only confirming key. These follow the pattern fixed in 002 and the product's default-actions table.
- **Session limit**: 10 is a constant here; the setting arrives in a later slice. The refusal names the Settings screen as the place it will be changed.
- **Name rules**: ASCII-only and a leading letter or digit are conservative choices so names can later become branch and folder names without escaping issues; the 40-character cap keeps rows readable.
- **Grace period**: 5 seconds before a forced end, and 2 seconds after the forced end before reporting failure; both injected as durations so tests control them.
- **Environment**: Agents start with the environment of the manager process at confirm time, not that of a host server that may have started earlier, and without environment values passing through files or command lines.
- **Liveness polling**: The manager checks which agents are still running about once a second; interval and clock are injected for tests.
- **Failure ordering**: Whether the record or the agent is created first is a plan decision; the user-visible rule is all-or-nothing (FR-009).
- **Shared-files warning**: Applies to any non-Exited session already in the project, since every session runs in the project directory in this slice.
- **Dependencies**: Builds on 002 (projects, session-count provider, saved state, key handling) and 001 (private session-host namespace, instance guard, tool detection, atomic saved state).
- **Environment of use**: A single developer on Linux or macOS with one manager instance per per-user state directory.
- **Out of autonomous scope**: Judging how the attached agent looks, and macOS terminal behavior beyond the CI runner, are not tasks in this feature.
