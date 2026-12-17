---

description: "Task list for feature 021 - Control Interface: List Sessions and Read Output"
---

# Tasks: Control Interface — List Sessions and Read Output

**Input**: Design documents from `/specs/021-control-read-verbs/`

**Prerequisites**: plan.md, spec.md, research.md (CR-01 … CR-16), data-model.md, contracts/ (cli, control-channel, documents, activity-log), quickstart.md

**Tests**: Included. The constitution (Principles I and II) requires every acceptance criterion to be an automated, deterministic test, and quickstart.md §3 maps each scenario to a test location. Write each test task before its implementation task and see it fail.

**Organization**: Grouped by user story (US1 list, US2 output, US3 serving in every manager state, US4 no manager, US5 arguments, US6 malformed requests, US7 activity log). Shared plumbing is in Phase 2.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1 … US7
- Single crate: all paths are from the repository root. `data-model.md` is cited as `data-model.md §n` / `Entity.field`; constraints are not copied here. Timing and size constants are the values in `data-model.md §11`.
- Tasks that edit the same file (`src/ui/mod.rs`, `src/control/mod.rs`, `src/control/documents.rs`, `src/control/client.rs`, `tests/control_cli.rs`) are never marked [P] against each other.

## Phase 1: Setup

**Purpose**: Baseline and empty module skeletons.

