# Research: Workspaces and State Under One Home Folder

**Feature**: `specs/019-workspaces-worktrees-under-oxherd-worktr/spec.md` | **Date**: 2026-12-17

The spec's two clarification sessions settled every product question: the hash, the branch and
folder formats, the legacy layout, the state folder, the copy, the launch order, the error texts,
and the diagnostics line. The Technical Context had no open unknowns left after reading the code. The decisions below settle how the feature fits the existing code. Each has a rationale and
the rejected alternatives.

## Code facts this research relies on

Read on 2026-12-17 at commit `bf4eaa0`.

- `src/workspace/mod.rs` holds `ROOT_SUFFIX = "-oxherd"`, `BRANCH_PREFIX = "oxherd/"`,
  `workspace_root(project) -> Option<PathBuf>` (`<parent>/<dirname>-oxherd`),
  `workspace_path(project, name)`, `branch_name(name) -> "oxherd/<name>"`,
  `Workspace::matches(project, name)` (load check), and `Workspace::session_name()`, which strips
  the prefix from the branch (FR-004 forbids that).
- `Unavailable::NoParent` exists only because `workspace_root` needs a parent. It is the last check
  of `check_availability`. Its reason line is tested in `src/workspace/mod.rs`,
  `src/ui/render.rs` (about lines 4581, 4627), and `src/ui/mod.rs` (about line 10116).
- `GitOp::{UnmergedCount, CreateBranch, AddWorktree, DeleteBranch}` in `src/workspace/git.rs` take
  the **session name** and call `branch_name(name)` themselves. A legacy workspace whose branch is
  `oxherd/<name>` and a new one whose branch is `oxherd/<name>-<hash>` cannot both be served by
  rebuilding the branch from the name.
- `src/workspace/remove.rs` and `src/workspace/inspect.rs` call `workspace.session_name()` only to
  pass it to those `GitOp`s and to `branch_name`.
- `src/workspace/create.rs`: `CreatePlan { project, name }`, `Ledger { project, name, root,
  target, branch, root_created, target_existed, branch_created, worktree_added }`,
  `CreateStep::{Availability, Collision, SharedFolder, Branch, Worktree}`. The rollback removes
  `ledger.root` with `remove_empty_dir` only when `root_created`.
- `src/workspace/collision.rs::find_collision(name, branches, worktrees, root_state,
  parent_entries, entries, target)` formats the branch itself as `{BRANCH_PREFIX}{name}` and derives
  `root` and `parent` from `target`.
- `src/store/mod.rs`: `CURRENT_VERSION = 12`. `validate_isolation` compares
  `workspace.path` to `workspace_path(project.path, session.name)` and the branch to
  `format!("oxherd/{}", session.name)`. This is the only production `oxherd/` literal outside
  `src/workspace/mod.rs` today. `load(state_file)` has no access to any path other than the file.
  `StateLocation::new(dir)` gives `state.json`, `state.json.tmp`, and `oxherd.lock` in `dir`.
  `prepare_dir` creates the folder with `0700` (exact, after the umask) or removes group and other
  bits from an existing one, then checks write and search access.
- `src/store/atomic.rs::write_atomic(dir, name, bytes, hook)` writes `<name>.tmp` with mode `0600`,
  flushes, renames, and flushes the folder.
- `src/platform.rs::state_dir_for(os, env)` resolves `$XDG_STATE_HOME/oxherd` or
  `~/.local/state/oxherd` (Linux) and `~/Library/Application Support/oxherd` (macOS). It is the only
  file with `cfg(target_os` (guard `target_os_cfg_is_only_in_platform_rs`).
- `src/launch.rs::run_launch`: step 1 session host probe, step 2 state directory, step 3 instance
  guard, step 4 terminal check, step 5 load. `Services.location` carries the `StateLocation` into
  the UI. `src/ui/mod.rs` (about line 3437) builds the `CreatePlan`.
- `src/diagnostics.rs::file_locations(location)` gives the `saved state:` and `activity log:` lines
  from `location.state_file` and `activity::file::log_path(&location.dir)`.
