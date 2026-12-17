# Feature Specification: Help Overlay

**Feature Branch**: `feature/017-help-overlay`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/004-personalization/004-help-overlay.md (id 004, help-overlay). Use SPECIFY_FEATURE_DIRECTORY=specs/017-help-overlay. Use GIT_BRANCH_NAME=feature/017-help-overlay — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

- Q: Where does the Help key act? → A (source: 016 FR-012 "an action key acts only on the main list"; 016 A-5 and its edge case "Help is bindable but has no effect yet"; FR-10.4): The current Help key (default `?`) opens the overlay from the main list in every browse state: empty list, project header, session row (running, exited), and unassigned session row. In a form, a text entry, a confirmation, the Quick prompt input, Settings, the key-bindings section, a final-output view, or while attached, the Help key does what it did before this feature (nothing, or ordinary typed text). The overlay itself is opened from the main list only.
- Q: Which actions are listed, in which groups and order? → A (source: source file "grouped by scope (list, project header, session, attached session)"; 03-functional-requirements "Default actions" table; 016 FR-001 action order; `open_rename` acts on a project header only; default): All fifteen actions, each once, in four groups with these headings and in this order. **List**: Move up, Move down, Add project, Jump to next Waiting, Settings, Help, Quit. **Project header**: Fold, Rename, New session, Quick prompt. **Session**: Attach, Stop, Delete. **Attached session**: Detach. The row names are the names of the key-bindings section (016 FR-001). New session, Quick prompt, and Delete also act on the other kind of row; the description says so, and the action stays in the group of its main use.
- Q: What does one entry look like, and what are the descriptions? → A (source: source file "all actions with their current bindings … with a one-line description each"; 016 key-naming rules; default): An entry shows the current key or keys, the action name, and the description. A key is written as in 016 (`x`, `Ctrl+]`, `Alt+x`, `F5`, `Up`); an action with two keys shows both separated by " / " (for example `Up / k`). The descriptions are: Move up "Select the row above"; Move down "Select the row below"; Add project "Add a project from a directory"; Jump to next Waiting "Select the next session that is waiting for you"; Settings "Open Settings"; Help "Show or hide this help"; Fold "Fold or unfold the selected project"; Rename "Rename the selected project"; New session "Start a session in the selected project (or its project, from a session row)"; Quick prompt "Start a session with a prompt, or send a prompt to the selected session"; Quit "Quit the manager; sessions keep running"; Attach "Attach to the selected session"; Stop "Stop the selected session (asks first)"; Delete "Delete the selected session, or remove an empty project (asks first)"; Detach "Leave the attached session and return to the list". An entry that is wider than the overlay continues on the next line; it is never cut off.
- Q: What is the macOS note, and where does it appear? → A (source: EC-6.6 "the help overlay notes that some modifier keys need terminal configuration on macOS"; default): One note line, shown at the end of the overlay after the last group, on every platform (the text is the same on Linux and macOS): "On macOS, some modifier keys (for example Option as Alt) need terminal configuration before they reach oxherd." It is part of the scrollable content, so it is reachable at 80×24.
- Q: Which keys act while the overlay is open? → A (source: source file "closes with the Help key or Escape", "nothing happens except closing keys and scrolling"; 014 and 016 precedent of fixed keys in overlays; conservative default): Closing keys: the current Help key and `Esc`. Scrolling keys, fixed and not remappable: `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`. Every other key does nothing and shows no message; this includes every other action key (and the current Move up and Move down keys when they are not `Up` or `Down`). `Ctrl+C` keeps its existing fixed behavior as the force-quit of the main screen (it is not an action key). Mouse input does nothing while the overlay is open (as in Settings, 015 FR-006).
- Q: What does the overlay show for its own key summary? → A (source: 014 and 016 key-summary form; default): The always-visible key summary line shows `↑↓ Scroll  <Help key>/Esc Close`, with the current Help key written as in 016 (default `?/Esc Close`).
- Q: What is the position of the list while the overlay is open and after it closes? → A (source: source file "returns focus to the same selection"; default): Opening and closing do not change the selected row, folded projects, or the list's scroll position. Closing returns to the same browse state. The overlay starts scrolled to the top each time it opens. The list underneath keeps updating while the overlay is open: statuses refresh, a Waiting change rings the bell as the setting allows, and a selected session that goes away is handled as it is on the list (the selection moves exactly as it would without the overlay).
- Q: Does the main screen's hint line advertise Help, and where? → A (source: 016 A-5 "until the help overlay slice, … the hint line does not advertise it"; persona "Occasional use: the main screen always shows the key hints"; NFR-5.5 "Primary key hints are always on screen"; measured widths of the existing hint lines in `src/ui/keys.rs`; assumed default, revised in clarify): Yes, from this slice. Every browse-state hint line starts with `<Help key> Help` followed by two spaces, then the existing line unchanged (with defaults: `? Help  a Add project  s Settings  q Quit` on the empty list; `? Help  w Next waiting  …` when the Waiting hint is shown). Help goes first, not before Quit, because the hint line is clipped at the terminal width and the project-header (103 cells), running-session (100), and Waiting-variant (119) lines are already wider than 80 columns, and the exited-session line (76) becomes 84 with Help: before Quit, the Help hint would be off screen at 80×24 on those rows, which defeats its purpose. First, it is visible at 80×24 in every browse state, and the overlay lists every other key, Quit included. The label is "Help" and the key is the current Help key. Hint lines of forms, confirmations, Settings, and final-output views do not change.
- Q: Does the overlay change anything that is saved? → A (source: FR-9.7 scope; Constitution III and VI): No. The overlay reads the bindings in force and writes nothing: no saved-state change, no version change, no setting. Bindings cannot change while it is open, so it never shows a stale key.
- Q: How is the overlay laid out on the screen? → A (source: source file "an overlay above the list", "readable at 80 columns by 24 rows"; 014 precedent of the key summary on the last row; assumed default): The overlay covers the whole list area (every row above the notices and the key summary line) with a bordered box whose top border carries the title "Help". The list is not visible behind it. Inside the border, at 80×24 the content has 78 columns and 21 rows. The content is, in order: for each group, the group heading on its own line followed by its entries, with one empty line between groups; then one empty line and the macOS note. Each entry has three aligned columns separated by two spaces: the key text (column as wide as the widest key text shown), the action name (column as wide as the widest name, "Jump to next Waiting"), and the description. A description that does not fit wraps at word boundaries, and its continuation lines start at the description column. The note wraps at word boundaries across the full content width. Headings and keys use existing paint roles of the theme only; the overlay adds no theme color and no setting. There is no scroll bar; the key summary names the scroll keys.
- Q: How far does each scrolling key move? → A (source: none; assumed default, the common pager convention): `Up` and `Down` move the content one line; `PageUp` and `PageDown` move it by the number of visible content rows; `Home` shows the first line at the top; `End` shows the last line at the bottom. The content never scrolls past its end: the largest scroll position shows the last line on the bottom row. When the content fits, the only position is the top and every scroll key does nothing. On resize, the same content line stays at the top, clamped to the largest scroll position of the new size.
- Q: What wins when the Help key is also a scrolling key? → A (source: 016 FR-003 lets a main-list action take `Up`, `Down`, `PageUp`, `PageDown`, `Home`, or `End` once Move up or Move down no longer holds it; assumed default, "the key that opened it closes it"): The Help key wins: if the current Help key is one of the six scrolling keys, pressing it closes the overlay and does not scroll. The other five scrolling keys keep scrolling.
- Q: What happens to notices (messages shown above the key summary) around the overlay? → A (source: existing `handle_key` rule "`Ctrl+C` quits from every mode; any other press first removes the notices that go on the next key"; FR-018 of 016 "behavior … stays as before"; assumed default): The existing rule is kept unchanged. The Help key press that opens the overlay removes those notices, as every browse key press does. While the overlay is open, a key press (other than `Ctrl+C`) also removes them, as in every mode; the overlay itself adds no message. Notices raised by background events while the overlay is open are drawn in the notice rows above the key summary, as on the list, and the overlay shrinks by those rows.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See every action and its key in one place (Priority: P1)

