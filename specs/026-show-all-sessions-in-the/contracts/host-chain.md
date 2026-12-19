# Contract: Host Chain (tmux argv)

The private host is `tmux -L oxherd -f /dev/null`. Commands are joined by the argument `;`. `<detach>`, `<next>` and `<previous>` are `config::tmux_key_name` of `HostKeys`, after `escape_arg`. They are written only in `src/session_host/config.rs` (`tests/architecture.rs` `tmux_key_names_are_written_only_in_session_host_config`). Handles are passed as `=<handle>` targets.

## 1. `host_config(keys, theme, depth)`, the chain shared by create and attach

The chain is the same as today, with these changes:

```text
set-option -g prefix None ; set-option -g prefix2 None
# for each table T in prefix root copy-mode copy-mode-vi move:
bind-key -T T <detach> detach-client ; unbind-key -a -T T
bind-key -T root <detach> detach-client
bind-key -T root <next> refresh-client -S         # NEW: no-op fallback, key never reaches the agent
bind-key -T root <previous> refresh-client -S     # NEW
set-option -g mouse off ; set-option -g remain-on-exit on ; set-option -s exit-empty off
set-option -g status on ; set-option -g status-position bottom
set-option -g status-style <style>
set-option -g status-left-length 1000
set-option -g status-left '#{@oxherd_bar}'        # CHANGED: was the hint and the pill split
set-option -g status-right "" ; set-option -g window-status-format "" ; set-option -g window-status-current-format ""
set-option -g escape-time 10
```

`list-keys` on a fresh private host shows exactly three root bindings, in this order:

```text
bind-key -T root <detach> detach-client
bind-key -T root <next> refresh-client -S
bind-key -T root <previous> refresh-client -S
```

The existing tests `private_host_has_only_the_detach_binding` and `the_chain_ends_with_the_detach_key_as_its_only_binding` are updated to this rule (spec Assumptions).

## 2. Per-session bar and table (`bar::session_commands(bar, keys, theme, depth)`)

For each `SessionBar` with handle `h`, `bar::session_commands` writes the `@oxherd_bar` line. It calls `config::session_key_table(h, keys, next, previous)` for the `key-table`, `unbind-key -a` and three `bind-key` lines, so `bar.rs` never names a key:

```text
set-option -t =h: @oxherd_bar <escape_arg(render(bar, theme, depth))>
set-option -t =h: key-table oxherd-h
bind-key -T oxherd-h <detach> detach-client ; unbind-key -a -T oxherd-h   # table exists before it is cleared
bind-key -T oxherd-h <detach> detach-client
bind-key -T oxherd-h <next> switch-client -t =<next>        # or: refresh-client -S when next is None
bind-key -T oxherd-h <previous> switch-client -t =<previous> # or: refresh-client -S when previous is None
```

- Keys that are not bound in `oxherd-h` are forwarded to the pane. This is tmux's rule for the default key table, so other keys still reach the agent (FR-017).
- Each `bind-key` replaces the earlier binding of the same key in that table.
- A key that was bound before a key change is cleared first. The chain for `h` starts with `unbind-key -a -T oxherd-h` before the three `bind-key`, so an old switch key does not stay bound (FR-014).

## 3. Create

```text
<host_config(keys, theme, depth)> ; set-option -g update-environment … ;
new-session -d -s <h> … ; set-option -t =<h>: @oxherd_bar <escaped initial bar>
```

The initial bar of a new session holds only the hints and the session's own entry. The full bar and table come at the next attach or poll (plan P-A8).

## 4. Attach

```text
<host_config(keys, theme, depth)> ; <session_commands for every SessionBar> ; attach-session -t =<h>
```

The attach chain carries every bar of the current cycle plus the target, so the first frame is right.

## 5. `set_bars(bars, keys, theme, depth)`

```text
<session_commands for every SessionBar>
```

- The chain is one tmux process per call.
- An empty `bars` slice runs nothing.
- When no server is running, the call returns `Ok(())` (as `set_status_style` does).

## 6. `attached_client(pid)`

```text
list-clients -F '#{client_pid} #{client_session} #{client_width}'
```

- The answer is parsed line by line.
- The method returns `Some(ClientView)` for the line whose pid equals `pid`.
- It returns `None` when no line matches, when the server is gone, or when the output cannot be parsed.
- It never fails the attach.

## 7. ScriptedHost (`src/session_host/fake.rs`)

| Call | Recorded as | Scripting |
|------|-------------|-----------|
| create | `HostCall::Create(CreateRequest { keys: HostKeys, .. })` | `push_create` |
| attach | `HostCall::Attach { handle, bars, keys, theme }` | `push_attach(Ok(ScriptedClient))` |
| set_bars | `HostCall::SetBars(Vec<SessionBar>)` | `push_set_bars` (default `Ok`) |
| attached_client | `HostCall::AttachedClient` | `push_client(Option<ClientView>)` (default: the attach target and width 80) |

- `host_keys()` returns the `HostKeys` of every create and attach, in order (FR-019).
- `ScriptedClient::switching_to(polls, handle)` makes `attached_client` report `handle` after `polls` polls. It simulates a switch done by the host.
