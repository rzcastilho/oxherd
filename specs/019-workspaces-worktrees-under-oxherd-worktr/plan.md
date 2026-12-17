# Implementation Plan: Workspaces and State Under One Home Folder

**Branch**: `feature/019-workspaces-worktrees-under-oxherd-worktr` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/019-workspaces-worktrees-under-oxherd-worktr/spec.md`
(GitHub issue #34; seed `specs/autonomous/ad-hoc/019-workspaces-worktrees-under-oxherd-worktr.md`)

## Summary

New isolated sessions get the branch `oxherd/<session name>-<project hash>` and a worktree at
`~/.oxherd/worktrees/<project folder name>-<project hash>/<session name>`. The project hash is the
first 8 lower-case hex characters of the SHA-256 of the lower-cased project path. With it, two
folders or two clones of one repository can use the same session name without a collision, and
nothing is created beside a project. Everything else oxherd writes for itself (saved state with the
settings, the instance guard, damaged copies, and the activity log) moves to `~/.oxherd/state`.
On the first launch, the old per-OS state is copied in once. Sessions saved by earlier versions
keep their old path and branch and keep working.

The technical approach ([research.md](./research.md)) has these parts:

1. **Hash** (R-01): a new in-crate `src/workspace/sha256.rs` (FIPS 180-4, about 70 lines) with
   known-answer tests. `sha2` is a **dev-dependency only**: it is the independent oracle for the
   differential and FR-020 tests.
2. **One place builds names** (R-02): `src/workspace/mod.rs` gets these pieces, and
   `workspace_root`, `workspace_path`, `Workspace::session_name`, and `Unavailable::NoParent` go
   away:
   - `ProjectHash`;
   - `project_folder`, `worktree_path`, and `branch_name(name, &hash)`;
   - the private legacy builders;
   - `layout_matches`.
3. **Git takes the saved branch** (R-03): `GitOp::{CreateBranch, AddWorktree, DeleteBranch,
   UnmergedCount}` carry `branch: &str` instead of the session name. Then `remove`, `inspect`, and
   `rollback` use the saved text, and a legacy record works unchanged.
4. **Creation** (R-04, R-05, R-11):
   - `CreatePlan.worktrees` comes from `Services.location.worktrees`.
   - `Ledger::for_plan` computes the hash, the project folder, the target, and the branch once.
   - `find_collision` receives the branch and checks the worktrees root and the project folder.
   - The step `SharedFolder` becomes `ProjectFolder`. It creates the root on demand and records
     it in `Ledger.worktrees_created`, so the rollback removes a root that the failed attempt
     created.
5. **Location** (R-06):
   - `platform::oxherd_home(env)` gives `$HOME/.oxherd` from `HOME` only.
   - `platform::legacy_state_dir` keeps the old rules for the copy.
   - `StateLocation::new(root)` gains `root` and `worktrees`, with `dir = root/state`.
   - `prepare_dir` prepares `root` and then `dir` (both `0700`).
6. **Copy** (R-07): `store::import_legacy` runs as launch step 4a, after the guard and the
   terminal check and before the load. It does a byte copy through `write_atomic`, never touches
   the old files, and reports the new `LaunchError::StateCopyFailed`.
7. **Format 13 and validation** (R-08): `CURRENT_VERSION = 13` with no schema change.
   `load(state_file, worktrees)` validates each workspace record with
   `workspace::layout_matches`, and it accepts the current or the earlier layout.
8. **Texts and diagnostics** (R-09, R-12):
   - the state-folder errors name `~/.oxherd` and `HOME`;
   - `FileLocations` gains the `  worktrees:` line.
9. **Guards** (R-13): source guards that allow `oxherd/` only in `src/workspace/mod.rs` and
   `".oxherd"` only in `src/platform.rs`, and a real-git test that every `oxherd/` branch created
   through every creation path matches the oracle.
10. **Earlier specs** (R-14): dated "superseded by 019" notes in 001, 004, and 015, and the
    existing tests are updated to the new rules.

The feature adds no runtime crate, no saved-state field, no setting, no tmux command, no git
operation, and no environment variable.

These assumptions were taken in planning. Each is the conservative or most defensible option,
and the rejected alternatives are in research.md:

- **A-P1** (R-01): In-crate SHA-256 plus the `sha2` dev-dependency, instead of `sha2` as a runtime
  dependency.
  - *Rejected*: `sha2` at runtime (7 or more transitive crates in the binary, and the test oracle
    would no longer be independent). Host `sha256sum` or `shasum` in tests: these tools differ
    between Linux and macOS.
- **A-P2** (R-07): The copy runs after the existing terminal check (step 4) and before the load
  (step 5). FR-016's relative order holds, and a non-terminal launch still reads no saved state.
  - *Rejected*: copying right after the guard, which would let a launch that stops at the terminal
    check write state.
- **A-P3** (R-08): Both layouts are accepted in every format version from 4 on, not the current
  layout only in version 13.
  - *Rejected*: a version-gated rule, which adds a branch that no real file can reach.
- **A-P4** (R-10): No "home undetermined" availability reason. The launch already stops without a
  usable `HOME`, so the reason could never be produced.
  - *Rejected*: an `Unavailable::NoHome` variant, which would be dead code.
- **A-P5** (R-11): `<worktrees>` is created with a one-level `create_dir`, because `~/.oxherd`
  exists from launch. It is recorded in `Ledger.worktrees_created`, and the rollback removes it
  with `remove_empty_dir` only then (Constitution IV, SC-007).
  - *Rejected*: `create_dir_all`, which hides which level this attempt made.
- **A-P6** (R-06): `StateLocation::new` now takes the `~/.oxherd` root, and its 21 call sites are
  updated.
  - *Rejected*: passing `worktrees` separately next to `StateLocation`, which gives two values that
    can disagree.
- **A-P7** (R-07): A `state.json` that is any kind of entry in the new folder (even a broken link)
  counts as "present", so the old folder is not read. An old `state.json` must be a regular file
  (a link to a file counts) to be copied.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`.

