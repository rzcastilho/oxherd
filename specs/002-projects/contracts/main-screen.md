# Contract: Main screen with projects

Covers: FR-001, FR-002, FR-005, FR-007 to FR-015, FR-017, FR-019 to FR-021, US1–US3, SC-001,
SC-007.

Delta over [001 main-screen contract](../../001-walking-skeleton/contracts/main-screen.md). The
empty-list hint, notice wrapping, `DamagedState` and `MissingTools` texts, and Quit semantics are
unchanged. Rendering is verified with ratatui `TestBackend::assert_buffer_lines`; no colors or
text styles are used, so every expected screen is plain text.

## Layout (top to bottom)

| Region | Height | Content |
|---|---|---|
| List area | remaining rows | No projects: the 001 centered hint `Add a project to begin`. Otherwise one header row per project, from `offset`, oldest first |
| Notice area | wrapped notice lines (0 when none) | Order: `DamagedState`, `StateWrite`, `Project`, `MissingTools` |
| Input area | 0 in Browse; otherwise wrapped error/confirmation lines + 1 input row (input modes) | See "Input area" |
| Key summary | 1 (last row) | Per mode, see "Key summary" |

No new minimum terminal size (spec edge case). When the list area has 0 rows, no header is drawn
and the selection still moves.

## Group header row

```text
<marker><fold> <name>  Starting <s>  Working <w>  Waiting <a>  Idle <i>  Exited <e>[  no isolation][  no sessions · <n> New session]
```

| Part | Text |
|---|---|
| `<marker>` | `> ` on the selected row, two spaces otherwise |
| `<fold>` | `▾` (U+25BE) unfolded, `▸` (U+25B8) folded |
| counts | From the session-count provider; zeros shown |
| `  no isolation` | Only when `repository == false` |
| `  no sessions · <n> New session` | Only when the counts' total is 0. `<n>` is the key bound to New session (`n`) |

Folded and unfolded groups both take one row in this slice (no session rows yet); a folded header
still shows its counts. A row never wraps. When it is wider than the list area:
`available = width − 4 − width(tail)` where `tail` is everything after the name; if
`width(name) > available` the name becomes its longest prefix of width `available − 1` followed by
`…` (or just `…` when `available < 2`); then the row is clipped at the right edge. Widths are
Unicode display widths; a wide character is never split.

### Scrolling

The list scrolls minimally so the selected row is always visible: a selection above the window
becomes the first visible row, one below becomes the last; the offset is clamped so the window
does not start past `projects − height` (when that is positive).

## Examples (110 columns)

### 110×8, two projects (`api` repository selected, `notes` not a repository and folded)

```text
> ▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session
  ▸ notes  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session





a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit
```

### Long name truncated, and a project with 3 Working + 1 Waiting (fake provider)

```text
  ▾ a-really-long-project-di…  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session
> ▾ web  Starting 0  Working 3  Waiting 1  Idle 0  Exited 0
```

(Name `a-really-long-project-directory-name-for-tests`, row exactly 110 columns.)

### 80 columns: name reduced to `…`, then clipped

```text
> ▾ …  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New s
```

### 110×8, add input open after a failed confirm

```text
> ▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session



Cannot open /home/dev/code/nope. No project was added. Check the path and press Enter, or press Esc to cancel.
No such file or directory (os error 2)
Add project path: ~/code/nope
Enter Confirm  Esc Cancel
```

The terminal cursor is at column 29 of row 6 (after `nope`).

## Input area

| Mode | Lines (top to bottom) |
|---|---|
| Browse | none |
| `Input(AddPath)` | inline error lines (wrapped; none until a confirm fails) then `Add project path: <text>` |
| `Input(Rename)` | inline error lines then `Rename project: <text>` (opens pre-filled with the current name, cursor at the end) |
| `ConfirmRemove` | M-CONFIRM, wrapped; no input row, no cursor |

The input row never wraps: when `prompt + text` is wider than the screen, the text scrolls
horizontally so the cursor is visible; the prompt stays. The inline error disappears when the
input closes and is replaced by the next confirm's result.

## Key summary (exact)

| State | Text |
|---|---|
| Browse, no projects | `a Add project  q Quit` |
| Browse, ≥ 1 project | `a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` |
| Input (add or rename) | `Enter Confirm  Esc Cancel` |
| ConfirmRemove | `y Remove  any other key Cancel` |

## Keys

Only key **press** events act (releases and repeats are ignored everywhere). `Ctrl+C` quits from
every mode, discarding pending input and writing nothing. Bindings are identical on Linux and
macOS.

### Browse

