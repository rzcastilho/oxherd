# Feature Specification: Complete Directory Paths In The Add Project Input

**Feature Branch**: `feature/027-complete-directory-paths-in-the`

**Created**: 2026-12-23

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/ad-hoc/027-complete-directory-paths-in-the.md (id 027, complete-directory-paths-in-the). Use SPECIFY_FEATURE_DIRECTORY=specs/027-complete-directory-paths-in-the. Use GIT_BRANCH_NAME=feature/027-complete-directory-paths-in-the — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution." (GitHub issue #53: "Complete directory paths in the Add project input", label `enhancement`.)

## Clarifications

### Session 2026-12-23 (clarify)

Resolved by the clarify reviewer against the constitution, issue #53, the earlier specs, and the code. No question needs a human. The requirement text below is changed to match each item.

- **C-1 Where the list is drawn** [derived: `render_input` and the main layout in `src/ui/render.rs`; spec 018 "a text entry keeps the layout it already has"]: the input row sits directly above the key summary, and the inline message lines sit above the input row. The candidate rows are drawn between the input row and the key summary. They take their rows from the project list area, which shrinks. The key summary always keeps the last row. Free rows = terminal height − key summary (1) − notices − message lines − input row (1). When the height is short, message lines come before candidate rows. The input keeps this layout below the 30×6 minimum too, as spec 018 says. Test: snapshot at 80×24 with three candidates shows the rows between the input row and the key summary.
- **C-2 Row content and selection marker** [default; follows the `> ` focus marker of the new-session form]: a row is `> <name>/` for the selected candidate and `  <name>/` for the others. A registered candidate adds ` · added` (C-9). The selected row also gets the theme's selection style, but the `> ` marker alone carries the selection at the Mono depth. Names are cut by display width and end in `…`, with the existing truncation helper. A row never wraps. Test: Mono snapshot shows `> code-b/` and `  code-a/`.
- **C-3 Overflow and short heights** [default]: R = min(8, free rows). If all candidates fit in R rows, all are drawn. If not and R ≥ 2, R − 1 candidate rows are drawn as a window that holds the selected candidate (or the first candidate when none is selected), and the last row reads `+N more`, where N is the number of candidates not drawn. If R = 1, the only row reads `N candidates`. If R = 0, the input label becomes `Add project path (N): ` while the list is in use. In every case Tab, Shift+Tab, Up, and Down still select and write into the text. Test: snapshots at 80×24, 30×6, 30×3, and 30×2 with 12 candidates.
- **C-4 Candidate order and common prefix** [default]: candidates are sorted by name in ascending code-point order (case-sensitive, deterministic). The common prefix is computed on whole characters, never on bytes. Test: names `b`, `B`, `a` are listed as `B`, `a`, `b`; the common prefix of `héa` and `héb` is `hé`.
- **C-5 Keys when no list is in use** [derived: `handle_input_key` in `src/ui/mod.rs` ignores Tab, Shift+Tab, Up, and Down today]: Tab starts a completion. Shift+Tab, Up, and Down do nothing, as today. Left and Right move the cursor, as today. Home and End are not added; they do nothing today and stay out of scope. Test: Shift+Tab, Up, and Down on `~/co` with no list leave the text, the cursor, and the messages unchanged.
- **C-6 What ends the list** [default; extends FR-008]: a typed character, Backspace, a paste, Left, and Right end the list and clear the selection; the text stays as it is. So Right after a selection, then Tab, completes inside the selected directory. Tab, Shift+Tab, Up, Down, and a click on a candidate only move the selection. Enter confirms and Esc closes, as before. Test: select `code-a`, press Right, press Tab; the probe is asked to list `<home>/code-a`.
- **C-7 Cursor position** [default; shell convention]: Tab always completes the last segment of the whole text, wherever the cursor is. After any completion or selection, the cursor is at the end of the text. Test: cursor at column 0 of `~/co`, Tab gives `~/code/` with the cursor at the end.
- **C-8 Text parsing** [derived: `interpret_path` in `src/projects/path.rs`]: the text is split at its last `/`. The part up to and including that `/` is the directory part; it is written back unchanged. The rest is the segment. The directory part is resolved as Enter resolves a path: leading spaces are ignored, `~` and `~/` are the home directory, and a relative path is joined to the launch directory. When the whole text is `~`, or the segment is exactly `..`, Tab appends `/` without a read. A segment of `.` is a prefix of hidden names like any other prefix that starts with `.`. `~user/…` is not special: Enter reads it as a relative path, so completion lists `<launch directory>/~user`, which usually fails with the read message of C-11. Trailing spaces belong to the segment, so names with spaces can match. Test: `..` + Tab gives `../` with zero probe calls; `~bob/` + Tab lists `<launch>/~bob`.
- **C-9 "Already a project" marker** [derived: `ProjectKey` lower-cases paths in `src/projects/mod.rs`, and `with_added` uses it to find duplicates; Constitution IV]: the listing canonicalizes the listed directory once through the probe. A candidate is marked when the key of `<canonical directory>/<name>` equals the key of a registered project. The comparison ignores letter case, as the duplicate check on Enter does. A candidate that is a link is not resolved for the marker. Test: a registered `/home/dev/Code` marks the candidate `code` of `/home/dev`.
- **C-10 Case-sensitive matching and Constitution IV** [default; issue design point "Case"]: the prefix filter matches the typed case (FR-005). This does not conflict with Constitution IV ("names that differ only by letter case are the same name"): IV is about identity, and the identity checks of this feature stay case-insensitive (the marker of C-9 and the duplicate check on Enter). The filter only narrows what is offered. Test: `~/co` with directories `Code` and `code` offers only `code`.
- **C-11 Messages (exact text)** [default; same "what failed, what was left unchanged, what to do next" shape as `PathError::lines`]: completion messages are written into the existing inline message lines above the input row (the same lines as Enter errors). The next Tab result or Enter result replaces them. A Tab that completes or lists clears them. Edits do not clear them, as edits do not clear Enter errors today. `<dir>` is the resolved absolute directory.
  - No match, segment not empty: `No directory in <dir> starts with "<segment>". The text was not changed.`
  - No match, empty segment: `No directories in <dir>. The text was not changed.`
  - Read failed: `Cannot read <dir>. The text was not changed. Check the path, or press Esc to cancel.`, then the OS message verbatim, one line per line of it.
  - No answer in time: `<dir> did not answer within 2 seconds. The text was not changed. Press Tab to try again, or press Esc to cancel.`
  - Partial list: `Only the first 5,000 entries of <dir> were read; the list may be incomplete.`
  - Read pending: `Reading <dir>…`
  - Text that cannot be resolved (unusable home, unknown launch directory, control characters): exactly the lines that Enter shows for that text (`PathError::lines`).
