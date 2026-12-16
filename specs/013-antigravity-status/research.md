# Research: Live Status for Antigravity Sessions

**Feature**: `specs/013-antigravity-status/spec.md` (breakdown 003/002, id 002)
**Date**: 2026-12-15

Every decision below was made without a real Antigravity. The tool cannot be run in an autonomous
session (constitution I). The cues are authored, like the feature 012 ready cue. Each decision
gives the choice, the reason, and the alternatives that were rejected.

## What already holds today

These facts come from reading the code on this branch. The plan builds on them.

- `src/adapters/mod.rs` defines `AgentTool` with `classify`, `is_selection_dialog`,
  `capabilities` (`readiness`, `idle`), and `is_ready`. `Classification` has `working`,
  `waiting(question)`, `idle`, and `undecidable` builders and `is_valid_for`. FR-016 forbids any
  change to these items.
- `src/adapters/antigravity.rs` is the unit struct `Antigravity`. Its answers are `classify ->
  None`, `is_selection_dialog -> false`, and `{ readiness: true, idle: false }`. Its ready cue is
  an input row (`>` alone, or `> ` and text, with an optional `│`/`┃` border) among the last 8
  non-blank rows. This is exactly the **reduced** mode of this spec (Clarifications, FR-007).
- `src/ui/mod.rs` `App::observe` (around line 1695) maps one screen to `status::Observed`:
  - `Some(Detected(s))` maps to `Detected(s)`, and `Some(Undecidable)` maps to `Undecidable`.
  - `None` maps to `Ready` or `NotReady` when the adapter declares readiness, otherwise to
    `NoDetection`.
  - So readiness is consulted only when `classify` answers `None`. That is the gap FR-020 closes.
- `src/status/mod.rs` `step` and `target` apply the hold of 2 observations. `Ready` and
  `NotReady` are shown at once outside Starting. `delivery_status(caps)` gives Idle when
  `caps.idle`, otherwise Working.
- `src/status/bell.rs` `qualifies(from, to)` is true only for Working → Waiting or Idle. So
  Starting → Idle or Waiting never rings (spec US1-6, FR-020).
- `src/ui/render.rs` `session_line` puts ` ?` (low confidence, Working only) or ` slow start`
  (Starting only) into the row head. Narrowing never drops the head. `render` receives
  `&Services`, and `Services.adapter: fn(ToolId) -> &'static dyn AgentTool` is the only lookup
  from a session's tool to its adapter. `render_rows` does not receive `services` today.
- `tests/architecture.rs::capabilities_read_only_by_observe_and_delivery` allows
  `capabilities(` and `is_ready(` in production code only under `src/adapters/`, in
  `src/status/mod.rs`, and in `src/ui/mod.rs`.
- `tests/architecture.rs::adapters_named_only_where_allowed` allows `Antigravity`/`antigravity`
  only under `src/adapters/`, in `src/sessions/mod.rs`, and in `src/ui/testing.rs`.
- `tests/antigravity_samples.rs` reads `tests/samples/antigravity/*.screen`. The headers are
  `antigravity-version` and `ready`. The test asserts `classify == None` and no selection for
  every sample, which is a 012 rule that this feature replaces.
- `tests/adapter_contract.rs::check_contract` (C1 to C6) runs against `&Antigravity`.
- No existing manager test uses an adapter that declares both readiness and detection. So the
  FR-020 change touches no existing check (verified with `grep "readiness: true"`: only
  `src/adapters/mod.rs` builders and their own unit tests).

## R-01: How the mode is held (FR-006, FR-019)

**Decision**: Add `pub enum StatusMode { Full, Reduced }` in `src/adapters/antigravity.rs`.
`Antigravity` becomes `pub struct Antigravity { mode: StatusMode }` with these items:

- `pub const fn new(mode: StatusMode) -> Self`;
- `pub const fn mode(&self) -> StatusMode`;
- `pub const SHIPPED_MODE: StatusMode = StatusMode::Full;` (the one constant, FR-006);
- `pub const SHIPPED: Antigravity = Antigravity::new(SHIPPED_MODE);`.