**Primary Dependencies**:

- **Runtime**: no new or changed crates. These stay: `ratatui 0.30`, `rustix 1`, `serde 1`, and
  `serde_json 1`. `dependencies_are_exactly_the_planned_set` is unchanged.
- **Dev**: `tempfile 3` (existing), plus **`sha2 = "0.10"`**. It is the test-only SHA-256 oracle
  for FR-002 and FR-020, and it is justified in Complexity Tracking.
- **System**: `git` (the same allow-listed commands; the argv now carries the saved branch text)
  and `tmux` (untouched).

**Storage**:

- `$HOME/.oxherd/state/state.json`, saved-state format **13**. The schema is unchanged, and the
  workspace validation accepts two layouts.
- The guard, the activity log, and the damaged copies are in the same folder.
- Worktrees are under `$HOME/.oxherd/worktrees`.
- The old per-OS `state.json` is read once, only to copy it.

**Testing**: `cargo test --all-targets`. The full requirement-to-test map is in
[quickstart.md](./quickstart.md) §2.

Unit tests:

- `src/workspace/sha256.rs`: the FIPS 180-4 vectors, and the differential test against `sha2`
  for lengths 0 to 130.
- `src/workspace/mod.rs`: the hash reference values, the builders, `layout_matches` (current,
  earlier, mixed, and foreign records), availability at `/`, and the removed `NoParent`.
- `src/workspace/create.rs`:
  - the ledger computes the values once;
  - `ProjectFolder` creates the root and the project folder;
  - the rollback removes the project folder and the root only when this attempt created them;
  - creation does nothing beside the project (`FaultyFs` call log).
- `src/workspace/collision.rs`: rules 1 to 6 over the new paths, a legacy branch that does not
  block the hashed name, and a user branch equal to the hashed name that does.
- `src/workspace/git.rs`, `remove.rs`, and `inspect.rs`: the argv carries the given branch, and a
  legacy and a new record each remove their own branch.
