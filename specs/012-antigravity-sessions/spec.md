# Feature Specification: Run Antigravity Sessions

**Feature Branch**: `feature/012-antigravity-sessions`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/003-antigravity/001-antigravity-sessions.md (id 001, antigravity-sessions). Use SPECIFY_FEATURE_DIRECTORY=specs/012-antigravity-sessions. Use GIT_BRANCH_NAME=feature/012-antigravity-sessions — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

- Q: Does Antigravity get a Starting state and readiness-based delivery (A-4, A-5), replacing the 005/007 rule that a tool without detection never shows Starting? → A (source: breakdown 003/001 acceptance "a prompt sent to an Antigravity session still Starting is held and delivered once the tool is ready"; constitution V "readiness" is part of the adapter contract): Yes. A-4 and A-5 are confirmed. The 007 clarification "Antigravity never shows Starting, so a Quick prompt is delivered at once" no longer applies to Antigravity. Claude Code's rules (Starting leaves on any held detected status; pending prompt delivered at the first Idle) are unchanged.
- Q: How is readiness exposed and how does it drive the status? → A (source: constitution V, FR-016, 005 smoothing; default): Readiness is a pure per-screen yes/no answer of the adapter (reads only the sanitized visible screen; no I/O, no clock, no state, never sends input), alongside `classify` and `is_selection_dialog`. Whether an adapter recognizes readiness, and whether it recognizes Idle, are capabilities the adapter declares; the status and prompt code read only these capabilities, never the tool's identity. For a tool whose adapter recognizes readiness but no Working/Waiting/Idle (Antigravity in this slice): (1) while the displayed status is Starting, a screen the adapter calls ready is a readiness observation and any other screen keeps Starting; (2) Starting changes to Working with the `?` marker only after readiness is seen on `HOLD` (2) consecutive observations, the same holding rule as every other verdict; a non-ready observation in between restarts the count; (3) once the session has left Starting, every observation shows Working with the `?` marker at once (no hold) until liveness reports Exited, and it never returns to Starting. A tool whose adapter recognizes neither readiness nor status (test fakes only) keeps the 005 rule: Working `?` from the first observation, never Starting. Claude Code's status path is unchanged; readiness is not used for it. Tests: a Starting session fed [ready] stays Starting; fed [ready, ready] shows Working `?`; fed [ready, startup, ready] stays Starting; fed [startup] × N stays Starting.
- Q: What counts as Antigravity's ready cue, given the real tool's screens are unverified (macro-spec A-5, Q-7)? → A (source: constitution I/II/V, A-3; default): Only a positive ready-for-input cue counts. The adapter matches one specific cue, defined in planning against scripted samples stored in the repository; everything else (login, first-run, trust, loading, blank, unknown) is not ready. Samples MUST include at least: a blank screen, a login/first-run screen, a loading screen, a ready screen, a ready screen with extra lines around the cue, and a screen of unknown shape. Checking the cue against the real tool is operator work listed under "Out of autonomous scope" in the plan, never a task. If the real cue differs, the fix is in the Antigravity adapter and its samples alone (FR-008).
- Q: When exactly is a held prompt delivered to an Antigravity session, and how does the prompt module stay tool-agnostic (FR-008)? → A (source: 007 FR-011/FR-012 delivery order; default): The delivery condition depends on an adapter capability, never on the tool's identity: for a tool whose adapter recognizes Idle, at the first observation whose displayed status is Idle (007, unchanged); for a tool whose adapter recognizes no Idle, at the first observation whose displayed status is Working (that is, the session has left Starting through readiness). The 007 delivery order applies unchanged (save without the prompt, then send, then restore and retry on failure). A prompt restored after a failed send is retried at the next observation in which the condition still holds, including after a relaunch where the saved status is `working`. Test: a fake adapter with no Idle and a held prompt receives zero bytes while Starting and exactly one delivery at the first Working observation; the same scripted run with a fake adapter that recognizes Idle delivers only at Idle.
- Q: Can a Quick prompt to an Antigravity session that shows Working `?` warn about a selection dialog (007)? → A (source: 007 clarification "a tool with no detection adapter never warns"): No. The Antigravity adapter answers `false` for every screen in this slice, so the selection-dialog warning never shows for Antigravity sessions. A Quick prompt to a Working `?` Antigravity session is delivered at once (007 FR-009).
- Q: How does the user switch the tool field, and which tool is selected when the form opens? → A (source: existing form code, `ui/form.rs` tool field; default): The existing tool field is reused: it is the first field, Left/Right cycle through the offered tools while it has focus, and Tab/Shift+Tab move between fields as today. The offered tools follow the supported order (Claude Code, then Antigravity), and the first offered tool is selected when the form opens, so Claude Code is selected when installed, otherwise Antigravity. With one offered tool, the arrows leave it unchanged. A-7's "decided in planning" is resolved by this.
- Q: Which tools does the lookup cover now? → A (source: FR-001, `SESSION_TOOLS` in `adapters/mod.rs`): The session tools become exactly Claude Code and Antigravity, in that order, equal to the supported tools. The tool field, the New-session refusal, and the confirm-time check all use this list.
- Q: What do the "no tool" refusal and the "executable removed before confirm" error say now? → A (source: existing M-S-NO-TOOL and M-S-START-TOOL texts; default, keeping their structure): M-S-NO-TOOL: `Cannot create a session: no supported agent tool is installed (looked for: claude, agy). Nothing was created. Install Claude Code or Antigravity, then press n again.` M-S-START-TOOL names the chosen tool: `Could not create session "<name>": the executable "<command>" was not found on PATH. Nothing was created and no agent is left running. Install <display name>, then press Enter again.` (for Claude Code the text is unchanged). The launch-time "not found" notices are unchanged.
- Q: Does saved state need a new format version to record `antigravity` sessions? → A (source: existing state-store rules: a newer file is left untouched and launch fails, an unsupported tool id makes a file damaged; precedent of 007 bumping the version for a new value; default): Yes. The format version advances from 7 to 8; version 8 accepts the tool ids `claude` and `antigravity` and has no other change. Files of version 1 to 7 load as before, with no loss, and are not rewritten until the first change. Every write is version 8. This way an older oxherd meets a newer file (left untouched) instead of a damaged one (moved aside), so downgrading never loses Antigravity records. Tests: a version-7 file loads unchanged; a version-8 file with an `antigravity` session round-trips; a version-8 file with any other tool id is damaged.
- Q: The breakdown says recorded Antigravity sessions "show Exited at next launch" after uninstall; what if an agent still runs? → A (source: constitution III "tmux is the source of truth for what is running"; existing 010/008 liveness rules): A-6 is confirmed. Liveness alone decides; a recorded Antigravity session shows Exited only when its agent is no longer running. The executable's absence never changes a session's status.
- Q: Does the Antigravity adapter decide liveness, as the breakdown's wording "recognizes launch readiness and liveness" suggests? → A (source: constitution III and V, FR-009): No. Liveness comes from the session host for every tool. The adapter answers readiness and screen classification only. The Key Entities text is realigned.
- Q: Which existing checks may change, given SC-009 ("existing checks pass unchanged")? → A (default): Only checks whose expected values encode a rule this feature changes: the session tools list (Claude Code only), the rejection of `antigravity` as a stored tool id, the saved-state format version, the M-S-NO-TOOL and M-S-START-TOOL texts, and the 005/007 rule that a tool without detection never shows Starting. Every other check passes without edits.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start an Antigravity session beside Claude Code sessions (Priority: P1)

