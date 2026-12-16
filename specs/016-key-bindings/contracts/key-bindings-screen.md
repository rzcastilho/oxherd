# Contract: The key-bindings section of Settings

**Feature**: 016 key bindings | **Modules**: `src/ui/settings_screen.rs`, `src/ui/bindings_screen.rs`
(new), `src/ui/render.rs`, `src/ui/mod.rs` | **Amends**: 015 `contracts/settings-screen.md` (six
items → seven) | **Decisions**: KB-06, KB-07, KB-08, KB-15 to KB-17

## 1. Settings gains a seventh item

| # | Item | Value column |
|---|---|---|
| 1–6 | Theme, Mouse, Bell, Default tool, Default isolation, Session limit | unchanged |
| 7 | `Key bindings` | empty |

- Enter or Space on `Key bindings` opens the section. Every other Settings key is unchanged
  (Up/`k`, Down/`j`, Esc).
- Esc in the section (outside a capture) closes it; Settings shows with `Key bindings` selected.
- The 015 assertion "Settings has no key-binding item" is replaced by the seven-item assertion.

## 2. Layout

```text
Key bindings

> Move up               Up / k
  Move down             Down / j
  Fold                  f
  Add project           a
  Rename                r
  New session           n
  Quick prompt          p
  Attach                Enter
  Jump to next Waiting  w
  Stop                  S
  Delete                X
  Settings              s
  Help                  ?
  Quit                  q
  Detach                Ctrl+]
  Reset to defaults

<message, wrapped, when there is one>
```

- Header `Key bindings` and one blank line when the area has at least 3 rows.
- Marker `> ` on the selected row, `  ` on the others. Row name padded to 22 columns. Keys joined
  by ` / `.
- During a capture the selected row's key column reads `press a key…`.
- Rows scroll so that the selected row is always in view (same `first` rule as Settings). Every
  function works at 80×24 and smaller; a resize redraws with the same selection and any capture
  in progress (FR-015).
- Key summary (bottom row): outside a capture `↑↓ Select  Enter/Space Change  Esc Back`; during
  a capture `Press the new key  Esc Cancel`. No jump prefix.

## 3. Keys outside a capture

| Key (press, no modifiers) | Action row | Reset row |
|---|---|---|
| `Up` / `Down` | move, stop at first/last | move, stop at first/last |
| Enter / Space | start a capture: `deadline = now + 5 s` | reset (§6) |
| Backspace / Del | clear attempt: refused with M-KB-CLEAR | nothing |
| Esc | close the section | close the section |
| `Ctrl+C` | nothing | nothing |
| anything else (`k`, `j`, `q`, any remapped main-list key, any modified key) | nothing | nothing |

Mouse, paste, focus, and resize do nothing. Every press clears a shown message before it acts.

## 4. Keys during a capture (outcome order)

`k = Key::from_event(press)`; `a` = the captured action. First match wins:

| # | Condition | Result | Message | Saved |
|---|---|---|---|---|
| C1 | `k` is `None` (release, repeat, modifier alone, unnamed key) | capture continues, deadline unchanged | — | no |
| C2 | `k == Esc` (includes `Ctrl+[`) | capture ends | none | no |
| C3 | `k == Ctrl+c` | capture ends; manager does not quit | M-KB-RESERVED | no |
| C4 | `a == Detach` and `k` not in the Detach set | capture ends | M-KB-DETACH | no |
| C5 | `k` is one of `a`'s keys | capture ends, nothing changes | none | no |
| C6 | `a` is main-list and main-list action `b ≠ a` holds `k` | capture ends | M-KB-CONFLICT | no |
| C7 | otherwise | capture ends; `a` holds exactly `[k]`; `SettingsKey::Change` | none | yes, via `commit_settings` |

- Mouse, paste, focus, and resize events during a capture: ignored, deadline unchanged.
- C7 takes effect only if the save commits (FR-013). On failure the row and the hint line still
  show the old key, and M-KB-SAVE is pushed as a notice.
- A new capture starts normally after any outcome (US2 scenario 10).

## 5. Messages (exact text; tests assert them)

`<Action>` and `<Selected>` are row names (data-model `row_name()`); keys use `Key::describe`;
`<old key>` is `Keys::describe()` of the action before the press (for example `Up / k`).

| Id | Text |
|---|---|
| M-KB-CONFLICT | `` `<key>` is used by <Action>. <Selected> keeps <old key>. Choose another key, or give <Action> a different key first. `` |
| M-KB-TIMEOUT | `No key arrived within 5 seconds. Your terminal may not send that key; some modifier combinations are kept by the macOS terminal or system. <Action> keeps <old key>. Press Enter to try again, or choose a different key.` |
| M-KB-RESERVED | `Ctrl+C is reserved: it always quits the manager from the main screen. <Action> keeps <old key>. Press Enter to choose another key.` |
| M-KB-CLEAR | `<Action> must always have a key. It keeps <old key>; press Enter on it and then another key to replace it.` |
| M-KB-DETACH | `<key> is a key the agent needs, so it cannot be Detach. Choose a Ctrl or Alt combination or a function key F1–F12. Detach keeps <old key>.` |
| M-KB-SAVE | `Could not save the key bindings to <state file>. Nothing was changed: the previous key bindings stay in force. Free disk space or fix permissions on <state dir>, then try again.` followed by the OS lines, as `setting_save_failed` |

The spec writes the conflict text with back-quoted placeholders; the on-screen text is plain:
`X is used by Delete. Stop keeps S. Choose another key, or give Delete a different key first.`
Tests assert the plain form. Esc (C2) and the own key (C5) show nothing.

M-KB-CONFLICT, M-KB-TIMEOUT, M-KB-RESERVED, M-KB-CLEAR, and M-KB-DETACH live in
`BindingsView.message`, drawn under the rows, and are cleared by the next key press. M-KB-SAVE is
a notice like the other Settings save failures and goes on the next key.

## 6. Reset to defaults

- Enter or Space on `Reset to defaults`: if `settings.key_bindings == KeyBindings::default()`,
  nothing happens (no write, no message). Otherwise `SettingsKey::Change(settings with default
  bindings)`; committed like C7; no message on success; M-KB-SAVE on failure.
- No confirmation (clarification "Reset").

## 7. Timeout

- `App::next_wake(now)` returns at most `deadline − now` while a capture is open.
- `App::tick(now)` first calls `BindingsView::expire(now)`: when `now ≥ deadline`, the capture
  ends with M-KB-TIMEOUT and nothing changes.
- Statuses keep updating and the bell keeps ringing during a capture (ticks are unchanged,
  FR-016). The section never creates, stops, changes, or deletes a session, project, or
  workspace.

## 8. Guarantees

- G1: No sequence of keys leaves an action without a key (FR-007, SC-003): the only writes are C7
  (exactly one key) and Reset (defaults).
- G2: No sequence of keys puts one key on two main-list actions (C6, SC-002).
- G3: Detach is never outside the Detach set (C4).
- G4: No key of the section quits the manager or reaches the main list (C3, §3).
- G5: The saved state changes only on C7 and Reset, and only together with the binding in force
  (FR-013).
