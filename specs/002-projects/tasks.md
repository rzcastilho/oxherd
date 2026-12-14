---

description: "Task list for Register and Organize Projects"
---

# Tasks: Register and Organize Projects

**Input**: Design documents from `/specs/002-projects/`

**Prerequisites**: plan.md, spec.md, research.md (P-01 … P-20), data-model.md, contracts/ (state-store, add-project-path, main-screen, session-count-provider), quickstart.md

**Tests**: REQUIRED. Constitution II (test-first) and FR-024 make every behavior verifiable by automated checks. Within each story, test tasks come first and MUST fail before the implementation tasks that satisfy them (a test file that does not compile yet counts as failing). Expected screens, JSON, and messages are written from `contracts/`, never copied from program output. Unit tests live in the module they test (`#[cfg(test)]`), written first inside the same task.

**Organization**: Tasks are grouped by user story. Paths are relative to the repository root. `data-model.md` is the canonical source for field rules; tasks cite it as `data-model.md` `Entity.field` and restate nothing unless they add to it.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1–US3 from spec.md
- Exact texts: `contracts/main-screen.md` (screens, keys, messages M-*), `contracts/add-project-path.md` (path steps, path error texts), `contracts/state-store.md` (disk format, validation reasons, write table), `contracts/session-count-provider.md` (counts)

## Conventions that apply to every task

- Code style as in 001: `unsafe` forbidden; no `unwrap`/`expect`/`panic!` outside tests; typed errors only; no new crate (plan.md "Dependencies"). Integration-test files start with `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`. Match the comment density and naming of the surrounding 001 code.
- `DirProbe`, `StateSink`, and `SessionCounts` have a `Debug` supertrait so `LaunchDeps` keeps `#[derive(Debug)]`; `App` stays `Clone + PartialEq + Eq + Debug` and holds no collaborator (P-12).
- Tests never read the process environment: build `LaunchEnv` directly (including `launch_dir`). Temp directories come from `tempfile`; every expected path is built from `fs::canonicalize` of the temp root, never a literal (macOS `/var` → `/private/var`).
- Git in tests only through `common::git_init` / `common::git_worktree_add` (T002) on temp repositories; production code never spawns git (P-08).
- Tests that need real tmux use the throwaway server of 001 (`TmuxTestServer`); never the socket `oxherd`.
- Wall-clock assertions appear only in `tests/budgets.rs`. No test sleeps to wait for a state; e2e synchronization uses `common::wait_for_screen` / `common::wait_until`.
- Project directories are read-only inputs: any test that adds, re-checks, or removes a project compares `common::snapshot_dir` of that directory before and after (SC-005).
- Shared files (`src/ui/mod.rs`, `src/ui/render.rs`, `src/store/mod.rs`, `src/launch.rs`, `src/projects/mod.rs`, `tests/projects.rs`, `tests/tui_e2e.rs`, `tests/common/mod.rs`) are edited by several tasks, so tasks touching the same file never run in parallel.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Module skeleton and test helpers that do not depend on new types.

