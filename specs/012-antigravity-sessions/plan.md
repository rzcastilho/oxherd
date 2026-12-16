# Implementation Plan: Run Antigravity Sessions

**Branch**: `feature/012-antigravity-sessions` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/012-antigravity-sessions/spec.md` (breakdown
`specs/autonomous/breakdown/003-antigravity/001-antigravity-sessions.md`, id 001)

## Summary

Antigravity becomes the second tool that a session can run, next to Claude Code, in the same list.
The form offers it when its executable is installed. It is launched exactly like Claude Code,
with the found executable, no arguments, the workspace as its directory, and the manager's
environment. Every existing session behavior applies to it unchanged.

Most of the plumbing exists already. The `Antigravity` adapter struct, `SUPPORTED_TOOLS`, launch
detection and notices, a tool field that cycles with Left/Right, and a `CreateRequest` that never
carries arguments are all in place (research, "What already holds today"). This feature adds:

1. **The tool joins the session tools** (AG-10, AG-11):
   - `ToolId::Antigravity` (`"antigravity"` / `Antigravity`);
   - `SESSION_TOOLS = SUPPORTED_TOOLS`.
2. **Readiness and declared capabilities in the adapter contract** (AG-01 to AG-03):
   - `AgentTool::is_ready(&ScreenText) -> bool` and
     `AgentTool::capabilities() -> Capabilities { readiness, idle }`;
   - Claude Code is `{ readiness: false, idle: true }`, and its behavior is unchanged;
   - Antigravity is `{ readiness: true, idle: false }`, with one positive ready cue: a `> ` input
     prompt row in the last 8 non-blank rows (AG-07).
3. **Starting through readiness** (AG-04, AG-05):
   - `Observed::Ready` and `Observed::NotReady`;
   - a Starting session leaves for Working `?` only after `HOLD` (2) ready observations in a row;
   - once out of Starting, it shows Working `?` at once, until liveness says Exited.
4. **Capability-based delivery** (AG-06): a held prompt is due at `status::delivery_status(caps)`,
   that is Idle for adapters that recognize Idle and Working otherwise. The 007 order (save, send,
   restore) is unchanged.
5. **Saved-state format 8** (AG-12): `antigravity` becomes a valid tool id in version-8 files
   only. Older files load as before and are not rewritten until the first change.
6. **Messages from the tool list** (AG-13): M-S-NO-TOOL names `claude, antigravity` and
   "Claude Code or Antigravity". M-S-START-TOOL names the chosen tool.
7. **Verification assets**:
   - `tests/samples/antigravity/` (10 authored screens) with `tests/antigravity_samples.rs`;
   - one shared contract suite, `tests/adapter_contract.rs`;
   - real-tmux scenarios in `tests/antigravity_sessions.rs`.

No new crate, no platform code, no session-host change, no `unsafe`.

Assumptions taken in planning (each is the conservative option; the rejected alternatives are in
[research.md](./research.md) and under Complexity Tracking):

- **A-AG1, the ready cue**: the real Antigravity screens are unverified. The cue is the
  `> ` prompt row, fixed against authored samples. Checking it on the real tool is operator work
  (see "Out of autonomous scope").
- **A-AG2**: Claude Code declares no readiness, so its status path is byte-for-byte unchanged.
- **A-AG3**: a readiness tool displayed in any live status other than Starting shows Working `?`
  at once.
- **A-AG4**: `antigravity` in a version 1 to 7 file stays damaged.
- **A-AG5**: the test-only fake with neither capability delivers at Working.
- **A-AG6**: the form still opens with focus on the name.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (AG-16).

- Existing crates: `ratatui 0.30` (crossterm backend, `TestBackend`), `serde 1`, `serde_json 1`,
  `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux command.

