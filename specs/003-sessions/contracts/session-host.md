# Contract: Session host gateway and process primitives

Covers: FR-008, FR-009, FR-014, FR-015, FR-016, FR-020, FR-023, FR-025, FR-026, FR-028, FR-029,
FR-034, FR-035.

Delta over [001 session-host-and-adapters contract](../../001-walking-skeleton/contracts/session-host-and-adapters.md).
The probe (`tmux -V`, step 1 of launch) is unchanged. Decisions are in [research.md](../research.md)
S-02 … S-14, S-19, S-20.

## Ownership rules

- Only `src/session_host/` names `"tmux"` or builds tmux arguments (architecture test).
- Only `src/process.rs` calls `Command::new` (architecture test, unchanged).
- Every server command starts with `-L <socket>`; `<socket>` is `"oxherd"` in production and a
  per-test name in in-process tests (`LaunchDeps.socket_name`).
- Every tmux child runs with `env_clear()` + the injected environment (`LaunchEnv.agent_env`)
  minus `TMUX` and `TMUX_PANE` (`ChildEnv::Exactly`). No environment **value** is ever placed in
  argv or written to a file.

## `SessionGateway` trait

```rust
pub trait SessionGateway: Debug {
    /// list-panes -a (S-09). Never fails: failures are Liveness::Unknown.
    fn liveness(&self) -> Liveness;
    /// Creation chain (S-04 … S-06, S-14). Ok carries the pane pid (> 1).
    fn create(&self, request: &CreateRequest) -> Result<Created, HostFailure>;
    /// kill-session -t =<handle>. "can't find session" counts as Ok.
    fn remove(&self, handle: &Handle) -> Result<(), HostFailure>;
    /// Config chain + set hint + attach-session -t =<handle>, foreground, inherited stdio.
    fn attach(&self, handle: &Handle, hint: &str) -> Result<(), HostFailure>;
}
```

`TmuxGateway { runner, foreground, program: PathBuf, socket: String, env: Vec<(OsString,
OsString)>, timeout: Duration }` is the production implementation (`timeout` = 2 s, the 001 probe
timeout, for every call except `attach`). `ScriptedHost` (test-only, `src/session_host/fake.rs`)
records calls and returns scripted answers.

## Commands (exact argv after `tmux`)

`<cfg>` is the configuration chain of research S-06, each element a separate argv entry and
commands separated by the argv entry `;`. `<names>` is the space-joined list of `agent_env` names
except `TERM`, `TMUX`, `TMUX_PANE`, sorted. `<esc(x)>` escapes a trailing `;` as `\;` (S-08) and,
for the hint, `#` as `##` (S-14).

| Operation | argv |
|---|---|
| list | `-L <socket> list-panes -a -F #{session_name}\t#{pane_pid}\t#{pane_dead}` |
| global names (create, step 1) | `-L <socket> show-environment -g` — stdout parsed for names only (`NAME=…` or `-NAME`); "no server" → empty list |
| create (step 2) | `-L <socket> -f /dev/null [set-environment -g -u <NAME> ;]… <cfg> ; set-option -g update-environment <names> ; new-session -d -s <handle> -c <esc(dir)> -x <cols> -y <rows> -P -F #{pane_pid} -- /bin/sh -c exec "$0" <tool path> ; set-option -t =<handle>: @oxherd_hint <esc(hint)>` |
| remove | `-L <socket> kill-session -t =<handle>` |
| attach | `-L <socket> -f /dev/null <cfg> ; set-option -t =<handle>: @oxherd_hint <esc(hint)> ; attach-session -t =<handle>` |

`hint` = `Ctrl+] Detach  <session name> · <project name>`.

## Answers

| Operation | Outcome |
|---|---|
| list | exit 0 and every line `<name>\t<pid>\t<0|1>` → `Listing`; exit ≠ 0 with stderr starting `no server running on ` or `error connecting to ` → `NoServer`; otherwise `Unknown { what: "list the running agents", detail }` (`detail` = stderr verbatim, else stdout, else OS error / `timed out after 2s`) |
| create | exit 0 and stdout first line a decimal pid > 1 → `Created { pid }`; else `HostFailure { what: "start the agent in the session host", detail }` — when the exit was 0 but the pid is missing or ≤ 1, the gateway removes `=<handle>` before returning the failure |
| remove | exit 0, or stderr contains `can't find session` → Ok; else `HostFailure { what: "remove the session from the session host", detail }` |
| attach | the client exited (any status) → Ok; spawn error → `HostFailure { what: "attach to the session", detail }` |

`Liveness::state_of(handle)`: `Listing` with the handle and `dead = 0` → `Alive(pid)`; `Listing`
without it, or with `dead = 1`, or `NoServer` → `Ended`; `Unknown` → `Unknown`.

## Process primitives (`src/process.rs`)

| Item | Contract |
|---|---|
| `ChildEnv` | `Inherit` (001 probe) or `Exactly(Vec<(OsString, OsString)>)` |
| `ProcessRunner::run(program, args, env, timeout)` | 001 behavior plus `env`; stdin null, output captured |
| `ForegroundRunner::run_foreground(program, args, env) -> io::Result<ExitStatus>` | stdin/stdout/stderr inherited, waits without timeout |
| `GroupSignals::hangup(pid)` / `kill(pid)` | `kill_process_group(pid, HUP / KILL)`; `pid ≤ 1` → `Err(InvalidInput)` without a syscall; `ESRCH` → `Ok(Gone)`; else `Err(os error)` |

## Session lifecycle against the host

| Moment | Calls |
|---|---|
| Launch (step 5b) | `liveness()` once |
| `n` | none (tool lookup and limit only) |
| Confirm form | `liveness()` → `create()`; on uncommitted save: `signals.kill(pid)` → `remove()` |
| Poll (every `timing.poll` while any session is Working or stopping) | `liveness()` once |
| Attach | `attach()`; then `liveness()` once |
| Stop / Delete confirmed | `liveness()`; Alive(pid) → `signals.hangup(pid)`; after grace → `signals.kill(pid)`; Delete after Ended → `remove()` when the listing still shows the handle |
| Quit, crash, kill of the manager | none |

## Test doubles and isolation

- `ScriptedHost`: scripted `Liveness` sequence and create/remove/attach results; records every
  call (`Vec<HostCall>`), including the full `CreateRequest`.
- `RecordingSignals`: records `(pid, signal)`; scripted results.
- `HostGuard` (tests/common): unique socket per test, `kill-server` on drop (also on panic);
  binary tests set `TMUX_TMPDIR` to a temp dir owned by the test.
- A recording `ProcessRunner` wrapper captures every argv of every tmux call in the sentinel test
  (FR-008): the sentinel value must appear in none of them.
