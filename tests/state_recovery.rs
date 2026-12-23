#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! State recovery against a real throwaway tmux host (feature 008, quickstart §3). Each test owns
//! its host through a `HostGuard`, which kills every agent and the server on drop.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oxherd::clock::FixedClock;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::process::{StdForegroundRunner, StdProcessRunner};
use oxherd::session_host::{
    AgentState, CreateRequest, Handle, Liveness, SessionGateway, TmuxGateway,
};
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::keys::KeyBindings;
use oxherd::ui::theme::Theme;
use oxherd::ui::{NoticeKind, Selected};

use common::{
    HostGuard, TempEnv, TmuxTestServer, canonical, fake_agent_screens_recording, key, launch_env,
    real_tmux, seed_sessions, seed_state, serialized, set_screen, snapshot_dir, state_dir,
    wait_until, wait_until_observed,
};

/// A real gateway on the private host of `guard`; its agents get a minimal `PATH` and a UTF-8 locale.
fn gateway(env: &TempEnv, guard: &HostGuard) -> TmuxGateway {
    TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        vec![
            (OsString::from("PATH"), OsString::from("/usr/bin:/bin")),
            (OsString::from("HOME"), env.home_value()),
            // tmux prints a tab as `_` to a client whose locale is not UTF-8.
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ],
        Duration::from_secs(5),
    )
}

/// Starts `program` as session `oxherd-<id>` in the home directory of `env`.
fn start(gateway: &TmuxGateway, env: &TempEnv, id: u64, program: PathBuf) -> u32 {
    gateway
        .create(&CreateRequest {
            handle: Handle::of(SessionId(id)),
            program,
            dir: env.home(),
            size: (80, 24),
            bar: oxherd::ui::session_bar::first_bar(
                Handle::of(SessionId(id)),
                "agent",
                KeyBindings::default().host_keys(),
            ),
            keys: KeyBindings::default().host_keys(),
            theme: Theme::Dark,
            mouse: oxherd::session_host::HostMouse::Off,
            env_names: Vec::new(),
        })
        .unwrap()
        .pid
}

/// An agent that runs until `stop` exists.
fn agent_until(env: &TempEnv, stop: &Path) -> PathBuf {
    env.write_script(
        "agent",
        &format!(
            "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.1; done\n",
            stop.display()
        ),
        0o755,
    )
}

fn epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The activity the host lists for `oxherd-<id>`; `None` while the session or the value is absent.
fn activity_of(gateway: &TmuxGateway, id: u64) -> Option<u64> {
    match gateway.liveness() {
        Liveness::Listing(panes) => panes
            .get(Handle::of(SessionId(id)).as_str())
            .and_then(|pane| pane.activity),
        _ => None,
    }
}

#[test]
fn empty_private_host_lists_empty() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let gateway = gateway(&env, &guard);
    let stop = env.root().join("stop");
    start(&gateway, &env, 1, agent_until(&env, &stop));
    assert!(matches!(gateway.liveness(), Liveness::Listing(panes) if panes.len() == 1));

    // The last agent ends on its own: the host holds its pane, ended, until the session is
    // removed.
    fs::write(&stop, "").unwrap();
    wait_until_observed(
        "the host to list the ended pane",
        || gateway.liveness(),
        |liveness| matches!(liveness, Liveness::Listing(panes) if panes.values().all(|pane| pane.dead) && panes.len() == 1),
    );
    let handle = Handle::of(SessionId(1));
    assert_eq!(gateway.liveness().state_of(&handle), AgentState::Ended);

    // Removing it empties the host, and the server is still up: `list-sessions` exits 0
    // (`HostGuard::tmux` panics otherwise).
    gateway.remove(&handle).unwrap();
    assert_eq!(guard.tmux(&["list-sessions"]), "");
    assert_eq!(gateway.liveness(), Liveness::Listing(Default::default()));
}

