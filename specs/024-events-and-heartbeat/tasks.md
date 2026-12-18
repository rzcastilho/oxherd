---

description: "Task list for feature 024 - Events and Heartbeat: The Main Session Learns What Happens to the Others"
---

# Tasks: Events and Heartbeat — The Main Session Learns What Happens to the Others

**Input**: Design documents from `/specs/024-events-and-heartbeat/`

**Prerequisites**: plan.md, spec.md, research.md (EH-01 … EH-22), data-model.md, contracts/ (messages, delivery, escalation-cue, settings-and-state), quickstart.md

**Tests**: Included. Constitution Principles I and II require every acceptance scenario to be an automated, deterministic test, and quickstart.md §3 and §4 map each scenario to a test location. Write each test task before its implementation task and see it fail.

**Organization**: Grouped by user story (US1 events, US2 nothing typed into a busy or attached Main, US3 heartbeat, US4 `NEED:` cue, US5 instruction text, US6 settings screen). The two settings and saved-state v16 are in Phase 2 because every story reads them; US6 holds the story-level proof of them. The pure core of `src/main_feed.rs` is in Phase 2.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1 … US6
- Single crate: all paths are from the repository root. `data-model.md` is cited as `data-model.md` `Entity.field`; constraints are not copied here. Message texts are in `contracts/messages.md`, delivery rules in `contracts/delivery.md`, the cue in `contracts/escalation-cue.md`, settings and state in `contracts/settings-and-state.md`.
- Tasks that edit the same file (`src/ui/mod.rs`, `src/main_feed.rs`, `src/ui/main_feed_tests.rs`, `tests/main_feed.rs`, `src/store/mod.rs`, `src/settings.rs`) are never marked [P] against each other.
- Library code: no `unwrap`/`expect`/`panic`; no `unsafe`; no `cfg(target_os)`; no new crate; tool names only in `src/adapters/`; the literal `"oxherd-main"` only in `src/session_host/mod.rs` (use `Handle::main()`); no `std::fs` in `src/adapters/` or `src/status/`; no prompt text or agent output in any line, file or log; no activity entry for an event, heartbeat or cue (plan.md Constraints, FR-003, FR-020).
- Existing tests keep passing: the test helpers keep `main_session: false` unless a test opts in with `with_main_session()` (023).

## Phase 1: Setup

**Purpose**: Baseline and module skeletons.

- [X] T001 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets` on the branch and record whether the baseline is green (quickstart §1); fix nothing, only note failures that exist before this feature (for example tmux timeouts in the sandbox); a failure recorded here is information only and is not waived at T051
- [X] T002 [P] Create `src/main_feed.rs` with a module doc comment only and add `pub mod main_feed;` to `src/lib.rs` (EH-01)
- [X] T003 [P] Create `src/ui/main_feed_tests.rs` with a module doc comment only that points to quickstart.md §4, and add it as a `#[cfg(test)] mod main_feed_tests;` in `src/ui/mod.rs` next to `main_session_tests`
- [X] T004 [P] Create `tests/main_feed.rs` with a module doc comment only that points to quickstart.md §3 (scenarios F1–F5)

