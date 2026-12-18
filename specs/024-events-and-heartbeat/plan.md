# Implementation Plan: Events and Heartbeat — The Main Session Learns What Happens to the Others

**Branch**: `feature/024-events-and-heartbeat` | **Date**: 2026-12-18 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/024-events-and-heartbeat/spec.md`

## Summary

The manager tells the main session of 023 (`oxherd-main`) what happens to the project sessions,
without anyone asking. When a project session goes from Working to Waiting, Idle or Exited, the
manager queues one line `[EVENT] <project>/<session>: working -> <status>`. On a fixed interval
(`heartbeat_minutes`, 15 by default) it builds a `[HEARTBEAT]` report: sessions started, sessions
ended, and sessions still Waiting with whole minutes. Lines wait in a bounded in-memory queue
(100 lines) and are delivered as one literal paste-and-submit only when Main is Idle and the
developer is not attached to it. Main can ask for the developer: when its last reply line starts
with `NEED:` (Claude Code only), the Main row shows Waiting and the bell rings under the
existing rules.

Technical approach (details in [research.md](./research.md)):

- **Model (EH-01)**: a new pure module `src/main_feed.rs` holds `MainFeed` (queue, heartbeat
  ledger, delivery gate, heartbeat deadline, waiting map) and the text builders. `App` gains
  `feed: MainFeed` and `main_attached: bool`. Nothing of it is saved (C-7).
- **Events (EH-02, EH-03)**: produced from the displayed changes that `apply_tick` already passes
  to `record_status_changes`. A change counts only when `from == Working`, `to` is Waiting, Idle
  or Exited, it is not a launch baseline, and the session is not *silenced*. Silenced means a Stop
  or Delete is in progress: a snapshot of `stopping ∪ pending_delete` taken at the top of
  `poll_host` (before `advance_stops` removes the finished stop), plus the ids that `begin_stop`
  marks exited. Lines of one poll are sorted by list row order.
- **Queue and delivery (EH-04 to EH-08)**: `VecDeque` of `Event(text)` or one `Heartbeat` marker,
  capped at 100, oldest dropped. After `apply_tick`, one delivery check per poll: Main displayed
  `Idle`, `!main_attached`, pane `Alive`, gate open. The message is built (heartbeat text rebuilt
  from current state), joined with `\n`, and sent with the existing
  `SessionGateway::send_text` (tmux `load-buffer` plus bracketed `paste-buffer` plus `Enter`). The
  gate then stays closed until Main is seen non-Idle and Idle again, or 60 s of the injected
  timer pass (C-24). A failed send keeps the lines for the next poll, with no notice and no log
  entry.
- **Attached (EH-06)**: `perform_main` sets `main_attached` around `wait_for_client` and now also
  feeds the bell's attached quiet rule for Main.
- **Heartbeat (EH-09 to EH-12)**: deadline on wall seconds (`Clock`), so a suspend that passes
  several intervals yields one heartbeat (C-15). The ledger records `started` in `start_agent`
  and `ended` on any displayed change to Exited and in `finish_delete`. The waiting map counts
  from the first observation of Waiting in this run (launch for sessions found Waiting).
- **Cue (EH-13 to EH-15)**: a new adapter method `AgentTool::last_reply_line` (default `None`).
  Claude Code reads the last non-blank row above its prompt frame. Antigravity keeps `None`
  (C-11). In `observe_main`, an `Idle` verdict with a `NEED:` last line is turned into `Waiting`
  before `status::step`. `ring_bell` gains a Main candidate; `BellState` attached tracking is
  generalized from `SessionId` to `Ringer { Session(SessionId), Main }`. `qualifies` and the
  rest of the bell rules are unchanged.
- **Settings and state (EH-16, EH-17)**: `Settings.main_events` (true) and
  `Settings.heartbeat_minutes: HeartbeatMinutes` (15, 0 to 1440). Settings items 10 and 11 apply
  at once through `MainFeed::settings_changed`. The saved format goes from v15 to v16; older files
  get the defaults with `or_insert`, and an invalid saved `heartbeat_minutes` loads 15 instead of
  marking the file damaged.
- **Texts (EH-18, EH-19)**: `INSTRUCTIONS` in `src/main_session.rs` gains two sections (message
  formats and the `NEED:` rule). `MAIN_NOTE` in the help overlay gains one sentence.
- No new crate, no socket, no `cfg(target_os)`, no activity entry (FR-020, FR-021).

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1** One submit format for both tools: bracketed paste of the joined lines, then `Enter`,
  through the existing `send_text`. Rejected: one `Enter` per line, which submits partial
  messages and breaks C-5.
- **P-A2** A failed `send_text` keeps the lines and retries at the next poll, silently. Rejected:
  a notice per failure (one every poll while tmux fails) or dropping the lines.
- **P-A3** The heartbeat deadline uses wall seconds. Rejected: the monotonic `PollTimer`, which
  stops during suspend on Linux and macOS, so a long sleep would delay the heartbeat by the whole
  sleep instead of yielding one at wake (C-15).
- **P-A4** Heartbeat wording: header `[HEARTBEAT] last <N> min`, then `- started: <p>/<s>`,
  `- ended: <p>/<s>`, `- waiting: <p>/<s> for <M> min`, sections in that order, items in session
  creation order. Rejected: clock times of day (they need a time zone and add no value to the
  agent).
- **P-A5** A message longer than `PROMPT_LIMIT` (50 000 chars) cuts heartbeat item lines from
  the end and adds `- and <K> more`. Event lines alone cannot exceed it (100 × at most 295 name
  chars plus fixed text). Rejected: refusing to send, which would block the queue forever.
- **P-A6** An invalid `heartbeat_minutes` in a saved file loads 15 and keeps the rest of the
  file (C-12). Rejected: the `session_limit` rule (whole file damaged), which C-12 contradicts.
- **P-A7** The two new settings bump the format to v16, as every earlier new setting did (v14,
  v15). Rejected: adding optional keys to v15, which would let a v15 binary rewrite a file and
  silently drop the settings.
- **P-A8** The cue is read only from the visible screen rows that `screens` already captures.
  A reply line scrolled off the screen gives no cue. Rejected: a scrollback capture (a second
  tmux call per poll, and agent output read beyond what status needs).
- **P-A9** Heartbeat items are listed by `SessionId` (creation order); removed sessions keep the
  name they had. Rejected: list row order, which removed sessions no longer have.
- **P-A10** The Main row rings only on the cue: `ring_bell` adds a Main candidate only for a
  displayed Main change to Waiting, with `qualifies(from, to) && to == Waiting` (so Working →
  Waiting). A plain Working → Idle of Main adds no candidate and rings nothing, as today (US4-3,
  C-19). An Idle → Waiting cue change without Working in between shows Waiting and does not ring.
  Rejected: widening `qualifies`, which would change bell rules for every row (C-19); using
  `qualifies` as is for Main, which would ring after every reply and every delivered event.

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only: `ratatui` 0.30 (crossterm), `serde` 1, `serde_json` 1,
`rustix` 1; dev dependencies `tempfile`, `sha2`. No new crate (`tests/architecture.rs`
`dependencies_are_exactly_the_planned_set`).

**Storage**:
- Saved state `~/.oxherd/state/state.json`, format v16: `settings.main_events` and
  `settings.heartbeat_minutes` ([contracts/settings-and-state.md](./contracts/settings-and-state.md)).
- The queue, heartbeat ledger, gate and waiting map live in memory only (C-7).
- The main folder of 023: only the text of `CLAUDE.md` / `AGENTS.md` changes.

**Testing**: `cargo test --all-targets`.
- Pure table tests in `src/main_feed.rs` (event filter, queue cap, gate, heartbeat text, cue,
  settings transitions).
- `src/ui/main_feed_tests.rs`: `App` with `ScriptedHost` (`host.sent()`), scripted adapter with a
  reply line, injected `Clock` and `PollTimer`, `MemorySink`, `MemoryLog`.
- Recorded Claude Code samples for the cue in `tests/samples/claude_code/` with a new header
  key `last-reply:` checked by `tests/detection_samples.rs`.
- End to end `tests/main_feed.rs` on a private `HostGuard` tmux server with a fake `claude`
  that draws an idle frame and records its input.
- `tests/budgets.rs`, `tests/state_store.rs`, `tests/settings.rs`, `tests/main_session.rs` updated.

**Target Platform**: Linux and macOS terminals; macOS verified by the CI matrix.

**Project Type**: single Rust crate: library `oxherd` and binary `oxherd` (TUI and CLI).

**Performance Goals**: unchanged budgets: interactive within 1 s with ten sessions plus Main, key
feedback within 100 ms, status change visible within 2 s, idle CPU under 2%. The feature adds
O(sessions) work per poll, no tmux call except at most one `send_text` per poll, and no new timer
wake-up (the heartbeat is checked in the existing poll).

**Constraints**:
- No `unwrap`, `expect` or `panic` in library code.
- Tool names stay in `src/adapters/`; `oxherd-main` stays in `src/session_host/mod.rs`
  (`Handle::main()` is used).
- No `std::fs` in `src/adapters/` or `src/status/`.
- Lines hold names, statuses and minutes only; nothing about events is logged or saved.
- Nothing is typed into Main unless it is Idle and not attached through the manager.

**Scale/Scope**: one manager, one main session, up to the session limit of project sessions;
queue at most 100 lines; at most one waiting heartbeat.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- [x] **I. Autonomous-executable**: every acceptance scenario and success criterion maps to an
  automated test ([quickstart.md](./quickstart.md) §4). Real-tool checks are listed under *Out of
  autonomous scope*.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A10 above, each with the
  rejected alternative; the spec's two open questions are settled in C-11 and C-12/C-20.
- [x] **I. Toolchain declared**: no new system tool; tmux, git and mise are already in
  `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: `MainFeed` is pure; wall time (`Clock`), monotonic time
  (`PollTimer`), host and adapters are injected. The 60 s gate and the heartbeat interval run on
  fake clocks; no sleeps.
