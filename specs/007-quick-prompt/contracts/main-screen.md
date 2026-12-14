# Contract: Main Screen — Quick Prompt Input, Form Prompt Field, Keys, Messages

**Feature**: `007-quick-prompt` | Extends the 003, 004, 005, and 006 main-screen contracts. Behavior
not listed here is unchanged.

## 1. `p` (Quick prompt) in Browse

| Selected row | Result |
|---|---|
| None (no projects) | Nothing. |
| Project header | The same refusals as `n`, in this order: no installed tool (003 text), then session limit (003 `limit_line`), then project directory missing or not a directory (003 `no_dir_lines` text, as a Session notice). If any applies, no form opens. Otherwise the New session form opens with focus on **Initial prompt**. |
| Session, status `Exited` | No input. Notice: `"<name>" has exited; only Delete (X) is available.` |
| Session in Stop or Delete in progress | No input. Notice: `"<name>" is being stopped; wait until it shows Exited.` |
| Session, any other status | The Quick prompt input opens, empty, targeting this session. |

`p` in the 004 `CreateFailed` dialog keeps its meaning (`Run in project directory`).

## 2. Quick prompt input panel

The layout is, top to bottom:

1. the list (shrinks, at least 3 rows while it has room);
2. the notices;
3. the **panel**;
4. the key summary (1 line).

The panel at 80 columns, with a warning:

```text
┌Prompt to "fix-login"─────────────────────────────────────────────────────────┐
│"fix-login" is asking for a selection; typed text may not answer it. Esc, the│
│first line of the prompt                                                      │
│second line█                                                                  │
└──────────────────────────────────────────────────────────────────────────────┘
Enter Send  Ctrl+J New line  Esc Cancel
```

- The title sits in the top border: `Prompt to "<name>"`. The name is cut with the 003
  `truncate_name` rule to fit.
- The warning takes exactly one line, clipped at the right border. It is present only while the
  target's latest observed screen is a selection dialog (see
  [tool-adapter.md](./tool-adapter.md)). It appears and disappears with the screen, never touches
  the text, and never blocks `Enter`.
- The text area is `min(5, room)` lines, never below 1. The view keeps the cursor's line visible
  (top = cursor line − height + 1, floored at 0). Each line is windowed horizontally like the 002
  inputs, never wraps, and never splits a wide character.
- The error lines (in-input messages) are wrapped inside the border below the text area.
- No colors or styles are used. The border comes from ratatui `Borders::ALL`.
- At 80×24 the panel, its warning, a two-line error, and the summary are all visible.

## 3. Keys in the input (`Mode::QuickPrompt`) and in the form's prompt field

| Key | Input | Form, prompt field focused |
|---|---|---|
| Printable char (no modifier, or Shift only) | Insert | Insert |
| `Ctrl+J` | New line | New line |
| `Enter` (no modifier) | Confirm (§4) | Create (existing `confirm_session`) |
| `Esc` | Cancel: close, drop the text | Cancel the form (existing) |
| `Backspace` / `Delete` | Remove before or at the cursor | same |
| `Left` / `Right` | One character, across line breaks | same |
| `Up` / `Down` | Same character column of the previous or next line, clamped | same |
| `Home` / `End` | Start or end of the current line | same |
| `Tab` / `Shift+Tab` | Nothing | Next or previous field |
| Other Ctrl or Alt chords | Nothing | Nothing |
| `Ctrl+C` | Quit oxherd (003); nothing written; sessions keep running | same |
| Paste | Insert at the cursor | Insert in the focused text field (name or prompt); ignored on tool and isolation |

The insertion rule (typed or pasted):

1. `\r\n` and lone `\r` become `\n`.
2. Control characters other than `\n` and `\t` are dropped.
3. If the result would make the text longer than 50,000 characters (Unicode scalar values), the
   whole insertion is refused. The text is unchanged, and the limit message is shown: in the
   input's errors, or in the form's errors.

The form's Tab order is: Tool → Name → Isolated workspace (when enabled) → Initial prompt → Tool.

## 4. Confirm in the input

The steps are tried in order. The first that applies decides the result.

| # | Condition | Result | Input |
|---|---|---|---|
| 1 | Text is empty or only space, tab, and line break | Nothing sent, no notice | Closes |
| 2 | Target is in Stop or Delete in progress | `"<name>" is being stopped; wait until it shows Exited.` | Stays, text intact |
| 3 | Host check: the target's pane is ended, the host has no server, the latest status is Exited, or the session is gone | `"<name>" has exited; nothing was sent. Your text is still here; Esc discards it.` | Stays |
| 4 | Host check failed (unknown) | `Could not send to "<name>": <error>. Nothing was sent; your text is still here. Try again, or Esc to discard it.` | Stays |
| 5 | Status Starting, a prompt already held | `"<name>" already has a held prompt; this one was not sent. Your text is still here; Esc discards it.` | Stays |
| 6 | Status Starting, nothing held | The prompt is held and saved. Notice `Prompt held for "<name>"; it will be sent when the agent is ready.` If the save failed, the 003 state-write lines show and nothing is held. | Closes (stays on save failure) |
| 7 | Status Working (incl. `?`), Waiting, or Idle | Delivered at once. Notice `Prompt sent to "<name>".` | Closes |
| 7′ | Delivery failed | `Could not send to "<name>": <error>. Nothing was sent; your text is still here. Try again, or Esc to discard it.` | Stays |

- **When the input closes after a send or hold**: `selected = the target session` and focus is on
  the list.
- **Never set by this feature**: the row's status. It follows 005 detection.
- **`<error>`**: the session host's error text, verbatim.

## 5. Form with an initial prompt

- The form's lines gain `> Initial prompt (optional):` (focused) or `  Initial prompt (optional):`
  (not focused). Below it, up to 3 editor lines are indented by two columns, with the same
  windowing as §2.
- **Confirm**: the existing validation and creation runs, and is all-or-nothing.
  - On success with a non-empty prompt, the new session's pending prompt is set in the same save
    that adds the session. The list shows it selected as `Starting`, with focus on the list.
  - With an empty prompt, the session is created exactly as before and is never sent input.
- **Refusal or failure** (name error, limit, workspace collision, agent start failure): nothing is
  created or held. The prompt field keeps its text, also when `n Different name` or
  `p Run in project directory` reopen the form.

## 6. Held prompt notices (from the observation tick)

| Event | Notice (003 notice rules: dismissed by the next non-quit key) |
|---|---|
| Held prompt delivered | `Held prompt sent to "<name>".` |
| Held prompt send failed (once per prompt) | `Could not send the held prompt to "<name>": <error>. It stays held and will be retried; attach to check the agent.` |

## 7. Key summaries

| State | Summary |
|---|---|
| Browse, header selected | `a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` |
| Browse, running session | `n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit` |
| Browse, exited session | `n New session  X Delete  ↑↓ Select  f Fold  q Quit` (unchanged) |
| Browse, no project | unchanged (no `p`) |
| Quick prompt input | `Enter Send  Ctrl+J New line  Esc Cancel` |
| Form, prompt field focused | `Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel` |
| Form, other fields | unchanged (003 and 004) |

- With a Waiting session anywhere, the Browse summaries keep their 005 prefix
  `w Next waiting  `.
- Summaries are one line, clipped at the right edge.

## 8. Privacy (FR-020, FR-023)

- No notice, error line, log, or saved field other than `sessions[].pending_prompt` contains
  prompt text.
- Every message constructor takes only the session name and the host error text.
- `Debug` of `PromptText` and `PromptEditor` prints only lengths.
