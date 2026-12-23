//! Test doubles for the main screen: an in-memory state sink, a fake timer, seeded sessions, and
//! a ready-made `Services` over a scripted host.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::activity::{MemoryLog, NoActivityLog};
use crate::adapters::{AgentTool, Classification, ScriptedTool, ToolLookup};
use crate::clock::{Clock, FixedClock};
use crate::control::{CONTROL_EXPIRY, RequestId};
use crate::diagnostics::shipped_terminal_facts;
use crate::process::{PollTimer, RecordingSignals};
use crate::settings::{SessionLimit, Settings};
use crate::workspace::fake::ScriptedWorkspaces;
use crate::workspace::{
    Availability, CreateError, CreatePlan, CreateStep, Ledger, ObjectId, RollbackReport, Workspace,
};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use crate::projects::ProjectId;
use crate::projects::path::PathContext;
use crate::projects::probe::DirListing;
use crate::projects::probe::fake::ScriptedProbe;
use crate::projects::reader::{DirReader, HeldHandle, HeldReader, ReadAnswer};
use crate::session_host::fake::{FixedProbe, ScriptedHost, listing_named};
use crate::session_host::{Handle, HostFailure, Screens};
use crate::sessions::prompt::PromptText;
use crate::sessions::stop::SessionTiming;
use crate::sessions::unassigned::UnassignedList;
use crate::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
use crate::status::HOLD;
use crate::status::screen::ScreenText;
use crate::store::control::{ControlInbox, InboxScan, Pending};
use crate::store::{SaveError, SavedState, StateLocation, StateSink};

use super::terminal::{RecordingBell, Screen};
use super::theme::{
    Brightness, ColorDepth, PaintPlan, ResolvedPalette, Theme, ThemeSignal, contrast_rgb, paint,
    rgb_of,
};
use super::{App, EventSource, Selected, Services};

/// A press of `code` with `modifiers` held, as the terminal reports it.
pub(crate) fn key_with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

/// A press of the character `c` alone.
pub(crate) fn char_key(c: char) -> KeyEvent {
    key_with(KeyCode::Char(c), KeyModifiers::NONE)
}

/// A terminal signal that answers what the test sets and counts its reads. Clones share one
/// answer and one count, so a test keeps a handle after boxing a clone into `Services`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScriptedSignal {
    pub(crate) answer: Rc<Cell<Option<Brightness>>>,
    pub(crate) reads: Rc<Cell<usize>>,
}

impl ScriptedSignal {
    /// A signal that answers `answer` until it is set again.
    pub(crate) fn answering(answer: Option<Brightness>) -> Self {
        let signal = Self::default();
        signal.answer.set(answer);
        signal
    }
}

impl ThemeSignal for ScriptedSignal {
    fn read(&self) -> Option<Brightness> {
        self.reads.set(self.reads.get() + 1);
        self.answer.get()
    }
}

#[derive(Debug, Default)]
struct SinkState {
    saved: Vec<SavedState>,
    /// `(committed, os message)` of the failure every save returns, when set.
    failure: Option<(bool, String)>,
}

/// A sink that records every save. Clones share one record, so a test keeps a handle after
/// boxing a clone into `Services`.
#[derive(Debug, Clone, Default)]
pub(crate) struct MemorySink {
    inner: Rc<RefCell<SinkState>>,
}

impl MemorySink {
    /// A sink whose every save fails with `message`; `committed` says whether the new file is
    /// in place (a failure after the rename).
    pub(crate) fn failing(committed: bool, message: &str) -> Self {
        let sink = Self::default();
        sink.inner.borrow_mut().failure = Some((committed, message.to_string()));
        sink
    }

    /// Every state saved so far, oldest first (a committed failure counts as saved).
    pub(crate) fn saved(&self) -> Vec<SavedState> {
        self.inner.borrow().saved.clone()
    }

    /// From now on every save fails with `message`, as for [`MemorySink::failing`].
    pub(crate) fn fail(&self, committed: bool, message: &str) {
        self.inner.borrow_mut().failure = Some((committed, message.to_string()));
    }

    /// From now on every save works again (a disk that was full has room).
    pub(crate) fn heal(&self) {
        self.inner.borrow_mut().failure = None;
    }

    /// The `pending_prompt` of session `id` in the newest saved state: `None` when nothing was
    /// saved or the session is not in it, `Some(None)` when it is saved with no prompt.
    pub(crate) fn saved_prompt(&self, id: u64) -> Option<Option<String>> {
        let inner = self.inner.borrow();
        inner
            .saved
            .last()?
            .sessions
            .iter()
            .find(|session| session.id == id)
            .map(|session| session.pending_prompt.clone())
    }
}

impl StateSink for MemorySink {
    fn save(&mut self, state: &SavedState) -> Result<(), SaveError> {
        let mut inner = self.inner.borrow_mut();
        match inner.failure.clone() {
            None => {
                inner.saved.push(state.clone());
                Ok(())
            }
            Some((committed, message)) => {
                if committed {
                    inner.saved.push(state.clone());
                }
                Err(SaveError {
                    committed,
                    source: io::Error::other(message),
                })
            }
        }
    }
}

/// A timer the test moves by hand: `now` only changes through [`FakeTimer::advance`] (or a
/// `sleep`, which advances by what it was asked to wait). Clones share one time.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeTimer {
    now: Rc<Cell<Duration>>,
}

impl FakeTimer {
    pub(crate) fn advance(&self, by: Duration) {
        self.now.set(self.now.get() + by);
    }
}

impl PollTimer for FakeTimer {
    fn now(&self) -> Duration {
        self.now.get()
    }

    fn sleep(&self, duration: Duration) {
        self.advance(duration);
    }
}

/// A wall clock the test moves by hand, for a sleep that the poll timer does not see. Clones
/// share one time, so a test can move it while `Services` is borrowed (research R-12).
#[derive(Debug, Clone)]
pub(crate) struct SharedClock {
    now: Rc<Cell<SystemTime>>,
}

impl SharedClock {
    pub(crate) fn new(now: SystemTime) -> Self {
        Self {
            now: Rc::new(Cell::new(now)),
        }
    }

    pub(crate) fn set(&self, now: SystemTime) {
        self.now.set(now);
    }

    pub(crate) fn advance(&self, by: Duration) {
        self.now.set(self.now.get() + by);
    }
}

impl Clock for SharedClock {
    fn now(&self) -> SystemTime {
        self.now.get()
    }
}

/// One step of a [`ScriptedEvents`] script.
#[derive(Debug, Clone)]
pub(crate) enum Step {
    /// The source yields this event.
    Event(Event),
    /// The wait times out after `0` more time has passed on the fake timer.
    Timeout(Duration),
}