- [x] **II. Terminal UI testable without a terminal**: the Waiting Main row, settings items 10
  and 11 and the help note are checked on the in-memory backend with line snapshots.
- [x] **II. Status detection on recorded samples**: the `NEED:` cue for Claude Code is verified
  on four new recorded samples in `tests/samples/claude_code/` (C-18).
- [x] **II. tmux/git tests isolated**: `tests/main_feed.rs` uses a private `HostGuard` server
  and a temporary `HOME`, removed on drop. No git use.
- [x] **III. Sessions outlive the manager**: the feature runs only inside the manager and sends
  input through tmux; closing the manager only loses queued lines (C-7), never a session.
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: delivery uses the
  existing `SessionGateway::send_text` on `-L oxherd`; no new tmux command.
- [x] **III. Atomic state; unreadable state handled**: v16 is written through the existing atomic
  sink; an invalid new setting loads its default (P-A6), other damage keeps the existing rule.
- [x] **IV. Each session its own worktree**: N/A — the feature creates no session and no
  workspace; it only reads statuses and sends text to the existing main session.
- [x] **IV. All-or-nothing creation**: N/A — nothing is created; a failed delivery changes
  nothing and keeps the lines (P-A2).
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: the feature deletes no
  file and runs no git command.
- [x] **IV. Case-insensitive names**: N/A — no name is resolved or compared; names are copied
  into lines as displayed.