A developer returns after days away and cannot remember the keys. They press `?` on the list. An overlay opens above the list. It shows four groups (List, Project header, Session, Attached session), each action with its key and a one-line description, and a note about macOS modifier keys. They find the key they need, press `?` again, and are back at the list with the same session selected.

**Why this priority**: This is the whole feature (FR-10.4) and the occasional-use persona's need: understand the screen without re-learning keys and without leaving it.

**Independent Test**: With an in-memory terminal and the default bindings, open the main list with a session selected, feed the Help key, and assert the rendered overlay holds all fifteen actions in the four groups with their keys and descriptions, plus the macOS note. Feed the Help key again and assert the list and the selection are as before. No terminal or person is needed.

**Acceptance Scenarios**:

1. **Given** the main list in any browse state, **When** the user presses the Help key, **Then** an overlay opens above the list showing all fifteen actions, once each, grouped under List, Project header, Session, and Attached session, each with its current key and a one-line description.
2. **Given** the overlay is open, **When** the user presses the Help key or `Esc`, **Then** the overlay closes and the list is shown again.
3. **Given** a session is selected, **When** the user opens and closes the overlay, **Then** the same session is still selected, and projects are still folded or unfolded as they were.
4. **Given** the overlay is open, **When** the user reads it to its end, **Then** it ends with the note that some modifier keys need terminal configuration on macOS.
5. **Given** the overlay is open, **When** a session changes status in the background, **Then** the list underneath is updated, so it is right when the overlay closes, and the bell rings as its setting allows.
6. **Given** a first run, **When** the user opens the overlay, **Then** every action shows its default key, and the text is the same on Linux and macOS.