/// An event source that follows a script and moves a [`FakeTimer`] on each timeout, so the loop
/// can be driven through time without waiting. It records the timeout of every call, and ends
/// with an end-of-input error when the script runs out.
#[derive(Debug)]
pub(crate) struct ScriptedEvents {
    timer: FakeTimer,
    steps: VecDeque<Step>,
    /// The timeout each `next` call was given, in order.
    pub(crate) timeouts: Vec<Option<Duration>>,
}

impl ScriptedEvents {
    pub(crate) fn new(timer: &FakeTimer, steps: impl IntoIterator<Item = Step>) -> Self {
        Self {
            timer: timer.clone(),
            steps: steps.into_iter().collect(),
            timeouts: Vec::new(),
        }
    }
}

impl EventSource for ScriptedEvents {
    fn next(&mut self, timeout: Option<Duration>) -> io::Result<Option<Event>> {
        self.timeouts.push(timeout);
        match self.steps.pop_front() {
            Some(Step::Event(event)) => Ok(Some(event)),
            Some(Step::Timeout(after)) => {
                self.timer.advance(after);
                Ok(None)
            }
            None => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
        }
    }
}

/// A [`Screen`] that records each call (`suspend`, `resume`, `mouse on`, `mouse off`) with the number
/// of calls the scripted host had received by then, so a test can tell what happened between a
/// suspend and the matching resume.
#[derive(Debug)]
pub(crate) struct RecordingScreen {
    host: ScriptedHost,
    calls: RefCell<Vec<String>>,
}

impl RecordingScreen {
    pub(crate) fn over(host: &ScriptedHost) -> Self {
        Self {
            host: host.clone(),
            calls: RefCell::default(),
        }
    }

    /// `"<step> after <n> host calls"`, oldest first.
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    /// [`RecordingScreen::calls`] without the mouse requests, which the run loop makes before every
    /// draw: the hand-over of the terminal to an attached agent and back.
    pub(crate) fn calls_without_mouse(&self) -> Vec<String> {
        let mut calls = self.calls();
        calls.retain(|call| !call.starts_with("mouse "));
        calls
    }

    fn record(&self, step: &str) {
        let seen = self.host.calls().len();
        self.calls
            .borrow_mut()
            .push(format!("{step} after {seen} host calls"));
    }
}

impl Screen for RecordingScreen {
    fn suspend(&self) -> io::Result<()> {
        self.record("suspend");
        Ok(())
    }

    fn resume(&self) -> io::Result<()> {
        self.record("resume");
        Ok(())
    }

    /// Records `"mouse on"` or `"mouse off"` on every call, including one that changes nothing, so
    /// a test can count draws.
    fn set_mouse_reports(&self, on: bool) {
        self.record(if on { "mouse on" } else { "mouse off" });
    }
}

/// The time every test clock shows: 2026-12-14T09:08:07Z.
pub(crate) const NOW_SECONDS: u64 = 1_797_239_287;

/// A session of `project` with the handle of its id and the fixed creation time.
pub(crate) fn session(id: u64, project: u64, name: &str, status: SessionStatus) -> Session {
    session_of(ToolId::ClaudeCode, id, project, name, status)
}

/// [`session`] of the given `tool`.
pub(crate) fn session_of(
    tool: ToolId,
    id: u64,
    project: u64,
    name: &str,
    status: SessionStatus,
) -> Session {
    Session {
        id: SessionId(id),
        project: ProjectId(project),
        name: name.to_string(),
        tool,
        isolated: false,
        workspace: None,
        handle: Handle::of(SessionId(id)),
        status,
        status_since: Some(NOW_SECONDS),
        created_at: NOW_SECONDS,
        pending_prompt: None,
    }
}

/// The first rows the scripted tool answers for: `working`, `waiting` (no question row),
/// `waiting question` (the question is row 0), `idle`, and `undecidable`; any other first row is
/// `Undecidable` too. `waiting` and `waiting question` are selection dialogs.
static SCRIPTED_TOOL: ScriptedTool = ScriptedTool::new(&[
    ("working", Some(Classification::working())),
    ("waiting", Some(Classification::waiting(None))),
    ("waiting question", Some(Classification::waiting(Some(0)))),
    ("idle", Some(Classification::idle())),
    ("undecidable", Some(Classification::undecidable())),
])
.with_selections(&["waiting", "waiting question"]);

static TOOL_WITHOUT_DETECTION: ScriptedTool = ScriptedTool::WITHOUT_DETECTION;

/// A tool with readiness and no detection, like Antigravity: its screens classify as `None`, and
/// the screen whose first row is `ready` is ready for input (see [`put_screen`]).
static TOOL_WITH_READINESS: ScriptedTool = ScriptedTool::ready_on(&["ready"]);

/// The adapter of every tool is the scripted tool (detection, no readiness).
pub(crate) fn scripted_adapter(_: ToolId) -> &'static dyn AgentTool {
    &SCRIPTED_TOOL
}

pub(crate) fn adapter_without_detection(_: ToolId) -> &'static dyn AgentTool {
    &TOOL_WITHOUT_DETECTION
}

/// The adapter of every tool is the readiness fake: pass it to [`services_with_adapter`].
pub(crate) fn adapter_with_readiness(_: ToolId) -> &'static dyn AgentTool {
    &TOOL_WITH_READINESS
}

/// Makes the screen of session `id` in `host` show `first_row` (a key of the scripted tool) alone.
pub(crate) fn put_screen(host: &ScriptedHost, id: u64, first_row: &str) {
    host.set_screen(&Handle::of(SessionId(id)), &[first_row]);
}

/// Makes every later `liveness` call of `host` answer a listing of `(host name, pid, dead,
/// activity)` panes, whatever the names are.
pub(crate) fn script_named_listing(host: &ScriptedHost, panes: &[(&str, u32, bool, Option<u64>)]) {
    host.script_liveness([listing_named(panes)]);
}

/// The Unassigned list of `(host name, pid, exited)` rows, found at [`NOW_SECONDS`]: an exited row
/// became Exited at that time too. Assign it to `app.unassigned`.
pub(crate) fn unassigned_rows(rows: &[(&str, u32, bool)]) -> UnassignedList {
    let running: Vec<_> = rows
        .iter()
        .map(|&(name, pid, _)| (name, pid, false, None))
        .collect();
    rows.iter().filter(|(_, _, exited)| *exited).fold(
        UnassignedList::default().observed(
            &listing_named(&running),
            &SessionList::default(),
            NOW_SECONDS,
        ),
        |list, &(name, _, _)| list.with_exited(&Handle::listed(name), NOW_SECONDS),
    )
}

/// The prompt of a test: `text` held as a [`PromptText`].
pub(crate) fn prompt(text: &str) -> PromptText {
    PromptText::parse(text).unwrap_or_else(|error| panic!("test prompt {text:?}: {error}"))
}

