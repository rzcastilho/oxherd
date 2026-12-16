---

description: "Task list for Run Antigravity Sessions"
---

# Tasks: Run Antigravity Sessions

**Input**: Design documents from `/specs/012-antigravity-sessions/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (tool-adapter, delivery, state-store, main-screen), quickstart.md

**Tests**: Included. The plan (constitution II) requires tests before or with the code, and each new test must fail first. Test tasks come before the implementation task they cover.

**Organization**: Tasks are grouped by user story. Phase 2 holds the pieces every story needs (adapter contract, `ToolId`, saved-state format 8, test helpers).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: User story the task belongs to (US1 to US5)
- Tasks that touch the same file are never marked [P] against each other, even across phases: run them in ID order.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`, unit tests inline in `src/**` (`#[cfg(test)]`). Citations such as "data-model.md `Capabilities.idle`" point at the canonical definition; do not restate the rule in code comments.

Gates (quickstart §1), run from the repository root: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Baseline and the authored screen samples that several stories replay

- [X] T001 Run the four gates from quickstart §1 on the untouched branch and note any failure that already exists (no file change)
- [X] T002 [P] Create `tests/samples/antigravity/` with the five not-ready samples `starting-blank.screen`, `starting-login.screen`, `starting-first-run.screen`, `starting-trust.screen`, `starting-loading.screen`, in the format of `tests/samples/claude_code/*.screen` and the headers of contracts/tool-adapter.md §4 (`antigravity-version: unverified (authored reproduction)`, `ready: no`, `---`, rows). `starting-blank` holds an empty screen and a screen of blank rows
- [X] T003 [P] Create `tests/samples/antigravity/ready-empty.screen`, `ready-extra-lines.screen`, `ready-typed.screen` with `ready: yes`: bordered input box with `│ >  … │` as the last rows; a banner above and help/footer lines below the box (box still in the last 8 non-blank rows); the box holding `│ > fix the tests │`
- [X] T004 [P] Create `tests/samples/antigravity/unknown-shape.screen` (text of no known layout, including `a > b` and `>>` mid-line) and `tests/samples/antigravity/permission-like.screen` (permission-style question with options, SC-005 replay input), both `ready: no`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Adapter contract additions, the new `ToolId`, saved-state format 8, and shared test helpers. No story starts before this phase is done.

**⚠️ CRITICAL**: `SESSION_TOOLS` is still Claude Code only at the end of this phase. Existing behavior and tests stay green.

- [X] T005 In `src/adapters/mod.rs` add the unit tests first (they fail to compile until the code exists): `FakeDetection` answers per data-model.md §3 table (`new`, `WITHOUT_DETECTION`, `ready_on`, `with_capabilities`) and `ToolLookup::display_names` order equal to `commands()`. Then add `Capabilities { readiness, idle }` (data-model.md `Capabilities.readiness`, `Capabilities.idle`), the `AgentTool::capabilities` and `AgentTool::is_ready` methods (contracts/tool-adapter.md §1), `FakeDetection` ready list with `ready_on(&[&str])` and `with_capabilities(Capabilities)`, and `ToolLookup::display_names() -> Vec<&'static str>`. Leave `SESSION_TOOLS` unchanged
- [X] T006 [P] In `src/adapters/claude_code.rs` implement `capabilities()` as `{ readiness: false, idle: true }` and `is_ready()` as always `false`, with a unit test for both; behavior of `classify` and `is_selection_dialog` unchanged
- [X] T007 [P] In `src/adapters/antigravity.rs` implement `capabilities()` as `{ readiness: true, idle: false }` and a placeholder `is_ready()` returning `false` (the real cue is T015), with a unit test for `capabilities`, `classify == None`, and `is_selection_dialog == false` for any screen
- [X] T008 [P] In `src/sessions/mod.rs` add `ToolId::Antigravity` (stored id per data-model.md `ToolId.as_str` = `"antigravity"`, display name `Antigravity`, adapter `&Antigravity`) to `as_str`, `parse`, `display_name`, `adapter`. Change the test assertion `ToolId::parse("antigravity") == None` into a round-trip test of both ids and add a test that an unknown id still parses to `None`
- [X] T009 In `src/store/mod.rs` write tests first, then set `CURRENT_VERSION = 8` and gate tool-id validation by file version (contracts/state-store.md §1, §2; data-model.md `sessions[i].tool`): version 1 to 7 accept only `claude`, version 8 accepts `claude` and `antigravity`, any other id is damaged with `sessions[i]: "tool" "<id>" is not a supported tool`, version > 8 is `Newer`. Update the written-version assertions (`version: 7` to `8` at the existing test sites) and add: version-7 file loads and is not rewritten until first change; version-8 file with an Antigravity session round-trips byte-stable
- [X] T010 [P] In `tests/state_store.rs` change the newer-version fixtures (`{"version":8}` to `{"version":9}`, `supported: 7` to `supported: 8`) and add `v8_antigravity_round_trips` and `v8_unknown_tool_is_damaged` (version-8 file with `"tool": "codex"`). Keep the existing version-7 `"tool"` damaged case unchanged
- [X] T011 [P] In `src/launch.rs` tests change the newer-version expectation `supported: 7` to `supported: 8` (near line 1205) and align any fixture version that must now be newer than 8
- [X] T012 [P] In `tests/common/mod.rs` add a scripted fake `antigravity` helper: prints a `Loading workspace…` screen, waits until a trigger file `$TMP/ready` exists (no sleep-based wait on timing), prints a bordered box with `│ > │`, then copies stdin to `$TMP/input`. Also a variant that records `$#`, `pwd`, and presence of a marker environment variable to a file. Build both on the existing `write_script`/`fake_tool*` helpers
- [X] T013 [P] In `src/ui/testing.rs` add a readiness fake adapter and a services helper for UI tests, built on `FakeDetection::ready_on`, so a rig can take a `ToolId` and an adapter fake (used by T023, T025, T032, T036)

