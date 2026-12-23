#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Performance budgets (R-19). This is the only test file with wall-clock assertions; each bound
//! is an upper limit, and waiting for a state still goes through `common::wait_until_observed`.

mod common;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use oxherd::activity::NoActivityLog;
use oxherd::adapters::ToolLookup;
use oxherd::clock::SystemClock;
use oxherd::diagnostics::shipped_terminal_facts;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::process::{StdForegroundRunner, StdPollTimer, StdProcessRunner, SystemSignals};
use oxherd::projects::ProjectId;
use oxherd::projects::probe::StdDirProbe;
use oxherd::projects::reader::{READ_POLL, ThreadDirReader};
use oxherd::session_host::{PROBE_TIMEOUT, PathProbe, TmuxGateway};
use oxherd::sessions::prompt::PROMPT_LIMIT;
use oxherd::sessions::stop::SessionTiming;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::store::control::ControlDir;
use oxherd::store::{FileSink, StateLocation};
use oxherd::ui::mouse::DrawnLine;
use oxherd::ui::terminal::RecordingBell;
use oxherd::ui::theme::ColorFgBg;
use oxherd::ui::{
    App, Completion, Effect, ListRow, Mode, NoticeKind, OutputContent, PathContext, Selected,
    Services, run,
};
use oxherd::workspace::GitWorkspaces;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use common::{
    AntigravityRig, FakeAgentDir, HostGuard, IsolatedRig, SCREEN_40X7, SESSION, TempEnv,
    TmuxTestServer, canonical, env_with_both_tools, exit_file, fake_agent_with_screens, key,
    launch_env, launch_in_process, press, real_tmux, render_lines, seed_sessions, seed_state,
    serialized, set_screen, set_screen_of, start_oxherd, state_json, wait_for_exit_file,
    wait_for_screen, wait_until_observed,
};

/// SC-001: the interactive screen shows the hint within 1 s of the pane being spawned.
#[test]
fn main_screen_appears_within_one_second_of_launch() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);

    let started = Instant::now();
    start_oxherd(&env, &server, 40, 7);
    wait_until_observed(
        "the hint on screen",
        || server.capture_pane(SESSION),
        |screen| screen.contains("Add a project to begin"),
    );

    let elapsed = started.elapsed();
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first screen",
    );
}

/// SC-002: a `q` key event sets Quit in under 100 ms, through the public `oxherd::ui` API.
#[test]
fn q_sets_quit_within_100_milliseconds() {
    let mut app = App::default();
    let state_dir = tempfile::tempdir().unwrap();
    let mut services = Services {
        sink: Box::new(FileSink::new(StateLocation::new(
            state_dir.path().join(".oxherd"),
        ))),
        dirs: Box::new(StdDirProbe),
        reader: Box::new(ThreadDirReader::new(Arc::new(StdDirProbe))),
        paths: PathContext::default(),
        location: StateLocation::new(state_dir.path().join(".oxherd")),
        host: Box::new(TmuxGateway::new(
            Box::new(StdProcessRunner::new()),
            Box::new(StdForegroundRunner),
            PathBuf::from("tmux"),
            "oxherd-t-budget-unused".to_string(),
            Vec::new(),
            Duration::from_secs(2),
        )),
        signals: Box::new(SystemSignals),
        tools: ToolLookup::for_sessions(None),
        workspaces: Box::new(GitWorkspaces::system(None, &[])),
        timer: Box::<StdPollTimer>::default(),
        clock: Box::new(SystemClock),
        timing: SessionTiming::default(),
        agent_env_names: Vec::new(),
        terminal_size: || (80, 24),
        adapter: oxherd::sessions::ToolId::adapter,
        bell: Box::<RecordingBell>::default(),
        theme_signal: Box::new(ColorFgBg { value: None }),
        activity: Box::new(NoActivityLog),
        control: Box::new(ControlDir::new(&StateLocation::new(
            state_dir.path().join(".oxherd"),
        ))),
        host_probe: Box::new(PathProbe::new(
            Box::new(StdProcessRunner::new()),
            None,
            PROBE_TIMEOUT,
        )),
        terminal_facts: shipped_terminal_facts,
        program: Some(std::path::PathBuf::from("/opt/bin/oxherd")),
    };
    let mut events = VecDeque::from([Event::Key(KeyEvent::new_with_kind(
        KeyCode::Char('q'),
        KeyModifiers::NONE,
        KeyEventKind::Press,
    ))]);
    let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();

    let started = Instant::now();
    run(&mut app, &mut services, &mut events, &mut terminal).unwrap();
    let elapsed = started.elapsed();

    assert!(app.should_quit);
    assert_key_budget(elapsed, "q");
}

/// Loose end-to-end bound for SC-002: tmux adds latency, so the process must be gone within 1 s.
#[test]
fn q_ends_the_process_within_one_second() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    let sent = Instant::now();
    server.send_keys(SESSION, &["q"]);
    wait_for_exit_file(&env);

    let elapsed = sent.elapsed();
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the process end",
    );
}

/// Idle CPU stays under 2% of one core over a 2 s window, and the screen is unchanged after it.
/// Since feature 021 the idle manager also wakes every 500 ms to look in `control/requests`; this
/// run includes that wake, so the budget covers it (021 plan Performance Goals).
#[cfg(target_os = "linux")]
#[test]
fn idle_cpu_stays_under_two_percent_and_the_screen_holds() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    let pane_pid: u32 = server.display(SESSION, "#{pane_pid}").parse().unwrap();
    let pid = child_of(pane_pid);
    let ticks_per_second = clock_ticks_per_second();

    let cpu_before = cpu_ticks(pid);
    let window_start = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    let elapsed_ticks = window_start.elapsed().as_secs_f64() * ticks_per_second;
    let cpu_used = (cpu_ticks(pid) - cpu_before) as f64;

    assert!(
        cpu_used < elapsed_ticks * 0.02,
        "used {cpu_used} ticks of {elapsed_ticks:.0}"
    );
    wait_for_screen(&server, "the unchanged screen after idling", &SCREEN_40X7);
}

/// Feature 021 budget: `oxherd ctl list` against a manager on the main screen is answered within
/// 2 s of wall time, from process start to the printed document.
#[test]
fn ctl_list_against_a_manager_on_the_main_screen_answers_within_two_seconds() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    let started = Instant::now();
    let run = env.run_ctl(&["list"]);
    let elapsed = started.elapsed();

    assert_eq!(run.code(), Some(0), "stderr: {}", run.stderr);
    let document: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(document["version"], 1, "stdout: {}", run.stdout);
    assert_budget(
        elapsed <= Duration::from_secs(2),
        elapsed,
        "the answer to ctl list",
    );
}

/// The process whose parent is `parent`: the binary run by the pane's shell.
#[cfg(target_os = "linux")]
fn child_of(parent: u32) -> u32 {
    let mut found = None;
    wait_until_observed(
        "the oxherd process in the pane",
        || {
            found = fs::read_dir("/proc")
                .unwrap()
                .filter_map(Result::ok)
                .find_map(|entry| {
                    let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
                    (stat_fields(pid)?.1 == parent).then_some(pid)
                });
            found
        },
        Option::is_some,
    );
    found.unwrap()
}

/// `(state, ppid, utime + stime)` from `/proc/<pid>/stat`; the process name may hold spaces
/// and parentheses, so fields are counted after the last `)`.
#[cfg(target_os = "linux")]
fn stat_fields(pid: u32) -> Option<(char, u32, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest: Vec<&str> = stat[stat.rfind(')')? + 1..].split_whitespace().collect();
    Some((
        rest.first()?.chars().next()?,
        rest.get(1)?.parse().ok()?,
        rest.get(11)?.parse::<u64>().ok()? + rest.get(12)?.parse::<u64>().ok()?,
    ))
}

#[cfg(target_os = "linux")]
fn cpu_ticks(pid: u32) -> u64 {
    stat_fields(pid).unwrap().2
}

/// `getconf CLK_TCK`, the unit of `utime` and `stime`.
#[cfg(target_os = "linux")]
fn clock_ticks_per_second() -> f64 {
    let output = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap()
}

/// R-19: a tmux that never answers is killed at the 2 s deadline, so the binary returns
/// well inside 5 s. The functional message check is in `tests/launch_cli.rs`.
#[test]
fn a_slow_tmux_probe_ends_launch_within_five_seconds() {
    let env = common::TempEnv::new();
    env.fake_tmux_slow();

    let started = Instant::now();
    let run = env.run_binary();
    let elapsed = started.elapsed();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_budget(elapsed < Duration::from_secs(5), elapsed, "the launch end");
}

// ---- SC-006: 50 projects ----