**Storage**: `state.json` format version 7 → **8**. The only change is that `"antigravity"` is a
valid `sessions[i].tool` in version-8 files ([contracts/state-store.md](./contracts/state-store.md)).

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/adapters/antigravity.rs`: the ready-cue table, `classify == None`, no selection, and
    capabilities.
  - `src/adapters/mod.rs`: session tools, the `FakeDetection` builders, and `display_names`.
  - `src/status/mod.rs`: the `Ready`/`NotReady` transition table and `delivery_status`.
  - `src/sessions/mod.rs`: `ToolId` round trip.
  - `src/store/mod.rs`: version 8, and tool ids gated by version.
  - `src/ui/mod.rs`: tool field combinations, messages, delivery D1 to D9, never Waiting, Idle,
    or bell, and the Quick prompt.
  - `src/ui/render.rs`: Antigravity row snapshots.
- New integration tests:
  - `tests/adapter_contract.rs`: the shared suite (SC-008).
  - `tests/antigravity_samples.rs`: the recorded samples (FR-020).
  - `tests/antigravity_sessions.rs`: real tmux on a throwaway socket, fake `antigravity` scripts;
    scenarios A and C, launch arguments and environment, SC-007.
- Extended: `tests/state_store.rs` (version-8 cases), `tests/budgets.rs` (SC-002, FR-016, SC-006),
  `tests/sessions.rs` (four install combinations), `tests/architecture.rs` (one new rule:
  capabilities and readiness are read only by the observer and delivery).
- **Changed checks** (SC-009: only rules that this feature changes):
  - `adapters::tests::session_tools_are_claude_code_only` becomes
    `session_tools_are_claude_code_then_antigravity`;
  - `sessions::tests` assertion `ToolId::parse("antigravity") == None`;
  - `NO_TOOL_TEXT` in `src/ui/mod.rs` tests;
  - the written-version assertions (`version: 7` → 8) in `src/store/mod.rs` tests;
  - the newer-version cases (`{"version":8}` → 9, `supported: 7` → 8) in `tests/state_store.rs`
    and `src/launch.rs` tests;
  - `adapters::tests::antigravity_has_no_detection`, which is kept and extended with readiness.

  The 005/007 test `no_detection_tool_is_working_marked_from_first_tick` stays unchanged: it uses
  the fake with neither capability, which keeps that rule.

  **Allowed harness edits** (not changed checks): parameterizing an existing test or rig by tool
  (US2 parity work in `src/ui/mod.rs`, `tests/workspaces.rs`, `tests/exited_output.rs`,
  `tests/quick_prompt.rs`, `tests/sessions.rs`) and adapting an existing UI test rig to two
  session tools. Such an edit may change setup, rig signatures, and loops, and may add Antigravity
  cases. It must keep every Claude Code case with its original expected values. An edit that
  changes a Claude Code expected value is a changed check, and it is allowed only if it is in the
  six above.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Status change visible within 2 s** (FR-016, SC-006): readiness needs 2 observations at the
  500 ms poll (about 1 s). Exited is shown at once from liveness. Measured by
  `tests/budgets.rs::antigravity_status_change_within_2_s`.
- **Row visible within 1 s of confirm** (SC-002): the same create path as Claude Code. Measured by
  `tests/budgets.rs::antigravity_row_within_1_s_of_confirm`.
- **Key feedback within 100 ms, idle CPU under 2%, memory flat**: unchanged. `is_ready` scans at
  most 8 rows of a screen that is already captured, only when its hash changes, and keeps one
  `bool` per session.

**Constraints**:

- **One adapter per tool** (constitution V, FR-008): every Antigravity cue lives in
  `src/adapters/antigravity.rs`. The status and prompt code read only `capabilities()` and
  `is_ready()`. `tests/architecture.rs::adapters_named_only_where_allowed` stays unchanged and
  green.
- **No credentials, environment values, or output stored** (FR-005, constitution VI): no new
  saved field. `CreateRequest` passes only environment names to the host, unchanged.
- **Literal input** for delivery and Quick prompt: unchanged (`session_host/send.rs`).
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new
  `cfg(target_os)`.

**Scale/Scope**:

- One user, up to 10 live sessions in total across both tools.
- Spec size: 5 user stories, 21 FRs, 9 SCs, 11 clarifications.
- New code (estimates):
  - about 60 lines in `src/adapters/antigravity.rs` plus tests;
  - about 50 lines in `src/adapters/mod.rs` (trait, `Capabilities`, fake builders);
  - about 40 lines in `src/status/mod.rs`;
  - about 30 lines in `src/ui/mod.rs` (observe mapping, `due_prompts`, message builders);
  - about 15 lines in `src/sessions/mod.rs`;
  - about 15 lines in `src/store/mod.rs`;
  - 10 sample files and three new integration test files.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations are
recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: cargo, tmux, git, and procps are already
  declared in `.autonomous.toml`. Fake `antigravity` and `claude` scripts replace the real tools.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-021 and SC-001 to SC-009 to named tests.
- [x] No real TTY, agent tool, network, credentials, or GUI: `TestBackend`, `ScriptedHost`,
  `FakeDetection`, authored samples, fake scripts, and a throwaway tmux socket replace them.
- [x] Toolchain and system dependencies are declared; nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions (A-AG1 to A-AG6 in the Summary and research,
  Complexity Tracking).
- [x] Human-only work is kept out of tasks: listed under "Out of autonomous scope" below (checking
  the real ready cue).

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first:
  - today `ToolId::parse("antigravity")` is `None`;
  - `SESSION_TOOLS` has one tool;
  - Antigravity goes from Starting to Working `?` at the first tick;
  - `due_prompts` requires Idle;
  - version 8 is `Newer`.

  Every new test fails before the change.
- [x] Time, polling, and processes are injected: `FakeTimer` and scripted screens drive the hold.
  Integration tests poll with the existing `wait_until` helpers, and the fake waits on a trigger
  file, never on a sleep, to become ready.
- [x] The TUI is testable without a terminal: row snapshots on `TestBackend`; form keys fed as
  events.
- [x] Status detection is verified against recorded samples: `tests/samples/antigravity/`
  (blank, login, first-run, trust, loading, three ready variants, unknown shape, permission-like)
  with `tests/antigravity_samples.rs`. The Claude Code samples are unchanged.
- [x] tmux and git tests use private throwaway servers and temp repositories:
  `tests/antigravity_sessions.rs` uses the existing host guard (dedicated socket, `kill-server` on
  drop) and `tempfile` repositories.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: Antigravity is launched through the same
  `SessionGateway::create`. Scenario A restarts the manager mid-session.
- [x] Private namespace, user's tmux untouched: no new tmux usage.
- [x] Only the session host gateway talks to tmux: no change in `src/session_host/`. Liveness stays
  there (AG-15). `tests/architecture.rs` keeps guarding this.
- [x] Atomic state writes, damaged state preserved, sessions rediscovered: the version-8 writes go
  through the existing `write_atomic`. Damaged and newer files keep their existing handling.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: unchanged and tool-agnostic. Scenario B runs
  the isolated-workspace scenarios with Antigravity.
- [x] Creation and deletion stay all-or-nothing: same `create`/`rollback` path. A missing executable
  at confirm creates nothing (FR-018 test).
- [x] Never delete outside own workspaces; never merge, rebase, or push: no workspace code changes.
- [x] Names that differ only by case are the same: unchanged, and now checked across tools (US2-7,
  edge case "Names").

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: readiness and capabilities are added to `AgentTool`.
  Every Antigravity cue is in `src/adapters/antigravity.rs`, and the status and prompt code never
  branch on the tool.
- [x] A fake adapter is the default in tests: `FakeDetection` gains `ready_on` and
  `with_capabilities`, and the UI rigs keep using it.
- [x] Unknown status resolves to Working: an Antigravity screen after Starting is always Working
  `?`, never Waiting (FR-012). During Starting, an unknown screen keeps Starting, which is the
  conservative lifecycle state, never Waiting.
- [x] Status from observable output and liveness only: `is_ready` reads the sanitized visible
  screen; no private interface and no configuration access (`detection_reads_only_screens`).

### VI. Local, Private, and Minimal

- [x] No network, no telemetry: nothing added.
- [x] No credentials, prompt history, or agent output stored or logged: no new saved field.
  SC-007 is asserted with a marker variable and the fake's output text.
- [x] Saved state owner-only: unchanged writer and permissions.
- [x] Quick prompt uses literal input: unchanged `send_text`, and delivery goes through the same
  path.
- [x] Scope fenced, new crates justified: no new crate. No third tool and no Antigravity
  Working/Waiting/Idle detection (slice 002).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS, platform differences in one module: no `cfg(target_os)` added. The feature
  is platform-neutral, and macOS CI runs the integration tests.
- [x] No `unsafe`: `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, typed errors, three-part messages: the new texts say what
  happened ("no supported agent tool is installed" or "was not found on PATH"), what was left
  unchanged ("Nothing was created"), and what to do next ("Install …, then press …").
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands and the residue check in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task: the existing `.github/workflows/` matrix.
- [x] Tests leave no residue: fake scripts and trigger files live in each test's `tempfile`
  directory, and tmux servers are killed by the host guard on drop.

