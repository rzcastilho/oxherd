---

description: "Task list for feature 022 - Control Interface: Send Prompts, Start and Stop Sessions"
---

# Tasks: Control Interface — Send Prompts, Start and Stop Sessions

**Input**: Design documents from `/specs/022-control-acting-verbs/`

**Prerequisites**: plan.md, spec.md, research.md (CA-01 … CA-21), data-model.md, contracts/ (cli, documents, control-channel, activity-log), quickstart.md

**Tests**: Included. Constitution Principles I and II require every acceptance scenario to be an automated, deterministic test, and quickstart.md §3 maps each scenario to a test location. Write each test task before its implementation task and see it fail.

**Organization**: Grouped by user story (US1 send, US2 spawn, US3 stop, US4 every manager state, US5 activity log, US6 strict command line, US7 malformed requests). Shared plumbing is in Phase 2.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1 … US7
- Single crate: all paths are from the repository root. `data-model.md` is cited as `data-model.md` `Entity.field`; constraints are not copied here. Wire shapes are in `contracts/documents.md`, messages in `contracts/cli.md` §4, log codes in `contracts/activity-log.md` §1.
- Tasks that edit the same file (`src/ui/mod.rs`, `src/ui/control_actions.rs`, `src/control/mod.rs`, `src/control/documents.rs`, `src/control/client.rs`, `src/control/args.rs`, `tests/control_cli.rs`) are never marked [P] against each other.
- Library code: no `unwrap`/`expect`/`panic`; prompt text never in a log, answer, error, or `Debug` output (plan.md Constraints).

## Phase 1: Setup

**Purpose**: Baseline and module skeletons.

