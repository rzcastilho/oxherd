# Research: Remappable Key Bindings

**Feature**: `specs/016-key-bindings/spec.md` | **Date**: 2026-12-16

The Technical Context of [plan.md](./plan.md) had no `NEEDS CLARIFICATION` left after the spec's
14 clarifications. This file records what the code already does, and each design decision with
its rationale and the alternatives that were rejected. Decision ids `KB-01` … `KB-20` are cited by
the plan, the data model, and the contracts.

## What already holds today

Read from the code on branch `feature/016-key-bindings` (commit `f86f198`).

| Fact | Where | Consequence for this feature |
|---|---|---|
| `KeyBindings` is a `Vec<(KeyChord, Action)>` built by `Default`; `action_for` compares code and modifiers exactly; `X` and `S` have a plain and a `SHIFT` entry. | `src/ui/keys.rs` | The table becomes data (one entry per action), and matching goes through one normalization (KB-03). |
| `Action` has 13 variants (no Help, no Detach); `Remove` is the "Delete" row. | `src/ui/keys.rs` | Two variants are added; row names come from a new `row_name` (KB-02). |
| `summary_for` writes `↑↓ Select` literally and `X Delete` literally on session rows; `FinalOutput`/`OutputGone` use `DETACH_LABEL`. | `src/ui/keys.rs` | These literals become reads of the binding set (KB-12). |
| `is_detach` accepts `Ctrl+]` and `Ctrl+5` only; `DETACH_LABEL = "Ctrl+]"` is a constant. | `src/ui/keys.rs` | Both become functions of the binding set (KB-03, KB-10). |
| `HOST_CONFIG` is a `const` argv chain that binds `C-]` in every table, clears them, and re-binds `C-]` in `root`. It is applied on **every create and every attach**. | `src/session_host/config.rs`, `src/session_host/mod.rs` (`create_args`, `attach`) | A new Detach key reaches existing sessions at the next attach by passing the key into the chain (KB-09). No session restart is needed (FR-011). |
| `hint_text(session, project)` writes `Ctrl+] Detach  <session> · <project>` from `DETACH_LABEL`. | `src/session_host/config.rs` | Gains the detach label as a parameter (KB-10). |
| `Settings` is `Copy` and is carried unchanged by every write. | `src/settings.rs` | The binding set must be `Copy` too, or every `*settings` copy in the code breaks (KB-05). |
| `CURRENT_VERSION = 10`; version 9 inserts `mouse_enabled`; versions 3 to 8 insert every new setting default through `insert_new_setting_defaults`. | `src/store/mod.rs` | Version 11 follows the same shape (KB-14). |
| `SettingsView::key` handles Up/`k`, Down/`j`, Enter/Space, Esc; it ignores any key with modifiers; `error` is cleared by the next key. | `src/ui/settings_screen.rs` | The key-bindings section is a sub-view inside `SettingsView`, with its own keys and message (KB-06). |
| `handle_key` checks `is_force_quit` first and does nothing with `Ctrl+C` in `Mode::Settings`. | `src/ui/mod.rs` | During a capture `Ctrl+C` must reach the section instead (KB-08). |
| `handle_mouse` returns at once outside `Mode::Browse`; paste does nothing in `Mode::Settings`; `Resize` only clears the click pair. | `src/ui/mod.rs` | Mouse, paste, and resize never touch a capture (FR-015, clarification "mouse"). |
| `next_wake` returns `None` when nothing is live, so the loop blocks on input. | `src/ui/mod.rs` | A capture deadline must wake the loop (KB-07). |
| `commit_settings` saves first and applies only when the write committed. | `src/ui/mod.rs` | Bindings go through it unchanged (FR-013). |
| crossterm's legacy parser maps byte `0x1C`…`0x1F` to `Ctrl+4`…`Ctrl+7`, `0x00` to `Ctrl+Space`, `0x08` to `Ctrl+h`, `\r` to Enter, `\t` to Tab, `0x7F` to Backspace, `ESC x` to `Alt+x`. Its `Display` for `KeyCode` writes `Page Up`, `Back Tab`, and on macOS `Return`/`Delete`. | crossterm 0.29 (via ratatui 0.30) | The key writer is our own (KB-04); the legacy aliases are folded (KB-03). |
| `tests/architecture.rs` fixes the crate set and keeps the word `"tmux"` under `src/session_host/`. | `tests/architecture.rs` | No new crate; the tmux key name is written only in `src/session_host/config.rs` (KB-09). |

