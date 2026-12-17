# Quickstart: Local Activity Log

This guide validates feature 014 end to end in the `autonomous` container (Linux) and on the CI
macOS runner. Every check is automated, and its result is the exit code. The format is in
[contracts/activity-log-format.md](./contracts/activity-log-format.md), the hook points are in
[contracts/activity-log-recording.md](./contracts/activity-log-recording.md), and the types are
in [data-model.md](./data-model.md).

## 0. Prerequisites

- The toolchain comes from `mise.toml` (Rust 1.100.1, with rustfmt and clippy). Run
  `mise install` if `cargo --version` does not show 1.100.
- `tmux` and `git` are on `PATH` (declared in `.autonomous.toml`).
- No network, no real agent tool, and no credentials. The tests use fake `claude` and `agy`
  scripts, the scripted session host, temporary git repositories, and temporary state
  directories.

## 1. Gates (the done criteria)

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four must exit with 0. After `cargo test`, no tmux server of a test socket may remain
(`pgrep -f 'tmux -L oxherd-t-'` finds nothing), and no temporary directory may remain.

## 2. Requirement → check map

Run one group with `cargo test <filter>`. The test names below are the planned names. `rig` means
the scripted-host rig in `src/ui/mod.rs` with `MemoryLog`.

| Requirement | Check |
|---|---|
| FR-001, SC-001 | `tests/activity_log.rs::create_stop_delete_isolated_session_logs_each_action_in_order` (real tmux, temp git repo); rig `activity_*` tests for C1 to C6, S1 to S5, D1 to D7, U1 to U4 |
| FR-002 | rig `activity_session_entries_carry_name_and_project`, `activity_delete_states_workspace_outcome` (removed, kept, partly_removed, absent), `activity_self_exit_is_a_status_change_not_a_stop` |
| FR-003 | rig `activity_isolated_create_logs_workspace_then_session`, `activity_rolled_back_workspace_gets_no_created_entry`, `activity_partial_removal_logs_one_error_per_remaining_part` |
| FR-004, A-6 | rig `activity_each_displayed_change_is_logged_once`, `activity_refresh_without_change_writes_nothing`, `activity_first_change_after_launch_is_not_logged`, `activity_ended_after_launch_is_logged`, `activity_low_confidence_mark_is_not_a_change` |
| FR-005, SC-004 | `tests/activity_log.rs::failed_branch_deletion_logs_gits_message` (temp repo with the branch checked out elsewhere); rig `activity_held_failure_logged_once_per_occurrence` |
| FR-006, FR-007, FR-008, SC-002 | `tests/activity_log.rs::no_prompt_or_screen_marker_reaches_the_log` (Quick, initial, and held prompts with markers; screens with markers; a fake host whose send error echoes the prompt); rig `activity_prompt_failures_use_fixed_reasons`; guard `activity_never_names_prompt_or_screen_types` |
| FR-009, FR-010 | `src/clock.rs` `rfc3339_millis_*` tables; `src/activity/encode.rs` `time_and_kind_come_first`; rig `activity_same_time_entries_keep_action_order` (`FixedClock`) |
| FR-011 | `src/activity/encode.rs` `escape_table_covers_c0_del_c1_and_line_separators`, `every_line_parses_back_with_serde_json`, `field_order_is_fixed_per_kind` |
| FR-012 | `src/activity/encode.rs` `long_message_is_cut_at_a_char_boundary_with_the_mark`, `longest_value_is_cut_first_then_the_next`, `time_and_kind_are_never_cut`, `truncated_line_is_valid_json_and_at_most_4096_bytes` |
| FR-013, SC-003 | `src/activity/file.rs` `ten_limits_of_entries_stay_bounded_after_every_write`, `trim_keeps_newest_whole_lines_within_three_quarters`, `interrupted_trim_leaves_previous_log_readable` (hook after each `WriteStep`) |
| FR-014 | `src/activity/file.rs` `oversized_existing_file_is_trimmed_at_next_write`, `partial_last_line_gets_a_newline_before_the_entry`, `non_utf8_and_non_json_lines_are_ordinary_lines` |
| FR-015, A-3 | `src/platform.rs` `state_dir_for` tests (existing); `tests/activity_log.rs::log_is_created_in_the_state_dir` |
| FR-016, SC-005 | `src/activity/file.rs` `new_file_has_mode_0600`, `wider_mode_is_narrowed_before_the_next_entry` |
| FR-017, SC-005 | `tests/architecture.rs::no_network_code_in_src` and `dependencies_are_exactly_the_planned_set` (both unchanged and still passing) |
| FR-018, SC-006 | `src/activity/file.rs` `unwritable_path_drops_the_entry_without_panic`, `deleted_file_is_created_again`; `tests/activity_log.rs::unwritable_log_changes_no_action` (`activity.log` is a directory) |
| FR-019, SC-007 | `tests/activity_log.rs::idle_manager_writes_no_entries`; existing `tests/budgets.rs` checks pass |
| FR-020 | The whole existing suite passes. Only the `Services` and `LaunchDeps` constructors gain the `activity` field. |
| FR-021 | Review scope: no key, setting, or view is added. `tests/architecture.rs` is unchanged except for the new guards. |
| SC-008 | `tests/activity_log.rs::create_stop_delete_isolated_session_logs_each_action_in_order` reads the file with `BufRead::lines` and checks that each line has `time`, `kind`, and `session` |

