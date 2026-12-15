# Feature Specification: Live Status for Claude Code Sessions

**Feature Branch**: `feature/005-live-status-claude-code`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/005-live-status-claude-code.md (id 005, live-status-claude-code). Use SPECIFY_FEATURE_DIRECTORY=specs/005-live-status-claude-code. Use GIT_BRANCH_NAME=feature/005-live-status-claude-code — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

- Q: Where do the recorded Claude Code output samples come from, given no real, logged-in Claude Code can run in the build? → A (source: constitution I and II, C-2; default for the format): Samples are plain-text screen captures (visible screen only, after escape sequences are rendered to text, plus a raw variant with escape sequences for the sanitizing tests) authored to reproduce Claude Code's visible screens. Each sample file names the Claude Code version whose screen it reproduces, its expected classification (status or undecidable), and its expected confidence. Tests never run a real Claude Code. The sample test fails if a sample lacks any of these three fields. Re-recording samples from a real installed Claude Code is operator work listed under "Out of autonomous scope" in the plan, never a task.
- Q: Which displayed transitions are allowed, given that the agent can change faster than the holding time (for example a permission dialog cancelled with `Esc` goes straight back to the empty input)? → A (source: data-model lifecycle, FR-013 "without inventing intermediate ones"; default): Only two lifecycle rules filter the displayed status: Exited is terminal, and nothing returns to Starting. Every other change between Working, Waiting, and Idle that held for the holding time is shown directly, including Waiting → Idle and Idle → Waiting. Starting moves to Working when a confident Working screen holds (for example the user attached and prompted during launch). The bell slice (006) defines its triggers on these displayed transitions.
- Q: When does the low-confidence marker appear, and does it reset the time in status? → A (source: FR-010, edge case "Screen is blank"; default): The holding time applies to "undecidable" like any other verdict: a row shows Working with `?` only after the screen has been undecidable on two consecutive observations, and until then the previous displayed status stays. The marker is shown only with Working, never with Starting or Exited. Gaining or losing the marker while the status stays Working does not restart the time in status.
- Q: How are observations counted and what do they cost? → A (source: Assumptions "Observation window", FR-023; default): Observations run every 500 milliseconds. A session whose screen is unchanged since the previous observation keeps its previous verdict without re-classifying, and that observation still counts toward the holding time. A failed observation (host timeout or unexpected answer) changes no displayed status and restarts any pending hold for the affected sessions. One observation tick MUST make a bounded number of session host calls that does not grow with the number of sessions (verified by counting calls on the fake session host with 1 and 10 sessions).
- Q: The preview is up to 3 lines, but a Waiting dialog's question plus its options can be longer, and its last lines may be borders or a footer. What does a Waiting preview show? → A (default): For Waiting, the adapter identifies the question line of the dialog; the preview starts at that line and shows it and the following non-empty lines, up to 5 lines in total. For every other status the preview is the last 3 non-empty lines of the visible screen. In both cases a line made only of spaces and box-drawing characters counts as empty. When rows are short, the preview loses lines from the bottom first, so the question line stays.
- Q: How does the key summary show the jump key, given that the 003 summaries already use about 75 of 80 columns? → A (default; realigns FR-018 with US2-8): `w Next waiting` is the first entry of the three list summaries (project header selected, running session selected, Exited session selected) whenever at least one session is Waiting, and it is absent otherwise, so it is visible at 80 columns exactly when it is useful. The remainder of each summary is unchanged from 003 and is clipped at the right edge as before. The 003 "running session selected" summary applies to every status except Exited (Starting, Working, Waiting, Idle).
- Q: What does `w` do when the only Waiting session is already selected? → A (default): The selection stays on it and no notice is shown. The `No session is waiting.` notice appears only when no session is Waiting; it follows the 003 notice rules (cleared at the next key press other than Quit).
- Q: What exactly does a project header show? → A (source: 003 header format; default for the marker): The 003 counts stay as they are, zeros included: `Starting n  Working n  Waiting n  Idle n  Exited n`. A folded group with at least one Waiting session adds `  ! waiting` right after the counts and before `  no isolation` (if shown). Unfolded groups never show the marker. The project name is cut first so counts and marker stay visible.
- Q: Where do `slow start` and `?` appear in a row? → A (default): Both follow the status label, separated by one space (`<symbol> Starting slow start`, `<symbol> Working ?`), before the name. Column dropping never removes them; the name is truncated first. `slow start` appears when the session has been Starting for more than 30 seconds, measured from the recorded start of Starting (so it survives a manager relaunch).
- Q: US5-3 refers to a minimum window size and an "enlarge the window" message from a previous slice, but no slice defined one. What happens below the size the row needs? → A (source: 001–003 specs, which add no minimum size; default): This slice adds no minimum-size message (EC-2.5's message is deferred). After all droppable columns are gone, the name is truncated down to `…`; anything still too wide is clipped at the right edge, never wrapped.
- Q: How is the status saved, and what does a relaunched manager show before its first decision? → A (source: FR-025, 003/004 state rules; default for the format): The saved-state format version increases by one and each session record gains the time its last known status began (wall-clock seconds), next to the status, which accepts all five values. Files of earlier versions load with that time absent and statuses as written. The low-confidence flag, the preview, and screen contents are never saved. At most one atomic write happens per observation tick, and only when a displayed status changed. After launch, a row shows its saved status (with its saved start time, if any) until a verdict has held for the holding time; Exited from liveness is shown at once.
- Q: FR-024 constrains log records, but oxherd has no log. Does this slice add one? → A (source: constitution VI, YAGNI): No. This slice adds no logging. If a later slice adds a log, FR-024's content rule applies to it. Verification: a sentinel string printed by a fake agent never appears in the state directory or in any file the manager writes.
- Q: What happens to sessions of a tool with no detection adapter (Antigravity in this slice, or an unknown tool id)? → A (source: scope boundary, constitution V; default): Antigravity gets no detection here and no Antigravity session can be created. A session whose tool has no detection adapter shows Working with `?` from its first observation (never Starting, so no `slow start`), and liveness still decides Exited.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See at a glance what every agent is doing (Priority: P1)

A developer has several Claude Code sessions running across projects. Without attaching to any of them, they look at the one list and see, per session, whether the agent is Starting, Working, Waiting for them, Idle (finished its turn), or Exited. Each row shows a status symbol and text label, the session name, the tool, the branch (or "project dir"), and how long the session has been in its current status. Each project header shows how many of its sessions are in each status. Changes appear by themselves, without any key press.

**Why this priority**: This is the core of the product: knowing where attention is needed without visiting any session. Without it, the manager is only a launcher.

**Independent Test**: Start sessions whose fake agent prints scripted screens (a working screen, a permission question, an empty input box) and a session whose fake agent exits. With an injected clock and a private session host, drive the manager with no key events and assert the rows and header counts show Working, Waiting, Idle, and Exited with the correct symbol, label, and time in status.

**Acceptance Scenarios**:

1. **Given** a session whose agent is producing output or running an action, **Then** its row shows the Working symbol and the label `Working`.
2. **Given** a session whose agent finished its turn and is showing an empty input ready for a new prompt, **Then** its row shows the Idle symbol and the label `Idle`.
3. **Given** a session whose agent is blocked on a permission request, a question, or a choice, **Then** its row shows the Waiting symbol and the label `Waiting`.
4. **Given** a session whose agent process has ended, **Then** its row shows the Exited symbol and the label `Exited` (as in the previous slice), and the row never returns to another status.
5. **Given** any status, **Then** the five statuses have five distinct symbols, each row carries both symbol and label, and no status is distinguishable only by color.
6. **Given** a session whose displayed status changes, **When** no key is pressed, **Then** the new status, the updated header counts, and a time in status restarted from zero appear within 2 seconds of the change in the agent's output.
7. **Given** a session in the same status for 3 minutes, **Then** its row shows `3m`; the time format uses the single largest unit (`45s`, `12m`, `3h`, `2d`).
8. **Given** a project with 2 Working, 1 Waiting, and 1 Idle session, **Then** its header shows those counts (all five statuses are counted), whether the group is folded or unfolded.

---

### User Story 2 - Notice a waiting agent and see what it asks (Priority: P1)

An agent stops and asks for permission. The developer sees the row turn to Waiting, selects it, and reads a short preview of the agent's latest output lines, which shows the question. With one key they jump to the next Waiting session across all projects, even when its project is folded. A folded project header visibly flags that it contains a Waiting session.

**Why this priority**: A blocked agent is the costliest idle resource. Spotting it quickly and knowing what it asks (to answer by attaching) is the product's central benefit.

**Independent Test**: Script a fake agent that prints a permission question and waits. Assert the row shows Waiting within 2 seconds, the selected row's preview contains the question lines, a folded header flags Waiting, and the jump key moves the selection to that session from any starting selection.

**Acceptance Scenarios**:

1. **Given** Claude Code asks for permission, **When** the question appears on screen, **Then** the row shows Waiting within 2 seconds and the preview of the selected row shows the question.
2. **Given** a question or a choice dialog (not only a permission request), **Then** the row also shows Waiting and the preview starts at the question line and shows it and the following options, up to 5 lines in total.
3. **Given** a session is selected, **Then** a short preview of its latest output lines is shown directly beneath its row; **Given** a project header or no row is selected, **Then** no preview is shown.
4. **Given** the user answers (by attaching) and the agent resumes, **Then** the row returns to Working, then to Idle when the turn finishes, each within 2 seconds.
5. **Given** a project group is folded and contains a Waiting session, **Then** its header still shows the status counts followed by the attention marker `! waiting`; **Given** no Waiting session, or the group is unfolded, **Then** the marker is absent.
6. **Given** two Waiting sessions in different projects (one in a folded group) and the selection elsewhere, **When** the user presses the jump key `w`, **Then** the selection moves to the next Waiting session after the current selection in list order, wrapping from the end to the start, unfolding its project if folded; pressing it again moves to the following one.
7. **Given** no session is Waiting, **When** the user presses `w`, **Then** the selection does not move and a notice says `No session is waiting.`
8. **Given** at least one session is Waiting, **Then** the key summary line on the main screen starts with `w Next waiting`; **Given** no session is Waiting, **Then** the entry is absent.
9. **Given** the only Waiting session is already selected, **When** the user presses `w`, **Then** the selection stays on it and no notice is shown.

---

### User Story 3 - Never be misled when the manager is unsure (Priority: P1)

Status detection can be wrong when output is ambiguous, changing quickly, or after Claude Code is updated and prints differently. The manager must prefer an honest "probably still working" over a false Waiting or Idle. Brief flicker between Working and Idle is smoothed. When Claude Code's output changes shape, rows show Working with a subtle low-confidence marker, and Attach still works.

**Why this priority**: A false Waiting trains the developer to ignore the signal; a false Idle hides work in progress. Trust in the list is the feature.

**Independent Test**: Feed recorded output samples (committed in the repository) for each status, a rapid Working/Idle alternation, and a sample from an "updated" Claude Code whose shape is unrecognized. Assert the expected displayed status and marker for each, with the holding time controlled by an injected clock.

**Acceptance Scenarios**:

1. **Given** the agent's output alternates between a working shape and an idle shape faster than the holding time, **Then** the displayed status does not flicker: a status is displayed only after it was observed continuously for the holding time (Assumptions).
2. **Given** the output after an update matches no known shape for the holding time, **Then** the row shows Working with the low-confidence marker `?` after the label (not color alone), and the preview still shows the latest lines; **Given** the row was already Working, **Then** its time in status does not restart.
3. **Given** the output contains cues for two different statuses at once (for example an activity indicator and a permission question), **Then** the manager treats it as not decidable and shows Working with the marker; it never picks Waiting or Idle from conflicting cues.
4. **Given** a low-confidence row, **When** the output later matches a known shape for the holding time, **Then** the marker disappears and the recognized status is shown.
5. **Given** a low-confidence row, **Then** Attach, Stop, and Delete work exactly as for any other row.
6. **Given** the status cannot be decided at any moment, **Then** the manager shows Working (with the marker) and never Waiting or Idle.
7. **Given** the manager is looking at a session whose process has ended, **Then** Exited is shown without waiting for the holding time (liveness is definitive, as in the previous slice).

---

### User Story 4 - Know when a launching agent is stuck (Priority: P2)

A new session is Starting until Claude Code is ready for input. If a first-run prompt or a login screen holds it up, the row adds "slow start" after 30 seconds so the developer knows to attach and look.

**Why this priority**: Starting is the first status every session shows, and a stuck launch is otherwise indistinguishable from a slow one. It is secondary to the core Working/Waiting/Idle signal.

**Independent Test**: With a fake agent that stays on an unrecognized startup screen and an injected clock, assert the row shows Starting, then `slow start` once 30 seconds have passed, and clears it when the agent becomes ready. With a fake agent that shows its ready input at once, assert Starting then Idle.

**Acceptance Scenarios**:

1. **Given** a session was just created, **Then** its row shows Starting until the agent is recognized as ready for input; it then shows Idle (no prompt is sent in this slice). **Given** a confident Working screen holds while Starting (for example the user attached and prompted), **Then** the row shows Working.
2. **Given** a session has been Starting for over 30 seconds, **Then** its row adds the text `slow start`; **Given** it becomes ready afterwards, **Then** the text disappears.
3. **Given** the startup screen is a permission, question, or choice dialog of the shape the tool uses for those, **Then** the row shows Waiting (not Starting), since the agent is blocked on the user.
4. **Given** the startup screen is not recognized (for example a login screen), **Then** the row stays Starting (never a guessed Waiting or Idle) until it is recognized or ends.
5. **Given** the agent ends while Starting (launch fails), **Then** the row shows Exited.

---

### User Story 5 - Keep the list usable on any screen and with any text (Priority: P2)

The developer works in an 80×24 terminal, with long session names, and output that contains wide characters (CJK, emoji) and escape sequences. The list stays readable, never wraps or breaks, and agent output can never alter what the manager draws outside the preview text.

**Why this priority**: The list is the main screen; a broken layout makes the status signal unreadable. It follows the signal itself in importance.

**Independent Test**: Render with an in-memory terminal at 80×24 and at narrower and wider sizes, with sessions whose names and preview lines are long and contain wide characters, combining marks, and raw escape sequences. Assert snapshots: no wrapping, ellipsis at the right display width, no split wide character, columns dropped in the specified order.

**Acceptance Scenarios**:

1. **Given** an 80×24 terminal with the selected session's preview showing, **Then** the status, name, and header counts of every row remain visible and the selected row stays on screen.
2. **Given** a session name or preview line wider than its space, **Then** it is cut to fit with an ellipsis `…`, measured in display width (a wide character counts as two columns and is never split), and never wrapped.
3. **Given** a window narrower than the row needs, **Then** columns are dropped in this order: time in status, then tool, then branch; status symbol, label, and name stay (with `?` or `slow start` if shown); when still too narrow, the name is truncated down to `…` and the rest is clipped at the right edge, never wrapped (no minimum-size message in this slice).
4. **Given** agent output with terminal escape and control sequences (colors, cursor moves, a screen clear, a bell character), **Then** the preview shows only the printable text; no sequence reaches the terminal the manager draws on.
5. **Given** the window is resized, **Then** the list and preview re-lay out on the next draw without losing the selection.

---

### User Story 6 - Right status after the manager restarts (Priority: P3)

The developer quits the manager (or it crashes) while agents keep running. On relaunch, each running session shows its current status again, and its time in status is correct where it can be determined.

**Why this priority**: Sessions outlive the manager, so the status must be rebuilt from what is on screen, not from memory of the last run. It is rarer than live use.

**Independent Test**: Create sessions in Working, Waiting, and Idle states with fake agents, quit the manager, change one agent's screen while it is closed, relaunch against the same private session host and state, and assert each row shows the status of its current screen with the right time in status.

**Acceptance Scenarios**:

1. **Given** a session became Waiting while the manager was closed, **When** the manager launches, **Then** the row shows Waiting (and no other effect occurs; the bell is a later slice).
2. **Given** the saved state records when the last known status began, **When** the relaunched manager observes the same status, **Then** the time in status continues from the recorded time; **Given** the status differs or none was recorded, **Then** the time counts from the manager's first observation.
3. **Given** saved state from the previous slice (statuses Working or Exited only), **When** the manager launches, **Then** it loads without loss and shows live statuses at once.
4. **Given** a recorded session with no running process, **Then** it shows Exited as before.

---

### Edge Cases

- **Status observation fails** (the session host times out or answers unexpectedly): displayed statuses stay as they were, nothing becomes Exited, and the error notice of the previous slice applies. No status is guessed from a failed observation.
- **Screen is blank or cleared** (agent redrawing): not decidable; the displayed status is kept until a decision holds, and if the screen stays unrecognized for the holding time the row shows Working with the marker (a Starting row stays Starting).
- **Agent prints a very large amount of output** (megabytes per second): the manager reads only the visible screen, retains a bounded number of lines per session, and its memory does not grow.
- **Very long single lines or thousands of lines in one observation**: only the visible screen is considered; lines are cut for display, never retained whole.
- **Preview of an Exited session**: no preview is shown (viewing last output of an ended session is not part of this slice).
- **Selected session changes quickly** (key repeat): the preview follows the selection on the next draw with no lag beyond the key-feedback budget.
- **Many sessions change at once**: each row updates individually within the 2-second bound; one slow observation does not delay the others beyond the bound.
- **Session attached while its status changes**: the manager is not drawing while attached; on detach, statuses are refreshed and shown within 2 seconds, with the time in status computed from the change.
- **Stop or Delete in progress** (previous slice shows `stopping…`): the marker stays; the status label keeps updating until the session is Exited.
- **System clock moves backward**: time in status never shows a negative value; it shows `0s` until time passes again.
- **Unknown tool id on a recorded session, or a tool with no detection adapter** (a tool this build cannot classify, including Antigravity in this slice): a session of a known tool with no detection adapter shows Working with the marker from its first observation, never Starting; liveness still decides Exited. A saved session naming a tool id this build does not know keeps the existing saved-state rule: the state file is treated as damaged and set aside, so that session never reaches the list (plan L-15).
- **Waiting dialog cancelled or answered faster than the holding time**: the row moves directly to whichever status held (for example Waiting → Idle); no intermediate status is shown.
- **Machine sleep and wake**: after wake, every status is refreshed on the next observation; no status is kept only because time passed.

## Requirements *(mandatory)*

### Functional Requirements

**Statuses and rows**

- **FR-001**: Each session MUST show exactly one of five statuses: Starting (launching, not ready for input), Working (producing output or running actions), Waiting (blocked on a permission request, a question, or a choice), Idle (finished its turn and accepts a new prompt), Exited (process ended). The previous slice's rule that every live session is Working is replaced by this detection.
- **FR-002**: Each session row MUST show, in order: status symbol and text label, session name, tool, branch or "project dir", and time in the current status. Status MUST be conveyed by symbol and text, never by color alone, and the five symbols MUST be distinct.
- **FR-003**: Time in status MUST count from the moment the displayed status last changed, using the format `<n>s` below one minute, `<n>m` below one hour, `<n>h` below one day, and `<n>d` beyond, with the single largest unit. The displayed value MUST never be negative.
- **FR-004**: The status of every live session MUST follow its agent's output without user action, and a change MUST be visible in the list (row, time in status, header counts, preview) within 2 seconds of the change in the agent's output, including the holding time of FR-009.
- **FR-005**: Each project header MUST show the count of sessions per status for all five statuses, for folded and unfolded groups alike, in the 003 format with zeros included (`Starting n  Working n  Waiting n  Idle n  Exited n`). A folded header with at least one Waiting session MUST also show the attention marker `! waiting` right after the counts and before `no isolation` (if shown); an unfolded header never shows it. The project name is truncated first so counts and marker stay visible.
- **FR-006**: Within a project, sessions MUST stay ordered by creation time; a status change MUST NOT reorder rows.

**Detection**

- **FR-007**: The manager MUST infer status only from the agent's visible terminal output and from whether its process is running. It MUST NOT use any private interface of the agent tool, MUST NOT read or modify the tool's own configuration, and MUST NOT send input to a session in order to detect status.
- **FR-008**: Detection for Claude Code MUST live in one self-contained adapter behind the one common contract of tool adapters (launch, readiness, and classification into Working, Waiting, Idle, and Exited, each with a confidence), so that another tool is added by adding one adapter and changing nothing else, and a change in Claude Code's output is fixed in that adapter alone. A fake adapter driven by scripted output MUST exist for tests.
- **FR-009**: A newly detected verdict (a status or "undecidable") MUST be observed on two consecutive observations, 500 milliseconds apart, before the displayed status changes (Assumptions), so brief flicker between Working and Idle is not shown. Exited is displayed immediately. A session whose screen is unchanged keeps its previous verdict without re-classifying, and that observation counts toward the hold. A failed observation changes no displayed status and restarts any pending hold. The holding time and the observation interval MUST be controlled by an injected clock in tests.
- **FR-010**: When the manager cannot decide a status with confidence (output matching no known shape, no cue found, or cues for different statuses at once) and that verdict has held for the holding time, it MUST show Working with a subtle low-confidence marker (`?` after the label, separated by one space). It MUST NEVER show Waiting or Idle for an undecidable screen. The marker is shown only with Working. It MUST be cleared when a recognized status has held for the holding time. Gaining or losing the marker while the status stays Working MUST NOT restart the time in status.
- **FR-011**: A session in Starting that is undecidable MUST stay Starting (not Working) until it is recognized as ready, recognized as Working or Waiting, or ends. A Starting row that has been Starting for more than 30 seconds, measured from the recorded start of Starting, MUST add the text `slow start` right after the label, removed when the status changes. `?` and `slow start` are never removed by column dropping.
- **FR-012**: A session MUST leave Starting for Idle when the agent is recognized as ready for input and, in this slice, no prompt is pending; for Working when a confident Working screen holds; for Waiting when a blocking dialog is recognized; and for Exited when the process ends. A session whose tool has no detection adapter (Antigravity in this slice) never shows Starting: it shows Working with `?` from its first observation, and liveness decides Exited. A saved session with an unknown tool id follows the existing damaged-state rule and is not shown (see Edge Cases).
- **FR-013**: The displayed status MUST obey two lifecycle rules: nothing leaves Exited, and nothing returns to Starting. Every other change among Working, Waiting, and Idle that held for the holding time MUST be shown directly, including Waiting → Idle (for example a dialog cancelled with `Esc`) and Idle → Waiting. When the agent changes faster than the holding time, the manager shows the status that held, without inventing intermediate ones.
- **FR-014**: Detection MUST be verifiable against recorded output samples stored in the repository: for Claude Code, samples for each of Starting, Working, Waiting (permission, question, choice), Idle, and an unrecognized shape, each with its expected classification and confidence and the Claude Code version whose screen it reproduces. An automated test MUST classify every sample and fail on any mismatch or on a sample missing any of those three fields. Samples are authored captures (no real Claude Code runs in tests) and contain no personal data, credentials, or real prompts.

**Preview**

- **FR-015**: The selected session row MUST be followed by a short preview of its latest output lines, each indented under the row, replaced on every change and cut with an ellipsis (FR-021). For Waiting, the preview MUST start at the dialog's question line (identified by the adapter) and show it and the following non-empty lines, up to 5 lines in total. For every other status it MUST be the last 3 non-empty lines of the visible screen. A line made only of spaces and box-drawing characters counts as empty.
- **FR-016**: The preview MUST show only printable text: terminal control and escape sequences and control characters in agent output MUST be removed before display so nothing the agent prints can move the cursor, clear the screen, ring a bell, or change styles outside the preview text.
- **FR-017**: No preview is shown for a project header selection, for an Exited session, or when the window has too few rows; the preview MUST never hide the selected row, and it shrinks (losing lines from the bottom, so a Waiting question line stays) before any row is hidden.

**Jump to next Waiting**

- **FR-018**: The key `w` MUST move the selection to the next Waiting session after the current selection in list order across all projects, wrapping around, unfolding its project if folded. With no Waiting session, the selection MUST NOT move and a notice `No session is waiting.` is shown. With a project header or nothing selected, the search starts from that position. When the only Waiting session is already selected, the selection stays and no notice is shown. Whenever at least one session is Waiting, `w Next waiting` MUST be the first entry of the three list key summaries (project header, running session, Exited session selected); otherwise it is absent. The rest of each summary is the 003 text, clipped at the right edge as before. The 003 "running session selected" summary applies to Starting, Working, Waiting, and Idle.
- **FR-019**: The jump key MUST NOT conflict with any existing main-screen key and works wherever the main screen accepts the list keys.

**Layout and responsiveness**

- **FR-020**: The list MUST stay usable at 80×24. When the window is narrower than the row needs, columns MUST be dropped in this order: time in status, then tool, then branch. Status symbol, label, `?`/`slow start`, and name are never dropped; when still too narrow, the name is truncated down to `…` and anything still too wide is clipped at the right edge, never wrapped. This slice adds no minimum-size message (EC-2.5's message is deferred).
- **FR-021**: Session names, branch names, and preview lines too wide for their space MUST be truncated with `…` measured in display width, never wrapped, never splitting a wide character or a combining sequence. Wide characters (CJK, emoji) MUST be laid out without shifting other columns.
- **FR-022**: Key presses in the list MUST show visible feedback within 100 milliseconds, including while many sessions change status.

**Efficiency and privacy**

- **FR-023**: With 10 idle sessions and no user input, the manager's own processor use MUST stay under 2% of one core on average, and its memory MUST NOT grow with the volume of agent output: per session it keeps only the visible-screen lines it needs, bounded in count and width, regardless of how much output the agent produced. One observation tick MUST make a bounded number of session host calls that does not grow with the number of sessions (the same count with 1 and 10 sessions on the fake session host).
- **FR-024**: Agent output MUST NOT be written to saved state or to any file the manager writes. This slice adds no log; if a later slice adds one, any log record of a status change MUST contain only the session name, the old and new status, and whether confidence was low.
- **FR-025**: Saved state MUST record each session's last known status (all five statuses) and the time it began (wall-clock seconds), under a saved-state format version one higher than 004's, so a relaunch can show the time in status where it can be determined. Saved state written by earlier versions MUST still load, with the start time absent. The low-confidence flag, preview, and screen contents MUST NOT be saved. At most one atomic write happens per observation tick, and only when a displayed status changed. After launch, each row shows its saved status (and saved start time, if any) until a verdict has held for the holding time; Exited from liveness is shown at once. If the saved state cannot be written, displayed statuses are kept in memory and the previous slice's error notice applies; nothing else is lost.
- **FR-026**: At launch, and after a session host failure or machine sleep, the manager MUST refresh every status from the current screens rather than trusting the saved last known status. A status that became true while the manager was closed MUST be shown on launch, with time in status from the recorded start when the same status is still observed, otherwise from the first observation.
- **FR-027**: Attach, detach, Stop, Delete, session creation, and the session limit MUST keep working exactly as in the previous slices, whatever the displayed status or confidence.

### Key Entities *(include if feature involves data)*

- **Session status**: One of Starting, Working, Waiting, Idle, Exited, with the moment it began (for time in status) and a low-confidence flag (Working only). Derived from the screen and liveness; only the status and its start time (wall-clock seconds) are saved, in a saved-state format version one higher than 004's.
- **Pending verdict**: Per session, the latest verdict not yet displayed and how many consecutive observations confirmed it. Transient; restarted by a failed observation.
- **Screen classification**: The adapter's verdict for one observation of a session's visible screen: a status or "undecidable", plus a confidence. Transient; the displayed status is derived from the classification history under the holding time.
- **Tool adapter (Claude Code)**: The single place that knows how Claude Code launches, signals readiness, and looks when working, waiting, or idle.
- **Recorded output sample**: A stored screen capture plus its expected classification; the evidence that detection works.
- **Preview**: The last few printable lines of the selected session's screen. Transient; never saved or logged.
- **Status counts**: Per project, how many sessions are in each of the five statuses; derived on demand.
- **Attention marker**: The `! waiting` text on a folded project header that contains a Waiting session.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of automated runs, a change in a fake agent's screen (to Working, Waiting, or Idle) appears in the row within 2 seconds, with the right symbol, label, and header counts, and with no key press.
- **SC-002**: Every recorded output sample for Claude Code (all statuses plus the unrecognized shape) is classified as expected: 100% match, with 0 samples classified as Waiting or Idle when the expected result is undecidable.
- **SC-003**: Across scripted rapid alternations between Working and Idle shorter than the holding time, 0 status flickers are displayed.
- **SC-004**: When output matches no known shape, 100% of rows show Working (or Starting when still launching) with the marker, and 0 show Waiting or Idle.
- **SC-005**: In a scripted run with 10 sessions of which one is Waiting, one `w` key press selects the Waiting session and its preview contains the question lines, with no Attach used, in 100% of runs.
- **SC-006**: At 80×24 with 10 sessions, long names, and wide characters, 100% of snapshot renders keep every row's status, label, and name visible with no wrapped line and no split wide character.
- **SC-007**: A session still in Starting after 30 seconds shows `slow start` in 100% of runs.
- **SC-008**: With 10 idle sessions the manager stays under 2% of one core on average, and after 100 MB of scripted agent output per session its retained screen data is the same size as after 1 MB.
- **SC-009**: 100% of escape and control sequences injected into agent output are absent from what the manager draws; 0 appear in saved state or logs, and no agent output text appears in either.
- **SC-010**: After relaunch, 100% of running sessions show the status of their current screen, including a Waiting that began while the manager was closed.

## Assumptions

- **Scope**: This slice adds live status detection for Claude Code only. It does not add Antigravity detection (003-antigravity), the bell or any attention sound (006), Quick prompt or initial prompt (007), settings (such as remappable keys or theme), a view of an Exited session's last output, or the "Unassigned" group.
- **Holding time**: A new verdict (status or "undecidable") is acted on after it has been observed on two consecutive observations, 500 milliseconds apart, so the hold adds at most about 1 second and the 2-second bound of FR-004 holds. The values are injected constants, not settings.
- **Observation window**: Detection looks at the visible screen of each session only (not scrollback), read through the session host every 500 milliseconds, with a per-tick number of host calls that does not grow with the number of sessions. Sessions whose screen has not changed since the last observation are not re-classified; their previous verdict counts as this observation.
- **Lifecycle filter**: Only "Exited is terminal" and "nothing returns to Starting" filter displayed changes; direct Waiting ↔ Idle changes are shown. The bell slice (006) defines its triggers on the displayed transitions of this slice.
- **Samples**: Recorded samples are authored to reproduce Claude Code's screens and name the Claude Code version they reproduce; refreshing them against a real installed Claude Code is operator work ("Out of autonomous scope" in the plan).
- **Tools without detection**: Antigravity gets no detection adapter in this slice (no Antigravity session can be created); any session of a tool without one shows Working with `?`.
- **Confidence**: "Confident" means exactly one status's cues are present and no cue of another status is. This is conservative by design (Constitution V: unknown resolves to Working, never Waiting).
- **Cues**: The concrete cues (for example the activity indicator while Working, the empty input box while Idle, the permission, question, and choice dialogs while Waiting) belong to the plan and the recorded samples, not to this spec. They are inferred from visible output only and are pinned to the Claude Code behavior the project constrains.
- **Starting dialogs**: A first-run or login screen not shaped like the tool's permission, question, or choice dialogs stays Starting and gets `slow start`; the user attaches to resolve it. A dialog of the recognized shape is Waiting even at startup, because the agent is blocked on the user.
- **Preview**: Up to 3 lines, the last non-empty lines of the visible screen; for Waiting, up to 5 lines starting at the question line. Kept only in memory for the selected session.
- **Jump key**: `w` is free among the current main-screen keys (`a`, `k`, `j`, `↑`, `↓`, `f`, `r`, `X`, `n`, `Enter`, `S`, `q`, checked in `src/ui/keys.rs`). Its summary entry is `w Next waiting`, shown first only while a session is Waiting. Remapping arrives with settings.
- **Minimum size**: No previous slice defined a minimum window size or an "enlarge the window" message, and this slice adds none; narrow windows drop columns, truncate the name, then clip.
- **Logging**: oxherd has no log, and this slice adds none.
- **Marker text**: The `?` after the label is the subtle low-confidence marker; the exact glyphs for the five symbols are a plan decision, provided they are distinct and readable in a plain terminal.
- **Time in status after relaunch**: Saved state carries when the last known status began. If the relaunched manager sees a different status, or none was saved, the time counts from its first observation (EC-4.8's "time since launch").
- **Verification**: All checks use fake agent executables printing scripted screens, recorded samples, an in-memory terminal, an injected clock, and a private session host with temporary state (Constitution I and II). The processor budget is checked with the existing budget-test approach; if it cannot be decided deterministically in the container, the plan documents the method and the automated bounded-work assertions stand in for it.
- **Platforms**: Identical behavior on Linux and macOS; display-width measurement does not depend on the platform.
- **Dependencies**: Builds on 003 (sessions, liveness, saved state, header counts provider, key summary), 002 (project headers and folding), 004 (branch shown in the row), and 001 (in-memory terminal testing, atomic saved state, error message standard).