/// Seeds `count` projects named `p01`, `p02`, … (never on disk, so the launch re-check keeps
/// their flags) into `env`.
fn seed_projects(env: &TempEnv, count: u64) {
    let names: Vec<String> = (1..=count).map(|n| format!("p{n:02}")).collect();
    let paths: Vec<String> = names.iter().map(|name| format!("/srv/p/{name}")).collect();
    let rows: Vec<(u64, &str, &str, bool, bool)> = names
        .iter()
        .zip(&paths)
        .zip(1u64..)
        .map(|((name, path), id)| (id, name.as_str(), path.as_str(), true, false))
        .collect();
    seed_state(env, &state_json(count + 1, &rows));
}

/// SC-006: with 50 saved projects the first screen shows the first header within 1 s.
#[test]
fn launch_with_50_projects_shows_the_first_screen_within_one_second() {
    let env = env_with_both_tools();
    seed_projects(&env, 50);
    let server = TmuxTestServer::new(&env);

    let started = Instant::now();
    start_oxherd(&env, &server, 110, 8);
    wait_until_observed(
        "the first project header on screen",
        || server.capture_pane(SESSION),
        |screen| screen.contains("> ▾ p01"),
    );

    let elapsed = started.elapsed();
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first screen with 50 projects",
    );
}

/// The slowest of the events in `events`, each handled and then drawn at 110×8, as one pass of
/// the run loop does.
fn slowest_event(env: &TempEnv, events: &[Event]) -> Duration {
    let mut launched = launch_in_process(env, &env.home());
    let mut slowest = Duration::ZERO;
    for event in events {
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 8);
        slowest = slowest.max(started.elapsed());
    }
    slowest
}

/// SC-006: navigation with 50 projects, one key at a time down the list and back.
#[test]
fn navigation_with_50_projects_stays_within_100_milliseconds_per_event() {
    let env = TempEnv::new();
    seed_projects(&env, 50);
    let down = press(KeyCode::Down, KeyModifiers::NONE);
    let up = press(KeyCode::Up, KeyModifiers::NONE);
    let events: Vec<Event> = std::iter::repeat_n(down, 49)
        .chain(std::iter::repeat_n(up, 49))
        .collect();

    let slowest = slowest_event(&env, &events);

    assert_key_budget(slowest, "the slowest event");
}

/// SC-006: fold and unfold with 50 projects include the real fsynced write to a temp directory.
#[test]
fn fold_with_50_projects_stays_within_100_milliseconds_per_event() {
    let env = TempEnv::new();
    seed_projects(&env, 50);
    let events = [key('f'), key('f'), key('f')];

    let slowest = slowest_event(&env, &events);

    assert_key_budget(slowest, "the slowest event");
}

/// SC-006: rename with 50 projects, including the fsynced write.
#[test]
fn rename_with_50_projects_stays_within_100_milliseconds_per_event() {
    let env = TempEnv::new();
    seed_projects(&env, 50);
    let events = [
        key('r'),
        key('z'),
        press(KeyCode::Enter, KeyModifiers::NONE),
    ];

    let slowest = slowest_event(&env, &events);

    assert_key_budget(slowest, "the slowest event");
}

/// SC-006, FR-012: Tab in a directory of 5,000 subdirectories answers within 100 ms per event.
/// The production reader lists the directory off the key path, so the Tab press only starts the
/// read; each pass of the run loop after it polls the reader and draws until the list is shown.
#[test]
fn tab_over_5000_directories_stays_within_100_milliseconds_per_event() {
    let env = TempEnv::new();
    let big = env.home().join("big");
    fs::create_dir_all(&big).unwrap();
    for n in 0..5_000 {
        fs::create_dir(big.join(format!("d{n:04}"))).unwrap();
    }
    let mut launched = launch_in_process(&env, &env.home());
    let typed: Vec<Event> = ['a', 'b', 'i', 'g', '/'].into_iter().map(key).collect();
    for event in &typed {
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 8);
    }

    let started = Instant::now();
    launched.app.handle_event(
        &press(KeyCode::Tab, KeyModifiers::NONE),
        &mut launched.services,
    );
    render_lines(&mut launched.app, &launched.services, 110, 8);
    let tab = started.elapsed();

    let ceiling = Instant::now();
    let mut slowest = Duration::ZERO;
    while !matches!(&launched.app.mode, Mode::Input(prompt) if matches!(prompt.completion, Completion::Listing(_)))
    {
        assert!(
            ceiling.elapsed() < Duration::from_secs(10),
            "the 5,000 directories were not listed within 10 s"
        );
        thread::sleep(READ_POLL);
        let started = Instant::now();
        let now = launched.services.timer.now();
        launched.app.tick(now, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 8);
        slowest = slowest.max(started.elapsed());
    }

    assert_key_budget(tab, "the Tab press");
    assert_key_budget(slowest, "the slowest pass while the list arrives");
}

/// The budget of one key: handled and drawn in under 100 ms.
const KEY_BUDGET: Duration = Duration::from_millis(100);

/// Fails when `elapsed`, the time of `what`, is not within [`KEY_BUDGET`]; see [`assert_budget`].
fn assert_key_budget(elapsed: Duration, what: impl std::fmt::Display) {
    assert_budget(elapsed < KEY_BUDGET, elapsed, what);
}

/// Fails when `within` (the comparison of `elapsed` with its budget) is false. On macOS it only
/// reports the time: with a debug build the macOS CI runner is several times slower than Linux
/// (105–140 ms for a key that takes about 40 ms, 3.6 s for a 3 s session start), so the budgets
/// are judged on Linux, and every other check of a test still runs on macOS.
fn assert_budget(within: bool, elapsed: Duration, what: impl std::fmt::Display) {
    if cfg!(target_os = "macos") {
        eprintln!("budget not judged on macOS: {what} took {elapsed:?}");
    } else {
        assert!(within, "{what} took {elapsed:?}");
    }
}

// ---- SC-009: ten sessions ----

/// How many sessions the budgets below run with: the limit of M-S-LIMIT.
const TEN: u64 = 10;

/// One project `api` with `count` sessions whose agents run in a real throwaway tmux host: `sleep`
/// panes ([`SessionRig::sleeping`]) or fake `claude` agents drawing the screens a test sets
/// ([`SessionRig::with_screens`]). Declare it before the [`Launched`] taken from it: fields drop in
/// order, so the launch goes first, then the guard (which kills every agent), then the directories.
struct SessionRig {
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
    /// The screen directory of the fake agents; `None` for `sleep` panes.
    screens: Option<PathBuf>,
}

impl SessionRig {
    /// `count` sessions seeded Working, each a `sleep` pane.
    fn sleeping(count: u64) -> Self {
        Self::build(count, false)
    }

    /// `count` sessions seeded Working, each a fake `claude` that draws what [`set_screen`] sets
    /// (an empty screen until then).
    fn with_screens(count: u64) -> Self {
        Self::build(count, true)
    }

    /// `total` `sleep` panes on the host, of which only the first `recorded` have a saved record:
    /// the rest are Unassigned.
    fn mixed(recorded: u64, total: u64) -> Self {
        Self::build_with(recorded, total, false)
    }

    /// `count` `sleep` sessions in `api`, plus a second saved project `gone` whose directory is
    /// never created (feature 010).
    fn sleeping_with_missing_project(count: u64) -> Self {
        Self::assemble(count, count, false, true, false)
    }

    /// `count` `sleep` sessions in `api`, with the main session on: the launch plans its create.
    fn sleeping_with_main(count: u64) -> Self {
        Self::assemble(count, count, false, false, true)
    }

    /// `count` sessions seeded Working, each a fake `claude` that draws what [`set_screen`] sets,
    /// with the main session on. The launch finds the same fake first on `PATH`, so Main draws the
    /// shared `current` screen too.
    fn with_screens_and_main(count: u64) -> Self {
        let rig = Self::assemble(count, count, true, false, true);
        fs::copy(
            rig.env.bin().join("claude"),
            rig.agents.path().join("claude"),
        )
        .unwrap();
        rig
    }

    fn build(count: u64, screens: bool) -> Self {
        Self::build_with(count, count, screens)
    }

    fn build_with(count: u64, hosted: u64, screens: bool) -> Self {
        Self::assemble(count, hosted, screens, false, false)
    }

