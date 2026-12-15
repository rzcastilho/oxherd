# Research: Quick Prompt and Spawn with Prompt

**Feature**: `007-quick-prompt` | **Plan**: [plan.md](./plan.md) | **Spec**: [spec.md](./spec.md)

Phase 0 resolves every open technical choice of the plan. The Technical Context has no
`NEEDS CLARIFICATION` left: each one is settled below as a decision `Q-xx` with its rationale and
the rejected alternatives. The decisions come from the current code: `src/session_host/`,
`src/process.rs`, `src/adapters/`, `src/status/`, `src/store/`, `src/ui/`, and the
`tests/architecture.rs` rules.

## Findings about the current code

- **No input path exists.** `SessionGateway` (`src/session_host/mod.rs`) has `liveness`,
  `create`, `remove`, `attach`, and `screens`. Nothing in `src/` sends input to a pane.
  `tests/architecture.rs::detection_reads_only_screens` fails if the literal `send-keys` appears
  anywhere in `src/`.
- **Processes get no stdin.** `ProcessRunner::run` (`src/process.rs`) spawns with
  `Stdio::null()` for stdin and captures stdout and stderr on reader threads. The only way to pass
  data to tmux today is argv.
- **tmux has a command-size cap.** The tmux client packs its whole argv into one message to the
  server. A command above about 16 KiB fails with `command too long`. A 50,000-character prompt
  can be up to 200,000 bytes of UTF-8, so argv cannot carry it.
- **The numbered-choice cue is private.** `dialog_question` in `src/adapters/claude_code.rs`
  recognizes a run of at least two options numbered from 1 with exactly one `❯`, below a question
  row. `classify` returns `Waiting` exactly when that cue holds and no activity cue does.
- **Text inputs are single-line.** `TextInput` (`src/ui/input.rs`) has `text`, `cursor`, insert,
  backspace, left, and right. Its horizontal `window(width)` is computed on every render. It has
  no limit and no control-character filter. Callers insert only `KeyCode::Char` with no modifier
  other than Shift.
- **Paste already arrives as one event.** `src/ui/terminal.rs` enables bracketed paste.
  `App::handle_event` routes `Event::Paste(String)` to the open input or to the form.
- **Crossterm in raw mode** reports byte `0x0A` (Ctrl+J) as `KeyCode::Char('j')` with
  `KeyModifiers::CONTROL`, and `0x0D` as `KeyCode::Enter`.
- **One save per tick.** `App::poll_host` runs observe → `ring_bell` → `apply_displayed`.
  `apply_displayed` saves once, updates memory first, and turns a failure into
  `Notice::save_status_failed`. User actions go through `App::commit`, which applies memory only
  after a committed save.
- **State format is version 6.** `StoredSession` has no free-text field. Versions 3 to 5 are
  upgraded on load by inserting keys into the JSON value. Unknown fields are ignored. Missing
  required fields are made errors by `present_or_null`.
- **`n` refuses at open** for no installed tool and for the session limit only. A missing
  project directory is found at confirm, inside `start_session`, as inline form errors
  (`no_dir_lines`).
- **No bordered widget exists.** Everything is unstyled `Paragraph` rows stacked above the key
  summary.

## Decisions

### Q-01 Delivery bytes: a bracketed paste followed by one Enter

**Decision**: deliver a prompt in two tmux client calls.

1. `load-buffer -b <buffer> -`, with the prompt's UTF-8 bytes on the client's stdin.
2. `paste-buffer -p -r -d -b <buffer> -t =<handle>: ; send-keys -t =<handle>: Enter`.

`<buffer>` is `<handle>-prompt`, for example `oxherd-3-prompt`. If call 2 fails,
`delete-buffer -b <buffer>` is run as a best-effort cleanup, and its result is ignored.

The flags of call 2 do this:

