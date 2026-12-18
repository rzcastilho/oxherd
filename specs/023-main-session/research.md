# Research: Main Session — An Always-On Agent That Manages the Others

Phase 0 of [plan.md](./plan.md). After the spec's specify and clarify sessions (C-1 to C-32), the
Technical Context had no open unknowns. The decisions below settle every design question the
spec leaves to the plan. Code facts are cited as `path:line` at HEAD `d2c2b94`. The decisions of
`specs/021-control-read-verbs/research.md` (CR-*) and `specs/022-control-acting-verbs/research.md`
(CA-*) stay in force unless a decision below replaces part of one.

## MS-01 In-memory model: a separate `MainSession`, not a `Session` record

- **Decision**: add `pub struct MainSession { tool: ToolId, status: SessionStatus,
  status_since: Option<u64>, created_at: u64 }` in the new module `src/main_session.rs`. `App`
  holds it as `pub main: Option<MainSession>` in `src/ui/mod.rs:1378`. `None` means that no Main
  row is shown. The handle is not stored: it is always `Handle::main()` (MS-02).
- **Rationale**: a `Session` record must name a registered project (`validate_sessions`,
  `src/store/mod.rs:446-451`), and its handle must equal `oxherd-{id}` (`:480-485`). Records also
  feed `SessionList::live_count` (the limit, `src/sessions/mod.rs:255`), `SessionCounts`
  (`src/session_counts.rs:34`), the `list` document (`src/control/documents.rs:91-107`), and the
  activity entries for status changes (`record_status_changes`, `src/ui/mod.rs:5037`). Keeping
  Main out of `SessionList` makes C-4 and C-30 hold by construction, not by many filters.
- **Alternatives considered**: a `Session` with a sentinel project id. This needs an exception
  in every one of the places above, and one missed exception breaks C-4. A `ProjectId` for a
  hidden "main" project was rejected for the same reason, and because the project would also
  appear in project checks (feature 010).

## MS-02 The fixed handle

- **Decision**: `pub const MAIN_HANDLE: &str = "oxherd-main";` and `Handle::main() -> Handle` in
  `src/session_host/mod.rs`, next to `Handle::of` (`:48`). It is the only place in production
  code where the literal is written. A new rule in `tests/architecture.rs` enforces this.
- **Rationale**: `Handle::of(id)` is `oxherd-{digits}` (`:48-50`), so `oxherd-main` cannot
  collide with a project session handle. A single constant lets `src/control/` (MS-14),
  `src/sessions/unassigned.rs` (MS-05) and `src/launch.rs` (MS-06) use the same name.
- **Alternatives considered**: a configurable handle. No requirement needs it, and C-3 depends
  on a fixed name.

## MS-03 Saved state: version 15, top-level record, new setting

- **Decision**:
  - `CURRENT_VERSION` goes from 14 to 15 (`src/store/mod.rs:36`).
  - `SavedState` (`:53-62`) gains the field `main_session: Option<StoredMain>`, written as `null`
    when there is no record. It uses `present_or_null`, like the other nullable fields (`:181`).
  - `StoredMain` has the fields `{ tool: String, status: String, status_since: Option<u64>,
    created_at: u64 }`.
  - `StoredSettings` (`:68-82`) and `Settings` (`src/settings.rs:13-31`) gain
    `main_session: bool`, which defaults to `true`.
  - `load()` (`:595-741`) adds `insert_main_session_defaults` for `found <= 14` in the catch-all
    arm (`:725-739`). The function sets `settings.main_session = true` with
    `entry().or_insert`, and sets `main_session = null` at the top level. This follows the v13→v14
    pattern (`insert_animation_default`, `:745-751`).
  - A v15 file must hold both fields, as v14 must hold `animation`.
  - Validation of `StoredMain`: `tool` must parse with `ToolId::parse` and pass `accepts_tool`
    for version 15. `status` must be a known status name. When either check fails, the record is
    dropped with no notice and the host decides (C-3). The rest of the file is not rejected.
  - Newer files (≥ 16) keep `LoadOutcome::Newer` (`:622`), and the file is left unchanged.
  - Writes keep going through the existing atomic `StateSink` path.
  - The record is written only when it changes: at create, at a status change, and when a reused
    session gets its tool recorded (C-27). When the setting is off, the record is kept unchanged.
- **Rationale**: FR-020 and C-18 require the record to sit outside the project session list.
  An absent-field-is-error policy for current-version files is how the store finds damaged
  files today. A bad main record only costs a re-detection from the host, so dropping it is
  safer than rejecting the whole file and moving it aside.