- [X] T001 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets` on the branch and record whether the baseline is green (quickstart §1); fix nothing, only note failures that exist before this feature (for example tmux timeouts in the sandbox); a failure recorded here is information only and is not waived at T064
- [X] T002 [P] Create `src/control/prompt.rs` with a module doc comment only and add `pub mod prompt;` to `src/control/mod.rs` (plan.md Project Structure)
- [X] T003 [P] Create `src/ui/control_actions.rs` with a module doc comment only and add `mod control_actions;` to `src/ui/mod.rs` (CA-06)

**Checkpoint**: crate builds with the empty modules.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Request model, read bound, activity values, prompt rules, argument forms, client request building, and the serving dispatch. Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T004 Unit tests in `src/control/mod.rs` for request parsing (CA-03): validation order of `data-model.md` §2 (over 262,144 bytes, non-UTF-8, non-object, `verb` missing, over 65,536 bytes for a verb other than `send`/`spawn`, required field missing or wrong type, unknown verb); `RequestVerb::Send.session`, `RequestVerb::Send.prompt`, `RequestVerb::Spawn.project`, `RequestVerb::Spawn.name`, `RequestVerb::Spawn.tool`, `RequestVerb::Spawn.isolation` (absent means the default in the model), `RequestVerb::Spawn.prompt`, `RequestVerb::Stop.session`; an unknown `tool` string, an empty `prompt`, and an empty `name` are not malformed; `Request` encode/decode round-trip for all five verbs with quotes, newlines, and non-ASCII text
- [X] T005 In `src/control/mod.rs` turn `RequestVerb` into the data-carrying enum of `data-model.md` §2 (`RequestVerb::List`, `::Output`, `::Send`, `::Spawn`, `::Stop`) with fields `RequestVerb::Output.session`, `RequestVerb::Send.session`, `RequestVerb::Send.prompt`, `RequestVerb::Spawn.project`, `RequestVerb::Spawn.name`, `RequestVerb::Spawn.tool`, `RequestVerb::Spawn.isolation` (default `true`), `RequestVerb::Spawn.prompt`, `RequestVerb::Stop.session`, add `MAX_ACTION_REQUEST_BYTES` beside `MAX_REQUEST_BYTES`, and apply the per-verb size rule in `Request::parse`; keep the crate compiling by updating the existing `List`/`Output` call sites in `src/ui/mod.rs` and `src/control/client.rs`, routing the three new verbs to the existing unknown-verb error answer until T018; depends on T004
- [X] T006 [P] Unit tests in `src/activity/encode.rs` for the new `control_request` lines: the five example lines of `contracts/activity-log.md` §1, `ControlVerb` values `send`, `spawn`, `stop`, every `ControlFailure` code of the contract table, and no field able to hold prompt text
- [X] T007 [P] In `src/activity/mod.rs` add `ControlVerb::{Send, Spawn, Stop}` and the new `ControlFailure` codes of `data-model.md` §8 (`ControlVerb`, `ControlFailure`), and their encodings in `src/activity/encode.rs`; the code for a name-rule failure is `invalid_name`, not `bad_name` (CA-16); depends on T006
- [X] T008 [P] Unit tests in `src/store/control.rs` on `tempfile` dirs: a request file is read up to 262,145 bytes and no further whatever the verb (CA-03, `contracts/control-channel.md` §1); `ControlInbox::discard(id)` deletes the request and succeeds when it is absent; the 021 behavior for reads is unchanged
- [X] T009 In `src/store/control.rs` raise the read bound to `MAX_ACTION_REQUEST_BYTES + 1` in `ControlDir::read` and add `ControlInbox::discard` (CA-03, CA-20); depends on T005, T008
- [X] T010 [P] In `src/ui/testing.rs` make `MemoryInbox` apply the same read bound and implement `discard`; add `MemoryInbox::fail_answers` when absent so a test can make the answer write fail; depends on T009
- [X] T011 [P] Unit tests in `src/control/prompt.rs` for `accept` (CA-05, `data-model.md` §3): `"a\r\nb\n\n"` gives `"a\nb"`, a lone `\r` becomes `\n`, trailing spaces and tabs are kept, empty and whitespace-only refused, 50,000 accepted and 50,001 refused, `\u001b` and other control characters refused, `\n` and `\t` accepted, the refusal `Display` and `Debug` never hold the text, non-ASCII, quotes, `$(…)`, and backticks pass unchanged
- [X] T012 In `src/control/prompt.rs` implement `accept` and `PromptRefusal` over `PromptText::parse` in `src/sessions/prompt.rs`; depends on T002, T011
- [X] T013 [P] Unit tests in `src/control/args.rs` for every argument form of `contracts/cli.md` §1: valid `send`, `spawn` (options in any order), `stop`; the passed-through forms (`ctl send x ""`, `ctl send x --help`, `ctl spawn p n --prompt ""`, `ctl spawn p n --prompt --no-isolation`, `ctl spawn p n --tool vim`); every "anything else" form including repeated, valueless, and unknown options, empty names, `delete`, `cleanup`, `settings`, and a non-UTF-8 argument; `CtlVerb::acts` is true only for the three new verbs (`data-model.md` §1)
- [X] T014 In `src/control/args.rs` add `CtlVerb::Send`, `::Spawn`, `::Stop` with the hand-written option loop and `CtlVerb::acts` (CA-01, `data-model.md` §1; fields `CtlVerb::Send.session`, `CtlVerb::Send.prompt`, `CtlVerb::Spawn.project`, `CtlVerb::Spawn.name`, `CtlVerb::Spawn.tool`, `CtlVerb::Spawn.isolation`, `CtlVerb::Spawn.prompt`, `CtlVerb::Stop.session`); depends on T013
- [X] T015 [P] Unit tests in `src/control/client.rs` with a fake `Mailbox` and `FakeTimer`: each `CtlVerb` is encoded into the request of `contracts/documents.md` §1 (`--no-isolation` writes `isolation` false, absent options write no field), non-ASCII is written as raw UTF-8 (CA-04), and the existing `list`/`output` flow is unchanged
- [X] T016 In `src/control/client.rs` build the `Request` from every `CtlVerb` and write it through the existing submit path; depends on T005, T014, T015
- [X] T017 Tests in `src/ui/control_actions.rs` (`#[cfg(test)]`) with `services_with_inbox`, `ScriptedHost`, `FakeTimer`, `SharedClock`, `MemorySink`, `MemoryLog`, `MemoryInbox`: `serve_control` routes `send`, `spawn`, `stop` to their `App` methods and answers each exactly once; when the answer write fails for an action verb the request is discarded, the control entry records `answer_not_written`, and a second check does not repeat the action; for a read the 021 retry stays (CA-20, `contracts/control-channel.md` §3)
- [X] T018 In `src/ui/mod.rs` extend `App::serve_control` (CA-06, CA-20): three arms calling `send_answer`, `spawn_answer`, `stop_answer`, discard on a failed answer write for action verbs, and one `control_request` entry per request (`data-model.md` §8: `Entry::ControlRequest.verb`, `Entry::ControlRequest.session` as the argument given for `send` and `stop` and `<project argument>/<name argument>` for `spawn`, `Entry::ControlRequest.outcome`); in `src/ui/control_actions.rs` add the three methods as stubs that return the error answer of an unsupported verb, to be replaced by the stories; depends on T005, T007, T009, T010, T017
- [X] T019 [P] In `tests/common/mod.rs` add helpers to register a temporary git repository (with and without a commit) as a project in a `TempEnv`, to run `oxherd ctl send|spawn|stop` against it with captured stdout, stderr and exit code, and to snapshot the repository and the `HOME` tree

