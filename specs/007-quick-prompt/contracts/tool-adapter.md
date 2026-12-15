# Contract: Tool Adapter — Selection Dialog Query

**Feature**: `007-quick-prompt` | Extends [005 tool-adapter](../../005-live-status-claude-code/contracts/tool-adapter.md).
Research: Q-05.

## 1. Trait change

```rust
pub trait AgentTool: Debug {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn command(&self) -> &'static str;
    fn classify(&self, screen: &ScreenText) -> Option<Classification>;
    /// Whether `screen` asks the user to pick one of several options rather than to type text.
    /// Pure: reads only `screen`, never sends input, never reads files or the environment.
    fn is_selection_dialog(&self, screen: &ScreenText) -> bool;
}
```

## 2. Answers per adapter

| Adapter | `is_selection_dialog(screen)` |
|---|---|
| Claude Code | `true` exactly when `classify(screen)` is `Detected(Waiting)` with `Confident` confidence. That is the 005 numbered-choice cue: in the bottom zone, at least two consecutive options numbered from 1 with exactly one `❯`, a question row ending in `?` above them, and no activity cue. |
| Antigravity (no detection) | always `false` |
| `FakeDetection` | `true` when the screen's first row is in its `selections` list (`with_selections`); `WITHOUT_DETECTION` is always `false` |

## 3. Recorded-sample expectations (`tests/detection_samples.rs`)

There is no sample-header change. For every Claude Code sample in `tests/samples/claude_code/`,
`is_selection_dialog == (expect == "waiting")`.

| Samples | Answer |
|---|---|
| `waiting-permission-bash` (`.screen`, `.raw`), `waiting-permission-edit`, `waiting-question`, `waiting-choice-plan`, `starting-trust` | `true` |
| `idle-*`, `working-*`, `starting-blank`, `starting-login`, `starting-welcome-loading`, `blank-redraw`, `unrecognized-updated-layout`, `conflicting-activity-and-dialog`, `escapes-everywhere` | `false` |

## 4. Use

- `App::observe` stores the answer in `Observation.selection` whenever it classifies a new screen
  hash. It sets it to `false` when the session has no captured screen.
- The Quick prompt panel shows the warning while `observations[target].selection` is `true`.
- No other code reads it. It never changes a status and never blocks a send.
