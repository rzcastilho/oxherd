# Contract: The attention bell

**Feature**: `006-attention-bell` | Data: [../data-model.md](../data-model.md) | Research: B-01…B-06, B-09

What the user observes: the bytes the manager sends to its terminal, and when. Nothing on screen
changes because of the bell.

## Output

- One bell is exactly one byte, `0x07` (BEL), written to the manager's stdout and flushed, with
  nothing before or after it in the same flush: no text, cursor move, style, or redraw (FR-016).
- The bell is rung between frames (from `App::tick`), never inside a `draw`.
- The write result is ignored. A failed or partial write is not retried, raises no notice, and
  counts as a bell for coalescing (FR-017).
- The production `BellOutput` is the only production code that writes the BEL byte
  (`tests/architecture.rs::bell_byte_written_only_in_ui_terminal`).
- Agent output never produces a manager bell: the preview stays sanitized by 005 (FR-018). While
  attached, the agent's own output passes through tmux to the terminal unchanged and is not a
  manager bell.

## When a tick rings

Evaluated once per observation tick, right after the screens are classified and before the
changes are applied and saved. At most one bell per tick (FR-008 "same observation = one burst").

### Qualifying transitions (FR-001, FR-002, FR-003)

`from` is the displayed status before the tick, `to` the displayed status after it. ✔ = qualifies.

| from \ to | Starting | Working | Waiting | Idle | Exited |
|---|---|---|---|---|---|
| Starting | — | ✘ | ✘ | ✘ | ✘ |
| Working | ✘ (never happens) | — | ✔ | ✔ | ✘ |
| Waiting | ✘ (never happens) | ✘ | — | ✘ | ✘ |
| Idle | ✘ (never happens) | ✘ | ✘ | — | ✘ |
| Exited | ✘ (terminal) | ✘ | ✘ | ✘ | — |

- Working with the `?` marker counts as Working (US1-5).
- Gaining or losing `?` while staying Working is not a status change: ✘ (US4-8).
- `slow start` text changes are not status changes: ✘.
- Waiting and Idle ring the same single bell (FR-003).

### Quiet rules (applied to each qualifying change, in this order)

| # | Rule | Effect on coalescing |
|---|---|---|
| Q1 | Bell setting off (`settings.bell_enabled == false`) | nothing rings, nothing changes |
| Q2 | Baseline not decided before this change (FR-012) | none |
| Q3 | The session's Stop or Delete is in progress (`stopping…`) | none |
| Q4 | The session is attached (`Now`), or was until `≤ 1 s` ago after the list came back (`Until`, inclusive) | none |

A qualifying change that passes Q1–Q4 is a **ringing change**.

### Coalescing (FR-008, FR-009)

Let `t` be the `PollTimer` time of the tick and `L` the time of the last ring (or ring attempt).

| Situation | Bell | `L` after |
|---|---|---|
| no ringing change | no | unchanged |
| ringing change(s), no `L` | yes, once | `t` |
| ringing change(s), `t − L > 1 s` | yes, once | `t` |
| ringing change(s), `t − L ≤ 1 s` (exactly 1 s included) | no; dropped, never queued | unchanged |

With 500 ms ticks this gives: bell at tick n, earliest next bell at tick n+3 (1.5 s).

### Worked examples (each is a unit test)

| Scenario | Ticks (t in s) and ringing changes | Bells at |
|---|---|---|
| US1-1/2 one session | 0.5: A Working→Idle | 0.5 |
| US1-4 Working→Waiting→Working→Idle | 0.5: A W→Wait; 2.0: A Wait→W; 4.0: A W→Idle | 0.5, 4.0 |
| US3-1 four together | 0.5: A, B; 1.0: C, D | 0.5 |
| US3-2 exactly 1 s | 0.5: A; 1.5: B | 0.5 |
| US3-3 after 1 s | 0.5: A; 2.0: B | 0.5, 2.0 |
| US3-4 attached A, B same second | 0.5: A (attached, quiet), B | 0.5 (for B) |
| US3-4 attached A first | 0.5: A (attached); 1.0: B | 1.0 (A did not start an interval) |
| US2-3 detach window | attach ends, list back at 10.0; 11.0: A W→Idle | none (11.0 ≤ 10.0 + 1) |
| US2-4 after window | list back at 10.0; 11.5: A W→Idle | 11.5 |
| US3-5 stream every 400 ms for 10 s | displayed at each tick with a change | no two bells ≤ 1 s apart; each bell on a tick that displays a change |
| US4-7 relaunch | saved Working; first held verdict Idle | none |
| B-02 relaunch over a working agent | saved Working; Working held (2 ticks); later W→Idle | the later change |
| US4-9 stopping | A W→Idle while `stopping…` | none |
| US5-2 off | any | none |

## Effects that must not happen

- No change to rows, header counts, time in status, preview, selection, open form, input text, or
  notices because of a bell (FR-010, FR-016): a `TestBackend` snapshot after a ringing tick
  equals the snapshot of the same tick with the bell off (SC-009).
- No host call, timer change, log line, file write, or network use because of a bell (FR-019,
  FR-020). The saved state written by a ringing tick equals the one written with the bell off.
- No bell while the manager is not running, and none replayed after launch (FR-011).
- Key handling, attach, detach, stop, delete, create, and the session limit behave the same with
  the bell on or off (FR-021).
