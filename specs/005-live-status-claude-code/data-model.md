# Data Model: Live Status for Claude Code Sessions

**Feature**: `005-live-status-claude-code` | **Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

Delta over the 003/004 data models. Unchanged entities (Project, Workspace, Handle, Liveness,
Stopping) are not repeated. Types are Rust names in the module they live in.

## Session status (`src/sessions/mod.rs`)

`SessionStatus` gains three variants.

| Variant | Stored value | Symbol | Label |
|---|---|---|---|
| `Starting` | `starting` | `◌` U+25CC | `Starting` |
| `Working` | `working` | `●` U+25CF | `Working` |
| `Waiting` | `waiting` | `◆` U+25C6 | `Waiting` |
| `Idle` | `idle` | `◇` U+25C7 | `Idle` |
| `Exited` | `exited` | `○` U+25CB | `Exited` |

`Session` gains:

| Field | Type | Saved | Rule |
|---|---|---|---|
| `status_since` | `Option<u64>` | yes (`status_since`) | Wall-clock seconds when the displayed status began; `None` when loaded from v3/v4 or never decided |

Rules:

- A new session is created `Starting` with `status_since = Some(created_at)`.
- `SessionList::ended_by` names every non-Exited session whose handle is absent or dead (003 named
  only Working ones).
- `SessionList::live_count` and the session limit count every non-Exited status (unchanged
  meaning: "non-Exited").
- `SessionList::counts` counts all five statuses (`StatusCounts` already has five fields).
- New pure operation `SessionList::with_displayed(changes: &[(SessionId, SessionStatus, u64)])`
  returns the list with those statuses and `status_since` values; order is never changed (FR-006).

## Classification (`src/adapters/mod.rs`)

The adapter's answer for one observation (transient, never saved).

```text
Classification { verdict: Verdict, confidence: Confidence, question: Option<usize> }
Verdict      = Detected(DetectedStatus) | Undecidable
DetectedStatus = Working | Waiting | Idle
Confidence   = Confident | Low
```

Validation: `Undecidable` ⇔ `Low`; `question` is `Some(row)` only with `Detected(Waiting)` and
indexes a row of the same `ScreenText`.

`AgentTool::classify(&self, &ScreenText) -> Option<Classification>` — `None` = the tool has no
detection.

## Screen text (`src/status/screen.rs`)

The sanitized visible screen of one session for one observation (transient).

| Field | Type | Rule |
|---|---|---|
| `rows` | `Vec<String>` | At most `MAX_ROWS = 500`; each row sanitized (research L-08), trailing spaces trimmed, cut to `MAX_COLUMNS = 1000` characters |
| `hash` | `u64` | `DefaultHasher` over `rows`; equality ⇒ "unchanged screen" |

Helper: `is_blank_row(row)` — only spaces and box-drawing characters (U+2500–U+257F) ⇒ counts as
empty (FR-015).

## Screens answer (`src/session_host/screens.rs`)

`Screens` — what one capture call returns:

```text
Screens = Captured(BTreeMap<Handle, ScreenText>) | Failed(HostFailure)
```

`Failed` when the call times out, exits non-zero, or its output does not frame correctly
(header `<handle> <height>` then exactly `height` rows, for each requested handle, in order).
An empty request returns `Captured(empty)` without running tmux.

## Preview (`src/status/preview.rs`)

Computed per live session at each observation (transient, never saved or logged).

| Field | Type | Rule |
|---|---|---|
| `tail` | `Vec<String>` | Last 3 non-empty rows of the screen, top to bottom |
| `question` | `Option<Vec<String>>` | With a Waiting classification: the question row and the following non-empty rows, at most 5 in total |

Shown text: displayed Waiting and `question` present ⇒ `question`; otherwise `tail`. No preview
for Exited, for a header selection, or when no free rows remain (research L-11).

## Status tracker (`src/status/mod.rs`)

Per session, owned by `App` as `observations: BTreeMap<SessionId, Observation>` (plain values, so
`App` stays `PartialEq`). Created on first observation, removed when the session is Exited or
deleted.

| Field | Type | Meaning |
|---|---|---|
| `hash` | `Option<u64>` | Hash of the last classified screen |
| `last` | `Option<Classification>` | Verdict of that screen (reused when the hash is unchanged) |
| `pending` | `Option<Pending>` | `{ verdict: Observed, count: u8, first_seen: u64 }` — not yet displayed; `first_seen` is the wall second of its first observation |
| `low_confidence` | `bool` | Displayed marker; only with Working |
| `preview` | `Preview` | Latest preview text |

