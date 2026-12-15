# Data Model: Sleep, Wake, and Machine Restart

**Feature**: 009 | **Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

Every new value in this feature is run-time only. Nothing is added to `state.json`, which stays at
format version 7 (FR-020, R-13). The saved session record does not change.

## New and changed types

### `WakeSpan` (new, `src/status/wake.rs`)

The wall-clock span in which a status that changed during sleep can have started.

| Field | Type | Meaning |
|---|---|---|
| `before` | `u64` | Wall second of the last observation tick before the gap. |
| `at` | `u64` | Wall second of the wake check. |

- **Invariant**: `before < at`. A wake gap is a forward step of more than five poll intervals, so
  in practice `at − before ≥ 3`.
- **Created**: by `App::poll_host` when `is_wall_gap(last_tick_wall, wall, poll)` is true. Then
  `before = last_tick_wall` (the value before this tick overwrites it) and `at = wall`.
- **Operation**: `start(status, activity: Option<u64>) -> u64`, which is
  `bounded_start(status, activity, before, at)`.

### `bounded_start` (new free function, `src/status/wake.rs`)

```text
bounded_start(status, activity, lower, upper) =
    clamp(activity, lower, upper)   if status ∈ {Waiting, Idle} and activity is Some
    upper                           otherwise (Working, Exited, Starting, or no activity time)
```

`clamp(a, lo, hi)` is `a.max(lo).min(hi)`. With `lo ≤ hi` the result is in `[lo, hi]`. If a
damaged pair ever had `lo > hi`, the result is `hi`. That is the same order of operations as
today's `launch_status_start`, so it never panics.

Two callers use it:

- **Launch** (`launch_status_start`, 008 FR-023): `bounded_start(status, activity, saved_start,
  launched_at)`. The behavior is unchanged.
- **Wake** (FR-011): `WakeSpan::start(status, activity)`.

### `WakeWindow` (new, `src/status/bell.rs`)

| Field | Type | Meaning |
|---|---|---|
| `until` | `Duration` | Poll-timer time at which the window closes, inclusive: wake check + `wake_window`. |
| `rung` | `bool` | The window's one bell has rung. |

### `BellState` (changed, `src/status/bell.rs`)

| Field | Type | Change |
|---|---|---|
| `last_rung` | `Option<Duration>` | Unchanged meaning. It is set to `None` by `woke` (FR-008). |
| `attached` | `Attached` | Unchanged. |
| `wake` | `Option<WakeWindow>` | **New**. `Some` from the wake check until the first `decide` with `now > until`. |

New method: `woke(&mut self, now: Duration, window: Duration)`.

- Sets `last_rung = None`.
- Sets `wake = Some(WakeWindow { until: now + window, rung: false })`, which replaces any open
  window.

Changed method, `decide(candidates, now, bell_enabled, coalesce) -> bool`, in order:

1. `!bell_enabled`: return `false`. Nothing changes, the window included (006 Q1).
2. Expire `attached` (unchanged).
3. If `wake` is `Some(w)` and `now > w.until`, set `wake = None`.
4. `ringing` = any candidate that is `qualifies && decided && !stopping && !is_quiet(id)`. This is
   unchanged. If nothing is ringing, return `false`. A quiet change touches neither `last_rung`
   nor `rung`.
5. If `wake` is `Some(w)`:
   - with `w.rung` set, return `false`;
   - otherwise set `w.rung = true` and `last_rung = Some(now)`, then return `true`.
6. Otherwise use the ordinary coalescing (unchanged): ring if `last_rung` is `None` or
   `now − last_rung > coalesce`.

### `SessionTiming` (changed, `src/sessions/stop.rs`)

| Field | Type | Default | Change |
|---|---|---|---|
| `wake_window` | `Duration` | `2 s` | **New**. Length of the wake refresh window on the poll timer (FR-005). |

### `App` (changed, `src/ui/mod.rs`)

| Field | Type | Change |
|---|---|---|
| `last_tick_wall` | `Option<u64>` | Unchanged. Its previous value becomes `WakeSpan.before`. |
| `wake` | `Option<WakeSpan>` | **New**. The span of the latest wake while any session still uses the wake rule. |
| `woken` | `BTreeSet<SessionId>` | **New**. Sessions whose next status change takes its start from `wake` (R-07). |
| `found_at_launch` | `BTreeSet<SessionId>` | Unchanged. The wake rule takes precedence for the start (R-07). |
| `bell` | `BellState` | Gains `wake` (above). |

