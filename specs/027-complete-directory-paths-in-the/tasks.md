---
description: "Task list for feature 027: complete directory paths in the Add project input"
---

# Tasks: Complete Directory Paths In The Add Project Input

**Input**: Design documents from `specs/027-complete-directory-paths-in-the/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: Included. Constitution II requires test-first; each story writes its tests first and sees them fail. All tests are deterministic: `HeldReader`, `ScriptedProbe`, `FakeTimer`, in-memory backend snapshots. No sleeps.

**Organization**: By user story. Single Rust crate: `src/`, `tests/` at repo root.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- Data-model citations use `data-model.md` `Entity.field`

## Phase 1: Setup

- [X] T001 Run the baseline gates (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`) from the repo root and record that they are green before any change
- [X] T002 Declare the new modules `pub mod complete;` and `pub mod reader;` in src/projects/mod.rs and create empty src/projects/complete.rs and src/projects/reader.rs (module doc comment only) so later tasks compile

---

## Phase 2: Foundational (blocks all stories)

**Purpose**: probe listing call, off-path reader, shared path expansion, UI state skeleton.

- [X] T003 [P] Write tests in src/projects/probe.rs for `StdDirProbe::read_entries` on a `tempfile::tempdir()` holding file `f`, dir `d`, link `l -> d`, broken link `b -> nowhere`: `is_dir` is `b:false, d:true, f:false, l:true`; with `limit = 2`, `entries.len() == 2` and `more == true` (contracts/dir-probe.md §1; spec C-13); a missing dir returns `Err`
- [X] T004 Add `RawEntry`, `DirListing` and `DirProbe::read_entries(&self, dir, limit) -> io::Result<DirListing>` to src/projects/probe.rs; implement for `StdDirProbe` per research.md R1 (`file_type()`, `fs::metadata` only for links, `Err` items count toward the limit and are dropped); honour `data-model.md` `RawEntry.name`, `data-model.md` `RawEntry.is_dir`, `data-model.md` `DirListing.entries` and `data-model.md` `DirListing.more`; derive `Debug, Clone, Default, PartialEq, Eq` on `DirListing`
- [X] T005 Extend the fakes and forwarders in src/projects/probe.rs: `ScriptedProbe.read_entries: Result<DirListing, Fault>` (default `Ok` empty) and `listed: RefCell<Vec<PathBuf>>`; `PathProbe` answers `Unsupported`; the `Arc<T>` and test `Rc<T>` forwarders forward the call
- [X] T006 [P] Extract `expand_path(text, ctx) -> Result<PathBuf, PathError>` from `interpret_path` in src/projects/path.rs (leading spaces ignored, `~` and `~/…` from home, relative from launch dir, same `HomeUnavailable` and `LaunchDirUnavailable` errors); make `interpret_path` call it; existing path tests must stay green unchanged; add a test for an empty text resolving to the launch directory
- [X] T007 [P] Write tests in src/projects/reader.rs: `ThreadDirReader` on a real temp dir (outcome taken with a test-only `wait_outcome` using `Receiver::recv_timeout`, 10 s ceiling; `busy()` true until `poll` returns it); `HeldReader` records requests, holds until `answer`, `set_immediate` answers at once (contracts/dir-probe.md §2)
- [X] T008 Implement in src/projects/reader.rs: constants `READ_LIMIT = 5_000`, `COMPLETION_TIMEOUT = 2 s`, `READ_POLL = 25 ms`; `ReadRequest`, `ReadAnswer`, `ReadOutcome` (`data-model.md` `ReadRequest.id`, `data-model.md` `ReadRequest.dir`, `data-model.md` `ReadRequest.limit`, `data-model.md` `ReadAnswer.canonical`, `data-model.md` `ReadOutcome.id`, `data-model.md` `ReadOutcome.result`); trait `DirReader` (`start`/`poll`/`busy`); `ThreadDirReader::new(Arc<dyn DirProbe + Send + Sync>)` with one thread per read that canonicalizes then calls `read_entries` and ignores a failed send; `#[cfg(test)] HeldReader` and `HeldHandle` (`requests`, `answer`, `set_immediate`)
- [X] T009 Wire the reader: add `reader: fn() -> Box<dyn DirReader>` to `LaunchDeps` and `Services.reader: Box<dyn DirReader>` in src/launch.rs (production value builds `ThreadDirReader::new(Arc::new(StdDirProbe))`); update every `LaunchDeps`/`Services` construction site, and give `services_over`, `services_full`, `services_with` in src/ui/testing.rs a default immediate `HeldReader` plus a variant that returns the `HeldHandle`
- [X] T010 Add the UI state skeleton in src/ui/mod.rs: `Completion { Idle, Pending { id, dir, dir_part, segment, deadline }, Listing(CompletionList) }`, `CompletionList { dir_part, candidates, selected, partial }`, `Prompt.completion` (always `Idle` for `PromptKind::Rename`, `data-model.md` `Prompt.completion`), and `App.completion_seq`, `App.timed_out_dir`, `App.drawn_candidates` (`data-model.md` `App.completion_seq`, `data-model.md` `App.timed_out_dir`, `data-model.md` `App.drawn_candidates`); all plain values so `App` keeps `Clone, PartialEq, Eq, Default`; update every `Prompt` construction; no behavior change yet

