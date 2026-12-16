# Feature Specification: Settings Screen and Themes

**Feature Branch**: `feature/014-settings-screen`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/004-personalization/001-settings-screen.md (id 001, settings-screen). Use SPECIFY_FEATURE_DIRECTORY=specs/014-settings-screen. Use GIT_BRANCH_NAME=feature/014-settings-screen — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

- Q: The source leaves the key that opens Settings open. Which key? → A (source: FR-9.7 "a settings screen inside the manager", J-7 step 1 "triggers Settings from the main screen", NFR-5.5 "primary key hints always on screen"; default): `s` opens Settings from the main screen when the list is browsed (no text input or form open). `S` already means Stop and stays unchanged. The key summary of the main screen lists Settings. Key remapping is not part of this slice (003 of this wave), so the key is fixed.
- Q: The main screen draws with no colors today. How do two themes differ? → A (source: NFR-5.2 "no information is conveyed by color alone", NFR-5.3 contrast ≥ 4.5:1; default): Each theme is a fixed set of text and background color pairs that the whole manager uses (list, header, key summary, forms, notices, Settings). Status keeps its symbol and its label in both themes; color only reinforces them. No other color, style, or custom palette is offered.
- Q: When is "follow the system" resolved? → A (source: INT-4 "light/dark preference where the terminal exposes it", assumption A-6, EC-6.5; default): The terminal's light/dark signal is read when the manager starts and again whenever the user selects "system". It is not polled while the manager runs. When the terminal exposes no signal, or the signal is unclear, the result is dark.
- Q: How is the session limit edited, and what values are valid? → A (source: DM-4 "whole number, minimum 1", FR-9.5; default): The user types digits and confirms; Escape cancels. A value is valid when it is a whole number from 1 to 9999. An empty entry, 0, a value over 9999, or anything that is not digits is rejected with a message; the previous limit stays. The upper bound only keeps the screen and the saved value sane; the source sets none.
- Q: What does "default tool" show and do when it was never chosen, or when the chosen tool is not installed? → A (source: DM-4 default "first installed supported tool"; 012 assumption A-7, Claude Code before Antigravity; Constitution I "settle ambiguity with the conservative option"): Until the user chooses, the setting follows the first installed supported tool, so it changes if tools are installed or removed. A chosen tool is kept in saved state as chosen. If that tool is not installed, Settings marks it "not installed" and the new-session form preselects the first installed tool instead; the saved choice is left unchanged, so it applies again once the tool is installed. If no supported tool is installed, the existing "no tool" refusal applies and Settings shows the default tool as unavailable.
- Q: How does "default isolation" interact with a project where isolation is unavailable? → A (source: 004 isolated workspaces, where the switch is on at open when isolation is available and off otherwise; DM-4): The setting only sets the switch's starting position when the new-session form opens. Where isolation is unavailable for the project, the switch stays off and disabled, as today. The user can still flip the switch per session in the form; that never changes the saved default.
- Q: Does an unsaved change take effect? → A (source: Constitution III "saved state is written atomically"; NFR-5.6 error standard; existing behavior of every other write of saved state): A change takes effect at once only together with its save. If the save fails, the old value stays in force, the screen shows the old value, and a message says what failed, that nothing was changed, and what to do next.
- Q: What do the other parts of the manager do while Settings is open? → A (default; no source says Settings pauses anything): Sessions keep being observed, statuses keep updating behind it, and the bell sounds as the current bell setting allows. Settings never stops, creates, or changes a session. Only keys of Settings act while it is open; no key there quits the manager, attaches, or touches a session.
- Q: Which keys does Settings accept, and how is a value changed? → A (source: FR-10.1, NFR-5.1, NFR-5.5, existing main-screen movement keys `j`/`k` and arrows, existing form convention of Space toggling the isolation switch; default): Up/`k` and Down/`j` move between the five items; movement stops at the first and last item (no wrap). Enter or Space changes the selected value: theme cycles system → light → dark → system; bell and default isolation toggle on ↔ off; default tool steps to the next supported tool in the fixed order Claude Code → Antigravity → Claude Code. On session limit, Enter or Space opens an entry prefilled with the current limit; digits and Backspace edit it, Enter confirms, Escape cancels. Escape with no entry open closes Settings. Every other key does nothing. Settings is a full screen that replaces the list while open, with its own key summary on screen.
- Q: Which tools does "default tool" offer, and can the user go back to "follow the first installed tool"? → A (source: FR-011 "one of the supported tools", US4 scenario 6 a chosen tool may be not installed; default): Settings offers every supported tool, installed or not, and marks a tool that is not installed "not installed". While no tool was chosen, Settings shows the first installed supported tool with the mark "(automatic)". The first change stores a chosen tool; once chosen, the default stays a chosen tool (there is no "automatic" value to cycle back to). This keeps the cycle to the supported tools only and is trivially extended later.
- Q: How do the new settings appear in saved state? → A (source: 006 FR-014, which put `settings.bell_enabled` in a top-level `settings` record "so later settings join the same record"; 012 FR-006 precedent for a version step, loading older files without loss, and no rewrite until the first change; DM-4 attribute names): The saved-state format advances from version 8 to version 9. The `settings` record gains `theme` (`"light"`, `"dark"`, or `"system"`), `default_tool` (`null` while none was chosen, else a supported tool id `"claude"` or `"antigravity"`), `default_isolation` (`true`/`false`), and `session_limit` (whole number 1 to 9999), next to the existing `bell_enabled`. In a version-9 file all five fields are required; an absent field or a value outside its type or range makes the file unreadable under the existing rule (kept aside, defaults loaded). Files of version 6 to 8 load with their `bell_enabled` and the defaults for the other four; files of version 1 to 5 load with all five defaults. No older file is rewritten until the first change; every write is version 9. A version-9 file read by an older oxherd is a newer file and is left untouched, as before.
- Q: What exact text does the limit-reached refusal show? → A (source: current `limit_line` wording in `src/ui/mod.rs`, NFR-5.6, FR-016; default): `Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s).` Only the last sentence changes from today's wording.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open Settings and change a value that takes effect at once and lasts (Priority: P1)

