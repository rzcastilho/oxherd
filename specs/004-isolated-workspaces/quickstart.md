# Quickstart: Validate the isolated-workspaces slice

Runnable validation guide for [plan.md](./plan.md). Formats and texts are in
[contracts/](./contracts/); entities in [data-model.md](./data-model.md); decisions in
[research.md](./research.md). Every check is decided by an exit code; no person, real terminal,
real agent tool, credentials, or network is needed.

## 0. Prerequisites

- The `autonomous` container (or any Linux/macOS machine) with the tools of `.autonomous.toml`:
  Rust 1.100.1 through mise, `tmux`, `git` (base image; container git 2.39.5; ≥ 2.36 needed for
  `worktree list --porcelain -z`, W-05), `/bin/sh`, `pgrep`.
- No real `claude`: fake agents named `claude` (shell scripts) on a temporary `PATH`, as in 003.
- Every git test builds its repositories inside a `TempDir` that is the project's **parent**, so
  `<project>-oxherd` is created inside the `TempDir` and removed with it.
- Every integration test puts the recording `git` shim (`tests/common/mod.rs`) first on `PATH`;
  the shim logs argv to `<tmp>/git.log` and `exec`s the real git.

## 1. Mandatory gates

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four exit 0. Afterwards no test residue remains (003 check, plus no `*-oxherd` folder outside
a removed `TempDir`):

```sh
pgrep -f 'oxherd-fake-agent' ; test $? -eq 1
```

## 2. Scenario map (requirement → automated check)

Test names are the planned names; `tests/workspaces.rs` is new (in-process `App` + real git +
real throwaway tmux server + recording git shim). "unit" = `src/` tests with
`ScriptedWorkspaces` / `ScriptedGitRunner` / `FaultyFs`.

