# Research: Events and Heartbeat

Phase 0 of [plan.md](./plan.md). After the spec's specify and clarify sessions (C-1 to C-28), the
Technical Context had no open unknowns. The decisions below settle every design question the
spec leaves to the plan. Code facts are cited as `path:line` at HEAD `afd0bd3`. The decisions of
`specs/023-main-session/research.md` (MS-*) stay in force unless a decision below replaces part
of one.

## EH-01 In-memory model: a pure `MainFeed` owned by `App`

- **Decision**: a new module `src/main_feed.rs` holds `MainFeed { queue: FeedQueue, ledger:
  HeartbeatLedger, gate: DeliveryGate, heartbeat_due: Option<u64>, waiting_seen:
  BTreeMap<SessionId, u64> }` and the pure text builders `event_line`, `heartbeat_text`,
  `message_text` and `has_need_cue`. `App` (`src/ui/mod.rs:1485`) gains `pub feed: MainFeed` and
  `pub main_attached: bool`. All types derive `Clone, Debug, Default, PartialEq, Eq`, because
  `App` derives them. Nothing is added to `SavedState`.
- **Rationale**: the rules (filter, cap, gate, heartbeat delta, wording) are pure functions of
  statuses, names and times, so they can be table-tested without a host (Constitution II). A
  top-level module matches `src/main_session.rs` and `src/session_counts.rs`.
- **Alternatives considered**: fields spread over `App` (hard to test, `App` is already 100+
  fields); a background thread (the manager is single-threaded by design, and C-4 needs the same
  observation as the status verdict).

## EH-02 Where events come from

- **Decision**: events come from the displayed changes that `apply_tick` (`src/ui/mod.rs:5449`)
  passes to `record_status_changes` (`:5528`). That function already has before/after status and
  skips launch baselines. A change gives a line when all hold:
  1. `from == Working` and `to ∈ {Waiting, Idle, Exited}`;
  2. the session is not in the baseline list of this poll (C-1);
  3. the session is not silenced (C-2);
  4. `self.main.is_some()` and `settings.main_events` (C-9, C-20).

  Silenced ids are passed into `apply_tick` as a new argument. In `poll_host` (`:2290`) the set
  is a snapshot of `stopping` and `pending_delete` keys taken **before** `advance_stops` (`:2327`),
  because `advance_stops` removes a finished stop before `ended_by` builds the Exited change.
  `begin_stop` (`:5189`) → `mark_exited` (`:5413`) passes its own ids as silenced. `after_attach`
  → `mark_ended` (agent ended on its own while attached) passes none.
- **Rationale**: one hook sees every path to a displayed change, including Exited, which never
  appears in `TickChanges.transitions` (it comes from `ended`, `:2331`). The bell reads
  `stopping` at the same moment for the same reason (`ring_bell`, `:2396`).
- **Alternatives considered**: hooking `TickChanges.transitions` (misses Exited); hooking
  `ring_bell` (misses Exited and depends on bell rules).

## EH-03 Order of lines from one poll (C-25)

- **Decision**: the event lines of one poll are collected, then sorted by list row order
  (project order, then session order inside the project) with the same ordering the list
  rendering uses, then pushed. A heartbeat marker produced in the same poll is pushed after them.
- **Rationale**: `changes` follows `SessionList` storage order, which is not the screen order.
- **Alternatives considered**: storage order (C-25 names the list order); `SessionId` order.

## EH-04 Queue

- **Decision**: `FeedQueue(VecDeque<Queued>)` with `enum Queued { Event(String), Heartbeat }`,
  `QUEUE_CAP = 100`. `push` drops the front when full. At most one `Heartbeat` entry exists
  (C-14): the heartbeat is not built while one waits. Turning `main_events` off retains only
  `Heartbeat`; `heartbeat_minutes` 0 removes it.
- **Rationale**: a marker instead of text makes "rebuilt from the current state at delivery"
  (C-14) trivial and keeps the heartbeat in queue order for C-5.