- [X] T001 Declare the new modules so the crate compiles: in `src/lib.rs` add `pub mod projects;` and `pub mod session_counts;`; create `src/projects/mod.rs` (declaring `pub mod name; pub mod path; pub mod probe;`), `src/projects/name.rs`, `src/projects/path.rs`, `src/projects/probe.rs`, `src/session_counts.rs`, `src/store/sink.rs` (declared as `mod sink;` in `src/store/mod.rs`), and `src/ui/input.rs` (declared as `pub mod input;` in `src/ui/mod.rs`), each containing only a `//!` doc line. Run `cargo build`.
- [X] T002 [P] Extend `tests/common/mod.rs` with helpers that need no new library type: `canonical(path) -> PathBuf` (`fs::canonicalize`), `git_init(dir)` (runs `git init -q`, then an empty initial commit, with `-c user.name=t -c user.email=t@t -c init.defaultBranch=main` and `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM` pointed at `/dev/null` so the host config is never used), `git_worktree_add(repo, dir)` (`git worktree add` of a new branch), `state_json(next_project_id, &[(id, name, path, repository, folded)]) -> String` building a version-2 file exactly in the format of contracts/state-store.md (pretty, trailing newline), `seed_state(&TempEnv, text)` (creates the state directory with mode `0700` and writes `state.json` with `0600`), `read_state(&TempEnv) -> Vec<u8>`, `state_dir(&TempEnv)` (via `platform::state_dir_for`). Existing helpers stay unchanged.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Domain types, saved-state version 2, the write sink, session-count provider, key table, and the `App`/`Services` split that every story builds on.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T003 Implement `src/projects/name.rs` (depends on T001): `validate_name(&str) -> Result<String, NameError>` and `default_name(&str path) -> String` per research P-09 and `data-model.md` `Project.name`; `NameError { Empty, ControlCharacters, TooLong { length } }` with `Display`-free pure variants (message texts M-NAME-* live in the UI, T029). Unit tests first: trimmed result, empty and whitespace-only, a Cc character (including NUL and a pasted newline), exactly 255 vs 256 scalar values after trimming, 255 wide characters accepted, `default_name` of `/home/u/api` → `api`, of `/` → `/`, of a name with spaces and non-ASCII.
- [X] T004 Implement `src/projects/mod.rs` (depends on T003): `ProjectId` per `data-model.md` `ProjectId`, `Project` per `data-model.md` `Project.id`, `Project.name`, `Project.path`, `Project.repository`, `Project.folded`, `PathKey` (`path.to_lowercase()`, P-07), and `ProjectList { projects, next_id }` per `data-model.md` `ProjectList.projects`, `ProjectList.next_id` with the pure operations `find_by_key`, `with_added(valid_path, repository) -> Result<ProjectList, Duplicate { index }>`, `with_renamed`, `with_toggled_fold`, `without` (each returns a new list; none mutates). Derive `Clone, Debug, Default, PartialEq, Eq`. Unit tests first: append order, id = previous `next_id` and never reused after `without`, default name from `default_name`, new project unfolded, duplicate by case variant (`/tmp/x/API` vs `/tmp/x/api`) and by an exact equal path, `without` keeps relative order and `next_id`, operations leave the original list untouched.
- [X] T005 [P] Implement `src/session_counts.rs` per contracts/session-count-provider.md (depends on T004): `StatusCounts` (field order Starting, Working, Waiting, Idle, Exited; `total() -> u64`), `SessionCounts` trait (`Debug` supertrait, unknown id → zeros), `NoSessions`. Unit tests first: `total` with `u32::MAX` in all five fields does not overflow; `NoSessions` returns zeros for any id.
- [X] T006 [P] Implement `src/projects/probe.rs` per research P-06, P-08 and `data-model.md` DirProbe (depends on T001): `DirProbe` trait (`canonicalize`, `metadata_is_dir`, `list`, `git_entry`; `Debug` supertrait), `StdDirProbe` over `std::fs` only (read-only; `list` opens the directory and reads its first entry; `git_entry` follows the P-08 table: directory, regular file, symlink to either → `true`; `NotFound` → `false`; any other error returned to the caller), and a `#[cfg(test)] pub(crate) mod fake` with `ScriptedProbe` whose every call returns a configured `io::Result` (used by T017 and T023). Unit tests first on real temp dirs: `.git` directory, `.git` file, `.git` symlink to a directory, dangling `.git` symlink (not a repository), absent `.git`, subdirectory of a repository (no `.git` of its own), `list` on an empty directory succeeds.
- [X] T007 [P] Update `tests/state_store.rs` for version 2, written first from contracts/state-store.md (depends on T002): launch with no file writes the version-2 default byte-for-byte; a version-1 file (`{"version":1}` and `{"version":1,"projects":[1,2]}`) launches with no damaged copy and no notice, and `state.json` bytes are unchanged afterwards; a valid version-2 file with two projects loads and is not rewritten; one test per validation row of the "Validation reasons" table (`next_project_id` 0, id 0, id ≥ next, duplicate id, relative path, duplicate path by case, empty / control / long / padded name) asserting launch succeeds, a `state.json.damaged-*` copy holds the original bytes, and the notice text contains the exact reason; `version: 3` → exit 1 with the 001 newer-version message naming supported version 2 and the file untouched. Adjust every existing assertion that expects `{"version":1}` as the default.
- [X] T008 Implement saved-state version 2 in `src/store/mod.rs` (depends on T004, T007): `CURRENT_VERSION = 2`; `SavedState { version, next_project_id, projects: Vec<StoredProject> }` per `data-model.md` `SavedState.version`, `SavedState.next_project_id`, `SavedState.projects` (field order as in contracts/state-store.md, unknown fields ignored on load and not written); `StoredProject { id, name, path, repository, folded }`; lossless conversions `SavedState ⇄ ProjectList` per `data-model.md` `Project.id` … `Project.folded`; the load classification table of contracts/state-store.md (version 1 → `Valid` with zero projects, `next_project_id = 1`, other fields ignored, **never rewritten**; version 2 deserialized then validated with the exact reasons of "Validation reasons", first broken rule in array order, name rules via `validate_name`, path key via `PathKey`; `version > 2` → `Newer`); default state is the version-2 default. Update `src/error.rs` and any 001 unit test in `src/store/mod.rs`, `src/launch.rs`, `src/error.rs` that hard-codes version 1 or `supported = 1`. Unit tests first: every row of the load table and of "Validation reasons", conversion round trip.
- [X] T009 Implement `src/store/sink.rs` per research P-11 and `data-model.md` StateSink (depends on T008): `StateSink` trait (`save(&mut self, &SavedState) -> Result<(), SaveError>`, `Debug` supertrait), `SaveError { committed: bool, source: io::Error }`, `FileSink` over `write_atomic` (serializes with `serde_json::to_vec_pretty` plus trailing newline; `FileSink::new(StateLocation)`, `FileSink::with_hook(location, hook)` with a manual `Debug` impl) recording the last `WriteStep` its hook saw: failure after `WriteStep::Renamed` → `committed: true`, otherwise `false`. Re-export from `src/store/mod.rs`. Unit tests first (temp dir, hook injecting an error after each of the five `WriteStep`s): `committed` is false for the first three and for a failure at rename, true after `Renamed` and `DirFlushed`; file is valid and old before `Renamed`, valid and new from `Renamed`; bytes equal `to_vec_pretty` plus newline; file mode `0600`.
- [X] T010 [P] Extend `src/ui/keys.rs` (depends on T001): `Action` gains `AddProject`, `SelectUp`, `SelectDown`, `Fold`, `Rename`, `Remove`, `NewSession`; default bindings per contracts/main-screen.md "Browse" (`a`, `↑`/`k`, `↓`/`j`, `f`, `r`, `X` matching with or without `SHIFT`, `n`, `q`); `is_force_quit` unchanged; a `SummaryState { BrowseEmpty, Browse, Input, ConfirmRemove }` and `KeyBindings::summary_for(SummaryState) -> String` returning exactly the four strings of the "Key summary (exact)" table. Unit tests first: each key string, `X` with and without Shift, `x`/`A`/`F`/`R`/`Q`/`Enter` map to nothing, `y` is not an action, release/repeat events ignored by the caller (T011), and the four summaries compared as exact strings.
- [X] T011 Restructure `src/ui/mod.rs` and the `render` signature (depends on T004, T005, T006, T009, T010): `App` gains `projects: ProjectList`, `selected: Option<usize>`, `offset: usize`, `mode: Mode` per `data-model.md` `App.selected`, `App.offset` (`Mode` starts with `Browse`; later stories add variants); `Services { sink, counts, dirs, paths, location }` per research P-12 with `PathContext { home, launch_dir }` per `data-model.md` `PathContext.home`, `PathContext.launch_dir` (defined in `src/projects/path.rs` in T017; until then a plain struct in `src/ui/mod.rs` moved by T017); `NoticeKind` gains `StateWrite` and `Project` with the dismissal rules of `data-model.md` "Notice kinds"; `App::handle_event(&mut self, &Event, &mut Services)` keeps 001 behavior (key presses only, `q`/`Ctrl+C` quit, dismissal of non-`Never` notices before acting); `run`, `run_main_screen`, and `render::render` take the services (`render(frame, &mut App, &Services)` so scrolling can clamp the offset, P-13). Add `App::commit(&mut self, services: &mut Services, next: ProjectList) -> CommitOutcome { Applied, AppliedUnconfirmed(Notice), NotApplied(SaveError) }` implementing the change protocol (build the `SavedState` from `next`, save, replace `self.projects` only when `committed`), plus notice constructors for M-SAVE (as an inline-line builder), M-SAVE-UNCONFIRMED, and M-RECHECK-SAVE with the exact texts of contracts/main-screen.md "Messages". Update every existing 001 unit test in `src/ui/mod.rs` and `src/ui/render.rs` to the new signatures. Unit tests first: `commit` with a failing sink leaves `projects` equal to the old list; with a sink reporting `committed: true` applies the list and returns the unconfirmed notice; the three message texts as exact strings with a two-line OS error.
- [X] T012 Update `src/ui/render.rs` (depends on T011): notice area order `DamagedState`, `StateWrite`, `Project`, `MissingTools` per contracts/main-screen.md "Layout"; the key summary row comes from `bindings.summary_for(...)` chosen from `app.mode` and whether the list is empty; the empty-list hint stays. Snapshot tests first (`assert_buffer_lines`): each notice order permutation of the four kinds at 60×9, summary `a Add project  q Quit` on the empty screen, and the 001 snapshots unchanged.
- [X] T013 Wire launch for projects in `src/launch.rs` and `src/main.rs` (depends on T011, T009, T006): `LaunchEnv.launch_dir: Option<PathBuf>` per `data-model.md` `PathContext.launch_dir` (filled by `LaunchEnv::from_process` with `std::env::current_dir().ok()`; `home` is turned into `PathContext.home` only when non-empty and absolute per `data-model.md` `PathContext.home`); `LaunchDeps` gains `dirs: Box<dyn DirProbe>` (default `StdDirProbe`) and `sink: fn(&StateLocation) -> Box<dyn StateSink>` (default `FileSink`); `Launched` gains `services: Services` (production counts `NoSessions`); after step 5, build `App::new` with the loaded `ProjectList` (via the `SavedState` conversion of T008) and `selected = Some(0)` when non-empty, else `None`; `main` calls `run_main_screen(&mut launched.app, &mut launched.services)`. Fix every existing test that builds `LaunchEnv`, `LaunchDeps`, or calls `run`/`handle_event`/`render` so the whole suite compiles and passes. Unit tests first: `launch_dir` carried through, `PathContext.home` is `None` for a relative or empty `HOME`, a state with two projects yields `selected == Some(0)`, an empty one `None`.
- [X] T014 Extend `tests/common/mod.rs` with helpers that use the new types (depends on T013): `launch_in_process(&TempEnv, launch_dir) -> Launched` (`run_launch` with `FixedTerminalProbe::INTERACTIVE`, fake tmux ok, `LaunchEnv` built from the `TempEnv` and the given launch directory), `restart(launched) -> Launched` (drops the guard, launches again on the same environment), `FakeCounts` (`HashMap<ProjectId, StatusCounts>` implementing `SessionCounts`), `key(c)`, `press(code, modifiers)`, `type_text(&mut App, &mut Services, &str)`, `paste(&mut App, &mut Services, &str)`, `render_lines(&mut App, &Services, width, height) -> Vec<String>` (plain text of a `TestBackend` buffer), and `screen(width, &[&str]) -> Vec<String>` padding rows like 001's expectations.