A developer has Claude Code and Antigravity installed. They open the New session form on a project. The tool field offers both tools. They pick Antigravity, confirm, and a new row appears in the same list as their Claude Code sessions. The row shows the tool "Antigravity". Antigravity runs in the session's workspace exactly as if the developer had typed its command by hand: their own login, configuration, and environment apply, and the manager passes nothing extra. Once Antigravity is ready for input, the row shows Working with the low-confidence marker (`?`), and it keeps showing that while the agent runs.

**Why this priority**: This is the feature. Without it the manager supports one tool and the developer cannot send a task to the tool that suits it. Everything else in this feature depends on an Antigravity session existing.

**Independent Test**: With fake `claude` and `antigravity` executables on a test search path and a fake session host, open the New session form and assert both tools are offered. Select Antigravity, confirm, and assert the row shows the tool "Antigravity", that the fake `antigravity` ran with no extra arguments in the session's directory, and that the manager passed no credentials. Feed ready output from the fake and assert the row shows Working with the marker.

**Acceptance Scenarios**:

1. **Given** both tools are installed, **When** the user opens the New session form, **Then** the tool field offers Claude Code and Antigravity and the user can choose either.
2. **Given** the user chose Antigravity and confirmed, **When** the session is created, **Then** a row appears in the same list as Claude Code sessions, in order of creation, showing the tool "Antigravity".
3. **Given** an Antigravity session has been created, **When** the agent starts, **Then** it runs the tool's ordinary command, with no extra arguments, in the session's workspace, with the manager's environment at confirm time.
4. **Given** an Antigravity session whose tool is ready for input, **When** the status is shown, **Then** the row shows Working with the low-confidence marker, and the same status shows in the project header counts.
5. **Given** an Antigravity session that shows Working with the marker, **When** the screen shows any content, including a permission request, **Then** the row never shows Waiting or Idle, and no bell sounds for it.
6. **Given** a Claude Code session and an Antigravity session in one project, **When** the user selects, attaches to, or detaches from either, **Then** both behave the same way and the Claude Code session is unaffected by the other.

