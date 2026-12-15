# Data Model: Live Status for Antigravity Sessions

Nothing in this feature is persisted. The saved-state format stays at **version 8**, unchanged
(FR-017, FR-019). The entities below are code-level values. Everything not listed is unchanged
from features 005, 006, 007, and 012.

## StatusMode (new, `src/adapters/antigravity.rs`)

| Variant | Statuses recognized | `capabilities()` | `classify` | `is_selection_dialog` |
|---|---|---|---|---|
| `Full` | Starting (readiness), Working, Waiting, Idle, Exited (liveness) | `{ readiness: true, idle: true }` | `Some(..)` for every screen | `true` exactly when `classify` is a confident Waiting |
| `Reduced` | Starting (readiness), Working, Exited (liveness) | `{ readiness: true, idle: false }` | `None` for every screen | `false` for every screen |

The mode follows these rules:

- `Copy`, `Eq`, `Debug`.
- Never saved, never read from a file, the environment, or a flag (FR-019).
- `SHIPPED_MODE: StatusMode = StatusMode::Full` is the only production place that names a variant.
  A unit test asserts `Antigravity::SHIPPED.mode() == StatusMode::Full`.

## Antigravity adapter (changed, `src/adapters/antigravity.rs`)

The unit struct becomes `pub struct Antigravity { mode: StatusMode }`, deriving `Debug, Clone,
Copy`.

| Item | Full | Reduced |
|---|---|---|
| `id()` | `"antigravity"` | same |
| `display_name()` | `"Antigravity"` | same |
| `command()` | `"antigravity"` | same |
| `is_ready(screen)` | 012 cue: an input row among the last 8 non-blank rows | same |
| `classify(screen)` | R-02 table | `None` |
| `is_selection_dialog(screen)` | `classify` is a confident Waiting | `false` |
| `capabilities()` | `{ readiness: true, idle: true }` | `{ readiness: true, idle: false }` |

The constructors are `Antigravity::new(mode)` (const) and `Antigravity::SHIPPED` (const). The
registry entries are `SUPPORTED_TOOLS` and `ToolId::adapter` (`&Antigravity::SHIPPED`).

### Full-mode cues (pure, per screen; see [research.md](./research.md) R-02)

These cues are read in two ranges of non-blank rows (`is_blank_row` is false):

- the bottom zone: the last 14 such rows;
- the ready rows: the last 8 such rows.

| Cue | Defined over | Yields |
|---|---|---|
| Input | Ready rows | `bool` |
| Activity | Bottom zone | `bool` |
| Live dialog | Bottom zone, with no input row below the last option | `Option<question row>` (outer `None`: no dialog) |

The answer depends on the cues:

| Activity | Live dialog | Input | Answer |
|---|---|---|---|
| yes | no | any | `working()` |
| no | yes | no | `waiting(question)` |
| no | no | yes | `idle()` |
| any other combination | | | `undecidable()` |

The answer always satisfies the validation rules. `Classification::is_valid_for(screen)` is true,
and a `question` is a row index of the screen, on Waiting only.

## Observed mapping (moved, `src/status/mod.rs`)

`pub fn observe(status: SessionStatus, capabilities: Capabilities, classification:
Option<Classification>, ready: bool) -> Observed`. This function is pure. `App::observe` calls it
instead of its inline `match`.

| `readiness` | Displayed status | `ready` | `classification` | `Observed` |
|---|---|---|---|---|
| true | Starting | false | any | `NotReady` |
| true | Starting | true | `Some(Detected(s))` | `Detected(s)` |
| true | Starting | true | `Some(Undecidable)` or `None` | `Ready` |
| any | any other case | any | `Some(Detected(s))` | `Detected(s)` |
| any | any other case | any | `Some(Undecidable)` | `Undecidable` |
| true | not Starting | true | `None` | `Ready` |
| true | not Starting | false | `None` | `NotReady` |
| false | any | any | `None` | `NoDetection` |

With `readiness: false`, every row equals the mapping before this feature (FR-020).

The transitions that follow from the unchanged `step` and `target`:

- Starting with `NotReady`: stays Starting.
- Starting with `Ready` ×2: Working ` ?`, at the first Ready.
- Starting with `Detected(Idle)` ×2: Idle, with no bell (`bell::qualifies` needs `from ==
  Working`).
- Starting with `Detected(Waiting)` ×2: Waiting, with no bell.
- After Starting, only `classify` drives the status. The hold of 2 and the bell rules are as for
  Claude Code.

## Session row flags (changed, `src/ui/render.rs`)

`Flags { low_confidence, slow_start, reduced }`. `reduced` is
`status::reduced_status((services.adapter)(session.tool))`, which is `!capabilities().idle`. It
is computed at render time and never saved.

| Status | `reduced` | `low_confidence` | `slow_start` | Flag after label |
|---|---|---|---|---|
| Working | true | any | any | ` reduced status` |
| Working | false | true | any | ` ?` |
| Starting | any | any | true | ` slow start` |
| other | any | any | any | (none) |

The flag is part of the row head, and narrowing never drops it.

## Recorded sample (extended, `tests/samples/antigravity/*.screen`)

```text
antigravity-version: <text>          # required, non-empty
ready: yes | no                      # required (012)
expect: working | waiting | idle | undecidable   # required (new): the full-mode answer
confidence: confident | low          # required (new); low iff undecidable
question: <exact row text>           # optional (new); Waiting only
---
<screen rows>
```

The required set is the 10 samples of feature 012 plus the 8 new ones listed in
[research.md](./research.md) R-05.

## Unchanged

- `Capabilities`, `Classification`, `Verdict`, `Confidence`, `DetectedStatus`, and the
  `AgentTool` trait.
- `SessionStatus`, `Observation`, `Pending`, `step`, `target`, `HOLD`, and `delivery_status`.
- The bell rules.
- `Session`, `ToolId`, and the saved-state schema (version 8).
- The Claude Code adapter and its samples.
