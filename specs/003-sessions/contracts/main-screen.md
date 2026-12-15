# Contract: Main screen with sessions

Covers: FR-001 … FR-007, FR-010 … FR-025, FR-030 … FR-033, US1–US5, SC-001, SC-002, SC-010.

Delta over [002 main-screen contract](../../002-projects/contracts/main-screen.md). Header rows,
truncation of headers, scrolling, text-input editing, the Remove confirmation, and notice wrapping
are unchanged unless stated. Rendering stays plain text (no colors or styles) and is verified with
`TestBackend::assert_buffer_lines`.

## List rows

Visible rows, top to bottom: for each project in order, its header; when the project is unfolded,
its sessions in creation order. Selection, `↑/k`, `↓/j`, and minimal scrolling work over visible
rows (002 rules, rows instead of headers).

### Session row

```text
<marker>    <symbol> <label>  <name>  <tool>  project dir[  stopping…]
```

| Part | Text |
|---|---|
| `<marker>` | `> ` on the selected row, two spaces otherwise |
| indent | four spaces |
| `<symbol> <label>` | `● Working` (U+25CF) or `○ Exited` (U+25CB) |
| `<name>` | Session name as typed |
| `<tool>` | Tool display name (`Claude Code`) |
| `project dir` | Literal; isolated workspaces arrive in 004 |
| `  stopping…` | Only while Stop or Delete is in progress for the session (U+2026) |

A row never wraps. When wider than the list area: (1) drop `  <tool>`; (2) if still too wide,
truncate the name to its longest prefix that fits followed by `…` (just `…` when nothing fits);
(3) clip at the right edge. Widths are Unicode display widths.

### Header row

Unchanged format. Counts come from `App.sessions`: `Working <w>` and `Exited <e>` count records;
`Starting`, `Waiting`, `Idle` stay `0`. `  no sessions · n New session` appears only when the
project has no session record at all. Folded headers show the same counts.

### Example (110×12), one project with a running and an exited session, running one selected

```text
  ▾ api  Starting 0  Working 1  Waiting 0  Idle 0  Exited 1
      ○ Exited  fix-login  Claude Code  project dir
>     ● Working  session-1  Claude Code  project dir
  ▸ notes  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session








n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit
```

### Example, 30 columns, session row selected while stopping

```text
>     ● Working  …  project di
```

(Exactly 30 columns. The tool is dropped first; the tail `  project dir  stopping…` leaves no room
for the name, so it becomes `…`; then the row is clipped at the right edge.)

## New-session form

Opened by `n` (FR-001) on a header or a session row. It occupies the input area (above the key
summary) and closes with `Esc`, a successful create, or a limit refusal at confirm.

```text
New session in "<project name>"
  Tool: Claude Code
> Name: <text>
  Isolated workspace: off (not available in this version)
[Another agent is running in <path>; both agents will share its files.]
[<inline error lines>]
```

- `> ` marks the focused field (`Tool` or `Name`); the isolated line is never focused.
- With the name focused the terminal cursor is in the name text (002 `TextInput`, horizontal
  scrolling unchanged).
- The warning line appears when the project had a Working session at `n` time (FR-007).
- Inline error lines: the name error, or a creation failure with its `<os>` lines; replaced by the
  next confirm's result.

## Key summary (exact)

| State | Text |
|---|---|
| Browse, no projects | `a Add project  q Quit` |
| Browse, header selected | `a Add project  n New session  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` |
| Browse, Working session selected | `n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit` |
| Browse, Exited session selected | `n New session  X Delete  ↑↓ Select  f Fold  q Quit` |
| New-session form | `Enter Create  Tab Next field  Esc Cancel` |
| ConfirmStop | `y Stop  any other key Cancel` |
| ConfirmDelete | `y Delete  any other key Cancel` |
| Add/rename input, ConfirmRemove | 002 texts, unchanged |

A session row that is stopping shows the summary of its status (Working).

## Keys

