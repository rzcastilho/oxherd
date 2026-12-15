---

description: "Task list for 007 Quick Prompt and Spawn with Prompt"
---

# Tasks: Quick Prompt and Spawn with Prompt

**Input**: Design documents from `/specs/007-quick-prompt/`

**Prerequisites**: plan.md, spec.md, research.md (Q-01 to Q-17), data-model.md, contracts/ (main-screen, session-host, delivery, state-store, tool-adapter), quickstart.md

**Tests**: INCLUDED. Constitution II requires tests first, and quickstart.md §2 names every test. Write each test task before its implementation task and see it fail first. Expected bytes, messages, summaries, and JSON come from the contracts, never from running code.

**Organization**: Tasks are grouped by user story. The pending-prompt delivery engine is shared by US2 and US3, so it sits in Phase 2.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4, from spec.md
- Every task names exact file paths. `data-model.md` citations use `Entity.field`; research decisions are cited as `Q-xx`.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`. No new crate (Q-16). Gates are the four commands in quickstart.md §1. Code rules: no `unsafe`, no `unwrap`/`expect`/`panic` in library code, no `cfg(target_os)`, and prompt text never in argv, logs, notices, errors, or `Debug` output.

**Same-file note**: `src/ui/mod.rs` is one large file with its `#[cfg(test)]` module. Tasks that touch it are never marked [P] against each other.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Baseline and file skeletons. No dependency changes.

- [X] T001 Run the four gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) on branch `feature/007-quick-prompt` and confirm exit 0 before any change.
- [X] T002 Create the empty module files and declare them: `src/sessions/prompt.rs` (`pub mod prompt;` in `src/sessions/mod.rs`), `src/ui/editor.rs` (`mod editor;` in `src/ui/mod.rs`), `src/session_host/send.rs` (`mod send;` in `src/session_host/mod.rs`), and `tests/quick_prompt.rs` (header with `mod common;` only). `cargo build` must still pass.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Domain types, editor, tmux input path, saved-state v7, messages, and the at-most-once delivery engine.

**⚠️ CRITICAL**: No user story can start until T003 to T018 are done. T019 to T021 (delivery engine) are needed only by US2 and US3, so US1 may start after T018.

