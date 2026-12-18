# Data Model: Events and Heartbeat

Phase 1 of [plan.md](./plan.md). Decisions are in [research.md](./research.md) (EH-*). Entities
of `specs/023-main-session/data-model.md` (`MainSession`, `StoredMain`, the main folder) are
used unchanged except where stated.

## 1. `MainFeed` (memory only, `src/main_feed.rs`)

| Field | Type | Meaning | Rules |
|-------|------|---------|-------|
| `queue` | `FeedQueue` | Lines that wait for Main | §2 |
| `ledger` | `HeartbeatLedger` | Started/ended since the window start | §3 |
| `gate` | `DeliveryGate` | Second-submit protection | §4 |
| `heartbeat_due` | `Option<u64>` | Wall second when the next heartbeat is built | `None` when `heartbeat_minutes` is 0 |
| `waiting_seen` | `BTreeMap<SessionId, u64>` | First wall second each session was seen Waiting in this run | Only project sessions displayed Waiting |

Owned by `App.feed`. Never written to the saved state, a log, or a file (C-7, C-16). A new
manager process starts with `MainFeed::new(launch_wall, settings)`: empty queue, ledger
`since = launch_wall`, `heartbeat_due = launch_wall + minutes*60` or `None`.

`App.main_attached: bool` is true only while `perform_main` waits for its attach client.

## 2. `FeedQueue`

- `VecDeque<Queued>`, `enum Queued { Event(String), Heartbeat }`, `QUEUE_CAP = 100`.
- `push(q)`: if `len == 100`, drop the front; then push back.
- Invariants: at most one `Heartbeat`; every `Event` text matches
  [contracts/messages.md](./contracts/messages.md) §1; pushes happen only while `App.main` is
  `Some` (C-9).
- `drop_events()` (events turned off), `drop_heartbeat()` (minutes 0), `take_all()` (delivery).

## 3. `HeartbeatLedger` and `Label`

| Field | Type | Meaning |
|-------|------|---------|
| `since` | `u64` | Window start: launch, last delivered heartbeat, or reset (C-28) |
| `started` | `BTreeMap<SessionId, Label>` | Project sessions created in the window (screen or `ctl spawn`) |
| `ended` | `BTreeMap<SessionId, Label>` | Project sessions that went to Exited or were removed in the window |

`Label { project: String, session: String }`, rendered `<project>/<session>`, captured at the
moment of the change (a removed session keeps its old name). A session can be in both maps
(C-3). `is_empty(waiting)` is true when both maps and the waiting list are empty. Reset sets
`since = wall` and clears both maps.

## 4. `DeliveryGate`

| Field | Type | Meaning |
|-------|------|---------|
| `closed_at` | `Option<Duration>` | `PollTimer` time of the last delivery; `None` = never delivered |
| `saw_busy` | `bool` | Main was observed non-Idle since `closed_at` |

- `observe(status)`: `if status != Idle { saw_busy = true }`.
- `is_open(now, status)`: `closed_at.is_none() || (saw_busy && status == Idle) || now -
  closed_at >= 60 s`.
- `closed(now)`: `closed_at = Some(now)`, `saw_busy = false`.

## 5. Event line

`[EVENT] <project>/<session>: working -> <to>` with `to ∈ {waiting, idle, exited}`
(`SessionStatus::as_str`). Produced by `event_line(label, to)` only when the filter of
[contracts/messages.md](./contracts/messages.md) §1 holds.

## 6. Heartbeat

Built from `ledger`, `waiting_seen` and the current `SessionList` at delivery time by
`heartbeat_text(...) -> Option<String>` ([contracts/messages.md](./contracts/messages.md) §2).
`None` means nothing to report.

## 7. Escalation cue

- Input: `AgentTool::last_reply_line(&ScreenText) -> Option<&str>` for Main's tool.
- `has_need_cue(line)`: `line.trim_start().starts_with("NEED:")`.
- Effect: an observed confident `Idle` of Main becomes `Waiting` before `status::step`.
- Not stored; recomputed each poll.

## 8. Settings (`src/settings.rs`)

| Field | Type | Default | Valid | Saved key |
|-------|------|---------|-------|-----------|
| `main_events` | `bool` | `true` | — | `settings.main_events` |
| `heartbeat_minutes` | `HeartbeatMinutes(u16)` | 15 | 0..=1440 (0 = off) | `settings.heartbeat_minutes` |

`HeartbeatMinutes::parse(&str) -> Result<Self, HeartbeatError>`: ASCII digits only, non-empty,
value 0..=1440. `HeartbeatError` displays "is not a whole number from 0 to 1440".

## 9. Saved state v16 deltas

See [contracts/settings-and-state.md](./contracts/settings-and-state.md) §3. Only the two
settings are added; no queue, ledger or gate data.

## 10. State machines

### 10.1 Line lifecycle

```text
change observed ──filter──▶ queued ──gate open & Main Idle & not attached──▶ delivered (removed)
                     │           │
                     │           ├── queue full: oldest dropped
                     │           ├── main_events off: Event entries dropped
                     │           ├── heartbeat_minutes 0: Heartbeat entry dropped
                     │           └── manager exits: all lost
                     └── filtered out (not Working→W/I/E, baseline, silenced, no Main, events off)
```

### 10.2 Heartbeat

```text
            wall >= due, none waiting, report non-empty
  [idle] ───────────────────────────────────────────────▶ [waiting in queue]
    ▲   wall >= due, report empty: due = wall + interval        │
    │                                                           │ delivery: text rebuilt;
    │                                                           │ empty → nothing sent
    └──────── delivered: ledger reset (since = wall), due = wall + interval ◀┘
  minutes → 0: drop marker, due = None.  0 → N or events off → on: due and ledger reset.
```

### 10.3 Main row status with the cue

| Observed (adapter) | Last reply starts `NEED:` | Value fed to `step` |
|--------------------|---------------------------|---------------------|
| Idle (confident) | yes | Waiting |
| Idle (confident) | no / `None` | Idle |
| Working / Waiting | any | unchanged |
| Undecidable / no detection | any | unchanged (resolves to Working) |

### 10.4 Gate

```text
[open] ──deliver──▶ [closed, saw_busy=false] ──Main non-Idle──▶ [closed, saw_busy=true]
   ▲                         │                                          │
   └──── 60 s elapsed ───────┘                     Main Idle ───────────┘──▶ [open]
```