- `src/error.rs`: `LaunchError::StateDirUndetermined { detail }` (`cannot determine the per-user
  state directory`) and `StateDirUnusable { path, source }` (`cannot use the state directory
  <path>`). Every launch error exits with status 1.
- `Cargo.toml` `[dependencies]` is `ratatui`, `rustix`, `serde`, `serde_json`, fixed by the guard
  `dependencies_are_exactly_the_planned_set`. No SHA-256 implementation is in `Cargo.lock`.
  `[dev-dependencies]` is `tempfile` only and no guard fixes it.
- `tests/architecture.rs` has `production_sources()` (each file cut at its first `#[cfg(test)]`)
  and `strip_line_comments`, which is exactly the scan FR-020 describes.
- `tests/common/mod.rs` builds `TempEnv` with `HOME` and an unset `XDG_STATE_HOME`, and helpers
  that build legacy-layout worktrees (`<parent>/api-oxherd/<name>`, about lines 2141 to 2500).

## R-01: SHA-256 implementation

**Decision**: A small in-crate SHA-256 (FIPS 180-4) in the new file `src/workspace/sha256.rs`,
`pub fn digest(bytes: &[u8]) -> [u8; 32]`. It is tested against the FIPS 180-4 / NIST CAVS vectors
(`""`, `"abc"`, the 448-bit and 896-bit messages, and one million `a`), the three spec reference
values, and messages of every length from 0 to 130 bytes (all padding boundaries). The `sha2` crate
is added as a **dev-dependency only**. It is the independent oracle that FR-020 asks for: the unit
tests compare `digest` with it over those lengths, and the integration tests compute the expected
hash with it, never with the code under test.

**Rationale**: The hash names a folder and a branch. It is not a security boundary, and the input
is one short path. Constitution VI asks for minimal dependencies with a justification each. The
`sha2` crate pulls `digest`, `block-buffer`, `crypto-common`, `generic-array` or `hybrid-array`,
`typenum`, `cpufeatures`, and `cfg-if` into the shipped binary for about 70 lines of
straightforward code. Known-answer tests and a differential test against `sha2` remove the
correctness risk of hand-written code. The dev-dependency never reaches the binary, and it gives
FR-020 an oracle that does not share code with the implementation.

**Alternatives considered**:

- `sha2` as a normal dependency: correct, but it adds 7 or more transitive crates to the shipped
  binary, and the guard `dependencies_are_exactly_the_planned_set` would change. The integration
  test would then compute the "independent" hash with the same crate as the code under test.
- `git hash-object`: it uses SHA-1 (or SHA-256 only in SHA-256 repositories), it needs git, and a
  repository format must not change a folder name.
- Shelling out to `sha256sum` or `shasum -a 256` in tests: a host tool dependency that differs on
  Linux and macOS (Constitution I and VII).
- Another hash (FNV, `std::hash`): the spec fixes SHA-256 and its reference values. `DefaultHasher`
  is not stable across Rust releases.

## R-02: Where names are built (FR-003, FR-012, FR-020)

**Decision**: `src/workspace/mod.rs` owns every derivation:

- `ProjectHash::of(project: &Path) -> ProjectHash`: 8 lower-case hex characters of
  `digest(project.to_string_lossy().to_lowercase().as_bytes())`. Project paths are valid UTF-8
  (002), so the lossy conversion never replaces anything.
- `project_folder(worktrees, project) -> PathBuf`: `<worktrees>/<final component or "">-<hash>`.
- `worktree_path(worktrees, project, name) -> PathBuf`: `project_folder(..)/<name>`.
- `branch_name(name, &ProjectHash) -> String`: `oxherd/<name>-<hash>`. This is the only formatter.
- `layout_matches(path: &str, branch: &str, worktrees, project, name) -> bool`, and
  `Workspace::matches(&self, worktrees, project, name)`, which delegates to it: true when the
  record equals the new layout or the legacy layout exactly, as text. The legacy layout is built by two private functions,
  `legacy_path(project, name)` (`<parent>/<dirname>-oxherd/<name>`, `None` without a parent) and
  `legacy_branch(name)` (`oxherd/<name>`). Nothing outside the load check calls them.