- [X] T003 [P] Implement `PromptText` in `src/sessions/prompt.rs` with unit tests written first (`sessions::prompt::tests::*`, including `debug_is_redacted`). Follow data-model.md §1: `PromptText.(inner)` and its invariants P1 to P4, `PROMPT_LIMIT`, `PromptText::parse` with `PromptTextError { Empty, TooLong { chars }, ControlCharacter, TrailingLineBreak }`, `as_str`, `as_bytes`, redacted `Debug`, no `Display`, no `Serialize`. Each error's `Display` is the reason text of contracts/state-store.md §2 and never quotes the value.
- [X] T004 [P] Factor the 002 horizontal windowing of `TextInput::window` into a shared `window_line` function in `src/ui/input.rs`, and make `TextInput::window` delegate to it. Existing `ui::input` tests must pass unchanged (Q-06).
- [X] T005 [P] Add `ProcessRunner::run_with_input(program, args, env, input, timeout)` in `src/process.rs` per contracts/session-host.md §3 (Q-02). `StdProcessRunner` pipes stdin, writes `input` whole on its own thread, then closes it, and ignores a write error. Add the `Rc<ScriptedRunner>` forwarding impl, and `ScriptedRunner::inputs()` recording each call's input in call order. Unit test first: `process::tests::run_with_input_feeds_stdin_and_ignores_broken_pipe` (use `/bin/sh` and `head -c 0` style children, and wait for them).
- [X] T006 Implement `PromptEditor` in `src/ui/editor.rs` (after T003, T004), with unit tests written first: `enter_confirms_ctrl_j_breaks_line`, `crlf_and_cr_become_lf`, `tab_typed_does_nothing_tab_pasted_kept`, `ctrl_and_alt_chords_do_nothing`, `up_down_keep_char_column_clamped`, `home_end_current_line`, `left_right_cross_line_breaks`, `delete_and_backspace`, `whitespace_only_is_no_submission`, `trailing_line_breaks_dropped_spaces_kept`, `control_chars_dropped_on_type_and_paste`, `limit_counts_scalars_after_normalization`, `over_limit_refused_whole`. Follow data-model.md §2: `PromptEditor.text` and `PromptEditor.cursor`, the listed operations, `EditorView`, `TooLong`, redacted `Debug`, and the constants `INPUT_LINES` and `FORM_PROMPT_LINES`. `submission()` returns `Option<PromptText>`. Add one shared key-applying method (`apply_key(KeyEvent) -> Result<(), TooLong>`) that implements the non-confirm rows of the Q-11 key table, so Quick prompt mode and the form's prompt field use the same code.
- [X] T007 Update every other `ProcessRunner` implementation for the new method (after T005): `ScriptedGitRunner` in `src/workspace/fake.rs` and `RecordingRunner` in `tests/sessions.rs`. Each must record or forward the input, never ignore it (Q-02). `cargo test --all-targets` must compile.
- [X] T008 Add `SessionGateway::send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure>` in `src/session_host/mod.rs` and implement it for `TmuxGateway` in `src/session_host/send.rs` (after T003, T005). Follow contracts/session-host.md §1 and §2 (Q-01 to Q-03): `SEND_WHAT = "send the prompt"`, buffer `<handle>-prompt`, call 1 `load-buffer -b <buf> -` with the text on stdin, call 2 `paste-buffer -p -r -d -b <buf> -t =<handle>: ; send-keys -t =<handle>: Enter` using `config::SEPARATOR`, and a best-effort `delete-buffer` when call 2 fails. Write the unit tests first with `ScriptedRunner`: `send_text_argv_and_stdin`, `argv_never_contains_text`, `load_failure_skips_paste`, `paste_failure_deletes_buffer`.
- [X] T009 [P] Extend `ScriptedHost` in `src/session_host/fake.rs` (after T008): `HostCall::SendText { handle, text }` recorded before the answer is popped, `push_send(Result<(), HostFailure>)` popped front-first with default `Ok(())`, and `sent() -> Vec<(Handle, String)>` (contracts/session-host.md §5).
- [X] T010 [P] Update `tests/architecture.rs` (after T008): add `input_is_sent_only_by_session_host_send` (the literals `send-keys`, `paste-buffer`, `load-buffer`, `delete-buffer` appear in `src/` only in `src/session_host/send.rs`, test modules included), and narrow `detection_reads_only_screens` to drop its global `send-keys` ban while keeping the file-system and environment ban on `src/adapters/` and `src/status/` (Q-03). The other architecture tests stay unchanged.
- [X] T011 [P] Add `Session.pending_prompt: Option<PromptText>` (data-model.md §5, `Session.pending_prompt`), `SessionList::with_pending(id, Option<PromptText>)`, and clearing in `SessionList::with_displayed` when it sets `Exited`, in `src/sessions/mod.rs` (after T003). Unit tests first. Fix every `Session { .. }` literal the compiler flags in `src/` and `tests/`, using `pending_prompt: None`.
- [X] T012 Move the saved state to format version 7 in `src/store/mod.rs` (after T003, T011), per contracts/state-store.md and Q-08: `CURRENT_VERSION = 7`, `StoredSession.pending_prompt` (data-model.md §6, `StoredSession.pending_prompt`) with `present_or_null`, the `3..=6` load arm inserting `"pending_prompt": null` without rewriting the file, `validate_sessions` using `PromptText::parse` with the `sessions[<i>]: "pending_prompt" <reason>` message, dropping a prompt on an `exited` session in `From<&SavedState> for SessionList`, and writing the key in `From<(&ProjectList, &SessionList, &Settings)> for SavedState`. Update the existing version-6 literals in this file's tests, and add `store::tests::v7_*` first.
- [X] T013 [P] Update `src/launch.rs` for version 7: the default state text and its newer-version tests (newer is now 8, message `this build supports 7`). After T012.
- [X] T014 [P] Update `tests/state_store.rs` (after T012): add `v3_to_v6_load_without_pending_prompts_not_rewritten`, `v7_round_trips_pending_prompt`, `v7_missing_pending_prompt_is_damaged`, `v7_invalid_pending_prompt_is_damaged` (preserved aside, nothing sent), `v7_exited_with_prompt_drops_it`, `version_8_is_newer`, and the default-text-v7 check.
- [X] T015 [P] Extend `tests/common/mod.rs` (after T012): v7 state-row helpers, and `fake_agent_screens_recording(env, name, out: &Path, bracketed: bool)` per Q-15 (a `/bin/sh` script that optionally prints `ESC[?2004h`, runs the screen-drawing loop in the background, and runs `stty raw -echo; exec cat >> "$OUT"` in the foreground). Update any test double there that implements a changed trait.
- [X] T016 Replace the hard-coded saved-state version `6` with `7` in `tests/tui_e2e.rs`, `tests/sessions.rs`, `tests/workspaces.rs`, `tests/live_status.rs`, and `tests/projects.rs` where each uses it (after T007, T015; find them with `grep -n '"version": 6\|version.*6' tests/*.rs`). `cargo test --all-targets` must pass.
- [X] T017 [P] Extend `src/ui/testing.rs` (after T009) with the services helpers that scripted UI tests need for send answers (through `push_send`) and, later, selection scripting. Keep the existing helper signatures.
- [X] T018 Add the FR-025 message constructors and `*_line` functions in `src/ui/mod.rs` (after T017), with the exact texts of spec.md FR-025 and contracts/main-screen.md §4 and §6. Each takes only the session name and, for failures, the `HostFailure.detail`; none takes `PromptText` or `PromptEditor` (data-model.md §11). Tests first: `ui::tests::messages_are_exact` (every FR-025 text verbatim) and `ui::tests::no_message_contains_prompt_text` (a sentinel through every message path).
- [X] T019 Write the delivery guarantee tests G1 to G7 in the `src/ui/mod.rs` test module (after T018), from contracts/delivery.md §3 and expected to fail first: `save_failure_sends_nothing_and_retries` (G1), `crash_between_save_and_send_never_doubles` (G2, G4), `held_send_failure_retries_with_one_notice` (G3), `exited_stop_delete_discard_held` (G5), `held_through_waiting_and_working_delivered_at_first_idle` (G6; also SC-003: the send happens in the same tick that first displays Idle and in no earlier tick), and the unknown-liveness and stopping blocks (G7). Use `ScriptedHost`, `MemorySink::failing`, and `FakeTimer`.
- [X] T020 Replace `apply_displayed` with `apply_tick(changes, removed, liveness, services)` in `src/ui/mod.rs` (after T019), following contracts/delivery.md §1 and §2 and Q-09. Add `App.held_failures` (data-model.md §8, `App.held_failures`). Select the Idle, Alive, not-stopping sessions that hold a prompt, and save them cleared together with the tick's status changes, in one save. Send only after that save succeeds. On a failed send, restore the prompt, save again, and notice once per prompt. A tick with no changes and nothing to deliver must still write nothing. Push the `Held prompt sent to "<name>".` notice on delivery.
- [X] T021 Discard the held prompt on Stop and Delete in `src/ui/mod.rs` (after T020), per Q-14: `stop_confirmed` and `delete_confirmed` clear it with `SessionList::with_pending(id, None)`, save, and drop the session from `held_failures`. A session in `stopping` or `pending_delete` is never delivered to. Makes the G5 test pass.

