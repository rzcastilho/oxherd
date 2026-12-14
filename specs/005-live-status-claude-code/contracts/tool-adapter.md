# Contract: Tool adapters, Claude Code classification, recorded samples

Covers: FR-007, FR-008, FR-010, FR-012, FR-014, FR-015 (question row), FR-016 (sanitized input),
US3, US4-3/4, SC-002, SC-004. Research: L-05, L-06, L-07, L-08, L-15.

## Trait (`src/adapters/mod.rs`)

```rust
pub trait AgentTool: Debug {
    fn id(&self) -> &'static str;            // 003, unchanged
    fn display_name(&self) -> &'static str;  // 003, unchanged
    fn command(&self) -> &'static str;       // 003, unchanged (launch)
    /// Classification of one sanitized visible screen. `None`: this tool has no detection.
    fn classify(&self, screen: &ScreenText) -> Option<Classification>;
}
```

Rules every implementation keeps:

- Pure: no I/O, no clock, no state between calls. Same screen ⇒ same answer.
- Input is already sanitized (no control or escape characters) and visible-screen only.
- Never returns Starting or Exited (Starting is a lifecycle state; Exited comes from liveness).
- `Undecidable` always carries `Confidence::Low`; a `Detected` verdict carries `Confident`.
- `question` is `Some(row)` only with `Detected(Waiting)`.
- Never reads files, environment, or the tool's configuration; never sends input (FR-007).

`ToolId::adapter(self) -> &'static dyn AgentTool` is the only mapping from a session's tool to its
adapter. `App` reaches it through the injected `Services.adapter: fn(ToolId) -> &'static dyn
AgentTool`: production sets `ToolId::adapter`; the UI test services set a lookup returning a
`static` `ScriptedTool`, the default adapter of every UI unit test. No production code outside
`src/adapters/` and `src/sessions/mod.rs` names `ClaudeCode` or `Antigravity` (architecture test
`adapters_named_only_where_allowed`; test modules and message text are not fenced).

| Adapter | `classify` |
|---|---|
| `ClaudeCode` | Cues below |
| `Antigravity` | `None` (no detection in this slice) |
| `ScriptedTool` (tests) | Looks the screen's first row up in a map `text → Option<Classification>`; unknown ⇒ `Undecidable`. `ScriptedTool::WITHOUT_DETECTION` answers `None` for every screen |

## Claude Code classification

Terms (all on sanitized rows; "non-empty" excludes rows made only of spaces and box-drawing
characters U+2500–U+257F):

- **Bottom zone**: the last 14 non-empty rows of the screen.
- **Inner text** of a row: the row with one leading `│` and one trailing `│` (and the spaces next
  to them) removed, then trimmed.
- **Frame row**: a row made only of box-drawing characters and spaces with at least 10 box-drawing
  characters.

### Cues

| Cue | Matches when |
|---|---|
| Activity | Some bottom-zone row contains `esc to interrupt` (ASCII case-insensitive), **or** its inner text starts with a spinner glyph (`·` U+00B7, `✢` U+2722, `✳` U+2733, `✶` U+2736, `✻` U+273B, `✽` U+273D, `*`), one space, then a run of non-space characters ending with `…` U+2026 |
| Dialog | Some bottom-zone run of ≥ 2 consecutive rows whose inner text matches `[❯ ]?<n>. <text>` with `n` = 1, 2, 3, … in order, exactly one row of the run starting with `❯` U+276F; **and** a question row: among the up to 4 non-empty rows directly above the run's first row, the nearest one whose inner text ends with `?` |
| Ready frame | Some row among the last 8 non-empty rows whose inner text is `>` or `❯`, optionally followed by one space and nothing else or by text starting with `Try "`; the nearest non-blank row above it and the nearest non-blank row below it are frame rows (or box top/bottom borders `╭…╮` / `╰…╯`) |

### Verdict table

| Activity | Dialog | Ready frame | Verdict | Confidence | `question` |
|---|---|---|---|---|---|
| no | no | no | Undecidable | Low | — |
| yes | no | any | Working | Confident | — |
| no | yes | no | Waiting | Confident | the question row index |
| no | no | yes | Idle | Confident | — |
| yes | yes | any | Undecidable | Low | — |
| no | yes | yes | Undecidable | Low | — |

Consequences fixed by this table (tested by samples):

- Login, theme, and onboarding pickers (`Select login method:`) have no `?` question row ⇒
  Undecidable ⇒ a Starting session stays Starting (US4-4).
- The folder-trust question (`Do you trust the files in this folder?` + numbered options) ⇒
  Waiting, also at startup (US4-3).
- An activity indicator and a permission question at once ⇒ Undecidable (US3-3).
- A blank or cleared screen ⇒ Undecidable (edge case).

## Recorded samples (`tests/samples/claude_code/`)

File format (research L-07):

```text
claude-code-version: <free text>
expect: working | waiting | idle | undecidable
confidence: confident | low
question: <exact trimmed question row>      # only and always with expect: waiting
---
<screen rows, one per line>
```

`.screen` bodies are plain text. `.raw` bodies decode `\x1b`, `\x07`, `\r`, `\t`, `\\` (and
`\xHH` for any byte) before use; the loader feeds them through the sanitizer first.

Required set (one file each; `.raw` twins marked †):

| File | expect | Purpose |
|---|---|---|
| `starting-blank` | undecidable | Empty screen at launch |
| `starting-welcome-loading` | undecidable | Welcome box, no input frame yet |
| `starting-login` | undecidable | `Select login method:` picker |
| `starting-trust` | waiting | Folder-trust question (US4-3) |
| `working-thinking` † | working | Spinner line with `esc to interrupt` above the input frame |
| `working-tool` | working | Tool call running, spinner without the interrupt hint |
| `working-with-input` | working | Activity plus empty ready frame |
| `waiting-permission-bash` † | waiting | `Do you want to proceed?` with 3 options |
| `waiting-permission-edit` | waiting | `Do you want to make this edit to src/lib.rs?` |
| `waiting-question` | waiting | Ask-user question with 4 options |
| `waiting-choice-plan` | waiting | Plan approval choice |
| `idle-empty` † | idle | Empty input frame and shortcuts footer |
| `idle-placeholder` | idle | Input frame with `Try "…"` placeholder |
| `idle-transcript-old-dialog` | idle | An old numbered list and `?` far above the bottom zone |
| `unrecognized-updated-layout` | undecidable | Same content with a changed frame and prompt glyph |
| `conflicting-activity-and-dialog` | undecidable | Spinner and permission question together |
| `blank-redraw` | undecidable | Cleared screen during redraw |
| `escapes-everywhere` † | idle | Idle screen wrapped in colors, cursor moves, a clear, OSC title, BEL |

Content rules: no personal data, credentials, real prompts, or real repository paths; prompts and
file names are invented (`src/lib.rs`, `cargo test`).

Test (`tests/detection_samples.rs`): for every file, parse the header (fail naming the file and
the missing field), decode and sanitize the body, run `ClaudeCode.classify`, and assert verdict,
confidence, and question text. A final assertion requires every `expect` value and each file of
the table above to be present, and that no `undecidable` sample classifies as Waiting or Idle
(SC-002).