**Checkpoint**: crate builds with the empty modules.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The two settings, saved-state v16, the pure core of the feed (queue, gate, ledger types, event filter, line and message text), the `App` fields, and the test helpers. Every story needs these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T005 [P] Unit tests in `src/settings.rs` for `data-model.md` `Settings.main_events` (default `true`) and `data-model.md` `Settings.heartbeat_minutes` (default 15): `HeartbeatMinutes::parse` table (accepts `0`, `15`, `1440`, leading zeros; refuses empty, `1441`, `-1`, `+5`, `1.5`, ` 5`, `5 `, non-ASCII digits), `get()`, `is_off()`, the `HeartbeatError` text `is not a whole number from 0 to 1440`, and that `Settings` stays `Copy` and the two fields are independent of the other settings
- [X] T006 In `src/settings.rs` add `main_events: bool` (`data-model.md` `Settings.main_events`) and `heartbeat_minutes: HeartbeatMinutes` with `HeartbeatMinutes(u16)`, `parse`, `get`, `is_off`, `HeartbeatError` (`data-model.md` `Settings.heartbeat_minutes`, EH-16); update every `Settings` literal in `src/` and `tests/` so the crate compiles; depends on T005
- [X] T007 [P] Unit tests in `src/store/mod.rs` for saved state v16 (EH-17, `contracts/settings-and-state.md` §3–§4): default state text with `settings.main_events` and `settings.heartbeat_minutes` in `StoredSettings` field order; v1 … v15 files migrate with `main_events: true` and `heartbeat_minutes: 15` and keep every project, session and setting; a v16 file with both keys valid loads as is; `heartbeat_minutes` of `2000`, `-1`, `"15"` or `1.5` in any version loads 15, keeps the rest of the file and gives no notice; a v16 file missing either key, or with a non-boolean `main_events`, is damaged (kept aside, defaults, one notice); version 17 gives `LoadOutcome::Newer` and the file is byte-identical afterwards
- [X] T008 In `src/store/mod.rs` set `CURRENT_VERSION` to 16, add `StoredSettings.main_events` and `StoredSettings.heartbeat_minutes` (`data-model.md` §9, mapped to `Settings.main_events` and `Settings.heartbeat_minutes`), `insert_event_defaults` with `or_insert` next to `insert_main_session_defaults` for `found <= 15`, and `normalize_heartbeat` run before `classify` for every version (EH-17); depends on T006, T007
- [X] T009 [P] In `tests/common/mod.rs` add `state_json_v16` and `as_v16` beside the v15 helpers and make the launch helpers write v16; depends on T006
- [X] T010 Update the version-pinned assertions from 15 to 16 in `src/store/mod.rs`, `src/launch.rs`, `tests/state_store.rs`, `tests/tui_e2e.rs` and any other hit of `grep -rn "version.*15\|CURRENT_VERSION" src tests`; run `cargo test --lib store::` and `cargo test --test state_store` before and after; depends on T008, T009
- [X] T011 [P] Unit tests in `src/main_feed.rs` for the pure core (EH-01, EH-03, EH-04, EH-05, EH-22): `event_filter_matrix` over 5 × 5 statuses × baseline × silenced × project × main exists × events on (only Working → Waiting, Idle or Exited with all other conditions true gives a line); `event_line` text and lower-case statuses, with a session name holding `$(touch x); "'` kept verbatim; `FeedQueue` cap `queue_keeps_last_100_of_1000` (SC-009), `drop_events`, `drop_heartbeat`, `take_all`, at most one `Heartbeat` entry; `DeliveryGate` states of `data-model.md` §10.4 (`gate_states`: never delivered is open, closed after delivery, `saw_busy` then Idle opens, 60 s of the injected `PollTimer` opens while Idle); `message_text` layout (`message_layout_and_order`: entries in queue order, joined by `\n`, no trailing newline, starts with the tag of the first entry, event lines keep their prefix, an event line followed by a heartbeat as the example in `contracts/messages.md` §3)
- [X] T012 In `src/main_feed.rs` implement `Label` (`data-model.md` `Label.project`, `Label.session`), `Queued`, `FeedQueue` with `QUEUE_CAP` 100 (`data-model.md` §2), `DeliveryGate` (`data-model.md` `DeliveryGate.closed_at`, `DeliveryGate.saw_busy`), `HeartbeatLedger` as a type with `since`, `started`, `ended` (`data-model.md` `HeartbeatLedger.since`, `HeartbeatLedger.started`, `HeartbeatLedger.ended`) and `reset`, `MainFeed` with `queue`, `ledger`, `gate`, `heartbeat_due`, `waiting_seen` (`data-model.md` `MainFeed.queue`, `MainFeed.ledger`, `MainFeed.gate`, `MainFeed.heartbeat_due`, `MainFeed.waiting_seen`) and `MainFeed::new(launch_wall, settings)`, the event filter, `event_line`, and `message_text` without the length cut; all types derive `Clone, Debug, Default, PartialEq, Eq`; depends on T002, T006, T011
- [X] T013 [P] In `src/ui/testing.rs` add helpers for the feed tests: Main displayed Idle with a scripted reply line, a stepping wall `Clock` and `PollTimer`, a helper that scripts one project session through Working to a given status, and a helper that reads what `ScriptedHost.sent()` holds for `Handle::main()`; depends on T006
- [X] T014 In `src/ui/mod.rs` add `App.feed: MainFeed` and `App.main_attached: bool`, built from the launch wall time and `Settings` where `App` is constructed (EH-01); nothing is added to `SavedState`; depends on T003, T012

