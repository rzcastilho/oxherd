# Research: State Recovery and Unassigned Sessions

**Feature**: `specs/008-state-recovery-and-unassigned` | **Date**: 2026-12-15 | **Plan**: [plan.md](./plan.md)

Each decision below resolves a point the spec leaves to the plan, or settles how existing code is
extended. Format: Decision, Rationale, Alternatives considered. Code references are to the tree at
commit `9dc4253`.

Two facts were checked against a real tmux 3.3a (the container's version) on a throwaway private
socket during planning:

- With `set-option -s exit-empty off`, the server stays up after its last session ends, and
  `list-panes -a` on that empty server exits 1 with `no current target` on stderr. `list-sessions`
  exits 0 with no output.
- `#{window_activity}` holds the epoch second of the window's last output. A pane that printed at
  t and again at t+3 reported t, then t+3.

---

## R-01 Telling a lost host apart from the last agent ending (C-4, FR-018a)

**Decision**: Keep the private host server running when it has no sessions. Add
`set-option -s exit-empty off` to `HOST_CONFIG` (`src/session_host/config.rs`), so it is applied in
the creation chain and the attach chain, as every other host option is. A host-lost event is then
exactly: a check returns `Liveness::NoServer` while the previous successful check
(`Liveness::Listing`) left at least one session live, recorded or Unassigned.

**Rationale**: Today `remain-on-exit off` and tmux's default `exit-empty on` make the server exit
with its last session (`src/ui/mod.rs:1317` relies on that). "No server" then means either the user
or system killed the host, or the last agent ended normally, and nothing in the listing can tell
them apart. With `exit-empty off`, a server can only disappear when it is ended from outside (kill,
crash, reboot, logout that ends the user's processes). The rule is then a single boolean that the
poll already has the data for. This is the "conventional option" named in C-4.

**Consequences**:

- After the last agent ends, an idle tmux server with no sessions stays on the private socket. It
  uses no CPU and a few MB of memory. It holds nothing of the user's and touches no other socket.
  The next creation reuses it.
- An empty server answers `list-panes -a` with an error, so the listing must read that answer as
  "no sessions" (R-02).
- A server started by an older oxherd keeps `exit-empty on` until the next create or attach applies
  the chain. In that window only, the last agent ending on its own can show one false host-lost
  message. This is recorded under "Out of autonomous scope" as an upgrade note. It cannot happen on
  a fresh install.
- Tests that assumed the server exits after its last session (if any) must assert the empty listing
  instead. `TmuxTestServer` and `HostGuard` already run `kill-server` on drop, so no tmux process is
  left behind.

**Alternatives considered**:

- *Heuristics on the previous listing* (for example "host lost only if two or more sessions were
  live"): wrong whenever the last agent ends, or two end in the same half-second tick.
- *`remain-on-exit on`*, so a dead pane stays listed: the server still exits when the manager
  removes the last dead session, and every ended agent would leave a dead pane behind that
  oxherd must then remove. This changes the 003/005 lifecycle much more than one server option.
- *Kill the empty server when oxherd quits*: a crash would still leave it, and "Quit stops
  nothing" is simpler to keep. Not needed for correctness.
- *Chaining `set-option -s exit-empty off` into every liveness query*: turns a read-only query into
  a write on every tick, for an upgrade window that lasts at most until the next create.

## R-02 Reading an empty server (consequence of R-01)

**Decision**: In `src/session_host/listing.rs::interpret`, a non-zero exit whose stderr starts with
`no current target` is `Liveness::Listing(empty map)`. The existing `NO_SERVER_PREFIXES` are
checked first and keep their meaning.

**Rationale**: `list-panes -a` resolves a default target before listing, and on a server with no
session there is none (probe above). The server exists and answered, so this is an empty listing,
not a failure. Reading it as `Unknown` would raise "Could not ask the session host" every half
second after the last agent ends.

**Alternatives considered**: switching the query to `list-sessions -F` with pane fields. It exits 0
on an empty server, but it reports only each session's active pane and changes the argv that 003,
005, and the architecture tests pin. The prefix rule is one line and keeps `list-panes -a`.

## R-03 The host's last-output time (FR-023, C-13, A-6)

**Decision**: Append `#{window_activity}` to `LIST_FORMAT`, which becomes
`#{session_name}\t#{pane_pid}\t#{pane_dead}\t#{window_activity}`. `PaneInfo` gains
`activity: Option<u64>` (epoch seconds). `parse_panes` splits each line **from the right** into
exactly four fields (`rsplitn(4, '\t')`), so a name that contains a tab is still read whole. `pid`
and `dead` stay strict: one bad value still makes the listing `Unknown`. `activity` is advisory: an
empty or non-numeric value is `None` and does not fail the listing.

**Rationale**: The value comes back in the call that already runs on every tick, so it costs no
extra host call. tmux updates it on every byte of pane output (checked above), and it is
unaffected by `capture-pane`, which is how oxherd reads screens. An agent that is Waiting or Idle
has stopped redrawing, so its last output is a good estimate of when it entered that status (C-13).
oxherd sessions have one window with one pane, so window activity is pane activity.

**Alternatives considered**: `#{session_activity}` (tracks client key input, not output);
`#{pane_activity}`-style fields (not present in tmux 3.3a); a separate `display-message` per session
(one host call per session at launch, against the 1-second launch budget).

## R-04 Identity of an Unassigned session (C-3, FR-001, FR-009)

**Decision**: An Unassigned session is identified by its exact host session name, carried as a
`Handle`. `Handle` gains a second constructor, `Handle::listed(name: &str) -> Handle`, documented as
"a name the host listed". `Handle::of(SessionId)` stays the only way to make a handle for a new
session. A host session belongs to a record when its name equals the `handle` of **any** saved
record, whatever its status (C-3). Only otherwise is it Unassigned.

**Rationale**: `remove`, `attach`, and `Liveness::state_of` already take `&Handle` and target
`=<name>` exactly. Reusing the type means every host operation works on Unassigned sessions with no
new gateway method. Nothing parses a name back into an id, so a foreign name such as `scratch` is
handled the same as `oxherd-7` (A-2).

**Alternatives considered**: a separate `HostName` newtype with its own gateway methods (duplicate
code paths for remove and attach); parsing `oxherd-<n>` names only (would hide sessions with other
names in the private namespace, against A-2).

## R-05 Discovery rules (FR-001 to FR-003, FR-011, C-10, A-3)

**Decision**: A pure function, `UnassignedList::observed(&self, liveness, records, now)`, gives the
next list on every check, at launch and on every poll:

| Answer | Effect |
|---|---|
| `Listing(panes)` | Each pane with `dead == false` whose name matches no record and no current row is added as **Working**, `since = now`. A current Working row whose name is gone or whose pane is dead becomes **Exited**, `since = now`. A current Exited row whose name is listed running again is replaced by a new Working row (`since = now`, new pid). Rows already Exited otherwise stay as they are. |
| `NoServer` | Every Working row becomes Exited, `since = now`. |
| `Unknown(_)` | No change. |

Rows are never removed by discovery. Only Delete removes a row. Discovery reads the listing only: it
never captures screens, sends input, resizes, or rings (FR-011).

**Rationale**: It matches the spec item by item: running only (A-3), stays Exited until deleted
(C-10), host loss turns every row Exited (FR-018), unknown answers change nothing (FR-022). One
pure function makes all of it unit-testable from scripted `Liveness` values.

**Alternatives considered**: re-deriving the list from scratch on each tick. It would drop ended
rows, which C-10 forbids.

## R-06 When checks run (FR-002, C-12, constitution VII idle budget)

**Decision**:

- `App::has_live_work` also returns true while any Unassigned row is Working, any Unassigned stop
  runs, or a one-shot `recheck` flag is set.
- `recheck` is set by the two manager actions that can leave an unrecorded terminal running: a
  create rollback whose kill or host removal failed (`start_agent`, `src/ui/mod.rs:2379-2397`) and
  a `finish_delete` whose `host.remove` failed (`src/ui/mod.rs:2585-2587`). Setting it also sets
  `next_poll = Some(now)`, so the next `tick` polls at once (well within 2 s). `poll_host` clears it.
- Launch always queries the host once, even with no live record, so Unassigned sessions are found at
  launch. Today the query is skipped when no record is live (`launch.rs:376`).

**Rationale**: Discovery rides on the existing half-second poll, so it costs no new host call per
tick. With nothing live, no periodic check runs, as today, so idle CPU is unchanged.

**Alternatives considered**: a slow background check (for example every 10 s) even when nothing is
live. It would find sessions created by hand in the private socket, but the spec does not ask for
that (C-12) and it would wake an idle manager forever.

**Consequence for tests**: `TempEnv::fake_tmux_ok` today prints `tmux 3.4` for every command, which
`parse_panes` rejects. Launch would then raise the host-query notice in every in-process launch
test. The helper is changed to print the version only for `-V` and to print nothing (exit 0) for
any other command, which reads as an empty listing. Tests that read the fake tmux log gain one
`list-panes` line at launch.

## R-07 A failed query at launch with no live record

**Decision**: When the launch query answers `Unknown`, the existing `Notice::host_query` is raised,
whether or not a record is live.

**Rationale**: Its text ("statuses were left unchanged … quit and restart oxherd") is true in both
cases, and a silent failure here would hide orphaned agents, which is what this feature exists to
prevent. No new message is needed.

**Alternatives considered**: no notice when no record is live (silently loses discovery); a new
dedicated message (more text to maintain for a rare case).

## R-08 Stop and Delete on an Unassigned session (FR-006, FR-007, C-11)

**Decision**:

- Both actions reuse the existing confirm, signal, and escalation machinery.
- `src/sessions/stop.rs` gets a pure `decide(now, state, phase, deadline) -> StopStep` extracted
  from `step`, which becomes a wrapper. A new `UnassignedStop { handle, pid, phase, deadline,
  then }` with `requested` and `forced` constructors uses `decide`. `App` keeps
  `unassigned_stops: BTreeMap<Handle, UnassignedStop>`, advanced in `advance_stops` next to the
  recorded stops, and included in `next_wake` deadlines.
- Confirm: the agent's state comes from one `liveness()` call. `Alive(pid)` sends hangup to the
  pane's process group, then escalates to kill after the grace period, exactly as for a recorded
  session. `Ended` marks the row Exited (Stop) or finishes the delete. `Unknown` raises the
  host-query notice and changes nothing.
- Delete finishes by calling `host.remove(&handle)` when the listing still shows the name, then
  dropping the row. There is no workspace inspection, no save, and no call to the workspace
  service at all (FR-007, constitution IV).

**Rationale**: The graceful-then-forced escalation is already tested. Making the decision function
target-free lets both kinds share it without touching the 128 uses of the recorded `Stopping` map.

**Alternatives considered**: changing `Stopping.id` to a `SessionId | Handle` enum (touches every
stop path and test for no behavior gain); a plain `kill-session` with no escalation (an agent would
get no chance to exit cleanly, unlike recorded sessions, against "the existing graceful-then-forced
escalation" in FR-006).

## R-09 New-session names (FR-009, spec story 2 scenario 8)

**Decision**: `start_agent` allocates with
`first_free_id(|id| listed(id) || app.unassigned.holds(Handle::of(id).as_str()))`, where `listed`
is today's listing check (`false` for `NoServer`). `holds` covers Unassigned rows of every status.

**Rationale**: The listing check already skips running Unassigned names. Also skipping **Exited**
Unassigned rows means a new record can never take a name still shown in the Unassigned group, so a
name is never shown in two places (spec Edge Cases, "nothing is ever shown twice").

**Alternatives considered**: checking the listing only. After host loss, the listing is `NoServer`
and a new session could take `oxherd-3` while an Exited Unassigned `oxherd-3` is still shown.

## R-10 Time in status at launch (FR-023, FR-024, C-13, C-14)

**Decision**:

- Launch records `App.launched_at` (wall seconds, the same value reconcile uses) and
  `App.found_at_launch: BTreeSet<SessionId>`. That set holds every record that is live and Alive in
  the launch listing.
- In `observe`, when a session in that set gets its **first applied status change** of the run:
  - if the new status is Waiting or Idle and the current listing gives an `activity` for its handle,
    `since = clamp(activity, lower, launched_at)`, where `lower = status_since.unwrap_or(created_at)`;
  - otherwise `since = launched_at`.
- The id leaves the set at that change, or when its observation becomes decided with no change. In
  that case the saved start is kept (FR-024).
- Unassigned rows get `since = now` of the check that found them, which at launch is `launched_at`
  (C-14).

**Rationale**: Today a change found after launch gets `since = first_seen` of the pending verdict,
which is about one poll after launch. FR-023 asks for the host time where it applies, and exactly
"time since launch" otherwise. Clamping keeps the value inside the only interval where the change
can have happened.

**Alternatives considered**: applying the host time to every change in the run (C-13 limits it to
statuses found at launch); using the host time for Working (a working agent keeps redrawing, so its
last output is "now", which says nothing about when work started).

## R-11 No bell for launch differences or discovery (FR-025, SC-005)

**Decision**: No new mechanism. `Observation.decided` already starts `false` for every session in a
run, so the first applied change of a session found at launch is never a bell candidate
(`src/status/bell.rs`, `src/ui/mod.rs:1366`). Unassigned rows are never passed to `observe` or
`ring_bell`, so they cannot ring. New tests pin both, including a five-session launch where every
status differs from the saved one.

**Rationale**: The existing rule covers the requirement. A test is cheaper and safer than a second
mechanism.

## R-12 Damaged state (FR-012 to FR-015, C-1)

**Decision**: Keep `store::load_or_create` as it is: it renames the file aside, writes the default
file, and returns `DamagedCopy`. Two changes:

1. `Notice::damaged_state` gets the FR-026 wording (what happened, what was left unchanged, what to
   do next), with the exact path and the reason lines kept verbatim. Text in
   [contracts/recovery.md](./contracts/recovery.md) §2.
2. For a deterministic FR-014 test, `load_or_create` delegates to a private
   `load_or_create_with(location, clock, rename: fn(&Path, &Path) -> io::Result<()>)`. A unit test
   passes a failing rename and asserts `StateUnusable`, an unchanged file, and no default written.
   The permission-based integration variant skips itself when running as a user that bypasses
   permission checks, following `read_only_parent_fails`.

FR-015 needs no store code. With no records, every running host session is unmatched, so R-05 lists
them all.

**Rationale**: The rename, the `-2` suffix rule, and once-only reporting already exist and are
tested (`tests/state_store.rs:196-370`). Only the message misses the "left unchanged / what next"
parts of the constitution rule.

**Alternatives considered**: a new launch error for a failed rename. `StateUnusable` already says
what happened, that the file was left in place, and what to do, and A-7 keeps it.

## R-13 Host-lost handling (FR-018 to FR-022, C-5, C-6)

**Decision**: `App.host_watch: HostWatch { live_at_last_check: bool }`.

- **Launch**: after reconcile and discovery, the flag is true if the launch answer was a `Listing`
  and any record or Unassigned row is live.
- **Each poll with `Listing`**: the tick's changes are applied, then the flag is set to whether
  anything is still live.
- **Each poll with `NoServer` while the flag is true**: every live record and every Working
  Unassigned row becomes Exited with `since = wall` of this check (the existing `ended_by` path
  already does this for records). One `Notice::host_lost` is pushed, and the flag becomes false.
- **`NoServer` while the flag is false**: no notice.
- **`Unknown`**: neither statuses nor the flag change, and the existing host-query notice applies
  (FR-022).

Records are kept (no record is removed), and workspaces are not touched (FR-021). The saved state
is written by the tick's usual single save.

**Rationale**: "Once per loss" and "re-arms after a successful check with a running host" (C-5)
fall out of one boolean. Once every row is Exited, `has_live_work` is false and polling stops
anyway, so the "no repeat" rule also holds when polling does continue (an Unassigned stop in
progress). A new session creates a fresh host through the existing creation chain (A-8, story 4
scenario 3).

**Alternatives considered**: a "host lost" mode that blocks the list or needs an answer (C-7
forbids it); reattaching to a host that comes back (A-8 rules it out).

## R-14 Group display, navigation, and pointer input (FR-001, FR-004, C-8, C-9)

**Decision**:

- `Selected` gains `Unassigned(Handle)`. `visible_rows()` (the selectable rows) appends the
  Unassigned rows after all projects. A new `display_rows()` adds the non-selectable header
  (`ListRow::UnassignedHeader`) before them. Rendering and scrolling use `display_rows()`, and
  selection movement uses `visible_rows()`, so `↑`/`↓` move straight between the last project row
  and the first Unassigned row.
- Rows are sorted by `natural_cmp` on the raw host name. That function compares runs of ASCII
  digits by numeric value (leading zeros ignored, then shorter-run first on ties) and everything
  else by char.
- Names are shown through `display_host_name`, which replaces every `char::is_control` character
  and the Unicode format and separator characters (U+00AD, U+200B–U+200F, U+2028–U+202E,
  U+2060–U+206F, U+FEFF, U+FFF9–U+FFFB) with `?`. Then `truncate_name` applies. Actions use the raw
  `Handle`.
- The codebase has no pointer support today: `handle_event` drops mouse events
  (`src/ui/mod.rs:1489-1507`). C-8's click and double-click rules therefore have nothing to attach
  to, and none is added. Keyboard behavior covers FR-004, FR-005, and FR-027.

**Rationale**: Keeping selectable rows and drawn rows apart is the smallest change that makes a
header unselectable. It is the first such row; project headers are selectable.

**Alternatives considered**: a selectable header that is skipped by the movement code (every
selection consumer would need the special case); adding mouse support (not in any spec FR, so out
of scope under constitution VI, YAGNI).

## R-15 Keys and summaries on Unassigned rows (FR-004, C-11)

**Decision**:

- Two new `SummaryState`s, `BrowseUnassigned` (running) and `BrowseUnassignedExited`, each with the
  `w Next waiting` prefix rule of the other browse states.
- `Attach` (Enter), `Stop` (S), and `Remove` (X, which is Delete on a session row) act on the row.
- `NewSession`, `QuickPrompt`, `Fold`, and `Rename` do nothing on an Unassigned row and are not in
  its summary. `selected_project()` returns `None` for it, which already makes `n` and `p` do
  nothing.
- New `Mode`s: `ConfirmStopUnassigned(Handle)` and `ConfirmDeleteUnassigned(Handle)`. They reuse
  the `ConfirmStop` and `ConfirmDelete` summaries.
- `Effect` gains `AttachUnassigned(Handle)`. Its hint is `hint_text(<display name>, "Unassigned")`.
- SC-003: select, action, and confirm are at most three key presses.

Exact texts are in [contracts/main-screen.md](./contracts/main-screen.md).

## R-16 Manager crash safety (FR-016, FR-017, story 3)

**Decision**: No production change. The guarantees come from constitution III (sessions in tmux,
atomic writes) and from existing code. They are pinned by three tests:

1. An in-process test drops `App` and `Services` mid-run without a clean shutdown and asserts the
   scripted host saw no `Remove`, `SendText`, or `Attach`.
2. A real-tmux test runs the binary in a pane of a test server, `SIGKILL`s it, and asserts the three
   fake agents on the private host are alive, received no byte (`fake_agent_screens_recording`),
   and show live statuses after relaunch with no Unassigned group and no bell.
3. The existing atomic-write hook tests (`FileSink::with_hook`) cover a kill during a write.

**Rationale**: The spec calls story 3 a verification slice.

## R-17 Dependencies and state format

**Decision**: No new crate. No state format change: `CURRENT_VERSION` stays 7, because Unassigned
sessions are never saved (FR-008, A-1). The time-in-status inputs (`launched_at`,
`found_at_launch`) and `host_watch` live in memory only.

**Rationale**: Constitution VI (minimal, justify each crate). std `char` methods are enough for the
display and sort rules.

## R-18 Message wording (FR-019, FR-026, A-9)

**Decision**: Every new user-facing text says what happened, what was left unchanged, and what to
do next. No text includes agent output or prompt text. The exact strings are fixed in
[contracts/recovery.md](./contracts/recovery.md) and
[contracts/main-screen.md](./contracts/main-screen.md), and tests assert them verbatim.