- **C-12 Off the key path, with a bound** [default; Constitution II (time is injected) and FR-012]: the listing runs off the key-handling path, and at most one listing runs at a time. Its deadline is 2 seconds on the app's injected timer. The event loop's next wake includes the deadline, so the timeout message appears without a key press. A result that arrives after the deadline, or after an edit, Enter, or Esc, is dropped. Tab while a listing is pending does nothing. Tab while a timed-out listing is still blocked shows the timeout message again and starts no new listing, so a hung mount cannot pile up readers. The fake listing can hold its answer until the test releases it, so a pending listing is tested without sleeps. Test: hold the fake, press keys (answered), advance the fake timer by 2 s, assert the timeout message; release the fake and assert the late result changes nothing.
- **C-13 Probe listing call** [derived: `DirProbe` in `src/projects/probe.rs`]: `DirProbe` gains one read-only call that returns at most `limit` entries of a directory and whether more entries exist. Each entry holds the raw name (not yet decoded) and whether it is a directory after links are followed. A link that points at nothing, or an entry that vanished during the read, is "not a directory" and is not an error. The 5,000 bound counts raw entries read, files included. Filtering (UTF-8, control characters, hidden names, prefix) runs in platform-neutral code outside the probe. The scripted fakes of the probe gain the call. The exact signature, and how the probe is shared with the reader, are plan choices. Test: a real temporary directory with a file, a directory, a link to the directory, and a broken link gives four entries with directory flags `false, true, true, false`.
- **C-14 Footer hint and help overlay** [derived: `SummaryState::Input` in `src/ui/keys.rs` is shared with Rename; the fixed notes of `src/ui/help_screen.rs`]: the Add project input gets its own key summary. With no list in use: `Enter Confirm  Tab Complete  Esc Cancel`. With a list in use: `Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel`. Rename keeps `Enter Confirm  Esc Cancel`. The help overlay gets one fixed note after the existing notes: `In the Add project path input, Tab completes a directory name. With candidates shown, Tab or Down selects the next one, and Shift+Tab or Up the previous one.` The note does not depend on the key bindings. Test: assert the three summary strings and the note text.
- **C-15 Rebinding** [derived: `handle_input_key` receives every key while an input is open]: an action bound to Tab in the key bindings screen keeps acting in the main list only. In the Add project input, Tab and Shift+Tab always complete. No conflict check is added. Test: bind an action to Tab, open the input, press Tab; completion runs and the action does not.
- **C-16 Mouse** [derived: `handle_mouse` acts only in the browse mode today; feature 015]: with the Mouse setting on, a left press on a candidate row selects that candidate as the keys do (FR-006). It never confirms, double-click included. A press on the `+N more` row, the wheel, and presses elsewhere do nothing in the input. With the setting off, every mouse event does nothing in the input, as today. Test: a press on the second candidate row selects it and the input stays open; with the setting off, the same press changes nothing.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Complete a path with Tab (Priority: P1)

