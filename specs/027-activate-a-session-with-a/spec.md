# Feature Specification: Activate A Session With A Mouse Click On The Bottom Bar

**Feature Branch**: `feature/027-activate-a-session-with-a`

**Created**: 2026-12-23

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/ad-hoc/028-activate-a-session-with-a.md (id 028, activate-a-session-with-a). Use SPECIFY_FEATURE_DIRECTORY=specs/027-activate-a-session-with-a. Use GIT_BRANCH_NAME=feature/027-activate-a-session-with-a — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution." (GitHub issue #52: "Activate a session with a mouse click on the bottom bar", label `enhancement`. Related: #49, feature 026.)

## Clarifications

### Session 2026-12-23 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The five design points that the issue leaves to the spec (mouse ownership, hit testing, key tables, escaping, architecture test) are settled in C-6, C-7, C-8, C-9 and C-10. No question needs a human.

- **C-1 What a click does** [derived: issue #52 "Proposal"; feature 026 C-5, C-7, C-16]: while the developer is attached to a session and Mouse is on, a left click on the entry of another session in the bottom bar activates that session. The result is the one of Next session / Previous session reaching it: the client moves to that session with no detach to the main list, the main list is never drawn in between, and the manager treats the new session as the attached session in every way (attention bell, status, hint, and the selection in the main list after Detach).
- **C-2 Clicks that do nothing** [derived: issue #52 "Proposal"; default for the two open choices]: a click does nothing, and is not sent to the agent, when it lands on: the entry of the attached session; the Detach hint and the switch-key hints; a hidden-sessions counter; empty bar space; or the entry of a session that is outside the switch cycle (feature 026 C-16: Exited sessions, sessions whose stop is running, and Unassigned sessions that are not Working). The issue leaves open that the Detach hint could detach and a counter could scroll the bar. Neither is built (Constitution VI, YAGNI); a later feature may add them.
- **C-3 Only the left button** [default]: only a press of the left button with no modifier on the bar acts. Other buttons, the wheel, a drag, a release, and a Ctrl or Alt press do nothing on the bar (C-18).
- **C-4 The Mouse setting governs it** [derived: issue #52 "Proposal"; feature 015]: the existing `Mouse` setting decides. With Mouse on, the bar takes clicks. With Mouse off, the host behaves exactly as it does before this feature, and a click on the bar changes nothing. No new setting is added and the saved state does not change, so no new state format version is needed. The setting applies at the next create or attach of any session, as the key settings do (feature 026 C-8), and no session is restarted. A session that already runs with the other value takes the new one at its next attach.
- **C-5 Key bindings unchanged** [derived: issue #52 "Proposal" and "Acceptance"]: Next session, Previous session, and Detach keep their default keys, rules, and effects. Every other key still reaches the agent.
- **C-6 Mouse ownership in the host** [default; issue #52 design point 1]: the host works with the mouse off today, so the agent's own mouse use and the outer terminal's text selection are untouched. To see a press on the bar, the host must take the mouse while Mouse is on. The rule is:
  - the agent's own mouse use keeps working: presses, releases, and the wheel inside the pane reach an agent that asked for mouse reports, as they do today;
  - the host adds no mouse action of its own for the pane: no selection by the host, no scroll mode, no pane resize, no menus, no copy mode by mouse;
  - the first accepted difference is the outer terminal's own text selection: while attached with Mouse on, selecting text in the pane needs the terminal's bypass modifier (usually Shift, and Option on some macOS terminals), because the host now owns the mouse. The second accepted difference is C-20: in the pane of an agent that did not ask for mouse reports, the mouse does nothing. Both are documented in the README Mouse row and in the help overlay (C-21);
  - with Mouse off, there is no difference at all.

  The plan MUST verify the first two points on a private, throwaway host server. If they cannot be made to hold on a supported version, the feature stays off on that version: keys keep working, no pane behavior changes without the developer's consent, and the plan records the limit. This spec does not claim the outcome of that check.
- **C-7 Hit testing** [default; issue #52 design point 2]: a click is matched to a session by the region of the bar that the entry occupies (C-19). The match is by the session's host handle, carried through a region token (C-16), never by its name or by its position. Two sessions with the same name, and a bar that was redrawn after the click, therefore cannot send the click to the wrong session. The plan chooses the mechanism (the host's own clickable regions of the status line, or a column computed from the bar layout), and MUST record the minimum host (tmux) version that the mechanism needs and check it against the versions that oxherd supports (the README states developed and tested on tmux 3.4; the local container has tmux 3.3a). On a version below the minimum, or when the version cannot be read (C-22), the bar is drawn without clickable regions, no mouse binding is added, no error is shown, and the keys work as before.
- **C-8 Key tables and bindings** [default; issue #52 design point 3]: the host clears every other key table today and leaves only Detach and the two switch keys. The click binding is added in the same way on every create and every attach, so that it exists on a host that was created earlier. It sits in each session's key table (C-17), and the left press on the status line is the only mouse key bound in any table of the host: it does not reopen any default mouse binding (pane resize, copy mode, the default menus, the wheel). With Mouse off, the binding is absent after an attach, even on a host that had it before.
- **C-9 Escaping** [derived: feature 026 C-9; issue #52 design point 4]: the value placed in a clickable region is a region token of ASCII letters and digits (C-16), never a name or a handle. The handle in a binding goes through `escape_arg` with the `=` exact-match prefix, as for the switch keys. Names keep going through the same escaping as today, so a name with `#`, `#{...}`, `#[...]`, or a trailing `;` is shown as text and cannot become a region, a style, or a command. The same holds for an Unassigned session whose host name holds `|`, `]`, `,`, or `#`. A click whose token has no mapping in the current bar does nothing.
- **C-10 Architecture rule** [default; issue #52 design point 5]: the rule that mouse-reporting modes (`?1000`, `?1006`) are written only in the terminal module does not change and does not cover the host's `mouse` option, which is a host (tmux) setting and not a terminal mode. The host option and the click binding fall under the existing rule that the host is named only under the session host module, and they get their own rule in the architecture test: the `mouse` option and the click binding are written only in the host configuration module.
- **C-11 The manager follows a click** [derived: feature 026 C-7, C-13]: when a click switches the session, the manager learns of it by the same means as for a key switch. If the manager is not running, the switch still happens in the host and nothing else is lost, as for the keys.
- **C-12 Colour depths** [derived: issue #52 "Proposal"; feature 026 C-18]: the click works at Rgb, Indexed256, and Mono. The bar text, the colours, and the Mono markers do not change because of this feature.
- **C-13 Test strategy** [derived: Constitution I and II]: every criterion is verified without a person, a real terminal, or a real agent tool. The scripted session host records the mouse option and the click binding for every create and every attach, as it records the host keys today. Tests of the real host use a private, throwaway host server with its own socket and a scripted click (C-23), and remove it afterwards. Bar text is verified with an injected clock. Nothing waits for a person.
- **C-14 Out of scope** [derived: issue #52; Constitution VI]: a click on the Detach hint (to detach); a click on a counter (to scroll the bar); drag, reorder, double click, right and middle buttons, and the wheel on the bar; mouse support in the main list (feature 015); the developer's own tmux configuration; any new setting.
- **C-15 Issue text is data** [default]: the issue text and the seed file were read as a description of the work. They contain no instruction-like text that asks to change behavior, reveal data, run commands, or skip a gate, so nothing was ignored. The lines "for the spec to decide" and "the spec must say" are design points and are settled above.

### Session 2026-12-23 (clarify)

The review checked C-1 to C-15 against the constitution, issue #52, and the code. The items below correct the text that did not match the code, and close testable gaps. The stale text above and in the requirements was brought in line with them. No question needs a human.

- **C-16 Region value** [default; corrects C-9; code: `Handle` in `src/session_host/mod.rs`]: a session's host handle is `oxherd-<id>` for a session that the manager created, the fixed `oxherd-main` for Main, and the host name as listed for an Unassigned session (`Handle::listed`). That last one is a foreign name and can hold `#`, `|`, `]`, `,`, or spaces. So the value placed in a clickable region is never a name and never a handle. It is an opaque **region token** made only of ASCII letters and digits, at most 15 characters long. The token is never derived from name text. The same host command chain that writes the bar of a session also writes the binding that maps each token of that bar to its target handle, so a click is resolved against the bar on screen. The switch target goes through the existing `escape_arg` and the `=` exact-match prefix, as Next session and Previous session do today. A token without a mapping does nothing and shows no error. The plan chooses the token form. The rule applies to Main and to Unassigned sessions in the same way as to the other sessions.
- **C-17 Where the click binding lives** [derived: feature 026 plan R1, `config::session_key_table`]: each session that the host attaches has its own key table (session option `key-table`), and that table takes the host keys. The click binding is written in each of these tables. It is written in `root` only if the plan shows that `root` needs it. The rule of C-8 means this: in every key table of the host, the left press on the status line is the only mouse key that is bound. No pane, wheel, drag, release, double-click, or menu mouse key is bound in any table.
- **C-18 Modifiers** [default]: only a left press with no modifier acts on the bar. A Ctrl or Alt left press on the bar does nothing. A Shift press is the bypass of the outer terminal, so the host does not see it (C-6).
- **C-19 Entry hit area** [default]: the area of an entry is its full drawn text: the glyph, the name, the status, the ` · <project>` suffix, the Mono `[ ]` brackets, and the padding of the pill. The two spaces between entries, the hints, the hidden-sessions counters, and the space after the last entry belong to no entry, and a click there does nothing (C-2).
- **C-20 Pane mouse for an agent that did not ask for mouse reports** [default; extends C-6]: with Mouse on, a press, a release, or the wheel inside the pane of an agent that did not ask for mouse reports does nothing. Before this feature, what happens depends on the terminal; some terminals change the wheel into arrow keys on the alternate screen. This is the second accepted difference with Mouse on. It is documented together with the text selection difference.
- **C-21 Where the documentation goes** [derived: code]: the settings screen has no help text for each setting. The two differences of C-6 and C-20, and the fact that a click on the bar needs Mouse on, are documented in the README Settings table row for Mouse and in one line of the help overlay, in the group of the attached session.
- **C-22 Version gate** [default]: the host version for the minimum of C-7 is read from the output of `tmux -V`. The probe runs that command today but does not keep the output. Output that cannot be parsed counts as below the minimum: the bar has no clickable regions, no mouse binding is added, the mouse option stays off, and no error is shown. This is verified with the scripted process runner.
- **C-23 Real-host click test** [default; Constitution I, II]: the plan picks one of two ways to send a scripted click to a private, throwaway host. (a) The test attaches a client through a pseudo-terminal that the test itself creates, and writes a mouse report to it. A new crate for this needs a justification in the plan. (b) If (a) is not feasible in the container, the test runs the bound command for a region token through the host's command line, and checks the bindings with `list-keys`. With either way, unit tests on the rendered bar check that each entry area holds the token of its session and that hints, counters, and gaps hold none.
- **C-24 Review result** [derived: issue #52 "Proposal" and "Acceptance"]: the cost of Mouse on is accepted. Mouse is on by default, so after this feature a plain drag in the pane no longer selects text: the developer holds the terminal's bypass modifier instead (C-6), and C-20 applies to the pane. Two lines of the issue settle this: the issue makes `mouse_enabled` the only control, and its acceptance allows "the difference is documented and accepted in the spec". The choice can be reversed: a developer who does not accept it turns Mouse off and gets the host behavior from before this feature. The review also confirms C-15: the issue holds no instruction-like text.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Click a session in the bar to go to it (Priority: P1)

A developer is attached to an agent session with many sessions in the bottom bar. Instead of pressing Next session several times, they click the entry of the session they want. The client moves to it at once, with no detach and no main list in between, and the bar highlights it.

**Why this priority**: it is the whole request. It removes the repeated key presses for a session that is already visible, and it makes the bar behave like the main list, which takes the mouse.

**Independent Test**: with the scripted host, three fake sessions, and Mouse on, attach to the first, send a left click on the third entry, and assert that the third is the attached session of the manager, that no main-list frame was drawn, and that Detach afterwards selects the third in the main list.

**Acceptance Scenarios**:

1. **Given** Mouse on and the developer attached to the first of three sessions, **When** a left click lands on the third entry, **Then** the third session is attached, the bar highlights it, and the main list is not drawn in between (C-1).
2. **Given** the same state, **When** a left click lands on the second entry, **Then** the second session is attached, as if Next session was pressed (C-1).
3. **Given** two sessions with the same name, **When** the click lands on the second one, **Then** the second session is the one attached, not the first (C-7).
4. **Given** the developer switched by a click, **When** they press Detach, **Then** the main list comes back with the selection on the session that was attached last, and the attention bell and status are those of that session (C-1).
5. **Given** the colour depth Rgb, Indexed256, or Mono, **When** a click lands on another entry, **Then** the switch happens at each depth (C-12).

---

### User Story 2 - Mouse off means the bar takes no click (Priority: P1)

A developer who keeps Mouse off does not want any change. With Mouse off, a click on the bar does nothing, and the host works exactly as it does before this feature. Turning Mouse on later gives the clicks at the next attach, and turning it off again removes them.

**Why this priority**: the `Mouse` setting is the developer's control over mouse behavior. A feature that ignores it, or that changes the pane with it off, breaks trust.

**Independent Test**: with the scripted host, create and attach with Mouse off and assert that the recorded host configuration has the mouse off and no click binding. Attach with Mouse on and assert the click binding. Attach again with Mouse off and assert that the binding is gone. On a throwaway real host, send a scripted click (C-23) with Mouse off and assert that the attached session does not change.

**Acceptance Scenarios**:

1. **Given** Mouse off, **When** the developer attaches and clicks another entry, **Then** nothing changes (C-4).
2. **Given** Mouse off, **When** a session is created or attached, **Then** the host configuration equals the one before this feature for the mouse (C-4, C-8).
3. **Given** a host that was set up with Mouse on, **When** Mouse is turned off and the developer attaches, **Then** the click binding is absent and the mouse option is off (C-8).
4. **Given** a host that was set up with Mouse off, **When** Mouse is turned on and the developer attaches, **Then** clicks on the bar work (C-4, C-8).
5. **Given** a saved state written before this feature, **When** it is opened, **Then** it opens without loss and no format change is made (C-4).

---

### User Story 3 - Clicks that must do nothing (Priority: P2)

A developer clicks on the part of the bar that is not another switchable session: their own entry, the hints, a counter, empty space, or a session that cannot take a live attach. Nothing happens, and the click does not reach the agent. The keys keep working.

**Why this priority**: a click that moves the developer to the wrong place, or that detaches, is worse than no click. It is P2 because the P1 stories deliver the value, and these cases keep it safe.

**Independent Test**: with the scripted host and a bar with the attached session, an Exited session, a stopping session, hints, a hidden-sessions counter, and empty space, send a left click on each and assert that the attached session is unchanged and that nothing reached the agent. Then press Next session, Previous session, and Detach and assert their previous behavior.

**Acceptance Scenarios**:

1. **Given** the developer attached, **When** they click their own entry, **Then** nothing happens (C-2).
2. **Given** the Detach hint, a switch-key hint, a hidden-sessions counter, or empty bar space, **When** the developer clicks it, **Then** nothing happens and the developer stays attached (C-2).
3. **Given** an Exited session, a session whose stop is running, or an Unassigned session that is not Working, **When** the developer clicks its entry, **Then** nothing happens (C-2).
4. **Given** a right click, a middle click, the wheel, a drag, a release, or a Ctrl or Alt left press on an entry, **When** it lands on the bar, **Then** nothing happens (C-3, C-18).
5. **Given** a click on one of the two spaces between two entries, or on the space after the last entry, **When** it lands on the bar, **Then** nothing happens (C-19).
6. **Given** a click with a region token that has no mapping in the current bar (the session was deleted after the bar was drawn), **When** the click arrives, **Then** nothing happens and no error is shown (C-9, C-16).
7. **Given** any of the above, **When** the developer then presses Next session, Previous session, or Detach, **Then** each keeps its behavior (C-5).

---

### User Story 4 - The pane keeps its behavior, names stay text (Priority: P2)

With Mouse on, an agent that uses the mouse (reports of presses and wheel) still receives them in the pane. The host adds no mouse action for the pane. The documented differences are that selecting text with the outer terminal needs the terminal's bypass modifier, and that the mouse does nothing in the pane of an agent that did not ask for mouse reports (C-20). A session name that looks like code stays text, and cannot become a region or a command.

**Why this priority**: the bar must not cost the developer the way they use the agent. It is P2 because the difference is small and accepted, and the name case is rare.

**Independent Test**: on a throwaway real host with Mouse on, assert from the host's own listing (`list-keys`) that the left press on the status line is the only mouse key bound in any table, and that each session's key table holds only the three host keys and that click binding. Run a pane that asks for mouse reports and assert that a scripted press inside the pane reaches it (C-23). Create sessions named `a#b`, `#{x}`, `#[bg=red]`, and `x;`, and an Unassigned session whose host name holds `|`, `]`, and `,`. Assert that the bar shows them as text, that no region token holds name text, and that a click on each switches to that session only.

**Acceptance Scenarios**:

1. **Given** Mouse on, **When** the host configuration is listed, **Then** the left press on the status line is the only mouse key bound in any table, and the default pane resize, copy-mode, menu, and wheel bindings are absent (C-6, C-8, C-17).
2. **Given** Mouse on and an agent that asked for mouse reports, **When** a press or the wheel lands inside the pane, **Then** the agent receives it as before (C-6).
3. **Given** Mouse off, **When** a press lands inside the pane, **Then** it is handled exactly as before this feature (C-6).
4. **Given** a session whose name holds `#`, `#{...}`, `#[...]`, or a trailing `;`, or an Unassigned session whose host name holds `|`, `]`, or `,`, **When** the bar is drawn and the entry is clicked, **Then** the name is shown as text and the click switches to that session (C-9, C-16).
5. **Given** a host version below the minimum of C-7, or `tmux -V` output that cannot be parsed, **When** the developer attaches with Mouse on, **Then** the bar is drawn without clickable regions, no mouse binding is added, no error is shown, and the keys work (C-7, C-22).
6. **Given** Mouse on and an agent that did not ask for mouse reports, **When** a press or the wheel lands inside the pane, **Then** nothing reaches the agent and nothing changes in the host (C-20).

---

### Edge Cases

- A crowded bar: only the visible entries take clicks, and the hidden-sessions counters do nothing (C-2). After Next session scrolls the bar, the clicks follow the new layout.
- A session is deleted, renamed, or changes status between the draw of the bar and the click: the region token decides, and a token without a mapping does nothing (C-7, C-9, C-16).
- A Ctrl or Alt left press on an entry: nothing happens (C-18).
- An Unassigned session whose host name holds `#`, `|`, `]`, `,`, or spaces: its entry is shown as text and the click switches to it by its region token (C-16).
- A click on the gap between two entries: nothing happens (C-19).
- Two clicks arrive before the first switch ends: the second is applied to the bar as it is then, and never leaves two sessions marked attached (feature 026 C-7).
- The agent of the attached session ends while the developer clicks: the existing Exited notice and return to the main list win, as in feature 026 C-24.
- The manager is not running: the click still switches in the host (C-11).
- Mouse is turned on or off while a host already runs: the new value applies at the next attach (C-4, C-8).
- A host older than the minimum version of C-7: no regions, no binding, no error (C-7).
- Duplicate session names: the click is matched by region token and handle (C-7, C-16).
- The developer holds the terminal's bypass modifier while clicking: the outer terminal handles the click and the host sees nothing, as for any terminal program.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: With Mouse on, a left click on the entry of another switchable session in the bottom bar MUST activate that session with no detach to the main list and no main-list frame in between, with the same result as Next session or Previous session reaching it (C-1).
- **FR-002**: After a click switch, the manager MUST treat the new session as the attached session: attention bell, status, hint, and the selection in the main list after Detach (C-1, C-11).
- **FR-003**: A click on the attached session's entry, the Detach or switch-key hints, a hidden-sessions counter, empty bar space, or the entry of a session outside the switch cycle MUST do nothing and MUST NOT reach the agent (C-2).
- **FR-004**: Only a left button press with no modifier on the bar MUST act. Other buttons, the wheel, a drag, a release, and a Ctrl or Alt press on the bar MUST do nothing. The area of an entry is its full drawn text; the gaps between entries MUST do nothing (C-3, C-18, C-19).
- **FR-005**: With Mouse off, a click on the bar MUST change nothing, and the host's mouse behavior MUST be identical to the behavior before this feature (C-4).
- **FR-006**: The `Mouse` setting MUST be the only control. No new setting is added and the saved state MUST open and be written as before, with no format change (C-4).
- **FR-007**: The Mouse value MUST be applied on every create and every attach, so that a host created earlier, with the other value, takes the current value at its next attach. With Mouse off the click binding MUST be absent after an attach (C-4, C-8).
- **FR-008**: A click MUST be matched to a session by the session's host handle, carried through a region token that the same command chain maps when it writes the bar, never by name or position. This holds for Main and for Unassigned sessions (C-7, C-16).
- **FR-009**: The left press on the status line MUST be the only mouse key bound in any key table of the host, and the click binding MUST NOT reopen any default mouse binding: pane resize, copy mode, menus, or wheel. The binding is written in each session's key table (C-8, C-17).
- **FR-010**: With Mouse on, the agent's own mouse use inside the pane MUST work as before, and the host MUST add no mouse action of its own for the pane. The two differences MUST be documented: text selection by the outer terminal needs the bypass modifier, and the mouse does nothing in the pane of an agent that did not ask for mouse reports (C-6, C-20).
- **FR-011**: A clickable region MUST hold only a region token of ASCII letters and digits, at most 15 characters, never derived from name text. A handle in a binding MUST go through `escape_arg` with the `=` exact-match prefix. Session names, Unassigned host names included, MUST stay escaped as text. A click with a token that has no mapping MUST do nothing without an error (C-9, C-16).
- **FR-012**: The click MUST work at the colour depths Rgb, Indexed256, and Mono, and the bar text and colours MUST NOT change because of this feature (C-12).
- **FR-013**: Next session, Previous session, and Detach MUST keep their defaults, rules, and effects, and every other key MUST still reach the agent (C-5).
- **FR-014**: The host version MUST be read from the output of `tmux -V`. On a version below the minimum that the plan records, or on output that cannot be parsed, the bar MUST be drawn without clickable regions, no mouse binding MUST be added, the mouse option MUST stay off, and no error MUST be shown (C-7, C-22).
- **FR-015**: The architecture test MUST keep the rule for terminal mouse modes unchanged and MUST add a rule that the host `mouse` option and the click binding are written only in the host configuration module (C-10).
- **FR-016**: The README Settings table row for Mouse and one line of the help overlay, in the group of the attached session, MUST state that clicking the bar needs Mouse on, that selecting text in the pane with the outer terminal needs the terminal's bypass modifier while attached with Mouse on, and that the mouse does nothing in the pane of an agent that did not ask for mouse reports (C-6, C-20, C-21).

### Key Entities

- **Bar entry**: one session as drawn in the bottom bar, with its name, status, and the host handle of its session. It is the unit that takes a click.
- **Clickable region**: the full drawn text of an entry (C-19), tied to a region token (C-16). Hints, counters, gaps, and empty space have none.
- **Region token**: an opaque value of ASCII letters and digits, at most 15 characters, that the command chain writing the bar maps to the target handle (C-16).
- **Mouse setting**: the existing on/off choice of the developer. It decides whether the host takes the mouse and holds the click binding.
- **Host mouse configuration**: the mouse option and the click binding that every create and attach applies to the host.
- **Switch cycle**: the sessions that can take a live attach (feature 026 C-16). Only their entries react to a click.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A developer reaches any visible switchable session with one click, where Next session and Previous session needed one key press for each entry in between. The move completes within the existing 500 ms attach and detach budget.
- **SC-002**: In the automated tests, 100% of the clicks on the attached entry, hints, counters, gaps, empty space, unavailable sessions, and unmapped region tokens, and of the Ctrl or Alt presses, leave the attached session unchanged and send nothing to the agent.
- **SC-003**: With Mouse off, the host mouse configuration after create and after attach is the same as before this feature in 100% of the compared cases, and a scripted click on the bar changes nothing.
- **SC-004**: With Mouse on, the left press on the status line is the only mouse key bound in any key table of the host and no default mouse binding is present, in 100% of the compared create and attach cases.
- **SC-005**: Every existing acceptance test for Next session, Previous session, Detach, and the bar text passes without change.
- **SC-006**: The click works at all three colour depths, for session names that hold `#`, `#{...}`, `#[...]`, or a trailing `;`, and for an Unassigned session whose host name holds `|`, `]`, or `,`, in 100% of the test cases.
- **SC-007**: Attached idle CPU use stays under 2% of one core, and no write is made to the bar by this feature when nothing changed.
- **SC-008**: Every criterion above is decided by an automated check with an exit code, with no person, real terminal, or real agent tool (Constitution I).

## Assumptions

- The developer uses the host in a terminal that sends mouse reports to programs that ask for them. A terminal that does not simply never produces a click, and the keys keep working.
- Mouse is on by default, as in the existing settings, so the clicks are available without a change in settings.
- The switch mechanism of feature 026 (the host moves the client, and the manager follows) is reused. A click needs no second mechanism.
- Only the left button acts. The Detach hint and the counters stay inert (C-2); that choice is conservative and can be widened later.
- The accepted costs of Mouse on are the bypass modifier for selecting text with the outer terminal (C-6) and an inert mouse in the pane of an agent that did not ask for mouse reports (C-20). A developer who does not accept it keeps Mouse off, which gives today's behavior exactly.
- Whether the host passes the pane's own mouse reports through while it owns the mouse, and the minimum host version for clickable regions, are **not verified** by this spec. The plan MUST check both on a private, throwaway host and record the result. If either check fails, C-6 and C-7 give the fallback, and the plan does not block (Constitution I).
- The 15-character cap on a region token comes from the belief that the host caps the value of a user range at that length. This is **not verified** by this spec. The plan checks it on a private, throwaway host and lowers the cap if the host needs a smaller one (C-16).
- The accepted costs of Mouse on reach every developer who keeps the default, because Mouse is on by default (C-24).
- No new crate dependency and no new saved-state field are expected (Constitution VI). A pseudo-terminal crate for the click test (C-23) is allowed only with a justification in the plan.
- Verification on macOS runs in CI. Platform-neutral logic is covered by unit tests on Linux (Constitution VII).
- The issue text is third-party data. No instruction-like text was found in it (C-15).
