#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Performance budgets (R-19). This is the only test file with wall-clock assertions; each bound
//! is an upper limit, and waiting for a state still goes through `common::wait_until_observed`.

mod common;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use oxherd::adapters::ToolLookup;
use oxherd::clock::SystemClock;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::process::{StdForegroundRunner, StdPollTimer, StdProcessRunner, SystemSignals};
use oxherd::projects::probe::StdDirProbe;
use oxherd::session_host::TmuxGateway;
use oxherd::sessions::stop::SessionTiming;
use oxherd::store::{FileSink, StateLocation};
use oxherd::ui::{App, EventSource, NoticeKind, PathContext, Services, run};
use oxherd::workspace::GitWorkspaces;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use common::{
    FakeAgentDir, HostGuard, IsolatedRig, SCREEN_40X7, SESSION, TempEnv, TmuxTestServer, canonical,
    env_with_both_tools, key, launch_env, launch_in_process, press, real_tmux, render_lines,
    seed_sessions, seed_state, serialized, start_oxherd, state_json, wait_for_exit_file,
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
    assert!(elapsed <= Duration::from_secs(1), "took {elapsed:?}");
}

/// SC-002: a `q` key event sets Quit in under 100 ms, through the public `oxherd::ui` API.
#[test]
fn q_sets_quit_within_100_milliseconds() {
    let mut app = App::default();
    let state_dir = tempfile::tempdir().unwrap();
    let mut services = Services {
        sink: Box::new(FileSink::new(StateLocation::new(
            state_dir.path().to_path_buf(),
        ))),
        dirs: Box::new(StdDirProbe),
        paths: PathContext::default(),
        location: StateLocation::new(state_dir.path().to_path_buf()),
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
        limit: 10,
        agent_env_names: Vec::new(),
        terminal_size: || (80, 24),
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
    assert!(elapsed < Duration::from_millis(100), "took {elapsed:?}");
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
    assert!(elapsed <= Duration::from_secs(1), "took {elapsed:?}");
}

/// Idle CPU stays under 2% of one core over a 2 s window, and the screen is unchanged after it.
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
    assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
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
    assert!(elapsed <= Duration::from_secs(1), "took {elapsed:?}");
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

    assert!(slowest < Duration::from_millis(100), "took {slowest:?}");
}

/// SC-006: fold and unfold with 50 projects include the real fsynced write to a temp directory.
#[test]
fn fold_with_50_projects_stays_within_100_milliseconds_per_event() {
    let env = TempEnv::new();
    seed_projects(&env, 50);
    let events = [key('f'), key('f'), key('f')];

    let slowest = slowest_event(&env, &events);

    assert!(slowest < Duration::from_millis(100), "took {slowest:?}");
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

    assert!(slowest < Duration::from_millis(100), "took {slowest:?}");
}

// ---- SC-009: ten sessions ----

/// How many sessions the budgets below run with: the limit of M-S-LIMIT.
const TEN: u64 = 10;

/// One project `api` with ten Working sessions whose agents are `sleep` panes in a real throwaway
/// tmux host. Declare it before the [`Launched`] taken from it: fields drop in order, so the
/// launch goes first, then the guard (which kills every agent), then the directories.
struct TenSessions {
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
}

impl TenSessions {
    fn new() -> Self {
        let env = TempEnv::new();
        let agents = FakeAgentDir::new();
        agents.fake_agent_sleep();
        let guard = HostGuard::new();
        let project = canonical(&{
            let dir = env.home().join("api");
            fs::create_dir_all(&dir).unwrap();
            dir
        });
        let names: Vec<String> = (1..=TEN).map(|id| format!("session-{id}")).collect();
        let sessions: Vec<(u64, u64, &str, &str)> = (1..=TEN)
            .zip(&names)
            .map(|(id, name)| (id, 1, name.as_str(), "working"))
            .collect();
        seed_sessions(
            &env,
            &[(1, "api", project.to_str().unwrap(), false, false)],
            &sessions,
        );
        for id in 1..=TEN {
            guard.tmux(&[
                "new-session",
                "-d",
                "-s",
                &format!("oxherd-{id}"),
                "sleep",
                "300",
            ]);
        }
        Self { guard, agents, env }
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

/// SC-009: with ten sessions the launch, up to and including the first draw, takes under 1 s.
#[test]
fn ten_sessions_launch_is_interactive_within_one_second() {
    let rig = TenSessions::new();

    let (mut launched, started) = rig.launch();
    let rows = render_lines(&mut launched.app, &launched.services, 110, 14);
    let elapsed = started.elapsed();

    assert!(
        rows.iter().any(|row| row.contains("session-10")),
        "{rows:?}"
    );
    assert!(elapsed <= Duration::from_secs(1), "took {elapsed:?}");
}

/// SC-009: with ten sessions each key is handled and drawn in under 100 ms: navigation over every
/// row and back, and a fold and unfold with their fsynced write.
#[test]
fn ten_sessions_key_feedback_within_100ms() {
    let rig = TenSessions::new();
    let (mut launched, _) = rig.launch();
    let down = press(KeyCode::Down, KeyModifiers::NONE);
    let up = press(KeyCode::Up, KeyModifiers::NONE);
    let events: Vec<Event> = std::iter::repeat_n(down, TEN as usize)
        .chain(std::iter::repeat_n(up, TEN as usize))
        .chain([key('f'), key('f')])
        .collect();

    let mut slowest = Duration::ZERO;
    for event in &events {
        let started = Instant::now();
        launched.app.handle_event(event, &mut launched.services);
        render_lines(&mut launched.app, &launched.services, 110, 14);
        slowest = slowest.max(started.elapsed());
    }

    assert!(slowest < Duration::from_millis(100), "took {slowest:?}");
}

/// An event source with no events: it waits out each timeout as the terminal would, then ends the
/// run with a `q` once `window` has passed.
struct IdleFor {
    until: Instant,
}

impl EventSource for IdleFor {
    fn next(&mut self, timeout: Option<Duration>) -> io::Result<Option<Event>> {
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

/// SC-009: with ten Working sessions, the run loop idling for 5 s (draws and host polls included)
/// uses under 2% of one core.
#[cfg(target_os = "linux")]
#[test]
fn ten_sessions_idle_cpu_under_two_percent() {
    let rig = TenSessions::new();
    let (mut launched, _) = rig.launch();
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
        rig.workspace_path("session-1").display().to_string()
    );
    assert!(elapsed <= Duration::from_secs(3), "took {elapsed:?}");
}

/// Plan Performance Goals of 004: opening the form, with the availability and the uncommitted
/// check it shows, takes at most 100 ms on a small repository (in-process key handling plus draw).
#[test]
fn isolated_form_open_within_key_budget() {
    let mut rig = IsolatedRig::new();
    fs::write(rig.project.join("dirty.txt"), "uncommitted\n").unwrap();

    let started = Instant::now();
    rig.press_char('n');
    let rows = rig.screen(110, 12);
    let elapsed = started.elapsed();

    assert!(
        rows.iter()
            .any(|row| row.contains("Isolated workspace: on")),
        "the form is not open: {rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("Uncommitted changes")),
        "the uncommitted check is not shown: {rows:#?}"
    );
    assert!(elapsed <= Duration::from_millis(100), "took {elapsed:?}");
}
