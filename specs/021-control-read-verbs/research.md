# Research: Control Interface — List Sessions and Read Output

Phase 0 of [plan.md](./plan.md). The Technical Context had no `NEEDS CLARIFICATION` left after
the spec's clarify session; the decisions below settle every design question the spec left to
the plan. Code facts are cited as `path:line` at the time of writing (HEAD `ffb8c4d`).

## CR-01 Argument parsing

- **Decision**: a hand-written parser, `control::args::parse(args: &[OsString]) -> Invocation`,
  where `Invocation` is `Manager` (no arguments), `Ctl(CtlVerb::List)`,
  `Ctl(CtlVerb::Output { session: String })`, or `Usage`. `main.rs` reads `std::env::args_os()`
  once, skips `argv[0]`, and dispatches. Exactly these shapes are valid: `[]`, `["ctl", "list"]`,
  `["ctl", "output", <session>]`. A session argument that is not valid UTF-8 or is empty is
  `Usage`. `--help`, `-h`, `--version`, and every other form are `Usage` (C-15).
- **Rationale**: three fixed shapes do not justify `clap` (constitution VI: no new crate); a pure
  function is unit-testable without spawning the binary.
- **Alternatives considered**: `clap` (new dependency, rejected); keep ignoring arguments and
  read `ctl` from an environment variable (hidden interface, rejected by US5).

## CR-02 Order of the ctl branch relative to launch

- **Decision**: `main` parses arguments before `LaunchEnv::from_process()` is used by
  `run_launch`. The ctl branch builds its own `LaunchEnv` (only `HOME` matters) and resolves the
  folder with `platform::oxherd_home`. It never calls `run_launch`, `InstanceGuard::acquire`, or
  `store::load*`. `Usage` writes the text to stderr and returns `ExitCode::FAILURE` without any
  disk access.
- **Rationale**: launch step 3 takes the guard (held by the running manager, so it would fail) and
  step 4 requires a terminal (a script has none). FR-023 forbids both.
- **Alternatives considered**: a `run_launch` flag that stops after step 2 (still prepares and
  repairs the state folder, which a read-only client must not do).

## CR-03 Transport

- **Decision**: files in `~/.oxherd/control/requests/` and `~/.oxherd/control/responses/`, as
  required by FR-012. `StateLocation::new` (`src/store/mod.rs:941`) is the one place that joins
  `control`, `requests`, and `responses` onto the root. Writes go through
  `store::atomic::write_atomic(dir, "<id>.json", bytes, &mut no_hook)` (temp `<id>.json.tmp`,
  `0600`, fsync, rename, directory fsync).
- **Rationale**: reuses a proven crash-safe writer; a reader that only opens `<id>.json` names can
  never see a partial file.
- **Alternatives considered**: Unix socket (forbidden: FR-013, `tests/architecture.rs` rejects
  `UnixListener`); FIFO (blocks writers when no manager reads, and needs `mkfifo` through
  `rustix`, still a long-lived channel the spec rules out).

## CR-04 Where the file I/O lives

- **Decision**: `src/store/control.rs` holds every filesystem operation on the control folder:
  preparing folders, listing, reading with a cap, writing, deleting, expiring. `src/control/` is
  pure (types, parsing, document building, the client loop over a `Mailbox` trait).
- **Rationale**: `tests/architecture.rs` (`files_are_deleted_only_under_src_store_and_workspace_fs`)
  allows `remove_file` only under `src/store/` and in `src/workspace/fs.rs`. Keeping the pure
  part separate keeps it unit-testable with in-memory fakes.
- **Alternatives considered**: widen the architecture rule to `src/control/` (weakens an audited
  boundary for no gain).

## CR-05 Request id

- **Decision**: `RequestId` is `<pid>-<unix-nanos>-<4 hex random>` built from
  `std::process::id()`, the injected `Clock`, and the low bits of a `RandomState` hash; it is
  checked against `^[A-Za-z0-9-]{1,64}$`. The file name is the id; the manager treats any
  `requests/` entry whose name is not `<valid id>.json` or `<valid id>.json.tmp` as a bad name
  (C-2): it deletes it and records one failed `unknown` entry. Non-regular entries (directories)
  are skipped and never logged.
- **Rationale**: unique across processes (pid) and within a process (time + random); only safe
  characters, so a name can never escape the folder.
- **Alternatives considered**: UUID crate (new dependency); a counter file (needs a lock, which
  FR-023 forbids).

## CR-06 Request and answer formats

- **Decision**: request body `{"version": 1, "verb": "list"}` or
  `{"version": 1, "verb": "output", "session": "<arg>"}`; unknown fields are ignored. Answer body
  `{"version": 1, "id": "<id>", "ok": true, "document": {…}}` or
  `{"version": 1, "id": "<id>", "ok": false, "error": {"failed", "unchanged", "next", "detail"?}}`.
  The client prints `document` re-serialized as one compact JSON line plus `\n`, or renders
  `error` with the existing `UserMessage::render` to stderr. Full shapes are in
  [contracts/documents.md](./contracts/documents.md).