- [x] **V. Self-contained adapters; fake adapter default in tests**: the reply-line reading is a
  new pure adapter method `last_reply_line`; Claude Code implements it, Antigravity keeps the
  default `None`, the fake adapter scripts it.
- [x] **V. Unknown status resolves to Working**: the cue only turns a confident `Idle` verdict
  into `Waiting`; Undecidable and unknown output keep resolving to Working (FR-015).
- [x] **V. No private tool APIs; no tool configuration change**: the cue reads visible terminal
  output only; delivery is ordinary terminal input; no tool file is touched beyond the 023 main
  folder text.
- [x] **VI. No network, no telemetry**: no listener, no socket, nothing leaves the machine.
- [x] **VI. No credentials, prompt history or agent output stored; logs bounded**: lines hold
  names, statuses and minutes; the queue is memory only; the cue line is read and discarded; no
  activity entry (C-16, C-17).
- [x] **VI. Quick prompt verbatim**: messages use the same literal `load-buffer` /
  `paste-buffer` path, so shell-special names reach the agent unchanged (FR-007).
- [x] **VI. State readable only by the owner**: the state file stays `0600`; no new file.
- [x] **VI. Scope fence / YAGNI**: deviation recorded in Complexity Tracking row 1 (spec A-2). No
  chat bridge, no per-status settings, no Antigravity cue, no new control command, no new crate.