- **Alternatives considered**:
  - Storing the handle: it is constant, so storing it adds a field that can only be wrong.
  - Rejecting the whole file on a bad main record: it would move every project and session
    aside for a field the host can rebuild.
  - Removing the record when the setting is off: the record is harmless, and the next launch
    with the setting on uses the host anyway.

## MS-04 Main folder location and preparation

- **Decision**: `StateLocation` (`src/store/mod.rs:928-962`) gains `main: PathBuf =
  root.join("main")`. The folder is not prepared at launch. It is prepared only when a main
  session is created (MS-08), by the existing private `prepare` (`:986-1011`): it is created with
  mode `0700`, the `0o077` bits are cleared on an existing folder, and the W+X access is checked.
  A failure is a typed `MainFolderError { path, source }` and never a `LaunchError`.
- **Rationale**: the rule "`.oxherd` only in `platform.rs`" (`tests/architecture.rs:476`) and
  the placement of `state/` and `control/` in `StateLocation` both say where the path belongs. C-23
  says that nothing in the folder is touched when a running session is reused. Preparing the
  folder at launch would touch its mode.
- **Alternatives considered**: a new path function in `platform.rs`. The subfolders do not live
  there today. Preparing the folder at every launch was rejected because it breaks C-23.

## MS-05 Never Unassigned

- **Decision**: `UnassignedList::observed` (`src/sessions/unassigned.rs:32-60`) skips any listed
  name equal to `MAIN_HANDLE`. The check goes in `claimed()` (`:154-159`), which then returns
  `true` for the main handle. It applies whether the setting is on or off, and whether or not a
  main record exists.
- **Rationale**: both callers inherit it: launch (`src/launch.rs:480`) and the periodic tick
  (`src/ui/mod.rs:2185`). C-3, C-15, C-32 and SC-012 all require "never Unassigned". The
  control resolver matches Unassigned handles exactly (`src/control/resolve.rs:85-97`), so
  `output oxherd-main` then fails with `unknown_session` without any extra code (C-16).
- **Alternatives considered**: filtering at render time. The `list` document and the resolver
  would still see the row.

## MS-06 Launch: classify `oxherd-main` from the one liveness call

- **Decision**: `reconcile_sessions` (`src/launch.rs:454-515`) already calls `host.liveness()`
  exactly once. That is enforced by `the_host_is_asked_once_even_when_no_session_is_live`
  (`:1715`). The same `Liveness` is passed to the new pure function `main_session::plan_launch(
  liveness, record, setting, installed, default_tool, now) -> LaunchPlan`, with these variants:
  - `Off { live_notice: bool }`: the setting is off. The notice is raised when
    `state_of(main) == Alive` (C-32).
  - `Reuse(MainSession)`: the main pane is alive. Its tool comes from the record, or from C-5
    when there is no record (C-27). The status is `Starting` until the first observation
    classifies it.
  - `Create { replace: bool }`: the main session is absent, or its pane is dead (C-24). With
    `replace`, the dead session is removed first.
  - `NoTool`: no tool is installed (C-5). Exactly one notice is raised. When a live
    `oxherd-main` exists, it is still left alone and not listed (P-A3).
  - `HostUnknown`: `Liveness::Unknown`. Nothing is created this launch, and no row is shown. The
    existing host-query notice already reports the failure (P-A4).

  `run_launch` stores the plan in `App.main_start: Option<MainStart>` for a create, or sets
  `App.main` for a reuse. It does not call `host.create` itself.
- **Rationale**: one listing decides everything, so launch stays at one host query (FR-023).
  Keeping the decision pure makes it table-testable without a host (Constitution II).
- **Alternatives considered**: a second `has-session` query, which is an extra host call and
  breaks the existing test; creating inside `run_launch`, rejected in MS-07.

## MS-07 The create runs after the first frame

- **Decision**: `App::tick` (`src/ui/mod.rs:2062`) takes `self.main_start` (a one-shot) and runs
  `start_main` before the poll. `next_wake` (`:1762`) is always `Some`, because the control wake
  (`:1794`) is always due. So the first tick follows the first draw at once.
- **Rationale**: FR-023 says that starting the main session must not block the first screen. A
  tmux `new-session` plus five small file writes take tens of milliseconds, but they run after
  the screen is up. The existing launch tests that assert `host.calls() == [Liveness]` stay
  valid, because `run_launch` does not create anything.