A developer presses `a` to add a project and starts to type a path. Instead of typing the whole path, they press Tab and oxherd completes the last path segment from the directories that exist on disk, as a shell does. With one match the segment is completed and `/` is added. With several matches the segment is completed up to their common prefix and the candidates are listed under the input. With no match the text stays as it is and the input says that nothing matches.

**Why this priority**: this is the whole value of the feature: a long path such as `~/code/github.com/<owner>/<repository>` is reached in a few keystrokes, and a wrong segment shows at once instead of after Enter. It works without the candidate navigation of Story 2.

**Independent Test**: with a scripted directory listing (no real file system), open the Add project input, type `~/co`, press Tab, and assert the text is `~/code/` when `code` is the only directory of home that starts with `co`. Repeat with two matches, with none, and with files in the listing.

**Acceptance Scenarios**:

1. **Given** home holds the directories `code` and `docs` and the file `config.toml`, **When** the developer types `~/co` and presses Tab, **Then** the text becomes `~/code/` and the text keeps the `~` form (it is not replaced by the expanded path).
2. **Given** home holds the directories `code-a` and `code-b`, **When** the developer types `~/co` and presses Tab, **Then** the text becomes `~/code-` and both `code-a` and `code-b` are listed under the input.
3. **Given** no directory of home starts with `zz`, **When** the developer types `~/zz` and presses Tab, **Then** the text is unchanged and the input shows that nothing matches.
4. **Given** the text is `src/` and the launch directory holds `src/ui` and `src/projects`, **When** the developer presses Tab, **Then** the candidates are listed and the text is unchanged (the common prefix of the candidates is empty), and a relative path starts from the same base that Enter uses.
5. **Given** a directory holds the file `notes.txt` and the directory `notes`, **When** the developer types `notes` and presses Tab in that directory, **Then** only `notes` is a candidate and the text becomes `notes/`.
6. **Given** a completed text, **When** the developer presses Enter, **Then** the project is added exactly as if the same text had been typed: same checks, same errors, same notices.

---

### User Story 2 - Take one candidate from the list (Priority: P2)