/// What the session host answers when it cannot send a prompt, with `detail` as its error text.
pub(crate) fn send_failure(detail: &str) -> HostFailure {
    HostFailure {
        what: "send the prompt".to_string(),
        detail: detail.to_string(),
    }
}

/// A list of `(id, project id, name, status, held prompt)` in order, like [`sessions`].
pub(crate) fn sessions_holding(
    rows: &[(u64, u64, &str, SessionStatus, Option<&str>)],
) -> SessionList {
    rows.iter().fold(
        SessionList::default(),
        |list, &(id, project, name, status, held)| {
            let list = list.with_added(session(id, project, name, status));
            match held {
                Some(text) => list.with_pending(SessionId(id), Some(prompt(text))),
                None => list,
            }
        },
    )
}

/// A list of `(id, project id, name, status)` in order; the counter is one past the largest id.
pub(crate) fn sessions(rows: &[(u64, u64, &str, SessionStatus)]) -> SessionList {
    rows.iter().fold(
        SessionList::default(),
        |list, &(id, project, name, status)| list.with_added(session(id, project, name, status)),
    )
}

/// The index in `app.projects` of the selected header; `None` when nothing or a session is
/// selected.
pub(crate) fn selected_index(app: &App) -> Option<usize> {
    match app.selected.clone()? {
        Selected::Project(id) => app.projects.index_of(id),
        Selected::Main | Selected::Session(_) | Selected::Unassigned(_) => None,
    }
}

/// Selects the header of the project at `index` in `app.projects`.
pub(crate) fn select_index(app: &mut App, index: usize) {
    app.selected = app
        .projects
        .projects
        .get(index)
        .map(|project| Selected::Project(project.id));
}

/// The state location the messages of the tests name.
pub(crate) fn location() -> StateLocation {
    StateLocation::new("/s/.oxherd".into())
}

/// Services over `sink` and `probe`, a scripted host with no server, recording signals, a fake
/// timer at zero, the fixed clock, the default timing, no installed tool, the scripted tool as
/// the adapter of every session, and `/home/dev` and `/work` as the home and launch directories.
pub(crate) fn services_over(sink: MemorySink, probe: ScriptedProbe) -> Services {
    services_full(
        sink,
        probe,
        ScriptedHost::new(),
        RecordingSignals::new(),
        FakeTimer::default(),
    )
}

/// [`services_over`] with the host, signals, and timer the test keeps a handle on (each is a
/// clone-shares-state double).
pub(crate) fn services_full(
    sink: MemorySink,
    probe: ScriptedProbe,
    host: ScriptedHost,
    signals: RecordingSignals,
    timer: FakeTimer,
) -> Services {
    Services {
        sink: Box::new(sink),
        dirs: Box::new(probe),
        reader: immediate_reader(),
        paths: PathContext {
            home: Some("/home/dev".into()),
            launch_dir: Some("/work".into()),
        },
        location: location(),
        host: Box::new(host),
        signals: Box::new(signals),
        tools: ToolLookup::for_sessions(None),
        workspaces: Box::new(ScriptedWorkspaces::new()),
        timer: Box::new(timer),
        clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(NOW_SECONDS))),
        timing: SessionTiming::default(),
        agent_env_names: Vec::new(),
        terminal_size: || (80, 24),
        adapter: scripted_adapter,
        bell: Box::<RecordingBell>::default(),
        theme_signal: Box::<ScriptedSignal>::default(),
        activity: Box::new(NoActivityLog),
        control: Box::<MemoryInbox>::default(),
        host_probe: Box::new(FixedProbe::available("/usr/bin/tmux")),
        terminal_facts: shipped_terminal_facts,
        program: Some(main_program()),
    }
}

/// A reader that answers every read at once with an empty listing and no canonical directory.
pub(crate) fn immediate_reader() -> Box<dyn DirReader> {
    let (reader, handle) = HeldReader::new();
    handle.set_immediate(Ok(ReadAnswer {
        canonical: None,
        listing: DirListing::default(),
    }));
    Box::new(reader)
}

/// [`services`] whose reader holds every read until the test answers it through the returned
/// handle (`answer`), or sets it to answer at once (`set_immediate`). The Tab completion tests
/// of the next phases use it.
#[allow(dead_code)]
pub(crate) fn services_with_held_reader() -> (Services, HeldHandle) {
    let (reader, handle) = HeldReader::new();
    let services = Services {
        reader: Box::new(reader),
        ..services()
    };
    (services, handle)
}

/// [`services_full`] over `host`, with the answers of its next sends queued (`push_send`, in
/// order; a send with no answer left succeeds) and a probe that accepts everything. The test keeps
/// its clone of `host`, `sink`, and `timer` to read what was sent, saved, and the time.
pub(crate) fn services_sending(
    sink: MemorySink,
    host: ScriptedHost,
    timer: FakeTimer,
    answers: impl IntoIterator<Item = Result<(), HostFailure>>,
) -> Services {
    for answer in answers {
        host.push_send(answer);
    }
    services_full(
        sink,
        ScriptedProbe::ok("/work/api"),
        host,
        RecordingSignals::new(),
        timer,
    )
}

/// [`services`] whose tool has no detection: every screen classifies as `None`.
pub(crate) fn services_without_detection() -> Services {
    Services {
        adapter: adapter_without_detection,
        ..services()
    }
}

/// [`services`] with `adapter` mapping each session's tool to its adapter fake.
pub(crate) fn services_with_adapter(adapter: fn(ToolId) -> &'static dyn AgentTool) -> Services {
    Services {
        adapter,
        ..services()
    }
}

/// [`services`] whose tool has readiness and no detection: a screen whose first row is `ready` is
/// ready for input, every other screen is not, and no screen classifies.
pub(crate) fn services_with_readiness() -> Services {
    services_with_adapter(adapter_with_readiness)
}

/// Services over `sink`, no sessions, and a probe that accepts everything.
pub(crate) fn services_with(sink: MemorySink) -> Services {
    Services {
        paths: PathContext::default(),
        ..services_over(sink, ScriptedProbe::ok("/canonical"))
    }
}

/// Services over a fresh in-memory sink.
pub(crate) fn services() -> Services {
    services_with(MemorySink::default())
}

/// [`services`] with a [`ScriptedSignal`] whose clone the test keeps to script and count the
/// reads.
pub(crate) fn services_with_signal(answer: Option<Brightness>) -> (Services, ScriptedSignal) {
    let signal = ScriptedSignal::answering(answer);
    let services = Services {
        theme_signal: Box::new(signal.clone()),
        ..services()
    };
    (services, signal)
}

/// [`services`] recording into a clone of `log`, which the test keeps to read `entries()`.
pub(crate) fn services_logging(log: &MemoryLog) -> Services {
    Services {
        activity: Box::new(log.clone()),
        ..services()
    }
}

