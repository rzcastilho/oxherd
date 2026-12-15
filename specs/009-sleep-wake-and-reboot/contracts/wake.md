# Contract: Wake Check, Wake Bell, and Wake Start

**Feature**: 009 | **Data model**: [../data-model.md](../data-model.md) | **Extends**: `specs/006-attention-bell/contracts/bell.md`, `specs/005-live-status-claude-code` "Other events"

This contract fixes the behavior that tests observe. It names no private helper. All times are
given in two clocks:

- **wall**: the injected `Clock`, in whole seconds;
- **timer**: the injected `PollTimer` (monotonic). It does not advance during sleep.

Defaults: `poll = 500 ms`, `coalesce = 1 s`, `wake_window = 2 s`, `HOLD = 2`.

## §1 Wake gap

| Previous tick wall | This tick wall | Wake? |
|---|---|---|
| none (first tick, or first tick after the poll schedule was dropped) | any | no |
| `t` | `t`, `t+1`, `t+2` | no |
| `t` | `t+3` | **yes** |
| `t` | `t+3600` | **yes** |
| `t` | `t−100` (backward) | no |

The tick that sees a wake gap is the **wake check**. A forward clock correction of the same size
is a wake too.

## §2 Wake check, in order, in one tick

1. One `liveness()` call, as on every tick.
2. Every pending verdict and agreeing count is forgotten (FR-004).
3. The bell clears its last-ring memory and opens the wake window
   `[timer(W), timer(W) + wake_window]`, bound included (FR-005, FR-008).
4. The run records the wake span `[wall of previous tick, wall of W]`. Every record that is live
   and listed Alive is marked **woken**.
5. Stops in progress take their next step on the **timer** (FR-013a). The wake does not start,
   speed up, or cancel a Stop.
6. Records the listing shows ended become Exited with start = wall of W. That change is silent.
7. One `screens()` call captures every live session. This sighting is the first of the new hold
   (FR-002).
8. The bell decides for this tick's displayed changes, using the window from step 3.
9. Changes are written once (existing).

The wake check calls the host only for `Liveness` and `Screens`. It never sends text and never
creates, removes, attaches, or resizes (FR-001). It adds no notice (FR-013a).

## §3 When a changed status shows

With `HOLD = 2`, a change found at wake is shown on the first tick after W (W + 1 poll interval).
It is never shown on W itself. Worst-case latency from the lid opening is under 2 s:

- the next poll is at most 1 interval away, because the timer did not advance during sleep;
- the change shows 1 interval after that.

A status that is the same before and after the sleep stays shown with no change. Its time in
status is not reset (FR-010).

## §4 Wake bell

Definitions:

- **Ringing change**: Working → Waiting or Working → Idle, displayed on a tick. The session's
  baseline was decided before that tick. The session is not being stopped or deleted. It is not
  the attached session or inside its detach quiet window.
- **Quiet change**: a qualifying change that is not ringing.

Rules for a tick at timer time `n`, with the bell on:

| Case | Bell |
|---|---|
| `timer(W) ≤ n ≤ timer(W) + wake_window`, first tick in the window with a ringing change | **rings once** |
| same window, any later tick with a ringing change | silent |
| tick in the window with only quiet changes | silent; the window's bell stays available |
| `n > timer(W) + wake_window` | ordinary 006 rules; coalescing counts from the last ring, the wake bell included |
| a second wake check W2 while a window is open | a new window opens from `timer(W2)` with its bell available |
| bell setting off | silent, always |

A ring at timer time `T` before the sleep does not absorb the wake bell, even when the wake check
is at `T + 0.3 s` (SC-010).

Rows, counts, previews, and times in status are never merged or delayed. Only the bell is
merged (FR-009).

### Worked examples (each is a test)

| # | Scenario (timer times relative to W) | Bells |
|---|---|---|
| B1 | Sessions A and B both go Working → Idle during sleep. Both show at W + 0.5. | 1 at W + 0.5 |
| B2 | A shows Idle at W + 0.5, B shows Waiting at W + 1.5 (its screen kept changing). | 1 at W + 0.5 |
| B3 | A shows Idle at W + 0.5. C shows Idle at W + 2.0. | 1 at W + 0.5 (C is in the window, bound included) |
| B4 | The wake bell is at W + 0.5. A new change shows at W + 2.5 (2.0 s after the bell). | 2: W + 0.5 and W + 2.5 |
| B5 | The wake bell is at W + 2.0. A new change shows at W + 2.5 (0.5 s after the bell). | 1: coalesced by the ordinary rule |
| B6 | A ring at T, then a wake check at T + 0.3 with one ringing change at W + 0.5. | 1 for the wake |
| B7 | The user is attached to A. A and B go Working → Idle during sleep. | 1, for B |
| B8 | Only the attached A changes during sleep. | 0 |
| B9 | No status changes during sleep. | 0 |
| B10 | Bell setting off, A and B change. | 0 |
| B11 | A changes to Exited during sleep. | 0 |
| B12 | A was still undecided (baseline) before the sleep and shows Idle after. | 0 |
| B13 | A Stop of A is in progress, and B changes. | 1, for B |

## §5 Wake start (time in status)

For a woken session whose status changes after the wake, with span `[before, at]` and the pane's
last-output time `activity` from the same tick's listing:

| New status | `activity` | Start |
|---|---|---|
| Waiting or Idle | in `[before, at]` | `activity` |
| Waiting or Idle | `< before` | `before` |
| Waiting or Idle | `> at` | `at` |
| Waiting or Idle | none | `at` |
| Working | any | `at` |
| Exited (ended during sleep) | any | `at` (the wake check's wall second) |

A session stops being woken at its first change, or after `HOLD` agreeing observations with no
change, or when it ends. A woken session that was also found at launch uses this table, not the
launch table.

Time in status is `now − start`, saturating at 0 (FR-012):

| `now − start` | Shows |
|---|---|
| start is 60 s in the future | `0s` |
| 40 min (30 of them asleep) | `40m` |
| 3 days | `3d` |
| `u32::MAX` s | `49710d`, no panic |

## §6 Things that continue across a wake unchanged

- **Held Quick prompt (007)**: it is sent at the first tick that **displays** Idle. After a wake
  that is W + 1 interval or later, never W itself. A session that became Exited loses its held
  prompt, as today.
- **Stop in progress**: the hang-up and kill deadlines are timer times. A Stop started at `T`
  sends no kill before `T + grace` by the timer, however long the wall gap.
- **Attached loop**: the attached loop runs the same tick, so §1 to §5 apply while attached. The
  attached session is quiet (B7, B8).
- **Host lost during sleep**: if the wake check gets "no server", the 008 host-lost rule applies:
  every row becomes Exited, and one message is shown. No bell rings.
