# Implementation Plan: State Recovery and Unassigned Sessions

**Branch**: `feature/008-state-recovery-and-unassigned` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/008-state-recovery-and-unassigned/spec.md`

## Summary

No running agent is lost from view. This feature adds four things.

- **Unassigned group.** A running session in the private tmux namespace whose name matches no saved
  record, of any status, is listed in an **Unassigned** group after all projects.
  - The rows are found at launch and on every poll.
  - The user can Attach, Stop, or Delete them.
  - They are never saved and never moved into a project.
- **Damaged state.** The existing aside-rename and defaults keep working. The notice gains the
  "left unchanged / what next" wording. Every running session is then rediscovered as Unassigned.
- **Host lost.** When the private tmux server disappears while something was live, every row
  becomes Exited and one message explains what happened and what to do. That message is shown
  once per loss.
- **Changes while closed.** A status found at launch gets an honest time in status: the host's
  last-output time for Waiting or Idle, otherwise the time since launch. It never rings the bell.

Manager-crash safety (story 3) already holds by design. It becomes pinned tests.

Technical approach (details in [research.md](./research.md)):

- **Host lost vs. last agent ending** (R-01, R-02):
  - `HOST_CONFIG` gains `set-option -s exit-empty off`, so the private server outlives its last
    session. "No server" can then only mean the host was ended from outside.
  - `HostWatch { live_at_last_check }` turns `NoServer` into a host-lost event only if the previous
    successful check left something live (C-4, C-5).
  - An empty server answers `list-panes -a` with `no current target`, which now reads as an empty
    listing.
- **Last-output time** (R-03): `#{window_activity}` is appended to the existing per-tick
  `list-panes -a` format, so it costs no new host call. `PaneInfo.activity: Option<u64>`.
- **Unassigned model** (R-04, R-05):
  - A new `src/sessions/unassigned.rs` holds `UnassignedList`, which is updated by a pure
    `observed(liveness, records, now)` on every check.
  - Rows are keyed by the exact host name as a `Handle` (`Handle::listed`), so `attach`, `remove`,
    and `state_of` work unchanged.
  - Rows are Working or Exited only, and stay until deleted. Rows are sorted naturally, and names
    are shown with control characters replaced by `?`.
- **Checks** (R-06, R-07):
  - Launch always queries the host once.
  - Polling continues while any Unassigned row is live.
  - A one-shot `recheck` follows a failed create rollback or failed host removal.
- **Actions** (R-08, R-09, R-15):
  - Stop and Delete reuse the hangup-then-kill escalation through a pure `stop::decide` shared with
    recorded stops.
  - Delete calls only `host.remove`: no workspace service and no save.
  - New ids skip names held by Unassigned rows.
  - n, p, f, and r do nothing on an Unassigned row. Two new key summaries are added.
- **Time at launch** (R-10, R-11):
  - `found_at_launch` plus `launched_at` give `clamp(activity, saved start, launch)` for a first
    change to Waiting or Idle, else `launched_at`. An equal status keeps the saved start.
  - The existing `Observation.decided == false` already keeps launch differences silent.
- **No state format change** (R-17): Unassigned sessions are not persisted, so `state.json` stays at
  version 7. No new crate.

Assumptions taken in this phase, where the spec left the choice to the plan. Each is the
conservative option. Rejected alternatives are under Complexity Tracking.

- The empty private host stays running after the last agent ends (R-01). An idle tmux server on
  oxherd's own socket is the cost of a reliable host-lost signal.
- A launch query that fails raises the existing host-query notice even when no record is live
  (R-07).
- An Exited Unassigned name is also kept off new sessions (R-09).
- A successful `create` arms host-lost detection before the next poll (contracts/recovery.md §3).
- Mouse rules in C-8 do not apply: the UI has no pointer support today and none is added (R-14).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (R-17).

- Existing crates: `ratatui 0.30` (crossterm backend, `TestBackend`), `serde 1`, `serde_json 1`,
  `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x (container 3.3a, macOS Homebrew). The tmux features used are
  `set-option -s exit-empty` (tmux ≥ 2.7) and `#{window_activity}`. Both were checked on 3.3a
  during planning.