| Key | Modifiers | Action | Effect with no projects |
|---|---|---|---|
| `a` | none | Open empty add input | same |
| `↑`, `k` | none | Select previous (no wrap) | nothing |
| `↓`, `j` | none | Select next (no wrap) | nothing |
| `f` | none | Toggle fold of selected; write state | nothing |
| `r` | none | Open rename input pre-filled | nothing |
| `X` | none or Shift | Remove selected (confirm or refuse) | nothing |
| `n` | none | Nothing in this slice (shown in empty headers) | nothing |
| `q` | none | Quit | Quit |
| `Ctrl+C` | Control | Quit | Quit |
| anything else (`A`, `F`, `R`, `x`, `Q`, `Enter`, …) | — | Nothing (besides notice dismissal) | same |

### Input (add or rename)

| Key / event | Effect |
|---|---|
| printable `Char(c)` with no modifier or Shift only (includes `q`) | Insert at cursor |
| `Event::Paste(text)` | Insert `text` at cursor (control characters included; rejected at confirm) |
| `Backspace` | Delete the character before the cursor |
| `←` / `→` | Move cursor one character |
| `Enter` | Confirm (validate, then write or show inline error) |
| `Esc` | Close input; nothing changed or written |
| `Ctrl+C` | Quit |
| anything else (`Tab`, `↑`, `↓`, `Home`, `End`, `Delete`, Alt/Ctrl chords) | Nothing |

### ConfirmRemove

| Key | Effect |
|---|---|
| `y` (no modifiers) | Re-read counts; zero → write state without the project, select next/previous; else M-REFUSE |
| `Ctrl+C` | Quit, nothing removed |
| any other key press (`n`, `Y`, `Enter`, `Esc`, …) | Cancel; nothing changed or written |
| paste, mouse, focus, resize | Ignored; confirmation stays |

## Notice dismissal

A key press other than Quit first removes every notice whose dismissal is "next non-Quit key"
(`DamagedState`, `StateWrite`, `Project`), then performs its action. A paste, resize, mouse, or
focus event dismisses nothing. `MissingTools` never goes.

## Messages (exact)

`<name>` is the display name verbatim; `<path>` uses `Path::display()`; `<file>` is the absolute
`state.json` path; `<dir>` its directory; `<os>` is the `io::Error` text verbatim on its own
line(s).

| Id | Where | Text |
|---|---|---|
| M-DUP | `Project` notice | `<path> is already registered as "<name>"; selected it` (`<path>` = stored path of the existing project) |
| M-CONFIRM | Input area | `Remove project "<name>" from oxherd? Files in <path> are not touched.` |
| M-REFUSE | `Project` notice | `Cannot remove "<name>": it has <N> session(s). Nothing was changed. Delete its sessions first.` with `1 session` / `<N> sessions` |
| M-NAME-EMPTY | Inline (rename) | `The name is empty. The name "<old>" was kept. Type a name and press Enter, or press Esc to cancel.` |
| M-NAME-CONTROL | Inline (rename) | `The name contains control characters. The name "<old>" was kept. Remove them and press Enter, or press Esc to cancel.` |
| M-NAME-LONG | Inline (rename) | `The name is longer than 255 characters (<length>). The name "<old>" was kept. Shorten it and press Enter, or press Esc to cancel.` |
| M-SAVE | Inline (add/rename) or `StateWrite` notice (fold/remove) | `Could not save the project list to <file>. The project list was left unchanged. Free disk space or fix permissions on <dir>, then try again.` + `<os>` |
| M-SAVE-UNCONFIRMED | `StateWrite` notice | `The project list was saved to <file>, but the save could not be confirmed on disk. The change is shown, but may be lost if the machine stops before the next save. Check free space and permissions on <dir>.` + `<os>` |
| M-RECHECK-SAVE | `StateWrite` notice at launch | `Could not save updated repository flags to <file>. Saved state was left unchanged; the updated flags are used for this run only. Free disk space or fix permissions on <dir>, then restart oxherd.` + `<os>` |

Path errors (inline, add input): [add-project-path.md](./add-project-path.md) "Error texts".

## Terminal lifecycle (changed)

| Moment | Operations, in order |
|---|---|
| Open | install panic hook → enable raw mode → enter alternate screen → hide cursor → **enable bracketed paste** |
| Quit / Ctrl+C / I/O error / panic | **disable bracketed paste** → leave alternate screen → disable raw mode → show cursor |

The cursor is shown by ratatui only on frames where an input is open (`Frame::set_cursor_position`).
Verified with the fake `TerminalControl` (call order) and, end to end, by pasting with
`tmux paste-buffer -p` into a throwaway pane.