- **Alternatives considered**: a background thread (the crate is single-threaded by design);
  creating in `run_launch` (it blocks the first frame and breaks the one-call test).

## MS-08 The create sequence and "nothing partial"

- **Decision**: `App::start_main(origin, services)` runs these steps in order. It is used at
  launch (`Origin::Launch`) and for a restart from Exited (`Origin::Restart`).
  1. Choose the tool: `main_session::choose_tool(settings.default_tool, installed)`, which is
     the default tool when installed, else the first installed tool (the same rule as
     `spawn_answer`, `src/ui/control_actions.rs:224-233`). If no tool is installed, raise the
     notice `no_tool` and stop.
  2. Prepare the folder (MS-04).
  3. Write the managed files `CLAUDE.md` and `AGENTS.md` atomically
     (`store::write_atomic`, `src/store/atomic.rs:27`, mode `0600`). Then write the tool's
     permission file, if any (MS-10), atomically, after preparing its parent folder (`.claude/`,
     `0700`).
  4. Write each kept file (`POLICY.md`, `LEARNINGS.md`) only when it is missing (MS-09).
  5. If the host lists a dead `oxherd-main` (C-24), call `host.remove(Handle::main())`.
  6. Call `host.create(CreateRequest { handle: Handle::main(), program: <tool path>, dir:
     location.main, size, hint, detach, theme, env_names })`, the same shape as `start_agent`
     (`src/ui/mod.rs:4070-4202`).
  7. Set `App.main = Some(MainSession { status: Starting, .. })` and save the state. If the save
     does not commit, kill the pid and remove the handle, as `start_agent` does. Then raise one
     notice and clear `App.main`, so no row is shown (C-31). On a restart, the row stays Exited.

  A failure in steps 2 to 6 raises one `NoticeKind::MainSession` notice, which says what failed
  and what to do next. No session is left in the host, and no record is saved. Files written in
  step 3 or 4 before a later failure are complete files, never half-written ones: each one is
  either the old content or the new content. They hold only fixed text and the program path
  (FR-017).
- **Rationale**: the files go first, so the agent reads them on its first turn. The host comes
  after the files, so a folder failure never leaves a session behind (C-7). The save comes last,
  as for project sessions, so a record never names a session the host does not have.
- **Alternatives considered**: creating the session first and writing the files afterwards (the
  agent may start before its instructions exist); rolling back written files on a later failure
  (deletion outside `store/` is forbidden, and complete files are harmless).

## MS-09 Kept files: write only when missing, without a race

- **Decision**: the new `store::main_folder::write_if_missing(dir, name, bytes)` writes a temp
  file (`create_new`, `0600`, write, fsync). It then publishes the file with
  `std::fs::hard_link(temp, final)`, which fails with `AlreadyExists` when the file exists, and
  removes the temp file in both cases. Then it fsyncs the folder. `AlreadyExists` is success, and
  nothing is written.
- **Rationale**: `link` is atomic and never replaces a file on Linux or macOS, so the
  developer's `POLICY.md` and the agent's `LEARNINGS.md` notes survive even if they appear
  between the check and the write (FR-014). Removing the temp file is a deletion, which is
  allowed under `src/store/` (`tests/architecture.rs:211`).
- **Alternatives considered**: `exists()` then `write_atomic` (a check-then-act race); `rename`
  with `RENAME_NOREPLACE` (Linux-only `renameat2`; macOS needs `renamex_np`, so a `cfg` split);
  `OpenOptions::create_new` written in place (a crash mid-write leaves a half-written file,
  which breaks FR-017).

## MS-10 The permission list belongs to the adapter

- **Decision**: add a method to `AgentTool` (`src/adapters/mod.rs:21-39`):
  `fn folder_permissions(&self, oxherd: &str) -> Option<FolderFile>`, where
  `FolderFile { path: &'static str, text: String }`.
  - **Claude Code** returns `.claude/settings.json`, holding the JSON of
    [contracts/main-folder.md](./contracts/main-folder.md) §5. `permissions.allow` lists the rules
    `Bash(<oxherd> ctl list:*)` and `Bash(<oxherd> ctl output:*)`. `permissions.ask` lists the
    rules `Bash(<oxherd> ctl spawn:*)` and `Bash(<oxherd> ctl stop:*)`. No rule names `send`
    (C-14, A-4). The JSON is built with `serde_json`, so a path with quotes, spaces or non-ASCII
    characters stays valid.
  - **Antigravity** returns `None`.
  - The fake adapter returns a recognisable fixed file, so tests can check that the file is
    written.

  The method is pure: it does no I/O, as rule 10 requires
  (`tests/architecture.rs:230`). `store::main_folder` writes the result.