**Checkpoint**: foundation ready — requests of all five verbs parse, the inbox reads the larger bound, and the manager dispatches the new verbs to stubs.

---

## Phase 3: User Story 1 - A script types a prompt into a session (Priority: P1) 🎯 MVP

**Goal**: `oxherd ctl send <session> <prompt>` delivers or holds the prompt under the Quick prompt rules and prints one document.

**Independent Test**: With a `ScriptedHost` holding one Waiting session, serve `send "yes, run the tests"` and assert the host received exactly that text once, the answer says `sent`, and nothing else changed.

### Tests for User Story 1 (write first, must fail)

- [X] T020 [P] [US1] Unit tests in `src/control/documents.rs` for `SendDocument` (`data-model.md` §7: `SendDocument.session`, `SendDocument.delivery`; shape of `contracts/documents.md` §3; names with quotes and non-ASCII read back identical)
- [X] T021 [US1] Tests in `src/ui/control_actions.rs` for US1-1, US1-2, US1-7, US1-9 and FR-011: Waiting, Idle, and Working targets get one `SendText` with the exact text and `delivery: "sent"` plus a `PromptSent` entry; a Starting target keeps the prompt, saves it, sends nothing, answers `held`, and the next Idle tick delivers it; a Starting target of a tool without a detection adapter is sent to at once; a target that left Starting but holds a pending prompt takes the send at once; `"a\r\nb\n\n"` arrives as `"a\nb"`; quotes, `$(…)`, backticks, line breaks, and non-ASCII arrive unchanged
- [X] T022 [US1] Tests in `src/ui/control_actions.rs` for US1-3 … US1-6, US1-8, US1-10 … US1-12 and the check order of plan.md P-A1 (`data-model.md` §5): Exited, stopping, Starting with a held prompt (first prompt unchanged), empty, whitespace-only, 50,001 characters, `\u001b`, unknown and ambiguous session (021 messages), Unassigned handle (no host call), liveness `Ended` and `Unknown` (host reason, nothing sent), held-prompt save failure (saved state unchanged); a bad prompt is refused before any host query; the refusal never quotes the text

### Implementation for User Story 1

