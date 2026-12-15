# Research: Sleep, Wake, and Machine Restart

**Feature**: 009 (breakdown id 002, sleep-wake-and-reboot) | **Plan**: [plan.md](./plan.md) | **Spec**: [spec.md](./spec.md)

Phase 0 resolves every open point of the Technical Context. Each entry gives the decision, why it
was chosen, and the alternatives that were rejected. Facts about the current code were read from
the tree at commit `101d704`.

## What already holds today

Most of this feature is already implemented by 005, 006, and 008. This was checked in the code
before any new design was made.

| Spec item | Already in place | Where |
|---|---|---|
| FR-002 wake gap rule | `status::is_wall_gap(previous, now, interval)`; tests for 2 s, 3 s, 1 h, backward | `src/status/mod.rs:200`, test `wall_gap_clears_pending` |
| FR-002 refresh in the same tick | `poll_host` calls `forget_pending()` on a gap, then `observe()` captures every live screen in the same tick | `src/ui/mod.rs:1297` |
| FR-004 holding time restarts | `Observation::forget_pending` clears `pending` and `agreeing` | `src/status/mod.rs` |
| FR-010 wall-clock time in status | the row shows `now.saturating_sub(since)` from the saved `status_since` | `src/ui/render.rs:520`, `:542` |
| FR-012 no negative time, no cap | `format_elapsed` has no cap; the subtraction saturates | `src/status/elapsed.rs` |
| FR-013a Stop on the poll timer | `Stopping.deadline` and `stop::decide` use `PollTimer` time | `src/sessions/stop.rs` |
| FR-013a attached loop | `wait_for_client` calls `App::tick`, so the attach runs the same `poll_host` | `src/ui/mod.rs:3488` |
| FR-014 to FR-016, FR-019 restart | `reconcile_sessions` marks each record that is live but not listed as Exited at `launched_at`, keeps saved Exited records, and saves once | `src/launch.rs:389` |
| FR-017 no bell or message at launch | launch differences are not `decided`, so they never ring; no restart notice exists | `src/ui/mod.rs` `observe`, `src/launch.rs` |
| FR-018 Delete flow | existing Delete with keep/remove and its safeguards (004) | `src/ui/mod.rs`, `src/workspace/remove.rs` |

What is missing:

1. The **wake bell window** (FR-005 to FR-008, SC-002, SC-008, SC-010). Today each tick decides
   alone. Changes that settle on different ticks after a wake can ring more than once. A ring
   just before the sleep can absorb the wake bell.
2. The **wake start rule** (FR-011). Today a change shown after a wake starts at `first_seen`,
   which is the wake check's wall second. The host's last-output time is not used.
3. **Pinned tests** for every other row of the table above, and the restart and Delete
   scenarios with real workspaces (SC-006, SC-007).

## Decisions

### R-01 Wake detection stays the wall-clock gap; no operating-system notification

- **Decision**: keep `status::is_wall_gap` unchanged (spec clarification 1, FR-002, FR-021). The
  tick that sees the gap is the wake check.
- **Rationale**: the rule exists, is tested, works the same on Linux and macOS, and works with an
  injected clock in tests (constitution II). A forward clock correction of the same size is
  treated as a wake. That is harmless: a wake only restarts holding times, adjusts the start of
  a status that changed, and merges bells.
- **Alternatives considered**:
  - systemd-logind `PrepareForSleep` over D-Bus (Linux) and IOKit power notifications (macOS).
    Rejected: two platform paths, at least one new crate, a background listener, and no
    deterministic test. FR-021 forbids a dependency on an OS sleep notification.
  - Comparing the poll timer with the wall clock to measure the sleep. Rejected: the poll timer
    does not advance during sleep (R-02), so it adds nothing to the wall gap.

### R-02 The poll timer does not advance during sleep

- **Decision**: rely on the documented behavior of the existing `StdPollTimer` (`Instant`). The
  plan does not change the timer.
