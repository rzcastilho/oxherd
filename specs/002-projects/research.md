# Research: Register and Organize Projects (002)

Phase 0 output for [plan.md](./plan.md). Each entry records a decision, why it was taken, and
what was rejected. Decisions R-01 … R-22 of the walking skeleton
([../001-walking-skeleton/research.md](../001-walking-skeleton/research.md)) still hold; this file
numbers its own decisions P-01 … P-20 and states only what changes or is new.

The Technical Context in `plan.md` had no `NEEDS CLARIFICATION` left after the spec's clarify
session; the open points below are the ones the spec explicitly delegated to the plan ("chosen in
the plan", "the plan decides") plus the technical choices the implementation needs.

## P-01 Saved-state format: bump to version 2

- **Decision**: `CURRENT_VERSION` becomes `2`. A version-2 file holds `next_project_id` and an
  ordered `projects` array. A version-1 file is still accepted: it is read with the version-1
  rules (any field besides `version` is ignored) and loads as zero projects with
  `next_project_id = 1`, without a damaged-state notice and **without being rewritten at load**.
  The first change (add, rename, fold, remove) or a launch re-check that changes a flag writes
  version 2. A file with `version > 2` is `Newer` (launch fails, file untouched).
- **Rationale**: The spec requires that a file written by 001 loads as an empty list; both
  options satisfy that. The version marker is what separates "this field is ignored" (001's
  contract for version 1: "any other field: ignored") from "this field is required and validated"
  (002). Keeping version 1 and starting to validate `projects` would turn a file that 001
  documented as valid (for example `{"version":1,"projects":[1,2]}`, an existing 001 test) into a
  damaged one. With version 2, a 001 binary that meets a 002 file stops at launch with the
  existing "newer version" message instead of silently showing an empty list.
- **Alternatives considered**: (a) stay at version 1 with `#[serde(default)] projects` — rejected,
  it redefines the meaning of an existing version and breaks 001's "unknown fields are ignored"
  contract. (b) Rewrite version-1 files to version 2 at launch — rejected, it writes when nothing
  changed; the spec only requires writes for changes and flag updates.

## P-02 Project identifier

- **Decision**: `ProjectId(u64)`, allocated from `next_project_id` stored in saved state
  (starts at 1, incremented on every add, never decremented, never reused after a removal).
- **Rationale**: Stable and internal (DM-1) with no new crate. Never reusing an id means a later
  slice that refers to a project by id (sessions, logs) cannot confuse a removed project with a
  new one.
- **Alternatives considered**: UUID (`uuid` crate — a new dependency for no gain in a
  single-user file); `max(id) + 1` (reuses the id of the newest project after it is removed);
  the array index (changes on removal, so not stable).

## P-03 Order of addition

- **Decision**: The order of the `projects` array is the order of addition. New projects are
  appended; removal deletes in place; nothing else reorders. No separate `position` field is
  stored.
- **Rationale**: FR-006 asks for "position in order of addition", and FR-001 forbids manual
  reordering, so the array order can never disagree with the addition order. A stored ordinal
  would be redundant data that could become inconsistent in a hand-edited file.
- **Alternatives considered**: a `position` integer per project (needs a uniqueness and
  contiguity rule, plus a damaged-state rule when it is violated).

## P-04 Validation of saved projects at load

- **Decision**: A version-2 file is `Damaged` (existing 001 handling: renamed aside, defaults
  loaded, notice shown) when its body does not deserialize, or when any of these holds:
  `next_project_id` is 0; a project id is 0 or `>= next_project_id`; two projects share an id;
  a path is not absolute; two paths are equal after Unicode lower-casing; a name fails the
  display-name rules (P-09) or differs from its own trim. The damaged reason names the offending
  entry, for example `projects[2]: path duplicates projects[0] ("/home/u/api")`.
- **Rationale**: The in-memory invariants (unique id, unique path key) are what every operation
  relies on; refusing to run with them broken is the conservative choice, and the damaged copy
  keeps the user's data. It reuses an existing, tested path rather than inventing repair rules.
- **Alternatives considered**: silently drop invalid entries (loses data without telling the
  user); repair in place (guesses which duplicate to keep).

## P-05 Path interpretation pipeline

- **Decision**: One pure function `interpret_path(text, &PathContext, &dyn DirProbe)` runs the
  spec's steps in order and returns either a `ValidPath { canonical: String, repository: bool }`
  (repository detection, P-08, is its last step) or a `PathError`
  variant, one per inline error ([contracts/add-project-path.md](./contracts/add-project-path.md)):
  1. `str::trim()` (Unicode whitespace, so a pasted trailing newline goes).
  2. Empty → `Empty`.
  3. Any `char::is_control()` (exactly Unicode category Cc) → `ControlCharacters`.
  4. `~` or `~/…` → `HOME` joined with the rest. `HOME` comes from `LaunchEnv` (captured once in
     `main`, R-01); if it is unset, empty, or relative → `HomeUnavailable`. `~other`, `$VAR`,
     globs, and quotes are left as typed.
  5. Relative → joined to the launch directory captured in `LaunchEnv` at startup; if
     `std::env::current_dir()` failed at startup → `LaunchDirUnavailable`.
  6. `DirProbe::canonicalize` (`std::fs::canonicalize`, i.e. `realpath`) → `Unresolvable` with the
     OS message verbatim.
  7. `DirProbe::metadata` must be a directory → else `NotADirectory`;
     `DirProbe::list` (`read_dir` and read the first entry) must succeed → else `Unlistable` with
     the OS message.
  8. `Path::to_str()` on the canonical path → `None` gives `NotUtf8`.
- **Rationale**: One ordered function keeps the spec's numbered rules testable one by one.
  `std::fs::canonicalize` gives absolute, symlink-resolved, `.`/`..`-free paths on both platforms
  without a crate. Reading the first entry (not only opening) proves "listing its entries
  succeeds" also for a directory that opens but fails on `getdents`.
- **Alternatives considered**: `dunce`/`path-clean` crates (lexical cleaning would not resolve
  symlinks, so a symlink to a registered directory would not be found as a duplicate); shell-like
  expansion (`shellexpand` crate — the spec forbids variable expansion).
- **Note on step 8 ordering**: the UTF-8 check runs after the directory checks so a non-UTF-8
  directory that does not exist reports "cannot open" (the more useful message). A non-UTF-8
  directory that exists reports "cannot be stored".

## P-06 Injected filesystem for validation and detection

- **Decision**: A small `DirProbe` trait (`canonicalize`, `metadata_is_dir`, `list`,
  `git_entry`) with `StdDirProbe` for production and a scripted fake in unit tests that returns
  any `io::Error` at any step. Integration tests use the real filesystem.
- **Rationale**: The clarify session requires the permission-denied text to be verified on every
  runner, including root (where mode `000` does not deny). Injecting the error makes the message
  test independent of the user; the real-filesystem test asserts the root behavior when running
  as root (same "bypassed" pattern as `store::tests::read_only_parent_fails`).
- **Alternatives considered**: only real-filesystem tests (cannot reach permission errors as
  root); a general VFS crate (far more than four calls need).

## P-07 Duplicate detection

- **Decision**: `PathKey = canonical.to_lowercase()` (std Unicode lower-casing). A candidate is a
  duplicate when its key equals the key of any registered project. The stored path is the
  canonical path as the OS returned it at first registration and is never rewritten. The notice
  shows the **stored** path of the existing project and its current name.
- **Rationale**: Constitution IV and the clarify answer fix lower-casing on both platforms. The
  same key is checked at load (P-04), so the invariant holds in memory and on disk. Showing the
  stored path tells the user which entry they already have, even when they typed a different
  spelling.
- **Alternatives considered**: case folding with full Unicode case-fold tables (needs a crate;
  the spec says "lower-casing"); platform-dependent comparison (the spec rejects it, and it would
  need a `cfg` outside `platform.rs`).
- **Platform note for tests**: on a case-insensitive macOS volume, `api` and `API` are one
  directory; on Linux they are two. The duplicate test creates `API` only when the creation
  succeeds and expects the same outcome (the `api` group is selected) on both, so expected output
  is platform-neutral (SC-008).

## P-08 Repository detection

- **Decision**: `is_repository(dir) = DirProbe::git_entry(dir)`, which is
  `fs::symlink_metadata(dir/.git)` and then, if it is a symlink, `fs::metadata`; true when the
  final entry is a directory or a regular file. `NotFound` → false. Any other error at add time →
  false ("no isolation", the conservative value: no worktree will ever be attempted); at launch
  re-check any error, or a project directory that is missing or not a directory, keeps the stored
  flag. No process is spawned, no file is written.
- **Rationale**: The spec's assumption ("contains a `.git` entry, directory or file") covers
  ordinary repositories and linked worktrees (`.git` file). Only the top level qualifies
  because only `dir/.git` is examined. Reading metadata cannot modify the directory (FR-022).
- **Alternatives considered**: `git rev-parse --show-toplevel` (spawns git, depends on git
  configuration and `safe.directory`, slower at 50 projects, and would accept subdirectories
  unless compared); the `git2`/`gix` crates (large dependencies for a one-entry check).

## P-09 Display-name rules

- **Decision**: `validate_name(text) -> Result<String, NameError>`: trim (Unicode whitespace);
  empty → `Empty`; any `char::is_control()` → `ControlCharacters`; `chars().count() > 255` →
  `TooLong { length }`. Default name: `Path::file_name()` of the canonical path as UTF-8, or `/`
  when there is none (the root). A default name longer than 255 characters is not possible on the
  supported file systems (component limit 255 bytes).
- **Rationale**: Mirrors the clarify answer exactly; `chars()` counts Unicode scalar values.
- **Alternatives considered**: grapheme counting (needs `unicode-segmentation`; the spec says
  scalar values).

## P-10 Session counts behind a provider

- **Decision**: `trait SessionCounts { fn counts(&self, project: ProjectId) -> StatusCounts; }`
  in a new module `src/session_counts.rs`. `StatusCounts` has five `u32` fields in the order
  Starting, Working, Waiting, Idle, Exited and `total() -> u64`. Production uses `NoSessions`
  (all zero). Tests implement the trait (for example 3 Working for one project). Counts are read
  when drawing and when Remove is pressed and again when `y` confirms; they are never stored.
- **Rationale**: The clarify answer fixes the shape so the sessions slice only swaps the
  provider. Re-reading at `y` keeps the "zero sessions" rule true even when a later provider
  changes between `X` and `y`.
- **Alternatives considered**: a `sessions` field in saved state (forbidden: "Saved state MUST NOT
  store session counts").

## P-11 Change protocol: write first, then apply

- **Decision**: Every change builds the next `ProjectList` as a new value, serializes the full
  saved state, and hands it to a `StateSink`. The App replaces its list only when the sink
  reports that the new file was committed. `FileSink` wraps `write_atomic` and records the last
  step its hook saw:
  - error before `Renamed` → `SaveError { committed: false }`: nothing applied; add/rename keep
    the input open with the inline save error; fold/remove show the save-failed notice.
  - error after `Renamed` (only the directory flush can fail there) → `committed: true`: the
    change **is** applied (memory must match the file that is now on disk), and an
    `unconfirmed save` notice says the change may be lost if the machine stops before the next
    save.
- **Rationale**: FR-017 ("written before shown as done") plus constitution III (the rename is the
  commit point of the atomic protocol). Without the `committed` distinction, a directory-flush
  failure would leave the screen showing the old list while the disk holds the new one, and the
  next launch would surprise the user.
- **Alternatives considered**: apply in memory and then write (violates FR-017); ignore all
  directory-flush errors (contradicts 001's contract, which fails on them).
- **Test hook**: `FileSink::with_hook` takes the same `FnMut(WriteStep) -> io::Result<()>` hook as
  `write_atomic`, so SC-004 tests stop every operation after every step.

## P-12 App state split: pure state plus injected services

- **Decision**: `App` stays a plain value (`Clone`, `PartialEq`, `Debug`) holding notices,
  bindings, the project list, selection, scroll offset, and the current mode
  (`Browse` / `Input` / `ConfirmRemove`). Collaborators live in a separate `Services` value:
  `sink: Box<dyn StateSink>`, `counts: Box<dyn SessionCounts>`, `dirs: Box<dyn DirProbe>`,
  `paths: PathContext`, `location: StateLocation` (for message paths). `handle_event` and `render`
  take `&mut Services` / `&Services`.
- **Rationale**: Keeps 001's tests that compare `App` values and clone it; collaborators stay
  injectable per constitution II.
- **Alternatives considered**: trait objects inside `App` (loses `Clone`/`PartialEq`, breaks
  existing tests); generics on `App` (spreads type parameters through `run` and `main`).

## P-13 Selection, scrolling, and list widget

- **Decision**: Selection is an `Option<usize>` index into the project list (`None` with no
  projects). The list area shows one row per project (no session rows exist yet, so folded and
  unfolded groups both take one row). A stored `offset` scrolls minimally: if the selected row is
  above the window it becomes the first row; if below, the last row; otherwise unchanged; the
  offset is also clamped so the window never extends past the last project. Rendering does the
  clamp with `&mut App` (the run loop already owns `&mut App`).
- **Rationale**: Minimal scrolling is what users expect from list UIs and is deterministic. A
  hand-rolled offset (a few lines) keeps the header text fully under our control for truncation
  and the selection marker.
- **Alternatives considered**: ratatui `List` + `ListState` (works, but its highlight handling
  adds style and spacing rules we would have to pin in tests); a stateless offset derived from
  the selection only (the view jumps when moving up).

## P-14 Selection marker and fold glyphs (no colors)

- **Decision**: Each header row starts with a two-column selection marker (`> ` selected,
  two spaces otherwise), then the fold indicator `▾` (U+25BE, unfolded) or `▸` (U+25B8, folded),
  then a space. No colors, no reverse video.
- **Rationale**: 001 uses no styles, and `TestBackend::assert_buffer_lines` compares styles too;
  a text marker keeps every expected screen a list of plain strings and also works on terminals
  without color. Both triangles are East-Asian-Width "neutral", so `unicode-width` (used by
  ratatui) and terminals agree on one column.
- **Alternatives considered**: reverse-video highlight (style in snapshots, invisible in
  `capture-pane` text for e2e tests); `+`/`-` (reads as "add/remove" next to Add/Remove keys).

## P-15 Header line layout and truncation

- **Decision**: Header = `marker + fold + " " + name + tail`, where
  `tail = "  Starting {s}  Working {w}  Waiting {a}  Idle {i}  Exited {e}"`, then
  `"  no isolation"` if not a repository, then `"  no sessions · {key} New session"` when the
  total is zero (`{key}` from the bindings, `n`). Segments are separated by two spaces like the
  key summary. If the line is wider than the list area, the name is cut to
  `available - 1` columns plus `…` (`available = width - 4 - width(tail)`); if fewer than two
  columns are available the name becomes `…`; then the line is clipped at the right edge. Widths
  use `Span::width()` (Unicode width), so wide characters are measured correctly and never split.
- **Rationale**: Implements the clarify answer's order and "truncate name first, then clip".
- **Alternatives considered**: abbreviated labels (`S0 W0 …`) — rejected, the spec asks for each
  count "with its label".

## P-16 Text input

- **Decision**: A small `TextInput { text: String, cursor: usize }` (cursor in characters) in
  `src/ui/input.rs`: insert printable characters (key `Char(c)` whose modifiers are `NONE` or
  `SHIFT`), `Backspace`, `←`/`→`, insert a paste event's text. The input row shows a prompt
  (`Add project path: ` or `Rename project: `) and the text; when the text does not fit, the
  visible window scrolls so the cursor stays visible. The terminal cursor is placed at the input
  cursor with `Frame::set_cursor_position` (ratatui shows it for that frame and hides it when no
  input is open).
- **Rationale**: The required editing set is tiny; `tui-input`/`tui-textarea` crates would add a
  dependency for five operations.
- **Alternatives considered**: `tui-input` crate (justification fails constitution VI "minimal").

## P-17 Bracketed paste

- **Decision**: `TerminalControl` gains `enable_bracketed_paste` / `disable_bracketed_paste`
  (crossterm `EnableBracketedPaste` / `DisableBracketedPaste`). Open order becomes: panic hook →
  raw mode → alternate screen → hide cursor → enable bracketed paste. Restore order: disable
  bracketed paste → leave alternate screen → raw mode off → show cursor. `Event::Paste` inserts
  into an open input and is ignored otherwise.
- **Rationale**: Without bracketed paste, terminals deliver pasted text as key presses, so a
  pasted newline would confirm the input mid-paste and the spec's "paste event" never arrives.
- **Alternatives considered**: no bracketed paste (pasting `~/code/api\n` happens to work, but a
  path with an embedded newline would confirm partway).

## P-18 Launch-time repository re-check

- **Decision**: New step 5a in `run_launch`, after `load_or_create` and before tool detection:
  for each project, if `DirProbe::metadata_is_dir(path)` succeeds and is true, recompute
  `is_repository`; if any flag changed, save once through the sink. Save failure (before commit)
  → keep the re-detected flags in memory and queue the `RecheckSaveFailed` notice; launch
  continues. Missing or uninspectable directories keep their flag and never fail launch.
- **Rationale**: FR-018 as clarified. It runs only on the filesystem (no git), so 50 projects cost
  50–100 `stat` calls, well inside the 1 s budget.
- **Alternatives considered**: re-check on every draw (unneeded I/O on the event path).

## P-19 Launch directory capture

- **Decision**: `LaunchEnv` gains `launch_dir: Option<PathBuf>`, filled in `main` from
  `std::env::current_dir().ok()` together with the existing variables. `PathContext` is built
  from `LaunchEnv` (`home` only when absolute and non-empty).
- **Rationale**: R-01 keeps all process-environment reads in `main`; tests set the launch
  directory as a value instead of changing the test process's working directory (which would race
  between parallel tests).
- **Alternatives considered**: calling `current_dir()` at confirm time (global state, racy in
  tests, and changes meaning if the process ever changes directory).

## P-20 Verification strategy and budgets

- **Decision**:
  - Unit tests (in `src/`) for every pure rule: path pipeline with the fake `DirProbe`, name
    rules, header formatting and truncation, key routing per mode, selection and scrolling,
    store load/validation/migration, `FileSink` commit semantics.
  - In-process integration tests (`tests/projects.rs`) drive `App` + `Services` with real temp
    directories, real `git init` / `git worktree add` repositories, a real `FileSink` in a temp
    state directory, and `TestBackend`; "restart" is a fresh `run_launch` on the same temp
    environment. They cover US1–US3 scenarios, SC-002, SC-003 (random-free scripted sequences),
    SC-004 (every operation × every `WriteStep`), and SC-005 (directory snapshot before/after).
  - `tests/tui_e2e.rs` gains one end-to-end flow in a throwaway tmux pane: add a project by typed
    keys and one by `tmux paste-buffer -p` (bracketed), quit, relaunch, see both headers.
  - `tests/budgets.rs` (SC-006): launch to first screen with 50 seeded projects ≤ 1 s (existing
    tmux harness); in-process key handling + render at 50 projects ≤ 100 ms for the slowest of
    the navigation, fold, and rename keys (fold and rename include a real `fsync`ed write to a
    temp directory).
  - `tests/architecture.rs` gains: file-deletion calls (`remove_file`, `remove_dir`,
    `remove_dir_all`) appear only under `src/store/` (FR-016), and the dependency list is
    unchanged.
- **Rationale**: Constitution II: deterministic, exit-code-decided, no human and no real agent.
  Using `git` in tests is allowed (test code, temporary repositories) and proves that real
  repositories and linked worktrees are detected; production code still never runs git.
- **Alternatives considered**: property-based tests with `proptest` (new dev dependency; scripted
  sequences cover SC-003's stated operations).

## Dependencies

No new crate, runtime or dev. Everything above uses `std`, `ratatui` (and its re-exported
crossterm), `serde`, `serde_json`, `rustix`, and `tempfile`. `tests/architecture.rs`'s
`dependencies_are_exactly_the_planned_set` stays as it is.