**Checkpoint**: Editor, `PromptText`, host `send_text`, v7 state, messages, and delivery engine are ready. User stories can start.

---

## Phase 3: User Story 1 - Answer or instruct an agent from the list (Priority: P1) 🎯 MVP

**Goal**: `p` on a live session opens a multi-line input. `Enter` sends the text byte for byte plus one Enter, and focus returns to the list.

**Independent Test**: With a recording fake agent on a Waiting screen, press `p`, type `yes, run the tests`, press `Enter`. The agent receives that text and one submit, the same row stays selected, and the row follows the agent's next screen to Working.

### Tests for User Story 1 (write first, confirm they fail)

- [X] T022 [P] [US1] Add the real-tmux scenarios to `tests/quick_prompt.rs` using `TmuxTestServer`, `TempEnv`, and `fake_agent_screens_recording`: `waiting_session_receives_prompt_and_one_enter` (quickstart §3 scenario 1), `multi_line_prompt_arrives_as_one_paste_and_one_enter`, `plain_agent_receives_text_then_cr` (scenario 2), and `shell_and_slash_characters_arrive_unchanged` (`$HOME`, backticks, `;`, `&&`, `*`, quotes, leading `/` and `!`, and a 50,000-character prompt). Bytes are compared exactly.
- [X] T023 [US1] Add the US1 unit tests to the `src/ui/mod.rs` test module: `p_on_running_session_opens_input_named_after_it`, `esc_discards_and_next_input_is_empty`, `empty_confirm_closes_and_sends_nothing`, `sent_notice_closes_input_and_keeps_selection`, `working_low_confidence_waiting_idle_send_at_once`, `over_limit_paste_shows_limit_message_text_unchanged`, `p_with_no_projects_does_nothing`, `two_prompts_are_two_sends_in_order`, `status_changes_never_close_input_or_touch_text`, and `ctrl_c_in_input_and_form_quits_writing_nothing` (the input half).

