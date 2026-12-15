# Data Model: View an Exited Session's Last Output

Every entity here is **transient**. Nothing is added to `state.json`, its format version, or any
saved field (FR-012). Decision numbers (E-xx) refer to [research.md](./research.md).

## FinalOutput (new, `src/session_host/output.rs`)

What the host still holds for one ended session, read once per Attach (E-03 to E-06).

```text
enum FinalOutput {
    Held(Vec<String>),   // rows, oldest first; empty = the agent drew nothing (FR-006)
    Gone,                // host does not hold it, cannot be reached, or the read failed or timed out (FR-005)
}
```

| Rule | Source |
|---|---|
| `Held` only when the frame parses and `pane_dead = 1`. | E-06 |
| The last captured row is dropped when it starts with `Pane is dead`. This rule runs first, and only for a dead pane. | FR-020, E-04 |
| Each row is sanitized, cut to `MAX_COLUMNS` (1000) characters, and trimmed of trailing spaces. | FR-014, E-05 |
| Trailing empty rows are removed. Then at most the last `FINAL_OUTPUT_ROWS` (500) rows are kept. | FR-003, E-05 |
| `Held(vec![])` when no row is left. | FR-006 |
| `Gone` carries no text. Stdout is never read on a non-zero exit. | FR-012, E-06 |

Constant: `pub const FINAL_OUTPUT_ROWS: usize = 500;`

## SessionGateway (changed, `src/session_host/mod.rs`)

Two methods are added. Neither is ever called for a session that the manager shows as live.

| Method | tmux command (after `-L <socket>`) | Result |
|---|---|---|
| `final_output(&self, handle: &Handle) -> FinalOutput` | `display-message -p -t =<h>: "#{session_name} #{pane_dead} #{history_size} #{pane_height}" ; capture-pane -p -S - -t =<h>:` | see `FinalOutput`; never fails |
| `detach(&self, handle: &Handle) -> Result<(), HostFailure>` | `detach-client -s =<h>` | `Ok` on exit 0, and also when no server runs or the session is gone. Otherwise `HostFailure { what: "detach from the ended session", detail }` |

`config::HOST_CONFIG`: `remain-on-exit off` becomes `remain-on-exit on` (E-01). The rest of the
chain is unchanged.

## ScriptedHost and HostCall (changed, `src/session_host/fake.rs`, test only)

| Addition | Behavior |
|---|---|
| `push_final_output(FinalOutput)` | Queues answers. The last one repeats. The default is `Gone`. |
| `push_detach(Result<(), HostFailure>)` | Queues answers. The default is `Ok(())`. |
| `HostCall::FinalOutput(Handle)` | Recorded on every `final_output` call. |
| `HostCall::Detach(Handle)` | Recorded on every `detach` call. |

## OutputTarget (new, `src/ui/mod.rs`)

The row the view or message belongs to.

```text
enum OutputTarget {
    Session(SessionId),     // a recorded session
    Unassigned(Handle),     // an Unassigned row (feature 008)
}
```

## OutputView (new, `src/ui/mod.rs`)

```text
struct OutputView {
    target: OutputTarget,
    name: String,            // the display name: session name, or display_host_name(handle)
    content: OutputContent,
}

enum OutputContent {
    Lines(Vec<String>),      // FinalOutput::Held with at least one row
    Empty,                   // FinalOutput::Held(vec![])
    Gone,                    // FinalOutput::Gone
}
```

Built once, from one `final_output` call, when Enter is pressed on an Exited row. It is not
refreshed while open (A-5). It is dropped when the mode changes, so the rows live only while the
view is open (FR-012).

## Mode (changed, `src/ui/mod.rs`)

`Mode::FinalOutput(OutputView)` is added.

State transitions:

```text
Browse ──Enter on Exited row──▶ FinalOutput(Lines | Empty | Gone)
FinalOutput(any) ──detach key──▶ Browse              (selection unchanged)
FinalOutput(Gone) ──Esc──▶ Browse                    (selection unchanged)
FinalOutput(Gone) ──X / Shift+X──▶ ConfirmDelete(decision)        (record)
                                 └▶ ConfirmDeleteUnassigned(handle) (Unassigned)
FinalOutput(any) ──Ctrl+C──▶ quit (as on every manager screen)
FinalOutput(any) ──any other key, paste, mouse──▶ unchanged
```

Validation: no transition out of `FinalOutput` calls `SessionGateway::{create, attach, send_text,
remove}`. It never changes a session's status and never writes `state.json` (FR-009, FR-013). The
only host call in this whole flow is the one `final_output` call on entry.

## SummaryState (changed, `src/ui/keys.rs`)

| State | Text |
|---|---|
| `BrowseExited` (changed) | `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  q Quit` |
| `BrowseUnassignedExited` (changed) | `Enter Attach  X Delete  ↑↓ Select  q Quit` |
| `FinalOutput` (new) | `Ctrl+] Back` (the view and the "no output" message) |
| `OutputGone` (new) | `X Delete  Ctrl+] Back  Esc Back` |

New items in `src/ui/keys.rs`: `pub const DETACH_LABEL: &str = "Ctrl+]";` and `pub fn
is_detach(event: &KeyEvent) -> bool`. The function accepts a press of `Char(']')` or `Char('5')`
with exactly CONTROL (E-10). `config::hint_text` uses `DETACH_LABEL`.

## Notice (changed, `src/ui/mod.rs`)

| Id | Change |
|---|---|
| M-S-EXITED `session_exited(name)` | New text: `"<name>" has exited; press Enter to view its last output, or X to delete it.` (E-13). Attach no longer pushes it. |
| M-S-ENDED `session_ended(name)` | Text unchanged. Now also pushed when the tick marked the attached session Exited during the attach (E-08). |

## Attach bookkeeping (changed, `src/ui/mod.rs`)

| Item | Change |
|---|---|
| `perform` / `perform_unassigned` | Read `live_before` (the record or row status `is_live()` / `Working`) before attaching. Pass the handle to `wait_for_client`. |
| `wait_for_client(client, app, services, target)` | After each tick: if the attached target is no longer live and no detach was sent yet, call `services.host.detach(&handle)` once. A failure is ignored (A-E5). |
| `after_attach(id, liveness, live_before, services)` | If `live_before` and the record is now Exited, push M-S-ENDED. The existing Ended branch still marks it Exited and pushes M-S-ENDED. |
| `after_attach_unassigned(handle, liveness, live_before, services)` | The same rule for an Unassigned row. |

## UnassignedList (changed, `src/sessions/unassigned.rs`)

`observed` also discovers a listed **dead** pane with no record and no existing row, as an Exited
row (`found(handle, pane, now)` sets `status = Exited` when `pane.dead`). The other rules are
unchanged: a record of any status claims its handle, an Exited row whose name runs again becomes
Working, and rows leave only through `without` (E-16).

## Relationships

```text
Exited Session (record) ──handle──▶ host entry (dead pane, held output) ──final_output──▶ FinalOutput ──▶ OutputView
Unassigned row (Exited) ──handle──▶ same
Delete (record or Unassigned) ──remove (kill-session)──▶ host entry released (FR-018)
```
