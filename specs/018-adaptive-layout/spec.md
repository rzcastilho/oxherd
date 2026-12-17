# Feature Specification: Adaptive Layout for Small Terminals

**Feature Branch**: `feature/018-adaptive-layout`

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/004-personalization/005-adaptive-layout.md (id 005, adaptive-layout). Use SPECIFY_FEATURE_DIRECTORY=specs/018-adaptive-layout. Use GIT_BRANCH_NAME=feature/018-adaptive-layout — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-16

- Q: What is already built, and what does this slice add? → A (source: 005-live-status-claude-code FR-020, FR-021, US5 and its "Minimum size" assumption; 003-sessions FR-015 and its resize scenario): Earlier slices already drop columns in the order time in status, then tool, then branch, truncate names, branches, and preview lines with `…` by display width, and forward a resize to an attached agent. They explicitly deferred the minimum-size message (EC-2.5). This slice adds that message and its restore, makes the narrowing and the wide-character rules a verified contract at every size from the minimum up, adds the short-window rules, and proves the resize-while-attached path end to end. It does not change the column order, the row contents, or the truncation rules.
- Q: What is the minimum size? → A (source: source file "Below a minimum size", NFR-5.4 "usable at 80 columns by 24 rows"; default, no number in the source): 30 columns by 6 rows. 30 columns is the smallest width at which a session row keeps its marker, status symbol, the longest label (`Starting`), and a name cut to at least `…` plus a few characters; 6 rows holds a project header, one session row, the notices, and the key summary. The list is shown when the width is at least 30 and the height is at least 6; the message is shown when either is smaller. The two numbers are defined in one place, so a later slice can change them together.
- Q: What exactly does the message say and where does it appear? → A (source: source file "a single message asking the user to enlarge the window"; default): The message replaces the whole main screen (list, notices, and key summary), so it is the only thing shown. Text: `Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit key> to quit.` with the real current size and the Quit key in force (see the clarify-review session below). It is centered in the window, wraps at word boundaries, and is clipped at the right and bottom edges when even the wrapped text does not fit (a 1×1 window shows what fits). The first words, `Window too small`, are what remains visible in the smallest windows. It is plain text in the theme's normal text role: nothing in it depends on color.
- Q: What can the user do while the message is shown? → A (source: source file "restores the list as soon as there is room"; constitution IV, destructive actions need a visible target; conservative default): Nothing changes except through Quit and the force-quit: the Quit key and `Ctrl+C` behave as on the list (sessions keep running). Every other key does nothing and shows no notice, and mouse input does nothing. This prevents acting on a row the user cannot see.
- Q: Does the manager keep working behind the message? → A (source: constitution III, 006 attention bell; default): Yes. Status refresh, the Waiting bell (as the setting allows), time in status, session discovery, and saved state continue exactly as with the list visible. Only the drawing differs. The selection, folded projects, and list scroll position are untouched, so widening the window shows the list with the same selection (and the selected row on screen).
- Q: Does the message apply to forms, Settings, the help overlay, confirmations, and other screens? → A (source: source file "replaces the list"; 014, 016, 017 each own their layout; conservative default): No. The message replaces the main list view in its browse state only. A form, text entry, confirmation, Quick prompt input, Settings, the key-bindings section, the help overlay, or a final-output view keeps the layout and the size rules it already has, including when the window is below the minimum.
- Q: How are short windows handled above the minimum height? → A (source: persona "Small terminal"; 005 US5-1 "the selected row stays on screen"; default): Existing behavior is kept and made a contract: the list scrolls so the selected row is always visible; the selected session's preview lines are dropped from the bottom when there is no room (never the rows themselves); notices and the key summary keep their rows, and the key summary is clipped at the right edge rather than wrapped. At 6 rows the list shows at least the selected row.
- Q: Is column dropping decided for the whole list or per row? → A (source: shipped 005 behavior; default): Per row, by whether that row's full text fits, so a short-named session can still show a column that a long-named session has lost. The order is always the same: time in status, then tool, then branch (the location column `project dir` or `workspace removed` drops with the branch), and only then is the name cut. Status symbol, label, and name never drop.
- Q: What does "wide characters never break alignment" mean when rows are not a table? → A (source: NFR-6.2; default): Every measurement uses display width (a wide character counts as two columns, a combining mark as zero, an emoji sequence as one cluster). Consequences, all testable: no row is wider than the list area after layout, a cut never splits a wide character or cluster, the columns after the name start where the measured width puts them, and a row with CJK text and a row with ASCII text of the same display width lay out identically.
- Q: Does this slice add a setting, saved state, or logging? → A (source: scope boundary "No user-configurable column choice or order"; constitution VI): No. No setting, no saved-state change, no format version change, no log. The layout is derived from the window size on every draw.

