# Contract: Host Chain (tmux argv), feature 028 changes

This contract builds on `specs/026-show-all-sessions-in-the/contracts/host-chain.md`. Only the differences are listed.

The private host is `tmux -L oxherd -f /dev/null`. Commands are joined by the argument `;`. Everything below is written only in `src/session_host/config.rs` (see [architecture-rules.md](./architecture-rules.md)).

## 1. `host_config(keys, theme, depth, mouse)`

The only change is one slot:

```text
set-option -g mouse <MOUSE_SLOT>      # "on" for HostMouse::On, "off" for HostMouse::Off
```

With `HostMouse::Off`, the chain equals the chain of feature 026 word for word. `host_config_default_equals_the_former_chain` keeps passing with `Off`.

The root table still holds exactly the three host keys and no mouse key, whatever the mouse value (C-17).

## 2. `session_key_table(handle, keys, next, previous, mouse, clicks)`

`clicks: &[(RegionToken, Handle)]` holds the click pairs of the bar, in bar order. The table part of feature 026 is unchanged. With `HostMouse::On` and a non-empty `clicks`, one more command is appended after the Previous binding:

```text
bind-key -T oxherd-<h> MouseDown1Status
    if-shell -F '#{&&:#{==:#{mouse_status_range},<tok1>},#{N/s:<format_literal(handle1)>}}' <quote_word(escape_arg("=<handle1>"))-in-"switch-client -t …">
    \;
    if-shell -F '#{&&:#{==:#{mouse_status_range},<tok2>},#{N/s:<format_literal(handle2)>}}' "switch-client -t <quoted =handle2>"
    …
```

As argv words, for one pair:

```text
"if-shell" "-F" "#{&&:#{==:#{mouse_status_range},<tok>},#{N/s:<format_literal(handle)>}}" "switch-client -t <quote_word(=<handle>)>"
```

The `#{N/s:…}` part is `1` only while a session with exactly that name exists (tmux 3.2 or newer, research R2). A token still mapped to a session that was removed after the last `set_bars` makes the condition false: nothing runs, the client stays, and tmux shows no message (FR-011, acceptance scenario 6).

Pairs are separated by the single argv word `\;` (backslash then semicolon), so the separator belongs to the binding.

- With `HostMouse::Off`, or with `clicks` empty, no `MouseDown1Status` binding is written. The earlier `unbind-key -a -T oxherd-<h>` has already removed any click binding of an earlier attach (FR-007).
- No other mouse key is ever bound in any table (FR-009). This includes `MouseDown1Pane`, `MouseDrag1*`, `MouseUp1*`, `WheelUp*`, `WheelDown*`, `MouseDown2*`, `MouseDown3*`, `DoubleClick*`, `TripleClick*`, `C-MouseDown1Status` and `M-MouseDown1Status`.

## 3. `format_literal(handle) -> String` and `quote_word(value) -> String`

`format_literal` makes a handle literal inside a tmux format: `#` becomes `##`, `,` becomes `#,`, and `}` becomes `#}`. Nothing else changes. Its output goes into `#{N/s:…}`. The condition is one argv word, expanded as a format and never parsed as a command, so it does not go through `quote_word`.

| Handle | `format_literal` output |
|--------|------------------------|
| `oxherd-3` | `oxherd-3` |
| `a#b` | `a##b` |
| `x,y` | `x#,y` |
| `a'b#\|], c"d` | `a'b##\|], c"d` |



The value is wrapped in `"`. Inside it, `\` becomes `\\`, `"` becomes `\"`, and `$` becomes `\$`. Nothing else changes, so `#`, `#{…}`, `#[…]`, `|`, `]`, `,`, `'`, spaces and `;` stay literal inside the quotes. The input is the handle with the `=` prefix after `escape_arg`. A trailing `;` is then `\;` before quoting and `\\;` after quoting. The implementation task MUST check on a private host (`has-session` through `if-shell -F 1`) that a handle ending in `;` round-trips, and MUST adjust the order of `escape_arg` and `quote_word` if it does not.

| Input (`=handle`) | `quote_word` output |
|-------------------|--------------------|
| `=oxherd-3` | `"=oxherd-3"` |
| `=a'b#\|], c"d` | `"=a'b#\|], c\"d"` |
| `=x$HOME` | `"=x\$HOME"` |
| `=back\slash` | `"=back\\slash"` |

## 4. Create and attach

- `CreateRequest.mouse` selects `MOUSE_SLOT` for the chain of create. The initial bar (`first_bar`) has `clickable = false`: it holds only the session's own entry, which is attached.
- `attach(handle, bars, keys, theme, mouse)` writes `host_config(.., mouse)`, then `session_commands(bars)` with `bar.clickable == (mouse == On)`, then `attach-session`.
- `set_bars` writes the bars as they come. `App` builds them with the current effective mouse.

## 5. `list-keys` on a private host after an attach with `On`

```text
bind-key -T root <detach> detach-client
bind-key -T root <next> refresh-client -S
bind-key -T root <previous> refresh-client -S
bind-key -T oxherd-<h> <detach> detach-client
bind-key -T oxherd-<h> <next> switch-client -t =<next>
bind-key -T oxherd-<h> <previous> switch-client -t =<previous>
bind-key -T oxherd-<h> MouseDown1Status if-shell -F "#{&&:#{==:#{mouse_status_range},<tok>},#{N/s:<handle>}}" "switch-client -t \"=<handle>\"" \; …
```

After an attach with `Off`, the last line is absent, and `show -gv mouse` prints `off`.