- `src/store/mod.rs`:
  - the location names and `prepare_dir` of both folders (`0700`);
  - `import_legacy` and `import_legacy_with`: no-op, copy, new state wins, a non-file old entry,
    and hook failures that leave no `state.json` or `.tmp`;
  - formats 12, 13, and 14;
  - the workspace validation.
- `src/platform.rs`: `oxherd_home` and `legacy_state_dir`, on both OS values.
- `src/error.rs`: the three messages.
- `src/diagnostics.rs`: the three file lines.

Integration tests, with a temporary `HOME`, real git, and private tmux sockets:

- `tests/workspaces.rs`: US1, US2, US3, and US5;
- `tests/state_store.rs`: US4 copy and fresh home;
- `tests/launch_cli.rs`: errors and the guard;
- `tests/architecture.rs`: two new source guards plus a negative self-check;
- `tests/common/mod.rs`: `state_dir` → `$HOME/.oxherd/state`, the new-layout worktree helpers,
  and the legacy fixtures kept for US3.

**Target Platform**: Linux (the `autonomous` container) and macOS (the CI `macos-latest` runner).
The new location has no `cfg`. `legacy_state_dir` keeps the existing `Os` match in
`src/platform.rs`. Its macOS branch is unit-tested on Linux through `Os::MacOs`.

**Project Type**: a single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- Creation adds one SHA-256 over a path shorter than 4 KiB (microseconds) and at most two
  `mkdir`s.
- Load adds one hash per isolated session (10 or fewer).
- Launch adds, once per upgrade, a copy of a `state.json` of a few KiB.
- The binding budgets do not change: interactive within 1 s, key feedback within 100 ms, and idle
  CPU under 2%. The existing `tests/budgets.rs` checks still run, and no new budget is introduced.

**Constraints**:

- All-or-nothing creation (Constitution IV).
- Nothing is deleted outside workspaces oxherd created. Old state files are never modified.
- Owner-only state folders (`0700`) and files (`0600`).
- Exact-text load validation.
- No `unwrap` or `expect` in library code, and no `unsafe` (tests set `HOME` through
  `LaunchEnv` or the child environment, never `set_var`).
- Only `src/workspace/` runs git, and only `src/process.rs` spawns processes.

**Scale/Scope**: up to 10 sessions and a handful of projects. The change spans:

- 1 new source file: `src/workspace/sha256.rs`;
- changed source files:
  - `src/workspace/` (`mod.rs`, `create.rs`, `collision.rs`, `git.rs`, `remove.rs`,
    `inspect.rs`, `fake.rs`);
  - `src/store/mod.rs`, `src/platform.rs`, `src/launch.rs`, `src/error.rs`, and
    `src/diagnostics.rs`;
  - `src/ui/mod.rs` (`CreatePlan`, `NoParent` tests) and `src/ui/render.rs` (`NoParent` tests);
- `Cargo.toml` (`[dev-dependencies]`);
- changed tests: `tests/architecture.rs`, `tests/common/mod.rs`, `tests/workspaces.rs`,
  `tests/state_store.rs`, `tests/launch_cli.rs`, and the others that name the old state folder
  (`tui_e2e`, `machine_restart`, `missing_projects`, `activity_log`, `exited_output`);
- the earlier specs listed in R-14.

## Constitution Check

*GATE: checked before Phase 0 research and re-checked after Phase 1 design. Result: PASS on both
passes. One recorded change of an earlier spec's convention, one test-only dependency, and three
Principle II deviations (guard tests, contract tests of behavior built in an earlier story, and
tests of behavior that the code or an earlier phase already has) are in Complexity Tracking.*

### I. Autonomous-Executable Work

- [x] Every check runs in the container with no person:
  - temporary `HOME` and git repositories;
  - private tmux sockets;
  - fake tool executables;
  - `TestBackend`.
- [x] Every FR and SC maps to an automated check whose result is an exit code (quickstart §2).
- [x] There is no real TTY, authenticated tool, credential, or GUI. The only network use is the
  one-time crate fetch of the `sha2` dev-dependency, which the constitution allows.