**Checkpoint**: Foundation ready — `cargo test --all-targets` passes with the new types in place and the empty main screen unchanged; user story work can begin.

---

## Phase 3: User Story 1 - Register a repository as a project (Priority: P1) 🎯 MVP

**Goal**: `a` opens a path input; typed or pasted paths are interpreted, validated, de-duplicated, and registered as an unfolded project that is written to saved state before it is shown, survives a restart in order, and shows `no isolation` for non-repositories.

**Independent Test**: Launch against a temp state directory and a temp directory tree; feed `a`, the path, and `Enter` as events; assert the rendered header, the selection, the inline errors, the saved JSON, and the list after a second `run_launch`.

### Tests for User Story 1 ⚠️ (write first, must fail)

- [X] T015 [P] [US1] Create `tests/projects.rs` (depends on T014) with the US1 cases, each decided by buffer, mode, list, or file bytes: `adding_tilde_code_api_*` (temp `HOME`, `~/code/api` is added unfolded at the bottom, hint gone, saved JSON as in quickstart.md §4); `nonexistent_path_*` (inline error text of `Unresolvable` including the OS line, input still open with its text intact, no project, `state.json` bytes unchanged); `duplicate_path_*` for `…/api`, `…/api/`, `…/./api`, `…/x/../api`, a symlink to `api`, and a case variant created only when the file system allows two entries (same outcome on case-insensitive volumes), each closing the input, selecting the existing group, leaving its fold state, showing M-DUP with the stored path, writing nothing; non-repository / `git_init` repository / `git_worktree_add` worktree / subdirectory of a repository → saved `repository` `false`/`true`/`true`/`false` and header `no isolation` present only for the false ones; `Esc` with text typed adds and writes nothing; a pasted `~/code/api\n` (trailing newline trimmed) is accepted; `~other`, `$HOME/x`, a quoted path, a path with an embedded control character, an empty and a whitespace-only entry → their exact inline errors, input open; relative path resolved against the injected launch directory; `/` accepted with name `/` (skipped when the test runner cannot list `/`); directory with mode `000` → inline `Unlistable` error, or accepted when the test process is root (asserts the root behavior); the mode is set through an RAII guard declared after the `TempDir` (so it drops first) whose `Drop` restores mode `0o755`, so the temp dir is removed even when an assertion panics (no residue); non-UTF-8 directory name → `NotUtf8` error, skipped when the file system refuses the name; save failure (the state file replaced by a directory) → input stays open with the M-SAVE inline text, list unchanged; A then B then `restart` → both present in order with names and flags; `snapshot_dir` of every added directory unchanged (SC-005); `q` typed in the input is text, `Ctrl+C` in the input quits writing nothing, `Tab` does nothing.
- [X] T016 [P] [US1] Add to `tests/tui_e2e.rs` one end-to-end flow on the throwaway tmux server (depends on T014): start `oxherd` with a temp `HOME` containing two directories, type `a`, a path, `Enter` for the first, then `a` and load the second path into a tmux buffer and deliver it with `paste-buffer -p`, press `Enter`; `wait_for_screen` shows both headers in order; send `q`, relaunch, `wait_for_screen` shows both headers again. Expected screens are written from contracts/main-screen.md examples at 110×8.