#[test]
fn window_activity_tracks_last_output() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let gateway = gateway(&env, &guard);
    let go = env.root().join("go");
    let program = env.write_script(
        "agent",
        &format!(
            "#!/bin/sh\necho first\nwhile [ ! -e '{}' ]; do sleep 0.1; done\necho second\n\
             while :; do sleep 1; done\n",
            go.display()
        ),
        0o755,
    );
    let started = epoch_seconds();
    start(&gateway, &env, 1, program);

    // The first print sets an activity time no later than now.
    wait_until_observed(
        "the activity of the first print",
        || activity_of(&gateway, 1),
        |activity| {
            activity.is_some_and(|at| started.saturating_sub(5) <= at && at <= epoch_seconds())
        },
    );
    let first = activity_of(&gateway, 1).unwrap();

    // The second print comes in a later epoch second and moves the activity to it.
    wait_until("the clock to move to the next second", || {
        epoch_seconds() > first
    });
    let released = epoch_seconds();
    fs::write(&go, "").unwrap();
    wait_until_observed(
        "the activity of the second print",
        || activity_of(&gateway, 1),
        |activity| activity.is_some_and(|at| at >= released),
    );
}

// ---- damaged state with running agents (quickstart §3 scenarios 1 and 2) ----

/// 2026-12-14T09:08:07Z, the time of the damaged copy's name.
const FIXED_SECONDS: u64 = 1_797_239_287;
const DAMAGED_COPY: &str = "state.json.damaged-20261214T090807Z";

/// `run_launch` in this process on the private host of `guard`: real tmux, fake agent tools, an
/// interactive terminal, and the fixed clock.
fn launch_on(env: &TempEnv, guard: &HostGuard) -> Launched {
    if !env.bin().join("tmux").exists() {
        env.symlink_real_tmux();
        env.fake_tool("claude");
        env.fake_tool("agy");
    }
    let mut launch = launch_env(env, &env.home());
    launch.agent_env = vec![
        (OsString::from("PATH"), env.path_value()),
        (OsString::from("HOME"), env.home_value()),
        // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
        (OsString::from("LANG"), OsString::from("C.UTF-8")),
    ];
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(FIXED_SECONDS))),
        socket_name: guard.socket().to_string(),
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch, &deps)).unwrap()
}

/// An agent that writes every byte it receives to `out`.
fn recording_agent(env: &TempEnv, id: u64) -> (PathBuf, PathBuf) {
    let out = env.root().join(format!("input-{id}"));
    let program = env.write_script(
        &format!("recording-{id}"),
        &format!(
            "#!/bin/sh\nstty raw -echo\nexec cat > '{}'\n",
            out.display()
        ),
        0o755,
    );
    (program, out)
}

/// Starts `oxherd-1` to `oxherd-<count>` on the host and returns the file each one records its
/// input in.
fn start_recording_agents(gateway: &TmuxGateway, env: &TempEnv, count: u64) -> Vec<PathBuf> {
    (1..=count)
        .map(|id| {
            let (program, out) = recording_agent(env, id);
            start(gateway, env, id, program);
            out
        })
        .collect()
}

/// The host names of the Unassigned rows of `launched`, in display order.
fn unassigned_names(launched: &Launched) -> Vec<String> {
    launched
        .app
        .unassigned
        .rows()
        .iter()
        .map(|row| row.handle.as_str().to_string())
        .collect()
}

/// The names of the damaged copies in the state directory.
fn damaged_copies(env: &TempEnv) -> Vec<String> {
    fs::read_dir(state_dir(env))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("state.json.damaged-"))
        .collect()
}

#[test]
fn damaged_state_lists_running_sessions_unassigned() {
    for count in [0, 2, 10] {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let gateway = gateway(&env, &guard);
        let inputs = start_recording_agents(&gateway, &env, count);
        seed_state(&env, "not json");

        let launched = launch_on(&env, &guard);

        // The damaged file is kept byte for byte, and one notice names the copy.
        let copy = state_dir(&env).join(DAMAGED_COPY);
        assert_eq!(fs::read(&copy).unwrap(), b"not json", "N = {count}");
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "N = {count}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState);
        assert!(
            notices[0].lines[0].contains(&copy.display().to_string()),
            "N = {count}: {notices:?}"
        );

        // Every running agent is listed, in natural order, as Working.
        let expected: Vec<String> = (1..=count).map(|id| format!("oxherd-{id}")).collect();
        assert_eq!(unassigned_names(&launched), expected, "N = {count}");
        for row in launched.app.unassigned.rows() {
            assert_eq!(row.status, SessionStatus::Working, "N = {count}");
        }

        // Nothing was sent to the agents and none was ended.
        match gateway.liveness() {
            // With no agent there is no host yet.
            Liveness::NoServer if count == 0 => {}
            Liveness::Listing(panes) => {
                assert_eq!(panes.len() as u64, count, "N = {count}");
                assert!(panes.values().all(|pane| !pane.dead), "N = {count}");
            }
            other => panic!("N = {count}: {other:?}"),
        }
        for input in inputs {
            assert_eq!(fs::read(&input).unwrap_or_default(), b"", "N = {count}");
        }
    }
}

