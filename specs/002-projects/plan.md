# Implementation Plan: Register and Organize Projects

**Branch**: `feature/002-projects` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/002-projects/spec.md`

## Summary

Turn the walking skeleton's empty main screen into a list of registered projects. The user adds a
directory with `a` (typed or bracketed-paste path), the manager interprets and validates it
(trim → control characters → `~`/`~/` → launch-directory join → `realpath` → is a listable
directory → UTF-8), detects a repository by a `.git` entry, rejects case-insensitive duplicates
by selecting the existing group, and appends an unfolded project. Each project is one header row
with a selection marker, a fold glyph, its name (ellipsis-truncated), five per-status session
counts from an injected provider (all zero in production), `no isolation` for non-repositories,
and `no sessions · n New session` when empty. `↑↓`/`kj` move, `f` folds, `r` renames, `X`
removes after a `y` confirmation (refused with the count when sessions exist). Every change is
written atomically before it is shown; a failed write changes nothing in memory.

Technical approach (details in [research.md](./research.md)):

- **Saved state**: `state.json` moves to **version 2** (`next_project_id`, ordered `projects`).
  Version-1 files load as an empty list and are not rewritten until the first change; version-2
  bodies are validated (unique ids, unique lower-cased paths, name rules) and otherwise go through
  001's damaged-copy path (P-01 … P-04, [contracts/state-store.md](./contracts/state-store.md)).
- **Projects domain** (`src/projects/`): pure `ProjectList` operations that return a new list;
  `interpret_path` and `validate_name` as pure functions over an injected read-only `DirProbe`
  (P-05 … P-09, [contracts/add-project-path.md](./contracts/add-project-path.md)).
- **Session counts**: `SessionCounts` trait + `StatusCounts` in `src/session_counts.rs`;
  `NoSessions` in production, fakes in tests (P-10,
  [contracts/session-count-provider.md](./contracts/session-count-provider.md)).
- **Change protocol**: build next list → `StateSink::save` (`FileSink` over 001's `write_atomic`)
  → apply only when committed; the rename is the commit point, so a directory-flush failure after
  it applies the change and warns (P-11).
- **UI**: `App` stays a plain comparable value with a `Mode` (`Browse` / `Input` /
  `ConfirmRemove`); collaborators move to `Services` (P-12). Text-marker selection, minimal
  scrolling, header truncation, small in-house `TextInput`, bracketed paste added to the
  terminal lifecycle (P-13 … P-17, [contracts/main-screen.md](./contracts/main-screen.md)).
- **Launch**: new step 5a re-checks repository flags and writes once if any changed; failure is
  a notice, never a launch failure. `LaunchEnv` gains the launch directory (P-18, P-19).
- **Tests**: unit tests per rule; `tests/projects.rs` drives `App` + real temp dirs, real
  `git init`/`git worktree add`, real `FileSink`, `TestBackend`, and restarts via `run_launch`;
  one tmux end-to-end flow with paste; SC-006 budgets; architecture guard on deletions (P-20).

No new crate dependency.

Assumptions taken in this phase where the spec left the choice to the plan (each conservative;
the rejected alternative is listed under Complexity Tracking): version bump to 2; `▾`/`▸` fold
glyphs and a `> ` text selection marker; the duplicate notice shows the existing project's stored
path; a `.git` probe error at add means "no isolation"; a directory-flush failure after the
rename applies the change with a warning; bracketed paste is enabled.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: unchanged from 001 — `ratatui 0.30` (crossterm backend, crossterm 0.29 via `ratatui::crossterm`), `serde 1`, `serde_json 1`, `rustix 1`; dev `tempfile 3`. No new crate (research "Dependencies")

**Storage**: Per-user state directory from 001; `state.json` format version 2 (`next_project_id`, `projects[]`), atomic writes, `0600`/`0700`, damaged copies ([contracts/state-store.md](./contracts/state-store.md))

**Testing**: `cargo test --all-targets` — unit tests in `src/` (scripted `DirProbe`, failing `StateSink`, fake `SessionCounts`, `TestBackend` snapshots); integration `tests/projects.rs` (in-process, real temp dirs and git repos); `tests/tui_e2e.rs` (throwaway tmux server, `paste-buffer -p`); `tests/state_store.rs`, `tests/budgets.rs`, `tests/architecture.rs` extended

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**: With 50 projects: main screen interactive ≤ 1 s after launch, key feedback ≤ 100 ms including a saved-state write (SC-006); idle CPU < 2% (blocking event loop, no timers, unchanged)

**Constraints**: Never write, rename, or delete anything outside the state directory (FR-016, FR-022); no process spawned for repository detection; no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no network; identical keys and output on Linux and macOS; no colors/styles (plain-text snapshots)

**Scale/Scope**: One user; tens of projects (50 measured); 3 user stories, 24 FRs; about 6 new source files, 1 new integration-test file, 8 changed source files

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Initial check: passed before Phase 0. Post-design re-check (after research, data model, and
contracts): passed, no violations. Each gate states how the design satisfies it.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container — needs only cargo, tmux, git, `/bin/sh`, and temp dirs, all present via `.autonomous.toml` and the base image.
- [x] Every acceptance criterion maps to an exit-code check — test map in [quickstart.md](./quickstart.md) §2 covers US1–US3, FR-001…FR-024, SC-001…SC-008 (SC-001 via the scripted add flow and SC-006 timing; SC-008 via the existing CI matrix).
- [x] No real TTY, real agent tool, network, credentials, or GUI — `TestBackend` + fed events in-process; a throwaway tmux pane for the single e2e flow; agent tools stay fake scripts; git only on temp repos.
- [x] Toolchain and system dependencies declared — no new tool: `git` is in the base image, `tmux`/`mise` already declared.
- [x] Ambiguities settled by recorded assumptions — every plan-level choice is in research.md and listed under Complexity Tracking with its rejected alternative.
- [x] Human-only work kept out of tasks — see "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests before/with code and fail first — expected screens, JSON, and messages are written from the contracts (exact strings), not captured from running code.
- [x] Deterministic: filesystem errors, write interruptions, session counts, launch directory injected — `DirProbe`, `StateSink`/`FileSink::with_hook`, `SessionCounts`, `PathContext`; no sleeps; e2e polls with `wait_for_screen`; timing only in `tests/budgets.rs`.
- [x] TUI testable without a terminal — `TestBackend::assert_buffer_lines` with plain-text rows (no styles by design, P-14); key and paste events fed directly.
- [x] Status detection against recorded samples — N/A: counts come from a provider; no status is classified in this slice.
- [x] tmux tests on a private throwaway server, git in temp repos — e2e uses the existing `TmuxTestServer` (socket `oxherd-test-…`); repositories are created by `git init`/`git worktree add` inside `tempfile` dirs and removed with them.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux — N/A: this slice starts no session; removal is refused whenever the provider reports any session.
- [x] Private tmux namespace — unchanged; no new tmux call (architecture test still limits `"tmux"` to `src/session_host.rs`).
- [x] Only the session host gateway talks to tmux — unchanged; `Command::new` stays only in `src/process.rs` (repository detection reads the filesystem).
- [x] Atomic state writes; damaged state preserved — every change uses 001's `write_atomic`; invalid v2 bodies take the damaged-copy path; SC-004 interrupts every operation at every `WriteStep`.

### IV. Isolated and Safe Workspaces

- [x] Worktree per session / all-or-nothing workspaces — N/A: no worktree or branch is created; repository detection only marks whether isolation will be possible later.
- [x] Never delete outside own workspaces; no merge/rebase/push — Remove edits only `state.json`; project directories are only read (snapshot tests, SC-005); new architecture guard keeps `remove_file`/`remove_dir`/`remove_dir_all` inside `src/store/`; no git command runs.
- [x] Names differing only by letter case are the same — duplicate check and load validation compare `to_lowercase()` of canonical paths on both platforms (P-07).

### V. Self-Contained Tool Adapters

- [x] N/A — this slice does not touch agent tools or adapters; 001's `AgentTool` adapters and detection are unchanged.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry — no networking code; existing `no_network_code_in_src` guard stays.
- [x] No credentials, prompts, or agent output stored — `state.json` adds only project id, name, path, repository flag, fold flag; counts never stored.
- [x] Saved state owner-only — unchanged 001 modes (`0700` dir, `0600` files), re-asserted by `tests/state_store.rs` after project writes.
- [x] Quick prompt literal input — N/A: no quick prompt in this slice (the path input is not sent anywhere).
- [x] Scope fenced; each new crate justified — no new crate; `uuid`, `dunce`, `shellexpand`, `git2`/`gix`, `tui-input`, `proptest` explicitly rejected (research); session creation and missing-directory handling stay out of scope per spec.

### VII. Portable, Disciplined Rust

- [x] Stable Rust, edition and toolchain pinned — unchanged (edition 2024, Rust 1.100.1 via mise).
- [x] Linux and macOS; platform differences in one module — no new `cfg(target_os)`; path handling uses `std` behavior common to both; tests avoid platform-specific expectations (canonical temp roots, case-variant test tolerant of case-insensitive volumes, non-UTF-8 test skips when the FS refuses the name).
- [x] No `unsafe` — `unsafe_code = "forbid"` unchanged.
- [x] No panics on expected failures; typed errors with three-part messages — `PathError`, `NameError`, `SaveError`; every message (M-*, path errors) states failed / unchanged / next with OS text verbatim; fuzz-like unit inputs (1 MiB, NUL, wide chars) assert no panic.
- [x] Single self-contained binary — unchanged; still pure Rust crates.

### Quality gates and workflow

- [x] Mandatory gates runnable by the agent — `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1).
- [x] macOS verification in CI, not a task — existing `.github/workflows/ci.yml` matrix; observing it is out of autonomous scope.
- [x] Tests leave no residue — `tempfile::TempDir` owns every temp dir and git repo; `TmuxTestServer` kills its server on drop; permission changes (`000`) are reverted before the temp dir drops, by an RAII guard whose `Drop` restores the mode, so the revert also runs when an assertion panics.

