---

description: "Task list for Workspaces and State Under One Home Folder (019)"
---

# Tasks: Workspaces and State Under One Home Folder

**Input**: Design documents from `/specs/019-workspaces-worktrees-under-oxherd-worktr/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/workspace-naming.md,
contracts/oxherd-home.md, contracts/state-store.md, quickstart.md

**Tests**: Required. Constitution II is test-first and the plan fixes a test map
([quickstart.md](./quickstart.md) §2). In every phase, the test tasks come first and MUST fail
(compile error or assertion) before the implementation tasks that follow them. Test names are the
names of quickstart §2. Exceptions (recorded in plan.md, Complexity Tracking, and below): guard and
contract tests of behavior that an earlier phase of this same list already built, and regression
tests of behavior the code already has, pass when written. They are marked "passes on arrival".

**Organization**: grouped by user story. US1, US2, and US3 are P1; US4 and US5 are P2. All tasks run
in the `autonomous` container with no person, no real terminal, and no network beyond the one-time
fetch of the `sha2` dev-dependency (Constitution I). Tests set `HOME` through `LaunchEnv` or the
child process environment, never with `std::env::set_var`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5 (user stories of spec.md)
- Unit tests live in the `#[cfg(test)] mod tests` of the named file. Integration tests live in the
  named `tests/*.rs` file.
- Citations `data-model.md` + `Entity.field` point to the canonical definition. The constraint is
  not restated here.
- Rust note: signature changes (`branch_name`, `GitOp`, `CreatePlan`, `find_collision`, `load`,
  `StateLocation::new`) break callers until every caller is updated. Within a phase, finish all the
  tasks of the group before running `cargo build --all-targets`. The crate MUST compile and the
  suite MUST pass at each **Checkpoint**.

## Path Conventions

Single crate: `src/` (library plus binary) and `tests/` at the repository root, as in plan.md
"Project Structure".

---

## Phase 1: Setup

**Purpose**: the one new dependency, and a known-green baseline

- [X] T001 Add the test-only oracle `sha2 = "0.10"` under `[dev-dependencies]` in `Cargo.toml` (not
      under `[dependencies]`) and let `Cargo.lock` update; confirm the guard
      `dependencies_are_exactly_the_planned_set` in `tests/architecture.rs` still passes unchanged
- [X] T002 Run the baseline gates (`cargo fmt --check`, `cargo clippy --all-targets --all-features
      -- -D warnings`, `cargo test --all-targets`) and confirm all exit 0 before any change

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: the hash primitive and the move of oxherd's own files to `~/.oxherd`. Every story needs
the worktrees root that `StateLocation` carries, and the existing tests must keep passing with the
state in the new place.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [X] T003 [P] Create `src/workspace/sha256.rs` with a stub `pub fn digest(bytes: &[u8]) -> [u8; 32]`
      (returns zeros) and its tests `fips_180_4_known_answers` (`""`, `"abc"`, the 448-bit
      `abcdbcde…nopq` message, one million `a`; digests in contracts/workspace-naming.md §1) and
      `matches_sha2_for_every_length_up_to_130` (differential against the `sha2` dev-dependency);
      add `mod sha256;` to `src/workspace/mod.rs`. Tests MUST fail.
- [X] T004 Implement `digest` in `src/workspace/sha256.rs` (FIPS 180-4, safe integer operations
      only: `wrapping_add`, `rotate_right`; no `unsafe`, no `unwrap`/`expect`) so the T003 tests pass
      (R-01)
- [X] T005 [P] Write tests in `src/platform.rs` for `oxherd_home(env)` (`HOME` unset, empty,
      relative, and absolute give the texts of research R-06 and `$HOME/.oxherd`; `XDG_STATE_HOME`
      has no effect: `oxherd_home_ignores_xdg_state_home`, `oxherd_home_*_names_home`) and for
      `legacy_state_dir(os, env) -> Option<PathBuf>` on `Os::Linux` and `Os::MacOs` with exactly the
      old rules (`XDG_STATE_HOME` only when set, non-empty, and absolute; `~/.local/state/oxherd`;
      `~/Library/Application Support/oxherd`; `None` when no base applies; see data-model.md
      "Legacy location"). Tests MUST fail.