---

### User Story 2 - Everything already built works for Antigravity (Priority: P1)

A developer treats an Antigravity session like any other. They create it with an isolated workspace, attach and detach, send a quick prompt, stop it, view its final output after it exits, and delete it. Nothing behaves differently because of the tool, except that status detail is reduced (Working with the marker) until the next slice.

**Why this priority**: The developer's promise is one list for every agent. If Antigravity sessions only partly work, the developer must remember which actions are safe per tool, and the manager loses its purpose.

**Independent Test**: Run the existing acceptance scenarios for isolated workspaces, attach and detach, stop, delete, quick prompt, pending prompts, and Exited output once with a Claude Code session and once with an Antigravity session (fake executables, fake session host), and assert the same outcomes in both runs. Assert that no part of the manager outside the tool's one adapter changes behavior by tool.

**Acceptance Scenarios**:

1. **Given** Antigravity is chosen and the isolated-workspace switch is on, **When** the user confirms, **Then** the session gets its own workspace and branch exactly as a Claude Code session does, and Antigravity starts inside it.
2. **Given** a running Antigravity session, **When** the user attaches, **Then** Antigravity receives every key and mouse input except the detach key, and the detach key returns to the list with the same row selected and the agent still running.
3. **Given** a running Antigravity session, **When** the user confirms Stop, **Then** the agent ends, the row shows Exited, and the workspace is unchanged.
4. **Given** a running Antigravity session, **When** the user confirms Delete, **Then** it is removed, stopping it first if needed, with the same workspace rules and confirmation as for Claude Code.
5. **Given** a running Antigravity session shows Working, **When** the user sends a Quick prompt, **Then** it reaches the agent at once, verbatim, as for a Working Claude Code session.
6. **Given** an Antigravity session has become Exited, **When** the user presses Attach on its row, **Then** the final output is shown read-only, or the "no longer available" message when the host no longer holds it, as for Claude Code.
7. **Given** Antigravity sessions and Claude Code sessions together, **When** the number of non-Exited sessions of both tools equals the session limit, **Then** a new session of either tool is refused with the existing message.

---

### User Story 3 - A prompt to a Starting Antigravity session is held until it is ready (Priority: P2)

A developer creates an Antigravity session with an initial prompt, or sends a Quick prompt to an Antigravity session that is still Starting. The manager does not type into the tool while it is still starting up (login, first-run screens, loading). It holds the prompt, says it is held, and delivers it once, as soon as Antigravity is recognized as ready for input.

**Why this priority**: Typing into a tool that is not ready loses the prompt or answers the wrong question. Holding it makes the quick prompt and initial prompt safe for the second tool. It is P2 because the session already works without it.

**Independent Test**: With a fake Antigravity that prints a startup screen, then a ready screen, create a session with an initial prompt, and assert nothing reaches the host before the ready screen and that the prompt is delivered exactly once after it. Repeat with a Quick prompt sent while the row shows Starting. Replay with a startup screen that never becomes ready and assert the prompt stays held and nothing is typed.

**Acceptance Scenarios**:

