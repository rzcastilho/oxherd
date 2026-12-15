# Implementation Plan: View an Exited Session's Last Output

**Branch**: `feature/011-exited-session-output` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/011-exited-session-output/spec.md` (breakdown id 004,
`specs/autonomous/breakdown/002-resilience/004-exited-session-output.md`)

## Summary

Pressing Attach on an Exited session must show the agent's final output read-only. This works
when the host still holds the output. When the output is gone, the screen says "final output no
longer available" and offers Delete. The manager stores nothing, and the host holds the output
until Delete or host loss.

Most of the building blocks exist (research, "What already holds today"). A dead pane already
reads as `AgentState::Ended`, so it shows as Exited. Delete already runs `kill-session` on any
listed handle. The session limit counts records, not host entries. The attached loop already
ticks. This feature adds:

1. **The host keeps ended panes** (E-01): `remain-on-exit on` in `config::HOST_CONFIG`. This is
   one word. It covers every way a session becomes Exited: crash, normal exit, failed launch, and
   Stop.
2. **One read per Attach** (E-02 to E-07): `SessionGateway::final_output(&Handle) -> FinalOutput`.
   It is one tmux call, `display-message` header + `capture-pane -p -S -` (history included,
   because tmux scrolls a row into history when it marks a pane dead). The parse drops the
   `Pane is dead` line, sanitizes and clips the rows, trims trailing blank rows, and keeps the last
   500. Every failure is `Gone`. The code lives in a new `src/session_host/output.rs`.
3. **The view and the messages** (E-09 to E-15): `Mode::FinalOutput(OutputView)`, with content
   `Lines`, `Empty`, or `Gone`. In it, only the detach key (`Ctrl+]`, also reported as `Ctrl+5`)
   acts. On Gone, `X` opens the list's own Delete question and `Esc` goes back. The key summaries
   change and M-S-EXITED gets its new text.
4. **Live attach still ends by itself** (E-08): `SessionGateway::detach` (`detach-client -s
   =<handle>`) is called once from `wait_for_client` when a tick sees the attached session end.
   `after_attach` gets a `live_before` flag, so M-S-ENDED is still shown when the tick marked the
   session Exited before the client returned.
5. **Unrecorded held panes stay reachable** (E-16): dead panes with no record are discovered as
   Exited Unassigned rows, so they can be viewed and deleted.

No state format change, no new crate, no platform code (E-20).

Assumptions taken in this phase, where the spec left the choice to the plan (each is the
conservative option; rejected alternatives are in [research.md](./research.md) and under
Complexity Tracking):

- **Ctrl+C** still quits the manager from the view (A-E1). 003 FR-031 makes it quit "from every
  screen except while attached", and the view is not an attach. FR-002's "quit key" is read as
  `q`, which does nothing in the view.
- **A live pane under an Exited record** reads as `Gone` (A-E2). It is never shown as "final
  output".
- **Dead unrecorded panes** become Exited Unassigned rows (A-E3). This reads the clarification
  "follows the 008 Unassigned rule and is Exited too" as "is shown, as Exited". The 008 unit test
  `only_running_panes_are_discovered` changes accordingly.
- **M-S-EXITED** gets the FR-016 text at every remaining caller (Stop, the stop question's `y`,
  and `p`) (A-E4).
- **A failed `detach-client`** leaves the user in the client until they press the detach key
  (A-E5). Nothing is killed.
- **Bounds**: the last 500 rows, each up to 1000 characters (A-E6).
- **The detach key is not remappable yet** (FR-9.6 is a later feature). `keys::DETACH_LABEL` and
  `keys::is_detach` are the one place to change when remapping lands.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (E-20).

- Existing crates: `ratatui 0.30` (crossterm 0.29 backend, `TestBackend`), `serde 1`,
  `serde_json 1`, `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged. The new tmux usage is `remain-on-exit on`,
  `capture-pane -p -S -`, `display-message` with `#{pane_dead}` / `#{history_size}`, and
  `detach-client -s`. All of it was verified on tmux 3.3a in the container.