## Decisions

### KB-01 — Keep the model in `src/ui/keys.rs`; one new screen module

- **Decision**: The key identity, the key writer and parser, `Action` (now 15 variants), and the
  binding set stay in `src/ui/keys.rs`. The key-bindings section (selection, capture, refusals)
  is a new `src/ui/bindings_screen.rs`, a peer of `settings_screen.rs` and `mouse.rs`.
- **Rationale**: `keys.rs` already owns the bindings, `KeyChord`, and every summary; `settings.rs`
  and `session_host/config.rs` already import `crate::ui::keys`. The section's state machine is
  pure and table-testable, and `src/ui/mod.rs` is already 22,000 lines.
- **Alternatives rejected**: a new crate-root `src/keymap.rs` (moves code without a gain and
  splits one concept across two files); putting the capture logic into `settings_screen.rs` (mixes
  two screens in one 800-line file).

### KB-02 — `Action` gains `Help` and `Detach`; one ordered table of 15

- **Decision**: `Action::ALL: [Action; 15]` in row order (Move up, Move down, Fold, Add project,
  Rename, New session, Quick prompt, Attach, Jump to next Waiting, Stop, Delete, Settings, Help,
  Quit, Detach). Each action has `row_name()` (the FR-001 name), `stored_id()` (the saved key), and
  `is_main_list()` (false only for Detach). The hint-line labels (`label()`) stay as today, so
  "Remove"/"Delete" and "Next waiting" do not change (FR-010).
- **Rationale**: one index serves the screen rows, the saved field, and the array of the set.
- **Alternatives rejected**: a separate `BindableAction` enum mapped to `Action` (two enums to keep
  in step); treating Detach outside the set (the spec makes it the fifteenth row and saves it with
  the others).

### KB-03 — One normalization of key presses (`Key::from_event`)

- **Decision**: every key press goes through one function that returns `Option<Key>`; `None` means
  "no key" (ignored). Rules, in order:
  1. Only `KeyEventKind::Press`. Any modifier other than Ctrl, Alt, Shift (Super, Hyper, Meta)
     → `None`.
  2. `BackTab` → `Tab` + Shift.
  3. Legacy control forms: `Ctrl+m` → Enter, `Ctrl+i` → Tab, `Ctrl+h` → Backspace, `Ctrl+[` →
     Esc (Ctrl dropped, other modifiers kept). `Ctrl+4`/`5`/`6`/`7` → `Ctrl+\`/`]`/`^`/`_`.
  4. `Ctrl+<letter>`: letter lower-cased, Shift dropped.
  5. Character keys (Space included): Shift dropped; a lower-case ASCII letter that arrives with
     Shift (and without Ctrl) is upper-cased first (kitty-protocol terminals report `a`+Shift).
     `Char(' ')` is written `Space`.
  6. Keys outside the naming vocabulary (`F13`+, `Modifier(_)`, `CapsLock`, `NumLock`,
     `ScrollLock`, `PrintScreen`, `Pause`, `Menu`, `KeypadBegin`, `Media(_)`, `Null`) → `None`.
- **Rationale**: FR-017 asks for one identity rule in capture, conflict check, main-list matching,
  and Detach. Rule 3's extension to `Ctrl+4`, `6`, `7` is needed because the spec's own example
  Detach key, `Ctrl+\`, arrives from a legacy terminal as byte `0x1C`, which crossterm reports as
  `Ctrl+4`; without the fold the capture would show and save `Ctrl+4`, and a later legacy press
  would match while a kitty press (`Ctrl+\`) would not. On xterm-style terminals `Ctrl+4` and
  `Ctrl+\` are the same byte, so they are one key to the user.
- **Defaults stay identical** (SC-008): `X`/`S` with or without Shift still match; `Ctrl+S`,
  `Alt+a`, `Shift+Up`, and `Ctrl+Enter` still match nothing; `Ctrl+]`/`Ctrl+5` is still Detach.
- **Alternatives rejected**: matching both encodings per entry as today (`shifted` entries) — does
  not scale to user-chosen keys and is exactly what FR-017 replaces; folding only `Ctrl+5` as the
  spec text lists (leaves `Ctrl+\` broken on legacy terminals).

### KB-04 — Our own key writer and a strict parser (`Key::describe`, `Key::parse`)

- **Decision**: `describe` writes the clarification's names: the character itself; `Enter`, `Tab`,
  `Space`, `Backspace`, `Del`, `Esc`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`,
  `PageDown`, `Insert`, `F1`…`F12`; modifier prefixes in the order `Ctrl+`, `Alt+`, `Shift+`, with
  no `Shift+` before a character key. `parse` accepts exactly the texts `describe` produces for a
  normalized key (round-trip `parse(describe(k)) == Some(k)` and `describe(parse(t)?) == t`).
