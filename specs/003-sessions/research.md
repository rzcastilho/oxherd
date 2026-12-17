# Research: Create, Attach, Detach, Stop, and Delete Sessions

Phase 0 output for [plan.md](./plan.md). Each decision has an id (`S-xx`) that tasks, tests, and
contracts cite. Decisions marked **verified** were checked against the tmux in the `autonomous`
container (`tmux 3.3a`) on 2026-12-14 with throwaway servers under a temporary `TMUX_TMPDIR`; the
commands are reproduced so a reviewer can re-run them.

The Technical Context had no `NEEDS CLARIFICATION` left after reading the spec (its Clarifications
section fixes texts, keys, timings, and the format version). The open questions were mechanisms:
how to give the agent the manager's environment without leaking values, how to make the private
host ignore the user's configuration, how to address sessions exactly, how to decide that an agent
ended, how to end it, and how to add timers to a blocking event loop. They are answered below.

---

## S-01 Saved state format version 3

**Decision**: `state.json` becomes version 3. It keeps every version-2 field and adds
`next_session_id` (integer ≥ 1) and `sessions` (ordered array, oldest first, all projects mixed).
Each session object has exactly: `id`, `project_id`, `name`, `tool`, `isolated`, `handle`,
`status`, `created_at` ([contracts/state-store.md](./contracts/state-store.md)).

- Versions 1 and 2 load as valid with zero sessions and `next_session_id = 1`; they are not
  rewritten at load. The first write produces version 3.
- A version-3 body is **damaged** (001 preserve-aside path) when any of these holds: unknown
  `project_id`; duplicate session `id`; `id >= next_session_id`; `handle != "oxherd-<id>"`; a name
  that fails S-15 rules; two names in one project equal after ASCII lower-casing; `tool` other than
  `"claude"`; `status` other than `"working"` / `"exited"`; `isolated` other than `false`; a
  missing field. Unknown fields are ignored on load and not written back (002 rule, unchanged).
- A version above 3 is "written by a newer build" (001 behavior, `supported` now 3).

**Rationale**: the 002 pattern (P-01) keeps older binaries from silently dropping sessions they do
not understand, and validating at load means the UI never runs with broken invariants.
`isolated: true` is rejected because no build that writes version 3 can produce it; 004 will bump
the version when it does.

**Alternatives considered**: nest sessions inside each project object (every project write would
carry sessions, and ordering across projects is lost); keep version 2 and add optional fields (an
older 002 binary would load the file, ignore sessions, and rewrite it without them — data loss);
accept `isolated: true` (a value this build cannot honor).

## S-02 Session ids and handles

**Decision**: ids come from `next_session_id`, never reused. The handle is always
`oxherd-<id>` (decimal, no padding) — derived from the id, never from the name. Before creating,
the manager lists the host (S-09); starting at `next_session_id`, it skips every id whose handle is
present in the listing and takes the first free one. The saved counter becomes `id + 1`. A present
handle is never touched (FR-029).

**Rationale**: FR-026 requires handles independent of names and exact addressing; storing the
handle (FR-027) and checking `handle == "oxherd-<id>"` at load keeps one source of truth while
still recording it. Plain decimal handles contain only `[a-z0-9-]`, which tmux accepts as session
names without quoting.

**Alternatives considered**: name-derived handles (renaming and case variants collide); random
handles (need a new crate or ad-hoc randomness; not reproducible in tests); `max(id)+1` (reuses the
id of a deleted last session).

## S-03 Creation order and the all-or-nothing boundary

**Decision**: host first, record second. On confirm:

1. validate the name (S-15) — inline errors, nothing touched;
2. re-check the limit over in-memory records (FR-006);
3. look the tool up again on `PATH` (FR-002);
4. check the project directory with `DirProbe::metadata_is_dir` (FR-009);
5. list the host (S-09) and choose the id (S-02); a non-definitive answer fails creation;
6. create the host session (S-04 … S-08) and read back its `pane_pid`;
7. save state with the new record, the advanced counter, and the project unfolded (one write);
8. on a save that did **not** commit: send the kill signal to the new process group (S-10), then
   `kill-session -t =<handle>`; show the start-or-save failure inline; the record never existed.
   On a committed-but-unconfirmed save: apply and raise the 002 `StateWrite` notice.

Every failure in steps 2–8 keeps the form open with its text and shows the exact text of the spec
(Clarifications, "What do the session messages say?") inline under the form; `Esc` then closes it.