- `-p` wraps the text in `ESC[200~ … ESC[201~` when the agent has turned bracketed paste on.
  Claude Code does, so its line breaks are text and never submit.
- `-r` keeps `\n` as `\n`. Without it, tmux turns each `\n` into `\r`, which an agent without
  bracketed paste reads as a submit.
- `-d` deletes the buffer after the paste, so no copy is left in the tmux server.
- `send-keys … Enter` is the single submit. It is a fixed key name and is never user text.

The agent receives exactly one of these byte strings:

- `ESC[200~` + text + `ESC[201~` + `\r`, when it has turned bracketed paste on;
- text + `\r`, when it has not.

**Rationale**:

- It is literal input. tmux copies the buffer bytes to the pane and does no key-name lookup,
  expansion, or escaping (FR-004, constitution VI).
- Multi-line text never submits early (FR-003, US1-2), and the agent sees a paste, as it would if
  the user pasted into it.
- It is the same mechanism `tests/tui_e2e.rs` already uses to paste into oxherd itself.

**Alternatives considered**:

- `send-keys -l -- <text>` followed by `send-keys Enter`. It is blocked by the 16 KiB argv cap.
  Each `\n` also arrives as a typed Ctrl+J, which depends on every agent treating Ctrl+J as a
  newline.
- One chained call that reads stdin and then pastes. Splitting it keeps the stdin call on its own
  and lets a failed paste be told apart from a failed load. The cost is one extra tmux client per
  send, never per tick.
- `-s` with a custom separator. It is not needed once `-r` is used.

### Q-02 Stdin for tmux: `ProcessRunner::run_with_input`

**Decision**: `ProcessRunner` gains a required method.

```rust
fn run_with_input(&self, program: &Path, args: &[&OsStr], env: &ChildEnv,
                  input: &[u8], timeout: Duration) -> Result<ProcessOutput, RunError>;
```

`StdProcessRunner` pipes stdin and writes `input` on its own thread, then closes the pipe. A
`BrokenPipe` from a child that exited early is ignored, and the child's exit status decides the
result. The same poll, timeout, and kill loop as `run` applies. `ScriptedRunner` records the
input next to argv.

**Rationale**:

- The prompt never touches disk and never goes through argv (FR-020).
- A writer thread cannot deadlock against a child that fills its stdout. The existing reader
  threads already cover the output side.

**Alternatives considered**:

- A temporary file for `load-buffer <path>`. It writes prompt text to disk (FR-020, constitution
  VI).
- Many `set-buffer -a` calls of less than 16 KiB each. That is up to 13 client spawns per
  50,000-character prompt, with a partial buffer left behind if one fails.
- A default trait method that calls `run` and ignores `input`. It would compile and silently drop
  the prompt in any runner that forgets to override it.

### Q-03 Gateway surface: `SessionGateway::send_text`

**Decision**: add one trait method.

```rust
fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure>;
```

It is implemented in a new `src/session_host/send.rs`, which builds the argv of Q-01. The
`HostFailure` uses `what = "send the prompt"`, and its `detail` follows the existing
`failure_from` rule: stderr, else stdout, else exit status or timeout. `ScriptedHost` records
`HostCall::SendText { handle, text }` and pops `push_send(Result<(), HostFailure>)` answers. The
default answer is `Ok(())`.

`tests/architecture.rs` changes in two ways:

- `detection_reads_only_screens` drops its ban on `send-keys` in all of `src/`, and keeps the
  adapter and status rules.
- A new test, `input_is_sent_only_by_session_host_send`, allows the literals `send-keys`,
  `paste-buffer`, `load-buffer`, and `delete-buffer` only in `src/session_host/send.rs`.

**Rationale**: constitution III says only the session host gateway talks to tmux. One file that
owns every input-writing command keeps the old guard's intent: detection never types.

**Alternatives considered**:

- A generic `send_keys(handle, keys: &[&str])`. It would let callers name keys, so a later caller
  could pass user text as key names.

