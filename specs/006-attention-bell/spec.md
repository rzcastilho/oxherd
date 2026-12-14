# Feature Specification: Attention Bell

**Feature Branch**: `feature/006-attention-bell`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/006-attention-bell.md (id 006, attention-bell). Use SPECIFY_FEATURE_DIRECTORY=specs/006-attention-bell. Use GIT_BRANCH_NAME=feature/006-attention-bell — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

- Q: Is a change displayed exactly 1 second after a bell inside or outside the coalescing interval? → A (source: 005 clarification "Observations run every 500 milliseconds", 005 FR-009 holding time, breakdown scenario "four sessions go Idle within one second, one bell"; default): Inside. Observations run every 500 milliseconds and a change is displayed one observation after it is first seen, so changes in the agents' output that are less than 1 second apart can be displayed on observations exactly 1 second apart. The interval is therefore closed: a qualifying change displayed at most 1 second after the last bell rings nothing; a qualifying change displayed strictly more than 1 second after it rings. With the 500-millisecond cadence this means the earliest next bell is on the third observation after a bell (1.5 seconds later). The interval is measured on the injected monotonic clock, never on wall-clock time, so a wall-clock jump cannot suppress or add a bell.
- Q: What exactly is "the manager's first refresh after launch" for FR-012, given that after launch 005 shows each row's saved status until a verdict has held for the holding time? → A (source: FR-6.5, EC-4.8, 005 clarification on saved status; default): The baseline is per session. For each session, the first displayed status decided by this run (the first verdict that held for the holding time, or Exited from liveness) is that session's baseline and never rings, however long it takes to arrive (for example after failed observations) and whatever saved status the row showed before it. Example: saved Working, agent now Idle: the row moves from Working to Idle at its first decision with no bell. Only changes from a status decided in this run can ring. Sessions created during the run start from Starting, which never rings.
- Q: How long after detach does a change of the previously attached session count as "first displayed right after detach" (FR-005)? → A (source: US2-3, FR-6.2; default): A qualifying change of the session the user was attached to is silent if it is displayed during the attach or within 1 second after the list is shown again (the holding time of 005 plus one observation, which covers a hold that started before detach). From 1 second after the list is shown again (exclusive), the session is an ordinary session (FR-007). Silent changes do not touch the coalescing interval (FR-009).
- Q: Does a session the user is stopping or deleting ring if its screen changes during the grace period (for example the agent shows its input prompt after the hang-up)? → A (source: 003 clarification on the `stopping…` marker; default): No. While a session's Stop or Delete is in progress (its row shows `stopping…`), none of its changes ring and none touch the coalescing interval. The user asked for that session to end, so a bell would be noise.
- Q: Where and how is the bell setting stored? → A (source: macro-spec DM-4 Settings, 005 FR-025 format-version rule, existing per-version required-field rule of the saved state; default for the shape): The saved-state format becomes version 6 (005 wrote version 5). The top level gains a `settings` record that, in this slice, holds one field, `bell_enabled` (`true` or `false`), named after DM-4 so the settings slice adds its other fields to the same record. Files of versions 1 to 5 load with `bell_enabled` = `true` and lose nothing. In a version-6 file the `settings` record and its `bell_enabled` field are required: an absent record or field, or a value other than `true`/`false`, makes the file unreadable under the existing rule (kept aside, defaults loaded, so the bell is on). Every write is version 6 and carries the `bell_enabled` value that was loaded.
- Q: While the user is attached, can the agent's own bell reach the terminal, and does that break FR-005 or FR-018? → A (source: 003 Attach shows the agent's own interface unchanged; constitution V "never modify the tools' own configuration"; default): FR-005 and FR-018 govern the manager's own output. While attached, the terminal shows the agent's interface through the session host exactly as in 003; if the agent itself prints a bell there, it reaches the terminal as part of that interface, and the manager neither adds to it nor filters it. Outside an attach, no agent output reaches the terminal except the sanitized preview of 005, so no agent bell can sound.
- Q: What happens if writing the bell character to the terminal fails? → A (source: INT-4 failure handling, FR-017; default): The bell is best-effort. A failed or partial bell write is ignored: no retry, no notice, no error, and no change to any other behavior. The attempt counts as a bell for the coalescing interval, exactly as a successful write would.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Hear it when an agent needs me (Priority: P1)