1. **Given** an Antigravity session shows Starting, **When** the user sends a Quick prompt, **Then** the prompt is held, the manager says it is held, and nothing is typed into the session.
2. **Given** a held prompt on an Antigravity session, **When** the adapter recognizes the tool as ready for input, **Then** the prompt is delivered exactly once, verbatim, and the session shows Working with the marker.
3. **Given** a session created with an initial prompt, **When** the tool becomes ready, **Then** the initial prompt is delivered exactly as in scenario 2.
4. **Given** an Antigravity session shows a login or first-run screen, **When** the manager observes it, **Then** the session stays Starting and the held prompt is not delivered.
5. **Given** an Antigravity session stays Starting for 30 seconds, **When** the list is shown, **Then** the row adds "slow start", so the user can attach and see why.
6. **Given** a held prompt, **When** the session becomes Exited or is stopped or deleted, **Then** the prompt is discarded and never delivered.
7. **Given** a held prompt and the manager is restarted while the session runs, **When** the manager starts again, **Then** the prompt is still held and is delivered once when the tool is ready, never twice.

---

### User Story 4 - Only installed tools are offered, and a missing tool is handled (Priority: P2)

The tool field is honest about what is on the machine. With only Claude Code installed it offers only Claude Code. With Antigravity uninstalled, the form no longer offers it, and recorded Antigravity sessions whose agent is no longer running show Exited at the next launch.

**Why this priority**: It keeps the form from offering a tool that cannot start and keeps old records truthful. It is P2 because it only matters when the installed set changes.

**Independent Test**: With fake executables placed on or removed from the test search path, assert the tool field offers exactly the installed supported tools for each of the four combinations. With a saved state that records Antigravity sessions whose fake host handles no longer live, launch the manager with no `antigravity` executable and assert those rows show Exited and the form does not offer Antigravity.

**Acceptance Scenarios**:

1. **Given** only Claude Code is installed, **When** the user opens the New session form, **Then** the tool field offers only Claude Code.
2. **Given** only Antigravity is installed, **When** the user opens the form, **Then** the tool field offers only Antigravity, which is the selected tool.
3. **Given** neither tool is installed, **When** the user triggers New session, **Then** it is refused with the M-S-NO-TOOL notice, which now names both tools it looked for (`looked for: claude, agy`) and tells the user to install Claude Code or Antigravity (see Clarifications).
4. **Given** recorded Antigravity sessions whose agents are no longer running and Antigravity has been uninstalled, **When** the manager launches, **Then** those sessions show Exited, the form no longer offers Antigravity, and the launch notice says Antigravity was not found.
5. **Given** Antigravity is removed while the manager runs, **When** the user confirms a new Antigravity session, **Then** creation fails with an error naming the missing executable and nothing is created.
6. **Given** an Antigravity session is running and its executable is later removed, **When** the manager observes it, **Then** it stays live and attachable (liveness alone decides).

---

### User Story 5 - The tool stays behind one adapter (Priority: P3)

A maintainer later improves Antigravity's behavior, or adds the next slice's status detection. They change one adapter and nothing else. The rest of the manager (list, status smoothing, bell, preview, prompts, host gateway) never asks which tool a session runs, except to display its name.

**Why this priority**: It protects the next slice and the constitution's adapter rule, but delivers no direct user-visible behavior, so it ranks last.

**Independent Test**: Run one shared adapter contract suite against the fake adapter, the Claude Code adapter, and the Antigravity adapter, and assert all pass. Run the manager's scripted end-to-end scenarios against the fake adapter and assert they pass without any reference to a real tool.

**Acceptance Scenarios**:

1. **Given** the adapter contract suite, **When** it runs against each adapter, **Then** all pass, including that no adapter returns Starting or Exited as a screen status, never sends input, and is pure.
2. **Given** an Antigravity screen of an unknown shape, **When** the adapter classifies it, **Then** the result is Working with low confidence and never Waiting.
3. **Given** a change to Antigravity's launch or readiness cue, **When** it is fixed, **Then** the fix is in the Antigravity adapter alone, and the tests for Claude Code are unaffected.

---

### Edge Cases

