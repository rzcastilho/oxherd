---

description: "Task list for the Attention Bell (006)"
---

# Tasks: Attention Bell

**Input**: Design documents from `/specs/006-attention-bell/`

**Prerequisites**: plan.md, spec.md, research.md (B-01…B-12), data-model.md, contracts/ (`bell.md`, `session-host.md`, `state-store.md`), quickstart.md

**Tests**: Included. The constitution (II, Test-First) and plan.md require every acceptance criterion to map to an automated check, written before or with the code and seen to fail first. Expected bells, bytes, and JSON come from `contracts/`, never from running the code.

**Organization**: Grouped by user story. Foundational work builds the pure decision module and the collaborators every story uses.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1…US5, mapped to spec.md
- "data-model.md `Entity.field`" is a citation of the canonical field definition. Do not restate its constraints.
- Test names in backticks are the intended names from quickstart.md §2.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`, shared helpers in `tests/common/mod.rs`. Unit tests are `#[cfg(test)]` modules in the named source file. Gates (quickstart.md §1): `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`. No `unsafe`, no `unwrap`/`expect`/`panic` in library code, no `cfg(target_os)`, no new crate (B-11, B-12).

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Plain types and injected constants the rest compiles against.

- [X] T001 [P] Create `src/settings.rs` with `Settings { bell_enabled: bool }` (derive `Debug, Clone, Copy, PartialEq, Eq`; `Default` per data-model.md `Settings.bell_enabled`) and declare `pub mod settings;` in `src/lib.rs`
- [X] T002 [P] Add `coalesce`, `detach_quiet`, and `attach_check` to `SessionTiming` and its `Default` in `src/sessions/stop.rs`, with the defaults of data-model.md `SessionTiming.coalesce`, `SessionTiming.detach_quiet`, `SessionTiming.attach_check`; update every `SessionTiming { … }` literal in `tests/sessions.rs` and `tests/workspaces.rs` (and any in `src/`) so the crate and tests compile
- [X] T003 Run `cargo build --all-targets` and `cargo test --all-targets` to confirm a green baseline before the feature work (depends on T001, T002)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The pure bell decision, the bell output, and the fields on `App`/`Services`. No story can start before this.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T004 Create `src/status/bell.rs` (declare `pub mod bell;` in `src/status/mod.rs`) with the failing unit tests of contracts/bell.md and data-model.md "Decision", written against the planned API (`qualifies`, `Candidate`, `Attached`, `BellState::decide`, `attach_started`, `detached`): `working_to_waiting_and_idle_ring` (incl. Working with `?`), `every_other_pair_is_silent` (full 5 × 5 matrix), rules Q1–Q4 and their order, `detach_window_is_inclusive` (exactly 1 s silent, 1 s + 1 ms rings, `Until` expiry resets to `None`), `coalescing_edges` (exactly 1 s absorbed, 1.5 s rings, no queue), `attached_change_does_not_touch_the_interval`, `stream_every_400ms_for_10s` (no two bells ≤ 1 s apart), and every row of the "Worked examples" table
- [X] T005 Implement `src/status/bell.rs` so T004 passes: pure, no I/O. `qualifies(from, to)` ⇔ Working → Waiting/Idle. `Candidate { id, qualifies, decided, stopping }`. `BellState { last_rung, attached }` per data-model.md `BellState.last_rung` and `BellState.attached` (`None`/`Now`/`Until`), derived `Debug, Clone, Default, PartialEq, Eq`. `decide(candidates, now, bell_enabled, coalesce) -> bool` follows the six steps of data-model.md "Decision" (closed interval: ring only when `now − last_rung > coalesce`; quiet candidates never touch `last_rung`; nothing queued). Add `attach_started(id)` and `detached(id, until)` (depends on T004)
- [X] T006 [P] In `src/ui/terminal.rs` write failing unit tests `terminal_bell_writes_nothing_but_bel` (a `Vec<u8>` receives exactly one `0x07`, nothing else) and `terminal_bell_ignores_write_errors` (a writer failing on `write`, and one failing on `flush`, cause no panic and no error)
- [X] T007 In `src/ui/terminal.rs` add `trait BellOutput { fn ring(&self); }`, `TerminalBell` (delegates to a `ring_on(&mut impl Write)` helper that does `write_all(&[0x07])` then `flush`, ignoring both results, on `io::stdout()`), and the public test double `RecordingBell` (clones share an `Arc<AtomicUsize>`, `rings()` reads it, writes nothing) per contracts/bell.md "Output" and data-model.md "Bell output" (depends on T006)
- [X] T008 Wire the collaborators so the crate compiles: add `Services.bell: Box<dyn BellOutput>` and `App.settings: Settings` and `App.bell: BellState` in `src/ui/mod.rs` (keep `App` `Clone + Default + PartialEq + Eq`); build `TerminalBell` into `Services` in `src/launch.rs`; give the `Services` literals in `src/ui/testing.rs` and `tests/budgets.rs` a `RecordingBell`, and expose a helper in `src/ui/testing.rs` and `tests/common/mod.rs` that returns services plus the `RecordingBell` clone to read (depends on T001, T002, T005, T007)

