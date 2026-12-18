# Implementation Plan: Main Session — An Always-On Agent That Manages the Others

**Branch**: `feature/023-main-session` | **Date**: 2026-12-18 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/023-main-session/spec.md`

## Summary

At every launch, unless the new setting `main_session` is off, the manager makes sure that one
global agent session runs in the session host under the fixed handle `oxherd-main`. It runs in
the manager-owned folder `~/.oxherd/main/` and is shown as a pinned "Main" row above all
projects. Its tool is the default tool, else the first installed one. The folder holds
instruction files that teach the agent the `oxherd ctl` commands of features 021 and 022, a
kept `POLICY.md` and `LEARNINGS.md`, and, for Claude Code, a per-folder permission list. The
main session is never a project session: it takes no place in the limit, is never Unassigned,
is not in the `list` document, and cannot be the target of `ctl send` or `ctl stop`.

Technical approach (details in [research.md](./research.md)):

- **Model (MS-01, MS-02)**: a new pure module `src/main_session.rs` holds `MainSession { tool,
  status, status_since, created_at }`, `choose_tool`, `plan_launch`, and the instruction texts.
  `App` gains `main: Option<MainSession>` and a one-shot `main_start`. The handle is the constant
  `MAIN_HANDLE` / `Handle::main()` in `src/session_host/mod.rs`. Main is **not** a `Session`
  record, so the limit, the counts, the Waiting flags, the `list` document and the activity
  entries leave it out by construction.
- **Launch (MS-05 to MS-07)**: the single `liveness()` call of `reconcile_sessions` also
  classifies `oxherd-main`. The result is Reuse, Create (replacing a dead pane), Off (with one
  notice if it is live), no tool, or host unknown. Any create runs in the first `tick`, after
  the first frame, so the first screen is not blocked. `UnassignedList` never lists
  `oxherd-main`.
- **Create (MS-08 to MS-12)**: the steps run in this order:
  1. Choose the tool.
  2. Prepare the `0700` folder (`StateLocation.main`).
  3. Write `CLAUDE.md` and `AGENTS.md` atomically, with the same bytes.
  4. Write the adapter's permission file atomically. For Claude Code this is
     `.claude/settings.json`: `list` and `output` are allowed, `spawn` and `stop` ask.
  5. Write `POLICY.md` and `LEARNINGS.md` only when they are missing, with a race-free link
     publish.
  6. Remove a dead `oxherd-main`.
  7. Call `host.create`.
  8. Save. If the save fails, the session is rolled back.

  A failure gives exactly one notice and leaves no session and no record. The program path
  comes from `std::env::current_exe()`, injected through `LaunchEnv.program`.
- **Status (MS-13)**: Main joins the existing single `screens` call and the same adapter
  classification. It counts for `has_live_work` and the host watch. It writes no activity entry
  and does not feed the bell.
- **Interface (MS-15 to MS-18)**:
  - New `ListRow::Main` / `Selected::Main`, first in Compact and Framed, and the first sidebar
    entry in TwoPane.
  - Enter or double-click attaches, or restarts Main when it is Exited (never the final output).
  - Stop and Delete raise an explanation and change nothing.
  - Settings item 9, `Main session`, shows "applies at next launch".
  - The help overlay gets a fixed `MAIN_NOTE`.
- **Control (MS-14)**: `send_answer` and `stop_answer` refuse the argument `oxherd-main`, ignoring ASCII case,
  before resolution, with the new `ControlFailure::MainSession` (`main_session`) and exit 1.
- **State (MS-03)**: the format goes from v14 to v15. It gains the top-level `main_session`
  (record or `null`) and `settings.main_session` (default `true`). Older files are migrated with
  `or_insert`, and newer files still fail the launch unchanged.
- No new crate, no socket, no `cfg(target_os)` (FR-022).

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1** Main is a separate `MainSession`, not a `Session` record with a sentinel project
  (MS-01). Rejected: a sentinel record, which needs an exception in the limit, the counts, the
  `list` document, validation and the activity entries; one missed exception breaks C-4.
- **P-A2** Quick prompt on Main (C-20, "as on any session") sends at once when Main is Working,
  Waiting or Idle, and writes **no** activity entry (C-30). While Main is Starting, the prompt is
  refused with a status-line notice and is **not** held. Rejected: holding the prompt as
  `pending_prompt`, which would save prompt text for the main session (FR-017) and write
  `prompt_sent` entries (C-30).
- **P-A3** No tool is installed while a live `oxherd-main` has no record: no row is shown, and
  the session is left running and not listed. Rejected: showing it with a guessed tool (its
  status could not be classified with a real adapter).
- **P-A4** The host listing is `Unknown` at launch: no create and no row in that launch, and the
  existing host-query notice is the only notice. Rejected: creating anyway, which could start a
  second `oxherd-main` next to one that the listing failed to show.
- **P-A5** With no tool installed, the "exactly one notice" (C-5) is the existing missing-tools
  notice, extended by the clause "and no main session is started". Rejected: a second
  `MainSession` notice for the same cause.
- **P-A6** The program path is unknown or not UTF-8: the create fails with one notice (the
  instructions cannot name the program). Rejected: writing instructions without a path, or
  with a lossy path (the agent would run the wrong command).
- **P-A7** The permission file is `.claude/settings.json` with the prefix rules
  `Bash(<path> ctl <verb>:*)`. A quoted or changed command does not match and Claude Code asks,
  which fails safe. Rejected: `.claude/settings.local.json`, because the source names
  `settings.json` and the folder is not a repository.
- **P-A8** Existing tests seed `main_session: false` through `tests/common/mod.rs`. New tests
  opt in. Rejected: rewriting every existing snapshot for a new row.
- **P-A9** A v15 file whose `main_session` record fails validation drops only that record, with
  no notice. The host then decides (C-3). Rejected: treating the whole file as damaged and
  moving every project aside.
- **P-A10** A Main status change never rings the bell and never sets a project's Waiting flag
  (C-20, A-7). Rejected: applying the bell rules to Main, which belongs to `002`.

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only. These are `ratatui` 0.30 (crossterm), `serde` 1
(derive), `serde_json` 1 (also builds the permission JSON) and `rustix` 1; dev dependencies are
`tempfile` and `sha2`. No new crate (FR-022; `tests/architecture.rs`
`dependencies_are_exactly_the_planned_set`).

**Storage**:
- Saved state `~/.oxherd/state/state.json`, format v15: top-level `main_session` and
  `settings.main_session` ([contracts/state-format.md](./contracts/state-format.md)).
- The main folder `~/.oxherd/main/` (`0700`, files `0600`): `CLAUDE.md`, `AGENTS.md`,
  `POLICY.md`, `LEARNINGS.md` and, for Claude Code only, `.claude/settings.json`
  ([contracts/main-folder.md](./contracts/main-folder.md)).
- The activity log gains the failure reason `main_session`.

**Testing**: `cargo test --all-targets`.
- Unit tests with `ScriptedHost`, `MemorySink`, `FakeTimer`, `SharedClock`, `MemoryLog`,
  `MemoryInbox` and the fake adapter (`src/ui/testing.rs`), plus `tempfile` main folders.
- Pure table tests for `plan_launch`, `choose_tool`, the texts and the migration.
- A new `tests/main_session.rs` with `TempEnv`, `FakeAgentDir`, `HostGuard` (private tmux
  server) and a temporary `HOME` holding sentinel tool configs.
- `tests/budgets.rs` covers ten sessions plus Main.

**Target Platform**: Linux and macOS terminals; macOS is verified by the CI matrix.

**Project Type**: single Rust crate, the library `oxherd` and the binary `oxherd` (TUI and CLI).

**Performance Goals**: unchanged budgets. Interactive within 1 s with ten sessions plus Main.
Key feedback within 100 ms. Status changes visible within 2 s. The create of Main runs after
the first frame (FR-023, SC-011). There is still one `liveness` and one `screens` call per poll.

**Constraints**:
- No `unwrap`, `expect` or `panic` in library code.
- Deletions only under `src/store/` (temp-file cleanup of `write_if_missing`).
- `.oxherd` is named only in `src/platform.rs`, and `"oxherd-main"` only in
  `src/session_host/mod.rs`.
- Tool names stay out of shared code: per-tool file content lives in adapters.
- Nothing is written outside `~/.oxherd/` for the main session, and no prompt text, agent output
  or credentials are written in any file.
- The manager never sends input to Main on its own.

**Scale/Scope**: one user and one manager. At most one main session. Up to the session limit
(tens) of project sessions. Five small files in the main folder.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- [x] **I. Autonomous-executable**: every acceptance scenario and success criterion maps to an
  automated test ([quickstart.md](./quickstart.md) §4). The real-tool trust prompt and the macOS
  hardware checks are listed under *Out of autonomous scope*.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A10 above, each with the
  rejected alternative. The three open questions of the source are settled in spec C-6, C-11,
  C-14 and C-16.
- [x] **I. Toolchain declared**: no new system tool. tmux, git and the mise toolchain are
  already in `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: the launch decision and the texts are pure functions.
  Host, tools, clock, program path and `HOME` are injected. No sleeps; e2e tests wait on host
  state with the existing poll helpers.
