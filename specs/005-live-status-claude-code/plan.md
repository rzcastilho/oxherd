# Implementation Plan: Live Status for Claude Code Sessions

**Branch**: `feature/005-live-status-claude-code` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/005-live-status-claude-code/spec.md`

## Summary

Replace 003's "every live session is Working" with status detection from what each agent shows.
Every 500 ms the manager asks tmux which agents run (003 listing) and, in one more tmux call,
reads the visible screen of every live session. Each screen is cleaned of escape and control
sequences, hashed (an unchanged screen reuses its last verdict), and classified by the session's
tool adapter into Working, Waiting, Idle, or "undecidable". A verdict is displayed only after two
consecutive equal observations. Exited comes from liveness at once and is terminal. Nothing
returns to Starting, and an undecidable screen shows Working with a `?` (or keeps Starting while
launching). Rows gain distinct symbols, a time-in-status column, `slow start`, and a preview of
the selected session's last lines (from the question line for Waiting). Headers count all five
statuses and flag folded groups holding a Waiting session. The key `w` jumps to the next Waiting
session. Saved state moves to version 5 with each session's status start time.

Technical approach (details in [research.md](./research.md)):

- **Screen capture** (L-01, L-02): new `SessionGateway::screens(&[Handle])`. One chained tmux
  invocation runs `display-message '#{session_name} #{pane_height}'` + `capture-pane -p` per live
  handle. The output is height-framed, so agent text cannot forge it. A tick makes 2 host calls
  whatever the session count (verified on tmux 3.3a: exact `pane_height` rows; a failing command
  stops the chain).
- **Tool adapter** (L-05, L-06): `AgentTool::classify(&ScreenText) -> Option<Classification>`.
  Claude Code uses three cues in the bottom zone: an activity line, a numbered-option dialog with
  a `?` question line, and the empty ready input frame. Conflicting cues ⇒ undecidable.
  Antigravity ⇒ `None` (Working `?`).
- **Status tracker** (L-04, L-12): pure per-session state machine in a new `src/status/` module
  (hold of 2 observations, lifecycle filter, marker rules, sleep gap, time since first
  observation of the new status).
- **Sanitizer and width** (L-08, L-09): own escape/control stripper. Grapheme-safe truncation
  through ratatui's `Span::styled_graphemes`. No new crate (L-18).
- **UI** (L-10, L-11, L-14): new row layout and narrowing order, preview in free rows, header
  marker, `w` key and summary prefix, redraw every tick.
- **Saved state v5** (L-13): `status_since` per session; five status values; v3/v4 load with
  `null`; at most one write per tick, only on a displayed status change.
- **Samples** (L-07): authored `tests/samples/claude_code/*.screen|.raw` with version, expected
  verdict, confidence (and question), checked by `tests/detection_samples.rs`. Fake agents
  replay the same screens through real tmux (L-17).

Assumptions taken in this phase where the spec left the choice to the plan (each conservative,
with rejected alternatives under Complexity Tracking):

- The ready input frame is a readiness signal, not a competing cue (L-06).
- Dialogs require a `?` question line, so login and theme pickers stay Starting.
- The bottom-zone limits are 14, 8, and 4 rows.
- The preview uses only free rows (L-11).
- The time in status starts at the first observation of the new status.
- One narrowing order for every row replaces 004's W-20 orders.
- An unsupported tool string in saved state stays a damaged file (L-15).
- A failed capture's detail never includes tmux stdout.
- M-S-HOST-QUERY says "every half second".
- The five statuses are accepted for every file version ≥ 3.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: unchanged crates: `ratatui 0.30` (crossterm backend; `Span::width`, `Span::styled_graphemes`), `serde 1`, `serde_json 1`, `rustix 1`, and dev `tempfile 3`. Runtime: `tmux` (container 3.3a; `capture-pane -p`, `display-message -p`, `;` chaining) and `/bin/sh` for fake agents. No new crate (L-18)

**Storage**: Per-user state directory from 001. `state.json` format version 5 adds `sessions[].status_since` and five status values. Atomic writes with modes `0600`/`0700`, as before ([contracts/state-store.md](./contracts/state-store.md)). Screens, previews, and verdicts live only in memory

**Testing**: `cargo test --all-targets`. Unit tests cover:

- `src/status/`: tracker, sanitizer, preview, elapsed;
- `src/adapters/`: trait mapping, ScriptedTool;
- `src/session_host/`: screens argv and parsing with `ScriptedRunner`;
- `src/ui/`: `ScriptedHost` screens, `FakeTimer`, `FixedClock`, `MemorySink`, `TestBackend` snapshots.

New integration tests: `tests/detection_samples.rs` (recorded samples) and `tests/live_status.rs` (real throwaway tmux server plus fake agents replaying samples). Updated: `tests/state_store.rs`, `tests/architecture.rs`, `tests/budgets.rs`, `tests/common/mod.rs`, and snapshot expectations in `tests/sessions.rs`, `tests/workspaces.rs`, `tests/tui_e2e.rs` where rows now carry time and Starting

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner, Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**: status change visible ≤ 2 s (hold ≤ 1 s + one tick); key feedback ≤ 100 ms with 10 sessions changing; idle CPU < 2 % of one core with 10 idle sessions; 2 host calls per tick regardless of session count; interactive within 1 s with 10 sessions (003 budget kept)

**Constraints**:

- Status comes only from the visible screen and liveness: no tool config, no private APIs, no input sent (FR-007).
- No agent output on disk (FR-024).
- Retained memory is bounded per session: ≤ 8 preview lines of ≤ 1000 characters, plus one hash and one verdict.
- No `unsafe`; no `unwrap`/`expect`/`panic` in library code.
- Identical behavior on Linux and macOS; width does not depend on the platform.

**Scale/Scope**:

- One user; up to 10 live sessions (unchanged limit).
- Spec size: 6 user stories, 27 FRs, 10 SCs.
- New code: one module directory `src/status/` (about 5 files) and one file `src/session_host/screens.rs`.
- About 18 sample files, 2 new integration-test files, and about 12 changed source and test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0, with no constitution violation. The post-design re-check
(after research, data model, and contracts) also passed. Plan-level interpretations of the spec
are recorded under Complexity Tracking. Each gate states how the design satisfies it.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container. It needs cargo, tmux, `/bin/sh`, and temp dirs, all declared in `.autonomous.toml` or the base image.
- [x] Every acceptance criterion maps to an exit-code check. [quickstart.md](./quickstart.md) §2 maps FR-001…FR-027, every user story, and SC-001…SC-010 to named tests.
- [x] No real TTY, real agent tool, network, credentials, or GUI is needed. Claude Code is replaced by authored samples and fake `claude` scripts that replay them; `TestBackend` stands in for the terminal; the clocks are injected.
- [x] Toolchain and system dependencies are declared. Nothing new: tmux and procps are already in `.autonomous.toml`.
- [x] Ambiguities are settled by recorded assumptions. Every plan-level choice is an `L-xx` decision with its rejected alternative, summarized under Complexity Tracking.
- [x] Human-only work is kept out of tasks. Re-recording samples from a real Claude Code and visual review are listed under "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first. Sample expectations, argv, state JSON, row texts, and message texts come from the contracts, not from running code.
- [x] Time, polling, and processes are injected. The hold counts observations driven by the injected `PollTimer` (`FakeTimer`). Time in status and `slow start` use the injected `Clock` (`FixedClock`). The host is `ScriptedHost` and tmux argv runs through `ScriptedRunner`. Integration tests wait with `wait_until`, never with a fixed sleep, and assert no wall-clock bound; the one wall-clock check (the 2 s status budget) lives in `tests/budgets.rs` under the Technology Stack budget clause (Complexity Tracking).
- [x] The TUI is testable without a terminal. Rows, preview, headers, and summaries are `TestBackend` snapshots; keys are fed as `KeyEvent`s.
- [x] Status detection is checked against recorded samples. `tests/samples/claude_code/` holds authored screen captures with version, expected verdict, and confidence; `tests/detection_samples.rs` classifies every one of them (FR-014).
- [x] tmux and git tests run on private throwaway servers and temporary repositories. `tests/live_status.rs` uses 003's `TmuxTestServer` (dedicated socket per test, killed on drop) and `TempEnv`.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd. Unchanged; observing is read-only (`capture-pane`, `display-message`).
- [x] The private tmux namespace is kept and the user's sessions are untouched. Every new argv starts `tmux -L oxherd`, and targets are exact `=oxherd-<id>:` handles.
- [x] Only the session host gateway talks to tmux. `screens` lives in `src/session_host/screens.rs`, and the architecture test `tmux_is_named_only_under_session_host` stays.
- [x] State writes are atomic and damaged state is preserved. v5 uses the same `StateSink` and atomic write; v3/v4 files are not rewritten until a change. A relaunch rebuilds status from the screens, not from memory (FR-026).

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch. N/A to this feature: workspace creation is untouched (004); the row only displays the location.
- [x] Creation and deletion stay all-or-nothing. N/A: no workspace operation is added or changed.
- [x] Nothing is deleted outside own workspaces, and nothing merges, rebases, or pushes. N/A: the feature adds no file deletion and no git operation. The architecture tests for git and deletion sites stay.
- [x] Names that differ only by case are the same. N/A: no name or path handling is added.

### V. Self-Contained Tool Adapters

- [x] Each tool has one adapter behind one trait. `AgentTool` gains `classify`; Claude Code cues live only in `src/adapters/claude_code.rs`; Antigravity returns `None`; `ToolId::adapter` is the only mapping (FR-008).
- [x] A fake adapter is the default in tests. `App` classifies through the injected `Services.adapter: fn(ToolId) -> &'static dyn AgentTool`: production and integration `Services` set `ToolId::adapter`, and the UI test services (`src/ui/testing.rs`) set a lookup returning a `static` `ScriptedTool`, so every tracker and UI unit test runs the fake. The real `ClaudeCode` adapter is exercised only by the sample test, the tmux end-to-end test, and the budget test.
- [x] Unknown status resolves to Working. Undecidable gives Working `?` (Starting only while launching); conflicting cues are undecidable; a tool without detection gives Working `?` (FR-010, FR-012).
- [x] Status comes from observable output and liveness only, and tool config is untouched. Input is `capture-pane` text and the 003 listing. An architecture test forbids file, env, and `send-keys` use in detection code (FR-007).

### VI. Local, Private, and Minimal

- [x] No network and no telemetry. Unchanged; `no_network_code_in_src` stays.
- [x] No credentials, prompts, or agent output is stored or logged. Screens are dropped after each tick. Only status and `status_since` are saved, and no log is added. Capture-failure details exclude stdout. A sentinel test checks the state directory (FR-024, SC-009).
- [x] Saved state is owner-only. Modes are unchanged.
- [x] Quick prompt uses literal input. N/A: no quick prompt in this slice (007), and nothing is sent to sessions.
- [x] Scope is fenced and new crates are justified. No new crate (L-18). Bell (006), quick prompt (007), Antigravity detection, settings, and Exited output view stay out (spec Assumptions "Scope").

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain. Unchanged.
- [x] Linux and macOS, with platform differences in one module. tmux capture behaves the same on both; width comes from unicode-width via ratatui; no `cfg(target_os)` is added. The `/proc` CPU reading stays in the existing Linux-gated budget test.
- [x] No `unsafe`. `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, and errors are typed with three-part messages. `Screens::Failed` carries `HostFailure`; M-L-SCREENS states what happened, what was left unchanged, and what to do next; the parsers return `Failed`, never panic.
- [x] Single self-contained binary. Runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task. The existing `.github/workflows/ci.yml` matrix installs tmux through Homebrew; observing it is out of autonomous scope.
- [x] Tests leave no residue. tmux servers are killed by `TmuxTestServer` on drop, also on panic. Fake-agent screen files live in the test `TempEnv`. Samples are read-only fixtures.

## Project Structure

### Documentation (this feature)

```text
specs/005-live-status-claude-code/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: decisions L-01 … L-18 (capture framing verified on tmux 3.3a)
├── data-model.md           # Phase 1: statuses, Classification, ScreenText, Screens, Preview, tracker, v5
├── quickstart.md           # Phase 1: gates, requirement → test map, scripted end-to-end run
├── contracts/
│   ├── tool-adapter.md     # AgentTool::classify, Claude Code cues and verdict table, sample format/set
│   ├── session-host.md     # screens(): exact argv, framing, failures, fake host
│   ├── state-store.md      # state.json v5, load classification, writes, privacy check
│   └── main-screen.md      # rows, narrowing, preview, header marker, `w`, summaries, messages
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── lib.rs                  # CHANGED: declare `status`
├── adapters/
│   ├── mod.rs              # CHANGED: AgentTool::classify, Classification/Verdict/Confidence, ScriptedTool (test)
│   ├── claude_code.rs      # CHANGED: Claude Code cues and verdict table (L-06)
│   └── antigravity.rs      # CHANGED: classify → None
├── status/                 # NEW: transient status pipeline (no I/O)
│   ├── mod.rs              # Observation, Pending, Observed, step(), sleep gap, HOLD, retained_bytes
│   ├── screen.rs           # ScreenText (rows, hash, caps), is_blank_row
│   ├── sanitize.rs         # escape/control stripping (L-08)
│   ├── preview.rs          # tail / question previews
│   └── elapsed.rs          # format_elapsed, slow_start
├── session_host/
│   ├── mod.rs              # CHANGED: SessionGateway::screens, TmuxGateway impl
│   ├── screens.rs          # NEW: screens argv, frame parser, Screens
│   └── fake.rs             # CHANGED: script_screens, set_screen, HostCall::Screens
├── sessions/
│   ├── mod.rs              # CHANGED: five statuses, status_since, ToolId::adapter, with_displayed, ended_by/counts over all live
│   └── stop.rs             # CHANGED: SessionTiming.poll = 500 ms
├── session_counts.rs       # unchanged (five fields already)
├── store/mod.rs            # CHANGED: CURRENT_VERSION 5, status_since, v4 acceptance, status reason text
├── error.rs                # CHANGED: newer-version test text (supports 5)
├── launch.rs               # CHANGED: reconciliation sets status_since for ended sessions
└── ui/
    ├── mod.rs              # CHANGED: Services.adapter, observations map, observe tick (liveness + screens), one write per tick, NextWaiting, after_attach schedules a tick
    ├── keys.rs             # CHANGED: Action::NextWaiting `w`, BrowseRunning, summary prefix
    ├── render.rs           # CHANGED: symbols, flags, time column, narrowing order, grapheme truncation, preview, header marker
    └── testing.rs          # CHANGED: session() with status_since; services with ScriptedHost screens and ScriptedTool as Services.adapter

tests/
├── samples/claude_code/    # NEW: authored .screen/.raw samples (contracts/tool-adapter.md)
├── detection_samples.rs    # NEW: classify every sample; header fields; required set; raw sanitizing
├── live_status.rs          # NEW: real throwaway tmux + fake agents replaying samples (quickstart §3)
├── common/mod.rs           # CHANGED: fake_agent_with_screens, set_screen, v5 state helpers
├── state_store.rs          # CHANGED: v5 default, v4 not rewritten, version 6 newer, status reasons
├── architecture.rs         # CHANGED: detection reads no files/env; no send-keys; adapters named only in src/adapters + ToolId::adapter
├── budgets.rs              # CHANGED: 10 idle-screen sessions at 500 ms ticks for CPU; key feedback with changing screens; 2 s status-change budget
└── sessions.rs, workspaces.rs, tui_e2e.rs  # CHANGED: row expectations (Starting first, time column)
```

**Structure Decision**: Keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. That layout exists today: `src/`, `src/adapters/`,
`src/projects/`, `src/session_host/`, `src/sessions/`, `src/store/`, `src/ui/`, `src/workspace/`,
`tests/`, `tests/common/`. This feature adds three things:

- `src/status/`: the pure, I/O-free status pipeline (sanitize, screen, tracker, preview, elapsed);
- `src/session_host/screens.rs`: the capture half of the tmux gateway, inside the only module
  allowed to name tmux;
- `tests/samples/claude_code/`: the recorded samples.

Detection cues stay inside `src/adapters/claude_code.rs`. A separate crate was rejected: the code
shares the binary's lifetime and is a few thousand lines.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- Re-record the samples in `tests/samples/claude_code/` from a real, logged-in Claude Code. Cover
  each status, the permission, question, and choice dialogs, the login and trust screens, and a
  screen from a newer release. Then update `claude-code-version` and the cues in
  `src/adapters/claude_code.rs` if they differ.
- Confirm the macOS job in `.github/workflows/ci.yml` passes. That job uses Homebrew tmux, whose
  version differs from the container's 3.3a.
- Review in a real terminal whether the five glyphs read well and the `?` marker is subtle enough.
  Also check the preview with real Claude Code dialogs.
- Measure CPU on macOS. The automated CPU check reads `/proc`, which exists on Linux only.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives rejected (Governance; constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| The empty ready input frame is a readiness signal, not an Idle cue that can conflict with Activity (L-06) | Claude Code keeps its input frame visible while working. If the frame were an Idle cue, every working screen would have "cues for two statuses" and show Working `?`. This applies the spec's "Confidence" assumption to how the tool actually draws. | Strict "one cue set only", which makes Working always low-confidence |
| A dialog requires a question line ending in `?`; pickers ending in `:` are not dialogs (L-06) | US4-3 and US4-4 need the trust question to be Waiting and the login screen to stay Starting. A `?` question line separates them with visible text only. | Treating any numbered option list as Waiting would make the login picker a false Waiting, which the spec forbids. |
| Bottom-zone limits of 14, 8, and 4 rows (L-06) | Keeps old transcript dialogs and quoted text from triggering cues (sample `idle-transcript-old-dialog`). | Whole-screen matching gives false Waiting from scrolled transcript text. |
| The tick makes 2 host calls (listing + chained capture) (L-02) | A failing capture command aborts the chain (verified), so the capture targets only panes the same tick listed alive. The bound stays constant. | One combined call would lose liveness on every race; one call per session grows with the session count (FR-023). |
| A failed capture's notice detail is stderr only (session-host contract) | tmux prints earlier frames to stdout before failing (verified), so stdout can hold agent text. | Reusing 003's "stderr, else stdout" rule could show unsanitized agent output in a notice. |
| Time in status starts at the first observation of the new status, not at its display (data-model) | Matches US6-2 ("counts from the manager's first observation") and FR-003 within one interval. One rule serves live use and relaunch. | Starting at display time is up to 0.5 s late and needs a second relaunch rule. |
| The preview uses only free list rows; with none, no preview (L-11) | Literal FR-017: the preview shrinks before any row is hidden. At 80×24 with 10 sessions the preview still fits (SC-005, SC-006). | Pushing rows off screen contradicts FR-017. |
| One narrowing order (time, tool, location) for every row, replacing 004's W-20 two orders (L-10) | FR-020 states one order. It changes only the narrow-width snapshots of `project dir` rows from 004. | Keeping W-20 contradicts FR-020. |
| An unsupported tool string in saved state stays a damaged file (003 rule); spec FR-012 and the "Unknown tool id" edge case say the same. A tool without detection shows Working `?` through the tracker's no-detection path, tested in the tracker and through `App` with `ScriptedTool::WITHOUT_DETECTION` injected as `Services.adapter` (L-15). | The 003/004 load-classification contract is not reopened. No reachable state of this build has a session whose tool lacks an adapter, except through the trait, which the tracker handles. | A `ToolId::Unknown` variant would change 003 validation and the creation paths for an unreachable case. |
| The five status values are accepted in every file version ≥ 3 (state-store contract) | One validation rule; accepting more values from older files loses nothing. | Version-specific status sets add code for files no earlier build could write. |
| M-S-HOST-QUERY says "every half second" (main-screen contract) | The poll interval changes to 500 ms; the 003 text would be false. | Keeping "every second" leaves an inaccurate message. |
| Sample version field reads `2.0 (authored reproduction)` (L-07) | The spec requires each sample to name the reproduced version. The real glyphs cannot be confirmed in the container, so the field says the samples are authored. | Claiming an exact patch release cannot be verified, so the claim could be false. |
| The 2 s status-change bound (SC-001, FR-004) is asserted on wall-clock time only in `tests/budgets.rs::status_change_visible_within_two_seconds`; `tests/live_status.rs` awaits rows with `wait_until` and asserts no time bound | The constitution's Technology Stack clause makes "status change visible within 2 s" a budget that needs an automated check, while Principle II forbids wall-clock reliance in functional tests. The budget file is the existing home of such checks (003's interactive-within-1-second budget). The deterministic proof is `ui::tests::change_is_displayed_on_the_second_tick` with `FakeTimer`. | Asserting 2 s inside every end-to-end step spreads timing-sensitive checks across functional tests and makes them flaky under container load. |
| A sleep is detected by a wall-clock gap of more than 5 intervals between ticks, which clears pending holds (L-12) | `Instant` stops during suspend on Linux and macOS, so only the wall clock sees a sleep. Clearing holds is harmless under clock jumps. | Platform-specific suspend notifications need `cfg` code in a new module. |