**Storage**: `state.json` is unchanged at format version 7.

- Unassigned rows, `HostWatch`, `launched_at`, and `found_at_launch` are in memory only.
- The damaged-copy behavior (`state.json.damaged-<UTC>`, `-2`…) is unchanged. Only its notice text
  changes.
- Atomic writes and file modes are unchanged.

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/sessions/unassigned.rs`: discovery rules, natural order, display names;
  - `src/session_host/listing.rs`: 4-field parse, empty server;
  - `src/session_host/config.rs`: `exit-empty`;
  - `src/sessions/stop.rs`: `decide`, `UnassignedStop`;
  - `src/ui/mod.rs`: `ScriptedHost` with named listings, `FakeTimer`, `MemorySink`, host-lost,
    recheck, actions, time at launch, bell;
  - `src/ui/render.rs`: `TestBackend` snapshots of the group, rows, confirms, and notices;
  - `src/ui/keys.rs`: summaries;
  - `src/launch.rs`: always-query, discovery at launch;
  - `src/store/mod.rs`: injected rename failure.
- Integration tests:
  - **new** `tests/state_recovery.rs` (real tmux scenarios 1 to 7 in quickstart §3);
  - `tests/state_store.rs`: new damaged text, read-only variant;
  - `tests/budgets.rs`: launch with 10 mixed sessions;
  - `tests/architecture.rs`: unchanged rules still pass.
- Updated helpers:
  - `TempEnv::fake_tmux_ok` prints the version only for `-V` (R-06);
  - `fake::listing_named` for arbitrary names and activity;
  - tests that counted tmux log lines at launch.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Interactive within 1 s with 10 sessions** (SC-007): launch adds no host call when a record is
  live. With no live record, it adds one `list-panes -a`. Checked by
  `tests/budgets.rs::launch_with_ten_mixed_sessions_within_1s`.
- **Status visible within 2 s**: host loss and new Unassigned sessions show at the next 500 ms
  poll. The recheck after a failed removal polls at once.
- **Host calls per tick**: unchanged, one `liveness()` plus at most one `screens()`. Unassigned
  rows are never captured. A Stop or Delete confirm adds one `liveness()` call, as for records.
- **Idle CPU under 2% of one core**: with nothing live, no poll runs, as today. The empty tmux
  server left by R-01 is idle, in another process, and wakes on nothing.
- **Memory flat**: one small row per Unassigned session, removed on Delete. The `found_at_launch`
  set only shrinks.

**Constraints**:

- **Never destroy**: no code path of this feature removes a file, directory, worktree, or branch
  (FR-007, FR-021, SC-006, constitution IV). Unassigned Delete calls only `host.remove`.
- **Discovery is read-only**: no capture, input, resize, or option write on an Unassigned session
  (FR-011, session-host contract §5).
- **Messages**: what happened, what was left unchanged, and what to do next. No agent output or
  prompt text (FR-026, constitution VI/VII).
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new
  `cfg(target_os)`.
- **One module talks to tmux**: `src/session_host/` only.

**Scale/Scope**:

- One user, up to 10 recorded live sessions, and any number of Unassigned rows (tested with 10).
- Spec size: 5 user stories, 28 FRs (FR-001 to FR-027 plus FR-018a), 7 SCs, 14 clarifications.
- New code:
  - `src/sessions/unassigned.rs` (about 250 lines plus tests);
  - the Unassigned stop in `src/sessions/stop.rs`;
  - group rendering in `src/ui/render.rs`;
  - modes, actions, host watch, and time at launch in `src/ui/mod.rs`;
  - `tests/state_recovery.rs`.
- About 11 changed source files and about 6 changed test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations are
recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container. It needs cargo, tmux, `/bin/sh`, and temp
  dirs, all declared in `.autonomous.toml` or the base image.
- [x] Every acceptance criterion maps to an exit-code check. [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-027, FR-018a, SC-001 to SC-007, and every edge case to named tests.
- [x] No real TTY, agent tool, network, credentials, or GUI is needed. These replace them:
  - fake agents (`fake_agent_sleep`, `fake_agent_screens_recording`);
  - `ScriptedHost` and `MemorySink`;
  - `TestBackend` and `FakeTimer`/`FixedClock`;
  - throwaway tmux servers.
  The "killed manager" is a `SIGKILL` to a test-owned process, or a drop in process.
- [x] Toolchain and system dependencies are declared. Nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions. Every plan-level choice is an `R-xx`
  decision with its rejected alternative, summarized in Complexity Tracking.
- [x] Human-only work is kept out of tasks. It is listed under "Out of autonomous scope" below.

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first. Expected texts, rows, and host calls come
  from the contracts, not from running code.
- [x] Time, polling, and processes are injected. Host loss, recheck, and stop escalation are driven
  by `FakeTimer` ticks and scripted `Liveness`. Launch times use `FixedClock`. Real-tmux tests wait
  with `wait_until` deadlines, never fixed sleeps. Wall-clock limits live only in
  `tests/budgets.rs`.
- [x] The TUI is testable without a terminal. The group, rows, confirms, and notices are
  `TestBackend` snapshots, and keys are fed as `Event`s.
- [x] Status detection is checked against recorded samples. N/A for new detection: Unassigned rows
  have no detection (FR-003). Existing sample tests are unchanged.
- [x] tmux tests use private throwaway servers. `tests/state_recovery.rs` uses `HostGuard` and
  `TmuxTestServer`, which kill their servers on drop. That matters more now that an empty host no
  longer exits by itself (R-01).

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd. Unchanged, and pinned by the crash tests (R-16).
- [x] The private namespace is used and the user's tmux is untouched. Discovery reads only the
  `-L oxherd` server. Unassigned covers only sessions in that namespace (A-2). The new
  `exit-empty off` is set on that private server only.
- [x] Only the session host gateway talks to tmux. The new listing field, empty-server rule, and
  config entry are in `src/session_host/`. `src/sessions/unassigned.rs` only reads `Liveness`
  values.
- [x] State writes are atomic, damaged state is preserved, and running sessions are rediscovered.
  The atomic write and aside-rename are unchanged. This feature implements the "running sessions
  are rediscovered from tmux" clause through the Unassigned group (FR-015).

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch. N/A: no workspace is created. Unassigned
  sessions have no known workspace.
- [x] Creation and deletion stay all-or-nothing. The create rollback is unchanged. It only gains a
  recheck that makes a leftover terminal visible.
- [x] Nothing is deleted outside own workspaces, and nothing merges, rebases, or pushes. Unassigned
  Delete, host loss, and damaged-state recovery delete no file (FR-007, FR-021, SC-006). This is
  verified by a `snapshot_dir` before/after test.
- [x] Names that differ only by case are the same. N/A: no path or project-name handling is added.
  Host names are compared exactly, as tmux does.

### V. Self-Contained Tool Adapters

- [x] Each tool has one adapter behind one trait. N/A: no adapter changes. Unassigned sessions have
  an unknown tool and bypass adapters entirely.
- [x] A fake adapter is the default in tests. Unchanged (`ScriptedTool`).
- [x] Unknown status resolves to Working. A running Unassigned session shows Working, never Waiting
  (A-4, FR-003).
- [x] Status comes from observable output and liveness only. Unassigned status comes from liveness
  only. The activity time is a tmux-observed fact, not a tool API.

### VI. Local, Private, and Minimal

- [x] No network and no telemetry. Unchanged.
- [x] No credentials, prompt history, or agent output is stored or logged. Unassigned rows hold a
  name, a pid, a status, and a time. Notices contain no agent output (FR-026).
- [x] Saved state is owner-only. Unchanged modes. Nothing new is saved.
- [x] Quick prompt uses literal input. N/A: Quick prompt does not apply to Unassigned rows (FR-004),
  and its delivery is unchanged.
- [x] Scope is fenced and new crates are justified. No new crate. Moving Unassigned sessions into a
  project, restarting lost sessions, reattaching to a returning host, and mouse support stay out
  (spec scope boundary, A-1, A-8).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain. Unchanged.
- [x] Linux and macOS, with platform differences in one module. tmux behaves the same on both for
  `exit-empty`, `window_activity`, and `no current target`. No `cfg(target_os)` is added.
- [x] No `unsafe`. `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, and errors are typed. A bad activity field is `None`, an
  empty server is an empty listing, and host failures stay `HostFailure`. All new texts follow the
  three-part rule.
