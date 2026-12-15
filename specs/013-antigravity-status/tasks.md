---

description: "Task list for Live Status for Antigravity Sessions"
---

# Tasks: Live Status for Antigravity Sessions

**Input**: Design documents from `/specs/013-antigravity-status/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (tool-adapter.md, status-pipeline.md, main-screen.md), quickstart.md

**Tests**: Requested. The spec (FR-015, SC-001 to SC-013) and the constitution (II, test-first) require them. In each story, write the test tasks first and see them fail before the implementation tasks.

**Organization**: Tasks are grouped by user story. Every story is independently testable.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5, from spec.md
- Paths are relative to the repository root.
- `data-model.md` citations use the form `Entity.field`. The canonical constraint lives there. Tasks do not repeat it.

## Path Conventions

Single Rust crate (library plus binary): `src/`, `tests/`. No new module, directory, crate, setting, key, or saved-state field (FR-019). State format stays at version 8.

---

## Phase 1: Setup

**Purpose**: Know the baseline before any change.

- [X] T001 Run the four gates from quickstart.md §1 at the repository root (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). All four must exit 0 before any edit. If one fails, stop and report it.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The mode type, the registry rename, the pure `status::observe`, and the sample set. Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T002 In `src/adapters/antigravity.rs`, add `pub enum StatusMode { Full, Reduced }` (variants per `data-model.md` `StatusMode.Full` and `StatusMode.Reduced`, derives per `data-model.md` `StatusMode`). Turn `Antigravity` into `pub struct Antigravity { mode: StatusMode }` (derives `Debug, Clone, Copy`) with `pub const fn new(mode)`, `pub const fn mode(&self)`, `pub const SHIPPED_MODE: StatusMode`, and `pub const SHIPPED: Antigravity = Antigravity::new(SHIPPED_MODE)` (R-01, contracts/tool-adapter.md §1). Make `classify`, `is_selection_dialog`, and `capabilities` match on `self.mode`. For now only the `Reduced` arms are real (the 012 answers per `data-model.md` `Antigravity adapter.classify(screen)`, `Antigravity adapter.is_selection_dialog(screen)`, `Antigravity adapter.capabilities()`); the `Full` arms return the same values with a `// replaced in US1` comment. Set `SHIPPED_MODE = StatusMode::Reduced` for now so the tree stays green. T024 flips it to `Full`. Keep `id`, `display_name`, `command`, and `is_ready` identical for both modes. Update the unit tests of this file only as far as needed to compile: `Antigravity` becomes `Antigravity::SHIPPED`.
- [X] T003 [P] Registry rename in `src/adapters/mod.rs`: `SUPPORTED_TOOLS` uses `&Antigravity::SHIPPED`, and the bare `Antigravity` value references in its tests (around lines 477, 580, 644 to 650) become `Antigravity::SHIPPED`. Mechanical only. Depends on T002.
- [X] T004 [P] Registry rename in `src/sessions/mod.rs`: `ToolId::adapter` returns `&Antigravity::SHIPPED` for `ToolId::Antigravity`. Depends on T002.
- [X] T005 [P] Mechanical rename in the test crates that name the unit struct: `tests/adapter_contract.rs` (line ~220) and `tests/antigravity_samples.rs` (every `Antigravity.` call) use `Antigravity::SHIPPED`. Also fix any bare `Antigravity` value in `src/ui/testing.rs` if `cargo build --all-targets` reports one. Depends on T002.
- [X] T006 Write the `observe_*` table tests P1 to P6 from contracts/status-pipeline.md §1 in `src/status/mod.rs` (`mod tests`). Cover the whole mapping of `data-model.md` "Observed mapping" (all 8 rows), including P1 and P2 (equal to today's mapping). They must fail to compile or fail before T007.
- [X] T007 Implement `pub fn observe(status: SessionStatus, capabilities: Capabilities, classification: Option<Classification>, ready: bool) -> Observed` in `src/status/mod.rs`, exactly per `data-model.md` "Observed mapping" and research R-03. It is pure and reads only `capabilities.readiness`. Depends on T006.
- [X] T008 In `src/ui/mod.rs`, replace the inline `match observation.last { … }` in `App::observe` (around line 1700) with one call to `crate::status::observe(session.status, adapter.capabilities(), observation.last, observation.ready)`. Do not change `step`, `target`, or `HOLD`. The existing `src/ui/mod.rs` tests must stay green (Claude Code unchanged, FR-016). Depends on T007.
- [X] T009 [P] Add the header fields `expect`, `confidence`, and (where it applies) `question` to the 10 feature-012 samples in `tests/samples/antigravity/` (`starting-blank`, `starting-login`, `starting-first-run`, `starting-trust`, `starting-loading`, `ready-empty`, `ready-extra-lines`, `ready-typed`, `unknown-shape`, `permission-like`). Use the values of research.md R-05 first table. Fields follow `data-model.md` `Recorded sample.expect`, `Recorded sample.confidence`, and `Recorded sample.question`. Keep `antigravity-version`, `ready`, and the screen body byte for byte.
- [X] T010 [P] Author `tests/samples/antigravity/working-activity.screen`: a screen with a braille spinner line (and `esc to interrupt`) and no dialog (R-02 Activity cue; R-05 second table). Header per `data-model.md` `Recorded sample.antigravity-version`, `Recorded sample.ready`, `Recorded sample.expect`, `Recorded sample.confidence`.
- [X] T011 [P] Author `tests/samples/antigravity/working-with-input.screen`: activity rows above an input row that holds typed text (`ready: yes`, `expect: working`). Same header fields as T010.
- [X] T012 [P] Author `tests/samples/antigravity/waiting-permission-command.screen`: a permission request for a command as a numbered choice with one `❯` pointer and no input row below it (A-P2). Same header fields, plus `Recorded sample.question` (the exact row that ends in `?`).
- [X] T013 [P] Author `tests/samples/antigravity/waiting-question.screen`: a question dialog with numbered options (for example "Type something else"), one `❯` pointer, no input row below. Same header fields, plus `Recorded sample.question`.
- [X] T014 [P] Author `tests/samples/antigravity/waiting-choice.screen`: a choice among numbered options (plan or approach), one `❯`, no input row below. Same header fields, plus `Recorded sample.question`.
- [X] T015 [P] Author `tests/samples/antigravity/idle-plain-question.screen`: a plain-text question in the agent output above a live input row, with no numbered choice (`ready: yes`, `expect: idle`). Same header fields as T010.
- [X] T016 [P] Author `tests/samples/antigravity/idle-transcript-old-permission.screen`: an answered numbered permission request in the history, then work output, then a live input row at the bottom (`ready: yes`, `expect: idle`). It must show that the old dialog has an input row below it (FR-005). Same header fields as T010.
- [X] T017 [P] Author `tests/samples/antigravity/conflicting-permission-and-activity.screen`: a live numbered `❯` permission choice and a braille spinner line on the same screen (`ready: no`, `expect: undecidable`, `confidence: low`). Same header fields as T010, with no `question`.

**Checkpoint**: Foundation ready. `cargo test --all-targets` is green with `SHIPPED_MODE = Reduced`. The status pipeline leaves Starting through readiness. The 18 samples exist.

---

## Phase 3: User Story 1 - See Antigravity agents' Working, Waiting, and Idle beside Claude Code (Priority: P1) 🎯 MVP

**Goal**: The shipped Antigravity adapter is in full mode and classifies Working, Waiting (with the question row), and Idle. Starting leaves through readiness. A held prompt is delivered at Idle. The Quick prompt selection warning applies.

**Independent Test**: In the manager rig with the real `Antigravity::SHIPPED`, replay `ready-empty`, `working-activity`, `waiting-permission-command`, `working-activity`, `ready-empty` at 500 ms ticks. The row shows Idle, Working, Waiting, Working, Idle, each on the second observation (quickstart scenario A).

### Tests for User Story 1 (write first, they must fail)

- [X] T018 [US1] Rewrite `tests/antigravity_samples.rs` for both modes per contracts/tool-adapter.md §4: parse and validate the header fields `Recorded sample.antigravity-version`, `Recorded sample.ready`, `Recorded sample.expect`, `Recorded sample.confidence`, `Recorded sample.question`; `REQUIRED` becomes the 18 names; assertions 1 to 6 of §4 (full mode via `Antigravity::new(StatusMode::Full)`, reduced via `Antigravity::new(StatusMode::Reduced)`, so the test does not depend on `SHIPPED_MODE`). Replace the old "never classified" and "no selection" assertions. Depends on T005, T009 to T017.
- [X] T019 [US1] In `src/adapters/antigravity.rs` `mod tests`, write the full-mode tests (they fail first): `registered_instance_is_full_mode` (`Antigravity::SHIPPED.mode() == StatusMode::Full`), `reduced_mode_is_the_012_adapter`, `identity_and_ready_cue_equal_in_both_modes`, a full-mode `capabilities` test, the cue tables of contracts/tool-adapter.md §3 (activity by spinner and by `esc to interrupt`; live dialog with and without a question row; dialog with an input row below is not live; typed input is Idle; plain-text question is Idle; activity plus live dialog is undecidable; unknown is undecidable; `>`-prefixed row is not an option), and `is_selection_dialog` true iff Waiting. Move `capabilities_are_readiness_without_idle` and `it_has_no_detection_and_no_selection_dialog` to the reduced instance (allowed changed checks, plan.md). Same file as T020, so do it first.
- [X] T020 [US1] Rig tests in `src/ui/mod.rs`, in the test module that holds `antigravity_adapter` and `antigravity_sample` (around line 11713), using the real `ToolId::Antigravity.adapter()`: `full_antigravity_login_and_trust_stay_starting`, `full_antigravity_ready_idle_leaves_starting_for_idle`, `full_antigravity_ready_unknown_is_working_marked` (FR-020, SC-013), `full_antigravity_working_waiting_idle_sequence` (quickstart scenario A without the bell and jump checks, which US2 adds), `full_antigravity_held_prompt_delivered_at_idle` (once, verbatim, never at Waiting), `full_antigravity_held_prompt_once_across_restart_and_save_failure` (SC-008; model on `d7_never_twice_across_a_restart_and_a_save_failure`: a crash between the save and the send, then a relaunch from the saved state, gives at most one send; with a failing save nothing is sent at Idle, and exactly one send follows the first save that works), and `quick_prompt_to_waiting_antigravity_warns` (FR-013). Rename `antigravity_never_waits_idles_or_rings` to `reduced_antigravity_never_waits_idles_or_rings` and make it build `static REDUCED: Antigravity = Antigravity::new(StatusMode::Reduced)` with a `fn reduced_antigravity(_: ToolId) -> &'static dyn AgentTool` (R-06). Depends on T008, T009 to T017.
- [X] T021 [P] [US1] In `tests/budgets.rs`, add `antigravity_waiting_within_2_s` (fake `antigravity` script that prints `ready-empty`, then `waiting-permission-command` on a trigger file; the row shows Waiting within 2 s). Change `antigravity_status_change_within_2_s` to Starting → Idle in full mode. Reuse the existing trigger-file helpers (R-08).
- [X] T022 [P] [US1] In `tests/antigravity_sessions.rs`, replace `"Working ?"` with the full-mode status of the fake script's ready screen, which is Idle (lines ~91, 138, 229, 237). Update `held_prompt_is_delivered_once_after_ready` so delivery happens at Idle. Add `relaunch_shows_waiting_without_bell` (FR-017, SC-011): a saved running session whose current screen is a permission request shows Waiting after relaunch, with no bell. Keep `no_secret_or_output_in_state` green.

### Implementation for User Story 1

- [X] T023 [US1] Implement the full-mode cues in `src/adapters/antigravity.rs` per research R-02 and contracts/tool-adapter.md §3: `inner(row)`, bottom zone (last 14 non-blank rows), ready rows (last 8, reuse `is_input_row` so Input equals `is_ready`), Activity, option rows, Live dialog with its question row, then the answer table. Wire the `Full` arms per `data-model.md` `Antigravity adapter.classify(screen)`, `Antigravity adapter.is_selection_dialog(screen)`, and `Antigravity adapter.capabilities()`. No `unwrap`, `expect`, `panic`, or `unsafe`; use `Option` and iterators. Every answer must satisfy `Classification::is_valid_for(screen)`. Depends on T019.
- [X] T024 [US1] Flip `SHIPPED_MODE` to `StatusMode::Full` in `src/adapters/antigravity.rs` (remove the temporary `Reduced` and the `// replaced in US1` comments). Move `antigravity_has_no_detection` in `src/adapters/mod.rs` to `Antigravity::new(StatusMode::Reduced)` and add a full-mode counterpart (allowed changed check). Then run `cargo test --all-targets` and fix only the checks that the Clarifications list as allowed to change. Depends on T020, T021, T022, T023.

**Checkpoint**: Antigravity rows show Working, Waiting, and Idle. US1 is testable alone with `cargo test --lib full_antigravity`, `cargo test --test antigravity_samples`, `cargo test --test antigravity_sessions`, and `cargo test --test budgets antigravity`.

---

## Phase 4: User Story 2 - Hear the bell and jump to Antigravity agents that need me (Priority: P1)

**Goal**: Bell, jump key, preview, and header counts treat a Waiting Antigravity session exactly like a Waiting Claude Code session. No code change outside the adapter is expected (R-07); this phase proves it.

**Independent Test**: Make an Antigravity session Waiting: one bell. Press the jump key: the row is selected and the preview starts at the question line. Make 10 sessions of both tools finish at once: one bell.

### Tests for User Story 2

- [X] T025 [US2] In `src/ui/mod.rs` (same test module as T020), add rig tests with the real adapter: `full_antigravity_waiting_rings_once`, `full_antigravity_idle_bell_follows_006_rule`, `full_antigravity_bell_off_is_silent`, `full_antigravity_mixed_fleet_rings_once` (10 sessions of both tools, SC-007), `full_antigravity_jump_visits_waiting_rows_in_order_and_wraps` (also unfolds a folded project), `full_antigravity_preview_starts_at_question_row`, `full_antigravity_flicker_shows_nothing_and_rings_nothing` (SC-006), and `full_antigravity_mixed_fleet_does_not_cross_status`. Depends on T024.
- [X] T026 [P] [US2] In `tests/live_status.rs`, add `antigravity_waiting_rings_and_w_jumps` (real tmux with the throwaway socket and `TempEnv`; fake `antigravity` script prints the ready screen, then `waiting-permission-command` on a trigger file). Assert: row Waiting within 2 s, one bell byte in the terminal sink, `w` selects the row. Depends on T024.

### Implementation for User Story 2

- [X] T027 [US2] Run T025 and T026. If a check fails because of a rule outside `src/adapters/antigravity.rs`, fix the rule only where it names no tool (FR-009). Expected result: no source change, because bell, jump, and preview already read `Waiting` and `Classification.question`. Record the outcome of the run in the commit message.

**Checkpoint**: US1 and US2 both pass. The attention loop is closed for both tools.

---

## Phase 5: User Story 3 - Never be misled by an Antigravity screen the manager cannot read (Priority: P1)

**Goal**: Unknown or mixed screens are `undecidable`, so the row shows Working ` ?` and never Waiting or Idle. An old answered dialog is never Waiting.

**Independent Test**: Replay `unknown-shape`, `conflicting-permission-and-activity`, and `idle-transcript-old-permission` through the adapter and the pipeline. 0 Waiting, 0 bells for the first two. The third is Idle.

### Tests for User Story 3

- [X] T028 [US3] In `src/ui/mod.rs` (same test module), add `full_antigravity_unknown_is_working_marked` (`unknown-shape` after Starting: Working with `low_confidence`, 0 Waiting, 0 Idle, 0 bells; Attach stays usable), `full_antigravity_conflicting_is_working_marked`, `full_antigravity_old_permission_is_idle_not_waiting`, `full_antigravity_starting_undecidable_stays_starting`, and `full_antigravity_plain_question_is_idle`. Depends on T024.
- [X] T029 [P] [US3] In `src/adapters/antigravity.rs` `mod tests` (add after the T019 tests, same file so run after T023), add table tests for edge cases not yet pinned: a numbered list without `❯` is not a dialog; two `❯` rows are not a dialog; a list with fewer than 2 options, or not numbered from 1 in order, is not a dialog; an option run broken by a non-option row is not a dialog; a question row more than 4 non-blank rows above option 1 gives `waiting` with no question; text typed in the input row below is still Idle. Each answer must satisfy `is_valid_for`.

### Implementation for User Story 3

- [X] T030 [US3] Run T028 and T029. Fix any cue in `src/adapters/antigravity.rs` that a failing case exposes (the fix stays in the adapter, US5). Expected result: little or no change, since T023 already encodes the rules. Depends on T028, T029.

**Checkpoint**: SC-003 and SC-004 hold in full mode.

---

## Phase 6: User Story 4 - Say so when Antigravity cannot be read reliably (Priority: P2)

**Goal**: Reduced mode is a complete, tested alternative: Starting, Working ` reduced status`, Exited. No Waiting, no Idle, no bell, no jump target. Held prompts are delivered at Working.

**Independent Test**: Run the reduced instance over every sample. After readiness the row is `● Working reduced status`, with 0 Waiting, 0 Idle, 0 bells, and the jump key skips it.

### Tests for User Story 4

- [X] T031 [US4] In `src/status/mod.rs` `mod tests`, add the `reduced_status` table: `Capabilities { readiness, idle }` → `reduced_status(tool)` is true iff `idle: false`, for the fakes, Claude Code, and both Antigravity modes. Write it first so it fails to compile before T033.
- [X] T032 [P] [US4] In `src/ui/render.rs` `mod tests`, add the snapshot tests of contracts/main-screen.md §3: `reduced_status_note_on_working_row_without_idle` (readiness fake, `idle: false`; Working with and without `low_confidence` both show ` reduced status`), `no_reduced_note_with_idle` (scripted fake), `reduced_note_only_on_working` (Starting, Waiting, Idle, Exited carry no note), `reduced_note_survives_narrowing` (model on `low_confidence_flag_survives_narrowing`), and a `reduced` case in `antigravity_rows_snapshot`. The flag field is `Session row flags.reduced` in `data-model.md`; the flag order is the table in `data-model.md` "Session row flags".
- [X] T033 [US4] Add `pub fn reduced_status(tool: &dyn AgentTool) -> bool` to `src/status/mod.rs` as `!tool.capabilities().idle` (R-04). Keep the `capabilities(` call in this file so `tests/architecture.rs::capabilities_read_only_by_observe_and_delivery` stays unchanged. Depends on T031.
- [X] T034 [US4] In `src/ui/render.rs`, add `reduced: bool` to `Flags` (`Session row flags.reduced`; default `false`), choose the flag text in the order of contracts/main-screen.md §1, and give `render_rows` the adapter lookup (`services.adapter`) from `render`, so it sets `reduced` with `crate::status::reduced_status((services.adapter)(session.tool))`. Update the `session_line` doc comment. Depends on T032, T033.
- [X] T035 [US4] Rig tests in `src/ui/mod.rs` (same test module): `reduced_antigravity_*` with `Antigravity::new(StatusMode::Reduced)` through `rig.services.adapter` (R-06). Cover: every sample gives Working after readiness and never Waiting or Idle; row text `Working reduced status`; 0 bells; jump skips the row; header counts show Working; Exited when the process ends; `reduced_antigravity_held_prompt_delivered_at_working` (once, verbatim, at the first Working after readiness); `reduced_antigravity_held_prompt_once_across_restart_and_save_failure` (SC-008; the same restart and save-failure cases as the full-mode test of T020, delivery at Working); Attach, Stop, and Delete still work on the row (FR-018). Depends on T034.
- [X] T036 [US4] Check the existing render and rig tests that draw a Working row through an `idle: false` fake (for example the `TOOLS` table around `src/ui/mod.rs:18344`, which uses `adapter_with_readiness`). Change only expectations of ` ?` that become ` reduced status`. These are the allowed changed checks of the Clarifications. Do not edit any Claude Code check. Depends on T034.

**Checkpoint**: Reduced mode works end to end. `cargo test --lib reduced_antigravity` passes. Flipping `SHIPPED_MODE` is the only change needed to ship reduced mode.

---

## Phase 7: User Story 5 - The status rules stay in the Antigravity adapter (Priority: P2)

**Goal**: The shared contract suite and the architecture guards prove that tool knowledge stays in the adapter and Claude Code is unchanged.

**Independent Test**: `cargo test --test adapter_contract --test antigravity_samples --test detection_samples --test architecture` passes, and `git diff main -- src/adapters/claude_code.rs` is empty.

### Tests for User Story 5

- [X] T037 [P] [US5] In `tests/adapter_contract.rs`, make `antigravity_keeps_the_contract` run `check_contract` over every screen of both sample directories for `Antigravity::new(StatusMode::Full)` and for `Antigravity::new(StatusMode::Reduced)` (contracts/tool-adapter.md §5, SC-009). The fake and Claude Code cases stay unchanged. Depends on T024.
- [X] T038 [P] [US5] In `tests/architecture.rs`, add `status_mode_named_only_in_adapters`: `StatusMode` and `SHIPPED_MODE` appear in production code only under `src/adapters/`. Loop over `production_sources()` with `is_under(&rel, "adapters")`, like `adapters_named_only_where_allowed`; do not use `assert_only_under`, because it scans test modules too (`files_containing` uses `sources()`), and the tests of T020, T031, and T035 name `StatusMode` legitimately. Leave `adapters_named_only_where_allowed`, `capabilities_read_only_by_observe_and_delivery`, and `dependencies_are_exactly_the_planned_set` unchanged. Depends on T024.

### Implementation for User Story 5

- [X] T039 [US5] Run `cargo test --test adapter_contract --test antigravity_samples --test detection_samples --test architecture`. If `adapters_named_only_where_allowed` or the capability guard fails, move the offending code into the adapter or `src/status/mod.rs`; do not edit the guard. Then confirm `git diff main -- src/adapters/claude_code.rs tests/samples/claude_code` is empty (FR-016, SC-010). Depends on T037, T038.

**Checkpoint**: All five stories pass independently.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [X] T040 [P] Run the gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`). Fix every warning without `#[allow]`. Check that tests leave no tmux socket or temp directory behind.
- [X] T041 [P] Check quickstart.md §2 requirement map against the code: every named test exists with that name. Fix names in the tests, or update the quickstart rows, so they match. Edit `specs/013-antigravity-status/quickstart.md` only for names.
- [X] T042 Run scenarios A to E of quickstart.md §3 and check the expected results. Confirm `git diff main --stat` touches only the files listed in quickstart.md §4. Depends on T040.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Phase 1. It blocks every story.
- **US1 (Phase 3)**: after Phase 2. It is the MVP and sets `SHIPPED_MODE = Full` (T024).
- **US2 and US3**: after T024. They can run in parallel with each other, but T025, T028, and T035 share the `src/ui/mod.rs` test module, so edit that file one task at a time.
- **US4**: needs Phase 2 only (the reduced instance is built directly). It can run in parallel with US1 as long as `src/ui/mod.rs`, `src/status/mod.rs`, and `src/adapters/antigravity.rs` edits do not overlap. T035 needs T020 (the shared helpers).
- **US5**: after T024.
- **Polish**: after the stories you ship.

### Within Each Story

- Tests first, and they must fail.
- Adapter before rig tests that use it. Pure functions before the code that calls them.
- Same-file tasks run in order, never in parallel.

### Task-level dependencies (non-obvious)

- T003, T004, T005 need T002.
- T008 needs T007, and T007 needs T006.
- T018 needs T005 and T009 to T017.
- T023 needs T019. T024 needs T020 to T023.
- T034 needs T032 and T033. T035 and T036 need T034.

### User Story Dependencies

- **US1 (P1)**: after Foundational. No dependency on other stories.
- **US2 (P1)**: needs the full-mode adapter from US1 (T024).
- **US3 (P1)**: needs the full-mode adapter from US1 (T024).
- **US4 (P2)**: independent of US1 at the adapter level. It shares test helpers with US1.
- **US5 (P2)**: needs US1 and US4 so that both modes exist.

---

## Parallel Examples

### Foundational samples (T009 to T017, nine files)

```text
Task: "Add expect/confidence/question headers to the 10 samples in tests/samples/antigravity/"
Task: "Author tests/samples/antigravity/working-activity.screen"
Task: "Author tests/samples/antigravity/waiting-permission-command.screen"
Task: "Author tests/samples/antigravity/conflicting-permission-and-activity.screen"
```

### User Story 1 tests (different files)

```text
Task: "antigravity_waiting_within_2_s in tests/budgets.rs"
Task: "Idle expectations and relaunch_shows_waiting_without_bell in tests/antigravity_sessions.rs"
Task: "Rewrite tests/antigravity_samples.rs for both modes"
```

### User Story 4 tests (different files)

```text
Task: "reduced_status table in src/status/mod.rs"
Task: "reduced note snapshots in src/ui/render.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2 (the tree stays green, `SHIPPED_MODE = Reduced`).
2. Phase 3: US1 (cues, flip to `Full`).
3. **Stop and validate**: `cargo test --lib full_antigravity`, `cargo test --test antigravity_samples`, `cargo test --test budgets antigravity`.

### Incremental Delivery

1. Setup and Foundational: the pipeline rule and the samples.
2. US1: status shown (MVP).
3. US2: bell, jump, preview proven.
4. US3: unknown and mixed screens proven.
5. US4: reduced mode and its row note (the fallback).
6. US5: contract and architecture proof.
7. Polish: the four gates and quickstart scenarios.

### Parallel Team Strategy

After Phase 2, one developer takes US1. A second takes US4 in `src/status/mod.rs` and `src/ui/render.rs`. US2, US3, and US5 follow T024.

---

## Out of autonomous scope

- An operator compares the authored cues with screens of the real Antigravity CLI, and sets `SHIPPED_MODE` to `StatusMode::Reduced` if the Waiting cue is unreliable (spec A-1, A-3, A-9). This is not a task.

## Notes

- [P] tasks touch different files and have no dependency on an unfinished task.
- `src/ui/mod.rs` is one very large file. Its tasks (T008, T020, T025, T028, T035, T036) are never [P].
- Do not edit `src/adapters/claude_code.rs`, `tests/samples/claude_code/`, any Claude Code check, or the `AgentTool` contract (FR-016).
- No new crate, setting, key, or saved-state field (FR-019).
- Commit after each task or logical group.
