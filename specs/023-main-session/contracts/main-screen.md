# Contract: Main Screen, Settings, and Help for the Main Session

Decisions: [../research.md](../research.md) MS-15 to MS-18. Keys are shown with their default
bindings. In the real text, each key is the one currently bound (`KeyBindings::key_for`).

## 1. The Main row

- It is present when `App.main` is `Some` (setting on, and the create or reuse succeeded).
- It is the first row of the list, above every project header, and folding a project never hides
  it. It is not reordered when sessions start, or when projects are added or deleted.
- **Compact and Framed layouts**: one line, built like a session row (marker `> ` when selected,
  then the status symbol and label of `session_parts`), followed by the label `Main` and the tool
  display name. The row has no workspace or branch column.

  ```text
  >     ● Working  Main  Claude Code
  ```

  At narrow widths the row is shortened in the same order as a session row. The label `Main` is
  the last part to go.
- **TwoPane layout** (width ≥ 100): the Projects pane lists `Main` as its first entry. When it is
  selected, the Sessions pane is titled `Sessions · Main` and shows one card for the main
  session.
- With no project registered, the Main row is shown alone, and the existing empty-list hint on
  how to add a project is still shown below it.

## 2. Keys and mouse on the Main row

| Input | Main is live (Starting, Working, Waiting, Idle) | Main is Exited |
|---|---|---|
| Enter (Attach) / double-click | attach, as for any session; detach returns to the list with Main selected | restart: files rewritten (main-folder.md §2), new agent, row goes to Starting; a failure gives one notice and the row stays Exited. The final output is **not** shown. |
| `S` (Stop) | nothing changes; no confirmation; notice M-MAIN-KEPT | same |
| `X` (Delete) | nothing changes; no confirmation; notice M-MAIN-KEPT | same |
| `p` (Quick prompt) | Working, Waiting or Idle: the input opens, and the text is sent as on a session, with no activity entry. Starting: notice M-MAIN-STARTING; the input does not open. | the existing exited notice is not used; notice M-MAIN-EXITED |
| `f` (Fold) | nothing | nothing |
| `n` (New session) | nothing (no project selected) | nothing |
| `r` (Rename) | nothing | nothing |
| Up, Down / click | select Main like any row | same |

The mouse has no stop or delete gesture. A right or middle click does nothing, as today.

## 3. Settings screen

Item 9 is added after the existing eight items:

| Label | Saved name | Values shown |
|---|---|---|
| `Main session` | `main_session` | `on (applies at next launch)` / `off (applies at next launch)` |

Enter or Space toggles the value. It is saved with the other settings, and a save failure shows
the existing `setting_save_failed` notice. Nothing starts or stops when the value changes (C-15).

## 4. Notices

All main-session notices use the kind `NoticeKind::MainSession`, except M-MAIN-KEPT,
M-MAIN-STARTING and M-MAIN-EXITED, which are status-line notices (kind `Session`,
`OnNextNonQuitKey`). A raise replaces any earlier notice of the same kind, so at most one is
shown.

| Id | When | Text |
|---|---|---|
| M-MAIN-KEPT | Stop or Delete on Main | `Main is the main session: it ends when its agent exits, or when main_session is turned off in Settings (s) and the agent exits.` |
| M-MAIN-STARTING | Quick prompt while Main is Starting | `Main is starting; send the prompt again when it is ready.` |
| M-MAIN-EXITED | Quick prompt while Main is Exited | `Main has exited; press Enter to start it again.` |
| M-MAIN-START-FAILED | Create at launch failed | `The main session could not be started: <what failed>. Nothing was left running. Fix the cause and open oxherd again.` |
| M-MAIN-RESTART-FAILED | Restart from Exited failed | `The main session could not be started again: <what failed>. Main stays Exited; press Enter to try again.` |
| M-MAIN-LIVE-OFF | Setting off and a live `oxherd-main` at launch | `A main session is still running although main_session is off. To end it, turn main_session on in Settings (s), open oxherd again, attach to Main, and exit its agent.` |
| (no tool) | No tool installed, setting on | The existing missing-tools notice for "no supported agent tool found" gains the clause `and no main session is started`. No second notice is raised (P-A5). |

`<what failed>` is one of: `the folder <path> could not be written (<os error>)`,
`the file <path> could not be written (<os error>)`, `the session host refused it (<host text>)`,
`the state could not be saved (<os error>)`, `the path of the oxherd program could not be read`,
`no supported agent tool is installed`.
It never holds prompt text or agent output.

## 5. Help overlay

A fixed note, `MAIN_NOTE`, is added after the action groups and before `MACOS_NOTE`, separated by
a blank line:

```text
Main is the main session, pinned above all projects. Enter or a double-click attaches to it, and
starts it again when it has exited. Stop and Delete do nothing on it.
```

As for every help line, no text may be lost at any width from 1 to 120.
