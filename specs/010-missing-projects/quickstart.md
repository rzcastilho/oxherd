# Quickstart: Validating Missing Project Directories

**Feature**: 010 (breakdown 003) | **Plan**: [plan.md](./plan.md) | **Contracts**: [availability](./contracts/availability.md), [main-screen](./contracts/main-screen.md) | **Data model**: [data-model.md](./data-model.md)

Everything here runs in the `autonomous` container. Nothing needs a human, a real agent tool, a
real terminal, or the network (FR-021). The tests replace them as follows:

- **Directories**: real `tempfile` directories renamed, removed, or replaced by a file or a
  dangling symlink (integration); the `PathProbe` fake for per-path answers and the
  permission-denied case (unit; research R-17).
- **Time**: `FakeTimer` and an explicit `now` passed to `App::check_projects`; the interval is
  `SessionTiming.project_check`.
- **Session host**: `ScriptedHost` (unit) or a private throwaway tmux socket (integration).
- **Workspaces**: the recording fake `WorkspaceGateway` (unit, counts calls) or real git
  worktrees in temporary repositories (integration).

## 1. Gates (all must exit 0)

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (same as 008/009 quickstart §1):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

Run only this feature's tests while iterating:

```sh
cargo test --lib projects::availability
cargo test --lib projects::tests
cargo test --lib ui::tests::missing
cargo test --lib ui::render
cargo test --test missing_projects
```

## 2. Requirement → test map

Test names are the intended names; `tasks.md` may refine them but must keep one exit-code check
per row. "unit" = `#[cfg(test)]` in the named file; "real" = real directories, real git, and a
throwaway tmux socket in `tests/missing_projects.rs`.

| Requirement | Test (file) | Kind |
|---|---|---|
| FR-001, C-1: three missing cases (removed, file, dangling link / not-a-directory parent) | `dir_state_classifies_each_probe_answer` (`src/projects/availability.rs`); `a_removed_a_file_and_a_dangling_link_are_missing` (real dirs, `StdDirProbe`, same file) | unit |
| FR-005, SC-007: permission denied changes nothing, no message | `an_inconclusive_probe_keeps_mark_and_flag` (`src/projects/availability.rs`); `inconclusive_pass_raises_no_notice` (`src/ui/mod.rs`, `mod missing`) | unit |
| C-3: one `metadata_is_dir` per project, `git_entry` only for present | `a_pass_probes_each_project_once_in_order` (`src/projects/availability.rs`) | unit |
| FR-002, C-2, US1-2: marked from the first frame; inconclusive launch is available | `launch_marks_a_missing_project_before_the_first_frame`, `launch_with_inconclusive_probe_shows_no_mark` (`src/launch.rs`) | unit |
| FR-003, C-3, SC-001: marked within one interval, not later than 5 s; runs with zero live sessions; none with zero projects | `check_runs_every_interval_without_live_sessions`, `no_check_is_scheduled_without_projects`, `removed_directory_is_marked_within_two_seconds` (`src/ui/mod.rs`) | unit |
| FR-003, C-4: no check while attached; first loop after detach checks before the draw | `no_check_runs_while_attached`, `list_after_detach_already_shows_the_mark` (`src/ui/mod.rs`, `ScriptedClient`) | unit |
| R-06: idle loop wakes for the check; attached loop does not busy-wait | `next_wake_includes_the_project_check`, `attached_sleep_ignores_the_project_check` (`src/ui/mod.rs`) | unit |
| FR-004, C-5: one write per changed pass; no write for marks only; failed write → one notice over several passes | `flag_change_is_saved_once`, `mark_change_alone_never_writes`, `failed_flag_save_raises_one_notice` (`src/ui/mod.rs`) | unit |
| FR-004, US1-5, US4-4: `.git` gone → flag updated, not missing | `a_directory_without_git_updates_the_flag_and_stays_available` (`src/projects/availability.rs`) | unit |
| FR-006, FR-008, SC-001, US1-1: two running sessions keep status and time; no host input; no file change | `renamed_project_is_marked_and_its_sessions_keep_running` (`tests/missing_projects.rs`) | real |
| US1-4: a session of a missing project ends on its own → row Exited, group stays marked | `session_exit_in_missing_project_shows_exited_and_keeps_mark` (`src/ui/mod.rs`) | unit |
| FR-007, C-14, US1-3: header word unfolded and folded; rows unchanged | `missing_header_unfolded_and_folded` (`src/ui/render.rs`, snapshot) | unit |
| C-15: Unassigned never marked | `unassigned_group_is_never_checked_or_marked` (`src/ui/mod.rs`) | unit |
| FR-009, SC-002, US4-1/2: mark clears within one interval; `n` opens the form again | `a_present_project_leaves_the_missing_set` (`src/projects/availability.rs`), `restored_directory_clears_the_mark_and_opens_the_form` (`src/ui/mod.rs`) | unit |
| FR-009, SC-002, US4-1/2: same, real directory renamed back | `restored_directory_clears_the_mark_and_new_session_works` (`tests/missing_projects.rs`) | real |
| US4-3: refusal notice stays after the mark clears | `refusal_notice_stays_after_the_mark_clears` (`src/ui/mod.rs`) | unit |
| FR-010, C-8, SC-003, US2-1/2/3: `n` on header or session row refused with exact text; no form, no host/workspace call, no write | `new_session_on_missing_project_is_refused` (`src/ui/mod.rs`, header and row cases) | unit |
| FR-010, C-6, US2-7: `p` on a missing header refused; `p` on a running row opens the input | `quick_prompt_on_missing_header_is_refused`, `quick_prompt_on_running_row_of_missing_project_opens` (`src/ui/mod.rs`) | unit |
| US2-5: attach, stop, and quick prompt on a running row of a missing project behave as for any session | `attach_on_running_row_of_missing_project_attaches`, `stop_on_running_row_of_missing_project_stops`, `quick_prompt_on_running_row_of_missing_project_opens` (`src/ui/mod.rs`) | unit |
| C-7: missing refusal before limit and no-tool | `missing_refusal_comes_before_limit_and_no_tool` (`src/ui/mod.rs`) | unit |
| US2-6: refusal dismissed by next non-Quit key | `missing_refusal_is_dismissed_by_the_next_key` (`src/ui/mod.rs`) | unit |
| FR-011, C-9, US2-4: directory removed after the form opened → inline line, fields kept, mark set, zero host/workspace calls, zero writes; inconclusive keeps OS error | `confirm_in_vanished_directory_is_refused_inline`, `confirm_with_inconclusive_probe_keeps_os_error` (`src/ui/mod.rs`) | unit |
| FR-012, C-16: key summary unchanged | `key_summary_unchanged_for_missing_project` (`src/ui/render.rs`) | unit |
| FR-014, C-10a, SC-004, US3-1/4: isolated question text, Working and not, no counts, `k` only, zero workspace calls | `missing_isolated_delete_question` (`src/ui/render.rs` snapshot, both variants); `missing_isolated_delete_needs_k` (`src/ui/mod.rs`) | unit |
| FR-014, C-10b, US3-1a: plain question with added line, both variants | `missing_plain_delete_question` (`src/ui/render.rs`) | unit |
| FR-015, FR-016, C-13, US3-2/3: confirm ends agent, removes record, no disk change, notice text | `missing_delete_keeps_workspace_and_says_so` (`src/ui/mod.rs`); `delete_in_missing_project_leaves_worktree_and_branch` (`tests/missing_projects.rs`, `snapshot_dir` and `git branch` before/after) | unit + real |
| FR-016, C-12: untouched auto-removal skipped, no git call | `untouched_workspace_of_missing_project_is_kept` (`src/ui/mod.rs`) | unit |
| FR-018, C-11: both orders | `missing_question_answered_after_directory_returns_touches_nothing`, `removing_choice_reasks_when_project_goes_missing` (`src/ui/mod.rs`) | unit |
| FR-013, C-17, US3-5: last session deleted → project still marked, removable | `last_session_deleted_project_stays_marked_and_removable` (`src/ui/mod.rs`) | unit |
| FR-017: available project's Delete unchanged | existing 004 delete tests in `src/ui/mod.rs` and `tests/workspaces.rs` (no change) | unit + real |
| FR-019: messages say what happened, unchanged, next step; no prompt text | covered by the exact-text assertions above | unit |
| FR-020: Linux and macOS | `.github/workflows/ci.yml` matrix runs every test above | CI |
| SC-005: ≤ 3 keys | the refusal and delete tests above drive exactly those keys | unit |
| SC-006: 10 sessions with a missing project interactive within 1 s; idle CPU < 2% with the 2 s pass running | `ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second`, `idle_cpu_with_a_missing_project_stays_under_two_percent` (`tests/budgets.rs`) | real |