- **Alternatives considered**: storing the heartbeat text when built (stale at delivery);
  unbounded queue (C-8, flat memory).

## EH-05 Delivery gate (C-4, C-24)

- **Decision**: `deliver_to_main(now, liveness, services)` runs once per `poll_host`, after
  `apply_tick`. It sends when all hold:
  - `self.main` is `Some` and its displayed status is `Idle` (a cue Waiting blocks, C-10);
  - `!self.main_attached`;
  - `liveness.state_of(&Handle::main())` is `Alive`;
  - `feed.gate.is_open(now)`;
  - the built message is non-empty.

  `DeliveryGate { closed_at: Option<Duration>, saw_busy: bool }`. On delivery: `closed_at =
  Some(now)`, `saw_busy = false`. Each poll calls `gate.observe(main_status)`: a non-Idle status
  sets `saw_busy`. `is_open` is true when `closed_at` is `None`, or `saw_busy` and Main is Idle,
  or `now - closed_at >= 60 s`. Times come from the injected `PollTimer`.
- **Rationale**: matches C-4 exactly and protects against a second submit on a stale Idle
  (C-24). One check per poll gives "at most one message per observation" (C-5).
- **Alternatives considered**: delivering in `observe_main` (before events of the same poll are
  queued, so they would wait a whole extra Idle cycle).

## EH-06 Attached through the manager (C-4, C-27)

- **Decision**: `perform_main` (`src/ui/mod.rs:6063`) sets `app.main_attached = true` before
  `wait_for_client` and `false` right after it returns, whatever the attach outcome. It also calls
  `bell.attach_started(Ringer::Main)` and `bell.detached(Ringer::Main, now + detach_quiet)` as
  `perform` does for sessions (`:5970`). The delivery gate uses only `main_attached` (no quiet
  time after detach). A client attached from outside the manager is not detected.
- **Rationale**: `wait_for_client` keeps calling `app.tick` while attached (`:5935`), so polls
  and queueing continue while delivery is held. `PaneInfo` has no attached-clients field, and
  adding `#{session_attached}` to the listing would change a shared tmux format for a known,
  unsupported flow (C-27).
- **Alternatives considered**: reading tmux's attached count (extra format column, detects
  external clients, out of scope).

## EH-07 How a message is submitted (C-6, C-26)

- **Decision**: the message is the queued lines joined with `\n`, with no trailing newline,
  parsed into `PromptText` (`src/sessions/prompt.rs:44`) and sent with the existing
  `SessionGateway::send_text(&Handle::main(), &text)` (`src/session_host/mod.rs:296`). That is
  `load-buffer` from stdin, bracketed `paste-buffer -p`, then `Enter`, in one tmux call
  (`src/session_host/send.rs:55-88`). The same path serves both tools.
- **Size**: `PROMPT_LIMIT` is 50 000 chars. 100 event lines are at most about 33 600 chars
  (project names ≤ 255, session names ≤ 40, fixed text ≈ 40). Only a heartbeat can grow past the
  limit; `message_text` cuts heartbeat item lines from the end and adds `- and <K> more` so the
  result fits.
- **Rationale**: bracketed paste keeps newlines inside one input; literal buffer input keeps
  shell-special names intact (Constitution VI). No new tmux command, so `tests/architecture.rs`
  rules on `paste-buffer` stay as they are.
- **Alternatives considered**: `send-keys -l` per line plus `Enter` per line (submits partial
  messages); a per-tool submit method (no tool needs it; both accept bracketed paste).

## EH-08 Send failure

- **Decision**: when `send_text` returns `Err`, the queue and gate are left unchanged; the next
  poll tries again. No notice, no activity entry.
- **Rationale**: a tmux failure already shows through the host-query notices; a notice per poll
  would flood the status line. C-17 forbids activity entries for events.
- **Alternatives considered**: drop the lines (silent loss of real changes); a notice (spam).

## EH-09 Heartbeat deadline on wall time (C-3, C-15)

