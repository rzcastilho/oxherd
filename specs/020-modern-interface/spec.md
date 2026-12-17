# Feature Specification: Modern, Colorful Interface

**Feature Branch**: `feature/020-modern-interface`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "Modern, colorful redesign of the oxherd terminal interface, in the style of current LLM harnesses (Claude Code, Antigravity): semantic color roles with truecolor and a 256-color fallback, status colors, decorative text attributes, a header bar, a footer with keycaps, rounded panes, modal overlays, toast notices, a responsive two-pane layout with session cards, an animated Starting spinner, and an animation setting. Delivered in three independent stories: P1 colors with the layout unchanged, P2 chrome, P3 responsive layout. All acceptance criteria are automated checks."

## Clarifications

### Session 2026-12-17

- Q: What does this feature replace? → A (source: 014-settings-screen contract `theme.md` §1–§2): Today every row takes one of four gray pairs (base, selected, summary, notice), and no text attribute is used (T3). This feature replaces the four pairs with a set of named color roles, lets parts of a row take different roles, and allows bold, dim and italic for decoration. Contract 014 `theme.md` is amended; its §3 (terminal signal), §4 (resolution) and §4a (status line, H1–H4) stay in force.
- Q: Does color or a text attribute ever carry meaning? → A (source: 014 T3 "text attributes never carry meaning", NFR accessibility; user decision): No. Every status keeps its symbol and its label, every destructive dialog keeps its words, and every key hint keeps its text. A user who sees no color, or the monochrome mode, loses no information.
- Q: How is the color depth chosen? → A (source: user decision; 014 ST-03 pattern of one launch-time read): Once at launch, from the launch environment. `NO_COLOR` set to any non-empty value: monochrome mode, which draws the current gray look and no text attribute. Else `COLORTERM` equal to `truecolor` or `24bit` (letter case ignored): full RGB. Else: each RGB role is drawn as its nearest color of the xterm-256 range 16–255. The choice is never read again during the run.
- Q: What does the 256-color fallback pick? → A (default): The index of 16–255 with the smallest squared RGB distance to the role's color; a tie takes the lower index. The fallback palette must meet the same contrast rules as the RGB palette (FR-005).
- Q: Does the new animation setting change saved state? → A (source: 014 precedent for adding settings; store at version 13): Yes. The `settings` record gains `animation` (`true`/`false`, default `true`). The saved-state format steps from 13 to 14. Older files load with `animation` = `true` and are not rewritten until the first change, as with earlier steps.
- Q: Which screens get the modal look? → A (user decision): Every screen that is not the main list: the New session form, text entry, every confirmation, the create-failure message, Quick prompt, Help, Settings (with its key-bindings section), Diagnostics, and the final-output view. The main list stays visible, dimmed, behind the modal.
- Q: What is "too small" for the new chrome? → A (source: 018 contract enlarge-message, minimum 30×6; default): The minimum stays 30×6 with the same enlarge message. Between the minimum and 60×12 (either side below), the header bar, the pane borders and the modal borders are not drawn, so the content keeps the rows and columns it has today. From 60×12 up, the chrome is drawn.
- Q: When is the two-pane layout used? → A (user decision; 018 adaptive layout): When the window is at least 100 columns wide and at least 12 rows high. Below 100 columns, one pane shows the current tree list. The switch is decided on every draw from the size alone; selection and scroll stay valid across the switch.
- Q: What moves the selection in the two-pane layout? → A (default keeping 016 key bindings): The same actions as today, in the same tree order. Moving down from the last session of a project goes to the next project header, as in the one-pane list. The right pane shows the sessions of the project that holds the selection. No new key is added.
- Q: How fast does the spinner turn, and how is it tested? → A (constitution II; default): One frame per 100 ms of the injected clock, 10 frames (`⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`). The frame is computed from the clock at draw time, so a test sets the clock and checks the frame. With animation off, or in monochrome mode, the Starting symbol is `◌` as today. The spinner adds no draws: it advances only on the draws that already happen.

### Session 2026-12-17 (clarify)