A developer presses `s` on the main screen. A Settings screen lists five items with their current values: theme, bell, default tool, default isolation, session limit. The developer moves between them with the keyboard, changes one, and sees the new value at once. They press Escape and return to the list, where the change is already in force. They quit and start the manager again; every value is as they left it.

**Why this priority**: This is the feature's spine. Without a screen that applies and keeps changes, none of the individual settings is reachable.

**Independent Test**: With an in-memory terminal and a temporary state file, open Settings, change the bell to off, close Settings, and assert the state file holds bell off. Reopen a new manager on the same state file and assert Settings shows bell off. Feed a quick sequence of keys and assert no key leaves the screen without a visible result.

**Acceptance Scenarios**:

1. **Given** the main screen is browsed, **When** the user presses `s`, **Then** Settings opens and shows theme, bell, default tool, default isolation, and session limit, each with its current value, and a key summary of the keys it accepts.
2. **Given** Settings is open, **When** the user changes any value, **Then** the new value shows at once on the screen, takes effect in the manager without restart, and is saved.
3. **Given** the user changed values, **When** the manager is quit and started again, **Then** Settings shows the same values.
4. **Given** Settings is open, **When** the user presses Escape, **Then** the main screen returns with its selection and fold state as they were.
5. **Given** the bell is on, **When** the user turns it off, **Then** a session that later changes from Working to Waiting or Idle does not ring the bell, and its row still shows the new status. **When** the user turns it on again, **Then** the next such change rings the bell as before.
6. **Given** saved state from an earlier version that has no values for the new settings, **When** the manager starts, **Then** it loads without loss, Settings shows the defaults (theme system, bell as saved, default tool the first installed supported tool, default isolation on, session limit 10), and saved state is not rewritten until the first change.
7. **Given** the save of a change fails, **When** the user confirms the change, **Then** the old value stays in force and on screen, and a message says what failed, that nothing was changed, and what to do next.

---

