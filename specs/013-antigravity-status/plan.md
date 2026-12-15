# Implementation Plan: Live Status for Antigravity Sessions

**Branch**: `feature/013-antigravity-status` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/013-antigravity-status/spec.md` (breakdown
`specs/autonomous/breakdown/003-antigravity/002-antigravity-status.md`, id 002)

## Summary

Antigravity sessions get the same live status as Claude Code: Working, Waiting, and Idle, with
the bell, the jump key, the preview, and delivery at Idle. There is also a tested fallback
("reduced mode") for the case where Antigravity's Waiting cue proves unreliable. All
tool-specific knowledge stays in `src/adapters/antigravity.rs`.

The technical approach ([research.md](./research.md)) has these parts:

1. **Mode in the adapter** (R-01, FR-006):
   - `Antigravity` becomes `struct Antigravity { mode: StatusMode }` with
     `StatusMode::{Full, Reduced}`;
   - `const SHIPPED_MODE = Full` and `const SHIPPED = Antigravity::new(SHIPPED_MODE)` are
     registered in `SUPPORTED_TOOLS` and `ToolId::adapter`;
   - reduced mode is the feature 012 adapter, byte for byte in behavior.
2. **Full-mode cues** (R-02, FR-001 to FR-005, FR-013):
   - Input: the 012 `> ` input row in the last 8 non-blank rows.
   - Activity: a braille spinner line, or `esc to interrupt`.
   - Live dialog: a numbered choice with one `❯` pointer, with no input row below it.
   - The answer combines the cues into Working, Waiting(question), or Idle, and anything else is
     `undecidable()`.
   - `is_selection_dialog` is a confident Waiting, as in Claude Code.
3. **Leaving Starting through readiness** (R-03, FR-020):
   - A pure `status::observe(status, caps, classification, ready) -> Observed` replaces the inline
     mapping in `App::observe`.
   - For a readiness adapter while Starting: not ready gives `NotReady`; ready and detected gives
     the detected status; otherwise `Ready`.
   - The result is identical to today for `readiness: false`.
4. **Row note** (R-04, FR-008):
   - `Flags.reduced` comes from `status::reduced_status(adapter)`, which is
     `!capabilities().idle`, at render time.
   - A Working row then shows ` reduced status` in place of ` ?`.
   - The flag is part of the head, so narrowing never drops it.
5. **Verification assets** (R-05, R-06, FR-015):
   - 8 new authored samples, and header fields `expect`, `confidence`, and `question` on all 18;
   - both modes in `tests/antigravity_samples.rs` and `tests/adapter_contract.rs`;
   - manager rig replays in `src/ui/mod.rs`;
   - one real-tmux Waiting scenario and one 2 s budget check.

The feature adds no crate, no setting, no key, no saved-state field, and no contract change. The
state format stays at version 8. Claude Code detection is untouched.

These assumptions were taken in planning. Each is the conservative option, and the rejected
alternatives are in research.md:

- **A-P1** (R-07): A Quick prompt to a Starting full-mode session on a numbered login or trust
  screen shows the existing selection warning. This is the same as Claude Code on its trust
  screen, and the prompt is still held.
- **A-P2** (R-02): Every Antigravity Waiting shape (permission, question, choice) is authored as
  a numbered choice with a `❯` pointer, and a live dialog replaces the input row.
  - *Rejected*: wording-based cues, which are fragile and unverifiable.
- **A-P3** (R-04): The row note is computed in `render_rows` through `status::reduced_status`.
  This keeps the existing architecture guard on `capabilities(` callers unchanged.
  - *Rejected*: calling `capabilities()` in `render.rs`.
- **A-P4** (R-06): Reduced mode end to end is verified in the manager rig with the scripted host,
  not with real tmux, because no host behavior differs by mode.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (constitution VI).

- Existing crates: `ratatui 0.30` (crossterm, `TestBackend`), `serde 1`, `serde_json 1`, and
  `rustix 1`. The dev dependency `tempfile 3` is also unchanged.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux command.

**Storage**: `state.json` stays at format version 8, unchanged. No field is added. The status of
an Antigravity session is saved with the existing `SessionStatus` values (FR-017).

**Testing**: `cargo test --all-targets`. The full map is in [quickstart.md](./quickstart.md) §2.

Unit tests:

- `src/adapters/antigravity.rs`:
  - mode identity: `registered_instance_is_full_mode`, `reduced_mode_is_the_012_adapter`, and
    `identity_and_ready_cue_equal_in_both_modes`;
  - full-mode cue tables: activity, live dialog, the question row, old dialog below the input,
    typed input, plain-text question, mixed, and unknown;
  - selection if and only if Waiting.
- `src/status/mod.rs`:
  - `observe_*` tables P1 to P6 ([contracts/status-pipeline.md](./contracts/status-pipeline.md));
  - the `reduced_status` table.
- `src/ui/mod.rs`:
  - `full_antigravity_*` replays with the real `Antigravity::SHIPPED` (Working, Waiting, and Idle;
    bell; jump; preview; Idle delivery; login and trust stay Starting; ready Idle leaves Starting
    for Idle; ready unknown gives Working ` ?`; the Quick prompt warning on Waiting);
  - `reduced_antigravity_*` replays with `Antigravity::new(StatusMode::Reduced)` (never Waiting or
    Idle, 0 bells, jump skips, Working delivery).
- `src/ui/render.rs`: the reduced note snapshots
  ([contracts/main-screen.md](./contracts/main-screen.md) §3).

Integration tests:

- `tests/antigravity_samples.rs`: header fields `expect`, `confidence`, and `question`; full and
  reduced assertions; the required set of 18.
- `tests/adapter_contract.rs`: Antigravity in both modes.
- `tests/architecture.rs`: one new guard, `status_mode_named_only_in_adapters`.
- `tests/live_status.rs`: `antigravity_waiting_rings_and_w_jumps` (real tmux, fake script).
- `tests/budgets.rs`: `antigravity_waiting_within_2_s`.
- `tests/antigravity_sessions.rs`: `relaunch_shows_waiting_without_bell`. The existing held
  prompt test now delivers at Idle.

**Changed checks**: only the checks the clarifications allow (SC-010).

- `src/ui/mod.rs::antigravity_never_waits_idles_or_rings` becomes
  `reduced_antigravity_never_waits_idles_or_rings`, and it uses the reduced instance. A full-mode
  counterpart is added.
- `src/adapters/antigravity.rs` tests `capabilities_are_readiness_without_idle` and
  `it_has_no_detection_and_no_selection_dialog` move to the reduced instance. A full-mode
  capability test is added.
- `src/adapters/mod.rs::antigravity_has_no_detection` moves to the reduced instance. Bare
  `Antigravity` value references become `Antigravity::SHIPPED`; this is a mechanical rename.
- `tests/antigravity_samples.rs` replaces its "never classified" and "no selection" assertions
  with the per-mode assertions.
- `tests/antigravity_sessions.rs` lines 91, 138, 229, and 237: `"Working ?"` becomes the
  full-mode status that the fake script's ready screen shows, which is Idle.
- `tests/adapter_contract.rs::antigravity_keeps_the_contract` gains a reduced case.
- Every Claude Code check and sample stays unchanged.
- `tests/architecture.rs::capabilities_read_only_by_observe_and_delivery` stays unchanged.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner).
There is no platform-specific code in this feature.

**Project Type**: Single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- **Status change visible within 2 s** (FR-003, SC-001, SC-002): a change needs `HOLD` (2)
  observations at the 500 ms poll, which is about 1 s. This is measured by
  `tests/budgets.rs::antigravity_waiting_within_2_s` and `::antigravity_status_change_within_2_s`.
- **Idle CPU under 2%, memory flat, key feedback within 100 ms**: unchanged.
  - Classification runs only on a screen hash change.
  - It scans at most the bottom 14 non-blank rows.
  - It keeps no state.

**Constraints**:

- Every Antigravity cue and the mode constant live in `src/adapters/antigravity.rs`
  (constitution V, FR-009, US5).
- No rule outside the adapter names Antigravity. `adapters_named_only_where_allowed` stays
  unchanged.
- Unknown or mixed screens resolve to Working, never Waiting (constitution V, FR-005).
- No agent output in state or logs (constitution VI, FR-017).
- No `unsafe`, and no `unwrap`/`expect`/`panic` in library code. `Antigravity::SHIPPED` and the
  registry stay `const`.

**Scale/Scope**: up to 10 sessions (`Services.limit`) across both tools. The change spans 2
adapter-side files, 3 core files, and about 8 test files. There are 18 authored samples.

## Constitution Check

*GATE: checked before Phase 0 research and re-checked after Phase 1 design. Result: PASS on both
passes, with no violations.*

### I. Autonomous-Executable Work

- [x] Every check runs in the container without a person. Fake `antigravity` scripts and authored
  samples replace the real tool. The research "Out of autonomous scope" list holds the only human
  work: comparing the cues with the real tool.
- [x] Every FR and SC maps to an automated check whose result is an exit code (quickstart §2).
- [x] There is no real TTY, real authenticated tool, network, credential, or GUI in tests.
- [x] No new toolchain or system dependency, so `.autonomous.toml` is unchanged.
- [x] The open question Q-7 is settled by recorded assumptions (A-1 in the spec; A-P1 to A-P4
  here). Both outcomes ship, so nothing blocks a task.
- [x] Human-only work (checking the cues against the real tool) is listed under "Out of autonomous
  scope" below, not as a task.

### II. Test-First, Deterministic Verification

- [x] Each behavior has a test that fails before the change. Examples: the full-mode samples
  expect Waiting and Idle, while the adapter returns `None` today. The note snapshot expects
  ` reduced status`.
- [x] There is no wall-clock or sleep logic. The rig ticks are injected (`FakeTimer`), and the
  budgets use the existing trigger-file pattern with deadlines.
- [x] The row note is verified with the `TestBackend` and `session_line` snapshots. Keys are fed
  directly.
- [x] Antigravity detection is verified against `tests/samples/antigravity/` (18 samples).
- [x] Real-tmux tests use the existing throwaway socket and `TempEnv` from `tests/common`.

### III. Sessions Outlive the Manager

- [x] N/A for new behavior: no change to the session host, tmux usage, or state writing. Relaunch
  refresh from the current screen is existing behavior. It gets a test for an Antigravity Waiting
  that began while the manager was closed.

### IV. Isolated and Safe Workspaces

- [x] N/A: this feature does not touch workspaces, git, or file deletion.

### V. Self-Contained Tool Adapters

- [x] All Antigravity cues and the mode live in one adapter file behind the unchanged `AgentTool`
  trait (FR-016).
- [x] The fake adapter (`FakeDetection`) stays the default in tests. The shared contract suite
  covers the fakes, Claude Code, and both Antigravity modes.
- [x] Unknown and mixed screens give `undecidable()`, which the pipeline shows as Working ` ?`.
  Starting stays Starting until ready (FR-005, FR-020).
- [x] Status comes only from the sanitized screen and liveness. There is no private API, and the
  tool's configuration is not read or written.
- [x] Two rules outside the adapter change: `status::observe` and `status::reduced_status`. Both
  read declared capabilities only, never tool identity.

### VI. Local, Private, and Minimal

- [x] No network, telemetry, or credentials. No agent output reaches state or logs (FR-017,
  SC-012).
- [x] Quick prompt and delivery still use literal tmux input in `session_host/send.rs`, unchanged.
- [x] No new crate. Scope is the spec only: no setting, key, or mode file (FR-019).

### VII. Portable, Disciplined Rust

- [x] The toolchain stays pinned in `mise.toml`. The edition stays pinned in `Cargo.toml`.
- [x] No `cfg(target_os)` and no platform code. The behavior is the same on Linux and macOS (CI
  matrix).
- [x] No `unsafe`.
- [x] No `unwrap`/`expect` in library code. The cue functions use `Option` and iterators.
- [x] The deliverable stays a single binary.

### Quality gates

- [x] `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-targets`, and `cargo build --release` are the done criteria (quickstart §1).
- [x] Tests leave no residue. New real-tmux tests reuse `HostGuard` and `TempEnv`, which clean up
  on drop.

**Post-design re-check (after Phase 1)**: PASS.

- The design adds no contract item.
- It keeps both architecture guards unchanged and adds one guard.
- It keeps the state format.
- It confines every cue to the adapter.

No row is needed in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/013-antigravity-status/
├── plan.md              # This file
├── research.md          # Phase 0: decisions R-01..R-09, out-of-scope note
├── data-model.md        # Phase 1: StatusMode, adapter answers, Observed mapping, row flags, sample header
├── quickstart.md        # Phase 1: gates, requirement→check map, scenarios A–E
├── contracts/
│   ├── tool-adapter.md      # Antigravity modes, full-mode cues, samples, shared suite
│   ├── status-pipeline.md   # status::observe, displayed outcomes, delivery/Quick prompt
│   └── main-screen.md       # ` reduced status` row note
├── checklists/          # (from specify/clarify)
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── adapters/
│   ├── antigravity.rs   # StatusMode, SHIPPED_MODE, Antigravity { mode }, full-mode cues + unit tests
│   └── mod.rs           # SUPPORTED_TOOLS → &Antigravity::SHIPPED; test references updated
├── sessions/
│   └── mod.rs           # ToolId::adapter → &Antigravity::SHIPPED
├── status/
│   └── mod.rs           # pub fn observe(..) (FR-020), pub fn reduced_status(..) (FR-008) + tables
└── ui/
    ├── mod.rs           # App::observe calls status::observe; full_/reduced_antigravity_* rig tests
    └── render.rs        # Flags.reduced, flag precedence, render_rows gets the adapter lookup

tests/
├── samples/antigravity/ # 10 existing samples get expect/confidence/question; 8 new samples
├── antigravity_samples.rs
├── adapter_contract.rs
├── architecture.rs      # + status_mode_named_only_in_adapters
├── antigravity_sessions.rs
├── live_status.rs
└── budgets.rs
```

**Structure Decision**: This is the existing single-crate layout (`src/` library plus binary, and
`tests/` integration tests). The feature adds no module or directory. It changes these existing
files:

- `src/adapters/antigravity.rs`, `src/adapters/mod.rs`, and `src/sessions/mod.rs`;
- `src/status/mod.rs`, `src/ui/mod.rs`, and `src/ui/render.rs`;
- the listed files under `tests/`, and new sample files under the existing
  `tests/samples/antigravity/`.

`src/adapters/claude_code.rs` and `tests/samples/claude_code/` are not touched.

## Out of autonomous scope

- An operator compares the authored full-mode cues with screens of the real Antigravity CLI:
  - the braille spinner, `esc to interrupt`, the numbered `❯` choice, and the `>` input row;
  - the operator adjusts the cues and samples in the adapter, or sets `SHIPPED_MODE` to
    `StatusMode::Reduced` if the Waiting cue is unreliable (spec A-1, A-3, A-9).
- This needs a real, logged-in tool and a person, so it is not a task.

## Complexity Tracking

No constitution violations. Two design choices are recorded here because they touch code
outside the adapter, and the simpler alternatives were rejected:

| Choice | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| `status::observe` replaces the inline `Observed` mapping in `App::observe` (FR-020) | A classifying adapter with readiness must stay Starting on not-ready screens, such as a numbered login choice. | Keeping the inline mapping: it consults readiness only when `classify` is `None`, so a login screen held as Waiting would leave Starting. Making the adapter answer `undecidable` while not ready: it breaks the per-screen purity of the samples. |
| `render_rows` receives the adapter lookup, and `status::reduced_status` reads `idle` (FR-008) | The note must be correct before the first observation after a relaunch, and it must read declared capabilities only. | A `reduced` bit in `Observation`: it is absent before the first observation. Calling `capabilities()` in `render.rs`: it breaks the existing architecture guard. |
