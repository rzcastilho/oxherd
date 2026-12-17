# Quickstart: Validating Workspaces and State Under One Home Folder

Every check below runs in the `autonomous` container with no person, no real terminal, no real
agent tool, and no network beyond the one-time crate fetch of the `sha2` dev-dependency. Tests
redirect the home folder with `HOME=<TempDir>`. They never call `std::env::set_var`, because it is
`unsafe` in edition 2024. Instead they pass `HOME` through `LaunchEnv` or the child process
environment.

## 1. Gates (done criteria)

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four MUST exit 0. Residue check after the suite: no `*-oxherd` folder and no `.oxherd` folder
appears outside the test `TempDir`s. The `TempEnv` and project-parent drops assert this
(`tests/common/mod.rs`).

## 2. Requirement → check map

| Requirement | Automated check (file → test name, created or updated by tasks) |
|-------------|------------------------------------------------------------------|
| FR-001, FR-003, SC-002 | `src/workspace/create.rs` → `the_ledger_computes_branch_and_path_once_from_plan`; `tests/workspaces.rs` → `every_created_branch_matches_the_name_and_hash` |
| FR-002 | `src/workspace/sha256.rs` → `fips_180_4_known_answers`, `matches_sha2_for_every_length_up_to_130`; `src/workspace/mod.rs` → `project_hash_reference_values` |
| FR-004 | `src/workspace/remove.rs`, `src/workspace/inspect.rs` → tests that pass a legacy and a new branch and assert the argv uses the saved branch |
| FR-005, FR-008 | `src/workspace/collision.rs` → the rules 1–6 tests over the new paths, `a_legacy_branch_does_not_block_the_hashed_branch`, `a_user_branch_equal_to_the_hashed_name_is_refused` |
| FR-006, SC-003 | `tests/workspaces.rs` → `worktree_is_created_under_home_oxherd_worktrees`, `nothing_is_created_beside_the_project` |
| FR-007 | `src/workspace/mod.rs` → `a_repository_at_the_filesystem_root_is_available`; `src/workspace/create.rs` → `creation_touches_no_path_beside_the_project` (a recording `FaultyFs` sees no `create_dir`, `entries`, or `entry_kind` call on the project's parent). A read-only parent is not simulated with file modes, because modes do not bind root in the container |
| FR-009 | `src/workspace/create.rs` → `rollback_removes_a_project_folder_it_created`, `rollback_keeps_a_project_folder_that_existed`, `rollback_removes_a_worktrees_root_it_created`, `rollback_keeps_a_worktrees_root_that_existed`; `tests/workspaces.rs` → `delete_leaves_project_folder_and_root` |
| FR-010 | `tests/architecture.rs` → `workspace_never_names_forbidden_git_ops`, `files_are_deleted_only_under_src_store_and_workspace_fs` (unchanged, still green) |
| FR-011, SC-004 | `tests/workspaces.rs` → `legacy_session_loads_shows_branch_and_deletes`, `legacy_and_new_sessions_coexist_in_one_project` |
| FR-012 | `src/store/mod.rs` → `workspace_record_accepts_current_and_earlier_layouts`, `mixed_or_foreign_workspace_record_is_damaged`; `src/workspace/mod.rs` → `layout_matches_*` |
| FR-013 | `src/store/mod.rs` → `version_12_file_loads_and_is_not_rewritten`, `version_14_is_newer`, `first_save_writes_version_13` |
| FR-014, SC-005 | `src/store/mod.rs` → `prepare_creates_root_and_state_0700`; `tests/state_store.rs` → `fresh_home_writes_only_under_home_oxherd` |
| FR-015 | `src/platform.rs` → `oxherd_home_ignores_xdg_state_home`, `oxherd_home_*_names_home` |
| FR-016, SC-006 | `src/store/mod.rs` → `import_legacy_*`; `tests/state_store.rs` → `old_linux_state_is_copied_and_loaded`, `old_state_bytes_are_unchanged`, `new_state_wins_and_old_is_not_read`, `held_guard_copies_nothing` |
| FR-017, SC-007 | `src/error.rs` → `state_dir_undetermined_names_home_and_oxherd`, `state_copy_failed_message`; `tests/launch_cli.rs` → `home_unset_message_names_home` |
| FR-018 | `tests/launch_cli.rs` → `second_launch_is_refused_by_guard_in_home_oxherd_state` |
| FR-019 | `src/diagnostics.rs` → `file_locations_show_state_log_and_worktrees` |
| FR-020 | `tests/architecture.rs` → `branch_prefix_spelled_only_in_workspace_mod`, `oxherd_home_named_only_in_platform`, plus the negative sample in `scanner_helpers_behave`; `tests/workspaces.rs` → `every_created_branch_matches_the_name_and_hash` |
| FR-021, SC-008 | the gates of §1 |

## 3. Scenarios

Each scenario is a test. The steps state what the test does, not what a person does.

### A. Same name in two folders of one repository (US1)

1. Create a temporary repository `R` with one commit at `<tmp>/code/app`.
2. Run `git -C <tmp>/code/app worktree add <tmp>/code/app-hotfix`.
3. Register both folders as projects. Create the isolated session `fix-login` in each, with
   `HOME=<tmp>/home`.
4. **Expect**: both succeed. `git for-each-ref refs/heads/oxherd/` lists exactly
   `oxherd/fix-login-<h1>` and `oxherd/fix-login-<h2>`, with `h1 ≠ h2`. Each hash equals the
   `sha2` oracle over its lower-cased project path.

### B. Location and cleanliness (US2)

1. Use project `<tmp>/work/app` with `HOME=<tmp>/home`, and create `fix-login`.
2. **Expect**:
   - the worktree is at `<tmp>/home/.oxherd/worktrees/app-<h>/fix-login`;
   - the agent's working directory (fake tmux log) is that path;
   - `<tmp>/work` holds only `app`.
3. Delete the session while its workspace is clean.
4. **Expect**: the worktree and the branch are gone, and `<tmp>/home/.oxherd/worktrees/app-<h>`
   still exists.
5. Plant a worktree registration at the target and create again.
6. **Expect**: `git already has a worktree registered at …`, and the per-project folder that this
   attempt created is gone.

### C. Upgrade with legacy sessions (US3)

1. Write a version-12 `state.json` at `<tmp>/home/.local/state/oxherd` (Linux) with an isolated
   session whose record is `<tmp>/work/app-oxherd/fix-login` / `oxherd/fix-login`, backed by a
   real worktree and branch.
2. Launch the binary with `HOME=<tmp>/home` and no `XDG_STATE_HOME`.
3. **Expect**:
   - `<tmp>/home/.oxherd/state/state.json` exists and holds the same sessions;
   - the old file's bytes are unchanged;
   - the row shows `oxherd/fix-login`;
   - Delete removes `<tmp>/work/app-oxherd/fix-login` and `oxherd/fix-login`;
   - a new session `other` gets `oxherd/other-<h>` under `.oxherd/worktrees`.

### D. Fresh home (US4)

1. Launch with an empty `HOME=<tmp>/home`.
2. **Expect**:
   - `.oxherd` and `.oxherd/state` have mode `0700`;
   - `state.json` and `oxherd.lock` have mode `0600`;
   - `.oxherd/worktrees` is absent;
   - `.local/state/oxherd` is absent.
3. Launch a second instance while the first runs.
4. **Expect**: the second launch is refused as already running.

### E. Failures (US4 scenarios 6, 7)

- With `HOME` unset, empty, or `rel`: exit status 1, and stderr starts with
  `error: cannot determine the oxherd folder ~/.oxherd`. Nothing is created.
- When the copy fails: `src/store/mod.rs` → `import_legacy_with` gets a `write_atomic` hook that
  fails at `TempWritten`, and at `TempFlushed`. The result is
  `LaunchError::StateCopyFailed`, whose rendering starts with
  `error: cannot copy the saved state from …`. Afterwards the new folder has no `state.json` and no
  `state.json.tmp`, and the old file's bytes are unchanged. This is a unit test, because a
  permission trick is not reliable when the container runs as root.

### F. Guard tests (US5)

1. Temporarily change `branch_name` to drop the hash (local experiment, not committed).
2. **Expect**: `every_created_branch_matches_the_name_and_hash` fails.
3. Add `format!("oxherd/{x}")` to any other production file.
4. **Expect**: `branch_prefix_spelled_only_in_workspace_mod` fails and names `file:line`.

Steps 1 and 3 describe how the guards were validated while they were written. They are not
recurring tasks.