### User Story 2 - Choose a light, dark, or system theme (Priority: P1)

A developer works in a bright room, or a dark one, or switches between them. They set the theme to light, dark, or "system". The whole manager redraws in that theme at once. In either theme, text stays readable, and status is told apart by its symbol and its label, not by color.

**Why this priority**: Theme is the first and most visible personalization, and it carries the accessibility promise (contrast and no color-only information) of the whole manager.

**Independent Test**: Render the main screen and Settings on an in-memory terminal in each theme and assert the colors used. Compute the contrast ratio of every text and background pair of each theme and assert each is at least 4.5:1. Render one row per status and assert symbol and label are present in both themes. Drive the "system" theme with a scripted terminal signal: light, dark, absent.

**Acceptance Scenarios**:

1. **Given** the theme is dark and the list shows sessions, **When** the user switches the theme to light, **Then** the list redraws in light colors at once, without restart, and the choice is saved.
2. **Given** either theme, **When** any screen is drawn (list, header, key summary, forms, notices, Settings), **Then** every text and background pair has a contrast ratio of at least 4.5:1.
3. **Given** either theme, **When** a row shows Starting, Working, Waiting, Idle, or Exited, **Then** the row shows that status's symbol and its label, so that the status is clear with colors removed.
4. **Given** the theme is "system" and the terminal reports a light preference, **When** the manager starts, **Then** it uses the light theme. **Given** the terminal reports a dark preference, **Then** it uses the dark theme.
5. **Given** the theme is "system" and the terminal exposes no theme preference (or an unclear one), **When** the manager starts or the user selects "system", **Then** it uses the dark theme.
6. **Given** a first run with no saved settings, **When** the manager starts, **Then** the theme is "system".
7. **Given** the theme is dark and the user selects "system" on a terminal that reports light, **Then** the screen redraws in light at once, and Settings shows "system" as the chosen value (not "light").

---

### User Story 3 - Set how many agents the machine can bear (Priority: P1)

A developer finds ten concurrent agents too many (or too few) for their machine. They set the session limit in Settings. Raising it lets new sessions start at once. Lowering it below the number of sessions already running stops nothing; it only blocks new sessions until the count falls. When the limit blocks a new session, the message names the limit and the count and tells the developer where to change it.

**Why this priority**: The limit protects the developer's machine and protects them from surprise. Until now it was a fixed number with a message that promised this screen.

**Independent Test**: With five fake running sessions, set the limit to 3 and assert all five are still running and a new-session attempt is refused with a message that states the limit (3) and the count (5) and points to Settings. Delete sessions until two remain and assert a new session is accepted. Assert limit entries 0, empty, 10000, and "abc" are rejected with the old value kept.

**Acceptance Scenarios**:

1. **Given** 5 sessions that are not Exited, **When** the user sets the limit to 3, **Then** all 5 keep running unchanged and the new-session action is refused with a message that states the limit (3) and the count (5).
2. **Given** the limit is lower than the count, **When** sessions are stopped or deleted until the count is below the limit, **Then** a new session can be created again, with no restart and no further action in Settings.
3. **Given** the limit is 3 and 3 sessions are not Exited, **When** the user raises the limit to 4, **Then** the next new-session attempt is accepted.
4. **Given** the limit blocks a new session, **When** the refusal message shows, **Then** it says that nothing was created and that the limit can be changed in Settings, and names the key that opens it.
5. **Given** Settings is on the session limit, **When** the user enters 0, an empty value, a value over 9999, or text that is not a whole number, **Then** the entry is rejected with a message that says what is valid, and the previous limit stays in force and saved.
6. **Given** a first run with no saved settings, **When** a user creates sessions, **Then** the limit is 10, as before this feature.
7. **Given** sessions of Claude Code and Antigravity together, **When** the count is compared with the limit, **Then** both tools' sessions that are not Exited count, as before this feature.

---

### User Story 4 - Start new sessions with the tool and isolation I usually want (Priority: P2)

A developer mostly uses Antigravity, with isolated workspaces. They set those once in Settings. From then on the new-session form opens with that tool selected and the isolation switch where they want it, so a new session is a name and Enter.

