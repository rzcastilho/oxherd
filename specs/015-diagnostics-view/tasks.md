---

description: "Task list for Diagnostics View"
---

# Tasks: Diagnostics View

**Input**: Design documents from `/specs/015-diagnostics-view/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (diagnostics-view.md, diagnostics-sources.md), quickstart.md

**Tests**: Requested. The spec (FR-001 to FR-019, SC-001 to SC-007) and the constitution (II, test-first) require them. In each phase, write the test tasks first and see them fail (or fail to compile) before the implementation tasks. The exception is the guard and absence tests marked "passes when written": they are the Principle II deviation recorded in plan.md Complexity Tracking (first row).

**Organization**: Tasks are grouped by user story. The report is built section by section (tools, host, terminal and files), so the screen (US4) needs the sections of US1 to US3. See Dependencies.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5, from spec.md
- Paths are relative to the repository root.
- `data-model.md` citations use the form `Entity.field`. The canonical constraint lives there. Tasks do not repeat it.
- Exact line text is in contracts/diagnostics-view.md §2 and §4. Signatures are in contracts/diagnostics-sources.md.

## Path Conventions

Single Rust crate (library plus binary): `src/`, `tests/`. One new module file, `src/diagnostics.rs`, and one new test file, `tests/diagnostics.rs`. No new crate, setting, saved-state field, tmux command, or file write (plan.md Summary). `state.json` keeps its format version.

---

## Phase 1: Setup

**Purpose**: Know the baseline before any change.

- [X] T001 Run the four gates from quickstart.md §1 at the repository root (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). All four must exit 0 before any edit. If one fails, stop and report it.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The plumbing every story reads: the typed listing failure cause, `ToolLookup::tools()`, `log_path`, the host probe, the report data types, and the two new `Services` fields. No view and no behavior change yet.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T002 Write the `failure_cause_*` tests in `src/session_host/listing.rs` (`mod tests`): a spawn error gives `FailureCause::SpawnFailed`, `RunError::TimedOut` gives `TimedOut`, a non-zero exit with a code gives `Exited(Some(n))`, a signal exit gives `Exited(None)`, and exit 0 with unparsable output gives `Unreadable`. Match on `Liveness::Unknown(_, cause)`. They must fail to compile before T003. Causes are defined in `data-model.md` (`FailureCause.SpawnFailed`, `FailureCause.TimedOut`, `FailureCause.Exited`, `FailureCause.Unreadable`).
- [X] T003 Add `pub enum FailureCause` (derives `Debug, Clone, Copy, PartialEq, Eq`) and change `Liveness::Unknown(HostFailure)` to `Liveness::Unknown(HostFailure, FailureCause)` in `src/session_host/mod.rs`. Set the cause in `interpret` in `src/session_host/listing.rs` per `data-model.md` `FailureCause` (A-P1; `HostFailure` and its `detail` stay unchanged). In `src/session_host/fake.rs`, make the existing `Unknown` helper (about line 161) default to `FailureCause::Exited(Some(1))` and add a helper that takes a cause. Then let the compiler find every `Liveness::Unknown(x)` arm and change it to `Unknown(x, _)`: `src/session_host/mod.rs`, `src/session_host/listing.rs`, `src/sessions/mod.rs` (the test literal gains a cause), `src/sessions/unassigned.rs`, `src/launch.rs`, and the arms in `src/ui/mod.rs`. No behavior change. Depends on T002.
- [X] T004 [P] In `src/adapters/mod.rs`, add a test that `ToolLookup::tools()` returns the same tools, in the same order, that `lookup()` reports. Then add `pub fn tools(&self) -> &'static [&'static dyn AgentTool]` to `ToolLookup` (contracts/diagnostics-sources.md §4).
- [X] T005 [P] In `src/activity/file.rs`, add the test `file_log_writes_to_log_path` (the first entry creates `log_path(dir)` in a `TempDir`). Then add `pub fn log_path(dir: &Path) -> PathBuf` (`<dir>/activity.log`) and make `FileLog` build its own path through it (contracts/diagnostics-sources.md §5, R-06). The `"activity.log"` literal stays in this file only (`activity_log_named_only_in_activity`).
- [X] T006 In `src/session_host/mod.rs`, add `pub trait HostProbe: Debug { fn probe(&self) -> SessionHostStatus; }` and `pub struct PathProbe` with `PathProbe::new(runner, path, timeout)` (contracts/diagnostics-sources.md §2). First write the test `path_probe_matches_session_host_probe`: over a `ScriptedRunner` (`src/process.rs`) for `Available`, not found, spawn failure, non-zero exit, and `RunError::TimedOut`, `PathProbe::probe` equals `SessionHost::probe` with the same path. `probe` is `SessionHost::new(&*runner, timeout).probe(path.as_deref())`. Depends on T003.
- [X] T007 In `src/session_host/fake.rs`, add `FixedProbe`: `FixedProbe::available(program)`, `FixedProbe::unavailable(reason)`, and a call counter in shared state that a clone can read (like `ScriptedHost`). Add a test that the counter counts calls across clones. Depends on T006.
- [X] T008 Create `src/diagnostics.rs` and add `pub mod diagnostics;` to `src/lib.rs`. Define the terminal types and the closed reason set per `data-model.md`: `TerminalFacts.color` (`ColorSupport`), `TerminalFacts.mouse` (`MouseReporting`), `TerminalFacts.theme` (`ThemeSignal`), each with its text; `shipped_terminal_facts() -> TerminalFacts` returning `NotChecked`, `Off`, `None` (FR-007); and `UnknownReason` (text per `UnknownReason`, and `From<HostUnavailableReason>` and `From<FailureCause>`, with `FailureCause.Unreadable` mapped to `ExitedWithCode(0)` per A-P2). A fact reads `unknown (<text>)`. Tests first, in the same file: `unknown_reason_text_*` (all five variants and both conversions) and `shipped_terminal_facts_are_not_checked_off_none`. The module must not name a tool, read `capabilities(`, or contain a `"tmux"` literal. Depends on T003.
- [X] T009 In `src/diagnostics.rs`, add the report data types only (no logic yet), per `data-model.md`: `DiagnosticsReport.tools`, `DiagnosticsReport.host`, `DiagnosticsReport.terminal`, `DiagnosticsReport.files`; `ToolEntry.display_name`, `ToolEntry.presence` (`ToolState`), `ToolEntry.detection` (`DetectionMode`); `HostEntry.availability` (`HostAvailability`), `HostEntry.count` (`SessionCount`); `FileLocations.state`, `FileLocations.activity_log`. Derive `Debug, Clone, PartialEq, Eq` on the report types, because they sit inside `Mode`. Depends on T008.
- [X] T010 In `src/ui/mod.rs`, add `pub host_probe: Box<dyn HostProbe>` and `pub terminal_facts: fn() -> TerminalFacts` to `Services`, and the same two fields to `services_for`. In `src/ui/testing.rs`, give every `Services` builder `FixedProbe::available("/usr/bin/tmux")` and `shipped_terminal_facts`. Depends on T007, T009.
- [X] T011 [P] In `src/launch.rs`, add `host_probe: fn(Option<OsString>) -> Box<dyn HostProbe>` to `LaunchDeps`, with the default `path_probe` (`PathProbe::new(Box::new(StdProcessRunner::new()), path, session_host::PROBE_TIMEOUT)`). In `run_launch`, set `Services.host_probe = (deps.host_probe)(env.path.clone())` and `Services.terminal_facts = diagnostics::shipped_terminal_facts`. Add the two fields to the `LaunchDeps` literals in the test helpers of this file. `tests/common/mod.rs` needs no edit (`..LaunchDeps::default()`). Depends on T010.
- [X] T012 [P] In `tests/budgets.rs`, add `host_probe` (a `PathProbe` over `StdProcessRunner` with `None` as the path) and `terminal_facts` (`shipped_terminal_facts`) to the `Services` literal. No assertion changes. Depends on T010.

**Checkpoint**: `cargo build --all-targets` and `cargo test --all-targets` are green. No view exists, and no existing behavior changed.

---

## Phase 3: User Story 1 - See which agent tools the manager found (Priority: P1) 🎯 MVP

**Goal**: The report says, for each supported tool, installed (with its path) or missing (with its command), and its detection mode, full or reduced, even for a missing tool.

**Independent Test**: With fake executables on a `TempDir` PATH (one tool present, one absent) and a reduced Antigravity injected through `ToolLookup::new`, `gather_tools` and the tool lines read installed or missing and full or reduced as expected (quickstart scenario A).

### Tests for User Story 1 (write first, they must fail)

- [X] T013 [US1] In `src/diagnostics.rs` (`mod tests`), write: `gather_tools_*` (a `TempDir` PATH with fake executables: the four presence combinations, and a file with mode `0644` that stays missing); `gather_detection_mode_*` (a `ToolLookup::new` with a reduced Antigravity, over the same four combinations, so SC-002 is 8 cases; a missing tool still has a mode, US1 scenario 4); and `tool_lines_*` (the exact text of contracts/diagnostics-view.md §2: `  <name>: installed at <path>`, `  <name>: missing (<command> not found on PATH)`, and the `    status detection: …` line, in `SESSION_TOOLS` order). Tests may name adapters. They must fail to compile before T014.

### Implementation for User Story 1

- [X] T014 [US1] In `src/diagnostics.rs`, implement `pub fn gather_tools(tools: &ToolLookup) -> Vec<ToolEntry>` and `pub fn tool_lines(tools: &[ToolEntry]) -> Vec<String>`. Zip `ToolLookup::tools()` with `ToolLookup::lookup()` (R-02). Set `ToolEntry.presence` from the lookup result (`ToolState.Installed` carries the found path, `ToolState.Missing` carries `AgentTool::command()`), `ToolEntry.display_name` from `AgentTool::display_name()`, and `ToolEntry.detection` from `status::reduced_status(tool)` (`DetectionMode.Full`, `DetectionMode.Reduced`), set for missing tools too (FR-003). Name no tool and do not write `capabilities(`. Depends on T013.

**Checkpoint**: User Story 1 passes `cargo test --lib diagnostics::`. The tool rows are correct for all 8 combinations.

---

## Phase 4: User Story 2 - Check the session host and the namespace (Priority: P1)

**Goal**: The report says whether the host is available (with the tmux path) and how many sessions the private `oxherd` socket holds. An unavailable host gives an unknown count with a fixed reason, never 0.

**Independent Test**: On a private tmux socket with 3 sessions, the host entry reads available and `3`. With a probe that is `Unavailable`, it reads unavailable and `unknown (<reason>)`, and no `Liveness` call is made (quickstart scenario B).

### Tests for User Story 2 (write first, they must fail)

- [X] T015 [US2] In `src/diagnostics.rs` (`mod tests`), write: `gather_host_available_*` and `gather_host_unavailable_*` (`FixedProbe`, every `HostUnavailableReason`; the `detail` never stored, `HostAvailability.Unavailable`); `gather_count_*` (`ScriptedHost` liveness: `Listing` counts distinct session names and `Listing(empty)` gives 0, `NoServer`, and `Unknown` for each `FailureCause`, `SessionCount.Sessions`, `SessionCount.NoServer`, `SessionCount.Unknown`); the invariant that an unavailable host gives `Unknown(reason)` and `ScriptedHost::calls()` holds no `Liveness` call (A-P3); `timed_out_probe_and_listing_read_unknown_timed_out` (a `ScriptedRunner` returning `RunError::TimedOut` at once, no sleep); `one_failed_fact_leaves_the_rest`; `host_lines_*` (`  availability: available at <program>`, `unavailable (<reason>)`, and `  sessions: …`, with no `detail` text anywhere). They must fail to compile before T017.
- [X] T016 [P] [US2] Create `tests/diagnostics.rs` (real tmux on private sockets, `TempEnv`, `TmuxTestServer` from `tests/common/mod.rs`): `counts_sessions_on_the_private_socket` (3 sessions give `3`), `no_server_reads_zero_no_server_running` (kill the server), and `sessions_on_another_socket_are_not_counted` (2 more sessions on a second private socket; passes when written, FR-006). Use a `PathProbe` on the `TempEnv` PATH that holds the real tmux and a `TmuxGateway` on the first socket, and call `diagnostics::gather_host` and `HostEntry` lines. Depends on T015 only for the names it calls.

### Implementation for User Story 2

- [X] T017 [US2] In `src/diagnostics.rs`, implement `pub fn gather_host(probe: &dyn HostProbe, host: &dyn SessionGateway) -> HostEntry` and `pub fn host_lines(host: &HostEntry) -> Vec<String>`. Call `probe.probe()` once. Only when it returns `Available`, call `host.liveness()` once and map it to `HostEntry.count` (data-model.md state-gathering order). Map `SessionHostStatus::Unavailable { reason, .. }` to `HostEntry.availability` with `UnknownReason::from(reason)` and drop `detail`. Show the same reason on the availability and sessions lines. No other host call, no write (FR-013). Depends on T015.

**Checkpoint**: User Stories 1 and 2 pass `cargo test --lib diagnostics::` and `cargo test --test diagnostics`.

---

## Phase 5: User Story 3 - Read terminal capabilities and file locations (Priority: P2)

**Goal**: The report shows the terminal facts exactly, and the two file paths built from the same location the store and the log use.

**Independent Test**: With injected facts `{Available, On, Light}`, the lines read `color: available`, `mouse reporting: on`, `theme signal: light`. The shipped facts give the three fixed lines. With an empty state directory, the file lines equal `location.state_file` and `log_path(&location.dir)`, and the directory stays empty (quickstart scenario C).

### Tests for User Story 3 (write first, they must fail)

- [X] T018 [US3] In `src/diagnostics.rs` (`mod tests`), write: `terminal_lines_*` (every variant of `TerminalFacts.color`, `TerminalFacts.mouse`, and `TerminalFacts.theme`, and no line omitted, FR-009); the three exact production lines from `shipped_terminal_facts()` (SC-007); `file_paths_equal_sink_and_log_paths` (a temporary `StateLocation`, `FileLocations.state` and `FileLocations.activity_log`); and that the state directory stays empty after the call (US3 scenario 6). They must fail to compile before T019.

### Implementation for User Story 3

- [X] T019 [US3] In `src/diagnostics.rs`, implement `pub fn terminal_lines(facts: &TerminalFacts) -> Vec<String>`, `pub fn file_locations(location: &StateLocation) -> FileLocations` (`FileLocations.state` from `location.state_file`, `FileLocations.activity_log` from `activity::file::log_path(&location.dir)`), and `pub fn file_lines(files: &FileLocations) -> Vec<String>`. Do not check whether either file exists (FR-010). Depends on T018.

**Checkpoint**: All three report sections are correct in isolation.

---

## Phase 6: User Story 4 - Open and close the view without losing place (Priority: P1)

**Goal**: `i` opens the full-screen view from any browse state, the view wraps and scrolls, and `Esc` or `i` returns the list unchanged. Nothing else acts, nothing is written, and the browse summaries show `i Diagnostics`.

**Independent Test**: In the rig, select a session, press `i`, press `Esc` (and in a second run `i`), and assert the selection, offset, and folds are unchanged, the host calls are exactly `[Liveness]`, and no save and no activity entry happened (quickstart scenario D).

### Tests for User Story 4 (write first, they must fail)

- [X] T020 [US4] In `src/diagnostics.rs` (`mod tests`), write the assembly tests: `lines_match_the_contract_layout` (the full list of contracts/diagnostics-view.md §2, including the empty lines and section order), `gather_calls_in_order_and_only_these` (`FixedProbe` called once, `ScriptedHost::calls()` is `[Liveness]`, or empty when the probe is unavailable), and `gather_never_writes` (an empty `TempDir` stays empty). They must fail to compile before T021.
- [X] T021 [US4] In `src/diagnostics.rs`, implement `pub fn gather(tools, probe, host, terminal, location) -> DiagnosticsReport` (contracts/diagnostics-sources.md §1) from `gather_tools`, `gather_host`, the terminal facts, and `file_locations`, and `DiagnosticsReport::lines(&self) -> Vec<String>` from `tool_lines`, `host_lines`, `terminal_lines`, and `file_lines` with the title and section headers of §2. No panic, no `unwrap`, no `expect`. Depends on T014, T017, T019, T020.
- [X] T022 [US4] Tests in `src/ui/keys.rs` (`mod tests`): `i_is_bound_to_diagnostics` (plain `i` only, no modifier) and `browse_summaries_show_diagnostics_before_quit` (all six browse summaries, and the `w Next waiting  ` prefix kept), plus `diagnostics_summary_text` (`↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back`). Change the existing exact `"… q Quit"` literals (about lines 427 to 584) to include `i Diagnostics  ` before `q Quit`, as listed in contracts/diagnostics-view.md §4. They must fail before T023.
- [X] T023 [US4] In `src/ui/keys.rs`, add `Action::Diagnostics` (label `Diagnostics`, bound to plain `i` in `KeyBindings::default`) and `SummaryState::Diagnostics`. Insert `self.pair(Action::Diagnostics)` just before `self.pair(Action::Quit)` in the six browse summaries of `summary_for` (R-08). Depends on T022.
- [X] T024 [P] [US4] Update the existing checks that show a browse summary on the bottom row (the "Changed checks" in plan.md): the snapshot expectations in `src/ui/render.rs` tests, the screen constants in `tests/common/mod.rs` (`SCREEN_40X7`, `SCREEN_50X7`, and any other whose last row is a browse summary), and the matching assertions in `tests/tui_e2e.rs`. Use the exact text of contracts/diagnostics-view.md §4. Run `cargo test --all-targets` and fix each remaining browse-summary mismatch. Depends on T023.
- [X] T025 [US4] Rig tests in `src/ui/mod.rs` (test module, `FixedProbe`, `ScriptedHost`, `MemorySink`, `MemoryLog`): `diagnostics_opens_from_every_browse_state` (including the empty list), `diagnostics_key_is_inert_outside_browse` (forms, inputs, confirmations, and the final output view keep their meaning of `i`), `diagnostics_close_keeps_selection_offset_and_folds` (a table: selected session, project header, Unassigned row, and empty list; closed with `Esc` and again with `i`), `diagnostics_close_after_selected_session_removed`, `diagnostics_ignores_other_keys` (Enter, `S`, `X`, `n`, `p`, `q`, `f`, `r`, `a`, `w`, `Ctrl+]`; passes for those keys once the mode exists), `diagnostics_ctrl_c_quits`, `diagnostics_makes_only_probe_and_listing_calls` (host calls `[Liveness]`, or `[]` when unavailable, and the probe called once), `diagnostics_writes_no_state_and_no_activity` (passes when written), `diagnostics_tick_applies_while_open` (a status change and a save happen while the mode stays `Diagnostics`), and `diagnostics_drawn_in_same_turn` (draw right after `handle_key`). They must fail to compile before T026. Depends on T010, T023.
- [X] T026 [US4] In `src/ui/mod.rs`, add `DiagnosticsView` (`DiagnosticsView.report`, `DiagnosticsView.scroll`, `DiagnosticsView.page`; derives `Debug, Clone, PartialEq, Eq`) and `Mode::Diagnostics(DiagnosticsView)`. Add `App::open_diagnostics(&mut self, services: &Services)`, which calls `gather(&services.tools, services.host_probe.as_ref(), services.host.as_ref(), (services.terminal_facts)(), &services.location)` once and sets the mode with `scroll = 0` and `page = 1`. Dispatch `Action::Diagnostics` from Browse. Add the handler: `Esc` or plain `i` sets `Mode::Browse` and touches only `mode`; `Up` or `k` and `Down` or `j` move `scroll` by one with saturating arithmetic; `PageUp` and `PageDown` move it by `page`; every other key does nothing and leaves notices as they are (A-P5). `Ctrl+C` stays handled before the mode match. Depends on T021, T025.
- [X] T027 [US4] Render tests in `src/ui/render.rs` (`TestBackend`): `diagnostics_snapshot_80x24` (contract §2 example, with the summary on row 24), `diagnostics_snapshot_40x10_first_page`, `_after_pgdn`, and `_clamped_last_page` (every line reachable, `Esc` closes at this size), `diagnostics_scroll_clamps`, `diagnostics_resize_rewraps` (same index kept if valid, selection kept on close), a long path wraps and is never cut, and `diagnostics_summary_row`. They must fail before T028. Depends on T026.
- [X] T028 [US4] In `src/ui/render.rs`, add `render_diagnostics`: draw `report.lines()` wrapped with the existing `wrap(text, width)` in the list area, from `scroll`; before drawing, clamp `scroll` to `wrapped.len().saturating_sub(height)` and set `page` to `max(height, 1)` (contracts/diagnostics-view.md §3, A-P4). Plain text, no style. Map `Mode::Diagnostics` to `SummaryState::Diagnostics` in `summary_state`. Depends on T027.
- [X] T029 [US4] In `tests/tui_e2e.rs`, add `i_opens_diagnostics_and_esc_returns` (quickstart scenario F): start the built binary in a throwaway tmux server at 80×24, send `i`, wait for `Diagnostics` and `↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back`, send `Escape`, wait for the main screen with `i Diagnostics  q Quit`, send `q`, expect exit status 0. Depends on T024, T028.

**Checkpoint**: User Stories 1 to 4 are complete. `cargo test --all-targets` is green, and the view opens, scrolls, and closes in the rig and in the real binary.

---

## Phase 7: User Story 5 - Trust that the view shows no secrets (Priority: P2)

**Goal**: No credential, environment value, prompt text, agent output, or raw tmux or OS text can reach the view, by types, by a guard, and by a test.

**Independent Test**: With `OXHERD_TEST_TOKEN=sk-test-SECRET-123` in `LaunchEnv.agent_env` and a fake tool that prints `MARKER-OUTPUT-42`, the joined lines of `gather` hold neither string (quickstart scenario E).

### Tests for User Story 5 (guards, pass when written)

- [X] T030 [P] [US5] In `tests/architecture.rs`, add `diagnostics_reads_no_secrets_or_output`: production `src/diagnostics.rs` (the part before `#[cfg(test)]`) must contain none of `env::var`, `vars_os`, `.detail`, `Screens`, `ScreenText`, `PromptText`, `final_output`, `capture`, or `read_to_string` (contracts/diagnostics-sources.md §6). Add a negative self-check in `scanner_helpers_behave` that fails when the scanner misses a violating sample. Then run the other guards, which must stay green: `tmux_is_named_only_under_session_host`, `capabilities_read_only_by_observe_and_delivery`, `adapters_named_only_where_allowed`, `status_mode_named_only_in_adapters`, `activity_log_named_only_in_activity`, `processes_are_spawned_only_in_process_rs`, `dependencies_are_exactly_the_planned_set`, `no_network_code_in_src`.
- [X] T031 [US5] In `tests/diagnostics.rs`, add `view_shows_no_env_values_or_agent_output`: build a `LaunchEnv` for `TempEnv` whose `agent_env` holds `OXHERD_TEST_TOKEN=sk-test-SECRET-123` (no `std::env::set_var`, because `unsafe` is forbidden), call `run_launch` on a private socket, start one session through the returned `Services.host` with a fake tool that prints `MARKER-OUTPUT-42` and sleeps, call `diagnostics::gather` with the returned `Services` fields, join `lines()`, and assert neither string appears (SC-005; passes when written). Depends on T016, T021.

**Checkpoint**: All five stories are complete, and the privacy guard is in place.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Prove the whole feature against the quickstart.

- [X] T032 [P] In `tests/budgets.rs`, add `diagnostics_view_opens_within_100ms` (SC-004, plan.md Performance Goals, constitution Technology Stack budget clause): real tmux through `env.symlink_real_tmux()`, a `HostGuard` socket passed as `LaunchDeps.socket_name`, and `run_launch`, so the open runs the real `PathProbe` (`tmux -V`) and the real `list-panes`. Time `handle_event` of `i` plus the first draw on an 80×24 `TestBackend`, inside `serialized` so a wait for the spawn lock is not counted. Assert the mode is `Mode::Diagnostics` and the drawn rows hold `Diagnostics`, close with `Esc`, and repeat three times. Judge the fastest open with `assert_key_budget`, as `isolated_form_open_within_key_budget` does. Depends on T012, T028.
- [X] T033 Run the four gates from quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). Fix every failure. All four must exit 0.
- [X] T034 Run the residue check `pgrep -af 'tmux.*oxherd-(t|test)-' || true` after the test run. It must print nothing. If a tmux server is left over, find the test that did not clean up and fix it.
- [X] T035 Check each test name in the requirement-to-check map of quickstart.md §2 with `cargo test -- --list`. Every name must exist. Add the missing test or correct the map for any name that does not.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: No dependencies.
- **Foundational (Phase 2)**: Depends on Setup. BLOCKS all user stories.
- **US1, US2, US3 (Phases 3 to 5)**: Depend on Foundational. They add different sections of `src/diagnostics.rs`, so they run one after another in that file. Their tests in other files can run in parallel.
- **US4 (Phase 6)**: Depends on US1 to US3, because the screen shows the whole report (T021 assembles the sections). It is P1 but comes after US3 for this reason. A shell with only the first sections would force `gather` to change signature.
- **US5 (Phase 7)**: Depends on US4 for `gather`, and on T016 for `tests/diagnostics.rs`.
- **Polish (Phase 8)**: Depends on all stories.