- [x] **VII. Portable Rust**: std only; no `cfg(target_os)`; no `unsafe`.
- [x] **VII. No panics on expected failures; user-facing errors**: send failure is a typed
  `HostFailure` kept silent by design (P-A2); the settings refusal message says what failed,
  what stays, and what to do ([contracts/settings-and-state.md](./contracts/settings-and-state.md) §2).
- [x] **VII. Single binary**: instruction and message texts are compiled in.
- [x] **Performance budgets**: no extra tmux call per poll except one optional `send_text`; a new
  `tests/budgets.rs` case covers ten sessions plus Main with ten changes in one poll.
- [x] **Quality gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D
  warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1).

**Post-design re-check (after Phase 1)**: all gates still pass. The design keeps the scope-fence
reading of 023 (row 1) and adds two structural costs, each justified below (rows 2 and 3).

## Project Structure

### Documentation (this feature)

```text
specs/024-events-and-heartbeat/
├── plan.md              # This file
├── research.md          # Phase 0: decisions EH-01 … EH-22
├── data-model.md        # Phase 1: MainFeed, queue, ledger, gate, cue, settings, state machine
├── quickstart.md        # Phase 1: gates, focused runs, e2e scenarios, scenario → test map
├── contracts/
│   ├── messages.md            # event line, heartbeat text, message layout, instruction-text delta
│   ├── delivery.md            # gate table, attached rule, 60 s rule, failure handling
│   ├── escalation-cue.md      # last reply line per tool, samples, Main row and bell
│   └── settings-and-state.md  # settings items 10/11, refusal message, state v16 rules
├── checklists/requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── lib.rs                   # CHANGED: pub mod main_feed
├── main_feed.rs             # NEW: MainFeed, FeedQueue/Queued, HeartbeatLedger, DeliveryGate, event_line, heartbeat_text, message_text, has_need_cue
├── main_session.rs          # CHANGED: INSTRUCTIONS gains "Messages from the manager" and "Asking for the developer" (+ test copy)
├── settings.rs              # CHANGED: main_events, HeartbeatMinutes (parse 0..=1440), defaults
├── adapters/
│   ├── mod.rs               # CHANGED: AgentTool::last_reply_line (default None); FakeDetection scripted reply line
│   ├── claude_code.rs       # CHANGED: last_reply_line from the rows above the prompt frame
│   └── antigravity.rs       # UNCHANGED behaviour (default None, C-11)
├── status/
│   └── bell.rs              # CHANGED: Ringer { Session, Main } in Candidate / Attached
├── store/
│   └── mod.rs               # CHANGED: CURRENT_VERSION 16, StoredSettings.main_events/heartbeat_minutes, insert_event_defaults, heartbeat normalisation
└── ui/
    ├── mod.rs               # CHANGED: App.feed, App.main_attached; silenced snapshot in poll_host; events in record_status_changes; ledger hooks in start_agent/finish_delete; cue in observe_main; Main bell candidate; deliver_to_main; perform_main attached + bell; settings change hook
    ├── main_feed_tests.rs   # NEW: App-level scenarios of US1–US6
    ├── settings_screen.rs   # CHANGED: items MainEvents (10) and Heartbeat (11), entry + refusal message
    ├── help_screen.rs       # CHANGED: MAIN_NOTE sentence about the NEED: cue
    └── testing.rs           # CHANGED: helpers for Main Idle with a reply line, wall clock stepping

tests/
├── main_feed.rs             # NEW: end-to-end delivery on a private tmux host (verbatim bytes, attach hold)
├── detection_samples.rs     # CHANGED: `last-reply:` header key checked against ClaudeCode::last_reply_line
├── samples/claude_code/     # NEW: idle-need-cue, idle-need-not-last, idle-need-indented, idle-need-with-summary (.screen)
├── common/mod.rs            # CHANGED: state_json_v16 / as_v16
├── state_store.rs           # CHANGED: v16 default text, v15 migration, invalid heartbeat → 15, version 17 newer
├── settings.rs              # CHANGED: eleven items, heartbeat entry refusal
├── main_session.rs          # CHANGED: instruction text holds both formats and the NEED: rule
├── budgets.rs               # CHANGED: ten sessions + Main, ten changes in one poll
└── tui_e2e.rs               # CHANGED: version 16 in file checks
```