- [x] **II. Terminal UI testable without a terminal**: the Main row, keys, settings and help are
  verified on the in-memory backend with line snapshots and direct key events.
- [x] **II. Status detection on recorded samples**: no new detection. Main uses the existing
  adapters, verified on the existing `tests/samples/`.
- [x] **II. tmux/git tests isolated**: `tests/main_session.rs` runs on a private `HostGuard`
  server with a temporary `HOME`, removed on drop. No git is used by this feature.
- [x] **III. Sessions outlive the manager**: Main runs in tmux, with `remain-on-exit` on. Closing
  or killing the manager leaves it running, and the next launch reuses it (C-19, E2).
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: create, remove, attach,
  liveness and screens go through the existing `SessionGateway` on `-L oxherd`.
- [x] **III. Atomic state; unreadable state handled**: v15 is written through the existing
  atomic sink. Damaged state is still kept aside, and a live `oxherd-main` is rediscovered from
  the host (C-3, E6).
- [x] **IV. Each session its own worktree, agents never share a directory**: deviation recorded
  in Complexity Tracking row 1. Main has no worktree, but the folder is its alone (C-29).
- [x] **IV. All-or-nothing creation**: a failure in any create step leaves no host session and
  no record. Files are either complete or untouched (MS-08).
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: the manager deletes
  only its own `*.tmp` files in its own folder. The instructions tell the agent to leave
  delete, merge, rebase and push to the developer.