## Project Structure

### Documentation (this feature)

```text
specs/012-antigravity-sessions/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: what already holds; decisions AG-01 … AG-16; assumptions A-AG1 … A-AG6
├── data-model.md           # Phase 1: ToolId, tool lists, Capabilities, Observed/Observation, delivery rule, format 8, form
├── quickstart.md           # Phase 1: gates, requirement → test map, scenarios A–D
├── contracts/
│   ├── tool-adapter.md     # trait additions, shared suite rules C1–C8, Antigravity ready cue, samples
│   ├── delivery.md         # capability-based delivery condition, guarantees D1–D10
│   ├── state-store.md      # format version 8, tool ids gated by version
│   └── main-screen.md      # tool field, M-S-NO-TOOL / M-S-START-TOOL texts, Antigravity rows, Quick prompt
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no `contracts/session-host.md`: the session host does not change (AG-14, AG-15).

### Source Code (repository root)

```text
src/
├── adapters/
│   ├── mod.rs              # CHANGED: Capabilities; AgentTool::capabilities / is_ready; SESSION_TOOLS = SUPPORTED_TOOLS;
│   │                       #          ToolLookup::display_names; FakeDetection ready list, ready_on, with_capabilities
│   ├── antigravity.rs      # CHANGED: capabilities, is_ready (ready cue, READY_ROWS), unit tests
│   └── claude_code.rs      # CHANGED: capabilities { readiness: false, idle: true }, is_ready → false
├── sessions/
│   └── mod.rs              # CHANGED: ToolId::Antigravity (as_str, parse, display_name, adapter)
├── status/
│   └── mod.rs              # CHANGED: Observed::Ready / NotReady; target/step rules; Observation.ready; delivery_status
├── store/
│   └── mod.rs              # CHANGED: CURRENT_VERSION = 8; tool id validation gated by file version
└── ui/
    ├── mod.rs              # CHANGED: observe maps readiness; due_prompts uses delivery_status;
    │                       #          Notice::no_tool(commands, names); start_tool_lines(name, command, display name); tests
    ├── render.rs           # CHANGED: snapshot tests with Antigravity rows (no drawing change expected)
    └── testing.rs          # CHANGED: readiness fake adapter and services helper for UI tests