### Implementation for User Story 1

- [X] T024 [P] [US1] In `src/ui/keys.rs`: add `Action::QuickPrompt` bound to plain `p` with the label `Quick prompt`, `SummaryState::QuickPrompt` (`Enter Send  Ctrl+J New line  Esc Cancel`), and `p Quick prompt` right after `n New session` in the Browse and BrowseRunning summaries (not in the Exited or no-project summaries). Update `the_summaries_are_exact` and change `ctrl_c_is_force_quit_and_not_a_binding` to assert that no summary contains `Ctrl+C` (Q-11). `bindings_are_identical_on_both_platforms` stays unchanged.
- [X] T025 [US1] Implement the Quick prompt mode in `src/ui/mod.rs` (after T006, T008, T018, T023). Add `Mode::QuickPrompt(QuickPrompt)` with `QuickPrompt.target`, `QuickPrompt.name`, `QuickPrompt.editor`, and `QuickPrompt.errors` (data-model.md §3), and the lifecycle of that section. Open on `p` for a session row in a live status (no row selected does nothing; the header, Exited, and stopping rows come later). Route keys with the editor's `apply_key`, with `Enter` confirming and `Esc` cancelling, and route `Event::Paste` to the editor. `Ctrl+C` quits first, as today. On confirm, apply rows 1 and 7 of contracts/main-screen.md §4: an empty submission closes with no notice, and any Working, Waiting, or Idle session gets `send_text`. On success, close, select the target, and push `Prompt sent to "<name>".`. The limit message goes to `errors`, which the next editing key clears. Makes T023 pass.
- [X] T026 [US1] Draw the Quick prompt panel in `src/ui/render.rs` (after T025), per contracts/main-screen.md §2 and Q-13. Use the first ratatui `Block` with `Borders::ALL` and no style. The title `Prompt to "<name>"` sits in the top border, with the name cut by `truncate_name`. The text area comes from `PromptEditor::view` with `INPUT_LINES`, and errors wrap below it. Change the layout to list, notices, panel, summary, set the cursor with `frame.set_cursor_position`, and map `Mode::QuickPrompt` to `SummaryState::QuickPrompt`. Add `quick_prompt_panel_80x24_snapshot` and `panel_scrolls_vertically_and_horizontally` first.

**Checkpoint**: US1 works end to end and is testable alone.

---

## Phase 4: User Story 2 - Spawn a task with a prompt in seconds (Priority: P1)

**Goal**: `p` on a project header opens the New session form on a new `Initial prompt (optional)` field. A non-empty prompt becomes the new session's pending prompt, delivered at its first Idle.

**Independent Test**: Select a header, press `p`, type a task, press `Enter`. The row is Starting, the agent has received nothing while the startup screen shows, and after the ready screen shows, the agent receives the task once and the row becomes Working.

### Tests for User Story 2 (write first, confirm they fail)

- [X] T027 [P] [US2] Add to `tests/quick_prompt.rs`: `spawn_with_prompt_starting_then_working` (scenario 3, with the saved `"pending_prompt": null` check), `starting_login_screen_receives_zero_bytes`, and `held_prompt_reaches_agent_after_idle` (SC-003; await the bytes in the record file with `wait_until_observed`, asserting no wall-clock bound).
- [X] T028 [US2] Add the US2 unit tests to the `src/ui/mod.rs` test module: `p_on_header_opens_form_focused_on_prompt`, `n_keeps_focus_on_name`, `create_with_prompt_holds_it_in_creation_save`, `create_without_prompt_sends_nothing`, `failed_creation_keeps_prompt_and_holds_nothing`, `recovery_choices_keep_prompt`, `p_on_header_refused_at_limit`, `p_on_header_missing_dir_opens_no_form`, and the form half of `ctrl_c_in_input_and_form_quits_writing_nothing`.