#[test]
fn unassigned_relisted_after_relaunch() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let gateway = gateway(&env, &guard);
    start_recording_agents(&gateway, &env, 2);
    seed_state(&env, "not json");

    let first = launch_on(&env, &guard);
    assert_eq!(unassigned_names(&first), ["oxherd-1", "oxherd-2"]);
    assert_eq!(first.app.notices.len(), 1);
    drop(first);

    let again = launch_on(&env, &guard);

    // The damage was reported once: the second launch finds the replacement file valid.
    assert!(again.app.notices.is_empty(), "{:?}", again.app.notices);
    assert_eq!(damaged_copies(&env), [DAMAGED_COPY]);
    assert_eq!(unassigned_names(&again), ["oxherd-1", "oxherd-2"]);
    assert!(
        again
            .app
            .unassigned
            .rows()
            .iter()
            .all(|row| row.status == SessionStatus::Working)
    );
}

// ---- acting on an Unassigned session (quickstart §3 scenario 3) ----

/// Starts `program` as the host session `name`, which no record claims.
fn start_named(gateway: &TmuxGateway, env: &TempEnv, name: &str, program: PathBuf) {
    gateway
        .create(&CreateRequest {
            handle: Handle::listed(name),
            program,
            dir: env.home(),
            size: (80, 24),
            bar: oxherd::ui::session_bar::first_bar(
                Handle::listed(name),
                "agent",
                KeyBindings::default().host_keys(),
            ),
            keys: KeyBindings::default().host_keys(),
            theme: Theme::Dark,
            mouse: oxherd::session_host::HostMouse::Off,
            env_names: Vec::new(),
        })
        .unwrap();
}

/// A launched app driven in this process: keys go in, and `tick` runs on the real clock.
struct Driven {
    launched: Launched,
    started: Instant,
    origin: Duration,
}

impl Driven {
    fn new(launched: Launched) -> Self {
        let origin = launched.services.timer.now();
        Self {
            launched,
            started: Instant::now(),
            origin,
        }
    }

    fn press(&mut self, keys: &str) {
        for c in keys.chars() {
            serialized(|| {
                self.launched
                    .app
                    .handle_event(&key(c), &mut self.launched.services);
            });
        }
    }

    fn tick(&mut self) {
        let now = self.origin + self.started.elapsed();
        serialized(|| self.launched.app.tick(now, &mut self.launched.services));
    }

    fn select(&mut self, name: &str) {
        self.launched.app.selected = Some(Selected::Unassigned(Handle::listed(name)));
    }

    fn status(&self, name: &str) -> Option<SessionStatus> {
        self.launched
            .app
            .unassigned
            .get(&Handle::listed(name))
            .map(|row| row.status)
    }
}

#[test]
fn stop_and_delete_act_on_an_unrecorded_running_session() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let gateway = gateway(&env, &guard);
    let project = canonical(&{
        let dir = env.home().join("api");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("keep.txt"), "kept").unwrap();
        dir
    });
    seed_sessions(
        &env,
        &[(1, "api", project.to_str().unwrap(), false, false)],
        &[],
    );
    // Neither agent is told to end by anything but the manager.
    let never = env.root().join("never");
    start_named(&gateway, &env, "scratch", agent_until(&env, &never));
    start_named(&gateway, &env, "other", agent_until(&env, &never));

    let mut driven = Driven::new(launch_on(&env, &guard));
    assert!(driven.launched.app.notices.is_empty());
    assert_eq!(
        unassigned_names(&driven.launched),
        ["other", "scratch"],
        "both sessions are Unassigned"
    );
    let project_before = snapshot_dir(&project);

    // Stop + y: the agent ends within the grace period and the row shows Exited.
    driven.select("scratch");
    driven.press("Sy");
    wait_until("the stopped row to show Exited", || {
        driven.tick();
        driven.status("scratch") == Some(SessionStatus::Exited)
    });
    assert_eq!(driven.status("other"), Some(SessionStatus::Working));
    // The host holds the stopped session's ended pane until it is deleted.
    let panes = guard.tmux(&["list-panes", "-a", "-F", "#{session_name} #{pane_dead}"]);
    assert!(panes.lines().any(|pane| pane == "scratch 1"), "{panes}");

    // Delete + y on a running one: it is ended and removed from the host and from the list.
    driven.select("other");
    driven.press("Xy");
    wait_until("the deleted row to leave the list", || {
        driven.tick();
        driven.status("other").is_none()
    });
    assert!(!guard.tmux(&["list-sessions"]).contains("other"));

    // The Exited row stays until it is deleted, and Delete takes it off the list.
    assert_eq!(driven.status("scratch"), Some(SessionStatus::Exited));
    driven.select("scratch");
    driven.press("Xy");
    assert_eq!(driven.status("scratch"), None);
    assert!(driven.launched.app.unassigned.rows().is_empty());
    assert!(!guard.tmux(&["list-sessions"]).contains("scratch"));

    // No file or directory was removed, and no record was written.
    assert_eq!(snapshot_dir(&project), project_before);
    assert!(driven.launched.app.sessions.sessions.is_empty());
    assert!(driven.launched.app.notices.is_empty());
}

