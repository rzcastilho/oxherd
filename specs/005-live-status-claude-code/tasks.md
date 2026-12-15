---

description: "Task list for Live Status for Claude Code Sessions"
---

# Tasks: Live Status for Claude Code Sessions

**Input**: Design documents from `/specs/005-live-status-claude-code/`

**Prerequisites**: plan.md, spec.md, research.md (L-01 … L-18), data-model.md, contracts/ (`tool-adapter.md`, `session-host.md`, `state-store.md`, `main-screen.md`), quickstart.md

**Tests**: Included. The constitution (II) and the plan require tests written before or with the code, decided by exit code. Expected argv, JSON, row texts, and message texts come from the contracts (exact text), not from running code. Inside one source file, write the `#[cfg(test)]` tests first and see them fail, then implement.

**Organization**: Tasks are grouped by user story. Foundational work (state v5, screen capture, sanitizer, adapter contract, Claude Code classification) blocks every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 … US6, from spec.md
- `data-model.md` field citations use the form `data-model.md` `Entity.field`. The canonical constraint lives there; tasks do not restate it.
- Decision ids `L-xx` are in research.md; message ids `M-L-*` are in contracts/main-screen.md; `M-S-*` ids are 003's.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`, helpers in `tests/common/mod.rs`, samples in `tests/samples/claude_code/`. Unit tests live in `#[cfg(test)]` modules next to the code. Gates (quickstart §1): `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Test scaffolding, architecture fences, and the authored samples every later task relies on.

- [X] T001 [P] Update `tests/architecture.rs` (L-05, L-08, L-18, FR-007): add `detection_reads_only_screens` (no `std::fs`, `std::env`, `File`, or `read_to_string` use in production code under `src/adapters/` and `src/status/`; the literal `send-keys` appears nowhere in `src/`); add `adapters_named_only_where_allowed` (whole-word identifiers `ClaudeCode`, `Antigravity`, `claude_code`, and `antigravity` in `production_sources()`, which strips comments and cuts each file at `#[cfg(test)]`, appear only under `src/adapters/` and in `src/sessions/mod.rs` for `ToolId` and `ToolId::adapter`; `src/ui/testing.rs`, declared under `#[cfg(test)]` in `src/ui/mod.rs`, is skipped; test modules and user-facing message text are not fenced, so the existing test uses of `ToolId::ClaudeCode` and the `Antigravity` notice texts stay as they are); `"tmux"` stays fenced to `src/session_host/`; `dependencies_are_exactly_the_planned_set` and `no_network_code_in_src` stay unchanged.
- [X] T002 [P] Extend `tests/common/mod.rs` (L-17, L-13): `fake_agent_with_screens(env, name)` installing a `/bin/sh` script named `claude` that prints `$SCREEN_DIR/current` after `ESC[H ESC[2J`, polls the file every 100 ms, redraws on change, and exits when `$SCREEN_DIR/exit` exists; `set_screen(dir, sample)` copying the body of a `tests/samples/claude_code/*.screen` file (after its `---` line) into `current` by atomic rename; `request_exit(dir)`; the constant `SENTINEL = "OXHERD-SENTINEL-7f3a"`; a `state_json_v5` builder with `status` and `status_since` per session. Reuse `TmuxTestServer`, `TempEnv`, `wait_until`, and `snapshot_dir` from 003/004.
- [X] T003 [P] Author samples `tests/samples/claude_code/starting-blank.screen`, `starting-welcome-loading.screen`, `starting-login.screen`, `starting-trust.screen` (contracts/tool-adapter.md "Recorded samples": header fields `claude-code-version: 2.0 (authored reproduction)`, `expect`, `confidence`, and `question` only for `starting-trust`, then `---` and the rows). Cite `data-model.md` `Recorded output sample.claude-code-version`, `Recorded output sample.expect`, `Recorded output sample.confidence`, `Recorded output sample.question`, `Recorded output sample.body`. Content rules: invented prompts and paths only.
- [X] T004 [P] Author samples `tests/samples/claude_code/working-thinking.screen` and `.raw`, `working-tool.screen`, `working-with-input.screen` (same field citations as T003; `.raw` bodies per `data-model.md` `Recorded output sample.body` use the `\x1b`, `\x07`, `\r`, `\t`, `\\`, `\xHH` notation of L-07).
- [X] T005 [P] Author samples `tests/samples/claude_code/waiting-permission-bash.screen` and `.raw`, `waiting-permission-edit.screen`, `waiting-question.screen`, `waiting-choice-plan.screen`; each carries the exact trimmed `question:` row (same field citations as T003).
- [X] T006 [P] Author samples `tests/samples/claude_code/idle-empty.screen` and `.raw`, `idle-placeholder.screen`, `idle-transcript-old-dialog.screen`, `escapes-everywhere.screen` and `.raw` (idle screen wrapped in colors, cursor moves, a clear, an OSC title, and BEL; same field citations as T003).
- [X] T007 [P] Author samples `tests/samples/claude_code/unrecognized-updated-layout.screen`, `conflicting-activity-and-dialog.screen`, `blank-redraw.screen` (all `expect: undecidable`, `confidence: low`; same field citations as T003).

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The five-status model, saved state v5, the screen type and sanitizer, the adapter contract with the Claude Code classifier, and the screen-capture gateway. No user story starts before this phase is complete.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