/// An in-memory control inbox that follows the rules of `ControlDir::check` (expiry, bad names,
/// oldest first, a request with an answer is dropped) on times the test sets. Clones share the
/// files, so a test keeps a clone to add requests and to read the answers and the deletions.
#[derive(Debug, Clone, Default)]
pub(crate) struct MemoryInbox {
    inner: Rc<RefCell<InboxState>>,
}

#[derive(Debug, Default)]
struct InboxState {
    /// The files of `requests/`, by file name.
    requests: BTreeMap<String, InboxFile>,
    /// The files of `responses/` (ids), with their modification times.
    answers: BTreeMap<String, SystemTime>,
    /// Every answer written by `answer`, in order.
    written: Vec<(String, Vec<u8>)>,
    /// Every request file name deleted, in order, whatever the reason.
    deleted: Vec<String>,
    /// The `now` of the last check: written answers get this time.
    last_now: Option<SystemTime>,
    /// The `(now, max)` of every check.
    checks: Vec<(SystemTime, usize)>,
    fail_answers: bool,
}

#[derive(Debug, Clone)]
struct InboxFile {
    bytes: Result<Vec<u8>, io::ErrorKind>,
    modified: SystemTime,
}

impl MemoryInbox {
    /// A request `id` (file `<id>.json`) with `bytes`, last modified at `modified`.
    pub(crate) fn add_request(&self, id: &str, bytes: &[u8], modified: SystemTime) {
        self.add_file(&format!("{id}.json"), bytes, modified);
    }

    /// A file named `name` in `requests/`; a name that is not `<id>.json` is a bad name.
    pub(crate) fn add_file(&self, name: &str, bytes: &[u8], modified: SystemTime) {
        self.inner.borrow_mut().requests.insert(
            name.to_string(),
            InboxFile {
                bytes: Ok(bytes.to_vec()),
                modified,
            },
        );
    }

    /// A request `id` that cannot be read.
    pub(crate) fn add_unreadable_request(&self, id: &str, modified: SystemTime) {
        self.inner.borrow_mut().requests.insert(
            format!("{id}.json"),
            InboxFile {
                bytes: Err(io::ErrorKind::PermissionDenied),
                modified,
            },
        );
    }

    /// An answer `id` that is already in `responses/`.
    pub(crate) fn add_answer(&self, id: &str, modified: SystemTime) {
        self.inner
            .borrow_mut()
            .answers
            .insert(id.to_string(), modified);
    }

    /// Make every `answer` fail (`true`) or succeed again (`false`).
    pub(crate) fn fail_answers(&self, fail: bool) {
        self.inner.borrow_mut().fail_answers = fail;
    }

    /// The answers written so far, as `(id, bytes)`, in order.
    pub(crate) fn answers(&self) -> Vec<(String, Vec<u8>)> {
        self.inner.borrow().written.clone()
    }

    /// The names of the files still in `requests/`, sorted.
    pub(crate) fn requests_left(&self) -> Vec<String> {
        self.inner.borrow().requests.keys().cloned().collect()
    }

    /// The names of the request files deleted so far, in order.
    pub(crate) fn deleted(&self) -> Vec<String> {
        self.inner.borrow().deleted.clone()
    }

    /// The `(now, max)` of every check so far.
    pub(crate) fn checks(&self) -> Vec<(SystemTime, usize)> {
        self.inner.borrow().checks.clone()
    }
}

/// Whether `file` is more than [`CONTROL_EXPIRY`] older than `now`.
fn expired(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .is_ok_and(|age| age > CONTROL_EXPIRY)
}

impl ControlInbox for MemoryInbox {
    fn check(&mut self, now: SystemTime, max: usize) -> InboxScan {
        let mut state = self.inner.borrow_mut();
        state.checks.push((now, max));
        state.last_now = Some(now);
        state.answers.retain(|_, modified| !expired(*modified, now));
        let stale: Vec<String> = state
            .requests
            .iter()
            .filter(|(_, file)| expired(file.modified, now))
            .map(|(name, _)| name.clone())
            .collect();
        for name in stale {
            state.requests.remove(&name);
            state.deleted.push(name);
        }
        let mut scan = InboxScan::default();
        let mut requests = Vec::new();
        let names: Vec<String> = state.requests.keys().cloned().collect();
        for name in names {
            match name.strip_suffix(".json").and_then(RequestId::parse) {
                Some(id) => requests.push((state.requests[&name].modified, id)),
                None => {
                    state.requests.remove(&name);
                    state.deleted.push(name);
                    scan.bad_names += 1;
                }
            }
        }
        requests.sort_by(|(a_time, a_id), (b_time, b_id)| {
            a_time
                .cmp(b_time)
                .then_with(|| a_id.as_str().cmp(b_id.as_str()))
        });
        for (_, id) in requests {
            if scan.pending.len() >= max {
                break;
            }
            let name = format!("{}.json", id.as_str());
            if state.answers.contains_key(id.as_str()) {
                state.requests.remove(&name);
                state.deleted.push(name);
                continue;
            }
            // The same bound as `ControlDir::read`: 256 KiB + 1 bytes, whatever the verb.
            let bytes = state.requests[&name].bytes.clone().map(|mut bytes| {
                bytes.truncate(crate::control::MAX_ACTION_REQUEST_BYTES + 1);
                bytes
            });
            scan.pending.push(Pending { id, bytes });
        }
        scan
    }

    fn answer(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.inner.borrow_mut();
        if state.fail_answers {
            return Err(io::Error::other("the answer could not be written"));
        }
        let at = state.last_now.unwrap_or(UNIX_EPOCH);
        state.answers.insert(id.as_str().to_string(), at);
        state
            .written
            .push((id.as_str().to_string(), bytes.to_vec()));
        let name = format!("{}.json", id.as_str());
        if state.requests.remove(&name).is_some() {
            state.deleted.push(name);
        }
        Ok(())
    }

    fn discard(&mut self, id: &RequestId) -> io::Result<()> {
        let mut state = self.inner.borrow_mut();
        let name = format!("{}.json", id.as_str());
        if state.requests.remove(&name).is_some() {
            state.deleted.push(name);
        }
        Ok(())
    }
}

/// [`services`] over a [`MemoryInbox`] whose clone the test keeps to add requests and to read the
/// answers.
pub(crate) fn services_with_inbox() -> (Services, MemoryInbox) {
    let inbox = MemoryInbox::default();
    let services = Services {
        control: Box::new(inbox.clone()),
        ..services()
    };
    (services, inbox)
}

/// [`services`] with a [`RecordingBell`] whose clone the test keeps to read the rings.
pub(crate) fn services_with_bell() -> (Services, RecordingBell) {
    let bell = RecordingBell::default();
    let services = Services {
        bell: Box::new(bell.clone()),
        ..services()
    };
    (services, bell)
}