### Implementation for User Story 1

- [X] T017 [P] [US1] Implement `src/projects/path.rs` per contracts/add-project-path.md (depends on T006, T004): `PathContext { home, launch_dir }` (moves the placeholder created in T011; `data-model.md` `PathContext.home`, `PathContext.launch_dir`), `ValidPath { canonical, repository }` with `canonical` stored per `data-model.md` `Project.path` (valid UTF-8, first-registration spelling), `PathError` (the eight variants of `data-model.md` "Path interpretation result"), `interpret_path(text, &PathContext, &dyn DirProbe)` running steps 1–9 of the contract in order (first failure wins), and `PathError::lines(&self) -> Vec<String>` returning the exact summary and OS-detail lines of "Error texts". Unit tests first with `ScriptedProbe`: one test per step failure and per error text as exact strings (OS text verbatim, including a scripted `PermissionDenied`), `~` and `~/x` expansion, `~other`/`$HOME/x`/`"quoted"`/`*` left literal, relative join with the launch directory, `HomeUnavailable` and `LaunchDirUnavailable`, a `git_entry` error → `repository == false`, `/` as root, and no-panic inputs (1 MiB of text, NUL, wide and combining characters).
- [X] T018 [P] [US1] Implement `src/ui/input.rs` per research P-16: `TextInput { text, cursor }` (cursor counted in characters; `with_text(String)` places it at the end), `insert_char`, `insert_str`, `backspace`, `left`, `right`, and `window(width) -> (String, column)` returning the visible slice and cursor column so the cursor stays visible and the prompt width is excluded by the caller. Unit tests first: insert in the middle, backspace at the start (no-op), cursor bounds, multi-byte and wide characters, `window` for text shorter than, equal to, and longer than the width.
- [X] T019 [P] [US1] Add bracketed paste to `src/ui/terminal.rs` per research P-17 and contracts/main-screen.md "Terminal lifecycle": `TerminalControl` gains `enable_bracketed_paste` and `disable_bracketed_paste` (crossterm `EnableBracketedPaste` / `DisableBracketedPaste` on stdout); open order becomes panic hook → raw mode → alternate screen → hide cursor → enable bracketed paste; restore order becomes disable bracketed paste → leave alternate screen → raw mode off → show cursor, still at most once. Update the recording fake in the existing unit tests. Unit tests first: exact call order on open, on drop, on panic, and that a failure in `enable_bracketed_paste` still restores what was entered.
- [X] T020 [US1] Render group headers in `src/ui/render.rs` (depends on T012, T004, T005): one row per project from `app.offset`, built exactly as the "Group header row" table of contracts/main-screen.md (marker `> ` / two spaces, `▾` / `▸`, name, five labeled counts from `services.counts`, `  no isolation` when not a repository, `  no sessions · <key> New session` when the total is 0 with `<key>` taken from the bindings); the row never wraps and is clipped at the right edge (ellipsis truncation of the name and scrolling come in T027); the hint is drawn only when the list is empty. Snapshot tests first: the 110×8 two-project example of contracts/main-screen.md exactly, a project with 3 Working + 1 Waiting from `FakeCounts`-style test provider (no `no sessions` text), a folded header still showing counts, and the hint absent with one project.
- [X] T021 [US1] Render the input area in `src/ui/render.rs` (depends on T018, T020): input area between notices and key summary per contracts/main-screen.md "Input area" — wrapped inline error lines followed by one `Add project path: <text>` row that never wraps (horizontal window from `TextInput::window`, prompt stays), and `Frame::set_cursor_position` at the input cursor on frames where an input is open (no cursor otherwise); the list area shrinks by the input area's height. Snapshot tests first: the "110×8, add input open after a failed confirm" example exactly (including cursor column 29 of row 6), an input longer than the width scrolling with the cursor visible, an open input with no error, and no cursor when the mode is `Browse`.
- [X] T022 [US1] Implement the add flow in `src/ui/mod.rs` (depends on T017, T018, T021, T011): `Mode::Input` carrying the add-path `TextInput` and the inline error lines; `AddProject` (`a`) opens an empty input (also with no projects); in `Input`, printable characters with no modifier or Shift only (including `q`), `Event::Paste` inserted at the cursor, `Backspace`, `←`/`→`, `Esc` closes with nothing changed or written, `Tab`/`↑`/`↓`/`Home`/`End`/`Delete`/Alt-Ctrl chords do nothing, `Ctrl+C` quits from every mode writing nothing; paste outside an input is ignored and dismisses nothing; `Enter` runs `interpret_path` with `services.paths` and `services.dirs`: a `PathError` sets the inline lines and keeps the input; a duplicate by `PathKey` closes the input, selects the existing index, leaves `folded`, raises the `Project` notice M-DUP, writes nothing; otherwise `ProjectList::with_added` → `App::commit`: `Applied` closes the input, selects the new last index; `AppliedUnconfirmed` does the same and raises the notice; `NotApplied` keeps the input and its text and shows M-SAVE inline with the OS text. Dismiss dismissible notices on every non-Quit key press before acting. Unit tests first (scripted probe, in-memory failing sink): every transition of `data-model.md` "Mode state machine" that starts at `Add`, notice dismissal order, selection after add (new and duplicate), memory unchanged after a failing sink, `q` in an input is text. Make T015 pass.
- [X] T023 [US1] Implement the launch-time repository re-check (depends on T013, T006, T009, T004): `ProjectList::with_rechecked_flags(&dyn DirProbe) -> (ProjectList, bool)` in `src/projects/mod.rs` (for each project whose `metadata_is_dir` is `Ok(true)`, recompute `git_entry`; a missing directory, a non-directory, or any probe error keeps the stored flag, P-08/P-18) and step 5a in `src/launch.rs` between loading state and tool detection: if at least one flag changed, save once through the sink; a save with `committed: false` keeps the re-detected flags in memory and queues the `StateWrite` notice M-RECHECK-SAVE; launch never fails on it; update the step-order comment of `run_launch`. Unit tests first: no change → zero writes (counting sink); one changed flag → exactly one write of the whole state; two changed flags → still one write; a project whose directory is missing keeps its flag; failing sink → flags updated in `App`, notice text exact, `Launched` returned; `snapshot_dir` of project directories unchanged. Add an integration test in `tests/projects.rs` that edits a project directory between two `restart`s (adds `.git`) and asserts the new header state and a single rewritten file.