- [X] T006 Implement `oxherd_home` (no `cfg`; `absolute_var("HOME", ..)?.join(".oxherd")`) and rename
      `state_dir_for` to `legacy_state_dir` returning `Option<PathBuf>` in `src/platform.rs`. The
      text `".oxherd"` appears only in this file.
- [X] T007 [P] Write tests in `src/store/mod.rs` for the new `StateLocation`: names of `root`, `dir`
      (`root/state`), `state_file`, `temp_file`, `lock_file`, and `worktrees` (`root/worktrees`);
      `prepare_creates_root_and_state_0700` (both `0700`, `worktrees` not created); an existing
      `root` or `dir` loses group and other bits; a failure is `StateDirUnusable` naming the folder
      that failed. Cite `data-model.md` `StateLocation.root`, `StateLocation.dir`,
      `StateLocation.worktrees`. Tests MUST fail.
- [X] T008 Change `StateLocation` in `src/store/mod.rs`: add `root` and `worktrees`, make
      `StateLocation::new(root)` the one place that joins `state` and `worktrees`, and make
      `prepare_dir(location)` prepare `root` and then `dir` (`StateLocation.root`,
      `StateLocation.dir`, `StateLocation.worktrees` of `data-model.md`; modes per FR-014). Update
      the `StateLocation::new` calls inside this file's own tests.
- [X] T009 Update `run_launch` in `src/launch.rs`: step 2 resolves `platform::oxherd_home` and builds
      `StateLocation::new(root)`; the guard is the one in the new state folder (FR-018); update the
      `LaunchEnv` doc comment. The home-undetermined error text stays as today until T045.
- [X] T010 [P] Update the remaining `StateLocation::new` call sites (found with
      `grep -rn "StateLocation::new" src tests`) to pass a `~/.oxherd`-shaped root: `src/diagnostics.rs`,
      `src/ui/testing.rs`, `src/store/sink.rs`, `src/store/guard.rs`, `tests/budgets.rs`
- [X] T011 Update `tests/common/mod.rs`: `state_dir` returns `$HOME/.oxherd/state`, `TempEnv` still
      sets `HOME` and leaves `XDG_STATE_HOME` unset, and the drop-time residue check also fails on a
      stray `.oxherd` folder outside the test `TempDir`. Keep the legacy-layout worktree helpers
      (they serve US3).
- [X] T012 [P] Update every existing test that plants or reads state at the old per-OS folder so it
      uses `$HOME/.oxherd/state`: `tests/tui_e2e.rs`, `tests/state_store.rs`, `tests/launch_cli.rs`,
      `tests/machine_restart.rs`, `tests/missing_projects.rs`, `tests/activity_log.rs`,
      `tests/exited_output.rs`, `tests/state_recovery.rs`. (New copy and error tests are US4.)

**Checkpoint**: `cargo build --all-targets` and `cargo test --all-targets` pass with oxherd's own
files under `~/.oxherd/state`; workspace behavior is still the old layout.

---

## Phase 3: User Story 1 - Same repository in two folders, same session name (Priority: P1) 🎯 MVP

**Goal**: new isolated sessions get the branch `oxherd/<session name>-<project hash>` and a
worktree at `~/.oxherd/worktrees/<project folder name>-<hash>/<session name>`, computed once at
creation in one place, saved, and used by every later operation. Two folders or clones of one
repository can use one session name.

**Independent Test**: register one repository through two folders, create `fix-login` in each with a
temporary `HOME`; both succeed, the branches differ, and each equals
`oxherd/fix-login-<sha2 oracle hash of its own lower-cased path>`.

Branch and path come from the same `Ledger::for_plan`, so this phase carries the whole creation
core (names, git argument, ledger, collision input, project-folder step, load check). US2 then
proves and finishes the location behavior. US1 and US2 are both P1 and ship together.

### Tests for User Story 1 ⚠️ (write first; they MUST fail)

