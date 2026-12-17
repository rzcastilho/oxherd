//! Test doubles for the main screen: an in-memory state sink, a fake timer, seeded sessions, and
//! a ready-made `Services` over a scripted host.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::activity::{MemoryLog, NoActivityLog};
use crate::adapters::{AgentTool, Classification, ScriptedTool, ToolLookup};
use crate::clock::{Clock, FixedClock};
use crate::diagnostics::shipped_terminal_facts;
use crate::process::{PollTimer, RecordingSignals};
use crate::workspace::fake::ScriptedWorkspaces;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use crate::projects::ProjectId;
use crate::projects::path::PathContext;
use crate::projects::probe::fake::ScriptedProbe;
use crate::session_host::fake::{FixedProbe, ScriptedHost, listing_named};
use crate::session_host::{Handle, HostFailure};
use crate::sessions::prompt::PromptText;
use crate::sessions::stop::SessionTiming;
use crate::sessions::unassigned::UnassignedList;
use crate::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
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
        Selected::Session(_) | Selected::Unassigned(_) => None,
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
        host_probe: Box::new(FixedProbe::available("/usr/bin/tmux")),
        terminal_facts: shipped_terminal_facts,
    }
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

/// [`services`] with a [`RecordingBell`] whose clone the test keeps to read the rings.
pub(crate) fn services_with_bell() -> (Services, RecordingBell) {
    let bell = RecordingBell::default();
    let services = Services {
        bell: Box::new(bell.clone()),
        ..services()
    };
    (services, bell)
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
