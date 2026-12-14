#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Performance budgets (R-19). This is the only test file with wall-clock assertions; each bound
//! is an upper limit, and waiting for a state still goes through `common::wait_until_observed`.

mod common;

use std::collections::VecDeque;
use std::fs;
use std::time::{Duration, Instant};

use oxherd::projects::probe::StdDirProbe;
use oxherd::session_counts::NoSessions;
use oxherd::store::{FileSink, StateLocation};
use oxherd::ui::{App, PathContext, Services, run};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use common::{
    SCREEN_40X7, SESSION, TempEnv, TmuxTestServer, env_with_both_tools, key, launch_in_process,
    press, render_lines, seed_state, start_oxherd, state_json, wait_for_exit_file, wait_for_screen,
    wait_until_observed,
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
        counts: Box::new(NoSessions),
        dirs: Box::new(StdDirProbe),
        paths: PathContext::default(),
        location: StateLocation::new(state_dir.path().to_path_buf()),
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