`Observed` = `Detected(DetectedStatus) | Undecidable | NoDetection`.

App-level: `last_tick_wall: Option<u64>` (wall seconds of the previous tick, for the sleep rule).

### Per-observation transition (pure: `status::step`)

Input: displayed `(status, low_confidence)`, `pending`, this observation's `Observed`.
Output: new `pending`, and optionally a displayed change `(status, low_confidence)`.

1. `NoDetection` (tool without adapter): display Working with marker at once (no hold, never
   Starting); later observations keep it.
2. Map the observation to its **target**:
   - `Detected(s)` ⇒ `(s, false)`;
   - `Undecidable` ⇒ `(Starting, false)` if displayed is Starting, else `(Working, true)`.
3. Target equals the displayed `(status, marker)` ⇒ `pending = None`, no change.
4. Else if `pending.verdict == observation` ⇒ `count + 1`; when `count` reaches `HOLD = 2`
   apply the target and clear `pending`.
5. Else `pending = { observation, 1 }`.

Lifecycle filter applied to every target: Exited is terminal (an Exited session is never
observed); nothing returns to Starting (`Detected` never yields Starting; `Undecidable` yields
Starting only when already Starting).

Other events:

| Event | Effect |
|---|---|
| Liveness says `Ended` | Exited at once, `since = now`, observation removed |
| Liveness `Unknown` or `Screens::Failed` | Every live session: `pending = None`; displayed unchanged |
| Session not in this tick's capture (not alive yet in listing) | `pending = None` |
| Wall gap since `last_tick_wall` > 5 × interval | All `pending = None` before this tick's observations |
| Attach returns (detach) | Next tick scheduled at once (no hold change) |

`since` changes only when the displayed **status** changes, and then becomes the pending verdict's
`first_seen` (the moment the new status was first observed, so the time in status restarts from
the change in the agent's output, at most one interval before it is displayed); a marker-only
change keeps it (FR-010). Exited from liveness sets `since = now`. After launch, a session whose
first observations show its saved status is a no-change (step 3), so a saved `status_since` simply
stays (US6-2); a saved `None` becomes the wall second of the first observation; a different
status gets the new verdict's `first_seen`, which is the first observation of this run.

### State diagram (displayed status)

```text
            ┌──────── Detected(Idle) ×2 ────────┐
 Starting ──┼──────── Detected(Working) ×2 ─────┼──► Working ⇄ Waiting ⇄ Idle  (any pair, ×2)
   │        └──────── Detected(Waiting) ×2 ─────┘        │
   │  Undecidable: stays Starting                         │  Undecidable ×2 ⇒ Working + ?
   └────────────── liveness Ended ──────────► Exited ◄────┘  liveness Ended (immediate, terminal)
```

## Time in status (`src/status/elapsed.rs`)

`format_elapsed(seconds: u64) -> String`: `<n>s` (< 60), `<n>m` (< 3600), `<n>h` (< 86 400),
`<n>d`. Input is `now.saturating_sub(since)` (never negative). A session with `status_since =
None` shows the time since the first observation of this run (the tracker records it when it
first displays a status after launch).

`slow_start(status, since, now) = status == Starting && now − since > 30`.

## Status counts and attention marker

`StatusCounts` (003) is now filled for all five statuses by `SessionList::counts`.
`attention(project) = project.folded && counts.waiting > 0` ⇒ header gets `  ! waiting`.

## Saved state v5 (`src/store/mod.rs`)

`StoredSession` gains `status_since: Option<u64>` (required-present in v5, `null` allowed).
`CURRENT_VERSION = 5`. Full contract: [contracts/state-store.md](./contracts/state-store.md).

## Recorded output sample (`tests/samples/claude_code/`)

| Field | Required | Values |
|---|---|---|
| `claude-code-version` | yes | Free text naming the reproduced version |
| `expect` | yes | `working`, `waiting`, `idle`, `undecidable` |
| `confidence` | yes | `confident`, `low` (`low` ⇔ `undecidable`) |
| `question` | with `expect: waiting` only | Exact text of the question row (trimmed) |
| body | yes | Rows after the `---` line (`.raw`: escapes decoded, research L-07) |

## Retained memory bound (FR-023, SC-008)

Per live session: `Observation` = one hash, one classification, a pending record, and ≤ 8 preview
lines of ≤ 1000 characters. Screens are dropped after each tick. `App::retained_bytes()` sums the
string capacities of all previews; it is independent of output volume.