- [x] There is no new toolchain or system tool, so `.autonomous.toml` is unchanged.
- [x] Every open point is settled by the assumptions A-P1 to A-P7 and the spec clarifications.
  Nothing blocks a task.
- [x] Work that needs a human (release notes asking users to close an older build) is listed under
  "Out of autonomous scope" below and is not a task.

### II. Test-First, Deterministic Verification

- [x] Each behavior has a test that fails before the change. Today:
  - the branch has no hash, and the worktree sits beside the project;
  - the state lives in the XDG folder, and there is no copy;
  - `NoParent` exists, the version is 12, and the diagnostics view has two file lines.

  These tests pass when first written, and they are the recorded deviations:
  - the guard tests (T049);
  - the contract tests of behavior built in an earlier story (T032 except its first test, T033,
    T038);
  - the tests of behavior that the code or an earlier phase already has: two version tests of
    T037, every T043 test except `old_linux_state_is_copied_and_loaded`, the guard test of T044,
    and T050.
- [x] No wall clock and no sleep. The copy failure is injected through the `write_atomic` hook.
  The damaged-copy timestamp uses the existing injected `Clock`.
- [x] The UI changes (the creation plan and the diagnostics line) are tested with the rig and
  `TestBackend` snapshots. No terminal is needed.
- [x] N/A for recorded detection samples: status detection is untouched.
- [x] git and tmux tests use temporary repositories, a temporary `HOME`, and per-test tmux sockets,
  and all of them are removed on drop. The residue check now also covers `.oxherd`.

### III. Sessions Outlive the Manager

- [x] Nothing moves a live worktree or renames a branch. Legacy sessions keep running and load as
  valid (FR-011). An upgrade launch never stops or detaches a session.
- [x] The private tmux socket is unchanged. The user's tmux is never touched.
- [x] Only `src/session_host/` talks to tmux. This feature adds no tmux call.
- [x] The copy uses the existing `write_atomic` (temp file, fsync, rename, folder fsync). Unreadable
  copied state goes through the existing preserve-aside, defaults, and rediscover path.

### IV. Isolated and Safe Workspaces

- [x] Each session still gets its own worktree and branch. The hash now also separates two
  folders or clones of one repository (US1).
- [x] Creation stays all-or-nothing. The ledger records the project folder, and the rollback
  removes only what this attempt made, never `<worktrees>` or `~/.oxherd` (FR-009).
- [x] Nothing outside created workspaces is deleted:
  - old state files are only read;
  - Delete leaves the project folder and the root in place;
  - the forbidden git operations stay forbidden (the guard is unchanged).
- [x] Letter case: the hash input is lower-cased, and collision rules 1, 2, 4, and 5 compare
  lower-cased text, as before.

### V. Self-Contained Tool Adapters

- [x] N/A: no adapter, readiness rule, or status classification changes. A workspace only changes
  the agent's starting folder, which the adapters already receive as a path.
- [x] The fake adapter stays the default in tests.
- [x] N/A for "unknown status resolves to Working": status is untouched.

### VI. Local, Private, and Minimal

- [x] No network, listener, or telemetry. `no_network_code_in_src` stays green.
- [x] No credentials, prompt text, or agent output are stored. The copied state is the user's own
  file, copied byte for byte.
- [x] Saved state stays owner-only. `~/.oxherd` and `~/.oxherd/state` are `0700`, and the files are
  `0600` (FR-014). Worktrees inherit privacy from the `0700` of `~/.oxherd`.
- [x] N/A for Quick prompt: no input is sent.
- [x] No runtime crate is added. The one new dev-dependency (`sha2`) is justified in Complexity
  Tracking. Scope stays within the spec: no `OXHERD_HOME`, no migration of worktrees, and no
  copy of the log.

### VII. Portable, Disciplined Rust

- [x] The toolchain stays pinned in `mise.toml`, and the edition stays pinned in `Cargo.toml`.
- [x] All path resolution stays in `src/platform.rs`. The new location is OS-independent. The
  legacy per-OS rules keep their existing `Os` match, and `cfg(target_os` stays only there.
  `HOME` is the platform's conventional per-user directory (spec clarification). The change from
  001's "not a dotfile" is recorded in Complexity Tracking.