**Checkpoint**: US1 works — a project can be added by typing or pasting, duplicates select, errors stay inline, state survives restart (MVP).

---

## Phase 4: User Story 2 - See and fold projects (Priority: P2)

**Goal**: Navigate headers with `↑↓`/`kj` (no wrap), fold and unfold with `f` (persisted), read truncated names, and scroll when there are more projects than rows.

**Independent Test**: Seed saved state with several projects (some folded, one non-repository), launch, render to an in-memory terminal, move the selection and fold; restart and assert the fold state.

### Tests for User Story 2 ⚠️ (write first, must fail)

- [X] T024 [P] [US2] Add US2 cases to `tests/projects.rs` (depends on T014): seeded three projects with one folded and one non-repository → rendered rows and `selected == Some(0)` at launch; `↓`×5 stays on the last, `↑`×5 stays on the first, `j`/`k` equal `↓`/`↑`; `f` folds (header keeps its counts, saved `folded: true` in the file), `f` again unfolds; restart shows the folded state restored; `n`, `F`, `x`, `A`, `Enter` do nothing in Browse (state and file bytes equal); fold with the state file replaced by a directory → `StateWrite` notice with the M-SAVE text, list unchanged; a name of 300 characters is truncated with `…` at 110 and 80 columns with no wrap; 30 seeded projects in an 8-row terminal keep the selected header visible while moving down and back up (minimal scrolling).
- [X] T025 [P] [US2] Add the SC-006 checks to `tests/budgets.rs` (depends on T014): launch (existing tmux harness) with 50 seeded projects shows the first screen within 1 s; in-process key handling plus render at 50 projects, for navigation, fold, and rename each, stays within 100 ms for the slowest event (fold and rename include the real fsynced write to a temp directory; rename is exercised once T029 lands, until then the case is `#[ignore]`d with a reason and un-ignored by T029). Wall-clock assertions stay in this file only.

