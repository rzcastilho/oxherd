# Research: View an Exited Session's Last Output

**Feature**: `specs/011-exited-session-output/spec.md` | **Date**: 2026-12-15

Decisions are numbered E-01 … E-20. Items marked **verified** were checked in the build container
(tmux 3.3a, Linux, `rustc 1.100.1`) on throwaway private sockets while writing this plan.

## What already holds today

These facts come from the code on `feature/011-exited-session-output` at `a412cac`. The feature
builds on them and does not change them, except where a decision below says so.

- **Dead panes are already Ended.** `Liveness::state_of` (`src/session_host/mod.rs`) maps a listed
  pane with `pane_dead = 1` to `AgentState::Ended`, the same as an absent handle or no server.
  `list-panes -a` already reads `#{pane_dead}` (`src/session_host/listing.rs`). A held ended session
  therefore shows as Exited with no classifier change. It is never captured for status, because
  `poll_host` captures only sessions whose status `is_live()`.
- **Delete already removes the host entry.** `finish_delete` and `finish_unassigned`
  (`src/ui/mod.rs`) call `SessionGateway::remove` (`kill-session -t =<handle>`) whenever the
  listing still shows the handle, dead or alive. A held dead pane is listed, so Delete releases it.
- **The session limit counts records, not host entries.** FR-2.5 counts non-Exited records, so a
  held dead pane does not count.
- **Untouched-workspace removal does not touch the host.** `remove_untouched_workspaces` removes
  only the worktree and branch. The host entry, and with this feature its held output, stays.
- **Only the session host module runs tmux.** `tests/architecture.rs` checks this rule.
- **The host config is applied on every create and attach** (`config::HOST_CONFIG`). Today it
  sets `remain-on-exit off`, so the host drops an ended pane and its screen at once (spec A-1).
- **Attach of a non-live session** pushes M-S-EXITED (`"<name>" has exited; only Delete (X) is
  available.`) from `request_attach` and `request_unassigned`. The same notice is used by Stop
  (`request_stop`, `stop_confirmed`) and by `p` on an Exited row (`open_quick_prompt`).
- **The attached loop keeps ticking.** `wait_for_client` (`src/ui/mod.rs`) calls `App::tick` every
  `attach_check` (50 ms) and polls the host every `poll` (500 ms) while the user is attached.
- **Ctrl+C quits from every screen except while attached** (003 FR-031). `is_force_quit` runs
  before any mode handling.
- **Keys are compile-time** (`KeyBindings::default`). Delete is `X` (and Shift+X), Attach is
  Enter, and the detach key is `C-]` in the host config. The status-line hint writes it as
  `Ctrl+]`. No remapping exists yet (FR-9.6 is a later feature).
- **No log file exists.** The manager writes only `state.json` through the atomic sink.

## Decisions

### E-01 — How the host keeps an ended session's output

**Decision**: Change `remain-on-exit off` to `remain-on-exit on` in `config::HOST_CONFIG`. Change
nothing else in the chain.

**Rationale**: FR-018 and Principle III need the host, not the manager, to hold the output. With
`remain-on-exit on` tmux keeps a dead pane and its grid (screen and history) until `kill-session`
or server loss. This matches FR-018 exactly: there is no timer, Delete releases the output, and
host loss drops it. The option is global and the chain runs before `new-session`, so every session
the manager creates from now on is held. The change also covers a failed launch (FR-008): `/bin/sh
-c 'exec "$0"'` prints its own error, and then the pane dies and is kept (**verified**: status 127,
and `/bin/sh: 1: exec: /nonexistent/claude: not found` stays in the pane).

**Alternatives considered**:

- `remain-on-exit failed` keeps only panes that exit non-zero. Rejected: a normal exit and a Stop
  (hang-up) must also be viewable (clarification "every way a session becomes Exited").
- A per-session `set-option -t =<handle>: remain-on-exit on` after `new-session`. Rejected: a
  short-lived tool can die between the two commands, and the global option is equivalent because
  the private server holds only oxherd sessions (Principle III).
- The manager captures the screen when it sees the session end and keeps it in memory. Rejected:
  FR-012 forbids it, the output would be lost on a manager restart (FR-018), and an agent that ends
  between two polls would leave nothing.
- Setting `remain-on-exit-format ""` to remove the dead-pane line. Rejected: the option exists only
  from tmux 3.3. On an older tmux, an unknown option in the chain stops the whole creation chain
  (the same failure mode documented for `unbind-key -q` in `config.rs`). E-04 strips the line
  instead, which works on every version.

### E-02 — What the capture reads: screen plus history