**Checkpoint**: foundation ready — settings and v16 state exist and are tested, the pure feed core is tested, `App` holds the feed, existing tests are green.

---

## Phase 3: User Story 1 - The main session hears about a change without being told (Priority: P1) 🎯 MVP

**Goal**: When a project session goes from Working to Waiting, Idle or Exited, one `[EVENT]` line is queued and, while Main is Idle and not attached, delivered as one message.

**Independent Test**: With a `ScriptedHost`, one project with one session and Main Idle and not attached, script the session from Working to Waiting. Assert Main receives exactly one message, `[EVENT] <project>/<session>: working -> waiting`, and nothing else.

### Tests for User Story 1 (write first, must fail)

- [X] T015 [US1] App tests in `src/ui/main_feed_tests.rs` (EH-02, EH-05, EH-22): `working_to_waiting_sends_one_event`, `working_to_idle_and_exited_send_events`, `other_changes_give_no_event` (to Working, from Waiting, from Idle, from Starting), `main_change_gives_no_event`, `unassigned_gives_no_event`, `stop_and_delete_give_no_event` (Stop through `begin_stop` and a Stop or Delete found by `poll_host`), `launch_baseline_gives_no_event`, `no_main_queues_nothing` (setting off, failed start, no tool: nothing queued, nothing sent, no notice), `shell_special_name_is_sent_verbatim`, `no_activity_entries` (`MemoryLog` holds no event entry)
- [X] T016 [P] [US1] End-to-end tests in `tests/main_feed.rs` for quickstart F1, F2 and F4 on a private `HostGuard` tmux server with a temporary `HOME` and a fake `claude` that draws an idle frame then runs `stty raw -echo; exec cat > "$OUT"`: F1 `$OUT` holds exactly the line plus one Enter; F2 a session named `$(touch x); "'` is recorded byte for byte and no file `x` exists; F4 `main_session` off gives no `send_text` and no notice; the test removes its server and folders on drop

### Implementation for User Story 1

- [X] T017 [US1] In `src/ui/mod.rs` produce events (EH-02, EH-03): snapshot `stopping ∪ pending_delete` at the top of `poll_host` before `advance_stops`, pass the silenced ids as a new argument of `apply_tick`, have `begin_stop` → `mark_exited` pass its own ids, and in `record_status_changes` build a line for every displayed change that meets the filter of `contracts/messages.md` §1 (apply `Settings.main_events` and `App.main`); sort the lines of one poll by list row order and push them to `MainFeed.queue`; depends on T014, T015
- [X] T018 [US1] In `src/ui/mod.rs` add `deliver_to_main(now, liveness, services)`, called once per `poll_host` after `apply_tick` (`contracts/delivery.md` §1–§2, EH-05, EH-07, EH-08): call `gate.observe(main status)`; send only when `App.main` is `Some` and displayed `Idle`, `!main_attached`, the pane of `Handle::main()` is Alive, and the gate is open; build `message_text`, parse it into `PromptText`, send with `SessionGateway::send_text(&Handle::main(), …)`; on success empty the queue and close the gate (`DeliveryGate.closed_at`, `DeliveryGate.saw_busy`); on `Err` leave queue and gate unchanged with no notice and no log entry; depends on T016, T017

