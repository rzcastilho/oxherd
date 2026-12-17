# Data Model: Diagnostics View

**Feature**: `specs/015-diagnostics-view/spec.md` | **Date**: 2026-12-17

The report types are in-memory only. The report is never saved. `state.json` gains only the
`diagnostics` key binding, at format 12 (spec amendment 2026-12-17). The report exists only while `Mode::Diagnostics` is the current mode, and it is
dropped with the mode (spec Key Entities, "never saved").

## 1. `DiagnosticsReport` (`src/diagnostics.rs`)

A point-in-time snapshot built once by `gather` when a Diagnostics key (`i` by default) is pressed in Browse.

| Field | Type | Source | Rule |
|-------|------|--------|------|
| `tools` | `Vec<ToolEntry>` | `ToolLookup::tools()` zipped with `ToolLookup::lookup()` | One entry per tool, in `SESSION_TOOLS` order in production (FR-002). Never empty in production. |
| `host` | `HostEntry` | `HostProbe::probe()`, then `SessionGateway::liveness()` only when the probe gives `Available` | FR-004, FR-005, FR-013 |
| `terminal` | `TerminalFacts` | `Services.terminal_facts(mouse, theme)` | FR-007 to FR-009 |
| `files` | `FileLocations` | `Services.location` | FR-010 |

Derives: `Debug, Clone, PartialEq, Eq`, because it sits inside `Mode`, which derives them.

Method `lines(&self) -> Vec<String>`: the exact unwrapped lines of
[contracts/diagnostics-view.md](./contracts/diagnostics-view.md) §2. It is pure and does no I/O.

## 2. `ToolEntry`

| Field | Type | Rule |
|-------|------|------|
| `display_name` | `&'static str` | `AgentTool::display_name()` (`Claude Code`, `Antigravity`) |
| `presence` | `ToolState` | see below |
| `detection` | `DetectionMode` | `Reduced` when `status::reduced_status(tool)`, else `Full`. Set for missing tools too (FR-003, US1 scenario 4). |

`ToolState`:

- `Installed(PathBuf)`: the path `find_executable` returned, which is a regular file the user can
  execute.
- `Missing { command: &'static str }`: `AgentTool::command()` (`claude`, `agy`). This includes a
  file that exists without execute permission (edge case "not runnable").

`DetectionMode`:

- `Full` gives `status detection: full`.
- `Reduced` gives `status detection: reduced (no Waiting or Idle)`.

## 3. `HostEntry`

| Field | Type | Rule |
|-------|------|------|
| `availability` | `HostAvailability` | from `SessionHostStatus` |
| `count` | `SessionCount` | from `Liveness`, or derived from the probe reason when unavailable |

`HostAvailability`:

- `Available(PathBuf)`, from `SessionHostStatus::Available { program }`.
- `Unavailable(UnknownReason)`, from `SessionHostStatus::Unavailable { reason, .. }`. The
  `detail` is dropped and never stored (FR-014).

`SessionCount`:

- `Sessions(usize)`: `Liveness::Listing(map)` gives `map.len()`, the distinct session names on the
  private socket (FR-005, FR-006). The "no current target" answer is `Listing(empty)`, which gives
  `Sessions(0)`.
- `NoServer`: `Liveness::NoServer`.
- `Unknown(UnknownReason)`: `Liveness::Unknown(_, cause)` gives `UnknownReason::from(cause)`. When
  the availability is `Unavailable(r)`, the count is `Unknown(r)` and `liveness()` is never called.

Invariant: `availability == Unavailable(_)` implies `count == Unknown(_)`. It is never
`Sessions(0)` (US2 scenario 3).

State gathering order (clarification 4):

```text
probe() ── Available(p) ──► liveness() ── Listing(m) ──► Sessions(m.len())
   │                            ├──────── NoServer ───► NoServer
   │                            └──────── Unknown(_, c) ► Unknown(c.into())
   └── Unavailable{reason} ──► count = Unknown(reason.into())   (no liveness call)
```

## 4. `UnknownReason` (closed set, FR-016)

| Variant | Text | From `HostUnavailableReason` | From `FailureCause` |
|---------|------|------------------------------|---------------------|
| `NotFoundOnPath` | `not found on PATH` | `NotFound` | (none) |
| `TimedOut` | `timed out` | `TimedOut` | `TimedOut` |
| `CouldNotRun` | `could not be run` | `SpawnFailed` | `SpawnFailed` |
| `ExitedWithCode(i32)` | `exited with code N` | `NonZeroExit(Some(N))` | `Exited(Some(N))`, `Unreadable` → `ExitedWithCode(0)` (A-P2) |
| `ExitedAbnormally` | `exited abnormally` | `NonZeroExit(None)` | `Exited(None)` |

A fact shown as unknown reads `unknown (<text>)`, for example `unknown (timed out)` (FR-015).

