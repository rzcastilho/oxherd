# Feature Specification: Sleep, Wake, and Machine Restart

**Feature Branch**: `feature/009-sleep-wake-and-reboot`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/002-resilience/002-sleep-wake-and-reboot.md (id 002, sleep-wake-and-reboot). Use SPECIFY_FEATURE_DIRECTORY=specs/009-sleep-wake-and-reboot. Use GIT_BRANCH_NAME=feature/009-sleep-wake-and-reboot — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

- Q: What exactly counts as a sleep (the wake gap)? → A (source: 005 `data-model.md` "Other events", `status::is_wall_gap` in `src/status/mod.rs`): the existing rule is kept unchanged. A wake gap is a forward step of the wall clock between two consecutive observation ticks of more than five observation intervals (interval 500 ms, so more than 2.5 s; wall time is in whole seconds, so in practice 3 s or more). A backward step is never a wake gap. The tick that sees the gap is the **wake check**. A forward clock correction of the same size looks the same and is treated as a wake (assumed default: this is harmless, because a wake only restarts holding times and merges bells). Tests: a 2 s step is no gap, a 3 s step is a gap, a 1-hour step is a gap, and a backward step is no gap.
- Q: Does the wake check itself observe the screens, or only the next one? → A (source: 005 FR-026, `App::poll_host`): the wake check first drops every pending verdict and every count of agreeing observations (FR-004). It then observes every live session's screen in that same tick. That observation is the first of the new hold. With the 2-observation hold of 005 FR-009, a change found at wake is shown on the tick after the wake check (about 500 ms later). Test: on the fake timer, a change is shown on the second tick after the gap, not on the first.
- Q: How long does the wake refresh last, and on which clock? → A (assumed default, from the 2-second budget of FR-003 and the clock of 006 coalescing): the wake refresh opens at the wake check. It closes 2 s later by the poll timer, which is the monotonic clock that the bell's coalescing already uses. The bound is inclusive. A qualifying change shown on a tick whose poll-timer time is at most wake check + 2 s belongs to the wake refresh. A change shown later follows the ordinary 006 rules. If a second wake gap happens while a window is open, a new window opens from the new wake check. Tests: a change at +2.0 s is merged into the wake bell. A change at +2.1 s, more than 1 s after the wake bell, rings on its own.
- Q: Can a bell rung just before the lid closed absorb the wake bell through the 1-second coalescing? → A (assumed default): no. The poll timer does not advance while the machine sleeps on Linux or macOS, so a bell rung less than 1 s of poll-timer time before the sleep could otherwise hide the wake bell. The wake check therefore clears the bell's memory of the last ring. Coalescing still applies inside and after the wake window. Test: ring at poll-timer time T, then a wall gap at poll-timer time T + 0.3 s with one qualifying change. Exactly one bell sounds for the wake.
- Q: What if the first qualifying change of a wake is kept quiet (attached session, baseline, Stop or Delete in progress)? → A (source: 006 bell rule "a change that is quiet never touches `last_rung`"): a quiet change does not use up the wake's one bell. The first qualifying change in the window that is not quiet rings, and no later change in the window rings. If the bell setting is off, nothing rings. Test: an attached session A and an unattached session B both go Working → Idle during sleep. Exactly one bell sounds, for B.
- Q: Which start time does a status that changed during sleep get? → A (source: 005 FR-023 and the launch rule `launch_status_start` in `src/ui/mod.rs`, applied to the gap): for a new Waiting or Idle status, the start is the host's last-output time for the session's pane, clamped into `[last tick wall second before the gap, wake check wall second]`. When no last-output time is available, and for a new Working status or an Exited status, the start is the wake check's wall second. Because the previous status began no later than the last tick before the gap, the new start is never older than the previous status. Tests: the activity time inside the span is used as is. An activity time before the span is raised to the last pre-gap tick. An activity time after the wake check is lowered to the wake check. With no activity time, the wake check is used.
- Q: How do a backward clock step and a multi-day sleep display? → A (source: `format_elapsed` and the saturating subtraction in `src/status/elapsed.rs`): time in status is `now − start`, saturating at 0, so a start in the future shows `0s` until the clock passes it. Long spans use the existing largest-unit format with no upper cap (for example `3d` or `400d`). Tests: start = now + 60 shows `0s`. A 3-day gap shows `3d`. A gap of `u32::MAX` seconds does not panic.
- Q: How is a machine restart recognised? → A (source: FR-7.6, EC-1.6, 008 launch reconciliation in `src/launch.rs`): it is not detected as such, and there is no reboot message. The existing launch reconciliation marks every record that is not Exited and that the host does not list as running as Exited, with `status_since` = the launch wall second. Records that were already Exited before the restart keep their saved `status_since` unchanged. One atomic save at most, as in 008.
- Q: What does "viewing its last output" mean for an Exited row after a restart? → A (source: 005 FR-017, FR-2.10): no preview is shown for an Exited session, and this slice adds no viewer of last output. After a restart an Exited row offers Delete only, plus the existing Stop notice (US4-5).
- Q: Should the Exited row offer "start a new session in the same workspace" (Q-3)? → A (source: breakdown scope boundary): no. The key summary and actions of an Exited row stay as they are today.
- Q: Does a wake show a notice ("the machine slept")? → A (assumed default, YAGNI; same rule as FR-017 for a restart): no. The refreshed rows and the one bell are the only signal.
- Q: Does a held Quick prompt (007) count as "input sent because of the wake"? → A (source: 007 clarification "delivered at the first observation in which the displayed status is Idle"): no. A prompt the user held before the sleep is delivered under the 007 rule at the first Idle observation after wake. That is the user's own input and does not break FR-001. A session that becomes Exited during sleep loses its held prompt, as today.
- Q: Does a Stop that was in progress when the machine slept escalate to a kill because of the sleep? → A (source: 008 `stop::decide`, whose deadlines use the poll timer): no. Grace and kill deadlines are on the monotonic poll timer, which does not advance during sleep, so the escalation continues after wake from where it was. The wake itself never starts, speeds up, or cancels a Stop. Test: a Stop started at poll-timer time T, followed by a long wall gap, sends no kill before T + grace by the poll timer.
- Q: Does a wake that happens during an attach (006 attached loop) behave differently? → A (source: 006 research B-04, where observation continues while attached): no. The attached loop runs the same tick, so the same wake rules apply. The attached session stays quiet.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Close the lid, open it later, see an accurate list with one bell (Priority: P1)