- [x] **IV. Case-insensitive names**: the refusal of `oxherd-main` ignores ASCII case, as
  bare-name resolution does (C-26). `<project>/oxherd-main` keeps the 022 case-insensitive
  resolution.
- [x] **V. Self-contained adapters; fake adapter default in tests**: the only per-tool knowledge
  added (the permission file) is a pure adapter method, `folder_permissions`. The fake adapter
  implements it.
- [x] **V. Unknown status resolves to Working**: Main uses `status::observe` and `step` unchanged
  (C-27).
- [x] **V. No private tool APIs; do not modify the tools' own configuration**: deviation
  reading recorded in Complexity Tracking row 2. Files are written only in the manager's own
  folder; `~/.claude*` is never touched (SC-006, E8).
- [x] **VI. No network, no telemetry**: no listener or socket; file transport only (FR-022).
- [x] **VI. No credentials, prompt history or agent output stored; logs bounded**: the files
  hold fixed text and the program path. The Quick prompt on Main is not held or saved (P-A2).
  The only log entry is the failed `control_request` with a fixed reason.
- [x] **VI. Quick prompt verbatim**: Main uses the same `send_text` (tmux `load-buffer` and
  `paste-buffer`).
- [x] **VI. State readable only by the owner**: state stays `0600`; the main folder is `0700` and
  its files are `0600`.
- [x] **VI. Scope fence / YAGNI**: deviation recorded in Complexity Tracking row 3 (product-spec
  amendment, spec A-2). No events, heartbeat, chat bridge or second main session. No new crate.
