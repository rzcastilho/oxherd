# Research: Attention Bell

**Feature**: `006-attention-bell` | **Plan**: [plan.md](./plan.md) | **Spec**: [spec.md](./spec.md)

The spec left no open clarification: the clarify session fixed the coalescing interval, the
launch baseline, the detach window, the stop exclusion, the storage shape, and the failure rule.
The open items were plan decisions the spec hands to the plan, chiefly how the manager keeps
observing while the user is attached (spec Assumptions "Bell while attached"). Each decision below
names what was chosen, why, and what was rejected. The code facts come from reading the current
tree (`src/ui/mod.rs`, `src/status/mod.rs`, `src/session_host/mod.rs`, `src/process.rs`,
`src/store/mod.rs`, `src/ui/terminal.rs`) at commit `e7558f7`.

## B-01 — Where the bell is decided

**Decision**: A pure, I/O-free module `src/status/bell.rs` decides whether a tick rings. It takes
the displayed changes that `App::observe` already computes (session, from-status, to-status) plus
per-session facts the `App` already holds (baseline decided, stop in progress), the monotonic
`now`, and the setting. It returns `true` at most once per tick. `App::poll_host` calls it once,
after `observe` and before `apply_displayed`, and on `true` calls the injected bell output once.

**Rationale**: `observe` is the only place where Waiting and Idle are ever displayed (Exited comes
from `ended`, `mark_exited`, and `after_attach`, and never rings). Feeding the bell from the same
`(from, to)` pairs satisfies FR-019 (no new host call, one comparison per displayed change) and
FR-010 (the list is updated by the unchanged `apply_displayed` path, whatever the bell decides). A
pure function makes every rule a table-driven unit test (constitution II).

**Alternatives considered**:

- Comparing saved statuses before and after `apply_displayed`: loses the marker-only and
  baseline information and would treat Exited/Starting paths through the same diff.
- A bell inside `SessionList::with_displayed`: mixes terminal output into the session model.

## B-02 — Which changes qualify, and the launch baseline (FR-001, FR-002, FR-012)

**Decision**: A change qualifies when `from == Working` and `to ∈ {Waiting, Idle}`. The marker
(`low_confidence`) is ignored, so Working `?` → Idle qualifies, and a marker-only change is never a
status change (it does not even produce a `(from, to)` pair today: `observe` pushes a change only
when `since` is `Some`). A qualifying change rings only when the session's **baseline is
decided**. `Observation` gains two plain fields:

- `agreeing: u8` — consecutive observations whose target equals the displayed status (the `step`
  result has neither `pending` nor `change`). Reset by `forget_pending` (failed observation,
  missing capture, wall gap), as the hold is.
- `decided: bool` — set when `agreeing` reaches `HOLD`, or when any change of what the row shows
  (status or marker) is applied for that session. Never reset while the observation exists.

The bell checks `decided` **before** applying this tick's change, then the change sets it. So the
first status this run decides never rings (FR-012), whether it is a confirmation of the saved
status or a different one. Sessions created in this run start Starting, and Starting never rings
anyway.

**Rationale**: FR-012 defines the baseline as "the first verdict that held for the holding time".
A saved Working row whose screen still shows Working for two observations has had Working held:
that is a decision of this run, and the later Working → Idle must ring (the common relaunch case:
the user reopens the manager while an agent works and expects to hear when it finishes). A saved
Working row whose first held verdict is Idle is the US4-7 case: the Idle is the baseline, no bell.

**Alternatives considered**:

- "Only a displayed change decides": a relaunch over a still-working agent would never ring for
  its first finish, which defeats US1 after every relaunch.
- "The first observation decides" (no hold): one stray frame could make a stale saved status count
  as decided, then the next held verdict would ring for a change that happened while the manager
  was closed (FR-011).

## B-03 — Coalescing (FR-008, FR-009, US3)

**Decision**: `BellState.last_rung: Option<Duration>` on the `PollTimer` clock (monotonic). A tick
with at least one ringing candidate rings when `last_rung` is `None` or `now − last_rung >
coalesce` (strictly greater; the interval is closed), and then sets `last_rung = now`. Candidates
that are quiet (attached window, stop in progress, baseline, bell off) are filtered out first, so
they neither ring nor touch `last_rung` (FR-009, FR-002). Nothing is queued: a tick that is inside
the interval drops its candidates. `coalesce = 1 s` lives in `SessionTiming` next to `poll`, so it
is injected and tests can read it, but it is not a setting and not saved (FR-015).

**Rationale**: Ring-first, absorb-later is the spec's "first qualifying change rings at once"
(FR-004, edge case "after a long quiet period"). The closed interval follows the clarification: with
500 ms ticks, the earliest second bell is 1.5 s after the first (third tick). `PollTimer::now` is
`Instant`-based in production and `FakeTimer` in tests, so a wall-clock jump cannot affect it.