- [X] T023 [US1] In `src/control/documents.rs` add `SendDocument` (`data-model.md` §7: `SendDocument.version`, `SendDocument.session`, `SendDocument.delivery`); depends on T020
- [X] T024 [US1] In `src/control/mod.rs` add the `ErrorMessage` builders for the `send` codes of `contracts/cli.md` §4.2 (CA-14; `unchanged` is `nothing was sent`; no builder takes prompt text)
- [X] T025 [US1] In `src/ui/mod.rs` extract `hold_prompt` from `hold_quick_prompt` and `deliver_prompt` from `confirm_quick_prompt` (CA-07), UI-free and recording the same `PromptSent`/`PromptFailed` entries; make the Quick prompt key path call them with its notices and mode changes unchanged; run `cargo test --lib ui::tests` and `cargo test --test quick_prompt` before and after
- [X] T026 [US1] In `src/ui/control_actions.rs` implement `send_answer` (CA-08, `data-model.md` §5: resolve, Unassigned, `prompt::accept`, `check_prompt_target`, then `hold_prompt` or `deliver_prompt`) and replace the `send` stub of T018; depends on T012, T018, T021, T022, T023, T024, T025
- [X] T027 [US1] End-to-end tests in `tests/control_cli.rs` against a private tmux server and a fake agent (`TempEnv`, `FakeAgentDir`): `ctl send` of a prompt with quotes, `$(…)`, backticks, line breaks, and non-ASCII reaches the agent unchanged and prints `{"version":1,…,"delivery":"sent"}` with exit 0; a refusal exits 1 with empty stdout; depends on T016, T019, T026

**Checkpoint**: US1 works — a running manager serves `ctl send`, and the binary prints the document.

---

## Phase 4: User Story 2 - A script starts a session in a project (Priority: P1)

**Goal**: `oxherd ctl spawn <project> <name> [--tool] [--no-isolation] [--prompt]` starts a session under the new-session form rules, all-or-nothing.

**Independent Test**: With the fake workspace gateway and a fake tool, serve `spawn api fix-login --prompt "fix the login test"` and assert the Starting row under `api` with a workspace branch, `prompt_pending` true, the prompt delivered at the first Idle, and no change to mode, selection, folding, or notices.

### Tests for User Story 2 (write first, must fail)

- [X] T028 [P] [US2] In `src/ui/testing.rs` add helpers for spawn tests: set the installed tools, the default tool, the session limit, the default-isolation setting, a registered project with `Present`/`Missing`/inconclusive directory state, and the fake workspace gateway's availability and create failure (plan.md Project Structure)
- [X] T029 [P] [US2] Unit tests in `src/control/resolve.rs` for `resolve_project` (CA-10, C-8): display name ignoring ASCII case, directory path compared by `PathKey` (letter case ignored, constitution IV) with one trailing `/` stripped, one match, none (`Unknown` quotes the argument), several (`Ambiguous` with every candidate path); the session resolver of 021 is unchanged except that its directory part now ignores letter case: replace `a_directory_is_compared_exactly_not_ignoring_case` with a test that `/HOME/u/src/api/docs` resolves
- [X] T030 [US2] Unit tests in `src/control/documents.rs` for `SpawnDocument` (`data-model.md` §7: `SpawnDocument.session`, `SpawnDocument.project`, `SpawnDocument.project_path`, `SpawnDocument.tool`, `SpawnDocument.location`, `SpawnDocument.prompt_pending`; both examples of `contracts/documents.md` §4; US2-14)
- [X] T031 [US2] Tests in `src/ui/control_actions.rs` for the check order of C-21 (`data-model.md` §4 steps 1–6) and US2-2, 5, 6, 8, 10, 11, 12, 13: unknown, ambiguous, and missing project (the missing one is added to `App.missing`); empty and whitespace `--prompt`; no tool installed; `--tool Claude`, `--tool vim`, `--tool antigravity` not installed (installed values listed); default tool not installed falls back to the first installed; limit reached with a bad name reports the limit; taken name ignoring case, space, leading `-`, 41 characters; only the first failure is reported and nothing is created
- [X] T032 [US2] Tests in `src/ui/control_actions.rs` for US2-1, 3, 4, 7, 9, 14, FR-014, FR-016 and C-3: success with a workspace (branch, `prompt_pending`, prompt delivered at the first Idle, `WorkspaceCreated` and `SessionCreated` entries); `--no-isolation`, not a repository, no commit, and default isolation off all run in the project directory (`StartSpec.isolated` false); workspace creation fails (error answer, no record, no branch, saved state unchanged, no fallback); host creation fails after the workspace (rollback called, leftovers named); save fails (rollback); two spawns with the same name and two spawns for one free place; with an overlay open and another row selected and a project folded, `mode`, `selected`, folding, and `notices` are equal before and after