## Project Structure

### Documentation (this feature)

```text
specs/002-projects/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions P-01 … P-20
├── data-model.md           # Phase 1: Project, ProjectList, counts, SavedState v2, App modes
├── quickstart.md           # Phase 1: validation guide and test map
├── contracts/
│   ├── state-store.md              # state.json v2, load/validation, write table, commit point
│   ├── add-project-path.md         # path pipeline, repository detection, path error texts
│   ├── main-screen.md              # header row, layout, keys per mode, messages, lifecycle delta
│   └── session-count-provider.md   # SessionCounts / StatusCounts interface and rules
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
Cargo.toml                  # unchanged (no new dependency)

src/
├── main.rs                 # CHANGED: pass Services from Launched to run_main_screen
├── lib.rs                  # CHANGED: declare `projects` and `session_counts`
├── launch.rs               # CHANGED: LaunchEnv.launch_dir; step 5a repository re-check; Launched.services; LaunchDeps.dirs
├── error.rs                # unchanged (launch errors); `supported` now 2 in the newer-version message
├── session_counts.rs       # NEW: StatusCounts, SessionCounts trait, NoSessions
├── projects/               # NEW directory
│   ├── mod.rs              # ProjectId, Project, ProjectList (pure operations), PathKey, SavedState conversion
│   ├── path.rs             # PathContext, interpret_path, PathError + texts
│   ├── name.rs             # validate_name, default_name, NameError + texts
│   └── probe.rs            # DirProbe trait, StdDirProbe, git_entry, recheck of flags
├── store/
│   ├── mod.rs              # CHANGED: CURRENT_VERSION 2, SavedState v2, v1 acceptance, v2 validation reasons
│   ├── sink.rs             # NEW: StateSink, FileSink (hook, last step seen), SaveError { committed }
│   ├── atomic.rs           # unchanged
│   └── guard.rs            # unchanged
└── ui/
    ├── mod.rs              # CHANGED: App { projects, selected, offset, mode }, Mode, Services, handle_event routing, new notices
    ├── input.rs            # NEW: TextInput (insert, backspace, ←/→, paste, horizontal window)
    ├── keys.rs             # CHANGED: actions AddProject/SelectUp/SelectDown/Fold/Rename/Remove/NewSession; per-mode summaries
    ├── render.rs           # CHANGED: header rows, truncation, scrolling, input area, cursor, notice order
    └── terminal.rs         # CHANGED: enable/disable bracketed paste in TerminalControl and lifecycle order

tests/
├── common/mod.rs           # CHANGED: helpers for temp git repos/worktrees, seeding state.json v2, canonical temp root
├── projects.rs             # NEW: US1–US3, SC-002…SC-005 in-process (App + Services + TestBackend + run_launch restarts)
├── state_store.rs          # CHANGED: v2 default content; v1 accepted and not rewritten; v2 damaged; `version: 3` newer
├── tui_e2e.rs              # CHANGED: v2 default content; add-by-typing + add-by-paste + relaunch flow
├── budgets.rs              # CHANGED: SC-006 with 50 seeded projects
├── launch_cli.rs           # unchanged (binary steps 1–4 do not read state)
└── architecture.rs         # CHANGED: deletion calls only under src/store/
```