### Sessions and saved state version 5

- [X] T008 [P] Update `tests/state_store.rs` (contracts/state-store.md, L-13; write first, failing): default bytes are `"version": 5`; `v4_loads_with_null_since_not_rewritten` and `v3_*` equivalents (bytes equal until the first change, which writes version 5); `status_values_all_five` for every file version ≥ 3; a version-6 file is `Newer` with `this build supports 5` and the file untouched; one fixture per new reason row (invalid `status` text, missing `status_since` in v5, wrong type) yielding a damaged copy with the exact reason; round trip of `status_since` including `null`. Cite `data-model.md` `StoredSession.status_since`.
- [X] T009 Extend `src/sessions/mod.rs` (data-model.md "Session status"): `SessionStatus` gains `Starting`, `Waiting`, `Idle` with `as_str`/`parse` for the stored values of `data-model.md` `Session status.Stored value`; `Session.status_since: Option<u64>` per `data-model.md` `Session.status_since`; `SessionList::ended_by` names every non-Exited session with an absent or dead handle; `live_count`/limit logic stays "non-Exited"; `counts` fills all five fields; new pure `with_displayed(&[(SessionId, SessionStatus, u64)])` that never changes order (FR-006), replacing `with_status`; update `session()` test helpers; unit tests including `status_change_keeps_order`.
- [X] T010 Saved state v5 in `src/store/mod.rs` and `src/error.rs` (contracts/state-store.md, L-13; depends on T009, makes T008 pass): `CURRENT_VERSION = 5`; `StoredSession.status_since` (required in v5, `null` allowed; cite `data-model.md` `StoredSession.status_since`); status validation accepting the five values for every version ≥ 3 with the reason text of the contract; v3/v4 load with `status_since = None` and are not rewritten until the first change; version ≥ 6 is `Newer` with `supported 5`; update the existing store and error unit tests that mention version 4.
- [X] T011 Update `src/launch.rs` (`reconcile_sessions`, contracts/state-store.md "Writes"; depends on T009): sessions found ended at launch become Exited with `status_since` = launch wall time, in the one reconciliation write; unit tests next to the existing reconcile tests.

### Screen text and sanitizer (`src/status/`)

- [X] T012 Create `src/status/mod.rs` declaring `pub mod screen; pub mod sanitize;` and add `pub mod status;` to `src/lib.rs` (plan "Source Code"). Later tasks add `elapsed`, `preview`, and the tracker to this file.
- [X] T013 [P] Create `src/status/sanitize.rs` (L-08, FR-016; depends on T012): state machine removing `ESC` CSI, OSC (BEL or ST end), DCS/SOS/PM/APC, two-byte escapes, C1 controls U+0080–U+009F (including 8-bit CSI U+009B and OSC U+009D with bodies), C0 controls, DEL; TAB becomes one space; printable Unicode (wide, combining) passes through. Unit tests `status::sanitize::tests::*` for each class (CSI, OSC BEL/ST, DCS, C1, BEL, DEL, TAB, unterminated sequence at end of row).
- [X] T014 [P] Create `src/status/screen.rs` (data-model.md "Screen text"; depends on T012): `ScreenText` with the `MAX_ROWS` and `MAX_COLUMNS` caps of `data-model.md` `ScreenText.rows`, trailing spaces trimmed, hash per `data-model.md` `ScreenText.hash`, constructor from raw rows applying the sanitizer of T013 (depends on T013 for the call), and `is_blank_row` (spaces and U+2500–U+257F only). Unit tests: caps, hash equality ⇔ equal rows, blank-row rule.

### Adapter contract and Claude Code classification