- **Rationale**: Rust's `Instant` uses `CLOCK_MONOTONIC` on Linux, which does not count time in
  suspend. On macOS it uses `CLOCK_UPTIME_RAW`, which also stops during sleep. Three spec rules
  follow from this:
  - Stop and kill deadlines continue after wake from where they were (FR-013a).
  - The bell's `last_rung` from before the sleep can look less than 1 s old after wake. The wake
    check therefore clears it (FR-008, R-04).
  - The wake window is measured on the same timer (FR-005).
- **Risk, recorded**: the Rust standard library documents this as current behavior, not as a
  guarantee. If a future toolchain counted suspend time in `Instant`, a Stop whose grace ended
  during sleep would escalate at the first tick after wake. The wake logic itself would still be
  correct. The toolchain is pinned in `mise.toml` (1.100.1), so this cannot change silently. The
  tests drive `FakeTimer`, so they test the rule and not the platform clock.
- **Alternatives considered**: a timer on `CLOCK_BOOTTIME`. Rejected: it needs platform code and
  `rustix` clock features. It would also make a Stop escalate because of a sleep, which
  FR-013a forbids.

### R-03 The wake check observes in the same tick (already true; pinned)

- **Decision**: keep the current order in `poll_host`: liveness, gap check, `forget_pending`,
  observation. The wake check's observation is the first of the new hold. With `HOLD = 2`, a
  change is shown on the tick after the wake check.
- **Rationale**: FR-002 and FR-003. Worst case after the lid opens:
  - the next poll is due within one interval (500 ms), because the poll timer did not move;
  - the change is shown one interval later.
  This is about 1 s, inside the 2 s budget.
- **Alternatives considered**: showing a change on the wake check itself, with no hold. Rejected:
  FR-004 says statuses seen before the sleep must not confirm the new one. A single sighting
  could also be a screen that is still being redrawn.

### R-04 The wake bell window lives in the pure `BellState`

- **Decision**: `BellState` gains `wake: Option<WakeWindow>` with `WakeWindow { until: Duration,
  rung: bool }`, and a method `woke(now, window)`.
  - `woke` sets `last_rung = None` and opens `WakeWindow { until: now + window, rung: false }`. A
    new wake replaces an open window (FR-007).
  - `decide` keeps its order. The bell-off check comes first and changes nothing (Q1 of 006).
    Then the attached quiet window expires. Then the window expires when `now > until`, so the
    bound is inclusive. Then the method checks whether any candidate rings.
  - With an open window, the first ringing tick sets `rung = true` and `last_rung = now`, and
    rings. Every later ringing tick in the window returns `false` and does not touch
    `last_rung`.
  - Quiet candidates (attached, undecided baseline, stopping) never count as ringing. So they
    never use up the wake bell (FR-006).
  - After the window closes, the ordinary 1-second coalescing applies, measured from the wake
    bell (FR-007, SC-008).
- **Rationale**: the bell rule stays one pure function with plain values. It is tested with plain
  `Duration`s (006 design). `App` only calls `woke` at the wake check, before `ring_bell` of the
  same tick.
- **Alternatives considered**:
  - Widening the coalesce interval to 2 s after a wake. Rejected: coalescing counts from the ring,
    not from the wake. A wake bell at +0.5 s followed by a change at +2.0 s is 1.5 s apart. That
    change would ring a second bell inside the window, which breaks FR-005.
  - Holding every wake change and ringing once when the window closes. Rejected: it delays the
    bell by up to 2 s, and FR-006 rings at the first change.
  - Counting rings in `App`. Rejected: it splits the bell rule over two places, against 006's
    "one decision per tick" contract.

### R-05 The window length is an injected timing value

- **Decision**: `SessionTiming` gains `wake_window: Duration`, default `2 s`, next to `coalesce`
  and `detach_quiet`.
- **Rationale**: all bell and stop durations are already injected through `SessionTiming`, so
  tests can shorten or pin them. The three struct literals that list every field must add the new
  field: `src/sessions/stop.rs:175`, `tests/sessions.rs:850`, and `tests/workspaces.rs:28`.