- [X] T001 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets` on the branch and record that the baseline is green (quickstart §1); fix nothing, only confirm and note any failure that already exists before this feature (for example tmux timeouts in the sandbox); a failure recorded here is information only and is not waived at T054
- [X] T002 [P] Create the `src/control/` skeleton (`mod.rs`, `args.rs`, `documents.rs`, `resolve.rs`, `client.rs`, each with a module doc comment only) and add `pub mod control;` to `src/lib.rs` (plan.md Project Structure)
- [X] T003 [P] Create an empty `src/store/control.rs` with `pub mod control;` in `src/store/mod.rs`, and an empty `tests/control_cli.rs` that compiles

**Checkpoint**: crate builds with the empty modules.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Protocol types, control-folder file I/O, activity entry type, serving skeleton, and the argument parser. Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T004 Unit tests in `src/control/mod.rs`: `RequestId` build and validation (`RequestId` in data-model.md §2, research CR-05), `Request` validation order — over 65,536 bytes, non-UTF-8, non-object, `Request.verb` missing or not a string, `Request.session` missing for `output`, unknown verb, `Request.version` not checked (data-model.md §3, contracts/documents.md §1) — and `Answer` encode/decode round-trip for `ok` and error forms (`Answer.id`, `Answer.ok`, `Answer.document`, `Answer.error` in data-model.md §4)
- [X] T005 In `src/control/mod.rs` add the constants of data-model.md §11 (`CONTROL_BATCH`, `MAX_REQUEST_BYTES`, `CONTROL_EXPIRY`, `CTL_TIMEOUT`, `CTL_POLL`), `RequestId` (pattern `^[A-Za-z0-9-]{1,64}$`, built as `<pid>-<unix-nanos>-<4 hex>`; data-model.md §2, CR-05), `Request` with `Request.version`, `Request.verb` and `Request.session` (data-model.md §3; parse with `Read::take` cap, CR-07), `Answer` with `Answer.id`, `Answer.ok`, `Answer.document` and `Answer.error` (data-model.md §4) and `ErrorMessage` (mirrors `error::UserMessage`, data-model.md §4); depends on T004
- [X] T006 [P] Unit tests in `src/activity/encode.rs` for the `control_request` line: the four example lines of contracts/activity-log.md §1, `session` left out for `list`, malformed and bad-name entries, escaping and truncation by the existing encoder
- [X] T007 [P] Add `Entry::ControlRequest { verb, session, outcome }` with `ControlVerb`, `ControlOutcome` and `ControlFailure` (data-model.md §8) in `src/activity/mod.rs` and its `control_request` encoding in `src/activity/encode.rs`; no field may hold screen text, output or the raw request body (FR-020); depends on T006
- [X] T008 [P] Unit tests in `src/store/mod.rs`: `StateLocation` exposes `control`, `requests` and `responses` joined from the root; `prepare_dir` creates the three folders and narrows wider modes (data-model.md §9: `<root>/control/`, `requests/`, `responses/` modes); a control folder that cannot be prepared fails launch step 2 with `StateDirUnusable` (plan P-A5, contracts/control-channel.md §1)
- [X] T009 In `src/store/mod.rs` extend `StateLocation::new` (the only place that joins the control paths) and `prepare_dir` / `prepare` for the control folders per data-model.md §9; depends on T008
- [X] T010 Unit tests in `src/store/control.rs` on `tempfile` dirs: `ControlDir::check` expiry by `File::set_modified` (61 s old request and answer deleted, no answer, C-10), bad names deleted and counted, directories ignored, oldest-first by mtime then id, at most `CONTROL_BATCH` per check, read capped at `MAX_REQUEST_BYTES` + 1, request deleted without a second answer when `responses/<id>.json` exists (exactly-once after a crash between answer and delete, CR-09); `answer` writes then deletes; `ClientMailbox` `prepare` creates missing folders `0700` and never changes an existing mode (P-A3), `submit`/`take_answer` (read then delete)/`withdraw` (absent is fine), files `0600`
- [X] T011 In `src/store/control.rs` implement `ControlInbox` / `ControlDir` and `Mailbox` / `ClientMailbox` (data-model.md §9 traits) with every file operation and deletion of the control folder, writing through `store::atomic::write_atomic` (CR-03, CR-04); depends on T005, T009, T010
- [X] T012 [P] Add `SessionTiming.control_check` (500 ms, `data-model.md §11`) to `src/sessions/stop.rs` with its default and a test of the default
- [X] T013 [P] Add the `MemoryInbox` fake (implements `ControlInbox`, records answers and deletions, lets a test set request ages and bad names) and a services builder that carries it in `src/ui/testing.rs`; depends on T005
- [X] T014 Add `Services.control` in `src/ui/mod.rs` and `LaunchDeps.control` in `src/launch.rs` (builds `ControlDir` from `StateLocation`); depends on T011, T012, T013
- [X] T015 Unit tests in `src/ui/mod.rs` `mod control` with `ScriptedHost`, `FakeTimer`, `SharedClock`, `MemoryInbox`: the check runs on the first tick and then every 500 ms; `next_wake` and the attached `next_poll_wake` include the control wake when nothing is live; expired requests are never answered; a request whose answer exists is dropped without a second answer; each request is answered at most once; a failed answer write leaves the request for the next check; saved state is never written
- [X] T016 In `src/ui/mod.rs` add `App.next_control` and `App::serve_control` (scan, expire, dedupe, answer write, request delete; verb handlers plug in later; no activity recording yet), call it first in `App::tick` before the `has_live_work` early return, and include the control wake in `App::next_wake` and `App::next_poll_wake` (CR-08, CR-09); depends on T014, T015
- [X] T017 [P] Unit tests in `src/control/args.rs` for the three valid shapes `[]`, `["ctl", "list"]`, `["ctl", "output", "<session>"]` and `Usage` for one invalid shape (data-model.md §1)
- [X] T018 In `src/control/args.rs` implement `Invocation`, `CtlVerb`, `parse` and the `USAGE` text of contracts/cli.md §3; in `src/main.rs` read `std::env::args_os()` once and dispatch before `LaunchEnv::from_process()` is used by `run_launch`: `Manager` runs the existing launch, `Usage` writes the text to stderr and returns `ExitCode::FAILURE` without disk access (CR-01, CR-02); the `Ctl` branch is wired in T026; depends on T002, T017
- [X] T019 [P] In `tests/common/mod.rs` add helpers that run `oxherd ctl …` against a `TempEnv` (own `HOME`, captured stdout, stderr and exit code) and that read the control folders

**Checkpoint**: foundation ready — the manager checks the control inbox on schedule; no verb answers yet.

---

## Phase 3: User Story 1 - A script lists every project and session (Priority: P1) 🎯 MVP

**Goal**: `oxherd ctl list` prints one JSON document with every project, session, status, time in status and location, and changes nothing.

**Independent Test**: With a fake session host holding a Working and a Waiting session, serve a list request and assert the document holds both, the document equals the main-screen rows of the same `App`, and nothing was saved.

### Tests for User Story 1 (write first, must fail)

- [X] T020 [P] [US1] Unit tests in `src/control/documents.rs` for the list document: shape of contracts/documents.md §3; `SessionEntry.status`, `UnassignedEntry.status` values; `SessionEntry.status_seconds` null only when `status_start` has no source (P-A2); `Location.removed` and the removed-workspace case (P-A1); `ProjectEntry.missing`; names with quotes, newlines, control and non-ASCII characters read back identical (SC-008)
- [X] T021 [P] [US1] Tests in `src/ui/mod.rs` `mod control` for US1-1 … US1-5: Working and Waiting sessions; a workspace session and a directory session (`location.kind`); a project with no sessions (FR-004); Waiting for 90 s with `SharedClock` gives `status_seconds` 90; Unassigned entries; the document equals `render_lines` of the same `App` (SC-001); `MemorySink` saved nothing and the host saw only `Screens` and `FinalOutput` calls (FR-010, SC-004)
- [X] T022 [P] [US1] Unit tests in `src/control/client.rs` with a fake `Mailbox` and `FakeTimer`: the client prepares, submits a list request, polls every `CTL_POLL`, reads its own answer only (FR-018), deletes it (FR-024), prints the document as one compact line plus `\n` to stdout, leaves stderr empty and exits 0

### Implementation for User Story 1

- [X] T023 [US1] In `src/control/documents.rs` add `ListDocument`, `ProjectEntry`, `SessionEntry`, `Location` and `UnassignedEntry` (serde, snake_case) and their builders over `ProjectList`, `App::list_order()`, `App.missing`, `Session::location()`, `Session.workspace`, `status::status_start`, `UnassignedList::rows()` (CR-12); cite `SessionEntry.name`, `SessionEntry.project`, `SessionEntry.status`, `SessionEntry.status_seconds`, `SessionEntry.tool`, `SessionEntry.location`, `Location.kind`, `Location.branch`, `Location.path`, `Location.removed`, `ProjectEntry.missing`, `ProjectEntry.sessions`, `UnassignedEntry.name`, `UnassignedEntry.status`, `UnassignedEntry.status_seconds`, `UnassignedEntry.project`, `UnassignedEntry.tool`, `UnassignedEntry.location` in `data-model.md §5`; depends on T020
- [X] T024 [US1] In `src/ui/mod.rs` make `App::serve_control` answer the `list` verb with the document of T023 (`Answer.ok` true with `Answer.document`); depends on T016, T021, T023
- [X] T025 [US1] In `src/control/client.rs` implement `client::run(verb, mailbox, timer, clock, out, err) -> ExitCode` for the success path (CR-11, contracts/control-channel.md §4 steps 1–3); depends on T011, T022
- [X] T026 [US1] In `src/main.rs` wire the `Ctl` branch: build its own `LaunchEnv` (only `HOME`), resolve the folder with `platform::oxherd_home`, build `ClientMailbox`, the real `PollTimer` and the real streams, call `client::run`; never call `run_launch`, `InstanceGuard::acquire` or `store::load*` (FR-023, CR-02); depends on T018, T025

**Checkpoint**: US1 works — a running manager answers `ctl list`, and the binary prints the document.

---

## Phase 4: User Story 2 - A script reads what a session shows on screen (Priority: P1)

**Goal**: `oxherd ctl output <session>` prints the visible screen of a live session or the final output of an Exited one, resolves names per C-6, and fails clearly.

**Independent Test**: With scripted screens and a held final output, serve `output` requests for a live session, an Exited one, an unknown name and an ambiguous name; assert documents, errors and exit codes.

### Tests for User Story 2 (write first, must fail)

- [X] T027 [P] [US2] Unit tests in `src/control/resolve.rs` for C-6: bare name ignoring ASCII case, exact Unassigned handle, `<project>/<session>` split at the last `/`, project part by display name ignoring case or by directory path (one trailing `/` removed), display names that contain `/`, one match → `Target`, several → `Ambiguous` with every candidate and its path, none → `Unknown` (CR-14, US2-4)
- [X] T028 [P] [US2] Unit tests in `src/control/documents.rs` for the output document: shape of contracts/documents.md §4, `OutputDocument.session` for a record and for Unassigned, `OutputDocument.source` `screen` / `final`, `OutputDocument.lines` round-trip with quotes, newlines and non-ASCII characters (`data-model.md §6`)
- [X] T029 [P] [US2] Tests in `src/ui/mod.rs` `mod control` for US2-1 … US2-6: live screen (`Captured`), Exited with `FinalOutput::Held`, unknown name, ambiguous name (candidates with project directory), `Screens::Failed` and a handle missing from the map (C-8, no retry), `FinalOutput::Gone` (C-7); error texts of contracts/cli.md §4; nothing saved
- [X] T030 [P] [US2] Unit tests in `src/control/client.rs`: an error answer is rendered with `UserMessage::render` to stderr (three-part form plus `detail`), stdout stays empty, exit 1 (FR-008, FR-022, contracts/cli.md §2)

### Implementation for User Story 2

- [X] T031 [US2] In `src/control/resolve.rs` implement `resolve`, `Target`, `ResolveError` and `Candidate` (data-model.md §7, CR-14); depends on T027
- [X] T032 [US2] In `src/control/documents.rs` add `OutputDocument` and its builder (data-model.md §6; cite `OutputDocument.status`, `OutputDocument.source`, `OutputDocument.session`, `OutputDocument.lines`); depends on T023, T028
- [X] T033 [US2] In `src/ui/mod.rs` make `App::serve_control` answer `output`: resolve, then one `host.screens(&[handle])` for a session that is not Exited or `host.final_output(&handle)` for an Exited one, building the error answers of contracts/cli.md §4 (CR-13); depends on T024, T029, T031, T032
- [X] T034 [US2] In `src/control/client.rs` print error answers per T030; depends on T025, T030

**Checkpoint**: US1 and US2 both work independently.

---

## Phase 5: User Story 3 - The manager answers while the user is attached (Priority: P1)

**Goal**: Requests are answered within 2 s on the main screen, with any overlay open, and while the user is attached, without disturbing the user.

**Independent Test**: With the manager attached (scripted client and `FakeTimer`) and then in each overlay mode, submit a list request and assert the answer is written within 2 s of timer time, the client stays attached and `app.mode` is unchanged.

### Tests for User Story 3 (write first)

- [X] T035 [US3] Tests in `src/ui/mod.rs` `mod control` for the attached loop with `ScriptedClient::after(n)` and `FakeTimer`: the answer is written within 2 s of timer time, the user stays attached, no key is read, the session screen is unaffected (US3-1, US3-3, FR-014, FR-015, SC-002)
- [X] T036 [US3] Tests in `src/ui/mod.rs` `mod control` for every `Mode` (Help, Settings, Diagnostics, confirmations, forms): `list` and `output` are answered within 2 s and `app.mode`, selection and drawn screen are unchanged (US3-2, C-13)

### Implementation for User Story 3

- [X] T037 [US3] Make T035 and T036 pass: fix any `Mode` or loop (`run_with_screen`, `wait_for_client`) where the control check is skipped or the wake is later than `control_check`; if the tests already pass from T016, confirm that in the task note and change nothing (CR-08); depends on T016, T033, T035, T036 — *Note: T035 and T036 passed from T016/T033; confirmed, no production code changed.*

**Checkpoint**: all three P1 stories work.

---

## Phase 6: User Story 4 - A clear failure when no manager is running (Priority: P2)

**Goal**: With no manager, the command prints "the manager is not running" after about 10 s, exits 1 and leaves no request behind.

**Independent Test**: With a fake `Mailbox` and `FakeTimer`, run the client with no answer and assert the message at 10 s, exit 1 and a withdrawn request; run the real binary with no manager and assert the same outcome.

### Tests for User Story 4 (write first, must fail)

- [X] T038 [P] [US4] Unit tests in `src/control/client.rs` with fake `Mailbox` and `FakeTimer`: message at exactly `CTL_TIMEOUT`, exit 1, stdout empty, request withdrawn (US4-1, US4-2, SC-003); an answer that appears at the deadline is used and exits 0 (C-11, US4-3); an answer with a mismatched id, or one that does not parse, prints "the answer of the manager could not be read" and exits 1; a closed stdout prints the stdout message of contracts/cli.md §2 and exits 1; a mailbox that cannot prepare or write prints "the request could not be handed to the manager" and exits 1
- [X] T039 [P] [US4] Binary test in `tests/control_cli.rs`: with no manager, `oxherd ctl list` exits 1, stdout is empty, stderr holds `error: the manager is not running`, and `requests/` is empty afterward; assert the outcome, not the elapsed time (quickstart §2)

### Implementation for User Story 4

- [X] T040 [US4] In `src/control/client.rs` implement the deadline path: withdraw the request, check once more for the answer, else print `the manager is not running`; reject id mismatch and unparsable answers; map a failed stdout write and a failed prepare or submit to their messages (CR-11, P-A3); depends on T025, T038

**Checkpoint**: US4 works — a missing manager is detected only by the timeout (FR-023).

---

## Phase 7: User Story 5 - Arguments are handled on purpose (Priority: P2)

**Goal**: No arguments open the manager as before; `ctl list` and `ctl output <session>` run the control interface; every other argument prints usage and exits 1.

**Independent Test**: Run the parser and the binary with every argument form and assert which one opens the manager, which print usage and each exit code.

### Tests for User Story 5 (write first)

- [X] T041 [P] [US5] Complete the unit tests in `src/control/args.rs` for every `Usage` form: `ctl`, `ctl output`, `ctl output ""`, `ctl list x`, `ctl output a b`, `ctl stop x`, `list`, `--help`, `-h`, `--version`, `foo`, and an argument that is not valid UTF-8 (CR-01, C-15, FR-009)
- [X] T042 [P] [US5] Binary tests in `tests/control_cli.rs` for the invalid forms: usage text of contracts/cli.md §3 on stderr, stdout empty, exit 1, the manager is not opened, and a snapshot of `HOME` is identical before and after (US5-2 … US5-4, SC-007)
- [X] T043 [P] [US5] In `tests/launch_cli.rs` assert that a launch with no arguments behaves as before and that an unknown argument prints usage, exits 1 and does not launch (FR-001, US5-1)
- [X] T044 [P] [US5] In `tests/architecture.rs` add rules: process arguments are read only in `src/main.rs`; the control paths are joined only in `StateLocation::new`; the existing rules (no socket, deletions only under `src/store/` and `src/workspace/fs.rs`, dependency set) still pass (FR-013, plan Constraints)

### Implementation for User Story 5

- [X] T045 [US5] Finish `control::args::parse` for every form of T041 (empty or non-UTF-8 session → `Usage`) and replace the "arguments are ignored (R-22)" comment in `src/main.rs`; the `Usage` path touches no file; depends on T018, T041, T042, T043, T044

**Checkpoint**: US5 works — every argument form has the documented behavior.

---

## Phase 8: User Story 6 - A malformed request does not hurt the manager (Priority: P2)

**Goal**: A bad request file gets an error answer, and the manager keeps running and keeps answering.

**Independent Test**: Place each malformed request in the inbox of a running `App`, assert an error answer, then a valid request is answered, and saved state is unchanged.

### Tests for User Story 6 (write first, must fail)

- [X] T046 [US6] Tests in `src/ui/mod.rs` `mod control`: truncated JSON, over 64 KiB, non-UTF-8, a JSON array, missing `verb`, `output` without `session` → error answer `malformed request`; a well-formed unknown verb → `unknown verb "<verb>"` (verb cut to 64 characters, control characters removed, CR-07); the next valid request is still answered; sessions, saved state and mode are unchanged; no panic (US6-1 … US6-3, SC-005)

### Implementation for User Story 6

- [X] T047 [US6] In `src/ui/mod.rs` make `App::serve_control` classify each request with `Request` parsing from `src/control/mod.rs` and write the error answers of contracts/cli.md §4 for malformed requests and unknown verbs; a failed read of one file is skipped for that check (contracts/control-channel.md §6); depends on T033, T046

**Checkpoint**: US6 works.

---

## Phase 9: User Story 7 - Every answered request is recorded in the activity log (Priority: P3)

**Goal**: Each answered request adds exactly one `control_request` entry that never holds screen text.

**Independent Test**: Answer one list, one output and one failed output request and assert exactly three entries, in order, with no screen text.

### Tests for User Story 7 (write first, must fail)

- [X] T048 [US7] Tests in `src/ui/mod.rs` `mod control` with `MemoryLog`: list + output + failed output give exactly three `ControlRequest` entries in order with the verb, the session argument as given and the `ControlOutcome` / `ControlFailure` of `data-model.md §8`; every failure reason of contracts/activity-log.md §1 is reachable (`unknown_session`, `ambiguous_session`, `screen_unreadable`, `output_gone`, `malformed_request`, `unknown_verb`, `bad_name`, `answer_not_written`); a bad file name gives one failed `unknown` entry and no answer; an expired file and a request dropped because its answer exists give no entry; no entry text contains the scripted screen text (US7-1 … US7-3, SC-006)

### Implementation for User Story 7

- [X] T049 [US7] In `src/ui/mod.rs` record exactly one `Entry::ControlRequest` per answered request and per deleted bad name from `App::serve_control`, at the injected clock's time and in serving order (oldest first); depends on T007, T033, T047, T048

**Checkpoint**: all user stories work.

---

## Phase 10: Polish & Cross-Cutting Concerns

**Purpose**: End-to-end proof, budgets and quality gates.

- [X] T050 End-to-end test in `tests/control_cli.rs`: the manager runs in a private tmux server (`TmuxTestServer`) with a temporary `HOME` and fake agents; `oxherd ctl list` and `oxherd ctl output <name>` exit 0 with parseable JSON that holds the seeded sessions, `responses/` is empty afterward (FR-024), and the activity log gained one `control_request` line per call (quickstart §3 End to end)
- [X] T051 [P] In `tests/budgets.rs` assert that `oxherd ctl list` against a manager on the main screen is answered within 2 s of wall time, and re-run the idle-CPU check with the 500 ms control wake (under 2 % of one core, plan Performance Goals)
- [X] T052 [P] Run `cargo test --test architecture` and confirm no socket, no new crate and no deletion outside `src/store/` and `src/workspace/fs.rs` (FR-013)
- [X] T053 Walk the scenario map of quickstart.md §3 row by row and confirm each row has a passing automated test; add any missing test next to its listed location
- [X] T054 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets` and `cargo build --release` (quickstart §1); all four must exit 0, with no exception for failures recorded in T001; if a gate cannot be made to pass without a human, the feature is not done and the run escalates through the pipeline's escalation mechanism

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies
- **Foundational (Phase 2)**: depends on Setup — BLOCKS all user stories
- **US1 (Phase 3)**: depends on Foundational. Provides the list builders, the client success path and the `Ctl` wiring in `src/main.rs` that later stories reuse
- **US2 (Phase 4)**: depends on US1 (`serve_control` list branch, `documents.rs`, client)
- **US3 (Phase 5)**: depends on US2 (it exercises `list` and `output`) and on T016
- **US4 (Phase 6)**: depends on US1 (client success path)
- **US5 (Phase 7)**: depends on Foundational (T018) and US1 (T026); otherwise independent
- **US6 (Phase 8)**: depends on US2 (`serve_control` verb handling)
- **US7 (Phase 9)**: depends on US2 and US6 (every outcome to record)
- **Polish (Phase 10)**: depends on all stories