- [x] **VII. Portable Rust**: std file APIs (`hard_link`, `rename`, `DirBuilder` mode) on both
  OSes. No `cfg(target_os)` outside `src/platform.rs`. No `unsafe`.
- [x] **VII. No panics on expected failures; user-facing errors**: every create step returns a
  typed error rendered as one notice with what failed, what was left unchanged and what to do
  next ([contracts/main-screen.md](./contracts/main-screen.md) §4). Control refusals use the
  existing three-part `ErrorMessage`.
- [x] **VII. Single binary**: the instruction texts are compiled in. No runtime file ships
  beside the binary.
- [x] **Performance budgets**: the create runs after the first frame. One host listing per poll.
  A new `tests/budgets.rs` case covers ten sessions plus Main.
- [x] **Quality gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D
  warnings`, `cargo test --all-targets` and `cargo build --release`
  ([quickstart.md](./quickstart.md) §1).

**Post-design re-check (after Phase 1)**: all gates still pass. The design keeps the three
deviation readings that the spec anticipated (C-29, A-2), recorded below. It adds one structural
cost, a second session kind in `App` (row 4), justified against the alternative.

## Project Structure

### Documentation (this feature)

```text
specs/023-main-session/
├── plan.md              # This file
├── research.md          # Phase 0: decisions MS-01 … MS-20
├── data-model.md        # Phase 1: MainSession, StoredMain, setting, folder files, launch table, state machine
├── quickstart.md        # Phase 1: gates, focused runs, e2e scenarios, scenario → test map
├── contracts/
│   ├── state-format.md      # saved state v15 deltas and loading rules
│   ├── main-folder.md       # folder, file texts, permission JSON, write moments, failures
│   ├── main-screen.md       # Main row, keys, settings item, notices, help note
│   └── cli.md               # ctl send/stop refusal, messages, activity reason
├── checklists/requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── lib.rs                   # CHANGED: pub mod main_session
├── main_session.rs          # NEW: MainSession, choose_tool, plan_launch/LaunchPlan, instructions(), policy_default(), learnings_header()
├── launch.rs                # CHANGED: LaunchEnv.program (current_exe in from_process); reconcile_sessions → plan_launch; App.main / main_start
├── session_host/
│   └── mod.rs               # CHANGED: MAIN_HANDLE, Handle::main()
├── sessions/
│   └── unassigned.rs        # CHANGED: claimed() excludes MAIN_HANDLE
├── adapters/
│   ├── mod.rs               # CHANGED: AgentTool::folder_permissions, FolderFile; fake adapter impl
│   ├── claude_code.rs       # CHANGED: .claude/settings.json allow/ask rules
│   └── antigravity.rs       # CHANGED: None
├── settings.rs              # CHANGED: main_session: bool (default true)
├── store/
│   ├── mod.rs               # CHANGED: CURRENT_VERSION 15, StoredMain, SavedState.main_session, StoredSettings.main_session, insert_main_session_defaults, StateLocation.main, prepare exposed for the main folder
│   └── main_folder.rs       # NEW: prepare_main_folder, write_managed (atomic), write_if_missing (link no-replace), MainFolderError
├── activity/
│   ├── mod.rs               # CHANGED: ControlFailure::MainSession
│   └── encode.rs            # CHANGED: "main_session" encoding + test list
├── control/
│   └── mod.rs               # CHANGED: ErrorMessage::main_session_send / main_session_stop
└── ui/
    ├── mod.rs               # CHANGED: App.main, main_start, start_main, ListRow/Selected::Main, Effect::AttachMain, observe/has_live_work/host watch, key handlers, NoticeKind::MainSession + notices
    ├── control_actions.rs   # CHANGED: MAIN_HANDLE refusal before resolve in send_answer/stop_answer
    ├── render.rs            # CHANGED: main_parts, Main first row, TwoPane sidebar entry + card, empty-list checks
    ├── settings_screen.rs   # CHANGED: SettingsItem::MainSession (item 9), value text with "applies at next launch"
    ├── help_screen.rs       # CHANGED: MAIN_NOTE
    └── testing.rs           # CHANGED: helpers for a main session, program path, main-folder tempdir