### Within the Foundational Phase

- T002 → T003 → T006 → T007; T003 → T008 → T009; T007 and T009 → T010 → T011, T012 (parallel).
- T004 and T005 are independent of the rest.

### Within User Story 4

- T020 → T021. T022 → T023 → T024 (parallel with T025). T025 → T026 → T027 → T028 → T029.
- `src/ui/mod.rs` tasks (T025, T026) never run in parallel with each other.

### Parallel Opportunities

- T004 and T005 (different files), with each other and with the T002 to T003 chain.
- T011 and T012 after T010.
- T015 and T016 (unit tests and integration tests, different files).
- T024 with T025 (render, common, and e2e files against `src/ui/mod.rs`).
- T030 with T031 (architecture and diagnostics test files).
- T032 with T030 and T031 (budgets test file).

---

## Parallel Example: Foundational

```bash
# After T003 is merged into the working tree, in parallel:
Task: "ToolLookup::tools() test and accessor in src/adapters/mod.rs"           # T004
Task: "log_path test and function in src/activity/file.rs"                      # T005

# After T010:
Task: "LaunchDeps.host_probe wiring in src/launch.rs"                           # T011
Task: "Services fields in tests/budgets.rs"                                     # T012
```

## Parallel Example: User Story 2 tests

```bash
Task: "gather_host / gather_count unit tests in src/diagnostics.rs"             # T015
Task: "private-socket count tests in tests/diagnostics.rs"                      # T016
```

