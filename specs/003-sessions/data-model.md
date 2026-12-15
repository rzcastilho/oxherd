# Data Model: Sessions

Phase 1 output for [plan.md](./plan.md). Rust names are the planned ones; field lists are complete
for this slice. Persisted shapes are in [contracts/state-store.md](./contracts/state-store.md).

## Session (`src/sessions/mod.rs`)

| Field | Type | Rules |
|---|---|---|
| `id` | `SessionId(u64)` | ≥ 1, unique, never reused (S-02) |
| `project` | `ProjectId` | Must name a registered project |
| `name` | `String` | Validated by S-15; unique per project ignoring ASCII case; typed case kept |
| `tool` | `ToolId` | `ToolId::ClaudeCode` (stored `"claude"`) is the only value in this slice |
| `isolated` | `bool` | Always `false` |
| `handle` | `Handle(String)` | Always `oxherd-<id>`; looked up by exact match only |
| `status` | `SessionStatus` | `Working` or `Exited` (stored `"working"` / `"exited"`) |
| `created_at` | `u64` | Seconds since the Unix epoch, from the injected `Clock` |

Not stored: pane pid (read from the host when needed), environment, prompt, output, time in
status.

### Lifecycle

```text
            create (host accepted, record saved)
                     │
                     ▼
                 Working ──── listing: handle absent or pane dead ────► Exited
                     │                                                    │
                     │ Stop confirmed                                     │ Delete confirmed
                     ▼                                                    ▼
          Working + stopping… ── ended ──► Exited               record removed
                     │
                     └── forced end failed ──► Working (notice)

          Delete confirmed on Working = stop as above, then record removed
          (forced end failed ──► record kept, Working, notice)
```

- Exited is terminal: no transition leaves it except removal.
- A session is "non-Exited" when its status is `Working` (Starting, Waiting, Idle are not produced
  in this slice; unknown status resolves to Working, constitution V).

## SessionList (`src/sessions/mod.rs`)

`SessionList { sessions: Vec<Session>, next_id: u64 }` — pure operations returning a new list,
like 002's `ProjectList`:

| Operation | Result |
|---|---|
| `with_added(session)` | Appends; `next_id = session.id + 1` |
| `with_status(changes: &[(SessionId, SessionStatus)])` | Applies every change at once (one write per poll, FR-027) |
| `without(id)` | Removes one record |
| `in_project(project)` | Iterator in creation order |
| `live_count()` | Number of non-Exited sessions across all projects (limit, FR-006) |
| `has_live_in(project)` | Shared-files warning (FR-007) |
| `counts(project) -> StatusCounts` | `working` and `exited` filled, other three 0 (FR-013) |
| `total_in(project)` | Remove gate of 002 (Exited included) |
| `first_free_id(listing)` | S-02 |

`impl SessionCounts for SessionList` replaces `NoSessions`.

## Handle and host answers (`src/session_host/`)

| Type | Shape |
|---|---|
| `Handle` | `oxherd-<id>`; `Handle::of(SessionId)` is the only constructor |
| `PaneInfo` | `{ pid: u32, dead: bool }` |
| `Liveness` | `Listing(BTreeMap<String, PaneInfo>)` · `NoServer` · `Unknown(HostFailure)` (S-09) |
| `HostFailure` | `{ what: String, detail: String }` — `what` names the step, `detail` the verbatim output or OS error |
| `CreateRequest` | `{ handle, program: PathBuf, dir: PathBuf, size: (u16, u16), hint: String, env_names: Vec<OsString> }` |
| `Created` | `{ pid: u32 }` |

`Liveness::state_of(&Handle) -> Alive(pid) | Ended | Unknown` is the only interpretation used by
the UI and the stop machine.

## Stop escalation (`src/sessions/stop.rs`)

| Field | Type | Meaning |
|---|---|---|
| `id` | `SessionId` | Session being stopped |
| `pid` | `u32` | Process group signaled (> 1) |
| `phase` | `Requested` / `Forced` | Hang-up sent / kill sent |
| `deadline` | `Duration` | On the `PollTimer` clock: start + grace, or kill time + kill wait |
| `then` | `MarkExited` / `Delete` | What `Ended` leads to |

`step(now, state) -> Wait | SendKill | Ended | Failed` (table in research S-11).

`SessionTiming { poll: Duration, grace: Duration, kill_wait: Duration }` defaults to 1 s, 5 s, 2 s;
tests inject other values.

## Session form (`src/ui/form.rs`)

| Field | Type | Rules |
|---|---|---|
| `project` | `ProjectId` | Project the session is created in |
| `tools` | `Vec<ToolChoice>` | Installed tools of `SESSION_TOOLS` at `n` time; never empty when open |
| `tool` | `usize` | Index into `tools` |
| `name` | `TextInput` (002) | Starts with the proposal, cursor at end |
| `focus` | `Tool` / `Name` | Starts on `Name`; `Tab`/`Shift+Tab` toggle; the isolated switch is never focused |
| `shared_warning` | `bool` | Project had a non-Exited session when the form opened |
| `errors` | `Vec<String>` | Inline lines of the last failed confirm (name error or creation failure) |

## App state changes (`src/ui/mod.rs`)

| Field | Change |
|---|---|
| `sessions: SessionList` | New; loaded from state, reconciled at launch |
| `selected: Option<Selected>` | Was `Option<usize>`; `Selected::Project(ProjectId)` or `Selected::Session(SessionId)` (S-16) |
| `offset: usize` | Now an index into visible rows |
| `mode: Mode` | Adds `NewSession(SessionForm)`, `ConfirmStop(SessionId)`, `ConfirmDelete(SessionId)` |
| `stopping: BTreeMap<SessionId, Stopping>` | New (S-11); rows show `stopping…` |
| `next_poll: Option<Duration>` | New; when the next liveness query is due |
| `effect: Option<Effect>` | New; `Effect::Attach(SessionId)` taken by the run loop (S-13) |

`App` stays `Clone + PartialEq + Eq` (plain values only).

## Services changes (`src/ui/mod.rs`)

| Field | Change |
|---|---|
| `counts` | Removed (counts come from `App.sessions`) |
| `host: Box<dyn SessionGateway>` | New: list, create, end (`kill-session`), attach, set hint |
| `signals: Box<dyn GroupSignals>` | New: hang-up / kill to a process group |
| `tools: ToolLookup` | New: `SESSION_TOOLS` + `PATH` value; lookup runs on every `n` and confirm |
| `timer: Box<dyn PollTimer>` | New: monotonic time for polls and deadlines |
| `clock: Box<dyn Clock>` | New: `created_at` |
| `timing: SessionTiming` | New |
| `limit: usize` | New, 10 |

## Saved state (`src/store/mod.rs`)

`SavedState { version: 3, next_project_id, projects, next_session_id, sessions:
Vec<StoredSession> }`. `From<(&ProjectList, &SessionList)>` builds it; `From<&SavedState>`
rebuilds both lists. Every write carries both lists, so a write for a project change also carries
the current session statuses and vice versa.

## Validation summary

| Rule | Where | Requirement |
|---|---|---|
| Name 1–40, `[A-Za-z0-9-]`, starts alphanumeric, unique ignoring case | form confirm; load | FR-004, FR-027 |
| Live sessions < 10 | `n`; confirm | FR-006 |
| Tool executable found | `n`; confirm | FR-002 |
| Project directory is a directory | confirm | FR-009 |
| Handle = `oxherd-<id>`, id < counter, ids unique | load | FR-026, FR-027 |
| Exited never returns to Working | `with_status` ignores such a change | FR-014 |
