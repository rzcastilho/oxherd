# Data Model: Quick Prompt and Spawn with Prompt

**Feature**: `007-quick-prompt` | **Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

The decisions behind each item are cited as `Q-xx` from research.md. Names are the intended Rust
names. Types that exist already are marked CHANGED, and the rest are NEW.

## 1. `PromptText` (NEW, `src/sessions/prompt.rs`)

This is the only form in which prompt text leaves the editor (Q-07).

| Field | Type | Notes |
|---|---|---|
| (inner) | `String` | Private. It is read through `as_str()` and `as_bytes()`. |

**Invariants**. Every constructor checks them:

- **P1**: at least one character that is not space, `\t`, or `\n`.
- **P2**: at most `PROMPT_LIMIT = 50_000` Unicode scalar values.
- **P3**: no `char::is_control` other than `\n` and `\t`. In particular there is no `\r`, no
  `ESC`, and no `NUL`.
- **P4**: no `\n` after the last character that is not whitespace.

**Constructors**:

- `PromptEditor::submission()`, from typed text. It cannot fail, because the editor already
  holds P2 and P3. It returns `None` when P1 fails, and it applies P4.
- `PromptText::parse(&str) -> Result<PromptText, PromptTextError>`, from saved state. The
  reasons are `Empty`, `TooLong { chars }`, `ControlCharacter`, and `TrailingLineBreak`. Each has
  a `Display` text that is used in `sessions[i]: "pending_prompt" …` damaged messages and never
  quotes the text.

**Traits**:

- `Clone`, `PartialEq`, `Eq`.
- `Debug` prints `PromptText(<n> chars)` and never the text.
- There is no `Display` and no `Serialize`; the store converts through `as_str()`.

## 2. `PromptEditor` (NEW, `src/ui/editor.rs`)

An in-memory multi-line buffer used by the Quick prompt input and by the form's initial prompt
field (Q-06).

| Field | Type | Notes |
|---|---|---|
| `text` | `String` | Always normalized. It holds only `\n` line breaks, no control character other than `\n` and `\t`, and at most 50,000 chars. |
| `cursor` | `usize` | The number of characters before the cursor, `0..=text.chars().count()`. |

**Operations**:

| Operation | Effect |
|---|---|
| `insert_str(&str) -> Result<(), TooLong>` | Turns `\r\n` and lone `\r` into `\n`, drops other control characters, then inserts the whole result or nothing. |
| `insert_char(char) -> Result<(), TooLong>` | The same rule for one character. A control character is a no-op `Ok`. |
| `newline() -> Result<(), TooLong>` | Inserts `\n`. |
| `backspace()`, `delete()` | Remove the character before or at the cursor. They do nothing at the edges. |
| `left()`, `right()` | Move one character, crossing `\n`. |
| `up()`, `down()` | Move to the same character column of the previous or next line, clamped to its length. They do nothing on the first or last line. |
| `home()`, `end()` | Go to the start or end of the current line. |
| `view(width, height) -> EditorView` | Stateless. `top = cursor_line.saturating_sub(height - 1)`, and each line is windowed with the shared `window_line` rule of 002. |
| `submission() -> Option<PromptText>` | See §1. |
| `is_empty()` | True when the text has no character at all. |

- **`EditorView`**: `{ lines: Vec<String>, cursor: (u16 row, u16 col) }`.
- **`TooLong`**: a unit error. The caller turns it into the FR-025 limit message.
- **`Debug`**: redacted, printing `PromptEditor(<n> chars, cursor <c>)`.

**Constants**: `PROMPT_LIMIT = 50_000` (in `sessions::prompt`, re-used here), `INPUT_LINES = 5`,
`FORM_PROMPT_LINES = 3`.

## 3. `QuickPrompt` (NEW, in `src/ui/mod.rs`) and `Mode::QuickPrompt`

| Field | Type | Notes |
|---|---|---|
| `target` | `SessionId` | The session that was selected when the input opened. It never changes. |
| `name` | `String` | The session's name, copied at open for the title and messages. |
| `editor` | `PromptEditor` | The unsent text. |
| `errors` | `Vec<String>` | In-input messages (FR-025). The next key that edits or moves clears them. |

`Mode` gains `QuickPrompt(QuickPrompt)`. Its lifecycle:

```text
Browse --p on live session--> QuickPrompt
QuickPrompt --Esc--> Browse                           (text dropped, FR-007)
QuickPrompt --Ctrl+C--> quit                          (nothing written)
QuickPrompt --Enter, empty--> Browse                  (nothing sent)
QuickPrompt --Enter, sent or held--> Browse, selected = Session(target), notice
QuickPrompt --Enter, refused or failed--> QuickPrompt (text intact, errors = [message])
```

The selection warning is not stored. The renderer reads `app.observations[target].selection`.

## 4. `SessionForm` (CHANGED, `src/ui/form.rs`)

| Change | Notes |
|---|---|
| `prompt: PromptEditor` | NEW field, empty by default. It is kept across `CreateFailure` → `reopen_form` and `run_in_project_dir`, because those clone the whole form. |
| `FormFocus::Prompt` | NEW variant. The Tab order is `[Tool, Name, Isolated (when enabled), Prompt]`, wrapping; `BackTab` reverses it. |
| `SessionForm::new(..)` | Unchanged signature. Focus is `Name` (for `n`). |
| `with_focus(FormFocus) -> Self` | NEW. `p` on a header uses `with_focus(FormFocus::Prompt)`. |
| `handle_key` | When focus is `Prompt`, it applies the editor keys of research Q-11 and returns `Err(TooLong)` for the caller's message. |
| `paste(&str)` | Goes to the name when `Name` is focused, or to the editor when `Prompt` is focused. Otherwise it is ignored. |

