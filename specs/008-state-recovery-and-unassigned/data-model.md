# Data Model: State Recovery and Unassigned Sessions

**Feature**: `specs/008-state-recovery-and-unassigned` | **Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

Nothing in this feature is persisted beyond what exists today. `state.json` stays at format
version 7, unchanged (R-17). Every new entity below lives in memory for one manager run.

## 1. `Handle` (changed, `src/session_host/mod.rs`)

| Item | Change |
|---|---|
| `Handle::of(id: SessionId) -> Handle` | Unchanged. It is the only constructor for a handle the manager creates. |
| `Handle::listed(name: &str) -> Handle` | **New.** Wraps a name exactly as the host listed it. It is used only for Unassigned sessions (R-04). |

Invariant: a listed handle is never written to `state.json`.

## 2. `PaneInfo` (changed, `src/session_host/mod.rs`)

```text
PaneInfo { pid: u32, dead: bool, activity: Option<u64> }
```

- `activity` is the epoch second of the pane window's last output (`#{window_activity}`). It is
  `None` when tmux gives an empty or non-numeric value (R-03).
- `Liveness::Listing(BTreeMap<String, PaneInfo>)` is keyed by the exact session name, unchanged.
- An empty server is `Listing(empty)` (R-02).

## 3. `UnassignedSession` and `UnassignedList` (new, `src/sessions/unassigned.rs`)

```text
UnassignedSession {
    handle: Handle,          // exact host name (Handle::listed)
    pid: u32,                // pane process, the target of hangup/kill
    status: SessionStatus,   // only Working or Exited (FR-003, A-4)
    since: u64,              // wall seconds: status start shown as time in status
}

UnassignedList { rows: Vec<UnassignedSession> }   // always sorted by natural_cmp(handle)
```

**Operations**

| Operation | Meaning |
|---|---|
| `observed(&self, liveness: &Liveness, records: &SessionList, now: u64) -> UnassignedList` | The next list after one check. Rules in research R-05. Records of any status claim their handle (C-3). |
| `holds(&self, name: &str) -> bool` | A row of any status has this exact name (R-09). |
| `get(&self, handle: &Handle) -> Option<&UnassignedSession>` | Lookup by name. |
| `with_exited(&self, handle: &Handle, now: u64) -> UnassignedList` | That row becomes Exited, `since = now`. It is a no-op if the row is already Exited. |
| `without(&self, handle: &Handle) -> UnassignedList` | Removes the row (Delete). |
| `any_live(&self) -> bool` | Some row is Working. |
| `rows(&self) -> &[UnassignedSession]` | In display order. |

**Validation and invariants**

- No two rows share a name. A row's name never equals the handle of any record (C-3). `observed`
  enforces this on every check, and R-09 keeps new records off the names in use.
- `status ∈ {Working, Exited}`. Waiting, Idle, and Starting never occur.
- A row is only removed by `without`. It is never removed implicitly (C-10).

**State transitions**

```text
          discovered (running, unmatched)
                    │
                    ▼
               ┌─────────┐   pane gone/dead, NoServer, stop ended,
               │ Working │── attach found it ended ──────────────┐
               └─────────┘                                       ▼
                    ▲                                       ┌────────┐
                    │ same name listed running again        │ Exited │
                    └───────────── (new row, new pid) ──────└────────┘
                                                              │ Delete confirmed
            Working ── Delete confirmed ── stop ends ──►  removed from list
```

## 4. Free functions (new, `src/sessions/unassigned.rs`)

| Function | Rule |
|---|---|
| `natural_cmp(a: &str, b: &str) -> Ordering` | Splits both names into runs of ASCII digits and runs of other characters. Digit runs compare by numeric value: leading zeros are ignored, then the shorter run comes first on equal values. Other runs compare by `char`. Example: `oxherd-2 < oxherd-10 < scratch` (C-8). |
| `display_host_name(raw: &str) -> String` | Each `char::is_control` character and each Unicode format or separator character in the set listed in research R-14 becomes `?`. Everything else is kept (C-9). |