`workspace_root`, `workspace_path`, `Workspace::session_name`, and the one-argument `branch_name`
are removed. `BRANCH_PREFIX` stays in `mod.rs` and is used by `collision.rs` only for rule 1 (a
branch equal to `oxherd`, written as `BRANCH_PREFIX.trim_end_matches('/')`).

**Rationale**: One file owns both layouts, so the source guard of FR-020 can allow exactly one
file. The store only compares. The legacy builder is private, so no new code can create a legacy
name.

**Alternatives considered**:

- Saving the hash as its own field in `state.json`: it duplicates what the saved branch and path
  already hold, and it is a schema change the spec does not ask for.
- Keeping the legacy matcher in the store: FR-012 requires it in `src/workspace/mod.rs`, and the
  store would then spell `oxherd/`.

## R-03: Git operations take the branch, not the name (FR-003, FR-004, FR-011)

**Decision**: `GitOp::UnmergedCount`, `CreateBranch`, `AddWorktree`, and `DeleteBranch` take
`branch: &str` instead of `name: &str`. `argv` passes it as is (`--exclude=<branch>`,
`branch --no-track <branch> <base>`, `worktree add <path> <branch>`, `branch -D <branch>`).
`create` passes `ledger.branch` (built once by `branch_name`). `remove` and `inspect` pass
`workspace.branch` (saved). `rollback` passes `ledger.branch`. `Workspace::session_name` is
deleted, and `Remaining::Branch.name` is `workspace.branch`.

**Rationale**: This is the only way a legacy record and a new record can both be removed and
inspected with their saved branch, and it makes "never recompute" true by construction: no git
call can build a branch name. The argument vectors stay allow-listed: the branch text always comes
from `branch_name` at creation or from a record that passed the load check.

**Alternatives considered**:

- Keeping `name` and adding a `legacy: bool` flag: it recomputes the name on every call, which is
  what FR-003 forbids, and it puts layout knowledge into `git.rs`.

## R-04: Worktrees root reaches creation through `CreatePlan`

**Decision**: `CreatePlan` gains `worktrees: PathBuf`. The UI fills it from
`services.location.worktrees` (R-06). `Ledger::for_plan` computes, once:

- `hash = ProjectHash::of(&plan.project)`;
- `root = project_folder(&plan.worktrees, &plan.project)` (the per-project folder);
- `target = root/<name>`;
- `branch = branch_name(&plan.name, &hash)`.

`Ledger.root` keeps its name and meaning "the folder this attempt may create and roll back".
`Ledger.worktrees` is added so that creation can make the root, and `Ledger.worktrees_created`
records whether this attempt made it (R-11).

**Rationale**: The gateway stays free of environment lookups, so tests choose the root per call.
The ledger already records the derived values once, and the workspace is built from it.

**Alternatives considered**:

- A `worktrees` field on `GitWorkspaces`: hidden state in the gateway, and every fake would need it
  too. The UI already holds `Services.location`.
- Reading `HOME` in the workspace module: it breaks R-01 of 001 (only `main` reads the
  environment) and Constitution VII (paths resolve in `src/platform.rs`).

## R-05: Collision pre-check over the worktrees root (FR-005, FR-008)

**Decision**: `find_collision(name, branch, branches, worktrees, root_state, parent_entries,
entries, target)` takes the branch to check (from the ledger) instead of formatting it. Rules:

1. A local branch equal to `oxherd` (case-insensitive).
2. A local branch equal to `branch` or starting with `branch/` (case-insensitive).
3. The per-project folder `<worktrees>/<dirname>-<hash>` exists and is not a folder.
4. An entry of `<worktrees>` that equals the per-project folder name after lower-casing and is not
   that same folder (the existing case-insensitive-volume rule is kept).
5. An entry of the per-project folder equals the session name (case-insensitive).
6. git has a worktree registered at the target (canonical comparison).

`root` and `parent` are still derived from `target`, so they are now the per-project folder and the
worktrees root. In `attempt`, `parent_entries` is the listing of `<worktrees>`, or empty when
`<worktrees>` is absent (`entry_kind` is `Absent`). An unreadable `<worktrees>` is the existing
`the folder <path> could not be read` collision-step failure.

