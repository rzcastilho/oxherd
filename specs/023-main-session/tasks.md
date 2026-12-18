---

description: "Task list for feature 023 - Main Session: An Always-On Agent That Manages the Others"
---

# Tasks: Main Session — An Always-On Agent That Manages the Others

**Input**: Design documents from `/specs/023-main-session/`

**Prerequisites**: plan.md, spec.md, research.md (MS-01 … MS-20), data-model.md, contracts/ (state-format, main-folder, main-screen, cli), quickstart.md

**Tests**: Included. Constitution Principles I and II require every acceptance scenario to be an automated, deterministic test, and quickstart.md §3 and §4 map each scenario to a test location. Write each test task before its implementation task and see it fail.

**Organization**: Grouped by user story (US1 presence at launch, US2 the Main row and its keys, US3 instruction files and permissions, US4 control refusal, US5 the setting, US6 saved-state upgrade). Shared plumbing is in Phase 2. US3 and US6 add no production code of their own: the code they prove is Foundational (it is needed by the create of US1), and their phases hold the story-level proof.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1 … US6
- Single crate: all paths are from the repository root. `data-model.md` is cited as `data-model.md` `Entity.field`; constraints are not copied here. File texts are in `contracts/main-folder.md`, screen texts in `contracts/main-screen.md` §4, CLI messages in `contracts/cli.md` §2, state shape in `contracts/state-format.md`.
- Tasks that edit the same file (`src/ui/mod.rs`, `src/main_session.rs`, `src/launch.rs`, `src/store/mod.rs`, `src/ui/render.rs`, `src/ui/control_actions.rs`, `tests/main_session.rs`) are never marked [P] against each other.
- Library code: no `unwrap`/`expect`/`panic`; no `cfg(target_os)`; no new crate; the literal `"oxherd-main"` only in `src/session_host/mod.rs`; no prompt text or agent output in any file or log (plan.md Constraints).
- Existing tests keep passing because test helpers seed `main_session: false` (plan.md P-A8); tests of this feature opt in with `with_main_session()`.

## Phase 1: Setup

**Purpose**: Baseline and module skeletons.