tests/
├── main_session.rs          # NEW: end-to-end scenarios E1–E15 (quickstart §3)
├── common/mod.rs            # CHANGED: seed main_session off by default; with_main_session(); state_json_v15/as_v15; sentinel tool config helpers
├── state_store.rs           # CHANGED: v15 default text, v14 sample migration, version 16 newer
├── control_cli.rs           # CHANGED: ctl send/stop oxherd-main exit 1
├── architecture.rs          # CHANGED: "oxherd-main" literal only in src/session_host/mod.rs
├── budgets.rs               # CHANGED: ten sessions + Main
├── settings.rs              # CHANGED: nine settings items
└── tui_e2e.rs               # CHANGED: version 15 in file checks; opt-in Main row double-click
```

**Structure Decision**: a single crate with the existing layout. All of the directories above
already exist: `src/`, `src/session_host/`, `src/sessions/`, `src/adapters/`, `src/store/`,
`src/activity/`, `src/control/`, `src/ui/`, `tests/`, `tests/common/`. Each new piece goes where
the architecture rules already put that kind of code:
- Pure domain logic and texts: a new top-level `src/main_session.rs`, like `src/settings.rs` and
  `src/session_counts.rs`.
- File I/O with deletion of temp files: `src/store/main_folder.rs`, because deletions are
  allowed only under `src/store/`.
- Per-tool file content: `src/adapters/`.
- The handle constant: `src/session_host/mod.rs`, the only module that talks to tmux.
- In-memory state and UI behaviour: `src/ui/`, where `App` lives.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Constitution IV, "each session gets its own git worktree and branch": the main session has no worktree or branch (spec C-1, C-29) | Main works across all projects and edits no repository. Its folder `~/.oxherd/main/` is used by no other agent, so the intent ("agents never share a working directory") holds. | A worktree of some project would tie a global agent to one repository and give it a branch it must not change. A fake repository adds git state without purpose. |
| Constitution V, "MUST NOT … modify the tools' own configuration": the manager writes `CLAUDE.md`, `AGENTS.md` and `.claude/settings.json` that the tools read (C-14, C-29) | These files are in a folder that the manager creates and owns. They configure the manager's own agent, not the developer's tool. `~/.claude`, `~/.claude.json`, project folders and the tool's global state are never touched (FR-016, SC-006, verified by sentinel hashes). | Without a permission list, every `oxherd ctl list` call asks, and nothing makes `spawn` and `stop` ask by policy. Passing flags on the command line would need launch arguments, which `CreateRequest` does not carry, and still configures the tool. |
| Constitution VI scope fence: the product spec lists "Agent-to-agent orchestration" as out of scope (spec A-2) | The reversal is approved in `specs/autonomous/main-session.md`. This feature is its delivery step after 021 and 022. | Leaving the main session out drops the feature. The product-spec text is amended outside this run (see *Out of autonomous scope*). |
| A second session kind in `App` (`App.main` beside `SessionList`), with match arms for `Selected::Main` in key, mouse, render and observe paths | Keeping Main out of `SessionList` makes the limit, counts, Waiting flags, `list` document, validation and activity rules hold without per-site filters (P-A1). | A `Session` record with a sentinel project id needs an exception in each of those places. One missed exception breaks C-4 or C-30, and store validation would need a special case for the handle. |

## Out of autonomous scope

- Amending the product spec (`specs/autonomous/oxherd/`) to move "Agent-to-agent orchestration"
  out of the out-of-scope list (spec A-2). This is a release dependency, not a task.
- Answering a real tool's first-run folder-trust question for `~/.oxherd/main/` once, in a real
  terminal (C-28). The manager never does it, and tests use fake tools.
- Checking that a real Claude Code release honours the `Bash(<path> ctl <verb>:*)` rules of
  `.claude/settings.json`. The tests check the file content, not a real tool's behaviour.
- Running the feature on physical macOS hardware. The CI macOS runner covers it, not a task.