### Q-04 Has the session exited? Checked at confirm with `liveness()`

**Decision**: confirm makes one `services.host.liveness()` call first (FR-014). Its answer
decides the next step:

| `liveness()` answer | Result |
|---|---|
| `state_of(handle)` is `Ended`, or `NoServer` | Refuse with the exited-during-input message. |
| The latest status is `Exited`, or the target is gone from the list | Refuse with the exited-during-input message. |
| `Unknown(failure)` | Refuse with the delivery-failure message, `<error>` = `failure.detail`. |
| `Alive` | Proceed. |

In every refusal, nothing is written to the host, the input stays open, and the text is kept.

**Rationale**:

- It reuses the existing `list-panes` call, so no new tmux verb is needed.
- `Unknown` is not proof of exit, so it is reported as a host failure with the verbatim text
  (FR-016).

**Alternatives considered**:

- Sending first and mapping tmux's `can't find session` to "exited". This depends on tmux's
  wording, and a load that succeeds before the session dies leaves a buffer behind.

### Q-05 Selection dialog: `AgentTool::is_selection_dialog`

**Decision**: the shared adapter trait gains a method.

```rust
fn is_selection_dialog(&self, screen: &ScreenText) -> bool;
```

It is pure, like `classify`. Each adapter answers it as follows:

- **Claude Code**: returns `true` exactly when `classify(screen)` would return a confident
  `Waiting`. That is the numbered-choice cue with no activity cue. The method reuses the private
  `dialog_question` and activity helpers on the same bottom zone. So every `expect: waiting`
  sample in `tests/samples/claude_code/` warns, and every other sample does not, including
  `conflicting-activity-and-dialog` (undecidable, shown as Working `?`).
- **Antigravity** (no detection): always `false`.
- **`FakeDetection`**: a `selections: &'static [&'static str]` list, matched against the
  screen's first row like `answers`, plus a `const fn with_selections(...)` builder.
  `WITHOUT_DETECTION` answers `false`.

The answer is stored as `Observation.selection: bool`. It is refreshed whenever the screen hash
changes, at the same place `observation.last` is set, and cleared when the session has no screen.
The input reads it on every render, so the warning follows the screen within one poll (FR-015,
US4-4).

**Rationale**:

- The answer comes from the adapter, from recorded samples (constitution II and V).
- A new screen costs no extra host call.
- Unknown screens never warn.

**Alternatives considered**:

- Deriving the warning from the displayed status `Waiting`. That status lags by the hold, shows
  Starting as no-warning even on the trust dialog, and would not follow a screen that is still
  held.
- A new `Classification` field. It would change the 005 `classify` contract and every sample
  header.

### Q-06 Editor model: `PromptEditor` in `src/ui/editor.rs`

**Decision**: a new multi-line text buffer, separate from `TextInput`.

- **State**: `text: String` (always normalized) and `cursor: usize` (characters before the
  cursor).
- **Insertion** (`insert_str` and `insert_char`):
  1. Turn `\r\n` and each lone `\r` into `\n`.
  2. Drop every `char::is_control` except `\n` and `\t`.
  3. If the result would push the text past `PROMPT_LIMIT = 50_000` scalar values, refuse it
     whole and return `Err(TooLong)`. The text is left unchanged.
- **Moves**:
  - `left` and `right` move one character, across `\n`.
  - `up` and `down` keep the **character column**, clamped to the target line's length.
  - `home` and `end` go to the start or end of the current line.
- **Deletion**: `backspace` removes the character before the cursor and `delete` the one at it.
- **Line break**: `newline` inserts `\n`.
- **View**: `view(width, height) -> EditorView` is computed on every render, with no stored
  scroll.
  - The top line is the highest one that keeps the cursor's line visible:
    `cursor_line.saturating_sub(height - 1)`.
  - Each visible line is windowed horizontally with the 002 rule (`TextInput::window`, factored
    into a shared `window_line` function), so wide characters are never split and nothing wraps.
- **`submission() -> Option<PromptText>`**:
  - `None` when the text has no character other than space, `\t`, and `\n` (FR-005).
  - Otherwise the text with every `\n` removed from the whitespace run after the last visible
    character. Spaces and tabs before them are kept.
- **Debug**: `Debug` prints only the character count, so a stray `{:?}` never leaks prompt text
  (FR-020).

**Rationale**:

- These are exactly the editing rules of FR-002 and the clarifications.
- A stateless view matches how `TextInput::window` works and keeps snapshots deterministic.

**Alternatives considered**:

- Extending `TextInput`. That would change the single-line inputs of 002 and 003, and their
  confirm-time control-character errors.
- A stored scroll offset. It is smoother but has state to keep consistent across edits; nothing
  in the spec needs it.
- Display-width columns for Up and Down. The spec says "same column", and characters are what
  every other move counts.
- Trimming all trailing whitespace. The spec drops only the line breaks.

### Q-07 Prompt text type: `PromptText` in `src/sessions/prompt.rs`

**Decision**: a newtype, `PromptText(String)`.

- It is created only by `PromptEditor::submission`, or by `PromptText::parse(&str)` when state is
  loaded. `parse` applies the same rules and returns a reason on error.
- **Invariants**:
  - non-whitespace content;
  - at most 50,000 scalar values;
  - no control character other than `\n` and `\t`;
  - no `\n` after the last visible character.
- `Debug` prints `PromptText(<n> chars)`. `as_str` and `as_bytes` are the only ways to read it.

It is the type of the pending prompt and of the `send_text` argument.

**Rationale**:

- One type guarantees that whatever reaches the agent passed the editor rules, including a
  hand-edited state file.
- The redacted `Debug` keeps prompt text out of every derived `Debug` (`Session`, `App`, errors).

### Q-08 Pending prompt in saved state: format version 7

**Decision**: the format moves to version 7.

- **Session record**: `StoredSession` gains `pending_prompt: Option<String>` with
  `present_or_null`, so the key is **required in version 7** and `null` when nothing is held.
- **Loading older files**: versions 3 to 6 load through the existing upgrade arm (`3..=6`), which
  inserts `"pending_prompt": null` into each session. Versions 1 and 2 have no sessions. The file
  is not rewritten until the first change.
- **Validation**, added to `validate_sessions`:
  - A non-null value that fails `PromptText::parse` is damaged:
    `sessions[i]: "pending_prompt" <reason>`.
  - A non-string value is damaged with serde's text.
- **Exited sessions**: a pending prompt on a session saved as `exited` is dropped while loading
  (`From<&SavedState> for SessionList`). It is never delivered, and the next write removes it.
- **Writes**: always version 7, with `pending_prompt` from `Session.pending_prompt`.
- `CURRENT_VERSION = 7`, and the newer-version tests move to 8.

**Rationale**:

- The pending prompt must survive a restart (FR-012, DM-2).
- A required-or-null key follows the `workspace` and `status_since` precedent, so a truncated
  record is caught.
- A stored value is checked as strictly as typed input, because a hand-edited value would
  otherwise be typed into an agent.

**Alternatives considered**:

- An optional key with `#[serde(default)]`. It would accept a record that lost the key, and the
  v5 and v6 precedent rejects that.