A developer has several agents working, closes the laptop lid, and comes back later. While the machine slept, some agents finished or asked a question. On wake the manager notices that time passed, refreshes every row from the agents' current screens right away, and sounds the attention bell at most once for everything that completed during sleep, instead of one bell per session.

**Why this priority**: This is the laptop-use promise of the product (persona P-1). A stale list after wake hides finished work; a burst of bells after wake trains the user to ignore the bell.

**Independent Test**: With a fake session host holding two sessions that show Working, run the manager on an injected clock, advance the wall clock by a long gap (sleep), switch both scripted screens to a finished state, and let the next check run. Assert both rows show Idle within 2 seconds of the wake check and exactly one bell was written.

**Acceptance Scenarios**:

1. **Given** two sessions are Working and the machine sleeps, **When** both agents finish during sleep and the machine wakes, **Then** both rows show Idle within 2 seconds of wake and exactly one bell sounds.
2. **Given** one session finishes and another asks a question during sleep, **When** the machine wakes, **Then** each row shows its own new status (Idle, Waiting) within 2 seconds and exactly one bell sounds in total.
3. **Given** no session changed status during sleep, **When** the machine wakes, **Then** no bell sounds and every row still shows its status.
4. **Given** a session was Working before sleep and is still Working after, **When** the machine wakes, **Then** the row keeps Working and no bell sounds for it.
5. **Given** the machine just woke and its changes already produced their one bell, **When** a different qualifying change happens in a session after the wake refresh has settled, **Then** it is judged by the ordinary bell rules of 006 (it sounds a bell, subject to the usual 1-second coalescing).
6. **Given** the user was attached to a session when the machine slept, **When** it wakes and that session changed, **Then** the attached session stays quiet as in 006 and changes in the other sessions still sound at most one bell in total.
7. **Given** the bell setting is off, **When** the machine wakes, **Then** no bell sounds.
8. **Given** the machine wakes, **Then** no session is stopped, restarted, or sent any input by the manager.

---

