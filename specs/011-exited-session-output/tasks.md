---

description: "Task list for View an Exited Session's Last Output"
---

# Tasks: View an Exited Session's Last Output

**Input**: Design documents from `/specs/011-exited-session-output/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/session-host.md, contracts/main-screen.md, quickstart.md

**Tests**: Included. Constitution II requires tests before or with the code, failing first. Test names follow [quickstart.md](./quickstart.md) §2. A test task comes before the task that makes it pass.

**Organization**: Tasks are grouped by user story. Phase 2 holds what every story needs: the two host calls, the fake, the detach key, and the live-attach fix that `remain-on-exit on` forces.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 to US4, from spec.md
- Decision ids (E-xx, A-Exx) are in [research.md](./research.md). Contract sections (§n) are in `contracts/`.
- `data-model.md` citations name the entity and field. The canonical constraint is not repeated here.

## Path Conventions

Single Rust package. Library in `src/`, integration tests in `tests/`. Inline unit tests sit at the bottom of each source file. Tasks that edit `src/ui/mod.rs` are never marked [P] with each other: it is one file.

---

## Phase 1: Setup

**Purpose**: A known-good baseline and the one shared test helper.

- [X] T001 Run the four gates from quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) on the untouched branch. Record any pre-existing failure in the task notes so it is not blamed on this feature. _Notes: all four gates exit 0 on the untouched branch (1484 lib tests and every integration test pass). No pre-existing failure._
- [X] T002 [P] In `tests/common/mod.rs`, add the fake-tool bodies the real-tmux scenarios need (E-18): one that prints a given line and exits with status N, and one that prints a line and then sleeps. First check which helpers already exist (`fake_tool`, `write_script`, `fake_agent_with_screens`) and add only what is missing.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The host reads, the fake, the detach key, and the live-attach detach. Turning on `remain-on-exit` (T015) changes what a live attach does when the agent ends, so the detach (T011, T012) must land first.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T003 [P] Write failing unit tests in `src/ui/keys.rs` for `is_detach`: true for a press of `Char(']')` with exactly CONTROL and for `Char('5')` with exactly CONTROL (E-10); false for a release, a repeat, other modifiers, and other keys. Assert `DETACH_LABEL == "Ctrl+]"`.
- [X] T004 In `src/ui/keys.rs`, add `pub const DETACH_LABEL: &str = "Ctrl+]";` and `pub fn is_detach(event: &KeyEvent) -> bool` so T003 passes. Do not add an `Action::Detach` (E-10).
- [X] T005 [P] Write failing unit tests in the new `src/session_host/output.rs` for the `final_output` argv and parse (contracts/session-host.md §2) and the `detach` argv and answer table (§3). Cover every row of the §2 examples table, plus: a non-zero exit gives `Gone` without reading stdout; a header naming another session; a non-digit count; a wrong row count; extra trailing output; `pane_dead = 0`; the `Pane is dead` line dropped only from the last row of a dead pane and also when clipped at width 20 (FR-020); whitespace-only output gives `Held([])` (FR-006); sanitizing of ESC, CSI, OSC, and C1 bytes (FR-014); trailing blank rows removed and the last rows kept past the row limit (FR-003). Test names from quickstart.md §2: `trailing_blank_rows_are_removed_and_the_last_rows_kept`, `only_the_dead_pane_line_is_empty_output`, `escape_sequences_never_survive`, `dead_pane_line_is_dropped_only_from_the_last_row`.
- [X] T006 In `src/session_host/output.rs`, implement `FinalOutput`, `FINAL_OUTPUT_ROWS`, the argv builders, `interpret` / parse, and the `detach` argv and answer mapping so T005 passes. `FinalOutput::Held` follows `data-model.md` `FinalOutput.Held` (row clipping, trimming, last-rows bound, empty result). `FinalOutput::Gone` follows `data-model.md` `FinalOutput.Gone` (no payload, stdout never read on failure). Reuse `status::sanitize::sanitize` and `status::screen::MAX_COLUMNS`. Do not use `ScreenText::from_rows` or `is_blank_row` (E-05). No `unwrap`/`expect`/`panic`.
- [X] T007 In `src/session_host/mod.rs`, add `mod output;`, re-export `FinalOutput` and `FINAL_OUTPUT_ROWS` (`data-model.md` `FinalOutput.FINAL_OUTPUT_ROWS`), add `final_output(&self, &Handle) -> FinalOutput` (`data-model.md` `SessionGateway.final_output`) and `detach(&self, &Handle) -> Result<(), HostFailure>` (`data-model.md` `SessionGateway.detach`) to `SessionGateway`, and implement both on `TmuxGateway` with the existing `PROBE_TIMEOUT` (E-07). A spawn error or timeout gives `Gone` for `final_output`. Detach failures use `what: "detach from the ended session"` (`data-model.md` `SessionGateway.detach`).
- [X] T008 [P] In `src/session_host/fake.rs`, add to `ScriptedHost`: `push_final_output` (queue, last answer repeats, default `Gone`; `data-model.md` `ScriptedHost.push_final_output`), `push_detach` (queue, default `Ok(())`; `data-model.md` `ScriptedHost.push_detach`), `HostCall::FinalOutput(Handle)` (`data-model.md` `HostCall.FinalOutput`) and `HostCall::Detach(Handle)` (`data-model.md` `HostCall.Detach`), with unit tests for the queues and recorded calls. Also add the two methods to the `CheckedHost` wrapper (`impl SessionGateway for CheckedHost`) in the tests of `src/ui/mod.rs` by delegating to `inner`.
- [X] T009 [P] Write failing tests in `src/session_host/config.rs`: `remain_on_exit_is_on` (the chain contains `remain-on-exit on` and not `off`), and `hint_text` still reads `Ctrl+] Detach  <session> · <project>` after it is built from `keys::DETACH_LABEL`. The existing chain-shape tests must still hold.
- [X] T010 In `src/session_host/config.rs`, make `hint_text` use `keys::DETACH_LABEL` (after T004). Do not flip `remain-on-exit` yet: T015 does it, after the live-attach fix.
- [X] T011 Write failing tests in `src/ui/mod.rs` (`mod final_output`, new): `ended_while_attached_detaches_and_says_so` (`ScriptedHost` and `ScriptedClient`: a tick sees the attached record Exited, exactly one `HostCall::Detach` is recorded, M-S-ENDED is shown, also for an Unassigned row); `failed_detach_waits_for_the_user` (a `push_detach(Err(..))` leaves the client running, no second detach, no kill, A-E5); a case for `live_before`: the tick marked the session Exited before the client returned and M-S-ENDED still shows; a session not live before the attach gets no M-S-ENDED. Data model: `data-model.md` "Attach bookkeeping".
- [X] T012 In `src/ui/mod.rs`, implement FR-019 so T011 passes: `perform` and `perform_unassigned` read `live_before` before attaching and pass the handle to `wait_for_client`; `wait_for_client` calls `services.host.detach(&handle)` once, after the first tick in which the attached target is no longer live, and ignores a failure; `after_attach` and `after_attach_unassigned` take `live_before` and push M-S-ENDED when the session was live before and is not live now. Update every call site and every existing test that calls these functions.
- [X] T013 Run `cargo build --all-targets` and `cargo test --lib`, and fix only compile errors caused by T007 to T012 (for example another `SessionGateway` implementor or a changed `after_attach` call site). Confirm `cargo test --test architecture` still passes.
- [X] T014 Flip the option in `src/session_host/config.rs`: `remain-on-exit off` becomes `remain-on-exit on` so T009 passes (E-01). Change nothing else in the chain.
- [X] T015 Run `cargo test --test tui_e2e agent_ending_while_attached` and `cargo test --test machine_restart` (real tmux). Both must pass with the new option. If an assertion relied on an ended session leaving `list-sessions`, change it to "listed with `pane_dead = 1`" or "removed after Delete" and note which test changed (plan.md "Updated tests"; also check `tests/state_recovery.rs`). _Notes: `agent_ending_while_attached` and `machine_restart` pass unchanged. Six other assertions relied on an ended session leaving the host and now say "listed with `pane_dead = 1`" or "removed after Delete": `tests/sessions.rs` (`stop_ends_a_cooperating_agent`, `stop_escalates_for_an_agent_ignoring_hangup`, `stop_leaves_other_sessions_running`) and `tests/state_recovery.rs` (`empty_private_host_lists_empty`, `last_agent_exit_keeps_host_and_shows_no_message`, `stop_and_delete_act_on_an_unrecorded_running_session`). All four gates exit 0._

**Checkpoint**: The host holds ended panes, `final_output` and `detach` exist behind the gateway and the fake, and a live attach still ends by itself. Story work can begin.

---

## Phase 3: User Story 1 - Read why an agent ended (Priority: P1) 🎯 MVP

**Goal**: Attach on an Exited row opens the final output read-only. Only the detach key acts. Detach returns to the same row. Covers the "no output" message and Unassigned rows.

**Independent Test**: `ScriptedHost` holds output for an Exited session. Enter shows the output. Typing reaches no host call. `Ctrl+]` returns with the same row selected (spec US1).

### Tests for User Story 1 ⚠️ (write first, they must fail)

- [X] T016 [P] [US1] In `src/ui/keys.rs`, write failing summary tests: `BrowseExited` is `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  q Quit` (`data-model.md` `SummaryState.BrowseExited`), `BrowseUnassignedExited` is `Enter Attach  X Delete  ↑↓ Select  q Quit` (`data-model.md` `SummaryState.BrowseUnassignedExited`), `FinalOutput` is `Ctrl+] Back` (`data-model.md` `SummaryState.FinalOutput`). The `w Next waiting  ` prefix still applies to the two browse states only (E-14, main-screen.md §7).
- [X] T017 [P] [US1] In `src/ui/render.rs`, write failing `TestBackend` snapshot tests: `view_shows_the_end_of_a_long_output`, a short output that starts at row 1, `narrow_view_clips_rows_and_keeps_the_summary` at width 20, the header `"<name>" — final output (read-only)`, the "no output" message wrapped from row 0 (main-screen.md §2, §3), a notice drawn above the summary, and rows that were sanitized. Snapshots come from the contract text, not from running code.
- [X] T018 [US1] In `src/ui/mod.rs` `mod final_output`, write failing tests: `enter_on_exited_row_opens_the_read_only_view` (exactly one `HostCall::FinalOutput`, no notice, selection unchanged); `keys_paste_and_resize_in_the_view_do_nothing_and_reach_no_host` (letters, Enter, Esc, `q`, `X`, `p`, `S`, `n`, arrows, Tab, a paste, a resize: the only recorded call is the one `FinalOutput`); `detach_key_returns_to_the_same_row` for `Ctrl+]` and `Ctrl+5`, with no host call on the detach key (SC-004); `empty_output_says_so_and_is_not_gone`; `ctrl_c_quits_from_the_view` (A-E1); `unassigned_exited_row_gets_the_same_view_and_message` (one `final_output(Handle::listed(name))`); Enter on a record being stopped still gives M-S-STOPPING with no host call; Enter on a live record still attaches.
- [X] T019 [US1] In `src/ui/mod.rs` `mod attach` and any other existing test that presses Attach on an Exited row (lines near the old `only Delete (X) is available` assertions), change the expectation from the notice to the opened view. Leave the Stop and `p` assertions for US4 (T033).

### Implementation for User Story 1

- [X] T020 [P] [US1] In `src/ui/keys.rs`, add `SummaryState::FinalOutput` (`data-model.md` `SummaryState.FinalOutput`) and change the `BrowseExited` and `BrowseUnassignedExited` texts (`data-model.md` `SummaryState.BrowseExited`, `SummaryState.BrowseUnassignedExited`) so T016 passes.
- [X] T021 [US1] In `src/ui/mod.rs`, add `OutputTarget`, `OutputView` and `OutputContent`, and `Mode::FinalOutput(OutputView)`. `OutputView.target` is `data-model.md` `OutputView.target`, `OutputView.name` is `data-model.md` `OutputView.name`, `OutputView.content` is `data-model.md` `OutputView.content` (map `Held` with at least one row to `data-model.md` `OutputContent.Lines`, `Held([])` to `data-model.md` `OutputContent.Empty`, `Gone` to `data-model.md` `OutputContent.Gone`). In `request_attach` and `request_unassigned`, an Exited row now calls `services.host.final_output(&handle)` once and sets the mode (E-09). The view is built once and never refreshed (A-5).
- [X] T022 [US1] In `src/ui/mod.rs` `handle_key`, add the arm for `Mode::FinalOutput`: `keys::is_detach` goes back to `Mode::Browse` with `selected` unchanged; Ctrl+C keeps the existing force quit (it runs before mode handling); every other key, paste, and mouse event does nothing (E-11, main-screen.md §5). The arm has no path to `send_text`, `attach`, `create`, or `remove`. The Gone arms are US2.
- [X] T023 [US1] In `src/ui/render.rs`, draw `Mode::FinalOutput`: header, last rows that fit, clipping, no wrapping, the "no output" message wrapped from row 0, and the summary mapping for `Lines` and `Empty` (E-15). Plain text only, no style from the agent (FR-014). T017 and T018 must now pass.
- [X] T024 [US1] Create `tests/exited_output.rs` with quickstart scenario B (login error): a fake tool prints `Error: not logged in (sentinel-B)` and exits 1; tick until the row is Exited; `Enter` shows the sentinel; `abc`, Enter, and `q` leave the view open and the fake agent's input log empty; `Ctrl+]` returns with the row selected; restart the manager on the same socket and `Enter` shows the sentinel again; `grep -r sentinel-B` over the state directory finds nothing (FR-012, SC-007). Use `launch_in_process` and the T002 helper. The Delete-releases-output step (`X`, `y`, then `list-sessions` no longer lists the handle) is in this scenario too (FR-018).

**Checkpoint**: US1 works alone. The MVP is shippable: Attach on an Exited session shows why it ended.

---

## Phase 4: User Story 2 - Be told when the output is gone (Priority: P2)

**Goal**: When the host holds nothing, Attach shows "final output no longer available" and Delete. Never a blank screen, never a hang.

**Independent Test**: `ScriptedHost` answers `Gone`. Enter shows the message and the Delete key. `X` opens the list's own Delete question (spec US2).

### Tests for User Story 2 ⚠️

- [X] T025 [P] [US2] In `src/ui/render.rs`, write failing snapshots: the "no longer available" message at a wide width and at width 20 (`narrow_messages_wrap_above_the_summary`), with and without a notice, and the summary `X Delete  Ctrl+] Back  Esc Back` (`data-model.md` `SummaryState.OutputGone`). The text is exactly main-screen.md §4. Also add the `SummaryState::OutputGone` text test in `src/ui/keys.rs` (E-14, `data-model.md` `SummaryState.OutputGone`).
- [X] T026 [US2] In `src/ui/mod.rs` `mod final_output`, write failing tests: `gone_shows_the_message_and_the_delete_key` (also for a `Gone` caused by a failed host, and for a live pane under an Exited record, A-E2); `esc_and_detach_leave_the_gone_message_other_keys_do_nothing`; `delete_from_gone_opens_the_same_question_as_the_list` for `Plain`, `Clean`, and `ProjectMissing` record rows and for an Unassigned row (FR-007, main-screen.md §6), including that a cancel returns to `Mode::Browse` and that `X` and Shift+X both work; Esc does nothing on the view and on the "no output" message.

### Implementation for User Story 2

- [X] T027 [P] [US2] In `src/ui/keys.rs`, add `SummaryState::OutputGone` with the text from E-14 (`data-model.md` `SummaryState.OutputGone`) so the T025 keys test passes.
- [X] T028 [US2] In `src/ui/mod.rs` `handle_key`, extend the `Mode::FinalOutput` arm for `OutputContent::Gone`: Esc goes to `Mode::Browse` with the same selection; `X` / Shift+X call `request_delete(id)` for `OutputTarget::Session` or `request_delete_unassigned(&handle)` for `OutputTarget::Unassigned` (E-12), which replace the mode with the usual confirm mode. No other key acts.
- [X] T029 [US2] In `src/ui/render.rs`, draw the Gone message and map `OutputContent::Gone` to `SummaryState::OutputGone` so T025 passes. T026 must now pass.
- [X] T030 [US2] In `tests/exited_output.rs`, add quickstart scenario C (machine restart): create a session whose fake agent exits, `kill-server` as `tests/machine_restart.rs` does, restart the manager, expect the Exited row, expect `Enter` to show `"session-1": final output no longer available. Press X to delete it, or Ctrl+] to go back.`, then `X` opens the Delete question and `y` removes the row (SC-003, SC-005).

**Checkpoint**: US1 and US2 both work. A restart no longer ends in a dead-end message.

---

## Phase 5: User Story 3 - See a failed launch's output (Priority: P2)

**Goal**: A tool that dies at launch leaves its error readable, including when an untouched isolated workspace was removed.

**Independent Test**: A fake tool prints an error and exits at launch. The row turns Exited and Enter shows the error (spec US3).

- [X] T031 [US3] In `tests/exited_output.rs`, add quickstart scenario A (failed launch in an isolated project): register an isolated git project (`tests/common` git helpers), point the fake tool at a script that prints `fatal: bad install (sentinel-A)` and exits 1, create a session, tick until the row is Exited. Expect: the untouched workspace was removed (004 rule); `Enter` shows `"session-1" — final output (read-only)` and a row with `sentinel-A`; `Ctrl+]` returns with `session-1` selected. Add a second case where the program path does not exist and `/bin/sh` prints its own `exec ... not found` line (FR-008, E-01). _Notes: two tests in `tests/exited_output.rs`: `a_failed_launch_in_an_isolated_project_leaves_its_error_readable` (workspace folder and branch removed, view shows `sentinel-A`, Ctrl+] returns to `session-1`) and `a_program_that_cannot_run_shows_the_shells_own_error` (bad interpreter makes the pane's `/bin/sh` print `exec: ...: not found`; asserted loosely because the line wraps at the 80-column pane and the shell wording differs by `/bin/sh`)._
- [X] T032 [US3] If T031 fails, fix the cause in the narrowest place: `remove_untouched_workspaces` must not touch the host entry (research "What already holds today"). Otherwise this task needs no code change. Record the outcome in the task notes. _Notes: T031 passed on the first run, so no code change was needed. `remove_untouched_workspaces` does not touch the host entry._

**Checkpoint**: US3 passes with no new production code beyond Phase 2, or with one narrow fix.

---

## Phase 6: User Story 4 - Exited sessions stay, and stay Exited (Priority: P3)

**Goal**: Exited rows stay until Delete. The only actions are viewing and Delete. No key can start, revive, or write to an ended session. Stop and `p` get the new text. Dead unrecorded panes stay reachable.

**Independent Test**: Advance the clock by days and the row stays; Quick prompt is refused and nothing is sent; the view creates nothing (spec US4).

### Tests for User Story 4 ⚠️

- [X] T033 [US4] In `src/ui/mod.rs`, update every remaining assertion of the old M-S-EXITED text (`only Delete (X) is available`, near the old lines 4013, 8633, 10880, 13192, 13227, and 15143) to `"<name>" has exited; press Enter to view its last output, or X to delete it.` (`data-model.md` `Notice.session_exited`) for Stop (`request_stop`, `stop_confirmed`, the Unassigned Stop) and `p` (`open_quick_prompt`). Add `stop_on_exited_row_shows_the_new_text` and `quick_prompt_on_exited_row_sends_nothing` (FR-010: refused, text kept in the input, no `SendText`). These fail until T038.
- [X] T034 [US4] In `src/ui/mod.rs` `mod final_output`, write the guard tests: `exited_rows_stay_across_days` (`FakeTimer` and the wall clock advanced 7 × 24 h, with ticks and availability passes; the row is still Exited); `no_key_creates_or_changes_a_session` (no `Create`, `Attach`, `SendText`, or `Remove`; statuses and saved bytes unchanged, for all three view contents); `viewing_writes_nothing_and_keeps_nothing_after_close` (saved bytes contain no output text after open and close, and no `Notice` carries it, FR-012, SC-007); `enter_on_exited_row_does_not_touch_the_workspace` (recording workspace fake: zero calls, FR-013); a held dead pane does not count against the session limit (FR-018).
- [X] T035 [P] [US4] In `src/sessions/unassigned.rs`, change `only_running_panes_are_discovered` into `dead_unrecorded_pane_is_an_exited_row`: a dead pane with no record is discovered as an Exited row, a live one as Working, a dead pane claimed by a record of any status is still not a row, an Exited row stays until `without`, and an Exited row whose name runs again becomes Working (E-16, `data-model.md` "UnassignedList").

### Implementation for User Story 4

- [X] T036 [P] [US4] In `src/sessions/unassigned.rs`, make `found(handle, pane, now)` set `status = Exited` when `pane.dead`, and let `observed` discover dead unrecorded panes, so T035 passes. Keep the other rules.
- [X] T037 [US4] Confirm T034 passes against the code from US1 and US2. If a test fails, fix the key handler or `request_*` path that leaks (for example a path that reaches `Mode::Browse` actions from `Mode::FinalOutput`). No new feature code is expected. _Notes: T034 passed against the US1/US2 code with no change. Separately, with E-16 a Delete that finishes inside a poll was undone by the same poll's stale listing (dead pane re-found as an Exited row), so `poll_host` now runs `observed` before `advance_stops` and `advance_unassigned_stops` (a recorded Delete had the same effect; `tests/sessions.rs::delete_running_and_exited` caught it); `launch_lists_running_unmatched_sessions` now expects the dead pane as an Exited row._
- [X] T038 [US4] In `src/ui/mod.rs`, change `Notice::session_exited(name)` (M-S-EXITED) to the new text (`data-model.md` `Notice.session_exited`), with the keys from `KeyBindings::key_for(Attach)` and `key_for(Remove)` (E-13). Attach no longer pushes it. `session_ended` (M-S-ENDED) and `prompt_exited_line` stay as they are. T033 must now pass.
- [X] T039 [US4] In `tests/exited_output.rs`, add quickstart scenario D: a fake agent prints `still here (sentinel-D)` and sleeps; stop it with `S`, `y`; the row is Exited and `Enter` shows the sentinel (Stop keeps the output). Then create a host session on the socket with no record whose program prints `orphan (sentinel-E)` and exits; restart the manager; expect an Exited Unassigned row and `Enter` shows `sentinel-E`; delete it and expect the handle gone from `list-sessions` (FR-015, FR-018, E-16).

**Checkpoint**: All four stories pass. Nothing outside the view can start or change an ended session.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T040 [P] In `tests/budgets.rs`, add `final_output_view_opens_within_500_ms` (SC-001, SC-004): real tmux, a fake agent that prints 300 lines and exits, time the key handling of Enter (including the `final_output` call) and the first draw, then time the detach key.
- [X] T041 [P] In `tests/tui_e2e.rs`, extend `agent_ending_while_attached_returns_with_notice`: after the notice, press `Enter` on the row, expect the final output view, then `Ctrl+]` returns (quickstart §4).
- [X] T042 [P] Search `src/`, `tests/`, `README.md`, and `docs/` for leftovers of the old behavior: the text `only Delete (X) is available`, comments that say `remain-on-exit off` or that an ended pane leaves the host. Update comments and docs that describe current behavior. Do not edit specs of earlier features.
- [X] T043 Check the code rules from plan.md "Constraints": no `unsafe`, no `unwrap`/`expect`/`panic` in library code added here, no new `cfg(target_os)`, no new crate, and no tmux call outside `src/session_host/` (`cargo test --test architecture`).
- [X] T044 Run the four gates from quickstart.md §1, then the residue check script in the same section. All must exit 0.
- [X] T045 Walk the requirement map in quickstart.md §2. For every row, confirm a test with that name exists and passes (`cargo test <name>`). Rename a test or update quickstart.md if the final name differs.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup. It blocks every story.
- **US1 (Phase 3)**: after Phase 2. It owns the `Mode::FinalOutput` types and handler.
- **US2 (Phase 4)**: after US1 (extends the same mode, handler, and renderer).
- **US3 (Phase 5)**: after Phase 2 for the host behavior, and after US1 for the view. It adds only a test, and `tests/exited_output.rs` exists after T024.
- **US4 (Phase 6)**: T035 and T036 need only Phase 2. T033, T034, T037, T038, and T039 need US1 and US2.
- **Polish (Phase 7)**: after the stories you want to ship.

### Inside Phase 2

- T003 → T004 → T010. T005 → T006 → T007 → T008. T009 → T014. T011 → T012 → T014 (the flip comes after the detach). T013 and T015 close the phase.

### Inside each story

- Tests first and failing, then types, then handler, then renderer, then the integration scenario.
- All of `src/ui/mod.rs` is one file: its tasks run in order, even across stories.

### Parallel Opportunities

- Phase 2: T003, T005, T009 start together (three files). T008 runs next to T009/T010 once T007 is done.
- US1: T016 and T017 (different files) while T018 is written.
- US2: T025 next to T026 once US1 is done (T025 is in `render.rs` and `keys.rs`, T026 in `mod.rs`). T027 next to T028.
- US4: T035/T036 (`unassigned.rs`) run next to the `mod.rs` tasks.
- Polish: T040, T041, and T042 together.

### Parallel Example: Phase 2

```text
Task: "Write failing is_detach tests in src/ui/keys.rs"                       (T003)
Task: "Write failing final_output/detach parse tests in src/session_host/output.rs"  (T005)
Task: "Write failing remain-on-exit tests in src/session_host/config.rs"      (T009)
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Phase 1, then Phase 2 (the live-attach fix is part of it: do not ship the `remain-on-exit` flip without it).
2. Phase 3 (US1).
3. **Stop and validate**: `cargo test --lib ui::tests::final_output`, `cargo test --test exited_output`, and the four gates.

### Incremental Delivery

1. Add US2: a restart no longer ends in a dead-end message.
2. Add US3: the failed-launch case is pinned by a test.
3. Add US4: the guard tests and the new Stop and `p` text.
4. Polish: budget, live-attach assertion, leftovers, gates.

### Out of autonomous scope

Not tasks (plan.md "Out of autonomous scope"): reading a real Claude Code login error, checking `Ctrl+]` in real terminals (macOS Terminal, iTerm2, kitty, GNOME Terminal), and the macOS CI job result.

---

## Notes

- [P] tasks touch different files and have no unfinished dependency.
- Each story has a test that decides pass or fail by exit code. No task needs a person, a real agent tool, or a real terminal.
- Commit after each task or logical group.
- The view holds output only while open. Never add a field to `SavedState`, `Notice`, or `HostFailure.detail` that carries agent text.