### Implementation for User Story 2

- [X] T029 [P] [US2] In `src/ui/form.rs` (after T006): add `SessionForm.prompt` (data-model.md §4, `SessionForm.prompt`), `FormFocus::Prompt`, `with_focus(FormFocus) -> Self`, the Tab order Tool, Name, Isolated (when enabled), Prompt with `BackTab` reversing it, `handle_key` delegating to the editor's `apply_key` while Prompt is focused (returning `Err(TooLong)`), and `paste` routing to the name or the prompt only. Tests first: `prompt_field_is_last_in_tab_cycle`, `paste_goes_to_focused_text_field`.
- [X] T030 [US2] In `src/ui/keys.rs` (after T024): add `SummaryState::NewSessionPrompt` (`Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel`), used while the prompt field has focus with or without isolation. Add its case to `the_summaries_are_exact`. The other form summaries stay unchanged.
- [X] T031 [US2] Implement the header path in `src/ui/mod.rs` (after T028, T029). Run `p` on a header with the same refusals as `n`, in the order of contracts/main-screen.md §1: no installed tool, session limit, then a project-directory check through `services.dirs`, shown as the 003 `no_dir_lines` text in a `Notice::session`. When none applies, open the form with `with_focus(FormFocus::Prompt)`. Route form keys and pastes to the prompt field. `confirm_session` passes `form.prompt.submission()` to `start_agent`, which sets `Session.pending_prompt` before the existing all-or-nothing save (Q-12). The limit message goes to the form's errors. `n` is unchanged, and `CreateFailure` keeps the whole form.
- [X] T032 [US2] In `src/ui/render.rs` (after T026, T031): add the form's `> Initial prompt (optional):` or `  Initial prompt (optional):` label line and up to `FORM_PROMPT_LINES` editor lines indented by two columns (contracts/main-screen.md §5), and select `NewSessionPrompt` in `summary_state`. Add `form_prompt_field_three_lines` first.

**Checkpoint**: US1 and US2 both work independently.

---

## Phase 5: User Story 3 - Hold a prompt for a session that is still starting (Priority: P2)

**Goal**: A Quick prompt to a Starting session is held and delivered once, when the agent is ready.

**Independent Test**: With a fake agent on an unrecognized startup screen, send a Quick prompt. The notice says it is held and the agent receives nothing. Switch the fake agent to its ready screen, and the prompt arrives once and the saved state has no prompt text. Repeat across a manager restart.

### Tests for User Story 3 (write first, confirm they fail)

- [X] T033 [P] [US3] Add to `tests/quick_prompt.rs`: `relaunch_while_held_delivers_once` (scenario 4: hold, quit, relaunch, set `idle-empty`, exactly one delivery, relaunch again, no second one) and `prompt_text_absent_from_state_after_delivery` (scenario 6: a sentinel prompt, with the state directory searched after delivery).
- [X] T034 [US3] Add to the `src/ui/mod.rs` test module: `starting_session_holds_prompt_and_sends_nothing`, `second_hold_refused_text_kept`, `left_starting_with_hold_takes_immediate_prompt`, and a hold whose save fails (the input stays open with the 003 state-write lines and nothing is held).

### Implementation for User Story 3

- [X] T035 [US3] In `src/ui/mod.rs` (after T025, T034): add `App::commit_sessions`, the `SessionList` twin of `App::commit` that updates memory only after a committed save (Q-10). Implement rows 5 and 6 of contracts/main-screen.md §4. A Starting session that already holds a prompt refuses with the second-pending message and keeps the text. Otherwise the prompt becomes `Session.pending_prompt`, and the notice is `Prompt held for "<name>"; it will be sent when the agent is ready.`. If the save is `NotApplied`, the input stays open with the 003 state-write lines. A session that left Starting with a held prompt goes through the immediate path instead.