**Checkpoint**: US1 works — one event line reaches an Idle Main. Run `cargo test --lib ui::main_feed_tests` and `cargo test --test main_feed`.

---

## Phase 4: User Story 2 - Nothing is ever typed into a prompt the developer is writing (Priority: P1)

**Goal**: Nothing is typed into Main while the developer is attached through the manager or while Main is not Idle; held lines fold into one message in order; no second submit on a stale Idle; the queue stays bounded.

**Independent Test**: With Main Idle, attach through the manager, script three sessions from Working to Waiting, assert no input reaches Main; detach and assert exactly one message with the three lines in row order.

### Tests for User Story 2 (write first, must fail)

- [X] T019 [US2] App tests in `src/ui/main_feed_tests.rs`: `attached_holds_then_one_message`, `working_main_holds`, `starting_and_exited_hold`, `pane_not_alive_holds`, `three_changes_one_poll_row_order`, `no_second_message_on_stale_idle`, `sixty_seconds_reopen`, `send_failure_keeps_lines_and_retries_silently`, `queue_holds_100_after_1000_changes_while_main_is_busy`, `closing_the_manager_loses_the_queue` (a new `App` over the same host sends nothing from before); depends on T018

### Implementation for User Story 2

- [X] T020 [US2] In `src/ui/mod.rs` make `perform_main` set `App.main_attached` to true before `wait_for_client` and to false right after it returns, whatever the attach outcome, with no quiet time after detach (EH-06, `contracts/delivery.md` §4); depends on T019
- [X] T021 [US2] End-to-end tests in `tests/main_feed.rs` for quickstart F3 and F5: F3 the test holds an attach to Main through the manager, three sessions go Waiting, `$OUT` is empty while attached, and after detach one message with three lines in row order; F5 lines queued, manager closed and relaunched, `$OUT` gets nothing from before the restart; depends on T016, T020

**Checkpoint**: US1 and US2 work — delivery is safe. Run `cargo test --lib main_feed` and `cargo test --test main_feed`.

---

## Phase 5: User Story 3 - A heartbeat reports what changed, and only when something did (Priority: P2)

**Goal**: Every `heartbeat_minutes` the manager queues one `[HEARTBEAT]` with sessions started, ended and still Waiting with whole minutes, only when there is something to report, rebuilt from the current state at delivery.

**Independent Test**: With an injected clock and Main Idle and not attached, start one session and leave another Waiting for 12 minutes; advance one interval and assert one `[HEARTBEAT]` message with both facts; with nothing to report, assert nothing is sent.

### Tests for User Story 3 (write first, must fail)

- [X] T022 [P] [US3] Unit tests in `src/main_feed.rs` (EH-09 to EH-12): `heartbeat_text` layout of `contracts/messages.md` §2 (sections in order started, ended, waiting; empty sections left out; items in `SessionId` order; header minutes are whole minutes rounded down; `None` when all three are empty); cut to `PROMPT_LIMIT` with `- and <K> more` and event lines never cut (P-A5); `HeartbeatLedger` records both sections for one session and resets to `since = wall`; deadline logic (`MainFeed.heartbeat_due` is `None` at 0, one heartbeat after a wall jump over many intervals, next deadline from now, reset when the clock is set back, none built while one waits); `MainFeed.waiting_seen` (found Waiting at launch counts from launch, first observation otherwise, removed when no longer Waiting); `settings_transitions` (events on → off drops `Event` entries only, minutes N → 0 drops the heartbeat and clears the deadline, 0 → N and events off → on reset deadline and ledger, N → M keeps the ledger)
- [X] T023 [US3] App tests in `src/ui/main_feed_tests.rs`: `heartbeat_lists_started_and_waiting`, `empty_interval_sends_nothing`, `held_heartbeat_folds`, `held_heartbeat_rebuilt`, `sleep_gives_one_heartbeat` (wall clock jump), `first_heartbeat_after_relaunch`, `started_and_ended_in_one_window`, `stop_counts_as_ended` (Stop and Delete, label as before removal), `heartbeat_skips_main_and_unassigned`, `waiting_at_launch_counts_from_launch`, `started_by_ctl_spawn_counts`; depends on T019

