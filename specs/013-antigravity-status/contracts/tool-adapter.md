# Contract: Antigravity Tool Adapter (status modes)

This contract extends `specs/012-antigravity-sessions/contracts/tool-adapter.md`. The trait
(§1) and the shared rules C1 to C8 (§2) of that contract are **unchanged** (FR-016). This file
replaces its §3 ("Antigravity") and §4 ("Recorded samples").

## 1. Public items (`src/adapters/antigravity.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMode { Full, Reduced }

/// The mode of the registered instance. Switching the shipped mode is a change to this line only.
pub const SHIPPED_MODE: StatusMode = StatusMode::Full;

#[derive(Debug, Clone, Copy)]
pub struct Antigravity { /* mode: StatusMode */ }

impl Antigravity {
    pub const SHIPPED: Antigravity = Antigravity::new(SHIPPED_MODE);
    pub const fn new(mode: StatusMode) -> Self;
    pub const fn mode(&self) -> StatusMode;
}

impl AgentTool for Antigravity { /* §2 */ }
```

Registry: `SUPPORTED_TOOLS = &[&ClaudeCode, &Antigravity::SHIPPED]`, and
`ToolId::Antigravity.adapter() == &Antigravity::SHIPPED`.

These are the architecture rules:

- `StatusMode` and `SHIPPED_MODE` are named in production code only under `src/adapters/`. The new
  guard is `tests/architecture.rs::status_mode_named_only_in_adapters`.
- The existing `adapters_named_only_where_allowed` guard is unchanged.

## 2. Answers per mode

| Method | Full | Reduced |
|---|---|---|
| `id` / `display_name` / `command` | `antigravity` / `Antigravity` / `antigravity` | identical |
| `is_ready` | the 012 cue (input row among the last 8 non-blank rows) | identical |
| `capabilities` | `{ readiness: true, idle: true }` | `{ readiness: true, idle: false }` |
| `classify` | `Some(..)` for every screen, per §3 | `None` for every screen |
| `is_selection_dialog` | `true` iff `classify` is `Some(waiting(_))` | `false` for every screen |

Both modes keep the rules C1 to C8: pure, valid answers, never Starting or Exited, no Idle
without `idle`, no ready without `readiness`, no selection without classification, and no input
sent.

## 3. Full-mode classification

Terms, over the sanitized `ScreenText` rows:

- **non-blank rows**: the rows where `is_blank_row` is false.
- **bottom zone**: the last 14 non-blank rows.
- **ready rows**: the last 8 non-blank rows.
- **inner(row)**: `row.trim()`, then one leading and one trailing `│` or `┃` removed, then
  trimmed again.
- **input row**: `inner(row) == ">"` or `inner(row)` starts with `"> "`. This is the 012
  `is_input_row`.
- **option row**: `inner(row)` is `[❯ ]?N. text`. `N` is ASCII digits, and `text` is not empty
  after trimming. The pointer `❯` may be followed by spaces. A leading `>` is never an option
  pointer.

Cues:

- **Input**: some ready row is an input row.
- **Activity**: some bottom-zone row meets one of two conditions. Condition 1: `inner(row)`
  starts with a char in U+2801 to U+28FF, then one space, then non-empty text. Condition 2: the
  row contains `esc to interrupt`, compared ASCII case-insensitively.
- **Live dialog**: a run of bottom-zone option rows that meets all of these conditions:
  - its rows are consecutive screen rows;
  - they are numbered 1, 2, …, k with k ≥ 2;
  - exactly one of them carries `❯`;
  - no input row is anywhere below its last option row.

  Its **question** is the nearest row whose `inner` ends with `?`, among the 4 non-blank rows
  directly above option 1. When there is no such row, the question is `None`.

The answer depends on the cues:

| Activity | Live dialog | Input | `classify` |
|---|---|---|---|
| yes | none | any | `Some(Classification::working())` |
| no | `Some(q)` | no | `Some(Classification::waiting(q))` |
| no | none | yes | `Some(Classification::idle())` |
| any other combination | | | `Some(Classification::undecidable())` |

Consequences that the samples pin down:

- An answered dialog with an input row below it is not live (FR-005).
- A plain-text question above an input row is Idle (FR-004).
- Typed text in the input row is Idle.
- Activity together with a live dialog is undecidable (FR-005).
- An unknown shape is undecidable.

## 4. Recorded samples (`tests/samples/antigravity/`, `tests/antigravity_samples.rs`)

The header has these fields. Each field is one `key: value` line before `---`.

| Field | Required | Values |
|---|---|---|
| `antigravity-version` | yes | non-empty text (`unverified (authored reproduction)`) |
| `ready` | yes | `yes` / `no`: the result of `is_ready` |
| `expect` | yes | `working` / `waiting` / `idle` / `undecidable`: the full-mode verdict |
| `confidence` | yes | `confident` / `low`; `low` iff `expect: undecidable` |
| `question` | no | the exact text of the question row (Waiting only) |

The required set has 18 samples:

- the 10 samples of feature 012: `starting-blank`, `starting-login`, `starting-first-run`,
  `starting-trust`, `starting-loading`, `ready-empty`, `ready-extra-lines`, `ready-typed`,
  `unknown-shape`, `permission-like`;
- 8 new samples: `working-activity`, `working-with-input`, `waiting-permission-command`,
  `waiting-question`, `waiting-choice`, `idle-plain-question`, `idle-transcript-old-permission`,
  `conflicting-permission-and-activity`.

For every sample, `tests/antigravity_samples.rs` asserts the following:

1. `Antigravity::SHIPPED.is_ready == (ready == yes)`. The same holds in reduced mode, so the 012
   readiness results are unchanged.
2. Full: `classify` returns the `expect`, `confidence`, and `question` of the header. The
   question is the row whose text equals the header value.
3. Full: `is_selection_dialog == (expect == waiting)`.
4. Reduced: `classify == None` and `!is_selection_dialog`.
5. No sample with `expect: undecidable` classifies as Waiting or Idle (SC-003).
6. Every name in the required set exists.

## 5. Shared suite (`tests/adapter_contract.rs`)

`antigravity_keeps_the_contract` runs `check_contract` over every screen of both sample
directories. It runs for `Antigravity::new(StatusMode::Full)` and for
`Antigravity::new(StatusMode::Reduced)` (SC-009). The fake and Claude Code cases are unchanged.