**Checkpoint**: US1 to US3 work independently.

---

## Phase 6: User Story 4 - Be told when a prompt cannot work, and never lose the text (Priority: P2)

**Goal**: Exited and stopping sessions refuse the prompt, host failures keep the text, and a selection dialog shows a warning that never blocks sending.

**Independent Test**: Open the input on a running session, end the fake agent, confirm, and see the refusal message, the full text still in the input, and no host write. Separately, show a scripted selection dialog, open the input, see the warning, send, and see the text arrive.

### Tests for User Story 4 (write first, confirm they fail)

- [X] T036 [P] [US4] Add `selection_dialog_matches_waiting_samples` to `tests/detection_samples.rs`: for each Claude Code sample in `tests/samples/claude_code/`, `is_selection_dialog` equals `(expect == "waiting")`, per contracts/tool-adapter.md §3.
- [X] T037 [P] [US4] Add `agent_exits_while_input_open_keeps_text` to `tests/quick_prompt.rs` (scenario 5): press `p` on a Waiting session, type text, end the fake agent with `request_exit`, wait for the pane to end, press `Enter`, then expect the exited message, the text still in the panel (snapshot), and the record file unchanged.
- [X] T038 [US4] Add to the `src/ui/mod.rs` test module: `exited_after_open_refused_no_host_write`, `exited_row_opens_no_input`, `stopping_row_opens_no_input`, `unknown_liveness_at_confirm_is_host_failure`, `host_send_failure_keeps_text_and_shows_error_verbatim`, `selection_warning_follows_screen_and_keeps_text`, and `warning_never_blocks_send`.

### Implementation for User Story 4

- [X] T039 [P] [US4] Add `AgentTool::is_selection_dialog(&self, &ScreenText) -> bool` in `src/adapters/mod.rs`, per contracts/tool-adapter.md §1 and §2. `FakeTool` answers `false`. `FakeDetection` gains a `selections` list and `const fn with_selections(..)`, and `WITHOUT_DETECTION` answers `false`. Test first: `adapters::tests::fake_detection_scripts_selection`.
- [X] T040 [P] [US4] Implement `is_selection_dialog` in `src/adapters/claude_code.rs` as "`classify` is a `Detected(Waiting)` with `Confident` confidence", reusing the private `dialog_question` and activity helpers (Q-05), and in `src/adapters/antigravity.rs` as `false`. After T039.
- [X] T041 [P] [US4] Add `Observation.selection: bool` in `src/status/mod.rs` (data-model.md §7, `Observation.selection`). It is never saved, and defaults to `false`.
- [X] T042 [US4] In `src/ui/mod.rs` (after T025, T035, T038, T040, T041): set `Observation.selection` in `App::observe` where `last` is updated on a new screen hash, and set it to `false` when the session has no screen or is not `Alive`. Add the open refusals: an Exited row shows `"<name>" has exited; only Delete (X) is available.`, and a stopping row shows `"<name>" is being stopped; wait until it shows Exited.`, with no input in either case. Add confirm rows 2, 3, 4, and 7′ of contracts/main-screen.md §4: one `liveness()` call before any write, per contracts/session-host.md §4, with `Unknown` reported as a host failure with the verbatim detail. Every refusal keeps the input open and the text intact.
- [X] T043 [US4] In `src/ui/render.rs` (after T026, T042): draw the one-line selection warning inside the panel, clipped at the border, while `observations[target].selection` is true (contracts/main-screen.md §2). Add the warning snapshot tests first.