- **Rationale**: crossterm's `Display` differs by platform and writes `Page Up`; the screen, the
  messages, and the saved file must say the same thing on Linux and macOS (FR-017). A strict
  parser makes a hand-edited `"Ctrl+A"` or `"Shift+X"` a damaged file instead of a silently
  different key (FR-014).
- **Alternatives rejected**: storing crossterm's serde form (crossterm's `serde` feature is not
  enabled and would be a dependency change); a lenient parser (two texts for one key, and a
  conflict check that depends on spelling).

### KB-05 — The binding set is a fixed array and stays `Copy`

- **Decision**: `KeyBindings { keys: [Keys; 15] }`, where `Keys { first: Key, second:
  Option<Key> }` and `Key { code: KeyCode, modifiers: KeyModifiers }` (the existing `KeyChord`,
  renamed in place). `Settings` gains `pub key_bindings: KeyBindings`. `App.bindings` is removed;
  every reader uses `app.settings.key_bindings`.
- **Rationale**: `Settings` is `Copy` and copied in many places (`let mut next = *settings`); a
  `Vec` would break that across the code. Two slots cover the defaults (Up/`k`, Down/`j`) and
  a remap holds one (FR-002). One source of truth means `apply_settings` puts a new binding in
  force with no extra step, and the hint line redraws at once (FR-010).
- **Alternatives rejected**: `Vec<(KeyChord, Action)>` inside `Settings` (drops `Copy`, large
  churn); keeping `App.bindings` as a copy synced in `apply_settings` (two places that can drift).

### KB-06 — The section is a sub-view of Settings

- **Decision**: `SettingsItem::KeyBindings` is the seventh item, last, with an empty value.
  `SettingsView` gains `bindings: Option<BindingsView>`; Enter/Space on the item opens it; while it
  is open, `SettingsView::key` routes every key to it. `BindingsView { selected: BindingsRow,
  capture: Option<Capture>, message: Option<String> }`; `BindingsRow` is `Action(Action)` or
  `Reset`. Esc closes it and leaves `selected = KeyBindings` (FR-001).
- **Rationale**: no new `Mode`, so every rule that already holds in `Mode::Settings` holds in the
  section by construction: mouse inert, paste ignored, `Ctrl+C` does not quit, notices dismissed
  on each key, ticks and bell keep running (FR-016).
- **Alternatives rejected**: a new `Mode::KeyBindings` (every `matches!(…, Mode::Settings(_))` in
  `wants_mouse`, `handle_key`, `render` would need a second arm).

### KB-07 — Capture timeout reads the injected timer and wakes the loop

- **Decision**: `Capture { action, deadline }` with `deadline = timer.now() + CAPTURE_LIMIT`
  (`CAPTURE_LIMIT = 5 s`, a constant). `App::next_wake` takes the earlier of its current answer
  and the time left to the deadline, so a blocked loop wakes. `App::tick` checks the deadline
  before its live-work early return; an expired capture ends with the timeout message (M-KB-TIMEOUT)
  and no change. Ignored events (modifier alone, unnamed key, mouse, paste, resize, release,
  repeat) leave the deadline as it is.