- Making an exited session with a prompt damaged. Losing the whole state for an inert leftover is
  worse than dropping it.

### Q-09 At-most-once delivery inside `poll_host`

**Decision**: delivery is the last step of `poll_host`.

`apply_displayed` becomes `apply_tick`. In each tick it:

1. Applies the displayed changes as today. An `Exited` change also clears that session's
   `pending_prompt`, inside `SessionList::with_displayed`.
2. Selects the sessions to deliver to. A session qualifies only if all of these hold:
   - it has a pending prompt;
   - its displayed status **after this tick's changes** is `Idle`;
   - `liveness.state_of(handle)` is `Alive` (so `Liveness::Unknown` delivers nothing);
   - it is in neither `stopping` nor `pending_delete`.
3. Builds the next session list with those prompts cleared, and **saves once**. This single
   write also carries the status changes, so a tick still writes at most once when nothing fails.
4. **If the save fails**: nothing is sent. Memory keeps the statuses (as today) and the prompts
   (cleared only after a successful save). `Notice::save_status_failed` is shown. Step 2 runs
   again at the next observation.
5. **If the save succeeds**: memory takes the new list, and `services.host.send_text` is called
   for each prompt.
   - On `Ok`, the notice `Held prompt sent to "<name>".` is pushed.
   - On `Err`, the prompt is put back in memory, and the session is added to
     `App.held_failures` with a one-time notice per prompt (FR-013).