**Checkpoint**: All four stories work independently.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T044 [P] Add `prompt_keys_within_100ms` to `tests/budgets.rs` (SC-009, Q-17): `handle_event` plus `draw` on an 80×24 `TestBackend` with 10 sessions and a 50,000-character editor, for Right, Down, End, a typed character, and `Ctrl+J`. Each step must stay at or under 100 ms.
- [X] T045 Extend `ui::tests::every_key_in_every_mode_and_a_huge_paste_do_not_crash` in `src/ui/mod.rs` with `Mode::QuickPrompt` and the form's prompt focus.
- [X] T046 Confirm that every test named in quickstart.md §2 exists and passes (for example `cargo test --all-targets -- <name>` per row), and fix any gap. Result: all 83 test names of quickstart.md §2 exist (checked against `cargo test --all-targets -- --list`) and pass.
- [X] T047 Run the four gates of quickstart.md §1 and the residue check (`pgrep -u "$(id -u)" -f 'tmux.*oxherd-test' || echo "no residue"`). All gates exit 0 and no residue remains. Record the real result. Result: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --no-fail-fast` (1285 unit tests, 0 failed in every integration binary) and `cargo build --release` all exit 0; no tmux residue (the `pgrep` in quickstart.md matches its own shell command line, so the check was run as `pgrep -f 'tmux.*oxherd-[t]est'`).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: depends on Setup. It blocks all stories.
  - US1 needs T003 to T018.
  - US2 and US3 also need T019 to T021 (delivery engine).
- **User Stories (Phase 3 to 6)**: depend on Foundational. Order by priority: US1, US2, US3, US4.
- **Polish (Phase 7)**: depends on the stories being complete.

### Within Phase 2

- T003, T004, T005 start together.
- T006 needs T003 and T004.
- T007 needs T005.
- T008 needs T003 and T005.
- T009, T010 need T008.
- T011 needs T003. T012 needs T003 and T011.
- T013, T014, T015 need T012. T016 needs T007 and T015.
- T017 needs T009. T018 needs T017. T019 → T020 → T021, after T018.

### User Story Dependencies

- **US1 (P1)**: starts after T018. No dependency on another story.
- **US2 (P1)**: needs the delivery engine (T019 to T021) and the editor. Its code is independent of US1 except for `src/ui/render.rs` (T032 follows T026) and `src/ui/keys.rs` (T030 follows T024).
- **US3 (P2)**: needs T020 and the Quick prompt mode from US1 (T025).
- **US4 (P2)**: needs the Quick prompt mode (T025) and US3's confirm rows (T035), because all of them edit the same confirm function.

### Within Each Story

Tests first and failing, then types and adapters, then `src/ui/mod.rs`, then `src/ui/render.rs`.

### Parallel Opportunities

- Phase 2: T003, T004, T005 together. Then T009, T010, T011 together. Then T013, T014, T015 together.
- US1: T022 and T024 together (different files).
- US2: T027 and T029 together.
- US4: T036, T037, T039, T041 together.
- Tasks in `src/ui/mod.rs` never run in parallel with each other.

---

## Parallel Example: Phase 2 start

```text
Task: "Implement PromptText in src/sessions/prompt.rs"                       (T003)
Task: "Factor window_line in src/ui/input.rs"                                (T004)
Task: "Add ProcessRunner::run_with_input in src/process.rs"                  (T005)
```

## Parallel Example: User Story 4 tests and adapters

```text
Task: "selection_dialog_matches_waiting_samples in tests/detection_samples.rs"   (T036)
Task: "agent_exits_while_input_open_keeps_text in tests/quick_prompt.rs"         (T037)
Task: "AgentTool::is_selection_dialog and FakeDetection in src/adapters/mod.rs"  (T039)
Task: "Observation.selection in src/status/mod.rs"                               (T041)
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1: Setup.
2. Phase 2 up to T018 (the delivery engine T019 to T021 can wait).
3. Phase 3: User Story 1.
4. **Stop and validate**: run `tests/quick_prompt.rs` scenarios 1 and 2, and the US1 unit tests.

### Incremental Delivery

1. Setup, Foundational (all of Phase 2), then US1 (MVP).
2. US2 adds spawn with prompt, and uses the delivery engine.
3. US3 adds holding for a Starting session and restart safety.
4. US4 adds the guards and the selection warning.
5. Polish, then the full gates (T047).

### Out of autonomous scope (plan.md, not tasks)

Real Claude Code paste handling, terminals without bracketed paste, and the macOS CI result are operator checks.

---

## Notes

- [P] tasks touch different files and have no unfinished dependency.
- Prompt text exists only in the editor, on the tmux client's stdin, in the tmux buffer until `-d` deletes it, and in `sessions[].pending_prompt`. No task may log it, put it in argv, or print it with `Debug`.
- Never send before the save that cleared the prompt has succeeded (FR-012, G1).
- Commit after each task or logical group, and stop at any checkpoint to validate.