- [X] T013 [US1] Add new-layout helpers to `tests/common/mod.rs`: the expected hash computed with
      the `sha2` dev-dependency over the lower-cased project path (never with crate code), the
      expected worktree path under `$HOME/.oxherd/worktrees`, and a helper that makes a second
      checkout of one repository with `git worktree add`. Legacy helpers stay.
- [X] T014 [P] [US1] Tests in `src/workspace/mod.rs`: `project_hash_reference_values` (`/work/app` and
      `/Work/App` → `70467eff`, `/home/dev/code/api` → `46dad666`; always 8 characters of
      `[0-9a-f]`, `data-model.md` `ProjectHash.(inner)`); the builders `project_folder`,
      `worktree_path`, `branch_name(name, &hash)` with the example of contracts/workspace-naming.md
      §2 (`Fix-Login` keeps its case) and the project at `/` (`-<hash>`); `layout_matches_*` for the
      current layout, the earlier layout, a mixed record, a foreign record, and a different `HOME`
      text (the six rows of contracts/state-store.md §4), citing `data-model.md` `Workspace.path`
      and `Workspace.branch`
- [X] T015 [P] [US1] Tests in `src/workspace/collision.rs` for the new signature
      `find_collision(name, branch, branches, worktrees, root_state, parent_entries, entries,
      target)`: rules 1 to 6 of contracts/workspace-naming.md §3 over the new paths,
      `a_legacy_branch_does_not_block_the_hashed_branch`, and
      `a_user_branch_equal_to_the_hashed_name_is_refused`. Summary texts are unchanged.
- [X] T016 [P] [US1] Tests in `src/workspace/git.rs`: the argv of `CreateBranch`, `AddWorktree`,
      `DeleteBranch`, and `UnmergedCount` carries the given `branch` text as in
      contracts/workspace-naming.md §4 (`GitOp` rows of `data-model.md`); the guard
      `workspace_never_names_forbidden_git_ops` stays green
- [X] T017 [P] [US1] Tests in `src/workspace/create.rs`:
      `the_ledger_computes_branch_and_path_once_from_plan` (`Ledger.worktrees`, `Ledger.root`,
      `Ledger.target`, `Ledger.branch` of `data-model.md`; `CreatePlan.worktrees` is an input), the
      step `ProjectFolder` creates the worktrees root (`Ledger.worktrees_created`) and the project
      folder (`Ledger.root_created`), and the created `Workspace` holds the same path and branch
- [X] T018 [P] [US1] Tests in `src/workspace/remove.rs`: a legacy record (`oxherd/<name>`) and a new
      record (`oxherd/<name>-<hash>`) each remove their own saved branch (the argv carries
      `workspace.branch`), and `Remaining::Branch.name` is the saved branch
- [X] T019 [P] [US1] Tests in `src/workspace/inspect.rs`: the unmerged count uses the saved branch for
      a legacy and a new record
- [X] T020 [P] [US1] Tests in `src/store/mod.rs`: `workspace_record_accepts_current_and_earlier_layouts`
      and `mixed_or_foreign_workspace_record_is_damaged` with the reason text of
      contracts/state-store.md §2 (`load(state_file, worktrees)`)
- [X] T021 [P] [US1] Integration tests in `tests/workspaces.rs` (real git, temporary `HOME`, private
      tmux sockets; scenario A of quickstart): the same name in two folders of one repository
      succeeds with two different branches that match the oracle; the same name in two clones;
      a duplicate name in one project is refused as before and nothing is created; `Fix-Login`
      keeps its case in the branch and the hash is lower-case

### Implementation for User Story 1

- [X] T022 [US1] In `src/workspace/mod.rs` add `ProjectHash` (`ProjectHash::of`, `Display`),
      `project_folder`, `worktree_path`, the new `branch_name(name, &hash)` (the only formatter of
      `oxherd/`), the private `legacy_path` and `legacy_branch`, `layout_matches`, and
      `Workspace::matches` delegating to it. Remove `Workspace::session_name` (FR-004). Keep
      `workspace_root`, `workspace_path`, and `Unavailable::NoParent` for now (US2 removes them).
      Cite `data-model.md` `ProjectHash.(inner)`, `Workspace.path`, `Workspace.branch`.
