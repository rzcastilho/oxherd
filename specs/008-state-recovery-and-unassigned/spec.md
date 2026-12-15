# Feature Specification: State Recovery and Unassigned Sessions

**Feature Branch**: `feature/008-state-recovery-and-unassigned`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/002-resilience/001-state-recovery-and-unassigned.md (id 001, state-recovery-and-unassigned). Use SPECIFY_FEATURE_DIRECTORY=specs/008-state-recovery-and-unassigned. Use GIT_BRANCH_NAME=feature/008-state-recovery-and-unassigned — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

Resolved by the clarify reviewer. "Derived" items cite their source; "Default" items are assumed conventional choices, recorded so plan, tasks, and tests can rely on them.

- **C-1 (Derived: code, `store::load`/`load_or_create`; constitution III)** Q: What counts as "damaged", and what is the preserved copy called? → A: Any read failure other than "file missing" (for example permission denied, a directory in its place) and any content that fails parsing, version checks, or validation is damaged. The copy is renamed in the same directory to `state.json.damaged-<UTC timestamp YYYYMMDDTHHMMSSZ>`; if that name is taken (including by a dangling link), `-2`, `-3`, … is appended. This behavior already exists and is kept; this slice adds the Unassigned listing after it.
- **C-2 (Derived: code, `LaunchError::StateFromNewerVersion`)** Q: Does a state file from a newer version list sessions under Unassigned? → A: No. A newer-version file is not damaged: launch stops with the existing message, the file is untouched, and nothing is listed. The earlier edge-case text saying such sessions are listed "in either case" was wrong and is corrected below.
- **C-3 (Derived: code, `Handle::of` / `oxherd-<id>` matching)** Q: What does "matching saved record" mean? → A: A host session matches when its host name equals the handle of any saved record, whatever that record's status (Exited included). Only host sessions whose name matches no record are Unassigned, so a session is never shown twice.
- **C-4 (Default)** Q: Can a host-lost message be raised by the last agent ending on its own? → A: No. The session host currently shuts itself down when its last terminal closes, which looks exactly like a lost host. The host-lost event MUST NOT fire when sessions end on their own, including the last one. It fires only when the host disappears while at least one session (recorded or Unassigned) was live at the previous successful check. How to tell the two cases apart is a planning decision. The conventional option is to keep the private host running when it has no terminals, so that "no host" can only mean the host was ended from outside. Test: a real private host whose single remaining agent exits on its own produces an Exited row and no host-lost message; ending the host process while one or more agents run produces the message.
- **C-5 (Default)** Q: When is the host-lost message shown again? → A: Once per loss. It re-arms only after a later check succeeds with a running host (for example after the user creates a new session). A second loss after that shows the message again. With no live session at the previous successful check, no message is shown, because there was nothing to lose.
- **C-6 (Default)** Q: What time in status do rows get when the host is lost? → A: Every row that changes to Exited takes the time of the check that observed the loss as its status start, and that is saved for recorded sessions.
- **C-7 (Default; consistent with existing notices)** Q: How are the host-lost and damaged-state messages dismissed? → A: Both use the existing notice area and are dismissed by the next key that is not Quit, like other one-time notices. Neither blocks the list or asks for a choice.
- **C-8 (Default)** Q: How is the Unassigned group shown and navigated? → A: It is a single group after all projects, with the header text `Unassigned` and the count of its rows. The header is a label: it cannot be selected or folded, and selection moves straight between its rows. Pointer input (clicking the header, double-clicking an Unassigned row to attach, FR-10.2) is out of scope for this feature: the manager has no mouse support, and every action here is keyboard-only (FR-027, SC-003). Rows are sorted by host name, with runs of digits compared as numbers (`oxherd-2` before `oxherd-10`).
- **C-9 (Default)** Q: What is shown for a host name that cannot be displayed? → A: Control and non-printable characters are each replaced with `?`, and then the existing truncation rules apply. Actions still target the exact host name.
- **C-10 (Default)** Q: How long does an Unassigned row stay after its session ends? → A: The manager keeps an ended Unassigned session in memory as an Exited row until the user deletes it or the manager quits. It is never saved, so it does not reappear on the next launch (A-3). Deleting an Exited Unassigned row removes it from the list, and removes it from the host too if the host still lists it.
- **C-11 (Default; derived from FR-10.3 and the existing Stop flow)** Q: Which keys and prompts apply to Unassigned rows? → A: Attach, Stop, and Delete use the same keys as for recorded sessions. Stop on an Exited Unassigned row shows the existing "only Delete applies" notice. The Delete confirmation is a single yes/no question (default No) with no workspace inspection, because no workspace is known. While attached, the status-line hint shows the host name in place of the session name and `Unassigned` in place of the project.
- **C-12 (Default; constitution VII, idle CPU budget)** Q: When does the periodic check look for Unassigned sessions? → A: Every periodic host check that runs also discovers Unassigned sessions. Checks keep running while any recorded or Unassigned session is live. The manager also runs a check right after any of its own actions that may leave an unrecorded terminal running (a failed create rollback, a failed host removal), so such a session appears within 2 seconds. When nothing is live, no periodic check runs, as today.
- **C-13 (Default)** Q: When can a host-reported time be used for time in status (FR-023)? → A: Only for a status found at launch that is Waiting or Idle. There it is the host's last-output time for that terminal, because the screen stops changing once the agent waits or finishes. For Working, Exited, and any status where the host gives no time, the time since launch is used. A host time is clamped so it is never earlier than the saved status start and never later than the launch time.
- **C-14 (Default)** Q: What is the time in status of an Unassigned session discovered while the manager runs? → A: The time of the check that discovered it. If the session is found at launch, the launch time applies; FR-023 and C-13 do not apply, because its status is always Working (FR-003).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Never lose a running agent after damaged saved state (Priority: P1)