**Rationale**: the commit point of 002 (P-11, the rename) stays the single commit point. Starting
the agent first means the record never names an agent that was not started; the rollback path is
short and only kills a process the user has not used yet, so the kill signal is acceptable and
leaves nothing outside the namespace. Keeping the form open matches 002 add/rename failures.

**Alternatives considered**: record first, then host (a host failure needs a second write to undo,
which can itself fail and leave a record of a session that never ran); `kill-session` only on
rollback (closing the pty sends a hang-up that an agent may ignore, which would orphan it outside
the namespace — the spec forbids that for Stop, so the same rule is used here); close the form on
failure (loses the typed name).

## S-04 How the tool is started

**Decision**: one tmux invocation per creation (a command chain, S-06):

```text
tmux -L <socket> -f /dev/null
  [set-environment -g -u <NAME> ;]…            (S-05, names only)
  <host configuration> ;                       (S-06)
  set-option -g update-environment "<names>" ; (S-05)
  new-session -d -s <handle> -c <project dir> -x <cols> -y <rows> -P -F "#{pane_pid}"
      -- /bin/sh -c 'exec "$0"' <absolute tool path> ;
  set-option -t =<handle>: @oxherd_hint <hint>  (S-14)
```

- The tool runs with **no arguments**. `/bin/sh -c 'exec "$0"' <path>` makes tmux `execvp`
  (more than one argument) instead of running a single string through the user's shell, and the
  `exec` replaces `sh`, so the agent's pid is the pane pid and its process-group id (**verified**:
  `ps -o pid,pgid,sid` shows all three equal for the pane process).
- The tool path is the one found by the FR-002 lookup at confirm time, so a tool removed between
  `n` and `Enter` fails at step 3 with the missing-executable text.
- `-c` sets the working directory (**verified**: the agent sees `PWD=<dir>`).
- `-x/-y` take the manager's current terminal size so the agent starts with the size it will be
  shown at.
- `-P -F "#{pane_pid}"` prints the pid on stdout; it is parsed as a positive integer (> 1) or the
  creation fails as a host error.

**Rationale**: exact "as by hand" semantics (FR-008) with no quoting of the path through a shell,
and a pid known at once for rollback.

**Alternatives considered**: pass the bare path as one argument (tmux runs it via `$SHELL -c`; a
path with spaces or quotes breaks, and the shell may stay as the pane process); pass `claude` by
name (the lookup and the run could resolve different files); `respawn-pane` after creation (two
steps, an empty shell in between).

## S-05 Environment without leaking values

**Decision**: `main` captures the process environment once (`std::env::vars_os()`) into
`LaunchEnv.agent_env`. Every tmux invocation of the gateway runs with `env_clear()` plus exactly
that environment minus `TMUX` and `TMUX_PANE` (so the manager also works inside the user's tmux,
FR-015). The new session receives values through tmux's own client-to-server channel:

- `update-environment` is set, in the same chain and before `new-session`, to the **names** of
  `agent_env` except `TERM`, `TMUX`, `TMUX_PANE`. **Verified**: with an explicit name list the
  agent sees `SENT=s3`; with `update-environment "*"` it does not (`3.3a` does not glob this
  option), so the explicit list is required.
- Stale globals are removed: before the chain, `show-environment -g` is run (stdout captured, never
  stored or logged); every name it lists is unset with `set-environment -g -u <NAME>` at the head
  of the chain. **Verified**: `OLDVAR=stale`, set when an earlier client started the server, no
  longer reaches the agent. When no server is running, the chain starts one from the current
  environment, which is the same environment, so nothing is stale.
- `TERM`, `TMUX`, `TMUX_PANE` are set by the host for its own terminals (**verified**:
  `TERM=tmux-256color`, `TMUX=…`, `TMUX_PANE=%0`).
- Values travel only in the `envp` of the tmux client process and over the tmux socket. They never
  appear in argv and are never written to a file by oxherd. Names do appear in argv (allowed by the
  spec).

The process environment of a Rust program does not change unless it calls `set_var`, which oxherd
never does, so the launch snapshot equals the environment "at confirm time".

**Rationale**: the only tmux paths for per-session environment are `-e NAME=VALUE` (values in
argv, forbidden) and `update-environment` (names only). Injecting `agent_env` keeps all
environment reads in `main` (002 P-19) and lets in-process tests add a sentinel without
`std::env::set_var` (unsafe in edition 2024).