When several directories match, the developer goes through the candidates and takes one without typing the rest of its name. Tab and Down move to the next candidate, Shift+Tab and Up to the previous one. The selected candidate is written into the text with `/` after it, so Enter still means "confirm the text" and Esc still closes the input. Typing more characters refines the text and refreshes the list.

**Why this priority**: the common prefix of Story 1 stops where the names differ. This story removes the last typing, but a developer who types one more letter and presses Tab again still gets the result of Story 1.

**Independent Test**: with a scripted listing of three matches, press Tab (list shown), Tab again, Shift+Tab, Down, Up, and assert after each key which candidate is selected and what the text is. Press Enter and assert the add runs with the selected path.

**Acceptance Scenarios**:

1. **Given** the candidates `code-a`, `code-b`, `code-c` are listed after a first Tab, **When** the developer presses Tab, **Then** `code-a` is selected and the text is `~/code-a/`; a further Tab selects `code-b`.
2. **Given** `code-b` is selected, **When** the developer presses Shift+Tab or Up, **Then** `code-a` is selected and the text follows.
3. **Given** the last candidate is selected, **When** the developer presses Tab or Down, **Then** the selection goes to the first candidate (the list wraps). From the first candidate, Shift+Tab or Up goes to the last.
4. **Given** a candidate is selected, **When** the developer types a character, **Then** the character is added to the text, the selection is cleared, and the list is refreshed on the next Tab.
5. **Given** the list is shown, **When** the developer presses Esc, **Then** the input closes and no project is added.
6. **Given** a candidate was taken and then the developer typed a character, **When** the developer presses Tab, **Then** a new list is built from the new text, not the old list.

---

### User Story 3 - Stay usable when the disk does not answer or the terminal is small (Priority: P3)

A directory can be unreadable (permission denied, a missing or slow mount). A terminal can be short or narrow. The developer still sees what happened, still can type, and can still confirm or close the input. Candidates that are already projects are marked. A click on a candidate takes it when the mouse is enabled.

**Why this priority**: these cases make the feature safe, but the feature is already useful without them.

**Independent Test**: with a scripted listing that fails, press Tab and assert a message is shown and the next key press is handled. Render the input with the in-memory backend at several sizes and assert the list fits.

**Acceptance Scenarios**:

1. **Given** the directory to list cannot be read (permission denied or missing), **When** the developer presses Tab, **Then** the input shows a message that says which directory could not be read and why, the text is unchanged, and the input stays open and accepts keys.
2. **Given** a listing that does not finish within 2 seconds of the injected timer, **When** the developer presses Tab, **Then** the input shows `<dir> did not answer within 2 seconds. …` (C-11) without a further key press, and the input stays open and accepts keys.
3. **Given** a candidate directory is already a registered project (the comparison ignores letter case, C-9), **When** the list is shown, **Then** that candidate row ends with ` · added`. It can still be selected, and Enter gives the same notice as typing that path gives today.
4. **Given** the mouse setting is on, **When** the developer clicks a candidate, **Then** it is selected as if with the keys, and the input stays open; a click never confirms (C-16). With the mouse setting off, a click does nothing.
5. **Given** more candidates than rows, **When** the list is shown, **Then** at most 8 rows are drawn, the last of them reads `+N more` (N = candidates not drawn), and the window of candidate rows always holds the selected candidate (C-3).
6. **Given** a terminal with exactly 1 free row for the list, **When** Tab lists several candidates, **Then** that row reads `N candidates`; with 0 free rows, the input label reads `Add project path (N): ` instead. In both cases Tab and Shift+Tab still select candidates and change the text (C-3).
7. **Given** a candidate name longer than the width, **When** the list is drawn, **Then** the name is cut and ends in `…`, and the row never wraps.

---

### Edge Cases

