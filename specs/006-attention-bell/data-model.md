# Data Model: Attention Bell

**Feature**: `006-attention-bell` | **Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

Only `Settings` is saved. Everything else is transient, plain values held by `App` (so `App` stays
`Clone + PartialEq`), and dropped on quit (FR-011, FR-015).

## Settings (saved)

`src/settings.rs`

| Field | Type | Default | Rule |
|---|---|---|---|
| `bell_enabled` | `bool` | `true` | Read at launch from `state.json`; never changed in this slice (FR-013). |

- Held as `App.settings`. Every write of saved state carries it unchanged (FR-014, US5-4).
- Stored form: `StoredSettings { bell_enabled: bool }` under the top-level `settings` key of
  `state.json` version 6 ([contracts/state-store.md](./contracts/state-store.md)).
- No other bell data is stored: no last bell time, no interval, no missed transitions (FR-015).

## Bell-triggering transition (derived, never stored)

A displayed status change of one session produced by `App::observe` in one tick:

| Field | Type | Source |
|---|---|---|
| `id` | `SessionId` | the session |
| `from` | `SessionStatus` | `session.status` before the change |
| `to` | `SessionStatus` | `change.shown.status` |

`qualifies(from, to)` ⇔ `from == Working && to ∈ {Waiting, Idle}`. Every other pair, every
marker-only change, and every change to Exited does not qualify (FR-001, FR-002). The full matrix
is in [contracts/bell.md](./contracts/bell.md).

## Bell candidate (input of one decision)

| Field | Type | Meaning |
|---|---|---|
| `id` | `SessionId` | the session |
| `qualifies` | `bool` | `qualifies(from, to)` |
| `decided` | `bool` | the session's baseline was decided **before** this change (FR-012) |
| `stopping` | `bool` | `App.stopping` holds the session (FR-002) |

## Observation (changed)

`src/status/mod.rs` — two new plain fields on the existing per-session tracker record.

| Field | Type | Rule |
|---|---|---|
| `agreeing` | `u8` | Consecutive observations whose target equals the displayed status. +1 (saturating) when a `step` returns neither `pending` nor `change`; 0 when a step returns a `pending` or a `change`; 0 on `forget_pending` (failed or missing capture, wall gap). |
| `decided` | `bool` | Becomes `true` when `agreeing` reaches `HOLD`, or when a change of the row (status or marker) is applied. Never goes back to `false` while the record exists. A new record (first observation of this run, or a session created in this run) starts `false`. |

State transitions of `decided` for one session:

```text
            (agreeing reaches HOLD) or (any displayed change applied)
 undecided ─────────────────────────────────────────────────────────▶ decided
     ▲                                                                   │
     └──── record dropped (session ended, deleted, or manager quit) ◀────┘
```

The change that moves a session from undecided to decided is checked against the bell with
`decided = false`, so it never rings. A session that becomes Exited loses its record; Exited
never rings anyway.

## BellState (transient)

`src/status/bell.rs`, held as `App.bell`.

| Field | Type | Meaning |
|---|---|---|
| `last_rung` | `Option<Duration>` | `PollTimer` time of the last ring (or failed ring attempt); `None` before the first. |
| `attached` | `Attached` | which session is quiet because of Attach |

`Attached`:

| Variant | Set by | Quiet for | Leaves when |
|---|---|---|---|
| `None` | start; expiry | nobody | `perform` starts an attach |
| `Now(SessionId)` | `perform`, before the client starts | that session | the client exits (or fails to start) |
| `Until(SessionId, Duration)` | `perform`, after `resume` + `clear`, with `timer.now() + detach_quiet` | that session while `now ≤ until` | first decision with `now > until` resets to `None` |

```text
 None ──attach starts──▶ Now(A) ──client exits / fails to start──▶ Until(A, t+1s)
  ▲                                                                    │
  └──────────────────────────── now > t+1s ────────────────────────────┘
 (a new attach from Until(A, …) goes straight to Now(B))
```

### Decision (one call per observation tick)

Input: candidates of the tick, `now`, `settings.bell_enabled`, `timing.coalesce`.

1. If the bell is off, return "no ring" (and change nothing).
2. Expire `Until(_, until)` when `now > until`.
3. Keep the candidates that `qualifies && decided && !stopping && !quiet(id)`.
4. None kept: "no ring"; `last_rung` unchanged (FR-009).
5. Some kept and (`last_rung` is `None` or `now − last_rung > coalesce`): "ring", `last_rung = now`.
6. Otherwise: "no ring", `last_rung` unchanged (absorbed; no queue).

## SessionTiming (changed)

`src/sessions/stop.rs` — injected through `Services.timing`; constants, not settings.

| Field | Default | Use |
|---|---|---|
| `poll` | 500 ms | unchanged |
| `grace` | 5 s | unchanged |
| `kill_wait` | 2 s | unchanged |
| `coalesce` | 1 s | closed coalescing interval (FR-008) |
| `detach_quiet` | 1 s | quiet window after detach (FR-005) |
| `attach_check` | 50 ms | longest sleep of the attached loop between client checks (research B-04) |

## Bell output (collaborator)

`Services.bell: Box<dyn BellOutput>`; `BellOutput::ring(&self)` returns nothing.

| Implementation | Where | Behavior |
|---|---|---|
| `TerminalBell` | `src/ui/terminal.rs` | writes the single byte `0x07` to stdout and flushes; errors ignored |
| `RecordingBell` | `src/ui/terminal.rs` (public, test double) | counts rings; clones share one count (`Arc<AtomicUsize>`), so a test keeps a clone and reads `rings()` after each tick, whose `FakeTimer` time it knows. It writes nothing anywhere, so it is also the "terminal that discards the bell" of US5-3 / SC-007 |

## Attach client (collaborator, changed)

| Type | Where | Behavior |
|---|---|---|
| `ForegroundChild` trait | `src/process.rs` | `try_wait() -> io::Result<bool>` (`true` = exited), `wait() -> io::Result<()>` |
| `ForegroundRunner::spawn_foreground` | `src/process.rs` | spawns with inherited stdio, returns the child; the old blocking `run_foreground` is removed |
| `AttachClient` trait | `src/session_host/mod.rs` | what `SessionGateway::attach` returns; the same two methods |
| `ScriptedClient` | `src/session_host/fake.rs` | exits after a scripted number of `try_wait` calls; can script a `try_wait` error |

Details in [contracts/session-host.md](./contracts/session-host.md).

## Relationships

```text
App ─┬─ settings: Settings ───────────────▶ SavedState.settings (v6) on every write
     ├─ observations[id]: Observation ─────▶ decided / agreeing (baseline per session)
     ├─ stopping[id] ──────────────────────▶ candidate.stopping
     └─ bell: BellState ─┬─ last_rung (PollTimer)
                         └─ attached (set by perform around Attach)
Services ─┬─ timer: PollTimer (now, sleep) ─▶ coalescing, detach window, attached loop
          ├─ timing: SessionTiming ─────────▶ coalesce, detach_quiet, attach_check
          ├─ host.attach → AttachClient ────▶ attached loop
          └─ bell: BellOutput ──────────────▶ one BEL per ring
```
