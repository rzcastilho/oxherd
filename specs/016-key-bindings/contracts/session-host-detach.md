# Contract: The Detach key in the session host

**Feature**: 016 key bindings | **Modules**: `src/session_host/config.rs`, `src/session_host/mod.rs`,
`src/session_host/fake.rs` | **Amends**: 001/003 `contracts/session-host.md` (configuration chain,
attach) | **Decisions**: KB-09, KB-10, KB-11

## 1. Configuration chain

`HOST_CONFIG: &[&str]` becomes `host_config(detach: Key) -> Vec<String>`. The chain is the same
words in the same order, with every `C-]` replaced by `tmux_key_name(detach)`:

```text
set-option -g prefix None ;
set-option -g prefix2 None ;
bind-key -T prefix <D> detach-client ;  unbind-key -a -T prefix ;
bind-key -T root <D> detach-client ;    unbind-key -a -T root ;
bind-key -T copy-mode <D> detach-client ;    unbind-key -a -T copy-mode ;
bind-key -T copy-mode-vi <D> detach-client ; unbind-key -a -T copy-mode-vi ;
bind-key -T move <D> detach-client ;    unbind-key -a -T move ;
bind-key -T root <D> detach-client ;
set-option -g mouse off ; … (unchanged) … ; set-option -g escape-time 10
```

- After the chain, the only binding of the private server is `<D>` → `detach-client` in `root`.
  The former Detach key is unbound by `unbind-key -a -T root` and reaches the agent (FR-011).
- The chain runs on every `create` and every `attach` (unchanged). So the next attach to any
  session, existing ones included, uses the current Detach key, and no session is restarted.
- Nothing runs while the user is in Settings (FR-016): a binding change only changes the
  argument of the next chain.
- `host_config(Key::default_detach())` equals today's `HOST_CONFIG` word for word (unit test).

## 2. tmux key names (`tmux_key_name(Key) -> Option<String>`)

| Key class (key-identity §4) | tmux name |
|---|---|
| `Ctrl+<letter>` | `C-<letter>` |
| `Ctrl+Space`, `Ctrl+\`, `Ctrl+]`, `Ctrl+^`, `Ctrl+_` | `C-Space`, `C-\`, `C-]`, `C-^`, `C-_` |
| `Ctrl+Alt+<x>` | `C-M-<x>` (with `<x>` as above) |
| `Alt+<c>` | `M-<c>` |
| `Alt+Space` | `M-Space` |
| `F<n>` with modifiers | `C-` if Ctrl, then `M-` if Alt, then `S-` if Shift, then `F<n>` |
| any key outside the Detach set | `None` |

The name is placed in argv through `escape_arg`, so a name ending in `;` (`M-;`) is written `M-\;`.
No shell is involved; no other quoting is needed.

## 3. Interfaces

- `CreateRequest { …, detach: Key }` — the chain of `create` uses it.
- `SessionGateway::attach(&self, handle: &Handle, hint: &str, detach: Key)` — the chain of
  `attach` uses it.
- `hint_text(session: &str, project: &str, detach: Key) -> String` →
  `<Key::describe(detach)> Detach  <session> · <project>`, then `escape_hint` as today (`#` →
  `##`, trailing `;` escaped).
- `FakeGateway` (`src/session_host/fake.rs`) records the `detach` key of every create and attach,
  so `App` tests assert that the current Detach key is passed.
- Callers: `perform` and `perform_unassigned` (attach), session creation in `src/ui/mod.rs`
  (create). Each passes `app.settings.key_bindings.detach()`.

## 4. Checks

- Unit (`config.rs`): `host_config(default)` equals the former chain; for a sample of each class,
  the chain's last `bind-key` names the mapped key and every table is still bound then cleared;
  `tmux_key_name(k).is_some()` exactly for the Detach set (enumerated); `hint_text` with
  `Ctrl+\` and with `Alt+#` (escaped `##`).
- Integration (`tests/sessions.rs` or a new test in the same file, private socket, removed on
  drop): for every key of the Detach set, apply `host_config(k)` to a throwaway server and assert
  `list-keys -T root` lists exactly one binding, `detach-client`, on that key. A class that fails
  is removed from the Detach set (key-identity §4); the set never grows.
- End-to-end (`tests/tui_e2e.rs`, outer test pane): with Detach set to `Ctrl+\` in a version-11
  state file and a recording fake agent:
  - the status line reads `Ctrl+\ Detach  session-1 · api`;
  - `C-]` sent to the outer pane reaches the agent (byte `0x1D` recorded) and the user stays
    attached;
  - `C-\` returns to the list with `session-1` selected within the attach budget.
  Repeated with `M-d` and `F5` for one attach each.