**Checkpoint**: `cargo test --all-targets` green; `bell` unit tests pass; nothing rings yet.

---

## Phase 3: User Story 1 - Hear it when an agent needs me (Priority: P1) 🎯 MVP

**Goal**: A detached session whose displayed status goes Working → Waiting or Working → Idle sounds one bell on the tick that displays it, no key press.

**Independent Test**: With `ScriptedHost`, `ScriptedTool`, `FakeTimer`, and `RecordingBell`, drive a session Working → Waiting and another Working → Idle. Exactly one ring each, on the tick that shows the new row, within 2 s of the screen change.

### Tests for User Story 1 ⚠️ write first, see them fail

- [X] T009 [US1] In `src/ui/mod.rs` tests add `bell_rings_on_the_tick_that_displays_idle` (ring count rises on the same `App::tick` that changes the row; Idle and Waiting alike; same single bell), `working_waiting_working_idle_rings_twice` (timeline of contracts/bell.md: rings at 0.5 s and 4.0 s, none for Waiting → Working), and a Working-with-`?` → Idle case (US1-5)
- [X] T010 [P] [US1] In `tests/live_status.rs` add `detached_working_to_idle_rings_once` per quickstart.md §3.1 (real throwaway tmux, `working-thinking.screen` then `idle-empty.screen`, `wait_until` on row text, ring count 0 then 1)

### Implementation for User Story 1

- [X] T011 [US1] In `src/ui/mod.rs` make `App::observe` return, besides the displayed changes, the `(id, from, to)` pair of each change, with `from` read before `apply_displayed` (Exited changes from `ended` never become candidates). In `App::poll_host`, after `observe` and before `apply_displayed`, build one `Candidate` per pair (use `decided: true` and `stopping: false` for now; US4 replaces both), call `self.bell.decide(…, now, self.settings.bell_enabled, services.timing.coalesce)` once, and on `true` call `services.bell.ring()` once. The list update path stays untouched (FR-010) (depends on T008, T009)
- [X] T012 [US1] Extend `tests/budgets.rs::status_change_visible_within_two_seconds` to also assert one ring by the time the row shows the change (FR-004, SC-001, SC-010) (depends on T011)

**Checkpoint**: US1 works on its own: `cargo test --all-targets bell` green for T009/T010/T012. MVP.

---

## Phase 4: User Story 2 - Stay quiet for the session I am looking at (Priority: P1)

**Goal**: No bell for the attached session (during the attach and up to 1 s after the list returns). Other sessions still ring during the attach, which needs observation to continue while the tmux client runs.

**Independent Test**: With two scripted sessions and a `ScriptedClient`, attach to A. A goes Working → Idle: no ring. B does the same: one ring. Detach: no ring added for A. A change of A displayed more than 1 s after the list returns rings.

### Tests for User Story 2 ⚠️ write first, see them fail