- **Rationale**: Constitution V puts per-tool knowledge in one adapter. Rule 12
  (`tests/architecture.rs:271`) forbids naming `ClaudeCode` outside `adapters/`,
  `sessions/mod.rs`, `ui/testing.rs` and `control/args.rs`. A trait method avoids a `match` on
  the tool elsewhere. The file is in the main folder, which the manager owns. It is not the
  tool's own configuration (C-29; see Complexity Tracking).
- **Alternatives considered**: `.claude/settings.local.json`. Claude Code reads both files. The
  shared name is the one the source names (`main-session.md` §2), and the folder is not a
  repository, so "local" has no meaning there. Writing user-level settings was rejected, because
  C-14 forbids it.
- **Known limit**: Claude Code matches a `Bash(...:*)` rule by command prefix. If the agent quotes
  the program path, for example because the path holds a space, the allow rule does not match
  and Claude Code asks. This fails safe, because it asks rather than allows. The `:*` form is the
  documented prefix syntax. If a later Claude Code version changes the rule grammar, the result
  is again a question, never a silent allow, and the fix is in one adapter.

## MS-11 Instruction file text

- **Decision**: `main_session::instructions(oxherd: &Path) -> String` renders the fixed text of
  [contracts/main-folder.md](./contracts/main-folder.md) §3. The text has these parts:
  - the role;
  - the order to read `POLICY.md` and `LEARNINGS.md` first;
  - the five commands, each with one example, using the program path in a code span;
  - the statement that `send` means "accepted by the host", to be confirmed with `output`;
  - the developer-only actions: deleting sessions or workspaces, merge, rebase and push;
  - the note that `spawn` and `stop` may ask for approval.

  `CLAUDE.md` and `AGENTS.md` get the same bytes. `policy_default()` and `learnings_header()`
  return the kept-file texts (§4). The path is written with `Path::display()` after a UTF-8
  check. A path that is not UTF-8 makes the create fail with a notice (P-A6).
- **Rationale**: one pure function gives byte-for-byte equality of the two files (US3-1) and
  makes golden tests easy. A code span keeps spaces readable, and the path round-trips because no
  escaping is applied inside a code span. A path that holds a backtick is written with a longer
  fence, following CommonMark.
- **Alternatives considered**: a template file shipped next to the binary (delivery must be a
  single binary, Constitution VII); different text per tool (C-10 requires the same text).

## MS-12 The running program's path

- **Decision**: `LaunchEnv` (`src/launch.rs:42-55`) gains `program: Option<PathBuf>`.
  `LaunchEnv::from_process()` (used in `src/main.rs:66`) fills it from
  `std::env::current_exe()`. Tests inject a fixed path. A `None` value, from an unreadable
  `/proc/self/exe` or similar, makes every create fail with a notice that says the manager's own
  path is unknown (P-A6).
- **Rationale**: no production code calls `current_exe` today (only `src/search_path.rs:96`, a
  test). Rule 21 forbids `args_os` and `env::args` outside `main.rs`, but `current_exe` is
  allowed. Reading the path once at launch, and injecting it, keeps tests deterministic.
- **Alternatives considered**: `argv[0]` (it may be relative or a bare name found on `PATH`);
  resolving `oxherd` on `PATH` (it may be a different build).

## MS-13 Live status, polling and the host watch

- **Decision**:
  - `App::has_live_work` (`src/ui/mod.rs:1741`) is also true while the main session is live.
  - `HostWatch.live_at_last_check` also counts a live main session (launch, `:2219-2224`).
  - `App::observe` (`:2279`) appends `Handle::main()` to the single `host.screens(&handles)`
    call. It classifies Main with the adapter of its tool, through the same `status::observe`
    and `step`, and records a change in `App.main`.
  - `state_of(main) == Ended` sets Exited.
  - A status change saves the main record. It writes no activity entry (C-30), and it is not
    passed to the bell or to the project counts (C-20, A-7).
  - Unknown output resolves to Working (Constitution V, C-27).
- **Rationale**: the same detection as other sessions (C-8), with no extra host query. One
  `screens` call stays one call.