## 5. `FailureCause` (`src/session_host/mod.rs`, new)

Why the listing command gave no usable answer, without its text. It is the second field of the
changed variant `Liveness::Unknown(HostFailure, FailureCause)`.

| Variant | Set by `listing::interpret` when |
|---------|----------------------------------|
| `SpawnFailed` | `Err(RunError::Spawn(_))` |
| `TimedOut` | `Err(RunError::TimedOut)` |
| `Exited(Option<i32>)` | non-zero exit that is neither "no server" nor "no current target"; `output.status.code()` |
| `Unreadable` | exit 0 but `parse_panes` returned `None` |

Derives: `Debug, Clone, Copy, PartialEq, Eq`. Existing readers of `Liveness::Unknown` ignore it
(`Unknown(failure, _)`).

## 6. `TerminalFacts` (`src/diagnostics.rs`)

| Field | Type | Variants → text |
|-------|------|-----------------|
| `color` | `ColorSupport` | `Available` → `available`; `Unavailable` → `unavailable`; `NotChecked` → `not checked (oxherd draws with 256 colors)` |
| `mouse` | `MouseReporting` | `On` → `on`; `Off` → `off (keyboard only)` |
| `theme` | `ThemeSignal` | `Light` → `light`; `Dark` → `dark`; `None` → `none (using dark)` |

Derives: `Debug, Clone, Copy, PartialEq, Eq`.

The production source is `shipped_terminal_facts(mouse, theme) -> TerminalFacts`, which returns
`{ NotChecked, mouse, theme }` (FR-007, US3 scenario 4). The UI passes `On` or `Off` from the
mouse setting and `Light`, `Dark`, or `None` from `Services.theme_signal`. Every field is always present, so no line
can be omitted (FR-009).

## 7. `FileLocations`

| Field | Type | Rule |
|-------|------|------|
| `state` | `PathBuf` | `location.state_file` (`<dir>/state.json`) |
| `activity_log` | `PathBuf` | `activity::file::log_path(&location.dir)` (`<dir>/activity.log`) |

Neither is checked on disk (FR-010, US3 scenario 6). Paths are shown as the manager uses them,
without redaction (spec Assumptions).

## 8. `DiagnosticsView` (`src/ui/mod.rs`) and `Mode::Diagnostics`

| Field | Type | Rule |
|-------|------|------|
| `report` | `DiagnosticsReport` | built once on open and never refreshed (FR-015) |
| `scroll` | `usize` | index of the first wrapped line drawn. Keys change it with saturating arithmetic. Render clamps it to `wrapped.len().saturating_sub(height)`. |
| `page` | `usize` | rows of the last drawn content area, at least 1. Written by render and read by PgUp/PgDn. Starts at 1. |

Mode transitions:

```text
Browse ──(Diagnostics key)──► Diagnostics{report: gather(..), scroll: 0, page: 1}
Diagnostics ──(Esc | Diagnostics key)──► Browse          (selected, offset, folds untouched)
Diagnostics ──(↑/k ↓/j PgUp PgDn)──► Diagnostics (scroll changes only)
Diagnostics ──(Ctrl+C)──► quit                (existing force-quit, before the mode match)
Diagnostics ──(any other key)──► Diagnostics  (no change, no notice dismissed)
```

A Diagnostics key in any other mode keeps its current meaning there. It is a typed character in inputs and forms, and
it cancels or does nothing in confirmations and the final output view, as today (FR-001).

## 9. Changed existing types

| Type | Change |
|------|--------|
| `adapters::ToolLookup` | `+ pub fn tools(&self) -> &'static [&'static dyn AgentTool]` |
| `session_host::Liveness` | `Unknown(HostFailure)` → `Unknown(HostFailure, FailureCause)` |
| `session_host` | `+ trait HostProbe`, `+ struct PathProbe`; `fake.rs`: `+ FixedProbe` (`cfg(test)` or test-support, like `ScriptedHost`) |
| `activity::file` | `+ pub fn log_path(dir: &Path) -> PathBuf`, used by `FileLog` |
| `ui::Services` | `+ host_probe: Box<dyn HostProbe>`, `+ terminal_facts: fn(MouseReporting, ThemeSignal) -> TerminalFacts` |
| `launch::LaunchDeps` | `+ host_probe: fn(Option<OsString>) -> Box<dyn HostProbe>` (default `path_probe`) |
| `ui::Mode` | `+ Diagnostics(DiagnosticsView)` |
| `ui::keys::Action` | `+ Diagnostics` (label `Diagnostics`, stored id `diagnostics`, default key `i`; remappable) |
| `store` | format 11 → 12: a format-11 file gets `diagnostics` on the first free key of `i`, `I`, `F1`–`F12` |
| `ui::keys::SummaryState` | `+ Diagnostics` |