### Session 2026-12-16 (clarify review)

- Q: The message hides the key summary, but NFR-5.5 says "Primary key hints are always on screen". Which wins? → A (source: NFR-5.5 and EC-2.5 "a single message"; 016 US5 "messages name the keys in force"; default reconciling both): The single message carries the Quit hint as its last sentence: `Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit key> to quit.` `<quit key>` is the first key bound to Quit, named as in the key summary (default `q`; Quit always has a key, 016 FR-007). No other hint is shown. This replaces the earlier "Quit is not advertised" assumption (A-4).
- Q: How is the message wrapped, centered, and clipped exactly? → A (source: existing `wrap` helper used by notices and dialogs; default): The text is wrapped to the window width with the same rule as notices (break at spaces; a word wider than the window is split by display width, never inside a wide character). Each line is centered horizontally at column `floor((width - line width) / 2)`; the block starts at row `floor((height - line count) / 2)` when it fits. When there are more lines than rows, the first `height` lines are shown from row 0 and the rest are not drawn. So the visible text always starts with `Window too small` (or its first characters when the window is narrower than a word).
- Q: Which "main list" states does the message replace? → A (source: FR-015 below; 001 empty-state hint): The browse state of the main screen, including the empty-state hint shown when there are no projects and no Unassigned rows. The message is decided on each draw from the window size alone.
- Q: A row with `reduced status` or `stopping…` cannot fit at 30 columns even with the name cut to `…` (for example `> ` + indent + `● Working reduced status` alone is 32 columns). What gives way? → A (source: source file "status symbol, label, and name always remain"; 005 FR-020 "`?`/`slow start` … are never dropped"; default): The narrowing continues after the name is cut to `…`, in this order: `  stopping…` is dropped, then the ` reduced status` flag is dropped. `?` and `slow start` are never dropped (they fit at 30 columns with the name as `…`). At every step the name takes all room left after the other parts, cut with `…`. Rows that fit before these steps are unchanged. Unassigned rows need no extra step: their widest head plus `…` plus `  stopping…` is 29 columns.
- Q: Project header rows cannot keep all counts at narrow widths (the count tail alone is about 55 columns). What happens? → A (source: shipped `header_line` and 005 FR-020 "anything still too wide is clipped at the right edge"; FR-021 of this slice "unchanged"; conservative default): Existing behavior is kept and made a contract: the project name is cut first, down to `…`; what is still too wide (the right part of the counts and flags) is clipped at the right edge, never wrapped. The header tail keeps its current order. A later slice may compact the header; this one does not change it.
- Q: At 6 rows, notices can take every row and hide the list. How are rows shared? → A (source: 005 FR-017 "the preview never hides the selected row"; US3 of this slice; default): The key summary keeps its one row, the list keeps at least one row (the selected row), and the notice area gets the rest up to the lines it needs. When the notices need more rows than are left, their first lines in the existing kind order are shown and the rest are not drawn until there is room. Above that, rows are shared as today.
- Q: What size does the agent get while attached? → A (source: 003 FR-015; existing test `resize_while_attached_reaches_the_agent`): The window width and the window height minus the one-row attach status line. The enlarge message never applies while attached: the attached screen belongs to the agent, whatever the size. On detach, FR-019 applies.
- Q: SC-005 uses 500 milliseconds; how is that checked without wall-clock races (constitution II)? → A (source: constitution II and its performance budgets; existing e2e polling helper): The end-to-end test waits for the fake agent's recorded size with the existing bounded polling helper (no fixed sleep); 500 ms is the attach/detach budget the wait must meet, and failing to see the size before the helper's deadline fails the test.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read every session in a narrow pane (Priority: P1)