**Decision**: The final output read is `capture-pane -p -S - -t =<handle>:`, which reads the
pane's history and its visible screen as plain text. It uses no `-e`, `-J`, or `-N`.

**Rationale** (**verified**): when a pane dies with `remain-on-exit on`, tmux 3.3a moves the cursor
to the last row and writes a line feed before the dead-pane line. This scrolls the top screen row
into history. A pane that printed one error line at the top and then died has that line only in
history. A capture of the visible screen alone shows seven blank rows and `Pane is dead (status 3,
…)`. With `-S -` the capture starts at the oldest history line, so the error line is present.
Without `-e`, tmux returns text with no escape sequences (FR-014). The rows are sanitized anyway
with the existing `status::sanitize::sanitize`, so a control character that tmux keeps cannot
reach the manager's terminal. Without `-J`, wrapped lines stay as the rows the agent drew. That is
"the text the agent last drew", and the view clips each row (FR-017).

**Alternatives considered**: the visible screen only, as `screens` does today. Rejected because
of the scroll that tmux writes at pane death (above). A fixed `-S -<n>`. Rejected: tmux already
bounds history with `history-limit` (default 2000 lines), and E-05 bounds what the manager keeps.

### E-03 — One host call, framed like the screen capture

**Decision**: One tmux call per Attach on an Exited row:

```text
tmux -L <socket> display-message -p -t =<handle>: "#{session_name} #{pane_dead} #{history_size} #{pane_height}" \; capture-pane -p -S - -t =<handle>:
```

The answer is one header line `<name> <0|1> <history> <height>` and then exactly
`history + height` rows (**verified**: `oxherd-3 1 6 5` followed by 11 rows). The parser follows
the same pattern as `screens::parse_frames`: the name must equal the handle, the numbers must be
ASCII digits, and the whole stdout must be consumed.

**Rationale**: one process spawn keeps Attach within the 500 ms budget (SC-001). The header proves
the rows belong to this handle and says whether the pane is dead, which E-04 needs. The pattern
and its failure handling are the same as the screen capture that tests already cover.

**Alternatives considered**: two calls (`list-panes` and then `capture-pane`). Rejected: twice the
spawns, and the host can change between the calls.

### E-04 — The dead-pane line is not output (FR-020)

**Decision**: When the header says `pane_dead = 1` and the last captured row starts with
`Pane is dead`, that row is dropped before anything else. No other row is changed or removed by
content.

**Rationale** (**verified**): tmux writes the line on the last row of the pane. Its text is
`Pane is dead (status N, <time>)` or `Pane is dead (signal N, <time>)`, clipped to the pane width
(`Pane is dead (status` at width 20). The 3.3a default `remain-on-exit-format` starts with these
words (**verified**). Older 3.x releases are believed to write a fixed line with the same start,
but this was not verified here, because only 3.3a is in the container. The macOS CI
job runs the gateway integration test against Homebrew tmux, so a change in a newer release fails
CI. The manager starts tmux with `-f /dev/null`, so no user `remain-on-exit-format` applies. Matching only the last row of a dead pane means agent text that contains the same words
higher up is kept.

**Alternatives considered**: matching the full default format with a time pattern. Rejected: the
line is clipped at narrow widths, and the time format depends on locale. Stripping every line that
contains the words. Rejected: it could remove agent text.

### E-05 — Trailing blanks, the end of the output, and the memory bound

**Decision**: After E-04, the gateway sanitizes each row, cuts it to `status::screen::MAX_COLUMNS`
(1000) characters, and trims its trailing spaces. It then removes trailing rows that are empty and
keeps at most the **last** 500 rows (`FINAL_OUTPUT_ROWS`). An output with no row left is empty.
"Blank" here means empty after trimming. It does not use `is_blank_row`, which also treats
box-drawing characters as blank: a box the agent drew around its error is output.

**Rationale**: FR-003 asks for the end of the output with trailing blank rows removed. FR-006
counts whitespace-only text as no output. The view never shows more rows than the terminal has,
so 500 rows covers any real terminal height and bounds memory while the view is open (FR-012).
`ScreenText::from_rows` keeps the *first* 500 rows, which is the wrong end, so it is not reused.

### E-06 — Present, empty, or gone

**Decision**: The gateway returns `FinalOutput`:

| tmux answer | `FinalOutput` | UI content |
|---|---|---|
| exit 0, frame parses, `pane_dead = 1`, rows left after E-04 and E-05 | `Held(rows)` with rows | the output view |
| exit 0, frame parses, `pane_dead = 1`, no row left | `Held([])` | the "no output" message (FR-006) |
| exit 0, frame parses, `pane_dead = 0` | `Gone` | the "no longer available" message |
| `can't find session…`, `no server running on …`, `error connecting to …`, `server exited unexpectedly` | `Gone` | the "no longer available" message |
| any other non-zero exit, spawn error, timeout, or a frame that does not parse | `Gone` | the "no longer available" message |

