# Feature Specification: View an Exited Session's Last Output

**Feature Branch**: `feature/011-exited-session-output`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/002-resilience/004-exited-session-output.md (id 004, exited-session-output). Use SPECIFY_FEATURE_DIRECTORY=specs/011-exited-session-output. Use GIT_BRANCH_NAME=feature/011-exited-session-output — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

Resolved by the clarify reviewer. "Derived" items cite an authoritative source. "Default" items are assumed conventional choices; each is written into the requirements below.

- Q: Which keys act in the final output view (output present)? → A (derived, breakdown acceptance "typing does nothing except the detach key"): only the detach key. The Delete key, Esc, the quit key, Enter, and every other key do nothing in the output view. Delete is offered only on the "no longer available" message (FR-002, FR-005).
- Q: Which keys act on the "final output no longer available" message? → A (default; the message must offer Delete per breakdown, and a stray key must not throw away the only screen that explains the state): the Delete key opens the usual Delete question; the detach key or Esc returns to the list with the same row selected; every other key does nothing (FR-005, FR-007).
- Q: How long does the session host hold an ended session's output? → A (default; consistent with FR-2.10 / A-14 "Exited stays until Delete" and Principle III "tmux is the source of truth"): from the moment the agent ends until the user deletes the session or the host is lost (machine restart, host server ended). There is no timer. Delete releases the held output; after Delete the host holds nothing for that session (FR-018).
- Q: Does this apply to every way a session becomes Exited? → A (derived, FR-2.10 "An Exited session supports only viewing its last output and Delete"): yes. A crash, a normal tool exit, a failed launch, and a Stop all leave the output viewable. Only host loss removes it (FR-018).
- Q: How is the view drawn? → A (default; Principle II requires rendering testable on an in-memory backend, A-5 requires a snapshot): the manager reads the held output once, at Attach, as plain text, and draws it in its own UI. No terminal client is attached to the ended session (FR-013, FR-014).
- Q: What is "the end of the output" (FR-003) when the agent's screen has blank lines below its last text? → A (default; the cause is on the last non-blank lines): trailing blank lines are removed before the view picks its lines. The view shows the last lines that fit its height, ending with the last non-blank line (FR-003).
- Q: Does the host's own "pane is dead" marker count as output? → A (default; the spec shows "the text the agent last drew"): no. Any text the session host adds to mark an ended pane is not part of the final output, is never shown, and does not make an empty output count as present (FR-006, FR-020).
- Q: How does "no output" (FR-006) differ from "gone" (FR-005)? → A (default): the host still holds the session and its text, after removing host markers and whitespace, is empty: "no output". The host does not hold the session, cannot be reached, or the read fails or times out: "gone" (FR-005, FR-006).
- Q: What happens when the agent ends while the user is attached live, now that the host keeps ended sessions? → A (derived, the 003/005 behavior this feature says it does not change): unchanged. The live attach ends by itself and the list returns with the existing "The session is now Exited" message. The user never sits in a terminal client on an ended session (FR-019).
- Q: What does Stop on an Exited session say now that "only Delete is available" is no longer true? → A (default; keeps the existing message slot, fixes its text): `"<name>" has exited; press <Attach key> to view its last output, or <Delete key> to delete it.` With default keys: `"<name>" has exited; press Enter to view its last output, or X to delete it.` (FR-016).
- Q: Exact texts? → A (default; the breakdown fixes the phrase "final output no longer available"): view header `"<name>" — final output (read-only)` with key summary `<detach key> Back`; gone message `"<name>": final output no longer available. Press <Delete key> to delete it, or <detach key> to go back.`; empty message `"<name>": the agent ended without any output. Press <detach key> to go back.` Key labels follow the configured bindings (defaults Ctrl+], X, Enter) (FR-005, FR-006).
- Q: Does a held ended session count against the session limit or show up as a new session after a manager restart? → A (derived, FR-2.5 "non-Exited sessions", FR-7.3 reconciliation): it is Exited, so it does not count against the limit. After a manager restart, a held ended session of a recorded session shows Exited with its output viewable; one with no record follows the 008 Unassigned rule and is Exited too (FR-015, FR-018).
- Q: Q-9 (auto-hide or cleanup of old Exited sessions)? → A (derived, breakdown scope boundary + macro-spec A-14): out of scope; no automatic cleanup (FR-011).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read why an agent ended (Priority: P1)

A developer starts a Claude Code session. The agent exits at once with a login error. The row turns to Exited. The developer selects the row and presses Attach. The manager opens the agent's final output, including the login error text, in a read-only view. The developer reads the cause, presses the detach key, and returns to the list with the same row selected. They then decide to delete the session, or to fix their login first.