- **Rationale**: the error shape is the existing three-part message (constitution VII), so the
  manager writes it once and the client never invents text. `version` allows later fields.
- **Alternatives considered**: answer = the document only, errors by a separate file (two files
  per answer, two races).

## CR-07 Malformed requests

- **Decision**: the manager opens the file, reads at most 64 KiB + 1 byte, and classifies:
  more than 64 KiB, not UTF-8, not a JSON object, missing or non-string `verb`, `output` without
  a string `session` → *malformed* (answer error `malformed request`, entry verb `unknown`,
  reason `malformed_request`). A well-formed request with another verb → answer error
  `unknown verb "<verb>"` (verb text cut to 64 characters and control characters removed in the
  message), entry verb `unknown`, reason `unknown_verb`.
- **Rationale**: matches C-12 exactly; reading with `Read::take` bounds memory whatever the file
  size.
- **Alternatives considered**: `fs::read` then size check (reads an attacker-sized file into
  memory first).

## CR-08 Serving point and schedule

- **Decision**: new `App.next_control: Option<Duration>` and `SessionTiming.control_check`
  (default 500 ms). `App::tick` calls `self.serve_control(now, services)` first, before the
  `has_live_work` early return (`src/ui/mod.rs:1728`). `serve_control` runs when
  `next_control` is `None` or due, then sets `next_control = now + control_check`.
  `App::next_wake` (`src/ui/mod.rs:1671`) and `App::next_poll_wake` (used by the attached loop)
  include the control wake.
- **Rationale**: `tick` runs in every iteration of `run_with_screen` (`src/ui/mod.rs:4899`) for
  every `Mode` (overlays only change key handling and drawing) and in `wait_for_client`
  (`src/ui/mod.rs:4933`) every ≤ 50 ms while attached (C-13). Without the wake,
  `next_wake` is `None` with nothing live and the loop blocks in `event::read()` forever.
  Worst-case answer time: 500 ms schedule + host call time, inside the 2 s budget.
- **Alternatives considered**: a separate thread (state lives in `App`, which is not shared;
  would need locks); file-change notification (platform `cfg` code or a crate).

## CR-09 Serving order, batch size, exactly-once

- **Decision**: each check lists `requests/`, keeps valid `<id>.json` files, sorts by mtime then
  id (oldest first), and answers at most 16. For each: if `responses/<id>.json` already exists,
  the request is deleted without a second answer or entry; otherwise read → build answer → write
  answer atomically → delete request → record the entry. A failed answer write still records one
  failed entry (reason `answer_not_written`) and leaves the request for the next check.
- **Rationale**: answer-before-delete plus the "answer exists" check gives exactly one answer per
  request even if the manager stops between the two steps (FR-018).
- **Alternatives considered**: rename the request to `*.taken` before work (a third file state to
  expire, no stronger guarantee).

## CR-10 Expiry

- **Decision**: in the same check, any `requests/` or `responses/` file (including `*.tmp`) whose
  mtime is more than 60 s before `services.clock.now()` is deleted, without an answer and without
  a log entry (C-10, FR-019). Expiry runs before serving, so an expired request is never answered.
- **Rationale**: the injected clock keeps it testable (tests set mtimes with
  `File::set_modified`); 60 s is ≫ the 10 s client wait (A-6).
- **Alternatives considered**: a timestamp inside each file (unreadable for malformed files).

## CR-11 Client loop

- **Decision**: `control::client::run(verb, mailbox: &mut dyn Mailbox, timer: &dyn PollTimer,
  clock: &dyn Clock, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode`. Steps: prepare the
  folders (create `0700` when missing, P-A3), submit the request, then every 100 ms
  (`timer.sleep`) try `take_answer(id)` (read whole file, then delete it, FR-024) until
  `CTL_TIMEOUT` = 10 s on `timer.now()`. At the deadline: withdraw the request (NotFound is fine),
  try `take_answer` once more (C-11), else print *the manager is not running* and exit 1. An answer
  whose `id` does not match or that does not parse prints *the answer could not be read*, exit 1.
  A failed write to stdout (closed pipe) prints a message to stderr and exits 1.
- **Rationale**: `PollTimer` (`src/process.rs:184`) is the existing monotonic, injectable timer;
  `FakeTimer` advances on `sleep`, so the 10 s case runs instantly in unit tests (constitution II).
- **Alternatives considered**: watch with `inotify`/`kqueue` (crate or `cfg`); exponential
  back-off (no benefit at this scale).

## CR-12 List document source

- **Decision**: projects in `ProjectList.projects` order; each project's sessions in
  `SessionList::in_project` order (creation order, the order `App::list_order` uses, folding
  ignored); `missing` from `App.missing`; `tool` = `ToolId::as_str()` (`claude`, `antigravity`);
  `status` = `SessionStatus::as_str()`; `status_seconds` = `now − status::status_start(status,
  status_since, created_at, first_observed, now)` with `now` the injected wall clock in seconds
  (same call as `render.rs` `session_flags`), `null` when no source exists (P-A2); `location` from
  `Session::location()` and `Session.workspace` (P-A1). Unassigned: `UnassignedList::rows()` in
  their natural order, `name` = raw handle, `status_seconds = now − since`.
