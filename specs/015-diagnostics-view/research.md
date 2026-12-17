# Research: Diagnostics View

**Feature**: `specs/015-diagnostics-view/spec.md` | **Date**: 2026-12-17

The spec's clarification session settled every product question (keys, full/reduced rule, tool
lookup, host facts, fixed reasons, terminal facts, synchronous gathering, file paths, layout).
The Technical Context had no `NEEDS CLARIFICATION` left after reading the code. The decisions
below settle how the feature fits the existing code. Each has a rationale and the rejected
alternatives.

Code facts this research relies on (read on 2026-12-17 at commit `63be50c`):

- `ToolLookup` (`src/adapters/mod.rs`) holds `tools: &'static [&'static dyn AgentTool]` and the
  process `PATH`. `lookup()` searches again on every call through `find_executable`
  (`src/search_path.rs`). `Services.tools` holds one, built with `ToolLookup::for_sessions(env.path)`.
- `status::reduced_status(tool)` (`src/status/mod.rs`) is `!tool.capabilities().idle`. The guard
  `capabilities_read_only_by_observe_and_delivery` allows `capabilities(` only under
  `src/adapters/`, in `src/status/mod.rs`, and in `src/ui/mod.rs`.
- `SessionHost::probe(path)` (`src/session_host/mod.rs`) returns `SessionHostStatus::Available
  { program }` or `Unavailable { reason: HostUnavailableReason, detail }`. `HostUnavailableReason`
  (`src/error.rs`) is `NotFound`, `SpawnFailed`, `NonZeroExit(Option<i32>)`, or `TimedOut`.
  `Services` holds no process runner, so the UI cannot run the probe today.
- `SessionGateway::liveness()` returns `Liveness::Listing(BTreeMap<String, PaneInfo>)`, `NoServer`,
  or `Unknown(HostFailure)`. `HostFailure { what, detail }` holds only free text: the verbatim
  stderr or OS error, or `timed out after <n>s` (`src/session_host/listing.rs::interpret`).
  `Liveness::Unknown` is constructed in exactly three places: `listing.rs`, `fake.rs`, and one
  test in `src/sessions/mod.rs`.
- `StateLocation` (`src/store/mod.rs`) has `state_file = <dir>/state.json`. The activity log name
  is the private constant `FILE_NAME = "activity.log"` in `src/activity/file.rs`. The guard
  `activity_log_named_only_in_activity` allows that literal in production code only in that file.
- `Mode::FinalOutput(OutputView)` (feature 011) is the precedent for a full screen that replaces
  the list, is built once on a key press from one host read, and leaves the run loop's polls
  running. It has no scrolling.
- `render(frame, &mut App, &Services)` already mutates the app (`scroll_to_selection`). The private
  `wrap(text, width)` in `src/ui/render.rs` breaks at spaces and splits a word wider than the
  width, so long paths wrap and are never truncated.
- Guards that constrain the design: `tmux_is_named_only_under_session_host` (the `"tmux"`
  literal), `adapters_named_only_where_allowed`, `status_mode_named_only_in_adapters`,
  `dependencies_are_exactly_the_planned_set`, and `no_network_code_in_src`.

---

## R-01 Where the report is built: a new `src/diagnostics.rs` module

**Decision**: A new library module, `src/diagnostics.rs`, holds the report types
(`DiagnosticsReport`, `ToolEntry`, `HostEntry`, `SessionCount`, `UnknownReason`, `TerminalFacts`,
and `FileLocations`), the pure `gather(...)` function, and `DiagnosticsReport::lines()`. That
method gives the exact text lines before wrapping. `gather` takes explicit collaborators
(`&ToolLookup`, `&dyn HostProbe`, `&dyn SessionGateway`, `TerminalFacts`, `&StateLocation`) and
not `&Services`, so the module does not depend on `ui`.

**Rationale**:

- A pure module makes every line testable without a terminal (Principle II).
- A file-level architecture guard can then prove what the module never reads (R-10).
- It keeps `src/ui/mod.rs`, which is already 21k lines, from growing by the report logic. The UI
  only adds the mode, the keys, and the drawing.

**Alternatives considered**:

- *Building the report inside `src/ui/mod.rs`*: rejected. It is harder to guard, and it mixes
  fact gathering with key handling.
- *A `src/diagnostics/` directory*: rejected (YAGNI). One file of about 300 lines plus tests is
  enough.

## R-02 Tool rows: `ToolLookup::lookup` plus `reduced_status`, zipped in order

**Decision**:

- Add one accessor, `ToolLookup::tools(&self) -> &'static [&'static dyn AgentTool]`.
- `gather` zips `tools()` with `lookup()`. Both follow the same order, which is `SESSION_TOOLS` in
  production.
- Each row's mode is `status::reduced_status(tool)`: `true` gives reduced and `false` gives full.
- The row reads `found` from `ToolPresence`. `Some(path)` gives installed with the path, and `None`
  gives missing with `presence.command`.

**Rationale**:

- This is the same lookup the new-session form uses (spec clarification 3), and the same rule as
  the row's `reduced status` note (clarification 2).
- No tool is named, and `capabilities(` is not written in the new module, so both guards stay
  green.
- Tests inject a reduced Antigravity through `ToolLookup::new(&[...], Some(path))`. They do this in
  test modules, where the adapter names are allowed. That covers SC-002's four presence
  combinations times two modes.
- `ToolLookup` lists the tools at type level, so zipping cannot misalign.

**Alternatives considered**:

- *Adding a `reduced` field to `ToolPresence`*: rejected. It changes a type that the notices and
  the form use, for a fact only this view needs.
- *Using `(services.adapter)(ToolId)` for the mode*: rejected. It needs a `ToolId` parsed back
  from `presence.id`, and it breaks the injection path for reduced-mode tests. In production both
  give `Antigravity::SHIPPED`.

## R-03 Host availability: an injected `HostProbe` that runs the launch probe again

**Decision**:

- Add the trait `session_host::HostProbe: Debug { fn probe(&self) -> SessionHostStatus; }`.
- Add the production `session_host::PathProbe { runner: Box<dyn ProcessRunner>, path:
  Option<OsString>, timeout: Duration }`. Its `probe` is `SessionHost::new(runner,
  timeout).probe(path)`, which is the exact launch call.
- Add the test double `session_host::fake::FixedProbe`. It returns a fixed status and counts its
  calls through shared state.
- Add the field `Services.host_probe: Box<dyn HostProbe>`.
- Add `LaunchDeps.host_probe: fn(Option<OsString>) -> Box<dyn HostProbe>`. Its default builds a
  `PathProbe` with `StdProcessRunner::new()`, the process `PATH`, and `PROBE_TIMEOUT`.

**Rationale**:

- FR-004 requires "the `tmux -V` probe that launch uses". Reusing `SessionHost::probe` keeps one
  implementation.