6. If any send failed, the state is saved a second time with the restored prompts. A failure of
   that save becomes `Notice::save_status_failed`, and the prompt stays pending in memory.
7. `App.held_failures` loses a session when its prompt is delivered or discarded. A new pending
   prompt can then notice once again.

The case "already Idle after a relaunch" needs no special path. The first poll's displayed
status is the loaded `idle` (or one confirmed by observation), and step 2 runs on every poll.

**Rationale**: this is FR-012 order (1) → (2) → (3) literally. A crash between the save and the
send loses the prompt and never doubles it. It adds no write to a tick that delivers nothing.

**Alternatives considered**:

- Sending first and clearing after. A crash between them doubles the prompt (forbidden by
  SC-005).
- A separate save for delivery. It works, but it makes two writes in the common tick that both
  shows Idle and delivers.
- Delivering on the `Transition { to: Idle }` only. That misses "already Idle after relaunch"
  (FR-011), and a retry after a failed send would never fire.

### Q-10 Quick prompt to a running session (immediate path)

**Decision**: on `Enter` in `Mode::QuickPrompt`, the input is handled in this order.

1. **Empty submission**: back to `Browse`; nothing is sent and no notice is shown (FR-005).
2. **Target in `stopping` or `pending_delete`**: the being-stopped message is shown in the input.
3. **Liveness check** (Q-04): the exited message, or the delivery-failure message for an unknown
   host state.
4. **Displayed status `Starting`**:
   - If the session already holds a prompt, the second-pending message is shown in the input
     (FR-010).
   - Otherwise the prompt becomes the pending prompt through `App::commit_sessions`, the
     `SessionList` twin of `App::commit`, which updates memory only after a committed save.
     - `Applied` or `AppliedUnconfirmed`: back to `Browse` with the target selected, and the
       notice `Prompt held for "<name>"; it will be sent when the agent is ready.`
     - `NotApplied`: the input stays open with the 003 state-write failure lines, and nothing is
       held.
5. **Any other live status** (Working, including `?`, Waiting, or Idle): `send_text`.
   - `Ok`: back to `Browse` with `selected = Session(target)` and the notice
     `Prompt sent to "<name>".`
   - `Err(failure)`: the input stays open with the delivery-failure message, where
     `<error> = failure.detail` verbatim.

Every in-input message is held in `QuickPrompt.errors`. The next key that changes the text or the
cursor clears it, the same lifetime as `Prompt.errors` in 002.

**Rationale**:

- It covers FR-008 to FR-010, FR-014, and FR-016, and the clarification that a session that left
  Starting takes immediate sends while its pending prompt stays held.
- Using the commit pattern for the hold means a held prompt that was reported is either in saved
  state or announced together with a state-write warning.

**Alternatives considered**:

- Holding in memory only when the save fails. Then "Prompt held" would be announced for a prompt
  that a restart would lose without any visible sign.

### Q-11 Keys: `p` = `Action::QuickPrompt`, editor keys inside the new modes