---

### User Story 2 - The overlay shows the keys the user actually has (Priority: P1)

A developer who moved Attach from `Enter` to `a` and Detach to `Ctrl+\` opens the overlay. Attach shows `a` and Detach shows `Ctrl+\`. They remapped Help itself to `H`; the overlay lists Help as `H`, and `H` closes it.

**Why this priority**: A help screen that names keys the user no longer has is worse than none; the value of the overlay depends on it reflecting the bindings in force (016 FR-010, SC-009).

**Independent Test**: Remap several actions, Help and Detach included, open the overlay, and assert each entry shows the new key and not the default key.

**Acceptance Scenarios**:

1. **Given** Attach was remapped to a new key, **When** the user opens the overlay, **Then** the Attach entry shows the new key and not the former one.
2. **Given** Detach was remapped, **When** the user opens the overlay, **Then** the Detach entry in the "Attached session" group shows the new Detach key.
3. **Given** Help was remapped, **When** the user opens the overlay with the new Help key, **Then** it opens; and the old Help key does nothing on the list.
4. **Given** Help was remapped, **When** the overlay is open, **Then** the new Help key closes it, and the key summary line and the Help entry name the new key.
5. **Given** Move up has two keys by default, **When** the overlay is open, **Then** its entry shows both (`Up / k`); after a remap it shows only the key the user chose.
6. **Given** the user changed bindings and returned to the list, **When** the user opens the overlay, **Then** the entries show the bindings in force, with no restart.

---

### User Story 3 - Read it on a small terminal (Priority: P2)

A developer works in an 80×24 terminal. The overlay does not fit in 24 rows. They scroll with `Down` and `PageDown` and reach every entry, group heading, and the macOS note; `Home` and `End` jump to the start and the end. Nothing is cut off at 80 columns.

**Why this priority**: The list is required to stay usable at 80×24 (NFR-5.4) and the help is most needed by the user with the least room, but the overlay is useful at larger sizes without it.

**Independent Test**: Render the overlay at 80×24 in the in-memory terminal, scroll in steps, and assert that the union of the rows seen contains every entry, heading, and the note in full, and that scrolling stops at both ends.

**Acceptance Scenarios**:

1. **Given** the terminal is 80×24, **When** the user scrolls the overlay from top to end, **Then** every group heading, every one of the fifteen entries (key, name, and full description), and the macOS note have been shown completely.
2. **Given** the overlay is at its top or at its end, **When** the user scrolls further in that direction, **Then** nothing changes and no error is shown.
3. **Given** the overlay is open, **When** the terminal is resized, **Then** the overlay is redrawn for the new size and stays open, still at (or as near as the new size allows to) the same place in its content.
4. **Given** the terminal is larger than the content, **When** the overlay opens, **Then** all of it is visible, and scrolling keys do nothing.
5. **Given** the terminal is smaller than 80×24, **When** the overlay opens, **Then** it still draws, can be scrolled and closed, and does not crash.

---

### User Story 4 - The overlay is inert (Priority: P2)

A developer opens the overlay with a running session selected and, out of habit, presses `X`, `S`, `Enter`, `q`, and `n`. Nothing happens: no confirmation, no form, no attach, no quit. Only closing and scrolling keys do anything.

**Why this priority**: The overlay sits above a list whose keys are destructive (Stop, Delete) or leave the screen (Attach, Quit); an overlay that lets them through would be dangerous.

**Independent Test**: With the overlay open over a running session, feed every action key and assert the mode, the selection, the sessions, and the saved state are unchanged, and no message appears.

**Acceptance Scenarios**:

1. **Given** the overlay is open, **When** the user presses any of the fourteen action keys other than Help, **Then** nothing happens: no form, confirmation, attach, session change, or message, and the overlay stays open.
2. **Given** the overlay is open, **When** the user presses a key bound to no action, a character key, or `Tab`, **Then** nothing happens.
3. **Given** the overlay is open, **When** the user presses the mouse (click, double-click, or wheel), **Then** nothing happens.
4. **Given** the overlay is open, **When** the user presses `Ctrl+C`, **Then** it does what it did before this feature on the main screen (it quits the manager; sessions keep running).
5. **Given** the user has closed the overlay, **When** the user presses an action key, **Then** the action runs as before.

---

### Edge Cases

- The Help key is pressed while a form, a confirmation, a text entry, the Quick prompt input, Settings, the key-bindings section, a final-output view, or an attached session is shown: the overlay does not open; the key does what it did before.
- The Help key is pressed on an empty list (no project): the overlay opens; all fifteen actions are listed (actions that do not apply to the selection are still listed, because the overlay documents the keys, not the current choices).
- The Help key is held down or repeats: only the first press counts; a key-up or repeat does not close the overlay again at once.
- A session changes status, appears, or goes away while the overlay is open: the list underneath follows, the overlay is unaffected, and the selection after closing is the selection the list holds at that time.
- The terminal is resized while the overlay is open: the overlay redraws and stays open; scroll position is kept within the new bounds.
- Two actions show the same text key (Detach may share a key with a main-list action): both entries show their key; the overlay does not hide either.
- A binding has a long key text (for example `Alt+x`, `F12`, or two keys `Up / k`): the entry stays readable; the description wraps rather than being cut.
- The saved bindings were unreadable and defaults were loaded: the overlay shows the defaults, which are the bindings in force.
- Mouse support is off or on: the overlay behaves the same.
- Opening the overlay many times in a row leaves no residue: each open starts at the top, with no memory of the last scroll position.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The current Help key (default `?`) MUST open a help overlay above the main list in every browse state of the main screen (empty list, project header, running, exited, and unassigned session rows). In a form, a text entry, a confirmation, the Quick prompt input, Settings, the key-bindings section, a final-output view, and while attached, the Help key MUST do what it did before this feature. The overlay MUST NOT open from any of those states.
- **FR-002**: The overlay MUST list all fifteen actions, each once, in four groups with these headings and in this order: **List** (Move up, Move down, Add project, Jump to next Waiting, Settings, Help, Quit); **Project header** (Fold, Rename, New session, Quick prompt); **Session** (Attach, Stop, Delete); **Attached session** (Detach). Every action MUST be listed whatever row is selected.
- **FR-003**: Each entry MUST show the action's current key or keys, the action name (the row name of the key-bindings section), and a one-line description from the Clarifications. An action with two keys MUST show both, separated by " / ". Keys MUST be written as in the key-naming rules of 016, identically on Linux and macOS. An entry wider than the overlay MUST continue on the next line and MUST NOT be cut off.
- **FR-004**: The overlay MUST show the bindings in force at the time it opens, including every remapped key, Help and Detach included, and MUST NOT show a key that is no longer bound. With default bindings every entry MUST show its default key (016 FR-009).
- **FR-005**: The overlay MUST end with a note that some modifier keys need terminal configuration on macOS. The text is "On macOS, some modifier keys (for example Option as Alt) need terminal configuration before they reach oxherd." It MUST be shown on every platform, as part of the scrollable content (EC-6.6).
- **FR-006**: The overlay MUST close with the current Help key or `Esc`, and closing MUST return to the same browse state with the same selected row, the same folded and unfolded projects, and the same list scroll position as before it opened.
- **FR-007**: While the overlay is open, no key MUST have an effect except: closing keys (FR-006), scrolling keys (`Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`; fixed and not remappable), and `Ctrl+C` (kept as before). When the current Help key is also one of the scrolling keys, that key MUST close the overlay and MUST NOT scroll. Every other key, including every other action key (Stop, Delete, Attach, Quit, New session, and the rest), a character key, `Tab`, and a modifier key alone, MUST do nothing and MUST NOT show a message. Mouse input MUST do nothing. The existing rule that a key press other than `Ctrl+C` removes the notices that go on the next key MUST stay as it is, in the overlay and for the Help press that opens it. No session, project, workspace, setting, or saved state is changed by anything the user does in the overlay.
- **FR-008**: The overlay MUST be readable at 80 columns by 24 rows, MUST scroll when its content does not fit, and every group heading, every entry in full, and the macOS note MUST be reachable by scrolling. Scrolling MUST stop at the first and last line without error. `Home` MUST go to the top and `End` to the end. `Up` and `Down` MUST move the content by one line and `PageUp` and `PageDown` by the number of visible content rows; the content MUST NOT scroll past the position that shows its last line on the bottom row. At a size larger than its content, all of it MUST show and scrolling MUST do nothing. At a size smaller than 80×24 it MUST still draw, scroll, and close, and MUST NOT panic.
- **FR-009**: The overlay MUST show a key summary line, in the place of the main screen's hint line, of the form `↑↓ Scroll  <Help key>/Esc Close`, using the current Help key.
- **FR-010**: The overlay MUST start at its top each time it opens. A resize while it is open MUST redraw it for the new size, keep it open, and keep the same content line at the top, clamped to the largest scroll position of the new size.
- **FR-011**: While the overlay is open, sessions MUST keep being observed and the list underneath MUST keep updating: statuses refresh, and the bell sounds as its setting allows. The overlay MUST NOT create, stop, change, or delete any session, project, or workspace, and MUST NOT delay any of them.
- **FR-012**: Every browse-state hint line of the main screen MUST start with `<Help key> Help` and two spaces, with the current Help key, followed by the existing line unchanged (defaults: the empty-list line reads `? Help  a Add project  s Settings  q Quit`; the project-header line reads `? Help  a Add project  n New session  …  s Settings  q Quit`; with the Waiting hint shown it reads `? Help  w Next waiting  …`). At 80 columns the Help hint MUST be visible in every browse state. All other hint lines, and every other existing text, MUST stay as before; texts that name a remappable key MUST keep following the bindings (016 FR-010).
- **FR-013**: The overlay MUST be operable from the keyboard alone, MUST show the key summary of the keys it accepts, and MUST open within 100 ms of the key press (key feedback budget).
- **FR-014**: This slice MUST NOT add searchable help, a tutorial, filtering, any link or text that points to external documentation, editing of bindings from the overlay, any new saved state, or any network, telemetry, or external-tool access (Constitution VI). Behavior of every feature not named above MUST stay as before.

### Key Entities *(include if feature involves data)*

- **Help entry**: one action as shown in the overlay: its current key or keys, its name, and its one-line description. There are fifteen, one per action of the key-bindings section. The keys come from the binding set in force; names and descriptions are fixed text.
- **Help group**: one of the four scopes (List, Project header, Session, Attached session) with its heading and the entries it holds, in the fixed order of FR-002.
- **Overlay view**: the short-lived state in which the overlay is shown. It holds only the current scroll position (the index of the content line at the top), is kept only in memory, and is not saved. It is drawn as a bordered box titled "Help" over the whole list area (Clarifications).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From the main list, the user sees all fifteen actions with their current keys after one key press, and returns to the list with one more press; the overlay appears within 100 ms of the key press.
- **SC-002**: In 100% of opens, the key shown for every action equals the key that triggers it on the list (or, for Detach, while attached) with the bindings in force; a remapped action never shows its former key.
- **SC-003**: In 100% of open-and-close sequences, the selected row, folded projects, and list scroll position are the same afterwards as before.
- **SC-004**: At 80×24, 100% of the group headings, entries (in full), and the macOS note are reachable by scrolling; no content is cut off.
- **SC-005**: While the overlay is open, 100% of key presses other than closing, scrolling, and `Ctrl+C` leave the screen's mode, sessions, projects, and saved state unchanged, and show no message.
- **SC-006**: With default bindings, the entries' keys are the same on Linux and macOS (one table, no platform branch), and the only platform-related content is the macOS note, shown on both.
- **SC-007**: Interactive use with 10 sessions stays within the existing budgets (key feedback within 100 ms; status change visible within 2 s; attach and detach within 500 ms) with the overlay closed or open.
- **SC-008**: At 80 columns and wider, the main screen's hint line in every browse state shows the current Help key as its first item, so a returning user can find the overlay without documentation.

## Assumptions

- **A-1**: Source: the breakdown file names four scopes (list, project header, session, attached session) but not which action sits in which group. Each action is listed once, in the group of its main use (Clarifications); New session, Quick prompt, and Delete also act on other rows, which their descriptions say.
- **A-2**: The scrolling keys (`Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`) are fixed. The remappable Move up and Move down keys are not used to scroll, because the user could have bound them to an action key and an overlay whose keys change would contradict "nothing happens except closing keys and scrolling" for the keys it lists.
- **A-3**: Mouse input does nothing in the overlay, following Settings (015 FR-006). Wheel scrolling of the overlay is left to a later slice; the keyboard covers FR-10.1.
- **A-4**: `Ctrl+C` stays the force-quit of the main screen (016 A-7); the overlay is on the main screen, so it is kept as before. This is a conservative default; the source says only that action keys do nothing.
- **A-5**: The macOS note text and the one-line descriptions are chosen here; the source gives none. Tests assert these texts.
- **A-6**: Adding `<Help key> Help` to every browse hint line (FR-012) is a change beyond the source file. It is included because 016 A-5 left the hint line without Help until this slice, the occasional-use persona needs to find the overlay, and NFR-5.5 keeps primary key hints on screen. It goes first, not before Quit as Settings did in 014, because the hint line is clipped at the terminal width and three browse lines are wider than 80 columns; first is the only place visible at 80×24 in every browse state. Lines that already exceed the width lose 8 more cells at their end (the exited-session line, 84 cells with Help, now clips `q Quit` at 80 columns); the overlay lists Quit. The existing hint-line tests are updated together with it.
- **A-7**: Opening, scrolling, and closing the overlay are not recorded anywhere (Constitution VI); there is no saved state, and the saved-state format version stays as it is.
- **A-8**: Tests use a scripted event source, an in-memory terminal, and the fake agent; no real terminal, person, or real agent tool is needed (Constitution I and II). The 80×24 check is a snapshot of the in-memory terminal.
- **A-9**: Out of autonomous scope (operator): a check on a physical macOS terminal and on real terminal emulators to see which modifier keys they deliver. The platform-neutral logic is covered by unit tests, and the macOS CI runner builds the code (Constitution VII).
- **A-10**: The overlay layout (bordered box over the list area, three aligned columns, word wrapping to the description column, no scroll bar) and the scroll step sizes are assumed defaults chosen here (Clarifications); they are pinned by snapshot tests of the in-memory terminal at 80×24 and at a larger and a smaller size.