- [x] Single self-contained binary. Runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task. The existing `.github/workflows/ci.yml` matrix
  covers it. `tests/budgets.rs` judges the 1-second launch only on Linux, as the other
  seconds-scale budgets do.
- [x] Tests leave no residue. Every real-tmux test owns and kills its servers on drop, temp dirs
  are `tempfile`, and the `pgrep` residue check is in quickstart §1. Because `exit-empty off`
  (R-01) keeps an empty server alive, that check covers every test socket (`oxherd-test-*`,
  `oxherd-t-*`, and `oxherd` in a per-test `TMUX_TMPDIR`), not only `oxherd-test-*`. It reads
  `/proc`, so it runs in the Linux container.

## Project Structure

### Documentation (this feature)

```text
specs/008-state-recovery-and-unassigned/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions R-01 … R-18
├── data-model.md           # Phase 1: Handle, PaneInfo, UnassignedList, UnassignedStop, HostWatch, App
├── quickstart.md           # Phase 1: gates, requirement → test map, real-tmux scenarios
├── contracts/
│   ├── session-host.md     # exit-empty, 4-field listing, empty server, Handle::listed, read-only discovery
│   ├── recovery.md         # launch sequence, damaged notice, host-lost event, time at launch, bell, crash
│   └── main-screen.md      # Unassigned group layout, keys, summaries, attach, confirms, notice order
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no `contracts/state-store.md`, because `state.json` does not change (R-17).

### Source Code (repository root)

```text
src/
├── session_host/
│   ├── config.rs           # CHANGED: HOST_CONFIG gains `set-option -s exit-empty off`
│   ├── listing.rs          # CHANGED: 4th field #{window_activity}, right-split parse, `no current target` → empty
│   ├── mod.rs              # CHANGED: PaneInfo.activity; Handle::listed
│   └── fake.rs             # CHANGED: listing_named helper
├── sessions/
│   ├── mod.rs              # CHANGED: declare `unassigned`
│   ├── unassigned.rs       # NEW: UnassignedSession, UnassignedList::observed, natural_cmp, display_host_name
│   └── stop.rs             # CHANGED: pure decide(); UnassignedStop
├── store/
│   └── mod.rs              # CHANGED: private load_or_create_with(rename) seam (no format change)
├── launch.rs               # CHANGED: always query; discover Unassigned; found_at_launch; host_watch; launched_at
└── ui/
    ├── mod.rs              # CHANGED: App fields, Selected/Mode/Effect variants, poll discovery, host-lost,
    │                       #          recheck, Unassigned attach/stop/delete, id allocation, time at launch,
    │                       #          Notice::{host_lost, damaged_state text}, NoticeKind::HostLost
    ├── render.rs           # CHANGED: display_rows/ListRow, header and row lines, confirms, summary_state
    ├── keys.rs             # CHANGED: SummaryState::{BrowseUnassigned, BrowseUnassignedExited}
    └── testing.rs          # CHANGED: helpers for named listings and Unassigned rows