### Implementation for User Story 3

- [X] T024 [US3] In `src/main_feed.rs` implement `heartbeat_text`, the `PROMPT_LIMIT` cut in `message_text`, the ledger methods (`started`, `ended`, `reset`, `is_empty`), the deadline check, the `waiting_seen` update and `MainFeed::settings_changed(old, new, wall)` (`data-model.md` `HeartbeatLedger.started`, `HeartbeatLedger.ended`, `MainFeed.heartbeat_due`, `MainFeed.waiting_seen`, `Settings.heartbeat_minutes`; EH-09, EH-10, EH-12, EH-16); depends on T022
- [X] T025 [US3] In `src/ui/mod.rs` record the ledger (EH-11): `start_agent` records the new project session as started for both `Origin::Screen` and `Origin::Control`; `record_status_changes` records every displayed change to Exited as ended, silenced or not; `finish_delete` records ended with the name before removal; Main and Unassigned are never recorded; depends on T023, T024
- [X] T026 [US3] In `src/ui/mod.rs` add the heartbeat step to `poll_host` after the events (`contracts/delivery.md` §1 steps 4–6): update `MainFeed.waiting_seen`, when the wall time passed `MainFeed.heartbeat_due` and no heartbeat waits push the marker if the report is non-empty and set the next deadline from now; in `deliver_to_main` rebuild the heartbeat text from the current state, remove an empty marker without sending, and after a delivered heartbeat reset the ledger and the deadline; depends on T025
- [X] T026b [US3] App tests in `src/ui/main_feed_tests.rs` that change `Settings` directly on `App` through `App::apply_settings_for_test` (no settings screen; US6 scenarios written here so T027 is seen failing first): `events_off_keeps_heartbeat` (waiting event lines dropped, heartbeat kept), `heartbeat_zero_keeps_events` (waiting heartbeat dropped), `both_off_sends_nothing`, `interval_change_applies_at_once` (15 → 5), `heartbeat_restarts_from_zero_to_positive` (C-28), `setting_change_within_one_poll`; see them fail; depends on T026
- [X] T027 [US3] In `src/ui/mod.rs` call `feed.settings_changed(old, new, wall)` wherever a changed `Settings` is applied, so both settings take effect at the next poll with no restart (EH-16, C-12, C-28); depends on T026, T026b

**Checkpoint**: US1–US3 work. Run `cargo test --lib main_feed` and `cargo test --lib ui::main_feed_tests`.

---

## Phase 6: User Story 4 - The main session can ask for the developer (Priority: P2)

**Goal**: A Claude Code Main that ends its reply with a `NEED:` line shows Waiting and rings the bell once under the existing rules; the cue never produces an event.

**Independent Test**: With a fake Claude Code tool, script Main to end a reply with `NEED: approve the migration?`; assert the Main row shows Waiting and the bell rings once; script a `NEED:` that is not the last line and assert the row stays Idle.

### Tests for User Story 4 (write first, must fail)