- **Rationale**: FR-006 and Constitution II: `FakeTimer` decides the edge exactly (at 5 s the
  capture is still open only if `now < deadline`; at `deadline` it times out). The run loop already
  passes `next_wake` to `events.next(timeout)`.
- **Alternatives rejected**: a sleep or a thread (non-deterministic); checking the deadline only on
  the next key (a terminal that swallows the key never sends one, which is the case the timeout
  exists for).

### KB-08 — Capture outcome table

The pressed key `k` (after KB-03) for capture of action `a`, first match wins:

| # | Condition | Outcome | Message |
|---|---|---|---|
| 1 | `from_event` is `None` | ignored, capture continues | none |
| 2 | `k` is Esc | cancel | none |
| 3 | `k` is `Ctrl+c` | refused, capture ends, manager does not quit | M-KB-RESERVED |
| 4 | `a` is Detach and `k` is not in the Detach set (KB-11) | refused | M-KB-DETACH |
| 5 | `k` is one of `a`'s own keys | accepted, no change, no save | none |
| 6 | `a` is main-list and another main-list action holds `k` | refused | M-KB-CONFLICT |
| 7 | otherwise | `a` gets exactly `[k]`; saved through `commit_settings` | none, or M-KB-SAVE on failure |

- **Rationale**: the order follows FR-003 to FR-005: cancel and reserved keys before validation,
  "the key it already has" before the conflict check.
