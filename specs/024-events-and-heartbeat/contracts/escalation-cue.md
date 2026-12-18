# Contract: Escalation Cue (`NEED:`)

How the main session asks for the developer. Decisions EH-13 to EH-15, EH-19.

## 1. Adapter method

```rust
/// The last non-empty line of the agent's last reply on `screen`, without reply markers,
/// or `None` when the tool cannot tell. Pure: no I/O, no clock, no state.
fn last_reply_line<'a>(&self, screen: &'a ScreenText) -> Option<&'a str> { None }
```

| Adapter | Behaviour |
|---------|-----------|
| Claude Code | Find the prompt row (same rule as the ready frame). Walk upward past its frame row and blank rows (`is_blank_row`). Skip turn-summary rows (spinner glyph, space, text containing ` · `). The first remaining row, with one leading `●` and one `│` border stripped and leading blanks trimmed, is the line. No prompt frame → `None`. |
| Antigravity | `None` (C-11). |
| `FakeDetection` | `None`, or the row set with `with_reply(..)`. |

## 2. Rule

- Cue present ⇔ Main's tool returns `Some(line)` and `line.trim_start().starts_with("NEED:")`
  (case-sensitive).
- Applied only to Main, only when the observed verdict is a confident Idle: the value fed to
  `status::step` becomes Waiting. `HOLD` agreement applies as for any verdict.
- A `NEED:` that is not the last non-empty reply line does not count. Unknown output gives no
  cue and keeps resolving to Working.
- Independent of `main_events` and `heartbeat_minutes`. Produces no event, no activity entry.

## 3. Main row and bell

| Situation | Main row | Bell |
|-----------|----------|------|
| Working → Idle with `NEED:` last line | Waiting | rings once (bell rules) |
| same, developer attached via manager | Waiting | quiet (attached rule) |
| same, bell off | Waiting | none |
| same, inside the bell interval after another ring | Waiting | absorbed |
| cue already present at launch (baseline) | Waiting | none |
| cue shown, developer answers → Working | Working | none |
| Idle with a last line not starting `NEED:` | Idle | none (as today) |
| Antigravity, reply ends `NEED:` | tool's own verdict | as today |

The bell's attached tracking uses `Ringer::Main` set by `perform_main`. Help overlay: `MAIN_NOTE`
gains "Main shows Waiting when the main session ends a reply with a NEED: line to ask for you."

## 4. Recorded samples (`tests/samples/claude_code/`)

New header key `last-reply:` (value is the expected line; `none` means `None`). Existing idle
samples gain the key; non-idle samples may omit it.

| File | `expect` | `last-reply` |
|------|----------|--------------|
| `idle-need-cue.screen` | idle | `NEED: approve the migration?` |
| `idle-need-not-last.screen` | idle | `Done. The plan is in PLAN.md.` (a `NEED:` row is above it) |
| `idle-need-indented.screen` | idle | `NEED: pick a branch name` (reply row indented under `●`) |
| `idle-need-with-summary.screen` | idle | `NEED: confirm the deploy?` (a `✻ Worked for 2m · done` row sits between the reply and the frame) |