**Why this priority**: This is the whole point of the feature. Today an Exited session only says "only Delete is available". The developer must delete it blind or guess why it ended. A crash, a failed launch, and a missing login all look the same until the output is read.

**Independent Test**: With a fake session host that holds final output for an ended session, mark one session Exited, press Attach on its row, and assert the rendered view contains the held output text. Feed typing events and assert nothing reaches the session host. Feed the detach key and assert the list returns with the same row selected.

**Acceptance Scenarios**:

1. **Given** a session is Exited and the session host still holds its final output, **When** the user presses Attach on its row, **Then** the final output is shown and the view is read-only.
2. **Given** the final output is shown, **When** the user types any key other than the detach key (letters, Enter, arrows, paste, mouse input), **Then** nothing is sent to the session, the output is unchanged, and the view stays open.
3. **Given** the final output is shown, **When** the user presses the detach key, **Then** the main list is shown again with the same session row selected, and the session is still Exited.
4. **Given** Claude Code exits with a login error, **When** the row shows Exited and the user presses Attach, **Then** the login error text is visible in the output.
5. **Given** the final output is longer than one screen, **When** the view opens, **Then** the user sees the end of the output (the last lines are where the cause is).

---

### User Story 2 - Be told when the output is gone (Priority: P2)

A machine restart ends every session, and the session host no longer holds anything for them. The developer presses Attach on an Exited row anyway. The manager does not fail and does not show an empty screen. It says the final output is no longer available and offers Delete, which is the only thing left to do.

**Why this priority**: After a restart this is the most common case for an Exited session, and it must be handled clearly. It is second only because it adds no new capability: without it, the user would see the old "only Delete is available" message.

**Independent Test**: With a fake session host that holds no output for an Exited session, press Attach on its row and assert the message "final output no longer available" and the Delete key are shown. Press the Delete key and assert the normal Delete question opens for that session.

**Acceptance Scenarios**:

1. **Given** a session is Exited and the session host holds no output for it, **When** the user presses Attach, **Then** the manager shows "final output no longer available" and the Delete key.
2. **Given** that message is shown, **When** the user presses the Delete key, **Then** the same Delete question as on the list opens for that session, and answering it behaves as on the list.
3. **Given** that message is shown, **When** the user presses the detach key or Esc, **Then** the list is shown again with the same row selected and nothing is changed. **When** the user presses any other key (except the Delete key), **Then** nothing happens and the message stays.
4. **Given** the session host itself is unavailable or lost, **When** the user presses Attach on an Exited row, **Then** the same "final output no longer available" message is shown; the manager does not crash and does not hang.

---

### User Story 3 - See a failed launch's output (Priority: P2)

A developer creates a session with a tool that fails to start (a bad install, a missing login, a wrong flag). The session becomes Exited right away. The developer presses Attach and reads what the tool printed before it died.

**Why this priority**: A failed launch is the case where the developer has the least context. The session may have lived only a moment, so the output must be kept for it as for any other Exited session.

**Independent Test**: With a fake agent that prints an error and exits at launch, create a session, wait for the injected clock to reach the Exited state, press Attach, and assert the fake agent's error line is shown.

**Acceptance Scenarios**:

1. **Given** the tool fails at launch and the session becomes Exited, **When** the user presses Attach on the row, **Then** the tool's last output is shown read-only.
2. **Given** a session of an isolated project whose tool failed at launch and whose untouched workspace was removed automatically, **When** the user presses Attach, **Then** the output is still shown; removing the workspace does not remove the output.

---

### User Story 4 - Exited sessions stay, and stay Exited (Priority: P3)

Exited sessions keep their place in the list until the user deletes them. There is no timer and no age limit. The only actions on an Exited session are viewing the output and Delete. Quick prompt is refused as before.

**Why this priority**: These rules already hold for the list today. This story keeps them true when the new view is added and pins them with tests, so the new view cannot become a way to restart or write to an ended session.

**Independent Test**: Advance the injected clock by a very long time with an Exited session in the list and assert the row is still present. Press Quick prompt on the Exited row and assert the refusal message and that nothing is sent to the session host. Assert no key from the output view starts, revives, or forks a session.

**Acceptance Scenarios**:

1. **Given** an Exited session, **When** any amount of time passes (the clock is advanced by days), **Then** the row is still in the list and still Exited.
2. **Given** an Exited session is selected, **When** the user presses Quick prompt, **Then** the send is refused with the existing message, and nothing is sent to the session host.
3. **Given** the final output view or the "no longer available" message is open, **When** the user presses any key, **Then** no new session is created and no session changes status.
4. **Given** an Exited session is selected, **When** the user looks at the key summary, **Then** it offers Attach (to view the output) and Delete, and does not offer Stop.