**Storage**: `state.json` is unchanged (same format version and fields). The final output lives
only in tmux's memory, and in `Mode::FinalOutput` while the view is open (FR-012).

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/session_host/output.rs` (new): argv, frame parsing table (contracts/session-host.md §2
    examples), dead-pane line, trailing blanks, the last-500 bound, sanitizing, and every `Gone`
    case. Also `detach` argv and answer table.
  - `src/session_host/config.rs`: `remain-on-exit` is `on`, and the chain shape tests still hold.
  - `src/session_host/fake.rs`: `final_output` and `detach` queues and recorded calls.
  - `src/sessions/unassigned.rs`: a dead unrecorded pane is an Exited row. The 008 test changes.
  - `src/ui/keys.rs`: `is_detach` for `Ctrl+]` and `Ctrl+5` (press only), and the four summaries.
  - `src/ui/mod.rs`, new `mod final_output` in the tests: Enter on Exited rows (record and
    Unassigned), every key in every content, Delete from Gone, detach while attached,
    `live_before`, Stop/`p` texts, days passing, no writes. These use `ScriptedHost`,
    `ScriptedClient`, `FakeTimer`, and the recording workspace fake.
  - `src/ui/render.rs`: snapshots of the view (short, long, narrow) and of both messages (wide,
    narrow, with a notice).
- Integration tests: **new** `tests/exited_output.rs` (quickstart §3 scenarios A to D, real tmux on
  a throwaway socket). `tests/tui_e2e.rs::agent_ending_while_attached_returns_with_notice` is kept
  and extended. A new SC-001 budget goes into `tests/budgets.rs`.
- Updated tests: every assertion of the old M-S-EXITED text (`src/ui/mod.rs`: the Attach cases now
  open the view; the Stop and `p` cases get the new text). The `after_attach` /
  `after_attach_unassigned` call sites get `live_before`. Any integration assertion that a session
  of an ended agent leaves `list-sessions` (for example `tests/state_recovery.rs`, if a create or
  attach ran on that server first) changes to "listed with `pane_dead = 1`" or "removed after
  Delete".

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Output visible within 500 ms of Enter** (SC-001): one tmux process on the local socket, then
  one draw. Measured by `tests/budgets.rs::final_output_view_opens_within_500_ms` with 300 output
  rows.
- **Back to the list within 500 ms** (SC-004): a mode change with no host call. It is timed in
  the same budget and asserted host-call-free in a unit test.
- **Live attach returns after the agent ends**: within one `poll` (500 ms) plus one `attach_check`
  (50 ms) of the end, inside the 2 s status-change budget.
- **Key feedback within 100 ms; idle CPU under 2%**: unchanged. The view adds no timer, and dead
  panes are never captured by the status poll.
- **Memory flat**: the view holds at most 500 × 1000 characters, only while open. The host holds
  each ended pane's grid until Delete. This is bounded by tmux's `history-limit` per pane and is
  released by Delete (FR-018).

**Constraints**:

- **One module talks to tmux** (constitution III): the new calls live in `src/session_host/`.
- **No agent text outside the view** (FR-012, constitution VI): `FinalOutput::Gone` has no
  payload, there is no notice with output, and there is no saved field.
- **No input to an ended session** (FR-002, FR-009): the view's key handler has no path to
  `send_text`, `attach`, `create`, or `remove`. Only `X` on Gone reaches the existing Delete entry
  points.
- **Control sequences never reach the terminal** (FR-014): capture without `-e`, then
  `status::sanitize::sanitize` on every row.
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new
  `cfg(target_os)`.

**Scale/Scope**:

- One user, up to 10 live sessions, and any number of Exited ones (each held by the host until
  Delete).
- Spec size: 4 user stories, 20 FRs, 7 SCs, 13 clarifications.
- New code (estimates): `src/session_host/output.rs` (about 120 lines plus tests), two trait
  methods and fake support (about 60 lines), about 150 lines in `src/ui/mod.rs` (mode, key
  handler, Enter routing, detach in `wait_for_client`, `live_before`, notice text), about 80 lines
  in `src/ui/render.rs`, about 30 lines in `src/ui/keys.rs`, about 10 lines in
  `src/sessions/unassigned.rs`, and `tests/exited_output.rs`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations
are recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: cargo, tmux 3.3a, and git are already
  declared in `.autonomous.toml` or the base image. Every check in the quickstart runs headless.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-020, SC-001 to SC-007, and the user-story scenarios to named tests.
- [x] No real TTY, agent tool, network, credentials, or GUI: `TestBackend`, `ScriptedHost`,
  `ScriptedClient`, fake tool scripts, and a throwaway tmux socket replace them. The login error is
  a fake script's printed line.
- [x] Toolchain and system dependencies are declared; nothing new is needed.
- [x] Ambiguities are settled by recorded assumptions (Summary; research A-E1 to A-E6; Complexity
  Tracking).
- [x] Human-only work is kept out of tasks: listed under "Out of autonomous scope" below.

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first: today Enter on an Exited row pushes
  M-S-EXITED, `HOST_CONFIG` has `remain-on-exit off`, there is no `final_output`, and dead
  unrecorded panes are not discovered. Every new test fails before the change. The exact texts come
  from the contracts, not from running code.
- [x] Time, polling, and processes are injected: `FakeTimer` drives "days pass" and the attached
  loop. Host answers are scripted. Integration tests wait with the existing `wait_until` polling
  helpers, never with a fixed sleep as the assertion.
- [x] The TUI is testable without a terminal: view and message snapshots on `TestBackend`; keys,
  pastes, and resizes fed as events.
- [x] Status detection against recorded samples: N/A. No classification rule changes. A dead pane
  was already `Ended` through liveness, and dead panes are never captured for status.
- [x] tmux and git tests use private throwaway servers and temp repos: `tests/exited_output.rs`
  uses the existing host guard (dedicated socket, `kill-server` on drop) and `tempfile`
  repositories.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged. Ended sessions now also stay in tmux, so
  their output survives a manager exit and restart (FR-018, quickstart scenario B).
- [x] Private namespace, user's tmux untouched: `remain-on-exit` is set on the private `-L` server
  only, through the existing chain. `detach-client -s =<handle>` targets one oxherd session
  exactly.
- [x] Only the session host gateway talks to tmux: `final_output` and `detach` are
  `SessionGateway` methods in `src/session_host/`. `tests/architecture.rs` keeps guarding this.
- [x] Atomic state writes, damaged state preserved, sessions rediscovered: no new write. The view
  writes nothing, and rediscovery now also finds held dead panes (E-16).

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: N/A. Session creation is unchanged.
- [x] Creation and deletion stay all-or-nothing: Delete from the message is the existing
  `request_delete` flow, unchanged.
- [x] Never delete outside own workspaces; never merge, rebase, or push: the view calls no
  `WorkspaceGateway` method (FR-013, recording-fake test). Untouched-workspace removal is unchanged
  and leaves the host entry.
- [x] Names that differ only by case are the same: N/A. No path comparison is added.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A. No adapter changes; the view is tool-agnostic.
- [x] A fake adapter is the default in tests: unchanged (`ScriptedTool`).
- [x] Unknown status resolves to Working: unchanged. A dead pane is `Ended` only by the liveness
  rule, which already existed. A failed listing is still `Unknown`.
- [x] Status from observable output and liveness only: unchanged. The final output is read only
  for display, never classified.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry: nothing added.
- [x] No credentials, prompt history, or agent output stored or logged: the output is held only in
  `Mode::FinalOutput` while open. `Gone` and `HostFailure` carry no agent text, and nothing is
  saved (FR-012; SC-007 tests). There is no log file.
- [x] Saved state owner-only: unchanged; no new saved field.
- [x] Quick prompt uses literal input: unchanged. Quick prompt is still refused on Exited rows
  (FR-010).
- [x] Scope fenced, new crates justified: no new crate. Scrollback search, export, and automatic
  cleanup stay out (A-8, FR-011).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS, platform differences in one module: no `cfg(target_os)` added. The tmux
  commands are the same on both platforms, and macOS CI runs the integration tests.
- [x] No `unsafe`: `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, typed errors, three-part messages: every host failure is a
  value (`FinalOutput::Gone`, `HostFailure`). The gone message says what happened, that nothing
  changed (no action taken), and what to do next (X or Ctrl+]).
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task: the existing `.github/workflows/ci.yml` matrix.
- [x] Tests leave no residue: held dead panes live inside each test's throwaway server, which the
  host guard kills on drop. The `pgrep` residue check in quickstart §1 is unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/011-exited-session-output/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: what already holds; decisions E-01 … E-20; assumptions A-E1 … A-E6