### Implementation for User Story 2

- [X] T026 [P] [US2] Implement navigation and fold in `src/ui/mod.rs` (depends on T022): `SelectUp`/`SelectDown` move `app.selected` without wrap and do nothing with no projects; `Fold` builds `with_toggled_fold` for the selected id and goes through `App::commit` (`NotApplied` → `StateWrite` notice with M-SAVE and no change; `AppliedUnconfirmed` applies and raises the notice); `NewSession` does nothing; selection stays on the same project after fold. Unit tests first: boundary cases of `data-model.md` "Selection rules" for `↑↓kj`, fold persists through a recording sink (one write per toggle, none for navigation), failing sink leaves the list equal and raises the notice.
- [X] T027 [P] [US2] Implement truncation and scrolling in `src/ui/render.rs` (depends on T020, T021): header name truncation per contracts/main-screen.md "Group header row" and research P-15 (`available = width − 4 − width(tail)`; longest prefix of width `available − 1` plus `…`, or just `…` when `available < 2`; then clip), measured with Unicode display width so a wide character is never split; minimal scrolling per P-13 with the clamp `offset ≤ projects − height` applied to `app.offset` at draw time; list height 0 draws no header and the selection still works. Snapshot tests first: the "long name truncated" example at 110 columns exactly, the 80-column `…` example exactly, a wide-character name cut at a boundary, scrolling down then up by one row each step, a resize that grows the window (offset clamps back), and height 0.

**Checkpoint**: US1 and US2 work — the list can be navigated, folded, and read at any width.

---

## Phase 5: User Story 3 - Rename and remove projects (Priority: P3)

**Goal**: `r` renames with validation; `X` removes only projects with zero sessions after a `y` confirmation, and refuses otherwise with the session count; nothing outside saved state is touched.

**Independent Test**: Seed two projects, inject a `SessionCounts` fake (0 and 3 sessions), drive rename and remove through events, assert list, notices, saved state, and the project directories.

### Tests for User Story 3 ⚠️ (write first, must fail)