### User Story 2 - Time in status counts the time asleep (Priority: P1)

A session has been Waiting for 40 minutes, and 30 of those minutes the machine was asleep. The row shows 40 minutes, not 10, because time in status is wall-clock time.

**Why this priority**: A waiting agent that has been blocked for 40 minutes is exactly what the developer needs to see. Hiding the sleeping minutes understates how long work has been stuck.

**Independent Test**: With an injected wall clock and a fake host showing a Waiting screen, mark the status as started 40 minutes ago with a 30-minute gap in observations. Assert the row shows 40 minutes after the wake check, and that it did not restart at wake.

**Acceptance Scenarios**:

1. **Given** a session has been Waiting for 40 minutes by the wall clock, 30 of them asleep, and it is still Waiting after wake, **Then** its row shows 40 minutes.
2. **Given** a session changed status during sleep, **When** the machine wakes, **Then** its time in status starts no earlier than the last observation before sleep and no later than the wake check, never from a value that is older than the previous status, and never negative.
3. **Given** a session did not change status during sleep, **Then** its time in status is unchanged by the wake: it keeps its original start, and it does not reset to zero.
4. **Given** the wall clock moves backward (a clock correction) across a check, **Then** no row shows a negative time and the manager does not crash. The row shows `0s` until time catches up, and the backward step is not treated as a wake.
5. **Given** a sleep of days, **Then** the row shows the elapsed time in the same largest-unit format as any long status (for example `3d`), with no wrap-around, overflow, or upper cap.

---

### User Story 3 - After a machine restart every session shows Exited and the workspaces are intact (Priority: P1)

The machine reboots (an update, a power loss, a deliberate restart). Running agents are gone because their processes did not survive. The developer launches the manager and sees every recorded session as Exited. The workspaces and branches those agents used are still on disk, so nothing the agents changed is lost.

**Why this priority**: After a reboot the developer needs an honest list: sessions are gone, work is not. Showing a dead agent as Working, or losing the record and the workspace link, would be the worst result.

**Independent Test**: Record five sessions with real temporary workspaces in the saved state, start the manager against a fake session host that has no running sessions (as after a reboot), and assert all five rows show Exited and all five workspace folders and their branches still exist.

**Acceptance Scenarios**:

1. **Given** five recorded sessions and a machine that was restarted, **When** the user launches the manager, **Then** all five rows show Exited and all five workspace folders still exist.
2. **Given** the same state, **Then** each Exited row still shows its project, name, branch, and tool, so the user can tell which work it was.
3. **Given** the same state, **Then** no bell sounds, no workspace or branch is changed or deleted, and no saved record is dropped by the launch.
4. **Given** an Exited session, **Then** it shows no preview (005 FR-017) and supports only Delete (FR-2.10). It cannot be restarted, revived, or forked.
5. **Given** the user launches the manager a second time before doing anything else, **Then** the same five Exited rows are shown again.
6. **Given** a recorded session whose workspace folder was removed by the user outside the manager, **When** the machine restarts and the manager launches, **Then** the row is still Exited and launch does not fail; the existing Delete flow handles the missing folder as it does today.

---

### User Story 4 - Clean up after a restart with the normal Delete flow and start over (Priority: P2)

After a restart the developer deletes each Exited session through the normal Delete flow, choosing for each one whether to keep or remove its workspace, and then spawns new sessions as usual. There is no revive, and no shortcut that starts a new session inside an Exited session's workspace.

**Why this priority**: It is the whole recovery path, and it must work with no new concepts. It depends on Story 3 only for the Exited rows, and it is secondary to the honest display.

**Independent Test**: From the Story 3 state, run the existing Delete flow for one Exited row keeping its workspace and another removing it, then create a new session. Assert the first workspace is still on disk, the second is removed, the rows are gone from the list, and the new session starts normally.

**Acceptance Scenarios**:

1. **Given** an Exited session after a restart, **When** the user deletes it and chooses to keep its workspace, **Then** the row is removed and the workspace folder and branch remain on disk.
2. **Given** an Exited session after a restart, **When** the user deletes it and chooses to remove its workspace, **Then** the existing safeguards of Delete apply (including uncommitted-work warnings) and the workspace is removed only after confirmation.
3. **Given** all sessions were deleted, **When** the user creates a new session in the same project, **Then** it starts normally, with a name and branch that do not collide with a kept workspace, as for any other new session.
4. **Given** an Exited session is selected, **Then** no action starts a new session in its workspace, and the key summary does not offer one (Q-3 is not part of this slice).
5. **Given** an Exited session after a restart, **When** the user asks to stop it, **Then** the existing notice that only Delete applies is shown.

---

### User Story 5 - An agent that lost its network during sleep shows whatever state it lands in (Priority: P3)

During sleep the network connection of an agent dropped. When the machine wakes, the agent tool prints its own error and ends up in some state, usually Idle or Waiting. The manager shows that state like any other, without adding a special status or a message of its own.

**Why this priority**: It documents a boundary rather than adding behavior. The manager reports what the tool shows, never more.

**Independent Test**: With a fake agent screen that shows a connection error and an input prompt after the gap, assert the row shows the status the ordinary rules give (Idle or Waiting), and that no special status, notice, or retry appears.

**Acceptance Scenarios**:

1. **Given** an agent printed a network error during sleep and is back at its input prompt, **When** the machine wakes, **Then** the row shows the status the ordinary detection rules give for that screen, and the wake bell rules of Story 1 apply to the change.
2. **Given** the screen is ambiguous or unrecognized, **Then** the row shows Working, never Waiting (ordinary rule of 005).
3. **Given** an agent lost its connection during sleep, **Then** the manager never retries, resends, or types anything into the session.

---

### Edge Cases

- **Short lid close**: a pause too short to be recognised as a sleep is handled by the ordinary observation; the "at most one bell" rule still holds for changes shown by the same check, and nothing is lost.
- **Wake gap larger than the hold time**: changes found at wake need the ordinary holding time to settle; they are still shown within 2 seconds of the wake check and still produce at most one bell between them, even if they settle on different checks.
- **Session whose first status for this run was not decided before sleep** (for example a session the manager had just started): no bell for it, per the baseline rule of 006.
- **A session changes during sleep and changes back before wake** (for example Working, then Idle, then Working): only the status seen at wake counts; no bell for the unseen changes.
- **A session ends on its own during sleep** (the agent exits): the row shows Exited after wake and the change is silent, as every change to Exited is.
- **The session host itself did not survive sleep** (host process killed while asleep): handled by the existing host-lost rules of 008, not by the wake logic; every row shows Exited and the single host-lost message appears once.
- **Machine restarts while the manager is open**: the manager ends with the machine; the next launch is Story 3. There is no live recovery.
- **Saved state is damaged after an abrupt power loss**: handled by 008 (defaults loaded, damaged copy kept aside); nothing is deleted. The wake and restart rules apply on top of it.
- **After a restart a session host exists but is empty**: the same as no host; recorded rows show Exited; the host is not treated as "lost" because nothing was live at a previous check of this run.
- **A host that was restored after the restart already lists a live session whose name matches a record**: the row follows what the host reports (live), as at any launch; the manager does not claim any session came back from the restart.
- **Many sessions** (10): wake refresh and restart display stay within the existing interactive budgets.
- **A second manager launched right after a restart**: the single-instance rule (FR-7.5) still applies.

## Requirements *(mandatory)*

### Functional Requirements

**Sleep and wake**

