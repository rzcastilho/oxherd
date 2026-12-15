# Contract: Main Screen: Unassigned Group, Keys, and Messages

**Feature**: 008 | **Modules**: `src/ui/mod.rs`, `src/ui/render.rs`, `src/ui/keys.rs` |
**Research**: R-14, R-15, R-18

## 1. Layout of the list

The Unassigned group comes after all projects. It appears only when `app.unassigned` has at least
one row (FR-001).

```text
  ▾ api  Working 1
>     ● Working  session-1  claude  project dir  3m
    Unassigned  2
      ● Working  oxherd-2  12s
      ○ Exited  oxherd-10  1m
```

**Header** (never selectable, never folded, never marked): exactly

```text
"    Unassigned  {count}"
```

That is four spaces: the two-column marker, the fold-glyph column, and one space. `count` is the
number of rows, live and Exited. When the width is short, the header is cut with `truncate_name`.

**Row**: `"{marker}    {symbol} {label}  {name}{stopping}  {time}"`

| Part | Value |
|---|---|
| marker | `"> "` when selected, else two spaces |
| symbol and label | `● Working` or `○ Exited` |
| name | `display_host_name(raw)`: control and format characters become `?` (C-9) |
| stopping | `"  stopping…"` while an `UnassignedStop` runs for it |
| time | `format_elapsed(now − since)` |

No tool, no location, no confidence flag, and no preview, because the tool is unknown (FR-003).
When the row is too wide, the time is dropped first, then the name is cut with `…` (the same
helpers as session rows). Nothing wraps.

**Order**: `natural_cmp` on the raw host name (`oxherd-2` before `oxherd-10`).

**Scrolling and selection**: drawing and `scroll_to_selection` use `display_rows()`, which includes
the header. `↑`/`↓` move over `visible_rows()`, which excludes it, so selection goes straight from
the last project row to the first Unassigned row and back (C-8). When the selected Unassigned row
is deleted, selection moves to the next selectable row, else the previous one (the existing session
rule). When the group disappears, the header disappears with it.

## 2. Keys on an Unassigned row

| Key (default) | Action | Unassigned Working | Unassigned Exited |
|---|---|---|---|
| `Enter` | Attach | attach (§4) | notice `"<name>" has exited; only Delete (X) is available.` |
| `S` | Stop | `ConfirmStopUnassigned` | same exited notice (C-11) |
| `X` | Remove/Delete | `ConfirmDeleteUnassigned` | `ConfirmDeleteUnassigned` |
| `n`, `p`, `f`, `r` | New session, Quick prompt, Fold, Rename | nothing happens, no notice | nothing happens, no notice |
| `↑`/`↓`, `w`, `a`, `q` | unchanged | unchanged | unchanged |

While a stop runs on the row, Attach, Stop, and Delete push the existing
`Notice::session_stopping(<name>)`. `<name>` is always `display_host_name(raw)`.

## 3. Key summaries

| State | Text (default bindings) |
|---|---|
| `BrowseUnassigned` | `Enter Attach  S Stop  X Delete  ↑↓ Select  q Quit` |
| `BrowseUnassignedExited` | `X Delete  ↑↓ Select  q Quit` |

Both start with `w Next waiting  ` while any recorded session is Waiting, like the other browse
states. Each text is built from `pair(..)` like the existing summaries, so rebinding a key changes
its text.

## 4. Attach

- `Effect::AttachUnassigned(handle)` → `host.attach(&handle, &hint)` with
  `hint = hint_text(<display name>, "Unassigned")`, which gives `Ctrl+] Detach  oxherd-2 · Unassigned`.
- The detach path is the same as for a recorded session: suspend, attach, wait, resume, then one
  `liveness()` call. If the session ended, the row becomes Exited and the existing
  `Notice::session_ended(<name>)` is pushed. The selection is not changed, so the same row stays
  selected (FR-005).
- No bell bookkeeping: Unassigned rows never ring.

## 5. Confirmations (default is the non-destructive choice)

`y` with no modifier confirms. Any other key cancels and changes nothing.

| Mode | Text (exact) | Summary |
|---|---|---|
| `ConfirmStopUnassigned` | `Stop "<name>"? Its agent will be ended. Files are not touched.` (existing `confirm_stop_line`) | `y Stop  any other key Cancel` |
| `ConfirmDeleteUnassigned`, row Working | `Delete "<name>"? It has no record in oxherd: its running session will be ended and removed from the session host. Files are not touched.` | `y Delete  any other key Cancel` |
| `ConfirmDeleteUnassigned`, row Exited | `Delete "<name>"? It is removed from the list. Files are not touched.` | `y Delete  any other key Cancel` |

**On confirm** (one `liveness()` call):

| State | Stop | Delete |
|---|---|---|
| `Alive(pid)` | hangup to the process group, then `UnassignedStop(MarkExited)` (graceful, then forced after 5 s) | hangup, then `UnassignedStop(Delete)` |
| `Ended` | row becomes Exited | `host.remove` if still listed, then remove the row |
| `Unknown(f)` | `raise_host_query(f)`, nothing changes | same |
| Forced kill fails | existing `Notice::kill_failed(<name>, detail)`; row stays Working | same |
| `host.remove` fails | row is removed; `recheck` is set, so the session reappears within 2 s if it is still running (C-12) | — |

No path calls the workspace service, writes `state.json`, or removes any file (FR-007, FR-008,
SC-006).

## 6. Notice area

New kind `HostLost`. The display order is DamagedState, **HostLost**, StateWrite, HostQuery,
Session, Project, MissingTools. Both new texts are in [recovery.md](./recovery.md) §2 and §3.
Neither blocks the list or asks a question. Both are dismissed by the next key that is not Quit
(C-7).

## 7. Session limit

`live_count()` counts records only, as today. Unassigned rows never count, and they never cause the
limit notice (FR-010).

## 8. Pointer input

There is none. The UI ignores mouse events today, and this feature adds none (R-14).