**Alternatives considered**: a trailing bell at the end of the window (forbidden: "no bell is
deferred or queued"); a per-session interval (the spec wants one signal for a burst); measuring
on the injected `Clock` (wall time, which can jump).

## B-04 — Observing while the user is attached (US2-2, FR-006)

**Decision**: The attach stops blocking the run loop. `ForegroundRunner` gains
`spawn_foreground(...) -> io::Result<Box<dyn ForegroundChild>>`, where `ForegroundChild::try_wait`
wraps `std::process::Child::try_wait` (`waitpid` with `WNOHANG`) and `wait` blocks. The
`SessionGateway::attach` method returns `Result<Box<dyn AttachClient>, HostFailure>`, a running
client handle, instead of `Result<(), HostFailure>`. `perform` then runs an **attached loop**:

1. `client.try_wait()`; on `Exited`, leave the loop.
2. `app.tick(timer.now(), services)` — the same tick as in the list: observations and stops at
   the usual 500 ms cadence, and the bell.
3. `timer.sleep(min(app.next_wake(now), attach_check))`, with `attach_check = 50 ms` in
   `SessionTiming`.

No event is read and nothing is drawn during the loop: the agent's client owns stdin and the
screen, as in 003 (research S-13 kept). A `try_wait` error falls back to the blocking `wait`, so
the manager never takes the terminal back from a client that may still run.

**Rationale**: The bell for session B while attached to A needs observations to continue, and the
manager is single-threaded with `!Send` test fakes (`Rc<Cell<…>>` in `FakeTimer`, `RefCell` in
`ScriptedHost`). Polling the child is a non-blocking syscall every 50 ms: negligible CPU, and it
adds at most 50 ms to the detach path (budget 500 ms). The tick cadence and the host calls per
tick do not change (FR-019). `FakeTimer::sleep` advances the fake clock, so tests drive an
attach of any length without waiting. As a side effect, stops in progress keep their deadlines
during an attach instead of escalating late after it; recorded in Complexity Tracking.

**Alternatives considered**:

- A background thread that observes during the attach: needs `Send` services and shared,
  locked app state for one feature; all existing fakes would have to change.
- tmux's own bell/activity monitoring (`monitor-bell`, `alert-*` hooks): it reacts to the agent's
  own bell character, not to the Working → Idle/Waiting status of 005, and would touch the host
  configuration for something the manager already detects.
- Stop observing while attached and catch up after detach: violates US2-2 (bell for B while
  attached) and FR-004 (bell when the row would show the change).
- A `SIGCHLD` handler or `pidfd`: needs `unsafe` or Linux-only code; the 50 ms poll is portable.

## B-05 — The attached session and the detach window (FR-005, FR-007)

**Decision**: `BellState.attached: Attached` with three plain states: `None`, `Now(SessionId)`
(set by `perform` before the client starts) and `Until(SessionId, Duration)` (set right after
`screen.resume()` and `terminal.clear()`, to `timer.now() + detach_quiet`, `detach_quiet = 1 s` in
`SessionTiming`). A candidate of the attached session is quiet while `Now`, and while `Until` with
`now ≤ until` (inclusive). From `now > until` the state is `None` again and the session is
ordinary. A client that fails to start goes through the same `Until` path (conservative: never a
bell for the session the user just tried to open).

**Rationale**: "The list is shown again" happens on the draw right after `perform` returns, at the
same `timer.now()` (no wait in between), so stamping the window at resume is exact to within the
`after_attach` host query. Only the manager's own Attach sets the state (spec Assumptions).

**Alternatives considered**: stamping at the next draw (needs the draw to report back to the app);
no detach window (US2-3 forbids it).

## B-06 — Writing the bell to the terminal (FR-016, FR-017, FR-018)

**Decision**: A new injected `Services.bell: Box<dyn BellOutput>` with one method `ring(&self)`.
Production `TerminalBell` (in `src/ui/terminal.rs`, the module that already owns stdout control)
writes exactly the one byte `0x07` to `io::stdout()` with `write_all` and `flush`, ignoring both
results. `RecordingBell` (public, like `FixedClock`, so integration tests can use it) counts
rings in a count its clones share; a test reads it after each tick, whose fake time it knows. A
failing write needs no double of its own: `ring` returns nothing, so the caller cannot tell a
failed write from a successful one. `TerminalBell::ring` delegates to a small
`ring_on(&mut impl Write)` helper, so unit tests check the exact bytes on a `Vec<u8>` (one `0x07`,
nothing else) and that a writer failing on `write` or `flush` is ignored without a panic.

**Rationale**: BEL draws nothing, moves no cursor, and changes no style (FR-016). Ratatui's
`CrosstermBackend` flushes at the end of every `draw`, and the bell is rung from `tick`, between
draws, so no frame bytes are pending in the `LineWriter` when the BEL is flushed alone. During an
attach, stdout is the same terminal the tmux client draws on; a lone BEL there is still only a
bell. The output result is dropped: no retry, no notice, and `last_rung` is set either way
(clarification "Bell write fails").

**Alternatives considered**: opening `/dev/tty` (a second file and a path that differs from the
terminal the manager draws on); a ratatui/crossterm command (crossterm has no bell command; a
`Print('\x07')` through the backend would mix the bell into frame output); OS notifications (out
of scope, FR-003, FR-020).

**Residual risk** (Complexity Tracking): while attached, the tmux server writes to the same
terminal. If it ever split an OSC sequence across two writes and the BEL fell between them, the
terminal would end that OSC early. tmux writes each update from one buffer, so this needs a
partial write on a full terminal buffer; it is not reproducible in the container and is listed
under "Out of autonomous scope" for an operator check.

## B-07 — Saved state version 6 and the setting (FR-013, FR-014, FR-015)

**Decision**: `CURRENT_VERSION = 6`. `SavedState` gains `settings: StoredSettings` with
`bell_enabled: bool`, both required by serde (no `#[serde(default)]`), so in a version-6 file an
absent `settings`, an absent `bell_enabled`, or a non-boolean value fails to deserialize and the
file is damaged under the existing rule. `load` inserts `"settings": {"bell_enabled": true}` into
the JSON value of every version 1–5 file before deserializing (version 1 and 2 build the default,
which carries it), so older files lose nothing. `SavedState::default()` carries
`bell_enabled: true`. A version-7 file is `Newer`. Unknown fields stay ignored.

**Rationale**: Mirrors how 005 added `status_since` (value insertion for older versions, required
in the current one). Using serde's required-field and type checks gives the damaged rule for free,
with serde's verbatim message as the reason, as for every other field.

**Alternatives considered**: a separate `settings.json` (a second atomic file for one boolean; the
settings slice of the macro-spec DM-4 puts settings in the same state); `Option<bool>` with a
default in version 6 (contradicts FR-014's "required").

## B-08 — Carrying the setting through every write (FR-014 "keeps the loaded value")

**Decision**: A new domain type `Settings { bell_enabled: bool }` (`Default` = on) in
`src/settings.rs`. `App` gains `settings: Settings`, filled at launch from the loaded state.
`From<(&ProjectList, &SessionList)> for SavedState` becomes
`From<(&ProjectList, &SessionList, &Settings)>`; every write site (22 today across `src/launch.rs`,
`src/store/`, `src/ui/mod.rs`, `tests/projects.rs`) passes the settings it has. Nothing in this
slice changes `app.settings`.

**Rationale**: Making the tuple wider lets the compiler find every write; a builder or a default
would let one site silently write `true` over a loaded `false`.

**Alternatives considered**: keeping the two-tuple and defaulting `bell_enabled` to `true` (would
overwrite a hand-edited `false` on the first write, breaking US5-4); storing the setting in
`Services` (it is saved state, and `App` is the plain-value state).

## B-09 — Stop or Delete in progress (FR-002)

**Decision**: A candidate whose session is in `App.stopping` at the time of the tick is quiet. The
check uses the map the `stopping…` marker is drawn from, so the two never disagree.

**Rationale**: Same source as the marker; no new state.

## B-10 — Verification strategy

**Decision**:

- `src/status/bell.rs` unit tests: the full from × to matrix (5 × 5 statuses), marker
  gain/loss, baseline, stop, attached and detach window edges (exactly 1 s, 1 s + ε), coalescing
  edges (exactly 1 s, 1.5 s), the 400 ms stream for 10 s, bell off.
- `src/ui/mod.rs` unit tests through `App::tick` and `run_with_screen` with `ScriptedHost`
  screens, `ScriptedTool`, `FakeTimer`, `ScriptedEvents`, `RecordingBell`, and `TestBackend`:
  ring on the observation that displays the change, the attached loop (scripted
  `AttachClient` that exits after N `try_wait`s), snapshots identical with and without a bell
  (SC-009), a form left open across a ring.
- `src/store/` unit tests and `tests/state_store.rs`: v6 round trip, v1–v5 load as on, v6 with
  missing or bad `settings` damaged, writes carry the loaded value, version 7 newer.
- `src/process.rs` unit test: `spawn_foreground` + `try_wait` on `/bin/sh -c 'exit 3'` and a short
  `sleep`, no terminal needed.
- `tests/live_status.rs` (real throwaway tmux, fake agents replaying samples): one bell for a
  detached Working → Idle, zero for Starting → Idle, one for four sessions finishing together.
- `tests/budgets.rs::status_change_visible_within_two_seconds` also asserts the bell is recorded
  on the same tick as the row (the existing single wall-clock check).
- `tests/architecture.rs`: the BEL byte is written only in `src/ui/terminal.rs` among production
  sources; `spawn` stays only in `src/process.rs`.

**Rationale**: Every acceptance scenario maps to an exit-code check without a person, a speaker,
or a real terminal (constitution I, II). A real-tmux attach needs a pseudo-terminal for the tmux
client, which the suite does not have, so the attached loop is proven with the scripted host and
the `try_wait` plumbing with a plain child process.

## B-11 — No new crate

**Decision**: No dependency is added. BEL is one byte through `std::io`; `Child::try_wait` is std;
time is the existing `PollTimer`. `tests/architecture.rs::dependencies_are_exactly_the_planned_set`
stays unchanged.

## B-12 — Platforms

**Decision**: No `cfg(target_os)`. `Child::try_wait`, BEL on stdout, and `Instant` behave the same
on Linux and macOS. macOS is covered by the existing CI matrix.