- The probe stays inside `src/session_host/`, so Principle III ("only the session host gateway
  module talks to tmux") and the `"tmux"` guard hold.
- Injection lets tests script `Unavailable` with every reason without a real process. The
  `ScriptedRunner` that `session_host` tests already use returns `RunError::TimedOut` at once. That
  makes the timed-out case deterministic and sleep-free (SC-004).

**Alternatives considered**:

- *Storing the launch probe result and showing it*: rejected. The spec requires running the probe
  again at open (US2 scenario 3: "removed or stopped answering after the manager started").
- *Adding a probe method to `SessionGateway`*: rejected. The gateway is bound to one tmux program
  path found at launch. The probe must search `PATH` again, as launch does.
- *A closure field*: rejected. `Services` derives `Debug`, and a trait object with `Debug` follows
  the existing pattern (`DirProbe`, `PollTimer`).

## R-04 Session count: `liveness()`, with a typed failure cause on `Liveness::Unknown`

**Decision**:

- Change `Liveness::Unknown(HostFailure)` to `Liveness::Unknown(HostFailure, FailureCause)`.
- Add the new enum `session_host::FailureCause { SpawnFailed, TimedOut, Exited(Option<i32>),
  Unreadable }`. `listing::interpret` sets it from the `RunError` or the exit status it already
  has. `Unreadable` is the case where the exit is 0 but the lines do not parse.
- The view maps it to the closed reason set: `SpawnFailed` gives `could not be run`, `TimedOut`
  gives `timed out`, `Exited(Some(n))` gives `exited with code n`, `Exited(None)` gives `exited
  abnormally`, and `Unreadable` gives `exited with code 0` (assumption A-P2).
- The count is `Listing(map)` → `map.len()`. The map is keyed by session name, so a session with
  several panes counts once. `NoServer` gives `0 (no server running)`. The existing "no current
  target" answer is already `Listing(empty)`, so it gives `0`.
- When the probe is not `Available`, `liveness()` is not called. The count is then `unknown` with
  the probe's reason (FR-005).

**Rationale**:

- FR-016 needs a reason from a closed set, and FR-014 forbids raw tmux text. `HostFailure.detail`
  is raw text, and its spawn errors and stderr cannot be told apart reliably.
- The typed cause is decided where the `RunError` is still known.
- The variant is constructed in only three places, and about a dozen match arms add `, _`. The
  compiler finds every one. Existing users of `failure` (notices, launch) are unchanged.
- `liveness()` stays the only listing call (FR-013), with its existing timeout. The private socket
  is the `oxherd` namespace, so sessions outside it are never seen (FR-006).

**Alternatives considered**:

- *Adding a `cause` field to `HostFailure`*: rejected. It touches 34 struct literals across
  create, attach, remove, screens, and output, which have no consumer for it (YAGNI).
- *Parsing `HostFailure.detail` (for example the `timed out after` prefix)*: rejected. It is
  fragile, and it cannot tell OS error text from stderr.
- *A new `SessionGateway::count()` method running `list-panes` again*: rejected. It duplicates
  `interpret`. It adds a trait method to three implementations. It contradicts clarification 4,
  "through the existing `liveness` listing".

## R-05 Terminal facts: one injected `fn(MouseReporting, ThemeSignal) -> TerminalFacts`

**Decision**:

- `TerminalFacts { color: ColorSupport, mouse: MouseReporting, theme: ThemeSignal }`.
- `ColorSupport` is `Available`, `Unavailable`, or `NotChecked`. `MouseReporting` is `On` or `Off`.
  `ThemeSignal` is `Light`, `Dark`, or `None`.
- `Services.terminal_facts: fn(MouseReporting, ThemeSignal) -> TerminalFacts`. Production uses
  `diagnostics::shipped_terminal_facts`, which returns `NotChecked` with the mouse and theme it is
  given. The UI reads the mouse setting and `Services.theme_signal` (amended 2026-12-17, after
  main added the mouse setting and the System theme).
- Line text: color `available` / `unavailable` / `not checked (oxherd draws with 256 colors)`; mouse
  `on` / `off (keyboard only)`; theme `light` / `dark` / `none (using dark)`.

**Rationale**:

- Clarification 5 and FR-007 require no new probe, and one source that later features (004/001
  and 004/002) fill without changing the view.
- A `fn` pointer matches `Services.terminal_size` and `Services.adapter`, and it is `Debug`.
- The enums make an omitted line unrepresentable (FR-009).

**Alternatives considered**:

- *A trait object*: rejected. There is no state, and a `fn` is simpler.
- *Reading `COLORTERM`, `TERM`, or `COLORFGBG` in `src/diagnostics.rs`*: rejected. FR-014 forbids
  environment values there. The theme signal reaches the view through the UI's existing
  `ThemeSignal`, which already reads `COLORFGBG`.

## R-06 File paths: from `Services.location`, with the log name exported by `activity::file`

**Decision**:

- The saved-state line is `location.state_file`.
- The activity-log line is `activity::file::log_path(&location.dir)`. This new `pub fn` returns
  `dir.join(FILE_NAME)`, and `FileLog` uses it for its own path.
- Neither file is checked for existence.

**Rationale**:

- FR-010 and SC-006 require the path that the sink and the log actually use. One function keeps
  them identical by construction.
- The guard `activity_log_named_only_in_activity` stays unchanged.

**Alternatives considered**:

- *Writing `dir.join("activity.log")` in the diagnostics module*: rejected. It breaks the guard,
  and it could drift from the log's real name.

## R-07 UI integration: `Mode::Diagnostics(DiagnosticsView)`, after the 011 precedent

**Decision**:

- `Mode::Diagnostics(DiagnosticsView { report, scroll: usize, page: usize })`. The struct derives
  `Debug, Clone, PartialEq, Eq`, like the other mode payloads.
- `Action::Diagnostics` is a remappable action whose default key is `i`, with the label
  `Diagnostics` (amended 2026-12-17: main made every action remappable). Browse dispatch calls `open_diagnostics(services)`, which calls `gather` once and
  sets the mode.
- In `Mode::Diagnostics`, `handle_key` acts on these keys only:
  - `Esc` or a key bound to Diagnostics sets `Mode::Browse`;
  - `Up` or `k` sets `scroll -= 1`, and `Down` or `j` sets `scroll += 1`;
  - `PageUp` sets `scroll -= page`, and `PageDown` sets `scroll += page`.
  Every other key falls through to nothing. `Ctrl+C` is handled before the match, as today.
- Notices stay as they are, as in `Mode::FinalOutput`.
- `render`: the list area draws `wrap`ped `report.lines()` from `scroll`. Render stores `page =
  area.height` (at least 1) and clamps `scroll` to `lines - height`. The summary state is the new
  `SummaryState::Diagnostics`, which gives `↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back`.
- Close sets only `mode`. `selected`, `offset`, and the projects' fold state live outside the mode
  and are never touched, so FR-011 holds by construction. The tick and poll paths already run in
  every mode, and `Mode::FinalOutput` proves that.

**Rationale**:

- The pattern is proven by feature 011.
- Gathering inside `handle_key` puts the first draw in the same event-loop turn (FR-015, SC-004).
- Clamping at render is the only place that knows the area height. That handles resizes and tiny
  terminals (FR-017).

**Alternatives considered**:

- *An overlay over the list*: rejected. Clarification 9 says full screen.
- *Background gathering with pending facts*: rejected by clarification 6.
- *Keeping the scroll as a logical line across resizes*: rejected (YAGNI). The wrapped-line index,
  clamped, keeps the content reachable. The edge case only asks that the view redraws to fit and
  that closing returns the selection.

## R-08 Browse key summaries gain `i Diagnostics` before Quit

**Decision**: In all six browse summaries of `KeyBindings::summary_for` (`BrowseEmpty`, `Browse`,
`BrowseRunning`, `BrowseExited`, `BrowseUnassigned`, and `BrowseUnassignedExited`), insert
`self.pair(Action::Diagnostics)` just before `self.pair(Action::Quit)`. The
`w Next waiting` prefix is unchanged.

**Rationale**: FR-001 and US4 scenario 6. Using `pair` keeps the text tied to the binding.

**Alternatives considered**: *Only the non-empty browse states*: rejected. Clarification 1 says
"including the empty list".

**Consequence**: The existing exact-string assertions on these summaries in `src/ui/keys.rs`, and
the render snapshots that show a browse bottom row, change. They are listed under "Changed checks"
in plan.md.

## R-09 Line layout (exact text before wrapping)

**Decision**: See [contracts/diagnostics-view.md](./contracts/diagnostics-view.md) §2. The layout
is a title, four section headers in the fixed order, and two-space-indented fact lines. A
`label: value` form is used throughout. An empty line separates sections. The tool label is
`display_name`. No line contains the literal word pair that the `"tmux"` guard watches, because
the program path comes from `SessionHostStatus::Available { program }`.

**Rationale**:

- Exact strings let snapshot and line tests be strict.
- `label: value` matches the wording in the spec (`status detection: full`, `theme signal:
  none (using dark)`).

## R-10 Privacy enforcement (FR-014, SC-005)

**Decision**:

- *By types*: `DiagnosticsReport` holds no `HostFailure`, `detail`, screen, preview,
  `PromptText`, or environment value. Reasons are `UnknownReason` variants.
- *By guard*: a new architecture test, `diagnostics_reads_no_secrets_or_output`, fails if
  production `src/diagnostics.rs` contains any of `env::var`, `vars_os`, `.detail`, `Screens`,
  `ScreenText`, `PromptText`, `final_output`, `capture`, or `read_to_string`. It comes with a
  negative self-check in `scanner_helpers_behave`.
- *By test*: an integration test runs with a credential-like variable in the environment and fake
  tools that print a marker. It asserts that neither appears in the rendered view.

**Rationale**: Principle VI. The view gathers facts from many sources, so the type-level and
file-level guards keep a later change from leaking.

## R-11 Verification strategy

**Decision**:

- **Unit** (`src/diagnostics.rs`):
  - line text for every `ToolEntry`, `HostEntry`, `SessionCount`, `UnknownReason`, and
    `TerminalFacts` variant;
  - `gather` with fake tools in a `TempDir` PATH, covering the 2×2 presence combinations × the
    full and reduced modes, plus a non-executable file;
  - `FixedProbe`, and `ScriptedHost` liveness answers for each `FailureCause`;
  - `shipped_terminal_facts` lines;
  - the file paths equal `location.state_file` and `activity::file::log_path(&location.dir)`.
- **Unit** (`src/session_host/listing.rs`): the cause for spawn, timeout, non-zero code, signal,
  and unparsable output. `PathProbe` over `ScriptedRunner` returns exactly the
  `SessionHost::probe` results.
- **UI rig** (`src/ui/mod.rs`):
  - open and close with `Esc` and `i`;
  - selection, offset, and fold unchanged;
  - ignored keys do nothing (Enter, `S`, `X`, `n`, `p`, `q`, `Ctrl+]`), and `Ctrl+C` quits;
  - host calls equal `[Liveness]`, or are empty when unavailable, and the probe is called once;
  - no `MemorySink` save and no `MemoryLog` entry;
  - a tick while open still applies;
  - the selected session removed while open falls to the next row;
  - the empty list opens.
- **Render snapshots** (`src/ui/render.rs`): 80×24 and 40×10. The 40×10 one is scrolled to the
  bottom with PgDn and clamps. Resize keeps the view. Both summaries are checked.
- **Keys** (`src/ui/keys.rs`): `i` is bound, and the browse summaries contain `i Diagnostics`
  before `q Quit`.
- **Integration** (`tests/diagnostics.rs`, real tmux on a private socket, `TempEnv`):
  - three sessions give `sessions: 3`;
  - no server gives `0 (no server running)`;
  - sessions on another private socket are not counted;
  - the secrets-and-markers check.
- **E2E** (`tests/tui_e2e.rs`): the built binary in a throwaway tmux server. `i` shows
  `Diagnostics`, and `Esc` returns to the same main screen.

**Rationale**: Principles I and II. Every FR and SC maps to an exit-code check
([quickstart.md](./quickstart.md) §2).

## Out of autonomous scope

Nothing. Every requirement is verified by automated tests in the container. macOS runs the same
suite in the CI matrix (`.github/workflows/ci.yml`), and that run is not a task. The view adds no
platform-specific code.