The developer keeps the manager in a narrow side pane next to their editor. As the pane gets narrower, each row gives up its least important columns in a fixed order and keeps the status symbol, the label, and the name. Long names, branches, and preview lines are cut with an ellipsis and never wrap. Project names in any script, including CJK, lay out correctly.

**Why this priority**: A side pane is the main reason for this slice. If the status cannot be read there, the manager fails its core job.

**Independent Test**: Render the list in an in-memory terminal at widths from 30 to 200 with sessions of several tools, locations, name lengths, and scripts (ASCII, CJK, emoji, combining marks). Assert snapshots and invariants: no row wider than the area, no wrap, the drop order, and the three always-present parts.

**Acceptance Scenarios**:

1. **Given** a session whose full row (marker, status, name, tool, branch, time in status) needs between 61 and 80 columns and whose row without the time in status needs at most 60 columns, **When** the window is 80 columns wide, **Then** every column shows; **When** it shrinks to 60 columns, **Then** the time in status is gone and the tool, branch, status symbol, label, and name still show.
2. **Given** the same row, **When** the window shrinks further, **Then** the tool disappears next, then the branch; the status symbol, label, and name remain at every width down to the minimum.
3. **Given** a name longer than the room left after the status, **When** the row is laid out, **Then** the name is cut to fit and ends with `…`, and nothing wraps to a second line.
4. **Given** a project named with wide characters (for example `日本語プロジェクト`) and a session named likewise, **When** the list is shown at 80, 60, 45, and 30 columns, **Then** no row exceeds the width, no wide character is split, and the columns after the name sit where the display width puts them.
5. **Given** a session preview line longer than the width, **When** it is shown, **Then** it is cut with `…` and does not wrap.
6. **Given** two sessions whose names differ only in script but have the same display width, **When** the list is shown, **Then** their rows lay out identically.

---

### User Story 2 - Be told to enlarge a window that is too small, and get the list back (Priority: P1)

When the window is smaller than the minimum, a list that is clipped to nothing would hide statuses silently. The manager replaces the list with one message asking for a larger window and, as soon as the window is large enough, shows the list again with the same selection.

**Why this priority**: Without the message, the smallest windows look broken or empty. It is the only new visible behavior of this slice.

**Independent Test**: Render at 80×24, then resize the in-memory terminal to 29×24, 30×5, 1×1, and back to 80×24, with a selected session, a folded project, and a scrolled list. Assert the message text and position at each too-small size, the list and the same selection after restoring, and that keys other than Quit change nothing while the message shows.

**Acceptance Scenarios**:

1. **Given** the list at 60 columns with the columns already dropped, **When** the window shrinks below 30 columns or below 6 rows, **Then** the list is replaced by the single message `Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press q to quit.` (with the current Quit key), centered, with no list, notice, or key summary visible.
2. **Given** the message is shown, **When** the window is widened to at least 30×6, **Then** the list returns at once with the same selected row on screen, the same folded projects, and the same list position.
3. **Given** the message is shown, **When** the user presses any key other than Quit or `Ctrl+C`, or uses the mouse, **Then** nothing changes and nothing is sent to any session.
4. **Given** the message is shown, **When** the Quit key is pressed, **Then** the manager quits as from the list and every session keeps running.
5. **Given** the message is shown and a session starts Waiting, **When** the bell setting is on, **Then** the bell rings as it would with the list visible, and the row shows Waiting when the list returns.
6. **Given** a window of exactly 30×6, **Then** the list is shown; **Given** 29×6 or 30×5, **Then** the message is shown.
7. **Given** a window so small that the message does not fit (for example 10×2), **Then** the message is clipped at the edges, starts with `Window too small`, and never wraps outside the window or crashes.