**Structure Decision**: Keep the single Rust package at the repository root with the library in
`src/` and integration tests in `tests/` — the layout 001 established and that exists today
(`src/`, `src/store/`, `src/ui/`, `src/adapters/`, `tests/`, `tests/common/`,
`.github/workflows/`). This feature adds one new directory, `src/projects/`, for the project half
of the macro-spec's "Session manager" component ("owns projects and sessions"), keeping path/name rules and
repository detection out of `ui/` and `store/`, and one new top-level module
`src/session_counts.rs` that the sessions slice will reimplement. `src/store/sink.rs` sits next to
`atomic.rs` because it owns the commit-point rule of the write protocol. A workspace or extra
crate was rejected: the domain is a few hundred lines and shares the binary's lifetime.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Confirm the macOS job in `.github/workflows/ci.yml` passes on the CI provider (SC-008).
- Subjective review of how group headers, the fold glyphs, and the `> ` marker look in real
  terminals, and of the message wording.
- Pasting behavior in terminals other than tmux (bracketed paste is standard; only tmux is
  exercised in the container).

## Complexity Tracking

No constitution violations; no deviation needs justification.

Assumptions recorded under constitution I (conservative option chosen; rejected alternative kept
for reviewers):

| Decision / assumption | Why | Rejected alternative |
|---|---|---|
| Saved state bumps to version 2; v1 loads as empty and is not rewritten at load (P-01) | Keeps 001's "v1 unknown fields are ignored" contract true; an older binary refuses a newer file instead of showing an empty list | Stay at v1 and start validating `projects` (redefines an existing version; breaks a 001 test) |
| Ids from a stored `next_project_id`, never reused (P-02) | Stable for later slices that refer to projects | UUID crate; `max(id)+1` (reuses ids) |
| Array order is the order of addition; no `position` field (P-03) | No reordering exists, so a stored ordinal is redundant | Stored ordinal with its own consistency rules |
| Invalid v2 body (duplicate id/path, bad name) is `Damaged` (P-04) | Reuses the tested preserve-aside path; never runs with broken invariants | Silently drop or repair entries |
| Duplicate notice shows the existing project's stored path (P-07) | Tells the user which entry they already have | Echo the typed text (may be a different spelling) |
| `.git` probe error at add → not a repository; at launch → keep stored flag (P-08) | "No isolation" never enables a worktree by mistake; launch never fails on it | Inline error at add (blocks a listable directory) |
| Repository = `dir/.git` directory or file, no git process (P-08) | Spec assumption; read-only; fast for 50 projects | `git rev-parse` (spawns git, config-dependent) |
| Directory-flush failure after the rename applies the change with a warning notice (P-11) | Memory must match the file now on disk | Keep old list in memory (next launch would show the "unapplied" change) |
| `App` keeps plain state; collaborators in `Services` (P-12) | 001 tests compare and clone `App` | Trait objects inside `App` |
| Selection shown as `> ` text marker; fold glyphs `▾`/`▸`; no styles (P-14) | Plain-text snapshots; readable without color | Reverse video (styles in snapshots, invisible to `capture-pane`) |
| Header segments separated by two spaces; labels `Starting` … `Exited` spelled out (P-15) | Spec asks for each count with its label; matches the key-summary separator | Abbreviated labels |
| In-house `TextInput` (P-16) | Five editing operations | `tui-input` crate |
| Bracketed paste enabled in the terminal lifecycle (P-17) | Spec requires paste events; avoids a pasted newline confirming early | Leave disabled (paste arrives as keys) |
| `LaunchEnv.launch_dir` captured in `main` (P-19) | All environment reads stay in `main`; tests pass it as a value | `current_dir()` at confirm time (process-global, racy in tests) |
| `X` matches with or without the Shift modifier; `y` only without modifiers | Terminals differ in reporting Shift for upper-case letters; the confirm key stays strict | Require `SHIFT` on `X` (fails on terminals that omit it) |
| Key feedback budget measured in-process including a real fsynced write (P-20) | Constitution requires an automated check for measurable budgets | Measure through tmux (adds pane polling latency to the measurement) |