tests/
├── adapter_contract.rs     # NEW: shared contract suite over the fakes, Claude Code, Antigravity (SC-008)
├── antigravity_samples.rs  # NEW: tests/samples/antigravity/ against the real adapter (FR-020)
├── antigravity_sessions.rs # NEW: real tmux; scenarios A and C; launch args/env; SC-007; FR-017/FR-019
├── samples/
│   └── antigravity/        # NEW: 10 authored .screen files (contracts/tool-adapter.md §4)
├── common/mod.rs           # CHANGED: helper for a scripted fake `antigravity` (startup → trigger → ready box, stdin log)
├── architecture.rs         # CHANGED: one new rule (capabilities/is_ready read only in status and ui/mod.rs)
├── budgets.rs              # CHANGED: SC-002 and FR-016/SC-006 budgets for Antigravity
├── sessions.rs             # CHANGED: four install combinations in the form
└── state_store.rs          # CHANGED: version-8 cases; newer-version fixture 8 → 9
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every existing directory named above exists today:
`src/adapters/`, `src/sessions/`, `src/status/`, `src/store/`, `src/ui/`, `tests/`,
`tests/common/`, and `tests/samples/`. The only new directory is `tests/samples/antigravity/`,
a sibling of the existing `tests/samples/claude_code/`. Readiness lives in `src/adapters/`,
because constitution V puts every tool cue in one adapter. The transition rule lives in
`src/status/`, next to the hold logic it reuses. `src/ui/mod.rs` only wires the adapter's answers
into the tracker and the delivery rule. Nothing goes into `src/session_host/`, because launch and
liveness are already tool-agnostic.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Real Antigravity ready cue**: on a machine with Antigravity installed and logged in, start a
  session and check that the row leaves Starting when the tool shows its input box. If it does
  not, capture the screen (`tmux -L oxherd capture-pane -p`), add it as a sample, and adjust
  `src/adapters/antigravity.rs`. This is spec A-3 and A-10, macro-spec A-5 and Q-7.
