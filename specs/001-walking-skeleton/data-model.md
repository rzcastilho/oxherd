# Data Model: Walking Skeleton (001)

Phase 1 output for [plan.md](./plan.md). Entities come from the spec's Key Entities section.
Type names are the intended Rust names; field lists are the minimum this slice needs. On-disk
formats are fixed in [contracts/state-store.md](./contracts/state-store.md).

## LaunchEnv

Snapshot of the process environment, captured once in `main` and passed down. Never re-read from
`std::env` elsewhere (edition 2024: no `set_var` in tests).

| Field | Type | Source | Notes |
|---|---|---|---|
| `path` | `Option<OsString>` | `PATH` | Unset means no executable is found |
| `home` | `Option<OsString>` | `HOME` | Must be absolute and non-empty to resolve the state directory |
| `xdg_state_home` | `Option<OsString>` | `XDG_STATE_HOME` | Linux only; used when non-empty and absolute |

## EnvironmentReport

Result of launch steps 1 and 6.

| Field | Type | Notes |
|---|---|---|
| `session_host` | `SessionHostStatus` | Step 1. Launch stops if `Unavailable` |
| `tools` | `Vec<ToolPresence>` | Step 6. One entry per supported tool, in `SUPPORTED_TOOLS` order (Claude Code, Antigravity) |

### SessionHostStatus

| Variant | Fields | Meaning |
|---|---|---|
| `Available` | `program: PathBuf` | `tmux` found on `PATH`, executable, `tmux -V` exited 0 within 2 s |
| `Unavailable` | `reason: HostUnavailableReason`, `detail: String` | Any other outcome; `detail` is the verbatim probe output or OS error |

`HostUnavailableReason`: `NotFound` (no executable `tmux` on `PATH`), `SpawnFailed` (OS refused to
run it), `NonZeroExit(code: Option<i32>)`, `TimedOut`.

### ToolPresence

| Field | Type | Notes |
|---|---|---|
| `display_name` | `&'static str` | From the adapter: `Claude Code`, `Antigravity` |
| `command` | `&'static str` | From the adapter: `claude`, `antigravity` |
| `found` | `Option<PathBuf>` | Resolved executable path; `None` = missing |

Validation: "found" means a regular file (symlinks followed) on an absolute `PATH` entry, with
`access(X_OK)` true for the current user. The tool is never executed.

## AgentTool (adapter trait)

| Member | Signature | ClaudeCode | Antigravity |
|---|---|---|---|
| `display_name` | `fn(&self) -> &'static str` | `Claude Code` | `Antigravity` |
| `command` | `fn(&self) -> &'static str` | `claude` | `antigravity` |

Later slices add launch, readiness, and status classification to this trait. `FakeTool`
(test-only) takes both values as constructor arguments.

## StateLocation

| Field | Type | Notes |
|---|---|---|
| `dir` | `PathBuf` | Linux: `$XDG_STATE_HOME/oxherd` or `$HOME/.local/state/oxherd`; macOS: `$HOME/Library/Application Support/oxherd` |
| `state_file` | `PathBuf` | `dir/state.json` |
| `temp_file` | `PathBuf` | `dir/state.json.tmp` |
| `lock_file` | `PathBuf` | `dir/oxherd.lock` |

Validation (step 2): `dir` exists or is created, is a directory, has no group/other bits after
preparation (mode `0700` when created by oxherd), and passes `access(W_OK | X_OK)`.

## SavedState

| Field | Type | Value in this slice |
|---|---|---|
| `version` | `u32` | `1` (`CURRENT_VERSION`) |

No other fields. Projects, sessions, and settings arrive in later slices as new fields; unknown
fields in a version-1 file are ignored when loading.

### LoadOutcome (result of reading `state.json`)

| Variant | Condition | Launch behavior |
|---|---|---|
| `Missing` | File does not exist | Write default state; no notice |
| `Valid(SavedState)` | Parses, `version == 1` | Use it; write nothing |
| `Damaged { error: String }` | Read error other than not-found, empty, not JSON, not an object, `version` absent / not an unsigned integer / `0`, or v1 body fails to deserialize | Preserve aside, write default, show damaged-state notice |
| `Newer { found: u64 }` | `version > 1` | Leave file untouched, exit 1 (`StateFromNewerVersion`) |

The temp file and damaged copies are never read by the loader.

### DamagedCopy

| Field | Type | Notes |
|---|---|---|
| `path` | `PathBuf` | `dir/state.json.damaged-YYYYMMDDTHHMMSSZ[-N]`, `N` starting at 2 |
| `error` | `String` | The verbatim reason the original could not be used |