// ---- the manager is killed (quickstart §3 scenario 4) ----

/// The tmux session, on the test server, of the manager that is killed.
const MANAGER: &str = "manager";
const RELAUNCHED: &str = "relaunched";
const KILLED_ROWS: [&str; 3] = ["session-1", "session-2", "session-3"];

/// Runs the built binary in a pane `name` of `server`, with its tmux socket in the private
/// directory of `guard`. The shell lingers after the binary ends, so the pane stays readable.
fn start_manager(env: &TempEnv, guard: &HostGuard, server: &TmuxTestServer, name: &str) {
    let path = std::env::join_paths([env.bin(), "/usr/bin".into(), "/bin".into()]).unwrap();
    let command = format!(
        "env -i PATH='{}' HOME='{}' TERM=xterm-256color NO_COLOR=1 LANG=C.UTF-8 TMUX_TMPDIR='{}' '{}'; sleep 30",
        path.to_string_lossy(),
        env.home().display(),
        guard.tmux_tmpdir().unwrap().display(),
        env!("CARGO_BIN_EXE_oxherd"),
    );
    server.new_session(name, 120, 12, Some(&command));
}

/// The pid of the process the shell of pane `name` runs in the foreground.
fn manager_pid(server: &TmuxTestServer, name: &str) -> i32 {
    let pane: i32 = server.display(name, "#{pane_pid}").parse().unwrap();
    let mut found = None;
    wait_until_observed(
        "the oxherd process in the pane",
        || {
            let output = Command::new("pgrep")
                .args(["-P", &pane.to_string()])
                .output()
                .unwrap();
            found = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .and_then(|line| line.trim().parse::<i32>().ok());
            found
        },
        Option::is_some,
    );
    found.unwrap()
}

/// The sessions of the private host, as `(name, pane_dead)` in name order.
fn host_panes(guard: &HostGuard) -> Vec<(String, String)> {
    let listing = guard.tmux(&["list-panes", "-a", "-F", "#{session_name} #{pane_dead}"]);
    let mut panes: Vec<(String, String)> = listing
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(name, dead)| (name.to_string(), dead.to_string()))
        .collect();
    panes.sort();
    panes
}