- **Alternatives considered**: a separate poll for Main (an extra host call each tick).

## MS-14 Control: refuse `oxherd-main` before resolution

- **Decision**: in `send_answer` (`src/ui/control_actions.rs:39`, before `:52`) and
  `stop_answer` (`:356`, before `:368`), check `if session.eq_ignore_ascii_case(MAIN_HANDLE)`. The comparison
  ignores ASCII case, like bare-name resolution (`src/control/resolve.rs:92`), so names that
  differ only by case get the same result (Constitution IV, C-26). On a
  match, return a failed answer with `ControlFailure::MainSession` and
  `ErrorMessage::main_session_send()` or `main_session_stop()` (texts in
  [contracts/cli.md](./contracts/cli.md) §2). The existing `serve_control` path
  (`src/ui/mod.rs:1868-1894`) writes the failed control entry, with reason `main_session`
  (`as_str`, `src/activity/mod.rs:157`). The client exits 1 for every failed answer
  (`src/control/client.rs:137-140`). `list`, `spawn` and `output` are unchanged.
- **Rationale**: the check runs before resolution, so `api/oxherd-main` still resolves as in
  022, and the refusal holds whether or not Main runs (C-26). The fixed reason code keeps the log
  free of free text (Constitution VI).
- **Alternatives considered**: refusing in the client (the activity entry must be written by
  the manager, which owns the log); an exact, case-sensitive match (rejected: `OXHERD-MAIN`
  would resolve to a project session named `oxherd-main` while `oxherd-main` is refused,
  Constitution IV).

## MS-15 The pinned row in every layout

- **Decision**:
  - `ListRow` (`src/ui/mod.rs:1349`) and `Selected` (`:1340`) gain the variant `Main`. When
    `App.main.is_some()`, `visible_rows` (`:3122`) and `display_rows` (`:3153`) put it first.
    Folding never touches it.
  - Compact and Framed (`render_rows`, `src/ui/render.rs:2274`) draw it with a new
    `main_parts`. It uses the session marker and status symbol of `session_parts` (`:2492`), and
    the fixed label `Main`.
  - TwoPane (`draw_two_pane`, `:1702`): `sidebar_entries` (`:1420`) gains a first entry `Main`
    (the entry type becomes a small enum, `Sidebar::{Main, Project(id), Unassigned}`). With that
    group selected, the Sessions pane shows one card. `left_press` (`src/ui/mod.rs:2819-2822`)
    accepts the Main sidebar entry.
  - The "empty list" checks (`render.rs:247, 911, 1148`; `summary_state` `:1960`) count the Main
    row as a row, but `BrowseEmpty` keeps showing how to add a project when no project exists
    (spec edge case).
  - The initial selection is unchanged (A-10).
- **Rationale**: in Compact and Framed the row comes for free from `display_rows`. TwoPane needs
  an explicit place, and a first sidebar entry is the closest match to "pinned above all
  projects".
- **Alternatives considered**: a Main card at the top of every project's pane (it appears many
  times and is not "one row"); leaving TwoPane without Main (breaks FR-007).

## MS-16 Keys and mouse on the Main row

- **Decision**:
  - **Enter or double-click** (`request_attach`, `:4206`): when Main is live, including
    Starting, it sets `Effect::AttachMain`, a new variant of `Effect` (`:1329`) handled by
    `perform` like `AttachUnassigned`. When Main is Exited, it calls `start_main(Restart)`.
    The final output is never shown (C-31).
  - **Stop** (`request_stop`, `:4287`) and **Delete** (`request_delete_or_remove`, `:4313`): on
    `Selected::Main`, they push `Notice::main_session_kept(bindings)`. No mode change and no
    confirmation (C-13). The mouse has no stop or delete gesture today (`left_press` only;
    right and middle clicks clear the click), so the same rule covers mouse use.
  - **Quick prompt** on Main: see P-A2.
  - **Fold**: does nothing on Main.
  - **New session** with Main selected: opens no form, and the status line says to select a
    project. This is the same as on an Unassigned row today.
- **Rationale**: the existing dispatch has one entry per action, so a match arm for
  `Selected::Main` in each handler covers keys, remapped bindings and mouse.
- **Alternatives considered**: hiding the stop and delete hints only (C-13 requires an
  explanation in the status line).

## MS-17 Notices: one per condition

