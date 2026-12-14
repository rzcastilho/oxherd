# Feature Specification: Register and Organize Projects

**Feature Branch**: `feature/002-projects`

**Created**: 2026-12-14

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/002-projects.md (id 002, projects). Use SPECIFY_FEATURE_DIRECTORY=specs/002-projects. Use GIT_BRANCH_NAME=feature/002-projects — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

Resolved by the clarify reviewer. "Source" items come from the constitution, the macro-spec, or the walking skeleton (001). "Default" items are conventional choices recorded under constitution Principle I ("settle ambiguity by an explicit assumption and proceed with the conservative option"). No item needed a human decision.

- Q: Where do per-project session counts come from in this slice, given that sessions do not exist yet and the Remove refusal must be tested with three sessions? → A (source: DM-1 has no count attribute, DM-2 links sessions to a project; constitution II "inject behind traits"; default for the mechanism): Session counts are derived, never stored on the project. The project list reads, for each project, a count per status (Starting, Working, Waiting, Idle, Exited) from a session-count provider. In this slice the production provider returns zero for every status of every project. Tests inject a fake provider (for example 3 Working sessions for one project) to exercise the header counts and the Remove refusal. Saved state gains no session or count fields in this slice. A later slice replaces the provider with the real session records.
- Q: What are the default keys, and what does the key summary show? → A (source: FR-9.8, 001 FR-003/FR-004; default for the exact keys): On the main screen: `a` Add project; `↑`/`↓` and `k`/`j` move the selection; `f` Fold/unfold the selected group; `r` Rename the selected project; `X` (Shift+x) Remove the selected project (upper case so a slip of the finger does not start a removal); `q` Quit (unchanged); `Ctrl+C` quits from every screen, including open inputs and confirmations, discarding any pending input and writing nothing. The New session key shown in empty headers is `n`; in this slice pressing `n` does nothing. The key summary (bottom line, left-aligned, entries separated by two spaces) reads exactly `a Add project  q Quit` when there are no projects, and `a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` when there is at least one project. While a text input is open it reads `Enter Confirm  Esc Cancel`; while the Remove confirmation is showing it reads `y Remove  any other key Cancel`. Keys only act on key press events. `F`, `R`, `A`, `x` and other unlisted keys do nothing on the main screen.
- Q: How do the text inputs (path, rename) behave? → A (default): One-line input shown above the key summary. Printable characters insert at the cursor; `Backspace` deletes before the cursor; `←`/`→` move the cursor; `Enter` confirms; `Esc` cancels and closes the input with nothing changed. A paste event inserts the pasted text at the cursor (paste is still ignored when no input is open). `Tab` does nothing (no path completion in this slice). `q` typed in an input is text, not Quit. The rename input opens pre-filled with the current display name; the path input opens empty.
- Q: How is the entered path interpreted before validation? → A (default; source for case handling: constitution IV): (1) Trim surrounding whitespace, including a trailing newline from a paste. (2) Empty result → inline error. (3) Any remaining control character (Unicode category Cc) → inline error "path contains control characters". (4) Expand a leading `~` only when the text is exactly `~` or starts with `~/`; `~other` is taken literally. No environment variables (`$HOME`), globs, or quotes are expanded or stripped. (5) Resolve a relative path against the manager's launch directory. (6) Canonicalize (absolute, symlinks resolved, `.`/`..` and trailing separators removed); a canonicalization error (not found, permission denied, name too long, not a directory component) is an inline error with the operating-system message verbatim. (7) The canonical path must name a directory, and listing its entries must succeed; otherwise inline error. (8) A canonical path that is not valid UTF-8 → inline error "path cannot be stored", because saved state is UTF-8 JSON (001 state-store contract).
- Q: How is a duplicate detected, and does case matter? → A (source: constitution IV "treat names that differ only by letter case as the same name"; default for the comparison): Two projects are the same when their canonical paths are equal after Unicode lower-casing, on both Linux and macOS. The stored path is the canonical path exactly as the operating system returned it at the first registration. On Linux, if `/tmp/x/api` is registered and the user adds an existing, different directory `/tmp/x/API`, the manager selects the `api` group and adds nothing.
- Q: What happens on a duplicate add? → A (source: J-1 alternate path; default for the feedback): The input closes, the existing group becomes the selected row (its fold state is unchanged), the list scrolls to it, and a notice reads `<path> is already registered as "<name>"; selected it`. The notice disappears at the next key press other than Quit, like the damaged-state notice in 001. This is not an error and writes nothing.
- Q: What are the rules for a display name? → A (default): The entered name is trimmed of surrounding whitespace before validation and storage. It is rejected with an inline error (input stays open, old name kept) when it is empty, contains a control character (Unicode category Cc), or is longer than 255 Unicode scalar values after trimming. Any other Unicode text is accepted, including wide characters (NFR-6.2). The default name is the final component of the canonical path; when the path has no final component (the filesystem root), the default name is `/`. Submitting the current name unchanged closes the input and writes nothing.
- Q: What does a group header show, and in what order? → A (source: FR-1.3, EC-2.2, EC-2.7; default for the order): In order: a fold indicator (distinct glyphs for folded and unfolded, chosen in the plan), the display name, the five counts in the order Starting, Working, Waiting, Idle, Exited each with its label (zeros included), the marker `no isolation` when the project is not a repository, and `no sessions · n New session` when all counts are zero. The header always fits on one line: the name is truncated with an ellipsis first; if the line still does not fit, it is clipped at the right edge. Nothing wraps. "no sessions" and the key appear on the header line, so they are visible folded or unfolded.
- Q: How does the Remove confirmation work, and what do the messages say? → A (source: EC-5.7, 001 error message standard; default for the keys): `X` on a project with zero sessions shows a confirmation: `Remove project "<name>" from oxherd? Files in <path> are not touched.` Only `y` confirms; every other key (including `n`, `Enter`, `Esc`) cancels and changes nothing. `X` on a project with one or more sessions shows no confirmation and a refusal notice: `Cannot remove "<name>": it has <N> session(s). Nothing was changed. Delete its sessions first.` with correct singular/plural (`1 session`, `3 sessions`). The refusal notice disappears at the next key press other than Quit.
- Q: What happens to the selection and the viewport? → A (default): At launch the first project header is selected; with no projects there is no selection. Selection is not persisted. A newly added project becomes selected; rename and fold keep the selection; after removal the selection moves to the next header, or to the previous one if the removed project was last. When the list is taller than the available rows, it scrolls so the selected header is always visible.
- Q: What if writing saved state fails during add, rename, fold, or remove? → A (source: constitution III/IV all-or-nothing spirit, FR-021; default for the behavior): The change is not applied: the in-memory list stays as it was before the action. For add and rename, the input stays open with its text intact and the error shown inline. For fold and remove, an error notice is shown. Each message states what failed, that the project list was left unchanged, and the next action (free space or fix permissions on the shown path, then retry), with the operating-system message verbatim beneath.
- Q: What does the launch-time repository re-check write? → A (source: DM-1 "re-checked at launch"; default for the write): After loading saved state, the manager re-detects the repository flag of each project whose directory can be inspected. If at least one flag changed, it writes saved state once. If that write fails, the manager keeps the re-detected flags in memory for this run, shows an error notice, and continues to the main screen. A directory that is missing or cannot be inspected keeps its stored flag.
- Q: How are unreadable-directory checks automated when the test container runs as root (root bypasses permission bits)? → A (source: constitution I/II; default for the method): The permission-denied case is covered in two ways. A test sets mode `000` on a temporary directory and asserts the inline error; when the process runs as root, this test asserts the root behavior (directory accepted) instead of failing. Separately, the validation logic is unit-tested against an injected filesystem error, so the inline-error text is verified on every runner.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Register a repository as a project (Priority: P1)