- [X] T028 [P] [US4] Add the four recorded samples `idle-need-cue`, `idle-need-not-last`, `idle-need-indented`, `idle-need-with-summary` (`.screen`) to `tests/samples/claude_code/` with the `last-reply:` header values of `contracts/escalation-cue.md` §4, and add a `last-reply:` value to every existing idle sample there (the samples are authored reproductions in the format of the existing ones)
- [X] T029 [US4] In `tests/detection_samples.rs` read the new `last-reply:` key (`none` means `None`) and check `ClaudeCode::last_reply_line` against every sample that has it; depends on T028
- [X] T030 [P] [US4] Unit tests for `AgentTool::last_reply_line` (EH-13, `contracts/escalation-cue.md` §1) in `src/adapters/claude_code.rs` (reply row above the prompt frame, blank rows skipped, turn-summary row skipped, one leading `●` and one `│` stripped, leading blanks trimmed, no prompt frame gives `None`), `src/adapters/antigravity.rs` (always `None`, C-11) and `src/adapters/mod.rs` (default `None`; `FakeDetection::with_reply` returns the row for any screen)
- [X] T031 [P] [US4] Unit tests in `src/status/bell.rs` for `Ringer { Session(SessionId), Main }` (EH-15): attached tracking per ringer, `main_attached_quiet`, a Main baseline does not ring, the interval absorbs a second ring, the bell off stays silent, and every existing session case gives the same decision as before
- [X] T032 [US4] Tests in `src/main_feed.rs` for `has_need_cue` (`data-model.md` §7: `NEED:` case-sensitive, leading blanks ignored, `need:` and `NEEDED` refused), then implement it; not parallel with other `src/main_feed.rs` tasks
- [X] T033 [US4] App tests in `src/ui/main_feed_tests.rs`: `need_cue_waits_and_rings_once`, `cue_clears_on_working`, `need_not_last_stays_idle`, `idle_without_need_does_not_ring` (Main Working → Idle with a plain last line, also after a cleared cue: row Idle, bell not rung; US4-3), `cue_with_bell_off`, `cue_while_attached_does_not_ring`, `cue_at_launch_does_not_ring`, `antigravity_need_is_ignored`, `cue_waiting_holds` (a cue-Waiting Main receives nothing), `cue_holds_events`, `cue_with_events_off` (still Waiting and rings once), `cue_gives_no_event`; depends on T026

### Implementation for User Story 4

- [X] T034 [US4] In `src/adapters/mod.rs` add `AgentTool::last_reply_line` (default `None`) and `FakeDetection::with_reply`; implement it in `src/adapters/claude_code.rs` from the rows above the prompt frame with the rule used by `is_ready_frame` and `is_blank_row`; leave `src/adapters/antigravity.rs` on the default; depends on T029, T030
- [X] T035 [US4] In `src/status/bell.rs` replace the `SessionId` in `Attached` and `Candidate` by `Ringer`; leave `qualifies` and `decide` unchanged; depends on T031
- [X] T036 [US4] In `src/ui/mod.rs` turn a confident `Idle` of Main with `has_need_cue` over `last_reply_line` into `Waiting` in `observe_main` before `status::step` (EH-14); add a Main candidate in `ring_bell` only for `observe_main`'s displayed change to Waiting (`qualifies(from, to) && to == SessionStatus::Waiting`, P-A10), so a Main change to Idle adds no candidate; call `bell.attach_started(Ringer::Main)` and `bell.detached(Ringer::Main, …)` in `perform_main` beside the `main_attached` flag; never queue an event for Main; depends on T032, T033, T034, T035
- [X] T037 [P] [US4] In `src/ui/help_screen.rs` add a test `main_note_mentions_need_cue` and then the sentence of `contracts/escalation-cue.md` §3 to `MAIN_NOTE` (FR-023); keep the order test of the help groups green

**Checkpoint**: US1–US4 work. Run `cargo test --test detection_samples`, `cargo test --lib status::bell`, `cargo test --lib adapters::`.

---

## Phase 7: User Story 5 - The agent knows what the messages mean (Priority: P2)

**Goal**: The `CLAUDE.md` and `AGENTS.md` written for Main describe both message formats, their origin, how to react, and the `NEED:` rule.

**Independent Test**: Create a main folder in a temporary directory, read both files, and assert they are identical and hold both formats with an example each, the origin statement, the reaction and the `NEED:` rule.

### Tests for User Story 5 (write first, must fail)