- [X] T023 [US1] In `src/workspace/git.rs` make `GitOp::{UnmergedCount, CreateBranch, AddWorktree,
      DeleteBranch}` and `Git::unmerged` carry `branch: &str` instead of the session name
      (`data-model.md` `GitOp`); the argv is otherwise identical
- [X] T024 [US1] In `src/workspace/collision.rs` change `find_collision` to take the branch from the
      ledger and to check the worktrees root and the per-project folder (rules 1 to 6; rule 1 uses
      `BRANCH_PREFIX.trim_end_matches('/')`)
- [X] T025 [US1] In `src/workspace/create.rs` add `CreatePlan.worktrees` and `Ledger.worktrees`
      (`data-model.md` `CreatePlan.worktrees`, `Ledger.worktrees`); make `Ledger::for_plan` compute
      the hash, `Ledger.root` (the per-project folder), `Ledger.target`, and `Ledger.branch` once
      (`Ledger.root`, `Ledger.target`, `Ledger.branch`); rename `CreateStep::SharedFolder` to
      `ProjectFolder`, which creates `<worktrees>` with a one-level `create_dir` when absent
      (`Ledger.worktrees_created`) and the project folder when absent (`Ledger.root_created`); the
      rollback removes the project folder, then `<worktrees>`, each with `remove_empty_dir` and
      only when this attempt created it; pass `ledger.branch`
      to every `GitOp`, including the rollback; `attempt` lists `<worktrees>` (empty when absent)
      for the collision check (R-04, R-05, R-11)
- [X] T026 [P] [US1] In `src/workspace/remove.rs` use `workspace.path` and `workspace.branch` as saved
      for every git call and for `Remaining::Branch.name` (R-03)
- [X] T027 [P] [US1] In `src/workspace/inspect.rs` use `workspace.branch` as saved (R-03)
- [X] T028 [P] [US1] In `src/workspace/fake.rs` follow the new `CreatePlan` and `GitOp` shapes
- [X] T029 [US1] In `src/ui/mod.rs` build the `CreatePlan` with
      `worktrees: services.location.worktrees.clone()` and fix every test that builds a `CreatePlan`
- [X] T030 [US1] In `src/store/mod.rs` make `validate_isolation` call `workspace::layout_matches`
      (no `oxherd/` text in the store), change `load` to `load(state_file, worktrees)` and
      `SavedState::validate(&self, worktrees)`, have `load_or_create` pass `location.worktrees`, and
      update every caller of `load` (`grep -rn "store::load\|load(" src tests`). The mismatch reason
      is the text of contracts/state-store.md §2. Cite `data-model.md` `Workspace.path` and
      `Workspace.branch`.

**Checkpoint**: `cargo build --all-targets` and `cargo test --all-targets` pass. A new isolated
session gets the hashed branch and the worktree under `~/.oxherd/worktrees`, and reloads from saved
state.

---

## Phase 4: User Story 2 - All worktrees in one predictable place (Priority: P1)

**Goal**: nothing is created or required beside a project; every worktree is under
`~/.oxherd/worktrees`; rollback and Delete leave the right folders in place.

**Independent Test**: with `HOME` set to a temporary folder, create an isolated session; the
worktree exists at the expected path, the agent starts in it, the project's parent holds only the
project, and Delete leaves the project folder and everything above it.

Tests marked "passes on arrival" check behavior built in US1 (the project-folder step and the
collision rules); `a_repository_at_the_filesystem_root_is_available` fails first and drives the
removal of `NoParent`.

### Tests for User Story 2 ⚠️

- [X] T031 [P] [US2] Test in `src/workspace/mod.rs`: `a_repository_at_the_filesystem_root_is_available`
      (a repository with a commit at `/` is `Available`; `NoParent` no longer exists). MUST fail
      while `NoParent` stands.