**Structure Decision**: a single crate with the existing layout. Every directory above already
exists: `src/`, `src/adapters/`, `src/status/`, `src/store/`, `src/ui/`, `tests/`,
`tests/common/`, `tests/samples/claude_code/`. Placement follows the architecture rules:
- Pure feed logic and texts: a new top-level `src/main_feed.rs`, like `src/main_session.rs`.
- Per-tool reading of the reply line: `src/adapters/` (Constitution V; tool names stay there).
- Bell rule data: `src/status/bell.rs`.
- Setting value type: `src/settings.rs`; saved format: `src/store/mod.rs`.
- In-memory wiring and UI: `src/ui/`, where `App` lives. `src/session_host/` is not changed:
  delivery reuses `send_text` and `Handle::main()`.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Constitution VI scope fence: the product spec lists "Agent-to-agent orchestration" as out of scope (spec A-2) | The reversal is approved in `specs/autonomous/main-session.md`; this feature is its second delivery step after 023. | Leaving events out leaves the main session blind (US1). The product-spec text is amended outside this run (see *Out of autonomous scope*). |
| A new method on the shared `AgentTool` trait (`last_reply_line`) that every adapter sees | Reading a reply line is per-tool screen knowledge; Constitution V puts that in the adapter, and the cue must not name tools in shared code. | Parsing Claude Code rows in `src/ui/` breaks the adapter boundary and the architecture test on tool names. A default `None` keeps Antigravity and the fakes unchanged. |
| The heartbeat deadline uses wall seconds while other deadlines use the monotonic `PollTimer` | C-15 needs one heartbeat after a suspend that spans intervals; monotonic time stops during suspend (P-A3). | Using `PollTimer` delays the heartbeat by the full sleep. A second timer kind is avoided: the deadline is checked in the existing poll, with no new wake-up. |

## Out of autonomous scope

- Amending the product spec (`specs/autonomous/oxherd/`) to move "Agent-to-agent orchestration"
  out of the out-of-scope list (spec A-2). Release dependency, not a task.
- Checking that a real Claude Code release submits a bracketed multi-line paste with one `Enter`
  as one message. The tests check the bytes sent through tmux, not a real tool.
- Refreshing the `NEED:` samples from a live Claude Code capture. The samples are authored
  reproductions, like the existing ones.
- Running the feature on physical macOS hardware. The CI macOS runner covers it.