- Empty text, Tab: candidates are the directories of the launch directory (hidden ones excluded).
- Text `~`: Tab gives `~/` (home is a directory, and `~` alone is the home directory, as Enter reads it).
- Text ends in `/`: the segment is empty, so the candidates are all directories of that parent (hidden ones excluded); one match completes it, several list.
- Text `~/.` or `.`: the segment starts with `.`, so hidden directories are candidates.
- Text `..`: Tab gives `../` without reading the disk (C-8). After `../` the segment is empty and the parent directory is listed.
- Text `~user/...`: Enter reads it as a relative path, so completion lists `<launch directory>/~user`; when that directory does not exist, Tab shows the read message of C-11 and changes nothing.
- Cursor not at the end: Tab completes the last segment of the whole text and moves the cursor to the end (C-7).
- A relative path while the launch directory is unknown, or `~` while home is not usable: Tab shows the same reason that Enter shows for that text, and changes nothing.
- A directory with a very large number of entries: the work is bounded (see FR-011); when the bound cuts the listing, the input says that the list is partial.
- The text holds a control character (typed or pasted): Tab changes nothing and shows the same reason that Enter shows.
- A candidate whose name holds a space: it is offered, and the name is written into the text as it is, with no escaping, because Enter reads the text literally.
- A candidate whose name holds a control character, or is not valid UTF-8: it is not offered, because it cannot be put in the text and cannot be stored as a project path.
- A symbolic link to a directory: it is a candidate under the link name. A link to a file, and a link that points at nothing, are not candidates.
- Directories that differ only by letter case (`Code`, `code`): matching is case-sensitive, so the typed case decides which of them match.
- The directory that is typed does not exist (`~/nope/co`): Tab shows that the directory cannot be read, as in Story 3.
- The listing changes between two Tab presses: each new list starts from a new read; a list in use is not refreshed while the developer goes through it.
- The Rename input: Tab does nothing special, as today. The feature touches only the Add project input.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: In the Add project input, pressing Tab MUST complete the last path segment of the text from the directories that exist where that segment lives. With one candidate, the segment MUST be completed and `/` appended. With several, the segment MUST be completed up to the longest prefix that all candidates share, and the candidates MUST be shown under the input. With none, the text MUST NOT change and the input MUST show the no-match message of C-11. The text is parsed as C-8 says, and Tab acts on the whole text wherever the cursor is (C-7).
- **FR-002**: Only directories MUST be candidates. Files MUST never be offered. A symbolic link to a directory MUST be a candidate under the link name; a link to a file or a broken link MUST NOT be.
- **FR-003**: Completion MUST read the typed text as Enter reads it: `~` and `~/` are the home directory, and a relative path starts from the same base as for Enter. The typed text MUST keep its own form: `~/co` plus Tab gives `~/code/`, never the expanded path. When the text cannot be resolved (unusable home, unknown launch directory, control characters), Tab MUST change nothing and MUST show the same lines that Enter shows for that text (`PathError::lines`, C-11).
- **FR-004**: Names that start with `.` MUST be candidates only when the typed segment starts with `.`.
- **FR-005**: Matching MUST be case-sensitive on every platform. Identity checks (the marker of FR-014 and the duplicate check on Enter) stay case-insensitive, as Constitution IV requires (C-10).
- **FR-006**: With candidates shown, Tab and Down MUST select the next candidate and Shift+Tab and Up MUST select the previous one, wrapping at the ends. Selecting a candidate MUST write it into the text with `/` appended, so that the text always holds what Enter would confirm. Candidates are in ascending code-point order of their names (C-4). With no list in use, Shift+Tab, Up, and Down MUST do nothing (C-5).
- **FR-007**: Enter MUST keep its meaning and confirm the text. Enter on a completed or selected path MUST add the project exactly as the same typed path does today, with the same errors and notices. The canonical path (symbolic links resolved) MUST still be resolved on Enter, not on completion. Esc MUST close the input, with or without a list.
- **FR-008**: A typed character, Backspace, a paste, Left, or Right MUST end the list in use and clear the selection; the text stays as it is (C-6). After any completion or selection, the cursor MUST be at the end of the text (C-7). Moving the selection (FR-006) does not end the list. After a completion that ended with a single match, the list is over too. The next Tab MUST build a new list from a new read.
- **FR-009**: Tab and Shift+Tab are fixed keys of this input. They MUST NOT appear as editable actions in the key bindings screen. An action bound to Tab in that screen MUST NOT act inside the Add project input (C-15). The key summary of the Add project input MUST read `Enter Confirm  Tab Complete  Esc Cancel` with no list in use and `Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel` with a list in use; the Rename input keeps `Enter Confirm  Esc Cancel`. The help overlay MUST show the fixed note of C-14.
- **FR-010**: The candidate rows MUST be drawn between the input row and the key summary, taking their rows from the project list area; the key summary keeps the last row, and message lines come before candidate rows when the height is short (C-1). A row MUST read `> <name>/` when selected and `  <name>/` otherwise, with ` · added` for a registered candidate (C-2). With R = min(8, free rows): all candidates are drawn when they fit; otherwise, when R ≥ 2, R − 1 candidate rows that hold the selected candidate (or the first) are drawn and the last row reads `+N more`; when R = 1, the only row reads `N candidates`; when R = 0, the input label reads `Add project path (N): ` (C-3). Names wider than the free width MUST be cut and end in `…`. A row MUST never wrap.
- **FR-011**: The directory entries MUST be read through the same read-only directory probe that Enter uses, with a new call that returns at most a given number of entries of a directory and whether more exist; each entry holds the raw name and whether it is a directory after following links (C-13). The call MUST be fakeable in tests, including a listing that holds its answer until the test releases it. One read MUST take at most 5 000 raw entries (files included) and MUST wait at most 2 seconds of the app's injected timer. The read MUST run off the key-handling path, at most one at a time; a result that arrives after the deadline, an edit, Enter, or Esc MUST be dropped, and Tab while a read is pending or still blocked after its deadline MUST NOT start another read (C-12). When the bound cuts the listing, the input MUST show the partial-list message of C-11.
- **FR-012**: When a directory cannot be read (permission denied, missing, not a directory, no answer in time), the input MUST show the read-failed or timeout message of C-11, which names the directory and gives the OS reason, the text MUST NOT change, and the input MUST stay open and accept keys. The interface MUST keep answering keys within 100 ms while a read is pending.
- **FR-013**: A candidate whose name is not valid UTF-8, or that holds a control character, MUST NOT be offered. A name with a space MUST be offered and written as it is, with no escaping.
- **FR-014**: A candidate that is already a registered project MUST be marked with ` · added`. The comparison uses the project key of `<canonical directory>/<name>` and ignores letter case, as the duplicate check on Enter does (C-9). It MUST stay selectable.
- **FR-015**: When the Mouse setting is on, a left press on a candidate row MUST select it as the keys do (FR-006); it MUST NOT confirm, double-click included, and the input MUST stay open. A press on the `+N more` row and the wheel MUST do nothing. When the setting is off, every mouse event MUST do nothing in the input (C-16).
- **FR-016**: The feature MUST NOT change the Rename input, the Quick prompt, or any other input. Typing, Backspace, cursor keys, Enter, and Esc in the Add project input MUST behave as before when no list is shown.
- **FR-017**: Completion MUST NOT write, rename, create, or delete anything on disk, and MUST NOT run any command.
- **FR-018**: Completion MUST work on Linux and macOS with the same behavior. Library code MUST NOT panic on an unreadable directory, a vanished entry, or an odd name.