- Q: How big should a modal box be on a normal window? → A: Short modals (New session form, text entry, every confirmation, create failure, Quick prompt) are `min(body width − 4, 72)` columns wide and as tall as their content plus the border. Long modals (Help, Settings with its key-bindings section, Diagnostics, final output) fill the body minus a margin of 2 columns on each side and 1 row at top and bottom.
- Q: Should the mode pill show in both the header and the footer, or in one place only? → A: Footer only. The footer mode pill is drawn at every size from 30×6 up, so the mode stays visible when the header collapses. The right side of the header shows only the version.
- Q: In the two-pane layout, what should the mouse wheel scroll? → A: The pane under the pointer: the Projects pane or the Sessions pane, by 3 rows a notch as today. Today's rule (contract 015, research MS-08) applies per pane: the selection stays unless the selected row leaves the window of that pane. A selected card that leaves the Sessions pane is replaced by the nearest visible card; when the project that holds the selection leaves the Projects pane, the selection goes to the nearest visible project row. A notch over the preview box or the header does nothing.
- Q: Should toast notices go away on their own after a while, or stay until they are cleared, as notices do today? → A: Same rules as today: a notice stays until today's clearing rule removes it, and the kind order is unchanged. Only the look changes. The level of each notice comes from its kind: damaged state, host lost, state write and host query are errors; missing tools is a warning; session and project notices are information. The icon starts the first line of each notice; its wrapped lines are indented by 2 columns.
- Q: Do the header chip and the Projects counts animate for Starting sessions? → A (planning assumption A-MI8, conservative): No. The Starting chip in the header and the Starting count in the Projects pane keep the static `◌`; only status rows and session cards show the spinner (FR-025).
- Q: What should a mouse click outside an open modal do? → A: Nothing, as today: every mouse event outside Browse mode does nothing and ends a pending double-click (contract 015). This holds for clicks inside and outside the modal and for the wheel. The dimmed list behind a modal never reacts to the mouse.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See status at a glance through color (Priority: P1)

The developer scans the list of sessions. Each status has its own color: Starting is blue, Working is amber, Waiting is coral and bold, Idle is green, and Exited is gray and dim. Project names stand out in the accent color, and branch, tool and time are muted. Key hints in the bottom row show each key as a colored keycap. The layout, the text, and every row position stay exactly as today.

**Why this priority**: Color is the largest visible gain for the smallest risk. Positions do not change, so mouse use, the adaptive rules and every text snapshot stay valid. It also builds the color roles that stories 2 and 3 use.

**Independent Test**: Draw each screen in an in-memory terminal for both themes and all three color depths. Assert the text of every cell equals today's text, and assert the color and attributes of the status, name, metadata and keycap cells.

**Acceptance Scenarios**:

1. **Given** five sessions, one in each status, **When** the list is drawn in the Dark theme with full RGB, **Then** the symbol and label cells of each row take that status's color role, Waiting is also bold, Exited is also dim, and the symbols and labels are as today.
2. **Given** the same list, **When** the color depth is 256, **Then** every drawn color is an index of 16–255 and equals the nearest index of the role's RGB color.
3. **Given** `NO_COLOR` is set at launch, **When** any screen is drawn, **Then** every cell has the colors of today's four gray pairs and no text attribute.
4. **Given** the Light theme, **When** any screen is drawn, **Then** the light role colors are used and every text and background pair meets the contrast rule.
5. **Given** the key summary row, **When** it is drawn, **Then** each key appears as a keycap (key text on the accent background) followed by its action in muted text, and the row's text is the same as today.
6. **Given** a selected row, **When** it is drawn, **Then** it has the selection background across the full width, and it still starts with `> `.
7. **Given** a theme change in Settings, **When** it is committed, **Then** the next draw uses the new colors, and the attached-session status bar follows the rules of contract 014 §4a with the new footer colors.

---

### User Story 2 - A framed, modern screen (Priority: P2)

The developer sees a header bar at the top with the `oxherd` wordmark, chips with the number of sessions per active status, and the version. The list sits in a pane with rounded corners. The bottom row starts with a mode pill (`BROWSE`, `NEW SESSION`, `SETTINGS`, …) followed by keycap hints. Forms, confirmations, Quick prompt, Help, Settings and Diagnostics open as centered modals with rounded borders over the dimmed list. Delete and stop confirmations have a red border. Notices show as toast rows above the footer, each with an icon by level.

**Why this priority**: The frame gives the screen its modern look and makes modes obvious. It depends on the color roles of story 1. It changes row positions, so mouse hit areas and layout tests change with it.

**Independent Test**: Draw each screen at 80×24 and at 60×12 in an in-memory terminal. Assert the header text, the corner and border cells, the footer pill text, the modal position and border role, and the dimmed body. Send mouse presses to each list row and assert the right row is selected.

**Acceptance Scenarios**:

1. **Given** 3 Working and 1 Waiting session, **When** the main list is drawn at 80×24, **Then** row 0 holds the wordmark, `● 3 working`, `◆ 1 waiting` and the version; statuses with zero sessions show no chip, and no mode pill is in the header.
2. **Given** the main list at 80×24, **When** it is drawn, **Then** the list sits inside a border with the corners `╭ ╮ ╰ ╯`, and the last row holds the mode pill `BROWSE` followed by the key hints.
3. **Given** the developer opens the delete confirmation, **When** it is drawn, **Then** it is centered, its border takes the danger role, its text is the same question as today, and the list behind it is drawn in the muted role.
4. **Given** each modal screen (New session, text entry, each confirmation, create failure, Quick prompt, Help, Settings with its key-bindings section, Diagnostics, final output), **When** it is drawn at 80×24, **Then** it is a centered rounded box and every line of today's content is inside it, in the same order.
5. **Given** an error notice and an info notice, **When** they are drawn, **Then** each is a toast row above the footer, with `✖` in the danger role for the error and `ℹ` in the info role for the info.
6. **Given** a window of 59×20, **When** any screen is drawn, **Then** no header, pane border or modal border is drawn, and the text is laid out as today.
7. **Given** the window shrinks below 30×6, **When** it is drawn, **Then** only the enlarge message shows, as today.
8. **Given** the list in a pane, **When** the developer clicks or double-clicks a row, **Then** the result is the same as a click on that row today.

---

### User Story 3 - Projects and session cards side by side (Priority: P3)

On a wide window (100 columns or more), the developer sees two panes: a **Projects** sidebar on the left with each project's fold sign, name, counts and badges, and a **Sessions** pane on the right with the sessions of the selected project as two-row cards. Row 1 of a card holds the status pill and the name; row 2 holds tool, branch and time in status in muted text. The preview of the selected session shows under the cards in its own box. A Starting session shows a turning spinner when animation is on. On a narrower window, the one-pane tree list of story 2 shows.

**Why this priority**: The two-pane layout uses wide windows well, but it is the largest change and needs stories 1 and 2 first.

**Independent Test**: Draw the main list at 120×30 and 80×24 with an injected clock. Assert the pane layout, the card rows, the spinner frame for given clock values, and the selected target after mouse presses on sidebar rows and card rows at both widths.

**Acceptance Scenarios**:

1. **Given** 2 projects, one with 3 sessions, **When** the main list is drawn at 120×30, **Then** a Projects pane and a Sessions pane are drawn, and the Sessions pane holds 3 cards of 2 rows each for the selected project.
2. **Given** the same state at 99×30, **When** it is drawn, **Then** one pane shows the tree list.
3. **Given** the selection on the last session of project A in the two-pane layout, **When** the developer moves down, **Then** the selection goes to the header of project B, the sidebar marks B, and the Sessions pane shows B's sessions.
4. **Given** a click on any row of a card at 120×30, **When** it is handled, **Then** that card's session is selected; a double-click attaches as a double-click does today. A click on a sidebar row selects that project.
5. **Given** a Starting session, animation on, and the clock at `t` ms, **When** it is drawn, **Then** the symbol is frame `(t / 100) mod 10` of `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`, and the label is `Starting`.
6. **Given** animation off in Settings, **When** a Starting session is drawn, **Then** the symbol is `◌`.
7. **Given** a folded project, **When** it is selected in the sidebar, **Then** the Sessions pane says the project is folded and names the key that unfolds it.
8. **Given** the developer turns animation off, quits, and starts the manager again, **When** Settings opens, **Then** animation shows off.
9. **Given** a Projects pane longer than its window and the pointer over it at 120×30, **When** the wheel turns one notch down, **Then** the Projects pane scrolls 3 rows, the Sessions pane does not move, and the selection stays when it is still in view.

---

### Edge Cases

- `COLORTERM=truecolor` and `NO_COLOR` are both set: monochrome mode wins (FR-003).
- `NO_COLOR` is set to an empty value: it is ignored, as the `NO_COLOR` convention says.
- The terminal reports no clear brightness and theme is `system`: Dark, as today (contract 014 §4).
- A role's nearest 256 index fails the contrast rule: the palette definition fails its unit test, so the build fails; no runtime adjustment is made.
- A modal's content is taller or wider than the window: the modal takes the whole body area with its border, and its content scrolls or clips by the rules it has today.
- A project has no sessions in the two-pane layout: the Sessions pane shows today's `no sessions · <key> New session` hint.
- The Unassigned group in the two-pane layout: it is a sidebar entry named `Unassigned` with its count, and its sessions show as cards with no tool or branch.
- The window crosses 100 columns while a session is selected: the same session stays selected and on screen.
- The clock goes backwards: the spinner frame is computed from the value given, so it shows an earlier frame; nothing fails.
- An attached session: the agent owns the screen; only the tmux status bar uses the new colors.
- A saved-state file of version 14 read by an older oxherd: it is a newer file and is left untouched, as before.

