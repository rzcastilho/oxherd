# Contract: Session host changes for held final output

Extends the 003/005/007 session-host contracts. Only `src/session_host/` runs tmux
(`tests/architecture.rs`). All argv lists below come after `tmux -L <socket>`. Decision numbers
refer to [research.md](../research.md).

## §1 Host configuration (E-01)

In `config::HOST_CONFIG`:

```diff
-    "set-option", "-g", "remain-on-exit", "off", ";",
+    "set-option", "-g", "remain-on-exit", "on", ";",
```

Consequences that the tests pin:

| When | Host state afterwards |
|---|---|
| The agent of a created session ends by any cause (normal exit, crash, failed `exec`, hang-up from Stop, kill) | The session stays. `list-panes -a` lists it with `pane_dead = 1`. Its grid is kept. |
| `kill-session -t =<h>` (Delete) | The session and its output are gone (FR-018). |
| The server ends (`kill-server`, machine restart) | Everything is gone. `list-panes` answers "no server running". |
| No create and no Delete happen | Nothing is removed. There is no timer (FR-011, FR-018). |

`Liveness::state_of` is unchanged: a dead pane is `AgentState::Ended`.

## §2 `final_output(handle) -> FinalOutput` (E-03 to E-07)

### Production argv

```text
display-message -p -t =<handle>: "#{session_name} #{pane_dead} #{history_size} #{pane_height}"
;
capture-pane -p -S - -t =<handle>:
```

One process, with the gateway timeout (2 s). There is no `-e` (no escapes), no `-J`, and no `-N`.

### Answer parsing

1. A spawn error, a timeout, or a non-zero exit gives `Gone`. Stdout is not read.
2. Stdout is split on `\n`. The last piece must be empty.
3. Line 0 must be `<name> <dead> <history> <height>`. `<name>` must equal `handle`, `<dead>` must
   be `0` or `1`, and the two numbers must be ASCII digits. Anything else gives `Gone`.
4. Exactly `history + height` rows must follow, and nothing may come after them. Anything else
   gives `Gone`.
5. `<dead> = 0` gives `Gone`.
6. If the last row starts with `Pane is dead`, it is dropped (FR-020).
7. Each row is sanitized (`status::sanitize::sanitize`), cut to 1000 characters, and trimmed of
   trailing spaces.
8. Trailing empty rows are dropped. Then the last 500 rows at most are kept.
9. The result is `Held(rows)`, which may be empty.

### Examples (from tmux 3.3a, verified)

| stdout (`⏎` = newline) | Result |
|---|---|
| `oxherd-1 1 1 8⏎/bin/sh: 1: exec: /nonexistent/claude: not found⏎⏎⏎⏎⏎⏎⏎⏎Pane is dead (status 127, …)⏎` | `Held(["/bin/sh: 1: exec: /nonexistent/claude: not found"])` |
| `oxherd-3 1 6 5⏎row1⏎…⏎row7⏎red text that is lon⏎g enough to wrap⏎⏎Pane is dead (status⏎` | `Held(["row1", …, "row7", "red text that is lon", "g enough to wrap"])` |
| `oxherd-4 1 0 6⏎⏎⏎⏎⏎⏎Pane is dead (status 0, …)⏎` | `Held([])` |
| exit 1, stderr `can't find session: oxherd-9` | `Gone` |
| exit 1, stderr `no server running on /tmp/tmux-1000/oxherd` | `Gone` |
| exit 0, header names another session | `Gone` |
| exit 0, `oxherd-1 0 0 2⏎$ ⏎⏎` (live pane) | `Gone` |

## §3 `detach(handle) -> Result<(), HostFailure>` (E-08)

### Production argv

```text
detach-client -s =<handle>
```

| Answer | Result |
|---|---|
| exit 0 (also when no client is attached, verified) | `Ok(())` |
| `no server running on …`, `error connecting to …`, `server exited unexpectedly`, `can't find session` | `Ok(())`: there is nothing to detach from |
| anything else, a spawn error, or a timeout | `Err(HostFailure { what: "detach from the ended session", detail })` |

Verified on 3.3a: with clients on `oxherd-1` and `other`, `detach-client -s =oxherd-1` detaches
only the `oxherd-1` client.

### When the manager calls it

Only from `wait_for_client`, and at most once per attach. The call happens after a tick in which
the attached record (or Unassigned row) stopped being live. It is never called from the list or
from the output view.

## §4 What never happens

- `final_output` and `detach` never create, kill, resize, or send keys to a session.
- No agent text is put into a `HostFailure`, a notice, saved state, or a log (FR-012, Principle
  VI).
- `screens` (the status capture) is unchanged. It still reads the visible screen of live sessions
  only.