    fn assemble(
        count: u64,
        hosted: u64,
        screens: bool,
        missing_project: bool,
        main_session: bool,
    ) -> Self {
        let env = if main_session {
            TempEnv::new().with_main_session()
        } else {
            TempEnv::new()
        };
        let agents = FakeAgentDir::new();
        agents.fake_agent_sleep();
        let screens = screens.then(|| fake_agent_with_screens(&env, "claude"));
        let guard = HostGuard::new();
        let project = canonical(&{
            let dir = env.home().join("api");
            fs::create_dir_all(&dir).unwrap();
            dir
        });
        let names: Vec<String> = (1..=count).map(|id| format!("session-{id}")).collect();
        let sessions: Vec<(u64, u64, &str, &str)> = (1..=count)
            .zip(&names)
            .map(|(id, name)| (id, 1, name.as_str(), "working"))
            .collect();
        let gone = env.home().join("gone");
        let mut projects = vec![(1, "api", project.to_str().unwrap(), false, false)];
        if missing_project {
            projects.push((2, "gone", gone.to_str().unwrap(), false, false));
        }
        seed_sessions(&env, &projects, &sessions);
        let fake_claude = env.bin().join("claude");
        for id in 1..=hosted {
            let name = format!("oxherd-{id}");
            if screens.is_some() {
                guard.tmux(&[
                    "new-session",
                    "-d",
                    "-s",
                    &name,
                    fake_claude.to_str().unwrap(),
                ]);
            } else {
                guard.tmux(&["new-session", "-d", "-s", &name, "sleep", "300"]);
            }
        }
        Self {
            guard,
            agents,
            env,
            screens,
        }
    }

    /// The directory of the fake agents' screens.
    fn screens(&self) -> &Path {
        self.screens.as_deref().unwrap()
    }

    /// `PATH` of the launch: the fake agents, the directory holding tmux, then the system ones.
    fn path(&self) -> OsString {
        let mut dirs = vec![self.agents.path().to_path_buf()];
        dirs.extend(real_tmux().parent().map(Path::to_path_buf));
        dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        std::env::join_paths(dirs).unwrap()
    }

    /// `run_launch` in this process on this host, timed from inside the spawn lock so a wait for
    /// another test thread is not counted.
    fn launch(&self) -> (Launched, Instant) {
        let mut env = launch_env(&self.env, &self.env.home());
        env.path = Some(self.path());
        // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
        env.agent_env = vec![
            (OsString::from("PATH"), self.path()),
            (OsString::from("HOME"), self.env.home_value()),
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ];
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            socket_name: self.guard.socket().to_string(),
            ..LaunchDeps::default()
        };
        let (launched, started) = serialized(|| {
            let started = Instant::now();
            (run_launch(&env, &deps), started)
        });
        let launched = launched.unwrap();
        // The budgets are for a healthy host: a failed liveness query would leave the sessions
        // unpolled and the measurements meaningless.
        let notices: Vec<_> = launched
            .app
            .notices
            .iter()
            .filter(|notice| notice.kind != NoticeKind::MissingTools)
            .collect();
        assert!(notices.is_empty(), "{notices:?}");
        (launched, started)
    }
}

/// Runs observation ticks on the real clock until the screen drawn at 110×`height` satisfies
/// `done`, and returns its rows.
fn tick_until_rows(
    what: &str,
    launched: &mut Launched,
    height: u16,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let mut last = Vec::new();
    wait_until_observed(
        what,
        || {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services);
            last = render_lines(&mut launched.app, &launched.services, 110, height);
            last.clone()
        },
        |rows| done(rows),
    );
    last
}

/// SC-009: with ten sessions the launch, up to and including the first draw, takes under 1 s.
#[test]
fn ten_sessions_launch_is_interactive_within_one_second() {
    let rig = SessionRig::sleeping(TEN);

    let (mut launched, started) = rig.launch();
    let rows = render_lines(&mut launched.app, &launched.services, 110, 14);
    let elapsed = started.elapsed();

    assert!(
        rows.iter().any(|row| row.contains("session-10")),
        "{rows:?}"
    );
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first draw with ten sessions",
    );
}

/// SC-011, MS-20: with ten sessions and the main session, the launch up to and including the first
/// draw takes under 1 s (the create of Main waits for the first tick), Main then shows as the first
/// row, and each key is handled and drawn in under 100 ms.
#[test]
fn ten_sessions_plus_main_are_interactive_within_one_second_and_answer_keys_in_time() {
    let rig = SessionRig::sleeping_with_main(TEN);

    let (mut launched, started) = rig.launch();
    let rows = render_lines(&mut launched.app, &launched.services, 110, 16);
    let elapsed = started.elapsed();

    assert!(
        rows.iter().any(|row| row.contains("session-10")),
        "{rows:?}"
    );
    // The first frame does not wait for the create.
    assert!(launched.app.main.is_none());
    assert!(launched.app.main_start.is_some());
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first draw with ten sessions and the main session",
    );

    launched
        .app
        .tick(launched.services.timer.now(), &mut launched.services);
    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let rows = render_lines(&mut launched.app, &launched.services, 110, 16);
    assert!(
        rows.iter().any(|row| row.contains("Main  Claude Code")),
        "{rows:?}"
    );
    assert_eq!(launched.app.display_rows()[0], ListRow::Main);

    let events: Vec<Event> = std::iter::repeat_n(press(KeyCode::Down, KeyModifiers::NONE), 6)
        .chain(std::iter::repeat_n(
            press(KeyCode::Up, KeyModifiers::NONE),
            6,
        ))
        .collect();
    let mut slowest = Duration::ZERO;
    for event in &events {
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 16);
        slowest = slowest.max(started.elapsed());
    }
    assert_key_budget(slowest, "the slowest event with the main session");
}

/// SC-010, FR-022, EH-21: with ten sessions and an Idle Main, ten changes seen in one poll keep the
/// first interactive screen within 1 s and every key, handled and drawn while the changes are
/// observed and delivered, within 100 ms.
#[test]
fn ten_sessions_plus_main_with_ten_changes_keep_budgets() {
    let rig = SessionRig::with_screens_and_main(TEN);
    set_screen(rig.screens(), "idle-empty");
    for id in 1..=TEN {
        set_screen_of(rig.screens(), id, "working-thinking");
    }

    let (mut launched, started) = rig.launch();
    let rows = render_lines(&mut launched.app, &launched.services, 110, 16);
    let elapsed = started.elapsed();
    assert!(
        rows.iter().any(|row| row.contains("session-10")),
        "{rows:?}"
    );
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first draw with ten sessions and the main session",
    );

    // Main is Idle and every session is a confirmed Working, so each change below is news.
    wait_until_observed(
        "Main Idle and ten confirmed Working sessions",
        || {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services);
            let working = (1..=TEN)
                .filter(|id| {
                    launched
                        .app
                        .observations
                        .get(&SessionId(*id))
                        .is_some_and(|observation| observation.decided)
                        && launched
                            .app
                            .sessions
                            .get(SessionId(*id))
                            .is_some_and(|session| session.status == SessionStatus::Working)
                })
                .count();
            (
                launched.app.main.map(|main| main.status),
                working,
                launched.app.feed.queue.len(),
            )
        },
        |(main, working, queued)| {
            *main == Some(SessionStatus::Idle) && *working == 10 && *queued == 0
        },
    );

    for id in 1..=TEN {
        set_screen_of(rig.screens(), id, "waiting-permission-bash");
    }
    let mut slowest = Duration::ZERO;
    let mut events = [KeyCode::Down, KeyCode::Up].into_iter().cycle();
    wait_until_observed(
        "ten sessions to show Waiting",
        || {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services);
            let event = press(events.next().unwrap(), KeyModifiers::NONE);
            let pressed = Instant::now();
            launched.app.handle_event(&event, &mut launched.services);
            render_lines(&mut launched.app, &launched.services, 110, 16);
            slowest = slowest.max(pressed.elapsed());
            (1..=TEN)
                .filter(|id| {
                    launched
                        .app
                        .sessions
                        .get(SessionId(*id))
                        .is_some_and(|session| session.status == SessionStatus::Waiting)
                })
                .count()
        },
        |waiting| *waiting == 10,
    );
    assert_key_budget(slowest, "the slowest event while ten changes are delivered");
}

/// SC-007: with ten sessions on the host, half of them with no record, the launch up to and
/// including the first draw takes under 1 s and lists the five unmatched ones.
#[test]
fn launch_with_ten_mixed_sessions_within_1s() {
    let rig = SessionRig::mixed(5, TEN);

    let (mut launched, started) = rig.launch();
    // Tall enough for the eleven list rows below the tools notice's two lines and the summary.
    let rows = render_lines(&mut launched.app, &launched.services, 110, 18);
    let elapsed = started.elapsed();

    assert_eq!(launched.app.unassigned.rows().len(), 5);
    assert!(rows.iter().any(|row| row.contains("session-5")), "{rows:?}");
    assert!(
        rows.iter().any(|row| row.starts_with("    Unassigned  5")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains("oxherd-10")), "{rows:?}");
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first draw with ten mixed sessions",
    );
}