- [X] T015 Extend `src/adapters/mod.rs` and `src/adapters/antigravity.rs` (L-05, L-15; depends on T014): `Classification`, `Verdict`, `DetectedStatus`, `Confidence` with the validation of `data-model.md` `Classification.verdict`, `Classification.confidence`, and `Classification.question`; `AgentTool::classify(&self, &ScreenText) -> Option<Classification>`; `Antigravity::classify` returns `None`; `ScriptedTool` (`#[cfg(test)]` plus public `FakeDetection` for integration tests) answering from a map of first-row text to classification, unknown ⇒ `Undecidable`; the map is a `&'static [(&'static str, Option<Classification>)]` slice so a `ScriptedTool` can be a `static` and be handed out as `&'static dyn AgentTool`; `ScriptedTool::WITHOUT_DETECTION` answers `None` for every screen; unit tests `scripted_tool_answers_from_its_map`, `scripted_tool_without_detection_answers_none`.
- [X] T016 Add `ToolId::adapter(self) -> &'static dyn AgentTool` in `src/sessions/mod.rs` (L-05; depends on T015); unit test `tool_id_maps_to_its_adapter` in `src/adapters/mod.rs`.
- [X] T017 [P] Create `tests/detection_samples.rs` (L-07, FR-014, SC-002; depends on T003–T007, T015; write first, failing): `samples_have_required_fields` (fails naming the file and the missing field per `data-model.md` `Recorded output sample.expect`, `Recorded output sample.confidence`, `Recorded output sample.claude-code-version`, and `Recorded output sample.question` required only with `expect: waiting`), `every_sample_classifies_as_recorded` (verdict, confidence, and Waiting question text), `required_sample_set_present` (every file of contracts/tool-adapter.md "Required set", every `expect` value, and no `undecidable` sample classified Waiting or Idle), `raw_samples_sanitize_to_their_screen` (each `.raw` decodes and sanitizes to its `.screen` twin).
- [X] T018 Implement `src/adapters/claude_code.rs` (L-06, contracts/tool-adapter.md "Claude Code classification"; depends on T014, T015, T017): bottom zone of the last 14 non-empty rows, inner-text rule, the Activity, Dialog (with `?` question row among the 4 non-empty rows above the run), and Ready frame (last 8 non-empty rows) cues, and the six-row verdict table; `question` is the question row index; only `Confident` or `Low` per the table. Makes T017 pass. Unit tests for edge shapes beyond samples (pointer missing, numbering gap, `:` pickers).

### Session host screen capture

- [X] T019 Create `src/session_host/screens.rs` (L-01, contracts/session-host.md; depends on T014): `Screens::{Captured, Failed}` per `data-model.md` `Screens.Failed`, the exact production argv builder (`display-message -p -t =<h>: #{session_name} #{pane_height}` ; `capture-pane -p -t =<h>:` per handle, joined with `;`, no `-e -S -E -J -N`), the frame parser (header `<name> <height>` then exactly `height` rows; wrong name, bad height, short or trailing output ⇒ `Failed` with `the session host answered in an unexpected format`), failure mapping (non-zero exit ⇒ stderr sanitized else exit status, never stdout; spawn error text; `timed out after <n>s`). Unit tests with `ScriptedRunner`: `screens_argv_is_exact`, `empty_request_runs_nothing`, malformed frames, forged frame text inside a row, stdout never in the detail, row and column caps.
- [X] T020 Wire `SessionGateway::screens` in `src/session_host/mod.rs` and `src/session_host/fake.rs` (depends on T019): `TmuxGateway::screens` with the same environment and timeout as `liveness`; `ScriptedHost` gains `script_screens`, `set_screen`, `HostCall::Screens(Vec<Handle>)`, default `Captured(empty)`; update every `SessionGateway` implementor so the workspace compiles.

**Checkpoint**: All four gates pass. `cargo test --test detection_samples` passes with the real classifier. The gateway can capture screens, but nothing observes them yet; rows still behave as in 004.

---

## Phase 3: User Story 1 - See at a glance what every agent is doing (Priority: P1) 🎯 MVP

**Goal**: Every live session shows Starting, Working, Waiting, Idle, or Exited with a distinct symbol, label, and time in status; headers count all five; changes appear by themselves within 2 seconds.

**Independent Test**: Fake agents print scripted screens (working, permission question, empty input) and one exits. With `FakeTimer` and `FixedClock`, drive the manager with no key events and assert rows and header counts.

### Implementation for User Story 1

