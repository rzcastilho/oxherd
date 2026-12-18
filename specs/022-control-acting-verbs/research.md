# Research: Control Interface — Send Prompts, Start and Stop Sessions

Phase 0 of [plan.md](./plan.md). The Technical Context had no open unknowns left after
the spec's specify and clarify sessions (C-1 to C-23). The decisions below settle every design
question the spec leaves to the plan. Code facts are cited as `path:line` at the time of writing
(HEAD `9ee4f1f`). Decisions CR-01 to CR-16 of `specs/021-control-read-verbs/research.md` stay in
force unless a decision below replaces part of one.

## CA-01 Argument forms of the new verbs

- **Decision**: extend `control::args::parse` (`src/control/args.rs:36`) and `CtlVerb`
  (`src/control/args.rs:27`) with three variants:
  - `Send { session: String, prompt: String }` from exactly `["ctl", "send", session, prompt]`;
  - `Spawn { project: String, name: String, tool: Option<String>, isolation: bool, prompt: Option<String> }`
    from `["ctl", "spawn", project, name, options…]`;
  - `Stop { session: String }` from exactly `["ctl", "stop", session]`.
  The option loop of `spawn` is hand-written: it walks the tail after the two names; `--tool`
  and `--prompt` consume the next argument as their value whatever it starts with;
  `--no-isolation` takes no value. A repeated option, an option at the end without its value, an
  unknown argument starting with `-`, or any extra positional argument is `Usage`. Every
  argument must be valid UTF-8 (the whole list is already checked at `args.rs:37`). Empty
  `session`, `project`, or `name` is `Usage` (C-19). An empty `prompt` of `send` and an empty
  `--prompt` value are not `Usage`: they reach the manager, which refuses them with the prompt
  rules (C-4, C-20), so one place owns the prompt rules. `--tool` is passed as given; the manager
  maps it with `ToolId::parse` (`src/sessions/mod.rs:39`, exact case).
- **Rationale**: five fixed shapes and three options still do not justify `clap` (FR-025, no
  new crate). A slice pattern covers `send` and `stop`; a 20-line loop covers `spawn`.
  Positional prompt after the session name is taken as text even when it starts with `-`
  (spec edge case "prompt that looks like an option").
- **Alternatives considered**: `clap` (new dependency); accepting `--prompt=<text>` (a second
  spelling to document and test, no caller needs it); validating `--tool` in the client (the
  manager must check anyway, and C-9 makes an unknown tool a normal error, not usage).

## CA-02 Usage text

- **Decision**: `USAGE` (`src/control/args.rs:9`) becomes the exact text in
  [contracts/cli.md](./contracts/cli.md) §3. It lists the five verbs, the three `spawn` options,
  the naming forms, and the sentence "send answers when the session host accepted the input, not
  when the agent read it; confirm with oxherd ctl output <session>." (FR-008).
- **Rationale**: the usage text is the only help the command offers; the acceptance meaning of
  `send` must be visible to a script author (US6, A-3).
- **Alternatives considered**: a separate `ctl help` verb (an extra form, not in the spec).

## CA-03 Request shapes and the size limits

- **Decision**: `RequestVerb` (`src/control/mod.rs:83`) becomes a data-carrying enum:
  `List`, `Output { session }`, `Send { session, prompt }`, `Spawn { project, name, tool:
  Option<String>, isolation: bool, prompt: Option<String> }`, `Stop { session }`. The `Request`
  struct keeps `version` and holds the verb. JSON field names are in
  [contracts/documents.md](./contracts/documents.md) §1. `isolation` is a boolean field that
  defaults to `true` when absent, so `--no-isolation` maps to `"isolation": false`.
  Two constants replace `MAX_REQUEST_BYTES`: `MAX_REQUEST_BYTES = 65_536` keeps its meaning for
  `list`, `output`, `stop`, and unknown verbs; `MAX_ACTION_REQUEST_BYTES = 262_144` applies to
  `send` and `spawn`. `read_capped` (`src/control/mod.rs:172`) and `ControlDir::read`
  (`src/store/control.rs:153`) read at most `MAX_ACTION_REQUEST_BYTES + 1` bytes of any file
  (C-15). `Request::parse` rejects more than `MAX_ACTION_REQUEST_BYTES` at once, and, after it
  has read the verb, rejects more than `MAX_REQUEST_BYTES` for every verb except `send` and
  `spawn`. Field type errors (`prompt` not a string, `isolation` not a boolean, `tool` not a
  string) are `Malformed`; a `tool` string that names no tool is a normal error answer.