- [X] T038 [P] [US5] Unit test `instructions_hold_formats_and_need_rule` in `src/main_session.rs` (`contracts/messages.md` §4): the two new sections sit after `## Control commands` and before `## What you do not do`, each format has an example, the text says the messages come from the manager and are news not orders, and the `NEED:` rule is stated; no prompt text, agent output or credentials; update the test copy of the template that the file already keeps
- [X] T039 [US5] Update `tests/main_session.rs` (E9) so the files created for Main hold both formats and the `NEED:` rule with identical bytes in `CLAUDE.md` and `AGENTS.md`, are written again at the next create, are not written at a reuse, and keep edits to `POLICY.md` and `LEARNINGS.md`; depends on T038

### Implementation for User Story 5

- [X] T040 [US5] In `src/main_session.rs` extend `INSTRUCTIONS` with `## Messages from the manager` and `## Asking for the developer` using the text of `contracts/messages.md` §4 (EH-18); `write_for_create` in `src/store/main_folder.rs` is unchanged; depends on T038

**Checkpoint**: US5 works. Run `cargo test --lib main_session` and `cargo test --test main_session`.

---

## Phase 8: User Story 6 - The developer controls how chatty it is (Priority: P3)

**Goal**: The settings screen offers items 10 "Main events" and 11 "Heartbeat"; each applies at the next poll; a bad heartbeat entry is refused with the exact message and the old value stays.

**Independent Test**: With a fake host, set each setting through the settings screen and assert the effect at once, with no restart.

### Tests for User Story 6 (write first, must fail)

- [X] T041 [P] [US6] Tests in `src/ui/settings_screen.rs` (`contracts/settings-and-state.md` §1–§2): item 10 shows `on` or `off` and toggles on Enter or Space; item 11 shows `15 min` or `0 (off)`, opens a number entry with the current value, Enter saves, Esc cancels; `invalid_heartbeat_entry_keeps_value` shows the exact refusal text with the old number and any next key clears it; neither item says "applies at next launch"; the row count is eleven
- [X] T042 [US6] Add `SettingsItem::MainEvents` and `SettingsItem::Heartbeat` to `src/ui/settings_screen.rs` with labels, value text, toggle and entry through `HeartbeatMinutes::parse`, and the refusal message M-SET-HEARTBEAT (`data-model.md` `Settings.main_events`, `Settings.heartbeat_minutes`); depends on T041, T027
- [X] T043 [P] [US6] Update `tests/settings.rs`: `eleven_items_with_event_settings` and a heartbeat entry refusal through the public settings screen; depends on T042
- [X] T044 [US6] After T042, run `cargo test --lib ui::main_feed_tests` and confirm the T026b tests still pass, and that the new settings screen items reach the same `apply_settings` path that T026b drives; depends on T042
- [X] T045 [P] [US6] Add `tests/state_store.rs::v15_file_migrates_with_event_defaults` and the invalid heartbeat (`2000`, `-1`, `"15"`, `1.5`) → 15 and version 17 newer cases through the public launch, as story-level proof of the code of T008 (SC-011)

**Checkpoint**: all six stories work. Run `cargo test --lib ui::settings_screen`, `cargo test --test settings --test state_store`.

---

## Phase 9: Polish & Cross-Cutting Concerns