/// SC-009, L-16: with ten sessions whose screens keep changing (Idle, Working, and Waiting with a
/// preview), each key is handled and drawn in under 100 ms: navigation over every row and back,
/// and a fold and unfold with their fsynced write. Observation ticks run between the keys, as the
/// run loop does, so every draw follows fresh statuses.
#[test]
fn ten_sessions_key_feedback_within_100ms() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let down = press(KeyCode::Down, KeyModifiers::NONE);
    let up = press(KeyCode::Up, KeyModifiers::NONE);
    let events: Vec<Event> = std::iter::repeat_n(down, TEN as usize)
        .chain(std::iter::repeat_n(up, TEN as usize))
        .chain([key('f'), key('f')])
        .collect();
    let samples = ["working-thinking", "waiting-permission-bash", "idle-empty"];

    let mut slowest = Duration::ZERO;
    for (index, event) in events.iter().enumerate() {
        for id in 1..=TEN {
            set_screen_of(
                rig.screens(),
                id,
                samples[(index + id as usize) % samples.len()],
            );
        }
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 24);
        slowest = slowest.max(started.elapsed());
        thread::sleep(Duration::from_millis(120));
    }

    assert_key_budget(slowest, "the slowest event");
}

/// SC-001, SC-008: with ten sessions whose screens keep changing, a click on a row, a click on a
/// header, and the second press of a double-click on a session each show their result in under
/// 100 ms, handled and drawn: the selection, the fold, and `Effect::Attach` for that session. Each
/// step asserts its result as well as its time. Observation ticks run between the events, as the
/// run loop does, so every draw follows fresh statuses.
#[test]
fn mouse_click_within_100_milliseconds_with_10_sessions() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let samples = ["working-thinking", "waiting-permission-bash", "idle-empty"];

    // One step: new screens, a tick, then the timed event and draw. Returns the elapsed time.
    let step = |launched: &mut Launched, round: usize, event: Option<Event>| {
        for id in 1..=TEN {
            set_screen_of(
                rig.screens(),
                id,
                samples[(round + id as usize) % samples.len()],
            );
        }
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        // The press lands where the last frame drew the row.
        render_lines(&mut launched.app, &launched.services, 110, 24);
        let started = Instant::now();
        if let Some(event) = event {
            launched.app.handle_event(&event, &mut launched.services);
            render_lines(&mut launched.app, &launched.services, 110, 24);
        }
        started.elapsed()
    };
    let row_of = |launched: &Launched, wanted: ListRow| -> u16 {
        let drawn = &launched.app.drawn;
        let index = drawn
            .lines
            .iter()
            .position(|line| *line == DrawnLine::Row(wanted.clone()))
            .unwrap_or_else(|| panic!("{wanted:?} is not drawn: {drawn:?}"));
        drawn.top + u16::try_from(index).unwrap()
    };
    let press_at = |row: u16| {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 4,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let mut slowest = Duration::ZERO;

    // A click on a row selects it.
    step(&mut launched, 0, None);
    let row = row_of(&launched, ListRow::Session(SessionId(6)));
    slowest = slowest.max(step(&mut launched, 1, Some(press_at(row))));
    assert_eq!(launched.app.selected, Some(Selected::Session(SessionId(6))));
    assert_eq!(launched.app.effect, None);

    // A click on the header selects it and folds the project, with its fsynced write.
    thread::sleep(Duration::from_millis(120));
    step(&mut launched, 2, None);
    let row = row_of(&launched, ListRow::Project(ProjectId(1)));
    slowest = slowest.max(step(&mut launched, 3, Some(press_at(row))));
    assert_eq!(launched.app.selected, Some(Selected::Project(ProjectId(1))));
    assert!(launched.app.projects.projects[0].folded);

    // Past the double-click window, the next header click unfolds.
    thread::sleep(Duration::from_millis(600));
    step(&mut launched, 4, None);
    let row = row_of(&launched, ListRow::Project(ProjectId(1)));
    step(&mut launched, 5, Some(press_at(row)));
    assert!(!launched.app.projects.projects[0].folded);

    // Two presses on one session row, the second inside the window: the second asks to attach.
    thread::sleep(Duration::from_millis(600));
    step(&mut launched, 6, None);
    let row = row_of(&launched, ListRow::Session(SessionId(3)));
    launched
        .app
        .handle_event(&press_at(row), &mut launched.services);
    assert_eq!(launched.app.effect, None);
    let started = Instant::now();
    launched
        .app
        .handle_event(&press_at(row), &mut launched.services);
    render_lines(&mut launched.app, &launched.services, 110, 24);
    slowest = slowest.max(started.elapsed());
    assert_eq!(launched.app.effect, Some(Effect::Attach(SessionId(3))));

    assert_key_budget(slowest, "the slowest mouse click");
}

/// SC-001, SC-009: with ten sessions whose screens keep changing, opening Settings, moving through
/// it, and toggling the bell and the default isolation (each with its fsynced write) each take
/// under 100 ms, handled and drawn. Observation ticks run between the keys, as the run loop does.
#[test]
fn settings_keys_within_100_milliseconds_with_10_sessions() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let plain = |code| press(code, KeyModifiers::NONE);
    let events = [
        key('s'),
        plain(KeyCode::Down),
        plain(KeyCode::Enter),
        plain(KeyCode::Enter),
        plain(KeyCode::Down),
        plain(KeyCode::Down),
        plain(KeyCode::Char(' ')),
        plain(KeyCode::Enter),
        plain(KeyCode::Up),
        plain(KeyCode::Up),
        plain(KeyCode::Up),
        plain(KeyCode::Esc),
    ];
    let samples = ["working-thinking", "waiting-permission-bash", "idle-empty"];

    let mut slowest = Duration::ZERO;
    for (index, event) in events.iter().enumerate() {
        for id in 1..=TEN {
            set_screen_of(
                rig.screens(),
                id,
                samples[(index + id as usize) % samples.len()],
            );
        }
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 80, 24);
        slowest = slowest.max(started.elapsed());
        thread::sleep(Duration::from_millis(120));
    }

    assert_eq!(launched.app.mode, oxherd::ui::Mode::Browse);
    assert!(launched.app.settings.bell_enabled, "the bell toggled twice");
    assert!(
        launched.app.settings.default_isolation,
        "the isolation toggled twice"
    );
    assert_key_budget(slowest, "the slowest Settings key");
}

/// FR-013, SC-001, SC-007: with ten sessions whose screens keep changing, opening the help
/// overlay, scrolling it with `PageDown`, `End`, and `Home`, and closing it each take under 100 ms,
/// handled and drawn. Observation ticks run between the keys, as the run loop does.
#[test]
fn help_keys_within_100_milliseconds_with_10_sessions() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let plain = |code| press(code, KeyModifiers::NONE);
    let events = [
        key('?'),
        plain(KeyCode::PageDown),
        plain(KeyCode::End),
        plain(KeyCode::Home),
        key('?'),
    ];
    let samples = ["working-thinking", "waiting-permission-bash", "idle-empty"];

    let mut slowest = Duration::ZERO;
    for (index, event) in events.iter().enumerate() {
        for id in 1..=TEN {
            set_screen_of(
                rig.screens(),
                id,
                samples[(index + id as usize) % samples.len()],
            );
        }
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 80, 24);
        slowest = slowest.max(started.elapsed());
        thread::sleep(Duration::from_millis(120));
    }

    assert_eq!(launched.app.mode, oxherd::ui::Mode::Browse);
    assert_key_budget(slowest, "the slowest help key");
}

/// SC-001, SC-010: with ten sessions whose screens keep changing, opening the Key bindings
/// section, moving to Stop, starting the capture, and the key that remaps it (with its fsynced
/// write) each take under 100 ms, handled and drawn. Observation ticks run between the keys.
#[test]
fn remapped_key_feedback_within_100_milliseconds_with_10_sessions() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let plain = |code| press(code, KeyModifiers::NONE);
    let mut events = vec![key('s')];
    events.extend(vec![plain(KeyCode::Down); 7]);
    events.push(plain(KeyCode::Enter));
    events.extend(vec![plain(KeyCode::Down); 9]);
    events.extend([plain(KeyCode::Enter), key('x'), plain(KeyCode::Esc)]);
    events.push(plain(KeyCode::Esc));
    let samples = ["working-thinking", "waiting-permission-bash", "idle-empty"];

    let mut slowest = Duration::ZERO;
    for (index, event) in events.iter().enumerate() {
        for id in 1..=TEN {
            set_screen_of(
                rig.screens(),
                id,
                samples[(index + id as usize) % samples.len()],
            );
        }
        launched
            .app
            .tick(launched.services.timer.now(), &mut launched.services);
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 80, 24);
        slowest = slowest.max(started.elapsed());
        thread::sleep(Duration::from_millis(120));
    }

    assert_eq!(launched.app.mode, oxherd::ui::Mode::Browse);
    let bindings = launched.app.settings.key_bindings;
    assert_eq!(
        bindings
            .first_key(oxherd::ui::keys::Action::Stop)
            .describe(),
        "x"
    );
    assert_key_budget(slowest, "the slowest key-bindings key");
}