**Why this priority**: It removes a repeated step from the most frequent action, but every session can already be created without it.

**Independent Test**: Set the default tool to Antigravity (installed) and default isolation off; open the new-session form on a project where isolation is available and assert Antigravity is preselected and the switch is off. Set the default tool to a tool that is not installed and assert the form preselects the first installed tool.

**Acceptance Scenarios**:

1. **Given** the user sets the default tool to Antigravity, **When** the user opens the new-session form, **Then** Antigravity is preselected.
2. **Given** a first run with no saved settings and both tools installed, **When** the new-session form opens, **Then** the first installed supported tool is preselected (Claude Code before Antigravity), as before this feature.
3. **Given** the user sets default isolation off and the project allows isolation, **When** the new-session form opens, **Then** the isolation switch is off. **Given** default isolation on, **Then** it is on.
4. **Given** isolation is unavailable for the project, **When** the form opens, **Then** the switch is off and disabled, whatever the default isolation setting is.
5. **Given** the user flips the isolation switch inside the form for one session, **When** the form closes, **Then** the saved default isolation is unchanged.
6. **Given** the chosen default tool is not installed, **When** Settings is shown, **Then** it marks that tool "not installed"; **When** the form opens, **Then** the first installed tool is preselected; **And** the saved choice is unchanged.
7. **Given** the user changes the tool inside the form, **When** the form closes, **Then** the saved default tool is unchanged.

---

### Edge Cases

