# Contract: The Settings Screen

> **Amended by 020**: Settings lists eight items; `Animation` (`on` or `off`, Enter or Space
> toggles it, saved at once like Mouse and Bell) sits between Bell and Default tool. State
> version 14 stores it (`specs/020-modern-interface/contracts/state-store.md`).

**Feature**: `014-settings-screen`. Covers FR-001 to FR-004, FR-010 to FR-013, FR-017, FR-018,
SC-001, SC-008. Research: ST-04 to ST-06, ST-10, ST-14 to ST-16.

## 1. Opening and closing

- `s` (no modifiers) on the main screen while browsing (`Mode::Browse`) opens Settings with the
  first item (Theme) selected. `s` in any other mode keeps its current meaning (it is text in
  inputs and does nothing elsewhere).
- Esc with no entry open closes Settings and returns to `Mode::Browse`. `App.selected`, the fold
  state, and the list scroll are not touched by Settings.
- Opening and closing write nothing.

## 2. Layout

Settings replaces the list area. The notice rows and the key summary row stay where they are.

```text
Settings

> Theme             system
  Bell              on
  Default tool      Claude Code (automatic)
  Default isolation on
  Session limit     10

```

- Item line: marker (`> ` selected, two spaces otherwise), the label padded to 18 columns, the
  value.
- With the entry open, the value of Session limit is the entry text, and the terminal cursor sits
  at the entry's cursor.
- M-SET-LIMIT, when present, is shown on the line after the blank line under the items, wrapped to
  the width.
- Lines are clipped at the width, never wrapped (except the error line). When the list area has
  fewer rows than needed, the item lines scroll so that the selected item stays visible.
- At 80×24 every line above, the notices, and the key summary are visible (SC-008).

### Values shown

| Item | Values |
|---|---|
| Theme | `system`, `light`, `dark` (the chosen value, never the resolved one) |
| Bell | `on`, `off` |
| Default tool | `None` and a tool installed: `<first installed display name> (automatic)`; `None` and no tool installed: `unavailable (no supported tool is installed)`; chosen and installed: `<display name>`; chosen and not installed: `<display name> (not installed)` |
| Default isolation | `on`, `off` |
| Session limit | the number, e.g. `10` |

Display names come from `ToolId::display_name()`; installed tools from `SettingsView.installed`.

## 3. Keys

Without an entry open:

| Key | Action |
|---|---|
| Up, `k` | previous item; nothing on the first item |
| Down, `j` | next item; nothing on the last item |
| Enter, Space on Theme | `system → light → dark → system`, saved |
| Enter, Space on Bell | `on ↔ off`, saved |
| Enter, Space on Default tool | next tool in `SESSION_TOOLS` order, wrapping; from `None`, the tool after the one shown `(automatic)`, or the first session tool when none is installed; saved |
| Enter, Space on Default isolation | `on ↔ off`, saved |
| Enter, Space on Session limit | opens the entry, prefilled with the current limit, cursor at the end |
| Esc | closes Settings |
| any other key, Ctrl+C included | nothing |

With the entry open:

| Key | Action |
|---|---|
| printable character (no modifier, or Shift) | inserted at the cursor |
| Backspace | deletes before the cursor |
| Enter | valid (`SessionLimit::parse`): the entry closes and the limit is saved; invalid: M-SET-LIMIT, the entry stays open with its text, the limit is unchanged and not saved |
| Esc | the entry closes; nothing saved |
| any other key | nothing |

Any key clears a shown M-SET-LIMIT before it acts.

Guarantees:

- K1: no key in Settings creates, stops, attaches, changes, or deletes a session, project, or
  workspace (FR-017). The session host and workspace gateways are not called by any Settings key
  (tested with recording fakes).
- K2: a sequence of keys is applied in order; the value shown after the last key is the last value
  saved (edge case "two edits in quick succession").
- K3: a resize keeps the selected item and the entry text and cursor.

## 4. Effects

| Change committed | Takes effect |
|---|---|
| Theme | `App.theme` re-resolved (`system` reads the signal once); next draw uses the new palette |
| Bell | the next bell decision reads the new value (FR-010) |
| Default tool | the next new-session form preselects it when installed |
| Default isolation | the next new-session form's switch starts at it when isolation is available |
| Session limit | the next form open and the next confirm compare with it; no session is touched (FR-015) |

While Settings is open, ticks continue: statuses update, the bell rings as allowed, liveness and
availability passes run (FR-017).

## 5. Messages

- **M-S-LIMIT** (changed, FR-016), notice of kind `Session`:
  `Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s).`
- **M-SET-LIMIT** (new), inline in Settings:
  `Session limit must be a whole number from 1 to 9999. The limit stays {old}. Type a number from 1 to 9999 and press Enter, or press Esc to cancel.`
- **M-SET-SAVE** (new), notice of kind `StateWrite`, followed by the OS error lines as in M-SAVE:
  `Could not save the {item} setting to {state_file}. Nothing was changed: {item} stays {old}. Free disk space or fix permissions on {state_dir}, then try again.`
  `{item}` is `theme`, `bell`, `default tool`, `default isolation`, or `session limit`; `{old}` is
  the value as Settings shows it.
- A save that committed but could not be confirmed uses the existing M-SAVE-UNCONFIRMED notice;
  the change is in force.

## 6. Key summary

| State | Summary |
|---|---|
| Settings, no entry | `↑↓ Select  Enter/Space Change  Esc Back` |
| Settings, entry open | `Enter Confirm  Esc Cancel` |

## 7. Tests

| Test | Where |
|---|---|
| Key table of §3 (movement bounds, each cycle, entry edit/confirm/cancel, invalid entries `""`, `0`, `10000`, `abc`, `99999999999999999999`) | `src/ui/settings_screen.rs` unit |
| Values shown (§2), including `(automatic)`, `(not installed)`, `unavailable` | `src/ui/settings_screen.rs` unit, `src/ui/render.rs` snapshots |
| Layout at 80×24, 40×10, 20×6; resize with entry open | `src/ui/render.rs` unit |
| Open with `s`, Esc returns with selection and folds unchanged | `src/ui/mod.rs` unit |
| Change saved and in force; save failure → old value, M-SET-SAVE, nothing applied | `src/ui/mod.rs` unit with `MemorySink` / `MemorySink::failing` |
| K1: no gateway call from any Settings key | `src/ui/mod.rs` unit with recording host and workspace fakes |
| Ticks continue and the bell obeys the setting while Settings is open | `src/ui/mod.rs` unit with `FakeTimer`, scripted screens, `RecordingBell` |
| Messages M-S-LIMIT, M-SET-LIMIT, M-SET-SAVE exact text | `src/ui/mod.rs` unit |
| End to end: open, change bell, quit, relaunch, value kept | `tests/settings.rs` (new) |