A developer has several agent sessions running and is working in another window. When an agent that was Working stops to ask something (Waiting) or finishes its turn (Idle), the manager sounds one terminal bell. The developer glances at the list, sees which session changed, and acts. No agent sits idle unnoticed.

**Why this priority**: This is the whole feature. Without the bell, attention depends on the developer looking at the list, which is the idle time the product exists to remove.

**Independent Test**: With fake agents that print scripted screens, an injected clock, and a recording stand-in for the terminal, drive a detached session from Working to Waiting, and another from Working to Idle. Assert exactly one bell is recorded for each change, within 2 seconds of the screen change, with no key press.

**Acceptance Scenarios**:

1. **Given** a detached session that is displayed as Working, **When** its displayed status becomes Waiting, **Then** exactly one bell sounds.
2. **Given** a detached session that is displayed as Working, **When** its displayed status becomes Idle, **Then** exactly one bell sounds, the same bell as for Waiting.
3. **Given** a change in the agent's output that leads to either transition, **Then** the bell sounds at the moment the row shows the new status, so at most 2 seconds after the change in the agent's output (including the holding time of 005).
4. **Given** a session that moves Working → Waiting → Working → Idle over time, with each status held long enough to be displayed and the changes more than the coalescing window apart (US3), **Then** one bell sounds for Working → Waiting and one for Working → Idle (two in total), and none for Waiting → Working.
5. **Given** a row that shows Working with the low-confidence marker `?`, **When** it becomes Idle or Waiting, **Then** one bell sounds (its status was Working).

---

### User Story 2 - Stay quiet for the session I am looking at (Priority: P1)

The developer is attached to session A, working in the agent's own interface. When A finishes its turn, the bell would only tell them what they already see. No bell sounds for A. When another session B changes in the same way at that moment, the developer does want to know: one bell sounds for B.

**Why this priority**: A bell for the session in front of the user is noise that trains them to ignore the bell. A bell for a different session while attached is the case where the cue matters most.

**Independent Test**: Attach to session A in a test with two fake agents. Script A to go Working → Idle and assert no bell. Script B to do the same and assert exactly one bell. Detach and assert no bell is added for A's earlier change.

**Acceptance Scenarios**:

1. **Given** the user is attached to session A, **When** A goes from Working to Idle, **Then** no bell sounds.
2. **Given** the user is attached to session A, **When** session B goes from Working to Idle at that moment, **Then** exactly one bell sounds.
3. **Given** the user is attached to session A and A went from Working to Waiting or Idle during the attach, **When** the user detaches and the list shows A's new status within 1 second after the list is shown again, **Then** no bell sounds for that change.
4. **Given** the user has detached from A, **When** A's change from Working to Idle is displayed more than 1 second after the list is shown again, **Then** one bell sounds (A is no longer the attached session).
5. **Given** the user is attached to A and B changes, **Then** the bell does not corrupt what the agent's interface draws, and B's row shows the new status on detach.

---

### User Story 3 - One bell when many agents finish together (Priority: P2)

Several sessions often finish at nearly the same moment (a batch of tasks ending, or statuses refreshed together). The developer needs one signal, not a burst. Transitions that arrive within a short interval produce a single bell, while every row still updates on its own.

**Why this priority**: A burst of bells is irritating and gives no extra information. It is secondary to having a bell at all.

**Independent Test**: Script four fake agents to go Working → Idle within one second. Assert exactly one bell and that all four rows show Idle with their own time in status. Script a further change after the interval and assert a second bell.

**Acceptance Scenarios**:

1. **Given** four sessions that go from Working to Idle within one second, **Then** exactly one bell sounds, and each of the four rows shows Idle (and the header counts follow) as it would without coalescing.
2. **Given** a bell has just sounded, **When** another bell-triggering transition is displayed at most 1 second after that bell (including exactly 1 second), **Then** no further bell sounds.
3. **Given** a bell has sounded, **When** a bell-triggering transition is displayed strictly more than 1 second after that bell, **Then** a new bell sounds.
4. **Given** the user is attached to A, **When** A (attached, so silent) and B change within the same second, **Then** exactly one bell sounds, for B; A's change neither rings nor shortens or extends the interval.
5. **Given** a continuing stream of transitions (one every 400 milliseconds for 10 seconds), **Then** no two bells are 1 second or less apart, every bell sounds at the observation that displays a qualifying change, and no bell is held back and sounded late.

---

### User Story 4 - No bell when nothing new needs me (Priority: P2)

The bell means "an agent that was working now needs you". It never sounds for a session that is just starting, for a session that exited, for statuses already true when the manager opened, or for flicker the list itself does not show.

**Why this priority**: A bell that cries wolf stops being trusted. These rules keep the signal meaningful, but they only matter once the bell exists.

**Independent Test**: Run a scripted matrix of every other status change, plus a relaunch against sessions whose screens changed while the manager was closed. Assert zero bells for each.

**Acceptance Scenarios**:

1. **Given** a session displayed as Starting, **When** it becomes Idle or Working, **Then** no bell sounds.
2. **Given** a session displayed as Starting, **When** it becomes Waiting (a blocking dialog at startup), **Then** no bell sounds (the status did not come from Working).
3. **Given** a session displayed as Waiting, **When** it becomes Idle (for example a dialog cancelled), **or** displayed as Idle and becomes Waiting, **Then** no bell sounds.
4. **Given** a session displayed as Waiting or Idle, **When** it becomes Working, **Then** no bell sounds.
5. **Given** any live session, **When** it becomes Exited, **Then** no bell sounds.
6. **Given** a session whose screen alternates between a working shape and an idle shape faster than the holding time of 005, **Then** the displayed status does not change and no bell sounds.
7. **Given** a session saved as Working became Waiting or Idle while the manager was closed, **When** the manager launches, shows the saved Working, and then displays its first decided status (Waiting or Idle), **Then** no bell sounds, and the row shows the status as in 005.
8. **Given** the manager is running, **When** a session gains or loses the `?` marker while the status stays Working, **Then** no bell sounds.
9. **Given** the user confirmed Stop or Delete of a Working session and its row shows `stopping…`, **When** its displayed status becomes Idle or Waiting before it ends, **Then** no bell sounds.

---

### User Story 5 - Turn the bell off, and degrade quietly (Priority: P3)

The bell is on by default. Whether it sounds is controlled by a bell setting kept in the manager's saved state. The screen to change the setting arrives later, so in this slice nothing in the interface changes it and the stored value is the default (on). If the terminal itself silences the bell, nothing breaks: attention falls back to the list alone.

**Why this priority**: Default-on covers the target behavior. The off switch and the silent-terminal fallback matter for correctness and for the settings slice that follows, but affect fewer users.

**Independent Test**: Load saved state with the bell setting off and assert no bell in any scenario above. Load a state without the setting, and a damaged state, and assert the bell is on. Run with a terminal stand-in that discards the bell and assert the list is unaffected and no error or notice appears.

**Acceptance Scenarios**:

1. **Given** no saved state, saved state written before this slice, or saved state that cannot be read, **Then** the bell setting is on and bell-triggering transitions ring.
2. **Given** saved state whose bell setting is off, **Then** no bell sounds for any transition, while rows, counts, preview, and time in status update exactly as before.
3. **Given** the bell setting is on and the terminal silences or ignores the bell, **Then** the manager shows no error, no notice, and no change in behavior; the list is the attention cue.
4. **Given** any run in this slice, **Then** the manager never changes the stored bell setting, and a state written by this slice keeps the value it loaded.

---

### Edge Cases