- **Rationale**: the manager cannot know the verb before reading; one read bound keeps the
  memory per request bounded at 256 KiB + 1 and a batch of 16 at about 4 MiB in the worst case.
- **Alternatives considered**: one 256 KiB limit for all verbs (C-15 keeps 64 KiB for the
  others); a streaming JSON reader that stops at the verb (`serde_json` would still buffer the
  value; no gain for 256 KiB).

## CA-04 Encoding the request on the client

- **Decision**: the client builds the request with `serde_json` (`Request::encode`,
  `src/control/mod.rs:126`), which writes non-ASCII as raw UTF-8 and escapes only `"`, `\`, and
  control characters. Before `submit`, the client checks the encoded length; above
  `MAX_ACTION_REQUEST_BYTES` it exits 1 with "the prompt is too large to send" and writes no
  request (C-19). Bound check: a prompt that obeys C-4 has at most 50,000 scalars; the worst
  case is 4 bytes per scalar (200,000 bytes) or 2 bytes per escaped `"`/`\`/`\n`/`\t`
  (100,000 bytes), plus under 1 KiB of other fields, so every valid prompt fits.
- **Rationale**: the client must not hand the manager a request it will refuse as malformed for
  a reason the caller can fix (C-19).
- **Alternatives considered**: `\u` escapes for non-ASCII (up to 12 bytes per scalar; breaks the
  256 KiB bound for valid prompts).

## CA-05 Prompt rules

- **Decision**: a new pure function `control::prompt::accept(raw: &str) ->
  Result<PromptText, PromptRefusal>` in `src/control/prompt.rs`:
  1. replace each `\r\n`, then each lone `\r`, with `\n`;
  2. remove every `\n` that comes after the last character that is not ` `, `\t`, or `\n`
     (spaces and tabs stay);
  3. call `PromptText::parse` (`src/sessions/prompt.rs:44`), which already refuses empty or
     whitespace-only text, more than `PROMPT_LIMIT` (50,000) scalars, and any control character
     other than `\n` and `\t`, in that order.
  `PromptRefusal` wraps `PromptTextError`; its message uses the existing `Display`
  ("is empty", "is longer than 50000 characters", "contains a control character"), which never
  quotes the text. `TrailingLineBreak` cannot occur after step 2.
- **Rationale**: one type, `PromptText`, already carries the invariants that the Quick prompt
  and the pending prompt rely on; the control interface only adds the line-ending normalisation
  that the editor does on paste (C-4 step 1) and refuses instead of silently dropping control
  characters.
- **Alternatives considered**: drop control characters like the editor (a caller cannot see a
  silent edit, C-4); put the normalisation in `src/sessions/prompt.rs` (it is a control-interface
  rule; the editor has its own input path).

## CA-06 Where the manager-side action code lives

- **Decision**: a new child module `src/ui/control_actions.rs` holds `impl App` blocks with
  three entry methods — `send_answer`, `spawn_answer`, `stop_answer` — each returning
  `(Answer, ControlOutcome)`, like `output_answer` (`src/ui/mod.rs:1822`). `serve_control`
  (`src/ui/mod.rs:1743`) gains three arms in its `match` (`src/ui/mod.rs:1776`). A child module
  of `ui` can read the private fields of `App`.