**Alternatives considered**: `new-session -e` (values in argv); a wrapper reading values from a
file or FIFO (file forbidden); `update-environment "*"` (does not work on 3.3a — verified); leaving
the global environment as is (a server started by an earlier run leaks stale values).

## S-06 Private host configuration

**Decision**: every gateway command that can start or reuse the server (create, attach) runs with
`-f /dev/null` and prefixes this chain (constants in `src/session_host/config.rs`):

```text
set-option -g prefix None ; set-option -g prefix2 None ;
bind-key -T prefix C-] detach-client ; unbind-key -a -T prefix ;
bind-key -T root C-] detach-client ; unbind-key -a -T root ;
bind-key -T copy-mode C-] detach-client ; unbind-key -a -T copy-mode ;
bind-key -T copy-mode-vi C-] detach-client ; unbind-key -a -T copy-mode-vi ;
bind-key -T root C-] detach-client ;
set-option -g mouse off ; set-option -g remain-on-exit off ;
set-option -g status on ; set-option -g status-position bottom ;
set-option -g status-style default ; set-option -g status-left-length 1000 ;
set-option -g status-left "#{@oxherd_hint}" ; set-option -g status-right "" ;
set-option -g window-status-format "" ; set-option -g window-status-current-format "" ;
set-option -g escape-time 10
```

**Verified**: after this chain `list-keys` shows only `bind-key -T root C-] detach-client` outside
the copy-mode tables (which are unreachable once prefix and root bindings are gone, and are unbound
too). `-f /dev/null` prevents `~/.tmux.conf` from being read when the server starts; reapplying the
chain every time brings a server started by an earlier build in line. Each table gets a
placeholder binding before `unbind-key -a` clears it: a table that was emptied no longer exists, so
the second run of the chain on a running host fails with `table prefix doesn't exist` (and with `-q`
it silently stops the whole chain, exit 0, nothing created); **verified** on 3.3a by running the
chain twice against a live session. Nothing is sent to the user's
own tmux server (different socket).

*Amended 2026-12-17*: `status-style default` is now the key summary pair of the resolved theme
(`fg=colourN,bg=colourM`), and a theme change is pushed live to the running host; see
`specs/014-settings-screen/contracts/theme.md` §4a.

`remain-on-exit off`: when the agent ends, its session disappears, so an attached client returns at
once (FR-017) and the server exits after its last session (the normal state with zero sessions).
`escape-time 10`: the default 500 ms delays every `Esc` the user sends to the agent; 10 ms keeps
escape sequences intact while making `Esc` immediate. Mouse stays off: tmux still forwards mouse
reports to a pane that asked for them (clarification on input).

**Alternatives considered**: a generated config file (a file in the state directory that must be
kept in sync; `-f /dev/null` plus a chain needs none); `exit-empty off` with a long-lived server (a
host that lingers with zero sessions); `unbind-key -a` without tables (only the prefix table).

## S-07 Exact targets

**Decision**: session-level commands use `-t =<handle>` (`has-session`, `kill-session`,
`attach-session`); option and pane commands use `-t =<handle>:` (`set-option`, `display-message`).
Listing output is compared by string equality, never by prefix.

**Verified**: with sessions `oxherd-1` and `oxherd-10`, `kill-session -t =oxherd-1` removed only
`oxherd-1`; `has-session -t =oxherd` failed; `set-option -t =oxherd-1 …` fails with
`no such session: =oxherd-1` while `-t =oxherd-1:` succeeds.

## S-08 Arguments that end in `;`

**Decision**: the gateway passes arguments as argv (no shell). tmux treats an argv element that
ends in `;` as a command separator and drops the `;`. Every argument built from user data (the
hint, S-14) whose last character is `;` gets it escaped as `\;`.

**Verified**: `set-option … @hint 'x;'` stored `x`; `'a · proj\;'` stored `a · proj;`.

User data reaches tmux argv only in the hint (session and project names) and the project directory
path (`-c`). The path is passed as a separate argument; a path ending in `;` is escaped the same
way. Session names are `[A-Za-z0-9-]` (S-15) and cannot end in `;`.

## S-09 Liveness: when has an agent ended?

**Decision**: one query lists everything in the namespace:

```text
tmux -L <socket> list-panes -a -F "#{session_name}<TAB>#{pane_pid}<TAB>#{pane_dead}"
```

The answer is one of:

| Host answer | Meaning |
|---|---|
| exit 0, every line parses as `<name>\t<pid>\t<0|1>` | `Listing`: handle → (pid, dead) |
| exit ≠ 0, stderr starts with `no server running on ` or `error connecting to ` | `NoServer`: every handle absent |
| anything else (timeout, spawn error, other exit, unparsable line) | `Unknown(detail)` |

**Verified**: with no server, 3.3a prints `no server running on <socket path>` or, when the
socket directory does not exist yet, `error connecting to <socket path> (No such file or
directory)`; both exit 1.

A Working session becomes Exited only on `Listing` (handle absent, or `pane_dead = 1`) or
`NoServer`. `Unknown` changes no status and raises the host-query notice (S-17). The query runs at
launch (S-18), every poll interval while any session is non-Exited or stopping (S-12), after
attach returns (S-13), before Stop/Delete act, and before creation (S-02). Lines whose session name
is not a handle of a record are ignored (FR-029). Liveness alone decides; the tool's executable is
not checked (clarification).

**Alternatives considered**: `has-session` per session (10 processes per poll instead of 1);
`kill(pid, 0)` from oxherd (process ids are reused after a reboot; tmux is the source of truth per
constitution III).

## S-10 Ending an agent

**Decision**: the request to end is `SIGHUP` to the process group `pane_pid`; the forced end is
`SIGKILL` to the same group. Signals are sent with `rustix::process::kill_process_group` (rustix
1.1.6, feature `process` added to the existing dependency). A pid ≤ 1 is never signaled (refused
as an internal error: a group of 0 or 1 would hit the manager's own group or every process).
`ESRCH` means the group is already gone and is treated as "ended, confirm with the next listing".
Any other error is the forced-end failure of the spec with the OS text.

The host entry is left in place while the agent lives; with `remain-on-exit off` it disappears
when the agent ends. After a definitive "ended", Delete also runs `kill-session -t =<handle>` if
the listing still shows the handle (S-09 `pane_dead = 1` case), ignoring "can't find session".

**Verified**: pane pid = pgid = sid for the agent (S-04).

**Alternatives considered**: `tmux kill-session` as the request (destroys the host entry at once;
an agent ignoring the hang-up would keep running outside the namespace); `/bin/kill -HUP -- -<pid>`
through `ProcessRunner` (a process per signal; rustix already in the dependency set offers a safe
call); `send-keys C-c` (tool-specific, not "closing the terminal").

## S-11 Stop escalation as a pure state machine

**Decision**: `src/sessions/stop.rs` holds `Stopping { id, pid, phase, deadline, then }` with
`phase ∈ {Requested, Forced}` and `then ∈ {MarkExited, Delete}`. `step(now, liveness)` returns
one of `Wait`, `SendKill`, `Ended`, `Failed`:

| Phase | Listing says ended | Deadline passed, still running | Otherwise |
|---|---|---|---|
| Requested (deadline = start + 5 s) | `Ended` | `SendKill` → Forced, deadline = now + 2 s | `Wait` |
| Forced | `Ended` | `Failed` | `Wait` |

`Unknown` liveness counts as "still running" (never `Ended`). Durations come from
`SessionTiming { poll: 1 s, grace: 5 s, kill_wait: 2 s }` and time from the injected monotonic
`PollTimer` (001). Several sessions can stop at once (a `BTreeMap` in `App`). Quit drops the map:
nothing more is sent or written (clarification).

## S-12 Timers in the event loop

**Decision**: `EventSource::next` takes a timeout: `fn next(&mut self, timeout: Option<Duration>)
-> io::Result<Option<Event>>`; `None` timeout blocks, `Ok(None)` means "timed out". Production uses
`crossterm::event::poll(timeout)` then `read()`. After every event or timeout the loop calls
`App::tick(now, services)`. The timeout is `App::next_wake(now)`: the next poll time when any
session is non-Exited or stopping, else the earliest stop deadline, else `None` (block). Tests use a
scripted source that yields events and timeouts and a fake timer the test advances.

**Rationale**: keeps 001's "no timer when nothing can change" (idle CPU 0 with no live sessions);
with live sessions one `tmux list-panes` per second is the only work (a few ms of CPU, far under
2 % of one core — measured in `tests/budgets.rs`, SC-009).

**Alternatives considered**: a background thread feeding a channel (shared state, harder to test
deterministically); polling at a fixed 100 ms (wasted wake-ups).

## S-13 Attach and detach

**Decision**: `Enter` on a Working row sets `App.effect = Some(Effect::Attach(id))`; the run loop
(which owns the terminal) performs it:

1. `TerminalSession::suspend()`: bracketed paste off → leave alternate screen → show cursor. Raw
   mode stays on, so there is no moment in which `Ctrl+C` would raise `SIGINT` in the manager.
2. `SessionGateway::attach(handle)`: `tmux -L <socket> -f /dev/null <config chain> ;
   attach-session -t =<handle>` with inherited stdin/stdout/stderr, no timeout, and the injected
   environment minus `TMUX`/`TMUX_PANE` (the nesting check of tmux is based on `TMUX`, so attach
   works inside the user's tmux). The call returns when the client exits (detach key, agent ended,
   or session missing).
3. `TerminalSession::resume()`: enter alternate screen → hide cursor → bracketed paste on;
   `terminal.clear()` so the next draw repaints everything at the current size.
4. `App::after_attach(id, liveness)`: a definitive "ended" → Exited, one write, notice
   `The agent in "<name>" ended. …` (FR-017); still running → same row selected, no notice;
   `Unknown` → host-query notice, status unchanged.

No crossterm read happens between 1 and 3, so no input byte is consumed by the manager while
attached. The hint line is the tmux status line (S-14), so the user is never trapped (FR-016).

**Rationale**: tmux delivers every key, paste, and resize to the agent and handles terminal modes;
oxherd adds no input path of its own. The 500 ms budget is met by one process start each way
(checked end to end, SC-003).

**Alternatives considered**: proxying the pty through oxherd (reimplements a terminal multiplexer,
breaks "sessions outlive the manager"); `switch-client` (needs oxherd to run inside the private
server); leaving raw mode off during attach (window for `SIGINT`).

## S-14 The detach hint

**Decision**: per-session user option `@oxherd_hint` = `Ctrl+] Detach  <session name> · <project
name>`, set in the creation chain with target `=<handle>:` and set again just before attach (the
project may have been renamed). `status-left` is `#{@oxherd_hint}`. In the value, `#` is written
as `##` so a project name cannot inject tmux style or format sequences; a trailing `;` is escaped
(S-08). The status line takes one row; the agent gets the rest (FR-016).

**Alternatives considered**: a global status text (cannot name the session); drawing the hint from
oxherd (oxherd does not draw while attached).

## S-15 Session names and the proposal

**Decision**: `src/sessions/name.rs`: `validate_session_name(raw, existing_in_project)` trims
Unicode whitespace, then checks in this order, first failure wins: empty → `Name is required.`;
more than 40 characters → `Name must be at most 40 characters.`; any char outside
`[A-Za-z0-9-]` → `Name may contain only letters, digits, and hyphens.`; first char `-` →
`Name must start with a letter or a digit.`; equal to an existing name of the same project after
ASCII lower-casing (Exited included) → `"<existing name>" already exists in this project (names
ignore letter case).` The stored name keeps the typed case. `propose_name` returns `session-<N>`
for the smallest `N ≥ 1` not taken (lower-cased comparison).

Counting characters: after the ASCII check every character is one byte, but the length check runs
first on `chars().count()` so a 41-character non-ASCII name reports the length rule — the spec's
order of rules (required, length, characters, first character).

## S-16 Selection, rows, and folding

**Decision**: `App.selected: Option<Selected>` with `Selected::Project(ProjectId)` or
`Selected::Session(SessionId)` replaces the 002 header index. The visible rows are computed on
demand: each project header, then — when unfolded — its sessions in creation order. `↑/k`, `↓/j`
move over visible rows without wrap; `f` on a session row folds its project and selects the
header; creating unfolds and selects the new row; deleting selects the next visible row, else the
previous. `offset` stays an index into the visible rows (002 scrolling rule unchanged).

**Rationale**: ids survive insertions and removals that happen while the user moves (a poll may
change statuses but not membership; creation and deletion do change membership).

**Alternatives considered**: keep an index into visible rows (every insertion above the selection
would silently move it).

## S-17 Notices and message texts

**Decision**: exact texts from the spec's Clarifications, plus the texts the spec leaves to the
plan, all in [contracts/main-screen.md](./contracts/main-screen.md) "Messages". New notice kinds:
`Session` (refusals, "already ended", "agent ended", forced-end failure; dismissed on the next
non-Quit key) and `HostQuery` (the host could not be asked; one notice at most — a new failure
replaces the old one; dismissed on the next non-Quit key; the next successful query does not
remove it). Session save failures reuse the `StateWrite` kind with session wording.

## S-18 Reconciliation at launch

**Decision**: new launch step 5b, after 5a: one listing (S-09) through the real gateway; every
Working record whose handle is absent or dead becomes Exited; if any changed, one write. A failed
write keeps the reconciled statuses in memory and raises the session-save notice; an `Unknown`
answer keeps the stored statuses and raises the host-query notice. Neither fails the launch.
Exited records never change back.

## S-19 Module boundaries

**Decision**:

- `src/session_host.rs` becomes `src/session_host/` (`mod.rs`: probe, socket, `SessionGateway`
  trait and `TmuxGateway`; `config.rs`: configuration chain and argument escaping; `listing.rs`:
  parsing of S-09). The architecture test now allows `"tmux"` only under `src/session_host/`.
- `src/process.rs` keeps every `Command::new`. It gains `ChildEnv` (inherit, or exactly this
  list), `ProcessRunner::run` takes it, a foreground runner (inherited stdio, waits, no timeout),
  and `GroupSignals` (`hangup(pid)`, `kill(pid)`) over rustix.
- `src/sessions/` is new: `mod.rs` (`SessionId`, `SessionStatus`, `Session`, `SessionList` pure
  operations and counts), `name.rs` (S-15), `stop.rs` (S-11).
- `src/session_counts.rs`: `SessionCounts` is implemented by `SessionList`; `NoSessions` is
  removed (the 002 contract said this slice replaces it).
- `src/adapters/`: `SESSION_TOOLS = [&ClaudeCode]` — the tools offered by the form in this slice;
  `AgentTool` gains `id()` (`"claude"`) used as the stored `tool` value. Antigravity stays detected
  for the launch notice only (its sessions are 003-antigravity/001).

## S-20 Test isolation of the host

**Decision**: `LaunchDeps.socket_name` (default `"oxherd"`) is the library parameter; in-process
tests set `oxherd-t-<pid>-<n>` and a `HostGuard` runs `kill-server` on that socket on drop.
Binary tests run the built binary with `TMUX_TMPDIR=<per-test temp dir>` (the binary itself reads
no new variable); the guard kills that server too. No environment variable, flag, or file is added
to what oxherd reads (FR-026). Fake agents are `/bin/sh` scripts named `claude` in a temp `PATH`
directory: `fake_agent_sleep` (runs until killed), `fake_agent_exit` (exits at once),
`fake_agent_ignore_hup` (`trap '' HUP`), `fake_agent_record` (`stty raw -echo; exec cat >
"$OUT"`, so every byte including `Ctrl+C` is recorded), `fake_agent_env` (writes `env` to a file
in its temp dir, then sleeps).

## S-21 Dependencies

**Decision**: no new crate. `rustix` gains the `process` feature for `kill_process_group` and
`Signal::{HUP, KILL}` (present in the locked 1.1.6). The architecture test's dependency-name list
is unchanged. Rejected: `nix` (second syscall crate), `tmux_interface` (wraps argv building that
needs the S-07/S-08 rules anyway), `uuid`/`rand` (S-02), `tokio`/`crossbeam` (S-12).

## S-22 Creation time

**Decision**: `created_at` is whole seconds since the Unix epoch from the injected `Clock` (001
`FixedClock` in tests). It is stored only; nothing in this slice shows it.

## S-23 Performance budgets

| Budget | Where checked |
|---|---|
| Interactive ≤ 1 s with 10 sessions (FR-028, SC-004) | `tests/budgets.rs`: seed 10 sessions on a real throwaway host, time `run_launch` + first draw |
| Exited visible ≤ 2 s (SC-005) | `tests/sessions.rs` with real timer: end a fake agent, run ticks, assert within 2 s |
| Attach / detach ≤ 500 ms (SC-003) | `tests/tui_e2e.rs`: time from `send-keys Enter` to agent screen, and from `C-]` to list |
| Key feedback ≤ 100 ms with 10 sessions (SC-009) | `tests/budgets.rs`: in-process `handle_event` + draw |
| Idle CPU < 2 % with 10 sessions (SC-009) | `tests/budgets.rs`: run the poll loop for 5 s with a real host, compare process CPU time (`getrusage` through `rustix` is not needed: read `/proc/self/stat` on Linux; skipped with a printed reason on macOS) |
| Flat memory over days | Out of autonomous scope (documented in plan) |
