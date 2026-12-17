# Contract: Diagnostics fact sources (internal interfaces)

**Feature**: `specs/015-diagnostics-view/spec.md` | Covers FR-002, FR-004 to FR-007, FR-010,
FR-013 to FR-016, and FR-019.

These are the crate-internal interfaces the view depends on. Signatures are normative. The bodies
are left to the implementation.

## 1. `diagnostics::gather`

```rust
pub fn gather(
    tools: &ToolLookup,
    probe: &dyn HostProbe,
    host: &dyn SessionGateway,
    terminal: TerminalFacts,
    location: &StateLocation,
) -> DiagnosticsReport
```

Effects, in this order, and no others:

1. `tools.lookup()` is called once. It only runs `stat` and `access` on `PATH` entries and never
   runs a tool.
2. `probe.probe()` is called once.
3. `host.liveness()` is called once, and only if step 2 returned `Available`.

Guarantees:

- It never panics, and every failure becomes a value (FR-016).
- It never writes a file, saves state, or records an activity entry (FR-013).
- It reads no environment variable, screen, final output, or file content (FR-014; guarded, see
  §6).

The UI calls it from `App::open_diagnostics(&mut self, services: &Services)` as
`gather(&services.tools, services.host_probe.as_ref(), services.host.as_ref(),
(services.terminal_facts)(), &services.location)`.

## 2. `session_host::HostProbe`

```rust
pub trait HostProbe: Debug {
    /// The launch probe again: look tmux up on PATH and run `tmux -V`, bounded by the probe timeout.
    fn probe(&self) -> SessionHostStatus;
}

pub struct PathProbe { /* runner: Box<dyn ProcessRunner>, path: Option<OsString>, timeout: Duration */ }
impl PathProbe {
    pub fn new(runner: Box<dyn ProcessRunner>, path: Option<OsString>, timeout: Duration) -> Self;
}
impl HostProbe for PathProbe { /* SessionHost::new(&*runner, timeout).probe(path.as_deref()) */ }
```

`session_host::fake::FixedProbe` answers a fixed `SessionHostStatus` and counts its calls through
shared state that a clone can read. It is the default in UI tests.

Wiring:

- `LaunchDeps.host_probe: fn(Option<OsString>) -> Box<dyn HostProbe>`. The default is
  `path_probe`, which builds `PathProbe::new(Box::new(StdProcessRunner::new()), path,
  session_host::PROBE_TIMEOUT)`.
- `run_launch` sets `Services.host_probe = (deps.host_probe)(env.path.clone())`.

## 3. `session_host::Liveness` and `FailureCause`

```rust
pub enum Liveness {
    Listing(BTreeMap<String, PaneInfo>),
    NoServer,
    Unknown(HostFailure, FailureCause),   // was Unknown(HostFailure)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCause { SpawnFailed, TimedOut, Exited(Option<i32>), Unreadable }
```

- `listing::interpret` sets the cause as in [data-model.md](../data-model.md) §5. `HostFailure`
  and its `detail` are unchanged, and existing notices and the launch check keep using them.
- `fake::ScriptedHost` gets a helper that scripts `Unknown` with a given cause. The existing
  helper (`fake.rs:161`) keeps a default cause, `FailureCause::Exited(Some(1))`.
- `SessionGateway` is unchanged. No new tmux command is added (FR-013).

## 4. `adapters::ToolLookup::tools`

```rust
impl ToolLookup {
    /// The tools this lookup searches for, in the same order as `lookup()`.
    pub fn tools(&self) -> &'static [&'static dyn AgentTool];
}
```

## 5. `activity::file::log_path`

```rust
/// Where `FileLog` writes: `<dir>/activity.log`.
pub fn log_path(dir: &Path) -> PathBuf;
```

`FileLog` builds its own path through this function, so the view and the writer cannot differ
(SC-006).

## 6. `Services` additions and guards

```rust
pub struct Services {
    // … existing fields …
    /// Runs the launch probe of the session host again, for the diagnostics view.
    pub host_probe: Box<dyn HostProbe>,
    /// What the manager knows about the terminal, given the mouse setting and the terminal's
    /// theme signal (spec 015 FR-007).
    pub terminal_facts: fn(MouseReporting, ThemeSignal) -> TerminalFacts,
}
```

- Production values: `(deps.host_probe)(env.path.clone())` and
  `diagnostics::shipped_terminal_facts`. `open_diagnostics` maps `settings.mouse_enabled` to
  `MouseReporting` and `Services.theme_signal.read()` to `ThemeSignal`, then calls it.
- Test builders (`src/ui/testing.rs`): `FixedProbe::available("/usr/bin/tmux")` and
  `shipped_terminal_facts`.
- `tests/budgets.rs`: a `PathProbe` over `StdProcessRunner` with `None` as the path, and
  `shipped_terminal_facts`.

Architecture guards (`tests/architecture.rs`):

- **New**: `diagnostics_reads_no_secrets_or_output`. Production `src/diagnostics.rs` contains none
  of `env::var`, `vars_os`, `.detail`, `Screens`, `ScreenText`, `PromptText`, `final_output`,
  `capture`, or `read_to_string`. A negative self-check sits in `scanner_helpers_behave`.
- **Unchanged and still green**:
  - `tmux_is_named_only_under_session_host`: the new code has no `"tmux"` literal outside
    `session_host`;
  - `capabilities_read_only_by_observe_and_delivery`: the mode comes through
    `status::reduced_status`;
  - `adapters_named_only_where_allowed`;
  - `status_mode_named_only_in_adapters`;
  - `activity_log_named_only_in_activity`;
  - `processes_are_spawned_only_in_process_rs`;
  - `dependencies_are_exactly_the_planned_set`;
  - `no_network_code_in_src`.
