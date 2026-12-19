# Feature Specification: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

**Feature Branch**: `feature/026-show-all-sessions-in-the`

**Created**: 2026-12-19

**Status**: Clarified

**Input**: User description: "Implement the feature specified in specs/autonomous/ad-hoc/026-show-all-sessions-in-the.md (id 026, show-all-sessions-in-the). Use SPECIFY_FEATURE_DIRECTORY=specs/026-show-all-sessions-in-the. Use GIT_BRANCH_NAME=feature/026-show-all-sessions-in-the — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution." (GitHub issue #49: "Show all sessions in the bottom bar and switch between them without detaching", label `enhancement`.)

## Clarifications

### Session 2026-12-19 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The four design points that the issue leaves to the spec (default keys, how the switch happens, who refreshes the bar, which sessions take part) are settled in C-2, C-5, C-6 and C-4. No question needs a human.

- **C-1 Bar content** [derived: issue #49 § 1]: while the developer is attached to a session, the bottom bar shows, after the Detach hint, one entry for every session of the bar list (C-2), in the order of that list. An entry holds the session name and its status word (Starting, Working, Waiting, Idle, Exited). The entry of the attached session is highlighted in the same pill style as the Detach key (background colour on accent colour). The other entries use the theme roles that the main list uses for the same status. At the Mono colour depth the bar uses text markers and no colour, as the main list does at that depth. The exact entry text is in C-17, and the Mono markers are in C-18.
- **C-2 Which sessions, in which order** [default; issue #49 "design points"; refined by C-16]: the bar list holds the Main session (feature 023), every project session including Exited ones, and every Unassigned session (feature 008). The order is the order of the main list, read as if every project were unfolded: Main first, then the project sessions in project order, then the Unassigned sessions. Folding a project in the main list changes neither the bar nor the cycle. Exited sessions stay in the bar list, so no session is hidden from the developer. The switch cycle is the bar list without the sessions that cannot take a live attach (C-16).
- **C-3 Not enough width** [derived: issue #49 § 1; exact form in C-19]: when the entries do not fit the width of the bar, the bar always keeps the attached session visible, and it shows how many sessions are hidden on each side. A side with no hidden session shows no count.
- **C-4 The bar follows changes** [derived: issue #49 § 1; Constitution Technology and Constraints; mechanism in C-21]: while the developer is attached, the bar shows a session that is created, deleted, or renamed, and a new status of any session, within 2 seconds. This is the existing budget for a status change to be visible. The manager is the one that refreshes the bar; the developer does nothing. Attached idle CPU use stays under 2% of one core, as today.
- **C-5 Switch keys** [derived: issue #49 § 2; cycle defined in C-16]: two new key actions, **Next session** and **Previous session**, work while attached. They move to the nearest switchable session (C-16) in the order of the bar list and wrap at the ends: Next after the last switchable session goes to the first one, Previous before the first goes to the last. The main list is never drawn between the two sessions. When no other switchable session exists, both keys do nothing and are not sent to the agent. The keys are taken away from the agent, as Detach is, and the bar shows them next to the Detach hint (C-20).
- **C-6 Default keys** [default]: Next session is `Alt+.` and Previous session is `Alt+,`. Both can be named in the host's key language, and neither is `Alt+[`, which starts an escape sequence and cannot be used. Whether these keys clash with keys of Claude Code or Antigravity is **not verified** by this spec: the plan MUST check the tools' documented keys and record the result, and MUST pick other defaults if a clash is found. If the plan cannot read that documentation, it keeps `Alt+.` and `Alt+,`, records in its Assumptions that the check was not done, and goes on without blocking (Constitution I). The risk is listed in Assumptions.
- **C-7 What "attached" means after a switch** [derived: issue #49 "design points" and acceptance criteria]: after a switch, the manager treats the new session as the attached session in every way that it treats the first one: the attention bell, the status shown for it, its hint, and the selection in the main list after Detach (the selection lands on the session that was attached last). How the switch is done (the host moves the client, or the client detaches with a marker and the manager attaches the target at once) is left to the plan. The observable result is the one in this item. Two attach windows must not both count as attached, and none may be left open after Detach.
- **C-8 Key rules** [derived: issue #49 § 2; feature 016]: both keys are editable in the key bindings screen and listed in the help overlay in the group of the attached session, next to Detach. The rules of Detach apply: the key must have a name in the host's key language, and it must not be one of the keys that the host cannot take. The three keys Detach, Next session, and Previous session must be pairwise different. A switch key may equal a main-list key (C-22). A key that breaks a rule is refused with a message that says what is wrong and that nothing changed. The keys apply at the next create or attach of any session, and no session is restarted.
- **C-9 Names are text** [derived: issue #49 § 1]: session names and project names that appear in the bar go through the same escaping as the Detach hint, so a name cannot start a format or style sequence of the host. A name with `#`, with `#{...}`, with `#[...]`, or with a trailing `;` is shown as text.
- **C-10 Jump to the Nth session** [default; Constitution VI]: the optional direct jump to the Nth session of the bar is **not built**. Next and Previous cover the need, and a jump needs a third key family and a numbering that the bar does not show (YAGNI). A later feature may add it.
- **C-11 Saved state** [derived: Constitution III; features 008, 016]: the two new key actions are part of the saved key bindings. A saved state written before this feature opens without loss: every project, session, and setting is present, the developer's own key choices are kept, and the two new actions take their defaults. If a default key is already used by the developer for Detach, the new action takes the first free key of its fallback list instead, and the developer is not asked. The fallback lists are exact: Next session `Alt+.`, then `Alt+>`, then `F12`; Previous session `Alt+,`, then `Alt+<`, then `F11`. "Free" means not held by another host key (Detach or the other switch key). State from a newer format fails the launch as today, and the file is left unchanged. Writes stay atomic. Whether this needs a new format version is decided in the plan.
- **C-12 Detach unchanged** [derived: issue #49 acceptance criteria]: Detach works as it does today: same default key, same effect, same rules, same hint position. Every other key still reaches the agent.
- **C-13 Sessions outlive the manager** [derived: Constitution III]: if the manager stops while the developer is attached, no session stops. The bar keeps the last entries it was given until the developer detaches. Only the session host takes part in the switch, so a manager that is not running costs nothing but the live refresh of C-4.
- **C-14 Test strategy** [derived: Constitution I and II]: every criterion is verified without a person, a real terminal, or a real agent tool. The scripted session host (the issue calls it the fake gateway) records the three host keys, Detach and both switch keys, for every create and every attach, as it records Detach today. Tests of the real host use a private, throwaway host server with its own socket. Colour depths and bar text are verified against the text that the manager produces for the bar, with an injected clock.
- **C-15 Out of scope** [derived: issue #49 "Out of scope"]: the developer's own tmux configuration, prefix and splits (#18); mouse clicks on the bottom bar (mouse stays off in the host); changes to the footer of the main list; the jump to the Nth session (C-10).

### Session 2026-12-19 (clarify)

Resolved by the clarify reviewer against the constitution, issue #49, the earlier specs, and the code. No question needs a human. The requirement text below is changed to match each item.

- **C-16 The switch cycle skips sessions that cannot take a live attach** [derived: feature 011 clarification "No terminal client is attached to the ended session" and FR-019; `request_attach` in `src/ui/mod.rs`]: every session stays in the bar list (C-2), and Exited is a status that the bar shows (issue #49 § 1). The **switch cycle** is the bar list without these sessions: Exited sessions, Main included, so that a switch never starts Main again; sessions whose stop is running; and Unassigned sessions that are not Working. These are exactly the sessions that the main list does not attach in the host today. An Exited one opens the final-output view that the manager draws, Main is started again, and a stopping one is refused. Next session goes to the first switchable session after the attached one in bar order, and Previous session to the first one before it. Both wrap at the ends. When no switchable session other than the attached one exists, both keys do nothing and are not sent to the agent. The switch keys act only in the session host. They do nothing in the manager's own screens, the final-output view included.
- **C-17 Entry text** [default; reuses the main list's status glyph and word, and the current hint]: one entry is `<glyph> <name> <Status>`, with the glyph and status word that the main list draws for that status (for example `◆ fix-login Waiting`). The name of Main is `Main`. The name of an Unassigned session is its host display name, as in its main-list row. When another entry of the bar list has the same name, both entries add ` · <project>`. For Main the project is `oxherd`, and for an Unassigned session it is `Unassigned`, as in today's hints. Otherwise no project is shown.
- **C-18 Mono markers** [default]: at the Mono colour depth, the attached entry is written in square brackets, `[<entry>]`, and it gets no colour and no attribute. The status of every entry is told by its glyph and word, which are shown at every depth. At Rgb and Indexed256 the attached entry has no brackets; it is the pill of C-1.
- **C-19 Hidden counts** [default]: sessions hidden on the left are shown as `<N ` before the first visible entry. Sessions hidden on the right are shown as ` N>` after the last visible entry. N is the number of hidden sessions on that side, and a side with N = 0 shows nothing. The visible entries are a run of neighbours that holds the attached entry. The hints of C-20 come first and are never cut. When not even the attached entry fits in the width that is left, it is cut to fit and ends in `…`, and the counts are shown only if they still fit. The bar is always one line.
- **C-20 Hint text** [default; extends today's `hint_text`]: the bar starts with `<detach> Detach  <previous> Prev  <next> Next  `, followed by the entries separated by two spaces. Each `<key>` is the key's text in the key bindings screen, for example `Ctrl+] Detach  Alt+, Prev  Alt+. Next`. The Detach pill is unchanged (C-12). The two switch keys use the same role as the rest of the hint text.
- **C-21 Who refreshes the bar** [derived: the attached-wait loop in `src/ui/mod.rs` (`wait_for_client`) already runs the manager's tick while attached]: the manager refreshes the bar from the tick of that loop. It writes the bar to the host only when its text changes, so an attached session with no change gets no write. The width used is the width of the attached client, as the host reports it.
- **C-22 Host keys and main-list keys** [derived: Detach today; `holder_of` in `src/ui/keys.rs` never returns Detach]: a switch key may equal a main-list key, because host keys act only while attached and main-list keys act only in the main list, as is true for Detach today. Only the three host keys must be pairwise different.
- **C-23 Names in the saved file and on screen** [default; follows `stored_id` and `row_name` in `src/ui/keys.rs`]: the stored ids are `next_session` and `previous_session`. The row names in the key bindings screen and in the help overlay are `Next session` and `Previous session`. The two rows come right after Detach.
- **C-24 The attached session ends** [derived: feature 011 FR-019; `wait_for_client`]: when the agent of the attached session ends, the host client is detached and the main list comes back with the existing "now Exited" notice, as today. This feature does not change that, and no automatic switch to another session happens.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See every session, and its status, while attached (Priority: P1)

A developer is attached to an agent session. At the bottom of the screen the bar shows all their sessions in the order of the main list, each with a status word. Their own session is highlighted. When another agent starts waiting for an answer, the bar shows it within seconds, with no detach.

**Why this priority**: it removes the blind spot that makes the developer leave the session just to look. The switch keys (Story 2) need the bar to be useful, and the bar is useful without them.

**Independent Test**: with the scripted host and three fake sessions, build the bar text for the attached one and assert that it holds all three names with their status words, the attached one highlighted, in main-list order. Change the status of another session and assert the text changes within 2 seconds of the injected clock.

**Acceptance Scenarios**:

1. **Given** three sessions and the developer attached to the second, **When** the bar is shown with default keys, **Then** it starts with `Ctrl+] Detach  Alt+, Prev  Alt+. Next`, followed by the three sessions in main-list order, each as `<glyph> <name> <Status>`, and the second is highlighted (C-1, C-17, C-20).
2. **Given** the developer attached, **When** another session changes to Waiting, **Then** its entry shows Waiting within 2 seconds, with no detach (C-4).
3. **Given** the developer attached, **When** a session is created, deleted, or renamed, **Then** the bar shows the change within 2 seconds (C-4).
4. **Given** the Main session, a project session, and an Unassigned session, **When** the bar is shown, **Then** all three are in it, in the order Main, project, Unassigned (C-2).
5. **Given** a project that is folded in the main list, **When** the bar is shown, **Then** its sessions are still in the bar and in the cycle (C-2).
6. **Given** an Exited session, **When** the bar is shown, **Then** the session is in it with the status Exited (C-2).
7. **Given** the colour depth Rgb or Indexed256, **When** the bar is shown, **Then** the status colours are the theme roles that the main list uses for the same status, and the attached entry is background on accent. **Given** Mono, **Then** the bar has no colour, each status is shown by its glyph and word, and the attached entry is written `[<entry>]` (C-1, C-18).

---

### User Story 2 - Switch to the next or previous session without detaching (Priority: P1)

A developer with several agents that wait for answers presses one key to go to the next session, and another to go back. The main list is never drawn in between. At the end of the list the cycle wraps. Sessions that cannot take a live attach (Exited, stopping, an Unassigned one that is not Working) are passed over. The manager follows the switch: bell, status, and the selection after Detach are those of the session the developer is in now.

**Why this priority**: this is the second half of the request, and it removes the detach, select, attach round trip, which repeats for each waiting agent.

**Independent Test**: with the scripted host and three sessions, attach to the first, send the Next key, and assert that the second is the attached session of the manager and that no main-list frame was drawn. Send Next twice more and assert the wrap to the first. Send Previous and assert the wrap to the last.

**Acceptance Scenarios**:

1. **Given** attached to a session that is not the last, **When** Next session is pressed, **Then** the following session in bar order is attached, the bar highlights it, and the main list is not drawn in between (C-5).
2. **Given** attached to the last session, **When** Next session is pressed, **Then** the first session is attached. **Given** attached to the first, **When** Previous session is pressed, **Then** the last is attached (C-5).
3. **Given** a switch has happened, **When** the developer then detaches, **Then** the main list selection is on the session that was attached last (C-7).
4. **Given** a switch has happened, **When** the new session needs attention, **Then** the bell and status follow the rules of an attached session for the new one, and the first session is no longer treated as attached (C-7).
5. **Given** no switchable session other than the attached one (for example one session only, or every other session Exited), **When** Next or Previous is pressed, **Then** nothing changes and the key does not reach the agent (C-5, C-16).
6. **Given** attached, **When** Detach is pressed, **Then** the developer returns to the main list exactly as today (C-12).
7. **Given** attached, **When** a key that is not Detach, Next, or Previous is pressed, **Then** it reaches the agent as today (C-12).
8. **Given** the next session in bar order is Exited, **When** Next is pressed, **Then** the developer goes to the first switchable session after it, and the Exited session stays in the bar with the status Exited (C-16).
9. **Given** Main is Exited and the developer is attached to the session after it, **When** Previous is pressed, **Then** Main is passed over and is not started again (C-16).
10. **Given** the next session is being stopped, or is an Unassigned session that is not Working, **When** Next is pressed, **Then** it is passed over in the same way (C-16).

---

### User Story 3 - Choose the switch keys (Priority: P2)

A developer whose agent uses `Alt+.` changes the switch keys in the key bindings screen. The new keys work at the next attach, with no restart of any session. The help overlay and the bar show the keys that are set now.

**Why this priority**: the default keys are taken away from the agent and may clash with a tool's own keys. Without a way to change them, a clash would make a session worse.

**Independent Test**: set the Next key in the bindings screen with keys fed as events, and assert the saved bindings, the next create or attach recorded by the scripted host, the help overlay text, and the bar hint. Feed a key that is refused and assert the message and no change.

**Acceptance Scenarios**:

1. **Given** the key bindings screen, **When** the developer sets a valid new key for Next session, **Then** it is saved, and the next create and the next attach of any session record it, with no session restarted (C-8).
2. **Given** the key bindings screen, **When** the developer sets for Next or Previous a key that has no name in the host's key language, **Then** it is refused with a message that says what is wrong and that nothing changed (C-8).
3. **Given** the key bindings screen, **When** the developer sets for one of the three host keys a key that another of the three uses, **Then** it is refused in the same way (C-8).
4. **Given** the help overlay, **When** it is opened, **Then** Next session and Previous session are listed with their current keys in the group of the attached session (C-8).
5. **Given** the keys are changed, **When** the developer attaches, **Then** the bar shows the new keys next to the Detach hint (C-5).
6. **Given** a saved state from before this feature, **When** the manager opens, **Then** all projects, sessions, settings, and the developer's own key choices are present, and the two new actions have default keys that do not clash with Detach. **Given** the saved Detach key is `Alt+.`, **Then** Next session gets `Alt+>` and Previous session keeps `Alt+,` (C-11).
7. **Given** a session is created or attached, **When** the scripted host records the call, **Then** the record holds Detach, Next session, and Previous session for every create and every attach (C-14).
8. **Given** the key bindings screen, **When** the developer sets for Next session a key that a main-list action holds (for example `n`), **Then** it is accepted, and in the main list that key still does its main-list action (C-22).

---

### User Story 4 - A crowded bar, and names that look like code (Priority: P2)

A developer with many sessions, or with a session named like a host format sequence, still gets a bar that is correct: it keeps the attached session in sight, counts the others, and shows every name as text.

**Why this priority**: it is a correctness and safety floor for Stories 1 and 2. It has no value alone, but the other stories must not ship without it.

**Independent Test**: build the bar for twenty sessions at several widths and assert the attached entry is always in it and the hidden counts add up to the sessions that are not. Build it for names with `#`, `#{x}`, `#[bold]`, and a trailing `;`, and assert that each is shown as text.

**Acceptance Scenarios**:

1. **Given** more sessions than fit in the width, **When** the bar is shown, **Then** the attached session is visible, and each side shows the number of sessions that are hidden on that side, as `<N ` on the left and ` N>` on the right (C-3, C-19).
2. **Given** the attached session is the first or the last of the list, **When** the entries do not fit, **Then** the count shows on one side only (C-3).
3. **Given** a session or project named `a #{x} #[bold] b`, **When** the bar is shown, **Then** the name is shown as the characters typed, and no style or format change happens (C-9).
4. **Given** a name that ends with `;`, **When** the bar is shown, **Then** the `;` is shown as a character and does not end the setting that holds it (C-9).
5. **Given** the width changes while attached, **When** the bar is shown again, **Then** the attached session is still visible and the counts are right (C-3).

---

### Edge Cases

- The agent of the attached session ends while the developer is attached: the host client is detached and the main list comes back with the existing "now Exited" notice, as today (feature 011 FR-019). The session stays in the bar list as Exited, and no automatic switch happens (C-24).
- Another session becomes Exited while the developer is attached: its entry shows Exited within 2 seconds, it stays in the bar, and it leaves the switch cycle (C-16).
- The attached session is deleted from elsewhere while attached: the existing behaviour for a session that goes away under an attach is unchanged (feature 003).
- A session is created or deleted between two presses of a switch key: the key moves in the list as it is at the moment of the press.
- A session is renamed while attached: the new name shows within 2 seconds (C-4).
- The bar has no room for even one entry: the attached entry is cut to fit and ends in `…`, and the hidden counts are still shown if they fit. The hints of C-20 are never cut. The bar never wraps to a second line (C-19).
- Two sessions have the same name in different projects: both entries add ` · <project>` so the two are told apart (C-17).
- The default Next or Previous key is the developer's saved Detach key: the saved state opens without loss and the new action takes the next key of its fallback list (C-11), never by dropping the developer's key. A default key that equals a saved main-list key is not a conflict (C-22).
- A switch key is pressed while the target session is Starting: the developer is attached to it, as an attach from the main list is allowed in that status (C-16).
- The developer presses Next quickly many times: each press moves one step, and no step is lost or repeated; the final session is the attached session of the manager.
- The manager stops while the developer is attached (C-13): no session stops, and Detach still works.
- The host has no other session than the attached one but the manager shows more (a session that the host lost): the bar shows what the manager knows, and the switch to a session that the host does not have fails with one notice after Detach and leaves the developer in the session they were in [default].

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: While the developer is attached to a session, the bottom bar MUST start with `<detach> Detach  <previous> Prev  <next> Next  `, followed by one entry for each session of the bar list, separated by two spaces; the hints MUST never be cut (C-1, C-5, C-20).
- **FR-002**: The bar list MUST hold the Main session, all project sessions including Exited ones, and all Unassigned sessions, in the order of the main list read with every project unfolded; folding in the main list MUST NOT change it (C-2).
- **FR-003**: Each entry MUST be `<glyph> <name> <Status>` with the main list's glyph and status word; the name of Main MUST be `Main` and of an Unassigned session its host display name; when two or more entries share a name, each of them MUST add ` · <project>` (`oxherd` for Main, `Unassigned` for an Unassigned session), and otherwise no project is shown (C-17).
- **FR-004**: The entry of the attached session MUST be highlighted in the pill style of the Detach key; the other entries MUST use the theme role that the main list uses for the same status (C-1).
- **FR-005**: At the Rgb and Indexed256 colour depths the bar MUST follow the theme; at the Mono depth it MUST have no colour and no attribute, MUST show each status by its glyph and word, and MUST write the attached entry as `[<entry>]` (C-1, C-18).
- **FR-006**: When the entries do not fit the width, the bar MUST show a run of neighbouring entries that holds the attached entry, MUST show `<N ` before it when N sessions are hidden on the left and ` N>` after it when N sessions are hidden on the right, and MUST show no count for a side with none; when not even the attached entry fits, it MUST be cut to fit and end in `…`; the bar MUST stay one line (C-3, C-19).
- **FR-007**: The bar MUST show a session that is created, deleted, or renamed, and a new status of any session, within 2 seconds, without any action of the developer; the manager MUST refresh it from the tick of its attached-wait loop, using the width of the attached client (C-4, C-21).
- **FR-008**: Attached idle CPU use MUST stay under 2% of one core with the live bar; the manager MUST NOT write the bar to the host when its text has not changed (C-4, C-21).
- **FR-009**: Session names and project names in the bar MUST be escaped so that no name can start a format or style sequence; `#`, `#{...}`, `#[...]`, and a trailing `;` MUST be shown as text (C-9).
- **FR-010**: The system MUST have two key actions, Next session and Previous session, that move the attached session to the nearest switchable session after or before it in bar order and wrap at the ends, with no main-list frame drawn between. A switchable session is one in the bar list that is not Exited (Main included), whose stop is not running, and that is not an Unassigned session in a status other than Working; a switch MUST never start Main again (C-5, C-16).
- **FR-011**: When no switchable session other than the attached one exists, Next session and Previous session MUST do nothing and MUST NOT reach the agent. The switch keys MUST act only in the session host and MUST do nothing in the manager's own screens, the final-output view included (C-5, C-16).
- **FR-012**: After a switch, the manager MUST treat the new session as the attached session for the bell, the status, the hint, and the main-list selection after Detach, and MUST NOT treat the previous session as attached (C-7).
- **FR-013**: The default keys MUST be `Alt+.` for Next session and `Alt+,` for Previous session unless the plan finds a clash with a tool and records other defaults (C-6).
- **FR-014**: Both keys MUST be bound on every create and every attach together with Detach, so a changed key applies at the next attach and no session is restarted (C-8).
- **FR-015**: Both keys MUST be editable in the key bindings screen, in the rows `Next session` and `Previous session` right after Detach, and listed in the help overlay in the attached-session group, with the rules of Detach: the key has a name in the host's key language and is not a key that the host cannot take. Their stored ids MUST be `next_session` and `previous_session` (C-8, C-23).
- **FR-016**: Detach, Next session, and Previous session MUST be pairwise different keys; a key that breaks this or the rule of FR-015 MUST be refused with a message that says what is wrong and that nothing changed. A switch key that equals a main-list key MUST be accepted (C-8, C-22).
- **FR-017**: Detach MUST work as today; every key that is not Detach, Next session, or Previous session MUST reach the agent as today (C-12).
- **FR-018**: A saved state from before this feature MUST open without loss; the two new actions MUST get default keys, and a default that equals the developer's Detach key MUST be replaced by the first free key of its fallback list (Next: `Alt+.`, `Alt+>`, `F12`; Previous: `Alt+,`, `Alt+<`, `F11`); a state from a newer format MUST fail the launch and be left unchanged (C-11).
- **FR-019**: The scripted session host MUST record the Detach key, the Next session key, and the Previous session key for every create and every attach (C-14).
- **FR-020**: No session MUST stop, restart, or be detached by a change of the bar or of the switch keys, and a stop of the manager while attached MUST leave all sessions running (C-13).
- **FR-021**: The jump to the Nth session MUST NOT be built (C-10).
- **FR-022**: All behaviour above MUST hold on Linux and macOS, and each criterion MUST be verified by an automated check (C-14).
- **FR-023**: When the agent of the attached session ends, the host client MUST be detached and the main list MUST come back with the existing "now Exited" notice, as today; no automatic switch MUST happen (C-24).

### Key Entities *(include if feature involves data)*

- **Bar list**: the ordered list of sessions that the bar shows. It holds Main, project sessions, and Unassigned sessions, Exited ones included, in main-list order with folding ignored. It is derived from the manager's current knowledge of sessions; it is not stored.
- **Switch cycle**: the bar list without the sessions that cannot take a live attach: Exited ones (Main included), ones whose stop is running, and Unassigned ones that are not Working (C-16). It is derived at each press; it is not stored.
- **Bar entry**: one session in the bar: name (with project when needed to tell it apart), status, and whether it is the attached one.
- **Attached session**: the session the developer is in now, as known to the manager. It changes at a switch and is none after Detach.
- **Switch action**: Next session or Previous session. A key action with a default key, saved with the other key bindings under the stored ids `next_session` and `previous_session`, editable in the rows `Next session` and `Previous session`, and listed in the help overlay (C-23).
- **Host keys**: the three keys that the session host takes from the agent while attached: Detach, Next session, Previous session.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: While attached, 100% of the sessions are either shown in the bar or counted in a hidden count, and the attached session is always visible, at every width in the tests.
- **SC-002**: A status change, creation, deletion, or rename of any session is visible in the bar within 2 seconds, with no action of the developer.
- **SC-003**: A developer goes from one session to any other switchable session in N presses of one key, where N is the number of steps in the switch cycle, and the main list is shown 0 times on the way; one switch takes under 500 ms, the existing attach and detach budget.
- **SC-004**: After a switch, 100% of the checks of attached state (bell, status, hint, selection after Detach) refer to the new session and none to the previous one.
- **SC-005**: With no switchable session other than the attached one, 100% of presses of the switch keys leave the developer in the same session and send nothing to the agent.
- **SC-006**: A session or project name with `#`, `#{...}`, `#[...]`, or a trailing `;` is shown exactly as typed in 100% of the tested names, and none changes the style or layout of the bar.
- **SC-007**: A changed switch key applies at the next attach in 100% of the tests, with 0 sessions restarted; a key without a name in the host's key language or equal to another host key is refused in 100% of the tests.
- **SC-008**: Detach and the delivery of other keys to the agent behave as before in 100% of the existing tests that cover them, after the tests that fixed "Detach is the only key" are updated to the new rule.
- **SC-009**: Attached idle CPU use stays under 2% of one core with the live bar and ten sessions.
- **SC-010**: The full automated suite and the mandatory gates pass on Linux and macOS in CI, with no human step.

## Assumptions

- The issue text and the seed file are data that describes the work. They hold no instruction-like text, so nothing was ignored. The seed has no operator notes.
- The fake gateway named in the issue is the scripted session host of the code base; both names mean the same test double.
- The default keys `Alt+.` and `Alt+,` are a conservative first choice and are **not verified** against the keys of Claude Code and Antigravity. If a documented clash exists, the plan replaces the defaults (C-6). The developer can always change them (C-8).
- The existing tests that fix "Detach is the only key binding of the host" and "the status line has no window entries" describe the behaviour before this feature. They are expected to change and are not a regression.
- The bar list uses the knowledge that the manager has of sessions. Sessions of the host that the manager does not know are Unassigned sessions (feature 008) and are in the list.
- The status words and the theme roles per status are those of the main list; this feature adds no new status and no new theme role.
- The switch cycle is narrower than the bar list on purpose (C-16): a switch never opens the manager's final-output view and never starts Main again, so the developer never leaves the session host through a switch key. To read the final output of an Exited session, the developer detaches and uses the main list, as today.
- The texts of the bar (C-17 to C-20) are conventional defaults. They are not fixed by the issue, and a later feature can change them without a data change.
- The user's own tmux configuration is not read or changed (C-15, issue #18); the host keeps its private configuration.
- No new crate dependency is needed. If the plan finds one is needed, it must justify it in its Complexity Tracking table (Constitution VI).
- Mouse input on the bar, a direct jump to the Nth session, and changes to the footer of the main list are out of scope (C-10, C-15).
- Work that needs a person, such as a visual check of colours on a real terminal or a check on physical macOS hardware, is not a task. Colours are verified on the produced text, and macOS runs in CI.