### `SharedClock` (new, test only, `src/ui/testing.rs`)

A `Clock` over `Rc<Cell<SystemTime>>` with `set(SystemTime)` and `advance(Duration)`. It lets a
test move the wall clock while `services` is borrowed by the attached loop (R-12).

## Unchanged entities (named by the spec)

- **Session record** (`Session` in `src/sessions/mod.rs`): project, name, branch, tool, workspace,
  `status`, `status_since`, `created_at`, and held prompt. After a restart it is kept as it is.
  Only `status` becomes Exited, and `status_since` becomes `launched_at` for a record that was
  not Exited before (`src/launch.rs` `reconcile_sessions`).
- **Time in status**: `now.saturating_sub(status_start(...))`, formatted by `format_elapsed`
  (`src/status/elapsed.rs`). It has no cap, and a start in the future shows `0s`.
- **Observation** (`src/status/mod.rs`): unchanged. `forget_pending` already implements FR-004.

## State transitions

### Wake check (one tick, in `App::poll_host`)

```text
before = last_tick_wall
last_tick_wall = Some(wall)
slept  = is_wall_gap(before, wall, timing.poll)
liveness answer
if slept or liveness Unknown → forget_pending()             (existing, FR-004)
if slept:
    bell.woke(now, timing.wake_window)                      (new, FR-005, FR-008)
    wake  = Some(WakeSpan { before: before.unwrap(), at: wall })   (is_wall_gap ⇒ before is Some)
    woken = { records that are live and listed Alive in liveness }
stops, unassigned, ended (Exited at wall)                   (existing)
observe(...)        — the first sighting of the new hold    (existing, FR-002)
ring_bell(...)      — uses the window opened above          (existing call, new rule)
apply_tick(...)                                             (existing)
drop ended sessions from woken; if woken is empty → wake = None
```

In code, the `before.unwrap()` above is a pattern match (`if let Some(before)`), because
`unwrap` is denied in library code.

### Per-session wake rule (in `App::observe`)

```text
for each change with a new start (change.since is Some) of session id:
    if id ∈ woken and wake = Some(span):
        since = span.start(change.shown.status, pane activity of this tick)
        woken.remove(id)
    else if id ∈ found_at_launch:
        since = launch rule (unchanged)
    else:
        since = change.since (first_seen, unchanged)
after advance():
    if id ∈ woken and observation.agreeing ≥ HOLD: woken.remove(id)     (confirmed unchanged)
```

A marker-only change (`change.since == None`) does not touch `woken`.

### Bell window over time (poll timer)

```text
             wake check (W)                         W + wake_window (inclusive)
  ───────────────┬─────────────────────────────────────────┬──────────────────────▶ poll timer
  last_rung := ∅ │ window open: first non-quiet ringing    │ window closed: ordinary 006 rules,
  rung := false  │ tick rings once; later ticks silent     │ coalescing from the wake bell
```

### Restart (launch, unchanged)

```text
record status ∈ {Starting, Working, Waiting, Idle} and host does not list it Alive
    → status = Exited, status_since = launched_at
record status = Exited → unchanged (status_since kept)
host lists the record Alive → live, as at any launch (spec edge case)
at most one atomic save; no bell; no notice
```

## Validation rules (from requirements)

| Rule | Source |
|---|---|
| A wake gap needs `now − previous > 5 × poll`, forward only. | FR-002 |
| Waiting/Idle start after a wake is in `[before, at]`. Every other new status starts at `at`. | FR-011 |
| A status that did not change keeps its saved `status_since`. | FR-010, US2-3 |
| At most one bell for ringing ticks with `W ≤ now ≤ W + wake_window`. | FR-005, FR-006 |
| Exactly one bell when at least one change in the window is not quiet and the bell is on. | FR-005 |
| No bell from before the wake absorbs the wake bell. | FR-008, SC-010 |
| No `HostCall` other than `Liveness` and `Screens` because of a wake. | FR-001 |
| No new saved field. `state.json` stays at version 7. | FR-020 |
