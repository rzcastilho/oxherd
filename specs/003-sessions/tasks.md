---

description: "Task list for Create, Attach, Detach, Stop, and Delete Sessions"
---

# Tasks: Create, Attach, Detach, Stop, and Delete Sessions

**Input**: Design documents from `/specs/003-sessions/`

**Prerequisites**: plan.md, spec.md, research.md (S-01 … S-23), data-model.md, contracts/ (`state-store.md`, `session-host.md`, `main-screen.md`), quickstart.md

**Tests**: Included. The constitution (II) and FR-035 require tests written before or with the code, decided by exit code. Expected strings, argv lists, and JSON come from the contracts (exact text), not from running code.

**Organization**: Tasks are grouped by user story. Foundational work (state v3, process primitives, tmux gateway, selection refactor, timer loop) blocks every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 … US5, from spec.md
- `data-model.md` field citations use the form `data-model.md` `Entity.field`. The canonical constraint lives there; tasks do not restate it.
- Decision ids `S-xx` are in research.md; message ids `M-S-*` are in contracts/main-screen.md.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`, helpers in `tests/common/mod.rs`. Unit tests live in `#[cfg(test)]` modules next to the code. Gates (quickstart §1): `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Dependency feature, module move, and test scaffolding.

- [X] T001 Add the `process` feature to the existing `rustix` dependency in `Cargo.toml` (`features = ["fs", "process"]`, S-10/S-21); no new crate. Run `cargo build` to confirm the lock file resolves.
- [X] T002 Move `src/session_host.rs` to `src/session_host/mod.rs` with `git mv` and no behavior change (S-19). Update nothing else; `cargo test --all-targets` still passes.
- [X] T003 [P] Extend `tests/common/mod.rs` with the shared helpers (S-20, quickstart §2): `HostGuard` (unique socket `oxherd-t-<pid>-<n>`; on drop, also on panic: `list-panes -a -F '#{pane_pid}'` on its socket, records those pids, sends `SIGKILL` to each pane's process group with `rustix::process::kill_process_group` (pid ≤ 1 skipped, `ESRCH` ignored) so a fake agent ignoring hang-up (research S-10) cannot outlive a failed test, then `kill-server`, then asserts the socket is gone; a variant that owns a per-test `TMUX_TMPDIR` for binary tests); fake `claude` writers in a temp `PATH` directory whose name starts `oxherd-fake-agent` (`fake_agent_sleep`, `fake_agent_exit`, `fake_agent_ignore_hup` with `trap '' HUP`, `fake_agent_record` with `stty raw -echo; exec cat > "$OUT"`, `fake_agent_env` writing `env` to a file then sleeping, `fake_agent_pwd`); `state_json` v3 builder and `seed_sessions`; `snapshot_dir` (path → bytes/checksum map); `wait_until(cond, timeout)` that polls a condition (never a bare sleep as the assertion).

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Everything every story needs. No user story starts before this phase is complete.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

### Domain types and rules

- [X] T004 [P] Adapter ids in `src/adapters/mod.rs`, `src/adapters/claude_code.rs`, `src/adapters/antigravity.rs`: add `AgentTool::id()` (`"claude"`, `"antigravity"`), `SESSION_TOOLS = [ClaudeCode]`, and `ToolLookup` (holds `SESSION_TOOLS` and the `PATH` value; each call looks the executable up again with nothing cached, FR-002, S-19). Unit tests with the existing test-only `FakeTool` and a temp `PATH`: found, removed between two calls, empty list.
- [X] T005 Create `src/sessions/mod.rs` and declare `pub mod sessions;` in `src/lib.rs`: `SessionId`, `ToolId` (`ClaudeCode`, stored `"claude"`), `SessionStatus` (`Working`/`Exited`, stored `"working"`/`"exited"`), `Session`, and `SessionList { sessions, next_id }` with the pure operations of data-model.md (`with_added`, `with_status` ignoring any change that would leave Exited, `without`, `in_project`, `live_count`, `has_live_in`, `counts`, `total_in`, `first_free_id`) and `impl SessionCounts for SessionList`. Cite data-model.md `Session.id`, `Session.project`, `Session.tool`, `Session.isolated`, `Session.handle`, `Session.status`, `Session.created_at`. Declares `pub mod name;`. Unit tests for every operation, including "Exited never returns to Working" and counts with Starting/Waiting/Idle = 0.
- [X] T006 Create `src/sessions/name.rs`: `validate_session_name(raw, existing_in_project)` and `propose_name` (S-15) with the `M-S-NAME-*` texts. Cite data-model.md `Session.name` for the rules; the check order (required → length → characters → first character → taken) is in S-15. Table unit tests: empty, whitespace-only, 41 characters (including a non-ASCII 41-character name reporting the length rule), leading `-`, `_`, non-ASCII, trimmed input, `Fix-Login` against `fix-login` (error names the existing spelling, stored name keeps typed case), proposal skipping taken `session-<N>` ignoring case.
- [X] T007 [P] Process primitives in `src/process.rs` (contracts/session-host.md "Process primitives", S-10): `ChildEnv` (`Inherit` | `Exactly(Vec<(OsString, OsString)>)`) and the `env` parameter on `ProcessRunner::run` (update existing callers with `ChildEnv::Inherit`); `ForegroundRunner::run_foreground(program, args, env)` with inherited stdio and no timeout; `GroupSignals` (`hangup(pid)`, `kill(pid)`) over `rustix::process::kill_process_group`: pid ≤ 1 → `Err(InvalidInput)` without a syscall, `ESRCH` → `Ok(Gone)`, other errors returned with the OS text; test-only `RecordingSignals` (records `(pid, signal)`, scripted results). Unit tests: pid 0 and 1 refused with no syscall, `ESRCH` mapping, a real `sh` child started in its own process group receives HUP and KILL, `ChildEnv::Exactly` clears the environment.

### Saved state version 3

- [X] T008 Saved state v3 in `src/store/mod.rs` and `src/error.rs` (contracts/state-store.md, S-01): `CURRENT_VERSION = 3`; `StoredSession` and `next_session_id`; `From<(&ProjectList, &SessionList)>` and the reverse so every write carries both lists; load classification table (v1 → zero projects and sessions, v2 valid → zero sessions and `next_session_id = 1`, neither rewritten at load; v3 deserialize failure → damaged with the serde error; version > 3 → `Newer`); every validation-reason row with its exact text in the order given; `supported = 3` in the newer-version message; default v3 bytes. Cite data-model.md `Session.id`, `Session.project`, `Session.name`, `Session.tool`, `Session.isolated`, `Session.handle`, `Session.status`, `Session.created_at` for the per-field rules; the contract's reason texts are task-specific additions. Unknown fields ignored and not written back. Unit tests per reason row.
- [X] T009 [P] Update `tests/state_store.rs` (depends on T008): default v3 bytes; `v2_file_loads_with_zero_sessions_and_is_not_rewritten`; v1 likewise; every reason row yields a damaged copy with the exact reason; `version: 4` is newer and the file is untouched; `0600` after a session write; a sentinel environment value never appears in `state.json`.

### Session host gateway

- [X] T010 Host types and listing parser in `src/session_host/mod.rs` and new `src/session_host/listing.rs` (data-model.md "Handle and host answers", S-09): `Handle` with `Handle::of(SessionId)` as the only constructor, `PaneInfo`, `Liveness` (`Listing`, `NoServer`, `Unknown(HostFailure)`), `HostFailure { what, detail }`, `CreateRequest`, `Created`, and `Liveness::state_of(&Handle) -> Alive(pid) | Ended | Unknown`. Parse `list-panes` output (`<name>\t<pid>\t<0|1>`), `no server running on ` and `error connecting to ` → `NoServer`, anything else → `Unknown` with stderr verbatim, else stdout, else OS error / `timed out after 2s`. Cite data-model.md `Session.handle`. Unit tests: dead pane, absent handle, `oxherd-1` never matches `oxherd-10`, unparsable line, both no-server texts.
- [X] T011 [P] Create `src/session_host/config.rs` (S-06, S-08, S-14): the host configuration chain as constants (each element its own argv entry, `;` separators), `escape_arg` (trailing `;` → `\;`), `escape_hint` (`#` → `##` plus trailing `;`), and `hint_text(session, project)` = `Ctrl+] Detach  <session name> · <project name>`. Unit tests: chain contains `bind-key -T root C-] detach-client` and no other bind, `escape-time 10`, hint with `#` and trailing `;`.
- [X] T012 Add the `SessionGateway` trait and `TmuxGateway` to `src/session_host/mod.rs` (contracts/session-host.md; depends on T007, T010, T011): `liveness`, `create`, `remove`, `attach`; argv exactly as in the "Commands" table (`-L <socket>`, `-f /dev/null`, `show-environment -g` names only, `set-environment -g -u` for stale names, `update-environment <sorted names>` excluding `TERM`/`TMUX`/`TMUX_PANE`, `new-session … -- /bin/sh -c 'exec "$0"' <tool path>`, `=<handle>` / `=<handle>:` targets); `ChildEnv::Exactly` of the injected environment minus `TMUX` and `TMUX_PANE`; 2 s timeout except attach; answer mapping from the "Answers" table including removing `=<handle>` when create exits 0 with a missing or ≤ 1 pid. Unit tests with a recording runner: every argv row byte for byte, no environment value in any argv, `session 1` vs `session 10` addressing, create-answer and remove-answer tables.
- [X] T013 [P] Create `src/session_host/fake.rs` (`#[cfg(test)]`): `ScriptedHost` implementing `SessionGateway`, with a scripted `Liveness` sequence, scripted create/remove/attach results, and a `Vec<HostCall>` recording every call including the full `CreateRequest`. Declare it in `src/session_host/mod.rs`.
- [X] T014 Create `src/sessions/stop.rs` and declare it in `src/sessions/mod.rs` (S-11, data-model.md "Stop escalation"; fields per data-model.md `Stopping.id`, `Stopping.pid` (> 1), `Stopping.phase` (`Requested` / `Forced`), `Stopping.deadline` (start + grace, or kill time + kill wait), `Stopping.then` (`MarkExited` / `Delete`), `SessionTiming.poll`, `SessionTiming.grace`, `SessionTiming.kill_wait`): `Stopping { id, pid, phase, deadline, then }`, `SessionTiming { poll, grace, kill_wait }` defaulting to 1 s, 5 s, 2 s (defaults per data-model.md `SessionTiming.poll`, `SessionTiming.grace`, `SessionTiming.kill_wait`), and the pure `step(now, liveness_state, stopping) -> Wait | SendKill | Ended | Failed`. Table unit tests for both phases × (ended, deadline passed, otherwise), `Unknown` counted as still running, deadline arithmetic from the injected `PollTimer` time.

### Wiring, loop, and selection

- [X] T015 Launch wiring in `src/launch.rs` and `src/main.rs` (S-05, S-20): `LaunchEnv.agent_env` captured once in `main` from `std::env::vars_os()`; `LaunchDeps.socket_name` (default `"oxherd"`), `signals`, `timer`, `timing`; build `TmuxGateway`, `ToolLookup`, `StdPollTimer`, system `Clock`, and `limit: 10` into `Services` (per data-model.md `Services.limit`: `usize`, 10); remove `NoSessions` and `counts` from `Services` in `src/launch.rs`, `src/session_counts.rs`, `src/ui/mod.rs`, `src/ui/testing.rs`; load `SessionList` from saved state into `App.sessions`. Update `src/ui/testing.rs` to build services with `ScriptedHost`, `RecordingSignals`, a fake timer the test advances, `FixedClock`, `MemorySink` (FakeCounts removed). Existing tests keep passing with zero sessions.
- [X] T016 Selection and visible rows in `src/ui/mod.rs`, `src/ui/render.rs`, `src/ui/keys.rs` (S-16): replace the header index with `Selected::{Project(ProjectId), Session(SessionId)}` (per data-model.md `App.selected`: `Option<Selected>`, was `Option<usize>`); compute visible rows on demand (header, then sessions when unfolded); `offset` indexes visible rows; `↑/k`, `↓/j` move over rows without wrap; `f` on a session row folds its project and selects the header; `r` on a session row does nothing; selection survives insertions and removals. 002 behavior with zero sessions is unchanged (existing tests stay green). Add unit tests over seeded sessions for movement, fold-from-session, and scrolling.
- [X] T017 Timer-driven loop in `src/ui/mod.rs`, `src/main.rs`, `src/ui/testing.rs` (S-12): `EventSource::next(timeout: Option<Duration>) -> io::Result<Option<Event>>` (`None` blocks, `Ok(None)` = timed out; production uses `crossterm::event::poll` then `read`); `App.next_poll`, `App::tick(now, services)`, `App::next_wake(now)` (next poll when any session is Working or stopping, else earliest stop deadline, else `None`); loop order draw → `next` → handle event → `tick` → perform `app.effect` → quit check; scripted test event source that yields events and timeouts. Unit tests: `next_wake` is `None` with no live sessions and no stopping, the next poll time otherwise.
- [X] T018 [P] Update `tests/architecture.rs`: `"tmux"` allowed only under `src/session_host/`; `Command::new` only in `src/process.rs` (unchanged); deletion calls only under `src/store/`; dependency-name list unchanged; `no_network_code_in_src` unchanged.

**Checkpoint**: All four gates pass with zero sessions in the UI; the gateway, state v3, stop machine, and loop exist but no user-visible session behavior yet.

---

## Phase 3: User Story 1 - Start an agent in a project (Priority: P1) 🎯 MVP

**Goal**: `n` opens the form; `Enter` starts the tool in the project directory inside the private host; a `● Working  <name>  Claude Code  project dir` row appears, selected.

**Independent Test**: Seed one project, put a fake `claude` on `PATH`, launch against a throwaway host and temp state dir, send `n` and `Enter`, assert form content, row, saved state, and that the fake agent runs in the project directory with the test's environment.

### Tests for User Story 1 ⚠️ Write first, they must fail

- [X] T019 [P] [US1] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedHost`: limit refusal at `n` and again at confirm with Exited sessions not counted (M-S-LIMIT, no form); no tool at `n` (M-S-NO-TOOL, no form); tool removed at confirm (M-S-START-TOOL, no host call); directory missing (M-S-NO-DIR); liveness `Unknown` at confirm (M-S-START-QUERY); host create error (M-S-START-HOST, form kept with text); failing `MemorySink` → `signals.kill(pid)` then `remove(handle)` and M-S-START-SAVE; kill error → M-S-ROLLBACK; committed-but-unconfirmed save applies and raises the `StateWrite` notice; present handle skipped (S-02); `Esc` → no host call, no save; `n` with no projects does nothing; name errors inline with text intact; every key in every mode and a 1 MiB paste do not crash (FR-033).
- [X] T020 [P] [US1] Snapshot tests (`TestBackend::assert_buffer_lines`) in `src/ui/render.rs` tests: the 110×12 example of contracts/main-screen.md, the 30-column truncation row (tool dropped, name `…`, clipped), header counts for folded and unfolded groups, `no sessions · n New session` only when the project has no session record, the form (plain, with shared-files warning, with inline error lines, disabled isolated line, `> ` focus marker), and the exact key summaries for header / Working / Exited / form (`src/ui/keys.rs` exact-string tests, FR-030).
- [X] T021 [P] [US1] Create `tests/sessions.rs` with the in-process US1 cases against a real throwaway host (`HostGuard`, fake agents from T003): `form_opens_with_tool_proposed_name_and_disabled_switch`; `confirm_starts_the_agent_in_the_project_dir_and_selects_the_row` (fake agent writes `pwd`); `fix_login_collides_with_Fix_Login`; `agent_gets_the_sentinel_and_no_argv_or_file_holds_it` (recording runner scans every argv; scan every file under the state dir) and `stale_global_is_not_inherited`; `session_1_and_session_10_are_independent`; `a_present_handle_is_skipped_and_left_running`; `private_host_has_only_the_detach_binding` (`HOME` with a `.tmux.conf` binding `C-a`; `list-keys` on the test socket); `an_agent_that_exits_at_once_becomes_exited` (real timer, ≤ 2 s). That case is `#[ignore]`d until T035 adds the poll to `App::tick` (remove the `#[ignore]` there); `an_agent_that_exits_at_once_ends_in_the_host_listing` covers the host side now.

### Implementation for User Story 1

- [X] T022 [P] [US1] Create `src/ui/form.rs` (declare in `src/ui/mod.rs`): `SessionForm` per data-model.md "Session form" (cite data-model.md `Session form.project`, `Session form.tools`, `Session form.tool`, `Session form.name`, `Session form.focus`, `Session form.shared_warning`, `Session form.errors`): name field reuses `TextInput` from `src/ui/input.rs` (`q` is text); `Tab`/`BackTab` toggle focus; `←`/`→` on Tool cycle tools; the isolated line is never focused; constructor takes the proposal from `propose_name`.
- [X] T023 [US1] Add `Mode::NewSession(SessionForm)` (per data-model.md `App.mode`) and key handling in `src/ui/mod.rs` and `src/ui/keys.rs`: `n` on a header or a session row runs the refusal checks (tool lookup via `ToolLookup`, live count against `limit`, per data-model.md `Services.limit` = 10) then opens the form with `shared_warning = has_live_in(project)`; form key table of contracts/main-screen.md; `Esc` and `Ctrl+C` write nothing; `n` summary strings (FR-030).
- [X] T024 [US1] Implement confirm in `src/ui/mod.rs` following S-03 exactly: validate name → re-check limit → re-lookup tool → project dir via `DirProbe::metadata_is_dir` → `host.liveness()` and choose the id with `first_free_id` → `host.create` with a `CreateRequest` (hint from `config::hint_text`, terminal size, env names from `LaunchEnv.agent_env`) → one save with the new `Session` (status Working, `created_at` from the injected `Clock`, handle `Handle::of(id)`), `next_session_id = id + 1`, project unfolded → select the new row; uncommitted save → `signals.kill(pid)` then `host.remove`, inline M-S-START-SAVE or M-S-ROLLBACK. Cite data-model.md `Session.created_at`, `Session.handle`, `Session.status`, `Session.isolated`. All inline failure texts exactly as in "Messages".
- [X] T025 [US1] Render in `src/ui/render.rs`: session rows (`●`/`○`, label, name, tool, `project dir`, indent, selected marker; drop tool → truncate name with `…` → clip, by display width), header counts from `App.sessions` for folded and unfolded groups, the form block with warning and inline errors, and the terminal cursor in the name text. Make T020 pass.
- [X] T026 [US1] Make T019 and T021 pass; run the four gates.

**Checkpoint**: User Story 1 works on its own: create an agent, see its row, saved state holds it, failures leave nothing behind.

---

## Phase 4: User Story 2 - Step into an agent and back out (Priority: P1)

**Goal**: `Enter` on a Working row gives the whole terminal to the agent; `Ctrl+]` returns to the list with the same row selected; the agent keeps running.

**Independent Test**: Fake agent that records stdin bytes; drive attach in a throwaway tmux pane, send text, `C-c`, `C-]`; assert every byte but the detach key arrived, the list is back with the same row selected, and the agent is alive.

### Tests for User Story 2 ⚠️ Write first, they must fail

- [X] T027 [P] [US2] Unit tests in the `src/ui/mod.rs` tests module and `src/ui/terminal.rs` tests: `Enter` on Working sets `Effect::Attach`; `Enter` on Exited → M-S-EXITED and no `attach` call; `Enter` on a header does nothing; `after_attach` with `Ended` → Exited, one write, M-S-ENDED; still running → no notice, same row selected; `Unknown` → M-S-HOST-QUERY and status unchanged; recording `TerminalControl` call order for `suspend()` (paste off → leave alternate screen → show cursor, raw mode kept) and `resume()` (enter alternate screen → hide cursor → paste on) and a restore after suspend that skips undone steps.
- [X] T028 [P] [US2] Add attach cases to `tests/tui_e2e.rs` (binary in a throwaway pane, per-test `TMUX_TMPDIR`, kill the server on drop): `attach_sends_every_key_but_detach_and_returns` (fake agent `stty raw; cat > out`; `send-keys` text, `C-c`, `C-]`; attach ≤ 500 ms and detach ≤ 500 ms, SC-003); `resize_while_attached_reaches_the_agent` (`resize-window`; list re-laid out after detach); `agent_ending_while_attached_returns_with_notice`; hint line `Ctrl+] Detach  session-1 · api` visible, plus a project name containing `#` and one ending in `;` shown literally; `attach_works_with_TMUX_set` (binary started with `TMUX=/dev/null/dummy,1,0`).

### Implementation for User Story 2

- [X] T029 [P] [US2] `TerminalSession::suspend()` and `resume()` in `src/ui/terminal.rs` per contracts/main-screen.md "Event loop and terminal lifecycle" (S-13): raw mode stays on throughout; restore-after-suspend skips steps already undone.
- [X] T030 [US2] Add `Effect::Attach(SessionId)`, `App.effect` (per data-model.md `App.effect`: `Option<Effect>`, `Effect::Attach(SessionId)` taken by the run loop), the `Enter` binding, and `App::after_attach(id, liveness)` in `src/ui/mod.rs` and `src/ui/keys.rs`; Attach summary string for a Working row (FR-030); M-S-EXITED notice for an Exited row.
- [X] T031 [US2] Perform the effect in the run loop in `src/ui/mod.rs` and `src/main.rs`: `suspend` → `host.attach(handle, hint)` (hint from `config::hint_text` with the current project name) → `resume` → `terminal.clear()` → `host.liveness()` → `app.after_attach`. No crossterm read happens between suspend and resume. Make T027 and T028 pass; run the four gates.

**Checkpoint**: User Stories 1 and 2 form the minimum useful loop: create, interact, return.

---

## Phase 5: User Story 3 - Sessions survive closing the manager (Priority: P2)

**Goal**: Quit or kill leaves every agent running; relaunch reconciles live and Exited rows; an agent that ends is shown Exited within 2 s.

**Independent Test**: Create two sessions, quit, end one fake agent by hand, relaunch with the same state and host, assert one live row and one Exited row.

### Tests for User Story 3 ⚠️ Write first, they must fail

- [X] T032 [P] [US3] Unit tests in the `src/ui/mod.rs` tests module and `src/launch.rs` tests: reconciliation marks absent or dead handles Exited with one write, none when nothing changed, `NoServer` → every Working becomes Exited, `Unknown` keeps statuses and raises one M-S-HOST-QUERY (a second failure replaces it, a later success does not remove it), failed write keeps statuses in memory with M-S-SAVE-STATUS, Exited never returns to Working, lines for unrecorded handles ignored (FR-029); `tick` polls only when due on the fake timer, several status changes in one poll → one write; notices go on the next non-Quit key; quit with sessions asks nothing and sends nothing.
- [X] T033 [P] [US3] Add cases to `tests/sessions.rs`: `ended_agent_shows_exited_within_two_seconds`; `relaunch_shows_live_and_exited` via `run_launch` (live row attachable, ended row Exited); `unrecorded_running_agent_is_not_listed_or_touched`. Add `quit_and_kill_leave_agents_running` to `tests/tui_e2e.rs` (`q`, then relaunch; `kill -9` of the binary; both leave agents alive). Add `v2` state-file launch (no damaged notice, bytes unchanged) to `tests/projects.rs`, and update `tests/projects.rs` to seed session records instead of `FakeCounts`.

### Implementation for User Story 3

- [X] T034 [US3] Launch step 5b in `src/launch.rs` (S-18): after step 5a, one `host.liveness()`; every Working record with an absent or dead handle becomes Exited; at most one write; a failed write or an `Unknown` answer becomes a notice (M-S-SAVE-STATUS, M-S-HOST-QUERY) and never a launch failure. Cite data-model.md `Session.status`.
- [X] T035 [US3] Implement polling in `App::tick` in `src/ui/mod.rs`: when `now >= next_poll` and any session is Working or stopping, call `host.liveness()` once, apply all ended sessions in one `with_status` and one save, set `next_poll = now + timing.poll`; `Unknown` → single `HostQuery` notice; M-S-SAVE-STATUS on failed save. No notice when an agent ends while the user is in the list. Add the `HostQuery` and `Session` notice kinds, their order (`DamagedState`, `StateWrite`, `HostQuery`, `Session`, `Project`, `MissingTools`), and dismissal on the next non-Quit key in `src/ui/mod.rs` and `src/ui/render.rs`.
- [X] T036 [US3] Make T032 and T033 pass; run the four gates.

**Checkpoint**: Sessions outlive the manager; statuses are always read back from tmux.

---

## Phase 6: User Story 4 - Stop a running agent (Priority: P2)

**Goal**: `S` asks for confirmation; `y` hangs up the agent's process group, kills it after 5 s, reports failure 2 s later; the list stays responsive.

**Independent Test**: One fake agent that ends on hang-up and one that ignores it; drive Stop with the fake timer; assert the first ends at once, the second is killed after the grace period, both rows become Exited, and the project directory is unchanged.

### Tests for User Story 4 ⚠️ Write first, they must fail

- [X] T037 [P] [US4] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedHost`, `RecordingSignals`, fake timer: only `y` confirms, every other key (`n`, `Y`, `Enter`, `Esc`, …) cancels with nothing changed, paste/mouse/resize keep the confirmation; Stop on an Exited row → M-S-EXITED; `Alive(pid)` → hang-up and `stopping…`; kill after 5 s; M-S-KILL-FAILED 2 s after the kill with the session still Working; `ESRCH` treated as ended on the next listing; `Unknown` → M-S-HOST-QUERY and no signal; Attach, Stop, Delete on a stopping row → M-S-STOPPING and no change; several sessions stopping at once; selection keys work while stopping; quit during a stop drops the map and writes nothing; pid ≤ 1 never signaled.
- [X] T038 [P] [US4] Add to `tests/sessions.rs`: `stop_escalates_for_an_agent_ignoring_hangup` (short injected `SessionTiming`), `stop_ends_a_cooperating_agent`, and project-directory `snapshot_dir` equality before and after Stop (SC-007).

### Implementation for User Story 4

- [X] T039 [US4] Add `Mode::ConfirmStop(SessionId)` (per data-model.md `App.mode`), `App.stopping: BTreeMap<SessionId, Stopping>`, the `S` binding (Shift or plain `S`), and the Stop confirmation text and summary (`y Stop  any other key Cancel`, M-S-CONFIRM-STOP) in `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/render.rs`; render the `  stopping…` marker on stopping rows and the Working summary for them.
- [X] T040 [US4] Implement the stop effect in `src/ui/mod.rs`: on `y`, `host.liveness()` → `Ended` mark Exited (one write, M-S-EXITED) / `Alive(pid)` → `signals.hangup(pid)` and insert `Stopping { phase: Requested, deadline: now + grace }` / `Unknown` → M-S-HOST-QUERY; drive `sessions::stop::step` from `tick`: `SendKill` → `signals.kill(pid)` with deadline `now + kill_wait`, `Ended` → mark Exited and write, `Failed` → drop the entry and raise M-S-KILL-FAILED with the OS text when present. Make T037 and T038 pass; run the four gates.

**Checkpoint**: Stop works end to end and no file in the project directory changes.

---

## Phase 7: User Story 5 - Delete a session (Priority: P3)

**Goal**: `X` on a session asks for confirmation; `y` stops the agent when it still runs, removes the record, and leaves files untouched; the last session of a project can then be removed with the project.

**Independent Test**: Seed a project directory with checksummed files, create a session, delete it while running and again while Exited; assert the row disappears, the record is gone after restart, the agent is gone, and the checksums are unchanged.

### Tests for User Story 5 ⚠️ Write first, they must fail

- [X] T041 [P] [US5] Unit tests in the `src/ui/mod.rs` tests module: confirmation texts (M-S-CONFIRM-DELETE and -RUNNING) and `y Delete  any other key Cancel` summary; only `y` confirms; Delete of Exited with the handle absent → record removed without any signal; Exited with a leftover present and Alive → stop path then `host.remove`; running → stop path then removal; selection moves to the next visible row, else the previous; kill failure → record kept and M-S-KILL-FAILED; save failure → record kept and M-S-SAVE-DELETE with `StateWrite` kind; `Unknown` → M-S-HOST-QUERY and record kept; `X` on a header keeps its 002 Remove meaning; Remove project refused with the session count while any session (Exited included) exists, accepted after the last delete.
- [X] T042 [P] [US5] Add `delete_running_and_exited` to `tests/sessions.rs`: `snapshot_dir` before and after (SC-007, FR-024), the host no longer lists the handle, the record is absent after relaunch, counters never reuse the deleted id.

### Implementation for User Story 5

- [X] T043 [US5] Add `Mode::ConfirmDelete(SessionId)` (per data-model.md `App.mode`), the `X` binding on session rows, confirmation texts, and summary in `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/render.rs`.
- [X] T044 [US5] Implement the delete effect in `src/ui/mod.rs` per contracts/main-screen.md "Confirm effects" and state-store "Writes": reuse the stop machine with `then = Delete`; on `Ended` run `host.remove(handle)` when the listing still shows it, remove the record with `SessionList::without`, write once, select the next visible row else the previous; failures keep the record with the notices of T041. Make T041 and T042 pass; run the four gates.

**Checkpoint**: The full lifecycle works: create, attach, detach, stop, delete.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Budgets, residue, and the documented smoke run.

- [X] T045 [P] Update `tests/budgets.rs` (S-23): `ten_sessions_launch_is_interactive_within_one_second` (real throwaway host, time `run_launch` plus first draw), `ten_sessions_key_feedback_within_100ms` (in-process `handle_event` plus draw), `ten_sessions_idle_cpu_under_two_percent` (5 s poll loop, process CPU time from `/proc/self/stat` on Linux; skip with a printed reason elsewhere).
- [X] T046 [P] Add a no-residue check to `tests/common/mod.rs` and `tests/sessions.rs`: after `HostGuard` drops, the socket is gone and every process group the guard recorded is gone (`rustix::process::test_kill_process_group(pid)` returns `ESRCH`, polled with `wait_until`). The check is scoped to that test's own recorded pids; it never scans host-wide processes (no `pgrep` in tests), so fake agents of tests running in parallel threads and other host processes cannot change the result.
- [X] T047 [P] Add the scripted smoke run of quickstart §3 as a test in `tests/tui_e2e.rs` (project add, `n`, `Enter`, expect the `● Working  session-1` row) if not already covered by T028.
- [X] T048 Run the four gates and fix findings: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; then `pgrep -f 'oxherd-fake-agent'; test $? -eq 1`. Confirm there is no `unsafe`, `unwrap`, `expect`, or `panic` in library code.
- [X] T049 Walk the requirement map in quickstart.md §2 and confirm each row names an existing test by that name; rename or add tests until it does (FR-001 … FR-035, SC-001 … SC-010; SC-011 is the CI matrix).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies. T002 precedes any task touching `src/session_host/`.
- **Foundational (Phase 2)**: depends on Phase 1; blocks all stories.
  - T005 → T006 → T008 → T009 (state needs the domain types and name rules).
  - T007, T010, T011 → T012 (gateway needs process primitives, host types, config); T013 after T012's trait.
  - T005, T012, T013, T004, T007 → T015 (wiring); T015 → T016 → T017.
  - T014 depends on T005; T018 is independent after T002.
- **User Stories (Phase 3+)**: all depend on Phase 2. Priority order P1 (US1, US2) → P2 (US3, US4) → P3 (US5).
- **Polish (Phase 8)**: after all desired stories.

### User Story Dependencies

- **US1 (P1)**: starts after Phase 2. No dependency on other stories.
- **US2 (P1)**: starts after Phase 2; needs a session to attach to, which tests create through US1's create path (T024).
- **US3 (P2)**: after Phase 2; its poll (T035) is also what US4 and US5 use to see an agent end.
- **US4 (P2)**: after Phase 2 and T035 (the poll).
- **US5 (P3)**: after US4's stop machine (T040), which Delete reuses.

### Within Each User Story

- Tests first and failing, then implementation, then the gates.
- Domain and pure modules before `App` wiring, `App` wiring before rendering.
- Tasks that edit `src/ui/mod.rs` (T016, T017, T023, T024, T030, T031, T035, T040, T044) are sequential.

### Parallel Opportunities

- Phase 1: T003 with T001/T002.
- Phase 2: T004, T007, T011 in parallel; T009 and T018 after their dependencies, alongside other tasks.
- Each story's test tasks (e.g. T019, T020, T021) in parallel, since they touch different files or different test modules.
- T022 (`form.rs`) and T029 (`terminal.rs`) are new-file or isolated-file tasks and can run while another story's tests are written.

---

## Parallel Example: User Story 1

```text
# Write the failing tests together:
Task: "Unit tests for confirm, refusals, and rollback in src/ui/mod.rs tests module (T019)"
Task: "Snapshot tests for rows, counts, form, key summaries in src/ui/render.rs (T020)"
Task: "In-process tests against a real throwaway host in tests/sessions.rs (T021)"

# Then, in parallel with the App wiring:
Task: "Create SessionForm in src/ui/form.rs (T022)"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: Setup. 2. Phase 2: Foundational (blocks everything). 3. Phase 3: User Story 1.
4. **Stop and validate**: run the US1 tests and the four gates; a developer can start an agent and see it listed (SC-001).

Note: US1 alone leaves agents that cannot be re-entered; the first genuinely useful increment is US1 + US2.

### Incremental Delivery

1. Setup + Foundational → foundation ready (no visible change).
2. US1 → create and list. 3. US2 → attach and detach (minimum useful loop). 4. US3 → survive quit, detect exit. 5. US4 → stop. 6. US5 → delete. 7. Polish → budgets, residue, requirement map.
Each story adds value without breaking the previous ones.

### Notes

- Never place an environment value in argv or in a file; names only (S-05, FR-008).
- Every tmux target is exact (`=<handle>` / `=<handle>:`); never signal a pid ≤ 1 (S-07, S-10).
- Out of autonomous scope (plan.md): macOS CI observation, subjective review of attached appearance, real Claude Code behavior, other outer terminals, multi-day memory. None of these appears as a task.
- Commit after each task or logical group.