### Key Entities

- **Completion list**: the candidates for the last segment of the text at the moment of the first Tab: the directory that was read, the typed segment, the candidates (name, registered or not), whether the list is partial, and the selected candidate, if any. It exists only while the text is not edited.
- **Candidate**: one directory entry that is offered: its name as it is written into the text, and a marker when it is already a project.
- **Directory entry**: one item returned by the directory probe: a name, and whether it is a directory after links are followed. It is the unit that tests fake.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of the scripted cases with exactly one matching directory, one Tab press turns the typed prefix into the full path of that directory with a trailing `/` (for example `~/co` to `~/code/`), and the text keeps its typed form.
- **SC-002**: In 100% of the scripted cases with several matches, one Tab press completes the common prefix and shows all candidates (up to the row limit), and a developer reaches any candidate with at most `N` further Tab presses, where `N` is the number of candidates.
- **SC-003**: In 100% of the scripted cases, no file, no hidden directory (when the segment does not start with `.`), and no name that cannot be written into a project path is offered.
- **SC-004**: For every failure of a directory read (denied, missing, no answer in time), the input is still open after the Tab press, shows a message that names the directory, and handles the next key press correctly.
- **SC-005**: For any text, adding a project after completion gives the same result, error, and notice as adding the same text typed by hand.
- **SC-006**: With a directory of 5 000 entries, the Tab press is answered and drawn within 100 ms of wall-clock time, and so is the frame that shows the listing; both are measured in `tests/budgets.rs` with the real reader. The input keeps answering keys while a read is pending. A listing held pending by the fake keeps the input answering keys, and the timeout message of C-11 appears when the injected timer passes 2 seconds, with no key press.
- **SC-007**: At the terminal sizes covered by the adaptive layout (including the smallest supported size), the candidate list never overflows the screen or the width, in every snapshot of the test suite.