## 3. Scenarios

### A. Directory renamed while two agents run (US1, US4)

1. Prerequisite: `tests/missing_projects.rs` creates a temp git repo `api`, seeds `state.json`
   with it and two records, and starts both on a throwaway tmux socket.
2. Launch in process; call `check_projects` once: no mark.
3. Rename `api` → `api-old`; call `check_projects(now + project_check)`.
4. Expected: rendered header contains `api  missing`; both rows still `Working` with the same
   time in status; tmux send-keys log empty; `snapshot_dir` of the temp root shows only the
   rename the test made; `state.json` bytes unchanged.
5. Rename back; next pass. Expected: no `missing`; `n` opens the form.

### B. New session refused (US2)

1. Launch with a project whose path does not exist (marked at launch).
2. Press `n`. Expected: `Mode::Browse`, one notice equal to M-P-MISSING with the path, no host
   create request, no workspace call, `state.json` unchanged.
3. Press any key. Expected: notice gone.

### C. Delete in a missing project (US3)

1. Real repo with one isolated session (real worktree and branch `oxherd/<name>`), agent Exited.
2. Remove the project directory (`fs::rename` to a sibling, so the worktree folder stays).
3. Next pass, then `X`. Expected: M-P-MISSING-DELETE text, no counts.
4. Press `k`. Expected: record gone from list and `state.json`; worktree folder and branch still
   present; notice M-P-MISSING-DELETED names the folder and `oxherd/<name>`.

### D. Inconclusive check (SC-007), unit only

`PathProbe` answers `Fault::denied()` for one path. Expected after several passes: mark and flag
unchanged, zero notices, zero writes. (A `chmod` integration test is not used: the container may
run as root, where permission checks pass.)