**Rationale**: The pure function and its texts stay. Only its inputs change, so the existing unit
tests carry over with new paths.

**Alternatives considered**:

- Dropping rule 4 because the hash already separates projects: the spec keeps it (clarification
  "What happens to the collision checks of 004?"), and it guards a case-sensitive volume where two
  spellings differ only by case.

## R-06: The `~/.oxherd` location and `StateLocation`

**Decision**:

- `src/platform.rs` gets `oxherd_home(env) -> Result<PathBuf, String>`, which is
  `absolute_var("HOME", env.home)?.join(".oxherd")`. It is the same on both OSes, so it has no
  `cfg`. The `Err` text is today's (`HOME is not set`, `HOME is empty`,
  `HOME is not an absolute path: <value>`).
- `state_dir_for` is renamed `legacy_state_dir(os, env) -> Option<PathBuf>`, with exactly today's
  rules. `None` is returned when `HOME` is unusable and no absolute `XDG_STATE_HOME` applies.
- `StateLocation::new(root)` now takes the `~/.oxherd` folder. It gains `root`, keeps
  `dir = root/state` and the three file names inside `dir`, and gains `worktrees = root/worktrees`.
  It is the one place that joins `state` and `worktrees`. Its 21 call sites (tests and
  `src/launch.rs`) pass a root.
- `prepare_dir(location)` runs the existing `prepare` on `root`, then on `dir`. A failure is
  `StateDirUnusable { path }` naming the folder that failed. `worktrees` is not created at launch
  (FR-009).

**Rationale**: All path resolution stays in `src/platform.rs` (Constitution VII). The store keeps
the files' names. The worktrees root lives next to the state folder, so the diagnostics line and
creation read one value.

**Alternatives considered**:

- `StateLocation::new(dir)` unchanged plus a separate `worktrees` argument everywhere: the two
  values would travel separately and could disagree in tests.
- Keeping `$XDG_STATE_HOME` for the new location: the spec rejects it (FR-015).
- An `OXHERD_HOME` override: rejected by the spec (YAGNI).

## R-07: Copying the old state (FR-016, FR-017)

**Decision**: New `store::import_legacy(location, legacy_dir: Option<&Path>) ->
Result<Option<PathBuf>, LaunchError>`:

1. If `location.state_file` exists (`symlink_metadata` succeeds), return `Ok(None)` without
   touching the legacy folder.
2. If `legacy_dir` is `None` or `<legacy_dir>/state.json` is not a regular file (`fs::metadata`,
   so a symbolic link to a file counts), return `Ok(None)`.
3. Read the old bytes and write them with `write_atomic(&location.dir, "state.json", ..)`.
4. On any error, remove a leftover `state.json.tmp` (best effort; `src/store/` may delete files),
   and return `LaunchError::StateCopyFailed { from, to_dir, source }`.
5. On success, return `Ok(Some(from))`.

`run_launch` calls it after the terminal check and before `load_or_create`, as the new step 4a.
This keeps the order of FR-016 (resolve, prepare, guard, copy, load), and a launch that stops at
the terminal check still reads no saved state. The old bytes are never parsed: version, damage, and
newer-version handling are left to the normal load (clarification "In what order…").

**Rationale**: `write_atomic` already gives temp, `0600`, flush, rename, and folder flush, so an
interrupted copy leaves no `state.json`, and the next launch copies again. Holding the guard means
two launches never copy at once. The old folder is opened read-only, so its bytes are unchanged
(SC-006).

**Alternatives considered**:

- Moving (`rename`) the old file: it deletes data an older build relies on, and it fails across
  file systems.
- Copying the activity log and damaged copies too: the spec excludes them.
- Copying before the terminal check: a launch from a non-terminal would then write state, against
  the existing launch rule that it reads no saved state.

## R-08: Saved-state format 13 and load validation (FR-012, FR-013)