- **Row 5 interpretation**: for Move up (`Up / k`), pressing `k` keeps both keys. FR-003 ("pressing
  the key an action already has MUST be accepted with no change") is read before FR-002's
  replacement rule, because "no change" is the conservative reading and SC-004's reset hint line
  depends on it. Rejected: replacing `Up / k` with `k` alone (changes a binding on a press the
  spec calls a no-op).

### KB-09 — The tmux side of Detach lives in `src/session_host/config.rs`

- **Decision**: `HOST_CONFIG` becomes `host_config(detach: Key) -> Vec<String>`: the same chain
  with `C-]` replaced by `tmux_key_name(detach)`. `CreateRequest` gains `detach: Key`;
  `SessionGateway::attach` gains a `detach: Key` parameter. Both callers pass
  `app.settings.key_bindings.detach()`. `tmux_key_name` maps every key of the Detach set
  (KB-11) to a tmux key string: `C-` for Ctrl, `M-` for Alt, `S-` for Shift on function keys,
  `C-Space`/`M-Space` for Space, the character itself otherwise; the result passes through the
  existing `escape_arg` (so `M-;` becomes `M-\;`).
- **Rationale**: the chain is already applied on every attach, and its `bind-key -T root` is
  global (`-g` server state), so the next attach to any session, existing ones included, has the
  new key and the old key unbound (FR-011) with no restart. Only `session_host` names tmux
  (Constitution III, `tests/architecture.rs`).
- **Alternatives rejected**: a separate `rebind` call when the setting changes (touches the host
  while the user is in Settings, against FR-016, and a failure there would leave the host and the
  saved state disagreeing); putting the tmux name in `keys.rs` (breaks the architecture rule).

### KB-10 — Every visible key text reads the binding set

- **Decision**: these texts take the binding set (or the key they name) as a parameter:
  `summary_for` (all browse states, `FinalOutput`, `OutputGone`), `limit_line` (Settings key),
  `Notice::no_tool` (New session), `Notice::session_exited` (already), `Notice::session_ended`,
  `Notice::delete_failed`, `Notice::workspace_auto_remains` (Delete key), the two final-output
  messages in `render_final_output` (Delete and Detach), the new-session hint in `render.rs`
  (already), and `hint_text` (Detach label). `DETACH_LABEL` and `is_detach` are removed.
- **Rationale**: SC-009; the list is the clarification's list plus the grep of `src/` for texts
  naming a remappable key.
- **Alternatives rejected**: a global "current bindings" (hidden state, untestable in parallel
  tests).

### KB-11 — The Detach set

- **Decision**: after KB-03, a key may be Detach when it is one of:
  1. `Ctrl+<x>` with or without Alt, where `x` is a letter `a`–`z` other than those folded to named
     keys (`h`, `i`, `m`), or `Space`, `\`, `]`, `^`, `_`; and the key is not `Ctrl+c` exactly
     (reserved, M-KB-RESERVED wins by KB-08 order). `Alt+Ctrl+c` is allowed.
  2. `Alt+<c>` (no Ctrl) where `c` is a printable ASCII character other than `[` and `O`, or
     `Space`.
  3. `F1`…`F12` with any of Ctrl, Alt, Shift, or none.

  Everything else is refused with M-KB-DETACH: character keys with or without Shift, the named
  keys (Enter, Tab, Space, Backspace, Del, Esc, arrows, Home, End, PageUp, PageDown, Insert) with
  **any** modifiers, `Ctrl` with a character that has no legacy control code (`Ctrl+1`, `Ctrl+;`),
  `Alt+[`, `Alt+O`, and non-ASCII characters.
- **Rationale**: the spec allows "a key with Ctrl or Alt held, or a function key, **that the
  session host can bind**" and asks the plan to confirm the set (A-6). The private host runs
  without `extended-keys`, so tmux sees only legacy bytes:
  - `Ctrl+<x>` reaches tmux as one control byte only for the letters and `@ \ ] ^ _`; `Ctrl+1` or
    `Ctrl+;` arrives as a plain character or not at all, so a binding would never fire.
  - `Ctrl+Enter`, `Ctrl+Tab`, `Ctrl+Backspace`, `Alt+Backspace`, and modified arrows are either
    indistinguishable from the plain key in legacy encoding or are keys agents use for editing
    (word movement, Alt+Enter newline).
  - `ESC [` and `ESC O` start escape sequences, so `Alt+[` and `Alt+O` are ambiguous for both
    crossterm and tmux.
  - Function keys reach tmux as xterm sequences it decodes with modifiers.

  Confirmation is automated (Constitution I): a unit test maps every key of the set to a tmux
  name; an integration test binds each name on a throwaway private tmux server and reads it back
  with `list-keys -T root`; the e2e test sends `Ctrl+\`, `Alt+d`, and `F5` through a real pane and
  sees the client detach. If a key of the set fails the integration test, the implementer removes
  that key class from the set (refused with M-KB-DETACH) — the set may only shrink.
- **Alternatives rejected**: allowing Ctrl/Alt with named keys as the clarification's first
  sentence could be read (keys the host cannot reliably bind, or keys the agent needs);
  `F1`…`F12` without modifiers only (needlessly narrow; tmux decodes the modified forms).

### KB-12 — Hint line rules

- **Decision**: `pair(action)` writes `<first key> <label>`. The Select pair is `↑↓ Select` while
  Move up is exactly `Up / k` and Move down exactly `Down / j`; otherwise `<first of Move up>/<first
  of Move down> Select`. `X Delete` on session rows becomes `<Delete key> Delete`.
  `FinalOutput` is `<Detach> Back`; `OutputGone` is `<Delete> Delete  <Detach> Back  Esc Back`.
  Help is never written (spec A-5).
- **Rationale**: clarification "Move up and Move down" and FR-010; with defaults every summary
  equals today's text, which the existing exact-text tests keep proving (SC-004, SC-008).

### KB-13 — Final-output views

- **Decision**: in `Mode::FinalOutput`, a press whose key equals the Detach key leaves the view;
  otherwise, on the "no longer available" view, plain Esc leaves it and a press whose key is a
  Delete key starts the delete. Detach is checked first, so a shared key leaves (clarification).
- **Rationale**: the existing branch order already gives Detach precedence; only the two
  predicates change.

### KB-14 — Saved-state format 11

- **Decision**: `CURRENT_VERSION = 11`. `StoredSettings.key_bindings: BTreeMap<String,
  Vec<String>>` (stored id → key texts). Version 11 requires it; `SavedState::validate` checks:
  exactly the 15 ids; each list 1 or 2 texts; each text parses (KB-04); no key twice in one list;
  no key on two main-list actions; Detach in the Detach set (KB-11). Any failure is `Damaged`
  (kept aside, defaults loaded, sessions rediscovered). Versions 3 to 8 get it through
  `insert_new_setting_defaults`; version 9 inserts mouse and key bindings; a new version-10 arm
  inserts key bindings only. Files of versions 1 to 10 are not rewritten before the first change;
  a file with version 12 or higher is `Newer` and left untouched.
- **Rationale**: the 006/012/014/015 precedent; Constitution III; FR-014. `BTreeMap` writes the
  ids in a stable (alphabetical) order with no new crate (`serde_json` without `preserve_order`).
- **Alternatives rejected**: `#[serde(default)]` without a version step (an older build would drop
  the field on its next write); a list of `{action, keys}` objects (allows duplicates that the
  map form makes impossible by construction); accepting 3 or more keys per action (no path in
  this slice can produce them, FR-018).

### KB-15 — Messages

- **Decision**: messages of the section live in `BindingsView.message` and are drawn below the rows
  like `SettingsView.error`; any key press clears the message before it acts (same as Settings).
  The save failure is a notice (`Notice::key_bindings_save_failed`, M-KB-SAVE) like
  `setting_save_failed`. Exact texts are in [contracts/key-bindings-screen.md](./contracts/key-bindings-screen.md).
- **Rationale**: clarification "messages": same line and same dismissal as the existing Settings
  messages.

### KB-16 — Reset

- **Decision**: Enter or Space on "Reset to defaults" builds `Settings { key_bindings:
  KeyBindings::default(), ..current }` and commits it only when it differs from the current set;
  no message on success, M-KB-SAVE on failure. Backspace or Delete on the Reset row does nothing
  (it is not an action row).
- **Rationale**: FR-008 ("already the defaults: change nothing"); skipping the write keeps a
  version-10 file unrewritten when nothing changes.

### KB-17 — Section rendering and scrolling

- **Decision**: header `Key bindings` and a blank line (when height ≥ 3), then one line per row:
  marker `> `/`  `, the row name padded to 22 columns (the longest name, "Jump to next Waiting",
  is 20), then the keys joined by ` / `, or `press a key…` on the selected row during a capture.
  The "Reset to defaults" row has no key column. Rows scroll with the same `first` rule as
  `render_settings` so the selected row is always in view; the message lines follow, wrapped.
- **Rationale**: FR-001, FR-015; same layout rules as Settings, so the 80×24 behavior is the one
  already tested there.

### KB-18 — Help does nothing on the main list

- **Decision**: `Action::Help` dispatches to nothing. Like every Browse key today, the press first
  dismisses the notices that go on the next key.
- **Rationale**: spec A-5 and edge case "Help is bindable but has no effect yet"; today `?` also
  dismisses notices and does nothing else, so defaults are unchanged (SC-008).

### KB-19 — Testing approach

- **Decision**: pure tables in `keys.rs` (normalization, writer, parser round-trip over the whole
  vocabulary, Detach set, conflict and outcome table) and `bindings_screen.rs` (navigation,
  capture outcomes, messages); `App` tests with `FakeTimer`, `MemorySink`/failing sink, and the
  recording gateway; store tests for format 11; `TestBackend` snapshots for the section at 80×24
  and smaller; `tests/settings.rs` for restart; `tests/tui_e2e.rs` for Detach through real tmux;
  `tests/budgets.rs` for the 100 ms key budget with a remapped key; `config.rs` unit test and a
  `tests/sessions.rs`-style integration test for tmux names.
- **Rationale**: Constitution II; every check decided by an exit code.

### KB-20 — No new dependency, no `unsafe`, no platform branch

- **Decision**: none. `keys.rs` keeps the existing test `bindings_are_identical_on_both_platforms`
  (no `cfg(` above the test module).
- **Rationale**: Constitution VI and VII; SC-008 ("one table, no platform branch").

## Out of autonomous scope (operator notes)

- Which modifier combinations real macOS terminals (Terminal.app, iTerm2) and Linux terminals
  actually deliver, and whether `F1`…`F12` reach the terminal without the macOS "use F keys as
  standard function keys" setting (spec A-11). The timeout path (FR-006) is the automated cover.
- Feel of the 5-second capture limit (spec A-4).