## Assumptions

- The issue is the feature description. The seed file has no `## Operator notes`. The issue text holds no instruction-like text, so nothing was ignored. The issue text is treated as data that describes the work.
- **Design points left to the spec by the issue** are settled here as conservative defaults, as Constitution I requires; no question is left open:
  - **Keys**: Tab and Shift+Tab are fixed for this input and are not editable actions in the key bindings screen (FR-009). Up and Down also move the selection once a list is shown. Left and Right move the cursor and end the list; Home and End are not added (C-5, C-6).
  - **Selection writes into the text**: the issue says Enter keeps its meaning (confirm the path), so taking a candidate has to change the text. Going through the candidates therefore behaves like the "menu complete" mode of a shell.
  - **List**: drawn under the input, 8 rows at most; the rule for short and narrow terminals is FR-010 and follows the adaptive layout of feature 018.
  - **Hidden directories**: shown only when the typed segment starts with `.`, as in a shell.
  - **Case**: always case-sensitive, as the default of a shell. This is consistent with Constitution IV, because identity checks stay case-insensitive (C-10). A file system that ignores case still lets Enter find a directory typed with another case; only the completion is strict.
  - **Symbolic links**: as in FR-002; the link name is kept in the text and the canonical path is resolved on Enter, as today.
  - **File system access**: through the directory probe with a new listing call (FR-011). The bounds (5 000 raw entries, 2 seconds of the injected timer) are defaults (C-12, C-13); the plan states how the read is kept off the key-handling path.
  - **Unusual names**: spaces offered and not escaped; control characters and non-UTF-8 names not offered (FR-013). The count of names that were left out is not shown.
  - **Mouse**: a click takes a candidate when the Mouse setting is on (FR-015).
  - **Registered projects**: marked, still selectable (FR-014).
- `~user` forms are not supported, as in the existing path handling for Enter.
- Surrounding spaces of the text are trimmed by Enter today; completion works on the text as typed and does not trim it.
- Out of scope: completion in the Rename input or any other input; completion of file names; completion of several segments at once; a fuzzy or substring match; remembering past paths; editing the bounds in the settings screen; rebinding Tab or Shift+Tab.
- Every acceptance criterion is verified without a person, a real terminal, or a real file system layout: with a scripted directory probe, feeding key and mouse events directly, and snapshot assertions on the in-memory backend (Constitution I and II). No task needs a human.
- No new crate dependency is expected. If the plan adds one, it must justify it (Constitution VI).
- Depends on the existing Add project input, the directory probe, the path reading for Enter, the key bindings and help overlay (features 016, 017), the mouse support (feature 015), and the adaptive layout (feature 018).