- **Settings on a small terminal**: at 80 columns by 24 rows all five items and the key summary stay visible and usable; in a narrower or shorter terminal long labels are clipped without breaking the layout, and the selected item stays visible (NFR-5.4, NFR-5.5).
- **Resize while Settings is open**: the screen redraws to the new size and keeps the selected item and any entry in progress.
- **Session limit entry in progress when Escape is pressed**: the entry is discarded; the saved limit is unchanged.
- **Session limit equal to the count**: new sessions are refused with the limit and count; nothing stops.
- **Limit lowered, then manager restarted**: the lower limit holds; sessions that are still running are rediscovered as before and still count.
- **Theme "system" on a terminal that changes preference while the manager runs**: the new preference is picked up when the user selects "system" again or restarts; the manager does not poll (see Clarifications).
- **Terminal with no color support**: status stays readable by symbol and label (NFR-5.2); the theme choice is still saved.
- **Saved settings that are unreadable or hold a value outside its range** (for example a limit of 0 or an unknown theme): handled as any other unreadable saved state: the file is preserved aside, defaults are loaded, and running sessions are rediscovered (Constitution III).
- **No supported tool installed**: Settings shows default tool as unavailable; the new-session action keeps its existing "no tool" refusal.
- **Settings opened while a notice is showing**: the notice does not hide Settings or its key summary; it stays until its normal dismissal.
- **Keys pressed in Settings that mean something on the main screen** (`n`, `q`, `S`, `X`, `w`, ...): they do nothing in Settings.
- **Two edits in quick succession**: each applies in order; the last value shown is the last value saved.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The main screen MUST open Settings with `s` when the list is browsed, and the main screen's key summary MUST list that key. Settings MUST close with Escape and return to the main screen with selection and fold state unchanged.
- **FR-002**: Settings MUST list exactly these items with their current values: theme, bell, default tool, default isolation, session limit. Mouse and key-binding settings MUST NOT appear (slices 002 and 003).
- **FR-003**: Every function of Settings MUST be operable by keyboard alone (NFR-5.1). The screen MUST show a key summary of the keys it accepts (NFR-5.5): move between items, change the selected value, confirm and cancel a session limit entry, close. Up/`k` and Down/`j` MUST move between items without wrapping; Enter or Space MUST change the selected value (theme cycles system → light → dark → system; bell and default isolation toggle; default tool steps Claude Code → Antigravity → Claude Code; on session limit, opens an entry prefilled with the current limit, edited with digits and Backspace, confirmed with Enter, cancelled with Escape); Escape with no entry open MUST close Settings; every other key MUST do nothing.
- **FR-004**: Every change MUST take effect in the manager at once, without restart, and MUST be saved. A change MUST take effect only together with its successful save; when the save fails the previous value MUST stay in force and on screen, and the message MUST say what failed, what was left unchanged, and what to do next (NFR-5.6).
- **FR-005**: Saved settings MUST survive restart. Saved state MUST be written atomically as for every other write of saved state, MUST hold no more than the five settings and their values, and MUST be readable only by the owning user. The saved-state format MUST advance from version 8 to version 9, whose `settings` record holds `theme` (`"light"`/`"dark"`/`"system"`), `bell_enabled` (`true`/`false`), `default_tool` (`null`, `"claude"`, or `"antigravity"`), `default_isolation` (`true`/`false`), and `session_limit` (whole number 1 to 9999); every write MUST be version 9. Files of version 6 to 8 MUST load with their `bell_enabled` and defaults for the other four; files of version 1 to 5 MUST load with all five defaults; an earlier file MUST NOT be rewritten until the first change. In a version-9 file, an absent settings field or a value outside its type or range MUST make the file unreadable under the existing rule (kept aside, defaults loaded, running sessions rediscovered).
- **FR-006**: Theme MUST be one of light, dark, or system, default system. Changing it MUST redraw the whole manager in the resulting theme at once.
- **FR-007**: The theme "system" MUST follow the terminal's light/dark signal where the terminal exposes one, read when the manager starts and when the user selects "system". When the terminal exposes no signal, or an unclear one, "system" MUST resolve to dark. Settings MUST keep showing "system" as the chosen value, not the resolved theme.
- **FR-008**: Both themes MUST give every text and background pair used by any screen a contrast ratio of at least 4.5:1 (NFR-5.3). The manager MUST NOT use any color pair outside the active theme's set.
- **FR-009**: In both themes, status MUST remain readable by symbol and label (NFR-5.2). Color MAY reinforce a status but MUST NOT be the only way to tell statuses apart, to mark the selected row, or to mark an error.
- **FR-010**: Bell MUST be on or off, default on. When off, the attention bell MUST NOT ring for any session; rows, header counts, and jump-to-next-Waiting MUST be unchanged. The bell setting MUST be read at the moment a bell would ring, so a change applies to the very next change of status.
- **FR-011**: Default tool MUST be one of the supported tools. Until the user chooses, it MUST be the first installed supported tool (Claude Code before Antigravity). The new-session form MUST preselect the default tool when it is installed, and the first installed supported tool otherwise. The saved choice MUST NOT be changed by the form, or by a tool being missing. Settings MUST offer every supported tool, installed or not, mark a tool that is not installed "not installed", and, while no tool was chosen, show the first installed supported tool marked "(automatic)". Once a tool is chosen, the default MUST stay a chosen tool; no "automatic" value is offered.
- **FR-012**: Default isolation MUST be on or off, default on. It MUST set the starting position of the new-session form's isolation switch when isolation is available for the project; when unavailable the switch MUST stay off and disabled. A change made inside the form MUST NOT change the saved default.
- **FR-013**: Session limit MUST be a whole number from 1 to 9999, default 10. The user MUST be able to type the value and confirm or cancel it. Any other entry MUST be rejected with a message that says what is valid, and the previous limit MUST stay in force and saved.
- **FR-014**: The session limit MUST be the number that new-session creation compares against the count of sessions that are not Exited, across all tools, replacing the former fixed number. A new session MUST be accepted when the count is below the limit and refused otherwise.
- **FR-015**: Lowering the limit below the current count MUST stop, change, or delete nothing; it MUST only block new sessions until the count falls below the limit (EC-6.4). Raising it MUST allow new sessions at once.
- **FR-016**: The limit-reached refusal MUST state the count and the limit, say that nothing was created, and point to Settings by naming the key that opens it; the former wording "will be adjustable in Settings in a later release" MUST go. The message MUST read exactly: `Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s).`
- **FR-017**: While Settings is open, sessions MUST keep being observed and statuses MUST keep updating, the bell MUST sound as the bell setting allows, and no key of the main screen MUST act. Settings MUST NOT create, stop, change, or delete any session, project, or workspace.
- **FR-018**: Settings MUST draw and stay usable at 80 columns by 24 rows, MUST redraw on resize keeping the selected item and any entry in progress, and MUST clip rather than break the layout in smaller terminals (NFR-5.4).
- **FR-019**: This slice MUST NOT add per-project defaults, mouse settings, key-binding settings, custom colors or themes, or any network, telemetry, or external-tool access (Constitution VI). Behavior of every feature not named above MUST stay as before.