- **Rationale**: `src/ui/mod.rs` is 29,416 lines; adding the action glue there would make the
  largest file larger. `App` owns the in-memory state and is the only recorder of activity
  entries, so the serving must stay an `App` method (021 Structure Decision).
- **Alternatives considered**: a free-standing service in `src/control/` (would need mutable
  access to `App` internals through a new trait; large surface for no test gain); inline in
  `mod.rs` (file growth).

## CA-07 One set of rules: extracted cores

- **Decision**: the three main-screen actions are split into a UI-free core and a thin key-path
  caller. The cores return typed results and never touch `mode`, `selected`, folding, or notices;
  the key path maps the results to its existing notices and mode changes, so its behavior is
  unchanged.
  - **Send**: `check_prompt_target` (`src/ui/mod.rs:3585`) is already UI-free and is reused
    as is (its `PromptFailure` part; the control path ignores the UI line). A new
    `hold_prompt(target, prompt, services) -> Result<HoldSaved, PromptFailure>` is extracted
    from `hold_quick_prompt` (`src/ui/mod.rs:3616`); `deliver_prompt(target, &prompt, services)
    -> Result<(), HostFailure>` is extracted from the send part of `confirm_quick_prompt`
    (`src/ui/mod.rs:3518`). Both record the same activity entries as today (`PromptSent`,
    `PromptFailed`).
  - **Spawn**: `start_session` / `check_start` / `start_agent` (`src/ui/mod.rs:3773`, `:3861`,
    `:3891`) take a `StartSpec { tool: ToolId, isolated: bool, prompt: Option<PromptText> }`
    and an `Origin::{Screen, Control}` instead of `&SessionForm`. The key path builds the spec
    from the form. `Origin::Screen` keeps the unfold, `selected = Session(id)`, `mode = Browse`,
    and the `save_unconfirmed` notice; `Origin::Control` does none of them (C-3, FR-021).
    Workspace creation, rollback, and the records `WorkspaceCreated`, `SessionCreated`,
    `Failed{CreateWorkspace|CreateSession}`, `record_remaining(RollbackWorkspace, …)` are shared.
    `StartError::Workspace` no longer opens `Mode::CreateFailed` itself; the key path opens it
    from the returned error, and the control path turns it into an error answer (no recovery
    dialog, C-10).
  - **Stop**: `begin_stop(id, services) -> Result<StopBegun, StopRefusal>` is extracted from
    `stop_confirmed` (`src/ui/mod.rs:4486`), with `StopBegun::{Stopping, AlreadyStopping,
    Exited}` and `StopRefusal::{Ended, HostUnreachable(HostFailure), SignalFailed(String)}`.
    `begin_unassigned_stop(handle, services)` is extracted the same way from
    `request_unassigned` + `end_unassigned` (`src/ui/mod.rs:4141`, `:4176`) with `StopThen::
    MarkExited`. The cores keep the records `SessionStopped` and `Failed{StopSession}` and the
    `discard_held_prompt` call; the key path keeps `mode = Browse`, `dismiss_notices`, and the
    notices `session_exited`, `session_stopping`, `kill_failed`, `host_query`.
- **Rationale**: C-2 demands one set of rules. Extraction is the only way to share them without
  the UI side effects that C-3 forbids. The existing key-path tests in `src/ui/mod.rs` and
  `tests/quick_prompt.rs`, `tests/sessions.rs`, `tests/workspaces.rs` guard the refactor.
- **Alternatives considered**: save and restore `mode`, `selected`, `notices`, and folding around
  a call to the key-path methods (fragile: a missed field leaks, and a restored notice list can
  drop a notice raised by a background effect); duplicate the checks in the control module
  (two sets of rules, forbidden by C-2).

## CA-08 Order of checks for `send`

- **Decision**: (1) resolve the session (`control::resolve::resolve`, 021 C-6); (2) refuse a
  `Target::Unassigned` with `unassigned_session`; (3) prompt rules (CA-05); (4)
  `check_prompt_target` (stopping → exited → liveness); (5) Starting → `hold_prompt` (already
  held → refuse; save → `held`); otherwise `deliver_prompt` → `sent`. Only the first failure is
  reported.