/// Executables called `commands` in a fresh folder, which becomes the only place `services` looks
/// for the session tools (`claude`, `agy`). The test keeps the folder alive.
pub(crate) fn install_tools(services: &mut Services, commands: &[&str]) -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;

    let bin = tempfile::tempdir().expect("a folder for the tools");
    for command in commands {
        let path = bin.path().join(command);
        std::fs::write(&path, "#!/bin/sh\n").expect("a tool file");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("a tool permission");
    }
    services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
    bin
}

/// The tool the new-session form and `spawn` start when none is named.
pub(crate) fn set_default_tool(app: &mut App, tool: Option<ToolId>) {
    app.settings.default_tool = tool;
}

/// The most sessions that may be live at once.
pub(crate) fn set_session_limit(app: &mut App, limit: u16) {
    app.settings.session_limit =
        SessionLimit::parse(&limit.to_string()).expect("a limit from 1 to 9999");
}

/// Whether a new session is isolated by default where isolation is available.
pub(crate) fn set_default_isolation(app: &mut App, on: bool) {
    app.settings.default_isolation = on;
}

/// What the directory check finds for a registered project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectDir {
    Present,
    Missing,
    /// The check fails with `EACCES`, so it can say neither.
    Inconclusive,
}

/// Registers the repository at `path` as the last project of `app` and makes the directory check
/// of `services` find `dir` for every path. Returns the id of the project.
pub(crate) fn register_project(
    app: &mut App,
    services: &mut Services,
    path: &str,
    dir: ProjectDir,
) -> ProjectId {
    app.projects = app
        .projects
        .with_added(path, true)
        .expect("a project that is not registered yet");
    set_project_dir(services, dir);
    app.projects
        .projects
        .last()
        .map(|project| project.id)
        .expect("the project just added")
}

/// Makes the directory check of `services` find `dir` for every path.
pub(crate) fn set_project_dir(services: &mut Services, dir: ProjectDir) {
    use crate::projects::probe::fake::Fault;

    let mut probe = ScriptedProbe::ok("/work/api");
    probe.metadata_is_dir = match dir {
        ProjectDir::Present => Ok(true),
        ProjectDir::Missing => Err(Fault::new(
            io::ErrorKind::NotFound,
            "No such file or directory (os error 2)",
        )),
        ProjectDir::Inconclusive => Err(Fault::denied()),
    };
    services.dirs = Box::new(probe);
}

/// Isolation is available from the commit `a…a`.
pub(crate) fn isolation_available() -> Availability {
    Availability::Available {
        base: ObjectId::parse(&"a".repeat(40)).expect("an object id"),
    }
}

/// The plan the gateway receives to create the workspace of `name` in `project`.
fn workspace_plan(project: &str, name: &str) -> CreatePlan {
    CreatePlan {
        project: project.into(),
        name: name.to_string(),
        worktrees: location().worktrees,
    }
}

/// What `create` answers for `name` in `project`: the workspace on the branch and in the folder
/// its ledger names, and the ledger of what the attempt made.
pub(crate) fn made_workspace(project: &str, name: &str) -> (Workspace, Ledger) {
    let mut ledger = Ledger::for_plan(&workspace_plan(project, name));
    ledger.root_created = true;
    ledger.target_existed = false;
    ledger.branch_created = true;
    ledger.worktree_added = true;
    let workspace = Workspace {
        path: ledger.target.clone(),
        branch: ledger.branch.clone(),
        base: ObjectId::parse(&"a".repeat(40)).expect("an object id"),
        removed: false,
    };
    (workspace, ledger)
}

/// What `create` answers when the worktree step of `name` in `project` fails with `what` and
/// `detail`, and undoing it left `rollback`.
pub(crate) fn failed_workspace(
    project: &str,
    name: &str,
    what: &str,
    detail: Option<&str>,
    rollback: RollbackReport,
) -> CreateError {
    CreateError {
        step: CreateStep::Worktree,
        what: what.to_string(),
        detail: detail.map(str::to_string),
        ledger: Box::new(Ledger::for_plan(&workspace_plan(project, name))),
        rollback,
    }
}

/// Puts a fake workspace gateway in `services` that reports `availability` and answers `create`
/// with `answers` in order. Returns a clone of it to read the calls.
pub(crate) fn script_workspaces(
    services: &mut Services,
    availability: Availability,
    answers: Vec<Result<(Workspace, Ledger), CreateError>>,
) -> ScriptedWorkspaces {
    let workspaces = ScriptedWorkspaces::new()
        .with_availability(vec![availability])
        .with_create(answers);
    services.workspaces = Box::new(workspaces.clone());
    workspaces
}

// ---- the main session (feature 023) ----

/// The program path the texts of the main session name in tests, whatever the test binary is
/// (`LaunchEnv.program`, research MS-12).
pub(crate) fn main_program() -> PathBuf {
    PathBuf::from("/opt/bin/oxherd")
}

/// The settings a test starts from: the defaults with the main session off, so a screen keeps the
/// rows the test expects (P-A8). A test of the main session opts in with [`with_main_session`].
pub(crate) fn test_settings() -> Settings {
    Settings {
        main_session: false,
        ..Settings::default()
    }
}

/// A main screen over [`test_settings`]: no projects, no notices, the main session off.
pub(crate) fn app() -> App {
    App {
        settings: test_settings(),
        ..App::default()
    }
}

/// Opts `app` in to the main session and gives `services` a main folder that does not exist yet,
/// inside a folder of its own that the test keeps alive. The path is `StateLocation.main`.
pub(crate) fn with_main_session(app: &mut App, services: &mut Services) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a folder for the main session");
    services.location.main = root.path().join("main");
    app.settings.main_session = true;
    root
}

/// The next liveness answer: `oxherd-main` is a running pane.
pub(crate) fn script_main_alive(host: &ScriptedHost) {
    host.script_liveness([listing_named(&[(
        Handle::main().as_str(),
        MAIN_PANE_PID,
        false,
        None,
    )])]);
}

/// The next liveness answer: the pane of `oxherd-main` is dead, still shown by the host.
pub(crate) fn script_main_ended(host: &ScriptedHost) {
    host.script_liveness([listing_named(&[(
        Handle::main().as_str(),
        MAIN_PANE_PID,
        true,
        None,
    )])]);
}

/// The next liveness answer: the host runs, and `oxherd-main` is not among its panes.
pub(crate) fn script_main_absent(host: &ScriptedHost) {
    host.script_liveness([listing_named(&[])]);
}

/// The process id of the scripted pane of the main session.
pub(crate) const MAIN_PANE_PID: u32 = 4242;

// ---- what the main session is told (feature 024) ----