- [x] No `unsafe` (`unsafe_code = "forbid"`). The SHA-256 code uses only safe integer operations
  (`wrapping_add`, `rotate_right`).
- [x] No `unwrap` or `expect` in library code. The hash, the copy, and the folder creation return
  typed values or errors. Every new user-facing error has the three-part text of FR-017.
- [x] The deliverable stays one binary whose runtime dependencies are tmux, git, and the agent
  tools.

### Quality gates

- [x] `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-targets`, and `cargo build --release` are the done criteria (quickstart §1).
- [x] Tests leave no residue. Every `HOME` is a `TempDir`, and the drop-time check fails on a stray
  `.oxherd` or `*-oxherd` folder.

**Post-design re-check (after Phase 1)**: PASS.

- The contracts add no git operation. They change four argv sources from "name" to "saved
  branch".
- The contracts add one launch step (the copy) after the guard, and one launch error with the
  three-part text.
- The contracts change the format number with no schema change.
- No runtime dependency is added. The source guards make the single-builder rule mechanical.
- The deviations are listed in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/019-workspaces-worktrees-under-oxherd-worktr/
├── plan.md              # This file
├── research.md          # Phase 0: code facts, decisions R-01..R-14, out-of-scope note
├── data-model.md        # Phase 1: ProjectHash, Workspace, name builders, CreatePlan, Ledger,
│                        # CreateStep, Unavailable, GitOp, StateLocation, legacy location,
│                        # format 13, LaunchError, FileLocations, transitions
├── quickstart.md        # Phase 1: gates, requirement→check map, scenarios A–F
├── contracts/
│   ├── workspace-naming.md  # hash, names, collision rules, git argv, creation/rollback,
│   │                        # availability, removal
│   ├── oxherd-home.md       # layout and modes, launch order, legacy copy, error texts,
│   │                        # diagnostics lines
│   └── state-store.md       # format 13, two-layout workspace rule, loader signatures, examples
├── checklists/          # (from specify/clarify)
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
Cargo.toml               # [dev-dependencies] + sha2 = "0.10"
src/
├── platform.rs          # + oxherd_home(env); state_dir_for → legacy_state_dir(os, env) -> Option
├── launch.rs            # step 2 uses oxherd_home + StateLocation::new(root); new step 4a
│                        # store::import_legacy(&location, legacy_state_dir(..)); doc of LaunchEnv
├── error.rs             # new texts for StateDirUndetermined/StateDirUnusable; + StateCopyFailed
├── diagnostics.rs       # FileLocations.worktrees, third line "  worktrees: …"
├── store/
│   └── mod.rs           # CURRENT_VERSION 13; StateLocation{root, worktrees}; prepare_dir(root, dir);
│                        # import_legacy(+_with hook); load(state_file, worktrees); validate via
│                        # workspace::layout_matches (no "oxherd/" text)
├── workspace/
│   ├── sha256.rs        # NEW: FIPS 180-4 digest + known-answer and sha2 differential tests
│   ├── mod.rs           # ProjectHash, project_folder, worktree_path, branch_name(name, hash),
│   │                    # legacy_path/legacy_branch (private), layout_matches; − workspace_root,
│   │                    # − workspace_path, − session_name, − Unavailable::NoParent
│   ├── create.rs        # CreatePlan.worktrees; Ledger.worktrees; for_plan computes once;
│   │                    # CreateStep::ProjectFolder; root created on demand, rolled back if created
│   ├── collision.rs     # find_collision(name, branch, …) over <worktrees> and project folder
│   ├── git.rs           # GitOp variants carry `branch`; Git::unmerged(project, tips, branch)
│   ├── remove.rs        # uses workspace.branch
│   ├── inspect.rs       # uses workspace.branch
│   └── fake.rs          # test doubles follow the new CreatePlan/GitOp shapes
└── ui/
    ├── mod.rs           # CreatePlan { worktrees: services.location.worktrees.clone(), .. };
    │                    # NoParent test arms removed
    └── render.rs        # NoParent snapshot cases removed