- **Rationale**: the spec fixes the order only for `spawn` (C-21). Mirroring it — target name
  first, then the prompt, then the state checks — means a bad prompt never costs a host query,
  and an unknown name is reported before anything about the text.
- **Alternatives considered**: state checks before the prompt rules (asks the host for a request
  that would be refused anyway).

## CA-09 Order of checks for `spawn`

- **Decision**: exactly C-21: (1) `resolve_project` (CA-10); (2) prompt rules when `prompt` is
  present, including an empty value (C-20); (3) `dir_state` (`src/projects/availability.rs:23`):
  `Missing` inserts into `App.missing` and refuses with `project_missing`; `Inconclusive`
  refuses with `project_missing` and the OS reason; (4) tools: `services.tools.installed()`
  empty → `tool_unavailable` "no agent tool is installed"; `--tool` given → `ToolId::parse` and
  membership in the installed list, else `tool_unavailable` listing the installed values;
  absent → `settings.default_tool` when installed, else the first installed tool (the
  `SessionForm::with_tool` rule, `src/ui/form.rs:120`); (5) `sessions.live_count() >=
  settings.session_limit` → `session_limit`; (6) `validate_session_name`
  (`src/sessions/name.rs:40`) over the names in the project → `invalid_name`; (7) isolation
  decision (CA-11) and `start_session` with `Origin::Control`.
  Steps 3 and 4 record `Failed{CreateSession}` like `check_start` does today, so the log matches
  the main screen (SC-001). Steps 1, 2, 5, 6 record only the control entry, as the main screen
  records nothing for them.
- **Rationale**: the spec fixes this order; it makes the limit win over a bad name (US2-12).
- **Alternatives considered**: reuse the form's order (name before limit; contradicts C-21).

## CA-10 Project resolution

- **Decision**: a new `control::resolve::resolve_project(argument, &ProjectList) ->
  Result<ProjectId, ProjectResolveError>` beside `resolve`. A project matches when its display
  name equals the argument ignoring ASCII case, or its path equals the argument with one
  trailing `/` stripped, compared by `PathKey::of` (`src/projects/mod.rs`, letter case ignored)
  — the predicate inlined at `src/control/resolve.rs:72`, which is moved into a shared private
  function so both resolvers use it. The 021 predicate compares the path exactly
  (`project.path == directory`); the shared function replaces that with `PathKey`, so the 021
  `<project>/<session>` form also ignores case in its directory part, and the 021 test
  `a_directory_is_compared_exactly_not_ignoring_case` is replaced by one asserting that
  `/HOME/u/src/api/docs` resolves. `ProjectResolveError::{Unknown { argument }, Ambiguous {
  argument, paths }}` lists every candidate path.
- **Rationale**: C-8 says "as in 021 C-6"; sharing the predicate keeps the two forms identical.
  Constitution IV requires path handling to treat names differing only by letter case as the
  same name; `PathKey` is the rule the project list already uses for duplicates (research P-07),
  so a path that registration treats as the same project resolves to that project.
- **Alternatives considered**: path canonicalisation (`fs::canonicalize`) — touches the disk in a
  pure resolver and differs from the 021 rule.

## CA-11 Isolation for `spawn`

- **Decision**: `isolated = request.isolation && settings.default_isolation &&
  matches!(services.workspaces.availability(path), Availability::Available { .. })` — the same
  pre-selection as `SessionForm::with_isolation(..).with_isolated_default(..)`
  (`src/ui/form.rs:112`, `:128`). `--no-isolation` (`isolation: false`) always runs in the
  project directory. `has_uncommitted` is not called (it only feeds a form note). A failed
  `WorkspaceGateway::create` is an error answer `workspace_failed` with the `CreateFailure`
  lines as detail and nothing else; no fallback to the project directory (C-10).