---

### User Story 3 - Keep the selected session visible in a short window (Priority: P2)

The developer keeps the manager in a window that is wide but only a few rows tall, such as a strip above an editor. The selected row and the key summary stay visible, and the list scrolls to follow the selection.

**Why this priority**: It completes the "short window" half of the small-terminal persona, after the width rules and the message.

**Independent Test**: Render with 12 sessions at heights 24, 12, 8, and 6 and move the selection to the first, middle, and last row. Assert that the selected row is on screen, the preview lines are dropped before rows, and the key summary line is never wrapped.

**Acceptance Scenarios**:

1. **Given** more rows than the height, **When** the selection moves to any row, **Then** that row is on screen.
2. **Given** a selected session whose preview needs more lines than are free, **When** the list is drawn, **Then** the preview lines are cut from the bottom and no session row is hidden to make room for them.
3. **Given** a height of exactly 6 rows, **Then** the selected row and the key summary line are shown, and notices take the rows left; **Given** notices that need more than 4 rows at that height, **Then** their first 4 lines show, the selected row stays on screen, and the key summary stays on the last row.

---

### User Story 4 - Resize while attached and get a correct list on detach (Priority: P2)

The developer attaches to a session, then resizes the window or moves the pane. The agent tool sees the new size right away, and on detach the list is laid out for the size the window has then.

**Why this priority**: Resizing is common in a side pane, and a stale size would break both the agent's screen and the list. The path already exists, so this story proves it end to end.

**Independent Test**: With a fake agent that records the size it is given, attach at 80×24, resize to 100×30, then to 50×20, assert the agent received each size (the window width, and the window height minus the one-row attach status line), detach, and assert the list is laid out for 50×20. Repeat with a detach at a size below the minimum and assert the message shows, then widen and assert the list returns.

**Acceptance Scenarios**:

1. **Given** an attached session, **When** the window is resized (to any size, including one below the minimum), **Then** the agent receives the new width and the new height minus the attach status line, and no enlarge message is drawn while attached.
2. **Given** a resize happened while attached, **When** the user detaches, **Then** the list is laid out for the current window size, not the size at attach time, with the same selection.
3. **Given** the window is below the minimum when the user detaches, **Then** the enlarge message is shown, and the list returns when the window is enlarged.

---

### Edge Cases

- A window resized many times in quick succession (a drag): each draw uses the current size only; the last size wins and no intermediate state is kept.
- The window is exactly at the minimum width with a name longer than the room: the name is cut to `…` plus as many characters as fit; the row is not wider than the area.
- A name or branch whose last visible character would be half of a wide character: the cut is made one column earlier and `…` follows; the wide character is not split.
- A zero-width window or zero-height window: nothing is drawn and nothing crashes; when a size comes back, the next draw shows the message or the list as the size dictates.
- The terminal reports a size larger than the content (200×60): rows show every column and nothing stretches or centers unexpectedly.
- The window is below the minimum and a form, confirmation, or Settings is open: that screen keeps its own layout (it is not replaced by the message).
- The Unassigned group's rows (no tool or branch) narrow by dropping the time first, then cutting the name, exactly as before.
- A row that carries `?`, `slow start`, `reduced status`, or `stopping…`: those stay with the status and name, and the name is cut first. Only when the name is already `…` and the row still does not fit does `stopping…` drop, then `reduced status` (FR-004). `?` and `slow start` never drop.
- A project header at a narrow width: the name is cut to `…` first, then the counts and flags are clipped at the right edge (FR-005).
- Notices that need more rows than a short window has: the list keeps one row and the key summary its row; the first notice lines show and the rest wait for room (FR-017).
- No projects and no Unassigned rows, below the minimum: the enlarge message replaces the empty-state hint.
- The window is below the minimum and a session exits or is added: nothing is drawn for it; the list returns with the current rows.

## Requirements *(mandatory)*

### Functional Requirements