- **Decision**: `heartbeat_due: Option<u64>` in wall seconds (`wall_seconds`, `src/ui/mod.rs:5685`).
  At launch and on any interval reset it is `wall + minutes * 60`; `None` when `heartbeat_minutes`
  is 0. Each poll, when `wall >= due` and no heartbeat waits, `push(Heartbeat)` if the ledger has
  something to report, then `due = wall + minutes * 60` (never `due + interval`). When `wall <
  due - minutes * 60` (clock set back), `due` is reset from now.
- **Rationale**: a suspend stops the monotonic timer on Linux and macOS, so only wall time knows
  that intervals passed; computing the next deadline from now gives one heartbeat after any gap
  (C-15). The check rides the existing poll, so no extra wake-up and no CPU cost.
- **Alternatives considered**: `PollTimer` deadline (delays by the full sleep); a new timer
  wake-up in `next_wake` (not needed while Main is live work, `has_live_work`, `:1877`).

## EH-10 Heartbeat wording and emptiness

- **Decision**: built by `heartbeat_text(ledger, waiting, sessions, wall) -> Option<String>`:
  ```text
  [HEARTBEAT] last 15 min
  - started: api/fix-login
  - ended: api/old-task
  - waiting: web/review for 12 min
  ```
  Header minutes are whole minutes since the window start (last delivered heartbeat, launch, or
  reset). Sections appear in the order started, ended, waiting; empty sections are left out;
  items are in `SessionId` order. `None` when all three are empty, so nothing is queued or sent.
- **Rationale**: every item names `<project>/<session>` and waiting is in whole minutes (C-3,
  C-23); a fixed prefix per item is easy for the agent to read.
- **Alternatives considered**: one line per section with commas (harder to read with names that
  hold commas); clock times (time zone).

## EH-11 Heartbeat ledger: started and ended (C-22)

- **Decision**: `HeartbeatLedger { since: u64, started: BTreeMap<SessionId, Label>, ended:
  BTreeMap<SessionId, Label> }` with `Label { project: String, session: String }`.
  - *Started*: `start_agent` (`src/ui/mod.rs:4494`) records the new project session after its
    record is added. Both `Origin::Screen` and `Origin::Control` (`ctl spawn`) pass there.
  - *Restarted from Exited*: no restart path exists for project sessions today (only Main
    restarts, `request_attach` `:4638`); the ledger exposes `started()` so a future path calls it.
  - *Ended*: any displayed change to Exited in `record_status_changes`, silenced or not, and
    `finish_delete` (`:4995`) before the record is removed, so the label is the name before
    removal. A map keyed by id lists a session once per section.
  - Delivery of a heartbeat resets the ledger to `since = wall`, empty maps.
- **Rationale**: C-22 counts Stop and Delete as ended even though they give no event.
- **Alternatives considered**: deriving started/ended from activity log entries (C-17, coupling to
  a log that is bounded and may be off).

## EH-12 Waiting time (C-23)

- **Decision**: `waiting_seen: BTreeMap<SessionId, u64>` updated each poll after `apply_tick`:
  for each project session displayed Waiting and absent from the map, insert `launched_at` when
  the session was found at launch and this is the first poll, else the current wall time; remove
  every id that is not Waiting. Heartbeat minutes are `(wall - since) / 60`.
- **Rationale**: `Session.status_since` is saved and corrected across wakes and launches
  (`src/sessions/mod.rs:135`), which is not "first observation in this run".
- **Alternatives considered**: `status_since` (counts time while the manager was closed).

## EH-13 Reading the last reply line (C-10, C-11)