/// SC-001, FR-004, SC-010 (constitution Technology Stack budget clause): from replacing the screen
/// of a real throwaway tmux agent to the row showing the new status takes at most 2 s, for Idle,
/// Working, and Waiting, and a Working → Idle or Waiting change has sounded its one bell by the
/// time the row shows it.
#[test]
fn status_change_visible_within_two_seconds() {
    let rig = SessionRig::with_screens(1);
    let (mut launched, _) = rig.launch();
    let bell = RecordingBell::default();
    launched.services.bell = Box::new(bell.clone());
    // No interval, so the count below does not depend on how far apart the rows appear.
    launched.services.timing.coalesce = Duration::ZERO;
    set_screen(rig.screens(), "working-thinking");
    tick_until_rows("the row to show Working", &mut launched, 14, |rows| {
        rows.iter().any(|row| row.contains("Working  session-1"))
    });
    assert_eq!(bell.rings(), 0, "Starting to Working never rings");
    // A session saved as Working is news only once this run has confirmed that it is Working.
    wait_until_observed(
        "the Working baseline to be decided",
        || {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services);
            launched
                .app
                .observations
                .get(&SessionId(1))
                .is_some_and(|observation| observation.decided)
        },
        |decided| *decided,
    );
    assert_eq!(bell.rings(), 0, "a steady Working never rings");

    for (sample, shown, rings) in [
        ("idle-empty", "Idle  session-1", 1),
        ("working-thinking", "Working  session-1", 1),
        ("waiting-permission-bash", "Waiting  session-1", 2),
    ] {
        let started = Instant::now();
        set_screen(rig.screens(), sample);
        tick_until_rows(shown, &mut launched, 14, |rows| {
            rows.iter().any(|row| row.contains(shown))
        });
        let elapsed = started.elapsed();

        assert_budget(elapsed <= Duration::from_secs(2), elapsed, shown);
        assert_eq!(bell.rings(), rings, "{shown}: rings by the time of the row");
    }
}

/// An event source with no events: it waits out each timeout as the terminal would, then ends the
/// run with a `q` once `window` has passed.
#[cfg(target_os = "linux")]
struct IdleFor {
    until: Instant,
}

#[cfg(target_os = "linux")]
impl oxherd::ui::EventSource for IdleFor {
    fn next(&mut self, timeout: Option<Duration>) -> std::io::Result<Option<Event>> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(Some(key('q')));
        }
        thread::sleep(timeout.map_or(left, |timeout| timeout.min(left)));
        Ok(None)
    }
}

/// `utime + stime` in clock ticks of the calling thread. Tests of this binary run in parallel
/// threads of one process, so `/proc/self/stat` would count their work too; the thread's own file
/// has the same format and counts only this test's loop.
#[cfg(target_os = "linux")]
fn thread_cpu_ticks() -> u64 {
    let stat = fs::read_to_string("/proc/thread-self/stat").unwrap();
    let rest: Vec<&str> = stat[stat.rfind(')').unwrap() + 1..]
        .split_whitespace()
        .collect();
    rest[11].parse::<u64>().unwrap() + rest[12].parse::<u64>().unwrap()
}

/// SC-009, L-16: with ten live sessions on an idle screen, the run loop idling for 5 s at 500 ms
/// ticks (draws, host polls, and screen captures included) uses under 2% of one core.
#[cfg(target_os = "linux")]
#[test]
fn ten_sessions_idle_cpu_under_two_percent() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 14, |rows| {
        rows[0].contains("Idle 10")
    });
    let mut terminal = Terminal::new(TestBackend::new(110, 14)).unwrap();
    let window = Duration::from_secs(5);
    let mut events = IdleFor {
        until: Instant::now() + window,
    };

    let cpu_before = thread_cpu_ticks();
    let started = Instant::now();
    run(
        &mut launched.app,
        &mut launched.services,
        &mut events,
        &mut terminal,
    )
    .unwrap();
    let elapsed_ticks = started.elapsed().as_secs_f64() * clock_ticks_per_second();
    let cpu_used = (thread_cpu_ticks() - cpu_before) as f64;

    assert!(launched.app.should_quit);
    assert!(
        cpu_used < elapsed_ticks * 0.02,
        "used {cpu_used} ticks of {elapsed_ticks:.0}"
    );
}

/// The idle CPU reading needs `/proc`.
#[cfg(not(target_os = "linux"))]
#[test]
fn ten_sessions_idle_cpu_under_two_percent() {
    eprintln!("skipped: process CPU time is read from /proc, which exists on Linux only");
}

// ---- 026: the live bar while attached (SC-009) ----

/// The client of an attach that stays for `until` and has no terminal: the loop that waits for it
/// is the real one.
#[cfg(target_os = "linux")]
#[derive(Debug)]
struct StayingClient {
    until: Instant,
}

#[cfg(target_os = "linux")]
impl oxherd::session_host::AttachClient for StayingClient {
    fn try_wait(&mut self) -> std::io::Result<bool> {
        Ok(Instant::now() >= self.until)
    }

    fn wait(&mut self) -> std::io::Result<()> {
        thread::sleep(self.until.saturating_duration_since(Instant::now()));
        Ok(())
    }

    fn pid(&self) -> Option<u32> {
        Some(std::process::id())
    }
}

/// The real gateway, except that an attach starts no tmux client (there is no terminal to give
/// it): everything the attached loop asks of the host, `list-clients` and the bar writes
/// included, is the real call. `bar_writes` and `client_asks` count those two.
#[cfg(target_os = "linux")]
#[derive(Debug)]
struct StayingHost {
    inner: Box<dyn oxherd::session_host::SessionGateway>,
    stay: Duration,
    bar_writes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    client_asks: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(target_os = "linux")]
impl oxherd::session_host::SessionGateway for StayingHost {
    fn liveness(&self) -> oxherd::session_host::Liveness {
        self.inner.liveness()
    }

    fn create(
        &self,
        request: &oxherd::session_host::CreateRequest,
    ) -> Result<oxherd::session_host::Created, oxherd::session_host::HostFailure> {
        self.inner.create(request)
    }

    fn remove(
        &self,
        handle: &oxherd::session_host::Handle,
    ) -> Result<(), oxherd::session_host::HostFailure> {
        self.inner.remove(handle)
    }

    fn attach(
        &self,
        _handle: &oxherd::session_host::Handle,
        _bars: &[oxherd::session_host::bar::SessionBar],
        _keys: oxherd::ui::keys::HostKeys,
        _theme: oxherd::ui::theme::Theme,
        _mouse: oxherd::session_host::HostMouse,
    ) -> Result<Box<dyn oxherd::session_host::AttachClient>, oxherd::session_host::HostFailure>
    {
        Ok(Box::new(StayingClient {
            until: Instant::now() + self.stay,
        }))
    }

    fn set_bars(
        &self,
        bars: &[oxherd::session_host::bar::SessionBar],
        theme: oxherd::ui::theme::Theme,
    ) -> Result<(), oxherd::session_host::HostFailure> {
        self.bar_writes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.set_bars(bars, theme)
    }

    fn attached_client(&self, pid: u32) -> Option<oxherd::session_host::ClientView> {
        self.client_asks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.attached_client(pid)
    }

    fn set_status_style(
        &self,
        theme: oxherd::ui::theme::Theme,
    ) -> Result<(), oxherd::session_host::HostFailure> {
        self.inner.set_status_style(theme)
    }

    fn screens(&self, handles: &[oxherd::session_host::Handle]) -> oxherd::session_host::Screens {
        self.inner.screens(handles)
    }

    fn send_text(
        &self,
        handle: &oxherd::session_host::Handle,
        text: &oxherd::sessions::prompt::PromptText,
    ) -> Result<(), oxherd::session_host::HostFailure> {
        self.inner.send_text(handle, text)
    }

    fn final_output(
        &self,
        handle: &oxherd::session_host::Handle,
    ) -> oxherd::session_host::FinalOutput {
        self.inner.final_output(handle)
    }

    fn detach(
        &self,
        handle: &oxherd::session_host::Handle,
    ) -> Result<(), oxherd::session_host::HostFailure> {
        self.inner.detach(handle)
    }
}

/// Enter once, which attaches the selected session, then `q` for every later read.
#[cfg(target_os = "linux")]
struct EnterThenQuit {
    entered: bool,
}