## 5. `UnassignedStop` (new, `src/sessions/stop.rs`)

```text
UnassignedStop { handle: Handle, pid: u32, phase: StopPhase, deadline: Duration, then: StopThen }
```

- `requested(handle, pid, now, timing, then)`: the deadline is `now + grace`.
- `forced(&self, now, timing)`: the deadline is `now + kill_wait`.
- The step is decided by the shared pure function
  `decide(now, state: AgentState, phase, deadline) -> StopStep`, which the existing `step(now,
  state, &Stopping)` now calls (R-08). `StopThen::MarkExited` makes the row Exited.
  `StopThen::Delete` removes the host entry if it is still listed, then removes the row.

## 6. `HostWatch` (new, in `src/ui/mod.rs`)

```text
HostWatch { live_at_last_check: bool }
```

| Event | Effect |
|---|---|
| Launch answer `Listing`, anything live after reconcile and discovery | `true` |
| Poll answer `Listing` | after the tick's changes: `true` if any record or Unassigned row is live, else `false` |
| `host.create` succeeds | `true` (the host just answered with a running session) |
| Poll answer `NoServer` with `true` | **host-lost event**: every live row becomes Exited at this check's wall time, one `Notice::host_lost`, then `false` |
| Poll answer `NoServer` with `false` | nothing extra (records still go Exited through `ended_by`, as today) |
| `Unknown` | no change |

## 7. `App` (changed, `src/ui/mod.rs`)

New fields:

| Field | Type | Purpose |
|---|---|---|
| `unassigned` | `UnassignedList` | The Unassigned group (FR-001). |
| `unassigned_stops` | `BTreeMap<Handle, UnassignedStop>` | Stops in progress on Unassigned rows (FR-006, FR-007). |
| `host_watch` | `HostWatch` | Host-lost detection (FR-018 to FR-020). |
| `recheck` | `bool` | One-shot check after an action that may leave an unrecorded terminal (C-12). |
| `launched_at` | `u64` | Wall seconds of launch (FR-023, C-14). |
| `found_at_launch` | `BTreeSet<SessionId>` | Records whose first status decision of the run uses the launch rule (R-10). |

Changed types:

| Type | Change |
|---|---|
| `Selected` | adds `Unassigned(Handle)` |
| `Mode` | adds `ConfirmStopUnassigned(Handle)` and `ConfirmDeleteUnassigned(Handle)` |
| `Effect` | adds `AttachUnassigned(Handle)` |
| `NoticeKind` | adds `HostLost`. It is ordered after `DamagedState` in the notice area. |
| `ListRow` (new, render-side) | `Project(ProjectId)`, `Session(SessionId)`, `UnassignedHeader`, `Unassigned(Handle)`. It is produced by `display_rows()`. `visible_rows()` keeps returning only selectable rows. |

`has_live_work()` becomes:

```text
!stopping.is_empty() || !unassigned_stops.is_empty() || recheck
    || any record is live || unassigned.any_live()
```

## 8. `SummaryState` (changed, `src/ui/keys.rs`)

Adds `BrowseUnassigned` and `BrowseUnassignedExited`. `summary_state(app)` picks them when the
selection is `Selected::Unassigned` with a Working or Exited row (texts in
[contracts/main-screen.md](./contracts/main-screen.md) §3).

## 9. Existing entities, unchanged in shape

- **Saved record** (`Session`, `StoredSession`): unchanged. A record matches a host session when
  `record.handle == host name`. On host loss its status becomes `exited` with
  `status_since = wall of the check`, through the existing `with_displayed` path.
- **Damaged copy** (`DamagedCopy { path, error }`): unchanged. Only the notice text built from it
  changes (contracts/recovery.md §2).
- **Observation** (`src/status/mod.rs`): unchanged. Its `decided == false` at the start of a run is
  what keeps launch differences silent (R-11).