- **Decision**: new trait method on `AgentTool` (`src/adapters/mod.rs:21`):
  `fn last_reply_line<'a>(&self, screen: &'a ScreenText) -> Option<&'a str> { None }`.
  - **Claude Code** (`src/adapters/claude_code.rs`): find the prompt row with the same rule as the
    ready frame (`is_ready_frame`, `:215`); walk upward past its frame row and blank rows
    (`is_blank_row`, `src/status/screen.rs:57`); skip turn-summary rows (a spinner glyph followed
    by text and ` · `, e.g. `✻ Worked for 1m 1s · done`); the first remaining row is the line.
    Strip one leading `●` and one `│` border, then leading blanks. No prompt frame → `None`.
  - **Antigravity**: default `None` (C-11).
  - **Fakes**: `FakeDetection` gains `with_reply(&'static str)` (row answered for any screen).
  - Shared: `has_need_cue(line) = line.trim_start().starts_with("NEED:")` (case-sensitive).
- **Rationale**: screen layout knowledge stays in the adapter; the method is pure and reads the
  same `ScreenText` already captured for status, so no new tmux call (Constitution V, II).
- **Alternatives considered**: a `Classification::waiting_for_developer` verdict inside
  `classify` (mixes the main-session rule into every session's status); scrollback capture
  (P-A8).

## EH-14 The cue in Main's status (C-10)

- **Decision**: in `observe_main` (`src/ui/mod.rs:2581`), after `status::observe` gives the
  observed value: when it is a confident `Idle` and `has_need_cue` holds for
  `adapter.last_reply_line(screen)`, the observed value becomes `Waiting`; then `status::step` runs
  unchanged. The cue clears when the next observations are not Idle-with-cue.
- **Rationale**: the existing `HOLD` agreement applies, so the shown change is Working → Waiting
  in one step and rings once (C-10). Undecidable stays Working (Constitution V).
- **Alternatives considered**: overriding the displayed status after `step` (bypasses `HOLD`,
  could flicker); a separate "cue" flag beside status (the row and bell already work on status).

## EH-15 The bell for the Main row (C-10, C-19)

- **Decision**: `src/status/bell.rs` gets `enum Ringer { Session(SessionId), Main }`; `Attached`
  and `Candidate` hold a `Ringer`. `ring_bell` adds a Main candidate only when `observe_main`
  produced a displayed change to Waiting with `since`, with `qualifies: qualifies(from, to) && to
  == Waiting`, `main_observation.decided` as `decided` and `stopping: false` (P-A10). A displayed
  Main change to Idle or any other status adds no candidate. `qualifies` (`bell.rs:11`) and
  `decide` (`bell.rs:82`) are otherwise unchanged.
- **Rationale**: baseline, attached quiet, wake window, interval and off rules then apply to
  Main's cue exactly as to sessions; a cue found at launch does not ring (edge case, C-19); a
  plain Working → Idle of Main rings nothing, as before this feature (US4-3, C-19,
  [contracts/escalation-cue.md](./contracts/escalation-cue.md) §3).
- **Alternatives considered**: a separate Main bell path (duplicates rules, C-19 risk).

## EH-16 Settings and their effect

- **Decision**: `Settings` (`src/settings.rs:13`) gains `main_events: bool` (default `true`) and
  `heartbeat_minutes: HeartbeatMinutes` (default 15). `HeartbeatMinutes(u16)` has `parse(&str)`
  (ASCII digits only, not empty, `0..=1440`, leading zeros allowed, like `SessionLimit::parse`
  `:105`), `get()`, `is_off()`. The settings screen gains items 10 "Main events" and 11
  "Heartbeat" ([contracts/settings-and-state.md](./contracts/settings-and-state.md)). When a
  `SettingsKey::Change` is applied, `App` calls `feed.settings_changed(old, new, wall)`:
  - events on → off: remove `Event` entries;
  - minutes N → 0: remove the `Heartbeat` entry, `due = None`;
  - events off → on, or minutes 0 → N: `due = wall + N*60`, ledger reset to `since = wall`
    (C-28);
  - minutes N → M (both > 0): `due = wall + M*60`, ledger kept (C-12).
- **Rationale**: settings apply at the next observation without restart (C-12, A-10).
- **Alternatives considered**: applying at next launch like `main_session` (C-12 says at once).

## EH-17 Saved state v16

- **Decision**: `CURRENT_VERSION` 15 → 16 (`src/store/mod.rs:38`). `StoredSettings` gains
  `main_events: bool` and `heartbeat_minutes: u64`, both required in v16. Migration of ≤ 15 adds
  them with `or_insert` (`main_events: true`, `heartbeat_minutes: 15`) next to
  `insert_main_session_defaults` (`:793`). Before `classify`, every version runs
  `normalize_heartbeat`: a value that is not an integer in `0..=1440` becomes 15. Version 17 is
  `Newer` and fails the launch unchanged.
- **Rationale**: each earlier new setting bumped the version (v14, v15), so an older binary
  refuses rather than drops the keys. C-12 asks that an invalid value loads the default.
- **Alternatives considered**: optional keys in v15 (P-A7); damaged-file rule (P-A6).

## EH-18 Instruction text (C-13)

- **Decision**: `INSTRUCTIONS` (`src/main_session.rs:234`) and its test copy (`:297`) gain two
  sections after `## Control commands`: `## Messages from the manager` and `## Asking for the
  developer` (text in [contracts/messages.md](./contracts/messages.md) §4). They are written by
  `write_for_create` (`src/store/main_folder.rs:147`) at each create, never at a reuse (023).
- **Rationale**: one template, same bytes for `CLAUDE.md` and `AGENTS.md`; no runtime data in it.
- **Alternatives considered**: refreshing files on reuse (023 C-23 forbids writing on reuse).

## EH-19 Help note (FR-023)

- **Decision**: `MAIN_NOTE` (`src/ui/help_screen.rs:81`) gains: "Main shows Waiting when the main
  session ends a reply with a NEED: line to ask for you."
- **Rationale**: FR-023; one fixed sentence keeps the help layout and its order test.

## EH-20 Privacy and logging (C-16, C-17)

- **Decision**: lines hold project name, session name, lower-case statuses and whole minutes. The
  cue row is read and dropped in the same call. No activity entry, no file, no notice.
- **Rationale**: Constitution VI; FR-003, FR-020.

## EH-21 Budgets (FR-022)

- **Decision**: per poll the feature does O(sessions) in-memory work and at most one
  `send_text`. The `last_reply_line` scan is bounded by the 500 rows of `ScreenText`. A new
  `tests/budgets.rs` case: ten sessions plus Main, ten changes in one poll, first screen within
  1 s and key feedback within 100 ms.
- **Rationale**: constitution performance budgets; measurable in the container.

## EH-22 Test strategy (C-18)

- **Decision**:
  - Pure tables in `src/main_feed.rs`: event filter matrix (5 × 5 statuses × baseline × silenced ×
    project), queue cap with 1 000 pushes, gate states, heartbeat text and emptiness, truncation,
    settings transitions, cue matcher.
  - `src/ui/main_feed_tests.rs`: `App` with `ScriptedHost`, `SCRIPTED_TOOL` plus a reply line,
    stepping wall `Clock` and `PollTimer`; asserts on `host.sent()`, row snapshots, bell rings,
    `MemoryLog` empty.
  - Recorded samples in `tests/samples/claude_code/` (`idle-need-cue`, `idle-need-not-last`,
    `idle-need-indented`, `idle-need-with-summary`) with header `last-reply:`;
    `tests/detection_samples.rs` reads the key (unknown keys are already ignored by `read_sample`)
    and checks `ClaudeCode.last_reply_line`. Existing samples get a `last-reply:` value where they
    are Idle, so every idle sample checks the reader.
  - End to end `tests/main_feed.rs`: private `HostGuard`, fake `claude` that prints an idle frame
    and then runs `stty raw -echo; exec cat > "$OUT"`, so the delivered bytes are recorded
    verbatim (shell-special session names), and nothing is recorded while the test holds an
    attach.
- **Rationale**: Constitution I and II; no real tool, terminal or network.