A developer's saved-state file is damaged (a crash mid-edit by another tool, a disk problem, a manual edit gone wrong). They launch the manager. It opens with default settings, keeps the damaged file aside untouched, tells them once where that copy is, and lists every agent that is still running in the manager's private session host under a special **Unassigned** group. Nothing the agents were doing is interrupted.

**Why this priority**: This is the product's core promise: no running agent is ever lost from view. Without it, a damaged file silently orphans live, possibly expensive, agent work that the user can no longer reach through the manager. It is also the origin of every Unassigned session, so the other stories build on it.

**Independent Test**: With a fake session host that already holds two running sessions and a saved-state file containing invalid content, launch the manager against temporary state and assert: the damaged file is preserved byte for byte under a new name, defaults are loaded, one notice names the preserved copy, the list shows an Unassigned group with exactly the two sessions, and the fake sessions received no input and were not ended.

**Acceptance Scenarios**:

1. **Given** the saved-state file holds invalid content and two sessions are running in the manager's namespace, **When** the user launches the manager, **Then** it opens with default settings, reports once that the damaged copy was preserved and where, and shows both sessions under "Unassigned".
2. **Given** the damaged file was set aside on the previous launch, **When** the user launches the manager again, **Then** no damaged-state notice is shown, the defaults file loads normally, and any still-running sessions with no record are listed under "Unassigned" again.
3. **Given** the saved-state file holds invalid content and no session is running, **When** the user launches the manager, **Then** the damaged copy is preserved, the notice is shown once, and no Unassigned group appears.
4. **Given** the damaged copy was set aside, **Then** the manager never deletes, rewrites, or reads it again, and it is never overwritten by a later launch that finds damage.
5. **Given** the saved-state file cannot be read at all (for example a permissions failure), **When** the user launches the manager, **Then** the same recovery applies and the notice includes the underlying reason unchanged.

---

### User Story 2 - Act on a running session the manager has no record of (Priority: P1)

A running session exists in the manager's private session host but the manager has no saved record for it (because the state was damaged, or the record was lost another way). It appears in the **Unassigned** group, where the developer can attach to it to see what the agent is doing, stop it, or delete it. They can reach all three from the keyboard.

**Why this priority**: Showing an orphan without letting the user act on it would only make the loss visible. The three actions are the whole value of the group, and they depend on Story 1 only for how a session first becomes Unassigned; a manually orphaned session behaves the same.

**Independent Test**: With a fake session host that holds one running session with no record, launch the manager with valid saved state. Assert the Unassigned group lists it; feed key events for attach and assert the fake host was asked to attach to that session and the list returns on detach; feed Stop with confirmation and assert the session ended and shows Exited; feed Delete with confirmation and assert the session is gone from the host and the list, and that no file or directory anywhere was removed.

**Acceptance Scenarios**:

1. **Given** a running session has no saved record, **When** the manager launches (or its next periodic host check runs), **Then** the session appears under "Unassigned" with a name taken from the session host, without any notice that blocks the list.
2. **Given** an Unassigned session is selected, **When** the user triggers Attach, **Then** the user is attached to that session exactly as for a recorded one, and on detach the list is shown again with the same row selected.
3. **Given** an Unassigned session is selected, **When** the user triggers Stop, **Then** the manager asks for confirmation (default: do not stop); on confirm it ends the agent, the row shows Exited, and no other session is affected.
4. **Given** an Unassigned session is selected, **When** the user triggers Delete, **Then** the manager asks for confirmation (default: do not delete) and states that only the running session is removed and no files are touched; on confirm the session is ended if still running and removed from the list and from the host.
5. **Given** an Unassigned row is selected, **When** the user triggers an action that makes no sense for it (New session, Quick prompt, Fold project, remove project), **Then** it behaves as the action does on any non-project row: nothing opens and the key summary does not offer it.
6. **Given** the last Unassigned session is deleted or ends and is removed, **Then** the "Unassigned" group disappears from the list.
7. **Given** Unassigned sessions exist, **When** the user quits and relaunches the manager, **Then** the sessions are still running and are listed under "Unassigned" again; the manager never writes a record for them.
8. **Given** a new session is created while an Unassigned session occupies a session-host name the manager would otherwise use for the new one, **Then** the new session gets a different name and the Unassigned session is untouched.

---

### User Story 3 - A crash of the manager never affects agents (Priority: P1)

A developer has three agents working. The manager process is killed (crash, out-of-memory, closed terminal, signal). The agents keep working. When the developer relaunches the manager, all three are still running and show live status.

**Why this priority**: It is the central reliability promise (NFR-3.1) and the reason sessions live outside the manager. This story is largely a verification slice: the behavior exists since the MVP, and this slice makes it a guaranteed, tested scenario alongside the new recovery paths.

**Independent Test**: Launch the manager against a fake session host with three sessions that print scripted, changing screens. Terminate the manager process abruptly mid-run (no clean shutdown). Assert the host still holds all three sessions with no input received and none ended. Relaunch and assert all three rows show Running statuses following the scripted screens, and that no bell sounded for what changed meanwhile.

**Acceptance Scenarios**:

1. **Given** three agents are working under the manager, **When** the manager process is killed, **Then** all three agents keep running with their terminals intact and nothing is written to or ended in any of them.
2. **Given** the manager was killed, **When** it is relaunched, **Then** all three sessions are shown with their live status and no session is listed under "Unassigned".
3. **Given** the manager was killed in the middle of writing its saved state, **When** it is relaunched, **Then** either the previous valid state or the new valid state loads (never a mixture), no session is lost from view, and any session that cannot be matched to a record is listed under "Unassigned".

---

### User Story 4 - Be told when the session host disappears (Priority: P2)