**Narrowing**

- **FR-001**: Every session row MUST remain readable down to the minimum width: the status symbol, the status label, and the name MUST always be shown (the name possibly cut), and no row MUST be wider than the list area.
- **FR-002**: When a row does not fit, columns MUST be dropped in this fixed order: time in status, then tool, then branch (the location text `project dir` or `workspace removed` drops with the branch); only after all three are gone is the name cut. The order MUST NOT depend on the content, the theme, or any setting.
- **FR-003**: A column MUST be dropped only when the row does not fit with it; at any width where the full row fits, every column MUST show. Dropping MUST be decided per row.
- **FR-004**: Status flags (`?`, `slow start`, `reduced status`) and `stopping…` MUST stay with the row while the row fits with the name cut; the name MUST be cut (down to `…`) before any of them gives way. When the row still does not fit with the name as `…`, `  stopping…` MUST be dropped, then the ` reduced status` flag; `?` and `slow start` MUST never be dropped. After each step the name MUST take all room left, cut with `…`.
- **FR-005**: Project header rows and the Unassigned group header MUST cut the name first, down to `…`; what is still too wide (the right part of the counts and flags) MUST be clipped at the right edge and MUST NOT wrap. The order and content of the header tail MUST be unchanged.
- **FR-006**: A name, branch, or preview line that is too wide for its space MUST be cut with `…` and MUST NOT wrap to another line.

**Wide text**

- **FR-007**: All widths MUST be measured in display width, so that a wide character counts as two columns, a combining mark as zero, and an emoji sequence as one unit. A cut MUST NOT split a wide character or a cluster.
- **FR-008**: A row containing wide characters MUST lay out its later columns where the display width puts them, and MUST be wider than the list area in no case; two rows of equal display width MUST lay out identically regardless of script.

**Minimum size**

- **FR-009**: The minimum size MUST be 30 columns by 6 rows. The list MUST be shown when the window is at least that size in both directions.
- **FR-010**: When the window is smaller than the minimum in either direction, the manager MUST replace the main list screen with a single message asking the user to enlarge the window, in the form `Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit key> to quit.`, where `<quit key>` is the first key bound to Quit as named in the key summary (default `q`). The text MUST be wrapped with the notice wrapping rule, each line centered at column `floor((width - line width) / 2)`, the block starting at row `floor((height - line count) / 2)`. Nothing else MUST be shown on that screen. This also replaces the empty-state hint.
- **FR-011**: When the wrapped message has more lines than the window has rows, the first `height` lines MUST be shown from row 0 and the rest not drawn, so the visible text starts with `Window too small` (or its first characters); nothing MUST be drawn outside the window and the draw MUST NOT fail, down to 1×1 and 0×0.
- **FR-012**: The message MUST be restored to the list in the first draw after the window reaches the minimum size, with the selection, folded projects, and list position unchanged and the selected row on screen.
- **FR-013**: While the message is shown, only the Quit key and `Ctrl+C` MUST act, as on the list; every other key and all mouse input MUST do nothing, send nothing to any session, and show no notice.
- **FR-014**: While the message is shown, the manager MUST keep refreshing statuses, discovering sessions, ringing the Waiting bell as the setting allows, and saving state exactly as with the list visible.
- **FR-015**: The message MUST apply only to the main list in its browse state. Forms, text entries, confirmations, the Quick prompt input, Settings, the key-bindings section, the help overlay, and final-output views MUST keep their own layout and size rules.
- **FR-016**: The minimum width and height MUST be defined in one place.

**Short windows**

- **FR-017**: Above the minimum height, the list MUST keep the selected row on screen after every selection change and every resize. Preview lines MUST be cut from the bottom before any session row is hidden. The key summary MUST keep the last row, be clipped at the right edge, and MUST NOT wrap. The list area MUST keep at least one row; the notice area MUST get at most the rows left after the list's one row and the key summary, showing the first notice lines in the existing kind order and leaving the rest undrawn until there is room.

**Resize while attached**

