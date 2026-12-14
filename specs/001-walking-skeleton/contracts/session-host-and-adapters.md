# Contract: Session host gateway and agent tool adapters

Covers: FR-007, FR-008, FR-009, FR-010, US2, constitution III and V.

## Session host gateway (`src/session_host.rs`)

The only module that names or invokes `tmux`. Process spawning goes through the `ProcessRunner`
trait in `src/process.rs`, the only place with `Command::new`.

### Public surface (this slice)

| Item | Meaning |
|---|---|
| `pub const SOCKET_NAME: &str = "oxherd"` | The private namespace. Every future server command passes `-L oxherd` |
| `SessionHost::new(runner, timeout)` | Production timeout: 2 s |
| `SessionHost::probe(&self, path: Option<&OsStr>) -> SessionHostStatus` | Step 1 |

### Probe behavior

1. Look up `tmux` on `path` (see "Executable lookup" below). Not found → `Unavailable(NotFound)`.
2. Run `<resolved tmux> -V` with stdin null, stdout/stderr captured, under the timeout.
3. Exit 0 → `Available { program }`. Spawn error → `SpawnFailed`. Non-zero exit or signal →
   `NonZeroExit`. Deadline passed → kill the child, `TimedOut`.

No tmux version floor in this slice. The probe starts no server and creates no session.

### Invocation rule (testable)

Every tmux invocation oxherd makes has arguments that are exactly `-V`, or start with
`-L oxherd`. In this slice only `-V` occurs.

Test: a fake `tmux` on `PATH`:

```sh
#!/bin/sh
printf '%s\n' "$*" >> "$OXHERD_FAKE_TMUX_LOG"
echo "tmux 3.4"
```

(`OXHERD_FAKE_TMUX_LOG` is read only by the fake script, never by oxherd.) After a launch through
step 4, every log line equals `-V` or starts with `-L oxherd`.

## Executable lookup (`src/search_path.rs`)

`find_executable(name: &str, path: Option<&OsStr>) -> Option<PathBuf>`

- Split `path` with `std::env::split_paths`. Skip empty and relative entries.
- Candidate `entry/name` is accepted if `fs::metadata` (follows symlinks) is a regular file and
  `rustix::fs::access(candidate, Access::EXEC_OK)` succeeds.
- First accepted candidate wins. No candidate → `None`.
- Never executes the candidate.

## Agent tool adapters (`src/adapters/`)

```rust
pub trait AgentTool {
    fn display_name(&self) -> &'static str;
    fn command(&self) -> &'static str;
}
```

| Adapter | File | `display_name` | `command` |
|---|---|---|---|
| `ClaudeCode` | `src/adapters/claude_code.rs` | `Claude Code` | `claude` |
| `Antigravity` | `src/adapters/antigravity.rs` | `Antigravity` | `antigravity` |
| `FakeTool` (`#[cfg(test)]`) | `src/adapters/mod.rs` | constructor arg | constructor arg |

- `SUPPORTED_TOOLS` lists `ClaudeCode` then `Antigravity`; this order is the order of
  `EnvironmentReport::tools` and of names in notices.
- `detect(tools, path) -> Vec<ToolPresence>` calls `find_executable(tool.command(), path)` for each.
- A tool's command name is changed in exactly one place: its adapter file.
- Later slices extend the trait with launch command, readiness, and status classification
  (Working / Waiting / Idle / Exited), plus a scripted-output fake.

## Detection matrix (test table)

| `claude` on PATH | `antigravity` on PATH | Notice |
|---|---|---|
| executable | executable | none |
| executable | missing | Antigravity one-tool notice |
| missing | executable | Claude Code one-tool notice |
| missing | missing | "No supported agent tool found" notice |
| present, mode `0644` | executable | Claude Code one-tool notice (not executable = not installed) |
| symlink to executable | executable | none |