A developer opens the manager for the first time and sees the empty list with the hint "Add a project to begin". They trigger **Add project**, type or paste a directory path, and confirm. The manager checks that the directory exists and is readable, detects whether it is a git repository, and adds it as a project named after the directory. The project appears as an unfolded group at the bottom of the list, ready to hold sessions in later slices.

**Why this priority**: Without a registered project there is nowhere for an agent to live. Every later slice (sessions, workspaces, status) hangs off a project. This is the smallest slice that makes the main screen useful.

**Independent Test**: Launch the manager against a temporary state directory and a temporary directory tree. Feed the Add project key and the path as key events, render to an in-memory terminal, and assert the new group header, its name, and the persisted saved state.

**Acceptance Scenarios**:

1. **Given** the list is empty, **When** the user adds `~/code/api` and the directory exists, **Then** a group named "api" appears, unfolded, at the bottom of the list, and the "Add a project to begin" hint is gone.
2. **Given** the add-project input is open, **When** the user enters a path that does not exist, **Then** an inline error appears next to the input, the input stays open with the typed text intact, and no project is added.
3. **Given** a project for `~/code/api` is already registered, **When** the user adds the same path again (or `~/code/api/`, a symlink to it, or a spelling that differs only by letter case), **Then** the input closes, no duplicate is created, the existing group becomes the selected row, and the notice `<path> is already registered as "api"; selected it` is shown.
4. **Given** the user adds a directory that is not a git repository, **When** the project appears, **Then** its header is marked "no isolation".
5. **Given** the add-project input is open, **When** the user presses `Esc`, **Then** the input closes and nothing is added or written.
6. **Given** two projects were added in order A then B, **When** the manager is restarted, **Then** both appear again in that order with their names and repository flags intact.