├── data-model.md           # Phase 1: FinalOutput, gateway methods, OutputView/Mode, SummaryState, notices, Unassigned rule
├── quickstart.md           # Phase 1: gates, requirement → test map, scenarios A–D, live attach
├── contracts/
│   ├── session-host.md     # remain-on-exit, final_output argv/parse/examples, detach, "never" list
│   └── main-screen.md      # Enter routing, view/message layout and texts, keys, summaries, notices
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no `contracts/state-store.md`: `state.json` does not change.

### Source Code (repository root)

```text
src/
├── session_host/
│   ├── mod.rs              # CHANGED: `mod output`; SessionGateway::final_output / detach; TmuxGateway impls
│   ├── output.rs           # NEW: FinalOutput, FINAL_OUTPUT_ROWS, argv, interpret/parse (dead-pane line,
│   │                       #      sanitize, trim, last-500), detach argv/answer; unit tests
│   ├── config.rs           # CHANGED: remain-on-exit on; hint_text uses keys::DETACH_LABEL
│   └── fake.rs             # CHANGED: final_output / detach queues, HostCall::FinalOutput / Detach
├── sessions/
│   └── unassigned.rs       # CHANGED: dead unrecorded panes discovered as Exited rows
└── ui/
    ├── keys.rs             # CHANGED: DETACH_LABEL, is_detach; SummaryState::FinalOutput / OutputGone;
    │                       #          BrowseExited / BrowseUnassignedExited offer Enter Attach
    ├── mod.rs              # CHANGED: OutputTarget, OutputView, OutputContent, Mode::FinalOutput;
    │                       #          request_attach / request_unassigned open it for Exited rows;
    │                       #          handle_key arm for the view; Notice::session_exited text;
    │                       #          wait_for_client detach; after_attach(_unassigned) live_before;
    │                       #          tests `mod final_output`
    └── render.rs           # CHANGED: view and message drawing; summary state mapping; snapshots

tests/
├── exited_output.rs        # NEW: real tmux, quickstart scenarios A–D
├── tui_e2e.rs              # CHANGED: agent_ending_while_attached_… also opens the view afterwards
├── budgets.rs              # CHANGED: final_output_view_opens_within_500_ms (SC-001, SC-004)
├── common/mod.rs           # CHANGED: fake tool body "print a line, exit N"; helpers only if missing
└── state_recovery.rs       # CHANGED only if an assertion relied on ended sessions leaving the host
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today:
`src/session_host/`, `src/sessions/`, `src/ui/`, `tests/`, and `tests/common/`. The tmux-facing
read goes into a new file in `src/session_host/`, next to `screens.rs`, whose framing pattern it
reuses, because constitution III allows tmux calls only there. The mode, keys, and drawing stay in
`src/ui/`, where every other screen lives. The real-tmux scenarios get their own integration file,
because they need fake tools that exit, restarts, and a killed server. No new crate or directory
is created.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Real Claude Code login error**: on a machine with Claude Code logged out, start a session,
  press Enter on the Exited row, and confirm that the real error text is readable. The container
  has no real agent tool; a fake script prints the same kind of text.
- **Terminal variety for the detach key**: confirm that `Ctrl+]` leaves the view in a few real
  terminals (macOS Terminal, iTerm2, kitty, GNOME Terminal). Both crossterm encodings are
  unit-tested, but real terminals are not available in the container.
- **macOS CI**: confirm that the macOS job in `.github/workflows/ci.yml` passes with Homebrew tmux,
  including the dead-pane line rule (E-04).

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Global `remain-on-exit on` (E-01) | FR-018 needs the host to hold every ended pane until Delete or host loss, whatever the cause of the end. | `remain-on-exit failed` misses normal exits and Stop. A per-session option races a tool that dies at launch. Manager-side capture violates FR-012 and does not survive a restart. |
| Capture with history (`-S -`) (E-02) | tmux 3.3a scrolls the top row into history when it marks a pane dead (verified), so the visible screen can lose the error. | Visible-screen capture (the existing `screens`) loses a one-line error at the top of the pane. |
| Strip the `Pane is dead` last row instead of setting `remain-on-exit-format ""` (E-04) | FR-020. The format option exists only from tmux 3.3, and an unknown option stops the whole config chain. | Setting the option would break session creation on older tmux. |
| `SessionGateway::detach` called from `wait_for_client` (E-08) | FR-019: with held panes, the client no longer exits by itself. | A `pane-died` hook does not expand formats on 3.3a (verified) and cannot be tested without real tmux. |
| `live_before` flag on `after_attach` (E-08) | The tick now marks the attached session Exited before the client returns, and the existing early return would hide M-S-ENDED. | Suppressing ticks while attached would break the bell for other sessions (006). |
| Ctrl+C still quits in the view (A-E1) | 003 FR-031: "Ctrl+C quits from every screen except while attached". | Swallowing Ctrl+C contradicts an existing requirement. FR-002's "quit key" is `q`, which is swallowed. |
| Dead unrecorded panes shown as Exited Unassigned rows (E-16, A-E3) | The clarification says they "follow the 008 Unassigned rule and are Exited too". Otherwise held panes would be invisible and undeletable. | Keeping the 008 "running only" discovery would hide them. Removing them automatically violates FR-011. |
| Live pane under an Exited record reads as `Gone` (A-E2) | Spec: Exited is terminal, and "final output" is what the agent drew before it ended. | Showing a running screen would mislabel live output as final. |
| Read in the key handler, not through `Effect` (E-09) | The view is drawn by the manager; no terminal handover is needed (FR-013). | An `Effect` round-trip adds a loop step for no benefit. |
| `keys::is_detach` free function instead of `Action::Detach` (E-10) | The detach key must match both crossterm encodings of Ctrl+] and must not become a browse action. | `Action::Detach` in `KeyBindings` would put the key into browse dispatch and summaries. |
| Last 500 rows × 1000 characters (A-E6) | Bounded memory while the view is open (FR-012). The view never shows more rows than the terminal has. | Unbounded capture grows with `history-limit`. `ScreenText::from_rows` keeps the first rows, which is the wrong end. |