| Requirement / scenario | Check | Kind |
|---|---|---|
| US1-1, FR-001 switch on by default, Tab/Space | `src/ui/form.rs` key tests; `src/ui/render.rs` form snapshot | unit |
| US1-2, FR-005 branch at checked-out commit, worktree beside project, agent cwd | `tests/workspaces.rs::isolated_session_runs_in_its_worktree` (fake agent writes `pwd`) | integration |
| US1-3, FR-011 row shows branch; project dir unchanged | same test + `snapshot_dir(project)`, `HEAD` and branch before/after; render snapshots at 100/40/24 columns | integration + unit |
| US1-4, FR-003 uncommitted note, not carried | `tests/workspaces.rs::uncommitted_changes_stay_in_the_project_dir`; `src/ui` toggle test (US3-6) | integration + unit |
| US1-5 detached HEAD base | `tests/workspaces.rs::detached_head_is_the_base` | integration |
| US1-6, SC-001 two sessions never share files | `tests/workspaces.rs::two_isolated_agents_never_see_each_others_files` | integration |
| US1-7, FR-012 untouched workspace removed on immediate exit | `src/ui` unit with virtual timer + `ScriptedHost` first listing "ended"; `tests/workspaces.rs::agent_that_exits_at_once_leaves_no_workspace` | unit + integration |
| US1-8, FR-012 traces keep the workspace | `tests/workspaces.rs::agent_that_writes_and_exits_keeps_its_workspace`; unit: branch moved / HEAD moved / ignored-file-only cases | integration + unit |
| FR-012 automatic removal fails | unit: `ScriptedWorkspaces` remove → `Remaining` ⇒ row keeps branch, M-W-AUTO-REMAINS | unit |
| US2-1, FR-015, SC-008 clean delete | `tests/workspaces.rs::clean_delete_removes_worktree_and_branch` | integration |
| US2-2…4, FR-014, FR-016, SC-006 counts and dialog | `src/workspace` parser tests (spec fixture ⇒ 6); `tests/workspaces.rs::delete_dialog_counts_{changed,unmerged,both}`; unmerged fixtures: tag-only (counted), `origin/<x>` only (not counted), other `oxherd/*` (not counted), merged commit (not counted), detached commit in worktree (counted) | unit + integration |
| US2-2, SC-005 default cancel | `src/ui` unit: `Enter`, `Esc`, `x`, `Y`, `D` cancel; `ScriptedWorkspaces` records no `remove` | unit |
| US2-5, FR-017, SC-008 keep | `tests/workspaces.rs::keep_releases_workspace_untouched` (snapshot of worktree + branch oid equal) | integration |
| US2-6, FR-017 delete everything | `tests/workspaces.rs::delete_everything_removes_dirty_workspace` | integration |
| US2-7, FR-018 running agent: stop then re-check | `src/ui` unit: stop via `RecordingSignals`; second `inspect` returns more ⇒ dialog reopened, no `remove`; equal ⇒ save then `remove` | unit |
| FR-018 order: save before removal; save failure keeps all | `src/ui` unit: failing `MemorySink` ⇒ M-S-SAVE-DELETE, no `remove` call | unit |
| US2-8, FR-020 non-isolated delete and Stop unchanged | existing 003 tests stay green; unit: no gateway call for `Plain` | unit |
| US2-9, FR-019, SC-007 never run forbidden ops | `tests/architecture.rs::workspace_never_names_forbidden_git_ops`; `src/workspace/git.rs` argv table test; every `tests/workspaces.rs` test asserts `git.log` ⊆ allowed set | unit + integration |
| US3-1…3, FR-002 unavailable reasons | `src/workspace` unit per reason and order; `tests/workspaces.rs::switch_disabled_{plain_dir,no_commits,subdirectory,no_git}` (no-git: `PATH` without git) | unit + integration |
| FR-002 missing git never blocks launch | `tests/launch_cli.rs` and `tests/workspaces.rs::no_git_still_creates_project_dir_sessions` | integration |
| US3-4 switch off ⇒ project dir | `tests/workspaces.rs::switch_off_runs_in_project_dir_without_branch` | integration |
| US3-5, FR-004 shared-files warning only for project-dir sessions | `src/ui` unit snapshots (isolated live session ⇒ no warning) | unit |
| US4-1, US4-2, US4-7, FR-008 collisions | `src/workspace` unit per rule of W-06; `tests/workspaces.rs::collision_{branch,folder,case_only,oxherd_branch,registered_worktree,root_is_file,root_case_only}` (each asserts no change) | unit + integration |
| US4-3, FR-007, SC-003 rollback at each step | `src/workspace` unit: one injected failure per step (`FaultyFs` `StorageFull` / `PermissionDenied`, `ScriptedGitRunner` exit 128); `tests/workspaces.rs::disk_full_at_{branch,worktree}_leaves_repository_unchanged` (`OXHERD_TEST_GIT_FAIL`), `read_only_parent_leaves_repository_unchanged` (chmod 0555 on the `TempDir` subfolder, skipped with a printed reason when running as root) | unit + integration |
| FR-009 failures after the workspace exists | `src/ui` unit: `ScriptedHost` create error / failing sink ⇒ `rollback` called, inline 003 text + ` The isolated workspace was removed again.` | unit |
| US4-4…6, FR-010 n / p / cancel | `src/ui` unit per key; `tests/workspaces.rs::run_in_project_dir_after_collision` | unit + integration |
| SC-004 dialog choices and verbatim text | `src/ui/render.rs` snapshots with a multi-line `<os>` | unit |
| US5-1, FR-021 folder removed by hand | `tests/workspaces.rs::delete_after_folder_removed_cleans_registration_and_branch` (report text exact) | integration |
| US5-2 folder gone, branch has unmerged commits | `tests/workspaces.rs::folder_gone_with_unmerged_commits_asks_first` | integration |
| US5-3, FR-022, SC-009 branch checked out elsewhere | `tests/workspaces.rs::branch_checked_out_elsewhere_is_reported` (second worktree made by the test) | integration |
| US5-4, FR-022 folder cannot be removed | `src/workspace` unit (`ScriptedGitRunner` remove fails) + `tests/workspaces.rs::locked_worktree_is_reported` (`git worktree lock` done by the test) | unit + integration |
| US5-5, FR-023 check impossible | `tests/workspaces.rs::project_dir_gone_offers_only_keep`; unit: git missing at Delete | unit + integration |
| FR-024 saved state v4 | `tests/state_store.rs` (see [contracts/state-store.md](./contracts/state-store.md) Verification) | integration |
| FR-024a environment and no submodules | `tests/workspaces.rs::git_dir_in_environment_cannot_redirect` (second repo byte-compared); argv table test has no `submodule` | integration + unit |
| FR-025 counts not stored | `tests/state_store.rs` round trip: no count fields written | integration |
| FR-026 message texts | `src/ui` exact-text tests for every M-W-* | unit |
| SC-002 creation ≤ 3 s | `tests/budgets.rs::isolated_session_running_within_three_seconds` (9,000-file repository) | integration |
| SC-010 keyboard only | every integration test drives `App` only through `KeyEvent`s | integration |
| macOS | CI matrix (out of autonomous scope) | CI |

## 3. Scripted smoke run (optional)

```sh
cargo build --release
T=$(mktemp -d); mkdir -p "$T/bin" "$T/state" "$T/proj"
git -C "$T/proj" init -q && git -C "$T/proj" -c user.email=t@t -c user.name=t commit -q --allow-empty -m init
printf '#!/bin/sh\npwd > "%s/cwd"\nexec sleep 600\n' "$T" > "$T/bin/claude"; chmod +x "$T/bin/claude"
tmux -L smoke new-session -d -x 110 -y 20 \
  "env TMUX_TMPDIR=$T PATH=$T/bin:/usr/bin:/bin XDG_STATE_HOME=$T/state $PWD/target/release/oxherd"
tmux -L smoke send-keys a "$T/proj" Enter n Enter
sleep 2
tmux -L smoke capture-pane -p | grep -q 'oxherd/session-1'
test "$(cat "$T/cwd")" = "$T/proj-oxherd/session-1"
git -C "$T/proj" rev-parse --verify -q refs/heads/oxherd/session-1
tmux -L smoke kill-server; TMUX_TMPDIR=$T tmux -L oxherd kill-server; rm -rf "$T"
```

Expected: every command exits 0. `tests/workspaces.rs` automates the same flow.
