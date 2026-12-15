# Contract: Attach without blocking the manager

**Feature**: `006-attention-bell` | Research: B-04, B-05 | Previous: [003 session-host](../../003-sessions/contracts/session-host.md), [005 session-host](../../005-live-status-claude-code/contracts/session-host.md)

The tmux argv of an attach, the hint, the private socket, and the environment are unchanged. What
changes is who waits for the tmux client: the run loop now waits in small steps and keeps
observing, instead of blocking inside the gateway.

## Process layer (`src/process.rs`)

```rust
/// A child that runs with the terminal of this process.
pub trait ForegroundChild: Debug {
    /// `Ok(true)` once the child has exited (its status is not used); never blocks.
    fn try_wait(&mut self) -> io::Result<bool>;
    /// Blocks until the child exits.
    fn wait(&mut self) -> io::Result<()>;
}

pub trait ForegroundRunner: Debug {
    /// Spawns `program` with stdin, stdout and stderr inherited and `env` applied; returns at once.
    fn spawn_foreground(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
    ) -> io::Result<Box<dyn ForegroundChild>>;
}
```

- `StdForegroundRunner` implements it with `Command::spawn` and `Child::try_wait` / `Child::wait`.
- The blocking `run_foreground` is removed; it had one caller (`TmuxGateway::attach`).
- Spawning stays in `src/process.rs` (`tests/architecture.rs::processes_are_spawned_only_in_process_rs`).

## Gateway (`src/session_host/mod.rs`)

```rust
pub trait AttachClient: Debug {
    fn try_wait(&mut self) -> io::Result<bool>;
    fn wait(&mut self) -> io::Result<()>;
}

pub trait SessionGateway: Debug {
    // … liveness, create, remove, screens unchanged …
    /// The configuration chain, the hint, and `attach-session`, started with inherited stdio.
    /// Returns as soon as the client runs; the caller waits for it through the handle.
    fn attach(&self, handle: &Handle, hint: &str) -> Result<Box<dyn AttachClient>, HostFailure>;
}
```

- Argv is exactly the 003 attach argv. A spawn failure is `HostFailure { what: "attach to the
  session", detail: <io error> }`, as before.
- The handle owns the child. Dropping it does not kill the client.

## Fake host (`src/session_host/fake.rs`)

- `ScriptedHost::push_attach(answer)` now takes `Result<ScriptedClient, HostFailure>`.
- `ScriptedClient::after(polls)` answers `Ok(false)` to its first `polls` `try_wait` calls and
  `Ok(true)` after; `ScriptedClient::failing_after(polls)` answers `Err` instead of `Ok(true)`,
  and then `wait` returns. An unscripted attach is `ScriptedClient::after(0)` (exits at once,
  the 003 behavior).
- `HostCall::Attach` is still recorded when `attach` is called; `liveness` and `screens` calls made
  during the attached loop are recorded in order after it, so tests see the observations made
  while attached.

## Run loop during an attach (`src/ui/mod.rs`, `perform`)

```text
app.bell.attach_started(id)
screen.suspend()
match host.attach(handle, hint):
    Err(_)      → nothing runs
    Ok(client)  → loop:
                    match client.try_wait():
                        Ok(true)  → break
                        Err(_)    → client.wait(); break       # never take the terminal back early
                        Ok(false) → app.tick(timer.now(), services)
                                    timer.sleep(min(app.next_wake(now) or attach_check, attach_check))
screen.resume(); terminal.clear()
app.bell.detached(id, timer.now() + timing.detach_quiet)
liveness = host.liveness(); app.after_attach(id, liveness, services)   # unchanged
```

- No event is read and nothing is drawn inside the loop (003 S-13 kept: the manager consumes no
  input while the agent has the terminal).
- `app.tick` inside the loop is the same tick as in the list: same 500 ms cadence, same two host
  calls per due tick, same stop steps, same saved-state writes, and the bell.
- Notices raised while attached are shown when the list returns.
- Detach latency added by the loop: at most `attach_check` (50 ms) + one tick; the 500 ms
  attach/detach budget holds.
- `quit` cannot happen inside the loop (no event is read).