/// The wall clock and the poll timer of a feed test. They start together, and [`FeedTime::advance`]
/// moves both, as a long wait does; a suspend that only the wall clock sees is `clock.advance`.
#[derive(Debug, Clone)]
pub(crate) struct FeedTime {
    pub(crate) timer: FakeTimer,
    pub(crate) clock: SharedClock,
}

impl FeedTime {
    /// The timer at zero and the wall clock at [`NOW_SECONDS`].
    pub(crate) fn new() -> Self {
        Self {
            timer: FakeTimer::default(),
            clock: SharedClock::new(UNIX_EPOCH + Duration::from_secs(NOW_SECONDS)),
        }
    }

    /// Moves the timer and the wall clock forward by `by`.
    pub(crate) fn advance(&self, by: Duration) {
        self.timer.advance(by);
        self.clock.advance(by);
    }

    /// The wall second the clock shows.
    pub(crate) fn wall(&self) -> u64 {
        self.clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }
}

/// The next liveness answer has `oxherd-main` running, and its screen shows the scripted tool's
/// `idle` row followed by `reply`, the last reply line the cue reads (the reading itself is the
/// adapter's). Without `reply` the screen is the `idle` row alone.
pub(crate) fn script_main_idle(host: &ScriptedHost, reply: Option<&str>) {
    script_main_alive(host);
    match reply {
        Some(reply) => host.set_screen(&Handle::main(), &["idle", reply]),
        None => host.set_screen(&Handle::main(), &["idle"]),
    }
}

/// Scripts the screens of the next polls so that session `id` shows `working` for `working_polls`
/// polls (at least [`HOLD`], so the change to Working is shown) and then `then` for every later
/// poll. `then` is a first row of the scripted tool: `waiting`, `idle`, or `working`.
pub(crate) fn script_working_then(host: &ScriptedHost, id: u64, working_polls: usize, then: &str) {
    let captured = |row: &str| {
        Screens::Captured(BTreeMap::from([(
            Handle::of(SessionId(id)),
            ScreenText::from_rows(&[row]),
        )]))
    };
    let working_polls = working_polls.max(usize::from(HOLD));
    host.script_screens(
        std::iter::repeat_n("working", working_polls)
            .map(captured)
            .chain([captured(then)]),
    );
}