---

### User Story 2 - See and fold projects (Priority: P2)

The main screen is one list of project headers. Each header shows the project name and a count of sessions per status (all zero in this slice). A project with no sessions shows "no sessions" and the New session key. The user moves the selection between headers and folds or unfolds a group; the folded state survives a restart.

**Why this priority**: Registering projects is useless if the list cannot be read or navigated, but this story depends on Story 1 to have anything to show.

**Independent Test**: Seed saved state with several projects (some folded, one non-repository), launch, render to an in-memory terminal, and assert header content, selection movement, and fold toggling; restart against the same state and assert fold state is restored.

**Acceptance Scenarios**:

1. **Given** a project with no sessions, **When** the main screen renders, **Then** its header shows the name, a zero count for every status, "no sessions", and the New session key.
2. **Given** an unfolded group is selected, **When** the user triggers Fold, **Then** the group shows as folded, its header still shows the status counts, and the folded state is written to saved state.
3. **Given** a folded group is selected, **When** the user triggers Fold again, **Then** the group is unfolded.
4. **Given** a project was folded before the manager exited, **When** the manager is launched again, **Then** that project appears folded.
5. **Given** three projects, **When** the user moves the selection down past the last header, **Then** the selection stays on the last header (no wrap), and moving up from the first header leaves it on the first.
6. **Given** a project name longer than the available width, **When** the list renders, **Then** the name is truncated with an ellipsis and never wrapped.

---

### User Story 3 - Rename and remove projects (Priority: P3)

The developer can change a project's display name (it defaults to the directory name) and can remove a project they no longer use. Removal is allowed only when the project has no sessions, and it never touches files on disk.

**Why this priority**: Both are housekeeping. The feature is usable without them, but the list would become cluttered or mislabeled with no way to fix it.

**Independent Test**: Seed saved state with two projects and inject a fake session-count provider that reports zero sessions for one and three sessions for the other (sessions are created in a later slice), then drive rename and remove through key events and assert list content, saved state, and that the directory on disk is unchanged.

**Acceptance Scenarios**:

1. **Given** a project is selected, **When** the user triggers Rename and enters a new non-empty name, **Then** the header shows the new name and the new name persists across a restart.
2. **Given** the rename input is open, **When** the user submits an empty or whitespace-only name, a name with a control character, or a name longer than 255 characters after trimming, **Then** an inline error appears, the input stays open, and the old name is kept.
3. **Given** a project with no sessions is selected, **When** the user triggers Remove and presses `y`, **Then** the group disappears, other projects keep their relative order, and the directory on disk and its contents are untouched.
4. **Given** a project holding three sessions is selected, **When** the user triggers Remove, **Then** no confirmation is shown, the manager shows `Cannot remove "<name>": it has 3 sessions. Nothing was changed. Delete its sessions first.`, and removes and writes nothing.
5. **Given** the Remove confirmation is showing, **When** the user presses any key other than `y` (including `n`, `Enter`, `Esc`), **Then** the project stays and saved state is unchanged.
6. **Given** the last project is removed, **When** the list renders, **Then** the empty-list hint "Add a project to begin" is shown again and the key summary reads `a Add project  q Quit`.
7. **Given** the rename input is open (pre-filled with the current name), **When** the user presses `Esc`, **Then** the input closes and the name and saved state are unchanged.

