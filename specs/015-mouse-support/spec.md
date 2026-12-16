# Feature Specification: Mouse Support

**Feature Branch**: `feature/015-mouse-support`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/004-personalization/002-mouse-support.md (id 002, mouse-support). Use SPECIFY_FEATURE_DIRECTORY=specs/015-mouse-support. Use GIT_BRANCH_NAME=feature/015-mouse-support — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

- Q: Where does the on/off switch live, and what are its default and saved form? → A (source: FR-9.2 "on by default; can be turned off", DM-4 `mouse_enabled` default yes, J-7 settings order "theme, mouse, bell, ..."; 014 FR-002 which reserved this item for this slice): Settings gains a sixth item, "mouse", placed right after "theme" and before "bell". It is on or off, default on, changed with Enter or Space like the bell. It follows the same rule as every other setting: a change takes effect at once only together with its successful save; if the save fails the old value stays in force and on screen, with the same kind of message. The saved-state `settings` record gains `mouse_enabled`; the format advances from version 9 to version 10 on the 014 precedent (older files load with mouse on and are not rewritten until the first change; a version-10 file requires the field; a version-10 file read by an older oxherd is a newer file and is left untouched).
- Q: What does a click on a project header do besides fold or unfold? → A (source: FR-10.2; default): It also selects the header, so the keyboard and the mouse agree on what is selected. A click on a project header toggles fold exactly once; the status counts stay visible on a folded header.
- Q: What is a double-click, and what does it do on a header? → A (source: FR-10.2 "double-click attaches"; Constitution II "no wall-clock timing", so the window is injected; default): Two presses of the left button on the same session row within 500 ms, with no other mouse press between them. The first press selects the row (as a click); the second attaches, exactly as the keyboard Attach action does, with the same refusals and messages. A pair of presses on a project header folds or unfolds it once, not twice. A press on a different row, or a press after 500 ms, starts a new pair.
- Q: What does the wheel do, and what keeps the selection on screen? → A (source: scenario "scrolls with 25 sessions listed ... without moving the selection off-screen"; default): One wheel notch scrolls the visible list by 3 rows in that direction, stopping at the first and last row. When a scroll would push the selected row out of view, the selection moves to the nearest row that is still in view, so the selection is always visible. A list that fits on the screen does not scroll.
- Q: Which mouse input is ignored? → A (source: scope boundary "no drag-and-drop and no mouse-driven reordering"; FR-10.3 "destructive actions always require confirmation"; default): Only the left button press and the vertical wheel act, and only on the main list. Drags, releases, moves, the right and middle buttons, horizontal wheel, and any press outside the list rows (header line, key summary, notice line, empty space below the rows) do nothing and show no error. While Settings, a form, a text entry, or a confirmation is open, or while the terminal is too small for the list, mouse input does nothing, so a click can never confirm Stop or Delete or change a setting.
- Q: What does the agent tool receive, and what does "off" return? → A (source: FR-2.6 "the agent tool receives all keyboard and mouse input except the detach key" (a MUST with no mouse-setting condition); INT-4; scenario "turns mouse support off ... the terminal's own text selection works"; the session host's private tmux server already runs with tmux `mouse off`, which leaves a pane program's own mouse requests in force on the user's terminal; clarify review 2026-12-16): The setting governs only the manager's own use of the mouse, which happens only on the main list. With mouse support on, the manager asks the terminal for mouse reports while it shows the list; with it off, it asks for none, so the terminal keeps all mouse input on the list, including its own text selection. Before handing the terminal to a session, the manager always releases its own mouse reporting, whether the setting is on or off, and asks for it again on return to the list only if the setting is on. While attached, the manager neither requests nor consumes mouse input in either state: the agent tool gets the mouse exactly as in its own terminal (an agent that asks for mouse reports gets them; one that does not leaves the terminal's own text selection working). The setting does not block an agent tool's own mouse requests while attached, because FR-2.6 requires the agent to receive all mouse input. The session host keeps tmux `mouse off` on its private server (no change there), so tmux never takes clicks or the wheel for its own panes or scrollback. The setting is read each time the manager draws the list and each time it returns from a session, so a change is in force at the next draw, with no restart.
- Q: What if the terminal does not report mouse events, or refuses the request? → A (source: INT-4 failure handling "no mouse reporting means keyboard only"; Goal "no error"): The manager works keyboard-only, shows no error and no notice, and Settings still shows the saved value. No mouse event arrives, so nothing else changes.
- Q: Does leaving the manager hand the mouse back? → A (source: Constitution III "a manager crash, exit, or panic MUST NOT ... corrupt"; default): On quit, the manager releases the terminal's mouse reporting, so the shell the user returns to receives no stray mouse sequences. Sessions are unaffected either way.
- Q: In which screens can the mouse act? → A (source: FR-10.3; 014 FR-017 "no key of the main screen acts" in Settings; the existing screen modes; default): Mouse input acts only while the main list is shown with nothing open over it (the browse state). In every other state it does nothing: Settings, any text entry (add project, rename, session limit entry), the new-session form, Quick prompt, every confirmation (remove project, Stop, Delete, the Unassigned Stop and Delete), the workspace-creation-failed choice, the read-only last output of an ended session, and the too-small-terminal message. This is a single rule, testable by feeding a left press and a wheel notch in each of these states and asserting no change.
- Q: Does a mouse action dismiss the notices shown above the list? → A (source: existing behavior where any key pressed on the list dismisses the notices; FR-007 keyboard/mouse parity; default): A mouse event that acts (a left press on a row or header, or a wheel notch on a list that scrolls) dismisses the notices exactly as a key press on the list does. A mouse event that does nothing (move, release, drag, right or middle button, horizontal wheel, a press outside the rows, a wheel notch on a list that fits) dismisses nothing, so the existing "mouse does not dismiss" behavior for moves stays.
- Q: Which rows count as a "project header" for a click? → A (source: FR-10.2 "click on a project header folds or unfolds it"; FR-007 parity with the fold key; default): A left press on a project header row (including a missing project's) selects it and then does exactly what the fold key does on that row today: it toggles the saved fold state through the same save, with the same notice if the save fails or cannot be confirmed. The Unassigned group header belongs to no project and has never been selectable (008 R-14), so a press on it does nothing: no selection change, no fold, and no notice dismissed (amended after plan, A-MS2).
- Q: What happens after a double-click completes, and with a third quick press? → A (default, conventional pairing): A completed pair is consumed: the next press always starts a new pair, so a third press within 500 ms is a single click (it selects; on a header it toggles fold once). Attaching, returning from a session, opening any other screen, and a resize also clear the pending press.
- Q: Do modifier keys held during a click change it? → A (default): No. A left press with Ctrl, Alt, or Shift held is treated as a plain left press when the terminal reports it; many terminals keep Shift-click for their own text selection and do not report it, which is the terminal's behavior and needs no handling.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Select, fold, and open sessions by click (Priority: P1)

A developer who leans on the mouse looks at the list and clicks a session row: it becomes the selected row. They click the "api" project header: the group folds and still shows its status counts; another click unfolds it. They double-click a Waiting session: its agent interface opens, and when they press the detach key, they are back at the list with that session selected.

**Why this priority**: Select, fold, and open are the three jobs the mouse-leaning persona does all day (FR-10.2); without them there is no mouse support.

**Independent Test**: With an in-memory terminal and seeded sessions, feed left-button press events at computed row positions and assert the selection, the fold state, and the attach call. Feed a press pair with an injected clock inside and outside the double-click window. No terminal or person is needed.

**Acceptance Scenarios**:

1. **Given** the list shows several sessions and mouse support is on, **When** the user clicks a session row, **Then** that row becomes the selected row and nothing else changes.
2. **Given** the "api" project is unfolded, **When** the user clicks its header, **Then** the group folds, the header is selected, and it still shows the project's status counts.
3. **Given** the "api" project is folded, **When** the user clicks its header, **Then** the group unfolds and shows its sessions.
4. **Given** a Waiting session in the list, **When** the user double-clicks it, **Then** the agent interface opens for that session, and **When** the user presses the detach key, **Then** the list returns with that session selected.
5. **Given** a session was clicked, **When** the second press on the same row comes after more than 500 ms, or after a press on another row, **Then** it only selects and does not attach.
6. **Given** a project header, **When** the user double-clicks it, **Then** it folds or unfolds once, not twice.
7. **Given** a session that cannot be attached today (for example one that is no longer available), **When** the user double-clicks it, **Then** the same refusal or message as the keyboard Attach action appears, and nothing else changes.
8. **Given** the user presses the left button on the header line, the key summary, the notice line, or the empty space below the rows, **Then** nothing changes and nothing is shown.

---

### User Story 2 - Scroll the list with the wheel (Priority: P1)

A developer has 25 sessions across several projects, more than fit on the screen. They turn the wheel: the list scrolls by a few rows per notch. The selected row never disappears off the screen while they scroll.

**Why this priority**: A long list is unusable by mouse without scroll (FR-10.2), and a selection that vanishes breaks the keyboard flow that follows.

**Independent Test**: Seed 25 sessions on a short in-memory screen, feed wheel events, and assert the first visible row and the selected row after each. Assert the selected row is within the visible rows after every event.

**Acceptance Scenarios**:

1. **Given** 25 sessions listed and the first rows in view, **When** the user scrolls the wheel down one notch, **Then** the list moves 3 rows and the selected row is still in view.
2. **Given** the selected row is at the top of the view, **When** the user scrolls down, **Then** the selection moves to the nearest row still in view, never off the screen.
3. **Given** the list is at its last row, **When** the user scrolls down, **Then** nothing changes. The same holds at the first row when scrolling up.
4. **Given** a list that fits on the screen, **When** the user turns the wheel, **Then** nothing changes.
5. **Given** the user scrolled, **When** the user then presses a movement key, **Then** it moves the selection one row from where it is, and the view follows it as today.

---

### User Story 3 - Turn mouse support off and on in Settings (Priority: P1)

A developer who copies text from the terminal turns mouse support off in Settings. At once, clicking a row does nothing to the manager and the terminal's own text selection works. They turn it back on later, and clicks work again. The choice is kept across restarts. On a first run, mouse support is on.

**Why this priority**: The switch is the promise that mouse support never takes the terminal away from someone who wants it (FR-9.2); it is half of the feature.

**Independent Test**: With an in-memory terminal and a temporary state file, open Settings, turn mouse off, close it, feed a click, and assert the selection is unchanged and the terminal was asked for no mouse reports. Assert the state file holds mouse off, then start a new manager on it and assert it is still off.

**Acceptance Scenarios**:

1. **Given** a first run with no saved settings, **When** the manager starts, **Then** mouse support is on.
2. **Given** Settings is open, **When** the user looks at it, **Then** it lists six items with their values, "mouse" second, between theme and bell, and its key summary is unchanged in form.
3. **Given** mouse support is on, **When** the user selects "mouse" in Settings and presses Enter or Space, **Then** it shows off at once, is saved, and the manager asks the terminal for no mouse reports on the list from then on.
4. **Given** mouse support is off, **When** the user clicks a row, a header, or scrolls the wheel on the list, **Then** the selection, the fold state, and the view do not change, and the terminal's own text selection works.
5. **Given** mouse support is off, **When** the user turns it on, **Then** clicks, double-clicks, and the wheel work again from the next draw, without restart.
6. **Given** the user turned mouse support off, **When** the manager is quit and started again, **Then** Settings shows it off and the mouse still does nothing.
7. **Given** the save of the change fails, **When** the user confirms the change, **Then** the old value stays in force and on screen, and a message says what failed, that nothing was changed, and what to do next.
8. **Given** saved state from an earlier version with no mouse value, **When** the manager starts, **Then** it loads without loss, mouse support is on, and saved state is not rewritten until the first change.
9. **Given** mouse support is on or off, **When** the user attaches to a session, **Then** the manager has released its own mouse reporting before handing the terminal over, and on return to the list it asks for mouse reports again only if the setting is on.

---

### User Story 4 - Keyboard-only developers lose nothing (Priority: P1)

A developer who never touches the mouse, or whose terminal reports no mouse events, uses the manager exactly as before. Every action works from the keyboard, no mouse hint clutters the screen, and nothing shows an error about the mouse.

**Why this priority**: The primary persona is keyboard-first (FR-10.1, NFR-5.1); a mouse feature that costs keyboard behavior would be a regression for most users.

**Independent Test**: Run the existing keyboard scenarios with mouse support on and with it off, and assert identical results. Run a scripted session in which the terminal never sends a mouse event and assert no notice, no error, and no change. Feed mouse events while a form, a confirmation, Settings, and the too-small-terminal message are shown, and assert nothing happens.

**Acceptance Scenarios**:

1. **Given** the terminal never reports mouse events, **When** the user uses the manager, **Then** every action works from the keyboard and no error or notice about the mouse appears.
2. **Given** mouse support is on, **When** the user performs any action that the mouse can do (select, fold or unfold, attach, scroll), **Then** the same action is available from the keyboard with the key it has today, and no new key is required.
3. **Given** a form, a text entry, a confirmation (such as Stop or Delete), Settings, or the too-small-terminal message is open, **When** the user clicks or scrolls anywhere, **Then** nothing happens: no selection changes, no setting changes, no confirmation is given.
4. **Given** a drag, a button release, a mouse move, a right or middle click, or a horizontal wheel on the list, **When** it arrives, **Then** nothing happens and nothing is shown.
5. **Given** a terminal that refuses the request for mouse reports, **When** the manager starts, **Then** it works keyboard-only with no error, and Settings still shows the saved value.

---

### User Story 5 - The agent tool gets the mouse while attached (Priority: P2)

A developer attaches to a session. The agent tool receives mouse input as it would in its own terminal; the manager does not take clicks or the wheel for itself. On detach, the list gets the mouse back.

**Why this priority**: It completes the promise that attaching is transparent (FR-2.6), but the agent tools used today are keyboard-driven, so the value is lower than the list actions.

**Independent Test**: Attach to a fake agent that records the mouse input it receives, send scripted mouse input, and assert the fake got it and the manager did not act on it. Detach and assert the list handles a click again.

**Acceptance Scenarios**:

1. **Given** a session is attached (mouse support on or off), **When** the user clicks or scrolls, **Then** the agent tool receives that input as in its own terminal, and the manager does not act on it.
2. **Given** a session is attached, **When** the user presses the detach key, **Then** the list returns, mouse support is in the state the setting says (on or off), and a click on a row selects it.
3. **Given** the user quits the manager, **When** the shell prompt returns, **Then** the terminal has been released from mouse reporting and shows no stray mouse sequences. Sessions keep running.

---

### Edge Cases

- A press lands on a row that is partly clipped at the bottom of the list area: it selects that row; the view does not move.
- The user presses on a row, then the list redraws because a status changed or a session appeared, before the second press: a double-click is judged by the row's session identity, not its screen position. If the session moved, the pair still counts; if a different session is now under the pointer, it starts a new pair.
- The terminal is resized between two presses: the press pair is reset and positions are computed from the new layout.
- The user double-clicks a session while the session limit or a launch error would block something else: attach does not create sessions, so only attach refusals apply.
- The wheel arrives in a burst (a fast scroll): each notch moves 3 rows, the final view and selection are the same as if the notches arrived one at a time, and the selection is in view after each.
- A project header is folded while the selection is on one of its sessions: the selection moves to the header, as with the keyboard fold today.
- Mouse support is off and a session is attached: the manager requests no mouse reports, as in every attached state. If the agent tool asks for mouse reports itself, it gets them (FR-2.6); if not, whatever the terminal does with the mouse (text selection, its own scrollback) stays in force.
- A double-click is followed quickly by a third press: the completed pair was consumed, so the third press is a single click.
- A click acts while notices are shown above the list: the notices are dismissed as by a key press; a mouse event that does nothing leaves them.
- The manager is killed or crashes with mouse reporting on: the sessions keep running and the next start requests the setting again; a shell that shows stray sequences is the terminal's to reset (the manager releases mouse reporting on every normal exit).
- A terminal reports mouse events but the user has mouse support off: the manager never asked for them, so none arrive; if some arrive anyway, they are ignored.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: With mouse support on, a left-button press on a session row of the main list MUST select that row and change nothing else, except that it dismisses the notices shown above the list exactly as a key press on the list does. Ctrl, Alt, or Shift held during a reported press MUST NOT change its meaning.
- **FR-002**: With mouse support on, a left-button press on a project header (including a missing project's) MUST select the header and then do exactly what the fold key does on that row: fold it if unfolded or unfold it if folded, through the same save and with the same notice when the save fails or cannot be confirmed. A press on the Unassigned group header, which is not selectable, MUST do nothing: it MUST NOT change the selection, fold anything, or dismiss notices. A folded header MUST still show the project's status counts. A press pair on a header MUST fold or unfold it once.
- **FR-003**: With mouse support on, a double-click on a session row MUST attach to that session exactly as the keyboard Attach action does, with the same refusals and messages (including the read-only last output of an ended session). A double-click is two left-button presses on the same session (judged by session identity) within 500 ms with no other mouse press between them. A completed pair MUST be consumed, so a third press starts a new pair; attaching, returning from a session, opening any other screen, and a resize MUST clear a pending press. After the detach key, the list MUST return with that session selected.
- **FR-004**: With mouse support on, the vertical wheel over the main list MUST scroll the visible rows by 3 per notch, stopping at the first and last row. After every scroll the selected row MUST be in view: when a scroll would push it out, the selection MUST move to the nearest row still in view. A list that fits on the screen MUST NOT scroll.
- **FR-005**: Only the left-button press and the vertical wheel MUST act, and only on the main list. Drags, releases, moves, right and middle buttons, the horizontal wheel, presses outside the list rows, and wheel notches on a list that fits MUST do nothing, show nothing, and dismiss no notice. A wheel notch that scrolls MUST dismiss the notices as a key press on the list does. Drag-and-drop and mouse-driven reordering of projects MUST NOT exist.
- **FR-006**: Mouse input MUST act only while the main list is shown with nothing open over it. In every other state it MUST do nothing: Settings, any text entry (add project, rename, session limit entry), the new-session form, Quick prompt, every confirmation (remove project, Stop, Delete, Unassigned Stop and Delete), the workspace-creation-failed choice, the read-only last output of an ended session, and the too-small-terminal message. No click or wheel MUST confirm, cancel, or change anything there, and none MUST ever confirm a destructive action (FR-10.3).
- **FR-007**: Every mouse action MUST have a keyboard equivalent with the key it has today: select and scroll (movement keys), fold or unfold (the fold key), attach (the attach key). This feature MUST add no key, MUST NOT change any key's behavior, and MUST NOT make any action depend on the mouse (FR-10.1).
- **FR-008**: Mouse support MUST be on or off, default on. Settings MUST list it as the second of six items, after theme, shown with its current value and changed with Enter or Space like the bell. The settings screen's behavior for its other five items MUST stay as it is.
- **FR-009**: A change of the mouse setting MUST take effect at once and only together with its successful save. When the save fails, the old value MUST stay in force and on screen, and a message MUST say what failed, that nothing was changed, and what to do next. The setting MUST survive restart; saved state MUST stay atomic, owner-readable only, and loadable from every earlier version without loss and without a rewrite before the first change (older files load with mouse on).
- **FR-010**: With mouse support on, the manager MUST ask the terminal to report mouse events while it shows the list. With mouse support off, the manager MUST ask the terminal for no mouse reports while it shows the list, so the terminal keeps all mouse input there, including text selection. While a session is attached, in either state, the manager MUST neither request nor consume mouse input, and the agent tool MUST receive it as in its own terminal (FR-2.6); the setting MUST NOT block an agent tool's own mouse requests. The session host's private tmux server MUST keep tmux `mouse off`, so tmux takes no click or wheel for itself.
- **FR-011**: The setting MUST be read each time the list is drawn and each time the manager returns from a session, so a change applies without restart. The manager MUST release its mouse reporting before handing the terminal to a session (in either state), MUST ask for it again on return only if the setting is on, and MUST release it on every normal exit.
- **FR-012**: If the terminal reports no mouse events or refuses the request, the manager MUST work keyboard-only, MUST show no error or notice about it, and MUST keep the saved value unchanged.
- **FR-013**: A double-click window and wheel step MUST be deterministic under test: time is read through the injected timer, and no behavior depends on wall-clock timing (Constitution II).
- **FR-014**: This slice MUST NOT add key-binding settings, a help overlay, drag, selection by drag, context menus, hover effects, mouse use inside Settings or forms, or any network, telemetry, or external-tool access (Constitution VI). Behavior of every feature not named above MUST stay as before. The 014 rule that Settings lists no mouse item MUST be replaced by FR-008.

### Key Entities *(include if feature involves data)*

- **Settings**: the single saved record of the user's choices (the top-level `settings` record of saved state), extended with `mouse_enabled` (on or off; default on). Saved state version 10 holds the 014 attributes plus this one; the other attributes keep their meaning.
- **Mouse event**: one input from the terminal: a button press, a release, a move, a drag, or a wheel notch, with a screen position. Read, never stored. Only a left-button press and a vertical wheel notch can act.
- **Click pair**: the most recent left-button press on a session row or header, with its time, kept only in memory; it decides whether a second press is a double-click. It is dropped by any other press, by a completed double-click, by attaching or returning from a session, by opening any other screen, by a resize, and after 500 ms.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A click on a row, a click on a header, and the second press of a double-click on a session each show their result (selection, fold, or the attach starting) within 100 ms of the event. The agent interface after a double-click appears within the attach budget of SC-008 (500 ms), as for the keyboard Attach action. No click ever needs a key to finish it. (Amended after analyze: the attach itself follows the constitution's 500 ms attach budget, not the 100 ms feedback budget.)
- **SC-002**: With 25 sessions listed and any sequence of wheel notches, the selected row is in view after 100% of the notches.
- **SC-003**: With mouse support off, 100% of clicks and wheel notches on the list leave the selection, fold state, and view unchanged, and the manager asks the terminal for no mouse reports in 100% of list draws. In either state, the manager's own mouse reporting is released before 100% of attaches.
- **SC-004**: 100% of the actions that a click, double-click, or wheel can do can also be done from the keyboard, and the existing keyboard scenarios give identical results with mouse support on and off.
- **SC-005**: Over a run in which the terminal sends no mouse event or refuses the request, 0 errors or notices about the mouse are shown.
- **SC-006**: Over every state in which a form, a text entry, a confirmation, Settings, or the too-small-terminal message is open, 0 mouse events change anything, and 0 destructive actions are confirmed by a click.
- **SC-007**: The mouse setting is kept across quit and restart in 100% of runs, and a failed save changes nothing the user can see in force.
- **SC-008**: Interactive use with 10 sessions stays within the existing budgets (key feedback within 100 ms; status change visible within 2 s; attach and detach within 500 ms) with mouse support on or off.

## Assumptions

- **A-1**: The mouse acts only on the main list. Mouse use inside Settings and forms is out of scope here; the source asks only for select, fold, open, and scroll.
- **A-2**: The double-click window (500 ms) and the wheel step (3 rows per notch) are conservative defaults chosen here; the source gives neither. Both are constants that a later slice may expose.
- **A-3**: The detach key and the attach key keep their present values; "attach as the keyboard does" means the same action, so the same refusals (for example, a session no longer available) and the same return to the list with the session selected.
- **A-4**: The session host sets tmux `mouse off` on its private server, and this slice keeps it. With `mouse off`, tmux passes a pane program's own mouse requests and the resulting mouse input through to the user's terminal, which is "as in its own terminal" (FR-2.6); tmux's own mouse mode would instead take clicks and the wheel for pane selection and scrollback, so it stays off. No session host change is needed; the existing test that asserts `mouse off` stays. Only the session host gateway talks to tmux (Constitution III).
- **A-5**: The mouse request to the terminal is a standard terminal capability (INT-4); a terminal without it needs no detection, since no event arrives and nothing else changes. Tests use a scripted event source and an in-memory terminal, never a real terminal or a person (Constitution I and II).
- **A-6**: The saved-state version step from 9 to 10 follows the 014 precedent (006, 012, 014). An existing test that asserts Settings shows no mouse item is replaced by one that asserts the item described here.
- **A-7**: Quit, panic, and crash safety of sessions stays as before (Constitution III). Releasing mouse reporting on exit is best effort for the terminal's sake and never blocks or fails an exit.
- **A-8**: Out of autonomous scope (operator): a check on a physical macOS terminal and on the real terminal emulators the persona uses, for wheel direction and double-click feel. The platform-neutral logic is covered by unit tests, and the macOS CI runner builds the code (Constitution VII).