## 5. `Session` and `SessionList` (CHANGED, `src/sessions/mod.rs`)

| Change | Notes |
|---|---|
| `Session.pending_prompt: Option<PromptText>` | NEW. `Some` only from a hold (Starting) or a creation with an initial prompt. It stays set through Waiting and Working until delivery or discard. |
| `SessionList::with_pending(id, Option<PromptText>) -> SessionList` | NEW, pure. |
| `SessionList::with_displayed(..)` | CHANGED. Setting `Exited` also sets `pending_prompt = None`. |

**Validation rules** (spec FR-010 to FR-012):

- At most one pending prompt per session; the field is an `Option`.
- A pending prompt is never present on an `Exited` session. It is cleared at the change, and
  dropped at load.
- A pending prompt is never delivered while the session is in `App.stopping` or
  `App.pending_delete`, and it is cleared when either starts.

### Pending prompt state machine

```text
          hold (Starting) / create with prompt
  (none) ─────────────────────────────────────▶ Held
    ▲                                            │  status Starting, Waiting, Working: stays Held
    │ save OK, then send OK  (Held prompt sent)  │  displayed Idle + Alive + not stopping/deleting:
    ├◀──────────────────── Delivering ◀──────────┘    clear, then save (Q-09 step 3)
    │                         │ save fails: back to Held, nothing sent, retry next poll
    │                         │ send fails: back to Held, save again, notice once (held_failures)
    │ discard: Exited, Stop, Delete, exited-at-load
    └◀────────────────────────────────────────── Held
```

`Delivering` exists only inside one `poll_host` call and is never saved. A prompt in saved state
has therefore never been sent (FR-012).

## 6. `StoredSession` and `SavedState` (CHANGED, `src/store/mod.rs`): format version 7

| Change | Notes |
|---|---|
| `CURRENT_VERSION = 7` | |
| `StoredSession.pending_prompt: Option<String>` | `#[serde(deserialize_with = "present_or_null")]`: required in version 7, `null` when nothing is held. |
| Load arm `3..=6` | Inserts `"pending_prompt": null` into every session, plus the existing per-version insertions. The file is not rewritten at load. |
| `validate_sessions` | A non-null `pending_prompt` must pass `PromptText::parse`. Otherwise the state is damaged: `sessions[i]: "pending_prompt" <reason>`. |
| `From<&SavedState> for SessionList` | Parses `pending_prompt`, and drops it when the status is `exited`. |
| `From<(&ProjectList, &SessionList, &Settings)> for SavedState` | Writes `pending_prompt` from the session, as `null` when there is none. |

The full schema and load table are in [contracts/state-store.md](./contracts/state-store.md).

## 7. `Observation` (CHANGED, `src/status/mod.rs`)

| Change | Notes |
|---|---|
| `selection: bool` | NEW. It is the answer of `AgentTool::is_selection_dialog` for the last classified screen. It is updated where `last` is set (screen hash changed), set to `false` when the session has no screen this tick or is no longer `Alive`, and never saved. |

## 8. `App` (CHANGED, `src/ui/mod.rs`)

| Change | Notes |
|---|---|
| `mode: Mode` | Gains `QuickPrompt` (§3). |
| `held_failures: BTreeSet<SessionId>` | NEW. These sessions already got their one held-prompt failure notice. A session is removed on delivery or discard (FR-013). |
| `apply_displayed` → `apply_tick(changes, removed, liveness, services)` | CHANGED. It applies the status changes and runs the delivery of research Q-09 with one save. |
| `open_quick_prompt`, `confirm_quick_prompt` | NEW. They implement research Q-10 and Q-12. |

## 9. `Action`, `SummaryState`, `KeyBindings` (CHANGED, `src/ui/keys.rs`)

| Change | Notes |
|---|---|
| `Action::QuickPrompt` | Bound to plain `p`, with the label `Quick prompt`. |
| `SummaryState::QuickPrompt` | `Enter Send  Ctrl+J New line  Esc Cancel` |
| `SummaryState::NewSessionPrompt` | `Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel`. It is used while the form's prompt field has focus, with or without isolation. |
| `Browse`, `BrowseRunning` summaries | `p Quick prompt` right after `n New session`. |

## 10. Collaborators (CHANGED)

| Item | Change |
|---|---|
| `ProcessRunner` (`src/process.rs`) | NEW required method `run_with_input(program, args, env, input: &[u8], timeout)`. `StdProcessRunner` writes `input` to a piped stdin on a thread. `ScriptedRunner` records `inputs()`. |
| `SessionGateway` (`src/session_host/mod.rs`) | NEW `send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure>`, implemented in `src/session_host/send.rs`, with `SEND_WHAT = "send the prompt"`. |
| `ScriptedHost` (`src/session_host/fake.rs`) | NEW `HostCall::SendText { handle, text }`, `push_send(Result<(), HostFailure>)`, and `sent() -> Vec<(Handle, String)>`. The default answer is `Ok(())`. |
| `AgentTool` (`src/adapters/mod.rs`) | NEW `is_selection_dialog(&self, &ScreenText) -> bool`. Claude Code answers "confident Waiting by the dialog cue". Antigravity answers `false`. `FakeDetection::with_selections(&[..])` scripts it. |

## 11. Messages (NEW, `src/ui/mod.rs`)

These are `Notice::*` constructors and `*_line` functions with the FR-025 texts verbatim. Each
takes the session name, and the failures also take the `HostFailure.detail` text. None takes
prompt text: every message constructor has a signature that contains no `PromptText` and no
`PromptEditor`. The full table is in [contracts/main-screen.md](./contracts/main-screen.md).