---

### Edge Cases

- **Output was never produced**: the agent exited before printing anything. The view says there was no output, and is not mistaken for "no longer available".
- **Output with terminal control sequences** (colors, cursor moves): shown as the readable text the agent drew; control sequences never change the manager's own screen or the user's terminal.
- **Output changes after the view opens** (the host drops it while it is shown): the view already open stays open until the user detaches; the next Attach shows the "no longer available" message.
- **Session deleted while its output is viewed**: not possible from the view except through the Delete key; the Delete key opens the usual question and the result is as on the list.
- **Unassigned Exited sessions** (feature 008): they get the same view and the same message as project sessions.
- **Session of a missing project directory** (feature 010): viewing the output does not need the directory and works as for any Exited session.
- **Narrow terminal**: the output is clipped to the width of the view; nothing is wrapped into the manager's own key summary.
- **Status read while attached**: when an agent ends while the user is attached live, the live attach still ends by itself and the existing "session is now Exited" message is shown (FR-019); this feature only changes what Attach does the next time.
- **Output with trailing blank lines**: the agent printed an error near the top and left the rest of its screen blank; the view ends at the error line, not at blank lines (FR-003).
- **Stopped session**: a session ended by Stop keeps its output viewable like any other Exited session (FR-018).
- **Manager restarted while the host keeps running**: held output is still viewable after the manager starts again (FR-018).
- **Many Exited sessions**: each holds its own output; opening one never shows another's.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: When the user presses Attach on an Exited session and the session host still holds its final output, the manager MUST show that output in a read-only view.
- **FR-002**: The read-only view MUST accept no input for the session: no typed text, no pasted text, no mouse input, and no key may reach the session host. The detach key is the only key that acts in the view (FR-004); every other key, including the Delete key, Esc, Enter, and the quit key, does nothing and leaves the view open. The view header reads `"<name>" — final output (read-only)` and its key summary offers only `<detach key> Back`.
- **FR-003**: The view MUST open at the end of the output, so the last lines are visible first. Trailing blank lines are removed first; the view then shows the last lines that fit its height, ending with the last non-blank line. Scrolling is not offered (A-9).
- **FR-004**: The user MUST be able to leave the view with the same detach key used for live sessions, and the main list MUST then show the same session selected.
- **FR-005**: When the session host no longer holds the output for an Exited session (for example after a machine restart, or when the host is unavailable), Attach MUST show "final output no longer available" and the Delete key, and MUST NOT show an empty or blank view. The text is `"<name>": final output no longer available. Press <Delete key> to delete it, or <detach key> to go back.` "Gone" means: the host does not hold the session, the host cannot be reached, or the read fails or times out. On this message the Delete key opens the Delete question (FR-007), the detach key or Esc returns to the list with the same row selected, and every other key does nothing.
- **FR-006**: When an Exited session had no output, the view MUST say so, distinctly from FR-005: `"<name>": the agent ended without any output. Press <detach key> to go back.` "No output" means the host still holds the session and its text, after removing host markers (FR-020) and whitespace, is empty. Keys behave as in FR-002.
- **FR-007**: From the "no longer available" message, the Delete key MUST open the same Delete question as on the list, with the same options and the same results.
- **FR-008**: A session whose tool failed to start MUST become Exited and its last output MUST be viewable under FR-001, including when an untouched workspace was removed automatically.
- **FR-009**: An Exited session MUST support only viewing its last output and Delete. It MUST NOT be restarted, revived, forked, stopped, or sent input; no key in the view or in the message MAY create or change a session.
- **FR-010**: A Quick prompt on an Exited session MUST be refused as today, with the existing message, and the text MUST be kept in the input so the user can copy it (EC-4.1).
- **FR-011**: Exited sessions MUST stay in the list until the user deletes them. The manager MUST NOT hide, age out, or remove them automatically.
- **FR-012**: The manager MUST NOT store, copy, or log the output. The output shown is whatever the session host still holds at the time of Attach, and it is held in memory only for as long as the view is open.
- **FR-013**: Attach on an Exited session MUST NOT start any process, change the session's recorded state, or change the workspace.
- **FR-014**: Terminal control sequences in the output MUST NOT affect the manager's own screen or the user's terminal; the output is shown as the text the agent last drew.
- **FR-015**: Unassigned Exited sessions MUST get the same view and message as project sessions.
- **FR-016**: The key summary for a selected Exited session MUST offer Attach and Delete, and MUST NOT offer Stop. The message that today says only Delete is available (when Attach is pressed on an Exited row) is replaced by the behavior in FR-001, FR-005, and FR-006. Stop on an Exited session still shows a message (M-S-EXITED), with its text changed to `"<name>" has exited; press <Attach key> to view its last output, or <Delete key> to delete it.` (defaults: Enter, X).
- **FR-017**: The view and the message MUST be readable at a narrow terminal width and MUST NOT overlap the key summary. Output lines are clipped to the view width, not wrapped.
- **FR-018**: The session host MUST hold an ended session's final output from the moment its agent ends, by any cause (crash, normal exit, failed launch, Stop), until the user deletes the session or the host is lost. There is no timer. Holding the output MUST survive a manager exit and restart (Principle III). Delete MUST release the held output: after Delete the host holds nothing for that session. A held ended session is Exited: it does not count against the session limit (FR-2.5) and is never classified as Working, Waiting, or Idle.
- **FR-019**: When the agent ends while the user is attached live, the live attach MUST still end by itself and the list returns with the existing "The session is now Exited" message, as before this feature. Keeping ended output on the host MUST NOT leave the user in a terminal client on an ended session.
- **FR-020**: Any text the session host itself adds to mark an ended pane (for example a "pane is dead" line) MUST NOT be shown as output and MUST NOT count as output for FR-006.

