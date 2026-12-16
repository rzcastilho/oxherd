# Feature Specification: Remappable Key Bindings

**Feature Branch**: `feature/016-key-bindings`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/004-personalization/003-key-bindings.md (id 003, key-bindings). Use SPECIFY_FEATURE_DIRECTORY=specs/016-key-bindings. Use GIT_BRANCH_NAME=feature/016-key-bindings — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

- Q: Where is the key-bindings section in Settings, and how is it laid out? → A (source: J-7 step 2 "theme, mouse, bell, default tool, default isolation, session limit, key bindings"; 014 FR-018 and 015 precedent; default): Settings gains a seventh item, "Key bindings", placed last, after "Session limit". Its value column is empty. Enter or Space on it opens the section; Esc in the section returns to Settings with "Key bindings" selected. The section lists one row per action in this order, with these names: Move up, Move down, Fold, Add project, Rename, New session, Quick prompt, Attach, Jump to next Waiting, Stop, Delete, Settings, Help, Quit, Detach, then a last row "Reset to defaults". Each action row shows the name and its current key; an action with two keys shows both, separated by " / " (for example "Up / k"). The selection starts on "Move up" and stops at the first and last rows, as in Settings. These row names are the names that every message of this feature uses (for example "used by Delete").
- Q: Which keys does the section itself use, and what does its key summary show? → A (source: 014 Settings summary form; FR-015; default): Outside a capture: `Up`/`Down` select, Enter or Space starts a capture on an action row or runs "Reset to defaults" on that row, Backspace or Delete is a clear attempt (always refused, FR-007), Esc returns to Settings. Every other key does nothing. The key summary is `↑↓ Select  Enter/Space Change  Esc Back`. During a capture the selected row's key column shows `press a key…` and the key summary is `Press the new key  Esc Cancel`. These keys are fixed (FR-001).
- Q: How is a key written on screen and in messages? → A (source: existing `KeyChord::describe` and `DETACH_LABEL` in `src/ui/keys.rs`; default): A character key is the character itself (`x`, `X`, `?`, `]`). Named keys are `Enter`, `Tab`, `Space`, `Backspace`, `Del`, `Esc`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown`, `Insert`, and `F1`…`F12`. Modifiers come first in the order `Ctrl+`, `Alt+`, `Shift+` (for example `Ctrl+]`, `Alt+x`, `Shift+Up`). `Shift+` is never written before a character key, because the character already shows it. The text is the same on Linux and macOS.
- Q: Which key presses count as the same key (FR-017)? → A (source: existing `is_detach` and the `shifted` default entries in `src/ui/keys.rs`; default): One identity rule is used for capture, the conflict check, matching on the main list, and Detach. (a) On a character key, Shift is ignored: `X` with or without Shift is `X`, `?` with or without Shift is `?`; `x` and `X` stay two keys. (b) `Ctrl+]` and its legacy form `Ctrl+5` (byte 0x1D) are one key, `Ctrl+]`. (c) The legacy control codes that terminals send for named keys are those keys: `Ctrl+M` is `Enter`, `Ctrl+I` is `Tab`, `Ctrl+H` is `Backspace`, `Ctrl+[` is `Esc` (so it cancels a capture). (d) `Ctrl+<letter>` ignores Shift and letter case (`Ctrl+a`, `Ctrl+A`, and `Ctrl+Shift+a` are one key, written `Ctrl+a`), because legacy terminals cannot tell them apart. Key releases and repeats never count.
- Q: Which keys may a main-list action take? → A (source: FR-003, FR-005; default): Any single key press, with or without modifiers, except Esc (cancels the capture), `Ctrl+C` (refused as reserved), and a modifier key pressed alone (ignored, the capture continues). Enter, Tab, Space, Backspace, Del, arrows, function keys, and Ctrl or Alt combinations are all allowed, subject to the conflict check.
- Q: Which keys may Detach take (FR-004, A-6)? → A (source: FR-2.6 "every key except Detach reaches the agent"; A-6; tmux key naming; conservative default per Constitution I): Detach MUST be a key with Ctrl or Alt held (for example `Ctrl+\`, `Ctrl+]`, `Alt+d`), or a function key `F1`…`F12`. Every other key is refused: a character key with or without Shift (including Space), Enter, Tab, Backspace, Del, Esc, arrows, Home, End, PageUp, PageDown, Insert, and their legacy Ctrl forms (rule (c) above). `Ctrl+C` is refused as reserved (FR-005). A key that the session host cannot bind is refused the same way. The refusal message says that the agent needs that key and lists what Detach can be.
- Q: What exact text do the messages of this feature carry? → A (source: Error message standard in 08-edge-cases "what failed, what was left unchanged, next action"; NFR-5.6; default): Messages appear in the same message line, and go away on the same next key press, as the existing Settings messages (014). Each names the action, the refused key or the reason, the key that stays, and what to do next. The required phrases are: conflict "`<key>` is used by `<Action>`. `<Selected>` keeps `<old key>`. Choose another key, or give `<Action>` a different key first."; timeout "No key arrived within 5 seconds. Your terminal may not send that key; some modifier combinations are kept by the macOS terminal or system. `<Action>` keeps `<old key>`. Press Enter to try again, or choose a different key."; `Ctrl+C` "Ctrl+C is reserved: it always quits the manager from the main screen. `<Action>` keeps `<old key>`. Press Enter to choose another key."; clear attempt "`<Action>` must always have a key. It keeps `<old key>`; press Enter on it and then another key to replace it."; Detach text key "`<key>` is a key the agent needs, so it cannot be Detach. Choose a Ctrl or Alt combination or a function key F1–F12. Detach keeps `<old key>`."; save failure: the same form as the existing Settings save-failure message, naming key bindings, saying the previous bindings stay in force, and what to do next. Tests assert these phrases. Escape (cancel) and binding the key an action already has show no message.
- Q: Does "Reset to defaults" ask for confirmation? → A (source: FR-9.7 and J-7 step 3 "each change applies immediately"; FR-10.3 requires confirmation only for Stop and Delete): No. Enter or Space on "Reset to defaults" applies and saves the defaults at once, with no confirmation and no message on success.
- Q: How does the hint line write Move up and Move down, which it shows as one `↑↓ Select` pair? → A (source: current `summary_for`; SC-004 and SC-008 "hint line equals the first-run hint line"; default): While Move up and Move down both hold exactly their default keys, the pair stays `↑↓ Select`. Otherwise it is `<first key of Move up>/<first key of Move down> Select` (for example `i/Down Select`). The hint line keeps its existing labels: project rows show the Delete key as "Remove", session rows as "Delete"; only the key changes.
- Q: The Delete key already acts in the "final output no longer available" view (`Mode::FinalOutput` reads the bindings). Does FR-012 ("act only on the main list") remove that? → A (source: existing code `src/ui/mod.rs` FinalOutput handling and its message "Press X to delete it"; FR-018 "behavior of every feature not named above stays as before"): No. The current Delete key keeps acting in that view, and its message and key summary name the current Delete key. The current Detach key leaves both final-output views. When Delete and Detach share a key, that key leaves the view (Detach wins; leaving is the non-destructive choice).
- Q: Which existing texts name a remappable key and must follow the bindings (FR-010, SC-009)? → A (source: grep of `src/` for texts that name keys): at least the hint lines of every browse state, the session-limit refusal ("press s"), the no-tool message ("press n again"), the exited, ended, and could-not-delete session messages ("press X"), the two final-output messages and their key summaries (Delete and Detach keys), and the session host's status line shown while attached ("Ctrl+] Detach"). Texts of forms, text entries, confirmations, and Settings that name their fixed keys (Enter, Esc, `y`, Tab) stay as they are.
- Q: When does a new Detach key reach sessions that already exist? → A (source: FR-011; Constitution III): Before the next attach to any session, the session host's detach binding and the status line text of that session name the new key. Sessions keep running; nothing is restarted. No session is touched while the user is in Settings (FR-016) beyond what this requires at attach time.
- Q: How are bindings saved? → A (source: A-9; 015 precedent for the version step; Constitution III): The saved `settings` record gains a key-bindings field that holds every one of the fifteen actions and its key list. The format advances from version 10 to version 11. A version-11 file requires the field with all fifteen actions; a missing action, an unknown action or key name, an empty key list, a key on two main-list actions, or a Detach key outside the allowed set makes the file unreadable under the existing rule. Files of version 1 to 10 load with the defaults and are not rewritten before the first change. A version-11 file read by an older oxherd is a newer file and is left untouched. Every write holds the full set, defaults included.
- Q: Does `Ctrl+C` quit while the key-bindings section is open? → A (source: existing A-ST3 in `handle_key`: no key of Settings quits the manager): No. Outside a capture it does nothing, as in the rest of Settings. During a capture it is refused with the reserved message and the capture ends.
- Q: May the user clear a binding other than Quit or Detach? → A (source: A-8; Constitution I conservative option): No. Every clear attempt is refused with the same "must always have a key" message (see the message clarification). Allowing unbound actions is left to a later slice.
- Q: Do mouse events act in the key-bindings section? → A (source: 015 FR-006 "mouse input does nothing in Settings"): No. Clicks and the wheel do nothing there, and during a capture they are ignored without ending it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Move an action to another key and use it at once (Priority: P1)

A developer whose keyboard layout makes `S` awkward opens Settings, goes to the key bindings, selects "Stop", and presses `x`. The binding shows `x` at once. They close Settings and the always-visible key hint line shows `x Stop`; pressing `x` on a running session starts the Stop confirmation, and `S` does nothing. They quit and start the manager again: `x` is still Stop.

**Why this priority**: Remapping is the whole feature (FR-9.6). Without it nothing else here has a purpose.

**Independent Test**: With an in-memory terminal and a temporary state file, open the key bindings, feed "select Stop, press `x`", and assert the row, the hint line, the action taken by a later `x` and `S`, and the saved file. Start a new manager on the same file and assert `x` is still Stop. No terminal or person is needed.

**Acceptance Scenarios**:

1. **Given** the key bindings are shown, **When** the user selects an action and presses a free key, **Then** the action shows that key at once, the binding is saved, and the old key no longer triggers the action.
2. **Given** an action was remapped, **When** the user closes Settings, **Then** the key hint line shows the new key for that action wherever it showed the old one.
3. **Given** an action was remapped, **When** the user presses the new key on the main list in a state where the action applies, **Then** the action runs exactly as it did with the old key.
4. **Given** an action was remapped, **When** the manager is quit and started again, **Then** the action still has the new key.
5. **Given** the user presses, as the new key of an action, the key that action already has, **When** the capture ends, **Then** nothing changes and no error is shown.
6. **Given** the save of the new binding fails, **When** the user presses the new key, **Then** the old binding stays in force and on screen, and a message says what failed, that nothing was changed, and what to do next.

---

### User Story 2 - Unusable keys are refused, with a reason (Priority: P1)

A developer tries to bind Stop to the key that Delete already uses. The manager refuses and says "used by Delete"; Stop keeps its key. They try to clear the Detach binding: the manager refuses, because Detach must always have a key. They press a modifier combination that their macOS terminal swallows: nothing arrives, the capture times out with an explanation, and the old binding stays.

**Why this priority**: A remapping feature that allows two actions on one key, or a manager with no way to quit or leave a session, would make the tool worse than the fixed keys. These refusals are what make remapping safe.

**Independent Test**: With an in-memory terminal and a scripted clock, feed each case and assert the message text, that the binding is unchanged, and that the saved file is unchanged. Advance the injected clock past the capture limit with no key and assert the timeout explanation and the old binding.

**Acceptance Scenarios**:

1. **Given** Delete has key `X`, **When** the user binds Stop to `X`, **Then** the manager rejects it with a message that says "used by Delete", Stop keeps its key, and nothing is saved.
2. **Given** an action is selected for capture, **When** the user presses no key within the capture limit, **Then** the capture ends with a message that says no key arrived, that the terminal may not deliver that key (for example a modifier combination that macOS keeps for itself), that the old binding stays, and that the user can press Enter to try again or choose a different key; the binding is unchanged.
3. **Given** the Detach binding, **When** the user tries to clear it (Backspace or Delete on its row), **Then** the manager refuses and says that Detach must always have a key.
4. **Given** the Quit binding, **When** the user tries to clear it, **Then** the manager refuses and says that Quit must always have a key.
5. **Given** any other action, **When** the user tries to clear it, **Then** the manager refuses and says that it must always have a key and that pressing another key replaces it; the binding is unchanged.
6. **Given** Quit or Detach, **When** the user binds it to a different free key, **Then** the change is accepted and the old key no longer acts.
7. **Given** a capture is open, **When** the user presses Escape (or its legacy form `Ctrl+[`), **Then** the capture is cancelled with no message and the binding is unchanged.
8. **Given** a capture is open, **When** the user presses `Ctrl+C`, **Then** the key is refused with a message that it is reserved because it always quits the manager from the main screen and that the user can press Enter to choose another key, the capture ends, the manager does not quit, and the binding is unchanged.
9. **Given** the user binds Detach to a key the agent needs (a character key with or without Shift, Space, Enter, Tab, Backspace, Del, Esc, an arrow, Home, End, PageUp, PageDown, or Insert), **When** the capture ends, **Then** it is refused with a message that says so and that Detach must be a Ctrl or Alt combination or a function key F1–F12; the binding is unchanged.
10. **Given** a refusal or timeout, **When** the user selects an action again, **Then** a new capture starts normally.
11. **Given** Detach is selected for capture, **When** the user presses `Ctrl+\`, `Alt+d`, or `F5` and that key is free for Detach, **Then** the change is accepted.

---

### User Story 3 - Reset every binding to the defaults (Priority: P2)

A developer who tried several layouts and lost track of them selects "Reset to defaults" in the key bindings. Every action returns to its original key, the hint line shows the original keys, and the result is saved. The defaults are the same on Linux and macOS.

**Why this priority**: It is the escape hatch that makes experimenting cheap (FR-9.6), but the feature is usable without it.

**Independent Test**: Remap several actions and Detach, run the reset, and assert every action's key equals the documented default, the hint line text equals the first-run hint line, and the saved file holds the defaults.

**Acceptance Scenarios**:

1. **Given** several actions and Detach were remapped, **When** the user selects "Reset to defaults", **Then** every action, including Detach, returns to its default key and the hint line shows the default keys.
2. **Given** bindings are already the defaults, **When** the user selects "Reset to defaults", **Then** nothing changes and no error is shown.
3. **Given** the save of the reset fails, **When** the user selects it, **Then** the previous bindings stay in force and on screen, and a message says what failed, that nothing was changed, and what to do next.
4. **Given** a first run with no saved bindings, **When** the user opens the key bindings, **Then** every action shows its default key, and those defaults are the same on Linux and macOS.

---

### User Story 4 - Choose the key that leaves a session (Priority: P2)

A developer whose keyboard has no convenient `Ctrl+]` opens the key bindings, selects Detach, and presses `Ctrl+\`. The next time they attach to a session, that key returns them to the list, the line that tells them how to leave a session names the new key, and `Ctrl+]` now goes to the agent like any other key.

**Why this priority**: Detach is the one key that is taken from the agent tool, so it is the key most likely to clash with a keyboard or terminal (FR-9.6). It is separate from the main-list actions because it acts in a different place.

**Independent Test**: Rebind Detach, attach to a fake agent that records its input, send the new key and the old key, and assert the new key detaches, the old key reaches the fake, and the visible leave-the-session text names the new key.

**Acceptance Scenarios**:

1. **Given** Detach was remapped, **When** the user attaches to a session and presses the new Detach key, **Then** the manager returns to the list with that session selected.
2. **Given** Detach was remapped, **When** the user attaches and presses the old Detach key, **Then** the agent tool receives it like any other key and the user stays attached.
3. **Given** Detach was remapped, **When** the user is attached, or views the output of an ended session, **Then** every visible text that names the leave key shows the new key.
4. **Given** Detach has the same key as a main-list action, **When** the user attaches, **Then** that key detaches (the main-list action is not active while attached).

---

### User Story 5 - Every message names the keys that are in force (Priority: P2)

A developer moved Settings from `s` to `,`. Later the session limit is reached and the refusal says "raise the limit in Settings (press ,)". The hint line, the messages, and the screens all name the keys currently in force, never the defaults.

**Why this priority**: Text that names a key the user has removed misleads them, and the old limit-reached message names the Settings key.

**Independent Test**: Remap Settings and several hint-line actions, trigger each message and state that names a key, and assert the current key appears and the default key does not.

**Acceptance Scenarios**:

1. **Given** Settings was remapped, **When** the session-limit refusal is shown, **Then** it names the current Settings key.
2. **Given** any action was remapped, **When** any hint line shown on the main screen names that action, **Then** it shows the current key.
3. **Given** two keys were bound to an action by default (Move up has Up and `k`), **When** the user remaps that action, **Then** the action has only the key just pressed.
4. **Given** the user opens a form, a text entry, or a confirmation, **When** they type, **Then** the keys of those screens work as before: remapping never changes what typed text, `y`, Enter, Tab, Space, or Escape do there.

---

### Edge Cases

- A key combination arrives differently on different terminals (for example `Ctrl+]` as a legacy control code or as a modified key; an upper-case letter with or without Shift reported): the manager treats what the user would call the same key as one key, in capture, in conflict checks, and in matching.
- The user presses a key held down or a key that sends several events at once: only the first press counts; the capture ends once.
- A modifier key pressed alone, a mouse event, a paste, or a resize while a capture is open: ignored; the capture and its time limit continue.
- Sessions change status while a capture is open: statuses keep updating and the bell keeps working, as in the rest of Settings.
- The user wants to swap two actions' keys: the manager does not swap for them; the first rebind is refused as used by the other action, and the user frees the key first.
- A key is bound to an action that applies only to some rows (Fold on a project header, Attach on a session): the key is still unique across the main list, so it never means two things.
- The saved bindings are damaged, hold a key for two actions, or leave Quit or Detach unbound: the saved state is treated as unreadable under the existing rule (kept aside, defaults loaded, running sessions rediscovered), never half-applied.
- The terminal is smaller than 80 by 24 or the key list is longer than the screen: the key bindings scroll or clip and stay usable; the selected row stays in view.
- Help is bindable but has no effect yet (the help overlay is a later slice): pressing its key does nothing and shows no error.
- Settings is open and a main-list key is pressed: it still does nothing there (the key-bindings view uses its own fixed keys), so a remapped key never acts inside Settings.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Settings MUST gain a seventh item, "Key bindings", placed last (after "Session limit"), with an empty value column. Enter or Space on it MUST open the key-bindings section; Escape in the section MUST return to Settings with "Key bindings" selected. The section MUST list one row for each of these actions, in this order and with these names, showing its current key or keys (two keys separated by " / "): Move up, Move down, Fold (fold or unfold a project), Add project, Rename, New session, Quick prompt, Attach, Jump to next Waiting, Stop, Delete (a session, or a project), Settings, Help, Quit, and Detach, plus a last "Reset to defaults" row. Its key summary MUST be `↑↓ Select  Enter/Space Change  Esc Back` outside a capture and `Press the new key  Esc Cancel` during one, with `press a key…` in the selected row's key column. The keys of Settings and of the key-bindings section themselves (`Up`/`Down`, Enter or Space, Backspace or Delete as a clear attempt, Escape) are fixed and are not remappable; every other key does nothing there outside a capture. Mouse input does nothing in the section.
- **FR-002**: The user MUST be able to select an action and press the new key; the binding MUST take effect at once and be saved. The key pressed replaces every key the action had before. Each action holds exactly one key after a remap.
- **FR-003**: A key MUST NOT be bound to two actions of the main list. When the pressed key is already used by another action, the manager MUST reject it, MUST show a message that names that action ("used by <Action>", with the row name of FR-001), and MUST leave both bindings and the saved state unchanged. Pressing the key an action already has MUST be accepted with no change and no error. A main-list action MAY take any single key press, with or without modifiers, except Escape, `Ctrl+C`, and a modifier key pressed alone (FR-005; the last is ignored and the capture continues).
- **FR-004**: Detach acts in a different place from the main-list actions, so it MUST be checked only against other Detach keys: it MAY share a key with a main-list action. Detach MUST be a key with Ctrl or Alt held, or a function key `F1`…`F12`, that the session host can bind. Any other key MUST be refused, with a message that says the agent needs that key and what Detach can be: a character key with or without Shift (Space included), Enter, Tab, Backspace, Del, Esc, an arrow, Home, End, PageUp, PageDown, Insert, and their legacy Ctrl forms (FR-017). The reason: the agent tool must keep receiving every key except Detach (FR-2.6).
- **FR-005**: `Ctrl+C` MUST stay a fixed force-quit of the main screen that no action can take, and Escape MUST stay the cancel key of the capture. A press of either as the new key MUST be handled as these rules say (reserved message for `Ctrl+C`, naming the key that stays and telling the user to press Enter to choose another key; the press ends the capture and does not quit the manager, as no key of Settings quits it; cancel with no message for Escape) and MUST NOT bind. Outside a capture, `Ctrl+C` does nothing in the section.
- **FR-006**: The capture MUST end with a timeout when no key arrives within 5 seconds. The timeout MUST show a message that says no key arrived, that the terminal may not deliver that key (including modifier combinations that the macOS terminal or system keeps for itself, EC-6.6), that the old binding stays, and that the user can press Enter to try again or choose a different key. The old binding MUST stay in force and saved. The time limit MUST be read through the injected timer so tests are deterministic (Constitution II).
- **FR-007**: Quit and Detach MUST always have a key (EC-6.3). On a selected row outside a capture, Backspace or Delete is a clear attempt: for Quit and Detach it MUST be refused with a message that says the action must always have a key. No row, key, or sequence of keys MUST leave Quit or Detach unbound. They MAY be remapped to another acceptable key. In this slice every other action also keeps a key (A-8): a clear attempt on it MUST be refused with a message that says it must always have a key and that pressing another key replaces it. During a capture, Backspace and Delete are ordinary keys and can be bound to a main-list action (Detach refuses them, FR-004). All clear attempts show the same message: "<Action> must always have a key. It keeps <old key>; press Enter on it and then another key to replace it."
- **FR-008**: Enter or Space on "Reset to defaults" MUST restore every action, Detach included, to its default key at once, with no confirmation and no message on success, MUST update the hint line, and MUST be saved. When bindings are already the defaults it MUST change nothing and show no error.
- **FR-009**: The default bindings MUST be identical on Linux and macOS and MUST use only keys that terminals on both platforms deliver without extra configuration (FR-9.8). The defaults MUST equal the keys in use before this feature, with Help added: Move up `Up` and `k`; Move down `Down` and `j`; Fold `f`; Add project `a`; Rename `r`; New session `n`; Quick prompt `p`; Attach `Enter`; Jump to next Waiting `w`; Stop `S`; Delete `X`; Settings `s`; Help `?`; Quit `q`; Detach `Ctrl+]`. A first run MUST behave exactly as before this feature.
- **FR-010**: The always-visible key hint line MUST show the current key of every action it names, in every state of the main screen, and MUST redraw at once after a change or a reset. It keeps its existing labels ("Remove" on project rows, "Delete" on session rows). The Move up and Move down pair MUST read `↑↓ Select` while both hold exactly their default keys and `<first key of Move up>/<first key of Move down> Select` otherwise. Every other visible text that names a remappable key MUST do the same, at least: the session-limit refusal (Settings key), the no-tool message (New session key), the exited, ended, and could-not-delete session messages (Attach and Delete keys), the two final-output messages and their key summaries (Delete and Detach keys), and the session host's status line while attached (Detach key). Keys are written as in the key-naming clarification. The fixed keys of confirmations, forms, text entries, and Settings MUST stay as they are.
- **FR-011**: A remapped Detach MUST take effect the next time the user attaches to any session, existing sessions included, without restarting any session (while attached, settings cannot be changed). While attached, only the current Detach key MUST detach, and every other key, including the former Detach key, MUST reach the agent tool unchanged. The same Detach key MUST leave both read-only output views of an ended session.
- **FR-012**: A remapped action key MUST act on the main list exactly as the old key did, with the same confirmations, refusals, and messages. An action key MUST act only on the main list, with one exception kept from before: the current Delete key also deletes from the "final output no longer available" view, as the old key did. When Delete and Detach share a key, that key leaves that view (Detach wins). An action key MUST NOT change what any key does in a form, a text entry, a confirmation, the Quick prompt input, Settings, or while attached.
- **FR-013**: A change of any binding MUST take effect only together with its successful save. When the save fails, the previous bindings MUST stay in force and on screen, and a message MUST say what failed, what was left unchanged, and what to do next (NFR-5.6).
- **FR-014**: Bindings MUST survive restart. The saved `settings` record MUST gain a key-bindings field that holds all fifteen actions with their keys, and the saved-state format MUST advance from version 10 to version 11; every write holds the full set, defaults included. Saved state MUST stay atomic, readable only by the owning user, and loadable from every earlier version without loss and without a rewrite before the first change; a file of version 1 to 10 loads with the default bindings, and a version-11 file read by an older oxherd is a newer file and is left untouched. A version-11 file whose bindings miss an action, name an unknown action or key, give an action no key, hold a key for two actions of the main list, or give Detach a key outside FR-004 MUST be unreadable under the existing rule (kept aside, defaults loaded, running sessions rediscovered).
- **FR-015**: Every function of the key-bindings section MUST be operable from the keyboard alone, MUST show a key summary of the keys it accepts, MUST draw and stay usable at 80 columns by 24 rows (scrolling the rows if needed, with the selected row in view), and MUST redraw on resize keeping the selected row and any capture in progress.
- **FR-016**: While the key-bindings section is open, sessions MUST keep being observed and statuses MUST keep updating, and the bell MUST sound as its setting allows. The section MUST NOT create, stop, change, or delete any session, project, or workspace.
- **FR-017**: A key MUST be identified by what a user would call the same key, independent of how the terminal encodes it, with one rule used for capture, the conflict check, main-list matching, and Detach: (a) on a character key Shift is ignored (`X` and `?` match with or without Shift); (b) `Ctrl+5` (legacy byte 0x1D) is `Ctrl+]`; (c) `Ctrl+M`, `Ctrl+I`, `Ctrl+H`, and `Ctrl+[` are `Enter`, `Tab`, `Backspace`, and `Esc`; (d) `Ctrl+<letter>` ignores Shift and letter case. Plain letters are case-sensitive: `s` and `S` are two keys. Key releases and repeats never count. Keys are written on screen as the key-naming clarification says (for example `Ctrl+]`, `Alt+x`, `F5`, `Up`), identically on Linux and macOS.
- **FR-018**: This slice MUST NOT add import or export of binding sets, per-project bindings, multiple keys per action, bindings for the keys of forms, confirmations or Settings, macros, a help overlay, or any network, telemetry, or external-tool access (Constitution VI). Behavior of every feature not named above MUST stay as before.

### Key Entities *(include if feature involves data)*

- **Key binding**: one action and the one key assigned to it. The actions are the fifteen of FR-001. A key is unique across the main-list actions; Detach is checked only against Detach.
- **Binding set**: the complete set of bindings, one per action, held in the saved settings record. The defaults are fixed and identical on Linux and macOS. Saved state advances from version 10 to version 11 to hold it; older files load with the defaults (FR-014).
- **Capture**: the short-lived step in which the manager waits for the next key press for a chosen action. It ends with a binding, a refusal, a cancel, or a timeout (5 seconds). It is kept only in memory.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: The user can move any of the fifteen actions to a free key in two steps (select, press), and the hint line shows the change within 100 ms of the key press (key feedback budget).
- **SC-002**: In 100% of attempts to bind a key already used by another main-list action, the binding is rejected, the message names that action, and no binding changes.
- **SC-003**: In 100% of attempts, by any sequence of keys, to leave any action unbound (Quit and Detach above all), the manager refuses and an acceptable key remains bound.
- **SC-004**: After a reset, 100% of the fifteen actions hold their default keys, and the hint line equals the first-run hint line.
- **SC-005**: For 100% of rebound actions, the old key stops acting and the new key acts, on the main list, with unchanged confirmations and messages; the Detach key rebound likewise detaches while attached and the former key reaches the agent.
- **SC-006**: Bindings are kept across quit and restart in 100% of runs, and a failed save changes nothing the user can see in force.
- **SC-007**: A capture that receives no key ends with an explanation within 5 seconds, and the old binding stays in 100% of timeouts.
- **SC-008**: With default bindings, 0 behaviors differ from before this feature, and the default key table is the same on Linux and macOS (one table, no platform branch).
- **SC-009**: In every visible text that names a remappable key, 100% show the key in force, never a key that was removed.
- **SC-010**: Interactive use with 10 sessions stays within the existing budgets (key feedback within 100 ms; status change visible within 2 s; attach and detach within 500 ms) with default or remapped bindings.

## Assumptions

- **A-1**: Source: the breakdown file lists "delete"; today Delete is one key (`X`) for a session or an empty project (the project "Remove" and the session "Delete" share it), so it is one bindable action, as in FR "Default actions". "Rename" is a main-screen action that exists today and is not in the source list; it is included because the source says every main-screen action is remappable.
- **A-2**: Move up and Move down each have two default keys today (`Up` or `k`, `Down` or `j`). All of them are kept as defaults. A remap replaces them with the one key pressed (FR-002). Several keys per action is out of scope (FR-018).
- **A-3**: "Same scope" in the source is resolved conservatively. All main-list actions are on one screen and share one key table, so a key is unique across them whichever row is selected. Detach is the only action active while attached and is its own scope (FR-004). Every other fixed key (forms, confirmations, Settings, capture) is not bindable.
- **A-4**: The capture time limit (5 seconds) is a conservative default chosen here; the source gives none. It is a constant that a later slice may expose.
- **A-5**: Help is bindable and keeps its default `?`, but the help overlay is slice 004-personalization/004; until then its key does nothing, and the hint line does not advertise it. This slice does not add the overlay (FR-018).
- **A-6**: Detach is limited to Ctrl or Alt combinations and `F1`…`F12` (FR-004), because binding it to `a`, Enter, or an arrow would make that key impossible to send to the agent. The plan must confirm that every key in that set can be bound by the session host and recognized by the read-only output view; a key for which that cannot be guaranteed is refused with the same Detach message. This is a guard added here; the source only says Detach can be changed.
- **A-7**: `Ctrl+C` stays a fixed force-quit (as today) and Escape stays the capture cancel key; neither is a binding.
- **A-8**: The source says Quit and Detach "can be changed but never left unbound", which leaves open whether other actions may be unbound. Conservative choice: none may. An action with no key could not run, and an unbound Settings key would hide the way back to this section and to the reset. So a clear attempt is refused for every action, with the "must always have a key" message required for Quit and Detach.
- **A-9**: The saved-state version step follows the settings precedent (006, 012, 014, 015). Invalid saved bindings follow the existing unreadable-state rule rather than a new partial-recovery rule.
- **A-10**: Tests use a scripted event source, an injected timer, an in-memory terminal, and a fake agent; no real terminal, person, or real agent tool is needed (Constitution I and II). The "modifier combination intercepted by the macOS terminal" scenario is tested as a capture on which no key arrives.
- **A-11**: Out of autonomous scope (operator): a check on a physical macOS terminal and on the real terminal emulators the persona uses, to see which modifier combinations they actually deliver. The platform-neutral logic is covered by unit tests, and the macOS CI runner builds the code (Constitution VII).