- [X] T001 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets` on the branch and record whether the baseline is green (quickstart §1); fix nothing, only note failures that exist before this feature (for example tmux timeouts in the sandbox); a failure recorded here is information only and is not waived at T065
- [X] T002 [P] Create `src/main_session.rs` with a module doc comment only and add `pub mod main_session;` to `src/lib.rs` (plan.md Project Structure)
- [X] T003 [P] Create `src/store/main_folder.rs` with a module doc comment only and add `pub mod main_folder;` to `src/store/mod.rs` (MS-04, MS-09)
- [X] T004 [P] Create `tests/main_session.rs` with a module doc comment only that points to quickstart.md §3 (scenarios E1–E15)

**Checkpoint**: crate builds with the empty modules.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Setting, handle, saved-state v15, program path, test seeding, folder writing machinery (texts, adapter permission file, atomic writers). Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T005 [P] Unit tests in `src/settings.rs` for `data-model.md` `Settings.main_session`: default `true`, `Settings` stays `Copy`, the field is independent of the other settings
- [X] T006 In `src/settings.rs` add `main_session: bool` (default `true`, `data-model.md` `Settings.main_session`) and update every `Settings` literal in `src/` and `tests/` so the crate compiles; depends on T005
- [X] T007 [P] In `src/session_host/mod.rs` add `pub const MAIN_HANDLE: &str = "oxherd-main"` and `Handle::main()` next to `Handle::of`, with unit tests: `Handle::main().as_str()` is `oxherd-main`, and it differs from `Handle::of(id)` for every id (MS-02)
- [X] T008 Unit tests in `src/store/mod.rs` for state v15 (MS-03, `contracts/state-format.md` §2–§4): `StoredMain` round trip with `StoredMain.tool`, `StoredMain.status`, `StoredMain.status_since` (may be `null`), `StoredMain.created_at`; default state text of §3 including key order; v14 and older files migrate through `insert_main_session_defaults` (`main_session` `null`, `settings.main_session` `true`, every project, session and setting kept, file not rewritten on load); a v15 file missing `main_session` or `settings.main_session` is damaged (kept aside, defaults, one notice); a record with an unknown tool or status is dropped with no notice and the rest loads; version 16 gives `LoadOutcome::Newer` and the file is byte-identical afterwards
- [X] T009 In `src/store/mod.rs` set `CURRENT_VERSION` to 15, add `StoredMain` (`data-model.md` `StoredMain.tool`, `StoredMain.status`, `StoredMain.status_since`, `StoredMain.created_at`), `SavedState.main_session` (`data-model.md` §2 `SavedState.main_session`, `present_or_null`), `StoredSettings.main_session`, `insert_main_session_defaults` for `found <= 14` after the existing chain, record validation (`ToolId::parse`, `accepts_tool` for version 15, known status; invalid record dropped), and `StateLocation.main = root.join("main")`; expose the existing private `prepare` for T016; depends on T006, T008
- [X] T010 [P] In `tests/common/mod.rs` add `state_json_v15` and `as_v15` beside the v14 helpers, `seed_state_main_off(env)`, a `with_main_session()` builder, a sentinel tool-config helper (`home/.claude/settings.json` and `home/.claude.json` with a content hash before/after), and make the launch helpers (`launch_in_process`, `start_oxherd`, `run_binary`) seed main off unless the test opted in (MS-19, P-A8); depends on T006
- [X] T011 Update the version-pinned assertions from 14 to 15 in `src/store/mod.rs`, `src/launch.rs`, `tests/state_store.rs` and `tests/tui_e2e.rs` (research MS-19 counts); run `cargo test --lib store::` and `cargo test --test state_store` before and after; depends on T009, T010
- [X] T012 In `src/launch.rs` add `LaunchEnv.program: Option<PathBuf>`, filled in `LaunchEnv::from_process` from `std::env::current_exe()` (MS-12), with unit tests: a test environment injects a fixed path, an unreadable path gives `None`; give every test `LaunchEnv` builder a fixed program path
- [X] T013 [P] In `src/ui/testing.rs` add helpers for a main session: seed `main_session: false` in the default test settings, `with_main_session()`, a `tempfile` main folder as `StateLocation.main`, a fixed program path, and scripted-host helpers that make `oxherd-main` alive, ended, or absent; depends on T006, T012
- [X] T014 [P] In `tests/architecture.rs` add the rule that the literal `"oxherd-main"` appears in production code only in `src/session_host/mod.rs`, and keep `dependencies_are_exactly_the_planned_set`, the `.oxherd`-only-in-`platform.rs` rule and the deletion-only-under-`src/store/` rule green (MS-02, MS-20); depends on T007
- [X] T015 [P] Unit tests in `src/store/main_folder.rs` on `tempfile` dirs (MS-04, MS-08, MS-09, `contracts/main-folder.md` §1, §2, §6): `prepare_main_folder` creates the folder `0700`, clears group/other bits on an existing one, and fails with `MainFolderError { path, source }` when the path is a regular file; `write_managed` replaces atomically with mode `0600` and a failing write step leaves no partial file under the final name; `write_if_missing` writes a missing file, keeps an existing one byte-for-byte, treats a file that appears between check and publish as success, and removes its temp file in both cases; `write_for_create` performs the MS-08 steps 2–4 in order (folder, `CLAUDE.md` and `AGENTS.md` with identical bytes, the permission file with its `.claude/` parent `0700`, kept files only when missing), writes nothing outside the folder, and stops at the first failing step
- [X] T016 In `src/store/main_folder.rs` implement `MainFolderError`, `prepare_main_folder`, `write_managed`, `write_if_missing` (`hard_link` publish, temp-file removal, directory fsync) and `write_for_create` over a `MainFiles { managed, permission, kept }` value (MS-08, MS-09); depends on T003, T009, T015
- [X] T017 [P] Unit tests for `AgentTool::folder_permissions` (MS-10, `contracts/main-folder.md` §5) in `src/adapters/claude_code.rs`, `src/adapters/antigravity.rs` and `src/adapters/mod.rs`: Claude Code returns `.claude/settings.json` whose JSON has `permissions.allow` = `Bash(<oxherd> ctl list:*)`, `Bash(<oxherd> ctl output:*)` and `permissions.ask` = `Bash(<oxherd> ctl spawn:*)`, `Bash(<oxherd> ctl stop:*)`, no rule names `send`, pretty with a trailing newline, and a path with quotes, a space and `é` stays valid JSON that reads back identically; Antigravity returns `None`; the fake adapter returns `.fake/permissions.json` with the same four rules as plain lines
- [X] T018 In `src/adapters/mod.rs` add `FolderFile { path: &'static str, text: String }` and `AgentTool::folder_permissions(&self, oxherd: &str) -> Option<FolderFile>` (pure, no I/O); implement it in `src/adapters/claude_code.rs` (built with `serde_json`), `src/adapters/antigravity.rs` (`None`) and the fake adapter; depends on T017
- [X] T019 [P] Unit tests in `src/main_session.rs` for the texts (MS-11, `contracts/main-folder.md` §3–§4): `instructions(oxherd)` equals the exact text of §3 with the path substituted, names all five commands with one example each, puts the path in a code span, uses a longer backtick fence when the path holds a backtick, keeps a path with spaces and non-ASCII characters verbatim, and returns an error for a path that is not UTF-8 (P-A6); `policy_default()` and `learnings_header()` equal §4.1 and §4.2; none of the texts holds environment values, prompt text or agent output (FR-017)
- [X] T020 In `src/main_session.rs` implement `instructions`, `policy_default` and `learnings_header` as pure functions (MS-11); depends on T002, T019

**Checkpoint**: foundation ready — setting, handle and v15 state exist, the writers and texts are tested, existing tests are seeded off and green.

---

## Phase 3: User Story 1 - The main session is there when the manager opens (Priority: P1) 🎯 MVP

**Goal**: At every launch, unless `main_session` is off, one `oxherd-main` agent exists in the host, is reused when running, replaced when ended, never counted, never Unassigned, and the Main row shows its live status.

**Independent Test**: With a `ScriptedHost` and one fake tool, run the launch with an empty state and a tick; assert `App.main` is `Some`, the first row is Main, and the host holds one `oxherd-main`. Launch again against the same host and assert no second create and no file written.

### Tests for User Story 1 (write first, must fail)

- [X] T021 [US1] Unit tests in `src/main_session.rs` for `choose_tool` (default installed, default not installed, none chosen, none installed; `installed` in `SESSION_TOOLS` order) and for every row of the `plan_launch` table of `data-model.md` §6 (Off with live and not live, HostUnknown, Reuse with record, Reuse without record, NoTool with live and not live, Create with replace and without), and that no plan creates more than once (MS-06, FR-002, FR-003); depends on T020
- [X] T022 [P] [US1] Tests in `src/sessions/unassigned.rs`: `unassigned_never_lists_main` with the setting on and off, with and without a main record, and after damaged state (SC-012, MS-05)
- [X] T023 [US1] Tests in `src/launch.rs` for `reconcile_sessions` (MS-06): the host is still asked once; Reuse sets `App.main` to Starting with the tool from the record or from `choose_tool` and records it (C-27); Create sets `main_start` and does not call `host.create`; HostUnknown creates nothing and adds no notice beyond the host-query one (P-A4); NoTool gives exactly one notice, the existing missing-tools notice extended with `and no main session is started` (P-A5), and a live `oxherd-main` is left alone and not listed (P-A3); `LiveAtLastCheck` counts a live Main
- [X] T024 [US1] Tests in `src/ui/mod.rs` for `start_main` (MS-07, MS-08, `contracts/main-folder.md` §6): `start_main_creates_after_first_tick` (nothing is created before the first tick); step order is tool, folder, files, remove dead, `host.create` with `Handle::main()` and `dir` = `StateLocation.main`, then save; a dead `oxherd-main` is removed first (C-24) and a new agent that exits at once leaves Exited with no automatic retry (`exited_main_is_not_retried_by_itself`); a failure at each of folder, file, host, save, and unknown program path gives exactly one `NoticeKind::MainSession` notice with the `<what failed>` text of `contracts/main-screen.md` §4, no host session, no record and no row; a save failure kills the pid and removes the handle
- [X] T025 [US1] Tests in `src/ui/mod.rs` for observe and counts (MS-13, MS-01, C-4, C-30, FR-006): Main joins the single `screens` call and uses the adapter classification; unknown output resolves to Working; an ended pane gives Exited; a status change saves the record; `main_is_not_in_live_count` with a full limit; `main_not_in_counts_or_waiting_flag`; a status change writes no activity entry and no bell (P-A10); `ScriptedHost.sent()` holds nothing for `oxherd-main` across launch, tick and observe; `has_live_work` and the host watch count a live Main; `visible_rows` and `display_rows` put `ListRow::Main` first, folding never hides it, and the initial selection is unchanged (A-10)
- [X] T026 [P] [US1] Render snapshot tests in `src/ui/render.rs` for the Main row in Compact and Framed (`contracts/main-screen.md` §1): `>     ● Working  Main  Claude Code` and the other four statuses, one line, first row, with projects folded and with no project registered (the add-project hint stays below it)
- [X] T027 [P] [US1] Test in `tests/budgets.rs`: ten sessions plus Main reach the first interactive screen within 1 s and key feedback within 100 ms (SC-011, MS-20)
- [X] T028 [US1] End-to-end tests in `tests/main_session.rs` on a private tmux server (`TempEnv`, `FakeAgentDir`, `HostGuard`) for quickstart E1–E7: E1 row, host session and folder; E2 repeated five times, same pane pid and unchanged mtimes (SC-002); E3 ten sessions at limit 10, Main created and `ctl spawn` answers `session_limit` (SC-003); E4 no tool, one notice (SC-004); E5 dead pane replaced; E6 damaged state with a live `oxherd-main`, reused and not Unassigned; E7 `~/.oxherd/main` pre-created as a regular file gives one notice and nothing partial

### Implementation for User Story 1

- [X] T029 [US1] In `src/main_session.rs` add `MainSession` (`data-model.md` §1 `MainSession.tool`, `MainSession.status`, `MainSession.status_since`, `MainSession.created_at`), its conversion to and from `StoredMain` (`data-model.md` §2 `StoredMain.tool`, `StoredMain.status`, `StoredMain.status_since`, `StoredMain.created_at`; `StoredMain.tool` and `StoredMain.status` validation), `choose_tool`, `LaunchPlan` and `plan_launch` (MS-01, MS-06); depends on T009, T021
- [X] T030 [P] [US1] In `src/sessions/unassigned.rs` make `claimed()` return `true` for `MAIN_HANDLE` so both callers (launch and tick) skip it (MS-05); depends on T007, T022
- [X] T031 [US1] In `src/ui/mod.rs` add `App.main: Option<MainSession>`, `App.main_start` (one-shot), `MainStart`, `NoticeKind::MainSession` with the replace-same-kind raise pattern, and the constructor `main_start_failed(what)` with the `<what failed>` variants of `contracts/main-screen.md` §4 (MS-17); depends on T013, T024, T029
- [X] T032 [US1] In `src/ui/mod.rs` implement `App::start_main(origin, services)` in the MS-08 order (choose tool, `write_for_create` from `main_session` texts and `folder_permissions`, remove dead handle, `host.create`, set Starting, save, roll back on a save failure) and take `main_start` at the start of `tick` (MS-07); depends on T012, T016, T018, T020, T031
- [X] T033 [US1] In `src/ui/mod.rs` extend `observe`, `has_live_work` and the host watch for Main (MS-13): append `Handle::main()` to the one `screens` call, classify with the tool's adapter, set Exited on `Ended`, save the record on change, no activity entry, no bell, no Waiting flag; depends on T025, T032
- [X] T034 [US1] In `src/ui/mod.rs` add `Selected::Main` and `ListRow::Main`, put the row first in `visible_rows` and `display_rows`, and add do-nothing arms in the key, mouse and sidebar handlers so the crate compiles; the real handlers are US2 (MS-15); depends on T033
- [X] T035 [US1] In `src/ui/render.rs` add `main_parts` for Compact and Framed (marker, status symbol and label of `session_parts`, label `Main`, tool name) and count the Main row in the empty-list checks without hiding the add-project hint (MS-15); depends on T026, T034
- [X] T036 [US1] In `src/launch.rs` pass the one `Liveness`, the loaded record, the setting, the installed tools and the default tool to `plan_launch`, set `App.main` for Reuse (saving the record when it was missing), set `main_start` for Create, extend the missing-tools notice with the clause for NoTool, do nothing for HostUnknown and Off, and count Main in `live_at_last_check` (MS-06); depends on T012, T023, T029, T032

**Checkpoint**: US1 works — `cargo test --lib main_session`, `cargo test --lib ui::`, `cargo test --lib launch`, `cargo test --test main_session` (E1–E7) and `cargo test --test budgets` pass.

---

## Phase 4: User Story 2 - The developer attaches to Main and talks to it (Priority: P1)

**Goal**: Enter or a double-click attaches to Main, or restarts it when Exited; Stop and Delete explain and change nothing; the Main row works in TwoPane, narrow widths and mouse use; help describes it.

**Independent Test**: With a `ScriptedHost` and three projects (one folded), assert Main is first with live status, Enter attaches, Stop and Delete leave the state unchanged with a status-line notice, an ended agent shows Exited, and Enter starts it again.

### Tests for User Story 2 (write first, must fail)

- [X] T037 [US2] Tests in `src/ui/mod.rs` (MS-16, `contracts/main-screen.md` §2, §4): `enter_on_live_main_attaches` (also while Starting) with `Effect::AttachMain`; `enter_on_exited_main_restarts_without_final_output` (files rewritten, current default tool, row goes to Starting); `restart_without_tool_gives_one_notice_and_stays_exited`; a failed restart (files, host, save) gives one `main_restart_failed` notice and the row stays Exited; `stop_and_delete_on_main_change_nothing` with default and remapped keys (no mode change, no confirmation, notice M-MAIN-KEPT with the bound keys); fold, new session and rename on Main do nothing; Quick prompt on Working, Waiting and Idle sends at once with no activity entry and nothing saved, on Starting gives M-MAIN-STARTING and does not open (P-A2), on Exited gives M-MAIN-EXITED; double-click attaches or restarts; right and middle click do nothing; `left_press_selects_main_sidebar_entry`
- [X] T038 [P] [US2] Render snapshot tests in `src/ui/render.rs` for TwoPane (`Main` first sidebar entry, pane titled `Sessions · Main` with one card), narrow widths (the label `Main` is the last part to go), folded projects, and no project registered (`contracts/main-screen.md` §1, US2-1, US2-6)
- [X] T039 [P] [US2] Tests in `src/ui/help_screen.rs`: `CONTRACT_LINES` holds `MAIN_NOTE` after the action groups and before `MACOS_NOTE`, separated by a blank line, and no text is lost at any width from 1 to 120 (US2-7, MS-18)
- [X] T040 [P] [US2] Test in `tests/tui_e2e.rs` (opt in with `with_main_session()`): a double-click on the Main row attaches through the real key and mouse path

### Implementation for User Story 2

- [X] T041 [US2] In `src/ui/mod.rs` add `Effect::AttachMain` (handled by `perform` like `AttachUnassigned`), make `request_attach` attach to a live Main or call `start_main(Restart)` for an Exited one, and add the constructor `main_restart_failed(what)`; add the text `no supported agent tool is installed` to the `<what failed>` list of `contracts/main-screen.md` §4 (MS-16, C-12, C-31); depends on T037
- [X] T042 [US2] In `src/ui/mod.rs` add the `Selected::Main` arms for `request_stop` and `request_delete_or_remove` (notice M-MAIN-KEPT, `main_session_kept(bindings)`, kind `Session`, `OnNextNonQuitKey`), fold, new session and rename (no-ops), and the Quick prompt rules of P-A2 with the notices M-MAIN-STARTING and M-MAIN-EXITED; depends on T041
- [X] T043 [US2] In `src/ui/mod.rs` and `src/ui/render.rs` turn the sidebar entries into `Sidebar::{Main, Project(id), Unassigned}`, put `Main` first in `sidebar_entries`, draw the one-card Sessions pane in `draw_two_pane`, and accept the Main entry in `left_press` (MS-15); depends on T038, T042
- [X] T044 [P] [US2] In `src/ui/help_screen.rs` add the fixed `MAIN_NOTE` of `contracts/main-screen.md` §5 to `CONTRACT_LINES` before `MACOS_NOTE` (MS-18); depends on T039

**Checkpoint**: US2 works — `cargo test --lib ui::`, `cargo test --lib ui::help_screen` and `cargo test --test tui_e2e` pass.

---

## Phase 5: User Story 3 - The agent knows how to manage the others, and asks before it acts (Priority: P1)

**Goal**: Each create writes the managed files and the permission file; kept files survive; a reuse writes nothing; the developer's own tool configuration is never touched.

**Independent Test**: With a temporary manager folder and a temporary home holding a sentinel tool configuration, start Main; the four files and the permission file exist, `CLAUDE.md` and `AGENTS.md` are identical and name the five commands and the program path, the sentinels are unchanged; edit `POLICY.md`, restart, and the edit stays.

**Implementation**: none new. The texts (T019–T020), the adapter permission file (T017–T018) and the writers (T015–T016) are Foundational because the create of US1 (T032) calls them. This phase proves FR-012 to FR-017 and C-23 at story level; a failing test is fixed in the file it names.

### Tests for User Story 3

- [X] T045 [US3] Tests in `src/ui/mod.rs` (C-10, C-11, C-14, C-23, `contracts/main-folder.md` §2): `managed_files_rewritten_on_create_not_on_reuse` (a Reuse at launch does not even prepare the folder; an edited or deleted `CLAUDE.md` or `AGENTS.md` is rewritten on create and on restart); `kept_files_written_only_when_missing` (edited `POLICY.md` and appended `LEARNINGS.md` survive; a deleted one is written again with its default); create with a new program path rewrites both files and the permission file with that path (US3-8); Antigravity writes the instruction files and no `.claude/` folder (US3-7); a missing or non-UTF-8 program path gives one notice and touches neither folder nor host (P-A6); the written files hold only fixed text and the path, with injected environment values and screen text absent (US3-9)
- [X] T046 [US3] End-to-end tests in `tests/main_session.rs` for E8 (sentinel `~/.claude/settings.json` and `~/.claude.json` hashes unchanged across start, restart and reuse; no new file outside `~/.oxherd/`, SC-006), E9 (edits kept, `CLAUDE.md` rewritten after the agent exits and Enter), E10 (Antigravity only), E15 (program path with a space and `é`: `CLAUDE.md` holds it verbatim and `settings.json` parses and holds it); depends on T028

**Checkpoint**: US3 proven — `cargo test --lib ui::` and `cargo test --test main_session` (E8–E10, E15) pass.

---

## Phase 6: User Story 4 - The control commands refuse the main session (Priority: P2)

**Goal**: `oxherd ctl send oxherd-main` and `oxherd ctl stop oxherd-main` exit 1 before name resolution, change nothing and leave one failed control entry with reason `main_session`.

**Independent Test**: With a running Main, `ctl send oxherd-main "hi"` and `ctl stop oxherd-main` exit 1, nothing is delivered, Main is unchanged, and the log holds two failed entries with `main_session`.

### Tests for User Story 4 (write first, must fail)

- [X] T047 [P] [US4] Unit tests in `src/activity/encode.rs` for the `control_request` lines of `contracts/cli.md` §3 with `"reason":"main_session"` for `send` and `stop`, and the updated list of every `ControlFailure` code
- [X] T048 [P] [US4] Unit tests in `src/control/mod.rs` for `ErrorMessage::main_session_send` and `ErrorMessage::main_session_stop`: the exact `failed`, `unchanged` and `next` texts of `contracts/cli.md` §2 through `UserMessage::render`, no prompt text
- [X] T049 [US4] Tests in `src/ui/control_actions.rs` (MS-14, C-16, C-26): `send` and `stop` with `oxherd-main` in any ASCII case (`oxherd-main`, `OXHERD-MAIN`, `Oxherd-Main`) fail with `ControlFailure::MainSession` before resolution, with Main running and with `App.main == None`; nothing is sent to the host and no stop begins; `qualified_oxherd_main_resolves` (`api/oxherd-main` is served as in 022); `OXHERD-MAIN` is refused even when project `api` has a session named `oxherd-main`; `output oxherd-main` answers `unknown_session`; a `list` document built with a live Main holds no entry for it; the control entry is failed with the reason and no prompt text
- [X] T050 [US4] End-to-end tests: `tests/control_cli.rs` (`ctl send oxherd-main` and `ctl stop oxherd-main` exit 1 with empty stdout and the three-part message on stderr) and `tests/main_session.rs` E11 (the pane received no input and stays alive, two `control_request` entries with `reason` `main_session`) and E12 (`ctl send api/oxherd-main hi` is served as in 022)

### Implementation for User Story 4

- [X] T051 [P] [US4] In `src/activity/mod.rs` add `ControlFailure::MainSession` (`main_session`) and its encoding in `src/activity/encode.rs`; depends on T047
- [X] T052 [P] [US4] In `src/control/mod.rs` add `ErrorMessage::main_session_send` and `ErrorMessage::main_session_stop` with the texts of `contracts/cli.md` §2; depends on T048
- [X] T053 [US4] In `src/ui/control_actions.rs` refuse `session.eq_ignore_ascii_case(MAIN_HANDLE)` (ASCII case ignored, as in `src/control/resolve.rs`) before resolution in `send_answer` and `stop_answer`, returning the failed answer with `ControlFailure::MainSession` and the message of T052; `list`, `spawn` and `output` are unchanged; depends on T007, T049, T051, T052

**Checkpoint**: US4 works — `cargo test --lib ui::control_actions`, `cargo test --test control_cli` and `cargo test --test main_session` (E11, E12) pass.

---

## Phase 7: User Story 5 - The developer turns the main session off (Priority: P2)

**Goal**: The settings screen offers `main_session` (item 9, applies at next launch); when off, the manager neither starts nor shows Main, never stops a running one, and shows one notice when a live `oxherd-main` remains.

**Independent Test**: Save the setting off, launch with a fake host and assert no row, no create, no notice; launch with a live `oxherd-main` and assert one notice and an untouched pane; turn it on and assert the row appears.

### Tests for User Story 5 (write first, must fail)

- [X] T054 [P] [US5] Tests in `src/ui/settings_screen.rs`: nine items in order, item 9 label `Main session`, saved name `main_session`, value text `on (applies at next launch)` / `off (applies at next launch)` at every width that shows the value, Enter or Space toggles and saves, a save failure shows `setting_save_failed`, and nothing starts or stops on toggle (FR-019, MS-18)
- [X] T055 [US5] Tests in `src/launch.rs` and `src/ui/mod.rs` (C-15, C-32): setting off gives no row, no create and no notice; off with a live `oxherd-main` gives exactly one M-MAIN-LIVE-OFF notice, the pane is not stopped and not Unassigned; off with an ended pane gives no notice; the record is left unchanged; toggling on and launching again creates Main (US5-4)
- [X] T056 [P] [US5] Tests in `tests/settings.rs` (nine settings items) and E13 in `tests/main_session.rs` (setting off, live `oxherd-main`: no row, not Unassigned, pane alive, exactly one notice)

### Implementation for User Story 5

- [X] T057 [P] [US5] In `src/ui/settings_screen.rs` add `SettingsItem::MainSession` as item 9 (`ALL: [Self; 9]`), toggle it in `change()` like `animation`, and render its value text with the "applies at next launch" hint in `value_text`; depends on T054
- [X] T058 [US5] In `src/ui/mod.rs` add the constructor `main_live_while_off` (text M-MAIN-LIVE-OFF), and in `src/launch.rs` raise it for `LaunchPlan::Off { live_notice: true }`; depends on T036, T055

**Checkpoint**: US5 works — `cargo test --lib ui::settings_screen`, `cargo test --test settings` and `cargo test --test main_session` (E13) pass.

---

## Phase 8: User Story 6 - State saved by the previous format still opens (Priority: P2)

**Goal**: A v14 state opens with every project, session and setting, Main is started, and the first save is v15; a newer file still fails the launch unchanged.

**Independent Test**: Load a v14 state built with `state_json_v14` holding projects, sessions and settings; launch; assert all are present, Main is created, and the saved file says `"version": 15` with both `main_session` keys.

**Implementation**: none new. The format, migration and validation are Foundational (T008–T009), and the record writes are in US1 (T033, T036). This phase proves FR-020, C-18 and C-25 end to end.

### Tests for User Story 6

- [X] T059 [P] [US6] Tests in `tests/state_store.rs` (`contracts/state-format.md` §4): a v14 state from `state_json_v14` opens with 100% of projects, sessions and settings (SC-007); a v15 file with a missing key is moved aside with one notice; a record with an unknown tool is dropped with no notice; `version_16_is_newer` fails the launch and leaves the file byte-identical
- [X] T060 [US6] Tests in `src/launch.rs` and E14 in `tests/main_session.rs`: launching on a v14 state shows no loss notice, starts Main, and the next save writes `"version": 15`, the top-level `main_session` record and `settings.main_session`, atomically; depends on T036

**Checkpoint**: US6 proven — `cargo test --test state_store` and `cargo test --test main_session` (E14) pass.

---

## Phase 9: Polish & Cross-Cutting Concerns

- [X] T061 Walk the scenario → test map of quickstart.md §4 row by row and confirm each named test exists and asserts the row; add any missing test in the file the row names (US1-1 … US6-3, SC-001 … SC-012, edge rows for path text and a kill mid-write)
- [X] T062 [P] Review all new and changed library code for `unwrap`, `expect`, `panic`, `unsafe`, `cfg(target_os)`, deletions outside `src/store/`, `.oxherd` outside `src/platform.rs`, `"oxherd-main"` outside `src/session_host/mod.rs`, and tool names outside adapters; fix findings and run `cargo test --test architecture`
- [X] T063 [P] Confirm no new dependency in `Cargo.toml` and that `Cargo.lock` is unchanged except for the crate version if applicable (FR-022, `dependencies_are_exactly_the_planned_set`)
- [X] T064 Confirm tests leave no residue: after `cargo test --all-targets`, `pgrep -a tmux` shows no server started by a test and no temporary folder remains (Constitution quality gates)
- [X] T065 Run the four gates of quickstart.md §1: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; fix every failure introduced by this feature

---

## Dependencies & Execution Order

### Phase Dependencies

- Setup (Phase 1) → Foundational (Phase 2) → user stories → Polish.
- US1 needs Foundational only. US2 needs US1 (the Main model and `start_main`). US3 needs US1 and US2 (restart). US4 needs Foundational (T007) and `App` from US1 for its end-to-end tests. US5 needs US1 (`plan_launch` wiring, T036). US6 needs US1.
- US4 can run in parallel with US2 once US1 is done, if the `src/ui/mod.rs` edits of US2 are sequenced (T041–T043 and T053 touch different files except `src/ui/control_actions.rs`, which only US4 edits).

### Within Each Story

- Tests before implementation; each test task is written and seen failing first.
- `src/ui/mod.rs` tasks of one story run in order: US1 T031 → T032 → T033 → T034; US2 T041 → T042 → T043.
- Foundational order: T005 → T006; T007 → T014; T008 → T009 → T011; T015 → T016; T017 → T018; T019 → T020; T010 and T013 after T006 and T012.

### Parallel Opportunities

- Setup: T002, T003, T004
- Foundational: T005, T007, T010, T014 (after T007), T015, T017, T019 start together; T013 after T006 and T012
- US1: T022 and T026 and T027 alongside T021; T030 alongside T031
- US2: T038, T039, T040 together; T044 alongside T041
- US4: T047, T048 together; T051, T052 together
- US5: T054, T056 together; T057 alongside T055
- US6: T059 alongside T060 (different files)
- Polish: T062, T063

---

## Parallel Example: Foundational tests

```bash
Task: "T005 Unit tests in src/settings.rs for Settings.main_session"
Task: "T015 Unit tests in src/store/main_folder.rs for the folder and the atomic writers"
Task: "T017 Unit tests for AgentTool::folder_permissions in the adapters"
Task: "T019 Unit tests in src/main_session.rs for the instruction texts"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: Setup
2. Phase 2: Foundational
3. Phase 3: US1 (presence at launch, Main row in Compact and Framed)
4. **STOP and VALIDATE**: `cargo test --lib main_session`, `cargo test --lib ui::` and `cargo test --test main_session`
5. Demo: launch with a fake tool, see one `oxherd-main`, close and open again, same pane

### Incremental Delivery

1. Setup + Foundational → setting, handle, v15 state and folder writers ready
2. US1 → Main exists once at every launch (MVP)
3. US2 → attach, restart, Stop and Delete notices, TwoPane, help
4. US3 → proof of files and permissions; US4 → control refusal
5. US5 → setting off; US6 → v14 upgrade proof
6. Polish → map check, architecture review, gates

### Notes

- The product-spec amendment, the real tool's folder-trust question, a real Claude Code release honouring the `Bash(<path> ctl <verb>:*)` rules, and a run on physical macOS hardware are out of autonomous scope (plan.md) and have no task.
- Commit after each task or logical group; stop at any checkpoint to validate.