While the manager is open, the session host ends (its process is killed, the machine's session service is stopped, the host is crashed). Every row changes to Exited, and the manager says plainly what happened, that it does not recover sessions automatically, and what the user can do next.

**Why this priority**: The sessions are gone in this case, so there is nothing to protect; but a list that keeps showing Working for dead agents, or that shows Exited with no explanation, leaves the developer guessing. It is secondary to protecting live agents.

**Independent Test**: With a fake session host holding recorded sessions, make its liveness query report that no host exists while the manager runs. Assert every row (recorded and Unassigned) is Exited on the next check, that one message appears stating what happened and what to do, and that the message does not repeat on later checks.

**Acceptance Scenarios**:

1. **Given** the manager is open with several sessions, **When** the session host ends, **Then** every row changes to Exited and a message says the session host is gone, that the sessions it held are lost, that oxherd does not recover them automatically, and what the user can do next.
2. **Given** the host-lost message has been shown, **When** later host checks still find no host, **Then** the message is not repeated and the list does not change again.
3. **Given** the host was lost, **When** the user deletes the Exited rows (keeping or removing workspaces as in the existing delete flow) and creates a new session, **Then** the manager works normally again with a new session host.
4. **Given** the host is lost, **Then** the saved records of the Exited sessions are kept (so the user can still delete them with their workspace choice) and workspaces on disk are untouched.
5. **Given** a single host query fails with an error (the host could not be asked, but did not report itself gone), **Then** no status changes and the existing "could not ask the host" notice applies; the host-lost handling only applies when the host reports it is gone.

---

### User Story 5 - Correct times and no false bell for changes made while closed (Priority: P2)

A session changed status while the manager was closed (for example an agent finished and became Idle, or asked a question and became Waiting). On the next launch the row shows the correct current status and, where it can be determined, how long it has been in that status. Where it cannot be determined, the row shows the time since the manager launched. The bell does not ring for any change that happened while the manager was closed.

**Why this priority**: It keeps the list honest after a close/reopen (journey J-4) and prevents a burst of bells on launch, but it refines rather than creates the recovery capability.

**Independent Test**: Save a state with a session recorded as Working since a known time, with a fake host whose session now shows an Idle screen. Launch the manager at a later injected time and assert the row shows Idle, the time in status equals the host-reported time when the fake provides one, or the time since launch when it does not, and that the injected bell counter is zero.

**Acceptance Scenarios**:

1. **Given** a session was Working when the manager closed and is Waiting or Idle at launch, **When** the manager starts, **Then** the row shows the new status and no bell sounds.
2. **Given** the session host can report when the session's terminal last produced output, **When** the status at launch is Waiting or Idle and differs from the saved one, **Then** the row shows the time in status computed from that time, clamped between the saved status start and the launch time (C-13).
3. **Given** the host cannot report such a time, **When** the status differs from the saved one, **Then** the row shows the time since the manager launched.
4. **Given** the status at launch equals the saved status, **Then** the saved start time is kept and the row continues counting from it.
5. **Given** a session is rediscovered as Unassigned, **Then** its row shows time since launch (or since the check that discovered it, when found while running) and no bell sounds (C-14).

---

### Edge Cases

- **A recorded session and an unmatched one share the host**: the recorded one stays under its project; only the unmatched one is Unassigned. Nothing is ever shown twice.
- **Many Unassigned sessions**: all are listed; the existing session limit continues to count only recorded sessions that are live, and Unassigned sessions never block or are refused by it. [Assumption A-5]
- **Unassigned session ends on its own**: its row shows Exited until the user deletes it; it is never silently removed.
- **A terminal in the namespace that already ended with no record**: it is not listed (only running sessions are rediscovered) and is left untouched. [Assumption A-3]
- **The host reports a session whose name the manager cannot show**: it is listed under a fallback label made from the host's own name for it; it is still attachable, stoppable, and deletable.
- **Damaged state and a missing host at once**: the host-unavailable rule at launch applies as before (explain and exit); because that check comes first, the damaged file is left exactly as it was.
- **Damaged state that cannot be set aside** (for example a read-only state directory): the manager explains what happened and why (underlying reason unchanged), leaves the file exactly as it was, and exits as it does for any unusable state location; it never deletes or overwrites the file and never loops on the failure.
- **State written by a newer version**: unchanged from the existing rule. It is not treated as damaged: launch stops with the existing message, the file is untouched, and no session is listed (C-2).
- **The last running agent ends on its own**: its row shows Exited as usual; no host-lost message appears, even if the session host shuts down as a result (C-4).
- **A host session whose name matches a record that is already Exited**: it belongs to that record, not to Unassigned (C-3).
- **Saved records exist and every host session is gone at launch (for example after a reboot)**: unchanged from the existing behavior: recorded sessions show Exited and no Unassigned group appears.
- **Window too narrow or short**: the Unassigned group header and rows follow the same truncation and layout rules as project rows; nothing wraps.
- **Quit while an Unassigned session runs**: needs no confirmation and stops nothing, as for any session.

## Requirements *(mandatory)*

### Functional Requirements

**Unassigned group**

- **FR-001**: The manager MUST list every running session in its private session-host namespace whose host name matches no saved record of any status (C-3) under a group named **Unassigned**, placed after all projects. The header shows `Unassigned` and the row count, is not selectable or foldable, and rows are sorted by host name with digit runs compared numerically (C-8). The group MUST NOT appear when there are no such sessions.
- **FR-002**: Unassigned sessions MUST be discovered at launch and on every periodic host check while the manager runs. Checks MUST keep running while any Unassigned session is live. A check MUST also run right after any manager action that may leave an unrecorded terminal running, so such a session appears within 2 seconds (C-12).
- **FR-003**: Each Unassigned row MUST show the session's name as given by the session host (non-printable characters replaced with `?`, C-9), its liveness-based status, and its time in status (C-14). Because its tool is unknown, its status MUST NOT be inferred from screen content: a running Unassigned session shows Working, and an ended one shows Exited and stays listed until deleted or the manager quits (C-10).
- **FR-004**: An Unassigned session MUST support exactly three actions: **Attach**, **Stop**, and **Delete**. All other session and project actions (new session, quick prompt, fold/unfold as a project, remove project) MUST NOT apply to it and MUST NOT be advertised in the key summary while an Unassigned row is selected.
- **FR-005**: Attach on an Unassigned session MUST behave exactly as for a recorded session, including detach returning to the list with the same row selected.
- **FR-006**: Stop on an Unassigned session MUST require confirmation that defaults to the non-destructive choice, end the agent (with the existing graceful-then-forced escalation), and leave the row as Exited with no other session affected.
- **FR-007**: Delete on an Unassigned session MUST require a single yes/no confirmation (no workspace inspection, C-11) that defaults to the non-destructive choice and states that the running session will be ended and no files will be touched. On confirm it MUST end the session if it is still running and remove it from the list and from the session host. It MUST NOT delete any file, directory, worktree, or branch (constitution IV; NFR-3.5).
- **FR-008**: The manager MUST NOT create a saved record for an Unassigned session, MUST NOT move it into any project, and MUST NOT restart it. Unassigned sessions are rediscovered on every launch.
- **FR-009**: Creating a new session MUST NOT reuse a session-host name that an Unassigned session occupies.
- **FR-010**: Unassigned sessions MUST NOT count toward, and MUST NOT be refused by, the session limit.
- **FR-011**: Discovering an Unassigned session MUST NOT send input to it, resize it, change it, or ring the bell.

**Damaged saved state**

- **FR-012**: When the saved-state file cannot be read or holds invalid content, the manager MUST start with default settings and no projects, MUST move the unreadable file aside under a new name without deleting or altering its contents, and MUST show one notice stating that the state could not be read, that defaults were loaded, and where the damaged copy was kept (plus the underlying reason, unchanged).
- **FR-013**: The damaged-state notice MUST be shown once: on the launch where the file was set aside. It MUST NOT reappear on later launches, and a later damaged file MUST NOT overwrite an earlier preserved copy.
- **FR-014**: If the damaged file cannot be moved aside, the manager MUST NOT delete, alter, or overwrite it, MUST NOT write new saved state over it, and MUST explain what happened, why (underlying reason unchanged), and what the user can do next before exiting, as it does for any unusable state location.
- **FR-015**: After a damaged-state launch, every running session in the namespace MUST be listed under Unassigned (FR-001), because no records exist to match.

**Manager crash safety**

- **FR-016**: Killing the manager process at any moment MUST NOT stop, write to, resize, or detach any session. On relaunch, sessions with saved records MUST appear under their projects with live status; none MUST be listed as Unassigned merely because the manager was killed.
- **FR-017**: Saved state MUST remain written atomically, so a kill during a write leaves either the previous or the new valid state readable.

**Session host lost while running**

- **FR-018**: When the session host reports that it no longer exists while the manager is open, the manager MUST change every session (recorded and Unassigned) to Exited on that check, with that check's time as the status start (C-6).
- **FR-018a**: Sessions ending on their own, including the last live one, MUST NOT be treated as host loss even if the session host shuts down as a result. The host-lost event applies only when the host disappears while at least one session was live at the previous successful check (C-4).
- **FR-019**: At that moment the manager MUST show one message (in the existing notice area, dismissed by the next non-Quit key, C-7) stating that the session host is gone, that the sessions it held are lost, that oxherd does not recover them automatically, and what the user can do next (delete the Exited sessions and create new ones; workspaces and branches of isolated sessions remain on disk).
- **FR-020**: The host-lost message MUST NOT repeat on subsequent checks that still find no host, and the list MUST NOT change again. It re-arms only after a later check finds a running host; a later loss then shows it again (C-5).
- **FR-021**: After host loss, saved records of the Exited sessions MUST be kept so the existing delete flow (keep or remove workspace) still works, and no workspace, branch, or project directory MUST be touched. Creating a new session afterwards MUST work normally.
- **FR-022**: A failed host query that does not state the host is gone MUST NOT change any status; it keeps the existing "could not ask the host" notice (distinct from FR-019).

**Changes while the manager was closed**

- **FR-023**: At launch, when a session's current status differs from its saved status, the row MUST show the current status. If the new status is Waiting or Idle and the session host reports the terminal's last-output time, the time in status MUST be computed from that time, clamped to no earlier than the saved status start and no later than launch. In every other case it MUST be the time since the manager launched (C-13).
- **FR-024**: When the current status equals the saved status, the saved start time MUST be kept.
- **FR-025**: No bell MUST sound for any status difference found at launch or for any discovery of an Unassigned session. Bells resume for transitions observed while the manager runs.

**Messages**

- **FR-026**: Every user-facing error, refusal, or warning of this feature MUST say what happened, what was left unchanged, and what the user can do next. The damaged-state and host-lost messages MUST name the exact preserved path or the concrete next step, respectively. No message MAY contain agent output or prompt text.
- **FR-027**: All of the above MUST be available from the keyboard alone, with identical behavior on Linux and macOS.

### Key Entities *(include if feature involves data)*

- **Unassigned session**: A running terminal in the manager's private session-host namespace with no matching saved record. It has a host-given name, a liveness status (Working or Exited), a time in status, and supports Attach, Stop, and Delete only. It is never saved and never belongs to a project.
- **Damaged copy**: The unreadable saved-state file, preserved under a new name next to the original location, never deleted or altered, referenced by one notice.
- **Saved record**: An existing entity (a session the manager knows about, with project, status, and status start time). Matching records against running sessions is what defines Unassigned.
- **Host-lost event**: The single transition, observed while the manager is open, where the session host reports it no longer exists; it causes every row to become Exited and one message.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After a manager crash with three agents working, 100% of the three agents are still running and visible with live status on relaunch, with zero input written to any of them.
- **SC-002**: With an invalid saved-state file and N running sessions (tested with N = 0, 2, and 10), the manager opens with defaults, shows exactly one damaged-state notice, preserves the damaged file with identical contents, and lists exactly N sessions under "Unassigned", in 100% of runs.
- **SC-003**: A user can reach and complete Attach, Stop, or Delete on an Unassigned session in no more than 3 key presses from the list (select, action, confirm), without using the mouse.
- **SC-004**: When the session host ends while the manager is open, all rows show Exited and the explanatory message appears within 2 seconds, and the message appears exactly once regardless of how long the manager stays open afterwards.
- **SC-005**: Zero bells sound for status changes that happened while the manager was closed, across a launch with at least five sessions whose statuses all differ from saved.
- **SC-006**: No file, directory, worktree, or branch is deleted by any step of this feature (Unassigned Delete, damaged-state recovery, host loss), verified by comparing the file system before and after.
- **SC-007**: Launch with 10 sessions (any mix of recorded and Unassigned) stays interactive within 1 second, and the periodic host check does not increase idle CPU beyond the existing 2%-of-one-core budget.

## Assumptions

- **A-1**: "Unassigned" is a presentation group only. Unassigned sessions are never persisted, so after any relaunch they are rediscovered rather than restored from state. Moving them into a project and restarting lost sessions are out of scope (per the source slice's scope boundary).
- **A-2**: All terminals in the manager's private namespace are treated as owned by the manager, whatever their names, because the namespace is dedicated to it (constitution III). Terminals outside it are never listed or touched.
- **A-3**: Only running terminals are rediscovered. An ended terminal in the namespace with no record is not listed and is left alone; deleting it is not this slice's concern.
- **A-4**: An Unassigned session's tool is unknown, so no status detection applies; the conservative rule from constitution V (unknown resolves to Working) gives Working while it runs, and Exited when it ends. Waiting and Idle never apply, so an Unassigned session never rings the bell.
- **A-5**: The session limit keeps its existing meaning for sessions the manager records; Unassigned sessions are not counted so a recovery situation never blocks the user from creating a new session.
- **A-6**: "Where it can be determined" for the time in status means the session host can report when a terminal last produced output, and the status found at launch is Waiting or Idle (C-13); otherwise the time since launch is used. How the host reports this is a planning concern, and the fake session host in tests scripts both answers.
- **A-7**: The existing behaviors this slice builds on are unchanged: the damaged copy is renamed aside with a timestamped name, atomic state writes, single-instance enforcement, the host-unavailable-at-launch exit, and the generic "could not ask the host" notice.
- **A-8**: After the host is lost, the manager does not try to detect a host that reappears by itself or reattach to it; a new session started by the user creates a fresh host, and the old rows remain Exited until deleted.
- **A-9**: Messages follow the constitution's error rule (what happened, what was left unchanged, what to do next). Their exact wording belongs to the plan and the tests that assert it.
- **A-10**: All checks run without a real terminal, real agent tools, or network: the session host and clock are faked, and the manager is "killed" in tests by dropping it without a clean shutdown.
