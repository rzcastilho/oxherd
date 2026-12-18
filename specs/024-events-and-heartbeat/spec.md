# Feature Specification: Events and Heartbeat — The Main Session Learns What Happens to the Others

**Feature Branch**: `feature/024-events-and-heartbeat`

**Created**: 2026-12-18

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/007-main-session/002-events-and-heartbeat.md (id 002, events-and-heartbeat). Use SPECIFY_FEATURE_DIRECTORY=specs/024-events-and-heartbeat. Use GIT_BRANCH_NAME=feature/024-events-and-heartbeat — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-18 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The two open questions of the source feature file are settled here (C-11, C-12); none needs a human. The main session of `specs/023-main-session/spec.md` is used unchanged except where an item below says otherwise.

- **C-1 Transition event** [derived: breakdown]: when a project session goes from Working to Waiting, Idle, or Exited, the manager queues exactly one line for the main session: `[EVENT] <project>/<session>: working -> waiting`. The two names are the project name and the session name as the developer sees them; the two statuses are written in lower case (`working`, `waiting`, `idle`, `exited`). Every other change produces no line: a change to Working, a change from a status other than Working, and the first status shown for a session after launch (a baseline, not a change) [default; the attention bell treats these the same way].
- **C-2 Who produces events** [derived: breakdown; default]: only project sessions produce events. The main session produces none (its own changes and its escalation cue of C-10 are not events). A session that is not assigned to a project (008) has no `<project>` part and produces none [default]. A change caused by a Stop or Delete that is in progress produces none [default; the attention bell does the same].
- **C-3 Heartbeat** [derived: breakdown]: on a fixed interval (`heartbeat_minutes`, 15 by default) the manager builds a heartbeat that says what changed since the previous heartbeat: sessions started, sessions ended, and sessions still Waiting with how long they have waited. A heartbeat with nothing to report (no session started, none ended, none Waiting) is not queued and not sent. The first interval counts from launch. A session that both started and ended inside one interval appears under both, because both happened [default]. The message starts with `[HEARTBEAT]`; the wording of its item lines is a plan detail, but each names `<project>/<session>`, and a Waiting item says for how long in whole minutes [default]. The heartbeat covers project sessions only (C-21); "started" and "ended" are defined in C-22 and the waiting time in C-23.
- **C-4 Delivery gate** [derived: breakdown]: a message is delivered to the main session only when its status is Idle (same detection as for every other session) **and** the developer is not attached to it. In every other case (Starting, Working, Waiting including the escalation cue, Exited, or attached) the lines wait. "Attached" lasts from the start of the attach until the detach; no extra quiet time after detach [default]. The lines are delivered at the first observation after both conditions hold.
- **C-5 One message** [derived: breakdown]: lines that waited are sent together as one message, in the order they were queued. The message starts with the tag of its first line, `[EVENT]` or `[HEARTBEAT]`, and every event line keeps its own `[EVENT]` prefix. At most one message is delivered per observation, and after a delivery the gate stays closed as C-24 says, so lines that arrive later wait for the next Idle [default]. Order and layout are as C-25 and C-26.
- **C-6 Verbatim, literal delivery** [derived: Constitution VI]: the message reaches the agent as literal text, as Quick prompt does, and is never interpreted as a command. It is submitted so that the agent acts on it. Nothing is ever typed into the prompt box of the main session while it is not Idle or while the developer is attached (C-4).
- **C-7 Memory only** [derived: breakdown]: lines that wait are kept in memory only. They are lost when the manager closes, crashes, or is killed. A restart does not replay them: the first heartbeat after a launch reports what is true at that time (sessions still Waiting, and sessions started or ended after launch), and changes made while the manager was closed are not replayed [default]. Nothing about events is written to the saved state except the two settings of C-12.
- **C-8 Bounded queue** [default; Constitution VI, "flat memory over days"]: the queue holds at most 100 lines. When it is full, the oldest line is dropped. A dropped line is not an error; the next heartbeat covers the state.
- **C-9 No main session, nothing queued** [default]: when the main session does not exist (setting `main_session` off, failed start, or no tool installed, 023), nothing is queued and nothing is sent, and no notice is shown. When it exists but cannot receive (Starting, Working, Waiting, Exited, or attached), lines wait (C-4), bounded by C-8. Turning `main_events` off drops the event lines that wait (C-20). At launch the manager does not create events for sessions that already exist (C-1: baseline).
- **C-10 Escalation cue** [derived: breakdown]: the instructions written for the main session (C-13) tell it to end a reply with a line that starts with `NEED:` when it needs the developer. When the main session is Idle and the last non-empty line of its last reply starts with `NEED:` (case-sensitive; leading blanks ignored [default]), the manager shows the "Main" row as Waiting and rings the bell under the existing bell rules (`specs/autonomous/oxherd`, FR-6): once, quiet while the developer is attached to it, absorbed by the bell interval, silent when the bell is off. A `NEED:` that is not the last non-empty line does not count. The cue is read in the same observation as the Idle verdict, so the change shown is Working to Waiting, and it rings once [default]. The cue clears as soon as the main session is no longer Idle with such a last line, for example when the developer answers and it goes to Working. How the last reply line is read from each tool is decided by recorded output samples (Constitution II).
- **C-11 Cue for Antigravity** [default; settles the second open question of the source; Constitution V]: the cue is read for Claude Code only. For Antigravity the last reply line is not known to be readable reliably (Q-7), and unknown status resolves to Working, never to Waiting. So with Antigravity the Main row follows the tool's own verdict and never becomes Waiting because of a `NEED:` line. The instruction files still describe the rule for both tools (C-13). This is a known limit, not a defect. Events and heartbeat work with both tools, because both report Idle.
- **C-12 Settings** [derived: breakdown; default for the first open question]: two settings in the settings screen, saved with the other settings: `main_events` (on by default) and `heartbeat_minutes` (15 by default; 0 turns the heartbeat off). The open question of the source is settled by keeping the three statuses (Waiting, Idle, Exited) and **one** setting that turns all transition events off. The two settings are independent: `main_events` controls transition events only and `heartbeat_minutes` controls the heartbeat only (C-20). The cue (C-10) depends on neither; it stays while a main session exists. A value of `heartbeat_minutes` is a whole number of minutes from 0 to 1440; the settings screen refuses any other value with a message and keeps the old one, and a saved file with an invalid value loads the default [default]. Both settings apply at once, with no restart; a new interval counts from the moment it is set [default].
- **C-13 Instruction files** [derived: breakdown; 023 C-10, C-17]: the managed `CLAUDE.md` and `AGENTS.md` of 023 (same text) are extended with: the two message formats (`[EVENT]`, `[HEARTBEAT]`) with one example each; the statement that such messages come from the manager and not from the developer; what to do with them (answer a routine question as `POLICY.md` allows, start the next task, or bring a decision to the developer); and the `NEED:` rule (end the reply with one line starting `NEED:` when the developer is needed; routine matters are not escalated). The files are written at each create as in 023 C-23 and are not refreshed when a running main session is reused: a main session started before this feature keeps the old text until its agent restarts, and meanwhile still receives events in the format of C-1 (known limit) [default]. The files still hold no prompt text, no agent output, and no credentials.
- **C-14 Heartbeat while held** [default]: a heartbeat that cannot be delivered waits like any line. At most one heartbeat waits at a time: no new one is built while one waits. The delta is always measured against the last heartbeat that was **delivered** (or launch, if none), and a waiting heartbeat is rebuilt from the current state when it is delivered; if it is empty then, nothing is sent.
- **C-15 No catch-up after sleep** [default]: after the machine sleeps, at most one heartbeat is built for all intervals that passed. Changes found by the wake refresh each produce their line as usual, and the lines fold into one message (C-5, C-8).
- **C-16 Privacy** [derived: Constitution VI]: an event or heartbeat line holds the project name, the session name, statuses, and durations only. It never holds prompt text or agent output, and nothing about it is written to a log.
- **C-17 Activity log** [default: conservative; 023 C-30 left this open]: this feature writes no activity entry for an event, a heartbeat, or the cue.
- **C-18 Test strategy** [derived: Constitution I and II]: every scenario is verified with a fake session host, fake agent tools with scripted output, a temporary manager folder, and an injected clock. No real agent tool, terminal, or network is needed. The cue for Claude Code is verified against recorded output samples stored in the repository.
- **C-19 Unchanged rules** [derived: 023 A-7]: the bell rules, the Waiting flag of projects, the session limit, and the control commands are unchanged for every row and every session, except that the Main row can now be Waiting by the cue (C-10).