#[cfg(target_os = "linux")]
impl oxherd::ui::EventSource for EnterThenQuit {
    fn next(&mut self, _timeout: Option<Duration>) -> std::io::Result<Option<Event>> {
        if self.entered {
            return Ok(Some(key('q')));
        }
        self.entered = true;
        Ok(Some(press(KeyCode::Enter, KeyModifiers::NONE)))
    }
}

/// SC-009: attached to one of ten idle sessions for 5 s, the loop that follows the host (a poll
/// every 500 ms, one `list-clients` per poll, the bars rebuilt, nothing written when nothing
/// changed) uses under 2% of one core.
#[cfg(target_os = "linux")]
#[test]
fn ten_sessions_attached_idle_cpu_under_two_percent_with_the_live_bar() {
    attached_idle_budget(false);
}

/// 027 SC-007: the same run with Mouse on and a host that takes status clicks, so every bar
/// carries its click ranges. The ranges change nothing in the cost: still no bar written, still
/// under 2% of one core.
#[cfg(target_os = "linux")]
#[test]
fn ten_sessions_attached_idle_cpu_under_two_percent_with_mouse_on() {
    attached_idle_budget(true);
}

/// The attached idle run of SC-009 and 027 SC-007; `clickable` turns Mouse on over a host that
/// reports status clicks (a real host older than tmux 3.4 does not, so the flag is set here).
#[cfg(target_os = "linux")]
fn attached_idle_budget(clickable: bool) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 14, |rows| {
        rows[0].contains("Idle 10")
    });
    let bar_writes = Arc::new(AtomicUsize::new(0));
    let client_asks = Arc::new(AtomicUsize::new(0));
    let stay = Duration::from_secs(5);
    let placeholder: Box<dyn oxherd::session_host::SessionGateway> = Box::new(TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        PathBuf::from("tmux"),
        "oxherd-t-budget-unused".to_string(),
        Vec::new(),
        Duration::from_secs(2),
    ));
    let inner = std::mem::replace(&mut launched.services.host, placeholder);
    launched.services.host = Box::new(StayingHost {
        inner,
        stay,
        bar_writes: bar_writes.clone(),
        client_asks: client_asks.clone(),
    });
    launched.app.selected = Some(Selected::Session(SessionId(1)));
    if clickable {
        launched.app.settings.mouse_enabled = true;
        launched.app.host_status_clicks = true;
        assert_eq!(
            launched.app.effective_mouse(),
            oxherd::session_host::HostMouse::On
        );
    }
    let mut terminal = Terminal::new(TestBackend::new(110, 14)).unwrap();
    let mut events = EnterThenQuit { entered: false };

    let cpu_before = thread_cpu_ticks();
    let started = Instant::now();
    run(
        &mut launched.app,
        &mut launched.services,
        &mut events,
        &mut terminal,
    )
    .unwrap();
    let elapsed_ticks = started.elapsed().as_secs_f64() * clock_ticks_per_second();
    let cpu_used = (thread_cpu_ticks() - cpu_before) as f64;

    assert!(launched.app.should_quit);
    // The loop followed the host the whole time, and nothing changed, so it wrote no bar.
    assert!(
        client_asks.load(Ordering::SeqCst) >= 8,
        "{} polls asked for the client",
        client_asks.load(Ordering::SeqCst)
    );
    assert_eq!(bar_writes.load(Ordering::SeqCst), 0);
    assert!(
        cpu_used < elapsed_ticks * 0.02,
        "used {cpu_used} ticks of {elapsed_ticks:.0}"
    );
}

/// The idle CPU reading needs `/proc`.
#[cfg(not(target_os = "linux"))]
#[test]
fn ten_sessions_attached_idle_cpu_under_two_percent_with_the_live_bar() {
    eprintln!("skipped: process CPU time is read from /proc, which exists on Linux only");
}

/// The idle CPU reading needs `/proc`.
#[cfg(not(target_os = "linux"))]
#[test]
fn ten_sessions_attached_idle_cpu_under_two_percent_with_mouse_on() {
    eprintln!("skipped: process CPU time is read from /proc, which exists on Linux only");
}

// ---- 020: the two-pane draw (SC-008) ----

/// SC-008: with ten Idle sessions, the two-pane draw at 200×60 (the full `render`, chrome and
/// cards included) takes under 100 ms, whatever the spinner frame, and shows every card.
#[test]
fn ten_sessions_two_pane_draw_at_200x60_within_100_milliseconds() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 14, |rows| {
        rows[0].contains("Idle 10")
    });
    let mut terminal = Terminal::new(TestBackend::new(200, 60)).unwrap();
    let mut slowest = Duration::ZERO;
    for _ in 0..20 {
        let started = Instant::now();
        terminal
            .draw(|frame| {
                let _ = oxherd::ui::render::render(frame, &mut launched.app, &launched.services);
            })
            .unwrap();
        slowest = slowest.max(started.elapsed());
        thread::sleep(Duration::from_millis(30));
    }
    let buffer = terminal.backend().buffer();
    let text: String = (0..60)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .map(|(x, y)| buffer[(x, y)].symbol())
        .collect();
    assert!(text.contains("╭ Projects"), "two panes expected");
    assert!(text.contains("session-10"), "every card is drawn");
    assert_budget(
        slowest <= Duration::from_millis(100),
        slowest,
        "the two-pane draw with ten sessions at 200x60",
    );
}

// ---- 010: missing project directories (SC-006) ----

/// SC-006: with ten sessions and a second saved project whose directory does not exist, the
/// launch up to and including the first draw takes under 1 s, and that draw already marks the
/// project `missing` (FR-002).
#[test]
fn ten_sessions_launch_with_a_missing_project_is_interactive_within_one_second() {
    let rig = SessionRig::sleeping_with_missing_project(TEN);

    let (mut launched, started) = rig.launch();
    let rows = render_lines(&mut launched.app, &launched.services, 140, 16);
    let elapsed = started.elapsed();

    assert!(
        rows.iter().any(|row| row.contains("session-10")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.contains("gone  missing  Starting")),
        "{rows:?}"
    );
    assert!(
        rows.iter().all(|row| !row.contains("api  missing")),
        "{rows:?}"
    );
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the first draw with ten sessions and a missing project",
    );
}

/// SC-006: with two saved projects, one of them missing, and no session, the run loop idling for
/// 6 s (so at least two availability passes run) uses under 2% of one core, and the missing
/// project still shows its mark at the end.
#[cfg(target_os = "linux")]
#[test]
fn idle_cpu_with_a_missing_project_stays_under_two_percent() {
    let rig = SessionRig::sleeping_with_missing_project(0);
    let (mut launched, _) = rig.launch();
    let mut terminal = Terminal::new(TestBackend::new(140, 8)).unwrap();
    let window = Duration::from_secs(6);
    let mut events = IdleFor {
        until: Instant::now() + window,
    };

    let cpu_before = thread_cpu_ticks();
    let started = Instant::now();
    run(
        &mut launched.app,
        &mut launched.services,
        &mut events,
        &mut terminal,
    )
    .unwrap();
    let elapsed_ticks = started.elapsed().as_secs_f64() * clock_ticks_per_second();
    let cpu_used = (thread_cpu_ticks() - cpu_before) as f64;

    assert!(launched.app.should_quit);
    // At least one pass ran in the window: the schedule moved past its first due time.
    assert!(
        launched
            .app
            .next_check
            .is_some_and(|due| due >= Duration::from_secs(4)),
        "{:?}",
        launched.app.next_check
    );
    let rows = render_lines(&mut launched.app, &launched.services, 140, 8);
    assert!(
        rows.iter()
            .any(|row| row.contains("gone  missing  Starting")),
        "{rows:?}"
    );
    assert!(
        cpu_used < elapsed_ticks * 0.02,
        "used {cpu_used} ticks of {elapsed_ticks:.0}"
    );
}

/// The idle CPU reading needs `/proc`.
#[cfg(not(target_os = "linux"))]
#[test]
fn idle_cpu_with_a_missing_project_stays_under_two_percent() {
    eprintln!("skipped: process CPU time is read from /proc, which exists on Linux only");
}

// ---- 004: isolated workspaces ----

/// SC-002 of 004: with a repository of 9,000 files, an isolated session is running (its agent has
/// started in the worktree) within 3 s of the confirm. The form is opened first: the live check is
/// not part of the confirm.
#[test]
fn isolated_session_running_within_three_seconds() {
    let names: Vec<String> = (0..9_000)
        .map(|number| format!("file-{number:04}.txt"))
        .collect();
    let files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), "content\n"))
        .collect();
    let mut rig = IsolatedRig::build(&files, &[], SessionTiming::default());
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    rig.press_char('n');

    let started = Instant::now();
    rig.confirm();
    common::wait_until("the agent to write its directory", || {
        fs::read_to_string(&out).is_ok_and(|text| !text.trim().is_empty())
    });
    let elapsed = started.elapsed();

    assert_eq!(
        fs::read_to_string(&out).unwrap().trim(),
        canonical(&rig.workspace_path("session-1"))
            .display()
            .to_string()
    );
    assert_budget(
        elapsed <= Duration::from_secs(3),
        elapsed,
        "the session start",
    );
}