- **Both tools missing**: New session is refused as today; the notice names both tools the manager looked for. Existing records stay visible.
- **Only Antigravity installed**: the tool field offers Antigravity only and it is selected; there is nothing to switch.
- **Antigravity fails at launch** (bad install, missing login, wrong flag): the session becomes Exited and its last output is viewable, as for Claude Code. An untouched isolated workspace is removed automatically as today.
- **Readiness never recognized**: the session stays Starting, shows "slow start" after 30 seconds, and keeps any held prompt held. The user can attach and use the tool fully. Nothing is typed by the manager.
- **User attaches and answers a first-run screen during Starting**: the session leaves Starting when the ready cue appears; a held prompt is then delivered once.
- **Names**: unique within a project without regard to letter case, across both tools. A name used by a Claude Code session cannot be reused by an Antigravity session in the same project.
- **Same project, two tools**: each session has its own workspace when isolated; the tool never changes workspace or branch rules.
- **Quick prompt to an Exited Antigravity session**: refused as today, with the text kept in the input.
- **Unknown tool id in saved state**: still handled by the existing damaged-state rule. Only `claude` and `antigravity` are known ids.
- **Header counts and jump-to-next-Waiting**: an Antigravity session counts as Working; it is never a jump target and never raises the Waiting flag.
- **Preview**: the selected Antigravity row shows the last 3 non-empty visible lines, as for any non-Waiting session.
- **Narrow terminal**: the row drops the tool column first, then truncates the name, as today.
- **Antigravity prints terminal control sequences**: they never change the manager's screen (existing sanitizing applies).
- **Third tool**: none is supported. No tool other than Claude Code and Antigravity can be offered.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The New session form's tool field MUST offer exactly the supported tools that are installed: Claude Code, Antigravity, both, or neither. A tool is installed when its executable is found, as for Claude Code today. The lookup MUST run each time New session is triggered and again on confirm; nothing is cached between those checks.
- **FR-002**: When both tools are offered, the user MUST be able to choose either. When one is offered, it is selected and there is nothing to change. When none is offered, New session MUST be refused with the M-S-NO-TOOL notice naming both commands looked for (`claude, agy`), and no form opens. The tool field is the form's existing first field: Left/Right cycle the offered tools while it has focus. Offered tools follow the order Claude Code, then Antigravity, and the first offered tool is selected when the form opens (Claude Code when installed, otherwise Antigravity).
- **FR-003**: A session created with Antigravity MUST show the tool "Antigravity" in its row, nested under its project in order of creation, in the same list as Claude Code sessions.
- **FR-004**: The manager MUST start Antigravity exactly as the user would by hand: the tool's ordinary command, with no extra arguments, with the session's workspace as its working directory, and with the manager process's environment at confirm time (except the variables the session host sets for its own terminals). It MUST NOT change the tool's own configuration or login.
- **FR-005**: The manager MUST NOT pass, store, read, or log credentials for Antigravity. Environment values MUST NOT be written to any file or appear in the arguments of any process the manager starts. Login and configuration stay with the tool.
- **FR-006**: Saved state MUST record the tool of each session so that an Antigravity session persists across manager restarts, and MUST accept `antigravity` as a known tool. The format version MUST advance from 7 to 8 (only change: `antigravity` becomes a valid tool id), every write MUST be version 8, and any other tool id stays damaged. Saved state written by earlier versions (1 to 7) MUST load without loss and MUST NOT be rewritten until the first change. Saved state MUST NOT hold credentials, environment contents, prompt text beyond a pending prompt, or agent output.
- **FR-007**: All session behavior already built MUST work for Antigravity sessions with no difference by tool: isolated workspaces (creation, rollback, deletion rules), attach and detach, stop, delete, Quick prompt, pending prompts, Exited output view, session limit, and name uniqueness.
- **FR-008**: Support for Antigravity MUST be one tool adapter behind the same contract as Claude Code. Every other part of the manager (list, status smoothing, bell, preview, prompts, host gateway, workspace code, saved state) MUST NOT depend on which tool a session runs, except to display its name. A fix to Antigravity's behavior MUST be possible in that adapter alone.
- **FR-009**: The Antigravity adapter MUST recognize launch readiness (the tool is ready for input) from its visible terminal output alone, as a pure per-screen yes/no answer (reads only the sanitized visible screen, no I/O, no clock, no state, never sends input), and MUST NOT use any private interface of the tool. Only one positive ready-for-input cue counts; every other screen is not ready. Whether an adapter recognizes readiness and whether it recognizes Idle are capabilities it declares. Liveness (the process still runs) is decided as for every tool, by the session host.
- **FR-010**: A new Antigravity session MUST show Starting until readiness is seen on `HOLD` (2) consecutive observations; a non-ready observation in between restarts the count. A screen of a login, first-run, trust, loading, or any other startup step, a blank screen, and a screen of unknown shape MUST NOT count as ready. When readiness holds, the session MUST leave Starting for Working with the low-confidence marker. Starting MUST show "slow start" after 30 seconds, as for Claude Code. A tool whose adapter recognizes neither readiness nor status (test fakes only) keeps the existing rule: Working with the marker from the first observation, never Starting.
- **FR-011**: After readiness, an Antigravity session MUST show Working with the low-confidence marker for as long as the agent lives, and Exited when it ends. It MUST NOT show Waiting or Idle in this slice, whatever its screen shows, and MUST NOT return to Starting. Header counts MUST count it as Working. The bell MUST NOT sound for it, and jump-to-next-Waiting MUST skip it.
- **FR-012**: An Antigravity screen the adapter cannot place MUST resolve to Working with low confidence, never to Waiting (constitution V).
- **FR-013**: A prompt sent to an Antigravity session that shows Starting (an initial prompt or a Quick prompt) MUST be held as its one pending prompt under the existing rules for holding, saving, and refusing a second one; the manager MUST say it is held; and nothing MUST be typed into the session while it is Starting.
- **FR-014**: A held prompt MUST be delivered once, verbatim. The delivery condition MUST depend on the adapter's declared capability, never on the tool's identity: for a tool whose adapter recognizes Idle (Claude Code), at the first observation whose displayed status is Idle (unchanged); for a tool whose adapter recognizes no Idle (Antigravity), at the first observation whose displayed status is Working, that is, once the session has left Starting through readiness (FR-010). A prompt restored after a failed send MUST be retried at the next observation in which the condition holds, including after a relaunch whose saved status is `working`. It MUST follow the existing delivery order (save state without the prompt, then send, then restore and retry on a failed send), so it is never delivered twice, including across restarts and failed saves. It MUST stay held while the session shows Starting, whatever the screen shows, and MUST be discarded when the session becomes Exited or is stopped or deleted.
- **FR-015**: After readiness, a Quick prompt to an Antigravity session MUST be delivered at once, as to any session that shows Working. The Antigravity adapter MUST answer "not a selection dialog" for every screen in this slice, so the 007 selection-dialog warning never shows for an Antigravity session.
- **FR-016**: The status shown for an Antigravity session MUST obey the same smoothing as for any tool: a verdict is shown only after the same holding time, and Exited is shown at once. A status change MUST be visible within 2 seconds of the change in the agent's output.
- **FR-017**: When an Antigravity session's executable is not found at launch, the manager MUST show the existing "not found" notice for it, keep existing records visible, and show a recorded Antigravity session as Exited only when its agent is no longer running. Liveness alone decides: a running agent stays live and attachable even if the executable is gone.
- **FR-018**: When Antigravity is removed between opening the form and confirming, creation MUST fail with the M-S-START-TOOL error, which names the chosen tool's executable and display name (`Could not create session "<name>": the executable "agy" was not found on PATH. Nothing was created and no agent is left running. Install Antigravity, then press Enter again.`), and creates nothing. The Claude Code text is unchanged.
- **FR-019**: If Antigravity fails to start or ends at once, the session MUST become Exited and its last output MUST be viewable under the Exited output rules.
- **FR-020**: A fake adapter backed by scripted output MUST remain available and be the default in tests; it MUST be able to script readiness and the readiness/Idle capabilities. The Antigravity adapter MUST be verified against scripted screen samples kept in the repository, including at least a blank screen, a login or first-run screen, a loading screen, a ready screen, a ready screen with extra lines around the cue, and a screen of unknown shape. No test may need a real Antigravity, a real login, a person, or the network.
- **FR-021**: No tool other than Claude Code and Antigravity MUST be supported or offered. The session tools (used by the tool field, the New-session refusal, and the confirm-time check) MUST be exactly Claude Code and Antigravity, in that order.

