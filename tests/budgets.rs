#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Performance budgets (R-19). This is the only test file with wall-clock assertions; each bound
//! is an upper limit, and waiting for a state still goes through `common::wait_until_observed`.

mod common;

use std::collections::VecDeque;
use std::fs;
use std::time::{Duration, Instant};

use oxherd::ui::{App, run};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use common::{
    SCREEN_40X7, SESSION, TmuxTestServer, env_with_both_tools, start_oxherd, wait_for_exit_file,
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
    let mut events = VecDeque::from([Event::Key(KeyEvent::new_with_kind(
        KeyCode::Char('q'),
        KeyModifiers::NONE,
        KeyEventKind::Press,
    ))]);
    let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();

    let started = Instant::now();
    run(&mut app, &mut events, &mut terminal).unwrap();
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