#[test]
fn killed_manager_leaves_agents_running() {
    let env = TempEnv::new();
    // Declared after `env` and dropped before it; the guard outlives the panes that run the binary.
    let guard = HostGuard::for_binary();
    let server = TmuxTestServer::new(&env);
    env.symlink_real_tmux();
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
    let out = env.root().join("agent-input");
    let screens = fake_agent_screens_recording(&env, "claude", &out, false);
    set_screen(&screens, "working-thinking");

    // Three agents run under the first manager, each on a Working screen.
    start_manager(&env, &guard, &server, MANAGER);
    wait_until_observed(
        "the project list",
        || server.capture_pane(MANAGER),
        |screen| screen.contains("api"),
    );
    for name in KILLED_ROWS {
        server.send_keys(MANAGER, &["n"]);
        wait_until_observed(
            "the new-session form",
            || server.capture_pane(MANAGER),
            |screen| screen.contains("Enter Create"),
        );
        server.send_keys(MANAGER, &["Enter"]);
        let row = format!("Working  {name}");
        wait_until_observed(
            "the new session to show Working",
            || server.capture_pane(MANAGER),
            |screen| screen.contains(&row),
        );
    }
    // The agent records raw once it has set the terminal; its output file exists by then.
    wait_until("the agents to record", || out.exists());
    let running = vec![
        ("oxherd-1".to_string(), "0".to_string()),
        ("oxherd-2".to_string(), "0".to_string()),
        ("oxherd-3".to_string(), "0".to_string()),
    ];
    assert_eq!(host_panes(&guard), running);

    // The manager dies without any chance to clean up.
    let pid = manager_pid(&server, MANAGER);
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(pid).unwrap(),
        rustix::process::Signal::KILL,
    )
    .unwrap();
    wait_until("the manager to be gone", || {
        !Path::new(&format!("/proc/{pid}")).exists()
    });

    // The agents are alive and nothing was typed into them.
    assert_eq!(host_panes(&guard), running);
    assert_eq!(fs::read(&out).unwrap_or_default(), b"");

    // The next manager finds all three, on their own screens, and has nothing to report.
    start_manager(&env, &guard, &server, RELAUNCHED);
    for name in KILLED_ROWS {
        let row = format!("Working  {name}");
        wait_until_observed(
            "the relaunched manager to show the row",
            || server.capture_pane(RELAUNCHED),
            |screen| screen.contains(&row),
        );
    }
    let screen = server.capture_pane(RELAUNCHED);
    assert!(!screen.contains("Unassigned"), "{screen}");
    assert!(!screen.contains("damaged"), "{screen}");
    // A bell would raise the bell flag of the window it was written to.
    assert_eq!(
        server.display(RELAUNCHED, "#{window_bell_flag}"),
        "0",
        "{screen}"
    );
    assert_eq!(host_panes(&guard), running);
    assert_eq!(fs::read(&out).unwrap_or_default(), b"");
}

// ---- the session host disappears (quickstart §3 scenarios 5 and 6) ----

/// How many `HostLost` notices the main screen shows.
fn host_lost_notices(driven: &Driven) -> usize {
    driven
        .launched
        .app
        .notices
        .iter()
        .filter(|notice| notice.kind == NoticeKind::HostLost)
        .count()
}

/// The status of record `id`.
fn record_status(driven: &Driven, id: u64) -> Option<SessionStatus> {
    driven
        .launched
        .app
        .sessions
        .get(SessionId(id))
        .map(|session| session.status)
}

/// Two recorded sessions `oxherd-1` and `oxherd-2` running `program` under a launched manager.
fn driven_with_two_records(env: &TempEnv, guard: &HostGuard, program: &Path) -> Driven {
    let gateway = gateway(env, guard);
    let project = canonical(&{
        let dir = env.home().join("api");
        fs::create_dir_all(&dir).unwrap();
        dir
    });
    seed_sessions(
        env,
        &[(1, "api", project.to_str().unwrap(), false, false)],
        &[(1, 1, "one", "working"), (2, 1, "two", "working")],
    );
    for id in [1, 2] {
        start(&gateway, env, id, program.to_path_buf());
    }
    let driven = Driven::new(launch_on(env, guard));
    assert!(driven.launched.app.notices.is_empty());
    assert_eq!(record_status(&driven, 1), Some(SessionStatus::Working));
    assert_eq!(record_status(&driven, 2), Some(SessionStatus::Working));
    driven
}

#[test]
fn killed_host_shows_message_once() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let never = env.root().join("never");
    let mut driven = driven_with_two_records(&env, &guard, &agent_until(&env, &never));

    // The pids are recorded for the residue check before the server takes the agents with it.
    guard.pane_pids();
    guard.tmux(&["kill-server"]);

    wait_until("every row to show Exited", || {
        driven.tick();
        record_status(&driven, 1) == Some(SessionStatus::Exited)
            && record_status(&driven, 2) == Some(SessionStatus::Exited)
    });
    assert_eq!(host_lost_notices(&driven), 1);
    assert_eq!(driven.launched.app.notices.len(), 1);

    // Later ticks add nothing, and the records are kept.
    for _ in 0..3 {
        thread::sleep(Duration::from_millis(600));
        driven.tick();
    }
    assert_eq!(host_lost_notices(&driven), 1);
    assert_eq!(driven.launched.app.sessions.sessions.len(), 2);
}