Only key presses act. `Ctrl+C` quits from every mode (writing nothing, stopping nothing); while
attached the manager reads no keys at all.

### Browse

| Key | Header selected | Working session | Exited session | Stopping session |
|---|---|---|---|---|
| `n` | Open form for the project | Open form for its project | same | same |
| `Enter` | nothing | Attach | M-S-EXITED | M-S-STOPPING |
| `S` (none or Shift) | nothing | ConfirmStop | M-S-EXITED | M-S-STOPPING |
| `X` (none or Shift) | Remove (002) | ConfirmDelete (running text) | ConfirmDelete (exited text) | M-S-STOPPING |
| `f` | Toggle fold (002) | Fold its project, select header | same | same |
| `r` | Rename (002) | nothing | nothing | nothing |
| `a`, `↑/k`, `↓/j`, `q` | 002 | 002 | 002 | 002 |

`n` refusals (no form opens): no installed tool → M-S-NO-TOOL; live sessions ≥ limit →
M-S-LIMIT. With no projects `n` does nothing.

### New-session form

| Key / event | Effect |
|---|---|
| `Tab`, `Shift+Tab` (`BackTab`) | Toggle focus Tool ↔ Name |
| `←` / `→` on Tool | Previous / next offered tool (no change with one tool) |
| Name focused: printable chars (incl. `q`), paste, `Backspace`, `←`, `→` | 002 text-input editing |
| `Enter` (either field) | Confirm: steps of research S-03 |
| `Esc` | Close; nothing created or written |
| `Ctrl+C` | Quit; nothing created or written |
| anything else | nothing |

### ConfirmStop / ConfirmDelete

Only `y` with no modifiers confirms; every other key press (`n`, `Y`, `Enter`, `Esc`, …) cancels
with nothing changed. Paste, mouse, focus, resize are ignored and keep the confirmation.

## Confirm effects

| Confirmation | Effect of `y` |
|---|---|
| Stop | Listing: Ended → mark Exited, write, notice M-S-EXITED; Alive(pid) → hang-up, row `stopping…`; Unknown → M-S-HOST-QUERY, nothing changed |
| Delete, session Working | as Stop, then on Ended: remove record, write, select next row else previous |
| Delete, session Exited | Listing: handle absent → remove record, write; present and Alive → as Delete Working; Unknown → M-S-HOST-QUERY, record kept |

## Messages (exact)

`<name>` session name; `<project>` project name; `<path>` project path; `<file>`/`<dir>` the state
file and directory; `<os>` verbatim underlying text on its own line(s). Texts marked (spec) are
copied from the spec's Clarifications.