### Within Each Story

- Tests first, and they must fail before the implementation task
- `src/control/documents.rs` list builders (T023) before output builder (T032)
- `serve_control` verb branches (T024, T033, T047) in order, then recording (T049)

### Parallel Opportunities

- T002 and T003; T006, T008, T012, T013, T017 and T019 once Setup is done (different files)
- US1 tests T020, T021, T022; US2 tests T027, T028, T029, T030; US5 tests T041 … T044
- After US1, US4 (`src/control/client.rs`, `tests/control_cli.rs`) and US5 (`src/control/args.rs`, `tests/`) can run beside US2 if they do not edit the same file at once

---

## Parallel Example: User Story 1

```bash
# Launch all tests for User Story 1 together:
Task: "Unit tests for the list document in src/control/documents.rs"
Task: "Tests for US1-1 … US1-5 in src/ui/mod.rs mod control"
Task: "Unit tests for the client success path in src/control/client.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1: Setup
2. Complete Phase 2: Foundational (CRITICAL — blocks all stories)
3. Complete Phase 3: User Story 1
4. **STOP and VALIDATE**: `cargo test --lib control:: ui::tests::control store::control`; a manual `oxherd ctl list` against a running manager (quickstart §4) is optional, outside the pipeline, and not a gate

### Incremental Delivery

1. Setup + Foundational → protocol and serving skeleton ready
2. US1 → list works (MVP)
3. US2 → output works; together with US1 this completes the read verbs
4. US3 → answers proven in every manager state
5. US4, US5, US6 → failure handling and argument rules
6. US7 → audit trail
7. Polish → end-to-end, budgets and gates

---

## Notes

- Out of autonomous scope (plan.md): amending the macro-spec "Scripting interface" text, running on physical macOS hardware, and the optional manual smoke run of quickstart §4. None is a task.
- Constitution VI deviation (the `output` answer file briefly holds screen text) is already recorded in plan.md Complexity Tracking; T010 and T050 prove the mitigations (modes, deletion by the client, expiry).
- [P] tasks = different files, no dependencies
- Verify tests fail before implementing
- Commit after each task or logical group
