---

description: "Task list for Isolated Workspaces with Safe Cleanup"
---

# Tasks: Isolated Workspaces with Safe Cleanup

**Input**: Design documents from `/specs/004-isolated-workspaces/`

**Prerequisites**: plan.md, spec.md, research.md (W-01 … W-21), data-model.md, contracts/ (`git-gateway.md`, `state-store.md`, `main-screen.md`), quickstart.md

**Tests**: Included. The constitution (II) and the plan (W-18) require tests written before or with the code, decided by exit code. Expected argv lists, JSON, and message texts come from the contracts (exact text), not from running code.

**Organization**: Tasks are grouped by user story. Foundational work (workspace gateway, saved state v4, session extension, services wiring) blocks every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 … US5, from spec.md
- `data-model.md` field citations use the form `data-model.md` `Entity.field`. The canonical constraint lives there; tasks do not restate it.
- Decision ids `W-xx` are in research.md; message ids `M-W-*` are in contracts/main-screen.md; `M-S-*` ids are 003's.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`, helpers in `tests/common/mod.rs`. Unit tests live in `#[cfg(test)]` modules next to the code. Gates (quickstart §1): `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Test scaffolding and architecture fences that every later task relies on.

- [X] T001 [P] Extend `tests/common/mod.rs` with the git helpers (quickstart §0, W-18): `git_repo(parent: &TempDir, name, commits)` building a repository whose parent folder is the `TempDir` (commits use `-c user.name`/`-c user.email`, no global identity), helpers to add a tag, a remote-tracking ref (`update-ref refs/remotes/origin/<x>`), a detached commit, and a second worktree; the recording `git` shim (`install_git_shim(dir)` writes a `sh` script first on `PATH` that appends its argv to `<tmp>/git.log` and `exec`s the real git found before the shim was prepended; with `OXHERD_TEST_GIT_FAIL=<subcommand>` it prints `fatal: could not write: No space left on device` and exits 128 for that subcommand); `assert_git_log_allowed(log)` (every logged subcommand is one of the ten `GitOp` rows of git-gateway.md: `rev-parse`, `for-each-ref`, `worktree list|add|remove`, `status`, `rev-list`, `branch`); `repo_snapshot(project)` (output of `for-each-ref`, `worktree list --porcelain`, plus `snapshot_dir` of the parent folder) for before/after equality; `state_json_v4` builder and `seed_isolated_session`. Reuse `HostGuard`, `fake_agent_pwd`, `fake_agent_exit`, `snapshot_dir`, and `wait_until` from 003.
- [X] T002 [P] Update `tests/architecture.rs` (W-01, W-14, W-17): the `"git"` program literal appears only under `src/workspace/`; `remove_file`/`remove_dir`/`remove_dir_all` only under `src/store/` and `src/workspace/fs.rs`; new `workspace_never_names_forbidden_git_ops` scanning `src/workspace/` production code for the literals `"commit"`, `"merge"`, `"rebase"`, `"push"`, `"pull"`, `"fetch"`, `"stash"`, `"reset"`, `"prune"`, `"clean"`, `"checkout"`, `"submodule"`; `"tmux"` stays fenced to `src/session_host/`; `Command::new` only in `src/process.rs`; dependency-name list and `no_network_code_in_src` unchanged (W-21).

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The git gateway, saved state version 4, the session extension, and the services wiring. No user story starts before this phase is complete.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

### Workspace domain and gateway (`src/workspace/`)