- [X] T028 [P] [US3] Add US3 cases to `tests/projects.rs` (depends on T014): rename opens pre-filled with the cursor at the end, a new name is shown and survives `restart`; empty, whitespace-only, control-character, and 256-character names → the exact M-NAME-* inline texts with `<old>`, input open, old name kept, file bytes unchanged; unchanged name after trim closes and writes nothing; `Esc` closes unchanged; rename with a failing state file → M-SAVE inline and the old name kept; remove with `y` removes the group, other projects keep their order, selection moves to the next (or the previous for the last), the directory is byte-identical via `snapshot_dir` (SC-005); `n`, `Enter`, `Esc`, `Y`, `X` cancel with the project and file unchanged; the last removal shows the hint and `a Add project  q Quit`; `three_sessions_refuse_*` (3 Working via `FakeCounts` → no confirmation, M-REFUSE with `3 sessions`, mode stays Browse, nothing written) and the `1 session` singular; sessions appearing between `X` and `y` → M-REFUSE instead of removal; remove with a failing state file → `StateWrite` notice, project stays; `Ctrl+C` in the confirmation quits without removing; paste, resize, and mouse events leave the confirmation showing.

### Implementation for User Story 3

- [X] T029 [US3] Implement rename in `src/ui/mod.rs` (depends on T022, T003): `Rename` (`r`) with a selection opens `Mode::Input` for rename pre-filled with the current name; `Enter` runs `validate_name`: errors map to the inline M-NAME-EMPTY / M-NAME-CONTROL / M-NAME-LONG texts (with the old name and the length) and keep the input; an unchanged trimmed name closes with no write; otherwise `with_renamed` → `App::commit` with the same `Applied` / `AppliedUnconfirmed` / `NotApplied` handling as add (inline M-SAVE, input kept). Selection is unchanged. Unit tests first: each M-NAME-* text as an exact string, unchanged-name no-write via a counting sink, failing-sink case, `r` with no projects does nothing, 255-character boundary. Un-ignore the rename case in `tests/budgets.rs` (T025).
- [X] T030 [US3] Implement remove in `src/ui/mod.rs` (depends on T029): `Mode::ConfirmRemove(ProjectId)`; `Remove` (`X`, with or without Shift) reads `services.counts.counts(id).total()`: zero → `ConfirmRemove`, otherwise raise the `Project` notice M-REFUSE with correct `1 session` / `<N> sessions` and stay in Browse; in `ConfirmRemove`, `y` with no modifiers re-reads the counts (≥ 1 → M-REFUSE and Browse), then `without(id)` → `App::commit` and applies the selection rule `i` else `i − 1` else `None`; `Ctrl+C` quits; any other key press cancels; paste, mouse, focus, and resize are ignored with the confirmation kept; a failed save raises the M-SAVE `StateWrite` notice and keeps the project. Unit tests first: the transitions of `data-model.md` "Mode state machine" for `X`/`y`/other keys, the selection table rows for removal (middle, last, only project), M-REFUSE plural and singular, re-check at `y`, nothing written on cancel or refusal.
- [X] T031 [US3] Render rename and confirmation states in `src/ui/render.rs` (depends on T027, T030): `Rename project: <text>` input row with its inline errors (same layout code as add, different prompt, cursor shown); `ConfirmRemove` shows M-CONFIRM wrapped in the input area with no input row and no cursor, the key summary `y Remove  any other key Cancel`; input modes show `Enter Confirm  Esc Cancel`. Snapshot tests first: rename open pre-filled, rename with each inline error at 110 columns, the confirmation text wrapped at 60 columns with a long path, summaries of all four states after returning to Browse, and the refusal notice above the summary.

**Checkpoint**: All user stories work independently — projects can be added, listed, folded, renamed, and removed.

---

## Phase 6: Polish & Cross-Cutting Concerns

**Purpose**: Guards and cross-story guarantees (SC-003, SC-004, SC-005, SC-007) and the final gates.