---

### Edge Cases

- **Path is a file, not a directory**: treated like a nonexistent directory for acceptance purposes — inline error, input stays open, nothing added.
- **Directory exists but is not readable**: inline error naming the path and the operating-system reason; input stays open.
- **Empty or whitespace-only path**: inline error; input stays open.
- **Path with `~`, trailing slash, `.` or `..` segments, a symlink to an already-registered directory, or a spelling that differs only by letter case**: normalized before the duplicate check, so all of them select the existing group instead of creating a duplicate.
- **Relative path**: resolved against the directory the manager was launched from.
- **Surrounding whitespace or a trailing newline from a paste**: trimmed before validation.
- **`~other`, `$HOME/...`, or a quoted path**: taken literally (no user lookup, no variable expansion, no quote stripping); usually results in a "not found" inline error.
- **Path containing control characters, or whose canonical form is not valid UTF-8**: inline error; input stays open; nothing added.
- **Filesystem root (`/`)**: accepted if readable; default display name is `/`.
- **More projects than fit on screen**: the list scrolls so the selected header is always visible.
- **Two directories with the same name in different parents** (for example `~/a/api` and `~/b/api`): both are accepted with the same default display name; the path is the unique key. The user can rename either.
- **Directory name or display name very long**: truncated with an ellipsis in the header; the full name is kept.
- **Terminal too small for the list**: follows the layout behavior defined in the walking skeleton and the product's empty/layout rules; this slice adds no new minimum size.
- **Saved state written by the previous slice (version marker only, no projects)**: loads as zero projects without a damaged-state notice.
- **Saved state is damaged or from a newer version**: handled by the walking skeleton's rules; this slice adds no new handling.
- **Directory is inside a git repository but is not its top level**: not a repository for this feature's purposes; marked "no isolation".
- **Project directory later disappears**: out of scope here (handled by the resilience slice). At launch the manager does not fail; an unavailable directory leaves the stored repository flag unchanged.
- **A project's session count is greater than zero**: possible only through later slices or an injected test provider (counts are never stored in saved state); Remove refuses and names the count.
- **Saved-state write fails during add, rename, fold, or remove**: the change is not applied; add/rename keep the input open with an inline error, fold/remove show an error notice; the list stays as it was.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The main screen MUST show a single flat list of projects, each rendered as a foldable group header, in order of addition (oldest first, newest last). It MUST NOT offer manual reordering or nested grouping.
- **FR-002**: The user MUST be able to trigger **Add project** (`a`) from the main screen, which opens an empty one-line path input. The input MUST accept typed text and paste events, MUST cancel on `Esc` with nothing changed, MUST confirm on `Enter`, and MUST stay open with its text intact when validation fails. `Tab` does nothing (no completion).
- **FR-003**: On confirm, the manager MUST verify that the canonical path names an existing directory whose entries the current user can list, and MUST detect whether that directory is a git repository (its top level, not a subdirectory of one).
- **FR-004**: Before validation and storage the manager MUST, in order: trim surrounding whitespace; reject empty text and text containing control characters (Unicode category Cc); expand a leading `~` only when the text is `~` or starts with `~/` (no `~user`, environment-variable, glob, or quote handling); resolve relative paths against the launch directory; canonicalize (absolute, symlinks resolved, `.`/`..` and trailing separators removed); and reject a canonical path that is not valid UTF-8. Each rejection is an inline error.
- **FR-005**: A project's display name MUST default to the final component of its canonical path (`/` for the filesystem root) and MUST be editable through Rename (`r`), whose input opens pre-filled with the current name. The submitted name MUST be trimmed of surrounding whitespace and MUST be rejected inline when empty, when it contains a control character, or when it is longer than 255 Unicode scalar values. Display names are not required to be unique. Submitting the unchanged name writes nothing.
- **FR-006**: A project MUST record: a stable internal identifier, display name, canonical path, whether it is a git repository, whether it is folded, and its position in order of addition. The path MUST be unique across projects, where two paths are the same when they are equal after Unicode lower-casing (on both Linux and macOS). Saved state MUST NOT store session counts.
- **FR-007**: When the path is already registered, the manager MUST NOT add a duplicate or write saved state, MUST close the input, MUST select the existing group (its fold state is left unchanged) and scroll it into view, and MUST show the notice `<path> is already registered as "<name>"; selected it`, which disappears at the next key press other than Quit.
- **FR-008**: A newly added project MUST be unfolded, MUST appear at the bottom of the list, and MUST become the selected row.
- **FR-009**: Each group header MUST show, on one line and in this order: a fold indicator, the project name, and a count with its label for each status in the order Starting, Working, Waiting, Idle, Exited (zeros included). Counts come from an injected session-count provider; in this slice the production provider reports zero for every status.
- **FR-010**: A project whose counts are all zero MUST show `no sessions · n New session` on its header line, after the counts and any `no isolation` marker. The key is displayed only; pressing `n` does nothing in this slice.
- **FR-011**: A project that is not a git repository MUST be accepted and MUST show the marker `no isolation` on its header, after the counts.
- **FR-012**: The user MUST be able to move the selection up and down across project headers with `↑`/`k` and `↓`/`j` (no wrap at either end) and fold or unfold the selected group with `f`. A folded group MUST still show its status counts. At launch the first header is selected; selection is not persisted. When the list is taller than the available rows it MUST scroll so the selected header is visible. Header text that does not fit MUST truncate the name with an ellipsis first and then clip at the right edge; it MUST never wrap.
- **FR-013**: The folded state of each project MUST persist across manager restarts.
- **FR-014**: The user MUST be able to remove the selected project with `X` only when it has zero sessions, after the confirmation `Remove project "<name>" from oxherd? Files in <path> are not touched.` Only `y` confirms; any other key MUST cancel and leave everything unchanged. After removal the selection moves to the next header, or the previous one if the removed project was last.
- **FR-015**: When the selected project has one or more sessions, Remove MUST show no confirmation and MUST be refused with the notice `Cannot remove "<name>": it has <N> session(s). Nothing was changed. Delete its sessions first.`, using `1 session` / `<N> sessions` correctly. The notice disappears at the next key press other than Quit.
- **FR-016**: Removing a project MUST NOT create, modify, or delete any file or directory outside the manager's own saved state.
- **FR-017**: Projects, including their names, paths, repository flags, folded state, and order, MUST persist across manager restarts, using the walking skeleton's saved-state mechanism (atomic writes, owner-only permissions, preserve-aside on damage). Every change (add, rename, fold, remove) MUST be written before the manager shows it as done. When the write fails, the change MUST NOT be applied in memory either: add and rename keep their input open with the text intact and an inline error; fold and remove show an error notice.
- **FR-018**: At launch, the manager MUST re-check the repository flag of each project whose directory can be inspected and, if at least one flag changed, write saved state once. A directory that is missing or cannot be inspected MUST leave the stored flag unchanged and MUST NOT prevent launch. If the launch write fails, the manager MUST keep the re-detected flags in memory, show an error notice, and continue to the main screen.
- **FR-019**: With no projects, the main screen MUST show the "Add a project to begin" hint and the Add project key. With one or more projects the hint MUST NOT be shown.
- **FR-020**: The one-line key summary MUST read exactly `a Add project  q Quit` with no projects; `a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit` with one or more projects; `Enter Confirm  Esc Cancel` while a text input is open; and `y Remove  any other key Cancel` while the Remove confirmation is showing. `q` and `Ctrl+C` keep their 001 behavior on the main screen; `Ctrl+C` also quits from inputs and confirmations, discarding pending input and writing nothing; `q` typed in an input is text. Default keys MUST be identical on Linux and macOS and deliverable by common terminals without extra configuration.
- **FR-021**: Every user-facing error MUST state what failed, what was left unchanged, and the next available action, with underlying system messages shown verbatim beneath. This applies to inline input errors, refused removals, and failures to write saved state.
- **FR-022**: Detecting whether a directory is a git repository MUST NOT modify the directory, and the manager MUST NOT run any other action on a project's directory in this slice.
- **FR-023**: The manager MUST NOT crash on any input to Add project, including extremely long paths, control characters, non-text path bytes, and a directory that disappears between validation and storage; each case yields an inline error or a successful add.
- **FR-024**: All behaviors above MUST be verifiable by automated checks decided by exit code, using temporary directories and temporary git repositories, with no person, no real terminal, no real agent tool, and no network.