---

## Implementation Strategy

### MVP First (US1 and US4)

1. Complete Phase 1 (Setup) and Phase 2 (Foundational).
2. Complete Phase 3 (US1), then US2 and US3, which complete the report.
3. Complete Phase 6 (US4): the view opens, shows the report, scrolls, and closes.
4. **STOP and VALIDATE**: `cargo test --all-targets`, then T029.
5. Add Phase 7 (US5) and Phase 8 before merging.

### Incremental Delivery

1. Foundational → the plumbing compiles and no behavior changed.
2. US1 → the tool rows are correct (unit level).
3. US2 → the host rows are correct, with real tmux.
4. US3 → terminal and file lines are correct.
5. US4 → the screen is reachable and read-only.
6. US5 → the privacy guard is locked in.

---

## Notes

- [P] tasks = different files, no dependency on an unfinished task.
- [Story] label maps the task to a user story in spec.md.
- Write each test task first and see it fail (or fail to compile) before the implementation task. The "passes when written" tasks are the recorded deviation (plan.md Complexity Tracking).
- Commit after each task or logical group.
- No task needs a human, a real TTY, a real agent tool, a credential, or the network. Nothing is listed under "Out of autonomous scope" (plan.md).
- Do not add `cfg(target_os)`, `unsafe`, `unwrap`, `expect`, or `panic` in library code.