- **Real Antigravity launch**: confirm that the executable name `antigravity` and a launch with no
  arguments start the interactive agent, and not some other mode of the product, on Linux and
  macOS.
- **macOS CI**: confirm that the macOS job passes with the new integration tests.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Two new trait methods (`capabilities`, `is_ready`) (AG-01, AG-02) | FR-009 and FR-014: readiness and the delivery condition must come from the adapter's declaration, never from the tool's identity. | Branching on `ToolId::Antigravity` in `ui/mod.rs` violates FR-008 and fails `adapters_named_only_where_allowed`. Inferring capabilities from `classify` of a blank screen is not a declaration. |
| `Observed::Ready` / `NotReady` in the shared tracker (AG-04) | The spec requires the same `HOLD` rule for readiness, and an at-once Working `?` after Starting. | A separate readiness state machine duplicates the hold logic. Reusing `NoDetection` skips the hold. |
| Ready cue = `> ` prompt row in the last 8 non-blank rows (AG-07, A-AG1) | The real screens are unverified, and only one positive cue may count. | A banner or placeholder text is also shown while loading, or breaks when the user types. A negative "not login" rule would count unknown screens as ready. |
| Claude Code declares no readiness (AG-03, A-AG2) | The spec says the Claude Code status path is unchanged (SC-009). | Reusing its ready frame adds a second way out of Starting and changes existing checks. |
| Delivery at "displayed Working" for tools without Idle (AG-06) | FR-014: delivery must happen exactly once after readiness, including the retry after a failed send and after a relaunch with `working`. | Delivering on the Starting→Working transition only would never retry a restored prompt. Delivering at the first `Ready` observation ignores the hold. |
| Tool ids gated by file version (AG-12, A-AG4) | "Files of version 1 to 7 load as before", and the existing damaged-tool test stays valid (SC-009). | Accepting `antigravity` in every version weakens old validation for no case that can happen. |
| Messages built from `SESSION_TOOLS` (AG-13) | The architecture test forbids tool names in `src/ui/mod.rs`. | Hard-coded sentences would name Antigravity outside the adapters. |
| Readiness-only fake delivers at Working (A-AG5) | It is the uniform capability rule, and only test fakes have neither capability. | A "never deliver" special case adds a tool-shape branch the spec does not ask for. |
| Form focus stays on the name (A-AG6) | It is the existing form behavior, and the spec calls the tool field "first" by position. | Moving the focus would change existing form checks for no requirement. |