- **Several transitions in one observation**: transitions displayed together count as one burst; the bell sounds once if at least one of them qualifies and is not for the attached session.
- **Flicker**: the displayed status is smoothed by 005's holding time. The bell follows the displayed status only, never a raw observation.
- **Session host failure and recovery**: a failed observation changes no displayed status and produces no bell. Changes shown by the first successful observation afterwards follow the normal rules (so they coalesce into at most one bell).
- **Machine sleep and wake**: this slice does not detect sleep. Statuses refreshed after wake that qualify as transitions follow the normal rules and so produce at most one bell (EC-1.7). Suppressing the bell for transitions that completed during sleep is part of 002-resilience.
- **Manager closed**: no bell, no queued bell, and no record of missed transitions. On the next launch the list shows each session's current status (EC-4.8).
- **User detaches at the moment a session changes**: a session counts as attached for a change if the change is displayed during the attach or within 1 second after the list is shown again (FR-005).
- **Agent prints a bell character**: outside an attach, output from an agent never produces a bell; 005 removes control characters from what is shown, and only the manager's own rule produces a bell. While attached, the agent's own interface (including any bell it prints) reaches the terminal unchanged, as in 003; that is not a manager bell.
- **Stop or Delete in progress**: a session whose row shows `stopping…` never rings and does not touch the coalescing interval.
- **Bell write fails**: ignored silently; it counts as a bell for coalescing.
- **Wall-clock jump**: the coalescing interval uses the monotonic clock, so a clock change neither suppresses nor adds a bell.
- **The agent of any session ends**: Exited never rings, attached or not.
- **Bell while a form, confirmation, or notice is on screen**: the bell sounds as usual and the open form, input text, and selection are left as they were.
- **First qualifying change after a long quiet period**: sounds at once, never delayed to wait for possible others.

## Requirements *(mandatory)*

### Functional Requirements

**When the bell sounds**

- **FR-001**: The manager MUST sound one terminal bell when a session's displayed status changes from Working to Waiting, and when it changes from Working to Idle. "Displayed status" is the status of 005 after the holding time; the low-confidence marker does not change the status, so a Working row with `?` that becomes Waiting or Idle qualifies.
- **FR-002**: The manager MUST NOT sound a bell for any other change: Starting to anything, Waiting to Idle, Idle to Waiting, Waiting or Idle to Working, anything to Exited, or the gain or loss of the `?` marker or of the `slow start` text. It MUST NOT sound a bell for any change of a session whose Stop or Delete is in progress (row marked `stopping…`, 003), and such a change does not touch the interval of FR-008.
- **FR-003**: The bell MUST be the same single bell for Waiting and for Idle. This slice does not distinguish them, and it adds no desktop notification and no distinct sound per status.
- **FR-004**: The bell MUST sound when the row shows the new status, so no later than 2 seconds after the change in the agent's output (005 FR-004). A qualifying change MUST NOT be delayed to wait for others.

**Which session is quiet**

- **FR-005**: The manager MUST NOT sound a bell for the session the user is currently attached to. This covers a qualifying change of that session displayed during the attach or within 1 second after the list is shown again on detach (inclusive); a change displayed later follows FR-007.
- **FR-006**: While the user is attached to one session, qualifying changes in other sessions MUST still sound a bell, subject to FR-007.
- **FR-007**: After detach the previously attached session is an ordinary session: its later qualifying changes sound a bell.

**Coalescing**

- **FR-008**: Qualifying changes MUST be coalesced: after a bell sounds, qualifying changes displayed at most 1 second after it (inclusive) produce no further bell. A qualifying change displayed strictly more than 1 second after the last bell sounds a new bell. The interval is measured on the injected monotonic clock, is a constant, and is not a setting. No bell is deferred or queued. Qualifying changes displayed on the same observation count as one burst and ring at most once.
- **FR-009**: A change for the attached session neither sounds a bell nor starts, extends, or shortens the interval of FR-008.
- **FR-010**: Coalescing MUST NOT affect the list. Every row, the header counts, the time in status, and the preview update individually and on time, exactly as without the bell.

**Only while running, and launch**

- **FR-011**: The bell MUST sound only while the manager is running. Changes that happened while it was closed MUST NOT sound a bell and MUST NOT be remembered or replayed; the list shows each session's current status on launch (005).
- **FR-012**: For each session, the first displayed status decided by this run (the first verdict that held for the holding time of 005, or Exited from liveness) is a baseline and MUST NOT ring, however late it arrives and whatever saved status the row showed before it. Only a change from a status decided in this run can ring.