tests/
├── state_recovery.rs       # NEW: real-tmux scenarios 1–7 (quickstart §3)
├── common/mod.rs           # CHANGED: fake_tmux_ok prints the version only for -V
├── state_store.rs          # CHANGED: damaged notice text; read-only-dir rename failure
├── budgets.rs              # CHANGED: launch_with_ten_mixed_sessions_within_1s
└── launch_cli.rs, tui_e2e.rs, live_status.rs, sessions.rs  # CHANGED only where launch now lists panes
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/`,
`src/session_host/`, `src/sessions/`, `src/store/`, `src/ui/`, `tests/`, and `tests/common/`. The
feature adds one source file, `src/sessions/unassigned.rs`, next to the session domain types it
extends, and one test file, `tests/state_recovery.rs`, for the real-tmux recovery scenarios. No new
crate or directory is created.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Upgrade window**: a private tmux server started by an older oxherd keeps `exit-empty on` until
  the next create or attach applies the new chain. In that window only, the last agent ending on
  its own can show one host-lost message. An operator upgrading with agents running may confirm
  this once, or run `tmux -L oxherd set -s exit-empty off`.
- **Real Claude Code activity**: confirm with a real agent that `#{window_activity}` stops advancing
  once Claude Code is Waiting or Idle. Its idle screen should not redraw, so C-13's estimate holds.
  The fake agents prove the mechanism. Only a real tool proves the assumption about the tool.