- [X] T032 [P] [US2] Tests in `src/workspace/create.rs` (passes on arrival except the first):
      `creation_touches_no_path_beside_the_project` (a recording `FaultyFs` sees no `create_dir`,
      `entries`, or `entry_kind` on the project's parent),
      `rollback_removes_a_project_folder_it_created`, `rollback_keeps_a_project_folder_that_existed`,
      `rollback_removes_a_worktrees_root_it_created`, and
      `rollback_keeps_a_worktrees_root_that_existed` (`Ledger.root_created`,
      `Ledger.worktrees_created`)
- [X] T033 [P] [US2] Integration tests in `tests/workspaces.rs` (scenario B of quickstart; pass on
      arrival): `worktree_is_created_under_home_oxherd_worktrees` (the agent's working directory in
      the fake tmux log is that path), `nothing_is_created_beside_the_project`,
      `delete_leaves_project_folder_and_root`, and a planted worktree-registration collision whose
      refusal leaves no project folder from that attempt

### Implementation for User Story 2

- [X] T034 [US2] In `src/workspace/mod.rs` delete `Unavailable::NoParent`, its reason line, its last
      check in `check_availability`, and the now unused `workspace_root`, `workspace_path`, and
      `ROOT_SUFFIX` (FR-007, R-10); no `NoHome` variant is added
- [X] T035 [P] [US2] Remove the `NoParent` test arms and fixtures in `src/ui/mod.rs`
- [X] T036 [P] [US2] Remove the `NoParent` snapshot cases in `src/ui/render.rs` (keep legacy-shaped
      fixtures where they model a saved record)

**Checkpoint**: the suite passes; `grep -rn "NoParent\|workspace_root\|workspace_path" src tests`
finds nothing. US1 and US2 together are the headline fix.

---

## Phase 5: User Story 3 - Sessions from an earlier version keep working (Priority: P1)

**Goal**: saved sessions of the previous version load, show their saved branch, and work in every
flow; nothing is moved or renamed; the format number is raised by one.

**Independent Test**: a version-12 state file with an isolated session in the old layout (real
worktree beside a temporary project) loads, shows `oxherd/<name>`, deletes both worktree and
branch, and a new session next to it uses the new layout.

Legacy loading works after T030 (`layout_matches` accepts both layouts), so the integration tests
pass on arrival. Of the version tests, only `first_save_writes_version_13` fails first;
`version_12_file_loads_and_is_not_rewritten` and `version_14_is_newer` pass on arrival, because
version 12 is current before T039 and a higher version is already refused as newer.

### Tests for User Story 3 ⚠️

- [X] T037 [P] [US3] Tests in `src/store/mod.rs` (passes on arrival except
      `first_save_writes_version_13`): `version_12_file_loads_and_is_not_rewritten`,
      `version_14_is_newer` (launch stops, file untouched), and `first_save_writes_version_13`
      (saved-state format table of `data-model.md`); update the existing tests that assert version 12
- [X] T038 [P] [US3] Integration tests in `tests/workspaces.rs` (scenario C of quickstart, using the
      legacy helpers of `tests/common/mod.rs`): `legacy_session_loads_shows_branch_and_deletes`
      (stale-registration and keep-branch flows included),
      `legacy_and_new_sessions_coexist_in_one_project`, and a record that matches neither layout is
      preserved aside with defaults loaded and sessions rediscovered

### Implementation for User Story 3

- [X] T039 [US3] In `src/store/mod.rs` set `CURRENT_VERSION = 13` with no schema change (saved-state
      format of `data-model.md`), and update its doc comments and any test or fixture in `tests/`
      that hard-codes version 12 as the current version (`grep -rn '"version": 12\|CURRENT_VERSION'
      src tests`)

**Checkpoint**: US1, US2, and US3 pass. Upgrading with old-layout sessions loses nothing.

---

## Phase 6: User Story 4 - Everything of oxherd's own under `~/.oxherd` (Priority: P2)

**Goal**: one folder for oxherd's files on Linux and macOS; existing state is copied in once without
touching the old files; errors and the diagnostics view name the new places.

**Independent Test**: with `HOME` set to a temporary folder and old-location files planted, launch;
the state and guard are under `$HOME/.oxherd/state`, the old state was copied and loaded, the old
bytes are unchanged, and nothing was written at an old location.

### Tests for User Story 4 ⚠️

- [X] T040 [P] [US4] Tests in `src/error.rs`: `state_dir_undetermined_names_home_and_oxherd`,
      the folder-unusable text (`cannot use the oxherd folder <path>`), and `state_copy_failed_message`
      (three parts, OS error as detail and as `source()`, exit status 1); no message contains
      `XDG_STATE_HOME` (`data-model.md` `LaunchError`)
- [X] T041 [P] [US4] Tests in `src/store/mod.rs` for `import_legacy` and its hook variant:
      `import_legacy_*` covering no-op when the new `state.json` exists (even a broken link; the
      old folder is not read), no-op when the old one is absent or not a regular file, a copy of a
      regular file and of a link to one, and failures injected at `TempWritten` and `TempFlushed`
      that leave no `state.json` and no `state.json.tmp` and leave the old bytes unchanged
      (`StateCopyFailed`); old `activity.log`, `oxherd.lock`, and `state.json.damaged-*` are never
      read
- [X] T042 [P] [US4] Test in `src/diagnostics.rs`: `file_locations_show_state_log_and_worktrees` (three
      lines in order; the `worktrees` line is shown without checking the folder;
      `data-model.md` `FileLocations.worktrees`)
- [X] T043 [P] [US4] Integration tests in `tests/state_store.rs` (scenarios D of quickstart; passes
      on arrival except `old_linux_state_is_copied_and_loaded`, because Phase 2 (T006, T008, T009)
      already moves the state, and nothing copies or reads the old file yet):
      `fresh_home_writes_only_under_home_oxherd` (modes `0700`/`0600`, `worktrees` absent, nothing at
      the old location), `old_linux_state_is_copied_and_loaded` (default and `XDG_STATE_HOME`
      locations), `old_state_bytes_are_unchanged`, `new_state_wins_and_old_is_not_read`,
      `held_guard_copies_nothing`, and `XDG_STATE_HOME` is ignored for the new location
- [X] T044 [P] [US4] Integration tests in `tests/launch_cli.rs`: `home_unset_message_names_home` (also
      empty and relative `HOME`: exit 1, stderr starts `error: cannot determine the oxherd folder
      ~/.oxherd`, nothing created) and `second_launch_is_refused_by_guard_in_home_oxherd_state`
      (passes on arrival: T009 already moves the guard)

### Implementation for User Story 4

- [X] T045 [US4] In `src/error.rs` change the texts of `StateDirUndetermined` and `StateDirUnusable`
      and add `StateCopyFailed { from, to_dir, source }` exactly as in contracts/oxherd-home.md §4
      (`data-model.md` `LaunchError`)
- [X] T046 [US4] In `src/store/mod.rs` add `import_legacy(location, legacy_dir: Option<&Path>) ->
      Result<Option<PathBuf>, LaunchError>` and a hook-taking variant: new `state.json` present
      (`symlink_metadata`) → `Ok(None)`; old must be a regular file (`fs::metadata`); copy the bytes
      with `write_atomic(&location.dir, "state.json", ..)`; on error remove a leftover
      `state.json.tmp` and return `StateCopyFailed`; never parse, modify, or delete old files
- [X] T047 [US4] In `src/launch.rs` add step 4a after the terminal check and before `load_or_create`:
      `store::import_legacy(&location, platform::legacy_state_dir(os, env).as_deref())`, so a held
      guard or a non-terminal launch copies nothing (FR-016, A-P2)
- [X] T048 [US4] In `src/diagnostics.rs` add `FileLocations.worktrees` (`location.worktrees`) and the
      third line `  worktrees: <path>` after the activity log line (`data-model.md`
      `FileLocations.worktrees`); update the render snapshots in `src/ui/render.rs` and
      `tests/diagnostics.rs` that list the file lines

**Checkpoint**: US4 passes. A fresh or upgraded home works with no action by the user.

---

## Phase 7: User Story 5 - A test that fails on any other branch name (Priority: P2)

**Goal**: the suite fails if any path creates a branch that is not `oxherd/<name>-<hash>`, or if a
second place formats one.

**Independent Test**: run the suite; the guards pass. Dropping the hash from `branch_name` (local
experiment, quickstart scenario F) makes `every_created_branch_matches_the_name_and_hash` fail.

`oxherd_home_named_only_in_platform` and `branch_prefix_spelled_only_in_workspace_mod` pass on
arrival here because T030 (US1) already removed the offending literal (recorded deviation of
plan.md Complexity Tracking); the negative sample inside `scanner_helpers_behave` proves the
scanner can fail.

### Tests for User Story 5 ⚠️

- [X] T049 [P] [US5] In `tests/architecture.rs` add `branch_prefix_spelled_only_in_workspace_mod` (every
      `.rs` file under `src/` except `src/workspace/mod.rs`, cut at the first `#[cfg(test)]` line,
      `//` text dropped, fails with `file:line` if `oxherd/` remains) and
      `oxherd_home_named_only_in_platform` (`".oxherd"` only in `src/platform.rs`), reusing
      `production_sources()` and `strip_line_comments`; add a violating sample to
      `scanner_helpers_behave` that the scanner must flag
- [X] T050 [P] [US5] In `tests/workspaces.rs` add `every_created_branch_matches_the_name_and_hash`
      (passes on arrival: US1 already builds the hashed name; quickstart scenario F shows it can
      fail)
      (real git, temporary `HOME`): create through the form, a failed attempt followed by a retry,
      two projects whose folders are both named `app` in different parents, and two folders of one
      repository; after each path list `refs/heads/oxherd/` with `git for-each-ref` in every
      repository and assert every name equals `oxherd/<name>-<hex8>` with `hex8` from the `sha2`
      oracle over the lower-cased project path

### Implementation for User Story 5

- [X] T051 [US5] Run the two new guards; for each reported `file:line`, move the `oxherd/` or
      `".oxherd"` text into `src/workspace/mod.rs` or `src/platform.rs` (the store literal is
      already gone after T030; check `src/ui/`, `src/sessions/`, `src/activity/`)

**Checkpoint**: all five stories pass.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: earlier-spec notes (FR-021, R-14) and the final gates

- [X] T052 [P] Add a dated "Superseded by 019" note and corrected text for the state location in
      `specs/001-walking-skeleton/spec.md` (FR-013) and
      `specs/001-walking-skeleton/contracts/state-store.md` ("Location")
- [X] T053 [P] Add the same kind of note for layout, branch, and `NoParent` in
      `specs/004-isolated-workspaces/spec.md`, `specs/004-isolated-workspaces/data-model.md`,
      `specs/004-isolated-workspaces/contracts/git-gateway.md`, and
      `specs/004-isolated-workspaces/contracts/state-store.md`
- [X] T054 [P] Add a note for the third file line in
      `specs/015-diagnostics-view/contracts/diagnostics-view.md`
- [X] T055 [P] Search `README.md`, `CLAUDE.md`, and `docs/` for the old locations and layout
      (`.local/state/oxherd`, `Application Support/oxherd`, `XDG_STATE_HOME`, `-oxherd`) and update
      what is still stated as current
- [X] T056 Run the gates of quickstart §1: `cargo fmt --check`, `cargo clippy --all-targets
      --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; all MUST
      exit 0. Confirm no `*-oxherd` or `.oxherd` folder remains outside test `TempDir`s.
- [X] T057 Check the requirement-to-test map of quickstart §2: every named test exists
      (`grep -rn "<test name>" src tests`), and fix any missing or misnamed one

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies
- **Foundational (Phase 2)**: depends on Setup; BLOCKS all stories
- **US1 (Phase 3)**: depends on Foundational (needs `StateLocation.worktrees` and `sha256`)
- **US2 (Phase 4)**: depends on US1 (same `Ledger` and `ProjectFolder` code)
- **US3 (Phase 5)**: depends on US1 (`layout_matches` and `load(state_file, worktrees)`)
- **US4 (Phase 6)**: depends on Foundational only (`oxherd_home`, `StateLocation`); can run in
  parallel with US1 to US3 if the two sets of edits to `src/store/mod.rs` are merged carefully
- **US5 (Phase 7)**: depends on US1 and Foundational (the literals it scans for are removed there)
- **Polish (Phase 8)**: depends on all stories

### Within Each Phase

- Tests first, and they MUST fail before the implementation (except the recorded "passes on arrival")
- T003 → T004; T005 → T006; T007 → T008 → T009/T010 → T011/T012
- T013 before T021; T014 to T021 before T022 to T030
- T022 → T023 → T024/T025 → T026/T027/T028 → T029 → T030
- T031 → T034 → T035/T036
- T041 → T046 → T047; T045 before T040's passing assertions

### Parallel Opportunities

- Foundational: T003 (sha256 tests), T005 (platform tests), and T007 (store tests) touch different
  files; T010 and T012 touch different files from each other
- US1 tests T014 to T020 each name a different file; T026, T027, and T028 are different files
- US4 tests T040 to T044 each name a different file
- US2 cleanup T035 and T036 are different files
- Polish T052 to T055 are different files

---

## Parallel Example: User Story 1

```bash
# Launch the unit-test tasks of User Story 1 together (different files):
Task: "Tests in src/workspace/mod.rs: project_hash_reference_values, builders, layout_matches_*"
Task: "Tests in src/workspace/collision.rs for the new find_collision signature"
Task: "Tests in src/workspace/git.rs: argv carries the given branch"
Task: "Tests in src/workspace/create.rs: the_ledger_computes_branch_and_path_once_from_plan"
Task: "Tests in src/workspace/remove.rs and src/workspace/inspect.rs: saved branch"
Task: "Tests in src/store/mod.rs: workspace record accepts current and earlier layouts"

# After the core changes compile, launch the independent call-site updates together:
Task: "src/workspace/remove.rs uses workspace.branch"
Task: "src/workspace/inspect.rs uses workspace.branch"
Task: "src/workspace/fake.rs follows the new shapes"
```

---

## Implementation Strategy

### MVP First

1. Complete Phase 1 and Phase 2 (hash primitive and the `~/.oxherd` move).
2. Complete Phase 3 (US1) and Phase 4 (US2): they share the creation code and are both P1.
3. Complete Phase 5 (US3): without it an upgrade must not ship, because earlier sessions must keep
   working (Constitution III and IV).
4. **STOP and VALIDATE**: run the gates; scenarios A, B, and C of quickstart.

MVP scope is US1 + US2 + US3 (all P1). US1 alone is the smallest slice that fixes the
`branch … already exists` failure, but the release gate is US1 to US3.

### Incremental Delivery

1. Setup + Foundational: state lives in `~/.oxherd/state`, suite green.
2. US1 + US2: new layout and branch names for new sessions.
3. US3: format 13 and legacy sessions proven.
4. US4: one-time copy of old state, new error texts, diagnostics line.
5. US5: guards that keep the single-builder rule.
6. Polish: earlier-spec notes and final gates.

### Parallel Team Strategy

After Foundational, one developer takes US1 then US2 then US3 (shared files), and another takes US4
(`src/error.rs`, `src/launch.rs`, `src/diagnostics.rs`, `import_legacy` in `src/store/mod.rs`).
US5 follows US1.

---

## Notes

- [P] tasks = different files, no dependencies on unfinished tasks
- [Story] labels map each task to its user story for traceability
- No new runtime crate, saved-state field, setting, tmux command, git operation, or environment
  variable is added; `sha2` is a dev-dependency only
- Commit after each task or logical group; stop at any checkpoint to validate
- **Out of autonomous scope** (not tasks): running on physical macOS hardware (the CI
  `macos-latest` runner runs the same suite), and release notes that ask users to close an older
  build before the first launch of this version
- Avoid: vague tasks, same-file conflicts between [P] tasks, building a branch or path name outside
  `src/workspace/mod.rs`