- **Rationale**: C-10 equates the control default with what the form would pre-select.
- **Alternatives considered**: isolation on whenever available, ignoring the user's default
  (would differ from the form).

## CA-12 `stop` outcomes and the Unassigned rule

- **Decision**: for a record: Exited (`!status.is_live()`) → `session_ended`; in `stopping` →
  `already_stopping` (success); liveness `Ended` → mark Exited, record `SessionStopped`,
  outcome `exited` (success); liveness `Unknown` → `host_failed`; `Alive(pid)` → hang-up
  signal; ok → `Stopping::requested(…, StopThen::MarkExited)`, discard a held prompt, outcome
  `stopping`; signal error → `signal_failed`. For an Unassigned row: in `unassigned_stops` →
  `already_stopping`; status Working → the same steps over `UnassignedStop`; any other status →
  `session_ended`. No confirmation is asked (C-13).
- **Rationale**: identical to the stop key (`stop_confirmed`, `request_unassigned`), with the
  confirmation removed and the notices replaced by outcomes.
- **Alternatives considered**: answer only when the session has ended (blocks the serving loop
  for up to 7 s; contradicts C-13).

## CA-13 Answer documents

- **Decision**: three new documents in `src/control/documents.rs`, each with `version: 1`:
  `SendDocument { session, delivery: "sent" | "held" }`, `SpawnDocument { session, project,
  project_path, tool, location, prompt_pending }`, `StopDocument { session, outcome:
  "stopping" | "already_stopping" | "exited" }`. `session` is `<project display name>/<name>`
  for records and the handle for Unassigned rows; `location` reuses `documents::Location`
  (`src/control/documents.rs:62`, `Location::of` at `:155`). Exact JSON in
  [contracts/documents.md](./contracts/documents.md).
- **Rationale**: the same `session` form as the `output` document (`OutputDocument::of_record`),
  so a caller can pass it back to `ctl output`; `project_path` lets the caller build the
  unambiguous `<project directory>/<name>` (C-12).
- **Alternatives considered**: returning the whole list document (large; the caller can run
  `ctl list`).

## CA-14 Error messages and `unchanged`

- **Decision**: new `ErrorMessage` builders in `src/control/mod.rs`, one per failure code, with
  texts fixed in [contracts/cli.md](./contracts/cli.md) §4. `unchanged` is
  `nothing was sent` for `send`, `nothing was created` for `spawn`, `the session is unchanged`
  for `stop`, and, for a workspace failure with leftovers, the `CreateFailure` sentence that
  names what remains (FR-014). Detail lines come from existing builders where the main screen
  has them (`CreateFailure::lines`, `Unavailable::reason_line`, `HostFailure.detail`, OS error
  text). No builder takes prompt text; the prompt refusal names only the rule.
- **Rationale**: every failure says what happened, what was left unchanged, and what to do next
  (Constitution VII); prompt text never appears (FR-024).
- **Alternatives considered**: the 021 constant `nothing was changed` for all (too vague for an
  action a caller may retry).

## CA-15 Client timeout for actions

- **Decision**: `CtlVerb::acts(&self) -> bool` is true for `send`, `spawn`, `stop`. In
  `give_up` (`src/control/client.rs:70`), after `withdraw` and the last look, an action prints
  `error: the manager did not answer` / `unchanged: the action may still have been carried out`
  / `next: run oxherd ctl list to check, then run the command again if needed`; a read keeps
  `the manager is not running` (FR-009, US6-6).
- **Rationale**: a manager that read the request may have acted before stopping (C-17).
- **Alternatives considered**: a separate "status" verb keyed by request id (repeat-safe keys are
  out of scope).

## CA-16 Activity-log entries