### Key Entities *(include if feature involves data)*

- **Project**: A registered directory the developer works in. Attributes: stable identifier; display name (editable, defaults to the directory name); canonical directory path (unique across projects, compared without regard to letter case); whether it is a git repository (detected on add, re-checked at launch); whether its group is folded (persisted); position in order of addition. Derived: whether the directory currently exists (used by a later slice). A project is removable only when it has zero sessions.
- **Project group**: The visual unit on the main screen for one project: a header (name, per-status session counts, "no isolation" marker, "no sessions" and New session key when empty) followed, in later slices, by the project's sessions when unfolded.
- **Session count by status**: For each project, the number of sessions in each of Starting, Working, Waiting, Idle, Exited. Derived, never stored: read from an injected session-count provider that reports all zeros in production in this slice and is faked in tests. The shape is fixed now so later slices only swap the provider.
- **Saved state (extended)**: The walking skeleton's per-user saved state, now also holding the ordered list of projects. A version-1 file that holds only the marker loads as an empty project list.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A developer can register a project, from triggering Add project to seeing its group, in under 10 seconds and with no more than one path entry.
- **SC-002**: The four stated acceptance scenarios (nonexistent path, duplicate path, adding `~/code/api`, refusing to remove a project with three sessions) pass as automated checks in 100% of runs.
- **SC-003**: After any sequence of add, rename, fold, and remove operations followed by a restart, the list is identical (same projects, names, order, fold state, repository flags) in 100% of automated runs.
- **SC-004**: An interruption injected at every step of a saved-state write during add, rename, fold, or remove leaves the previous valid state readable in 100% of automated runs.
- **SC-005**: Removing a project leaves the project's directory and every file in it byte-for-byte unchanged in 100% of automated runs.
- **SC-006**: With 50 registered projects the main screen stays interactive within 1 second of launch and key feedback stays within 100 milliseconds.
- **SC-007**: Every inline error and refusal in the stated scenarios contains what failed, what was left unchanged, and what to do next.
- **SC-008**: The same automated checks pass on Linux in the `autonomous` build container and on the CI macOS runner, with no platform-specific expected output for user-visible behavior.

