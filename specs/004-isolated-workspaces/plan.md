# Implementation Plan: Isolated Workspaces with Safe Cleanup

**Branch**: `feature/004-isolated-workspaces` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/004-isolated-workspaces/spec.md`

## Summary

Turn on the isolated-workspace switch that 003 left disabled. With the switch on (the default
whenever isolation is possible), confirming the New session form creates branch
`oxherd/<name>` at the project's checked-out commit and a git worktree at
`<parent>/<dirname>-oxherd/<name>`, then starts the agent there; the row shows the branch name.
Creation is all-or-nothing: a ledger records each effect and a failure undoes exactly what this
attempt made, then a dialog shows oxherd's summary plus git's text verbatim with three choices
(different name, run in project directory, cancel). An agent that ends before its first observed
liveness poll in an untouched workspace has the workspace removed automatically. Delete inspects
the workspace (changed files, commits no other branch holds) and either asks once (nothing to
lose) or offers keep / delete everything / cancel (cancel default); it ends a running agent
first, re-checks, saves state, then removes worktree and branch, reporting anything left. The
manager never commits, merges, rebases, pushes, pulls, fetches, stashes, or resets.

Technical approach (details in [research.md](./research.md)):

- **Workspace gateway** (`src/workspace/`, W-01): `WorkspaceGateway` trait, production
  `GitWorkspaces` over the existing `ProcessRunner`; the only module naming `"git"`. git is looked
  up on `PATH` on every use (W-02); commands run with `-C <dir>`, a scrubbed environment (seven
  `GIT_*` location variables removed) and `--no-optional-locks` for reads (W-03).
- **Allow-list** (W-17): argv is built only from a `GitOp` enum of the ten allowed operations;
  enforced by type, by an architecture source scan, and by a recording git shim in integration
  tests.
- **Availability** (W-04): live check at form open, reopen, and confirm — git found,
  `rev-parse --show-toplevel` names the same directory (device + inode), `HEAD^{commit}` exists,
  a parent folder exists; first failure gives the spec's exact reason line.
- **Collision pre-check** (W-06): pure function over branch list, worktree list, the sibling
  folder, and the parent's entries (a case-only variant of `<dirname>-oxherd` collides), Unicode lower-cased (git on Linux happily creates case-only duplicates — verified); worktree record paths are matched by canonical location, since git records real paths (W-05).
- **Creation ledger and rollback** (W-07): shared folder → `branch --no-track` → `worktree add`;
  rollback in reverse; host start and save from 003 follow, with rollback on their failure.
- **Inspection** (W-08, W-09): porcelain v2 `-z` status counts paths (spec fixture ⇒ 6,
  verified); `rev-list --count <tips> --not --exclude=oxherd/<name> --branches --remotes`
  (exclude matches the short name — verified).
- **Removal** (W-10): `worktree remove` (no force) for the clean path and the automatic removal,
  `--force` only for "delete everything" and rollback; `branch -D`; stale registration removed
  only when the worktree list shows it (`worktree remove` on a missing folder works in 2.39 —
  verified).
- **Delete flow** (W-11): inspect → decision → (stop via 003 `StopThen::Delete`) → re-check →
  save → remove → report.
- **Automatic removal** (W-12): in-memory `unobserved` set; decided on the first successful
  listing after creation.
- **Saved state v4** (W-13): sessions gain `workspace` (`path`, `branch`, `base`, `removed`);
  v3 loads as all non-isolated and is not rewritten until the first change.
- **File-system boundary** (W-14): `WorkspaceFs` in `src/workspace/fs.rs` is the only deletion
  site outside `src/store/`.
- **Tests** (W-18): unit tests with `ScriptedWorkspaces`, `ScriptedGitRunner`, `FaultyFs`;
  `tests/workspaces.rs` with real git repositories in `TempDir`s, a real throwaway tmux server,
  fake agents, and the recording/fault-injecting git shim.

No new crate dependency (W-21).

Assumptions taken in this phase where the spec left the choice to the plan (each conservative;
listed with rejected alternatives under Complexity Tracking): the re-check before removal runs for
every deleting choice, not only after ending a running agent; the automatic removal is decided by
the first *successful* listing (a failed query postpones it); no automatic removal after a
restart; rollback-failure and partial-removal message texts (M-W-ROLLBACK, M-W-REMAINS,
M-W-AUTO-REMAINS, M-W-UNVERIFIED, M-W-UNCOMMITTED, M-W-CONFIRM-CLEAN-RUNNING); git ≥ 2.36 for
`worktree list --porcelain -z`; 30-second git deadline; the reason line sits on its own line
directly under the switch; `project dir` rows keep 003's narrowing order.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: unchanged crates — `ratatui 0.30` (crossterm backend), `serde 1`, `serde_json 1`, `rustix 1` (`fs`, `process`); dev `tempfile 3`. Runtime: `git` CLI (container 2.39.5; ≥ 2.36 assumed, W-05), `tmux`, `/bin/sh`. No new crate (W-21)

**Storage**: Per-user state directory from 001; `state.json` format version 4 (sessions gain `workspace`), atomic writes, `0600`/`0700`, damaged copies ([contracts/state-store.md](./contracts/state-store.md)). Workspaces live on disk at `<parent of project>/<project dirname>-oxherd/<session name>`; their branches in the project's repository

**Testing**: `cargo test --all-targets` — unit tests in `src/workspace/` (parsers, `find_collision`, `GitOp` argv, ledger rollback with `ScriptedGitRunner` + `FaultyFs`) and `src/ui/` (`ScriptedWorkspaces`, `ScriptedHost`, virtual timer, `MemorySink`, `TestBackend` snapshots); new `tests/workspaces.rs` (real git in `TempDir` repositories, real throwaway tmux server, fake `claude` scripts, recording git shim); `tests/state_store.rs`, `tests/architecture.rs`, `tests/budgets.rs`, `tests/common/mod.rs` updated

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**: isolated session running ≤ 3 s after confirm on a repository under 10,000 files (SC-002, automated with a 9,000-file fixture); form open including the availability and uncommitted checks within the 100 ms key-feedback budget on an ordinary repository; Delete inspection is 4–5 short git reads; no new background work (the automatic-removal decision rides on the existing 1 s poll)

**Constraints**: never commit/merge/rebase/push/pull/fetch/stash/reset (and no prune/clean/checkout/submodule); only files inside a tracked workspace folder are ever removed, and the shared `-oxherd` folder only when this attempt created it and it is empty; decisions only from exit codes and machine-readable git output; git environment scrubbed of the seven location variables; agent environment unchanged from 003; no `unsafe`; no `unwrap`/`expect`/`panic` in library code; identical behavior and texts on Linux and macOS (case-insensitive comparison done by oxherd, not by the file system)

**Scale/Scope**: One user; up to 10 live sessions (unchanged limit); 5 user stories, 27 FRs (FR-001…FR-026 + FR-024a), 10 SCs; about 8 new source files under `src/workspace/`, 1 new integration-test file, ~10 changed source files

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Initial check: passed before Phase 0 with two recorded deviations, both under Principle IV and
both required by the spec (the project-directory fallback of the spec's first clarification, and
partial deletion under FR-012, FR-018, FR-022). Post-design re-check (after research, data model,
and contracts): passed, same two deviations, recorded under Complexity Tracking. Each gate states
how the design satisfies it.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container — needs cargo, tmux, git, `/bin/sh`, temp dirs; all in `.autonomous.toml` or the base image (git ships in the base image).
- [x] Every acceptance criterion maps to an exit-code check — [quickstart.md](./quickstart.md) §2 maps US1–US5, FR-001…FR-026, FR-024a and SC-001…SC-010 to named tests.
- [x] No real TTY, real agent tool, network, credentials, or GUI — fake `claude` scripts; `TestBackend`; git operations are all local (no fetch/push exists in the code); commits in fixtures use `-c user.name/-c user.email`, no global identity needed.
- [x] Toolchain and system dependencies declared — nothing new: git is in the base image (`.autonomous.toml` comment), tmux and procps declared.
- [x] Ambiguities settled by recorded assumptions — every plan-level choice is a `W-xx` decision with its rejected alternative, summarized under Complexity Tracking.
- [x] Human-only work kept out of tasks — see "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests before/with code and fail first — exact argv, porcelain fixtures, state JSON, and message texts come from the contracts, not from running code.
- [x] Deterministic: time, polling, and processes injected — git runs through `ProcessRunner` (scripted in unit tests); file-system effects through `WorkspaceFs` (`FaultyFs`); the automatic-removal decision is driven by the virtual `PollTimer` and `ScriptedHost` listings; disk-full and permission failures are injected, never provoked by filling a disk.
- [x] TUI testable without a terminal — form, rows, dialogs, and notices are `TestBackend` snapshots; keys are fed as `KeyEvent`s.
- [x] Status detection against recorded samples — N/A: this slice adds no output-based status classification (005); it uses only the 003 liveness listing.
- [x] tmux and git tests on private throwaway servers and temporary repositories — 003 `HostGuard` per test; every repository is created in a `TempDir` that is also the project's parent, so the `-oxherd` folder and all worktrees are removed with it.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd — unchanged; the agent's working directory is the worktree, nothing else changes in how it is hosted.
- [x] Private tmux namespace; user's sessions untouched — unchanged 003 gateway.
- [x] Only the session host gateway talks to tmux — `src/workspace/` never names tmux; the architecture test `tmux_is_named_only_under_session_host` stays.
- [x] Atomic state writes; damaged state preserved — v4 uses the same `StateSink`; a v4 file breaking a workspace rule goes through the 001 damaged-copy path; Delete saves *before* removing so a crash leaves a leftover, never a record of lost work.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch; agents never share a working directory — satisfied by default, with one **justified deviation recorded under Complexity Tracking** (spec clarification requires it): isolation is the default whenever possible; a session runs in the project directory only by the user's explicit choice (switch off, or "run in project directory" after a failure) or when isolation is impossible, with the shared-files warning when another project-directory session is live.
- [x] All-or-nothing creation and deletion — creation satisfied: ledger with reverse rollback (W-07), tested with one injected failure per step and a before/after snapshot of branches, worktrees, and the sibling folder tree (SC-003). Deletion is a **justified deviation recorded under Complexity Tracking** (spec FR-012, FR-018, FR-022 and US5 scenarios 3–4 require it): it saves first, removes worktree then branch, never loses work, and reports every leftover by path or branch name with git's text.
- [x] Never delete outside own workspaces; no merge/rebase/push — removal only via `git worktree remove` of a tracked workspace path, `branch -D oxherd/<name>`, and rollback of what the ledger proves this attempt created; deletion calls fenced to `src/store/` and `src/workspace/fs.rs`; `GitOp` allow-list plus source scan plus runtime git log (W-17).
- [x] Names differing only by case are the same — collision pre-check lower-cases branch names, folder entries, the shared `<dirname>-oxherd` folder name against the parent's entries, and registered worktree paths (Unicode `to_lowercase`; worktree paths first resolved to their canonical location, because git records real paths, W-05) independent of the file system (W-06).

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait — unchanged; the workspace only changes the directory passed to the 003 `CreateRequest`.
- [x] Fake adapter is the default in tests — unchanged (`FakeTool`, fake `claude` scripts).
- [x] Unknown status resolves to Working — unchanged; an `Unknown` listing also never triggers the automatic removal (W-12).
- [x] Status from observable output and liveness only; tool config untouched — unchanged; oxherd writes nothing into the worktree.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry — no git operation that contacts a remote exists (`fetch`/`pull`/`push` absent and scanned for); `no_network_code_in_src` stays.
- [x] No credentials, prompts, or agent output stored or logged — state adds only path, branch, base commit id, removed flag; git output is shown verbatim in messages but never written to disk.
- [x] Saved state owner-only — unchanged modes.
- [x] Quick prompt via literal input — N/A: no quick prompt in this slice (007).
- [x] Scope fenced; new crates justified — no new crate; base-branch choice, diff view, configurable location/prefix stay out (spec Assumptions "Scope"); `git2`/`gix` rejected (W-21).

### VII. Portable, Disciplined Rust

- [x] Stable Rust, pinned edition and toolchain — unchanged.
- [x] Linux and macOS; platform differences in one module — git CLI behaves the same on both; same-directory check uses `std::os::unix::fs::MetadataExt` (both platforms, no `cfg(target_os)`); case-insensitive comparison is done in code so results do not depend on the volume.
- [x] No `unsafe` — `unsafe_code = "forbid"` unchanged.
- [x] No panics on expected failures; typed errors with three-part messages — `CreateError`, `Inspection::Unverified`, `RollbackReport`, `RemovalReport`; every M-W-* text states what happened / what was left / what next, with verbatim git or OS text.
- [x] Single self-contained binary — runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] Mandatory gates runnable by the agent — the four commands in [quickstart.md](./quickstart.md) §1.
- [x] macOS verification in CI, not a task — existing `.github/workflows/ci.yml` matrix (its runner ships git); observing it is out of autonomous scope.
- [x] Tests leave no residue — repositories, worktrees, and `-oxherd` folders live under one `TempDir` per test; tmux servers killed by `HostGuard` on drop (also on panic); the git shim writes only into its `TempDir`.

## Project Structure

### Documentation (this feature)

```text
specs/004-isolated-workspaces/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions W-01 … W-21 (several verified on git 2.39.5)
├── data-model.md           # Phase 1: Workspace, ObjectId, Availability, Inspection, Ledger, decisions, reports
├── quickstart.md           # Phase 1: gates, requirement → test map, scripted smoke run
├── contracts/
│   ├── git-gateway.md      # WorkspaceGateway methods, exact git argv allow-list, answers, test doubles
│   ├── state-store.md      # state.json v4, load classification, new reasons, writes
│   └── main-screen.md      # rows, form, creation-failure dialog, delete decisions, keys, messages
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── lib.rs                  # CHANGED: declare `workspace`
├── launch.rs               # CHANGED: build GitWorkspaces from PATH and the launch env snapshot; Services.workspaces
├── error.rs                # CHANGED: `supported` = 4 in the newer-version message
├── process.rs              # unchanged (ProcessRunner, ChildEnv::Exactly reused)
├── search_path.rs          # unchanged (find_executable("git") reused)
├── workspace/              # NEW directory: the only place that names git
│   ├── mod.rs              # Workspace, ObjectId, Availability/Unavailable, WorkspaceGateway, GitWorkspaces, path/branch derivation
│   ├── git.rs              # GitOp allow-list → argv, scrubbed env, 30 s deadline, failure detail
│   ├── parse.rs            # porcelain v2 status count, worktree list -z, branch list, rev-list count
│   ├── collision.rs        # find_collision (pure, lower-cased)
│   ├── create.rs           # CreatePlan, Ledger, CreateStep, CreateError, rollback, RollbackReport
│   ├── inspect.rs          # Inspection, is_untouched
│   ├── remove.rs           # RemovalReport, Remaining
│   ├── fs.rs               # WorkspaceFs trait + StdWorkspaceFs (only deletion site outside src/store/)
│   └── fake.rs             # #[cfg(test)] ScriptedWorkspaces, ScriptedGitRunner, FaultyFs
├── sessions/
│   └── mod.rs              # CHANGED: Session.workspace, Location, with_workspace_removed, shares_project_dir
├── store/
│   └── mod.rs              # CHANGED: CURRENT_VERSION 4, StoredWorkspace, v3 acceptance, new reasons
└── ui/
    ├── mod.rs              # CHANGED: Mode::CreateFailed, ConfirmDelete(DeleteDecision), pending_delete, unobserved; confirm/create/delete/poll flows; Services.workspaces
    ├── form.rs             # CHANGED: FormIsolation, isolated switch, FormFocus::Isolated, Space toggle
    ├── keys.rs             # CHANGED: summaries for form with isolation, CreateFailed, delete decisions
    ├── render.rs           # CHANGED: location column, narrowing order, form lines, dialogs, notices
    └── testing.rs          # CHANGED: services with ScriptedWorkspaces