- **Decision**: `ControlVerb` (`src/activity/mod.rs:85`) gains `Send`, `Spawn`, `Stop`
  (`"send"`, `"spawn"`, `"stop"`). `ControlFailure` (`src/activity/mod.rs:121`) gains the codes
  in [contracts/activity-log.md](./contracts/activity-log.md) §1. The session-name rule failure
  is `invalid_name`, not `bad_name`, because `bad_name` already means a request file with a bad
  name (021). The `session` field of `spawn` is `"<project argument>/<name argument>"`.
  The entries of the shared cores (`PromptSent`, `PromptFailed`, `SessionCreated`,
  `WorkspaceCreated`, `SessionStopped`, `Failed{…}`) are written as on the main screen, before
  the control entry of the same request.
- **Rationale**: C-16 and FR-023; one code per meaning.
- **Alternatives considered**: reusing `bad_name` (one code, two meanings).

## CA-17 Effects that may still raise notices

- **Decision**: two shared helpers can push a notice when a save fails: `discard_held_prompt`
  (`src/ui/mod.rs:4852`) and `mark_exited` → `apply_tick` → `raise_save_status_failed`. They are
  kept as they are. A held-prompt save that commits but cannot be confirmed
  (`AppliedUnconfirmed`) answers `held` and pushes no notice from the control path.
- **Rationale**: these notices report that saved state no longer matches the screen — a store
  health condition the user must learn about whoever asked, raised by the poll loop as well, and
  deduplicated. They are later effects in the sense of C-22, not the served action's own failure.
- **Alternatives considered**: a quiet variant of `apply_tick` (would hide a saved-state failure
  from the only person who can fix it).

## CA-18 Serving order, races, and the session limit

- **Decision**: no new mechanism. `serve_control` already serves up to 16 requests oldest first,
  one at a time, inside `App::tick`, on one thread. Each action sees the state the previous one
  left: two `spawn` with the same name → second gets `invalid_name` (taken); one place left under
  the limit → second gets `session_limit`; `stop` then `send` → `send` gets `session_stopping`.
- **Rationale**: FR-016 and SC-003 follow from serial serving; no lock is needed.
- **Alternatives considered**: none needed.

## CA-19 Serving time and the 2 s budget

- **Decision**: actions run inside the existing 500 ms control check. A `spawn` with a workspace
  runs `git worktree add` synchronously, as the form does. Tests prove the 2 s budget with
  `FakeTimer` for every verb, and `tests/budgets.rs` adds one end-to-end `spawn --no-isolation`
  and one `send` against a private tmux server.
- **Rationale**: A-5 accepts that an unusually slow repository falls under C-17.
- **Alternatives considered**: a worker thread for workspace creation (concurrency in `App`; the
  form does not need it).

## CA-20 At most once when the answer cannot be written

- **Decision**: when `ControlInbox::answer` fails for an action verb, `serve_control` calls a new
  `ControlInbox::discard(id)` (`src/store/control.rs`; `MemoryInbox` mirrors it) that deletes the
  request file, and records `answer_not_written`. Reads keep the 021 behavior (request stays,
  retried at the next check).
- **Rationale**: retrying a read is harmless; retrying a `send` would type the prompt twice, and
  retrying a `spawn` would turn success into "name taken". The client's action timeout message
  already says the action may have been carried out (C-17).
- **Alternatives considered**: remember answered ids in memory (lost on manager restart, and
  grows); keep 021 behavior for actions (duplicate side effects).

## CA-21 Testing approach

- **Decision**: unit tests for `args`, `prompt`, `resolve_project`, request parsing, documents,
  and the client in `src/control/`; serving tests in `src/ui/control_actions.rs` (`#[cfg(test)]`)
  with `services_with_inbox`, `ScriptedHost` (`src/session_host/fake.rs`), the fake workspace
  gateway (`src/workspace/fake.rs`), `FakeTimer`, `SharedClock`, `MemorySink`, `MemoryLog`;
  binary tests in `tests/control_cli.rs` with `TempEnv`, `FakeAgentDir`, a private tmux server,
  and a temporary git repository. Every acceptance scenario maps to a test in
  [quickstart.md](./quickstart.md) §3.
- **Rationale**: Constitution I and II; A-10.
- **Alternatives considered**: none.