- **FR-001**: Agent sessions MUST survive machine sleep: the manager MUST NOT stop, restart, resize, or send input to any session because the machine slept or woke.
- **FR-002**: The manager MUST treat a forward wall-clock step of more than five observation intervals between two consecutive observation ticks as a wake gap (the existing `is_wall_gap` rule of 005; a backward step is never a wake gap). The tick that sees the gap is the wake check. In that same tick the manager MUST refresh every session's status from the agents' current screens, with no status kept only because time passed (005 FR-026).
- **FR-003**: After a wake, every row MUST show its current status no later than 2 seconds after the wake check observed it, including sessions whose status changed while asleep.
- **FR-004**: Statuses seen before the sleep MUST NOT count as proof of the status after it: a wake MUST restart the holding time that confirms a new status, so a screen frozen before sleep cannot confirm a stale verdict.
- **FR-005**: The wake refresh window MUST open at the wake check and close 2 seconds later by the poll timer (the monotonic clock of 006 coalescing), bound included. For all qualifying changes (Working to Waiting, Working to Idle, per 006 FR-001) displayed on a tick inside that window, the manager MUST sound at most one bell in total. It MUST sound exactly one if at least one such change is not kept quiet by another rule.
- **FR-006**: The bell for a wake MUST sound when the first qualifying change in the window that is not quiet is displayed. A quiet change (attached session, baseline, Stop or Delete in progress) MUST NOT use up the wake's bell. Later changes in the same window MUST NOT sound another bell, even when they settle on a later tick.
- **FR-007**: A qualifying change displayed after the window closes MUST follow the ordinary bell rules of 006, with no suppression left over from the wake. A new wake gap while a window is open MUST open a new window from the new wake check.
- **FR-008**: All other bell rules of 006 MUST still apply on wake: the attached session is quiet, changes to Exited are silent, the first status decided in this run is a baseline and never rings, the 1-second coalescing applies inside and after the window, and the stored bell setting off keeps every bell silent. A ring from before the wake gap MUST NOT absorb the wake bell: the wake check clears the bell's memory of its last ring, because the poll timer does not advance during sleep.
- **FR-009**: The wake handling MUST NOT delay, hide, or merge the rows themselves: every row, count, preview, and time in status updates individually; only the bell is merged (006 FR-010).
- **FR-010**: Time in status MUST count wall-clock time, including the time the machine was asleep. A session still in the same status after wake MUST keep its original start time.
- **FR-011**: A session whose status changed during sleep MUST get this start time. For a new Waiting or Idle status, the start is the host's last-output time for the pane, clamped into `[wall second of the last tick before the gap, wall second of the wake check]` (the launch rule of 005 FR-023). With no last-output time, and for a new Working or Exited status, the start is the wall second of the wake check.
- **FR-012**: Time in status MUST be `now − start`, saturating at 0. It MUST NOT be negative and MUST NOT make the manager fail when the wall clock moves backward: it shows `0s` until the clock passes the status start again. Long spans MUST use the existing largest-unit format with no upper cap.
- **FR-013**: If an agent lost its network connection during sleep, the manager MUST show whatever status the ordinary detection rules give for the agent's screen, and MUST NOT add a status, notice, retry, or input of its own for it.
- **FR-013a**: A wake MUST NOT show a notice or message of its own. A Quick prompt the user held before the sleep MUST still be delivered under the 007 rule (first Idle observation), which does not count as input caused by the wake. A Stop in progress at sleep MUST continue its escalation on the poll timer, and the wake MUST NOT start, speed up, or cancel it. The same wake rules MUST apply while the user is attached (006 attached loop).

**Machine restart**

- **FR-014**: After a machine restart, on launch every recorded session whose agent is no longer running MUST show Exited (FR-7.3, FR-7.6), and no recorded session MUST show as running unless the session host reports it running.
- **FR-015**: Launch after a restart MUST NOT delete, move, or modify any workspace folder or branch, and MUST NOT drop any session record.
- **FR-016**: Exited rows after a restart MUST keep their project, name, branch, and tool. A record that was not Exited before the restart and is found gone MUST get `status_since` = the launch wall second (not before it, not a value from before the restart). A record that was already Exited MUST keep its saved `status_since` unchanged. Exited rows show no preview and offer Delete only.
- **FR-017**: Launch after a restart MUST NOT sound a bell and MUST NOT show a message for the restart itself; the Exited rows are the signal.
- **FR-018**: The user MUST be able to delete each Exited session through the normal Delete flow, choosing to keep or remove its workspace, and to create new sessions as usual. No other path to reuse an Exited session MUST exist: no revive, no restart, no fork, and no "start a new session in the same workspace" (Q-3 left out of scope).
- **FR-019**: A restart MUST be handled by the existing launch reconciliation, so a manager launch with no restart and the same data behaves exactly as before (no regression of 008).

**Non-functional**

- **FR-020**: The wake and restart behavior MUST add no network listener, data sent off the machine, telemetry, or stored prompt text or agent output (Constitution VI), and MUST NOT add a new saved field that persists bell or sleep data.
- **FR-021**: The wake and restart behavior MUST work on Linux and macOS, with platform differences kept out of the rules (Constitution VII); the behavior is derived from the wall clock gap and the host's answers, with no dependency on an operating-system sleep notification.
- **FR-022**: Existing budgets MUST still hold with 10 sessions: key feedback within 100 ms, status change visible within 2 seconds, idle CPU unchanged.