- **Rationale**: identical inputs to the main screen give the 100 % match of SC-001; a unit test
  compares the document to `render_lines` of the same `App`.
- **Alternatives considered**: reading `state.json` (FR-011 forbids; misses live statuses).

## CR-13 Output document source

- **Decision**: resolve the session (CR-14). Not Exited: one `host.screens(&[handle])` call;
  `Captured` → rows of that `ScreenText` (`source: "screen"`); `Failed` or handle missing from the
  map → C-8 error *the screen of <session> could not be read*. Exited (record or Unassigned):
  `host.final_output(&handle)`; `Held(rows)` → `source: "final"`; `Gone` → C-7 error *the final
  output of <session> is no longer available*. No retry.
- **Rationale**: the host already sanitizes rows (no escapes, `src/status/sanitize.rs`) and bounds
  them (500 rows × 1,000 chars), so C-9 holds without extra truncation; `serde_json` escapes the
  rest, so the document is always valid JSON.
- **Alternatives considered**: reuse `Observation.preview` (only a tail, not the visible screen).

## CR-14 Session-name resolution (C-6)

- **Decision**: `control::resolve::resolve(arg, &projects, &sessions, &unassigned) ->
  Result<Target, ResolveError>`. No `/`: every record whose name equals `arg` ignoring ASCII case,
  plus an Unassigned row whose handle equals `arg` exactly. With `/`: split at the last `/`;
  session part compared ignoring ASCII case; project part matches a project whose display name
  equals it ignoring ASCII case **or** whose `path` equals it exactly (after removing one trailing
  `/`). One match → `Target`; several → `Ambiguous(Vec<Candidate{project, session, path}>)`;
  none → `Unknown(arg)`.
- **Rationale**: session names never contain `/` (`src/sessions/name.rs`), so the last `/` always
  separates them; project paths are canonical absolute paths, so exact comparison is correct.
- **Alternatives considered**: case-folding paths too (Linux paths are case-sensitive; constitution
  IV's rule is about names, and the display-name branch already ignores case).

## CR-15 Activity-log entry

- **Decision**: `Entry::ControlRequest { verb: ControlVerb, session: Option<String>, outcome:
  ControlOutcome }` with `ControlVerb {List, Output, Unknown}` and `ControlOutcome {Ok,
  Failed(ControlFailure)}`, `ControlFailure {UnknownSession, AmbiguousSession, ScreenUnreadable,
  OutputGone, MalformedRequest, UnknownVerb, BadName, AnswerNotWritten}`. Encoded as kind
  `control_request` with fields `verb`, `session`?, `outcome`, `reason`?
  ([contracts/activity-log.md](./contracts/activity-log.md)). Recorded only by `App::serve_control`
  in `src/ui/mod.rs`. `session` is the argument exactly as given (escaped and cut by the existing
  encoder).
- **Rationale**: fixed reasons, no free text, so the type cannot hold screen text (architecture
  rule 17 keeps holding; no identifier named `Screen` is introduced under `src/activity/`).
- **Alternatives considered**: reuse `Entry::Failed` with a message (free text, privacy by
  convention instead of by type).

## CR-16 Testing approach

- **Decision**:
  - Pure unit tests: `control::args`, `control` (ids, request parsing incl. 64 KiB, UTF-8),
    `control::resolve`, `control::documents` (escaping round-trip with quotes, newlines, control
    and non-ASCII characters), `control::client` (fake `Mailbox` + `FakeTimer`: answer found,
    timeout at 10 s, late answer at the deadline, id mismatch, broken stdout).
  - `src/store/control.rs` tests on `tempfile` dirs: modes `0700`/`0600`, repair of wider modes,
    bad names, oldest-first, 16-per-check, expiry by `set_modified`, exactly-once after a crash
    between answer and delete.
  - `src/ui/mod.rs` `mod control` tests with `ScriptedHost`, `FakeTimer`, `SharedClock`,
    `MemoryLog`, `MemorySink`, and a `MemoryInbox`: Browse, every overlay `Mode`, attached loop via
    `ScriptedClient::after(n)`, 2 s budget, saved state untouched, one entry per request.
  - Binary tests in `tests/control_cli.rs`: argument forms and exit codes, `HOME` left untouched for
    usage, no-manager case (exit 1, message, no request left), end-to-end list/output against a
    manager running in a private tmux server with fake agents.
  - `tests/budgets.rs`: end-to-end answer ≤ 2 s on the main screen; the idle-CPU check re-run.
- **Rationale**: constitution II — deterministic time everywhere except the budgets file.
- **Alternatives considered**: an environment variable that shortens the 10 s timeout for binary
  tests (hidden interface; the unit tests already cover timing).