- [X] T021 [P] [US1] Create `src/status/elapsed.rs` and declare it in `src/status/mod.rs` (L-12, FR-003): `format_elapsed(u64)` (`45s`, `12m`, `3h`, `2d`, integer division, boundaries 59/60/3599/3600/86399/86400) and `slow_start(status, since, now)` (Starting and `now − since > 30`, saturating). Unit tests `status::elapsed::tests::*`, including a backward clock giving `0s`.
- [X] T022 [P] [US1] Add the tracker core to `src/status/mod.rs` (data-model.md "Status tracker", L-03, L-04): `Observation` with the fields of `data-model.md` `Observation.hash`, `Observation.last`, `Observation.pending`, `Observation.low_confidence`, `Observation.preview` (preview type arrives in US2; use a placeholder field with `Default`), `Pending`, `Observed::{Detected, Undecidable, NoDetection}`, `HOLD = 2`, and pure `step` for `Detected` observations only (target = `(status, false)`, equal to displayed ⇒ clear pending, same pending ⇒ count + 1 and apply at `HOLD`, else restart at 1; `since` = the pending verdict's `first_seen` when the status changes; lifecycle filter: Exited terminal, `Detected` never yields Starting). Unit tests `status::tests::hold_*` (alternation never displays, two equal observations apply, unchanged-hash observation counts), `waiting_to_idle_directly`, `idle_to_waiting_directly`, `never_back_to_starting`, `exited_is_terminal`, `since_is_first_seen` (SC-003).
- [X] T023 [P] [US1] Set `SessionTiming.poll` to 500 ms in `src/sessions/stop.rs` (L-02, FR-009; write first, failing: change the tests that assert 1 s, namely `assert_eq!(timing.poll, …)`, the `SECOND`-based schedule tests in `src/ui/mod.rs`, and the poll-interval expectations in `tests/sessions.rs`, `tests/workspaces.rs`, `tests/tui_e2e.rs`, to 500 ms; then set the value).
- [X] T024 [US1] Update `src/ui/testing.rs` (constitution V; depends on T009, T015, T020): `session()` builds a session with `status_since`; the test services use a `ScriptedHost` with `script_screens` and set `Services.adapter` (added in T025) to a lookup returning a `static` `ScriptedTool`, so every App-level unit test (T025, T030, T033, T036, T043) classifies through the fake adapter by default, never through `ClaudeCode`; a `services_without_detection()` variant returns `ScriptedTool::WITHOUT_DETECTION`; helper to put a screen whose first row is a `ScriptedTool` map key per handle.
- [X] T025 [US1] Observation tick in `src/ui/mod.rs` (L-02, L-03, L-04, FR-004, FR-009; depends on T016, T018, T020, T022, T023, T024): `App.observations: BTreeMap<SessionId, Observation>` (plain values, `App` stays `PartialEq`), `has_live_work` widened to every non-Exited session, `poll_host` runs `liveness()` then, when any live session exists, one `screens(alive)` call (at most 2 host calls per tick); liveness `Ended` ⇒ Exited at once with `since = now` and the observation removed; unchanged hash reuses the last verdict; new field `Services.adapter: fn(ToolId) -> &'static dyn AgentTool`, set to `ToolId::adapter` in every production and integration `Services` literal (`src/launch.rs`, `tests/budgets.rs`) and to the `ScriptedTool` lookup of T024 in `src/ui/testing.rs`; `classify` through `(services.adapter)(session.tool)`, never through a concrete adapter; changes applied through `with_displayed`; one state write per tick only when a displayed status changed (M-S-SAVE-STATUS on failure); `after_attach` schedules a tick at once. Unit tests: `observation_*` (ScriptedHost screens ⇒ row status), `change_is_displayed_on_the_second_tick`, `one_write_per_tick_only_on_status_change`, `tick_host_calls_do_not_grow` (1 vs 10 sessions ⇒ exactly `[Liveness, Screens(..)]`).
- [X] T026 [P] [US1] Row layout and header in `src/ui/render.rs` (contracts/main-screen.md "Session row" and "Header row", L-10; depends on T009, T021, T023): write first, failing: unit tests `five_distinct_symbols_and_labels`, `header_counts_all_five`, `time_column_formats`, and the existing integration expectations in `tests/sessions.rs`, `tests/workspaces.rs`, `tests/tui_e2e.rs` updated so rows carry the time column, every other 003/004 behavior assertion unchanged (FR-027); then implement symbols `◌ ● ◆ ◇ ○` with labels, the trailing `<time>` column from `format_elapsed(now − status_since)` (a session with no `status_since` shows the time since its first observation, tracked in `Observation`), header counts for all five statuses folded or unfolded, redraw after every tick. `BrowseWorking` selection state now covers Starting, Working, Waiting, and Idle (the rename to `BrowseRunning` is done in T032).
- [X] T027 [US1] Create new sessions as `Starting` with `status_since = Some(created_at)` in the 003 creation path in `src/ui/mod.rs` (data-model.md "Session status" rules; cite `data-model.md` `Session.status_since`; depends on T025, T026): write first, failing: unit test `new_session_starts_starting` and the integration expectations in `tests/sessions.rs`, `tests/workspaces.rs`, `tests/tui_e2e.rs` updated so new sessions start `◌ Starting` (FR-027: every other 003/004 assertion unchanged); then implement.
- [X] T028 [US1] Create `tests/live_status.rs` (quickstart §3 steps a, b, c, d, h; depends on T002, T025, T026): `rows_follow_fake_agent_screens` (real `TmuxTestServer`, `fake_agent_with_screens`; samples `starting-welcome-loading`, `idle-empty`, `working-thinking`, `waiting-permission-bash`; then `request_exit` ⇒ `○ Exited` at the next tick); each expected row is awaited with `wait_until` and its 10 s guard, never a fixed sleep, and no wall-clock bound is asserted here (the 2 s bound of SC-001 is a budget check in `tests/budgets.rs`, T045).

**Checkpoint**: US1 works alone. Rows show live statuses, symbols, time, and header counts without a key press.

---

## Phase 4: User Story 2 - Notice a waiting agent and see what it asks (Priority: P1)

**Goal**: A Waiting row shows the question in a preview, a folded header flags `! waiting`, and `w` jumps to the next Waiting session.

**Independent Test**: A fake agent prints a permission question. Assert Waiting after two observation ticks driven by `FakeTimer`, the selected row's preview holds the question, a folded header ends with `! waiting`, and `w` selects the session from any starting selection.

### Implementation for User Story 2

- [X] T029 [P] [US2] Create `src/status/preview.rs` and declare it in `src/status/mod.rs` (L-11, FR-015; depends on T014): `Preview` with `tail` and `question` per `data-model.md` `Preview.tail` and `Preview.question`; builder from a `ScreenText` and an optional question row index; blank rows (spaces and box-drawing only) never count. Unit tests `status::preview::tests::*`: last 3 non-empty rows, question start with up to 5 rows, box-border-only rows skipped, question row out of range ignored.
- [X] T030 [US2] Store the preview per observation (depends on T022, T025, T029): replace the placeholder `Observation.preview` with `Preview` (`data-model.md` `Observation.preview`), compute it on every captured screen for every live session (previews kept for all live sessions, L-11), and add `App::retained_bytes()` summing preview string capacities (data-model.md "Retained memory bound"). Write first, failing: unit tests `preview_follows_displayed_status` (Waiting uses `question` when present, otherwise `tail`) and `status::tests::retained_bytes_flat_1mb_vs_100mb` in `src/status/mod.rs` (SC-008, FR-023: `App::retained_bytes()` is equal after feeding 1 MB and 100 MB of scripted output through the capture path, and stays within the bound of data-model.md "Retained memory bound", ≤ 8 preview lines of ≤ 1000 characters per session); then implement.
- [X] T031 [US2] Preview and attention marker in `src/ui/render.rs` (contracts/main-screen.md "Preview" and "Header row", FR-015, FR-017; depends on T026, T030): preview lines drawn under the selected non-Exited session row, indented 8 spaces, height `min(lines, list_height − visible_rows)`, lines dropped from the bottom, no preview for a header selection, an Exited session, no free rows, or no observation yet; `  ! waiting` after the counts on a folded header with at least one Waiting session, before `  no isolation`, project name cut first. Unit tests `preview_under_selected_row`, `waiting_preview_starts_at_question`, `preview_shrinks_before_rows_hide`, `no_preview_for_exited_or_header`, `folded_header_shows_waiting_marker`, `unfolded_header_has_no_marker`.
- [X] T032 [P] [US2] Key `w` in `src/ui/keys.rs` (L-14, FR-018, FR-019): `Action::NextWaiting` bound to plain `w` with label `Next waiting`; `SummaryState::BrowseWorking` renamed `BrowseRunning` (and its use in `src/ui/render.rs`); the three browse summaries get the prefix `w Next waiting  ` only while any session is Waiting (a new argument on the summary lookup), otherwise the 003/004 texts exactly. Unit tests `w_is_free_and_bound` (no clash with `a k j ↑ ↓ f r X n Enter S q`) and `summaries_start_with_next_waiting_only_while_waiting`.
- [X] T033 [US2] Handle `Action::NextWaiting` in `src/ui/mod.rs` (L-14, contracts/main-screen.md "Keys"; depends on T032): new `App::list_order()` (every session in list order regardless of folding), start after the selected session (a header starts before its project's first session, nothing selected starts at the top), wrap once, unfold the project through the 002 fold commit and save, select and scroll into view; the only Waiting session already selected ⇒ nothing and no notice; none ⇒ `Session` notice M-L-NONE-WAITING `No session is waiting.` cleared at the next non-Quit key. Unit tests `next_waiting_*`: wraps, unfolds and saves, from a header, none ⇒ notice, only-selected ⇒ silent.
- [X] T034 [US2] Extend `tests/live_status.rs` (quickstart §3 steps d, e, f; depends on T028, T031, T033): preview starts with `Do you want to proceed?`, fold ⇒ header ends `! waiting`, `w` selects `alpha` and unfolds the project; add `ten_sessions_one_waiting_w_selects_it` (SC-005: 10 sessions, one `w` press selects the Waiting one and its preview holds the question lines, no attach).

**Checkpoint**: US1 and US2 both work independently. A blocked agent is noticed, read, and reached with one key.

---

## Phase 5: User Story 3 - Never be misled when the manager is unsure (Priority: P1)

**Goal**: Undecidable screens, conflicting cues, failed observations, and sleep never produce a false Waiting or Idle; the row shows Working with `?`, and Attach, Stop, and Delete still work.

**Independent Test**: Feed samples for each status, a rapid Working/Idle alternation, and an unrecognized layout. Assert displayed status and marker with the holding time driven by `FakeTimer`.

### Implementation for User Story 3

- [X] T035 [US3] Extend the tracker in `src/status/mod.rs` (data-model.md "Per-observation transition" steps 1–2 and "Other events", FR-009, FR-010, FR-012; depends on T022): `Undecidable` maps to `(Starting, false)` when displayed is Starting, else `(Working, true)`; `NoDetection` shows Working with the marker at once, never Starting; a marker-only change keeps `since`; `pending` cleared on a failed observation, a session missing from the tick's capture, and a wall gap above 5 intervals. Unit tests `status::tests::undecidable_*` (Working `?` after two observations, never Waiting or Idle, marker cleared when a recognized status holds, time not restarted), `no_detection_is_working_marked_at_once` (with `ScriptedTool` returning `None`), `failed_observation_restarts_hold`, `wall_gap_clears_pending`, `conflicting_cues_never_pick_waiting_or_idle`, and the Starting lifecycle (FR-012, FR-013) `starting_stays_starting_while_undecidable`, `starting_to_idle_when_ready`, `starting_to_working_when_confident_working_holds`, `starting_to_waiting_on_dialog`, `starting_ends_exited`; all written first and failing, then `step` extended until they pass.
- [X] T036 [US3] Failure and sleep handling in `src/ui/mod.rs` (FR-009, FR-026; depends on T025, T035): liveness `Unknown` or `Screens::Failed` clears every live session's `pending` and changes no displayed status; `App.last_tick_wall` per `data-model.md` `App.last_tick_wall` feeds the sleep rule; M-L-SCREENS `HostQuery` notice (contracts/main-screen.md "Messages") replaces any other `HostQuery` notice; change the M-S-HOST-QUERY text at `src/ui/mod.rs` (two places: the production message and its unit-test expectation) from `every second` to `every half second`. Write first, failing: unit tests `failed_capture_changes_nothing_and_raises_notice`, `capture_failure_detail_has_no_agent_text`, `no_detection_tool_is_working_marked_from_first_tick` (FR-012 through `App`, using `services_without_detection()` of T024: Working with `?` at the first observation, never Starting, liveness `Ended` ⇒ Exited), and `low_confidence_row_attach_stop_delete` (FR-027, US3-5: Attach, Stop, and Delete on a Working low-confidence row behave exactly as on any other row); then implement.
- [X] T037 [P] [US3] `?` flag in `src/ui/render.rs` (FR-010, contracts/main-screen.md "Session row"; depends on T026): ` ?` after the label with Working and low confidence, one space separated, never with Starting or Exited, never dropped by narrowing. Unit tests `low_confidence_flag_after_label`, `marker_absent_unless_working`.
- [X] T038 [US3] Extend `tests/live_status.rs` (quickstart §3 step g; depends on T028, T035, T037): `unrecognized_layout_shows_working_question_mark` using `unrecognized-updated-layout`, then `idle-empty` clears the marker; `conflicting-activity-and-dialog` never shows Waiting or Idle (SC-004).

**Checkpoint**: US1–US3 work independently. Detection is trustworthy when unsure.

---

## Phase 6: User Story 4 - Know when a launching agent is stuck (Priority: P2)

**Goal**: A new session shows Starting until recognized; after 30 seconds without recognition it adds `slow start`.

**Independent Test**: A fake agent stays on an unrecognized startup screen with a `FixedClock`; assert Starting, then `slow start` after 30 seconds, cleared when the agent becomes ready.

### Implementation for User Story 4

- [X] T039 [P] [US4] `slow start` flag in `src/ui/render.rs` (FR-011, contracts/main-screen.md "Session row"; depends on T021, T026): ` slow start` after the label while Starting for more than 30 s from `status_since`, removed when the status changes, never dropped by narrowing; unit tests `slow_start_after_30_seconds` (`FixedClock`, boundary at 30 and 31 seconds), `slow_start_survives_relaunch` (saved `status_since`), `slow_start_cleared_when_ready`.
- [X] T040 [US4] Extend `tests/live_status.rs` (US4-1…5; depends on T028, T038, T039): `starting-login` stays `◌ Starting`; `starting-trust` shows `◆ Waiting`; `starting-welcome-loading` then `idle-empty` ⇒ `◌ Starting` then `◇ Idle`; the agent exiting while Starting ⇒ `○ Exited`.

**Checkpoint**: A stuck launch is visible within 30 seconds.

---

## Phase 7: User Story 5 - Keep the list usable on any screen and with any text (Priority: P2)

**Goal**: The list stays readable at 80×24 and narrower, with long names, wide characters, and escape sequences in output; nothing wraps, splits, or leaks.

**Independent Test**: `TestBackend` snapshots at 80×24 and narrower with long names and preview lines containing wide characters, combining marks, and raw escapes.

### Implementation for User Story 5

- [X] T041 [US5] Rewrite `truncate_name` in `src/ui/render.rs` on grapheme clusters (L-09, FR-021; depends on T031): walk `Span::styled_graphemes`, widths from `Span::width`, `…` only, never splitting a wide character, combining sequence, or ZWJ emoji; reuse it for names, branches, and preview lines. Unit test `wide_and_combining_never_split` (CJK, emoji, ZWJ, combining marks, exact-fit boundary, width 0 and 1).
- [X] T042 [US5] One narrowing order in `src/ui/render.rs` (L-10, FR-020, contracts/main-screen.md "Session row"; depends on T041): drop `<time>`, then `<tool>`, then `<location>` (`stopping…` stays), then cut the name down to `…`, then clip at the right edge; replaces 004's two orders (W-20) and updates the narrow-width snapshots of 004's `project dir` rows. Write first, failing: unit tests `narrowing_order_*` including the 30-column example `>     ● Working ?  a-very-lon…`, and the snapshot and safety tests (FR-016, FR-017, FR-021, SC-006, SC-009) `snapshot_80x24_ten_sessions` (long names, wide characters, the selected Waiting session with preview, every row's status, label, and name visible, no wrapped line), `resize_keeps_selection`, `no_control_character_reaches_the_buffer` (preview text carrying injected CSI, OSC, BEL, DEL), `stopping_marker_with_live_label`; then implement until they pass.

**Checkpoint**: The list is robust in any terminal size and with any agent text.

---

## Phase 8: User Story 6 - Right status after the manager restarts (Priority: P3)

**Goal**: A relaunched manager rebuilds each running session's status from its current screen, with the right time in status.

**Independent Test**: Create sessions in Working, Waiting, and Idle; quit; change one screen while closed; relaunch against the same private host and state; assert each row.

### Implementation for User Story 6

- [X] T043 [US6] Relaunch semantics in `src/ui/mod.rs` and `src/status/mod.rs` (FR-025, FR-026, data-model.md "Status tracker" last paragraph, L-13; depends on T025, T035): after launch a row shows its saved status and `status_since` until a verdict has held; a held verdict equal to the saved status keeps the saved `since`; a saved `None` becomes the wall second of the first observation (Starting uses `created_at`); a different status takes the verdict's `first_seen`; Exited from liveness is shown at once. Unit tests `launch_shows_saved_status_until_verdict_holds`, `same_status_keeps_saved_since`, `none_since_counts_from_first_observation`, `different_status_uses_first_seen`, `v4_state_shows_live_statuses_at_once`.
- [X] T044 [US6] Extend `tests/live_status.rs` (US6-1…4, SC-010, quickstart §3 last paragraph; depends on T028, T043): `relaunch_shows_current_screens` (quit, switch a second session to `waiting-question` while closed, relaunch ⇒ `◆ Waiting`; time continues from the saved start when the status is unchanged; a session with no process shows `○ Exited`); a v4 `state.json` fixture loads and shows live statuses; assert the state file reports `"version": 5` after the first change.

**Checkpoint**: All six stories work independently.

---

## Phase 9: Polish & Cross-Cutting Concerns

**Purpose**: Budgets, privacy proof, residue, and the requirement map.

- [X] T045 [P] Update `tests/budgets.rs` (L-16, FR-022, FR-023): `ten_sessions_idle_cpu_under_two_percent` with 10 live idle-screen sessions at 500 ms ticks on a real throwaway tmux server (Linux `/proc` method; skipped with a message elsewhere); `ten_sessions_key_feedback_within_100ms` with changing screens; `status_change_visible_within_two_seconds` (SC-001, FR-004; constitution Technology Stack budget clause: real throwaway tmux, `fake_agent_with_screens`, the time from replacing the screen file to the row showing the new status, for Idle, Working, and Waiting, is at most 2 s); the interactive-within-1-second budget of 003 kept. This file holds the only wall-clock assertions of the feature (plan Complexity Tracking).
- [X] T046 [P] Add `agent_output_never_written` to `tests/live_status.rs` (FR-024, SC-009; depends on T028): a fake agent screen carrying `SENTINEL` and raw escape sequences; after observation no file under the state directory contains the sentinel or byte `0x1b`, and `state.json` holds only status and `status_since` for each session.
- [X] T047 Run the four gates and the residue check (quickstart §1): `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`, then `pgrep -u "$(id -u)" -f 'tmux.*oxherd-test' || echo "no residue"`; fix any finding. Confirm `tests/architecture.rs` (T001) passes with production code.
- [X] T048 Walk the requirement map of quickstart.md §2 against the test names that now exist; rename tests or add a missing one so every FR-001…FR-027, user story, and SC-001…SC-010 row names an existing passing test; list nothing from "Out of autonomous scope" as a task.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies; start immediately.
- **Foundational (Phase 2)**: depends on Setup (T003–T007 for T017, T002 for later e2e); blocks every user story.
- **User Stories (Phase 3+)**: depend on Phase 2. Stories share `src/ui/mod.rs`, `src/ui/render.rs`, `src/status/mod.rs`, and `tests/live_status.rs`, so edits to those files run in task order.
- **Polish (Phase 9)**: depends on the stories it covers.

### User Story Dependencies

- **US1 (P1)**: after Phase 2. No dependency on other stories.
- **US2 (P1)**: after US1 (preview and marker draw on US1's rows and observation tick).
- **US3 (P1)**: after US1 (extends the tracker and tick); independent of US2 except for shared files.
- **US4 (P2)**: after US3 (needs the Undecidable-while-Starting rule of T035) and US1's time column.
- **US5 (P2)**: after US2 (hardens the preview and row rendering).
- **US6 (P3)**: after US1 and US3 (relaunch rules extend the tracker and tick).

### Within Each Task

- Tests first and failing, then implementation, then the gates.
- Pure modules (`src/status/`, adapters, screens parser) before `App` wiring; `App` wiring before rendering.
- Tasks editing `src/ui/mod.rs` (T025, T027, T030, T033, T036, T043) are sequential, in task order. Tasks editing `src/ui/render.rs` (T026, T031, T037, T039, T041, T042) are sequential, in task order. Tasks editing `src/status/mod.rs` (T012, T021, T022, T029, T030, T035) are sequential, in task order.

### Parallel Opportunities

- Phase 1: T001–T007 all in parallel.
- Phase 2: T008 alongside T009; T013 and T014 after T012; T017 alongside T018 preparation (write T017 first); T019 alongside T015.
- US1: T021, T022, T023 in parallel; T026 alongside T025.
- US2: T029 and T032 in parallel.
- US3: T037 alongside T035.
- Polish: T045 and T046 in parallel.
- Different stories can overlap only where their files differ; otherwise run in priority order.

---

## Parallel Example: Setup

```text
# Author all samples together:
Task: "Author starting-* samples in tests/samples/claude_code/ (T003)"
Task: "Author working-* samples in tests/samples/claude_code/ (T004)"
Task: "Author waiting-* samples in tests/samples/claude_code/ (T005)"
Task: "Author idle-* and escapes-everywhere samples in tests/samples/claude_code/ (T006)"
Task: "Author unrecognized, conflicting, blank-redraw samples in tests/samples/claude_code/ (T007)"
```

## Parallel Example: User Story 1

```text
# Pure pieces in parallel:
Task: "format_elapsed and slow_start in src/status/elapsed.rs (T021)"
Task: "Tracker core and step in src/status/mod.rs (T022)"
Task: "Poll interval 500 ms in src/sessions/stop.rs (T023)"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: Setup. 2. Phase 2: Foundational (blocks everything). 3. Phase 3: User Story 1.
4. **Stop and validate**: run `cargo test --test live_status` and the four gates; rows show Starting, Working, Waiting, Idle, and Exited with time and header counts, with no key press (SC-001).

Note: US1 alone can show a false Idle or Working from an unrecognized screen, because the Undecidable rule arrives with US3. US1 + US2 + US3 are all P1 and form the first safely trustworthy increment.

### Incremental Delivery

1. Setup + Foundational → state v5, capture, and classifier ready (no visible change).
2. US1 → live statuses and counts. 3. US2 → preview, `! waiting`, and `w`. 4. US3 → honest uncertainty (`?`). 5. US4 → `slow start`. 6. US5 → layout hardening. 7. US6 → relaunch. 8. Polish → budgets, privacy proof, residue, requirement map.
Each story adds value without breaking the previous ones.

### Notes

- The manager reads only the visible screen and process liveness. It never sends input, reads tool config, or writes agent output to disk (FR-007, FR-024); an architecture test (T001) fences this.
- Detection cues live only in `src/adapters/claude_code.rs`; a Claude Code screen change is fixed there and in its samples.
- Out of autonomous scope (plan.md): re-recording samples from a real Claude Code, the macOS CI job, subjective review of the glyphs and `?` marker in a real terminal, and CPU measurement on macOS. None of these appears as a task.
- Commit after each task or logical group.