- **FR-018**: While a session is attached, every window resize MUST reach the agent tool with the new width and the new height minus the one-row attach status line, at any window size. The enlarge message MUST NOT be drawn while attached.
- **FR-019**: On detach, the list (or the enlarge message) MUST be drawn for the window size at that moment, with the same selection.

**Scope and state**

- **FR-020**: The layout MUST be derived from the window size on every draw. This slice MUST NOT add a setting, change the saved state or its version, add logging, or let the user choose or reorder columns.
- **FR-021**: Column order, row contents, and truncation rules defined by earlier slices MUST be unchanged at widths where they already fit; behavior below the minimum size is replaced by the message (FR-010).

### Key Entities *(include if feature involves data)*

- **Window size**: The current width and height of the terminal in columns and rows. It is read on every draw and never saved.
- **Minimum size**: The smallest window, 30 columns by 6 rows, at which the list is shown. Below it, the enlarge message is shown.
- **Row column**: One droppable part of a session row: time in status, tool, or branch (with its location text). Status symbol, label, and name are not droppable.
- **Enlarge message**: The single message shown in place of the list when the window is below the minimum size. It carries the minimum size, the current size, and the Quit key in force.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: At every window width from 30 to 200 columns, 100% of tested rows (ASCII, CJK, emoji, and combining-mark names, all tools and locations, all five statuses) show the status symbol, label, and name, are no wider than the window, and never wrap.
- **SC-002**: Across all tested widths, columns disappear in the order time in status, tool, branch in 100% of cases, and never reappear out of order as the width decreases.
- **SC-003**: The enlarge message appears in the first draw after the window drops below 30×6, and the list appears in the first draw after the window reaches 30×6, in 100% of tested resize sequences, with the same selected session before and after in 100% of them.
- **SC-004**: With the message shown for any length of time, 0 keys other than Quit and `Ctrl+C` change the manager's state or reach a session, and the Waiting bell still rings once for a status change as it does with the list visible.
- **SC-005**: After a resize while attached, the fake agent records the new size (width, height minus the status line) within the 500-millisecond attach budget, observed with the existing bounded polling helper and no fixed sleep, in 100% of tested attaches, and the list on detach is laid out for the final size in 100% of them.
- **SC-006**: A developer using an 80×24 window or a 30-column side pane can read the status of all sessions in their project without scrolling sideways or enlarging the window, as verified by a render at each size showing every session's status symbol and label.
- **SC-007**: Resizing the window down to 1×1 and back never crashes the manager and never changes any saved state: the state file is byte-identical before and after a resize sequence that changes no session.

## Assumptions

- **A-1**: The minimum size of 30×6 is a conservative default, since the source gives none. It is defined in one place (FR-016).
- **A-2**: The 80×24 and narrow-pane behavior of rows is already built by earlier slices (005 FR-020, FR-021). This slice verifies it as a contract at every width and does not redesign it. Existing tests that render below 30 columns or 6 rows are updated to expect the enlarge message.
- **A-3**: The message applies to the main list's browse state only (FR-015). Other screens keep the layout rules their own slices defined.
- **A-4**: The key summary is not shown while the message is shown, since the message is the only content. To satisfy NFR-5.5 (primary key hints always on screen), the message itself ends with `Press <quit key> to quit.`; `Ctrl+C` also quits but is not advertised.
- **A-9**: Project header rows are not compacted at narrow widths; their counts are clipped at the right edge as shipped (FR-005). Compacting the header is left to a later slice.
- **A-5**: A resize while attached is already forwarded to the agent by 003 (FR-015). This slice adds an end-to-end check and the detach re-layout guarantee; no new forwarding mechanism is needed.
- **A-6**: The interface is English only (NFR-6.1); the message text is fixed English.
- **A-7**: Tests use an in-memory terminal and a fake agent that records the size it receives. No test needs a real terminal, a real agent tool, or a human (constitution I and II).
- **A-8**: Dropping columns per row, not per list, matches the shipped behavior; rows are not a table, so no cross-row column alignment is promised beyond FR-008.