`Gone` carries no detail and no agent text. On failure tmux prints the frames it captured before
the failing command, so stdout is never read on a non-zero exit (the same rule as `screens`).

**Rationale**: the clarification defines "gone" as host does not hold it, host unreachable, or read
fails or times out. All of these show one message, so the UI needs no reason. A live pane
(`pane_dead = 0`) under a record the manager shows as Exited cannot happen through the manager's
own flows. If it happens anyway, the conservative choice is not to show a running agent's screen
as its "final output". Delete from the message then follows the existing rule for a leftover that
still runs (hang-up first, in `delete_confirmed`).

**Alternatives considered**: a `Failed(HostFailure)` variant with a host-query notice. Rejected:
the spec asks for one message, and a notice would add a second message to the same screen.

### E-07 — The gateway timeout

**Decision**: `final_output` uses the gateway's existing timeout (`PROBE_TIMEOUT`, 2 s). A timeout
gives `Gone`.

**Rationale**: User Story 2 scenario 4 says the manager must not hang. Every other host call has
the same bound. The normal answer from a local socket takes milliseconds, which keeps Attach well
under 500 ms (SC-001). This budget is measured in `tests/budgets.rs` (E-19).

### E-08 — Ending a live attach when the agent ends (FR-019)

**Decision**: Add `SessionGateway::detach(&Handle) -> Result<(), HostFailure>`, which runs
`tmux -L <socket> detach-client -s =<handle>`. `wait_for_client` calls it once when the session it
attached has ended. This is decided after each tick, by the session's record status (set to Exited
by `poll_host`) or by the Unassigned row status. A failed detach changes nothing: the client stays
until the user presses the detach key, and the existing path then runs. `after_attach` and
`after_attach_unassigned` take a new `live_before: bool`, which is the status when the attach
started. They push M-S-ENDED when the session was live before the attach and is not live now,
whether the tick or their own liveness query found the end.

**Rationale** (**verified**): with `remain-on-exit on`, a client attached to a pane that dies
stays attached to the dead pane, so the old "the session vanished and the client returned"
behavior is gone. `detach-client -s =<handle>` from outside the client detaches only the clients
of that session. Another session's client stays (checked with two `script`-driven clients). The
command exits 0 when no client is attached. The attached loop already polls the host every 500 ms,
so the client returns within about 0.55 s of the agent's end. That is inside the 2 s budget for a
status change to show. Through `SessionGateway`, the rule is testable with `ScriptedHost` and
`ScriptedClient` (Principle II), and the real behavior is pinned by the existing
`tests/tui_e2e.rs::agent_ending_while_attached_returns_with_notice`.

The `live_before` flag closes a gap that `remain-on-exit on` makes common: the tick marks the
attached session Exited *before* the client returns. Today `after_attach` returns early for a
non-live session, so the notice would be lost.

**Alternatives considered**:

- A tmux `pane-died` hook that detaches the session's clients. Rejected (**verified** on 3.3a): the
  hook fires, but its arguments are not format-expanded (`#{hook_session_name}` arrives
  literally). Neither `detach-client -s "#{hook_session}"` nor a `run-shell` form detached the
  client. A tmux-side rule would also not be testable without real tmux.
- Keep `remain-on-exit off` while attached and turn it on afterwards. Rejected: the session would
  be destroyed exactly in the case the user wants to read.

### E-09 — Where the read happens

**Decision**: `Enter` on an Exited row calls `services.host.final_output(&handle)` from the key
handler (`request_attach` / `request_unassigned`) and opens `Mode::FinalOutput` with the result.
No `Effect` is used, no terminal handover happens, and no tmux client is started (FR-013).

**Rationale**: the view is drawn by the manager on its own screen (clarification "How is the view
drawn?"). `Effect` exists to hand the terminal to a tmux client, which this view does not need. A
key handler that runs one host call is an existing pattern: Delete and Stop both query liveness in
the key path.

### E-10 — The detach key inside the manager

**Decision**: A new `keys::is_detach(event)` accepts a key press of `Char(']')` with CONTROL, and of
`Char('5')` with CONTROL. A new constant `keys::DETACH_LABEL = "Ctrl+]"` is used by the view, the
messages, and `config::hint_text` (which writes the same label today as a literal).

**Rationale** (**verified** in `crossterm-0.29.0/src/event/sys/unix/parse.rs`): a legacy terminal
sends Ctrl+] as byte 0x1D, which crossterm reports as `KeyCode::Char('5')` with CONTROL
(`c - 0x1C + b'4'`). A terminal that uses the kitty keyboard protocol reports `Char(']')` with
CONTROL. Both must work, because the spec says the key is the same one that leaves a live session.
Ctrl+5 does nothing anywhere else in the manager, so accepting it has no side effect.