- **Decision**: add `NoticeKind::MainSession` (`src/ui/mod.rs:87-100`), with the level Warning
  for every main-session condition. Every raise replaces the earlier notice of the same kind
  (`retain` then `push`, the `raise_host_query` pattern, `:5160-5164`). The constructors are
  `main_no_tool`, `main_start_failed(step, error)`, `main_restart_failed`, `main_live_while_off`
  and `main_session_kept`. The kept notice is `Dismiss::OnNextNonQuitKey` and uses the kind
  `Session`, because it is a status-line explanation. The texts are in
  [contracts/main-screen.md](./contracts/main-screen.md) §4.
- **Rationale**: "exactly one notice" (C-5, C-7, C-32) is then a property of the kind, not of
  call order.
- **Alternatives considered**: reusing `NoticeKind::MissingTools` for no tool. That kind
  already reports missing tools once at launch, and two lines about the same cause would break
  "exactly one notice". When no tool is installed, the missing-tools notice is extended with one
  more line, and no `MainSession` notice is raised (P-A5).

## MS-18 Settings screen and help overlay

- **Decision**:
  - **Settings**: `SettingsItem` (`src/ui/settings_screen.rs:16`) gains `MainSession` as item 9,
    so `ALL: [Self; 9]`. Its label is `Main session` and its saved name is `main_session`. It
    toggles in `change()` like `animation` (`:170`). Its value is
    `on (applies at next launch)` or `off (applies at next launch)` (`value_text`, `:241`). The
    hint is part of the value, so it shows at every width that shows the value.
  - **Help**: a fixed text line, `MAIN_NOTE`, is added after the action groups, like
    `MACOS_NOTE` (`src/ui/help_screen.rs:80`). It is rendered at every width without loss.
    `CONTRACT_LINES` grows by the new line and its blank separator.
- **Rationale**: the help overlay lists actions. The Main row is not an action, so a fixed
  note is the existing pattern for non-action text.
- **Alternatives considered**: a new `Action`, which adds a key binding nobody needs.

## MS-19 Test strategy and existing tests

- **Decision**:
  - **Unit tests**: `App` with `ScriptedHost` (`src/session_host/fake.rs`), `MemorySink`,
    `FakeTimer`, `SharedClock`, and the fake adapter, using `install_tools` and
    `set_default_tool` from `src/ui/testing.rs:774-789`. The main folder is a `tempfile`
    directory.
  - **Pure tables**: `plan_launch`, `choose_tool`, instruction text, permission JSON, and the
    v14→v15 migration.
  - **Integration tests**: a new `tests/main_session.rs` with `TempEnv` and `FakeAgentDir` on a
    private tmux server (`HostGuard`), with temporary `HOME` folders. A sentinel
    `home/.claude/settings.json` and a sentinel `home/.claude.json` are hashed before and after
    every start (SC-006).
  - **Snapshot churn**: `main_session` defaults to on, so every existing binary or in-process
    test that installs a fake tool would now also start Main. `tests/common/mod.rs` gains a
    helper `seed_state_main_off(env)`, which writes a v15 default state with
    `"main_session": false`. The existing launch helpers (`launch_in_process`, `start_oxherd`,
    `run_binary`) call it unless the test opts in with a `with_main_session()` builder.
    Existing assertions then stay valid, and every new behaviour is tested by opt-in tests.
  - Version-pinned tests are updated from 14 to 15 in these files: `src/store/mod.rs` (6),
    `tests/state_store.rs` (13), `tests/common/mod.rs` (5), `src/launch.rs` (2) and
    `tests/tui_e2e.rs` (2). `tests/common/mod.rs` gains `as_v15` and `state_json_v15`.
  - New architecture rule: the `"oxherd-main"` literal is allowed only in
    `src/session_host/mod.rs`.
- **Rationale**: Constitution I and II require deterministic tests without real tools. Seeding
  the setting off in old tests changes no assertion and keeps their screens stable.
- **Alternatives considered**: updating every snapshot for a new Main row. That means hundreds of
  lines of churn, and old tests would then also depend on Main timing.

## MS-20 Dependencies, platform and budgets

- **Decision**: no new crate. `serde_json` (already a dependency) builds the permission JSON,
  and `std::fs::hard_link` is portable. No `cfg(target_os)` is needed. The budgets are checked in
  `tests/budgets.rs`, with a new case: ten sessions plus Main, first interactive screen within
  1 s, and key feedback within 100 ms (SC-011). The create runs after the first frame (MS-07).
- **Rationale**: FR-022 and Constitution VI and VII.
- **Alternatives considered**: none needed.
