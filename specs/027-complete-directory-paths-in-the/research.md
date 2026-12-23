# Research: Complete Directory Paths In The Add Project Input

**Feature**: `specs/027-complete-directory-paths-in-the` | **Date**: 2026-12-23 | **Plan**: [plan.md](./plan.md)

The spec and its clarifications (C-1 to C-16) settle the behaviour. Technical Context had no
open unknown. Research here settles the choices the spec leaves to the plan:
the probe signature, how the read leaves the key path, how the deadline wakes the loop, where the
pure logic lives, and how the UI state is held. Every decision was checked against the code at
`a20431f` (release 0.2.0) plus the spec checkpoints.

## R1 The listing call of the directory probe (C-13, FR-011)

- **Decision**: `DirProbe` (`src/projects/probe.rs`) gains one read-only call:
  `fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing>`.
  `DirListing { entries: Vec<RawEntry>, more: bool }` and `RawEntry { name: OsString, is_dir: bool }`
  are plain data types in the same file.
  - `StdDirProbe` opens `fs::read_dir(dir)` (an error here is the call's error). It takes at most
    `limit` raw items from the iterator. An item that is `Err` (an entry that vanished or cannot
    be read) still counts toward `limit` and is dropped. For each `Ok` item, `file_type()` decides:
    a directory is `is_dir: true`; a symlink is followed with `fs::metadata(entry.path())`, and any
    error there (broken link, vanished target) gives `is_dir: false`; anything else is `false`.
    After `limit` items, `more` is whether the iterator yields one more item.
  - `ScriptedProbe` gains `read_entries: Result<DirListing, Fault>` (default `Ok` empty) and
    `listed: RefCell<Vec<PathBuf>>` (the paths asked, in call order). `PathProbe` answers
    `Unsupported`, as it does for `list`. The `Arc<T>` and test `Rc<T>` forwarders gain the call.
- **Rationale**: the spec requires "the same read-only directory probe that Enter uses, with a new
  call" (FR-011). Returning raw `OsString` names keeps UTF-8 and control-character filtering in
  platform-neutral code (C-13), where it is tested without a file system. Counting `Err` items
  keeps the 5,000 bound a bound on work done, not on entries kept.
- **Alternatives considered**: returning an iterator (rejected: cannot cross a thread boundary
  as a value and cannot be scripted simply); filtering inside the probe (rejected: C-13 says the
  filter is outside the probe); `entry.metadata()` for every item (rejected: one extra `stat` per
  file; `file_type()` comes from `d_type` on Linux and macOS for free, and only links need a
  `stat`).

## R2 Keeping the read off the key-handling path (C-12, FR-011, FR-012)

- **Decision**: a new module `src/projects/reader.rs` defines
  `trait DirReader: Debug { fn start(&mut self, request: ReadRequest); fn poll(&mut self) -> Option<ReadOutcome>; fn busy(&self) -> bool; }`.
  - `ReadRequest { id: u64, dir: PathBuf, limit: usize }`.
  - `ReadOutcome { id: u64, result: Result<ReadAnswer, String> }`, where
    `ReadAnswer { canonical: Option<PathBuf>, listing: DirListing }`. `canonical` is the listed
    directory canonicalized once through the probe (for the marker of C-9); a failed canonicalize
    gives `None` and no candidate is marked. The `String` is the OS error text of `read_entries`
    (`io::Error::to_string`), shown verbatim by C-11.
  - Production `ThreadDirReader { probe: Arc<dyn DirProbe + Send + Sync>, pending: Option<Receiver<ReadOutcome>> }`.
    `start` spawns one `std::thread` that calls `canonicalize` and `read_entries` and sends the
    outcome on an `mpsc` channel. `poll` does `try_recv`: a value clears `pending` and returns it;
    `Disconnected` clears `pending`. `busy` is `pending.is_some()`. Because the app never drops the
    reader's receiver when the deadline passes, `busy()` stays `true` while a hung read is still
    blocked, and the app starts no other read (C-12: no pile-up of readers on a hung mount).
  - Test fake `HeldReader` (in `src/projects/reader.rs` `#[cfg(test)] pub(crate) mod fake`) holds
    an `Rc<RefCell<…>>` shared with the test: it records every `ReadRequest`, keeps the request
    pending until the test calls `answer(outcome)` or `answer_with(listing)`, and `busy()` is true
    until then. It has an `immediate` mode for tests that do not care about pending reads. It uses
    no thread and no sleep.
  - The reader is injected as a new field `Services.reader: Box<dyn DirReader>`; `LaunchDeps`
    (`src/launch.rs`) gains `reader: fn() -> Box<dyn DirReader>`, whose production value builds
    `ThreadDirReader::new(Arc::new(StdDirProbe))`.
- **Rationale**: `DirProbe: Debug` is not `Send`, and its fakes (`ScriptedProbe`, `PathProbe`) use
  `RefCell`/`Cell`. Making every probe `Send + Sync` would ripple through every existing test.
  A separate reader that owns its own `Send + Sync` handle on the same probe type keeps
  `Services.dirs` unchanged and keeps the thread out of tests. One thread per read, with at most
  one read alive, bounds the threads at one plus any read still hung on a dead mount.
- **Alternatives considered**: reading synchronously inside the key handler with a 5,000 bound
  (rejected: a hung NFS or FUSE mount blocks the key path, which breaks FR-012 and the 100 ms
  budget); a long-lived worker thread with a job queue (rejected: a hung read would block every
  later read; more code for no gain); async runtime crate (rejected: new dependency,
  Constitution VI); `Arc<dyn DirProbe + Send + Sync>` in `Services.dirs` (rejected: ripple into
  every fake and test rig).

## R3 Deadline, wake, and late results (C-12, SC-006)

- **Decision**:
  - Deadline = `services.timer.now() + COMPLETION_TIMEOUT` (2 s) on the injected `PollTimer`
    (`src/process.rs`), the same monotonic clock the loop gives `tick` and `next_wake`.
  - `App::next_wake` gains a third term `next_completion_wake(now)`, modelled on
    `next_capture_wake`: while a read is pending, it is `min(deadline − now, READ_POLL)` with
    `READ_POLL = 25 ms`; with nothing pending it is `None`.
  - `App::tick` calls `poll_completion(now, services)` before the early return for "no live work":
    if a read is pending, it polls the reader. An outcome whose `id` matches and that arrives
    before the deadline is applied. When `now ≥ deadline` and nothing matched, the pending state
    ends and the timeout message of C-11 is shown, with no key press.
  - Each read gets a fresh `id` from a counter on the app. Any edit, Enter, Esc, or the timeout
    clears the pending `id`, so a later outcome with that `id` is dropped silently.
  - Right after `start`, the Tab handler calls `poll` once. A fake that already holds its answer
    completes in the same key press; a real read normally does not, and the input shows
    `Reading <dir>…` until the next tick (≤ 25 ms).
- **Rationale**: the loop sleeps until `next_wake` or a terminal event. Without a wake term, a
  read that completes would only be seen at the next key press. 25 ms polling only while a read is
  pending (at most 2 s) costs nothing measurable and keeps the result within the 100 ms key
  feedback budget. Tests advance `FakeTimer` and call `tick`, so no sleep is needed.
- **Alternatives considered**: a wake pipe from the reader thread into the event loop (rejected:
  the loop reads crossterm events only; adding a self-pipe is platform code for no visible gain);
  waiting up to the deadline in the key handler (rejected: blocks keys).

## R4 Pure completion logic (C-4, C-7, C-8, C-9, C-10, FR-001 to FR-005, FR-013, FR-014)

- **Decision**: a new module `src/projects/complete.rs`, platform-neutral, no I/O:
  - `split(text) -> (&str, &str)`: at the last `/`; directory part includes the `/`; no `/`
    gives an empty directory part.
  - `plan_tab(text, ctx) -> TabPlan`: `TabPlan::Append` (append `/`, no read) when the text after
    leading-space trim is exactly `~`, or the segment is exactly `..`; `TabPlan::Refuse(PathError)`
    when the whole text has a control character or the directory part cannot be resolved;
    otherwise `TabPlan::Read { dir, segment }`.
  - The directory part is resolved by `expand_path(text, ctx) -> Result<PathBuf, PathError>`, a
    helper extracted from `interpret_path` (`src/projects/path.rs`): leading spaces ignored, `~`
    and `~/…` from `ctx.home`, relative from `ctx.launch_dir`, the same `HomeUnavailable` and
    `LaunchDirUnavailable` errors. An empty directory part is the launch directory.
    `interpret_path` calls the same helper, so Enter and Tab cannot drift (SC-005).
  - `candidates(listing, segment, canonical, registered) -> Vec<Candidate>`: keeps an entry only
    when `is_dir`, its name is valid UTF-8 (`OsStr::to_str`), has no `char::is_control`, does not
    start with `.` unless the segment does, and `starts_with(segment)` (case-sensitive). Sorted by
    `String` order (UTF-8 byte order equals code-point order). `Candidate { name, added }`, with
    `added` when `PathKey::of(canonical/name)` is in `registered` (the set of `PathKey`s of the
    project list).
  - `common_prefix(names) -> String`: char-wise, never splitting a character.
  - `outcome(candidates, segment) -> TabResult`: `NoMatch`, `Single(name)` (text becomes directory
    part + name + `/`), or `Several { prefix, candidates }` (text becomes directory part +
    prefix).
- **Rationale**: the pure core takes every branch of the spec in table tests with no file system,
  no app, and no timer (Constitution II). Extracting `expand_path` keeps one source of truth for
  how text becomes a path.
- **Alternatives considered**: calling `interpret_path` on the directory part (rejected: it
  canonicalizes and checks the directory, which is I/O on the key path, and its "No project was
  added" texts do not fit for steps that C-11 words differently); a fresh parser (rejected: two
  parsers drift).
- **Note**: the spec calls the key `ProjectKey`; in the code it is `PathKey` (`src/projects/mod.rs`,
  `PathKey::of` lower-cases the path, used by `with_added` through `find_by_key`). The plan uses
  the real name.

## R5 UI state, keys, and the end of a list (C-5, C-6, C-7, C-15, FR-006, FR-008, FR-009)

- **Decision**: `Prompt` (`src/ui/mod.rs`, today `{ kind, input: TextInput, errors }`, held in
  `Mode::Input`) gains `completion: Completion` (see [data-model.md](./data-model.md)): `Idle`,
  `Pending { id, dir, segment, deadline }`, or `Listing(CompletionList)`. It stays `Idle` for
  `PromptKind::Rename`. `App` derives `Clone, PartialEq, Eq, Default`, so `Completion` holds only
  plain values (no receiver, no handle); the reader lives in `Services`. `handle_input_key`
  (`src/ui/mod.rs`) checks, for the Add input only
  and before any key binding is looked up, Tab, Shift+Tab (`BackTab`), Up, and Down:
  - Tab with `Idle`: run `plan_tab`; with `Listing`: next candidate (wraps); with `Pending`:
    nothing; with `Idle` and `reader.busy()` after a timeout: the timeout message again, no read.
  - Shift+Tab / Up: previous; Down: next; all three do nothing with no list (C-5).
  - Characters, Backspace, paste (`Event::Paste` in `handle_event`), Left, Right: the existing
    edit runs, then `Completion` becomes `Idle` (a pending read is abandoned: its `id` is
    forgotten). Errors are not cleared by edits, as today.
  - The existing test `keys_that_do_nothing_in_the_input_leave_it_as_it_was` drops Tab from its
    key set (Tab now acts); Up, Down, Home, End, Delete, F1 stay inert with no list.
  - Enter and Esc: unchanged; they also drop any pending read.
  - After any completion or selection, the cursor moves to the end of the text (C-7).
- **Rationale**: keys are matched as literal key codes inside the input, as the input already does
  for Enter and Esc, so an action bound to Tab in the bindings screen never reaches this input
  (C-15) and no bindings-screen change is needed (Tab is not an editable action, FR-009).
- **Alternatives considered**: new bindable actions (rejected by FR-009 and the out-of-scope list).

## R6 Drawing the candidates (C-1, C-2, C-3, FR-010, SC-007)

- **Decision**: the main layout in `src/ui/render.rs` reserves, between the input row and the key
  summary, `rows = candidate_rows(n, free)` where `free = height − 1 (summary) − notices − message
  lines − 1 (input)` and `R = min(8, free)`. A pure function `candidate_window(n, selected, R)`
  returns the drawn slice and the tail row: all rows when `n ≤ R`; otherwise, when `R ≥ 2`,
  `R − 1` candidates in a window that holds the selected one (or starts at the first) plus
  `+N more`; when `R = 1`, `N candidates`; when `R = 0`, nothing, and the input label becomes
  `Add project path (N): `. Rows are `> name/` or `  name/`, plus ` · added`, cut with the
  existing `truncate_name` (grapheme-safe, `…`) on the name so the suffix stays. The selected row
  also gets the theme's selection style. The rows are taken from the project list area, which
  shrinks.
- **Rationale**: a pure window function is table-tested; the layout only asks it for row counts.
  Reusing `truncate_name` keeps display-width handling consistent with the rest of the screen.
- **Alternatives considered**: a popup over the list (rejected: C-1 says the rows come from the
  list area, and a popup hides context); drawing above the input (rejected: message lines live
  there).

## R7 Key summary and help note (C-14, FR-009)

- **Decision**: `src/ui/keys.rs` gains a summary state for the Add input with a `listing: bool`
  flag, giving `Enter Confirm  Tab Complete  Esc Cancel` and
  `Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel`. Rename keeps the existing
  `SummaryState::Input` text. `src/ui/help_screen.rs` gets one more fixed note with the exact text
  of C-14, as a new `pub const COMPLETION_NOTE: &str` appended by `help_lines` after a blank line
  following `MACOS_NOTE`; the `CONTRACT_LINES` fixture grows by the wrapped note lines.
  `render.rs` picks the summary state from the prompt kind (today `Mode::Input(_) =>
  SummaryState::Input`).
- **Rationale**: Rename and Add share one summary state today; splitting it is the smallest change
  that keeps Rename's text unchanged (FR-016).

## R8 Mouse (C-16, FR-015)

- **Decision**: `App::handle_mouse` (`src/ui/mod.rs`) returns early today when
  `self.mode != Mode::Browse`, when `too_small`, and when `!settings.mouse_enabled`. The first
  early return gains one exception, checked after the `mouse_enabled` test: in `Mode::Input` with
  a `PromptKind::AddPath` prompt whose completion is `Listing`, a `MouseIntent::LeftPress` whose
  row is one of the drawn candidate rows selects that candidate (same code path as the keys).
  `render` records the screen rows of the drawn candidates in a new `App.drawn_candidates`
  (top row + candidate indices), refilled every frame like `App.drawn`; hit testing reuses the
  geometry style of `src/ui/mouse.rs` (`DrawnList`/`hit`). The `+N more` row, the `N candidates`
  row, the wheel, and every other press do nothing; `self.click` stays `None` in the input, so a
  double-click cannot confirm. With the setting off, the existing early return keeps every mouse
  event inert.
- **Rationale**: reuses the existing hit-test pattern; a press never confirms, so there is no
  double-click state to add.

## R9 Platform and safety

- **Decision**: no `cfg(target_os)`. `std::fs::read_dir`, `DirEntry::file_type`, `fs::metadata`,
  and `OsStr::to_str` behave the same on Linux and macOS for this use. The real-directory probe
  test uses `std::os::unix::fs::symlink` like the existing probe tests (both targets are Unix).
  The non-UTF-8 filter is tested with a scripted `RawEntry` built through
  `std::os::unix::ffi::OsStringExt::from_vec`, never on disk (macOS APFS refuses such names).
  No `unsafe`, no `unwrap`/`expect` outside tests, no new crate (`std::sync::mpsc` and
  `std::thread` are in `std`). Completion writes nothing and runs no command (FR-017):
  `tests/architecture.rs` keeps `processes_are_spawned_only_in_process_rs` and
  `files_are_deleted_only_under_src_store_and_workspace_fs` green.
- **Rationale**: Constitution VII; FR-017, FR-018.
