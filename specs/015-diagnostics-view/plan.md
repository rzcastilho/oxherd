# Implementation Plan: Diagnostics View

**Branch**: `feature/015-diagnostics-view` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/015-diagnostics-view/spec.md` (breakdown
`specs/autonomous/breakdown/005-observability/002-diagnostics-view.md`, id 002)

## Summary

> **Amended 2026-12-17** after the rebase onto main: Diagnostics is a remappable action with
> default key `i` (state format 12), and the terminal facts report the mouse setting and the
> `COLORFGBG` theme signal. See the spec's amendment. The plan below is kept as written.

Pressing `i` while browsing opens a full-screen, read-only **Diagnostics** view. It shows what the
manager sees on this machine:

- each supported agent tool, installed (with its path) or missing, and its status detection mode
  (full or reduced);
- whether the session host is available, and how many sessions its private `oxherd` socket holds;
- what the manager knows about the terminal (color, mouse reporting, and the theme signal);
- the paths of `state.json` and `activity.log`.

`Esc` or `i` closes the view. The list comes back with the same selection, scroll offset, and
folds. Polls, saves, the activity log, and the bell continue in the background.

The technical approach ([research.md](./research.md)) has these parts:

1. **New pure module `src/diagnostics.rs`** (R-01):
   - the report types and `gather(tools, probe, host, terminal, location)`;
   - `DiagnosticsReport::lines()`, which gives the exact text of
     [contracts/diagnostics-view.md](./contracts/diagnostics-view.md) §2.
   It names no tool, reads no `capabilities(` (it uses `status::reduced_status`), and contains no
   `"tmux"` literal.
2. **Tools** (R-02): add `ToolLookup::tools()`. `gather` zips it with `ToolLookup::lookup()`, the
   same lookup the new-session form uses. The mode is `reduced_status(tool)`.
3. **Host availability** (R-03): a new `session_host::HostProbe` trait. The production `PathProbe`
   runs the launch probe again (`SessionHost::probe`). It is injected as `Services.host_probe` and
   built by `LaunchDeps.host_probe`. `fake::FixedProbe` is the test double.
4. **Session count** (R-04): one existing `SessionGateway::liveness()` call. It is made only when
   the probe gives `Available`. `Liveness::Unknown` gains a typed `FailureCause`, so a failed
   listing maps to a fixed reason without the raw tmux text (FR-014, FR-016).
5. **Terminal facts** (R-05): `Services.terminal_facts: fn(MouseReporting, ThemeSignal) -> TerminalFacts`. The shipped source
   returns `not checked` with the mouse and theme the UI passes in (amended). No terminal query is added.
6. **Files** (R-06): `location.state_file`, and the new `activity::file::log_path(&location.dir)`,
   which `FileLog` uses too.
7. **UI** (R-07, R-08):
   - `Mode::Diagnostics(DiagnosticsView { report, scroll, page })`;
   - `Action::Diagnostics` bound to `i`;
   - a scroll-only key handler;
   - rendering in the list area with the existing `wrap`, with the scroll clamped at render;
   - `SummaryState::Diagnostics`;
   - `i Diagnostics` before Quit in the six browse summaries.

The feature adds no crate, no setting, no saved-state field, no tmux command, and no file write.

These assumptions were taken in planning. Each is the conservative or most defensible option,
and the rejected alternatives are in research.md:

- **A-P1** (R-04): `Liveness::Unknown` becomes a two-field variant `(HostFailure, FailureCause)`.
  - *Rejected*: a `cause` field on `HostFailure` (34 literal sites with no consumer), and parsing
    `detail` (fragile, and it cannot tell OS text from stderr).
- **A-P2** (R-04): A listing that exits 0 but cannot be parsed reads `unknown (exited with code
  0)`. This keeps the reason inside FR-016's closed set, and it is literally true.
  - *Rejected*: `could not be run`, which would be false because the command did run.
- **A-P3** (contract §2): When the host is unavailable, the probe's reason appears on both lines,
  `availability: unavailable (<reason>)` and `sessions: unknown (<reason>)`. FR-005 requires a
  reason on the count, and the same reason on the availability line tells the developer why.
  - *Rejected*: a bare `unavailable`, which hides the cause that the launch error would have given.
- **A-P4** (R-07): Scroll position is a wrapped-line index, clamped at render. After a resize, the
  same index is shown if it is still valid.
  - *Rejected*: tracking a logical line across re-wraps (YAGNI). The edge case only asks for a
    redraw that fits and keeps the selection on close.
- **A-P5** (R-07): Notices are left as they are while the view is open, as in the 011 final output
  view. No key in the view dismisses them.
- **A-P6** (R-02): The detection mode is read from the `ToolLookup`'s own adapters, not from
  `Services.adapter`. In production both are `SUPPORTED_TOOLS` / `ToolId::adapter`, which give the
  same `Antigravity::SHIPPED`. Tests inject a reduced adapter through `ToolLookup::new`.
- **A-P7** (R-03): The probe uses `PROBE_TIMEOUT` and the listing uses the gateway's timeout. A
  host that hangs blocks the UI for at most those timeouts, about 2 s each, as clarification 6
  accepts. Tests use a `ScriptedRunner` that returns `RunError::TimedOut` at once, so no test
  sleeps.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`.

**Primary Dependencies**: no new or changed crates (Constitution VI;
`dependencies_are_exactly_the_planned_set` is unchanged).

- Existing crates: `ratatui 0.30` (`Paragraph`, `TestBackend`), `rustix 1` (already used by
  `find_executable`), `serde 1`, and `serde_json 1`. The dev dependency `tempfile 3` is unchanged.
- Runtime: `tmux` 3.x (the `-V` probe and `list-panes -a`, both existing) and `git` (untouched).
  No new tmux or git command.

**Storage**: N/A. The report lives in memory only, inside `Mode::Diagnostics`, and is dropped on
close. `state.json` and `activity.log` are only named, never opened or checked (FR-010, FR-013).

**Testing**: `cargo test --all-targets`. The full map is in [quickstart.md](./quickstart.md) §2.

Unit tests:

- `src/diagnostics.rs`:
  - line text for every variant;
  - `gather` over a `TempDir` PATH with fake executables, covering 4 presence combinations × the
    full and reduced modes, plus a non-executable file;
  - `FixedProbe` and `ScriptedHost` for every `SessionCount` and `UnknownReason`;
  - instant `RunError::TimedOut`;
  - the shipped terminal facts;
  - the file paths.
- `src/session_host/listing.rs`: `failure_cause_*` for spawn, timeout, code, signal, and
  unparsable output.
- `src/session_host/mod.rs`: `PathProbe` equals `SessionHost::probe` over `ScriptedRunner`.
- `src/activity/file.rs`: `FileLog` writes to `log_path(dir)`.
- `src/ui/keys.rs`: the `i` binding, and the six browse summaries with `i Diagnostics` before
  Quit.
- `src/ui/mod.rs`: `diagnostics_*` rig tests:
  - open from every browse state, including the empty list;
  - inert in other modes;
  - close with `Esc` and `i` keeps selection, offset, and folds;
  - ignored keys, and `Ctrl+C` quits;
  - host calls are exactly `[Liveness]`, or `[]` when unavailable, and the probe is called once;
  - no save and no activity entry;
  - a tick applies while open;
  - the selected session is removed while open;
  - drawn in the same turn.
- `src/ui/render.rs`:
  - snapshots at 80×24 and 40×10 (first page, after `PgDn`, and the clamped last page);
  - resize re-wrap;
  - the summary row.

Integration tests:

- New `tests/diagnostics.rs` (real tmux on private sockets, `TempEnv`):
  - 3 sessions give `sessions: 3`;
  - no server gives `0 (no server running)`;
  - sessions on another socket are not counted;
  - the credential and marker check through `LaunchEnv.agent_env` (no `set_var`, because
    `unsafe` is forbidden).
- `tests/tui_e2e.rs`: `i_opens_diagnostics_and_esc_returns`, which runs the built binary.
- `tests/architecture.rs`: the new guard `diagnostics_reads_no_secrets_or_output`, with a negative
  self-check in `scanner_helpers_behave`.

**Changed checks**: existing assertions that change because of FR-001:

- The exact browse-summary strings in `src/ui/keys.rs` tests (the `"… q Quit"` literals at
  about lines 427 to 584) gain `i Diagnostics  ` before `q Quit`.
- Every render snapshot or `tests/tui_e2e.rs` screen constant (`SCREEN_40X7`, `SCREEN_50X7`, and
  similar) whose bottom row is a browse summary gets the new text.

Constructor and pattern updates:

- These constructors gain `host_probe` and `terminal_facts`: `Services` in `src/ui/testing.rs`,
  `services_for` in `src/ui/mod.rs`, and `tests/budgets.rs`; `LaunchDeps` in the test helpers of
  `src/launch.rs`.
- `tests/common/mod.rs` uses `..LaunchDeps::default()`, so it needs no edit.
- Patterns on `Liveness::Unknown(x)` become `Unknown(x, _)`: about 12 arms in `src/ui/mod.rs`,
  `src/launch.rs`, `src/sessions/`, and `src/session_host/`.

**Target Platform**: Linux (the `autonomous` container) and macOS (the CI `macos-latest` runner).
The new code has no `cfg(target_os)`. `find_executable` and the probe already work on both.

**Project Type**: a single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- **Key feedback within 100 ms** (SC-004): with a host that answers at once, gathering is one PATH
  scan of 2 tools, one `tmux -V`, and one `list-panes`. These are milliseconds, and they run in the
  same `handle_key` call, so the next draw shows the view. With a hanging host, the existing
  timeouts bound the wait (A-P7). That case is accepted by clarification 6 and verified without
  sleeping.
- **Idle CPU under 2% and memory flat**: the view gathers once, holds about 20 short strings, and
  does nothing per tick beyond the existing polls. It is dropped on close.
- **Status change visible within 2 s** and **attach within 500 ms**: unchanged. Polls run while
  the view is open (FR-019). Attach is not reachable from the view.
- The existing `tests/budgets.rs` checks still pass with the two new `Services` fields.
- The 100 ms key budget of the open key has an automated check (constitution Technology Stack):
  `tests/budgets.rs` → `diagnostics_view_opens_within_100ms` times `handle_event` of `i` plus the
  first draw at 80×24, with a real `tmux -V` and a real `list-panes` on a private socket, and
  judges the fastest of three opens with the existing `assert_key_budget`.

**Constraints**:

- Read-only (FR-013): the view never writes a file or state, sends no input, and makes only two
  host calls.
- No secrets or output (FR-014): this is enforced by the types (no `HostFailure` or detail in the
  report) and by the new guard.
- Only `src/session_host/` talks to tmux (Principle III). Only `src/process.rs` spawns processes.
- No network, no `unsafe`, and no `unwrap`, `expect`, or `panic` in library code.

**Scale/Scope**: 2 tools and up to 10 sessions (`Services.limit`). The change spans:

- 1 new source file (`src/diagnostics.rs`);
- 9 changed source files: `src/lib.rs`, `src/adapters/mod.rs`, `src/session_host/mod.rs`,
  `src/session_host/listing.rs`, `src/session_host/fake.rs`, `src/activity/file.rs`,
  `src/launch.rs`, `src/ui/mod.rs`, and `src/ui/render.rs`;
- also changed: `src/ui/keys.rs`, `src/ui/testing.rs`, and the `Liveness::Unknown` arms in
  `src/sessions/mod.rs` and `src/sessions/unassigned.rs`;
- 1 new test file (`tests/diagnostics.rs`), and 3 changed test files (`tests/architecture.rs`,
  `tests/budgets.rs`, and `tests/tui_e2e.rs`, plus its screen constants in `tests/common/mod.rs`).

## Constitution Check

*GATE: checked before Phase 0 research and re-checked after Phase 1 design. Result: PASS on both
passes, with one recorded deviation from Principle II (Complexity Tracking, first row).*

### I. Autonomous-Executable Work

- [x] Every check runs in the container without a person. It uses fake tool executables in a
  `TempDir` PATH, `FixedProbe`, `ScriptedHost`, `ScriptedRunner`, private tmux sockets, and
  `TestBackend`.
- [x] Every FR and SC maps to an automated check whose result is an exit code (quickstart §2).
- [x] There is no real TTY, authenticated tool, network, credential, or GUI. The "credential" in
  US5 is a fake string passed through `LaunchEnv`.
- [x] There is no new toolchain or system dependency, so `.autonomous.toml` is unchanged.
- [x] Every open point is settled by the recorded assumptions A-P1 to A-P7. Nothing blocks a task.
- [x] No work needs a human. The "Out of autonomous scope" section below says so explicitly.

### II. Test-First, Deterministic Verification

- [x] Each behavior has a test that fails before the change. Today `i` is unbound, there is no
  `Mode::Diagnostics`, `gather` and `log_path` do not exist, and `Liveness::Unknown` has no cause.
  The guard and absence tests that pass when written are the recorded deviation (Complexity
  Tracking, first row).
- [x] No wall clock and no sleep. The timeout case uses a `ScriptedRunner` that returns
  `RunError::TimedOut` at once. Tool presence uses a `TempDir` PATH, not the host's PATH.
- [x] The UI is tested without a terminal. Keys are fed to `handle_key` in the rig, and drawing is
  checked by `TestBackend` snapshots at 80×24 and 40×10.
- [x] N/A for recorded detection samples: no classification changes. The mode comes from the
  declared `capabilities().idle` through `reduced_status`, which existing tests already cover.
- [x] Real-tmux tests use `TmuxTestServer` private sockets and `TempEnv`, both removed on drop.

### III. Sessions Outlive the Manager

- [x] The view never touches a session. Its only host calls are `tmux -V` and `list-panes -a`,
  which are read-only. A failure becomes a value, so it cannot crash the manager.
- [x] It uses only the private socket through the existing `TmuxGateway`, so the user's other tmux
  sessions are never listed (FR-006).
- [x] Only `src/session_host/` talks to tmux. `PathProbe` lives there, and `src/diagnostics.rs`
  reaches tmux only through the `HostProbe` and `SessionGateway` traits.
- [x] N/A for atomic saved-state writes: the view writes no state. The existing writes by
  background polls are unchanged.

### IV. Isolated and Safe Workspaces

- [x] N/A: the view creates, inspects, and deletes no workspace, and runs no git command.
  `src/workspace/` is untouched.
- [x] N/A for case-insensitive path handling: the view compares no paths. It only shows the paths
  that `find_executable` and `StateLocation` produce.

### V. Self-Contained Tool Adapters

- [x] No adapter changes. The view reads the display name, the command, and the declared Idle
  capability through the `AgentTool` trait and `status::reduced_status`. It never names a tool,
  so `adapters_named_only_where_allowed` and `status_mode_named_only_in_adapters` stay green.
- [x] The fake adapter stays the default in tests. Reduced-mode cases inject adapters through
  `ToolLookup::new` in test modules.
- [x] N/A for "unknown status resolves to Working": status classification is untouched.

### VI. Local, Private, and Minimal

- [x] No network, listener, or telemetry. The `no_network_code_in_src` guard stays green.
- [x] No credentials, environment values, prompt text, or agent output are shown. The report types
  exclude them, and the new guard `diagnostics_reads_no_secrets_or_output` enforces it (FR-014).
  Nothing is logged by the view.
- [x] N/A for owner-only saved state: the view writes no file. File modes are unchanged.
- [x] N/A for Quick prompt: no input is sent.
- [x] No new crate. Scope stays within the spec: no repair action, refresh key, CLI report, or
  terminal probe (FR-007, FR-013, spec Assumptions).

### VII. Portable, Disciplined Rust

- [x] The toolchain stays pinned in `mise.toml`, and the edition stays pinned in `Cargo.toml`.
- [x] No new `cfg(target_os)`. The state directory comes from the existing `src/platform.rs`.
- [x] No `unsafe` (`unsafe_code = "forbid"`). Tests avoid `std::env::set_var`, which is unsafe in
  edition 2024.
- [x] No `unwrap` or `expect` in library code. Scroll arithmetic saturates, the height conversion
  uses `max(1)`, and every fact failure is a value.
- [x] The deliverable stays a single binary with the same runtime dependencies.

### Quality gates

- [x] `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-targets`, and `cargo build --release` are the done criteria (quickstart §1).
- [x] Tests leave no residue. `TempDir`, `TempEnv`, and `TmuxTestServer` clean up on drop, and the
  quickstart residue check confirms it.

**Post-design re-check (after Phase 1)**: PASS.

- The contracts add one screen with its keys, one trait (`HostProbe`), one enum (`FailureCause`),
  two `Services` fields, and two accessors. None writes state or touches workspaces.
- The design adds one architecture guard and changes no existing guard.
- No dependency is added.
- The deviation from Principle II is recorded in Complexity Tracking (first row). The other rows
  are design choices with rejected alternatives, recorded for review.

## Project Structure

### Documentation (this feature)

```text
specs/015-diagnostics-view/
├── plan.md              # This file
├── research.md          # Phase 0: decisions R-01..R-11, out-of-scope note
├── data-model.md        # Phase 1: DiagnosticsReport, ToolEntry, HostEntry, SessionCount,
│                        # UnknownReason, FailureCause, TerminalFacts, FileLocations, DiagnosticsView
├── quickstart.md        # Phase 1: gates, requirement→check map, scenarios A–F
├── contracts/
│   ├── diagnostics-view.md     # keys, exact lines, drawing, summaries, snapshot sizes
│   └── diagnostics-sources.md  # gather, HostProbe/PathProbe/FixedProbe, Liveness+FailureCause,
│                               # ToolLookup::tools, activity::file::log_path, Services fields, guards
├── checklists/          # (from specify/clarify)
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── diagnostics.rs       # NEW: report types, gather(), lines(), shipped_terminal_facts + unit tests
├── lib.rs               # + pub mod diagnostics;
├── adapters/mod.rs      # + ToolLookup::tools()
├── activity/file.rs     # + pub fn log_path(dir); FileLog uses it
├── launch.rs            # LaunchDeps.host_probe (default path_probe); Services.host_probe,
│                        # Services.terminal_facts wired; Unknown(failure, _) pattern
├── session_host/
│   ├── mod.rs           # + FailureCause, Liveness::Unknown(HostFailure, FailureCause),
│   │                    # + trait HostProbe, + PathProbe
│   ├── listing.rs       # interpret() sets FailureCause + failure_cause_* tests
│   └── fake.rs          # + FixedProbe; Unknown helper takes/defaults a cause
├── sessions/
│   ├── mod.rs           # test literal gains a cause
│   └── unassigned.rs    # Unknown(..) pattern
└── ui/
    ├── mod.rs           # Mode::Diagnostics(DiagnosticsView), open_diagnostics, key handling,
    │                    # Services fields, Unknown(failure, _) arms, diagnostics_* rig tests
    ├── keys.rs          # Action::Diagnostics ('i'), SummaryState::Diagnostics, browse summaries
    ├── render.rs        # render_diagnostics (wrap + clamp scroll + page), summary_state, snapshots
    └── testing.rs       # service builders: host_probe FixedProbe, terminal_facts shipped

tests/
├── diagnostics.rs       # NEW: real tmux private sockets: count, no server, other socket, no secrets
├── architecture.rs      # + diagnostics_reads_no_secrets_or_output (+ self-check)
├── budgets.rs           # Services literal gains host_probe, terminal_facts; + diagnostics_view_opens_within_100ms
├── tui_e2e.rs           # + i_opens_diagnostics_and_esc_returns; browse screens gain i Diagnostics
└── common/mod.rs        # screen constants with the new browse summary
```

**Structure Decision**: This is the existing single-crate layout: the `src/` library plus binary,
and the `tests/` integration tests. The feature adds one module file, `src/diagnostics.rs`,
directly under the existing `src/`, next to `src/session_counts.rs` and `src/search_path.rs`. It
adds one integration test file, `tests/diagnostics.rs`, under the existing `tests/`.

All the changed directories exist today:

- `src/adapters/`, `src/activity/`, `src/session_host/`, `src/sessions/`, and `src/ui/`;
- `tests/` and `tests/common/`.

These are not touched:

- `src/workspace/`, `src/store/`, `src/status/` (only `reduced_status` is called), and
  `src/projects/`;
- `tests/samples/`.

## Out of autonomous scope

Nothing. Every requirement is verified by automated tests in the container. macOS runs the same
suite in the CI matrix (`.github/workflows/ci.yml`), which is not a task. A subjective review of
the wording or the layout is not required by the spec, so it is not listed.

## Complexity Tracking

One deviation from Principle II ("MUST fail before the change"), in the first row. The other rows
are design choices recorded because simpler alternatives were rejected:

| Choice | Why Needed | Simpler Alternative Rejected Because |
|--------|------------|--------------------------------------|
| **Deviation (Principle II)**: guard and absence tests that pass when written. They are `diagnostics_reads_no_secrets_or_output`, `sessions_on_another_socket_are_not_counted`, `view_shows_no_env_values_or_agent_output`, `diagnostics_writes_no_state_and_no_activity`, and `diagnostics_ignores_other_keys`. The last one passes for the non-`i` keys only once the mode exists, so it fails at first only to compile. | Each asserts an absence (no forbidden name, no leaked value, no write, no reaction) that holds before the code that could break it exists. They guard FR-006, FR-012 to FR-014, and SC-005 against later regressions. The guard gets a negative self-check in `scanner_helpers_behave` that fails when the scanner misses a violating sample. | Dropping them: the absence requirements would have no automated check. Writing a leaking stub only so the tests fail first: it adds production code that no requirement asks for and is deleted again. |
| `Liveness::Unknown(HostFailure, FailureCause)` (R-04, A-P1) | FR-016 needs a reason from a closed set, and FR-014 forbids raw tmux text. Only `listing::interpret` still knows the `RunError` or the exit code. | A `cause` field on `HostFailure`: 34 struct literals across create, attach, remove, screens, and output, with no consumer. Parsing `detail`: fragile, and it cannot tell OS error text from stderr. A new `SessionGateway::count()`: it duplicates `interpret`, it touches 3 implementations, and it contradicts "the existing `liveness` listing". |
| New `Services.host_probe: Box<dyn HostProbe>` (R-03) | FR-004 requires running the launch probe again at open. `Services` has no process runner, and the probe must stay in `src/session_host/` (Principle III). | Reusing the launch result: it cannot show a host that disappeared after launch (US2 scenario 3). A probe method on `SessionGateway`: the gateway is bound to the tmux path found at launch, but the probe must search `PATH` again. |
| New `Services.terminal_facts: fn(MouseReporting, ThemeSignal) -> TerminalFacts` (R-05, amended) | FR-007 requires one injected source that later features fill, and US3 scenarios 2 and 3 need injected values. | Hard-coding the three lines in the renderer: the injected-facts scenarios could not be tested, and 004/001 and 004/002 would have to change the view. |
| `ToolLookup::tools()` accessor (R-02) | The mode must come from the same adapters that the lookup searches. Tests inject a reduced Antigravity through `ToolLookup::new`. | A `reduced` field on `ToolPresence`: it changes a type that the notices and the form share, for one view. `Services.adapter` by `ToolId`: it breaks injection and needs the id parsed back. |
| Scroll state clamped in `render` (R-07, A-P4) | Only render knows the area height, which is needed for PgUp/PgDn and for clamping after a resize (FR-017). | Clamping in `handle_key` with `terminal_size()`: it duplicates the layout math (notices and summary rows) and drifts from the real area. |