**Checkpoint**: `cargo test --all-targets` is green with the new tool id, format 8, and trait methods in place. The form still offers Claude Code only.

---

## Phase 3: User Story 1 - Start an Antigravity session beside Claude Code sessions (Priority: P1) 🎯 MVP

**Goal**: With both tools installed, the form offers Antigravity; the session row shows `Antigravity`, leaves Starting after readiness holds, shows Working `?`, never Waiting or Idle, and survives a manager restart.

**Independent Test**: Fake `claude` and `antigravity` on a test `PATH`: open the form, pick Antigravity, confirm; the row shows `Antigravity`, the fake ran with no arguments in the workspace with the marker variable, and the row reaches Working `?` once the ready screen shows (quickstart §3 A, steps 1 to 4).

### Tests for User Story 1 (write first, confirm they fail)

- [X] T014 [P] [US1] In `src/adapters/antigravity.rs` add the ready-cue table tests from contracts/tool-adapter.md §3 (blank rows, login, loading, trust, `│ >  │`, `│ > fix the failing test │`, `>`, `a > b`, `>>`, `>foo`, `-> next`, `> ` row above 8 later non-blank rows)
- [X] T015 [P] [US1] In `src/status/mod.rs` add the transition-table tests: `starting_ready_once_stays_starting`, `starting_ready_twice_is_working_marked`, `starting_ready_startup_ready_stays_starting`, `starting_not_ready_forever_stays_starting`, `after_starting_readiness_observations_are_working_marked_at_once` (data-model.md §4 table; `Observation.ready` never saved)
- [X] T016 [P] [US1] In `src/ui/render.rs` add `antigravity_rows_snapshot`: Antigravity row in Starting, Starting with `slow start`, Working `?`, and Exited next to a Claude Code row of the same project, at wide and narrow widths (contracts/main-screen.md §3)
- [X] T017 [P] [US1] In `tests/antigravity_sessions.rs` (new file, shared test setup from `tests/common`) add `antigravity_runs_with_no_arguments_in_the_workspace` (fake records `$#`, `pwd`, marker variable) and `no_secret_or_output_in_state` (marker `OXHERD_TEST_SECRET=<random>` absent from `state.json` and every file under the state directory, along with the fake's output text; contracts/state-store.md §3)
- [X] T018 [P] [US1] In `tests/budgets.rs` add `antigravity_row_within_1_s_of_confirm` (SC-002) and `antigravity_status_change_within_2_s` (ready to Working `?`, and agent end to Exited; FR-016, SC-006)

### Implementation for User Story 1

- [X] T019 [US1] In `src/adapters/antigravity.rs` replace the placeholder `is_ready` with the ready cue of contracts/tool-adapter.md §3 (`READY_ROWS = 8`, strip one `│`/`┃` at each end, row exactly `>` or starting with `> `). Every cue constant stays in this file (depends on T014)
- [X] T020 [US1] In `src/status/mod.rs` add `Observed::Ready` and `Observed::NotReady`, the `Observation.ready` field, and the `target`/`step` rules of data-model.md §4 (Starting plus `Ready` held for `HOLD` = 2; `NotReady` keeps Starting and clears the count; any live status other than Starting plus `Ready`/`NotReady` shows Working `?` at once). The `NoDetection` rule stays as it is (depends on T015)
- [X] T021 [US1] In `src/ui/mod.rs` make `App::observe` store `is_ready` as `Observation.ready` when the screen hash changes (`false` while there is no screen) and map `classify`, `capabilities().readiness`, and `is_ready` to `Observed` per data-model.md §4 table. No tool-name branch (depends on T020)
- [X] T022 [US1] In `src/adapters/mod.rs` set `SESSION_TOOLS = SUPPORTED_TOOLS` (FR-021). Rename test `session_tools_are_claude_code_only` to `session_tools_are_claude_code_then_antigravity`; extend `antigravity_has_no_detection` with readiness (depends on T019)
- [X] T023 [US1] In `src/ui/mod.rs` tests add `antigravity_never_waits_idles_or_rings`: replay every file in `tests/samples/antigravity/` (including `permission-like`) through `observe`, assert zero Waiting, zero Idle, zero bell writes after readiness (SC-005). Adapt the rig of any existing UI test that now sees two session tools, keeping its Claude Code expected values unchanged ("Allowed harness edits" in plan.md) (depends on T021, T022)
- [X] T024 [US1] Make T016, T017, T018 pass; fix any gap they show in `src/ui/render.rs`, `src/ui/mod.rs`, or `src/session_host/` only if launch is shown not to be tool-agnostic (plan AG-14 says it is). Run `cargo test --test antigravity_sessions --test budgets`

**Checkpoint**: US1 works on its own: Antigravity session created, Starting then Working `?`, persisted as format 8.

---

## Phase 4: User Story 2 - Everything already built works for Antigravity (Priority: P1)

**Goal**: Isolated workspaces, attach/detach, Stop, Delete, Quick prompt, pending prompts, Exited output, session limit, and name uniqueness give the same results for both tools.

**Independent Test**: Run each existing scenario once with Claude Code and once with Antigravity (fake executables, fake host) and compare outcomes; only the expected status path differs (quickstart §3 B).

### Tests for User Story 2

- [X] T025 [P] [US2] In `src/ui/mod.rs` tests make the unit rigs take `ToolId` and the adapter fake, then run Stop, Delete, attach/detach, session limit across both tools, name uniqueness across tools (case-insensitive, FR-007, edge case "Names"), and Exited output once per tool. Expected status path: Claude Code scripted Idle, Antigravity Working `?`
- [X] T026 [P] [US2] In `tests/workspaces.rs` parameterize the isolated-workspace scenarios (create, roll back on failure, delete rules, branch rules) by tool command (`claude`, `antigravity`)
- [X] T027 [P] [US2] In `tests/exited_output.rs` parameterize the Exited output view and the Quick prompt refusal on an Exited session by tool
- [X] T028 [P] [US2] In `tests/quick_prompt.rs` parameterize the held and immediate Quick prompt scenarios by tool (Claude Code held until Idle; Antigravity covered by US3 D9, here only the shared refusal and single-prompt rules)
- [X] T029 [P] [US2] In `tests/sessions.rs` parameterize attach/detach, Stop, Delete, the session limit across both tools, and a Claude Code plus Antigravity pair in one project (US1-6: the Claude Code session is unaffected by the other)

### Implementation for User Story 2

- [X] T030 [US2] Fix any tool-specific behavior T025 to T029 expose, in the file each failure points at. Expected result: none, because the plan changes no workspace or host code. Record any difference in the PR description and run `cargo test --all-targets`

**Checkpoint**: Every existing scenario passes for both tools (SC-004).

---

## Phase 5: User Story 3 - A prompt to a Starting Antigravity session is held until it is ready (Priority: P2)

**Goal**: A held prompt reaches an Antigravity session exactly once, after readiness, including across a restart and a failed save or send; nothing is typed while Starting.

**Independent Test**: Fake `antigravity` prints a startup screen, waits for the trigger file, then prints the ready box. Create a session with an initial prompt: nothing reaches the fake before the trigger and exactly one copy after it (quickstart §3 A, steps 3 to 5).

### Tests for User Story 3 (write first, confirm they fail)

- [X] T031 [P] [US3] In `src/status/mod.rs` add the `delivery_status` test: `Idle` when `Capabilities.idle` is true, `Working` otherwise (data-model.md §5)
- [X] T032 [US3] In `src/ui/mod.rs` tests add D1 to D9 of contracts/delivery.md §3 using `FakeDetection::ready_on(&["ready"])` and the scripted host: D1 nothing sent while Starting; D2 one send at the first Working `?`; D3 Idle-capable fake delivers only at Idle; D4 interrupted readiness restarts the hold; D5 failed send restored and retried (one failure notice, one sent notice); D6 relaunch with saved `working` and a held prompt; D7 never twice across restart plus injected save failure (007 G2 crash hook, `MemorySink::failing`); D8 Exited, Stop, Delete discard the prompt; D9 Quick prompt to a Working `?` session sent at once with no selection warning (`quick_prompt_to_working_antigravity_is_sent_at_once_without_warning`). Add a case that the fake with neither capability delivers at Working (A-AG5)
- [X] T033 [US3] In `tests/antigravity_sessions.rs` add `held_prompt_is_delivered_once_after_ready` (D10, quickstart §3 A): after at least 4 polls the row is `Starting` and `$TMP/input` is empty; after the trigger, within 2 s the row is `Working ?`, the prompt appears exactly once, `state.json` has `pending_prompt: null` and `version: 8`; restart oxherd and expect no second copy (SC-003). Write it before T035 and confirm it fails (the prompt is never delivered while delivery waits for Idle) (depends on T017, same file)

### Implementation for User Story 3

- [X] T034 [US3] In `src/status/mod.rs` add `delivery_status(c: Capabilities) -> SessionStatus` (data-model.md `Capabilities.idle` decides `Idle` or `Working`) (depends on T031)
- [X] T035 [US3] In `src/ui/mod.rs` change `App::due_prompts` condition 2 to `displayed status == status::delivery_status(adapter(tool).capabilities())` (contracts/delivery.md §1). Keep save, send, restore order and the holding rules unchanged. T032 and T033 must pass after this change (depends on T032, T033, T034)

**Checkpoint**: US3 passes with US1 in place; Claude Code delivery tests pass unchanged (contracts/delivery.md §4).

---

## Phase 6: User Story 4 - Only installed tools are offered, and a missing tool is handled (Priority: P2)

**Goal**: The tool field offers exactly the installed tools, refusal and start errors name the right tools, and missing or failing Antigravity is handled like Claude Code.

**Independent Test**: For each of {none, claude, antigravity, both} on a temp `PATH`, press `n` and assert the offered tools or the M-S-NO-TOOL text; a saved state with Antigravity records and no `antigravity` on `PATH` launches with rows `Exited` (quickstart §3 C).

### Tests for User Story 4 (write first, confirm they fail)

- [X] T036 [US4] In `src/ui/mod.rs` tests update `NO_TOOL_TEXT` to the exact M-S-NO-TOOL text of contracts/main-screen.md §2, and add `tool_field_offers_exactly_the_installed_tools` (four combinations on a temp `PATH`), `antigravity_only_is_selected_at_open`, `no_tool_refusal_names_both_tools`, and `antigravity_removed_before_confirm_names_it` (exact M-S-START-TOOL text for Antigravity; the Claude Code text test stays unchanged). Check that the form opens with focus on the name and that Left/Right wrap only with both tools (A-AG6)
- [X] T037 [P] [US4] In `tests/sessions.rs` add `form_offers_installed_tools_for_each_combination` over the four install combinations
- [X] T038 [P] [US4] In `tests/antigravity_sessions.rs` add `uninstalled_antigravity_ended_records_show_exited` (version-8 state with two Antigravity records, no `antigravity` on `PATH`: both rows `Exited`, the existing `Antigravity (antigravity) not found…` launch notice, `n` offers Claude Code only), `running_agent_stays_live_after_executable_removed` (row live, Attach works), and `antigravity_failing_at_launch_is_exited_with_output` (FR-019)

### Implementation for User Story 4

- [X] T039 [US4] In `src/ui/mod.rs` build `Notice::no_tool(commands, names)` from `SESSION_TOOLS` (commands joined with `", "`, display names with `" or "`) and `start_tool_lines(name, command, display name)` so M-S-NO-TOOL and M-S-START-TOOL name the tools from the tool list. No tool name literal in `src/ui/` production code (depends on T036)
- [X] T040 [US4] In `src/ui/mod.rs` make the confirm-time lookup use `ToolLookup::display_names` for the chosen tool, so the error names `"antigravity"` and `Antigravity` for an Antigravity choice and keeps the unchanged Claude Code text (contracts/main-screen.md §2). Verify nothing is created when the executable is missing (FR-018) (depends on T039)

**Checkpoint**: US4 passes; no third tool can be offered (FR-021).

---

## Phase 7: User Story 5 - The tool stays behind one adapter (Priority: P3)

**Goal**: One shared contract suite passes for the fakes, Claude Code, and Antigravity; recorded Antigravity screens match their headers; the architecture tests confine tool knowledge to adapters.

**Independent Test**: `cargo test --test adapter_contract --test antigravity_samples --test architecture` all pass, and `tests/detection_samples.rs` passes unchanged (quickstart §3 D).

### Tests and checks for User Story 5

- [X] T041 [P] [US5] Create `tests/adapter_contract.rs` with `check_contract(tool, screens)` enforcing rules C1 to C7 of contracts/tool-adapter.md §2 (purity by double call, `is_valid_for`, exhaustive `match` over `DetectedStatus`, no `idle` means never `Detected(Idle)`, no `readiness` means `is_ready` always false, `classify == None` means no selection dialog, `id() == command()` for `SESSION_TOOLS`), and the three tests `fake_adapters_keep_the_contract` (`new`, `WITHOUT_DETECTION`, `ready_on`, a `with_capabilities` variant), `claude_code_keeps_the_contract` (all `tests/samples/claude_code/`), `antigravity_keeps_the_contract` (all `tests/samples/antigravity/` and `tests/samples/claude_code/`)
- [X] T042 [P] [US5] Create `tests/antigravity_samples.rs` with `every_sample_matches_its_header` (`is_ready == (ready == "yes")`, `classify == None`, `is_selection_dialog == false`, both header fields present) and `required_samples_are_present` (the ten names of contracts/tool-adapter.md §4, and no unknown file in the directory)
- [X] T043 [P] [US5] In `tests/architecture.rs` add the rule `capabilities_read_only_by_observe_and_delivery`: `capabilities(` and `is_ready(` appear in production code only under `src/adapters/`, in `src/status/mod.rs`, and in `src/ui/mod.rs`. Keep `adapters_named_only_where_allowed` and `detection_reads_only_screens` unchanged and green
- [X] T044 [US5] Fix any contract or architecture failure the three files expose in `src/adapters/`, `src/status/mod.rs`, or `src/ui/mod.rs`, and run `cargo test --test adapter_contract --test antigravity_samples --test architecture --test detection_samples` (depends on T041 to T043)

**Checkpoint**: All five stories pass on their own.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [X] T045 Audit SC-009: `git diff main --stat -- tests src` and confirm that the only edited existing checks are the six listed under "Changed checks" in plan.md. Keep the "Allowed harness edits" of plan.md (T023, T025 to T029: parameterized rigs and tests whose Claude Code cases keep their original expected values). Revert any other edit to an existing Claude Code expected value
- [X] T046 [P] Check the requirement-to-test map in quickstart.md §2: every named test exists (`grep -rn` each name), and add any missing one
- [X] T047 Run the four gates and the residue check of quickstart.md §1 and §2; fix any `clippy` or `fmt` finding. No `unsafe`, no `unwrap`/`expect`/`panic` in library code, no new `cfg(target_os)`, no new crate
- [X] T048 [P] Update user-facing documentation that lists supported tools (grep `README.md` and `docs/` for "Claude Code"); add a line that Antigravity is supported and that the ready cue is unverified on the real tool (plan, "Out of autonomous scope"). Skip if no such document exists

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T002 to T004 are parallel.
- **Foundational (Phase 2)**: after Setup. Blocks all stories.
- **US1 (Phase 3)** and **US2 (Phase 4)**: after Phase 2. US2 needs `SESSION_TOOLS` (T022) and the readiness path (T021) from US1, so run US2 after US1.
- **US3 (Phase 5)**: after Phase 2 and T021 (readiness path) and T022 (tool offered). Independent of US2.
- **US4 (Phase 6)**: after Phase 2 and T022. Independent of US2 and US3. T036 and T039 to T040 touch `src/ui/mod.rs`, so do not run them in parallel with US3 tasks T032 and T035.
- **US5 (Phase 7)**: after T019 and T022. Can run while US2 to US4 are in progress.
- **Polish (Phase 8)**: after the stories wanted.

### Task-level Dependencies

- Phase 2: T005 before T006, T007, T013 (trait must exist); T008 before T009 (store validates `ToolId`).
- US1: T014 then T019; T015 then T020 then T021; T019 then T022; T021 and T022 then T023; T016, T017, T018 then T024.
- US3: T031 then T034; T017 then T033; T032, T033 (both confirmed failing) and T034 then T035.
- US4: T036 then T039 then T040.
- Same-file chains: `src/ui/mod.rs` (T013 aside) T021, T023, T025, T032, T035, T036, T039, T040; `src/status/mod.rs` T015, T020, T031, T034; `src/adapters/antigravity.rs` T007, T014, T019; `src/adapters/mod.rs` T005, T022; `tests/antigravity_sessions.rs` T017, T033, T038; `tests/sessions.rs` T029, T037. Run each chain in ID order.

### Parallel Opportunities

- Phase 1: T002, T003, T004.
- Phase 2: T006, T007, T008 after T005; T010, T011, T012, T013 once their inputs exist.
- US1 tests: T014, T015, T016, T017, T018 (different files).
- US2: T026, T027, T028, T029 in parallel (different files); T025 in parallel with them.
- US5: T041, T042, T043 in parallel.

---

## Parallel Example: User Story 1

```text
# Write all US1 tests together (different files):
Task: "Ready-cue table tests in src/adapters/antigravity.rs"             (T014)
Task: "Transition-table tests in src/status/mod.rs"                      (T015)
Task: "antigravity_rows_snapshot in src/ui/render.rs"                    (T016)
Task: "Launch args/env and no-secret tests in tests/antigravity_sessions.rs" (T017)
Task: "Budget tests in tests/budgets.rs"                                 (T018)
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2.
2. Phase 3 (US1). **Stop and validate**: `cargo test --test antigravity_sessions --test budgets` and the unit tests of `src/adapters/`, `src/status/`, `src/ui/`.
3. Note that without US3 a prompt held for a Starting Antigravity session is not yet delivered at Working (the old `due_prompts` waits for Idle). Ship US1 and US3 together if the form's initial prompt is used.

### Incremental Delivery

1. Setup and Foundational: contract, tool id, format 8.
2. US1: Antigravity sessions exist and show the right status.
3. US2: parity scenarios prove every old behavior holds.
4. US3: held prompts. US4: tool field and messages. US5: shared contract suite and architecture rule.
5. Polish: SC-009 audit, gates, residue check, docs.

### Out of autonomous scope (no tasks)

Checking the real Antigravity ready cue and launch on Linux and macOS, and the macOS CI run (plan.md, "Out of autonomous scope"). Fixing a wrong cue later touches only `src/adapters/antigravity.rs` and `tests/samples/antigravity/`.

---

## Notes

- Every new test must fail before its implementation task (constitution II). Run it and confirm the failure first.
- Tests use fakes, authored samples, and a throwaway tmux socket. No real tool, login, or network.
- Commit after each task or logical group. Do not change tests outside the six "Changed checks" of plan.md except by adding new ones or by the "Allowed harness edits" of plan.md (parameterizing by tool with Claude Code expected values unchanged).