#[test]
fn last_agent_exit_keeps_host_and_shows_no_message() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    let stop = env.root().join("stop");
    let mut driven = driven_with_two_records(&env, &guard, &agent_until(&env, &stop));

    // Both agents end on their own: the host stays up with nothing in it.
    fs::write(&stop, "").unwrap();
    wait_until("every row to show Exited", || {
        driven.tick();
        record_status(&driven, 1) == Some(SessionStatus::Exited)
            && record_status(&driven, 2) == Some(SessionStatus::Exited)
    });
    assert_eq!(host_lost_notices(&driven), 0);
    assert!(driven.launched.app.notices.is_empty());
    // The host also holds both ended panes, so their output can be read until Delete.
    assert_eq!(
        guard.tmux(&["list-panes", "-a", "-F", "#{session_name} #{pane_dead}"]),
        "oxherd-1 1\noxherd-2 1\n"
    );
}

// ---- nothing is removed (SC-006, FR-007, FR-021) ----

/// A project directory with a nested file, a symlink and a `.git` marker, which no recovery path
/// may touch.
fn user_project(env: &TempEnv) -> PathBuf {
    let dir = env.home().join("api");
    fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join(".git/refs/heads/main"), "0000\n").unwrap();
    fs::write(dir.join("src/keep.txt"), "kept").unwrap();
    std::os::unix::fs::symlink("src/keep.txt", dir.join("link")).unwrap();
    canonical(&dir)
}

/// Every path of `before` is still in `after`, and each one that is not the state file is
/// unchanged. Files that are new in `after` are allowed (the damaged copy, the agents' scripts).
fn assert_nothing_removed(before: &common::DirSnapshot, after: &common::DirSnapshot, what: &str) {
    for (path, entry) in before {
        let now = after
            .get(path)
            .unwrap_or_else(|| panic!("{what}: {} was removed", path.display()));
        if path.file_name().is_some_and(|name| name == "state.json") {
            continue;
        }
        assert_eq!(now, entry, "{what}: {} changed", path.display());
    }
}

#[test]
fn recovery_paths_remove_no_file() {
    // An Unassigned Delete (a running session, then an Exited one).
    {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let gateway = gateway(&env, &guard);
        let project = user_project(&env);
        seed_sessions(
            &env,
            &[(1, "api", project.to_str().unwrap(), false, false)],
            &[],
        );
        let never = env.root().join("never");
        start_named(&gateway, &env, "scratch", agent_until(&env, &never));
        start_named(&gateway, &env, "other", agent_until(&env, &never));
        let mut driven = Driven::new(launch_on(&env, &guard));
        let before = snapshot_dir(env.root());

        driven.select("scratch");
        driven.press("Sy");
        wait_until("the stopped row to show Exited", || {
            driven.tick();
            driven.status("scratch") == Some(SessionStatus::Exited)
        });
        driven.select("other");
        driven.press("Xy");
        wait_until("the deleted row to leave the list", || {
            driven.tick();
            driven.status("other").is_none()
        });
        driven.select("scratch");
        driven.press("Xy");
        assert_eq!(driven.status("scratch"), None);

        assert_nothing_removed(&before, &snapshot_dir(env.root()), "Unassigned Delete");
    }

    // A damaged-state launch: the file is renamed, never deleted, and the project is untouched.
    {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let gateway = gateway(&env, &guard);
        let project = user_project(&env);
        start_recording_agents(&gateway, &env, 2);
        seed_state(&env, "not json");
        let before = snapshot_dir(env.root());
        let project_before = snapshot_dir(&project);

        let launched = launch_on(&env, &guard);
        assert_eq!(launched.app.notices.len(), 1);

        let after = snapshot_dir(env.root());
        assert_nothing_removed(&before, &after, "damaged-state launch");
        assert_eq!(snapshot_dir(&project), project_before);
    }

    // A host loss: the records, the project and every other path stay.
    {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let project = user_project(&env);
        let never = env.root().join("never");
        let program = agent_until(&env, &never);
        let gateway = gateway(&env, &guard);
        seed_sessions(
            &env,
            &[(1, "api", project.to_str().unwrap(), false, false)],
            &[(1, 1, "one", "working"), (2, 1, "two", "working")],
        );
        for id in [1, 2] {
            start(&gateway, &env, id, program.clone());
        }
        let mut driven = Driven::new(launch_on(&env, &guard));
        let before = snapshot_dir(env.root());

        guard.pane_pids();
        guard.tmux(&["kill-server"]);
        wait_until("every row to show Exited", || {
            driven.tick();
            record_status(&driven, 1) == Some(SessionStatus::Exited)
                && record_status(&driven, 2) == Some(SessionStatus::Exited)
        });
        assert_eq!(host_lost_notices(&driven), 1);

        assert_nothing_removed(&before, &snapshot_dir(env.root()), "host loss");
    }
}
