# Contract: Architecture Rules, feature 028

Enforced by `tests/architecture.rs` (FR-015, C-10).

## Unchanged

- `mouse_sequences_written_only_in_ui_terminal`: the terminal mouse modes `?1000` and `?1006` are written only in `src/ui/terminal.rs`. The tmux `mouse` option is not a terminal mode and does not fall under this rule.
- tmux is named only under `src/session_host/`.
- `tmux_key_names_are_written_only_in_session_host_config`.
- `dependencies_are_exactly_the_planned_set`: no new crate.

## New: `mouse_option_and_click_binding_written_only_in_session_host_config`

| Needle | Allowed only in |
|--------|-----------------|
| `"MouseDown1Status"` | `src/session_host/config.rs` |
| `mouse_status_range` | `src/session_host/config.rs` |
| `"-g", "mouse"` (the tmux option set through `set-option -g`) | `src/session_host/config.rs` |

- The check uses the existing `assert_only_in(needle, allowed)` helper for all three needles.
- The bare literal `"mouse"` is not a needle: `src/ui/settings_screen.rs` already uses it as the saved name of the setting (`SettingsItem::Mouse.saved_name()`). That use is not a tmux option.
- `assert_only_in` reads `sources()`, which includes the `#[cfg(test)]` modules. `src/session_host/config.rs` therefore exports `pub const CLICK_KEY: &str = "MouseDown1Status";`, and a test in another `src/` file names the key only through `config::CLICK_KEY`. Files under `tests/` are not scanned.
- The rule also asserts that `src/session_host/config.rs` still contains each needle, so the rule cannot pass vacuously.
- The range markup `range=user` is allowed in `src/session_host/bar.rs`, which already owns the status-line style sequences.