### Implementation for User Story 2

- [X] T033 [US2] In `src/control/resolve.rs` implement `resolve_project` and `ProjectResolveError` and move the project predicate into one shared private function used by both resolvers, comparing paths with `PathKey::of` from `src/projects/mod.rs` instead of `==` (CA-10); depends on T029
- [X] T034 [US2] In `src/control/documents.rs` add `SpawnDocument` (`data-model.md` §7: `SpawnDocument.version`, `SpawnDocument.session`, `SpawnDocument.project`, `SpawnDocument.project_path`, `SpawnDocument.tool`, `SpawnDocument.location`, `SpawnDocument.prompt_pending`) reusing `Location::of`; depends on T030
- [X] T035 [US2] In `src/control/mod.rs` add the `ErrorMessage` builders for the `spawn` codes of `contracts/cli.md` §4.3, including the `CreateFailure` lines and rollback lines as detail and the main screen's sentence for leftovers (CA-14, FR-014)
- [X] T036 [US2] In `src/ui/mod.rs` change `start_session`, `check_start`, and `start_agent` to take `StartSpec` (`data-model.md` §4: `StartSpec.tool`, `StartSpec.isolated`, `StartSpec.prompt`) and `Origin::{Screen, Control}` instead of `&SessionForm` (CA-07); `Origin::Screen` keeps the unfold, selection, `Mode::Browse`, and `save_unconfirmed` notice, `Origin::Control` does none of them; `StartError::Workspace` is returned and the key path opens `Mode::CreateFailed` from it; run `cargo test --lib ui::tests`, `cargo test --test sessions` and `cargo test --test workspaces` before and after
- [X] T037 [US2] In `src/ui/control_actions.rs` implement `spawn_answer` (C-21 order, CA-09, CA-11 isolation decision `request.isolation && settings.default_isolation && availability == Available`, `Failed{CreateSession}` entries for steps 3 and 4 as `check_start` does) and replace the `spawn` stub; depends on T012, T018, T028, T031, T032, T033, T034, T035, T036
- [X] T038 [US2] End-to-end tests in `tests/control_cli.rs` with a temporary git repository and a private tmux server: `ctl spawn api fix-login --prompt …` exits 0 and `ctl list` shows the session on its own branch; `--no-isolation` creates no branch; a branch that already exists makes `spawn` exit 1 and the repository snapshot, saved state, and host are identical to before (SC-005); depends on T016, T019, T037

**Checkpoint**: US1 and US2 both work independently.

---

## Phase 5: User Story 3 - A script stops a session (Priority: P1)

**Goal**: `oxherd ctl stop <session>` starts the same polite-then-forced sequence as the stop key and answers when it has started; a repeat answers success.

**Independent Test**: With a `ScriptedHost`, `FakeTimer`, and one live session, serve `stop` and assert the hang-up is sent at once, the answer says `stopping`, the kill follows after the grace period of timer time and the session is Exited; a second `stop` during the grace period answers `already_stopping` and sends no second signal.

### Tests for User Story 3 (write first, must fail)

- [X] T039 [US3] Unit tests in `src/control/documents.rs` for `StopDocument` (`data-model.md` §7: `StopDocument.session`, `StopDocument.outcome`; the three examples of `contracts/documents.md` §5)
- [X] T040 [US3] Tests in `src/ui/control_actions.rs` for US3-1, 2, 3, 4, 6, 7, 8 and the table of `data-model.md` §6: live session gets `stopping` with no confirmation and the escalation after the grace and kill-wait periods from `src/sessions/stop.rs`; repeat during the grace period gives `already_stopping`, exit success, one hang-up only; a stop started by Delete also gives `already_stopping`; Exited gives `session_ended`; a held pending prompt is cleared and saved; liveness `Unknown` gives `host_failed` and a hang-up error gives `signal_failed` with the session unchanged and no `Stopping` entry; liveness `Ended` marks Exited at once, writes `SessionStopped`, and answers `exited`
- [X] T041 [US3] Tests in `src/ui/control_actions.rs` for US3-5 and US3-9 and the interleaving of C-14: unknown and ambiguous session (021 messages); a Working Unassigned session named by its handle is stopped (`stopping`), an Unassigned session in `unassigned_stops` gives `already_stopping`, an Exited or non-Working Unassigned session gives `session_ended`; a `send` after a `stop` of the same session gives `session_stopping`