- [X] T032 [P] Extend `tests/architecture.rs` (depends on T031): file-deletion calls (`remove_file`, `remove_dir`, `remove_dir_all`) appear only under `src/store/` (FR-016); `dependencies_are_exactly_the_planned_set` still lists exactly `ratatui`, `serde`, `serde_json`, `rustix` (no new crate); `"tmux"` still only in `src/session_host.rs`, `Command::new` still only in `src/process.rs` (repository detection spawns nothing); `unsafe` and `cfg(target_os` guards unchanged.
- [X] T033 [P] Extend `tests/state_store.rs` (depends on T031): after each of add, rename, fold, and remove, `state.json` has mode `0600` and the state directory `0700`; no `state.json.tmp` is left; the written file loads as `Valid` and equals the expected pretty JSON of contracts/state-store.md byte-for-byte.
- [X] T034 Add the cross-story guarantees to `tests/projects.rs` (depends on T031): SC-003 — a scripted sequence of add, rename, fold, remove (including re-adding a removed path, which gets a new id) followed by `restart` yields an equal `ProjectList` (names, order, fold flags, repository flags, `next_id`); SC-004 — for each of add, rename, fold, and remove and for each `WriteStep` (`TempCreated`, `TempWritten`, `TempFlushed`, `Renamed`, `DirFlushed`), a `FileSink::with_hook` error after that step leaves `state.json` loadable as `Valid` (old content before `Renamed`, new from it) and the in-memory list consistent with the `committed` rule (unchanged before, applied with the unconfirmed notice from `Renamed`); SC-005 — one `snapshot_dir` comparison over a full add → fold → rename → remove cycle of a populated directory.
- [X] T035 Audit message coverage for SC-007 (depends on T031): list every id M-DUP, M-CONFIRM, M-REFUSE, M-NAME-*, M-SAVE, M-SAVE-UNCONFIRMED, M-RECHECK-SAVE and every `PathError` text in contracts and confirm each has an exact-string test containing its failed / unchanged / next parts; add any missing test next to the code that builds the text.
- [X] T036 Run the gates of quickstart.md §1 from the repository root — `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` — and fix every finding; afterwards confirm `ls "${TMPDIR:-/tmp}" | grep oxherd-test` shows no residue from this run. Do not edit `.github/workflows/ci.yml` (macOS verification is an operator observation, SC-008).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies; T002 is independent of T001.
- **Foundational (Phase 2)**: depends on Setup and blocks all stories. Internal order: T003 → T004 → (T005, T006 in parallel) → T007 (needs T002 only, can start early) → T008 → T009; T010 needs only T001; T011 needs T004, T005, T006, T009, T010; T012 → T013 → T014.
- **US1 (Phase 3)**: depends on Foundational. T015, T016 (tests) first; T017, T018, T019 in parallel; T020 → T021 → T022; T023 after T013 and can run beside T020–T022 once T006/T009 are done (it touches `src/launch.rs` and `src/projects/mod.rs`, not the UI files).
- **US2 (Phase 4)**: depends on Foundational and on T022 (a project must be addable) and T020/T021 for rendering; T026 and T027 touch different files and may run in parallel.
- **US3 (Phase 5)**: depends on Foundational and T022; T029 → T030 (same file); T031 after T027 and T030 (same `render.rs`).
- **Polish (Phase 6)**: after all stories; T036 last.

### User Story Dependencies

- **US1 (P1)**: after Foundational; no dependency on other stories.
- **US2 (P2)**: after Foundational; tests seed saved state directly, so it does not need the US1 add flow, but shares `src/ui/mod.rs` and `src/ui/render.rs` with US1 and so is sequenced after it.
- **US3 (P3)**: after Foundational; tests seed saved state and inject counts, so it is testable without US1/US2 behavior; shares the same two UI files.

### Within Each User Story

- Tests first and failing; domain functions before UI wiring; render tests before render code; story complete before the next priority.

### Parallel Opportunities

- T002 beside T001; T005 and T006 together; T007 beside T003–T006; T010 beside T008/T009.
- US1: T015 ‖ T016 ‖ T017 ‖ T018 ‖ T019.
- US2: T024 ‖ T025; T026 ‖ T027.
- Polish: T032 ‖ T033.

---

## Parallel Example: User Story 1

```text
# Tests first (different files):
Task: "T015 Create tests/projects.rs with the US1 cases"
Task: "T016 Add the add-by-typing and add-by-paste flow to tests/tui_e2e.rs"

# Independent building blocks (different files):
Task: "T017 Implement src/projects/path.rs (interpret_path, PathError texts)"
Task: "T018 Implement src/ui/input.rs (TextInput)"
Task: "T019 Add bracketed paste to src/ui/terminal.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1: Setup
2. Complete Phase 2: Foundational (CRITICAL — blocks all stories)
3. Complete Phase 3: User Story 1
4. **STOP and VALIDATE**: `cargo test --all-targets`; the SC-002 tests `adding_tilde_code_api_*`, `nonexistent_path_*`, `duplicate_path_*` pass
5. Demo: add by typing and by paste, restart, same list

### Incremental Delivery

1. Setup + Foundational → version-2 state, sink, and `Services` in place, empty screen unchanged
2. Add US1 → test independently → MVP
3. Add US2 → test independently (navigation, fold persistence, truncation, 50-project budget)
4. Add US3 → test independently (`three_sessions_refuse_*`, remove with `y`)
5. Polish → SC-003/004/005/007 guarantees and the four gates

### Parallel Team Strategy

After Foundational, US1's building blocks (T017–T019) split across people; US2 and US3 UI work shares `src/ui/mod.rs` and `src/ui/render.rs`, so run those stories one after another or split by file (T026/T027).

---

## Notes

- [P] tasks = different files, no dependencies on incomplete tasks
- [Story] label maps each task to its user story for traceability; Setup, Foundational, and Polish tasks carry none
- Constrained fields of `data-model.md` are cited where implemented: `ProjectId`, `Project.id`, `Project.name`, `Project.path`, `Project.repository`, `Project.folded`, `ProjectList.projects`, `ProjectList.next_id` (T003, T004, T008, T017); `SavedState.version`, `SavedState.next_project_id`, `SavedState.projects` (T008); `PathContext.home`, `PathContext.launch_dir` (T011, T013, T017); `App.selected`, `App.offset` (T011, T013)
- Out of autonomous scope (plan.md): observing the macOS CI job, subjective look of headers and glyphs, paste in terminals other than tmux
- Commit after each task or logical group; stop at any checkpoint to validate the story independently