`SUPPORTED_TOOLS` (`src/adapters/mod.rs`) and `ToolId::adapter` (`src/sessions/mod.rs`) refer
to `&Antigravity::SHIPPED`, which is promoted to `'static` in a const context. Tests build
`Antigravity::new(StatusMode::Reduced)` in a `static`, and they hand it to the manager through
`services_with_adapter` (unit tests) or by calling it directly (integration tests).

**Rationale**:

- This is the smallest change that keeps `id`, `display_name`, `command`, and `is_ready`
  identical in both modes.
- Switching the shipped mode is a one-line change in the adapter's file.
- It adds no contract item, no setting, no state field, and no dependency.

**Alternatives rejected**:

- A cargo feature flag: it is a build-time setting, which FR-019 forbids. Also, both modes must be
  tested in the same build.
- Two adapter types (`AntigravityFull`, `AntigravityReduced`): this duplicates `id`, `command`,
  and `is_ready`, and lets them drift apart.
- A field in `Capabilities` ("mode"): this would change the contract, which FR-016 forbids.

## R-02: The full-mode cues (FR-001 to FR-005)

**Decision**: These are authored cues, fixed by samples. Each is a pure function of the
sanitized rows. The *bottom zone* is the last 14 non-blank rows, which is the same size as in
Claude Code.

| Cue | Rule |
|-----|------|
| **Input** | `is_input_row` (the 012 ready cue) holds for a row among the last 8 non-blank rows. This is the same function as `is_ready`. |
| **Activity** | A row in the bottom zone meets one of two conditions after border trimming. Condition 1: the row starts with a braille spinner glyph (U+2801 to U+28FF), one space, and non-empty text. Condition 2: the row contains `esc to interrupt` (ASCII case-insensitive). |
| **Choice block** | A run of at least 2 consecutive rows in the bottom zone, numbered `1.`, `2.`, … in order, each `N. text` with non-empty text. Exactly one row is prefixed by the pointer `❯`. A row prefixed by `>` is not an option, because that is the input row's shape. |
| **Live dialog** | A choice block that has no input row below its last option. Its question is the nearest row ending in `?` among the 4 non-blank rows above the first option, or `None` when there is no such row. |

The classification combines the cues:

| activity | live dialog | input | Answer |
|---|---|---|---|
| yes | no | any | `working()` |
| no | yes (question q) | no | `waiting(q)` |
| no | no | yes | `idle()` |
| any other combination (including none at all) | | | `undecidable()` |

`is_selection_dialog(screen)` (full mode) is `true` exactly when `classify` answers a confident
Waiting. This is the same body as the Claude Code adapter (FR-013).

**Rationale**:

- The rules mirror the Claude Code adapter's structure (activity, dialog, ready), so reviewers
  see one familiar shape.
- The input cue *is* the ready cue. So "ready" and "Idle" cannot disagree on the same screen.
- An answered permission request that is scrolled into history has an input row below it. So it
  is not live, and the screen is Idle (FR-005, US3-4).
- Mixed activity and a live dialog is `undecidable`, never Waiting (FR-005, US3-2).
- A question in plain text has no choice block, so it is Idle (FR-004).
- Typed text in the input row is still the input cue, so it is Idle (edge case).
- Every Waiting shape (permission, question, choice) is a numbered choice with a pointer. The
  authored question dialog offers options, for example "Type something else". This keeps one
  dialog cue instead of three that could conflict.

**Alternatives rejected**:

- Matching wording ("wants to run a command", "Allow?"): this breaks on any rewording and is
  unverifiable. The structural cue is more robust.
- Treating any `?`-terminated last line as Waiting: this contradicts FR-004 (a plain-text
  question is Idle).
- Accepting `>` as an option pointer: then `> 1. Yes` would be both an input row and an option
  row, and the two cues would overlap.

## R-03: Leaving Starting through readiness when the adapter also classifies (FR-020)

**Decision**: Move the `Observed` mapping out of `App::observe` into a pure function in
`src/status/mod.rs`:

```text
observe(status, capabilities, classification, ready) -> Observed
  if capabilities.readiness && status == Starting:
      not ready                         -> NotReady
      ready, Some(Detected(s))          -> Detected(s)
      ready, Some(Undecidable) | None   -> Ready
  otherwise (today's mapping, unchanged):
      Some(Detected(s))                 -> Detected(s)
      Some(Undecidable)                 -> Undecidable
      None, readiness, ready            -> Ready
      None, readiness, not ready        -> NotReady
      None, no readiness                -> NoDetection
```

`App::observe` calls this function with the session's displayed status, its adapter's
capabilities, `observation.last`, and `observation.ready`. `step`, `target`, and `HOLD` do not
change. So a held `Ready` from Starting shows Working ` ?` (012). A held `Detected(Idle)` from
Starting shows Idle with no bell, because `qualifies` needs `from == Working`.

**Rationale**:

- The rule reads only `capabilities.readiness`. For Claude Code (`readiness: false`) and every
  tool without detection, the result equals today's mapping line for line. A table test proves
  this.
- A pure function can be unit-tested over the whole table without a rig.
- `src/status/mod.rs` is already allowed to read capabilities (the architecture guard).

**Alternatives rejected**:

- Teaching the adapter to answer `undecidable` while not ready: this puts lifecycle knowledge into
  the adapter. It would also make the full-mode answer for a login screen depend on readiness,
  which breaks the "pure per-screen" sample expectations.
- A new `Observed::ReadyWith(DetectedStatus)` variant: this needs more states in `step` for no
  behavior gain.

## R-04: The `reduced status` note (FR-008)

**Decision**: `session_line` gets one more flag, `reduced: bool`, in `Flags`. The flag text is
chosen in this order:

1. `Working` with `reduced`: ` reduced status`;
2. `Working` with `low_confidence`: ` ?`;
3. `Starting` with `slow_start`: ` slow start`;
4. otherwise: no flag.

`reduced` is computed in `render_rows` with `crate::status::reduced_status(adapter)`. This is a
new pure function in `src/status/mod.rs`: `!tool.capabilities().idle`. `render_rows` gets the
adapter lookup (`services.adapter`) as a new parameter from `render`.

**Rationale**:

- The decision reads the declared capability only (Clarifications). It is derived at render time,
  so it is right before the first observation after a relaunch. It is never saved.
- The `capabilities(` call stays in `src/status/mod.rs`. So
  `tests/architecture.rs::capabilities_read_only_by_observe_and_delivery` stays unchanged and
  green.
- The flag is part of the head, so narrowing never drops it (FR-008, US4-6).

**Alternatives rejected**:

- Storing a `reduced` bit in `Observation`: it would be absent before the first observation, which
  contradicts "right before the first observation after a relaunch".
- Calling `capabilities()` in `render.rs`: this would need a guard edit that the clarified
  changed-check list does not allow.

## R-05: Recorded samples (FR-015, SC-003)

**Decision**: Extend the header of `tests/samples/antigravity/*.screen` with three fields:

- `expect: working | waiting | idle | undecidable` (the full-mode answer);
- `confidence: confident | low`;
- `question: <exact row text>` (Waiting only, optional).

These are the same fields as `tests/samples/claude_code/`. `ready: yes|no` stays. Reduced mode
needs no header field: every sample must classify `None`, with no selection.

The headers of the existing samples get these values in full mode:

| Sample | ready | expect | question |
|---|---|---|---|
| starting-blank | no | undecidable | |
| starting-loading | no | undecidable | |
| starting-login | no | waiting | none (no `?` row) |
| starting-first-run | no | waiting | `Which color theme do you want to use?` |
| starting-trust | no | waiting | `Do you trust the files in this folder?` |
| permission-like | no | waiting | `Do you want to allow this?` |
| ready-empty | yes | idle | |
| ready-extra-lines | yes | idle | |
| ready-typed | yes | idle | |
| unknown-shape | no | undecidable | |

These are the new samples, all marked `antigravity-version: unverified (authored reproduction)`:

| Sample | ready | expect | Covers |
|---|---|---|---|
| working-activity | no | working | Activity spinner and `esc to interrupt` |
| working-with-input | yes | working | Activity above an input row with typed text |
| waiting-permission-command | no | waiting | Permission request for a command |
| waiting-question | no | waiting | Question dialog with options |
| waiting-choice | no | waiting | Choice among options (plan or approach) |
| idle-plain-question | yes | idle | Plain-text question above a live input row |
| idle-transcript-old-permission | yes | idle | Answered permission request in history above work and the input row |
| conflicting-permission-and-activity | no | undecidable | Live permission choice and a spinner at once |

`ready-empty` and `ready-typed` are the "Idle empty" and "Idle typed" samples that FR-015
requires. They are not duplicated.

**Rationale**:

- One header format for both tools.
- 012 readiness results are kept byte for byte (FR-015).
- Every new sample is checked in both modes.

**Alternatives rejected**:

- A separate `antigravity_status/` directory: this splits the readiness and status answers of the
  same screen across two places.

## R-06: How mode tests reach the manager

**Decision**:

- **Unit tests** in `src/ui/mod.rs` define `static REDUCED: Antigravity =
  Antigravity::new(StatusMode::Reduced);` and a `fn reduced_antigravity(_: ToolId) ->
  &'static dyn AgentTool`. They pass it as `rig.services.adapter`, which is the existing pattern
  of `antigravity_adapter`.
- **Integration tests** that need the manager with real tmux use `oxherd::sessions::ToolId::adapter`
  (full mode, as shipped) through `tests/common` `Services` construction, as `tests/budgets.rs`
  does.
- **Reduced mode end to end** is covered at unit level with the scripted host. It needs no real
  tmux, because no host behavior differs by mode.

**Rationale**: This reuses the "existing test adapter lookup" (Clarifications, FR-006). It adds
no test-only production hook.

## R-07: Bell, jump, preview, delivery, and Quick prompt (FR-009 to FR-013)

**Decision**: No code change outside the adapter, other than R-03 and R-04. Each behavior below
follows from what the full-mode adapter answers:

- the bell: `qualifies(Working, Waiting|Idle)`;
- the jump key: it targets `SessionStatus::Waiting`;
- the preview: it starts at `Classification.question`;
- delivery: `delivery_status(idle: true)` is Idle;
- the Quick prompt warning: `Observation.selection` comes from `is_selection_dialog`.

Tests prove each behavior for Antigravity in both modes.

**Assumption (A-P1)**: A Quick prompt opened for a Starting full-mode Antigravity session whose
screen is a numbered login or trust choice shows the existing selection-dialog warning. This is
because `is_selection_dialog` is true for that screen, and the prompt is still held, as today. This
is the same as Claude Code on its trust screen. The warning's advice (Attach) is the right action
there.

- *Rejected*: suppressing the warning while Starting. That would be a rule outside the adapter
  that the spec does not ask for.

## R-08: Performance budgets

**Decision**: No new budget. Waiting and Idle show after `HOLD` (2) observations at the 500 ms
poll, which is about 1 s and within the 2 s budget (FR-003, SC-001, SC-002). Classification runs
only when the screen hash changes, over at most the bottom 14 rows, the same as Claude Code. One
new measured check, `tests/budgets.rs::antigravity_waiting_within_2_s`, uses a fake `antigravity`
script that prints `waiting-permission-command` on a trigger file. The existing
`antigravity_status_change_within_2_s` stays and becomes Starting → Idle in full mode.

## R-09: Dependencies

**Decision**: No new crate (constitution VI). `tests/architecture.rs::dependencies_are_exactly_the_planned_set`
stays unchanged.

## Out of autonomous scope

- Comparing the authored cues (spinner, `esc to interrupt`, the numbered choice with `❯`, and the
  `>` input row) with real Antigravity screens, and switching `SHIPPED_MODE` to `Reduced` if the
  Waiting cue proves unreliable (A-1, A-3, A-9). Operator work, outside the run.