## Assumptions

- **Scope**: This slice does not create sessions and does not handle a project directory that disappears later (the resilience slice). New session is shown only as a key hint; the Waiting flag on folded groups has nothing to flag until sessions exist and is delivered with them.
- **Repository detection**: A directory is a repository when it contains a `.git` entry (directory or file, so linked worktrees count). Subdirectories of a repository are not repositories. Detection reads the filesystem and does not require running git.
- **Path normalization**: The stored path is the canonical absolute path (symlinks resolved), exactly as the operating system returned it at first registration. Per constitution IV, the duplicate check compares paths after Unicode lower-casing on both Linux and macOS, so two existing Linux directories that differ only by letter case cannot both be registered; the second add selects the first.
- **Display names**: Duplicate display names are allowed because the path is the identity. Names are limited to 255 Unicode scalar values after trimming; display truncation handles names wider than the screen.
- **Remove confirmation**: A one-key confirmation (`y` confirms, any other key cancels) protects against accidental removal. This is a conservative default; the source description is silent on confirmation.
- **Selection after changes**: After removing a project the selection moves to the next header, or to the previous one if the removed project was last. With no projects left there is no selection.
- **Key bindings**: Default keys are fixed in the Clarifications and FR-020 (`a`, `↑`/`k`, `↓`/`j`, `f`, `r`, `X`, `n` shown only, `q`, `Ctrl+C`). Settings-driven remapping arrives in a later slice.
- **Saved state**: Projects are stored in the existing saved-state file. The plan decides whether this needs a version bump; either way a file written by the walking skeleton must load as an empty project list.
- **Environment**: Single developer on Linux or macOS using one manager instance per per-user state directory, as defined by the walking skeleton. Tests use temporary directories and temporary git repositories and redirect the state location with `HOME` / `XDG_STATE_HOME`.
- **Out of autonomous scope**: Subjective review of the look of group headers and macOS terminal behavior beyond the CI runner are not tasks in this feature.