**Alternatives considered**: adding `Action::Detach` to `KeyBindings`. Rejected: browse-mode
dispatch would then offer a detach action on the list, and the key would appear in the browse
key-summary machinery. The detach key is not configurable yet, so a free function like
`is_force_quit` is the smaller change.

### E-11 — Keys in the view and in the messages

**Decision**: These rules restate FR-002, FR-005, and FR-006:

| Screen | Detach key | `X` / Shift+X | Esc | Ctrl+C | Any other key, paste, mouse, resize |
|---|---|---|---|---|---|
| Output view (rows) | back to list | nothing | nothing | quits the manager | nothing |
| "No output" message | back to list | nothing | nothing | quits the manager | nothing |
| "No longer available" message | back to list | the Delete question | back to list | quits the manager | nothing |

"Back to list" sets `Mode::Browse` and leaves `selected` unchanged, so the same row is selected. A
paste in these modes is dropped by the existing `_ => {}` arm of `handle_event`. Mouse capture is
not enabled (`src/ui/terminal.rs`), so no mouse event arrives. A resize only redraws.

**Ctrl+C**: it stays the force-quit, as on every other manager screen (003 FR-031: "Ctrl+C quits
from every screen except while attached"). The view is a manager screen, not an attach. Quitting
sends nothing to the session and changes no session (FR-009, FR-013), and sessions outlive the
manager (Principle III). FR-002 names "the quit key", which is `q`, and `q` does nothing in the
view. This assumption is recorded under Complexity Tracking.

### E-12 — Delete from the "no longer available" message

**Decision**: `X` on the message calls the existing `request_delete(id)` for a record, or
`request_delete_unassigned(handle)` for an Unassigned row. These replace `Mode::FinalOutput` with
the usual `Mode::ConfirmDelete(…)` or `Mode::ConfirmDeleteUnassigned(…)`. Every answer then behaves
exactly as on the list (FR-007, A-4). A cancel returns to the list (`Mode::Browse`), not to the
message.

**Rationale**: reusing the list's entry points is what "the same Delete question … with the same
options and the same results" requires. The 004 workspace decisions and the 010 missing-project
decisions then apply unchanged.

### E-13 — Notice text changes (FR-016)

**Decision**: `Notice::session_exited` (M-S-EXITED) gets the text `"<name>" has exited; press Enter
to view its last output, or X to delete it.` The keys are taken from `KeyBindings::key_for(Attach)`
and `key_for(Remove)`. Its remaining callers are Stop (`request_stop`, `stop_confirmed`,
`request_unassigned` for Stop) and `p` on an Exited row (`open_quick_prompt`, FR-010 "the existing
message"). Attach no longer uses it. M-S-ENDED, the attach-ended notice, is unchanged (FR-019).
`prompt_exited_line` (the session exited while the Quick prompt input was open) is unchanged.

**Alternatives considered**: a separate message for `p`. Rejected: FR-010 says "as today, with the
existing message", and the new M-S-EXITED text is correct for `p` too.

### E-14 — Key summaries (FR-016)

**Decision**:

- `BrowseExited`: `n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  q Quit`
- `BrowseUnassignedExited`: `Enter Attach  X Delete  ↑↓ Select  q Quit`
- New `SummaryState::FinalOutput`: `Ctrl+] Back`
- New `SummaryState::OutputGone`: `X Delete  Ctrl+] Back  Esc Back`

The jump prefix (`w Next waiting`) still applies to the two browse states and not to the new ones.

**Rationale**: FR-016 asks for Attach and Delete without Stop. FR-002 fixes the view's summary to
`<detach key> Back`. The "no output" message uses the view's summary, because its keys behave as in
FR-002. The gone summary lists the keys that act there.

### E-15 — Layout of the view and the messages

**Decision**: `Mode::FinalOutput` replaces the list area. The bottom row stays the key summary, and
notices are drawn above it as on every screen.

- Row 0: the header `"<name>" — final output (read-only)`, clipped to the width.
- Rows 1 … h-2 (with h the height left after notices): the output rows, clipped to the width and
  never wrapped. The last `h-2` rows are shown, so the last non-blank row sits on the row just
  above the summary (FR-003). An output shorter than the area starts at row 1.
- For the two messages, the message text is wrapped to the width (the existing `wrap` helper) and
  drawn from row 0 in place of the header and the output.

**Rationale**: FR-017 asks for clipping, not wrapping, and no overlap with the summary. Messages
are prose and must be readable at narrow widths, so they wrap. All rendering goes through
`TestBackend` snapshots (Principle II).

### E-16 — Unassigned Exited rows after a restart

**Decision**: `UnassignedList::observed` also discovers a listed pane that is **dead** and has no
record, as an Exited row (`found` takes the dead flag). Running panes are discovered as Working, as
before. A row stays only until Delete, as before.

**Rationale**: the clarification says that after a manager restart a held ended session with no
record "follows the 008 Unassigned rule and is Exited too". Today discovery skips dead panes
(`only_running_panes_are_discovered`), because with `remain-on-exit off` a dead pane could not stay
listed. With E-01, a session whose agent ends while no manager runs would stay held in the host and
be shown nowhere. The user could not view or delete it, and its memory would be kept until host
loss. Showing it as an Exited Unassigned row gives the user both actions (FR-015). The 008 test
`only_running_panes_are_discovered` changes to expect the dead pane as an Exited row.

**Alternatives considered**: leave dead unrecorded panes hidden. Rejected for the reason above.
Remove them automatically. Rejected: FR-011 forbids automatic removal, and the clarification says
"is Exited too", which means the row is shown.

### E-17 — Nothing is stored, logged, or kept after the view closes (FR-012, SC-007)

**Decision**: The rows live only in `Mode::FinalOutput` and are dropped when the mode changes. No
`Notice`, `SavedState` field, or `HostFailure.detail` carries them. `Gone` has no payload. The
existing `SavedState` type has no field that could hold them.

**Verification**: a unit test opens and closes the view and asserts that the saved bytes contain
no output text. An integration test (quickstart scenario B) greps `state.json` and the state
directory for a sentinel string that the fake agent printed. There is no log file to check.

### E-18 — Fakes for tests

**Decision**: `ScriptedHost` (`src/session_host/fake.rs`) gains:

- a `final_output` answer queue (`push_final_output`, which repeats the last answer, and defaults
  to `Gone`),
- a `detach` answer queue (`push_detach`, default `Ok(())`),
- `HostCall::FinalOutput(Handle)` and `HostCall::Detach(Handle)` in the recorded calls.

SC-002 ("zero input writes while the view is open") is asserted as: no `HostCall::SendText`,
`Create`, `Attach`, or `Remove` is recorded between opening and closing the view. The fake agent
scripts in `tests/common/mod.rs` gain a "print a line and exit with status N" body for the
real-tmux scenarios.

### E-19 — Budgets

**Decision**: Add one measured budget to `tests/budgets.rs`:
`final_output_view_opens_within_500_ms` (SC-001). It uses real tmux, a fake agent that prints 300
lines and exits, and times the key handling of Enter (including the `final_output` call) and the
first draw. SC-004 (back to the list within 500 ms) is a pure mode change with no host call. It is
covered by a unit test asserting that no host call happens on the detach key, and by the same
budget test timing the detach key.

### E-20 — Platform and dependencies

**Decision**: No new crate. No new `cfg(target_os)`. The tmux commands used (`remain-on-exit`,
`capture-pane -S -`, `display-message -p` with `pane_dead` and `history_size`, and `detach-client
-s`) all exist in tmux 3.x. They were verified on 3.3a in the container. The macOS CI job runs the
same integration tests against Homebrew tmux.

## Settled assumptions (recorded per constitution I)

| # | Assumption | Rejected alternative |
|---|---|---|
| A-E1 | Ctrl+C still quits the manager from the view and the messages (E-11). | Swallowing Ctrl+C there, which would break 003 FR-031 "quits from every screen except while attached". |
| A-E2 | A live pane under an Exited record reads as Gone (E-06). | Showing a running agent's screen as its "final output". |
| A-E3 | Dead panes with no record are shown as Exited Unassigned rows (E-16). | Leaving them held and invisible until host loss. |
| A-E4 | M-S-EXITED gets the new FR-016 text at every remaining caller, `p` included (E-13). | A second message for `p`. |
| A-E5 | A failed `detach-client` leaves the user in the client until they press the detach key (E-08). | Killing the session, which would destroy the output the user is about to read. |
| A-E6 | Output rows are kept up to the last 500, and each row up to 1000 characters (E-05). | Unbounded capture, which would let memory grow with `history-limit`. |