- **macOS**: confirm that the macOS job in `.github/workflows/ci.yml` passes, including the
  real-tmux scenarios with Homebrew tmux.
- **Subjective review** of the Unassigned group's look at common terminal sizes.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| `set-option -s exit-empty off` keeps the empty private host alive (R-01) | FR-018a and C-4 require telling "last agent ended" apart from "host killed". With the server exiting on its last session, the two are identical in the listing. | Listing heuristics (for example "two or more were live") misfire when the last agent ends or two end in one tick. `remain-on-exit on` changes the whole session lifecycle. Killing the server on quit does not survive a crash. |
| `no current target` reads as an empty listing (R-02) | Consequence of R-01. Otherwise an empty host raises "Could not ask the session host" every 500 ms. | Switching to `list-sessions` changes the pinned argv and loses per-pane data. |
| `#{window_activity}` is appended to the per-tick listing (R-03) | FR-023 needs a host last-output time without new host calls (launch budget). | A per-session `display-message` costs N calls at launch. `session_activity` tracks key input, not output. |
| Launch always queries the host, even with no live record (R-06) | FR-002: Unassigned sessions are discovered at launch, and after damaged state there are no records at all (FR-015). | Keeping today's skip would never list orphans after a damaged-state launch, the feature's P1 story. |
| A failed launch query raises the existing host-query notice even with no live record (R-07) | Silence would hide orphaned agents, against the product promise. | No notice hides the failure. A new message adds text for a rare case. |
| An Exited Unassigned name is also kept off new sessions (R-09) | "Nothing is ever shown twice" (spec Edge Cases), including after host loss, when the listing is empty. | Checking only the listing lets a new record take a name still shown as Exited Unassigned. |
| Unassigned stops share a pure `stop::decide` with recorded stops; `Stopping` is untouched (R-08) | FR-006 asks for the same graceful-then-forced escalation. | Changing `Stopping.id` to an enum touches about 128 uses for no behavior gain. A plain `kill-session` skips the graceful phase. |
| A successful `create` arms host-lost detection before the next poll (contracts/recovery.md §3) | A host killed between create and the first poll would otherwise lose a live session silently. | Arming only on poll listings misses that window. |
| The Unassigned header is a drawn-only row (`display_rows`) apart from the selectable `visible_rows` (R-14) | C-8: header not selectable or foldable, and selection moves straight between rows. | A selectable header skipped by special cases in every selection consumer. |
| Pointer rules in C-8 (click header, double-click row) are not implemented (R-14) | The UI has no mouse support (`handle_event` drops mouse events). FR-027 is keyboard-only. | Adding mouse support is outside every FR and against constitution VI (YAGNI). |
| Host time is used only for a first change at launch to Waiting or Idle, clamped to [saved start, launch] (R-10) | C-13 limits it there. Clamping keeps it inside the interval where the change can have happened. | Using it for Working or for later changes gives meaningless "now" values. |
| The damaged-state notice text is reworded (R-12) | FR-026 and constitution VII: the notice must also say what was left unchanged and what to do next. | Keeping the old text misses two of the three parts. |
| A private `load_or_create_with(rename)` seam in the store (R-12) | FR-014 needs a deterministic rename-failure test that also passes when tests run as root. | A permission-only test silently skips under root, so FR-014 would go unchecked in such environments. |
