# Feature Specification: Quick Prompt and Spawn with Prompt

**Feature Branch**: `feature/007-quick-prompt`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/007-quick-prompt.md (id 007, quick-prompt). Use SPECIFY_FEATURE_DIRECTORY=specs/007-quick-prompt. Use GIT_BRANCH_NAME=feature/007-quick-prompt — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

- Q: What exactly is a "selection dialog" for the warning? → A (source: constitution V, 005 adapter; default): A screen is a selection dialog when the tool's adapter recognizes on it the same numbered-choice cue that 005 uses for Waiting (a run of at least two consecutive options numbered from 1 with exactly one pointer, below a question row). The adapter exposes this as a yes/no answer per screen, pure like `classify`. For Claude Code every recorded Waiting sample (permission, question, choice) is a selection dialog, so the warning shows whenever such a screen is current; Idle, Working, Starting, and unrecognized screens never warn. A tool with no detection adapter never warns. The fake adapter scripts the answer per screen.
- Q: How is "at most once" made testable across restarts and failed saves? → A (source: FR-012, constitution III atomic saves; default): Delivery of a pending prompt follows a fixed order: (1) atomically save the state without that prompt; (2) only if that save succeeded, send the prompt through the session host; (3) if the send fails, put the prompt back as pending in memory, try to save it again, and retry at the next observation (FR-013). If step 1 fails, nothing is sent, the prompt stays pending in memory and in the old saved state, and step 1 is retried at the next observation. So a prompt found in saved state at launch has never been sent, and a crash can lose a prompt but never double it. A test injects a save failure and a crash between steps 1 and 2 and asserts zero or one delivery, never two.
- Q: What happens to a pending prompt when a Starting session goes to Waiting (for example Claude Code's folder-trust dialog in a new workspace) or straight to Working? → A (source: EC-3.7, 005 FR-012/FR-013; default): The prompt stays pending through Waiting and Working and is delivered at the first observation in which the displayed status is Idle. This is the normal spawn path when the agent first asks a setup question: the user answers it (attach or Quick prompt), the agent becomes Idle, then the held prompt is delivered. The same rule applies after a relaunch: the first observation whose displayed status is Idle (whether it changed to Idle in this run or was already Idle) delivers it.
- Q: Can a session that has left Starting but still has a pending prompt take a Quick prompt? → A (default): Yes. FR-009 applies (Working, Waiting, Idle deliver at once) and the pending prompt is unaffected; it is still delivered at the next Idle. The one-pending-prompt refusal of FR-010 applies only while the status is Starting.
- Q: How does the manager know at confirm time that the session has exited, before the next status observation? → A (default): On confirm, the manager first checks with the session host that the session's terminal still exists. If it does not, or the latest observation is Exited, the send is refused with the exited message (FR-025) and nothing is written to the host. A test ends the fake agent after the input opens and confirms before any new observation.
- Q: Which editing keys work in the prompt input and the form's prompt field? → A (source: 002/003 text inputs; default): Printable characters insert; `Backspace` deletes before the cursor; `Delete` deletes at the cursor; `Left`/`Right` move by one character across line breaks; `Up`/`Down` move to the same column of the previous/next line (clamped to its length); `Home`/`End` go to the start/end of the current line; `Ctrl+J` inserts a line break; `Enter` confirms; `Esc` cancels. `Tab` never inserts text (in the form it moves focus; in the input it does nothing); a pasted tab is kept as text. Ctrl and Alt chords other than `Ctrl+J` and `Ctrl+C` do nothing.
- Q: How are pasted line endings and the character limit counted? → A (default): A pasted `\r\n` or lone `\r` becomes one line break (`\n`) before insertion, so the agent receives `\n` line breaks only. The 50,000 limit counts Unicode scalar values (characters), after that normalization and after control characters are dropped; any Unicode text, including wide characters, is accepted (NFR-6.2).
- Q: Where and how big is the prompt input on screen? → A (source: SC-002 "0 screen changes away from the list", edge case 80×24; default): The input is a bordered panel drawn over the bottom of the list area, directly above the key summary; the list stays visible above it. Its first line is `Prompt to "<name>"`; below it the selection warning (when shown) takes one line; then the text area shows up to 5 lines (fewer when the window is short, at least 1) and scrolls vertically to keep the cursor visible; each line scrolls horizontally like the 002 inputs and never wraps. In the New session form, the initial prompt field is the last field, labelled `Initial prompt (optional)`, showing up to 3 lines with the same scrolling.
- Q: Where does the initial prompt sit in the form's `Tab` cycle? → A (default): Last: tool, name, isolated workspace (when enabled), initial prompt, then back to tool; `Shift+Tab` reverses it. Paste goes to the focused text field (name or initial prompt).
- Q: What does `p` do with no row selected (no projects)? → A (source: 003 FR-001 for `n`): Nothing, like `n`. With a session row selected, `p` targets that session (never its project's form).
- Q: What are the exact texts of the new messages? → A (default; replaces "wording belongs to the plan"): see FR-025. Errors, refusals, and warnings follow constitution VII (what happened, what was left unchanged, what to do next); success notices say what happened. None contains prompt text.
- Q: Is a held prompt shown on the session row? → A (default, YAGNI): No row marker. The hold is announced by a notice at send or creation time, and its delivery by a notice (FR-025).
- Q: Can a tool without a detection adapter (Antigravity) hold a pending prompt? → A (source: 005 clarification on tools without adapters): Such a session never shows Starting, so a Quick prompt is delivered at once (its status counts as Working, FR-009). No Antigravity session can be created in this slice, so an initial prompt never targets one.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Answer or instruct an agent from the list (Priority: P1)

A developer sees a session that is Waiting (or Idle) in the list. They select it, trigger **Quick prompt**, and a text input opens. They type or paste the answer or the next instruction, which may span several lines, and confirm. The manager delivers the text to that session exactly as if the developer had typed it in the agent and pressed submit. Focus returns to the list with the same session selected, and the row's status updates through normal detection (for example Waiting becomes Working). The developer never attached and never lost their place.

**Why this priority**: Answering a blocked agent without leaving the list is the product's second core loop (journey J-3, "Quick answer"). It builds directly on the status shown in 005 and is useful on its own.

**Independent Test**: With a fake agent that prints a scripted question screen and records every byte it receives, launch the manager against a private session host and temporary state. Select the Waiting session, feed the Quick prompt key, the text `yes, run the tests` and confirm as key events, render to an in-memory terminal, and assert that the fake agent received exactly that text followed by one submit, that the list is shown again with the same row selected, and that the row follows the fake agent's next scripted screen to Working.

**Acceptance Scenarios**:

1. **Given** a Waiting session is selected, **When** the user triggers Quick prompt, types `yes, run the tests`, and confirms, **Then** the agent receives `yes, run the tests` and one submit, the list is shown with the same session selected, and the row moves to Working once the agent's screen shows it.
2. **Given** the input is open, **When** the user pastes text containing line breaks, or types line breaks, **Then** the input shows every line, and the agent receives all lines as one prompt followed by a single submit; line breaks inside the text never submit early.
3. **Given** the text contains characters a shell would expand or interpret (`$HOME`, backticks, `;`, `&&`, `*`, quotes, a leading `/` or `!`), **When** the user confirms, **Then** the agent receives those characters unchanged; nothing is expanded, run, or interpreted by the manager.
4. **Given** the input is open with text, **When** the user cancels, **Then** the input closes, nothing is sent, the text is discarded, and the next time the input opens it is empty.
5. **Given** an Idle session is selected, **When** the user sends a prompt, **Then** the agent receives it and the row moves to Working through normal detection.
6. **Given** a Working session is selected, **When** the user sends a prompt, **Then** it is delivered at once, without waiting for the agent to finish its turn; what the agent does with it is the agent's decision.
7. **Given** the user confirms an empty prompt (no text, or only spaces and line breaks), **Then** nothing is sent and the input closes.
8. **Given** a prompt was sent or cancelled, **Then** the manager holds no copy of the text in its saved state, its logs, or its messages.

---

### User Story 2 - Spawn a task with a prompt in seconds (Priority: P1)

The developer selects a project header and triggers **Quick prompt**. The New session form opens with the cursor in a new fourth field, the optional initial prompt. They type the task, confirm, and the session appears as Starting. When the agent is ready, the manager delivers the prompt and the row becomes Working. Without a prompt, the row becomes Idle as before. The developer repeats this to fan out several tasks one after another.

**Why this priority**: Fan-out of new tasks is the third need the slice exists for (journey J-2). It can be tested without Story 1, and together they complete Quick prompt.

**Independent Test**: With a fake agent that shows a scripted startup screen, then a scripted ready screen, and records the bytes it receives, select a project header, feed the Quick prompt key, a prompt, and confirm. Assert the row is Starting while the startup screen shows and nothing has reached the agent, then, after the ready screen shows, that the agent received the prompt and the row is Working.

**Acceptance Scenarios**:

1. **Given** a project header is selected, **When** the user triggers Quick prompt, **Then** the New session form opens with four fields (tool, name, isolated workspace, initial prompt) and the cursor in the prompt field.
2. **Given** the form is open from Quick prompt with a prompt typed, **When** the user confirms, **Then** the session appears as Starting, is selected, and the prompt is held; once the agent is ready the prompt is delivered, exactly as in Story 1, and the row moves to Working.
3. **Given** the form is open with an empty initial prompt, **When** the user confirms, **Then** the session is created as before and its row becomes Idle once the agent is ready; no input is ever sent to it.
4. **Given** the agent shows a login or first-run screen that 005 leaves as Starting, **When** the prompt is held, **Then** nothing is typed into that screen, and the prompt is delivered only after the agent is recognized as ready for input.
5. **Given** the user opens the form with New session (`n`) instead, **When** it opens, **Then** the cursor is in the name field as before and the initial prompt field is reachable with `Tab` and optional.
6. **Given** the user spawns a task from Quick prompt, **When** creation succeeds, **Then** the list is shown with the new session selected and focus is on the list, ready for the next Quick prompt.
7. **Given** creation is refused or fails (session limit, invalid or duplicate name, workspace collision, agent cannot start), **When** the form stays open or the recovery choices of 004 (`Different name`, `Run in project directory`) reopen it, **Then** the typed prompt is still in the initial prompt field and nothing has been created or held.
8. **Given** a session was created with an initial prompt and its agent first shows a setup dialog that 005 shows as Waiting (for example a folder-trust choice), **When** the user answers the dialog and the agent becomes Idle, **Then** the held prompt is delivered once at that first Idle observation and nothing was typed into the dialog.

---

### User Story 3 - Hold a prompt for a session that is still starting (Priority: P2)

The developer sends a Quick prompt to a session whose row shows Starting. The manager does not type it into whatever screen the agent shows at that moment. It holds the prompt and delivers it once the agent is ready for input. The developer can leave, attach to finish a login, or close the manager; the prompt is still delivered afterwards, once.

**Why this priority**: It makes spawn-with-prompt reliable and lets Quick prompt work during startup, but a developer can get the core value without it.

**Independent Test**: Use a fake agent that stays on an unrecognized startup screen. Send a Quick prompt to the Starting session and assert the notice that it is held and that the agent received nothing. Switch the fake agent to its ready screen and assert that the prompt arrives once, and that the saved state holds no prompt text afterwards. Repeat with a restart of the manager while the prompt is held.

**Acceptance Scenarios**:

1. **Given** a Starting session without a held prompt, **When** the user sends a Quick prompt, **Then** the manager says the prompt is held and will be sent when the agent is ready, and the agent receives nothing yet.
2. **Given** a prompt is held, **When** the agent is recognized as ready for input, **Then** the prompt is delivered, the held copy is erased, and the row moves to Working through normal detection.
3. **Given** a prompt is held, **When** the manager is closed and launched again before the agent is ready, **Then** the prompt is still held and is delivered when the agent is ready; it is never delivered twice.
4. **Given** a prompt is held, **When** the agent exits before it is ready, **Then** the prompt is discarded and never typed anywhere; the row shows Exited as usual.
5. **Given** a prompt is already held for a Starting session, **When** the user sends another Quick prompt to it, **Then** the second send is refused with a message, the first prompt is unchanged, and the text stays in the input to copy.
6. **Given** the Starting session shows a permission, question, or choice dialog (Waiting by 005), **Then** Quick prompt behaves as for any Waiting session (delivered at once), because the agent is blocked on the user and the session is no longer Starting.

---

### User Story 4 - Be told when a prompt cannot work, and never lose the text (Priority: P2)

The developer's prompt does not reach a session that has ended, or the agent is showing a selection dialog that typed text will not answer. The manager says so plainly, keeps the typed text available to copy, and lets the developer decide.

**Why this priority**: Without these guards, a long prompt can vanish silently. It protects the first two stories but adds no new capability.

**Independent Test**: Open the input on a running session, make the fake agent end, confirm, and assert the refusal message, the input still open with the full text, and no write to the session host. Separately, show a scripted selection dialog, open the input, assert the warning, send, and assert the text reaches the agent.

**Acceptance Scenarios**:

1. **Given** the session exits after the input opened, **When** the user confirms, **Then** the send is refused with a message that names the session, says it has exited and nothing was sent, and the input stays open with the text intact so the user can copy it.
2. **Given** a session is already Exited, **When** the user triggers Quick prompt on it, **Then** no input opens and the manager shows the message that only Delete is available.
3. **Given** the agent shows a selection dialog (a list of options to choose, not a text field), **When** the user opens Quick prompt, **Then** the input shows a warning that the session is asking for a selection and suggests Attach, and the user can still confirm and the text is sent.
4. **Given** the warning is shown, **When** the agent's screen stops showing the selection dialog while the input is open, **Then** the warning disappears; **Given** the dialog appears while the input is open, **Then** the warning appears; in both cases the typed text is untouched.
5. **Given** the session host refuses or fails the delivery, **When** the user confirms, **Then** the input stays open with the text, and the message states what happened, that nothing was sent, and what to do next, showing the underlying error text unchanged.
6. **Given** the session is being stopped (003), **When** the user triggers Quick prompt, **Then** no input opens and the manager shows that the session is being stopped.

---

### Edge Cases

- **Text that looks like control input**: control characters other than line break and tab (for example escape sequences in pasted terminal output) are never inserted into the input and never reach the agent. Pasting them leaves the remaining text.
- **Very large paste**: the input accepts at most 50,000 characters. A paste or key that would exceed it is refused whole, with a message, and the existing text is unchanged.
- **Whitespace-only text**: counts as empty (nothing sent, input closes). Text with real content is sent as typed, except that line breaks after the last visible character are not part of the prompt.
- **`Ctrl+C` while the input or the form is open**: quits the manager as in 003, discarding the text and writing nothing; sessions keep running.
- **Selection changes while the input is open**: the manager keeps working in the background; the target is the session that was selected when the input opened and is named in the input.
- **Status flickers while the input is open**: a displayed status change never closes the input or alters its text; only Exited and the selection-dialog warning react.
- **Two prompts in a row to the same session**: each is a separate send; the manager does not coalesce, queue, or order them beyond delivering them in the order confirmed.
- **Session limit reached**: Quick prompt on a project header is refused exactly as New session is (003 limit message), and no form opens.
- **Project header selected but the project directory is missing**: the same refusal as New session; no form opens.
- **Held prompt and Delete or Stop**: deleting or stopping a session discards its held prompt; the manager does not ask about it.
- **Saved state from before this slice**: loads with no held prompts.
- **Damaged saved state**: handled by the existing rule (preserved aside, defaults loaded, running sessions rediscovered); a held prompt that cannot be read is lost, never sent.
- **Narrow window (80×24)**: the input, its warning and its key summary remain usable; the input scrolls its text and never wraps over other rows.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: With a running session (any status except Exited) selected, **Quick prompt** (`p`) MUST open a text input that names the target session, accepts multi-line text and paste, and shows its key summary. The target is the session selected when the input opened.
- **FR-002**: In the input, `Enter` MUST confirm and `Ctrl+J` MUST insert a line break; `Esc` MUST cancel. Pasted line breaks MUST be inserted as text and MUST NOT confirm; a pasted `\r\n` or lone `\r` MUST become one `\n`. Editing keys MUST be: printable characters insert, `Backspace`/`Delete` remove before/at the cursor, `Left`/`Right` move one character (across line breaks), `Up`/`Down` move to the same column of the adjacent line (clamped), `Home`/`End` go to the start/end of the current line. `Tab` MUST NOT insert text; other Ctrl and Alt chords (except `Ctrl+C`, see Edge Cases) MUST do nothing.
- **FR-003**: On confirm, the manager MUST deliver the text to the target session as if the user had typed it into the agent and submitted it: the text reaches the agent unchanged, character for character, followed by exactly one submit. Line breaks inside the text MUST NOT submit.
- **FR-004**: The text MUST NOT be interpreted by the manager in any way: no shell expansion, no command execution, no key-name or escape-sequence interpretation, no trimming of its content except as in FR-005 and FR-006. Delivery MUST use literal input to the session host (constitution VI).
- **FR-005**: Text that is empty or contains only spaces, tabs, and line breaks MUST NOT be sent; confirming it closes the input. Line breaks after the last visible character are not part of the prompt.
- **FR-006**: Control characters other than line break and tab MUST NOT enter the input, whether typed or pasted. The input MUST accept at most 50,000 characters, counted as Unicode scalar values after line-ending normalization and control-character removal; an addition that would exceed the limit MUST be refused whole with a message and leave the text unchanged.
- **FR-007**: **Cancel** MUST close the input, discard the text without sending it, and leave nothing to restore: the next input is empty.
- **FR-008**: After a successful send, the input MUST close, focus MUST return to the list with the same session selected, and a notice MUST say the prompt was sent to the named session (FR-025, never repeating the text). The row's status MUST then follow normal detection; the manager MUST NOT set a status itself.
- **FR-009**: A prompt to a session whose status is Working, Waiting, or Idle MUST be delivered immediately. A session whose status shows low confidence (`?`) counts as Working.
- **FR-010**: A prompt to a Starting session MUST be held as that session's pending prompt, the manager MUST say it is held, and nothing MUST be typed into the session. A Starting session MUST hold at most one pending prompt; a second send while it is Starting MUST be refused with a message and leave the text in the input. A session that has left Starting with its prompt still pending takes Quick prompts per FR-009, and its pending prompt is unaffected.
- **FR-011**: A pending prompt MUST be delivered at most once, as in FR-003, at the first observation in which the session's displayed status is Idle (the agent recognized as ready for input), whether the status changed to Idle in this run or was already Idle after a relaunch. It MUST stay pending while the status is Starting, Waiting, or Working, whatever the screen shows, so a login, first-run, or folder-trust screen never receives it. It MUST be erased from the manager as soon as it is delivered.
- **FR-012**: A pending prompt MUST be discarded, never delivered, when the session becomes Exited or is stopped or deleted. It MUST survive a restart of the manager and then follow FR-011. It MUST NOT be delivered more than once, including across restarts and failed saves. Delivery MUST follow this order: (1) atomically save the state without the prompt; (2) only if that save succeeded, send it; (3) if the send fails, restore it as pending in memory, save again, and retry per FR-013. If step 1 fails, nothing is sent and step 1 is retried at the next observation. A prompt found in saved state at launch has therefore never been sent.
- **FR-013**: If delivery of a pending prompt fails, the prompt MUST stay pending, the manager MUST retry at the next observation, and it MUST show one notice per prompt (FR-025) that says what happened and what to do next. Failure never repeats an already delivered prompt.
- **FR-014**: A Quick prompt to an Exited session MUST be refused: pressing the key on an Exited row opens no input and shows `"<name>" has exited; only Delete (X) is available.`; on confirm, the manager MUST check with the session host that the session's terminal still exists, and a session that has exited (by that check or by the latest observation) MUST refuse the send, write nothing to the host, keep the input open with the text intact, and show the exited-during-input message (FR-025). A session being stopped or deleted MUST refuse with `"<name>" is being stopped; wait until it shows Exited.` and open no input.
- **FR-015**: While the input is open for a session whose agent is showing a selection dialog (options to choose from instead of a text field; recognized by the tool's adapter from the same numbered-choice cue 005 uses for Waiting, see Clarifications), the input MUST show a warning (FR-025) that the session is asking for a selection and suggest Attach (`Enter` on the session in the list). The warning MUST follow the agent's screen while the input is open, MUST NOT block confirming, and MUST NOT change the text. Sending MUST still deliver the text.
- **FR-016**: If delivery to the session host fails, the input MUST stay open with the text intact, and the message MUST say what happened, that nothing was sent, and what the user can do next, with the underlying error text verbatim and unmodified.
- **FR-017**: With a project header selected, `p` MUST open the New session form with a fourth field, **initial prompt** (optional, same editing rules as FR-001 to FR-006), and the cursor in that field. The form's other fields, defaults, validation, and key behavior MUST be unchanged; `Tab` and `Shift+Tab` MUST include the new field as the last in their cycle (tool, name, isolated workspace when enabled, initial prompt), and a paste MUST go to the focused text field. The field is labelled `Initial prompt (optional)` and shows up to 3 lines, scrolling as in FR-026. With New session (`n`), focus starts on the name field as before and the prompt field is reachable and optional.
- **FR-018**: On confirm with a non-empty initial prompt, the session MUST be created through the existing creation flow (limit, names, isolation, all-or-nothing) and the prompt MUST become the new session's pending prompt, delivered per FR-011. With an empty initial prompt, the session MUST be created as before and MUST receive no input from the manager.
- **FR-019**: Any refusal, validation error, or failure of creation MUST create nothing and hold no prompt, and the typed initial prompt MUST remain in the form when it stays open and when the recovery choices of 004 reopen it. The session-limit and missing-directory refusals of New session MUST apply to Quick prompt on a project header (no form opens).
- **FR-020**: The manager MUST NOT keep prompt history or a library of prompts. Prompt text MUST exist only (a) in memory while the input or form is open, (b) in transit to the agent, and (c) as a session's pending prompt until it is delivered or discarded. Prompt text MUST NOT appear in logs, notices, error messages, or saved state beyond (c).
- **FR-021**: The saved state MUST gain an optional pending prompt per session record; its format version advances by one. Earlier versions MUST load as valid with no pending prompts and MUST NOT be rewritten until the first change. The rules for newer or damaged state are unchanged. The saved state remains readable only by the owning user.
- **FR-022**: The key summaries MUST add `p Quick prompt`: with a project header selected, immediately after `n New session`; with a running session selected, immediately after `n New session`; it MUST NOT appear in the Exited-session summary or when no project exists. While the input is open the summary MUST read `Enter Send  Ctrl+J New line  Esc Cancel`; while the form's prompt field has focus it MUST read `Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel`. Summaries stay one line and are clipped at the right edge as before.
- **FR-023**: Every user-facing error, refusal, or warning message of this feature MUST say what happened, what was left unchanged, and what the user can do next. Success notices (sent, held, held prompt delivered) MUST say what happened. No message MAY contain prompt text.
- **FR-024**: Quick prompt MUST be available from the keyboard alone, with identical behavior on Linux and macOS. With no row selected (no projects), `p` MUST do nothing, like `n`.
- **FR-025**: The new messages MUST read exactly (`<name>` is the session name, `<error>` the host's error text verbatim):
  - sent: `Prompt sent to "<name>".`
  - held: `Prompt held for "<name>"; it will be sent when the agent is ready.`
  - held prompt delivered: `Held prompt sent to "<name>".`
  - second pending refused (input stays open): `"<name>" already has a held prompt; this one was not sent. Your text is still here; Esc discards it.`
  - exited during input (input stays open): `"<name>" has exited; nothing was sent. Your text is still here; Esc discards it.`
  - delivery failure (input stays open): `Could not send to "<name>": <error>. Nothing was sent; your text is still here. Try again, or Esc to discard it.`
  - held prompt delivery failure (notice, once per prompt): `Could not send the held prompt to "<name>": <error>. It stays held and will be retried; attach to check the agent.`
  - selection warning (inside the input): `"<name>" is asking for a selection; typed text may not answer it. Esc, then Enter on the session to attach.`
  - limit refused (input or form unchanged): `Text is limited to 50,000 characters; that addition was not inserted. Shorten the text or paste a smaller part.`
  The Exited, being-stopped, session-limit, and missing-directory texts reuse 003 verbatim. Notices follow the 003 notice rules.
- **FR-026**: The prompt input MUST be a bordered panel over the bottom of the list area, directly above the key summary, with the list still visible above it. It MUST show `Prompt to "<name>"` on its first line, the selection warning (when shown) on the next line, then a text area of up to 5 lines (at least 1 when the window is short) that scrolls vertically to keep the cursor visible; each line scrolls horizontally like the 002 inputs and never wraps. At 80×24 the input, its warning, and its key summary MUST all be visible.

### Key Entities *(include if feature involves data)*

- **Prompt input**: The open text box for one send. Holds the target session and the unsent text in memory only. Ends by send, cancel, or `Ctrl+C`; leaves nothing behind.
- **Pending prompt**: Optional free text attached to one Starting session (data model DM-2). Held from the moment of send or creation until it is delivered or discarded; the only persisted form of prompt text. At most one per session.
- **Initial prompt**: The optional fourth field of the New session form. Becomes the new session's pending prompt on a successful creation, and is never stored otherwise.
- **Selection warning**: A transient notice inside the input, derived from the session's current screen, saying the agent asks for a selection. Not stored.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of scenario runs, the text the agent receives equals the text confirmed, byte for byte (including line breaks, quotes, `$`, backticks, `;`, `*`, leading `/` and `!`), followed by exactly one submit.
- **SC-002**: A developer can answer a Waiting session from the list with 2 key actions besides the text itself (trigger, confirm) after selecting it, and with 0 screen changes away from the list.
- **SC-003**: A developer can spawn a session with a prompt with 2 key actions besides the task text itself (trigger, confirm) after selecting the project header, and the prompt reaches the agent within 1 second of the row first showing Idle.
- **SC-004**: In 100% of runs with a Starting session on an unrecognized or login screen, 0 bytes are sent to the agent until it is recognized as ready.
- **SC-005**: Every pending prompt is delivered at most once in 100% of runs, including runs that restart the manager before or during delivery, and 100% of pending prompts for sessions that exit, stop, or delete are never delivered.
- **SC-006**: After every send, cancel, discard, or delivery, 0 occurrences of the prompt text appear in the saved state, in logs, and in notices; while pending, it appears only in the pending prompt of its own session.
- **SC-007**: In 100% of refusals (session exited, being stopped, a second pending prompt, host failure), the typed text is still in the input and nothing was sent.
- **SC-008**: The selection warning appears in 100% of runs with a recorded selection-dialog screen and in 0% of runs with a text-field screen, and it never prevents sending.
- **SC-009**: Key feedback in the input and the form stays within the 100 ms budget, and 10 sessions plus an open input keep the list interactive within the existing budgets.

## Assumptions

- **Scope**: This slice adds Quick prompt, the initial prompt field, and the pending prompt. It adds no prompt library, no prompt history, no prompt templates, no queue of several pending prompts per session, no editing of a pending prompt, and no sending to several sessions at once. The settings screen, remappable keys, and the attention bell are unchanged.
- **Key**: `p` is free on the main screen (taken only inside the 004 failure dialog, where it means `Run in project directory`). Remapping arrives with settings.
- **Confirm and line break keys**: Terminals do not tell `Shift+Enter` and `Enter` apart reliably, so `Enter` confirms (as in every other input) and `Ctrl+J` inserts a line break. Pasted line breaks always arrive as text.
- **Trailing line breaks**: A submit is added once on delivery, so line breaks after the last visible character are dropped from the text; this keeps "exactly as typed and submitted" without a stray empty line.
- **Delivery timing**: A pending prompt is delivered at the first observation in which the displayed status is Idle (FR-011). The Idle display itself follows the 005 holding rule, so a prompt is typed only when the agent has been seen ready on two consecutive observations (about 1 second).
- **What counts as ready**: Idle by 005 is the only readiness signal. A Starting session that goes directly to Working (for example the user attached and typed) or to Waiting (for example a folder-trust or first-run dialog) keeps its pending prompt, which is delivered when the session next shows Idle. A session that shows a recognized dialog is Waiting (not Starting) and takes new Quick prompts immediately (EC-3.7).
- **Selection dialog**: Whether a screen is a selection dialog rather than a text field is decided by the tool's adapter from recorded screen samples (constitution II, V), using the numbered-choice cue of 005's Waiting detection. An unrecognized shape shows no warning (never a guessed warning).
- **Delivery mechanism**: Delivery goes only through the session host gateway as literal input (constitution III, VI); how a multi-line text is submitted without early submits belongs to the plan and is checked against the fake agent.
- **Pending prompt persistence**: DM-2 lists the pending prompt as saved data. Holding it across a manager restart is conservative for the user (it is delivered later, not lost) and the saved state is owner-readable only. It is the sole exception to "no prompt text stored" and is erased on delivery or discard.
- **At most once**: The save-then-send order of FR-012 guarantees that a crash or failed save can lose a pending prompt but never deliver it twice. A missing prompt is visible (the session sits Idle); a doubled prompt can cost the user work.
- **Input limit**: 50,000 characters is a conservative bound well above ordinary prompts and keeps memory flat (constitution performance budgets); it is not a product requirement of the macro-spec.
- **Messages**: The exact wording of the new messages is fixed in FR-025; the texts for Exited, being-stopped, session limit, and missing directory reuse 003 verbatim.
- **Verification**: All checks use fake agent executables with scripted screens that record received input, recorded screen samples for the selection dialog, an injected clock, an in-memory terminal, and a private session host with temporary state (constitution I and II). No check needs a real agent, a real terminal, or a person.
- **Platforms**: Identical behavior on Linux and macOS.
- **Dependencies**: Builds on 005 (statuses, readiness, holding time, Starting rules), 004 (creation flow and its recovery choices), 003 (form, sessions, notices, stop in progress, saved-state format), 002 (project headers), and 001 (in-memory terminal testing, atomic saved state).