/// What `host` was asked to type into the main session, in order.
pub(crate) fn sent_to_main(host: &ScriptedHost) -> Vec<String> {
    host.sent()
        .into_iter()
        .filter(|(handle, _)| *handle == Handle::main())
        .map(|(_, text)| text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_counts::{SessionCounts, StatusCounts};
    use crate::session_host::SessionGateway;

    #[test]
    fn services_logging_records_into_the_log_the_test_keeps() {
        use crate::activity::Entry;
        let log = MemoryLog::default();
        let mut services = services_logging(&log);
        let entry = Entry::SessionStopped {
            session: "a".to_string(),
            project: None,
        };
        services.activity.record(UNIX_EPOCH, &entry);
        assert_eq!(log.entries(), vec![(UNIX_EPOCH, entry)]);
    }

    #[test]
    fn the_test_settings_hold_the_defaults_with_the_main_session_off() {
        let settings = test_settings();
        assert!(!settings.main_session);
        assert_eq!(
            settings,
            Settings {
                main_session: false,
                ..Settings::default()
            }
        );
        assert_eq!(app().settings, settings);
    }

    #[test]
    fn feed_time_moves_the_timer_and_the_wall_clock_together() {
        let time = FeedTime::new();
        assert_eq!(time.wall(), NOW_SECONDS);
        assert_eq!(time.timer.now(), Duration::ZERO);

        time.advance(Duration::from_secs(90));

        assert_eq!(time.wall(), NOW_SECONDS + 90);
        assert_eq!(time.timer.now(), Duration::from_secs(90));

        time.clock.advance(Duration::from_secs(3600));

        assert_eq!(time.wall(), NOW_SECONDS + 3690);
        assert_eq!(time.timer.now(), Duration::from_secs(90));
    }

    #[test]
    fn script_main_idle_shows_the_main_pane_alive_with_the_idle_row_and_the_reply_line() {
        let host = ScriptedHost::new();

        script_main_idle(&host, Some("NEED: approve?"));

        let handles = [Handle::main()];
        assert!(matches!(
            host.liveness(),
            crate::session_host::Liveness::Listing(_)
        ));
        let Screens::Captured(screens) = host.screens(&handles) else {
            panic!("expected captured screens");
        };
        let screen = screens.get(&Handle::main()).unwrap();
        assert_eq!(screen, &ScreenText::from_rows(&["idle", "NEED: approve?"]));

        script_main_idle(&host, None);
        let Screens::Captured(screens) = host.screens(&handles) else {
            panic!("expected captured screens");
        };
        assert_eq!(
            screens.get(&Handle::main()).unwrap(),
            &ScreenText::from_rows(&["idle"])
        );
    }

    #[test]
    fn script_working_then_shows_working_for_the_hold_and_then_the_status() {
        let host = ScriptedHost::new();
        script_working_then(&host, 3, 0, "waiting");
        let handles = [Handle::of(SessionId(3))];
        let first_row = |screens: Screens| {
            let Screens::Captured(screens) = screens else {
                panic!("expected captured screens");
            };
            screens[&Handle::of(SessionId(3))].rows[0].clone()
        };

        let rows: Vec<String> = (0..usize::from(HOLD) + 2)
            .map(|_| first_row(host.screens(&handles)))
            .collect();

        let mut expected = vec!["working".to_string(); usize::from(HOLD)];
        expected.extend(["waiting".to_string(), "waiting".to_string()]);
        assert_eq!(rows, expected);
    }

    #[test]
    fn sent_to_main_lists_only_what_was_typed_into_the_main_session() {
        let host = ScriptedHost::new();
        host.send_text(&Handle::of(SessionId(1)), &prompt("for a project session"))
            .unwrap();
        host.send_text(&Handle::main(), &prompt("[EVENT] a/b: working -> idle"))
            .unwrap();

        assert_eq!(sent_to_main(&host), ["[EVENT] a/b: working -> idle"]);
    }

    #[test]
    fn with_main_session_turns_the_setting_on_and_names_a_main_folder_in_a_folder_the_test_keeps() {
        let mut app = app();
        let mut services = services();

        let root = with_main_session(&mut app, &mut services);

        assert!(app.settings.main_session);
        assert_eq!(services.location.main, root.path().join("main"));
        assert!(root.path().is_dir());
        assert!(!services.location.main.exists());
        assert_eq!(main_program(), PathBuf::from("/opt/bin/oxherd"));
    }

    #[test]
    fn the_scripted_host_answers_main_alive_ended_or_absent() {
        let host = ScriptedHost::new();
        let main = Handle::main();
        let pane = |host: &ScriptedHost| match host.liveness() {
            crate::session_host::Liveness::Listing(panes) => panes.get(main.as_str()).copied(),
            other => panic!("{other:?}"),
        };

        script_main_alive(&host);
        assert_eq!(pane(&host).map(|pane| pane.dead), Some(false));
        script_main_ended(&host);
        assert_eq!(pane(&host).map(|pane| pane.dead), Some(true));
        script_main_absent(&host);
        assert_eq!(pane(&host), None);
    }

    fn secs(n: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(n)
    }

    #[test]
    fn services_with_inbox_hands_back_a_clone_that_sees_the_answers() {
        let (mut services, inbox) = services_with_inbox();
        inbox.add_request("a", b"{}", secs(995));
        let scan = services.control.check(secs(1000), 16);
        assert_eq!(scan.pending.len(), 1);
        services
            .control
            .answer(&scan.pending[0].id, b"answer")
            .unwrap();
        assert_eq!(inbox.answers(), vec![("a".to_string(), b"answer".to_vec())]);
        assert!(inbox.requests_left().is_empty());
        assert_eq!(inbox.deleted(), ["a.json"]);
        assert_eq!(inbox.checks(), vec![(secs(1000), 16)]);
    }

    #[test]
    fn the_default_inbox_is_empty() {
        let mut services = services();
        let scan = services.control.check(secs(1000), 16);
        assert!(scan.pending.is_empty());
        assert_eq!(scan.bad_names, 0);
    }

    #[test]
    fn the_inbox_expires_orders_and_drops_like_the_real_one() {
        let mut inbox = MemoryInbox::default();
        inbox.add_request("old", b"{}", secs(1000 - 61));
        inbox.add_request("b", b"{}", secs(990));
        inbox.add_request("a", b"{}", secs(990));
        inbox.add_request("first", b"{}", secs(950));
        inbox.add_request("done", b"{}", secs(980));
        inbox.add_answer("done", secs(985));
        inbox.add_file("junk.txt", b"x", secs(990));
        let scan = inbox.check(secs(1000), 3);
        let ids: Vec<&str> = scan.pending.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["first", "a", "b"]);
        assert_eq!(scan.bad_names, 1);
        assert_eq!(inbox.deleted(), ["old.json", "junk.txt", "done.json"]);
    }

    #[test]
    fn the_inbox_can_fail_answers_and_keeps_the_request_then() {
        let mut inbox = MemoryInbox::default();
        inbox.add_request("a", b"{}", secs(999));
        inbox.fail_answers(true);
        let scan = inbox.check(secs(1000), 16);
        assert!(inbox.answer(&scan.pending[0].id, b"x").is_err());
        assert_eq!(inbox.requests_left(), ["a.json"]);
        assert!(inbox.answers().is_empty());
        inbox.fail_answers(false);
        inbox.answer(&scan.pending[0].id, b"x").unwrap();
        assert!(inbox.requests_left().is_empty());
    }

    #[test]
    fn the_inbox_reads_one_byte_past_the_action_cap_and_discards_without_an_answer() {
        let mut inbox = MemoryInbox::default();
        let cap = crate::control::MAX_ACTION_REQUEST_BYTES;
        inbox.add_request("big", &vec![b'a'; cap * 2], secs(999));
        inbox.add_request("full", &vec![b'a'; cap], secs(999));
        let scan = inbox.check(secs(1000), 16);
        let lengths: Vec<usize> = scan
            .pending
            .iter()
            .map(|p| p.bytes.as_ref().unwrap().len())
            .collect();
        assert_eq!(lengths, [cap + 1, cap]);
        inbox.discard(&scan.pending[0].id).unwrap();
        inbox.discard(&scan.pending[0].id).unwrap();
        assert_eq!(inbox.requests_left(), ["full.json"]);
        assert_eq!(inbox.deleted(), ["big.json"]);
        assert!(inbox.answers().is_empty());
    }

    #[test]
    fn the_inbox_reports_an_unreadable_request() {
        let mut inbox = MemoryInbox::default();
        inbox.add_unreadable_request("a", secs(999));
        let scan = inbox.check(secs(1000), 16);
        assert_eq!(scan.pending[0].bytes, Err(io::ErrorKind::PermissionDenied));
    }

    #[test]
    fn services_with_bell_hands_back_a_clone_that_counts_the_rings() {
        let (services, bell) = services_with_bell();
        assert_eq!(bell.rings(), 0);
        services.bell.ring();
        assert_eq!(bell.rings(), 1);
    }

    #[test]
    fn the_readiness_services_read_ready_screens_and_classify_none() {
        use crate::status::screen::ScreenText;

        let services = services_with_readiness();
        for tool in [ToolId::ClaudeCode, ToolId::Antigravity] {
            let adapter = (services.adapter)(tool);
            assert!(adapter.capabilities().readiness && !adapter.capabilities().idle);
            assert!(adapter.is_ready(&ScreenText::from_rows(["ready"])));
            assert!(!adapter.is_ready(&ScreenText::from_rows(["loading"])));
            assert_eq!(adapter.classify(&ScreenText::from_rows(["ready"])), None);
        }
        let services = services_with_adapter(adapter_without_detection);
        assert!(
            !(services.adapter)(ToolId::Antigravity)
                .capabilities()
                .readiness
        );
    }

    #[test]
    fn a_seeded_session_takes_its_tool() {
        assert_eq!(
            session_of(ToolId::Antigravity, 1, 1, "a", SessionStatus::Working).tool,
            ToolId::Antigravity
        );
        assert_eq!(
            session(1, 1, "a", SessionStatus::Working).tool,
            ToolId::ClaudeCode
        );
    }

    #[test]
    fn unassigned_rows_are_sorted_and_exited_ones_are_marked() {
        let list = unassigned_rows(&[("b-10", 3, false), ("b-2", 4, true), ("a", 5, false)]);
        let rows: Vec<_> = list
            .rows()
            .iter()
            .map(|row| (row.handle.as_str(), row.pid, row.status, row.since))
            .collect();
        assert_eq!(
            rows,
            [
                ("a", 5, SessionStatus::Working, NOW_SECONDS),
                ("b-2", 4, SessionStatus::Exited, NOW_SECONDS),
                ("b-10", 3, SessionStatus::Working, NOW_SECONDS),
            ]
        );
    }

    #[test]
    fn a_named_listing_is_what_the_host_answers() {
        let host = ScriptedHost::new();
        script_named_listing(&host, &[("scratch", 7, false, Some(9))]);
        assert_eq!(
            host.liveness(),
            listing_named(&[("scratch", 7, false, Some(9))])
        );
    }

    #[test]
    fn seeded_sessions_count_by_project_and_move_the_counter() {
        let list = sessions(&[
            (1, 1, "a", SessionStatus::Working),
            (4, 1, "b", SessionStatus::Exited),
            (5, 2, "c", SessionStatus::Working),
        ]);
        assert_eq!(list.next_id, 6);
        assert_eq!(
            list.counts(ProjectId(1)),
            StatusCounts {
                working: 1,
                exited: 1,
                ..StatusCounts::default()
            }
        );
        assert_eq!(list.counts(ProjectId(3)), StatusCounts::default());
    }

    #[test]
    fn the_fake_timer_only_moves_when_told_and_clones_share_time() {
        let timer = FakeTimer::default();
        let shared = timer.clone();
        assert_eq!(shared.now(), Duration::ZERO);
        timer.advance(Duration::from_secs(2));
        assert_eq!(shared.now(), Duration::from_secs(2));
        shared.sleep(Duration::from_millis(5));
        assert_eq!(timer.now(), Duration::from_millis(2005));
    }
}