Never overwritten; never deleted by oxherd.

### WriteStep (atomic write progression)

`TempCreated → TempWritten → TempFlushed → Renamed → DirFlushed`. Interruption before `Renamed`
leaves the previous `state.json`; from `Renamed` on, the new one. Both are valid.

## InstanceGuard

| Field | Type | Notes |
|---|---|---|
| `file` | `std::fs::File` | Open handle to `oxherd.lock` holding an exclusive `flock` |
| `path` | `PathBuf` | For messages |

Lifetime: acquired in step 3, held until process end; released by the OS on any exit. The file is
never removed. Acquisition result: `Ok(InstanceGuard)`, `Err(AlreadyRunning)` on would-block,
`Err(GuardFailed { source })` on anything else.

## KeyBindings and Action

| Type | Content in this slice |
|---|---|
| `Action` | `enum Action { Quit }` |
| `KeyBindings` | `Vec<(KeyChord, Action)>` with one entry: `q` (no modifiers) → `Quit` |
| `KeyChord` | `{ code: KeyCode, modifiers: KeyModifiers }` |

Derived: the key summary line is built from `KeyBindings` as `<key> <label>` pairs separated by two
spaces. In this slice: `q Quit`. `Ctrl+C` is handled before the binding lookup, is not in
`KeyBindings`, and is not in the summary. Bindings are compile-time constants, identical on Linux
and macOS.

## Notice

| Field | Type | Notes |
|---|---|---|
| `kind` | `NoticeKind` | `MissingTools` or `DamagedState` |
| `lines` | `Vec<String>` | First line = the manager's summary; following lines = verbatim detail |
| `dismiss` | `Dismiss` | `Never` (for the run) or `OnNextNonQuitKey` |

| Kind | Created when | Dismiss |
|---|---|---|
| `MissingTools` | Step 6 finds one or both tools missing | `Never` |
| `DamagedState` | Step 5 preserved a damaged copy | `OnNextNonQuitKey` |

Order on screen (top to bottom): `DamagedState`, then `MissingTools`. Exact text in
[contracts/main-screen.md](./contracts/main-screen.md).

## LaunchError

One variant per launch-time failure; each maps to a three-part message (contract:
[contracts/cli.md](./contracts/cli.md)) and exit status 1.

| Variant | Step | Fields |
|---|---|---|
| `SessionHostUnavailable` | 1 | `reason`, `detail` |
| `StateDirUndetermined` | 2 | `detail` (which variable was missing or relative) |
| `StateDirUnusable` | 2 | `path`, `source: io::Error` |
| `AlreadyRunning` | 3 | `lock_path` |
| `GuardFailed` | 3 | `lock_path`, `source: io::Error` |
| `NotATerminal` | 4 | `stdin_is_tty: bool`, `stdout_is_tty: bool` |
| `StateFromNewerVersion` | 5 | `path`, `found: u64`, `supported: u32` |
| `StateUnusable` | 5 | `path`, `source: io::Error` (cannot preserve damaged copy or write default) |

A runtime terminal I/O failure after the screen opened is not a `LaunchError`: the terminal is
restored, a three-part message goes to stderr, and the exit status is 1.

## Launch sequence (state transitions)

```text
Start
  └─(1) probe session host ──Unavailable──▶ exit 1 (nothing on disk touched)
        └─Available
  └─(2) resolve + prepare state dir ──error──▶ exit 1
  └─(3) acquire instance guard ──WouldBlock──▶ exit 1 "already running"
                               ──other──────▶ exit 1 "guard failed"
  └─(4) stdin && stdout are terminals? ──no──▶ exit 1 (state file not read or written)
  └─(5) load state
        ├─Missing ──▶ write default
        ├─Valid   ──▶ (no write)
        ├─Damaged ──▶ rename aside, write default, queue DamagedState notice
        └─Newer   ──▶ exit 1 (file untouched)
        (any write/rename error ──▶ exit 1 StateUnusable)
  └─(6) detect tools ──▶ queue MissingTools notice if any missing
  └─(7) open main screen ──q / Ctrl+C──▶ restore terminal, exit 0
```

## Main screen state (UI)

| Field | Type | Notes |
|---|---|---|
| `notices` | `Vec<Notice>` | From steps 5 and 6 |
| `bindings` | `KeyBindings` | Defaults |
| `should_quit` | `bool` | Set by Quit or Ctrl+C |

Event handling: `Key(Press)` → Ctrl+C or bound `q` sets `should_quit`; any other key press removes
notices with `OnNextNonQuitKey`. `Resize` → redraw only. Other events → ignored (redraw is
harmless).