**Checkpoint**: `cargo test --all-targets` green; nothing user-visible changed.

---

## Phase 3: User Story 1 - Complete a path with Tab (Priority: P1) 🎯 MVP

**Goal**: Tab completes the last segment: one match gives `name/`, several give the common prefix plus a list under the input, none leaves the text and shows a message.

**Independent Test**: with a scripted listing, type `~/co`, Tab, assert `~/code/`; repeat with two matches, none, and files in the listing; Enter parity with typed text.

### Tests for User Story 1 (write first, must fail)

- [X] T011 [P] [US1] Table tests in src/projects/complete.rs for `plan_tab` and `split` using the table in contracts/completion.md §1 (`~/co`, `~`, `  ~`, `..` → `Append`; `../`, `src/`, empty, `~bob/` → `Read`; home `None`, launch `None`, control character → `Refuse`; control character wins over `..`, plan P-A7)
- [X] T012 [US1] Table tests in src/projects/complete.rs for `candidates`, `common_prefix`, `outcome` and the message builders: files, hidden (offered only for a `.` segment), case-sensitive match (`Code` vs `code`, C-10), order `B`,`a`,`b` (C-4), prefix `hé` (C-4), non-UTF-8 name built with `OsStringExt::from_vec`, control-character name, name with a space kept (FR-013), and the exact C-11 strings for no match with and without a segment
- [X] T013 [P] [US1] App tests in src/ui/mod.rs (immediate `HeldReader`): US1-1 (`~/co` → `~/code/`, text keeps `~`, cursor at end, errors empty), US1-2 (`~/code-` and 2 candidates listed), US1-3 (text unchanged plus no-match line), US1-4 (request dir `/work/src`, text unchanged), US1-5 (`notes` → `notes/`), C-7 (cursor at column 0 then Tab), C-8 (`..` → `../` with zero requests), US1-6/SC-005 (completed then Enter equals typed then Enter: same `ProjectList`, errors, notices), C-5 (Shift+Tab, Up, Down with no list change nothing), C-15 (action bound to Tab does not run in the Add input), FR-016 (Rename input: Tab, Up, Down unchanged)
- [X] T014 [P] [US1] Snapshot test in src/ui/render.rs at 80×24 with 3 candidates: rows sit between the input row and the key summary (C-1); Mono depth shows `> code-b/` and `  code-a/` (C-2)

### Implementation for User Story 1