### Key Entities *(include if feature involves data)*

- **Wake gap**: A forward wall-clock step of more than five observation intervals between two consecutive observation ticks. It marks that the machine slept. It is derived at run time and never saved.
- **Wake refresh**: The window from the wake check to 2 seconds after it by the poll timer, bound included, and the status changes displayed in it. Its qualifying changes that are not quiet share one bell. Run-time only, never saved.
- **Session record**: The saved record of a session (project, name, branch, tool, workspace, status start). After a restart it is kept as it is and the session shows Exited.
- **Time in status**: How long the displayed status has held, in wall-clock time, from the status start time stored for the session.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of automated runs of the lid-close scenario (two sessions Working, both finish asleep), after wake both rows show Idle within 2 seconds and exactly 1 bell sounds.
- **SC-002**: With between 2 and 10 sessions changing to Idle or Waiting during one sleep, exactly 1 bell sounds in 100% of runs, even when the changes settle on different checks, and every row shows its own status within 2 seconds.
- **SC-003**: With no status change during sleep, 0 bells sound in 100% of runs, and no session receives any input.
- **SC-004**: A session Waiting for 40 minutes, 30 of them asleep, shows 40 minutes in 100% of runs after wake; a session unchanged across sleep never has its time reset.
- **SC-005**: With a backward clock jump or a multi-day sleep, 0 rows show a negative or overflowing time and 0 crashes occur.
- **SC-006**: After a simulated restart with five recorded sessions, all 5 rows show Exited and all 5 workspace folders and branches still exist, in 100% of runs, with 0 bells.
- **SC-007**: After a simulated restart, deleting one Exited session with its workspace kept and another with its workspace removed leaves the first on disk and removes only the second, and a new session then starts normally, in 100% of runs.
- **SC-008**: A scripted change shown more than 2 seconds after the wake check and more than 1 second after the wake bell (both by the poll timer) rings in 100% of runs, so the wake never silences a later change.
- **SC-010**: A bell rung less than 1 second of poll-timer time before a wake gap never absorbs the wake bell (1 bell in 100% of runs), and an attached session's change during sleep never uses up the wake bell for another session's change.
- **SC-009**: The test suite for this feature runs with no real sleep, no real reboot, no real agent, and no real terminal, using an injected clock, a fake session host, and fake agent screens.

## Assumptions

- A sleep is recognised by the wall-clock gap between two checks being more than five ordinary check intervals (the rule already used for holding times, 005); shorter pauses are indistinguishable from a slow check and follow the ordinary rules.
- The wake refresh runs within the existing check cycle: no new host calls beyond the ordinary checks, and no operating-system sleep or wake notification is used, so it works the same on Linux and macOS and in tests.
- "At most one bell for a wake" means exactly one when at least one qualifying change is shown inside the wake refresh window and is not kept quiet (attached session, baseline, Stop or Delete in progress, setting off). The one bell sounds with the first such change, and a ring from before the gap does not absorb it (FR-008).
- The status start of a session that changed during sleep cannot be known exactly; the bounds in FR-011 are the guarantee, and the last-output time of the host is used where it is available, as at launch.
- A restart always ends the manager and every agent, so there is no live-restart path; the next launch finds the host empty or newly started. No reboot detection and no reboot message are added.
- Exited rows after a restart show a time in status that starts at the launch check that found them gone, the same rule as for other sessions found gone at launch (`src/launch.rs`). Records already Exited before the restart keep their saved start.
- Q-3 (start a new session in the Exited session's workspace) is left out by decision of this slice, per its scope boundary: conservative choice, no new action; the user keeps the workspace on Delete and creates a new session.
- Features this slice builds on are already in place: launch reconciliation and Exited display (003, 008), live status and holding time (005), the attention bell and its coalescing (006), the Delete flow with workspace keep or remove (004), and the host-lost and Unassigned handling (008).
- Tests rely on an injected wall clock and a fake session host (Constitution II); nothing here needs a person, a real sleep, or a real reboot (Constitution I).