/// Draws `app` at `width`×`height` on a `TestBackend` with `theme` at `depth`: `render`, then
/// `paint` with the palette of that pair. Returns the buffer and the plan (feature 020, MI-15).
pub(crate) fn draw_painted(
    app: &App,
    services: &Services,
    theme: Theme,
    depth: ColorDepth,
    width: u16,
    height: u16,
) -> (ratatui::buffer::Buffer, PaintPlan) {
    draw_painted_with(
        app,
        services,
        theme,
        depth,
        width,
        height,
        super::render::render,
    )
}

/// [`draw_painted`] through `render_content`: the layout without chrome, which the Story 1 tests
/// of color roles were written against.
pub(crate) fn draw_painted_content(
    app: &App,
    services: &Services,
    theme: Theme,
    depth: ColorDepth,
    width: u16,
    height: u16,
) -> (ratatui::buffer::Buffer, PaintPlan) {
    draw_painted_with(
        app,
        services,
        theme,
        depth,
        width,
        height,
        super::render::render_content,
    )
}

fn draw_painted_with(
    app: &App,
    services: &Services,
    theme: Theme,
    depth: ColorDepth,
    width: u16,
    height: u16,
    render: fn(&mut ratatui::Frame, &mut App, &Services) -> PaintPlan,
) -> (ratatui::buffer::Buffer, PaintPlan) {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
        .expect("a test backend never fails");
    let mut app = app.clone();
    let palette = ResolvedPalette::new(theme, depth);
    let mut plan = PaintPlan::default();
    terminal
        .draw(|frame| {
            plan = render(frame, &mut app, services);
            let area = frame.area();
            paint(frame.buffer_mut(), area, &plan, &palette);
        })
        .expect("a test backend never fails");
    (terminal.backend().buffer().clone(), plan)
}

/// Whether `symbol` is a line- or block-drawing character, held to the 3:1 rule of a border.
fn is_drawing(symbol: &str) -> bool {
    symbol
        .chars()
        .next()
        .is_some_and(|c| ('\u{2500}'..='\u{259F}').contains(&c))
}

/// The cells of `area` that fail WCAG contrast: every non-space cell needs 4.5:1 between its
/// foreground and background, a box- or block-drawing cell 3:1. Colors resolve through the
/// xterm-256 table for an index. A cell with a color that has no RGB (a named color, `Reset`)
/// fails: a painted draw leaves none. Empty when the draw passes (feature 020, MI-05).
pub(crate) fn contrast_failures(
    buffer: &ratatui::buffer::Buffer,
    area: ratatui::layout::Rect,
) -> Vec<String> {
    let mut failures = Vec::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &buffer[(x, y)];
            if cell.symbol().trim().is_empty() {
                continue;
            }
            let (Some(fg), Some(bg)) = (rgb_of(cell.fg), rgb_of(cell.bg)) else {
                failures.push(format!(
                    "({x}, {y}) {:?}: unpainted {:?} on {:?}",
                    cell.symbol(),
                    cell.fg,
                    cell.bg
                ));
                continue;
            };
            let need = if is_drawing(cell.symbol()) { 3.0 } else { 4.5 };
            let got = contrast_rgb(fg, bg);
            if got < need {
                failures.push(format!(
                    "({x}, {y}) {:?}: {got:.2}:1 < {need}:1 ({:?} on {:?})",
                    cell.symbol(),
                    cell.fg,
                    cell.bg
                ));
            }
        }
    }
    failures
}

/// Panics, naming the first failing cells, unless every non-space cell of `area` meets the
/// contrast rule of [`contrast_failures`].
#[track_caller]
pub(crate) fn assert_contrast(buffer: &ratatui::buffer::Buffer, area: ratatui::layout::Rect) {
    let failures = contrast_failures(buffer, area);
    assert!(
        failures.is_empty(),
        "{} cells fail contrast, first: {:?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
}

#[cfg(test)]
mod contrast_tests {
    use ratatui::buffer::{Buffer, Cell};
    use ratatui::layout::Rect;
    use ratatui::style::Color;

    use super::*;

    fn one(symbol: &'static str, fg: Color, bg: Color) -> (Buffer, Rect) {
        let area = Rect::new(0, 0, 1, 1);
        let mut buffer = Buffer::empty(area);
        let mut cell = Cell::new(symbol);
        cell.fg = fg;
        cell.bg = bg;
        buffer[(0, 0)] = cell;
        (buffer, area)
    }

    #[test]
    fn black_on_white_passes_and_gray_on_gray_fails() {
        let (buffer, area) = one("a", Color::Indexed(16), Color::Indexed(231));
        assert!(contrast_failures(&buffer, area).is_empty());
        let (buffer, area) = one("a", Color::Indexed(244), Color::Indexed(242));
        assert_eq!(contrast_failures(&buffer, area).len(), 1);
    }

    #[test]
    fn a_border_needs_three_to_one_and_text_needs_four_and_a_half() {
        // 4.0:1-ish: xterm 244 (#808080) on white is 3.95:1.
        let (text, area) = one("a", Color::Indexed(244), Color::Indexed(231));
        assert_eq!(contrast_failures(&text, area).len(), 1);
        for symbol in ["─", "╭", "▌"] {
            let (border, area) = one(symbol, Color::Indexed(244), Color::Indexed(231));
            assert!(contrast_failures(&border, area).is_empty(), "{symbol}");
        }
    }

    #[test]
    fn spaces_are_skipped_and_true_colors_resolve() {
        let (buffer, area) = one(" ", Color::Indexed(244), Color::Indexed(244));
        assert!(contrast_failures(&buffer, area).is_empty());
        let (buffer, area) = one("a", Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255));
        assert!(contrast_failures(&buffer, area).is_empty());
    }

    #[test]
    fn an_unpainted_cell_fails() {
        let (buffer, area) = one("a", Color::Reset, Color::Reset);
        assert_eq!(contrast_failures(&buffer, area).len(), 1);
    }
}