- **Alternatives considered**: a `const` in `bell.rs`. Rejected: it does not match the existing
  timing values, and tests could not vary it.

### R-06 Wake start rule: one shared clamp for launch and wake

- **Decision**: a new pure module `src/status/wake.rs` holds:
  - `WakeSpan { before: u64, at: u64 }`: the wall second of the last tick before the gap, and the
    wall second of the wake check.
  - `bounded_start(status, activity, lower, upper) -> u64`: for a new Waiting or Idle status with
    an activity time, the activity clamped into `[lower, upper]`; otherwise `upper`.
  - `WakeSpan::start(status, activity)`, which is `bounded_start(status, activity, before, at)`.

  `launch_status_start` in `src/ui/mod.rs` becomes a call to
  `bounded_start(status, activity, saved_start, launched_at)`. Its behavior is unchanged, and its
  existing tests stay as they are.
- **Rationale**: FR-011 is the launch rule of 008 (FR-023) applied to the gap. The spec names it
  as such. One function gives one set of boundary tests. Because the previous status began no
  later than `before`, the new start is never older than the previous one (US2-2).
- **Alternatives considered**: a second copy of the clamp in `ui/mod.rs`. Rejected: duplicated
  logic with the same boundary cases.

### R-07 Which sessions use the wake start rule, and until when

- **Decision**: `App` gains `wake: Option<WakeSpan>` and `woken: BTreeSet<SessionId>`.
  - At the wake check, `wake = Some(WakeSpan { before, at: wall })`. `woken` is set to every
    record that is live and listed Alive in that tick's liveness answer. A new wake replaces both.
  - In `observe`, a change with a new start (`change.since.is_some()`) of a session in `woken`
    takes `span.start(status, activity)` instead of `first_seen`. `activity` is the pane's
    `#{window_activity}` from this tick's listing, as for launch.
  - A session leaves `woken` in four cases:
    - at its first status change;
    - when it has `HOLD` agreeing observations after the wake, which confirms that it did not
      change;
    - when it ends (the ended set of the tick);
    - when its observation is dropped.
  - When `woken` is empty, `wake` is set back to `None`.
  - A session that ended during sleep becomes Exited at the wake check, with `wall` as its start
    (the existing `ended_by` path). That is the wake check's wall second, as FR-011 says.
- **Precedence over the launch rule**: when a session is in both `found_at_launch` and `woken`,
  the wake rule decides the start. Its span is later and narrower, and its lower bound is still
  no earlier than the previous status start. `found_at_launch` keeps its own exit rule, so the
  bell's baseline is untouched.
- **Rationale**: this mirrors `found_at_launch` (008 R-10), a pattern the code and tests already
  know. A change that settles after the 2 s window (an agent whose screen keeps changing) still
  gets an honest start, because membership does not depend on the bell window.
- **Alternatives considered**:
  - Using the wake rule only inside the 2 s window. Rejected: a slow settle would then start at
    `first_seen`. That value is also bounded, but it ignores the activity time with no reason.
  - Storing the span per `Observation`. Rejected: `Observation` is per-screen tracker state. The
    span belongs to the run, like `found_at_launch`.

### R-08 Time in status display: no change, more tests

- **Decision**: no code change. Add tests:
  - a start in the future shows `0s` (start = now + 60);
  - a 3-day gap shows `3d`;
  - a gap of `u32::MAX` seconds shows `49710d` and does not panic;
  - `format_elapsed(u64::MAX)` does not panic.
- **Rationale**: FR-012 and SC-005 are already met by `saturating_sub` and an uncapped
  `format_elapsed`. Only the guarantees are pinned.

### R-09 Machine restart: no new code path