tests/
├── architecture.rs      # + branch_prefix_spelled_only_in_workspace_mod,
│                        # + oxherd_home_named_only_in_platform, negative sample in
│                        # scanner_helpers_behave
├── common/mod.rs        # state_dir → $HOME/.oxherd/state; new-layout worktree helpers;
│                        # legacy fixtures kept for US3; residue check covers .oxherd
├── workspaces.rs        # US1, US2, US3, US5 (every_created_branch_matches_the_name_and_hash)
├── state_store.rs       # US4: fresh home, legacy copy, new wins, guard before copy
├── launch_cli.rs        # HOME errors name ~/.oxherd; guard in the new folder
└── tui_e2e.rs, machine_restart.rs, missing_projects.rs, activity_log.rs, exited_output.rs
                         # state paths moved to $HOME/.oxherd/state
```

**Structure Decision**: This is the existing single-crate layout: the `src/` library plus binary,
and the `tests/` integration tests. The only new file is `src/workspace/sha256.rs`, inside the
existing `src/workspace/` module, which owns every workspace name (FR-012). Every other change edits
existing files in these folders, all of which exist today:

- `src/`, `src/store/`, `src/workspace/`, and `src/ui/`;
- `tests/` and `tests/common/`.

These are not touched:

- `src/session_host/`, `src/adapters/`, `src/status/`, `src/sessions/`, `src/projects/`, and
  `src/activity/` (the log follows `location.dir` automatically);
- `tests/samples/`.

## Out of autonomous scope

- Running on physical macOS hardware. The CI `macos-latest` runner executes the same suite, and
  that is not a task.
- Release notes that tell users to close any running older build before the first launch of this
  version, because an older build's guard at the old location is not detected (spec
  Assumptions). This is an operator action at release time.

Nothing else needs a person.

## Complexity Tracking

| Choice | Why Needed | Simpler Alternative Rejected Because |
|--------|------------|--------------------------------------|
| **Change of an earlier spec's convention**: 001 FR-013 put state in the XDG or Application Support folder, "not a dotfile". This feature uses `$HOME/.oxherd` (Constitution VII: "per-user paths resolved through the platform's conventional directories"). | Issue #34 §3 asks for one folder for everything oxherd owns, on both OSes. `HOME` is the platform's conventional per-user directory, and resolution stays in `src/platform.rs` (spec clarification). The 001 text gets a dated superseded note (R-14). | Keeping the per-OS folders: two places to look on two OSes, and worktrees would still need a separate root. That defeats the feature's stated purpose. |
| **Test-only dependency `sha2 = "0.10"`** (Constitution VI: "each new crate dependency MUST be justified") | FR-020 requires that the expected hash is "computed independently of the code under test". A second implementation from a widely used crate is the independent oracle. It never ships in the binary. | No oracle: only fixed reference values, which cannot cover the temporary paths of real-git tests. Host `sha256sum` or `shasum`: a tool dependency that differs between Linux and macOS. `sha2` as a runtime dependency: the oracle would no longer be independent, and 7 or more crates would enter the binary. |
| **In-crate SHA-256** (`src/workspace/sha256.rs`, about 70 lines) instead of a runtime crate | The hash is an identifier, not a security boundary, and Constitution VI asks for minimal dependencies. The known-answer vectors and the differential test against `sha2` over every padding boundary make it verifiable. | `sha2` at runtime: correct, but it adds 7 or more transitive crates and changes `dependencies_are_exactly_the_planned_set` for about 70 lines of code. |
| **Deviation (Principle II), guard tests** (tasks.md T049): `oxherd_home_named_only_in_platform` passes when written, because no `".oxherd"` literal exists yet. `branch_prefix_spelled_only_in_workspace_mod` also passes when written, because T030 (US1) already removes the only offending literal, `src/store/mod.rs` `format!("oxherd/{}", ..)`. | The guards keep the location resolution in `src/platform.rs` (Constitution VII) and the branch prefix in `src/workspace/mod.rs` against later drift. A negative self-check in `scanner_helpers_behave` fails when the scanner misses a violating sample, so each guard is proven able to fail. | Dropping them: nothing would stop a second module from building `~/.oxherd` paths or branch names. Adding a throwaway violation so that a guard fails first: it adds production code that no requirement asks for. Moving T049 before T030: US1 would then depend on a US5 task, and the story order would break. |
| **Deviation (Principle II), contract tests of behavior built in an earlier story** (tasks.md T032 except `creation_touches_no_path_beside_the_project`, T033, T038): they pass when written. T032's rollback tests (`rollback_removes_a_project_folder_it_created`, `rollback_keeps_a_project_folder_that_existed`, `rollback_removes_a_worktrees_root_it_created`, `rollback_keeps_a_worktrees_root_that_existed`) and T033's scenario-B tests check the project-folder step, the ledger, and the collision rules that US1 (T022–T030) builds. T038's scenario-C legacy tests check loading of old-layout records, which T030's `layout_matches` already accepts. | Each story keeps its own acceptance tests (spec user stories 2 and 3), so a later change that breaks the earlier behavior fails under the story that owns it. The story's other tests still fail first and drive its code: T031 (`NoParent` removal), T032's first test, and T037's `first_save_writes_version_13` (format 13). | Writing these tests inside US1 so that they fail first: US2 and US3 would lose their independent acceptance tests, and US1 would carry checks of other stories. Dropping them: the scenario-B and scenario-C flows from quickstart would have no automated check. |
| **Deviation (Principle II), tests of behavior that the code or an earlier phase already has** (tasks.md T037 part, T043 part, T044 part, T050): they pass when written. T037: `version_12_file_loads_and_is_not_rewritten` and `version_14_is_newer` pass before T039, because version 12 is current and a higher version is already refused as newer. T043: `fresh_home_writes_only_under_home_oxherd`, `old_state_bytes_are_unchanged`, `new_state_wins_and_old_is_not_read`, `held_guard_copies_nothing`, and the `XDG_STATE_HOME`-ignored test pass after Phase 2 (T006, T008, T009), before `import_legacy` exists, because nothing reads or writes the old location. T044: `second_launch_is_refused_by_guard_in_home_oxherd_state` passes after T009. T050: `every_created_branch_matches_the_name_and_hash` passes after US1 (T022–T030). | They pin the boundaries that the story's code must keep: version 12 stays readable when the version becomes 13 (FR-013), the copy never writes to the old location, never reads it once a new state exists, and never runs under a held guard (FR-014, FR-016, FR-018), and every created branch carries the hash (FR-020). The story's other tests still fail first and drive its code: `first_save_writes_version_13`, `old_linux_state_is_copied_and_loaded`, T041 (`import_legacy`), and `home_unset_message_names_home`. The mutation of quickstart scenario F proves that T050 can fail. | Dropping them: the upgrade could rewrite a version-12 file, read old files after a new state exists, or copy under a held guard with no automated check. Moving them into Phase 2 or US1 so that they fail first: the stories would lose their independent acceptance tests, and the foundation would carry checks of later stories. |
| `GitOp` variants carry the branch text instead of the session name (R-03) | Legacy records (`oxherd/<name>`) and new ones (`oxherd/<name>-<hash>`) must both be removed and inspected with their saved branch (FR-003, FR-011). | Rebuilding from the name with a legacy flag: it recomputes a saved value (forbidden by FR-003), and it spreads layout knowledge into `git.rs`. |
| `StateLocation::new(root)` signature change, with 21 call sites (R-06) | One value gives the state folder, the files, and the worktrees root. Creation, load validation, and diagnostics read the same path (FR-019). | A separate `worktrees` parameter beside `StateLocation`: two values that tests could set inconsistently. |
| Saved-state format 12 → 13 with no schema change (R-08) | An older build must stop on a file holding new-layout records, instead of treating them as damaged and setting the whole file aside (FR-013). | Keeping version 12: an older build would rename the file aside and start empty, and the user would lose every session record. |