- [X] T013 [P] [US2] In `src/process.rs` tests add `spawn_foreground_try_wait_then_exit` with no sleep race: (a) a child held on a gate file in a temp dir (`/bin/sh -c "while [ ! -e '<gate>' ]; do sleep 0.05; done; exit 3"`, pattern of `tests/workspaces.rs::finished_session`): `try_wait` answers `Ok(false)` while the gate file does not exist; the test then creates the gate file, polls `try_wait` until `Ok(true)`, and `wait` returns; (b) `/bin/sh -c 'exit 3'`: poll `try_wait` until it answers something other than `Ok(false)`, and assert only that this final answer is `Ok(true)` and `wait` returns. No terminal needed; the child is always waited for

### Implementation for User Story 2

- [X] T014 [US2] In `src/process.rs` add `trait ForegroundChild { try_wait, wait }` and replace `ForegroundRunner::run_foreground` with `spawn_foreground(program, args, env) -> io::Result<Box<dyn ForegroundChild>>` (stdio inherited, returns at once) per contracts/session-host.md; implement with `Command::spawn`, `Child::try_wait`, `Child::wait` in `StdForegroundRunner`; update the other `ForegroundRunner` implementations and the existing tests that call `run_foreground` in this file (depends on T013)
- [X] T015 [US2] In `src/session_host/mod.rs` add `trait AttachClient { try_wait, wait }`, change `SessionGateway::attach` to return `Result<Box<dyn AttachClient>, HostFailure>`, and make `TmuxGateway::attach` use `spawn_foreground` with the unchanged 003 argv; a spawn failure stays `HostFailure { what: "attach to the session", detail }`. Add unit test `attach_spawns_the_same_argv` (depends on T014)
- [X] T016 [US2] In `src/session_host/fake.rs` add `ScriptedClient::after(polls)` and `ScriptedClient::failing_after(polls)` (error instead of `Ok(true)`, then `wait` returns) implementing `AttachClient`; change `ScriptedHost::push_attach` to take `Result<ScriptedClient, HostFailure>` with an unscripted attach being `after(0)`; keep `HostCall::Attach` recorded so later `liveness`/`screens` calls show in order; update every `push_attach`/`.attach(` caller in `src/ui/mod.rs` and `tests/tui_e2e.rs` (depends on T015)
- [X] T017 [US2] In `src/ui/mod.rs` tests add `attached_session_is_silent_and_detach_adds_none`, `other_session_rings_while_attached`, `attached_loop_reads_no_event_and_draws_nothing` (also: no key press consumed, snapshot of the list after detach shows B's new status), `detached_session_rings_after_the_window` (list back at 10.0 s: 11.0 s silent, 11.5 s rings), `try_wait_error_falls_back_to_wait`, a failed attach start still opens the 1 s quiet window, and the host-call log shows `liveness`/`screens` during the attach (depends on T016, T011)
- [X] T018 [US2] In `perform` in `src/ui/mod.rs` implement the attached loop of contracts/session-host.md: `app.bell.attach_started(id)`, `screen.suspend()`, `host.attach`; on `Ok(client)` loop `try_wait` → `app.tick(timer.now(), services)` → `timer.sleep(min(next_wake, services.timing.attach_check))`; on `try_wait` error call `client.wait()` and leave; no event read, nothing drawn. After `screen.resume()` and `terminal.clear()` call `app.bell.detached(id, timer.now() + services.timing.detach_quiet)` (also after a failed start), then the unchanged `after_attach` (depends on T017)
- [X] T038 [US2] In `tests/tui_e2e.rs` add `attached_idle_cpu_under_two_percent` (Linux only, as `/proc` is read; a non-Linux stub prints a skip line, like `tests/budgets.rs::ten_sessions_idle_cpu_under_two_percent`): with the `AttachRun` rig, create `session-1` with an idle fake agent, attach, then over a 2 s window read `utime + stime` of the oxherd process (`oxherd_pid` of the pane) and assert it used under 2% of one core (`getconf CLK_TCK` ticks, as `tests/budgets.rs::idle_cpu_stays_under_two_percent_and_the_screen_holds`); then detach within `ATTACH_BUDGET`. This checks the plan's idle-CPU budget for the attached loop (depends on T018)

**Checkpoint**: US1 and US2 both work; the 500 ms attach/detach budget and the attached idle-CPU budget (T038) pass.

---

## Phase 5: User Story 3 - One bell when many agents finish together (Priority: P2)

**Goal**: Qualifying changes within the closed 1 s interval produce one bell; every row still updates on its own.

**Independent Test**: Four fake agents go Working → Idle within one second: exactly one bell, four Idle rows with their own time in status; a later change after the interval rings again.

The coalescing rule is already in `BellState::decide` (T005); this phase proves it end to end through `App` and real tmux. If a test is red, fix `src/status/bell.rs` or the `poll_host` wiring.

### Tests for User Story 3 ⚠️

- [X] T019 [US3] In `src/ui/mod.rs` tests add `four_sessions_ring_once` (A, B on one tick, C, D on the next: one ring, header counts follow), `coalesced_rows_update_individually` (every row, count, time in status, and preview equals the no-bell result), `exactly_one_second_is_absorbed_and_later_rings` (ticks at 0.5, 1.5 → one ring; 0.5, 2.0 → two), a 400 ms stream over 10 s on `FakeTimer` with no two rings ≤ 1 s apart and each ring on a tick that shows a change, and `attached_change_does_not_touch_the_interval` (A attached and B on the same second: one ring; A first, B at +0.5 s: ring at +0.5 s)
- [X] T020 [P] [US3] In `tests/live_status.rs` add `four_sessions_finishing_together_ring_once` per quickstart.md §3.2 (four real-tmux fake agents, all Idle, ring count 1, own time in status; the test sets `services.timing.coalesce` to 60 s so the count does not depend on real clock spacing between ticks; coalescing edges stay covered by the `FakeTimer` tests of T004 and T019)

### Implementation for User Story 3

- [X] T021 [US3] Run T019/T020 and fix any red in `src/status/bell.rs` or the candidate/ring code of `App::poll_host` in `src/ui/mod.rs` (one decision per tick; no deferred or queued bell; quiet candidates never touch `last_rung`) (depends on T018, T019, T020)

**Checkpoint**: US1, US2, US3 independently green.

---

## Phase 6: User Story 4 - No bell when nothing new needs me (Priority: P2)

**Goal**: Replace the US1 placeholders. A session's first status decided by this run never rings, and a session whose Stop or Delete is in progress never rings. All other changes stay silent.

**Independent Test**: A scripted matrix of every other change, plus a relaunch against sessions whose screens changed while the manager was closed: 0 bells.

### Tests for User Story 4 ⚠️ write first, see them fail

- [X] T022 [US4] In `src/status/mod.rs` tests add `agreeing`/`decided` cases for data-model.md `Observation.agreeing` and `Observation.decided`: `agreeing` +1 saturating when a step returns neither `pending` nor `change`, 0 on `pending`, `change`, or `forget_pending`; `decided` set at `HOLD` agreeing observations or on any applied change, never cleared; a new record starts `false`
- [X] T023 [US4] In `src/ui/mod.rs` tests add `first_decision_after_launch_is_silent` (saved Working, first held verdict Idle or Waiting), `confirmed_saved_working_then_idle_rings` (B-02), `no_bell_while_stopping` (Stop and Delete in progress; no interval touch), `flicker_never_rings` (alternating screens faster than the hold), `failed_capture_rings_nothing_and_restarts_baseline_count`, and silent cases for Starting → Idle/Working/Waiting, Waiting ↔ Idle, Waiting/Idle → Working, any → Exited (from `ended`, `mark_exited`, and `after_attach`), and `?` gain/loss (depends on T022)
- [X] T024 [P] [US4] In `tests/live_status.rs` add `relaunch_rings_nothing` per quickstart.md §3.3 (state saved with one Working session, agent switched to `idle-empty.screen` while no manager runs; launch, wait for the Idle row, ring count 0)

### Implementation for User Story 4

- [X] T025 [US4] In `src/status/mod.rs` add `agreeing: u8` and `decided: bool` to `Observation` per data-model.md `Observation.agreeing` and `Observation.decided`; update them in the tracker step and in `forget_pending` as T022 specifies (depends on T022)
- [X] T026 [US4] In `App::poll_host` / `App::observe` in `src/ui/mod.rs` replace the placeholders of T011: `decided` is the session's `Observation.decided` read before this tick's change is applied, `stopping` is `self.stopping.contains_key(&id)` (the map the `stopping…` marker uses, B-09) (depends on T025, T023)

**Checkpoint**: US1–US4 independently green; SC-002 and SC-005 hold.

---

## Phase 7: User Story 5 - Turn the bell off, and degrade quietly (Priority: P3)

**Goal**: `settings.bell_enabled` lives in saved state version 6 (on by default, required in v6, versions 1–5 load as on), is carried unchanged by every write, and turns the bell off when `false`. A terminal that discards the bell changes nothing.

**Independent Test**: Load state with the setting off: no bell in any scenario above. Load a state without it, and a damaged one: bell on. Run with `RecordingBell` standing in for a discarding terminal: same lists, counts, and notices.

### Tests for User Story 5 ⚠️ write first, see them fail

- [X] T027 [P] [US5] In `tests/common/mod.rs` add v6 state helpers (valid file with a given `bell_enabled`, files with `settings` absent, `bell_enabled` absent, `"yes"`, `1`, `null`, `settings` not an object, and v1–v5 and v7 files) per contracts/state-store.md
- [X] T028 [US5] In `tests/state_store.rs` add `v1_to_v5_load_with_bell_on`, `v6_missing_settings_is_damaged` (reason contains `settings`), `v6_bad_bell_enabled_is_damaged` (reason contains `bell_enabled` for the absent case and `expected a boolean` for a wrong type; copy kept aside; defaults loaded), `writes_keep_the_loaded_bell_setting` (a loaded `false` survives every write kind), `version_7_is_newer`, and `written_state_has_only_bell_enabled_in_settings` (FR-015) (depends on T027)
- [X] T029 [P] [US5] In `src/store/mod.rs` tests add `v6_*` unit cases: round trip, key order `version, next_project_id, projects, next_session_id, sessions, settings`, unknown fields ignored, `SavedState::default()` carries `bell_enabled: true`
- [X] T030 [US5] In `src/ui/mod.rs` tests add `bell_off_never_rings` (replay the scenarios of US1–US4 with `bell_enabled = false`; rows, counts, preview, and time in status unchanged) and `discarded_bell_changes_nothing` (`RecordingBell` writes nothing: same notices, lists, and counts, and no notice mentions the bell) (depends on T026)

### Implementation for User Story 5

- [X] T031 [US5] In `src/store/mod.rs` set `CURRENT_VERSION = 6`, add `StoredSettings { bell_enabled: bool }` as required `settings` on `SavedState` (no `serde(default)`) per data-model.md `Settings.bell_enabled` and contracts/state-store.md, and in `load` insert `"settings": {"bell_enabled": true}` into the JSON of every version 1–5 file before deserializing; version 7+ stays `Newer`; update the newer-version text to name 6 in `src/error.rs` (`LaunchError::StateFromNewerVersion`) (depends on T028, T029)
- [X] T032 [US5] Change `From<(&ProjectList, &SessionList)> for SavedState` to `From<(&ProjectList, &SessionList, &Settings)>` in `src/store/mod.rs` and update every write site: `src/store/mod.rs`, `src/store/sink.rs`, `src/launch.rs`, `src/ui/mod.rs`, and `tests/projects.rs` (find them with `grep -rn "SavedState::from" src tests`); each passes the settings it has, never a default (depends on T031)
- [X] T033 [US5] In `src/launch.rs` fill `App.settings` from the loaded state (expose the loaded `Settings` through the existing load result) so every write carries the loaded value; nothing in this slice changes `app.settings` (depends on T032, T030)

**Checkpoint**: All five stories independently green; SC-006 and SC-007 hold.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Checks that span stories, and the gates.

- [X] T034 [P] In `tests/architecture.rs` add `bell_byte_written_only_in_ui_terminal` (the BEL byte appears among production sources only in `src/ui/terminal.rs`); confirm `processes_are_spawned_only_in_process_rs`, `no_network_code_in_src`, and `dependencies_are_exactly_the_planned_set` still pass unchanged
- [X] T035 In `src/ui/mod.rs` tests add `snapshot_identical_with_and_without_bell` (`TestBackend`, SC-009), `bell_keeps_open_form_and_selection`, `bell_adds_no_host_call` (`ScriptedHost` call log equal with the bell on and off, FR-019), and `keys_answer_after_a_ring` (FR-021)
- [X] T036 Run the four gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`); fix every finding
- [X] T037 Run `cargo test --all-targets bell`, then the residue check `pgrep -u "$(id -u)" -f 'tmux.*oxherd-test' || echo "no residue"`; walk the requirement → check table of quickstart.md §2 and confirm every named test exists and passes

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (1)**: none.
- **Foundational (2)**: after Setup; blocks every story.
- **US1 (3)**: after Foundational. MVP.
- **US2 (4)**: after Foundational; T017 and T018 also need the `poll_host` wiring of US1 (T011).
- **US3 (5)**: after US1 and US2 (its attached-interval test needs the attached loop, T018).
- **US4 (6)**: after US1 (replaces the placeholders of T011). Independent of US2 and US3 apart from sharing `src/ui/mod.rs`.
- **US5 (7)**: store work (T027–T029, T031, T032) needs only Foundational; T030 and T033 need US4 (T026) so `bell_off_never_rings` replays all scenarios.
- **Polish (8)**: after the stories it checks.

### Within a story

Tests are written and seen to fail first; then core code; then wiring. Tasks that edit `src/ui/mod.rs` (T009, T011, T017, T018, T019, T021, T023, T026, T030, T035) are sequential even across stories.

### Story dependency summary

- US1: none after Foundational.
- US2: shares `poll_host` wiring with US1; testable alone with the scripted host.
- US3: uses US1 + US2.
- US4: uses US1.
- US5: uses US4 for its full replay; its store part stands alone.

---

## Parallel Examples

```text
# Foundational: two independent chains
Chain A: T004 → T005                 (src/status/bell.rs)
Chain B: T006 → T007                 (src/ui/terminal.rs)

# US2: process layer and a live test can start together
T013 → T014 → T015 → T016            (process.rs, session_host/)
T010 (US1 live test) and T020, T024 (other live tests) are [P] against everything in src/

# US5: store work in parallel with UI tests
T027 → T028 → T031                   (tests/common, tests/state_store.rs, src/store/mod.rs)
T029                                  (src/store/mod.rs tests; same file as T031, so finish it before T031)
```

---

## Implementation Strategy

### MVP first (US1)

1. Phase 1 and Phase 2.
2. Phase 3 (US1). Stop and validate: `cargo test --all-targets bell`.
3. The MVP rings on every Working → Waiting/Idle change, including a stale first decision. US4 removes that, so do not ship US1 alone.

### Incremental delivery

1. Setup + Foundational → pure decision, output, and fields ready.
2. US1 → bell on detached changes.
3. US2 → bell keeps working during an attach; attached session quiet.
4. US3 → coalescing proven end to end.
5. US4 → baseline and stop rules wired (release gate: US1 + US2 + US4 together).
6. US5 → stored setting, version 6, every write carries it.
7. Polish → architecture check, snapshots, gates.

---

## Notes

- Out of autonomous scope (plan.md): hearing the bell in real terminals, watching a real attached Claude Code session while another rings, confirming the macOS CI job. Do not add tasks for them.
- Never write the BEL byte outside `src/ui/terminal.rs`; never log, store, or send anything about a bell (FR-015, FR-020).
- Commit after each task or logical group; stop at any checkpoint to validate.