- **Decision**: a restart is not detected (spec clarification 8, FR-019). The existing launch
  reconciliation is the whole behavior. A new integration test file, `tests/machine_restart.rs`,
  pins the scenarios with real temporary git repositories and worktrees and a private throwaway
  tmux socket:
  - **No server**: the private socket has no server, as after a reboot.
  - **Empty server**: a server is running but has no sessions (spec edge case "a session host
    exists but is empty").
  - Saved records cover every status (Starting, Working, Waiting, Idle, and an already Exited
    one).
- **Assertions**:
  - all rows are Exited;
  - `status_since` is the launch second, except for the record that was already Exited, which
    keeps its saved value;
  - project, name, branch, and tool are unchanged;
  - every worktree folder and branch exists, compared with `snapshot_dir` before and after;
  - at most one save happens, no bell rings, and no notice is shown;
  - a second launch shows the same rows;
  - a record whose folder was removed by hand still launches as Exited.
- **Rationale**: FR-014 to FR-019 restate existing behavior. Tests are the deliverable.
- **Alternatives considered**: reading the boot time (`/proc/stat btime`, `sysctl kern.boottime`)
  to show a "the machine restarted" message. Rejected: FR-017 asks for no message, and it would
  add platform code.

### R-10 Delete after restart: existing flow, pinned end to end

- **Decision**: no code change. A scenario test for SC-007 is added to
  `tests/machine_restart.rs`, built on the workspace rig pattern of `tests/workspaces.rs`:
  - one Exited session is deleted with its workspace kept;
  - another is deleted with its workspace removed, which shows the uncommitted-work warning;
  - then a new session is created in the same project.

  A unit test checks that Stop on an Exited row shows the existing "only Delete applies" notice
  (US4-5). A unit test checks that the Exited key summary offers no action that would start a
  session in the workspace (US4-4).
- **Rationale**: FR-018. Q-3 stays out of scope.

### R-11 No input, resize, or notice because of a wake

- **Decision**: a unit test records every `ScriptedHost` call during a wake scenario. Only
  `HostCall::Liveness` and `HostCall::Screens` may appear. It also asserts that `app.notices` is
  unchanged.
- **Rationale**: FR-001 and FR-013a. The gateway has no resize call today. Its absence from
  `HostCall` already guarantees that no resize can happen.
- **Held Quick prompt (007)**: a pinned test holds a prompt, sleeps while Working, and wakes to an
  Idle screen. The prompt is sent once, on the tick that shows Idle, under the 007 rule. It is
  not sent on the wake check.

### R-12 A settable wall clock for tests

- **Decision**: add `SharedClock` to `src/ui/testing.rs`. It is a `Clock` over
  `Rc<Cell<SystemTime>>` with `set` and `advance`, next to `FakeTimer`.
- **Rationale**: today's wake test swaps `services.clock` for a new `FixedClock` between ticks.
  That is impossible while `wait_for_client` holds `services` during an attach. The attached-wake
  test (FR-013a, US1-6) needs a clock that the test can move from outside.
- **Alternatives considered**: making `FixedClock` interior-mutable. Rejected: it is public and
  used by integration tests as an immutable value.

### R-13 Nothing new is saved; no new crate

- **Decision**: `WakeWindow`, `WakeSpan`, and `woken` are in memory only. `state.json` stays at
  format version 7. No crate is added or changed.
- **Rationale**: FR-020 and constitution VI.

### R-14 Short pauses and repeated wakes

- **Short pause** (2 s or less of wall time): this is not a wake. The ordinary rules apply, and
  `decide` still rings at most once per tick. No change is needed.
- **Second wake inside an open window**: `woke` replaces the window and resets `rung`. The new
  wake can ring its own bell (FR-007).
- **Bell off**: the window still opens, which has no effect, and `decide` returns `false` first.
  Nothing rings (US1-7).
- **Host lost during sleep**: the wake check gets `NoServer`. The 008 host-lost rule marks every
  row Exited and shows its one message. The Exited changes are silent. `woken` is emptied
  because every session ended.

## Out of autonomous scope (for the plan)

- A real lid close on Linux and macOS laptops, which confirms R-02 on hardware.
- A real machine restart with real Claude Code sessions.

Both are operator checks. Neither is a task.