- [X] T015 [US1] Implement in src/projects/complete.rs: `TabPlan { Append, Refuse(PathError), Read { dir, dir_part, segment } }`, `plan_tab` and `split` (uses `expand_path` from T006), `Candidate { name, added }` (`data-model.md` `Candidate.name`, `data-model.md` `Candidate.added`), `candidates` (filter and sort; `Candidate.name` is valid UTF-8 without control characters), `common_prefix` on chars, `TabResult { NoMatch, Single, Several }` via `outcome`, and the C-11 builders for no match, read failed, timeout, partial list and reading (contracts/completion.md §1–§5); `added` is `false` for now
- [X] T016 [US1] In src/ui/mod.rs `handle_input_key`: for `PromptKind::AddPath` only, match Tab, BackTab, Up, Down as literal key codes before any binding lookup (C-15); Tab with `Idle` runs `plan_tab`: `Append` appends `/`; `Refuse` writes `PathError::lines` into `errors`; `Read` allocates an id from `completion_seq`, sets `Pending`, writes `Reading <dir>…`, calls `services.reader.start(ReadRequest { id, dir, limit: READ_LIMIT })`, where `dir` is the resolved absolute directory from `TabPlan::Read` (`data-model.md` `ReadRequest.dir`), and polls once (plan P-A4). Shift+Tab, Up and Down with no list do nothing (C-5)
- [X] T017 [US1] In src/ui/mod.rs add `apply_outcome`: a matching `id` (`data-model.md` `ReadOutcome.id`) with `Err(os)` shows the read-failed lines; `NoMatch` shows the no-match line; `Single` sets text to `dir_part + name + "/"` and clears messages; `Several` sets text to `dir_part + prefix`, builds `CompletionList` (`data-model.md` `CompletionList.candidates` holds at least 2 sorted entries, `data-model.md` `CompletionList.selected` is `None`) and clears messages; the cursor goes to the end of the text after every completion (C-7); an outcome with a stale id is dropped
- [X] T018 [US1] In src/ui/mod.rs end the list on a typed character, Backspace, paste (`Event::Paste` in `handle_event`), Left and Right (C-6, FR-008): apply the existing edit, then set `completion` to `Idle` and forget the pending id; Enter and Esc also drop any pending read; edits do not clear messages
- [X] T019 [US1] In src/ui/mod.rs update the existing test `keys_that_do_nothing_in_the_input_leave_it_as_it_was`: remove Tab from its key set (Tab now acts), keep Up, Down, Home, End, Delete, F1 inert
- [X] T020 [US1] In src/ui/render.rs reserve a candidates area between the input row and the key summary (layout `[list, notices, input, candidates, summary]`; contracts/add-input-ui.md §2) with `free = height − 1 − notices − error lines − 1` and `R = min(8, free)`; draw one row per candidate (`> name/` selected, `  name/` otherwise, selection style on the selected row) for the `n ≤ R` case; the project list area shrinks

**Checkpoint**: US1 works alone; `cargo test --lib projects::complete` and `cargo test --lib ui::` green.

---

## Phase 4: User Story 2 - Take one candidate from the list (Priority: P2)

**Goal**: Tab/Down and Shift+Tab/Up move the selection, wrap, and write the selected name into the text; Enter and Esc keep their meaning; footer and help describe the keys.

**Independent Test**: with 3 scripted matches, press Tab, Tab, Shift+Tab, Down, Up and assert the selection and text after each key; Enter adds the selected path.

### Tests for User Story 2

- [X] T021 [P] [US2] App tests in src/ui/mod.rs: US2-1 (first Tab on a fresh list selects index 0, text `~/code-a/`; next Tab selects `code-b`), P-A8 (first Shift+Tab/Up selects the last), US2-2, US2-3 (wrap both ways), US2-4 (typing clears the selection), US2-5 (Esc closes, project list unchanged), US2-6 and C-6 (select `code-a`, press Right, Tab → request dir `<home>/code-a`), Enter after a selection adds the selected path, and after a `Single` completion the next Tab builds a new list from a new read (FR-008)
- [X] T022 [US2] Text-equality tests in src/ui/keys.rs for the three summaries (Add no list `Enter Confirm  Tab Complete  Esc Cancel`; Add with list `Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel`; Rename unchanged) and in src/ui/help_screen.rs for the new note text and its place after `MACOS_NOTE` (C-14); extend the `CONTRACT_LINES` fixture

### Implementation for User Story 2