## 3. Scenarios

### A. Actions of an isolated session (User Story 1)

1. Use `TempEnv` with a fake `claude`, a temp git repository `api` with one commit, and launch
   through `LaunchDeps::default()` with the interactive terminal probe.
2. Create the isolated session `fix-login`. Wait until its displayed status is not Starting. Stop
   it and wait for Exited. Delete it with "delete everything".
3. Read `<state dir>/activity.log`.

**Expected**: the kinds appear in this order:

1. `workspace_created` (`branch` = `oxherd/fix-login`, `path` = the worktree);
2. `session_created` (`tool` = `claude`);
3. `status_changed` `starting` → …;
4. `session_stopped`;
5. `status_changed` … → `exited`;
6. `session_deleted` (`workspace` = `removed`);
7. `workspace_removed`.

Every line parses as JSON, and its `time` matches `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$`.

### B. No prompt or output leaks (User Story 2)

1. Send a Quick prompt containing `MARKER-QUICK-7f3a`. Spawn a session with the initial prompt
   `MARKER-INIT-91c2`. Hold a prompt `MARKER-HELD-0b5e` for a Starting session.
2. The fake tool prints `MARKER-SCREEN-44d1`.
3. In the rig, a scripted host fails `send_text` with a detail that echoes the prompt.

**Expected**:

- `grep -c MARKER` on the log is 0 (the test reads the file and asserts no marker substring).
- At least one `prompt_sent` line exists.
- The failure line is `"action":"send_prompt"` with `"reason":"the session host refused the input"`.

### C. Status changes and errors (User Story 3)

1. Use the rig with the scripted screens Working, Waiting, Idle, and then an ended pane.
   **Expected**: 4 `status_changed` lines, with `from`/`to` pairs `starting`→`working`,
   `working`→`waiting`, `waiting`→`idle`, and `idle`→`exited`. A tick with an unchanged screen
   adds 0 lines.
2. Use a temp repo where `oxherd/fix-login` is checked out in a second worktree, then delete the
   session with "delete everything". **Expected**:
   - `session_deleted` with `workspace` = `partly_removed`;
   - `workspace_removed`;
   - `error` with `action` = `remove_workspace`, `branch` = `oxherd/fix-login`, and `message`
     equal to git's stderr.

### D. Bounded size (User Story 4)

1. Use `FileLog::with_limit(tmp, LogLimit::new(8_192))` and record 10 × 8,192 bytes worth of
   entries.
2. After each write, assert:
   - `len ≤ 8_192`;
   - the last line is the entry just written;
   - every line parses as JSON;
   - the first line is newer than the previous first line whenever a trim happened.
3. Seed a 100 KiB file and write one entry. **Expected**: the file is at most 6,144 bytes and
   ends with the new entry.
4. Stop a trim after each `WriteStep`. **Expected**: `activity.log` is the old content (before
   `Renamed`) or the new content (from `Renamed` on), and never a mix.

### E. Local and private (User Story 5)

1. Write the first entry. **Expected**: mode `0600`.
2. `chmod 0644` the file, then write. **Expected**: mode `0600`.
3. Make `activity.log` a directory, then create and delete a session through the rig and through
   real tmux. **Expected**: the same notices, statuses, and saved state as with a writable log.
   No panic, and no notice mentions the log.

## 4. Manual reading (operator, optional)

```bash
tail -f "${XDG_STATE_HOME:-$HOME/.local/state}/oxherd/activity.log"     # Linux
tail -f "$HOME/Library/Application Support/oxherd/activity.log"          # macOS
grep '"session":"fix-login"' activity.log
```

This section is not a gate. It shows what SC-008 promises.