- [X] T003 Create `src/workspace/mod.rs` and declare `pub mod workspace;` in `src/lib.rs` (W-01, W-04, W-13): `Workspace` with `path`, `branch`, `base`, `removed`; `ObjectId` with `ObjectId::parse`; the pure helpers `workspace_root`, `workspace_path`, `branch_name`, `Workspace::matches`; `Availability`, `Unavailable { GitMissing, NotTopFolder, NoCommits, NoParent }` and `Unavailable::reason_line(path)` with the exact M-W-UNAVAILABLE-* texts. Cite data-model.md `Workspace.path`, `Workspace.branch`, `Workspace.base`, `Workspace.removed`, and `ObjectId` for the field and id rules. Unit tests: path/branch derivation for a path with a trailing component of mixed case, `NoParent` for `/`, `matches` true/false per field, `ObjectId` accepts 40 and 64 lower-case hex and refuses 39, 41, 63, 65, upper case, and non-hex, one reason line per variant.
- [X] T004 [P] Create `src/workspace/fs.rs` (W-14): `WorkspaceFs` trait (`entry_kind` absent/folder/other, `entries`, `create_dir` single level failing when present, read-only `canonical_location` per research W-05, `remove_empty_dir`, `remove_created_tree`) and `StdWorkspaceFs` over `std::fs`; this file is the only deletion site outside `src/store/`. Unit tests in `TempDir`: each method, `create_dir` refuses an existing path, `remove_empty_dir` refuses a non-empty folder, `canonical_location` of a missing path under a symlinked parent equals the real parent joined with the missing components, and a path with no existing ancestor is returned as written.
- [X] T005 [P] Create `src/workspace/parse.rs` (W-05, W-08, W-09; depends on T003): parsers for `status --porcelain=v2 -z` (count paths: `1`, `2` skipping the following original-path field, `u`, `?`; deduplicated), `worktree list --porcelain -z` (records with `worktree`, `branch refs/heads/<short>`; empty field ends a record), `for-each-ref` branch lines (`<oid> refs/heads/<short>`), and the `rev-list --count` integer. Unit tests: the spec fixture (one modified, one staged-and-modified, one deleted, one renamed, an untracked folder with 2 files) prints exactly 6 entries; a path containing a space and a newline; detached and bare worktree records; malformed input returns an error, never a panic.
- [X] T006 [P] Create `src/workspace/collision.rs` (W-06; depends on T003): pure `find_collision(name, branches, worktrees, root_state, parent_entries, entries, target)` returning the first collision after Unicode `to_lowercase`, in the order of W-06 (branch `oxherd`, branch `oxherd/<name>` or `oxherd/<name>/…`, `<root>` not a folder, an entry of `<parent>` equal to `<dirname>-oxherd` that is not `<root>` itself, entry equal to `<name>`, worktree record at `<target>`), reporting the spelling found; record paths and `<target>` arrive already through `canonical_location` (research W-05), so the function stays pure. Unit tests: one per rule, `oxherd/Fix-Login` against `fix-login`, a branch `Oxherd`, a prefix `oxherd/fix-login/x`, a registered worktree whose folder is gone, no collision on `oxherd-other`; for project `api`: `<root>` absent and parent entry `API-oxherd` collides as `folder <parent>/API-oxherd already exists`, `<root>` present with parent entries `api-oxherd` and `API-oxherd` collides on `API-oxherd`, `<root>` present with the single parent entry `API-oxherd` (case-insensitive volume) is no collision, parent entry `api-oxherd-old` is no collision.
- [X] T007 [P] Create `src/workspace/git.rs` (W-02, W-03, W-17, W-19; depends on T003): `GitOp` enum with exactly the ten variants of git-gateway.md and `GitOp::argv()` (every argv starts `-C <dir>`), the scrubbed `ChildEnv::Exactly` environment (seven `GIT_*` names removed from the launch snapshot), `find_executable("git")` on every call, 30 s deadline through `ProcessRunner::run`, and the failure-detail rules (stderr trimmed of one trailing newline, else stdout, else `git <subcommand> exited with status <code>.`; spawn error text; timeout text; `git was not found on the search path.`). Unit tests: a table test mapping every `GitOp` to its exact argv (no `submodule`, no `--force` outside `RemoveWorktree { force: true }`), environment scrubbing with all seven names set, each failure-detail rule.
- [X] T008 Create `src/workspace/fake.rs` (`#[cfg(test)]`, declare in `mod.rs`; depends on T004): `ScriptedGitRunner` (a `ProcessRunner` returning one scripted `ProcessOutput` per call and recording argv and env) and `FaultyFs` (a `WorkspaceFs` failing a chosen call with a chosen `io::ErrorKind`, e.g. `PermissionDenied`, `StorageFull`, and optionally rewriting a path prefix in `canonical_location`, e.g. `/var/` to `/private/var/`).
- [X] T009 [P] Create `src/workspace/create.rs` (W-06, W-07; depends on T004, T006, T007, T008): `CreatePlan`, `Ledger`, `CreateStep`, `CreateError`, `RollbackReport`, the `create` sequence (availability → collision pre-check → shared folder → `CreateBranch` → `AddWorktree`) recording each effect in the ledger as it happens, and `rollback(ledger)` in reverse order (worktree record matched by canonical location, research W-05, removed by the path git listed → partial folder only when `!target_existed` → branch → root only when `root_created`, each step attempted even after an earlier failure, each failure a `Remaining` entry with verbatim text). `what` and `detail` per the git-gateway.md `create` table. Unit tests with `ScriptedGitRunner` and `FaultyFs`: one injected failure per step (`StorageFull`, `PermissionDenied`, git exit 128) asserting the exact rollback calls and `RollbackReport`; a pre-existing `<root>` is never removed; a parent entry differing from `<dirname>-oxherd` only by case stops at the collision step with no `create_dir` and no git write; a failed rollback step still runs the next ones; a failed listing during the pre-check reports `the repository could not be read` plus detail; a `FaultyFs` whose `canonical_location` maps `/var/…` to `/private/var/…` with a record listed under `/private/var/…` collides under rule 6 and rollback removes that record by its listed path.
- [X] T010 [P] Create `src/workspace/inspect.rs` (W-08, W-09; depends on T005, T007, T008): `Inspection { Present, FolderGone, Unverified }`, `Inspection::is_untouched(base)`, and `inspect` per git-gateway.md (git missing, `Branches`, folder absent → `Worktrees` for `registered`, folder present → `HeadCommit(<w>)`, `Status(<w>)`, `UnmergedCount([branch_tip, head])`; no tip means 0 without running git). Unit tests with `ScriptedGitRunner`: every branch of the method, any failing command yields `Unverified` carrying the verbatim detail, `is_untouched` false when `changed > 0`, the branch moved, or HEAD moved.
- [X] T011 [P] Create `src/workspace/remove.rs` (W-10; depends on T005, T007, T008): `RemovalReport`, `Remaining`, and `remove` per git-gateway.md (`RemoveWorktree(<w>, force)` when present; stale registration removed only when `Worktrees` has a record at the path by canonical location, research W-05, naming the record's listed path; `DeleteBranch` when listed; `checked_out_at` from the record whose `branch` is `refs/heads/oxherd/<n>`; no retry, no second `--force`). Unit tests with `ScriptedGitRunner`: clean removal, folder already gone with and without a registration, branch already gone, branch deletion refused with `checked_out_at`, folder removal refused (branch still attempted), every failure carries the verbatim text, a folder already gone whose registration git lists under the real path (a `FaultyFs` mapping `/var/…` to `/private/var/…`) still removes the stale registration and then the branch.
- [X] T012 Add `WorkspaceGateway` and `GitWorkspaces` to `src/workspace/mod.rs` (depends on T009, T010, T011): the trait of data-model.md ("WorkspaceGateway") and the production implementation holding the `PATH` value, the launch environment snapshot, a `ProcessRunner`, and a `WorkspaceFs`; `availability` per W-04 (git → `TopLevel` compared by device and inode via `std::os::unix::fs::MetadataExt` → `HeadCommit` → parent), `has_uncommitted` (`Status` count > 0, failure → `Err(detail)`), and thin delegation of `create`, `rollback`, `inspect`, `remove`. Unit tests with `ScriptedGitRunner`: each `Unavailable` reason and the order of the four checks, a symlinked project directory still equals its top level, git removed between two calls, `has_uncommitted` true/false/`Err`.
- [X] T013 Add `ScriptedWorkspaces` to `src/workspace/fake.rs` (`#[cfg(test)]`; depends on T012): a `WorkspaceGateway` with scripted answers per method (a queue per method, last answer repeated) that records every call with its arguments; this is the default gateway in `src/ui/` tests.

### Sessions and saved state version 4

- [X] T014 [P] Extend `src/sessions/mod.rs` (data-model.md "Session (extended)"; depends on T003): `Session.workspace: Option<Workspace>` with `isolated == workspace.is_some()`, `Location::{ProjectDir, Branch, Removed}` and `Session::location()`, `SessionList::with_workspace_removed(id)` (no-op for other ids), `SessionList::shares_project_dir(project)` (non-Exited and no workspace). Cite data-model.md `Session.isolated` and `Session.workspace`. Update every existing `Session { … }` constructor (`workspace: None`). Unit tests: location for the three cases, `with_workspace_removed` only touches the named id and keeps every other field, `shares_project_dir` ignores isolated and Exited sessions, `live_count` counts isolated sessions.
- [X] T015 Saved state v4 in `src/store/mod.rs` and `src/error.rs` (contracts/state-store.md, W-13; depends on T003, T014): `CURRENT_VERSION = 4`, `StoredWorkspace`, `StoredSession.workspace`, conversions both ways, the load classification table (v1/v2 as 003 and not rewritten; v3 valid with every session non-isolated and not rewritten until the first change; v4 rules; version > 4 → `Newer` with `supported = 4` in the message), the five new validation reasons with their exact texts checked after `tool` and before `handle`, default v4 bytes, and no count or availability field ever written. Cite data-model.md `Workspace.path`, `Workspace.branch`, `Workspace.base`, `Workspace.removed`, `Session.isolated`, `Session.workspace`, and `ObjectId` (via `ObjectId::parse`) for the per-field rules; the contract's reason texts are task-specific additions. Unit tests: one per reason row, the v3 acceptance, an unknown field ignored and not written back.
- [X] T016 [P] Update `tests/state_store.rs` (depends on T015): default v4 bytes; `v3_file_loads_with_zero_isolated_sessions_and_is_not_rewritten` (bytes equal until the first change, which writes version 4); v1 and v2 unchanged behavior; a version-5 file is `Newer` with `supported 4` and the file untouched; one fixture per new reason row yielding a damaged copy with the exact reason; round trip of an isolated session; no `changed`/`unmerged` field in the written JSON (FR-025); `0600` after a write.

### Services wiring

- [X] T017 Wire the gateway into the app in `src/launch.rs`, `src/ui/mod.rs`, `src/ui/testing.rs` (W-02, W-03; depends on T012, T013, T015): `Services.workspaces: Box<dyn WorkspaceGateway>` built in `launch.rs` as `GitWorkspaces` from the `PATH` value and the launch environment snapshot (git is not looked up at launch, so a missing git never blocks launch); `src/ui/testing.rs` builds services with `ScriptedWorkspaces`. Existing tests keep passing with no isolated sessions. Unit test in `src/launch.rs`: launch with `PATH` lacking git succeeds.

**Checkpoint**: All four gates pass; the gateway, state v4, and the session extension exist but no isolated-workspace behavior is visible yet.

---

## Phase 3: User Story 1 - Start an agent in its own workspace (Priority: P1) 🎯 MVP

**Goal**: New session with the switch on creates `oxherd/<name>` and a worktree beside the project, starts the agent there, shows the branch in the row, and removes an untouched workspace automatically when the agent ends at once.

**Independent Test**: Temporary repository with one commit, a fake `claude` that records its working directory; launch against a private host and a temp state directory; feed `n` and `Enter`; assert the branch at the project's commit, the worktree at the sibling path, the agent's working directory, the row text, saved state, and that a second session runs elsewhere.

### Tests for User Story 1 ⚠️ Write first, they must fail

- [X] T018 [P] [US1] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedWorkspaces` and `ScriptedHost`: confirm with the switch on calls `create` once and passes `workspace.path` as the host `CreateRequest` directory; session limit refused before any `create` call; a host create error or a failing `MemorySink` calls `rollback` and shows the 003 inline text ending ` The isolated workspace was removed again.`; the session is selected and saved with `isolated: true` and its workspace before it is shown; the project directory is not touched; automatic removal (virtual `PollTimer`): first successful listing showing an unobserved isolated session ended and `inspect` untouched → `remove(force = false)`, `removed = true` and `Exited` in one write, row says `workspace removed`; touched (changes, branch moved, HEAD moved, each separately) → kept; ignored-file-only → removed; listing `Unknown` postpones; session shown alive first is no longer unobserved; removal failure → row keeps the branch, M-W-AUTO-REMAINS; sessions found ended at launch are never removed automatically.
- [X] T019 [P] [US1] Snapshot tests (`TestBackend`) in `src/ui/render.rs` tests: a row per location (`oxherd/fix-login`, `workspace removed`, `project dir`) at 100, 40, and 24 columns with the W-20 narrowing order (branch and removed rows drop the tool, then the location, then truncate the name; `project dir` rows keep the 003 order); the form with the switch on and off, with and without M-W-UNCOMMITTED; the key summary `Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel`. Key-table tests in `src/ui/form.rs`: `Tab`/`Shift+Tab` cycle Tool → Name → Isolated, `Space` toggles on Isolated and types a space on Name.
- [X] T020 [P] [US1] Create `tests/workspaces.rs` with in-process cases against real git, a real throwaway host (`HostGuard`), fake agents, and the recording shim; every test ends with `assert_git_log_allowed`: `isolated_session_runs_in_its_worktree` (branch at the checked-out commit, worktree at `<parent>/<dirname>-oxherd/<name>`, agent `pwd`, row text, saved state, project files/branch/HEAD unchanged via `repo_snapshot`); `uncommitted_changes_stay_in_the_project_dir` (the workspace holds none of them); `detached_head_is_the_base`; `two_isolated_agents_never_see_each_others_files` (SC-001); `agent_that_exits_at_once_leaves_no_workspace`; `agent_that_writes_and_exits_keeps_its_workspace`; `git_dir_in_environment_cannot_redirect` (launch snapshot with the seven `GIT_*` names pointing at a second repository, compared byte for byte afterwards).
- [X] T021 [P] [US1] Add `isolated_session_running_within_three_seconds` to `tests/budgets.rs` (SC-002): a 9,000-file repository, time from confirm until the fake agent has written its `pwd` file, ≤ 3 s.

### Implementation for User Story 1

- [X] T022 [P] [US1] Extend `src/ui/form.rs` (W-15): `FormIsolation { Available { base, uncommitted }, Unavailable(Unavailable) }`, `SessionForm.isolation` and `SessionForm.isolated`, `FormFocus::Isolated`, `Tab`/`Shift+Tab` cycling the enabled fields, `Space` toggling the switch while it is focused, switch defaulting to on when available. Cite data-model.md `Session form.isolation`, `Session form.isolated`, `Session form.focus`. Make the form key tests of T019 pass.
- [X] T023 [US1] Form open in `src/ui/mod.rs` (FR-001, FR-003; depends on T017, T022): on `n`, run `workspaces.availability(project path)` and, only when available, `has_uncommitted` once (`Err` → no note, never blocks); store the result in the form; the note follows the switch. Per data-model.md `Session form.shared_warning`, leave the 003 warning logic untouched here (US3 changes it).
- [X] T024 [US1] Confirm sequence in `src/ui/mod.rs` and `src/ui/keys.rs` (contracts/main-screen.md "Confirm sequence", W-07, W-16; depends on T023): 003 checks first (name, limit, tool, directory); switch on → `workspaces.create(plan)`; a workspace-step failure keeps the form open with the summary of FR-009 as an inline error line (interim; US4 replaces it with the dialog); success → 003 host query and `create` with the workspace path as the directory, then one save with `isolated: true` and `workspace: Some(..)` before the row appears, the session selected, the id inserted into `App.unobserved` (cite data-model.md `App.unobserved`); a host or save failure kills the agent as in 003, calls `rollback`, and shows the 003 inline text with ` The isolated workspace was removed again.` appended. Key summaries for the form with isolation (FR-030 of 003 style).
- [X] T025 [US1] Render in `src/ui/render.rs` (FR-011, W-20; depends on T024): the location column from `Session::location()`, the narrowing orders of T019, the `Isolated workspace: on|off` line with `> ` focus marker, and the M-W-UNCOMMITTED note when the switch is on. Make the T019 snapshots pass.
- [X] T026 [US1] Automatic removal in `App::poll_host` in `src/ui/mod.rs` (FR-012, W-12; depends on T018, T024): for each `unobserved` id, a listing showing it alive drops it from the set; a listing showing it ended triggers `inspect`, and when `is_untouched(base)` → `remove(force = false)`; on full success set `removed = true` through `with_workspace_removed` in the same single write as the poll's status changes; a failed step keeps `removed = false` and raises the M-W-AUTO-REMAINS `Session` notice; an `Unknown` listing leaves the set alone; the set is never saved. Cite data-model.md `Workspace.removed` and `App.unobserved`.
- [X] T027 [US1] Update the 003 assertion in `tests/sessions.rs` (around line 270) that expects the "not available in this version" switch text to expect the new switch line, and the 003 form test in `src/ui/render.rs` that snapshots the disabled switch.
- [X] T028 [US1] Make T018–T021 pass; run the four gates.

**Checkpoint**: User Story 1 works on its own: an isolated agent starts in its worktree, rows show the branch, untouched workspaces vanish when the agent ends at once. Delete of an isolated session still behaves as 003 until US2.

---

## Phase 4: User Story 2 - Delete a finished session without losing work (Priority: P1)

**Goal**: `X` inspects the workspace; nothing to lose → one `y` confirmation; something to lose → keep / delete everything / cancel with cancel as the default; running agents are ended first and the check is repeated; state is saved before anything is removed.

**Independent Test**: Isolated sessions in temporary repositories prepared as untouched, edited, with an untracked file, with an unmerged commit, and with a merged commit; drive Delete and assert dialog text, counts, default, and the file/branch state after each choice; the git log contains no forbidden subcommand.

### Tests for User Story 2 ⚠️ Write first, they must fail

- [X] T029 [P] [US2] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedWorkspaces`: decision per inspection (`Present` 0/0 → `Clean`; counts → `Dirty`; `Unverified` → `Unverified`), `Plain` for a non-isolated or `removed` session with no gateway call; M-W-CONFIRM-CLEAN, M-W-CONFIRM-CLEAN-RUNNING, and the M-W-DIRTY composition table (3/0, 0/2, 1/1, singulars); only `y` confirms `Clean`; only `k` and `d` act in `Dirty`; `Enter`, `Esc`, `x`, `Y`, `D` cancel and the gateway records no `remove`; running agent → stop via `RecordingSignals` with `StopThen::Delete`, then a second `inspect` with more changes or commits reopens the dialog with the new counts and no `remove`; equal → save then `remove`; a failing `MemorySink` → M-S-SAVE-DELETE, record kept, no `remove`; `k` leaves the workspace untouched with no `remove` call; `d` calls `remove(force = true)`, `y` calls `remove(force = false)`; agent that cannot be ended keeps the record and never touches the workspace.
- [X] T030 [P] [US2] Snapshot tests in `src/ui/render.rs` tests: each delete decision (`Plain`, `Clean` Exited, `Clean` running, `Dirty` for running and Exited, `Unverified` with a multi-line `<os>`) with its input-area text and key summary (`y Delete  any other key Cancel`, `k Keep workspace and branch  d Delete everything  any other key Cancel`, `k Remove session, keep workspace  any other key Cancel`).
- [X] T031 [P] [US2] Add to `tests/workspaces.rs`: `clean_delete_removes_worktree_and_branch` (SC-008: 0 files left, 0 `oxherd/<name>` branches); `delete_dialog_counts_changed`, `delete_dialog_counts_unmerged`, `delete_dialog_counts_both` (fixtures: modified, staged, untracked and ignored file; a commit only in the workspace); unmerged fixtures: commit protected only by a tag (counted), only by `origin/<x>` (not counted), only by another `oxherd/*` branch (not counted), merged into the project's branch (not counted), a detached commit in the worktree (counted); the spec fixture shows 6 changed files; `keep_releases_workspace_untouched` (worktree files and branch oid equal before and after, SC-008); `delete_everything_removes_dirty_workspace`; `delete_running_agent_ends_then_rechecks` (a fake agent that writes a file while being stopped is reported with the new count); `default_keys_delete_nothing` (SC-005).

### Implementation for User Story 2

- [X] T032 [US2] Delete decision types and the `X` binding in `src/ui/mod.rs` (W-11, data-model.md "Delete decision"): `DeleteDecision { Plain, Clean, Dirty, Unverified }`, `DeleteChoice`, `DeleteIntent`, `Mode::ConfirmDelete(DeleteDecision)` replacing `Mode::ConfirmDelete(SessionId)` (update every 003 test that builds or matches `Mode::ConfirmDelete(SessionId(n))`), and `App.pending_delete`. `X` on an isolated session with a workspace calls `inspect` and maps the result (`FolderGone` with 0 commits → `Clean`, with commits → `Dirty { changed: 0, .. }`, `Unverified` → `Unverified`; the `Unverified` dialog's own tests are in US5); `Plain` for a non-isolated or `removed` session with no gateway call. Cite data-model.md `App.mode` and `App.pending_delete`.
- [X] T033 [US2] Delete effect in `src/ui/mod.rs` (FR-015…FR-018, W-11; depends on T032): `y`/`d`/`k` record the `DeleteIntent` in `pending_delete`; a live agent runs the 003 stop with `StopThen::Delete`; when ended (or at once) `finish_delete` re-inspects for every deleting choice and reopens the decision when `changed` or `unmerged` exceed what was told or the check is `Unverified`; otherwise saves without the session first (failure → M-S-SAVE-DELETE, nothing removed), then `remove(force)` with `force = true` only for `d`; `k` saves and releases without any gateway removal. `pending_delete` is dropped on quit.
- [X] T034 [US2] Keys and render in `src/ui/keys.rs` and `src/ui/render.rs` (contracts/main-screen.md "Delete decisions"; depends on T032): exact M-W-CONFIRM-CLEAN, M-W-CONFIRM-CLEAN-RUNNING, M-W-DIRTY, M-W-UNVERIFIED texts, the key tables (no modifiers act; every other key cancels; paste, mouse, focus, and resize keep the dialog), and the key summaries. Make the T030 snapshots pass.
- [X] T035 [US2] Make T029–T031 pass; run the four gates.

**Checkpoint**: US1 and US2 form the minimum useful loop: create an isolated agent, finish, and delete without losing work.

---

## Phase 5: User Story 3 - Choose isolation, with clear limits (Priority: P2)

**Goal**: The form explains why isolation is unavailable, the switch can be turned off, and the shared-files warning appears only for sessions that would share the project directory.

**Independent Test**: Three temporary projects (plain directory, repository with no commits, repository with commits) plus a subdirectory project and a `PATH` without git: open the form for each and assert switch state and exact reason line; confirm with the switch off and assert no branch, no worktree, and the agent in the project directory.

### Tests for User Story 3 ⚠️ Write first, they must fail

- [X] T036 [P] [US3] Unit tests in `src/ui/form.rs` and the `src/ui/mod.rs` tests module with `ScriptedWorkspaces`: each `Unavailable` reason yields switch off, disabled, never focused, `Space` ignored, and the exact M-W-UNAVAILABLE-* line; `Tab` skips the disabled switch; switch off → the uncommitted note disappears and reappears when turned on (stored result, no second `has_uncommitted` call); the shared-files warning shows only when the new session would use the project directory and `shares_project_dir` is true (an isolated live session never triggers it; turning the switch on hides it); the confirm with the switch off or disabled makes no `create` call and starts the 003 session.
- [X] T037 [P] [US3] Snapshot tests in `src/ui/render.rs` tests: the form disabled under each of the four reasons (reason line directly under the switch, wrapping at 40 columns), with the warning and with the note, and the 003 key summary when isolation is unavailable.
- [X] T038 [P] [US3] Add to `tests/workspaces.rs`: `switch_disabled_plain_dir`, `switch_disabled_no_commits`, `switch_disabled_subdirectory`, `switch_disabled_no_git` (`PATH` without git); `switch_off_runs_in_project_dir_without_branch` (row `project dir`, no branch, no worktree, `repo_snapshot` unchanged); `no_git_still_creates_project_dir_sessions`. Add `missing_git_does_not_block_launch` to `tests/launch_cli.rs`.

### Implementation for User Story 3

- [X] T039 [US3] Disabled state and warning logic in `src/ui/form.rs` and `src/ui/mod.rs` (FR-002, FR-004; depends on T028): `FormIsolation::Unavailable` forces `isolated = false` and removes the switch from the focus cycle; `shared_warning` becomes `SessionList::shares_project_dir(project)` and is rendered only when `!isolated`; the confirm with the switch off or disabled takes the unchanged 003 path. Cite data-model.md `Session form.isolation`, `Session form.isolated`, `Session form.focus`, `Session form.shared_warning`.
- [X] T040 [US3] Render the reason line and the 003 key summary for the disabled case in `src/ui/render.rs` and `src/ui/keys.rs` (M-W-UNAVAILABLE-*, contracts/main-screen.md "New-session form"); the warning and note placement follow the contract's line order. Make the T037 snapshots pass.
- [X] T041 [US3] Make T036–T038 pass; run the four gates.

**Checkpoint**: Isolation is a choice with explained limits; projects that are not repositories keep working as in 003.

---

## Phase 6: User Story 4 - Recover when the workspace cannot be created (Priority: P2)

**Goal**: A workspace-step failure shows oxherd's summary with git's text verbatim and three choices (different name, run in project directory, cancel); the repository and folder tree equal their state before the attempt.

**Independent Test**: Provoke each failure in temporary repositories (pre-created branch, pre-created folder, case-only branch, read-only parent, injected disk-full at each step); assert the repository snapshot is unchanged, the dialog texts, and the behavior of each choice.

### Tests for User Story 4 ⚠️ Write first, they must fail

- [X] T042 [P] [US4] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedWorkspaces`: a `CreateError` closes the form into `Mode::CreateFailed` holding the form, `what`, `detail`, and the rollback report; `n` reopens the form with the same tool, name, and switch state, focus on Name, and runs `availability` and `has_uncommitted` again, creating nothing; `p` creates a non-isolated session with the same name and tool (its own failure reopens the form with the switch off and the 003 inline lines); `Enter`, `Esc`, and every other key cancel with nothing created or written; `Ctrl+C` quits; a non-empty rollback report selects M-W-ROLLBACK; the collision pre-check failure has no `<os>` line.
- [X] T043 [P] [US4] Snapshot tests in `src/ui/render.rs` tests: the creation-failure dialog with and without `<os>`, with a multi-line `<os>`, and with M-W-ROLLBACK, plus the key summary `n Different name  p Run in project directory  any other key Cancel` (SC-004).
- [X] T044 [P] [US4] Add to `tests/workspaces.rs`: `collision_branch`, `collision_folder`, `collision_case_only` (`oxherd/Fix-Login` vs `fix-login`), `collision_oxherd_branch` (a branch named `Oxherd`), `collision_registered_worktree`, `collision_root_is_file`, `collision_root_case_only` (project `api` with a sibling folder `API-oxherd` made by the test: no `api-oxherd` created, dialog names `<parent>/API-oxherd`; skipped with a printed reason when the temporary volume is case-insensitive, where the folder is the same and is reused), each asserting `repo_snapshot` equal and the dialog naming the colliding branch, folder, or registration; `disk_full_at_branch_leaves_repository_unchanged` and `disk_full_at_worktree_leaves_repository_unchanged` (`OXHERD_TEST_GIT_FAIL`, git text shown verbatim); `read_only_parent_leaves_repository_unchanged` (chmod 0555, skipped with a printed reason when running as root); `run_in_project_dir_after_collision`; `different_name_after_collision_creates_nothing_until_confirmed`.

### Implementation for User Story 4

- [X] T045 [US4] Add `Mode::CreateFailed(CreateFailure)` and the `CreateFailure` struct in `src/ui/mod.rs` (data-model.md "Creation failure"; depends on T028): a `CreateError` from the gateway now closes the form into this mode, replacing the interim inline line of T024; failures after the workspace exists keep the 003 inline path of T024 (the dialog is not used there).
- [X] T046 [US4] Keys and render in `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/render.rs` (FR-009, FR-010, W-16; depends on T045): `n`, `p`, and cancel behavior of T042, M-W-CREATE-FAILED and M-W-ROLLBACK texts with the verbatim `<os>` lines, and the key summary. Make the T043 snapshots pass.
- [X] T047 [US4] Make T042–T044 pass; run the four gates.

**Checkpoint**: Creation failures are recoverable and never leave a half-made repository.

---

## Phase 7: User Story 5 - Delete when parts of the workspace are already gone (Priority: P3)

**Goal**: Delete of a session whose folder was removed by hand, whose branch is checked out elsewhere, whose folder cannot be removed, or whose check cannot be completed still takes the session off the list where safe and reports exactly what remains.

**Independent Test**: Remove a worktree folder by hand and drive Delete; check the branch out in a second worktree and drive Delete; lock a worktree; remove the project directory; assert the list, the report text, and the leftovers in each case.

### Tests for User Story 5 ⚠️ Write first, they must fail

- [X] T048 [P] [US5] Unit tests in the `src/ui/mod.rs` tests module with `ScriptedWorkspaces`: M-W-GONE-BRANCH and M-W-GONE-ALL exact texts with and without `the stale registration` clauses; M-W-REMAINS lists each `Remaining` item with `checked_out_at` and the verbatim `<os>` per failed step, and the session still leaves the list; a clean Delete with everything present shows no notice; `Unverified` (including git missing) offers only `k` and cancel, and `k` saves without calling `remove`; a `FolderGone` branch with commits shows the three-choice dialog with only the commit count.
- [X] T049 [P] [US5] Snapshot tests in `src/ui/render.rs` tests: each Delete notice (M-W-GONE-BRANCH, M-W-GONE-ALL, M-W-REMAINS with folder and branch items, M-W-REMAINS with `checked out at`).
- [X] T050 [P] [US5] Add to `tests/workspaces.rs`: `delete_after_folder_removed_cleans_registration_and_branch` (exact report text), `folder_gone_with_unmerged_commits_asks_first`, `branch_checked_out_elsewhere_is_reported` (second worktree made by the test; SC-009 list matches what is on disk), `locked_worktree_is_reported` (`git worktree lock` by the test), `project_dir_gone_offers_only_keep` (no file or branch touched).

### Implementation for User Story 5

- [X] T051 [US5] Turn `RemovalReport` into notices in `src/ui/mod.rs` and `src/ui/render.rs` (FR-021, FR-022; depends on T033): M-W-GONE-BRANCH, M-W-GONE-ALL, and M-W-REMAINS as `Session` notices after `finish_delete`, in the existing notice order; the session leaves the list in every case; nothing is retried. Make the T049 snapshots pass.
- [X] T052 [US5] Make T048–T050 pass; run the four gates.

**Checkpoint**: All five stories work; Delete never leaves a session that cannot be removed and never leaves silent leftovers.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Budgets, residue, and the requirement map.

- [X] T053 [P] Add `isolated_form_open_within_key_budget` to `tests/budgets.rs` (plan Performance Goals): opening the form including `availability` and `has_uncommitted` on a small repository, in-process `handle_event` plus draw, within 100 ms.
- [X] T054 [P] Extend the residue check in `tests/common/mod.rs` and `tests/workspaces.rs`: after each test the `TempDir` (project parent) holds no leftover `*-oxherd` folder outside itself, the recording shim wrote only into its `TempDir`, and `HostGuard` cleanup still passes (no `pgrep` in tests).
- [X] T055 Run the four gates and fix findings: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; then `pgrep -f 'oxherd-fake-agent'; test $? -eq 1`. Confirm no `unsafe`, `unwrap`, `expect`, or `panic` in library code under `src/workspace/` and the changed files.
- [X] T056 Walk the requirement map in quickstart.md §2 and confirm each row names an existing test by that name; rename or add tests until it does (US1–US5, FR-001 … FR-026, FR-024a, SC-001 … SC-010; the macOS row is the CI matrix).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: no dependencies; T001 and T002 run in parallel.
- **Foundational (Phase 2)**: depends on Phase 1; blocks all stories.
  - T003 → T004, T005, T006, T007 (domain types first; the four are independent files).
  - T004 → T008 (fakes need the `WorkspaceFs` trait); T004, T006, T007, T008 → T009; T005, T007, T008 → T010 and T011.
  - T009, T010, T011 → T012 (gateway) → T013 (`ScriptedWorkspaces`).
  - T003 → T014; T003, T014 → T015 → T016.
  - T012, T013, T015 → T017.
- **User Stories (Phase 3+)**: all depend on Phase 2. Priority order P1 (US1, US2) → P2 (US3, US4) → P3 (US5).
- **Polish (Phase 8)**: after all desired stories.

### User Story Dependencies

- **US1 (P1)**: starts after Phase 2. No dependency on other stories.
- **US2 (P1)**: after Phase 2; its tests create isolated sessions through US1's create path (T024), so implement after US1.
- **US3 (P2)**: after US1 (it extends the form of T022–T025).
- **US4 (P2)**: after US1 (it replaces the interim failure handling of T024).
- **US5 (P3)**: after US2 (it reports the outcomes of US2's `finish_delete`).

### Within Each User Story

- Tests first and failing, then implementation, then the gates.
- Pure and gateway modules before `App` wiring, `App` wiring before rendering.
- Tasks that edit `src/ui/mod.rs` (T017, T023, T024, T026, T032, T033, T039, T045, T046, T051) are sequential, in task order.

### Parallel Opportunities

- Phase 1: T001 and T002.
- Phase 2: T004, T005, T006, T007 after T003; T009, T010, T011 after T008; T014 alongside T004–T013; T016 after T015.
- Each story's test tasks (e.g. T018, T019, T020, T021) in parallel, since they touch different files or different test modules.
- T022 (`form.rs`) alongside test writing.

---

## Parallel Example: User Story 1

```text
# Write the failing tests together:
Task: "Unit tests for confirm, rollback, and automatic removal in src/ui/mod.rs tests module (T018)"
Task: "Snapshot and key tests for rows and form in src/ui/render.rs and src/ui/form.rs (T019)"
Task: "In-process tests against real git in tests/workspaces.rs (T020)"
Task: "Creation budget test in tests/budgets.rs (T021)"

# Then, in parallel with the App wiring:
Task: "Extend SessionForm with the isolation switch in src/ui/form.rs (T022)"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1: Setup. 2. Phase 2: Foundational (blocks everything). 3. Phase 3: User Story 1.
4. **Stop and validate**: run the US1 tests and the four gates; a developer can start an agent in its own worktree and see the branch in the row (SC-001, SC-002).

Note: US1 alone leaves Delete of an isolated session on the 003 behavior (the record goes, the workspace stays). The first safely shippable increment is US1 + US2, as both are P1 and the spec states that creation without safe deletion is not shippable.

### Incremental Delivery

1. Setup + Foundational → foundation ready (no visible change).
2. US1 → isolated create and automatic removal. 3. US2 → safe Delete (minimum shippable loop). 4. US3 → unavailable reasons and the switch-off path. 5. US4 → recovery dialog. 6. US5 → partial and failed cleanup reports. 7. Polish → budgets, residue, requirement map.
Each story adds value without breaking the previous ones.

### Notes

- The manager never runs commit, merge, rebase, push, pull, fetch, stash, or reset; argv is built only from `GitOp` (W-17), and the git environment is scrubbed of the seven location variables (FR-024a).
- Only `src/store/` and `src/workspace/fs.rs` may delete files; the shared `<project>-oxherd` folder is removed only when this attempt created it and it is empty.
- Out of autonomous scope (plan.md): the macOS CI job observation, subjective review of form and dialog wording in real terminals, real Claude Code inside a worktree, network file systems, repositories well over 10,000 files. None of these appears as a task.
- Commit after each task or logical group.