## Requirements *(mandatory)*

### Functional Requirements

**Color roles and depth (Story 1)**

- **FR-001**: The interface MUST define thirteen named color roles: background, surface, alternate surface, border, focused border, text, muted text, accent, alternate accent, success, warning, danger, info. The Dark and Light themes MUST each give every role one RGB color.
- **FR-002**: The interface MUST choose one color depth at launch from the launch environment, by the rule in Clarifications. It MUST NOT read the environment again during the run.
- **FR-003**: In monochrome mode, every cell MUST take one of today's four gray pairs of the active theme, by the role mapping of contract 014 §2, and no text attribute.
- **FR-004**: At 256-color depth, every drawn color MUST be the nearest index of 16–255 to the role's RGB color.
- **FR-005**: In both themes and at both color depths, every text role on every background role it is drawn on MUST have a contrast ratio of at least 4.5:1, and every border role on its background MUST have at least 3:1.
- **FR-006**: Each status MUST take its color role: Starting info, Working warning, Waiting danger and bold, Idle success, Exited muted and dim. The status symbol and label MUST stay as today in every mode.
- **FR-007**: Project names MUST be drawn in the accent role and bold. Tool, branch, location and time in status MUST be in the muted role. Flags (`?`, `slow start`, `reduced status`, `missing`, `no isolation`, `! waiting`) MUST be in the warning role.
- **FR-008**: Each key hint MUST show its key as a keycap (background role on the accent background, bold; text role ink cannot meet FR-005 against the accent, research MI-04) followed by its action in the muted role.
- **FR-009**: The selected row MUST have the surface background across its full width and keep its `> ` marker (Story 1) or the accent edge of FR-016 (Stories 2 and 3).
- **FR-010**: Bold, dim and italic MUST be used only as decoration. Every fact a cell shows MUST also be readable from its text.
- **FR-011**: The status bar of an attached session MUST use the footer colors: `#RRGGBB` values at full RGB depth, `colourN` at 256 depth, and today's values in monochrome mode. Contract 014 §4a H1–H4 MUST keep holding.

**Chrome (Story 2)**