### Key Entities

- **Exited session**: A session whose agent process has ended. Terminal status; only viewing the last output and Delete apply. Unchanged by this feature, except that Attach on it now does something.
- **Final output**: The last text the agent drew before it ended. Owned by the session host, not by the manager. May be present, absent (never produced), or gone (the host no longer holds it).
- **Final output view**: A read-only screen showing the final output, with the detach key to leave. It holds the output only while open.
- **"No longer available" message**: A screen that says the final output is gone and offers Delete and the detach key. It stands in for the view when the output is gone.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For an Exited session whose output the host still holds, the developer sees the cause (the final output text) within 500 ms of pressing Attach, with no other step.
- **SC-002**: In 100% of automated runs, no key typed in the read-only view reaches the session: the host receives zero input writes while the view is open.
- **SC-003**: In 100% of automated runs, pressing Attach on an Exited session whose output is gone shows "final output no longer available" and the Delete key, never a blank screen and never a crash.
- **SC-004**: The developer returns from the view to the list, with the same row selected, in one key press, within 500 ms.
- **SC-005**: Each of the three scripted cases (login error, failed launch, machine restart) is covered by an automated end-to-end test that passes with an exit code.
- **SC-006**: Zero Exited sessions are removed or hidden by the manager across any simulated span of time; only a user Delete removes one.
- **SC-007**: No output text is present in saved state or in logs after a run in which output was viewed.

## Assumptions

- **A-1**: The session host holds an ended session's last screen until Delete or host loss (FR-018); a machine restart or loss of the host drops it. The manager only reads it, once per Attach, as plain text (FR-014). How the host is set up to keep it (today the host config sets `remain-on-exit off`, so an ended session's screen is dropped at once) is a planning decision, bound by FR-018, FR-019, and FR-020. Whatever the choice, the manager stores no output (FR-012), and the host's own memory is the only place it lives.
- **A-2**: "The detach key" is the one already used to leave a live session (default Ctrl+], remappable under FR-9.6). The view uses the same key, so a remapped key applies here too.
- **A-3**: "The Delete key" is the one already used on the main list (X by default, remappable). The message offers the same key.
- **A-4**: Delete from the message follows the existing Delete rules (confirmation, workspace choice, missing project handling). This feature adds no new delete behavior.
- **A-5**: The output shown is a snapshot taken when Attach is pressed. It does not update while the view is open, because the session has ended and nothing new can be drawn.
- **A-6**: How much of the output is available is whatever the host keeps (a screen, or a screen plus scrollback). The spec asks for the end of it to be shown first (FR-003) and nothing more.
- **A-7**: Q-9 (hiding or cleaning old Exited sessions) stays open and out of scope, so the conservative rule holds: no automatic cleanup (FR-011, A-14 of the macro-spec).
- **A-8**: Out of scope, as stated in the source: scrollback search, export of the output, and automatic hiding of old Exited sessions.
- **A-9**: Mouse input in the view is ignored (not forwarded). Scrolling the view with keys beyond showing the end of the output is not required.
- **A-10**: Depends on features 001–010: sessions and Exited status (003, 005), the Unassigned group (008), host-loss and restart recovery (008, 009), missing projects (010), and Quick prompt refusal (007).