**The setting**

- **FR-013**: The bell MUST be on by default. Whether it sounds is controlled by a stored bell setting (on or off) in the manager's saved state. This slice adds no screen, key, or command to change it: the stored value is the default (on), and the manager never writes a changed value. When the value is off, no bell sounds in any situation of this specification.
- **FR-014**: The saved-state format version MUST be 6 (one over 005's version 5), and the saved state MUST carry a top-level `settings` record holding `bell_enabled` (`true` or `false`), named after DM-4 so later settings join the same record. Saved state of versions 1 to 5 MUST load without loss and with `bell_enabled` = `true`. Saved state that cannot be read follows the existing rule (kept aside, defaults loaded) and so loads with the bell on. In a version-6 file, an absent `settings` record, an absent `bell_enabled`, or a value other than `true`/`false` MUST make the file unreadable under the same rule. Every write is version 6 and carries the loaded `bell_enabled` value.
- **FR-015**: The setting MUST NOT hold any other bell data: the time of the last bell, the interval, and missed transitions are not saved.

**Terminal behavior**

- **FR-016**: One bell MUST mean one bell character sent to the terminal the manager runs in, with nothing else: no text, no cursor move, no style change, and no redraw. A bell MUST NOT change what the list shows, the open form or input text, or the selection.
- **FR-017**: If the terminal silences, rate-limits, or ignores the bell, or the bell write fails, the manager MUST NOT detect it, retry, report an error, show a notice, or change any behavior; a failed write counts as a bell for FR-008. Attention then relies on the list (status symbol and label, header counts, and the attention marker of 005).
- **FR-018**: Outside an attach, bell characters in agent output MUST NOT reach the terminal (005 FR-016), and the manager's own rules are the only source of a bell. While attached, the agent's interface reaches the terminal through the session host unchanged, as in 003; the manager neither adds a bell for the attached session nor filters the agent's own output.

**Efficiency, privacy, and compatibility**

- **FR-019**: The bell decision MUST use only the displayed status changes that 005 already derives. It MUST NOT add session host calls, change the observation interval, or add work that grows with the number of sessions beyond one comparison per displayed change.
- **FR-020**: The bell MUST NOT add a log, a notification service call, or any data sent off the machine (Constitution VI). No agent output is stored or used by the bell.
- **FR-021**: Key feedback within 100 milliseconds (005 FR-022), attach and detach, Stop, Delete, session creation, and the session limit MUST keep working exactly as before, whatever the bell setting or whether a bell just sounded.

### Key Entities *(include if feature involves data)*

- **Bell-triggering transition**: A displayed status change of one session from Working to Waiting or from Working to Idle. Derived from the displayed statuses of 005; never saved.
- **Attached session**: The one session the user's terminal is currently handed to by the manager's Attach, from the start of the attach until 1 second after the list is shown again (for bell purposes, FR-005). At most one at a time.
- **Coalescing interval**: The closed 1 second after a bell, on the monotonic clock, during which further qualifying changes ring nothing. A constant; transient, never saved.
- **Bell baseline**: Per session, the first status this run decides; never rings (FR-012). Transient, never saved.
- **Bell setting**: `settings.bell_enabled` (`true`/`false`) in saved state version 6; `true` by default. Read at launch; not changed in this slice.
- **Bell**: One terminal bell character sent to the manager's terminal. It carries no content and has no record.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of automated runs, a detached session going from Working to Waiting, and one going from Working to Idle, each produce exactly one bell, sounding in the same moment the row shows the new status and no later than 2 seconds after the screen change.
- **SC-002**: Across a scripted matrix of all other status changes (every pair of statuses except Working to Waiting and Working to Idle, plus marker gain/loss and rapid flicker), 0 bells sound.
- **SC-003**: With between 2 and 10 sessions changing from Working to Idle or Waiting within one second, exactly 1 bell sounds in 100% of runs and every row shows its own new status and time in status within 2 seconds.
- **SC-004**: With the user attached to session A, A's Working-to-Idle change produces 0 bells and a simultaneous change in session B produces exactly 1, in 100% of runs; detaching afterwards adds 0 bells.
- **SC-005**: After a relaunch in which sessions changed status while the manager was closed, 0 bells sound and 100% of rows show the status of their current screen.
- **SC-006**: With the bell setting off, 0 bells sound across every scenario of this specification. With the setting absent or the state unreadable, the bell behaves as on in 100% of runs.
- **SC-007**: With a terminal that discards the bell, 100% of runs show the same lists, counts, and notices as with a working bell, and 0 errors or notices mention the bell.
- **SC-008**: A scripted stream of qualifying changes never produces two bells 1 second or less apart on the injected clock, and every bell sounds at the observation that displays the change causing it.
- **SC-009**: Screen snapshots of the list taken with and without a bell having sounded are identical, and no agent output text or bell character from an agent appears in what the manager sends to the terminal.
- **SC-010**: The target of noticing a waiting agent in under 10 seconds while the manager is visible or audible holds by construction: the bell and the row update both occur within 2 seconds of the change in the agent's output, which leaves 8 seconds of margin. (The noticing itself is a human act and has no automated check; the 2-second bound is the checked part.)

## Assumptions

- **Scope**: This slice adds the bell only. It does not add desktop notifications, distinct sounds per status or per transition, a bell for transitions that completed during machine sleep (002-resilience), the settings screen (a later slice), or any change to status detection.
- **Q-4 decided for this slice**: The bell rings the same for Waiting and Idle (assumption A-11 of the macro-spec). Whether to distinguish them stays an open question for a later slice and changes nothing here.
- **Triggers follow the displayed transitions of 005**: The lifecycle filter and holding time of 005 already smooth flicker and define which changes are shown. The bell adds no smoothing of its own beyond coalescing (EC-4.5).
- **Coalescing interval**: "A short interval" is 1 second, taken from the acceptance scenario of four sessions going Idle within one second. The first qualifying change rings at once and later ones inside the interval are absorbed (no trailing bell). The interval is closed (a change exactly 1 second after a bell is absorbed) because 500-millisecond observations can display changes less than 1 second apart in the agents' output on observations exactly 1 second apart. The value is an injected constant, not a setting, measured on the injected monotonic clock so tests control it.
- **Bell while attached**: The source scenarios require a bell for session B while the user is attached to A. This slice therefore requires statuses of all sessions to keep being observed and the bell to keep working during an attach; how the manager achieves this is a plan decision. A bell sent to the terminal does not draw anything, so it does not disturb the agent's own interface.
- **Attached session**: Only the manager's own Attach counts. A session the user attaches to by other means (for example directly with tmux) is treated as detached.
- **Launch baseline**: For each session, the first status decided by this run defines the starting point; no transition is compared with the saved status from the previous run, even though 005 shows the saved status until that first decision (FR-012, EC-4.8).
- **Sleep and wake**: This slice does not detect sleep. Changes observed after wake follow the normal rules, so they coalesce into at most one bell (EC-1.7); full suppression belongs to 002-resilience.
- **Setting**: The stored setting has two values; the interface to change it arrives with the settings slice. Until then, a user who wants it off edits the saved state by hand, which is not a supported flow. Reading a hand-edited off value is still honored so the setting slice has a working stored value to build on.
- **Terminal**: A bell character is the only audible capability used (INT-4). Whether the terminal sounds, flashes, or ignores it is outside the manager's control and knowledge.
- **Verification**: All checks use fake agent executables printing scripted screens, an injected clock, an in-memory terminal, a recording stand-in for the terminal bell, and a private session host with temporary state (Constitution I and II). No check needs a real terminal, a speaker, or a person.
- **Platforms**: Identical behavior on Linux and macOS.
- **Dependencies**: Builds on 005 (displayed statuses, holding time, observation cadence, saved status), 003 (Attach and Detach, saved-state format and its damaged-state rule), and 001 (in-memory terminal testing, atomic saved state).