- **FR-012**: From 60×12 up, the first row MUST be a header bar with the `oxherd` wordmark (a two-color gradient of accent and alternate accent at full RGB depth, accent elsewhere), one chip per status with at least one session (symbol, count, lowercase label, in the status's role), and the version on the right. The header MUST NOT show the mode pill.
- **FR-013**: From 30×6 up, at every size, the last row MUST hold the mode pill (the current mode in uppercase, background role on the accent background, bold) followed by the key hints of FR-008.
- **FR-014**: From 60×12 up, the main list MUST be inside a border with rounded corners in the border role.
- **FR-015**: From 60×12 up, every screen listed in Clarifications as a modal MUST be drawn as a centered box with rounded corners over the main list, which is drawn in the muted role. Delete and stop confirmations (project, session, Unassigned) MUST use the danger role for the border; the others MUST use the focused border role. The modal's content MUST be today's content, in the same order. Short modals (New session, text entry, confirmations, create failure, Quick prompt) MUST be `min(body width − 4, 72)` columns wide and as tall as their content plus the border. Long modals (Help, Settings including its key-bindings section, Diagnostics, final output) MUST fill the body minus 2 columns on each side and 1 row at top and bottom.
- **FR-016**: From 60×12 up, the selected row MUST start with an accent edge `▌` in place of `> `.
- **FR-017**: Notices MUST be drawn as rows above the footer, each starting with an icon by level: `✖` danger for errors, `⚠` warning for warnings, `ℹ` info for information. The level MUST come from the notice kind (Clarifications). The icon MUST start only the first line of a notice, and its wrapped lines MUST be indented by 2 columns. The notice text, the kind order and the rules that add and clear notices MUST be today's; no notice goes away on a timer.
- **FR-018**: Below 60×12 (either side) and from 30×6 up, the header, the borders and the edge MUST NOT be drawn, and the text MUST be laid out as in Story 1, except the footer mode pill of FR-013. Below 30×6 the enlarge message of contract 018 MUST be shown, as today.
- **FR-019**: A mouse press MUST hit the row that is drawn at its position in the current layout, so clicks and double-clicks act on the same targets as today. While a modal is open, every mouse event MUST do nothing and end a pending double-click, as in today's non-Browse modes.

**Responsive layout (Story 3)**

- **FR-020**: At 100 columns or more and 12 rows or more, the main list MUST show a Projects pane and a Sessions pane side by side. The Projects pane MUST take 30% of the width, at least 24 and at most 40 columns.
- **FR-021**: Each project row in the Projects pane MUST show the fold sign, the name, the counts of Starting, Working, Waiting, Idle and Exited, and the badges of FR-007. Names and counts MUST be cut by the rules of contract 018 when they do not fit.
- **FR-022**: The Sessions pane MUST show the sessions of the project that holds the selection as cards of two rows: row 1 the status symbol and label (FR-006) and the name; row 2 the tool, the location and the time in status, in the muted role, dropped right to left when they do not fit.
- **FR-023**: The preview of the selected session MUST be shown under the cards in a box in the alternate surface role, cut by the preview rules of today.
- **FR-024**: Selection movement MUST follow today's tree order in both layouts. Switching layout MUST keep the selection and keep the selected row on screen.
- **FR-024a**: In the two-pane layout, a wheel notch MUST scroll only the pane under the pointer, by today's step. The selection MUST stay unless the selected row leaves that pane's window; then it MUST go to the nearest visible card (Sessions pane) or the nearest visible project row (Projects pane). A notch elsewhere MUST do nothing.
- **FR-025**: When animation is on and color is not monochrome, a Starting session's symbol MUST be the spinner frame of the injected clock (Clarifications). Otherwise it MUST be `◌`.
- **FR-026**: Settings MUST offer `animation` with the values on and off. The value MUST be saved, and a change MUST take effect at the next draw.
- **FR-027**: The saved-state format MUST step to version 14 with `settings.animation`. Files of version 13 or lower MUST load with animation on and MUST NOT be rewritten until the first change.

### Key Entities

- **Color role**: A named meaning (for example "danger") with one RGB color per theme. Drawn as RGB, as a 256 index, or mapped to a gray pair, by the color depth.
- **Color depth**: Full RGB, 256, or monochrome. Chosen once at launch.
- **Mode pill**: The name of the current screen mode, shown at the start of the footer only.
- **Session card**: Two rows in the Sessions pane that show one session.
- **Animation setting**: On or off; saved in the settings record.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For every screen kind, both themes and all three color depths, 100% of the text, background and border pairs drawn meet the contrast rule of FR-005 (checked over every drawn cell).
- **SC-002**: In Story 1, the text of every cell of every existing screen test equals today's text (0 changed characters).
- **SC-003**: In every color depth, the five statuses can be told apart by their symbol and label alone: 5 distinct symbol and label pairs on every screen that shows statuses.
- **SC-004**: In monochrome mode, 100% of cells use today's four gray pairs and no text attribute.
- **SC-005**: Mouse presses on every drawn list row, card row and sidebar row select the drawn target at widths 80 and 120 (100% of rows checked).
- **SC-006**: The spinner shows the expected frame for 10 consecutive clock values 100 ms apart (10 of 10).
- **SC-007**: A theme or animation change is visible at the first draw after it is committed.
- **SC-008**: No change to any draw adds wall-clock waits or extra draws: the existing draw and attach time budgets keep passing.

## Assumptions

- Terminals that do not report `COLORTERM` support at least 256 colors; a terminal with fewer colors shows approximate colors, and meaning stays readable through symbols and labels.
- The rounded corner characters `╭ ╮ ╰ ╯`, the braille spinner, `▌`, `✖`, `⚠` and `ℹ` are one column wide in supported terminals.
- The `oxherd` version shown in the header is the build version.
- Colors are fixed per theme; user-defined colors and more themes are out of scope.
- The attach screen belongs to the agent; only the tmux status bar is restyled.
- Contracts amended by this feature: 014 `theme.md` (§1, §2, T2, T3, P1, P2, P3), 015 `main-screen-mouse.md` (hit geometry), 018 `row-layout.md` (chrome and two-pane rules). Their other guarantees stay.

### Out of autonomous scope

- A person's visual review of the new look in a real truecolor terminal and in a 256-color terminal, in both themes. No task waits on it; every acceptance criterion above has an automated check.