### Session 2026-12-18 (clarify)

The clarify review settles the gaps left after specify. None needs a human: each item has a conventional default that is consistent with the constitution and cheap to change later. Where an item below conflicts with an earlier item, the item below wins, and the earlier text is realigned.

- **C-20 Independent settings** [derived: breakdown "Settings: events on or off (on), heartbeat interval in minutes (15; 0 turns it off)"; the open question's "one setting to turn all of them off" refers to the three event statuses, not to the heartbeat]: this replaces the coupling first written in C-12. `main_events` controls transition events only. When it is off, no `[EVENT]` line is queued and event lines that wait are dropped; the heartbeat is not affected. `heartbeat_minutes` controls the heartbeat only. When it is 0, no heartbeat is built and a heartbeat that waits is dropped; events are not affected. With both off, nothing is sent. The cue (C-10) depends on neither setting.
- **C-21 Heartbeat scope** [default; same set of sessions as C-2]: the heartbeat covers project sessions only. The main session and sessions with no project (008) never appear in it.
- **C-22 Started and ended** [default; `main-session.md` § 3 "sessions created, ended"]: a session counts as *started* when it is created in the window (by the developer or by `ctl spawn`) or restarted from Exited. A session counts as *ended* when it goes to Exited or is removed (Stop, Delete) in the window, whatever the cause. This includes a Stop or Delete, which gives no event (C-2) but is a real change of state. A removed session is named as it was before removal.
- **C-23 Waiting time** [default]: the waiting time of a session is measured from the first observation of Waiting in this run of the manager. A session that is already Waiting at launch counts from launch. The time is shown in whole minutes, rounded down. A session that is no longer Waiting when the heartbeat is built is not listed as Waiting.
- **C-24 No second delivery on a stale Idle** [default; protects C-4]: after a delivery, the gate stays closed until the main session is observed in a status other than Idle and then Idle again, or until 60 seconds pass while it still shows Idle (a submit that the tool did not act on). The 60 seconds come from the injected clock.
- **C-25 Order** [default]: lines produced in one observation are queued in the order their rows appear in the list (project order, then session order). A heartbeat built in the same observation is queued after the event lines of that observation.
- **C-26 Message layout** [default]: the lines of one message are joined by newlines and sent as one submit. A heartbeat is one `[HEARTBEAT]` header line followed by its item lines. The exact wording of item lines and the way each tool receives the submit stay plan details (A-7).
- **C-27 Attached** [default; Constitution III, private tmux namespace]: "attached" means attached through the manager. A client attached to the private tmux server of oxherd from outside the manager is not detected. This is a known limit, not a supported flow.
- **C-28 Turned on again** [default]: when `main_events` is turned on again, or `heartbeat_minutes` goes from 0 to a positive value, the heartbeat interval and the baseline of its delta restart at that moment. Nothing from the period when the setting was off is replayed.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The main session hears about a change without being told (Priority: P1)

A developer has a worker session in a project. The worker finishes its step and now waits for an answer. The main session, which is idle and which the developer is not looking at, receives one line that says which session went from working to waiting. It can answer a routine question, start the next task, or bring a decision to the developer, with no one telling it to look.

**Why this priority**: This is the core of the feature. Without the event line the main session stays blind to its workers and the control commands of 021 and 022 are used only when the developer asks.

**Independent Test**: With a fake host, a fake tool, a project with one session, and the main session Idle and not attached, script the session from Working to Waiting. Assert the main session receives exactly one message, `[EVENT] <project>/<session>: working -> waiting`, and nothing else.

**Acceptance Scenarios**:

1. **Given** the main session is Idle and the developer is not attached to it, **When** a project session goes from Working to Waiting, **Then** the main session receives exactly one `[EVENT]` line for it (C-1, C-4).
2. **Given** the same state, **When** a project session goes from Working to Idle, and when another goes from Working to Exited, **Then** each gives one `[EVENT]` line with the right statuses (C-1).
3. **Given** a session goes from Waiting to Working, or from Starting to Working, or from Idle to Working, **When** the manager observes it, **Then** no line is produced (C-1).
4. **Given** the main session changes status (including the escalation cue of C-10), **When** the manager observes it, **Then** no event is produced (C-2).
5. **Given** a session that is not assigned to any project changes from Working to Waiting, **When** the manager observes it, **Then** no event is produced (C-2).
6. **Given** a Stop or Delete is in progress for a session, **When** it changes to Exited because of it, **Then** no event is produced (C-2).
7. **Given** the manager has just started and sessions already exist, **When** their first status is shown, **Then** no event is produced for them (C-1, C-9).
8. **Given** `main_events` is off, **When** a session goes from Working to Waiting, **Then** no event line is queued or sent, and the heartbeat still follows its own setting (C-12, C-20).
9. **Given** no main session exists (setting off, failed start, or no tool), **When** a session changes, **Then** nothing is queued or sent and no notice is shown (C-9).
10. **Given** a session name that holds shell-special characters, **When** its event is delivered, **Then** the text reaches the agent unchanged and is not interpreted as a command (C-6).

---

### User Story 2 - Nothing is ever typed into a prompt the developer is writing (Priority: P1)

The developer attaches to the main session to talk to it. Meanwhile three worker sessions change. Nothing appears in the main session while the developer is attached, or while the agent is busy or waiting for an answer. When the developer detaches and the main session is Idle, one message arrives with the three lines.

**Why this priority**: Typing into a prompt the developer is writing corrupts their input and breaks trust in the always-on agent. It is a safety rule that must hold from the first release of events.

**Independent Test**: With a fake host and the main session Idle, attach to it, script three sessions from Working to Waiting, and assert no input reaches the main session. Detach and assert exactly one message with the three lines in order.

**Acceptance Scenarios**:

1. **Given** the developer is attached to the main session, **When** three sessions change, **Then** nothing is typed into it; **When** the developer detaches and the main session is Idle, **Then** one message carries the three lines, in the order they happened (C-4, C-5).
2. **Given** the main session is Working, **When** two sessions change, **Then** nothing is typed; **When** it becomes Idle and the developer is not attached, **Then** one message carries both lines (C-4, C-5).
3. **Given** the main session shows Waiting because of the cue (C-10), **When** a session changes, **Then** the line waits until the cue clears and the main session is Idle (C-4).
4. **Given** the main session is Starting or Exited, **When** sessions change, **Then** the lines wait; **When** the agent is Idle again, **Then** they are delivered in one message (C-4, C-9).
5. **Given** waiting lines, **When** the manager is closed and opened again, **Then** none of them is delivered after launch (C-7).
6. **Given** more than 100 lines wait, **When** the next one is queued, **Then** the oldest is dropped and the queue holds 100 (C-8).
7. **Given** waiting lines that start with an `[EVENT]` line and include a heartbeat, **When** they are delivered, **Then** the message starts with `[EVENT]`, and each event line keeps its prefix (C-5).
8. **Given** a message was just delivered, **When** another session changes before the main session is Idle again, **Then** the new line waits and no second message is sent (C-5).
9. **Given** a message was just delivered and the main session still shows Idle at the next observation, **When** a new line waits, **Then** no second message is sent until the main session was observed non-Idle and Idle again, or until 60 seconds passed while it still showed Idle (C-24).
10. **Given** three sessions change in one observation, **When** their lines are delivered, **Then** they appear in the order of their rows in the list, joined by newlines in one submit (C-25, C-26).

---

### User Story 3 - A heartbeat reports what changed, and only when something did (Priority: P2)

Every 15 minutes the manager gives the main session a short report: sessions started, sessions ended, and sessions still waiting for the developer, with how long. When nothing happened and no one is waiting, the main session is not bothered.

**Why this priority**: The heartbeat covers what single events cannot: long waits that no one answered and gaps after a restart. It costs tokens, so it must be quiet when there is nothing to say, but the main flow works with events alone.

**Independent Test**: With a fake host, an injected clock, and the main session Idle and not attached, start one session and leave another Waiting for 12 minutes. Advance the clock by one interval and assert one `[HEARTBEAT]` message with both facts. With no sessions started or ended and none Waiting, advance one interval and assert nothing is sent.

**Acceptance Scenarios**:

1. **Given** the default interval, **When** 15 minutes pass after a session started and another has waited 12 minutes, **Then** the main session receives one `[HEARTBEAT]` message that lists the started session and the waiting one with its waiting time (C-3).
2. **Given** nothing started, nothing ended, and no session Waiting in an interval, **When** the interval ends, **Then** no heartbeat is sent (C-3).
3. **Given** a session that stays Waiting, **When** the following intervals end, **Then** each heartbeat lists it again with its longer waiting time (C-3).
4. **Given** `heartbeat_minutes` is 0, **When** any time passes, **Then** no heartbeat is built, and events are still sent (C-12).
5. **Given** the developer is attached to the main session when the interval ends, **When** they detach and it is Idle, **Then** the heartbeat is delivered, folded with any waiting event lines in one message (C-4, C-5).
6. **Given** a heartbeat is waiting and another interval ends, **When** the main session becomes Idle, **Then** one heartbeat is delivered, built from the current state against the last delivered one (C-14).
7. **Given** the machine slept through several intervals, **When** it wakes, **Then** at most one heartbeat is built for them (C-15).
8. **Given** the manager was closed for an hour and opened again, **When** the first interval ends, **Then** the heartbeat reports the state at that time, and no event is replayed (C-7).
9. **Given** a session started and ended inside one interval, **When** the heartbeat is built, **Then** it appears under both started and ended (C-3).
10. **Given** the main session and a session with no project are Waiting, **When** a heartbeat is built, **Then** neither appears in it (C-21).
11. **Given** a session was already Waiting when the manager started, **When** the first heartbeat is built 15 minutes later, **Then** its waiting time is 15 minutes, counted from launch (C-23).
12. **Given** the developer stopped or deleted a project session during the interval, **When** the heartbeat is built, **Then** that session appears under ended, though it gave no event (C-22).
13. **Given** `heartbeat_minutes` goes from 0 to 15, **When** 15 minutes pass, **Then** the heartbeat reports only changes since the moment it was set, and nothing from the period when it was off (C-28).

---

### User Story 4 - The main session can ask for the developer (Priority: P2)

When the main session decides it needs the developer, for example to approve a migration, it ends its reply with a `NEED:` line. The manager shows the "Main" row as Waiting and rings the bell once, so the developer knows to look, as for any other session that waits.

**Why this priority**: Without a cue the developer would have to watch the main session to know when it is stuck on a decision. It builds on events and on the existing bell, so it follows them.

**Independent Test**: With a fake host and a fake Claude Code tool, script the main session to end a reply with `NEED: approve the migration?`. Assert the Main row shows Waiting and the bell rings once. Script a reply whose `NEED:` is not the last line and assert the row stays Idle.

**Acceptance Scenarios**:

1. **Given** the main session goes from Working to Idle and its last line is `NEED: approve the migration?`, **When** the manager observes it, **Then** the Main row shows Waiting and the bell rings once (C-10).
2. **Given** the developer is attached to the main session, **When** the cue appears, **Then** the row shows Waiting and the bell does not ring (existing bell rule, C-10).
3. **Given** the cue is shown, **When** the developer answers and the main session goes to Working, **Then** the cue clears; **When** it becomes Idle with a last line that does not start with `NEED:`, **Then** the row shows Idle and the bell does not ring (C-10).
4. **Given** a reply that holds a line starting with `NEED:` that is not the last non-empty line, **When** the manager observes it, **Then** the row shows Idle (C-10).
5. **Given** the tool is Antigravity, **When** its reply ends with `NEED:`, **Then** the row follows the tool's own verdict and is not Waiting because of the line (C-11).
6. **Given** the bell is off in settings, **When** the cue appears, **Then** the row shows Waiting and no bell rings (C-10).
7. **Given** the cue is shown, **When** a project session changes, **Then** its event line waits and nothing is typed (C-4).
8. **Given** `main_events` is off, **When** the cue appears, **Then** the row still shows Waiting and the bell rings once (C-12).

---

### User Story 5 - The agent knows what the messages mean (Priority: P2)

The instructions the manager writes for the main session describe both message formats and the `NEED:` rule, so the agent treats a `[EVENT]` or `[HEARTBEAT]` message as news from the manager and not as an order from the developer, and knows how to ask for the developer.

**Why this priority**: The events are useful only if the agent reads them correctly. It is the smallest piece and builds on the instruction files of the main session.

**Independent Test**: Start a main session in a temporary folder, read `CLAUDE.md` and `AGENTS.md`, and assert they are identical and hold both formats with an example each, the statement about their origin, the way to react, and the `NEED:` rule.

**Acceptance Scenarios**:

1. **Given** a main session is created, **When** `CLAUDE.md` and `AGENTS.md` are read, **Then** they have the same text and describe `[EVENT]` and `[HEARTBEAT]` with an example each, say that such messages come from the manager, and describe the `NEED:` rule (C-13).
2. **Given** the instruction files are edited or deleted, **When** a main session is created again, **Then** both are written again with the current text; **When** a running main session is reused at launch, **Then** no file is written (C-13).
3. **Given** the instruction files, **When** they are read, **Then** they hold no prompt text, no agent output, and no credentials (C-13).
4. **Given** `POLICY.md` and `LEARNINGS.md` were edited, **When** the main session is created again, **Then** the edits are kept, as in 023.

---

### User Story 6 - The developer controls how chatty it is (Priority: P3)

Events cost the agent tokens. In the settings screen the developer can turn events off, or keep events and turn the heartbeat off, or change the interval.

**Why this priority**: A way out and a way to tune keep the feature optional, but the defaults serve the usual flow.

**Independent Test**: With a fake host, set each setting through the settings screen and assert the effect at once, without restart.

**Acceptance Scenarios**:

1. **Given** the settings screen, **When** it is shown, **Then** it offers `main_events` (on) and `heartbeat_minutes` (15) (C-12).
2. **Given** `main_events` is turned off and `heartbeat_minutes` is 15, **When** sessions change and time passes, **Then** no event is sent, the event lines that waited are dropped, and heartbeats are still sent (C-20).
3. **Given** `main_events` is on and `heartbeat_minutes` is 0, **When** a session changes, **Then** its event is sent and no heartbeat is ever sent (C-12).
4. **Given** `heartbeat_minutes` is changed from 15 to 5 while the manager runs, **When** 5 minutes pass after the change, **Then** the next heartbeat is built (C-12).
5. **Given** an entry that is not a whole number from 0 to 1440, **When** it is saved in the settings screen, **Then** it is refused with a message and the old value stays (C-12).
6. **Given** a saved state from before this feature, **When** the manager starts, **Then** it opens with every project, session, and setting present and the two settings at their defaults (C-7).
7. **Given** `main_events` is off and `heartbeat_minutes` is 0, **When** sessions change and time passes, **Then** nothing is sent to the main session (C-20).

---

### Edge Cases

- The developer left half-written text in the prompt box of the main session and detached: the tool shows its ready state and the manager cannot always tell that text is there; a message may then be added after it. The manager gives no extra protection beyond the Idle verdict; this is a known limit that the plan may refine (C-4).
- Three sessions change in the same observation while the main session is Idle: one message carries three lines, in a stable order (C-5).
- The main session is busy for a long time while many sessions change: the queue is bounded at 100 lines, the oldest are dropped, and the next heartbeat gives the state (C-8).
- The manager is closed while lines wait: they are lost; the first heartbeat after the next launch reports the state (C-7).
- The machine sleeps and wakes: changes found by the wake refresh give their lines, at most one heartbeat is built, and the lines fold (C-15).
- A session is named so that its line looks like a message of the format: the line is delivered as plain text, with the real prefix in front (C-6).
- A session changes to Waiting and back to Working before the main session is Idle: both lines are still delivered, in order, because each change was real (C-1, C-5). The heartbeat shows the current state.
- The main session is Exited while lines wait: they wait, and are delivered after the developer restarts the agent and it is Idle (C-9). They may be old by then; the heartbeat states the present.
- The developer removes a session while its line waits: the line is still delivered as it happened (C-1).
- The developer turns `main_events` off while lines wait: the event lines are dropped; a heartbeat that waits stays (C-20).
- The developer attaches to `oxherd-main` with tmux from outside the manager: this is not detected, and delivery follows the Idle verdict only (C-27).
- The main session shows Waiting by the cue and the developer never answers: events keep waiting and the queue stays bounded (C-8).
- A reused main session from before this feature has the old instruction files: it still receives events in the format of C-1; the files are not refreshed until its agent restarts (C-13).
- A real tool prints text above or below its last reply line (decoration, hints): the cue is read from recorded samples of each tool; unknown output gives no cue (C-10, C-11).
- The bell interval absorbs the ring of the cue because another bell just rang: the row still shows Waiting (C-10).
- A `NEED:` line is the last line again after a restart of the manager while the main session is still Idle: the manager shows Waiting from its first observation; the bell rule for a baseline applies, so it does not ring for a state that was already there at launch (C-10, C-19).

## Requirements *(mandatory)*

### Functional Requirements

**Events**

- **FR-001**: When a project session goes from Working to Waiting, Idle, or Exited, the manager MUST queue exactly one line, `[EVENT] <project>/<session>: working -> <status>`, with the statuses in lower case (C-1).
- **FR-002**: The manager MUST NOT produce an event for: a change to Working; a change from a status other than Working; the first status shown for a session after launch; any change of the main session, including the cue; a session with no project; or a change caused by a Stop or Delete in progress (C-1, C-2).
- **FR-003**: An event or heartbeat line MUST hold only the project name, the session name, statuses, and durations; it MUST NOT hold prompt text or agent output (C-16).
- **FR-004**: When no main session exists, nothing MUST be queued or sent and no notice shown. When `main_events` is off, no event line MUST be queued or sent; turning it off MUST drop the event lines that wait and MUST NOT affect the heartbeat (C-9, C-20).

**Delivery**

- **FR-005**: A message MUST be delivered only when the main session is Idle and the developer is not attached to it. In every other case the lines MUST wait, and nothing MUST be typed into the main session (C-4, C-6).
- **FR-006**: Lines that waited MUST be delivered together as one message, in queued order, starting with the tag of the first line (`[EVENT]` or `[HEARTBEAT]`), each event line keeping its prefix, at most one message per observation (C-5). Lines from one observation MUST be in the order of their rows in the list, with a heartbeat after the event lines (C-25). The lines MUST be joined by newlines and sent as one submit (C-26).
- **FR-007**: The message MUST reach the agent as literal text, never interpreted as a command, and MUST be submitted so that the agent acts on it (C-6).
- **FR-008**: The queue MUST be kept in memory only and MUST NOT survive a restart; it MUST hold at most 100 lines and drop the oldest when full (C-7, C-8).

**Heartbeat**

- **FR-009**: Every `heartbeat_minutes` (default 15) the manager MUST build a heartbeat with the sessions started, the sessions ended, and the sessions still Waiting with how long, measured since the last delivered heartbeat or launch, and MUST send nothing when there is nothing to report (C-3, C-14). It MUST cover project sessions only, with "started", "ended", and the waiting time as defined in C-21, C-22, and C-23.
- **FR-010**: A heartbeat that cannot be delivered MUST wait under FR-005 and FR-006; at most one MUST wait, and it MUST be rebuilt from the current state at delivery and dropped if then empty (C-14).
- **FR-011**: After a sleep, at most one heartbeat MUST be built for the intervals that passed; a restart MUST NOT replay lost lines (C-7, C-15).
- **FR-012**: `heartbeat_minutes` 0 MUST turn off the heartbeat only and drop a heartbeat that waits; `main_events` off MUST turn off transition events only (C-20).

**Escalation cue**

- **FR-013**: When the main session is Idle and the last non-empty line of its last reply starts with `NEED:`, the Main row MUST show Waiting and the bell MUST ring once under the existing bell rules; the cue MUST clear when the main session is no longer Idle with such a last line (C-10).
- **FR-014**: A `NEED:` line that is not the last non-empty line MUST NOT count (C-10).
- **FR-015**: The cue MUST be read for Claude Code only; for Antigravity the Main row MUST follow the tool's own verdict, and unknown output MUST resolve to Working, never to Waiting (C-11).
- **FR-016**: The cue MUST NOT depend on `main_events`, and MUST NOT produce an event (C-2, C-12).

**Instructions**

- **FR-017**: `CLAUDE.md` and `AGENTS.md` for the main session MUST describe `[EVENT]` and `[HEARTBEAT]` with an example each, say they come from the manager, say how to react, and state the `NEED:` rule; they MUST be written under the rules of 023 (at each create, not at a reuse) and hold no prompt text, agent output, or credentials (C-13).

**Settings and saved state**

- **FR-018**: The settings screen MUST offer `main_events` (on) and `heartbeat_minutes` (15), saved with the other settings, applying at once without restart, and refusing a value of `heartbeat_minutes` that is not a whole number from 0 to 1440 (C-12).
- **FR-019**: A saved state from before this feature MUST open without loss, with the two settings at their defaults; a saved invalid value MUST load the default (C-7, C-12).

**General**

- **FR-020**: The feature MUST write no activity entry for an event, a heartbeat, or the cue, and MUST NOT change the bell rules, the Waiting flag of any project, the session limit, or the control commands (C-17, C-19).
- **FR-021**: The feature MUST NOT open a network service or socket, send data off the machine, run anything while the manager is closed, or add a dependency without justification in the plan; it MUST work on Linux and macOS (Constitution VI and VII).
- **FR-022**: Delivery and the cue MUST NOT make the manager miss its time budgets: first interactive screen within about one second with ten sessions, key feedback within 100 ms, status change visible within 2 s, and the idle CPU budget (Constitution, performance budgets).
- **FR-023**: The help overlay MUST say that the Main row shows Waiting when the main session asks for the developer (023 FR-011).
- **FR-024**: After a delivery, no further message MUST be delivered until the main session is observed in a status other than Idle and then Idle again, or until 60 seconds pass while it still shows Idle (C-24).
- **FR-025**: When `main_events` is turned on again or `heartbeat_minutes` goes from 0 to a positive value, the heartbeat interval and the baseline of its delta MUST restart at that moment; nothing from the off period MUST be replayed (C-28).
- **FR-026**: "Attached" MUST mean attached through the manager; a client attached from outside the manager is a known limit and is not detected (C-27).

### Key Entities

- **Event line**: One line `[EVENT] <project>/<session>: <from> -> <to>` for one change of one project session.
- **Heartbeat**: A report of what changed since the last delivered heartbeat: sessions started, sessions ended, sessions still Waiting with how long. Empty means not sent.
- **Message queue**: The in-memory, bounded list of lines that wait for the main session. Not saved.
- **Delivery gate**: The condition for sending: main session Idle and developer not attached.
- **Escalation cue**: A last non-empty reply line of the main session that starts with `NEED:`. Makes the Main row Waiting and rings the bell once.
- **Event settings**: `main_events` (transition events; on) and `heartbeat_minutes` (heartbeat; 15, 0 is off). The two are independent (C-20).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of tested cases where a project session goes from Working to Waiting, Idle, or Exited while the main session is Idle and not attached, the main session receives exactly one `[EVENT]` line for it.
- **SC-002**: Across all tested flows, zero inputs are typed into the main session while the developer is attached or while it is not Idle.
- **SC-003**: When N lines wait (N up to 100), exactly one message is delivered with N lines in order at the first moment the main session is Idle and not attached, in 100% of tested cases.
- **SC-004**: In 100% of tested intervals with nothing to report, no heartbeat is sent; in 100% of tested intervals with something to report, exactly one is sent.
- **SC-005**: A `NEED:` last line gives a Waiting Main row and exactly one bell in 100% of tested cases with Claude Code; a `NEED:` that is not the last line gives none.
- **SC-006**: Zero events are produced for changes of the main session, the cue, sessions with no project, or Stop and Delete in progress.
- **SC-007**: With `main_events` off, zero events are sent and heartbeats follow `heartbeat_minutes`; with `heartbeat_minutes` 0, zero heartbeats and all events are sent; with both off, nothing is sent.
- **SC-008**: A change of either setting takes effect within one observation, with no restart, in 100% of tested cases.
- **SC-009**: After 1,000 changes while the main session cannot receive, the queue holds at most 100 lines.
- **SC-010**: With ten sessions and many changes in one observation, the manager meets its existing time budgets for the first interactive screen and for key feedback.
- **SC-011**: A saved state from before this feature opens with 100% of its projects, sessions, and settings present and the two new settings at their defaults.
- **SC-012**: No tested message and no tested instruction file holds prompt text, agent output, or credentials, and the activity log gets zero entries for events.

## Assumptions

- **A-1 (testing)**: Every scenario is verified without a terminal, a real agent tool, or the network, with a fake host, fake tools with scripted output, a temporary manager folder, and an injected clock (Constitution I and II; C-18).
- **A-2 (product spec amendment)**: The product specification lists agent-to-agent orchestration as out of scope. As in 021, 022, and 023, this feature does not edit the product spec; the amendment is a dependency of the release, not a blocker of the work.
- **A-3 (open questions settled)**: The two open questions of the source are settled by the conservative option: all three statuses stay with one setting to turn transition events off, independent of the heartbeat setting (C-12, C-20), and the cue is read for Claude Code only (C-11).
- **A-4 (token cost)**: Events cost the agent tokens. The cost is bounded by folding (C-5), the delta-only heartbeat (C-3), the bounded queue (C-8), and the two settings (C-12).
- **A-5 (Idle verdict)**: "Idle" is the verdict of the tool adapter, as for every session. The manager does not try to see whether the developer left text in the prompt box (edge cases).
- **A-6 (bell rules unchanged)**: The cue uses the existing bell rules and does not change them; the Main row is the only row that can become Waiting by a cue (C-10, C-19).
- **A-7 (line wording)**: The exact wording of the heartbeat item lines and the way a message is submitted to each tool are plan details; the spec states what they hold, when they are sent, that durations are whole minutes rounded down (C-23), and that lines are joined by newlines in one submit (C-26).
- **A-8 (state format)**: Whether the two settings change the version number of the saved state is a plan detail; the spec states only that old state opens with defaults (FR-019).
- **A-9 (main session of 023)**: The main session of 023 exists, has the handle `oxherd-main`, and runs one agent; this feature only adds what is sent to it and the cue read from it. It does not change how it starts, restarts, or is stopped (023).
- **A-10 (timing)**: "At once" and "within one observation" mean the next observation of the manager (about every 2 seconds or faster, as for status changes), not a separate timer.

## Scope Boundary

No delivery outside the manager: no chat bridge, no desktop notification, and no background service that runs while the manager is closed. Also out of scope: a separate heartbeat or event channel for other sessions, replay of lines lost at a restart, per-status event settings, a cue for Antigravity, a new control command, activity-log entries for events, and editing the product spec.

## Dependencies

- `007-main-session/001-main-session.md` (feature 023): the main session, its row, its folder and instruction files, and the handle.
- Live status for Claude Code (005) and for Antigravity (012, 013): the Idle verdict and the Working to Waiting, Idle, or Exited changes that become events.
- The attention bell (006): the rules the cue uses.
- Settings screen (014): the two new settings.
- State recovery and Unassigned sessions (008): sessions with no project produce no events.
- Control interface (021, 022): the commands the main session uses to react to a message.
