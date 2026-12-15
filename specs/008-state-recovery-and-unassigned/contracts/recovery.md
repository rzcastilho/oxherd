# Contract: Launch Recovery, Host Loss, and Time in Status

**Feature**: 008 | **Modules**: `src/launch.rs`, `src/store/mod.rs`, `src/ui/mod.rs`,
`src/sessions/unassigned.rs` | **Research**: R-05 to R-07, R-10 to R-13, R-16

## 1. Launch sequence

Steps 1 to 6 are unchanged. Steps 7 and 9 change.

1. Probe the host. If it is unavailable, exit (`SessionHostUnavailable`) **before** any disk
   access, so a damaged file is left exactly as it was (spec Edge Cases).
2. Resolve and prepare the state directory.
3. Take the single-instance guard.
4. Check the TTY.
5. `load_or_create` (§2).
6. Recheck the repository flags.
7. **Reconcile and discover.** Run **one** `host.liveness()` call, **always**: it is no longer
   skipped when no record is live (R-06).
   - `Unknown(f)`: statuses unchanged, no Unassigned rows, one `Notice::host_query(f)` (R-07).
   - `NoServer`: live records become Exited at `launched_at` (unchanged). No Unassigned rows.
   - `Listing(panes)`:
     - live records whose handle is absent or dead become Exited at `launched_at` (unchanged);
     - `app.unassigned = UnassignedList::default().observed(&liveness, &sessions, launched_at)`;
     - `found_at_launch` = the live records that are `Alive` in `panes`.
   - At most one save, and only when a record changed (unchanged). Unassigned rows are never saved.
   - `host_watch.live_at_last_check` = answer was `Listing` and (any record live or
     `unassigned.any_live()`).
8. Detect the tools.
9. **Build `App`.** The notice order is unchanged: damaged, recheck, reconcile, missing tools.
   `App.launched_at = launched_at`.

A state file from a newer version stops at step 5 with the existing message, as today. No session
is listed and the file is untouched (C-2).

## 2. Damaged saved state

`store::load_or_create` keeps its behavior (C-1):

- it renames the file to `state.json.damaged-<YYYYMMDDTHHMMSSZ>`, with `-2`, `-3`, … when the name
  is taken, including by a dangling link;
- then it writes the default file and returns `DamagedCopy { path, error }`.

The copy is never read, rewritten, or deleted afterwards.

**Notice** (`Notice::damaged_state`, kind `DamagedState`, dismissed by the next non-Quit key). The
first line is exact. `<path>` is the full path of the preserved copy:

```text
Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at <path>. Running agents with no record are listed under Unassigned; add your projects again with a.
```

It is followed by one line per line of `DamagedCopy.error`, verbatim (FR-012, FR-026).

**Rename failure** (FR-014): `load_or_create` returns the existing
`LaunchError::StateUnusable { path, source }`, before any write.

- The file is byte-identical afterwards, and no default file or temp file is left.
- The message is the existing four-part text: failed `cannot prepare saved state at <path>`,
  unchanged `the existing state file, if any, was left in place`, next `check free disk space and
  permissions on <dir>, then run oxherd again`, and the OS detail verbatim. The process exits 1.
- Test seam: private `load_or_create_with(location, clock, rename)` (R-12).

## 3. Host-lost event (while running)

In `poll_host`, after the tick's single `liveness()` call:

| Answer | `host_watch` before | Effect |
|---|---|---|
| `Listing` | any | Apply the record changes and `unassigned.observed(..)`. Then set `host_watch` to whether any record or Unassigned row is live. |
| `NoServer` | `true` | Every live record becomes Exited with `since = wall` (the existing `ended_by` path). Every Working Unassigned row becomes Exited, `since = wall`. Push **one** `Notice::host_lost()`. Set `host_watch = false`. One save of the record changes. |
| `NoServer` | `false` | Records go Exited as today. No notice. |

A successful `host.create` in `start_agent` also sets `host_watch = true`. The host has just
answered with a running session, so a loss before the next poll is still reported.
| `Unknown(f)` | any | No status change, `host_watch` unchanged, existing `raise_host_query(f)` (FR-022). |

**Notice** (`Notice::host_lost`, kind `HostLost`, dismissed by the next non-Quit key, C-7). The text
is exact:

```text
The session host (tmux) is gone, and the agents it held have ended: their sessions are lost and now show Exited. oxherd does not recover them automatically. Saved sessions, and the workspaces and branches of isolated sessions, were left on disk. Delete the Exited sessions with X, then create new ones with n.
```

Guarantees:

- **H1**: the message appears at most once per loss. It re-arms only after a `Listing` with
  something live (C-5).
- **H2**: an agent ending on its own, including the last one, never produces the message: the host
  stays up (session-host contract §1), so the answer is `Listing(empty)`, not `NoServer`
  (FR-018a, C-4).
- **H3**: records are kept, workspaces and branches are untouched, and no file is removed (FR-021,
  SC-006).
- **H4**: after the loss, `n` creates a session through the unchanged creation chain, which starts
  a fresh host (story 4 scenario 3).
- **H5**: the change is visible at the first poll after the loss, within one poll interval (500 ms)
  of it, so within SC-004's 2 s.

## 4. Time in status at launch

| Case | Status start shown |
|---|---|
| Record live at launch, first decision this run **equals** saved status | saved `status_since` kept (FR-024) |
| First decision this run is a change to **Waiting or Idle**, listing gives `activity` for its handle | `clamp(activity, status_since.unwrap_or(created_at), launched_at)` (FR-023, C-13) |
| First decision this run is any other change (Working, Waiting or Idle with no activity) | `launched_at` |
| Record found ended at launch | `launched_at` (unchanged) |
| Later changes in the run | unchanged 005 rule (`first_seen` of the verdict) |
| Unassigned found at launch | `launched_at` (C-14) |
| Unassigned found while running | wall time of the discovering check (C-14) |

The value is saved as `status_since` with the tick's usual save.

## 5. Bell

No bell for:

- any status difference found at launch: the first decision of a session in a run has
  `decided == false`;
- any Unassigned discovery or Unassigned status change: these rows are never bell candidates;
- host loss: Exited never qualifies.

Bells resume for Working → Waiting/Idle transitions observed later in the run (FR-025).

## 6. Manager crash

A crash or kill of the manager stops nothing, writes nothing to any session, and resizes nothing.
On relaunch, records reattach by handle with live status. A session becomes Unassigned only if its
handle matches no record (FR-016). A kill during a save leaves the previous or the new file,
through the unchanged atomic write (FR-017).
