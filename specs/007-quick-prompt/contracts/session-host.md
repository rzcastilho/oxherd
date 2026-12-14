# Contract: Session Host — Sending Text to a Session

**Feature**: `007-quick-prompt` | Extends the 003, 005, and 006 session-host contracts. Only the
session host gateway talks to tmux (constitution III). Research: Q-01 to Q-04.

## 1. `SessionGateway::send_text`

```rust
fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure>;
```

**Preconditions**:

- `text` satisfies the `PromptText` invariants (data-model §1).
- The caller has already decided that the session is live (Quick prompt confirm: liveness check;
  pending delivery: `Alive` in this tick's liveness).

**Effect on success**: the agent in pane `=<handle>:` receives exactly one of these:

| Agent has turned on bracketed paste (`ESC[?2004h`) | Bytes received |
|---|---|
| yes (Claude Code) | `ESC [ 2 0 0 ~` + UTF-8(text) + `ESC [ 2 0 1 ~` + `\r` |
| no | UTF-8(text) + `\r` |

- `\n` in the text arrives as `\n` (LF), never as `\r`.
- Nothing in the text is expanded, escaped, or looked up as a key name.
- No tmux paste buffer is left behind.

**On failure**: `Err(HostFailure { what: "send the prompt", detail })`.

- `detail` follows the existing `failure_from` rule: stderr, else stdout, else exit status, OS
  error, or `timed out after Ns`.
- `detail` never contains the text, because the text travels only on stdin.

## 2. tmux calls (`TmuxGateway`, `src/session_host/send.rs`)

All calls use the gateway's `-L <socket>`, environment, and timeout. `<buf>` is
`<handle>-prompt`, for example `oxherd-3-prompt`.

| # | argv after `tmux -L <socket>` | stdin |
|---|---|---|
| 1 | `load-buffer -b <buf> -` | UTF-8(text) |
| 2 | `paste-buffer -p -r -d -b <buf> -t =<handle>: ; send-keys -t =<handle>: Enter` | none |
| 2′ | only if 2 failed: `delete-buffer -b <buf>`, result ignored | none |

- **Call 1 fails**: return its failure. Nothing reached the pane, and call 2 is not run.
- **Call 2 fails**: run 2′, then return call 2's failure. tmux stops a command sequence at the
  first failing command, so a failed paste sends no Enter.
- `;` is the existing `config::SEPARATOR` argument. No argument of these calls ends in `;`.

## 3. `ProcessRunner::run_with_input`

```rust
fn run_with_input(&self, program: &Path, args: &[&OsStr], env: &ChildEnv,
                  input: &[u8], timeout: Duration) -> Result<ProcessOutput, RunError>;
```

It behaves like `run`, except for stdin:

- stdin is piped;
- `input` is written whole on a separate thread, and then stdin is closed;
- a write error (for example `BrokenPipe`) is ignored, and the child's exit status decides the
  result;
- stdout and stderr capture, timeout, and kill are unchanged.

`ScriptedRunner` records each call's input. Its `inputs()` returns them in call order.

## 4. Exit check at confirm

Quick prompt confirm makes one `liveness()` call (the existing `list-panes -a`) before any send.

| `liveness()` result | `state_of(handle)` | Decision |
|---|---|---|
| `Listing` | `Alive(_)` | Proceed |
| `Listing` | `Ended` | Exited: refuse, nothing written |
| `NoServer` | — | Exited: refuse, nothing written |
| `Unknown(failure)` | — | Host failure: refuse with `failure.detail`, nothing written |

## 5. Test double (`ScriptedHost`, `#[cfg(test)]`)

- `HostCall::SendText { handle: Handle, text: String }` is recorded before the answer is popped.
- `push_send(Result<(), HostFailure>)` answers are popped front-first. When the queue is empty,
  the answer is `Ok(())`.
- `sent() -> Vec<(Handle, String)>` returns the successful sends in order.

## 6. Architecture rules (`tests/architecture.rs`)

- **NEW** `input_is_sent_only_by_session_host_send`: the literals `send-keys`, `paste-buffer`,
  `load-buffer`, and `delete-buffer` appear in `src/` only in `src/session_host/send.rs`, test
  modules included.
- **CHANGED** `detection_reads_only_screens`: the global `send-keys` ban is replaced by the rule
  above. The file-system and environment ban on `src/adapters/` and `src/status/` is unchanged.
- **Unchanged**: `tmux_is_named_only_under_session_host`,
  `processes_are_spawned_only_in_process_rs`, `dependencies_are_exactly_the_planned_set`, and
  `no_unsafe_in_src`.