### Implementation for User Story 3

- [X] T042 [US3] In `src/control/documents.rs` add `StopDocument` (`data-model.md` §7: `StopDocument.version`, `StopDocument.session`, `StopDocument.outcome`); depends on T039
- [X] T043 [US3] In `src/control/mod.rs` add the `ErrorMessage` builders for the `stop` codes of `contracts/cli.md` §4.4 (`unchanged` is `the session is unchanged`)
- [X] T044 [US3] In `src/ui/mod.rs` extract `begin_stop` from `stop_confirmed` and `begin_unassigned_stop` from `request_unassigned` and `end_unassigned` (CA-07, CA-12) with `StopBegun` and `StopRefusal`, keeping the `SessionStopped` and `Failed{StopSession}` records and the `discard_held_prompt` call; the key path keeps `mode = Browse`, `dismiss_notices`, and its notices; run `cargo test --lib ui::tests` and `cargo test --test sessions` before and after
- [X] T045 [US3] In `src/ui/control_actions.rs` implement `stop_answer` (CA-12, `data-model.md` §6) and replace the `stop` stub; depends on T018, T040, T041, T042, T043, T044
- [X] T046 [US3] End-to-end test in `tests/control_cli.rs` against a private tmux server: `ctl stop` of a live fake agent exits 0 with `stopping`, a repeat during the grace period exits 0 with `already_stopping`, and `ctl list` later shows the session `exited`; `ctl stop` of the Exited session exits 1; depends on T016, T019, T045

**Checkpoint**: US1, US2, and US3 all work independently.

---

## Phase 6: User Story 4 - Actions are served in every manager state (Priority: P1)

**Goal**: Each verb is answered within two seconds on the main screen, with any overlay or dialog open, and while the user is attached, without moving the user.

**Independent Test**: With the manager attached (`ScriptedClient`, `FakeTimer`), submit a `send`, a `spawn`, and a `stop` and assert each is answered within two seconds of timer time and the user stays attached.

### Tests for User Story 4 (write first)

- [X] T047 [US4] Tests in `src/ui/control_actions.rs` for the attached loop (US4-1, FR-020, SC-002): `send`, `spawn`, and `stop` each answered within 2 s of timer time, the user stays attached, no key is read, the session screen is unaffected
- [X] T048 [US4] Tests in `src/ui/control_actions.rs` for every `Mode` (US4-2, FR-021, SC-008): each verb is answered within 2 s and `mode`, `selected`, folding, and `notices` are unchanged; the Quick prompt input, the stop question, and the new-session form stay open and show their own result when the user confirms (C-23)
- [X] T049 [US4] Tests in `src/ui/control_actions.rs` for US4-3 and the races of C-21/CA-18: several requests are answered oldest first with one answer each; two `send` for a Starting session hold the first and refuse the second; two `spawn` with one name and with one free place under the limit; the live count never exceeds the limit (SC-003)

### Implementation for User Story 4

- [X] T050 [US4] Fix whatever T047–T049 expose in `src/ui/mod.rs` or `src/ui/control_actions.rs` (the 021 wake and attached poll paths already include the control check; change only what a failing test proves wrong)
- [X] T051 [P] [US4] In `tests/budgets.rs` add one end-to-end 2 s check for `ctl spawn --no-isolation` and one for `ctl send` against a private tmux server, and keep the idle-CPU check passing (CA-19, plan.md Performance Goals)

**Checkpoint**: actions are served in every manager state.

---

## Phase 7: User Story 5 - Every action is recorded as coming from the control interface (Priority: P2)

**Goal**: Each served action adds one `control_request` entry with verb, session argument, and outcome, plus the main-screen entries, and never prompt text.