**Decision**: `CURRENT_VERSION = 13`. There is no schema change. Version 12 goes through the
existing default arm with version 13, and every older arm stays. `load(state_file, worktrees)` and
`SavedState::validate(&self, worktrees)` gain the worktrees root, and `load_or_create` passes
`location.worktrees`. `validate_isolation` replaces its two comparisons with one call to the new free function
`workspace::layout_matches(path: &str, branch: &str, worktrees, project_path, name) -> bool`,
which compares the stored text directly (`StoredWorkspace` holds strings, R-02).
`Workspace::matches` delegates to it. A mismatch gives the reason `sessions[<i>]: "workspace" (path "<p>", branch "<b>")
matches neither the current nor the earlier layout`, with no `oxherd/` literal in the store. Both
layouts are accepted for every version from 4 on.

**Rationale**: Raising the version stops older builds from loading a file that holds new-layout
records. A version-12 build sees version 13 as "written by a newer version" and leaves the file
untouched. Accepting both layouts in every version is the simplest rule that satisfies FR-011 and
FR-012, and a version-12 file can only hold legacy records anyway.

**Alternatives considered**:

- Accepting the new layout only in version 13 files: one extra version branch with no user-visible
  benefit, because a version-12 file holding a new-layout record cannot be produced by any build.
- Not raising the version: an older build would see new-layout records as damaged, rename the file
  aside, and lose every session. That is worse than the "newer version" stop.

## R-09: Error texts (FR-017)

**Decision**: In `src/error.rs`:

- `StateDirUndetermined`: failed `cannot determine the oxherd folder ~/.oxherd`. The unchanged,
  next, and detail lines are as today.
- `StateDirUnusable`: failed `cannot use the oxherd folder <path>`. The unchanged and next lines are
  as today.
- New `StateCopyFailed { from: PathBuf, to_dir: PathBuf, source: io::Error }`:
  - failed `cannot copy the saved state from <from> to <to_dir>`;
  - unchanged `<from> was not changed and no saved state was written to <to_dir>`;
  - next `check that <to_dir> can be written and has free space, then run oxherd again`;
  - detail is the OS error text, and `source()` returns it. The exit status is 1, like every
    launch error.

**Rationale**: The texts are the ones fixed by the spec. The three-part shape is the 001 contract.

**Alternatives considered**: Reusing `StateUnusable` for the copy: its unchanged line does not say
that the old file is untouched, which FR-017 requires.

## R-10: Availability without a parent (FR-007)

**Decision**: Delete `Unavailable::NoParent`, its reason line, and the last check of
`check_availability`. Do not add an "unknown home" reason. Launch fails before any form can open
when `HOME` is unusable (Edge Cases, first bullet). A home folder that disappears later makes
creation fail at the project-folder step with the usual summary.

**Rationale**: A variant that can never be produced is dead code, and `-D warnings` would flag an
unconstructed variant.

**Alternatives considered**: An `Unavailable::NoHome` variant: unreachable, as explained above.

## R-11: Creation steps and rollback (FR-009)

**Decision**: `CreateStep::SharedFolder` is renamed `CreateStep::ProjectFolder`. After the
collision pre-check, `attempt`:

1. creates `<worktrees>` with `fs.create_dir` when it is `Absent` and sets
   `ledger.worktrees_created = true`. `~/.oxherd` exists from launch, so one level is enough.
2. creates the per-project folder when it is `Absent` and sets `ledger.root_created = true`.

Then come the branch and the worktree, as today. Both folders use the default mode
(`create_dir`). A failure of either folder step is `ProjectFolder` with
`the folder <path> could not be created`. Rollback keeps the 004 order and adds one last step:
worktree, partial target, branch, `remove_empty_dir(root)` only if `root_created`, then
`remove_empty_dir(<worktrees>)` only if `worktrees_created`. `remove` never touches `root`,
`<worktrees>`, or `~/.oxherd`.

**Rationale**: It keeps the 004 ledger and the rollback order, and a failed attempt leaves no
folder it made (Constitution IV, FR-009, SC-007). A root that existed before the attempt is never
removed, and `remove_empty_dir` cannot remove a root that holds another project's folder.

**Alternatives considered**:

- `create_dir_all` for both folders: it would hide which level this attempt made, so the rollback
  could not tell what to remove.
- Not recording the worktrees root: a failed first attempt would leave an empty
  `~/.oxherd/worktrees`, a partial folder that SC-007 forbids.
- Creating the root at launch: the spec keeps launch free of worktree folders (FR-009), and
  `fresh_home_writes_only_under_home_oxherd` asserts `worktrees` is absent after launch.

## R-12: Diagnostics line (FR-019)

**Decision**: `FileLocations` gains `worktrees: PathBuf` (`location.worktrees`). `lines()` appends
`  worktrees: <path>` after the activity log line. Nothing is opened or checked.

**Rationale**: It is built from the same `StateLocation` value creation uses, as FR-019 requires.

**Alternatives considered**: Computing it in the diagnostics module from `HOME`: two sources for
one path.

## R-13: Verification of FR-020

**Decision**:

1. **Source guard**: `tests/architecture.rs::branch_prefix_spelled_only_in_workspace_mod`. For
   every `.rs` file under `src/` except `workspace/mod.rs`, it cuts the text at the first
   `#[cfg(test)]` line, drops `//` comment text, and collects `file:line` for each line that
   contains `oxherd/`. It fails listing them. A self-check in `scanner_helpers_behave` feeds it a
   violating sample. A second guard, `oxherd_home_named_only_in_platform`, allows the `".oxherd"`
   literal only in `src/platform.rs`.
2. **Behavior guard**: `tests/workspaces.rs::every_created_branch_matches_the_name_and_hash`. With a
   temporary `HOME` and real git, it creates sessions through these paths:
   - the form;
   - a failed attempt (a planted worktree-registration collision, then removed) followed by a
     retry;
   - two projects whose folders are both named `app` in different parents;
   - two folders of one repository (`git worktree add` of a second checkout, registered as a
     second project).

   After each path, it lists `refs/heads/oxherd/` in every repository (`git for-each-ref`), and it
   asserts that every branch equals `oxherd/<name>-<hex8>`, where `hex8` comes from the `sha2`
   dev-dependency over the lower-cased project path.

**Rationale**: This is the scan the spec spells out. The behavior test uses an oracle that does not
share code with `src/workspace/sha256.rs`.

**Alternatives considered**: Asserting through `Workspace.branch` only: that checks the record, not
what git actually holds.

## R-14: Earlier specs and tests (FR-021)

**Decision**: These earlier specs get a dated "Superseded by 019" note and corrected text, with no
other rewrites:

- 001 `spec.md` FR-013 and `contracts/state-store.md` "Location";
- 004 `spec.md` (layout, branch, `NoParent`), `data-model.md` (`Workspace.path`,
  `Workspace.branch`), `contracts/git-gateway.md` (argv with the branch), and
  `contracts/state-store.md` (validation);
- 015 `contracts/diagnostics-view.md` (the third file line).

These tests are updated:

- the workspace unit tests (`mod.rs`, `create.rs`, `collision.rs`, `remove.rs`, `inspect.rs`,
  `git.rs`, `fake.rs`), the store, platform, launch, error, and diagnostics tests;
- the UI tests that build `CreatePlan`, use `NoParent`, or show `oxherd/<name>` (render snapshots
  keep legacy-shaped fixtures where they model a saved record);
- `tests/common/mod.rs` (`state_dir`, the new-layout worktree helpers, the residue check);
- `tests/workspaces.rs`, `tests/state_store.rs`, `tests/launch_cli.rs`, `tests/tui_e2e.rs`,
  `tests/machine_restart.rs`, `tests/missing_projects.rs`, `tests/activity_log.rs`, and
  `tests/exited_output.rs`, wherever they name the old state folder or the old layout.

**Rationale**: FR-021 requires it. Notes keep the history readable.

**Alternatives considered**: Rewriting the earlier specs fully: it loses the record of what those
features shipped.

## Out of autonomous scope

Running the build on physical macOS hardware is covered by the CI `macos-latest` runner, not by a
task. Release notes that tell users to close an older build before upgrading (spec Assumptions)
are an operator action outside the run. Nothing else needs a person.
