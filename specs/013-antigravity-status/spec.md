# Feature Specification: Live Status for Antigravity Sessions

**Feature Branch**: `feature/013-antigravity-status`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/003-antigravity/002-antigravity-status.md (id 002, antigravity-status). Use SPECIFY_FEATURE_DIRECTORY=specs/013-antigravity-status. Use GIT_BRANCH_NAME=feature/013-antigravity-status — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

- Q: Open question Q-7 / assumption A-5: does Antigravity expose a reliable visible cue for Waiting, so that this slice ships full status or reduced status? → A (source: constitution I "open questions MUST NOT block a task" and "no real authenticated agent tool in tests"; constitution V "unknown resolves to Working"; breakdown 003/002 which specifies both outcomes): The question cannot be settled inside an autonomous run, because no real Antigravity is available. This slice ships both outcomes behind the one adapter. The adapter declares a status mode: **full** (Starting, Working, Waiting, Idle, Exited) or **reduced** (Starting, Working, Exited). The shipped Antigravity adapter is in full mode, with its cues fixed by recorded samples in the repository (the same kind of authored samples feature 012 used for readiness, which are unverified against the real tool). Reduced mode is a complete, tested alternative: an operator who finds the Waiting cue unreliable switches the adapter to reduced mode by changing that adapter alone. Whichever mode is active, an unplaceable screen is Working and never Waiting.
- Q: What does a row show in reduced mode so that it "says so"? → A (source: breakdown wording "the row says so, rather than guessing"; 005 rule that status is never conveyed by colour alone; `session_line` in `src/ui/render.rs`, where the ` ?` and ` slow start` flags are part of the row head and no narrowing drops them; default): The row shows `● Working reduced status`, that is the text ` reduced status` in place of the ` ?` flag after the label. The note is on every reduced-mode row that shows Working, and on no Starting, Waiting, Idle, or Exited row. The note is text, not colour alone. Like ` ?` and ` slow start`, it is part of the row head: narrowing a row (time, then tool, then location, then name) never drops it; only the clipping of a row too wide even after narrowing can cut it.
- Q: Where is a prompt held for an Antigravity session delivered once Idle is recognized? → A (source: 012 FR-014 and assumption A-5, which already require the delivery condition to depend on the adapter's declared capability, never the tool's identity): In full mode the adapter declares that it recognizes Idle, so a held prompt is delivered at the first observation whose displayed status is Idle, exactly as for Claude Code. In reduced mode the adapter declares no Idle, so delivery stays at the first observation whose displayed status is Working after readiness, exactly as feature 012 defined. No rule outside the adapter names Antigravity.
- Q: Does the Quick prompt selection-dialog warning (007) apply to Antigravity now? → A (source: breakdown "Waiting (a permission request, question, or choice)"; 012 FR-015 which said the adapter answers "not a selection dialog" only "in this slice"): In full mode the adapter recognizes a choice dialog as a selection dialog, so the existing warning and its Attach suggestion apply as for Claude Code. In reduced mode the adapter answers "not a selection dialog" for every screen, as in feature 012.
- Q: Which existing checks may change, given that the common adapter contract and Claude Code detection stay as they are? → A (default, same approach as 012): Only checks whose expected values encode a rule this feature changes: the 012 checks that Antigravity never shows Waiting or Idle, never rings the bell, is never a jump target, never shows a selection-dialog warning, and never answers a classification; the Antigravity adapter's own unit tests of declared capabilities; and render checks that expect ` ?` on a Working row of a tool whose adapter declares no Idle (now ` reduced status`, see the note rule below). Every Claude Code check passes without edits.
- Q: How does the row know that an adapter is in reduced mode, given that FR-016 adds nothing to the adapter contract? → A (source: the contract's own doc comment on `Capabilities`, "What an adapter can recognize. The status and prompt code read only this, never the tool"; 012 FR-014, which already keys behavior on the declared Idle capability): The row reads the declared capabilities only. A Working row whose session's adapter declares `idle: false` shows ` reduced status` in place of ` ?`. A Working row whose adapter declares `idle: true` shows ` ?` exactly as today. No rule names Antigravity, and no field is added to saved state: the note is derived at render time from the adapter, so it is right before the first observation after a relaunch too. Test adapters that declare no Idle (for example a tool without detection) get the same note; that is the intended reading of "the adapter cannot recognize Idle".
- Q: What exactly does the adapter answer in each mode? → A (source: 012's Antigravity adapter in `src/adapters/antigravity.rs`, which is precisely the specified reduced set; breakdown "Starting, Working, Exited"; default): **Reduced** mode is exactly the feature 012 adapter: `classify` answers `None` (no detection) for every screen, `is_selection_dialog` answers `false` for every screen, capabilities are `readiness: true, idle: false`, and `is_ready` is the 012 ready cue. The pipeline then shows Working with the note once the session is ready, as in 012. **Full** mode: `classify` answers `Some` for every screen (Working, Waiting, or Idle when confident, otherwise undecidable), capabilities are `readiness: true, idle: true`, and `is_ready` is the same 012 ready cue. In both modes `id`, `display_name`, and `command` are unchanged, so saved state and the tool list are unaffected.
- Q: How can both modes be tested when the mode is a constant of the adapter? → A (default): The mode is a value held by the Antigravity adapter type. The instance registered in the tool list uses one constant in the adapter's file, set to full. Tests build a reduced instance directly and hand it to the manager through the existing test adapter lookup. One unit test asserts that the registered instance is in full mode. Switching the shipped mode is a change to that one constant.
- Q: How does a full-mode Antigravity session leave Starting? Today the pipeline uses readiness only when `classify` answers `None`, so an adapter that classifies would leave Starting on any held detection (for example a login screen with a numbered choice read as Waiting). → A (source: the contract's doc comment on `Capabilities.readiness`, "a Starting session leaves Starting through readiness", whose meaning FR-016 keeps; 012 FR-010 and FR-014; this spec's edge case "Starting screens that look like questions"): For any adapter that declares readiness, while the session shows Starting: a screen that is not ready is observed as not ready, so the session stays Starting whatever `classify` answers; a ready screen is observed through its classification, so a held Working, Waiting, or Idle verdict is displayed as that status, and a held undecidable or `None` answer is displayed as Working with the flag (the 012 rule). After the session leaves Starting, readiness is no longer consulted and `classify` alone drives the status. This rule reads only the declared capability, so Claude Code (no readiness) and every tool without detection behave exactly as today. The hold time and the bell rules are unchanged (Starting to Idle or Waiting rings no bell, because only a change from Working qualifies).
- Q: Is a question that the agent writes as plain text at the end of its turn Waiting or Idle? → A (source: 005 "Cues": Waiting is the tool's permission, question, or choice *dialog*; default): Waiting means a dialog that blocks the input row: a permission request, a question dialog, or a choice list. A question written as ordinary output above a live input row, with no dialog, is Idle (the tool accepts a new prompt). A recorded sample of this shape is part of the sample set.
- Q: How do `is_selection_dialog` and `classify` relate in full mode? → A (source: the Claude Code adapter, whose `is_selection_dialog` answers `true` exactly when its `classify` answers Waiting; default): The full-mode Antigravity adapter follows the same rule: `is_selection_dialog` answers `true` exactly when `classify` answers Waiting for that screen (a permission request, a question dialog, or a choice list, all of which block typed input), and `false` otherwise. A recorded sample test checks this for every sample.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See Antigravity agents' Working, Waiting, and Idle beside Claude Code (Priority: P1)

A developer runs several agents, some Claude Code and some Antigravity. The list shows each Antigravity session as Working, Waiting, or Idle, with the time in that status, in the same rows, symbols, and header counts as Claude Code. When Antigravity asks for approval to run a command, the row shows Waiting within 2 seconds. When it finishes its turn, the row shows Idle. The developer no longer has to attach to an Antigravity session to find out whether it needs them.

**Why this priority**: This is the feature. Without it the list is honest for one tool and silent for the other, and the developer must poll Antigravity sessions by hand, which defeats the manager's purpose.

**Independent Test**: With a fake session host and scripted Antigravity screens (recorded samples), feed a Working screen, then a permission-request screen, then a finished-turn screen. Assert that the row shows Working, then Waiting, then Idle, each within 2 seconds of the screen change, with the right symbol, label, time in status, and header counts.

**Acceptance Scenarios**:

1. **Given** an Antigravity session shows Working, **When** its screen shows a request for approval to run a command and that verdict holds for the holding time, **Then** the row shows Waiting within 2 seconds of the change in the agent's output.
2. **Given** an Antigravity session shows Working, **When** its screen shows the tool finished its turn and ready for the next instruction and that verdict holds for the holding time, **Then** the row shows Idle.
3. **Given** an Antigravity session shows Waiting, **When** the user answers (by Attach) and the screen shows work again, **Then** the row returns to Working.
4. **Given** a Claude Code session and an Antigravity session in one project, **When** each changes status, **Then** each row, the project header counts, and the time in status follow their own session only, with the same symbols and labels for both tools.
5. **Given** an Antigravity session that is Waiting, **When** the user looks at the list, **Then** the row, the header counts, and the preview treat it exactly as a Waiting Claude Code session.
6. **Given** an Antigravity session shows Starting, **When** its screen shows the tool ready and waiting for input with nothing to do, **Then** it leaves Starting for Idle once that verdict holds for the holding time (FR-020), with no bell.

---

### User Story 2 - Hear the bell and jump to Antigravity agents that need me (Priority: P1)

A developer is in another window. An Antigravity agent asks for approval. One bell sounds, exactly as it does for Claude Code. Back in the manager, they press the jump key and land on the Waiting Antigravity row with the question in its preview, and can answer through Attach. When Antigravity finishes its turn, the bell sounds for the Idle transition under the same rule as for Claude Code.

**Why this priority**: The attention loop is the product's promise: the developer is called when an agent needs them, whatever the tool. A status that never rings the bell or is skipped by the jump key does not close the loop.

**Independent Test**: With a fake session host and scripted Antigravity screens, make an Antigravity session become Waiting and assert one bell sounds. Press the jump key and assert the selection lands on it and its preview starts at the question line. Make it Idle and assert one bell under the existing rule. Make ten sessions of both tools finish at once and assert one bell.

**Acceptance Scenarios**:

1. **Given** the bell is on and an Antigravity session becomes Waiting, **When** the new status is displayed, **Then** exactly one bell sounds.
2. **Given** the bell is on and an Antigravity session becomes Idle, **When** the new status is displayed, **Then** the bell follows the same rule as for a Claude Code session that becomes Idle.
3. **Given** several sessions of both tools change status at the same time, **When** they are displayed, **Then** at most one bell sounds, as today.
4. **Given** the list has Waiting sessions of both tools, **When** the user presses the jump key repeatedly, **Then** the selection visits every Waiting session in list order, wraps around, and includes Antigravity sessions.
5. **Given** the selected row is a Waiting Antigravity session, **When** the preview is shown, **Then** it starts at the dialog's question line, as for Claude Code.
6. **Given** the bell is off, **When** an Antigravity session becomes Waiting, **Then** no bell sounds, as for Claude Code.

---

### User Story 3 - Never be misled by an Antigravity screen the manager cannot read (Priority: P1)

An Antigravity update changes how its screen looks. The manager cannot place the new layout. The developer sees Working with the low-confidence marker, never a Waiting or Idle that might be false, and can still attach and use the tool fully. A screen that mixes cues for different statuses is treated the same way.

**Why this priority**: A false Waiting rings the bell for nothing and a false Idle hides a blocked agent. The constitution requires unknown to resolve to Working. It ranks with the main story because trust in the list depends on it.

**Independent Test**: Replay recorded Antigravity screens of an unknown shape, a screen that mixes a permission request with active work, and screens from before a tool update, through the adapter and the status pipeline. Assert the adapter returns Working with low confidence and that the row shows Working with the marker, with zero Waiting, zero Idle, and zero bells.

**Acceptance Scenarios**:

1. **Given** a recorded Antigravity screen of an unknown shape, **When** the adapter classifies it, **Then** the answer is Working with low confidence.
2. **Given** an Antigravity screen with cues for different statuses at once, **When** the adapter classifies it, **Then** the answer is Working with low confidence, never Waiting.
3. **Given** an Antigravity screen of an unknown shape that holds for the holding time, **When** the row is shown, **Then** it shows Working with the low-confidence marker, and the session stays fully usable through Attach.
4. **Given** a screen whose Waiting dialog scrolled out of view, with an old permission request still in the transcript above a live input row, **When** the adapter classifies it, **Then** it does not report Waiting for the old dialog.
5. **Given** an Antigravity session that is still Starting and whose screen is undecidable, **When** it is shown, **Then** it stays Starting, as for Claude Code.

---

### User Story 4 - Say so when Antigravity cannot be read reliably (Priority: P2)

If Antigravity does not expose a visible cue that reliably tells Waiting from Working, the manager does not guess. The Antigravity adapter runs in reduced mode: it reports Starting, Working, and Exited only. The row shows Working while the process lives and carries a visible note that status is reduced. It never shows Waiting or Idle, never rings the bell for the tool, and is skipped by the jump key. The session stays fully usable through Attach, and a held prompt still reaches the tool once it is ready.

**Why this priority**: It is the specified fallback for an unverified assumption (A-5, Q-7). It matters only if the cue turns out to be unreliable, so it ranks below the main flows, but it must exist and be tested, because the cue cannot be checked inside an autonomous run.

**Independent Test**: Run the Antigravity adapter in reduced mode through the status pipeline with screens of every sample, including permission requests and finished-turn screens. Assert the row shows Working with the `reduced status` note after readiness, never Waiting or Idle, zero bells, and the jump key never lands on it.

**Acceptance Scenarios**:

1. **Given** the adapter runs in reduced mode and the session is ready, **When** its screen shows anything, including a permission request or a finished turn, **Then** the row shows Working with the `reduced status` note and never Waiting or Idle.
2. **Given** the adapter runs in reduced mode, **When** the session is ready, **Then** the row shows Working for as long as the process lives, and Exited when it ends.
3. **Given** the adapter runs in reduced mode, **When** any Antigravity screen is shown, **Then** no bell sounds for the tool and the jump key skips its rows, and header counts show it as Working.
4. **Given** the adapter runs in reduced mode, **When** a prompt is held for a session, **Then** it is delivered once at the first observation after readiness (feature 012 behavior), verbatim.
5. **Given** the adapter runs in reduced mode, **When** the user attaches, detaches, stops, or deletes the session, **Then** every action works as for any session.
6. **Given** a session whose adapter is in reduced mode, **When** the row is shown on a narrow window, **Then** narrowing drops the time, tool, location, and name before the note, and never drops ` reduced status` itself, exactly as for ` ?` and ` slow start`.

---

### User Story 5 - The status rules stay in the Antigravity adapter (Priority: P2)

A maintainer later finds that Antigravity changed its wording for approvals. They change the Antigravity adapter and its recorded samples. Smoothing, the low-confidence fallback, the bell, the preview, jump-to-next-Waiting, the common adapter contract, and Claude Code detection do not change, and no rule outside the adapter names Antigravity.

**Why this priority**: It protects the constitution's adapter rule and keeps the cost of tool churn to one file, but it delivers no new behavior to the developer.

**Independent Test**: Run the shared adapter contract suite against the fake adapter, the Claude Code adapter, and the Antigravity adapter in both modes, and assert all pass. Run the architecture check that no module outside the adapters names a tool, and assert it passes. Run the Claude Code samples and assert every result is unchanged.

**Acceptance Scenarios**:

1. **Given** the adapter contract suite, **When** it runs against the Antigravity adapter in full mode and in reduced mode, **Then** all pass: pure, never Starting or Exited, never sends input, and the capability declaration matches what the adapter answers.
2. **Given** the repository's Claude Code samples, **When** the whole sample suite runs after this feature, **Then** every Claude Code result is identical to before.
3. **Given** a change to an Antigravity cue, **When** it is fixed, **Then** the change is in the Antigravity adapter and its samples alone.

---

### Edge Cases

- **Waiting dialog while a prompt is held**: a held prompt is never delivered while the session shows Waiting or any status other than the delivery condition of the adapter's declared capabilities.
- **Choice dialog (a numbered list)**: shows Waiting, and a Quick prompt sent while it is shown triggers the existing selection-dialog warning in full mode.
- **Old dialog in the transcript**: an approval request that is already answered and scrolled into history does not make the row Waiting while the tool shows work or an input row below it.
- **Rapid Working/Idle flicker**: a status that does not hold for the holding time is not shown and rings no bell.
- **Idle with text typed in the input**: an input row that holds text the developer started typing is still Idle (the tool waits for input), not Working.
- **Layout change after an update**: unknown shapes resolve to Working with the low-confidence marker (User Story 3); Attach works normally.
- **Manager closed while Antigravity became Waiting**: no bell. On next launch the row shows Waiting from the current screen, with the time in status where it can be determined, as for Claude Code.
- **Session ends while Waiting**: shows Exited at once; nothing leaves Exited.
- **Starting screens that look like questions**: a login, trust, or first-run screen with a numbered choice is not Waiting; the session stays Starting until readiness (feature 012), whatever the full-mode classification of that screen is (FR-020).
- **Question in plain text at the end of a turn**: a question the agent writes as ordinary output above a live input row, with no dialog, is Idle, not Waiting.
- **Control sequences in output**: they never change the manager's screen or the classification; the existing sanitizing applies before the adapter reads the screen.
- **Mixed fleet**: Claude Code and Antigravity sessions in the same project never affect each other's status, smoothing, or bell.
- **Reduced mode and a held prompt**: delivery still happens once at readiness; the user is not left with a prompt held forever because the adapter recognizes no Idle.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The Antigravity adapter MUST recognize, from the sanitized visible terminal screen alone, the statuses Working, Waiting (a permission request, a question, or a choice), and Idle, in addition to the readiness it already recognizes. Starting remains a lifecycle state left through readiness (feature 012), and Exited comes from liveness. The adapter MUST NOT use any private interface of the tool, MUST NOT read or modify the tool's own configuration, and MUST NOT send input.
- **FR-002**: The Antigravity adapter MUST be a pure per-screen function, like the Claude Code adapter: it reads only the sanitized visible screen, does no I/O, uses no clock, keeps no state between calls, and never answers Starting or Exited. It MUST report which row holds the question of a Waiting dialog, so the preview can start there.
- **FR-003**: An Antigravity screen that shows a dialog blocking the input row — a request for approval to run a command, a question dialog, or a choice among options — MUST be classified Waiting. Once that verdict holds for the holding time, the row MUST show Waiting within 2 seconds of the change in the agent's output.
- **FR-004**: An Antigravity screen that shows the tool finished its turn and waiting for the next instruction (an empty or partly typed input row, with no dialog and no activity) MUST be classified Idle. A question the agent writes as ordinary output above a live input row, with no dialog, is Idle, not Waiting. A screen that shows activity (work in progress, a running action) MUST be classified Working.
- **FR-005**: An Antigravity screen the adapter cannot place, or that matches cues for different statuses at once, MUST be classified Working with low confidence and MUST NEVER be classified Waiting or Idle (constitution V; FR-010 of feature 005). An approval request that is no longer the live dialog (answered and scrolled into history above live work or an input row) MUST NOT be classified Waiting.
- **FR-006**: The Antigravity adapter MUST declare a status mode, one of: **full** (recognizes Starting through readiness, Working, Waiting, Idle, and Exited; capabilities `readiness: true, idle: true`) or **reduced** (Starting through readiness, Working, and Exited only; capabilities `readiness: true, idle: false`). The mode is a value held by the adapter type. The instance registered in the tool list MUST use one constant in the Antigravity adapter's file, set to full (Clarifications, A-1), and a unit test MUST assert that the registered instance is in full mode. Tests MUST be able to build a reduced instance directly and run it through the manager via the existing test adapter lookup. Switching the shipped mode MUST be a change to that one constant and MUST NOT change any other module. The mode is not a user setting, a file, an environment variable, or a flag, and is not saved in state. `id`, `display_name`, `command`, and `is_ready` are identical in both modes.
- **FR-007**: In reduced mode the adapter MUST behave exactly as the feature 012 Antigravity adapter: `classify` answers `None` (no detection) for every screen, so it never answers Waiting or Idle, and `is_selection_dialog` answers `false` for every screen. The session MUST show Starting until readiness, then Working (with the note of FR-008) while its agent lives, and Exited when it ends, as in feature 012.
- **FR-008**: A row that shows Working MUST show the text ` reduced status` in place of the ` ?` flag after the label (`● Working reduced status`) when the session's adapter declares `idle: false`, and ` ?` exactly as today when it declares `idle: true`. The decision MUST read only the adapter's declared capabilities, never the tool's identity, and MUST NOT add any field to saved state. The note MUST be text, not color alone. It MUST NOT appear on Claude Code rows, on full-mode Antigravity rows, or on any Starting, Waiting, Idle, or Exited row. Like ` ?` and ` slow start`, it is part of the row head: row narrowing MUST NOT drop it.
- **FR-009**: Everything outside the adapter MUST apply to Antigravity unchanged: smoothing (a newly detected verdict is observed on two consecutive observations before the displayed status changes), the fallback of an undecidable verdict to Working with the low-confidence marker, the rule that Starting stays Starting while undecidable, the lifecycle rules (nothing leaves Exited, nothing returns to Starting), the project header counts, time in status, row symbols and labels, the preview (including starting at the question line for Waiting), jump-to-next-Waiting, the bell rules, and the 2-second visibility budget. The only changes outside the adapter are the capability-driven rules of FR-008 (row note) and FR-020 (leaving Starting through readiness). No rule outside the adapter may name Antigravity.
- **FR-010**: In full mode, the bell MUST follow the same rules for Antigravity sessions as for Claude Code sessions: one bell per displayed transition into Waiting, the bell for Idle per the existing rule, at most one bell for any group of transitions displayed together, and none when the bell setting is off. In reduced mode, no bell MUST sound for an Antigravity session.
- **FR-011**: In full mode, the jump key MUST treat a Waiting Antigravity session like any Waiting session: it is a target in list order across all projects, wrapping, and unfolding a folded project. In reduced mode no Antigravity session is ever Waiting, so the jump key skips them.
- **FR-012**: The delivery of a held prompt MUST depend on the adapter's declared capabilities, never on the tool's identity (feature 012 FR-014). In full mode the Antigravity adapter MUST declare that it recognizes Idle, so a held prompt is delivered, once and verbatim, at the first observation whose displayed status is Idle, as for Claude Code. In reduced mode it MUST declare no Idle, and delivery stays at the first observation whose displayed status is Working after readiness. A prompt MUST NOT be delivered while the session shows Waiting.
- **FR-013**: A Quick prompt to an Antigravity session MUST follow the existing rules for its displayed status (held while Starting, delivered at once when Working, the existing selection-dialog warning when a choice dialog is shown, refused when Exited). In full mode `is_selection_dialog` MUST answer `true` exactly when `classify` answers Waiting for the same screen (as the Claude Code adapter does), so the existing warning applies to a choice dialog, and `false` for every other screen. In reduced mode the adapter MUST answer "not a selection dialog" for every screen.
- **FR-014**: The Antigravity adapter MUST declare its capabilities truthfully: readiness in both modes, and Idle in full mode only. The shared adapter contract suite MUST pass for the Antigravity adapter in both modes.
- **FR-015**: The Antigravity adapter's rules MUST be verified against recorded screen samples stored in the repository, each with its expected classification. The samples MUST include at least: Working with activity; a permission request for a command; a question; a choice; an Idle screen with an empty input row; an Idle screen with typed text; an Idle screen whose last output is a plain-text question above the input row; an Idle screen after a long transcript with an old, answered permission request above; a screen that mixes a permission request with active work; a screen of an unknown shape; and the startup, login, trust, loading, and ready samples of feature 012, which MUST keep their readiness results. Samples of a status MUST also be replayed through the status pipeline to check smoothing, the displayed status, and the bell. No test may need a real Antigravity, a real login, a person, or the network.
- **FR-016**: Claude Code detection, the common adapter contract (its traits, types, and the meaning of its answers), and every Claude Code sample result MUST remain unchanged. This feature MUST add nothing to the contract: the existing contract already expresses every answer it needs.
- **FR-017**: Agent output MUST NOT be written to saved state or to any log by this feature. Saved state records the displayed status of an Antigravity session exactly as for other tools, using the existing status values and format version, with no change to the format. After a relaunch, the status of every running Antigravity session MUST be refreshed from its current screen rather than trusted from the saved last known status, including a Waiting that began while the manager was closed (no bell for it).
- **FR-018**: Attach, detach, Stop, Delete, session creation, the session limit, Quick prompt, and pending prompts MUST keep working for Antigravity sessions in every status, in both modes.
- **FR-019**: The feature MUST add no setting, no key binding, no saved-state field, and no new dependency for choosing or showing the mode; and MUST NOT read the tool's configuration to decide it.
- **FR-020**: For any adapter that declares `readiness: true`, while a session shows Starting, the status pipeline MUST consult readiness before the classification: a screen that is not ready MUST keep the session Starting whatever `classify` answers; a ready screen MUST be observed through its classification, so a held Working, Waiting, or Idle verdict is displayed as that status, and a held undecidable or `None` answer is displayed as Working with the flag of FR-008. Once the session has left Starting, readiness MUST NOT be consulted and `classify` alone drives the status. The hold time applies as today, and no bell rings for a change out of Starting. The rule MUST read only the declared capability: Claude Code (no readiness) and adapters without detection MUST behave exactly as before. Checks MUST cover, with the full-mode adapter: a login screen and a trust screen with a numbered choice keep the session Starting; a ready Idle screen moves Starting to Idle; a ready screen of unknown shape moves Starting to Working with ` ?`.

### Key Entities

- **Antigravity status mode**: A constant of the Antigravity adapter: full (Starting, Working, Waiting, Idle, Exited) or reduced (Starting, Working, Exited). It decides what the adapter answers and which capabilities it declares. It is not saved and not user-facing except through the `reduced status` row note.
- **Tool adapter (extended)**: The one place that knows how a tool is launched, when it is ready, how its screen reads, and which statuses it can recognize. In this slice Antigravity's adapter classifies Working, Waiting, and Idle (full), or classifies nothing and relies on readiness and liveness alone, as in feature 012 (reduced).
- **Recorded sample**: A stored screen of Antigravity output with its expected classification. It is the only evidence that the adapter's rules hold; it is an authored reproduction, unverified against the real tool.
- **Classification**: The existing transient answer of an adapter for one screen: a status or "undecidable", a confidence, and for Waiting the row of the question. Unchanged.
- **Session status**: The existing displayed status of a session, smoothed by the manager. Unchanged; now driven by Antigravity classifications too.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of automated runs, a scripted change of an Antigravity screen to a permission request shows Waiting in the row within 2 seconds, with the right symbol, label, and header counts, with no key press, and exactly one bell when the bell is on.
- **SC-002**: In 100% of automated runs, a scripted Antigravity screen that shows a finished turn shows Idle in the row within 2 seconds of the change, with the right counts.
- **SC-003**: Every recorded Antigravity sample is classified as expected in both modes: 100% match, with 0 samples of unknown or mixed shape classified as Waiting or Idle.
- **SC-004**: A recorded Antigravity screen of an unknown shape, replayed through the status pipeline, shows Working with the low-confidence marker in 100% of runs, with 0 Waiting, 0 Idle, and 0 bells.
- **SC-005**: With the adapter in reduced mode, 100% of replayed Antigravity screens (including permission requests and finished turns) show Working with the `reduced status` note after readiness, with 0 Waiting, 0 Idle, 0 bells, and 0 jump-key landings on them.
- **SC-006**: Across scripted rapid alternations of an Antigravity screen between Working and Idle shorter than the holding time, 0 status flickers are displayed and 0 bells sound.
- **SC-007**: In a scripted run with 10 sessions of both tools, of which one Antigravity session is Waiting, one jump-key press selects it and its preview contains the question line, with no Attach used, in 100% of runs.
- **SC-008**: A prompt held for an Antigravity session is typed zero times before the adapter's delivery condition holds and exactly once after it, in both modes, including across a manager restart and an injected save failure.
- **SC-009**: The shared adapter contract suite passes for the fake adapter, the Claude Code adapter, and the Antigravity adapter in full mode and in reduced mode.
- **SC-010**: Every Claude Code sample result and every existing Claude Code acceptance scenario is unchanged after the feature (the only checks that change are those listed in Clarifications: feature 012's "Antigravity never shows Waiting or Idle" checks, the Antigravity adapter's capability tests, and render checks that expect ` ?` on a Working row of an adapter that declares no Idle).
- **SC-013**: In 100% of automated runs with the full-mode adapter, a Starting Antigravity session whose screen is a login or trust dialog with a numbered choice stays Starting, with 0 Waiting and 0 bells, and leaves Starting only once its screen is ready.
- **SC-011**: After a relaunch, 100% of running Antigravity sessions show the status of their current screen, including a Waiting that began while the manager was closed, with no bell for it.
- **SC-012**: Zero agent output text, prompt text beyond a pending prompt, or credentials appear in saved state or logs after any scripted run.

## Assumptions

- **A-1**: Q-7 and macro-spec A-5 are settled for this slice by shipping both outcomes (Clarifications): the shipped adapter is in full mode, using cues fixed by authored sample screens that are unverified against the real tool; reduced mode is a tested, one-adapter switch. Nothing here claims the real tool's wording is known. If an operator finds the cue unreliable, the switch to reduced mode is a one-adapter change.
- **A-2**: Depends on features 001–012: sessions and Exited status (003, 005), isolated workspaces (004), live status, smoothing, the low-confidence marker, preview, and jump-to-next-Waiting (005), the bell (006), Quick prompt and pending prompts (007), state recovery (008, 009), missing projects (010), Exited output (011), and Antigravity sessions with readiness (012).
- **A-3**: The classification samples are authored reproductions of plausible Antigravity screens (as the feature 012 samples are). Autonomous runs cannot check the real tool's screens (constitution I); verifying the cues against the real tool is work for an operator outside the run.
- **A-4**: The "Idle" of Antigravity is the tool's input row ready with no dialog and no activity, including partly typed text. How the real tool shows activity is unverified; a screen without a recognized activity cue and without a dialog or input cue is unplaceable, so Working with low confidence.
- **A-5**: Feature 012 declared that the Antigravity adapter answers neither Waiting nor Idle and recognizes no selection dialog. This slice changes that for full mode only. The checks that encode that rule are replaced; other checks of feature 012 (readiness samples, tool list, state format version 8, error texts) are unchanged.
- **A-6**: The holding time, the 2-second visibility budget, the bell rules, the preview length, the jump key, and the `slow start` rule are those of features 005 and 006. This slice adds none.
- **A-7**: The wording of the `reduced status` note is fixed in this spec; its place on the row follows the low-confidence marker's place. No translation is needed (English-only interface).
- **A-8**: Out of scope, as stated in the source: any change to Claude Code detection or to the common adapter contract, any third tool, reading or writing Antigravity's own configuration, any private interface of the tool, a user setting or key for choosing the mode, and verifying the cues against the real tool.
- **A-9**: Work that needs a real Antigravity, a real login, or a person (for example comparing the adapter's cues to the real tool's screens by eye) is not part of an autonomous run and is left to an operator outside it (constitution I).