**Independent Test**: Serve one `send`, one `spawn`, one `stop`, and one `spawn` that hits the session limit; assert one control entry per request, the main-screen entries present, and a distinctive prompt string in no log line.

### Tests for User Story 5 (write first)

- [X] T052 [US5] Tests in `src/ui/control_actions.rs` for US5-1 … US5-3, FR-023, FR-024, SC-006 (`contracts/activity-log.md` §2): one control entry per request with `Entry::ControlRequest.verb`, `Entry::ControlRequest.session` (the argument as given; `<project argument>/<name argument>` for `spawn`), and the outcome; main-screen entries written before it; a refusal before any main-screen step adds only the control entry; `already_stopping` is `ok` with no `SessionStopped`; every failure code of the contract is produced by some case; a marker prompt text is found in no log line, answer, error message, or `Debug` output of the request and answer types

### Implementation for User Story 5

- [X] T053 [US5] Close any recording gap that T052 exposes in `src/ui/mod.rs`, `src/ui/control_actions.rs`, or `src/activity/`
- [X] T054 [P] [US5] In `tests/architecture.rs` run the existing rules and change an allow-list only if a rule must name `src/ui/control_actions.rs`; `dependencies_are_exactly_the_planned_set`, the no-socket rule, `activity_never_names_prompt_or_screen_types`, and the rule that `src/control/` does not name `ClaudeCode` or `Antigravity` must keep passing (FR-025)

**Checkpoint**: the log shows what happened and that the control interface asked for it.

---

## Phase 8: User Story 6 - The command line is strict and honest (Priority: P2)

**Goal**: Only the documented forms are served, the usage text states what `send` means, and an action that gets no answer says it may still have run.

**Independent Test**: Run the binary with each valid form, each invalid form, and `ctl delete x`; with no manager and an injected clock run `ctl stop x` and assert the timeout message.

### Tests for User Story 6 (write first)

- [X] T055 [US6] Unit test in `src/control/args.rs` that `USAGE` equals the exact text of `contracts/cli.md` §3 (US6-4, FR-008)
- [X] T056 [P] [US6] Unit tests in `src/control/client.rs` with a fake `Mailbox` and `FakeTimer` for CA-15, CA-04, and C-19: with no answer an action prints `the manager did not answer` / `the action may still have been carried out` / the `ctl list` hint, withdraws the request, exits 1, and leaves `requests/` empty; an answer present at the timeout is used; `list` and `output` keep `the manager is not running`; an encoded request over 262,144 bytes prints `the prompt is too large to send`, exits 1, and submits nothing; a prompt that obeys the prompt rules always fits

### Implementation for User Story 6

- [X] T057 [US6] In `src/control/args.rs` replace `USAGE` with the text of `contracts/cli.md` §3; depends on T055
- [X] T058 [US6] In `src/control/mod.rs` and `src/control/client.rs` add the client-side `ErrorMessage` builders of `contracts/cli.md` §4.1, the request-size check before submit, and the action branch of `give_up` (CA-15); depends on T016, T056
- [X] T059 [US6] Binary tests in `tests/control_cli.rs` for US6-1 … US6-6 and SC-007: each valid form is served; every invalid form of `contracts/cli.md` §1 prints the usage text on stderr, exits 1, writes no request, and leaves a `HOME` snapshot unchanged; `ctl delete x`, `ctl cleanup`, `ctl settings` print usage; with no manager `ctl stop x` ends with the action timeout message and an empty `requests/` folder (real binary, once); `ctl list` with no manager keeps its message; depends on T057, T058

**Checkpoint**: the command line is strict and honest.

---

## Phase 9: User Story 7 - A malformed action request does not hurt the manager (Priority: P3)

**Goal**: A bad action request gets an error answer, changes nothing, and the manager keeps serving.

**Independent Test**: Place each malformed request in the folder of a running manager and assert an error answer, no session started, stopped, or typed into, saved state unchanged, and a valid request answered afterwards.

### Tests for User Story 7 (write first)

