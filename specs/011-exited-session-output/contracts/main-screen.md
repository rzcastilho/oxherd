# Contract: Main screen — final output view and messages

Extends the main-screen contracts of features 003, 008, and 010. Texts are exact. `<name>` is the
session name, or `display_host_name(handle)` for an Unassigned row. The default keys are Enter
(Attach), `X` (Delete), and `Ctrl+]` (detach). Decision numbers refer to
[research.md](../research.md).

## §1 Enter on an Exited row

| Row | Host call | Screen opened |
|---|---|---|
| Exited record, not being stopped | one `final_output(handle)` | §2, §3, or §4 depending on the answer |
| Exited Unassigned row | one `final_output(Handle::listed(name))` | the same |
| Record being stopped | none | M-S-STOPPING notice (unchanged) |
| Live record or Working Unassigned row | — | live attach (unchanged) |

There is no notice and no write. The selected row does not change. M-S-EXITED is no longer shown
for Enter.

## §2 Output view (`FinalOutput::Held` with rows)

```text
"<name>" — final output (read-only)
<output row>
<output row>
…
<last non-blank output row>
Ctrl+] Back
```

- Row 0 is the header, clipped to the width.
- The output area runs from row 1 to the row above the notices and the key summary. It shows the
  **last** rows that fit. The last non-blank row is directly above the notices or the summary
  (FR-003). A short output starts at row 1, and the rows below it are empty.
- Each row is clipped to the width and never wrapped (FR-017). No scrolling (A-9).
- The text is drawn as plain text, with no style taken from the agent (FR-014).

## §3 No-output message (`FinalOutput::Held(vec![])`)

```text
"<name>": the agent ended without any output. Press Ctrl+] to go back.
```

The message is wrapped to the width from row 0. Key summary: `Ctrl+] Back`.

## §4 No-longer-available message (`FinalOutput::Gone`)

```text
"<name>": final output no longer available. Press X to delete it, or Ctrl+] to go back.
```

The message is wrapped to the width from row 0. Key summary: `X Delete  Ctrl+] Back  Esc Back`.
It is never a blank screen (FR-005, SC-003).

## §5 Keys

| Key | §2 view | §3 no output | §4 gone |
|---|---|---|---|
| `Ctrl+]` (also reported as `Ctrl+5`) | list, same row selected | list, same row selected | list, same row selected |
| `Esc` | nothing | nothing | list, same row selected |
| `X`, Shift+X | nothing | nothing | the Delete question of the row, as on the list (§6) |
| `Ctrl+C` | quits the manager (003 FR-031) | quits | quits |
| `q`, Enter, letters, arrows, `p`, `S`, `n`, Tab, paste, resize | nothing (a resize redraws) | nothing | nothing |

"Nothing" means: no host call, no mode change, no notice change, and no write. No key in any of
the three screens creates, starts, stops, revives, or sends input to a session (FR-002, FR-009,
SC-002).

## §6 Delete from §4

- Record: exactly `request_delete(id)`. The question is the 003/004/010 one the list would open
  (`Plain`, `Clean`, `Dirty`, `Unverified`, `ProjectMissing`, or `PlainProjectMissing`).
- Unassigned row: exactly `request_delete_unassigned(handle)`.
- Every answer, and every cancel, behaves as on the list. A cancel returns to the list, not to §4.

## §7 Key summaries on the list (FR-016)

| Selected row | Summary (with no session Waiting) |
|---|---|
| Exited record | `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  q Quit` |
| Exited Unassigned row | `Enter Attach  X Delete  ↑↓ Select  q Quit` |

While a session is Waiting, both summaries start with `w Next waiting  `, as today.

## §8 Notices

| Id | When | Text |
|---|---|---|
| M-S-EXITED (changed) | `S` on an Exited row (record or Unassigned); `y` on a stop question whose agent has ended in the meantime; `p` on an Exited row | `"<name>" has exited; press Enter to view its last output, or X to delete it.` |
| M-S-ENDED (unchanged text) | The agent ended while the user was attached, found either by the attached loop's tick or by the query after the client returns | `The agent in "<name>" ended. The session is now Exited; press X to delete it.` |

The Quick prompt input line for a session that exited during input (`prompt_exited_line`) is
unchanged (FR-010).

## §9 Live attach when the agent ends (FR-019)

While attached, the loop ticks as today. When a tick shows the attached session Exited, the
manager calls `detach(handle)` once (session-host.md §3). The tmux client returns, the list is
drawn with the same row selected, and M-S-ENDED is shown. The user is never left in a client on a
dead pane while the detach call works.

## §10 Lifetime

- An Exited row stays until Delete. Ticks, wake checks, availability passes, and restarts never
  remove or hide it (FR-011, SC-006).
- After a manager restart, a held dead pane with a record shows as Exited and §2 works. A held dead
  pane with no record shows as an Exited Unassigned row, and §2 works (FR-015, FR-018, E-16).
- After host loss, every Exited row's Enter opens §4.