### Key Entities

- **Tool (agent tool)**: A supported command-line agent: Claude Code or Antigravity. Attributes: stable identifier, display name, launch command, installed or not. A session has exactly one tool, fixed at creation.
- **Tool adapter**: The one place that knows how a tool is launched, when it is ready, and how its screen reads. Both tools implement the same contract. In this slice Antigravity's adapter answers launch readiness and "working or unknown"; it never answers Waiting or Idle and never recognizes a selection dialog. Liveness comes from the session host for every tool, not from an adapter.
- **Session (extended)**: An existing session. Its tool may now be Antigravity. Everything else about the session is unchanged.
- **Pending prompt**: An existing held prompt. For Antigravity it is delivered at readiness rather than at Idle.
- **Tool field**: The choice in the New session form. Its options are the installed supported tools.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of automated runs over the four install combinations (neither, Claude Code only, Antigravity only, both), the tool field offers exactly the installed supported tools.
- **SC-002**: A developer with both tools creates an Antigravity session in the same number of steps as a Claude Code session, and its row is in the list within 1 second of confirming.
- **SC-003**: In 100% of automated runs, a prompt held for a Starting Antigravity session is typed zero times before readiness and exactly once after it, including across a manager restart and an injected save failure.
- **SC-004**: Every existing acceptance scenario for isolated workspaces, attach and detach, stop, delete, Quick prompt, pending prompts, and Exited output passes when run with an Antigravity session, with the same results as with Claude Code.
- **SC-005**: Once ready, an Antigravity session shows Working with the marker in 100% of replayed screens, including screens that look like permission requests, with zero Waiting, zero Idle, and zero bells.
- **SC-006**: An Exited Antigravity session is shown as Exited within 2 seconds of the agent ending.
- **SC-007**: Zero credentials, environment values, prompt text (beyond a pending prompt until delivered), or agent output appear in saved state or logs after any scripted run.
- **SC-008**: One shared adapter contract suite passes for the fake adapter, the Claude Code adapter, and the Antigravity adapter.
- **SC-009**: The existing automated checks for Claude Code sessions pass unchanged after the feature, except checks whose expected values encode a rule this feature changes: the session tools list, the rejection of `antigravity` as a stored tool id, the saved-state format version, the M-S-NO-TOOL and M-S-START-TOOL texts, and the rule that a tool without detection never shows Starting.