tests/
├── common/mod.rs           # CHANGED: git repo fixtures in TempDir-as-parent, recording/fault git shim, git.log allow-list assertion, v4 state helper
├── workspaces.rs           # NEW: US1–US5 against real git + real throwaway tmux host
├── state_store.rs          # CHANGED: v4 default, v3 not rewritten, version 5 newer, new reasons
├── architecture.rs         # CHANGED: "git" only under src/workspace/; deletion under src/store/ + src/workspace/fs.rs; forbidden git op literals
├── budgets.rs              # CHANGED: isolated creation ≤ 3 s on a 9,000-file repository
├── sessions.rs             # CHANGED: the form assertion at line ~270 expects the new switch line instead of the 003 "not available in this version" text
└── projects.rs, launch_cli.rs, tui_e2e.rs  # unchanged
```

**Structure Decision**: Keep the single Rust package at the repository root, library in `src/`
and integration tests in `tests/` — the layout that exists today (`src/`, `src/adapters/`,
`src/projects/`, `src/session_host/`, `src/sessions/`, `src/store/`, `src/ui/`, `tests/`,
`tests/common/`). This feature adds one directory, `src/workspace/`, as the git gateway: it plays
for git the role `src/session_host/` plays for tmux, so every git argv, the allow-list, and the
only deletion calls outside `src/store/` sit in one fenced directory the architecture tests can
check. A separate crate or workspace was rejected: the code shares the binary's lifetime and is a
few thousand lines.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Confirm the macOS job in `.github/workflows/ci.yml` passes (git on the runner, case-insensitive
  APFS volume behavior of the collision pre-check against real folders).
- Subjective review of the form, dialog, and report wording in real terminals; behavior with the
  real Claude Code running inside a worktree.
- Behavior on network file systems and with slow repository hooks beyond the 30 s deadline.
- Very large repositories (well over 10,000 files) where `worktree add` exceeds the 3 s budget —
  the budget is defined only for "ordinary size".

## Complexity Tracking

Constitution deviations (Governance: each recorded with its justification):

| Violation | Why needed | Simpler alternative rejected because |
|---|---|---|
| Principle IV "Workspace creation and deletion MUST be all-or-nothing" — deletion side only: Delete saves state without the session, then removes the worktree, then the branch (FR-018); automatic removal (FR-012) removes worktree then branch; a failing step (branch checked out elsewhere, locked worktree, folder not removable, I/O error, timeout) or a crash between steps leaves the remaining folder, registration, or branch, and a deleted session still leaves the list (FR-022, US5 scenarios 3–4) | Required by spec FR-012, FR-018, FR-022 and the clarification on Delete order. A removal cannot be rolled back: once git has removed a worktree folder its untracked and ignored files are gone, and git has no transaction spanning `worktree remove` and `branch -D`. The chosen order guarantees no work is lost: nothing is removed unless the state save succeeded, the folder holding uncommitted work goes first and the branch holding commits last, oxherd never retries or forces beyond the user's choice, and every leftover is reported by exact path or branch name with git's text (M-W-REMAINS, M-W-AUTO-REMAINS). A leftover is never reused: a new session with that name meets the collision pre-check (Story 4). Creation stays fully all-or-nothing (W-07). | Pre-flighting every blocker (branch checked out elsewhere, locked worktree, folder permissions) and removing nothing when one is found: blockers can appear between the check and the removal, and I/O errors part-way through a folder, timeouts and crashes cannot be checked in advance, so the outcome can still be partial; keeping the session in the list on failure contradicts FR-022. |
| Principle IV "Each session gets its own git worktree and branch. Agents never share a working directory." — sessions still run in the project directory when the user turns the switch off, picks "run in project directory" after a creation failure, or when isolation is impossible (not a repository, subdirectory of one, no commits, no git, no parent folder) | Macro-spec FR-5.7/FR-5.8 and the breakdown require the switch to default on and stay disabled for non-repositories; 003 shipped project-directory sessions that users rely on. Isolation is the default whenever possible, and the shared-files warning (FR-004) states the consequence before a second project-directory agent starts. Required by the spec's first clarification. | Refusing sessions in non-repository projects (and removing the switch-off choice) removes 003 behavior the macro-spec requires and makes the tool unusable outside git repositories |

Design choices beyond the constitution (not violations; recorded for reviewers):

| Choice | Why needed | Simpler alternative rejected because |
|---|---|---|
| `remove_dir_all` / `remove_dir` allowed in `src/workspace/fs.rs` in addition to `src/store/` (W-14) | Rollback must remove a partial worktree folder that git left behind (e.g. a timed-out `worktree add`) and the shared folder this attempt created (FR-007) | Leaving partial folders violates FR-007; `git worktree remove --force` cannot remove an unregistered folder (verified) |

Assumptions recorded under constitution I (conservative option chosen; rejected alternative kept
for reviewers):

| Decision / assumption | Why | Rejected alternative |
|---|---|---|
| Re-check before removal for every deleting choice, not only after ending a running agent (W-11) | Work can appear between `X` and `y` for an Exited session too (a user editing the worktree); costs two git reads | Re-check only after a stop (spec minimum) |
| Automatic removal decided by the first *successful* listing after creation; `Unknown` postpones (W-12) | A failed query says nothing about the agent; never remove on uncertainty | Treat the 2-second mark as the cut-off regardless of query failures |
| No automatic removal for sessions found ended at launch (W-12) | The manager did not observe their start; keeping is safe and recoverable by Delete | Remove untouched workspaces of any Exited session at launch |
| Clean path and automatic removal use `worktree remove` without `--force` (W-10) | git refuses if changes appeared after the check — a second safety net | Always `--force` once oxherd's check passed |
| `branch -D` after oxherd's own check (W-10) | git's `-d` rule ("merged into upstream/HEAD") differs from the spec's rule and refuses falsely | `branch -d` |
| Availability non-zero `rev-parse --show-toplevel` (incl. "dubious ownership") reported as "not the top folder" (W-04) | The spec fixes four reasons; the outcome (switch disabled) is the conservative one | A fifth reason line |
| git ≥ 2.36 assumed for `worktree list --porcelain -z`; older git fails safely with its own message (W-05) | NUL-separated output needs no path unquoting | Parsing the newline format (paths with newlines are ambiguous) |
| 30-second deadline per git command; timeout detail text (W-19) | A hanging hook must not freeze the manager; far above the 3 s budget | No deadline; a short one |
| Plan-defined texts M-W-UNCOMMITTED, M-W-CONFIRM-CLEAN-RUNNING, M-W-UNVERIFIED, M-W-ROLLBACK, M-W-REMAINS, M-W-AUTO-REMAINS ([contracts/main-screen.md](./contracts/main-screen.md)) | The spec fixes the templates it names; these situations need a text and FR-026 fixes its parts | Generic error text |
| Reason line on its own line directly under the disabled switch | The form is a vertical list; the line wraps safely at narrow widths | Appending to the switch line (truncates at narrow widths) |
| `project dir` rows keep 003's narrowing order; only branch / `workspace removed` rows drop the location column before truncating the name (W-20) | FR-011 names the branch column; 003 snapshots stay valid | One order for all rows |
| `Different name` re-runs the availability and uncommitted checks | Reopening the form is opening it (FR-002 "when the form opens") | Reusing the result from the first opening |
| Delete key letters `y` / `k` / `d` and creation-failure `n` / `p` as in the spec's Assumptions | Spec allows changing them only if cancel stays default; no reason to change | Other letters |