- [X] T046 [P] Add `tests/budgets.rs::ten_sessions_plus_main_with_ten_changes_keep_budgets`: ten sessions plus Main and ten changes in one poll keep the first interactive screen within 1 s and key feedback within 100 ms (SC-010, FR-022, EH-21)
- [X] T047 Walk the scenario → test map of quickstart.md §4 row by row and confirm each named test exists and asserts the row; add any missing test in the file the row names (US1-1 … US6-7, SC-001 … SC-012, FR-020, FR-023)
- [X] T048 [P] Review all new and changed library code for `unwrap`, `expect`, `panic`, `unsafe`, `cfg(target_os)`, tool names outside `src/adapters/`, `"oxherd-main"` outside `src/session_host/mod.rs`, `std::fs` in `src/adapters/` or `src/status/`, any activity entry or log line written for an event, heartbeat or cue, and any prompt text or agent output kept (the cue line is read and dropped); fix findings and run `cargo test --test architecture`
- [X] T049 [P] Confirm no new dependency in `Cargo.toml` and that `Cargo.lock` is unchanged (FR-021, `dependencies_are_exactly_the_planned_set`)
- [X] T050 Confirm tests leave no residue: after `cargo test --all-targets`, `pgrep -a tmux` shows no server started by a test and no temporary folder remains (Constitution quality gates)
- [X] T051 Run the four gates of quickstart.md §1: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; fix every failure introduced by this feature

---

## Dependencies & Execution Order

### Phase Dependencies

- Setup (Phase 1) → Foundational (Phase 2) → user stories → Polish.
- US1 needs Foundational only. US2 needs US1 (`deliver_to_main`). US3 needs US1 (delivery) and uses the attach rule of US2 only through its tests. US4 needs US1 (event holding tests) and US2 (`perform_main` edit, T020 before T036). US5 needs Foundational only and can run any time after it. US6 needs Foundational and US3 (the T026b tests and T027 apply a changed setting).
- Polish needs every story.

### Within Each Story

- Tests before implementation; each test task is written and seen failing first.
- `src/ui/mod.rs` tasks run in task order: T014 → T017 → T018 → T020 → T025 → T026 → T027 → T036.
- `src/ui/main_feed_tests.rs` tasks run in order: T015 → T019 → T023 → T026b → T033.
- `src/main_feed.rs` tasks run in order: T011 → T012 → T022 → T024 → T032.
- `tests/main_feed.rs` tasks run in order: T016 → T021.
- Foundational order: T005 → T006; T007 and T006 → T008; T006 → T009; T008 and T009 → T010; T011 → T012; T003 and T012 → T014.

### Parallel Opportunities

- Setup: T002, T003, T004
- Foundational: T005, T007, T011 start together; T009 and T013 after T006
- US1: T016 alongside T015
- US3: T022 alongside T023 (different files)
- US4: T028, T030, T031 together; T037 alongside T034 to T036
- US5: T038 alongside any US3 or US4 task that does not touch `src/main_session.rs`
- US6: T041 alongside any task before T042; T043 and T045 together
- Polish: T046, T048, T049

---

## Parallel Example: Foundational tests

```bash
Task: "T005 Unit tests in src/settings.rs for Settings.main_events and Settings.heartbeat_minutes"
Task: "T007 Unit tests in src/store/mod.rs for saved state v16"
Task: "T011 Unit tests in src/main_feed.rs for the pure core"
```

---

## Implementation Strategy

### MVP First (User Stories 1 and 2)

1. Phase 1: Setup
2. Phase 2: Foundational
3. Phase 3: US1 (events reach an Idle Main)
4. Phase 4: US2 (safety: nothing typed while busy or attached)
5. **STOP and VALIDATE**: `cargo test --lib main_feed`, `cargo test --lib ui::main_feed_tests`, `cargo test --test main_feed`
6. US1 alone is the smallest demo; US2 should ship with it because the safety rule must hold from the first release of events.

### Incremental Delivery

1. Setup + Foundational → settings, v16 state and the pure feed core ready
2. US1 → events reach Main
3. US2 → delivery is safe (MVP)
4. US3 → heartbeat
5. US4 → `NEED:` cue and Main bell
6. US5 → instruction text; US6 → settings screen and upgrade proof
7. Polish → map check, architecture review, gates

### Notes

- Out of autonomous scope (plan.md), no task: amending the product spec for "Agent-to-agent orchestration", checking a real Claude Code release against the bracketed multi-line paste, refreshing the `NEED:` samples from a live capture, and running on physical macOS hardware.
- Commit after each task or logical group; stop at any checkpoint to validate.
