# Feature Specification: Diagnostics View

**Feature Branch**: `feature/015-diagnostics-view`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/005-observability/002-diagnostics-view.md (id 002, diagnostics-view). Use SPECIFY_FEATURE_DIRECTORY=specs/015-diagnostics-view. Use GIT_BRANCH_NAME=feature/015-diagnostics-view — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-17

- Q: Which keys open and close the view, and in which screens does the open key work? → A (default; source: `src/ui/keys.rs` bindings, where `i` is unbound; the forms' `Esc Cancel` convention; breakdown 004/004 "closes with the Help key or Escape"): The open key is `i`, unmodified, and it acts only while browsing (every browse key summary state, including the empty list). Every browse key summary shows the pair `i Diagnostics`, placed just before the Quit pair. While the view is open, `Esc` and `i` both close it, and the bottom row shows the summary `↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back`. `?` is not used, because the help overlay (004/004) will need it. `Ctrl+C` still force-quits as it does in every screen. Every other key, including `q`, Enter, `S`, `X`, `n`, `p`, and `Ctrl+]`, does nothing while the view is open. (Superseded in part by the 2026-12-17 amendment below.)
- Q: How is "full" or "reduced" decided for each tool, given that only the Antigravity adapter has a mode? → A (source: 013 clarifications "the row reads the declared capabilities only"; `status::reduced_status` in `src/status/mod.rs`): A tool is in **full** detection mode when its adapter declares that it recognizes Idle (`capabilities().idle == true`), and in **reduced** mode otherwise. This is the same rule that puts the `reduced status` note on a row. No rule names a tool. Claude Code is always full. Antigravity follows its adapter's configured mode (shipped as full, `SHIPPED_MODE`). The view writes `status detection: full` or `status detection: reduced (no Waiting or Idle)`.
- Q: What does "the same detection the manager uses to launch the tool" mean in practice? → A (source: `ToolLookup::lookup` in `src/adapters/mod.rs`, which searches `PATH` again on every call; `find_executable` in `src/search_path.rs`): The view calls `ToolLookup::lookup` with the process `PATH` when it opens. This is the same lookup that the new-session form uses. A tool is installed when the lookup finds a regular file that the user can execute. Otherwise the tool is missing, including when the file exists without execute permission. An installed row shows the resolved executable path. A missing row shows the command name that was looked for (`claude` or `agy`) and the words `not found on PATH`.
- Q: What counts as "session host available", and what is the session count? → A (source: `SessionHost::probe` and the launch check in `src/launch.rs`; `SessionGateway::liveness` and `Liveness` in `src/session_host/`): These are two facts, gathered in this order when the view opens. (1) **Availability** runs the same `tmux -V` probe that launch runs. A probe result of `Available` shows `available` with the tmux path. Any other result shows `unavailable`. (2) **Count** runs only when the host is available, through the existing `liveness` listing on the private socket. `Listing(map)` gives the number of distinct session names in the map. `NoServer` gives `0 (no server running)`. `Unknown` gives `unknown` with a reason. When the host is unavailable, the count is `unknown`. The count is the number of sessions that the host holds in the `oxherd` namespace, including Unassigned sessions. It is not the number of list rows, and it does not include Exited sessions that the host no longer holds.
- Q: What is the "short reason" for an unknown fact, given that host failures carry raw tmux output? → A (default; source: constitution VI and FR-014; 014's rule that a failed action logs a fixed reason and never the host's own message): A reason is a fixed phrase from a closed set chosen by the manager: `not found on PATH`, `timed out`, `could not be run`, or `exited with code N` (or `exited abnormally` when no code exists). Raw tmux output and OS error text are never shown in the view.
- Q: What terminal capabilities does the manager actually detect? → A (default; source: the code, where no color is drawn (`src/ui/render.rs`), mouse capture is never enabled, and the tmux configuration sets `mouse off`; the personalization wave 004 (theme, mouse) is not built; constitution I "proceed with the conservative option" and VI YAGNI): Today the manager detects none of the three capabilities. This feature adds no new terminal probe, no terminal query, and no environment parsing. The view reports what the manager knows through one injected terminal-facts source. The production source in this feature returns exactly these lines: `color: not checked (oxherd draws without color)`, `mouse reporting: off (keyboard only)`, and `theme signal: none (using dark)`. The terminal entry can also hold the other values (color `available`/`unavailable`, mouse `on`, theme `light`/`dark`), so later features (004/001 settings and themes, 004/002 mouse) fill this one source without changing the view. User Story 3 scenarios 2 and 3 are verified with injected facts only. (Superseded in part by the 2026-12-17 amendment below.)
- Q: Must the view appear within 100 ms "even when the session host is slow", which needs background gathering with pending facts? → A (default; source: the 011 final output view, which does one synchronous host read on a key press; every host call is bounded by its timeout; the UI has no background thread): Facts are gathered synchronously when the open key is pressed, with the existing host-call timeouts. There is no pending state. With a host that answers at once (fake runner in tests), the first draw of the view happens in the same event-loop turn as the key press. With a host that does not answer, each host fact is shown as `unknown (timed out)` after its timeout, and the rest of the view still renders. FR-015 and SC-004 are reworded to match.
- Q: Which saved-state and activity-log paths are shown, and can they be unknown? → A (source: `StateLocation` resolved at launch; `state.json` in `src/store/sink.rs`; `activity.log` in `src/activity/file.rs`; launch refuses to start when the state directory cannot be determined (`error.rs` "state dir undetermined")): The view shows `<state dir>/state.json` and `<state dir>/activity.log`. Both are built from the same `StateLocation` value that the store sink and the activity log use, and are not looked up again. Because the manager does not start without a state directory, these paths are never unknown. The edge case that said they could be unknown is removed. The view does not check whether either file exists.
- Q: What "scroll and filter state" must survive opening and closing? → A (source: `App` in `src/ui/mod.rs`, which has a selection, a scroll `offset`, and fold state, and no filter): The selection, the scroll offset, and the fold state of every project are unchanged after the view closes. The list has no filter, so filter is removed from the requirements.
- Q: Does the view itself write to the activity log, and do background polls continue? → A (source: FR-013 "no file changed"; FR-019): Opening, reading, and closing the view write no activity log entry and no saved state. Polls, status changes, their activity log entries, saved-state writes, and the bell continue in the background exactly as in the list. A change made by a poll is a change of the list, not of the view.
- Q: How is the view laid out? → A (default; source: the 011 final output view, a full screen drawn by the manager with the key summary on the bottom row): The view is a full screen titled `Diagnostics`. It has four sections in this order: `Agent tools` (one row per supported tool, in the order of `SESSION_TOOLS`), `Session host`, `Terminal`, and `Files`. Long lines wrap at the screen width and are never truncated. When the content is taller than the screen, ↑/↓ (and `k`/`j`) scroll one line, and PgUp/PgDn scroll one screen. Snapshot checks run at 80×24 and at 40×10.

### Amendment 2026-12-17 (rebase onto main)

Main merged the personalization features (themes, mouse, remappable key bindings) while this feature was in review. After the rebase, three answers above changed:

- **Keys**: Diagnostics is the sixteenth remappable action (`Action::Diagnostics`, stored id `diagnostics`). Its default key is `i`. It is listed in Settings → Key bindings and in the help overlay. Every browse key summary shows the pair `<key> Diagnostics` just before the Settings pair. While the view is open, `Esc` or any key bound to Diagnostics closes it, and the summary shows the first bound key (`i Back` by default). The saved state moves to format 12. A format-11 file loads with Diagnostics on the first key that no other action holds, in the order `i`, `I`, `F1` to `F12`.
- **Terminal facts**: The mouse and theme lines now report what the manager uses. Mouse reporting is `on` or `off (keyboard only)` from the mouse setting at the moment the view opens. The theme signal is `light`, `dark`, or `none (using dark)` from the same `COLORFGBG` signal that the System theme reads. `src/diagnostics.rs` still reads no environment value: the UI reads both facts and passes them to `shipped_terminal_facts(mouse, theme)`.
- **Color**: Color support is still not checked. The manager always draws with its fixed 256-color palette, so the line reads `color: not checked (oxherd draws with 256 colors)`.

Where the text below still names `i` as a fixed key, read it as the default key of the Diagnostics action.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See which agent tools the manager found (Priority: P1)

A developer wonders why a session of one agent tool behaves oddly, or why a tool they installed does not launch. They open the diagnostics view from the main screen. For each supported agent tool (Claude Code, Antigravity) the view says whether the tool is installed or missing. For each tool, it also says which detection mode the tool's adapter is using, full or reduced, so the developer knows whether status labels for that tool are fully inferred or limited.

**Why this priority**: "Which tools did you find and how well do you understand them" is the first question when behavior looks wrong on a machine. It is also the smallest useful slice: the view opens, lists tools, and closes.

**Independent Test**: With fake executables on a controlled search path (one tool present, one absent) and each adapter set to a known mode, render the view against an in-memory backend and assert the rows read installed or missing and full or reduced as expected.

**Acceptance Scenarios**:

1. **Given** Antigravity is not installed on the machine, **When** the developer opens the diagnostics view, **Then** the view lists Antigravity as missing and Claude Code according to its own state.
2. **Given** the Antigravity adapter is in reduced mode, **When** the developer opens the view, **Then** the view says Antigravity is in reduced mode.
3. **Given** both tools are installed and both adapters are in full mode, **When** the developer opens the view, **Then** both rows show installed and full.
4. **Given** a tool is missing, **When** the developer opens the view, **Then** the row for that tool still shows a detection mode (the mode its adapter is configured with), so the row layout does not change with installation state.

---

### User Story 2 - Check the session host and the namespace (Priority: P1)

The developer suspects the session host is the problem: sessions do not appear, or attaching fails. The view reports whether the session host is available and how many sessions currently exist in the manager's private `oxherd` namespace. A host that is unavailable is stated plainly, with the count shown as unknown rather than zero.

**Why this priority**: The session host is the product's source of truth for what runs. A developer cannot reason about missing or extra sessions without knowing it is reachable and what it holds. It is equal in priority to tool detection because the two together answer "what does the manager see".

**Independent Test**: With a private throwaway session host on a dedicated socket, create a known number of sessions and assert the view shows available and that count. With a fake process runner whose `tmux -V` probe fails (the manager is already running, so the host was available at launch), assert the view shows unavailable and an unknown count with a fixed reason.

**Acceptance Scenarios**:

1. **Given** the session host is available and the `oxherd` namespace holds 3 sessions, **When** the developer opens the view, **Then** the view shows the host as available and the session count as 3.
2. **Given** the session host is available and no tmux server runs on the private socket, **When** the developer opens the view, **Then** the view shows available and the count `0 (no server running)`. **Given** the server runs and holds no sessions, **Then** the count is 0.
3. **Given** the session host was removed or stopped answering after the manager started (the probe is not `Available`), **When** the developer opens the view, **Then** the view shows the host as unavailable and the count as unknown with a fixed reason (`not found on PATH`, `timed out`, `could not be run`, or `exited with code N`), never 0.
4. **Given** the host is available but the session listing fails or times out, **When** the developer opens the view, **Then** the view shows the host as available and the count as unknown with a fixed reason, and no raw tmux output.
5. **Given** the user's own other host sessions exist outside the `oxherd` namespace, **When** the developer opens the view, **Then** they are not counted and not named.

---

### User Story 3 - Read terminal capabilities and file locations (Priority: P2)

The developer wants to know why colors look wrong, the mouse does nothing, or the theme looks dark on a light terminal, and where the manager keeps its files. The view reports what the manager detected about the terminal: color support, mouse reporting, and the theme signal. It also shows the path of the saved state and the path of the activity log, so the developer can open them in another tool.

The manager does not check color support; it always draws with its fixed 256-color palette. The mouse line follows the mouse setting, and the theme line follows the terminal's `COLORFGBG` signal (see the 2026-12-17 amendment). The production terminal-facts source therefore reports `color: not checked (oxherd draws with 256 colors)`, the current mouse reporting, and the current theme signal.

**Why this priority**: These facts explain degraded behavior and make the files findable, but they matter only once the developer already has the view open. The view is useful without them (Stories 1 and 2), so they follow.

**Independent Test**: Render the view with injected terminal facts (for example color available, mouse on, no theme signal) and an injected state location, and assert each line shows exactly the injected values, including the line "theme signal: none (using dark)" when no theme preference is known. Separately, assert that opening the view in the app reports the mouse setting and the theme signal it was given.

**Acceptance Scenarios**:

1. **Given** the terminal reports no theme preference (no `COLORFGBG`, or a value that is not clear), **When** the developer opens the view, **Then** the view shows "theme signal: none (using dark)".
2. **Given** injected terminal facts that hold a light or dark preference, **When** the developer opens the view, **Then** the view shows `theme signal: light` or `theme signal: dark`.
3. **Given** injected terminal facts with color unavailable or mouse reporting off, **When** the developer opens the view, **Then** the view shows `color: unavailable` or `mouse reporting: off (keyboard only)`, never an omitted line, so the developer can tell a missing capability from a bug.
4. **Given** the mouse setting is on or off and the terminal reports a light, dark, or no background, **When** the developer opens the view, **Then** the Terminal section shows `color: not checked (oxherd draws with 256 colors)`, the matching `mouse reporting` line, and the matching `theme signal` line.
5. **Given** the manager stores saved state and an activity log in its per-user directory, **When** the developer opens the view, **Then** the view shows the full path of each (`<state dir>/state.json` and `<state dir>/activity.log`), and each path equals the path built from the same `StateLocation` that the store sink and the activity log use.
6. **Given** the activity log file does not exist yet, **When** the developer opens the view, **Then** the view still shows the path where the log will be written.

---

### User Story 4 - Open and close the view without losing place (Priority: P1)

The developer opens the diagnostics view from the main screen, reads it, and closes it. When it closes, the list returns exactly as it was, with the same session selected. Opening the view changes nothing: no session, project, workspace, or saved state is modified. The view reports only; it offers no repair action.

**Why this priority**: A view that loses the developer's place, or that can change state, would be worse than none. This is the contract that makes the view safe to open at any moment, including while an agent waits for input.

**Independent Test**: Select a session in the list, press `i`, press `Esc` (and, in a second run, `i`), and assert the selection, scroll offset, and fold state are unchanged, the list is as before, no host call other than the probe and the listing was made, and saved state, the activity log, and sessions are byte-for-byte unchanged.

**Acceptance Scenarios**:

1. **Given** a session is selected in the list, **When** the developer presses `i` and then `Esc` or `i`, **Then** the list returns with the same session selected.
2. **Given** the list is scrolled and some projects are folded, **When** the developer opens the view and closes it, **Then** the list returns with the same scroll offset and the same folded projects.
3. **Given** the view is open, **When** the developer presses a key that is not a close or scroll key (for example Enter, `S`, `X`, `n`, `p`, `q`, or `Ctrl+]`), **Then** nothing happens to any session, project, workspace, or file, and the view stays open. `Ctrl+C` still quits the manager, as in every screen.
4. **Given** the view is open, **When** the developer reads it, **Then** it offers no action that repairs, installs, restarts, or edits anything.
5. **Given** the view is open, **When** the developer reads the bottom row, **Then** it shows `↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back`.
6. **Given** the developer is browsing the list (including an empty list), **When** the developer reads the key summary, **Then** it contains the pair `i Diagnostics` (or the key it is remapped to) just before the Settings pair.

---

### User Story 5 - Trust that the view shows no secrets (Priority: P2)

The developer shares a screenshot of the diagnostics view in a bug report. They trust that it contains no credentials and no agent output, only facts about the machine and the manager.

**Why this priority**: The product promises it stores and shows no credentials and no agent output. A diagnostics screen is the likeliest place to leak either by accident, since it gathers facts from many sources.

**Independent Test**: Run the manager with fake tools whose environment carries a credential-looking value and whose screens hold a recognizable marker string. Open the view and assert neither value appears anywhere in the rendered output.

**Acceptance Scenarios**:

1. **Given** the environment holds credential-like values and tool configuration, **When** the view is rendered, **Then** no environment value, token, or key appears in it.
2. **Given** sessions are running and showing agent output, **When** the view is rendered, **Then** no agent output and no prompt text appears in it.
3. **Given** a path contains the user's home directory, **When** the view shows it, **Then** it shows the path as the manager uses it, and no other file content is read or displayed.

---

### Edge Cases

- The session host is available but listing sessions fails or times out: the view shows the host as available and the count as unknown, with a fixed reason, and does not close or crash.
- The session host does not answer at all: each host fact waits for its existing host-call timeout, then shows `unknown (timed out)`; the rest of the view renders.
- A tool executable is present on the search path but is not runnable (for example not executable): the view reports the tool as it reports any tool the manager cannot launch, as missing, and never shows a partial or contradictory state.
- Detection runs while the view is open (a tool is installed meanwhile): the view shows what was true when it opened; it refreshes the next time it opens. The view has no refresh action in this feature.
- The terminal is very small: the content wraps or scrolls so every line stays reachable, and the close key still works at any size.
- The terminal is resized while the view is open: the view redraws to fit without losing which part is shown, and closing still returns the same selection.
- No session is selected (empty list) when the view opens: the view opens and closes normally, and the list returns with no selection.
- The selected session is deleted by another process while the view is open: the list returns on the next valid row according to the existing list rules, not on a stale one.
- A path is very long: it is shown in full, wrapped rather than truncated, so the developer can copy it.
- The per-user state directory cannot be determined: not reachable from this view, because the manager refuses to start without it. The view always shows both paths from the state location resolved at launch.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The developer MUST be able to open the diagnostics view by pressing `i` (unmodified) while browsing the list, including an empty list. `i` is the default key of the remappable Diagnostics action; the developer MAY bind other keys in Settings → Key bindings. Every browse key summary MUST contain the pair `<key> Diagnostics`, placed just before the Settings pair. The key MUST do nothing in any other screen (forms, inputs, confirmations, final output view).
- **FR-002**: The view MUST list each supported agent tool (Claude Code and Antigravity, in the order of `SESSION_TOOLS`) as installed or missing, using `ToolLookup::lookup` with the process `PATH`, called when the view opens. An installed row MUST show the resolved executable path. A missing row MUST show the command name looked for and `not found on PATH`.
- **FR-003**: For each supported agent tool, the view MUST show `status detection: full` when the tool's adapter declares that it recognizes Idle, and `status detection: reduced (no Waiting or Idle)` otherwise. This is the same rule as the row's `reduced status` note. The line MUST be shown for missing tools too.
- **FR-004**: The view MUST report the session host as `available` (with the tmux path) when the `tmux -V` probe that launch uses returns `Available` at open, and as `unavailable` otherwise.
- **FR-005**: When the host is available, the view MUST show the number of distinct session names in the `liveness` listing of the private socket. It MUST show `0 (no server running)` when no server runs. It MUST show `unknown` with a fixed reason (never 0) when the host is unavailable or the listing fails or times out.
- **FR-006**: The view MUST NOT count, list, or name sessions outside the `oxherd` namespace.
- **FR-007**: The view MUST report the terminal facts the manager holds: color support, mouse reporting, and the theme signal, read from one injected terminal-facts source. The production source MUST return color `not checked (oxherd draws with 256 colors)`, mouse reporting `on` or `off (keyboard only)` from the mouse setting, and the theme signal from the same `COLORFGBG` signal the System theme reads. `src/diagnostics.rs` MUST NOT read the environment itself, and this feature MUST NOT add a terminal query or terminal probe.
- **FR-008**: When the terminal facts hold no theme preference, the view MUST show the line "theme signal: none (using dark)". When they hold one, the view MUST show `theme signal: light` or `theme signal: dark`.
- **FR-009**: A terminal capability that is absent or not checked MUST be shown with its own line (`unavailable`, `off (keyboard only)`, `none (using dark)`, or `not checked (…)`), never omitted.
- **FR-010**: The view MUST show `<state dir>/state.json` and `<state dir>/activity.log`, both built from the `StateLocation` that the store sink and the activity log use. The view MUST NOT check whether either file exists, so the activity log path is shown even when the file does not exist yet.
- **FR-011**: `Esc` or any key bound to Diagnostics MUST close the view. The main screen MUST return with the same selection, the same scroll offset, and the same fold state of every project as before the view opened. If the selected session was removed meanwhile, the existing list rules choose the selection.
- **FR-012**: While the view is open, only `Esc` and the Diagnostics keys (close), ↑/↓/`k`/`j` (one line), and PgUp/PgDn (one screen) MUST act, and `Ctrl+C` MUST still force-quit as in every screen. Every other key, including `q`, MUST do nothing. The bottom row MUST show `↑↓ Scroll  PgUp PgDn Page  <key> Back  Esc Back`, where `<key>` is the first key bound to Diagnostics (`i` by default).
- **FR-013**: The view MUST be read-only: opening, reading, and closing it MUST NOT create, change, stop, or delete any session, workspace, project, or file, MUST NOT write any activity log entry or saved state, and MUST offer no repair, install, restart, or edit action. Its only host calls are the `tmux -V` probe and the `liveness` listing.
- **FR-014**: The view MUST NOT show credentials, environment values, tool configuration contents, prompt text, agent output, or raw tmux or OS error text.
- **FR-015**: The view MUST gather its facts synchronously when `i` is pressed, once, with the existing host-call timeouts, and MUST NOT refresh them while open. With a host that answers at once, the view MUST be drawn in the same event-loop turn as the key press. A host fact whose call times out MUST be shown as `unknown (timed out)`.
- **FR-016**: A failure in gathering any one fact MUST NOT prevent the rest of the view from rendering, and MUST NOT crash the manager. A failed fact is shown as `unknown` with one fixed reason from this set: `not found on PATH`, `timed out`, `could not be run`, `exited with code N`, `exited abnormally`.
- **FR-017**: The view MUST stay usable at any terminal size the main screen supports: lines wrap at the screen width, every line is reachable by scrolling, and the close keys work. This MUST be verified at 80×24 and at 40×10.
- **FR-018**: The view MUST work on Linux and macOS and MUST NOT require network access.
- **FR-019**: The manager MUST keep running every session unaffected while the view is open, and MUST apply the existing polls, status changes, their activity log entries, saved-state writes, and the bell to sessions in the background, exactly as in the list, so the list is current when the view closes.

### Key Entities *(include if feature involves data)*

- **Diagnostics report**: A point-in-time snapshot gathered when the view opens. It holds one tool entry per supported agent tool, one session host entry, one terminal entry, and the file locations. It is never saved and is dropped when the view closes.
- **Tool entry**: The tool's display name, installed (with the resolved executable path) or missing (with the command name looked for), and the detection mode derived from the adapter's declared Idle capability (full or reduced).
- **Session host entry**: Available (with the tmux path) or unavailable with a fixed reason; and the session count: a number, `0 (no server running)`, or unknown with a fixed reason.
- **Terminal entry**: Color support (available, unavailable, or not checked), mouse reporting (on or off), and the theme signal (light, dark, or none, with the dark fallback shown). It comes from one injected terminal-facts source; the production source returns not checked, the mouse setting, and the terminal's theme signal.
- **File locations**: `<state dir>/state.json` and `<state dir>/activity.log`, from the launch `StateLocation`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A developer can learn, from one screen and without leaving the manager, whether each supported agent tool is installed and in which detection mode, in under 5 seconds from pressing the key that opens the view.
- **SC-002**: In 100% of tested combinations of tool presence (each of two tools present or absent) and adapter mode (full or reduced), the view's reported state matches the actual state.
- **SC-003**: In 100% of tested open-and-close sequences, the list returns with the same session selected, the same scroll offset, and the same fold state, and no session, workspace, project, saved state, or activity log changes.
- **SC-004**: With a fake host that answers at once, the view is drawn in the same event-loop turn as the `i` key press (within the 100 ms key-feedback budget). With a fake host whose calls time out, the view is drawn after the host-call timeouts with each host fact shown as `unknown (timed out)` and every other section complete.
- **SC-005**: Across all tested runs with credential-like values in the environment and recognizable marker text in session output, 0 of those values or markers appear in the rendered view.
- **SC-006**: The two file locations shown by the view are identical to the locations the manager reads and writes in 100% of tested configurations, including when the log file does not yet exist.
- **SC-007**: When the terminal exposes no theme preference, 100% of renders show the exact line "theme signal: none (using dark)".

## Assumptions

- The tool names, the full and reduced detection modes, the `oxherd` session namespace, the saved state location, and the activity log location already exist from earlier features (sessions, Antigravity support, state recovery, activity log). This feature reports them; it does not change how they are chosen. It depends on the activity log feature (005-observability/001) for the log's location.
- The view is a screen of the manager's own interface, reached from the main screen. A separate command-line report is out of scope, although the observability requirement allows "a view or a command"; the view is the form this feature delivers.
- The facts are gathered once, when the view opens. They are not refreshed while it is open. Reopening the view re-gathers them. A refresh key is out of scope.
- "Detection mode" is the adapter's configured status-detection mode, the same value that governs how that tool's session status is classified. It is shown for a missing tool too, as the mode the adapter would use.
- The theme signal follows the "follow system" theme rule: where no preference is known, the manager behaves as dark (assumption A-6 of the product specification), and the view says so in the wording given in FR-008. The manager does not detect color support, so that line says not checked. The mouse line follows the mouse setting, and the theme line follows the signal the System theme uses.
- The open key is the Diagnostics action, `i` by default, and the close keys are `Esc` and the Diagnostics keys (see the 2026-12-17 amendment). `?` is the help overlay's key.
- No repair, install, restart, or configuration action is offered (the scope boundary of the source specification). The view only reports.
- Paths are shown as the manager uses them, without redaction. They are the user's own paths on the user's own machine and carry no credential.
- Verification uses fake tool executables, a private throwaway session host, injected terminal capabilities, and an in-memory rendering backend, as the constitution requires. No real agent tool, terminal, or credential is needed.