- [X] T060 [US7] Tests in `src/ui/control_actions.rs` and `src/store/control.rs` for US7-1 … US7-4 and FR-022: `send` without `prompt`, `spawn` without `name`, a wrong-typed field, a `send` of 256 KiB + 1, a `stop` of 64 KiB + 1, and a `list` of 100 KiB each answer `malformed request` while at most 262,145 bytes are read; a control character in a prompt answers `bad_prompt` and sends nothing; the host, saved state, and workspaces are untouched; the next valid request is answered

### Implementation for User Story 7

- [X] T061 [US7] Fix whatever T060 exposes in `src/control/mod.rs`, `src/store/control.rs`, or `src/ui/mod.rs` (change only what a failing test proves wrong)

**Checkpoint**: all seven stories complete.

---

## Phase 10: Polish & Cross-Cutting Concerns

**Purpose**: Final verification across stories.

- [X] T062 [P] Review every file changed by this feature for `unwrap`, `expect`, `panic`, `unsafe`, `cfg(target_os)` outside `src/platform.rs`, and any `Debug`, log, or error path that could print prompt text; fix findings (plan.md Constraints, FR-024)
- [X] T063 [P] Run the regression suites of the extracted code: `cargo test --lib ui::tests`, `cargo test --test quick_prompt --test sessions --test workspaces`, `cargo test --test architecture`; main-screen behavior must be unchanged (SC-001)
- [X] T064 Run the four gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) and every focused run of quickstart.md §2; all must exit 0 and any failure recorded at T001 must be explained
- [X] T065 Walk the scenario map of quickstart.md §3 and confirm each row has a passing test named in this file; add a missing test only where a row has none

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; blocks every story
- **US1, US2, US3 (Phases 3–5)**: after Foundational; independent of each other (each owns its extraction in `src/ui/mod.rs`; schedule them one after another because they edit the same files)
- **US4 (Phase 6)**: after the three verbs exist (T026, T037, T045)
- **US5 (Phase 7)**: after the verbs it records (T026, T037, T045)
- **US6 (Phase 8)**: after Foundational (T014, T016); its binary test T059 is best run after US1–US3
- **US7 (Phase 9)**: after Foundational (T005, T009, T018)
- **Polish (Phase 10)**: after all stories

### Within Each Story

- Tests are written first and must fail
- Documents and error builders before the `*_answer` method
- Core extraction in `src/ui/mod.rs` before the `*_answer` method; run the existing key-path tests before and after
- End-to-end binary test last

### Parallel Opportunities

- Setup: T002, T003
- Foundational: T006, T008, T011, T013, T015, T019 start together; T007, T010, T012, T014 follow their tests
- US1: T020 alongside the first test in `src/ui/control_actions.rs`
- US2: T028 and T029 together
- US4: T051 alongside T047–T050
- US5: T054; US6: T056; Polish: T062 and T063

---

## Parallel Example: Foundational tests

```bash
Task: "T006 Unit tests in src/activity/encode.rs for the new control_request lines"
Task: "T008 Unit tests in src/store/control.rs for the 256 KiB + 1 read bound and discard"
Task: "T011 Unit tests in src/control/prompt.rs for accept"
Task: "T013 Unit tests in src/control/args.rs for every argument form"
Task: "T019 Helpers in tests/common/mod.rs for git projects and ctl runs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: Setup
2. Phase 2: Foundational
3. Phase 3: US1 (`ctl send`)
4. **STOP and VALIDATE**: `cargo test --lib ui::control_actions` and `cargo test --test control_cli`
5. Demo: `oxherd ctl send` into a live fake session

### Incremental Delivery

1. Setup + Foundational → verbs parse and dispatch
2. US1 → send (MVP)
3. US2 → spawn
4. US3 → stop; the three verbs close the loop with `list` and `output`
5. US4 → proof for every manager state; US5 → log; US6 → strict command line; US7 → hardening
6. Polish → gates

### Notes

- The amendment of the product spec (`specs/autonomous/oxherd/`) and a run on physical macOS hardware are out of autonomous scope (plan.md) and have no task.
- Commit after each task or logical group; stop at any checkpoint to validate.