**Decision**: a new binding, `KeyChord('p', NONE) → Action::QuickPrompt`, with the label
"Quick prompt". It is active in `Browse` only. `p` in the `CreateFailed` dialog keeps its 004
meaning, because that dialog reads raw keys before bindings.

In `Mode::QuickPrompt`:

| Key | Effect |
|---|---|
| plain `Enter` | Confirm. |
| `Ctrl+J` (`Char('j')` + `CONTROL`) | New line. |
| `Esc` | Cancel; drop the editor. |
| `Backspace`, `Delete`, `Left`, `Right`, `Up`, `Down`, `Home`, `End` | The editor moves of Q-06. |
| `Char` with only Shift | Insert. |
| `Tab`, `BackTab`, other Ctrl or Alt chords | Nothing. |

`Ctrl+C` is checked first, as today, and quits.

The form's prompt field uses the same table, except:

- `Tab` and `BackTab` move focus;
- `Enter` runs the existing `confirm_session`;
- `Ctrl+J` inserts only while the prompt field is focused.

`Event::Paste` goes to the focused text field: the name or the initial prompt. It is ignored on
the tool and isolation fields.

The key summaries gain `p Quick prompt` right after `n New session` in `Browse` and
`BrowseRunning`. Two new `SummaryState`s are added:

- `QuickPrompt`: `Enter Send  Ctrl+J New line  Esc Cancel`.
- `NewSessionPrompt`: `Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel`.

The test `keys::tests::ctrl_c_is_force_quit_and_not_a_binding` now asserts that no summary
contains `Ctrl+C`, instead of `Ctrl`, because `Ctrl+J` is now shown.

**Rationale**:

- It implements FR-002, FR-017, FR-022, and FR-024.
- Crossterm's raw-mode mapping of `0x0A` makes `Ctrl+J` reliable on Linux and macOS terminals,
  where `Shift+Enter` is not.

### Q-12 Quick prompt on a project header

**Decision**: `p` on a header runs `open_new_session`'s refusals unchanged: no installed tool, then
the session limit (FR-019). It adds a directory check through `services.dirs` before the form
opens. A missing or non-directory project path shows the 003 `no_dir_lines` text as a
`Notice::session`, and no form opens.

On success the form opens as `n` would, with `focus = FormFocus::Prompt`. `n` is unchanged: it
still finds a missing directory at confirm.

`confirm_session` passes `form.prompt.submission()` to `start_agent`, which builds the new
`Session` with `pending_prompt` set **before** its existing all-or-nothing save. So a failed save
rolls back the agent and holds nothing (FR-019). `CreateFailure` keeps the whole `SessionForm`,
so `Different name` and `Run in project directory` keep the typed prompt with no extra code.

**Rationale**: the spec says explicitly that the missing-directory case on `p` opens no form
(Edge Cases, FR-019). Changing `n` is out of scope.

**Alternatives considered**:

- Opening the form and failing at confirm, as `n` does. That contradicts the spec's "no form
  opens".
- Also moving `n`'s check to open time. It changes 003 behavior and its tests, and the spec does
  not ask for it.

### Q-13 Panel rendering

**Decision**: the panel is drawn by `render.rs`.

- **Layout**: the vertical layout becomes `[list Min(0), notices, panel Length(h), summary 1]`,
  so the list shrinks and stays visible above the panel. The existing `scroll_to_selection` keeps
  the selected row visible in the smaller list.
- **Border**: the panel is a `Block` with `Borders::ALL` and no style. Its top border carries the
  title `Prompt to "<name>"`, with the name cut by `truncate_name` to fit, so the panel's first
  line is the title (FR-026).
- **Inside the border**, in order:
  1. the selection warning, one line, clipped, only while `Observation.selection` is true for the
     target;
  2. the text area, `min(5, room)` lines, at least 1;
  3. the errors, wrapped.