## Assumptions

- **A-1**: Depends on features 001–011: sessions and Exited status (003, 005), isolated workspaces (004), live status and the Starting state (005), bell (006), Quick prompt and pending prompts (007), state recovery (008, 009), missing projects (010), and Exited output (011).
- **A-2**: Antigravity's executable is found on the search path under the command name the existing adapter declares: `agy`, the name the Antigravity CLI installs (the `antigravity` command belongs to the Antigravity IDE launcher). The stored tool id stays `antigravity`; the id and the command are separate names. Installed means found, as for Claude Code (walking skeleton detection).
- **A-3**: Readiness for Antigravity is a visible, recognizable ready-for-input screen. Its exact cues are unverified (macro-spec A-5, Q-7) and are fixed with scripted samples in tests. If the cue changes or never appears, the session stays Starting and fully usable through Attach (FR-010, edge case "Readiness never recognized"). A held prompt then stays held, which is the conservative option.
- **A-4**: This slice replaces the earlier rule that a tool without detection never shows Starting. Antigravity now has a readiness adapter, so it shows Starting until ready. A tool whose adapter recognizes neither readiness nor status (test fakes only) still shows Working with the marker from its first observation.
- **A-5**: For Antigravity, a held prompt is delivered at readiness instead of at Idle (FR-014), because this slice recognizes no Idle. The next slice (002) can move delivery to Idle for this tool if it adds Idle detection. That is out of scope here.
- **A-6**: The breakdown scenario "uninstalled while recorded sessions exist, those sessions show Exited at next launch" is read with the existing rule that liveness alone decides: the recorded sessions show Exited because their agents are no longer running; a still-running agent stays live (FR-017). This keeps constitution III (the session host is the source of truth for what runs).
- **A-7**: Default tool and default isolation settings arrive in a later slice. Until then, Claude Code is the default when installed, otherwise Antigravity (FR-002). The tool field is the form's existing first field, switched with Left/Right (FR-002, Clarifications).
- **A-8**: Names stay unique per project across tools; the session limit counts all non-Exited sessions of both tools.
- **A-9**: Out of scope, as stated in the source: Working, Waiting, and Idle detection for Antigravity (002), any third tool, reading or writing Antigravity's own configuration, and any private interface of the tool.
- **A-10**: Work that needs a real Antigravity, a real login, or a person (for example checking the real tool's ready screen by eye) is not part of an autonomous run and is left to an operator outside it (constitution I).
