# Contract: Main Screen and New-Session Form Changes

**Feature**: `014-settings-screen`. It amends the main-screen contracts of 001 to 013. Covers
FR-001, FR-011, FR-012, FR-014 to FR-016. Research: ST-11 to ST-13.

## 1. Key binding

- New `Action::Settings`, bound to plain `s` in `KeyBindings::default()`. `S` and Shift+`S` stay
  Stop. Label: `Settings`.

## 2. Key summary (changed)

`s Settings` is inserted just before `q Quit` in every browse summary:

| State | New summary |
|---|---|
| `BrowseEmpty` | `a Add project  s Settings  q Quit` |
| `Browse` | `a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  s Settings  q Quit` |
| `BrowseRunning` | `n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  s Settings  q Quit` |
| `BrowseExited` | `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  s Settings  q Quit` |
| `BrowseUnassigned` | `Enter Attach  S Stop  X Delete  ↑↓ Select  s Settings  q Quit` |
| `BrowseUnassignedExited` | `Enter Attach  X Delete  ↑↓ Select  s Settings  q Quit` |

The `w Next waiting` prefix while a session is Waiting is unchanged. Summaries wider than the
terminal are clipped as today. Non-browse summaries are unchanged.

## 3. Session limit (changed)

- The limit is `App.settings.session_limit` (default 10); `Services.limit` is removed.
- The form refuses to open, and confirm refuses to create, when
  `sessions.live_count() >= limit`, with M-S-LIMIT
  ([settings-screen.md](./settings-screen.md) §5). Sessions of every tool that are not Exited
  count, as before.
- Lowering the limit touches no session (FR-015).

## 4. New-session form (changed)

| When the form opens | Tool field | Isolation switch |
|---|---|---|
| `default_tool` is `None` | first installed session tool (index 0, as before) | — |
| `default_tool` is installed | that tool | — |
| `default_tool` is not installed | first installed session tool; the saved choice stays | — |
| isolation available | — | `default_isolation` |
| isolation unavailable | — | off and disabled, as before |

- Changing the tool (Left/Right) or the switch (Space) in the form never writes settings.
- The reopen path after a creation failure (`n` in the failure dialog) keeps the tool and switch
  the user had, as before.
- No installed tool: M-S-NO-TOOL, unchanged.

## 5. Tests

| Test | Where |
|---|---|
| `s` maps to `Action::Settings`; `S`/Shift+`S` still Stop | `src/ui/keys.rs` unit |
| Summary strings of §2 | `src/ui/keys.rs` unit (changed checks: the existing summary assertions) |
| Limit from settings: 5 live, limit 3 → refused with `5 of 3`; delete to 2 → accepted; raise 3→4 → accepted | `src/ui/mod.rs` unit, `tests/settings.rs` |
| M-S-LIMIT new text | `src/ui/mod.rs` unit (changed check: the old text) |
| Form preselection table of §4, both tools | `src/ui/mod.rs` unit with `services` tool fakes, `tests/sessions.rs` |
| Form edits never write settings | `src/ui/mod.rs` unit (`MemorySink` saved settings unchanged) |