- **Height**: `h = 2 + warning + text + errors`. `room` is the window height minus the summary,
  minus the notices, minus 3 list rows kept visible, and never below 1 text line.
- **Cursor**: placed with `frame.set_cursor_position` from `EditorView`.
- **Form**: the form's fourth field adds a label line `> Initial prompt (optional):`
  (`  Initial prompt (optional):` when not focused), then up to 3 editor lines indented by two
  columns.

At 80×24, the list keeps at least 3 rows while the panel, its warning, a two-line error, and the
summary are all visible. This is checked by a `TestBackend` snapshot.

**Rationale**: it follows FR-026 and constitution II (snapshot-testable). It is the first `Block`
in the code, and ratatui is already a dependency.

### Q-14 Discarding on Exited, Stop, and Delete

**Decision**: a pending prompt is discarded in three places.

- **Exited**: `SessionList::with_displayed` clears it when it sets `Exited` (Q-09).
- **Stop or Delete**: `stop_confirmed` and `delete_confirmed` clear it in memory when they start
  (`SessionList::with_pending(id, None)`), and save once more with the `apply_displayed` failure
  rule.
- **Delivery check**: a session in `stopping` or `pending_delete` is never delivered to, even
  before that save completes.

`App.held_failures` also forgets the session in all three places.

**Rationale**: it covers FR-012, the Edge Case "Held prompt and Delete or Stop", and SC-005.

### Q-15 Fake agent that draws screens and records input

**Decision**: `tests/common/mod.rs` gains
`fake_agent_screens_recording(env, name, out: &Path, bracketed: bool)`, a `/bin/sh` script that:

- optionally prints `ESC[?2004h`, to turn bracketed paste on as Claude Code does;
- runs the existing screen-drawing loop in the background;
- runs `stty raw -echo; exec cat >> "$OUT"` in the foreground, so every byte typed into the pane
  is recorded verbatim.

Integration tests in a new `tests/quick_prompt.rs` drive it on a `TmuxTestServer` with the real
`TmuxGateway`. They check:

- the recorded bytes;
- that nothing is recorded while a Starting screen shows;
- delivery after `idle-empty`;
- relaunch while a prompt is held.

**Rationale**: SC-001 and SC-004 are byte-level claims and need a real tmux pane (constitution II).

### Q-16 Dependencies and platforms

**Decision**: no new crate.

- `ratatui::widgets::{Block, Borders}` come from the existing `ratatui 0.30`.
- `std::thread` writes stdin.
- The tmux verbs (`load-buffer -`, `paste-buffer -p -r -d`, `delete-buffer`, `send-keys`) exist in
  tmux 3.x on Linux (container 3.3a) and macOS (Homebrew).
- No `cfg(target_os)` is added.

`tests/architecture.rs::dependencies_are_exactly_the_planned_set` stays unchanged.

### Q-17 Budgets

**Decision**:

- **Key feedback** (SC-009): `tests/budgets.rs::prompt_keys_within_100ms` times `handle_event` +
  `draw` on an 80×24 `TestBackend`, with 10 sessions and an editor holding 50,000 characters, for
  Right, Down, End, a typed character, and `Ctrl+J`. Every step must stay ≤ 100 ms.
- **Delivery within 1 s of Idle** (SC-003): delivery runs in the same `poll_host` that displays
  Idle, so the bound holds by construction and is checked deterministically, not by the clock.
  The unit test `ui::tests::held_through_waiting_and_working_delivered_at_first_idle` (G6) asserts
  that the send happens in the same `FakeTimer` tick that first displays Idle, and in no earlier
  tick. The real-tmux test `tests/quick_prompt.rs::held_prompt_reaches_agent_after_idle` awaits
  the bytes in the record file with `wait_until_observed` and asserts no wall-clock bound, like
  `tests/live_status.rs`.
- **Idle CPU and memory**: one `Observation.selection` bool per session and no new timer, so these
  budgets are unchanged and are not re-measured.