/// Plan Performance Goals of 004: opening the form, with the availability and the uncommitted
/// check it shows, takes at most 100 ms on a small repository (in-process key handling plus draw).
/// The best of three opens is judged, each closed with Esc: the other tests of this binary run in
/// parallel and load the CPU, which would otherwise fail a cost far below the budget.
#[test]
fn isolated_form_open_within_key_budget() {
    let mut rig = IsolatedRig::new();
    fs::write(rig.project.join("dirty.txt"), "uncommitted\n").unwrap();

    let mut fastest = Duration::MAX;
    for _ in 0..3 {
        // Timed from inside the spawn lock, so a wait for another test thread is not counted.
        let (rows, elapsed) = serialized(|| {
            let started = Instant::now();
            rig.launched
                .app
                .handle_event(&key('n'), &mut rig.launched.services);
            let rows = rig.screen(110, 12);
            (rows, started.elapsed())
        });
        assert!(
            rows.iter()
                .any(|row| row.contains("Isolated workspace: on")),
            "the form is not open: {rows:#?}"
        );
        assert!(
            rows.iter().any(|row| row.contains("Uncommitted changes")),
            "the uncommitted check is not shown: {rows:#?}"
        );
        fastest = fastest.min(elapsed);
        rig.press_code(KeyCode::Esc);
        assert_eq!(rig.launched.app.mode, Mode::Browse);
    }

    assert_key_budget(fastest, "opening the form");
}

/// SC-009, Q-17: with ten sessions and a 50,000-character prompt in the Quick prompt input, each
/// key is handled and drawn in under 100 ms on an 80×24 screen: Right, Down, End, a typed
/// character, and `Ctrl+J`. The editor starts two characters under the limit, so the two keys
/// that add text are accepted and end at the limit rather than being refused.
#[test]
fn prompt_keys_within_100ms() {
    let rig = SessionRig::with_screens(TEN);
    let (mut launched, _) = rig.launch();
    set_screen(rig.screens(), "idle-empty");
    tick_until_rows("ten Idle sessions", &mut launched, 24, |rows| {
        rows[0].contains("Idle 10")
    });
    let down = press(KeyCode::Down, KeyModifiers::NONE);
    for _ in 0..2 {
        if matches!(launched.app.mode, Mode::QuickPrompt(_)) {
            break;
        }
        launched.app.handle_event(&down, &mut launched.services);
        launched.app.handle_event(&key('p'), &mut launched.services);
    }
    assert!(
        matches!(launched.app.mode, Mode::QuickPrompt(_)),
        "the input is not open: {:?}",
        launched.app.mode
    );

    // 20 lines of about 2,500 characters: Down and End have somewhere to go, and every draw has
    // to window a long line.
    let line = format!("{}\n", "x".repeat(2_499));
    let text = line.repeat((PROMPT_LIMIT - 2) / line.len());
    let text = format!("{text}{}", "x".repeat(PROMPT_LIMIT - 2 - text.len()));
    launched
        .app
        .handle_event(&Event::Paste(text), &mut launched.services);
    for _ in 0..30 {
        launched.app.handle_event(
            &press(KeyCode::Up, KeyModifiers::NONE),
            &mut launched.services,
        );
    }

    let events = [
        press(KeyCode::Right, KeyModifiers::NONE),
        press(KeyCode::Down, KeyModifiers::NONE),
        press(KeyCode::End, KeyModifiers::NONE),
        key('y'),
        press(KeyCode::Char('j'), KeyModifiers::CONTROL),
    ];
    for event in &events {
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        let rows = render_lines(&mut launched.app, &launched.services, 80, 24);
        let elapsed = started.elapsed();

        assert!(
            matches!(launched.app.mode, Mode::QuickPrompt(_)),
            "{event:?} closed the input: {rows:?}"
        );
        assert_key_budget(elapsed, format!("{event:?}"));
    }
}

// ---- 011: final output of an ended session ----

/// SC-001, SC-004: with a real throwaway tmux host holding the ended pane of an agent that printed
/// 300 lines, Enter on the Exited row (the `final_output` call, the key handling, and the first
/// draw) shows the end of the output within 500 ms, and the detach key shows the list again, with
/// the same row selected, within 500 ms.
#[test]
fn final_output_view_opens_within_500_ms() {
    const BUDGET: Duration = Duration::from_millis(500);
    let env = TempEnv::new();
    let guard = HostGuard::new();
    env.symlink_real_tmux();
    let script: String = (1..=300)
        .map(|n| format!("printf 'line %s\\n' {n}\n"))
        .collect();
    env.write_script("claude", &format!("#!/bin/sh\n{script}exit 1\n"), 0o755);
    env.fake_tool("agy");
    let project = canonical(&{
        let dir = env.home().join("api");
        fs::create_dir_all(&dir).unwrap();
        dir
    });
    seed_sessions(
        &env,
        &[(1, "api", project.to_str().unwrap(), false, false)],
        &[],
    );
    let mut launch = launch_env(&env, &env.home());
    launch.agent_env = vec![
        (OsString::from("PATH"), env.path_value()),
        (OsString::from("HOME"), env.home_value()),
        (OsString::from("LANG"), OsString::from("C.UTF-8")),
    ];
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        socket_name: guard.socket().to_string(),
        ..LaunchDeps::default()
    };
    let mut launched = serialized(|| run_launch(&launch, &deps)).unwrap();
    launched.app.handle_event(&key('n'), &mut launched.services);
    serialized(|| {
        launched.app.handle_event(
            &press(KeyCode::Enter, KeyModifiers::NONE),
            &mut launched.services,
        );
    });
    wait_until_observed(
        "the session to show Exited",
        || {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services);
            launched
                .app
                .sessions
                .get(SessionId(1))
                .map(|session| session.status)
        },
        |status| *status == Some(SessionStatus::Exited),
    );
    launched.app.selected = Some(Selected::Session(SessionId(1)));

    // Timed from inside the spawn lock, so a wait for another test thread is not counted.
    let (rows, opened) = serialized(|| {
        let started = Instant::now();
        launched.app.handle_event(
            &press(KeyCode::Enter, KeyModifiers::NONE),
            &mut launched.services,
        );
        let rows = render_lines(&mut launched.app, &launched.services, 110, 24);
        (rows, started.elapsed())
    });
    assert!(
        matches!(
            &launched.app.mode,
            Mode::FinalOutput(view) if matches!(&view.content, OutputContent::Lines(_))
        ),
        "the view is not open: {rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains("line 300")), "{rows:?}");
    assert_budget(opened <= BUDGET, opened, "opening the final output view");

    let started = Instant::now();
    launched.app.handle_event(
        &press(KeyCode::Char(']'), KeyModifiers::CONTROL),
        &mut launched.services,
    );
    render_lines(&mut launched.app, &launched.services, 110, 24);
    let detached = started.elapsed();
    assert_eq!(launched.app.mode, Mode::Browse);
    assert_eq!(launched.app.selected, Some(Selected::Session(SessionId(1))));
    assert_budget(
        detached <= BUDGET,
        detached,
        "leaving the final output view",
    );
}

// ---- 015: diagnostics view ----

/// SC-004, plan.md Performance Goals of 015: with the real `tmux -V` probe and the real
/// `list-panes` listing, `i` (the key handling, which gathers the report, and the first draw on an
/// 80×24 screen) takes under 100 ms. The best of three opens is judged, each closed with Esc: the
/// other tests of this binary run in parallel and load the CPU, which would otherwise fail a cost
/// far below the budget.
#[test]
fn diagnostics_view_opens_within_100ms() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    env.symlink_real_tmux();
    env.fake_tool("claude");
    env.fake_tool("agy");
    let launch = launch_env(&env, &env.home());
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        socket_name: guard.socket().to_string(),
        ..LaunchDeps::default()
    };
    let mut launched = serialized(|| run_launch(&launch, &deps)).unwrap();

    let mut fastest = Duration::MAX;
    for _ in 0..3 {
        // Timed from inside the spawn lock, so a wait for another test thread is not counted.
        let (rows, elapsed) = serialized(|| {
            let started = Instant::now();
            launched.app.handle_event(&key('i'), &mut launched.services);
            let rows = render_lines(&mut launched.app, &launched.services, 80, 24);
            (rows, started.elapsed())
        });
        assert!(
            matches!(launched.app.mode, Mode::Diagnostics(_)),
            "the view is not open: {rows:#?}"
        );
        assert!(
            rows.iter().any(|row| row.contains("Diagnostics")),
            "the view is not drawn: {rows:#?}"
        );
        fastest = fastest.min(elapsed);
        launched.app.handle_event(
            &press(KeyCode::Esc, KeyModifiers::NONE),
            &mut launched.services,
        );
        assert_eq!(launched.app.mode, Mode::Browse);
    }

    assert_key_budget(fastest, "opening the diagnostics view");
}