- [X] T023 [US2] In src/ui/mod.rs implement selection moves for `Listing`: Tab/Down next, Shift+Tab/Up previous, wrapping, writing `dir_part + name + "/"` into the text with the cursor at the end (`data-model.md` `CompletionList.selected`); with `Pending` all four keys do nothing; moving the selection does not end the list
- [X] T024 [P] [US2] In src/ui/keys.rs split the Add-input summary from Rename's `SummaryState::Input` with a `listing: bool` flag giving the exact C-14 strings; in src/ui/render.rs choose the state from the prompt kind and `Completion::Listing`
- [X] T025 [P] [US2] In src/ui/help_screen.rs add `pub const COMPLETION_NOTE: &str` with the exact C-14 text, appended by `help_lines` after a blank line following `MACOS_NOTE`

**Checkpoint**: US1 and US2 both work; selection never needs the mouse.

---

## Phase 5: User Story 3 - Stay usable when the disk fails or the terminal is small (Priority: P3)

**Goal**: read failure, timeout, partial lists, `· added` marker, overflow and narrow layouts, mouse selection.

**Independent Test**: a failing or held listing keeps the input open and answering; snapshots at several sizes never overflow.

### Tests for User Story 3

- [X] T026 [P] [US3] App tests in src/ui/mod.rs with `HeldReader` and `FakeTimer`: US3-1/SC-004 (`Err("Permission denied (os error 13)")` → read-failed lines, input open, next char inserted), US3-2/SC-006/C-12 (hold; advance 1.9 s and keys answered; advance to 2 s and `tick` → timeout line with no key press; later `answer` changes nothing; Tab while busy starts no request and repeats the timeout line), `next_wake` has no completion term when nothing is pending, a late outcome after an edit, Enter or Esc is dropped, FR-011 (`more: true` shows the partial-list line, also with `Several` and `Single`), US3-3/C-9 (registered `/home/dev/Code`, canonical `/home/dev`, candidate `code` → `added`, still selectable, Enter gives today's duplicate notice; `canonical: None` marks nothing)
- [X] T027 [P] [US3] Pure tests in src/ui/render.rs for `candidate_window(n, selected, R)` (all fit; `R ≥ 2` window holding the selected plus `+N more`; `R = 1` gives `N candidates`; `R = 0` gives no rows; window stable while the selection stays inside) and snapshot tests with 12 candidates at 80×24, 30×6, 30×3, 30×2 (label `Add project path (12): ` when `R = 0`; message lines before candidate rows), a long name cut with `…` and never wrapped (US3-5..7, C-3, SC-007); sizes below 30×6 keep the input layout (C-1)
- [X] T028 [US3] Mouse tests in src/ui/mod.rs: mouse on, left press on the second candidate row selects it and the input stays open; double press never confirms; press on `+N more`, `N candidates`, the wheel and other rows do nothing; mouse off, the same press does nothing (C-16)
- [X] T037 [US3] Budget test in tests/budgets.rs `tab_over_5000_directories_stays_within_100_milliseconds_per_event` (SC-006, FR-012): make `big/` under `env.home()` with 5,000 subdirectories (`d0000`..`d4999`) and use `launch_in_process(&env, &env.home())`, so the production `ThreadDirReader` from `LaunchDeps::default()` runs; press `a`, type `big/`, press Tab, timing each event as `handle_event` plus `render_lines` at 110×8 like `slowest_event`; then `tick` and render in a loop, sleeping `READ_POLL` between passes with a 10 s ceiling, until `Completion::Listing` is shown, timing each pass; pass the Tab press and the slowest pass to `assert_key_budget`. Needs T029

### Implementation for User Story 3

- [X] T029 [US3] In src/ui/mod.rs add the deadline: set `Pending.deadline = timer.now() + COMPLETION_TIMEOUT` (`data-model.md` `Completion::Pending.deadline`), add `next_completion_wake(now)` as a third term of `next_wake` (`min(deadline − now, READ_POLL)` while pending, `None` otherwise), and make `App::tick` poll the reader while `reader.busy()`, apply a matching outcome before the deadline, otherwise show the timeout message at `now ≥ deadline`, set `timed_out_dir` (`data-model.md` `App.timed_out_dir`) and drop the pending id; a late or stale outcome is drained and dropped; Tab with `reader.busy()` and `timed_out_dir` set repeats the timeout message and starts no read; clear `timed_out_dir` when a read completes
- [X] T030 [US3] In src/ui/mod.rs show the partial-list message when `DirListing.more` is true (`data-model.md` `DirListing.more`, `data-model.md` `CompletionList.partial`) instead of clearing the messages; in src/projects/complete.rs fill `Candidate.added` from `PathKey::of(canonical.join(name))` against a `PathKey` set of the project list (`data-model.md` `ReadAnswer.canonical` of `None` marks nothing; contracts/completion.md §4) and add a registered-key set helper in src/projects/mod.rs
- [X] T031 [US3] In src/ui/render.rs implement `candidate_window` and the overflow rules of C-3 (`+N more`, `N candidates`, label `Add project path (N): ` at `R = 0`), append ` · added` to marked rows, cut names with the existing `truncate_name` so the suffix stays, and record the drawn rows in `App.drawn_candidates` every frame
- [X] T032 [US3] In src/ui/mouse.rs add hit geometry for candidate rows (reuse the `DrawnList` hit style) and in `App::handle_mouse` in src/ui/mod.rs add the one exception for `Mode::Input` with an `AddPath` prompt in `Listing`, after the `mouse_enabled` check: a left press on a drawn candidate row selects it through the same code path as the keys; `self.click` stays `None`

**Checkpoint**: all three stories independent and complete.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T033 [P] Run the focused suites from quickstart.md §2 (`projects::probe`, `projects::complete`, `projects::reader`, `ui::`) and check every row of the quickstart.md §3 scenario map has a passing test; add any missing one
- [X] T034 [P] Confirm `tests/architecture.rs` is green and unchanged (no new crate, no `cfg(target_os)` outside src/platform.rs, no process spawn outside src/process.rs, no deletion outside the allowed modules); confirm no `unwrap`, `expect`, `panic` or `unsafe` in the new library code
- [X] T035 Run the final gates in order: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; fix any failure
- [X] T036 Update user-facing docs only if one already lists the Add project keys (grep README.md and docs/ for `Enter Confirm`); otherwise record in the final report that none exist

---

## Dependencies & Execution Order

### Phase Dependencies

- Phase 1 → Phase 2 → user stories → Polish.
- Phase 2: T003→T004→T005 (same file); T006 and T007→T008 run in parallel with them; T009 needs T008; T010 needs T009.
- US1 needs Phase 2. US2 needs US1 (the list is built there). US3 needs US1; it does not need US2, except T031 shares src/ui/render.rs with T024 (do T024 first if both are in flight). T037 needs T029 (`tick` polls the reader); it runs before T035.
- Within a story: tests first, then implementation; tasks that touch the same file run in ID order.

### Parallel Opportunities

- Phase 2: T003, T006, T007 together (probe.rs, path.rs, reader.rs).
- US1 tests: T011 (complete.rs), T013 (ui/mod.rs), T014 (render.rs) together; T012 follows T011 (same file).
- US2: T021 (ui/mod.rs) with T022 (keys.rs, help_screen.rs); then T024 (keys.rs, render.rs) and T025 (help_screen.rs) together.
- US3 tests: T026 (ui/mod.rs) and T027 (render.rs) together; T028 follows T026 (same file).

---

## Implementation Strategy

- **MVP = Phase 1 + 2 + US1** (T001–T020): Tab completes and lists. Stop and validate with the US1 tests.
- Then US2 (selection, footer, help), then US3 (resilience, marker, small terminals, mouse), then Polish.
- Commit at each phase checkpoint.

## Notes

- [P] tasks = different files, no dependency on an incomplete task.
- [Story] label maps a task to its user story for traceability.
- Verify tests fail before implementing.
- Plan assumptions P-A1 to P-A8 (plan.md) bind the implementation; spec clarifications C-1 to C-16 give the exact strings and layout.