| Id | Where | Text |
|---|---|---|
| M-S-LIMIT (spec) | `Session` notice at `n`; inline at confirm | `Cannot create a session: <count> of <limit> sessions are not Exited (limit <limit>). Nothing was created. Stop or delete a session first; the limit will be adjustable in Settings in a later release.` |
| M-S-NO-TOOL (spec) | `Session` notice at `n` | `Cannot create a session: no supported agent tool is installed (looked for: claude). Nothing was created. Install Claude Code, then press n again.` |
| M-S-NO-DIR (spec) | inline | `Cannot create a session: <path> does not exist or is not a directory. Nothing was created. Restore the directory, then try again.` + `<os>` |
| M-S-START-TOOL | inline | `Could not create session "<name>": the executable "claude" was not found on PATH. Nothing was created and no agent is left running. Install Claude Code, then press Enter again.` |
| M-S-START-QUERY | inline | `Could not create session "<name>": the session host could not be asked which agents are running. Nothing was created and no agent is left running. Press Enter to try again; if this keeps happening, quit and restart oxherd.` + `<os>` |
| M-S-START-HOST | inline | `Could not create session "<name>": the session host could not start the agent. Nothing was created and no agent is left running. Press Enter to try again, or press Esc to cancel.` + `<os>` |
| M-S-START-SAVE | inline | `Could not create session "<name>": saved state could not be written to <file>. Nothing was created and no agent is left running. Free disk space or fix permissions on <dir>, then press Enter again.` + `<os>` |
| M-S-ROLLBACK | inline | `Could not create session "<name>": saved state could not be written to <file>, and the agent that was started could not be ended. Nothing was saved; the agent may still be running in the session host. Quit oxherd and end the process yourself.` + `<os>` |
| M-S-SHARED (spec) | form | `Another agent is running in <path>; both agents will share its files.` |
| M-S-NAME-REQUIRED (spec) | inline | `Name is required.` |
| M-S-NAME-LONG (spec) | inline | `Name must be at most 40 characters.` |
| M-S-NAME-CHARS (spec) | inline | `Name may contain only letters, digits, and hyphens.` |
| M-S-NAME-FIRST (spec) | inline | `Name must start with a letter or a digit.` |
| M-S-NAME-TAKEN (spec) | inline | `"<existing name>" already exists in this project (names ignore letter case).` |
| M-S-CONFIRM-STOP (spec) | input area | `Stop "<name>"? Its agent will be ended. Files are not touched.` |
| M-S-CONFIRM-DELETE (spec) | input area | `Delete "<name>"? Files are not touched.` |
| M-S-CONFIRM-DELETE-RUNNING (spec) | input area | `Delete "<name>"? Its agent is still running and will be ended first. Files are not touched.` |
| M-S-EXITED (spec) | `Session` notice | `"<name>" has exited; only Delete (X) is available.` |
| M-S-ENDED (spec) | `Session` notice | `The agent in "<name>" ended. The session is now Exited; press X to delete it.` |
| M-S-KILL-FAILED (spec) | `Session` notice | `Could not end the agent in "<name>". The session was left running. Try Stop again, or end the process yourself.` + `<os>` (when there is one) |
| M-S-STOPPING (spec) | `Session` notice | `"<name>" is being stopped; wait until it shows Exited.` |
| M-S-HOST-QUERY | `HostQuery` notice | `Could not ask the session host which agents are running. Session statuses were left unchanged. oxherd asks again every second; if this keeps happening, quit and restart oxherd.` + `<os>` |
| M-S-SAVE-STATUS | `StateWrite` notice | `Could not save session statuses to <file>. The new statuses are shown, but saved state was left unchanged; they are saved with the next change. Free disk space or fix permissions on <dir>.` + `<os>` |
| M-S-SAVE-DELETE | `StateWrite` notice | `Could not delete "<name>": saved state could not be written to <file>. The session was kept and saved state was left unchanged. Free disk space or fix permissions on <dir>, then press X again.` + `<os>` |

Notice order on screen: `DamagedState`, `StateWrite`, `HostQuery`, `Session`, `Project`,
`MissingTools`. `Session`, `HostQuery`, and `StateWrite` go on the next non-Quit key press. At most
one `HostQuery` notice exists (a new one replaces it).

## Event loop and terminal lifecycle (changed)

| Item | Contract |
|---|---|
| `EventSource::next(timeout: Option<Duration>) -> io::Result<Option<Event>>` | `None` timeout blocks; `Ok(None)` = timed out |
| Loop | draw → `next(app.next_wake(now))` → handle event (if any) → `app.tick(now)` → perform `app.effect` (attach) → quit check |
| `next_wake` | next poll when any session is Working or stopping; else earliest stop deadline; else `None` |
| Attach | `suspend` → `host.attach` → `resume` → `terminal.clear()` → `app.after_attach` |
| `TerminalSession::suspend()` | bracketed paste off → leave alternate screen → show cursor (raw mode stays on) |
| `TerminalSession::resume()` | enter alternate screen → hide cursor → bracketed paste on |
| Open / restore | 002 order, unchanged; restore after a suspend skips the steps already undone |

Verified with the recording `TerminalControl` (call order) and end to end in a throwaway tmux
pane (attach, keys, `Ctrl+C`, resize, `Ctrl+]`, `TMUX` set to a dummy value).
