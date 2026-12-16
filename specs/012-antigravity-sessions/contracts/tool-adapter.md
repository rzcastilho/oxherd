# Contract: Tool Adapter — Readiness, Capabilities, Antigravity

**Feature**: `012-antigravity-sessions`. It extends
[005 tool-adapter](../../005-live-status-claude-code/contracts/tool-adapter.md) and
[007 tool-adapter](../../007-quick-prompt/contracts/tool-adapter.md).
Covers FR-008, FR-009, FR-010, FR-012, FR-015, FR-020, FR-021, SC-008, and US5. Research:
AG-01 to AG-09.

## 1. Trait (`src/adapters/mod.rs`)

```rust
/// What an adapter can recognize. The status and prompt code read only this, never the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub readiness: bool,
    pub idle: bool,
}

pub trait AgentTool: Debug {
    fn id(&self) -> &'static str;                                   // unchanged
    fn display_name(&self) -> &'static str;                         // unchanged
    fn command(&self) -> &'static str;                              // unchanged
    fn classify(&self, screen: &ScreenText) -> Option<Classification>; // unchanged
    fn is_selection_dialog(&self, screen: &ScreenText) -> bool;     // unchanged
    /// What this adapter can recognize. Constant for a given adapter.
    fn capabilities(&self) -> Capabilities;                         // NEW
    /// Whether `screen` shows the tool ready for typed input. Pure: reads only `screen`, never
    /// sends input, never reads files, the environment, or the clock. `false` whenever
    /// `capabilities().readiness` is `false`.
    fn is_ready(&self, screen: &ScreenText) -> bool;                // NEW
}

pub const SUPPORTED_TOOLS: &[&dyn AgentTool] = &[&ClaudeCode, &Antigravity]; // unchanged
pub const SESSION_TOOLS: &[&dyn AgentTool] = SUPPORTED_TOOLS;                // CHANGED
```

## 2. Rules every adapter keeps (the shared suite, `tests/adapter_contract.rs`)

| # | Rule | How the suite checks it |
|---|---|---|
| C1 | Pure: the same screen gives the same answers. | Each of `classify`, `is_ready`, and `is_selection_dialog` is called twice per screen, and the answers are compared. |
| C2 | Every `classify` answer keeps the `Classification` rules. | `answer.is_valid_for(screen)` |
| C3 | Never Starting or Exited. | Type-level: `DetectedStatus` has only Working, Waiting, and Idle. The suite has a comment and a `match` that is exhaustive over `DetectedStatus`. |
| C4 | No `idle` capability means never `Detected(Idle)`. | Over every screen. |
| C5 | No `readiness` capability means `is_ready` is always `false`. | Over every screen. |
| C6 | `classify == None` for a screen means `is_selection_dialog == false` for it. | Over every screen. |
| C7 | Every entry of `SESSION_TOOLS` has an `id()` that `ToolId::parse` accepts, and no two entries share an `id()` or a `command()`. The id and the command may differ (Antigravity: id `antigravity`, command `agy`). | Direct. |
| C8 | Never sends input, never reads files or the environment. | `tests/architecture.rs` (`input_is_sent_only_by_session_host_send`, `detection_reads_only_screens`), unchanged. |

The suite runs `check_contract(tool, screens)` against:

- `FakeDetection::new(SCRIPT)`, `FakeDetection::WITHOUT_DETECTION`,
  `FakeDetection::ready_on(&["ready"])`, and a `with_capabilities` variant, each over scripted
  screens;
- `ClaudeCode`, over every file in `tests/samples/claude_code/`;
- `Antigravity`, over every file in `tests/samples/antigravity/` and `tests/samples/claude_code/`.

## 3. Antigravity (`src/adapters/antigravity.rs`)

| Method | Answer |
|---|---|
| `id` / `command` | `antigravity` |
| `display_name` | `Antigravity` |
| `capabilities` | `{ readiness: true, idle: false }` |
| `classify` | `None` for every screen (FR-011, FR-012: the tracker shows Working `?`, never Waiting) |
| `is_selection_dialog` | `false` for every screen (FR-015) |
| `is_ready` | the ready cue below |

**Ready cue.** This is the only positive cue (research AG-07, assumption A-AG1).

1. Take the last `READY_ROWS = 8` rows of the screen that are not blank (`is_blank_row`).
2. For each row, trim spaces. If the row starts with `│` or `┃`, drop that one character. If it
   ends with `│` or `┃`, drop that one character. Trim spaces again.
3. The screen is ready when at least one of these rows is exactly `>` or starts with `> `.

Everything else is not ready. Examples:

| Screen (bottom rows) | `is_ready` |
|---|---|
| *(no rows, or only blank rows)* | `false` |
| `Sign in to continue` / `❯ 1. Sign in with Google` | `false` |
| `Loading workspace…` | `false` |
| `Do you trust the files in this folder?` / `❯ 1. Yes` | `false` |
| `│ >                                    │` | `true` |
| `│ > fix the failing test               │` | `true` |
| `>` | `true` |
| `a > b`, `>>`, `>foo`, `-> next` | `false` |
| A `> ` row above 8 later non-blank rows | `false` |

Every constant of the cue lives in this file. A change in the real tool is fixed here and in
`tests/samples/antigravity/` alone (FR-008, US5 scenario 3).

## 4. Recorded samples (`tests/samples/antigravity/`, `tests/antigravity_samples.rs`)

Each file uses the 005 sample format: header lines, a `---` line, then the rows. The header
fields are:

```text
antigravity-version: unverified (authored reproduction)
ready: yes|no
---
<rows>
```

The required set, each file a `.screen`, is checked for presence by name:

| File | `ready` | Content |
|---|---|---|
| `starting-blank` | no | an empty screen and a screen of blank rows |
| `starting-login` | no | a sign-in prompt with a numbered `❯` menu |
| `starting-first-run` | no | a welcome or first-run question with a numbered menu |
| `starting-trust` | no | a folder-trust question |
| `starting-loading` | no | a banner and a loading line, with no input row |
| `ready-empty` | yes | a bordered input box with `│ >  … │` as the last rows |
| `ready-extra-lines` | yes | a banner above the box and help or footer lines below it (still within the last 8 non-blank rows) |
| `ready-typed` | yes | the input box holding user text (`│ > fix the tests │`) |
| `unknown-shape` | no | text of no known layout, including `a > b` and `>>` mid-line |
| `permission-like` | no | a permission-style question with options (SC-005 replay input) |

For every file, `tests/antigravity_samples.rs` asserts:

- `is_ready == (ready == "yes")`;
- `classify == None`;
- `is_selection_dialog == false`;
- the file has both header fields, and no unknown file sits in the directory.

## 5. Use

- `App::observe` stores `classify`, `is_selection_dialog`, and `is_ready` (as `Observation.ready`)
  whenever the screen hash changes. It then maps them to `Observed` as described in
  [data-model.md](../data-model.md) §4.
- `App::due_prompts` reads `capabilities().idle` through `status::delivery_status`.
- No other production code reads `capabilities` or `is_ready`.
