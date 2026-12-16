# Data Model: Help Overlay

**Feature**: `017-help-overlay` | **Spec**: [spec.md](./spec.md) | **Research**: [research.md](./research.md)

Everything here is in memory only. Nothing is saved: the saved-state format stays at version 11
and `StoredSettings` does not change (FR-014, spec A-7).

## Unchanged entities this feature reads

| Entity | Where | Used for |
|---|---|---|
| `Action` (15 variants, `Action::ALL`) | `src/ui/keys.rs` | the entries; `row_name()` is the entry name; `label()` gives `Help` for the hint pair |
| `Keys` | `src/ui/keys.rs` | `describe()` writes one key or two joined by `" / "` |
| `KeyBindings` (in `Settings.key_bindings`) | `src/ui/keys.rs` | the keys in force (`keys_of`, `first_key`) |
| `Key::from_event` | `src/ui/keys.rs` | matching a press against the Help keys (016 normalization) |
| `App.selected`, `Project.folded`, `App.offset` | `src/ui/mod.rs`, `src/projects` | the list state that the overlay must not touch (FR-006) |
| `App.notices` | `src/ui/mod.rs` | the notice rows above the summary; the existing dismissal rule applies |

## New: `HelpGroup` (fixed table)

`src/ui/help_screen.rs`

| Field | Type | Notes |
|---|---|---|
| `heading` | `&'static str` | `List`, `Project header`, `Session`, `Attached session` |
| `actions` | `&'static [Action]` | in the FR-002 order |

`HELP_GROUPS: [HelpGroup; 4]`:

| Heading | Actions, in order |
|---|---|
| List | `SelectUp`, `SelectDown`, `AddProject`, `NextWaiting`, `Settings`, `Help`, `Quit` |
| Project header | `Fold`, `Rename`, `NewSession`, `QuickPrompt` |
| Session | `Attach`, `Stop`, `Remove` |
| Attached session | `Detach` |

**Validation (unit test)**: the four groups together hold each of `Action::ALL` exactly once
(15 entries, FR-002).

## New: `HelpEntry` (derived, not stored)

One action as drawn: built at draw time from the table, never kept.

| Field | Source |
|---|---|
| keys text | `bindings.keys_of(action).describe()` — bindings in force at draw time (FR-004) |
| name | `action.row_name()` (FR-003) |
| description | `description(action)` — fixed text below |

`description(action) -> &'static str`:

| Action | Description |
|---|---|
| SelectUp | Select the row above |
| SelectDown | Select the row below |
| AddProject | Add a project from a directory |
| NextWaiting | Select the next session that is waiting for you |
| Settings | Open Settings |
| Help | Show or hide this help |
| Quit | Quit the manager; sessions keep running |
| Fold | Fold or unfold the selected project |
| Rename | Rename the selected project |
| NewSession | Start a session in the selected project (or its project, from a session row) |
| QuickPrompt | Start a session with a prompt, or send a prompt to the selected session |
| Attach | Attach to the selected session |
| Stop | Stop the selected session (asks first) |
| Remove | Delete the selected session, or remove an empty project (asks first) |
| Detach | Leave the attached session and return to the list |

`MACOS_NOTE: &str` = `On macOS, some modifier keys (for example Option as Alt) need terminal
configuration before they reach oxherd.` (FR-005; no `cfg`, the same on every platform).

## New: content lines (derived)

`help_lines(bindings: &KeyBindings, width: usize) -> Vec<String>` — the whole scrollable content
for an inner width, as plain lines. Layout rules: [contracts/help-overlay.md](./contracts/help-overlay.md) §3.

**Invariants (unit and property tests)**:

- No line is wider than `width` (display cells).
- No text is lost: for every width from 1 to 120, the words of each heading, each key text, each
  name, each description, and the note appear in order in the lines (FR-003, FR-008).
- With defaults at width 78 the result is exactly the 30 lines of the contract.
- The function reads only `bindings` and `width` (no platform input, SC-006).

## New: `HelpView` (the overlay's state)

`src/ui/help_screen.rs`; held in `Mode::Help(HelpView)`.

| Field | Type | Meaning |
|---|---|---|
| `top` | `usize` | index of the content line on the first visible row |
| `page` | `usize` | visible content rows at the last draw |
| `last` | `usize` | largest scroll position at the last draw: `lines.saturating_sub(page)` |

- `HelpView::new()` → all zero (FR-010: each open starts at the top; nothing is remembered from
  an earlier open, because closing drops the view).
- `fit(&mut self, page, lines)` — called by every draw: stores `page` and `last`, then
  `top = top.min(last)` (resize rule, FR-010).
- `key(&mut self, press: &KeyEvent, bindings: &KeyBindings) -> HelpKey` — see below.

**Derives**: `Debug, Clone, PartialEq, Eq` (as the other `Mode` payloads, so `Mode` keeps
`PartialEq` for the existing `assert_eq!(app.mode, …)` tests).

### State transitions

```text
Mode::Browse ──(press of a Help key)──────────────▶ Mode::Help(HelpView::new())
Mode::Help   ──(press of a Help key | plain Esc)──▶ Mode::Browse
Mode::Help   ──(Up/Down/PageUp/PageDown/Home/End)─▶ Mode::Help (top changed or not)
Mode::Help   ──(any other press, mouse, paste)────▶ Mode::Help (unchanged)
Mode::Help   ──(Ctrl+C)───────────────────────────▶ quit (should_quit = true), as from Browse
any other mode ──(Help key)───────────────────────▶ unchanged behavior (FR-001)
```

Scroll arithmetic (all clamped to `0..=last`): `Up` → `top − 1`; `Down` → `top + 1`;
`PageUp` → `top − page`; `PageDown` → `top + page`; `Home` → `0`; `End` → `last`.

## New: `HelpKey` (outcome of one press)

| Variant | When | What `App` does |
|---|---|---|
| `Close` | a Help key (checked first), or plain `Esc` | `self.mode = Mode::Browse` |
| `Nothing` | a scroll key (the view already moved, or was at the end), or any other press | nothing |

`App` calls `dismiss_notices()` before routing the press (existing rule, FR-007).

## Changed: `Mode`

`src/ui/mod.rs` — new variant `Help(HelpView)`: "The help overlay is open above the list." Every
exhaustive `match` on `Mode` gains the arm (`render.rs`: `input_lines`, `input_height`, the
input-area draw, `summary_state`). Non-exhaustive checks (`mode == Mode::Browse`,
`matches!(…, Settings | FinalOutput)`) are unchanged and give the overlay the "not Browse" rules
by construction (research HO-01, HO-10, HO-13).

## Changed: `SummaryState`

`src/ui/keys.rs` — new variant `Help`: "The help overlay is open." `summary_for(Help, _)` =
`↑↓ Scroll  <first Help key>/Esc Close`. The six browse states gain the `P(Help)` prefix
([contracts/main-screen-keys.md](./contracts/main-screen-keys.md) §2).