// ---- 012: Antigravity sessions ----

/// SC-002 of 012: the new Antigravity row is on the screen within 1 s of the confirm.
#[test]
fn antigravity_row_within_1_s_of_confirm() {
    let mut rig = AntigravityRig::new(
        |env| {
            env.fake_antigravity_waiting_for_ready();
        },
        "unused",
    );
    rig.press_char('n');

    let started = Instant::now();
    rig.confirm();
    let row = rig.row_with("Antigravity");
    let elapsed = started.elapsed();

    assert!(row.is_some_and(|row| row.contains("Starting")));
    assert_budget(
        elapsed <= Duration::from_secs(1),
        elapsed,
        "the Antigravity row",
    );
}

/// Ticks `rig` until a row holds `text`, as `tick_until_rows` does for a session rig: the tick
/// does not take the spawn lock of `AntigravityRig::tick`, which parallel tests hold while they
/// spawn, so a measured wait is the status change and not the wait for that lock.
fn tick_unserialized_until_row(rig: &mut AntigravityRig, what: &str, text: &str) {
    tick_until_rows(what, &mut rig.launched, 14, |rows| {
        rows.iter().any(|row| row.contains(text))
    });
}

/// FR-016, SC-006: from the ready screen to Idle (full status), and from the end of the agent to
/// Exited, each within 2 s. The fake prints its box when the test says so and ends when the test says so.
#[test]
fn antigravity_status_change_within_2_s() {
    let mut rig = AntigravityRig::new(
        |env| {
            let body = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' 'Loading workspace…'\n\
                 while [ ! -e '{ready}' ]; do /bin/sleep 0.05; done\n\
                 printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
                 while [ ! -e '{end}' ]; do /bin/sleep 0.05; done\n",
                ready = env.antigravity_ready_trigger().display(),
                end = env.root().join("end").display(),
            );
            env.write_script("agy", &body, 0o755);
        },
        "unused",
    );
    rig.create_default();
    for _ in 0..4 {
        rig.tick();
    }
    let row = rig.row_with("Antigravity").unwrap();
    assert!(row.contains("Starting"), "{row:?}");

    let started = Instant::now();
    fs::write(rig.env.antigravity_ready_trigger(), "").unwrap();
    tick_unserialized_until_row(&mut rig, "Idle", "◇ Idle");
    let ready = started.elapsed();
    assert_budget(ready <= Duration::from_secs(2), ready, "ready to Idle");

    let started = Instant::now();
    fs::write(rig.env.root().join("end"), "").unwrap();
    tick_unserialized_until_row(&mut rig, "Exited", "Exited");
    let ended = started.elapsed();
    assert_budget(
        ended <= Duration::from_secs(2),
        ended,
        "the agent end to Exited",
    );
}

/// FR-001, SC-001 of 013: from the agent asking for permission to Waiting, within 2 s. The fake
/// shows its ready box, then clears the screen and asks when the test says so.
#[test]
fn antigravity_waiting_within_2_s() {
    let mut rig = AntigravityRig::new(
        |env| {
            let body = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
                 while [ ! -e '{ask}' ]; do /bin/sleep 0.05; done\n\
                 printf '\\033[2J\\033[H'\n\
                 printf '%s\\n' ' Antigravity wants to run a command:' '' '   cargo test' '' \
                 ' Do you want to allow this?' ' ❯ 1. Yes' '   2. No'\n\
                 while :; do /bin/sleep 1; done\n",
                ask = env.root().join("ask").display(),
            );
            env.write_script("agy", &body, 0o755);
        },
        "unused",
    );
    rig.create_default();
    rig.tick_until_row("Idle", "◇ Idle");

    let started = Instant::now();
    fs::write(rig.env.root().join("ask"), "").unwrap();
    tick_unserialized_until_row(&mut rig, "Waiting", "◆ Waiting");
    let waiting = started.elapsed();
    assert_budget(
        waiting <= Duration::from_secs(2),
        waiting,
        "the permission request to Waiting",
    );
}

// ---- 022: the acting control verbs (CA-19) ----

/// A manager in a private tmux server over one git project `api`, with a fake `claude` that draws
/// an idle screen and then reads its input. `oxherd ctl` runs against it. Fields drop in order:
/// the pane that runs the binary first, then the guard, which kills every agent and the private
/// session host, then the directories.
struct CtlRig {
    server: TmuxTestServer,
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
}

impl CtlRig {
    fn new() -> Self {
        let env = TempEnv::new();
        common::register_repository(&env, "api");
        let agents = FakeAgentDir::new();
        std::os::unix::fs::symlink(real_tmux(), agents.path().join("tmux")).unwrap();
        // A second tool that is installed, so no missing-tool notice takes rows of the screen.
        common::write_executable(&agents.path().join("agy"), "#!/bin/sh\nexit 0\n", 0o755);
        let screen = env.root().join("idle-screen");
        fs::write(&screen, common::sample_body("idle-empty")).unwrap();
        common::write_executable(
            &agents.claude(),
            format!(
                "#!/bin/sh\nprintf '\\033[H\\033[2J'\ncat '{}'\nstty raw -echo\nexec cat > /dev/null\n",
                screen.display()
            ),
            0o755,
        );
        let guard = HostGuard::for_binary();
        let server = TmuxTestServer::new(&env);
        Self {
            server,
            guard,
            agents,
            env,
        }
    }

    /// `PATH` of the binary and of every agent: the fake agents, then tmux and the system tools.
    fn path(&self) -> OsString {
        let mut dirs = vec![self.agents.path().to_path_buf()];
        dirs.extend(real_tmux().parent().map(Path::to_path_buf));
        dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        std::env::join_paths(dirs).unwrap()
    }

    /// Starts the manager and waits for its project list.
    fn start(&self) {
        let command = format!(
            "env -i PATH='{}' HOME='{}' TERM=xterm-256color NO_COLOR=1 LANG=C.UTF-8 \
             TMUX_TMPDIR='{}' '{}'; echo exit=$? > '{}'; sleep 30",
            self.path().to_string_lossy(),
            self.env.home().display(),
            self.guard.tmux_tmpdir().unwrap().display(),
            env!("CARGO_BIN_EXE_oxherd"),
            exit_file(&self.env).display(),
        );
        self.server.new_session(SESSION, 120, 12, Some(&command));
        self.wait_for_text("the project list", "▾ ");
    }

    fn wait_for_text(&self, what: &str, text: &str) {
        wait_until_observed(
            what,
            || self.server.capture_pane(SESSION),
            |screen| screen.contains(text),
        );
    }
}

/// CA-19, SC-002: `oxherd ctl spawn <project> <name> --no-isolation` is answered, with the session
/// started, within 2 s of the command being run.
#[test]
fn ctl_spawn_without_isolation_is_answered_within_two_seconds() {
    let rig = CtlRig::new();
    rig.start();

    let started = Instant::now();
    let run = common::ctl_spawn(&rig.env, "api", "quick-look", &["--no-isolation"]);
    let elapsed = started.elapsed();

    assert_eq!(run.code(), Some(0), "stderr: {}", run.stderr);
    assert_budget(
        elapsed <= Duration::from_secs(2),
        elapsed,
        "ctl spawn --no-isolation",
    );
    rig.wait_for_text("the new session row", "quick-look");
}

/// CA-19, SC-002: `oxherd ctl send <session> <prompt>` to an Idle session is answered, with the
/// prompt delivered, within 2 s of the command being run.
#[test]
fn ctl_send_is_answered_within_two_seconds() {
    let rig = CtlRig::new();
    rig.start();
    rig.server.send_keys(SESSION, &["n"]);
    rig.wait_for_text("the new-session form", "Enter Create");
    rig.server.send_keys(SESSION, &["Enter"]);
    rig.wait_for_text("the Idle row", "Idle  session-1");

    let started = Instant::now();
    let run = common::ctl_send(&rig.env, "session-1", "go on");
    let elapsed = started.elapsed();

    assert_eq!(run.code(), Some(0), "stderr: {}", run.stderr);
    assert_budget(elapsed <= Duration::from_secs(2), elapsed, "ctl send");
}