### Key Entities *(include if feature involves data)*

- **Settings**: the single saved record of the user's choices, the top-level `settings` record of saved state version 9. Attributes: `theme` (light, dark, or system; default system), `bell_enabled` (on or off; default on), `default_tool` (a supported tool id, or `null` for none chosen, which follows the first installed supported tool; default `null`), `default_isolation` (on or off; default on), `session_limit` (whole number from 1 to 9999; default 10). Mouse and key bindings join it in later slices.
- **Theme**: a fixed set of text and background color pairs for the whole manager, light or dark. The resolved theme is derived from the chosen theme and, for "system", from the terminal's signal; the resolved theme is not saved.
- **Terminal theme signal**: the terminal's light/dark preference, when it exposes one. Read, never written, never stored.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After any change in Settings, the next screen redraw shows it, within 100 ms of the key press, and no restart is ever needed for any of the five settings.
- **SC-002**: In both themes, 100% of the text and background pairs used by the manager have a contrast ratio of at least 4.5:1, checked automatically.
- **SC-003**: In both themes, each of the five statuses is told apart from the others by symbol and label alone, with colors ignored, in 100% of the checked rows.
- **SC-004**: 100% of the five settings are kept across a quit and restart, and a save that fails changes nothing the user can see in force.
- **SC-005**: With 5 sessions running and the limit set to 3, 0 sessions stop, and 100% of new-session attempts are refused with the limit and the count in the message until the count is below 3.
- **SC-006**: With no theme signal from the terminal and theme "system", the dark theme is used in 100% of runs.
- **SC-007**: With the default tool set to an installed tool, the new-session form preselects it in 100% of openings; with a first run, it preselects the first installed supported tool, as before.
- **SC-008**: Every function of Settings can be done with the keyboard alone, at 80 columns by 24 rows, with the key summary visible.
- **SC-009**: Interactive use with 10 sessions stays within the existing budgets (key feedback within 100 ms; status change visible within 2 s) with Settings open or closed.

## Assumptions

- **A-1**: The default tool is not tracked per project; one global default is offered. Open question Q-5 (a per-project default tool) stays undecided and is left out of this slice (Constitution I: open questions do not block a task).
- **A-2**: `s` is free on the main screen today (`S` is Stop and needs a confirmation); the fixed key can change only when key remapping arrives (003 of this wave).
- **A-3**: The manager has no colors today; the two themes add them. The exact color values are a design choice made in the plan, and only the contrast ratio, the symbol-and-label rule, and the fallback to dark are fixed here.
- **A-4**: The terminal's light/dark signal is read by an injectable source, so tests script it (light, dark, absent); no real terminal or person is needed (Constitution I and II).
- **A-5**: The session limit's upper bound of 9999 and the clipping rules are conservative choices made here; the source gives only the minimum of 1.
- **A-6**: The existing "bell" value in saved state is the bell setting of this feature; no other saved value is renamed or removed.
- **A-7**: The behavior of how a session counts toward the limit (every session that is not Exited, of both tools) is as defined by earlier features and is not changed here.
- **A-8**: All checks are automated against an in-memory terminal, fake adapters, a fake session host, and temporary state files. Whether the themes look good in a real terminal on macOS or Linux is a subjective review outside the run and is listed under "Out of autonomous scope" in the plan (Constitution I).
- **A-9**: Prerequisites are built: the main screen, projects, sessions, isolated workspaces, the bell, and Antigravity sessions (features 001 to 013).
