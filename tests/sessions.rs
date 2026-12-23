#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Sessions through the main screen, in-process: `run_launch` with a real throwaway tmux server
//! (one `HostGuard` socket per test), fake `claude` shell scripts on `PATH`, key events fed to the
//! `App`, a real `FileSink` on a temp state directory.

mod common;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use oxherd::adapters::ToolLookup;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::process::{
    ChildEnv, ProcessOutput, ProcessRunner, RunError, StdForegroundRunner, StdProcessRunner,
};
use oxherd::session_host::{AgentState, Handle, HostMouse, TmuxGateway};
use oxherd::sessions::stop::{SessionTiming, StopPhase};
use oxherd::sessions::{SessionId, SessionStatus, ToolId};
use oxherd::ui::theme::ColorDepth;
use oxherd::ui::{Effect, Mode, Notice, NoticeKind, Selected};
use ratatui::crossterm::event::KeyCode;

use common::{
    FakeAgentDir, HostGuard, TempEnv, TmuxTestServer, ToolCase, canonical, choose_tool, key,
    launch_env, press, read_state, real_tmux, render_lines, seed_sessions_of, serialized,
    snapshot_dir, state_dir, type_text, wait_for_groups_gone, wait_until, without_time,
};

/// The locale of the user's terminal. tmux 3.3a prints control characters (the tabs of the listing
/// format) as `_` to a client whose environment names no UTF-8 locale.
const LOCALE: &str = "C.UTF-8";

const SENTINEL_NAME: &str = "OXHERD_SENTINEL";
const SENTINEL_VALUE: &str = "s3cr3t-sentinel-value-9f2c";

/// One project `api` in a temp home, a real private tmux host on its own socket, a launched main
/// screen, and a directory of fake agents on `PATH`. Fields drop in order: the launch first, then
/// the host guard (which kills every agent), then the agent and environment directories.
struct Rig {
    launched: Launched,
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
    project: PathBuf,
    timing: SessionTiming,
    tool: ToolCase,
}

impl Rig {
    /// A rig whose fake agent is `tool`.
    fn new(tool: ToolCase) -> Self {
        Self::with_home_file(tool, None)
    }

    /// A rig whose stops and polls take `timing`.
    fn timed(tool: ToolCase, timing: SessionTiming) -> Self {
        Self::build_timed(tool, None, &[], |_| {}, timing)
    }

    /// `home_file` is a file name and content written into `HOME` before the launch.
    fn with_home_file(tool: ToolCase, home_file: Option<(&str, &str)>) -> Self {
        Self::build(tool, home_file, &[], |_| {})
    }

    /// Records `sessions` (`(id, project id, name, status)`) before the launch; `prepare` runs
    /// after the state is written and before the launch, to put agents into the host.
    fn seeded(
        tool: ToolCase,
        sessions: &[(u64, u64, &str, &str)],
        prepare: impl FnOnce(&HostGuard),
    ) -> Self {
        Self::build(tool, None, sessions, prepare)
    }

    fn build(
        tool: ToolCase,
        home_file: Option<(&str, &str)>,
        sessions: &[(u64, u64, &str, &str)],
        prepare: impl FnOnce(&HostGuard),
    ) -> Self {
        Self::build_timed(tool, home_file, sessions, prepare, SessionTiming::default())
    }

    fn build_timed(
        tool: ToolCase,
        home_file: Option<(&str, &str)>,
        sessions: &[(u64, u64, &str, &str)],
        prepare: impl FnOnce(&HostGuard),
        timing: SessionTiming,
    ) -> Self {
        let env = TempEnv::new();
        let agents = FakeAgentDir::for_tool(tool);
        let guard = HostGuard::new();
        let project = canonical(&{
            let dir = env.home().join("api");
            fs::create_dir_all(&dir).unwrap();
            dir
        });
        if let Some((name, content)) = home_file {
            fs::write(env.home().join(name), content).unwrap();
        }
        seed_sessions_of(
            &env,
            tool,
            &[(1, "api", project.to_str().unwrap(), false, false)],
            sessions,
        );
        prepare(&guard);
        let launched = launch(&env, &guard, &agents, timing);
        Self {
            launched,
            guard,
            agents,
            env,
            project,
            timing,
            tool,
        }
    }

    /// Quits and starts oxherd again on the same state directory and the same host.
    fn relaunch(self) -> Self {
        let Self {
            launched,
            guard,
            agents,
            env,
            project,
            timing,
            tool,
        } = self;
        drop(launched);
        let launched = launch(&env, &guard, &agents, timing);
        Self {
            launched,
            guard,
            agents,
            env,
            project,
            timing,
            tool,
        }
    }

    fn press_char(&mut self, c: char) {
        self.launched
            .app
            .handle_event(&key(c), &mut self.launched.services);
    }

    fn press_code(&mut self, code: KeyCode) {
        self.launched.app.handle_event(
            &press(code, ratatui::crossterm::event::KeyModifiers::NONE),
            &mut self.launched.services,
        );
    }

    /// Enter, with process spawns serialized against script writes in other test threads.
    fn confirm(&mut self) {
        serialized(|| self.press_code(KeyCode::Enter));
    }

    /// `n`: the form, with the tool of this rig picked.
    fn open_form(&mut self) {
        self.press_char('n');
        choose_tool(
            &mut self.launched.app,
            &mut self.launched.services,
            self.tool,
        );
    }

    /// `n`, then Enter: a session with the proposed name.
    fn create_default(&mut self) {
        self.open_form();
        self.confirm();
    }

    fn clear_name_and_type(&mut self, name: &str) {
        for _ in 0..40 {
            self.press_code(KeyCode::Backspace);
        }
        type_text(&mut self.launched.app, &mut self.launched.services, name);
    }

    fn screen(&mut self, width: u16, height: u16) -> Vec<String> {
        render_lines(
            &mut self.launched.app,
            &self.launched.services,
            width,
            height,
        )
    }

    /// The notices about sessions, the host, or saving: everything but the missing-tool notice
    /// the fake `PATH` always raises for Antigravity.
    fn session_notices(&self) -> Vec<&Notice> {
        self.launched
            .app
            .notices
            .iter()
            .filter(|notice| notice.kind != NoticeKind::MissingTools)
            .collect()
    }

    fn out_file(&self, name: &str) -> PathBuf {
        self.env.root().join(name)
    }

    fn form_errors(&self) -> Vec<String> {
        match &self.launched.app.mode {
            Mode::NewSession(form) => form.errors.clone(),
            other => panic!("not the form: {other:?}"),
        }
    }

    /// The saved state as JSON.
    fn state(&self) -> serde_json::Value {
        serde_json::from_slice(&read_state(&self.env)).unwrap()
    }

    /// The names of the sessions of this test's tmux server.
    fn host_sessions(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .guard
            .tmux(&["list-sessions", "-F", "#{session_name}"])
            .lines()
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }
}

/// `run_launch` in this process on the rig's directories and host socket, with the environment of
/// a user's terminal.
fn launch(
    env: &TempEnv,
    guard: &HostGuard,
    agents: &FakeAgentDir,
    timing: SessionTiming,
) -> Launched {
    let path = agent_path(agents);
    let mut launch = launch_env(env, &env.home());
    launch.path = Some(path.clone());
    launch.agent_env = vec![
        (OsString::from("PATH"), path),
        (OsString::from("HOME"), env.home_value()),
        (OsString::from("LANG"), OsString::from(LOCALE)),
        (
            OsString::from(SENTINEL_NAME),
            OsString::from(SENTINEL_VALUE),
        ),
    ];
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        socket_name: guard.socket().to_string(),
        timing,
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch, &deps)).unwrap()
}

/// `PATH` of the launch and of the agents: the fake agents first, then the system directories
/// (the fake scripts call `sleep`, `cat`, `env`, `stty`) and the one holding tmux.
fn agent_path(agents: &FakeAgentDir) -> OsString {
    let mut dirs = vec![agents.path().to_path_buf()];
    dirs.extend(real_tmux().parent().map(Path::to_path_buf));
    dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    std::env::join_paths(dirs).unwrap()
}

/// Reads `path` as text, or an empty string when it is not there yet.
fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn form_opens_with_tool_proposed_name_and_disabled_switch(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();

    rig.open_form();

    // Wide enough for the reason row with the long temp path of macOS (`/private/var/folders/…`).
    let rows = rig.screen(200, 10);
    let form: Vec<&str> = rows.iter().map(|row| row.trim_end()).collect();
    assert!(form.contains(&"New session in \"api\""), "{form:?}");
    assert!(
        form.contains(&format!("  Tool: {}", tool.display).as_str()),
        "{form:?}"
    );
    assert!(form.contains(&"> Name: session-1"), "{form:?}");
    // The project is a plain directory: the switch is off and disabled, with its reason.
    assert!(form.contains(&"  Isolated workspace: off"), "{form:?}");
    assert!(
        form.iter()
            .any(|row| row.starts_with("Isolation unavailable: ")
                && row.ends_with("is not the top folder of a git repository.")),
        "{form:?}"
    );
    assert_eq!(
        form[9], "Enter Create  Tab Next field  Esc Cancel",
        "{form:?}"
    );
    assert!(rig.host_sessions_or_none().is_empty());
}

impl Rig {
    /// The sessions of the host, or none when no server runs.
    /// `<session> <pane_dead>` of every pane the host holds, sorted: the host keeps the pane of an
    /// ended agent (`pane_dead` 1) until Delete.
    fn host_panes(&self) -> Vec<String> {
        if self.guard.pane_count() == 0 {
            return Vec::new();
        }
        let mut panes: Vec<String> = self
            .guard
            .tmux(&["list-panes", "-a", "-F", "#{session_name} #{pane_dead}"])
            .lines()
            .map(str::to_string)
            .collect();
        panes.sort();
        panes
    }

    fn host_sessions_or_none(&self) -> Vec<String> {
        if self.guard.pane_count() == 0 {
            Vec::new()
        } else {
            self.host_sessions()
        }
    }
}

fn confirm_starts_the_agent_in_the_project_dir_and_selects_the_row(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    let out = rig.out_file("pwd.txt");
    rig.agents.fake_agent_pwd(&out);

    rig.create_default();

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(1)))
    );
    let rows = rig.screen(110, 6);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!(">     ◌ Starting  session-1  {}  project dir", tool.display),
        "{rows:?}"
    );
    wait_until("the fake agent wrote its directory", || {
        read_text(&out).ends_with('\n')
    });
    assert_eq!(read_text(&out).trim_end(), rig.project.to_str().unwrap());

    let state = rig.state();
    assert_eq!(state["version"], 17);
    assert_eq!(state["next_session_id"], 2);
    let session = &state["sessions"][0];
    assert_eq!(session["handle"], "oxherd-1");
    assert_eq!(session["name"], "session-1");
    assert_eq!(session["tool"], tool.id);
    assert_eq!(session["status"], "starting");
    assert_eq!(session["isolated"], false);
    assert_eq!(rig.host_sessions(), ["oxherd-1"]);
}

#[allow(non_snake_case)]
fn fix_login_collides_with_Fix_Login(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.open_form();
    rig.clear_name_and_type("Fix-Login");
    rig.confirm();
    assert_eq!(rig.launched.app.sessions.sessions[0].name, "Fix-Login");

    rig.open_form();
    rig.clear_name_and_type("fix-login");
    rig.confirm();

    assert_eq!(
        rig.form_errors(),
        ["\"Fix-Login\" already exists in this project (names ignore letter case)."]
    );
    assert_eq!(rig.launched.app.sessions.sessions.len(), 1);
    assert_eq!(rig.host_sessions(), ["oxherd-1"]);
}

/// A runner that records every argument of every call and then runs it for real.
#[derive(Debug)]
struct RecordingRunner {
    inner: StdProcessRunner,
    argv: Arc<Mutex<Vec<OsString>>>,
}

impl ProcessRunner for RecordingRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.argv
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(args.iter().map(|arg| arg.to_os_string()));
        self.inner.run(program, args, env, timeout)
    }

    fn run_with_input(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: &[u8],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.argv
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(args.iter().map(|arg| arg.to_os_string()));
        self.inner
            .run_with_input(program, args, env, input, timeout)
    }
}

/// Every file under `dir`, recursively.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_under(&path));
        } else {
            files.push(path);
        }
    }
    files
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Replaces the host of the launch with a real gateway whose runner records every argv; returns
/// the record.
fn record_host_argv(
    rig: &mut Rig,
    agent_env: Vec<(OsString, OsString)>,
) -> Arc<Mutex<Vec<OsString>>> {
    let argv = Arc::new(Mutex::new(Vec::new()));
    rig.launched.services.host = Box::new(TmuxGateway::new(
        Box::new(RecordingRunner {
            inner: StdProcessRunner::new(),
            argv: Arc::clone(&argv),
        }),
        Box::new(StdForegroundRunner),
        real_tmux(),
        rig.guard.socket().to_string(),
        agent_env,
        Duration::from_secs(2),
    ));
    argv
}

fn agent_env_of(rig: &Rig) -> Vec<(OsString, OsString)> {
    vec![
        (OsString::from("PATH"), agent_path(&rig.agents)),
        (OsString::from("HOME"), rig.env.home_value()),
        (OsString::from("LANG"), OsString::from(LOCALE)),
        (
            OsString::from(SENTINEL_NAME),
            OsString::from(SENTINEL_VALUE),
        ),
    ]
}

fn agent_gets_the_sentinel_and_no_argv_or_file_holds_it(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    let out = rig.out_file("env.txt");
    rig.agents.fake_agent_env(&out);
    let env = agent_env_of(&rig);
    let argv = record_host_argv(&mut rig, env);

    rig.create_default();

    wait_until("the fake agent wrote its environment", || {
        read_text(&out).ends_with('\n')
    });
    assert!(
        read_text(&out)
            .lines()
            .any(|line| line == format!("{SENTINEL_NAME}={SENTINEL_VALUE}")),
        "{}",
        read_text(&out)
    );
    let argv = argv.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert!(!argv.is_empty());
    for arg in &argv {
        assert!(
            !contains_bytes(arg.as_encoded_bytes(), SENTINEL_VALUE.as_bytes()),
            "{arg:?}"
        );
    }
    // The name may appear in argv (the `update-environment` list); the value never does.
    assert!(
        argv.iter()
            .any(|arg| contains_bytes(arg.as_encoded_bytes(), SENTINEL_NAME.as_bytes()))
    );
    for file in files_under(&state_dir(&rig.env)) {
        let bytes = fs::read(&file).unwrap();
        assert!(
            !contains_bytes(&bytes, SENTINEL_VALUE.as_bytes()),
            "{file:?}"
        );
    }
}

fn stale_global_is_not_inherited(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    let out = rig.out_file("env.txt");
    rig.agents.fake_agent_env(&out);
    // A server that an earlier client started, holding a global that this manager never sets.
    rig.guard
        .tmux(&["new-session", "-d", "-s", "keeper", "sleep", "300"]);
    rig.guard
        .tmux(&["set-environment", "-g", "OLDVAR", "stale"]);

    rig.create_default();
    wait_until("the fake agent wrote its environment", || {
        read_text(&out).ends_with('\n')
    });
    let text = read_text(&out);
    assert!(
        text.lines()
            .any(|line| line == format!("{SENTINEL_NAME}={SENTINEL_VALUE}")),
        "{text}"
    );
    assert!(!text.contains("OLDVAR"), "{text}");
    // The keeper is not a session of this manager: it is neither listed nor touched.
    assert_eq!(rig.launched.app.sessions.sessions.len(), 1);
    assert_eq!(rig.host_sessions(), ["keeper", "oxherd-1"]);
}

fn session_1_and_session_10_are_independent(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.create_default();
    rig.launched.app.sessions.next_id = 10;
    rig.create_default();
    assert_eq!(
        rig.launched.app.mode,
        Mode::Browse,
        "{:?}",
        rig.launched.app.mode
    );
    assert_eq!(rig.launched.app.sessions.sessions[1].id, SessionId(10));
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-10"]);

    // Addressing one never reaches the other.
    rig.launched
        .services
        .host
        .remove(&Handle::of(SessionId(1)))
        .unwrap();

    let liveness = rig.launched.services.host.liveness();
    assert_eq!(
        liveness.state_of(&Handle::of(SessionId(1))),
        AgentState::Ended
    );
    assert!(matches!(
        liveness.state_of(&Handle::of(SessionId(10))),
        AgentState::Alive(_)
    ));
    assert_eq!(rig.host_sessions(), ["oxherd-10"]);
}

fn a_present_handle_is_skipped_and_left_running(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.guard
        .tmux(&["new-session", "-d", "-s", "oxherd-1", "sleep", "300"]);
    let before = rig.guard.pane_pids();

    rig.create_default();

    assert_eq!(rig.launched.app.sessions.sessions[0].id, SessionId(2));
    assert_eq!(rig.state()["sessions"][0]["handle"], "oxherd-2");
    assert_eq!(rig.state()["next_session_id"], 3);
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-2"]);
    let after = rig.guard.pane_pids();
    assert!(
        before.iter().all(|pid| after.contains(pid)),
        "{before:?} {after:?}"
    );
}

fn private_host_has_only_the_three_host_bindings(tool: ToolCase) {
    let mut rig = Rig::with_home_file(
        tool,
        Some((
            ".tmux.conf",
            "unbind-key -a\nbind-key -n C-a display-message hi\nset-option -g prefix C-b\n",
        )),
    );
    rig.agents.fake_agent_sleep();

    rig.create_default();

    let keys = rig.guard.tmux(&["list-keys"]);
    // Whitespace is normalized: tmux 3.8 pads the columns of `list-keys` where 3.4 does not.
    let mut bindings: Vec<String> = keys
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    // The order of `list-keys` differs between tmux versions, so the bindings compare as a sorted
    // set.
    bindings.sort();
    // Detach leaves; Next session and Previous session do nothing until a per-session table takes
    // over, and none of the three reaches the agent.
    assert_eq!(
        bindings,
        [
            "bind-key -T root C-] detach-client",
            "bind-key -T root M-, refresh-client -S",
            "bind-key -T root M-. refresh-client -S",
        ],
        "{keys}"
    );
    assert_eq!(
        rig.guard.tmux(&["show-options", "-gv", "prefix"]).trim(),
        "None"
    );
}

fn an_agent_that_exits_at_once_ends_in_the_host_listing(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_exit();

    rig.create_default();

    // The session was created: the record exists even though the agent is already gone.
    assert_eq!(rig.launched.app.sessions.sessions.len(), 1);
    let handle = Handle::of(SessionId(1));
    wait_until("the host no longer lists a running agent", || {
        rig.launched.services.host.liveness().state_of(&handle) == AgentState::Ended
    });
}

fn an_agent_that_exits_at_once_becomes_exited(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_exit();

    rig.create_default();

    let timer = rig.launched.services.timer.now();
    let started = std::time::Instant::now();
    loop {
        let now = timer + started.elapsed();
        serialized(|| rig.launched.app.tick(now, &mut rig.launched.services));
        if rig.launched.app.sessions.sessions[0].status == SessionStatus::Exited {
            break;
        }
        assert!(
            started.elapsed() <= Duration::from_secs(2),
            "still Working after 2 s"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(rig.state()["sessions"][0]["status"], "exited");
}

/// Calls `App::tick` on the real timer until the first session is Exited; panics after `within`.
fn tick_until_exited(rig: &mut Rig, within: Duration) -> Duration {
    let started = std::time::Instant::now();
    let origin = rig.launched.services.timer.now();
    loop {
        let now = origin + started.elapsed();
        serialized(|| rig.launched.app.tick(now, &mut rig.launched.services));
        if rig
            .launched
            .app
            .sessions
            .sessions
            .iter()
            .all(|session| session.status == SessionStatus::Exited)
        {
            return started.elapsed();
        }
        assert!(
            started.elapsed() <= within,
            "still Working after {within:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ended_agent_shows_exited_within_two_seconds(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.create_default();
    // The first tick only schedules the first poll.
    let origin = rig.launched.services.timer.now();
    serialized(|| rig.launched.app.tick(origin, &mut rig.launched.services));
    wait_until("the agent runs", || !rig.guard.pane_pids().is_empty());

    // The agent ends by hand: its host entry goes with it.
    rig.guard.tmux(&["kill-session", "-t", "=oxherd-1"]);
    tick_until_exited(&mut rig, Duration::from_secs(2));

    let rows = rig.screen(110, 6);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!(">     ○ Exited  session-1  {}  project dir", tool.display),
        "{rows:?}"
    );
    assert!(
        rows[0].contains("Working 0  Waiting 0  Idle 0  Exited 1"),
        "{rows:?}"
    );
    assert!(rig.session_notices().is_empty());
    assert_eq!(rig.state()["sessions"][0]["status"], "exited");
}

fn relaunch_shows_live_and_exited(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.create_default();
    rig.create_default();
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-2"]);

    // Quit; one agent ends while no manager runs; start again on the same state and host.
    rig.guard.tmux(&["kill-session", "-t", "=oxherd-2"]);
    let mut rig = rig.relaunch();

    let statuses: Vec<_> = rig
        .launched
        .app
        .sessions
        .sessions
        .iter()
        .map(|session| (session.id, session.status))
        .collect();
    assert_eq!(
        statuses,
        [
            (SessionId(1), SessionStatus::Starting),
            (SessionId(2), SessionStatus::Exited)
        ]
    );
    let rows = rig.screen(110, 6);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!("      ◌ Starting  session-1  {}  project dir", tool.display),
        "{rows:?}"
    );
    assert_eq!(
        without_time(rows[2].trim_end()),
        format!("      ○ Exited  session-2  {}  project dir", tool.display),
        "{rows:?}"
    );
    let state = rig.state();
    assert_eq!(state["sessions"][0]["status"], "starting");
    assert_eq!(state["sessions"][1]["status"], "exited");

    // The live row can be attached; the ended one opens its final output view instead (the host
    // entry was killed here, so there is nothing to show).
    rig.press_char('j');
    rig.press_code(KeyCode::Enter);
    assert_eq!(rig.launched.app.effect, Some(Effect::Attach(SessionId(1))));
    rig.launched.app.effect = None;
    rig.press_char('j');
    rig.press_code(KeyCode::Enter);
    assert_eq!(rig.launched.app.effect, None);
    assert!(matches!(rig.launched.app.mode, Mode::FinalOutput(_)));
    assert!(rig.session_notices().is_empty());
}

fn unrecorded_running_agent_is_not_listed_or_touched(tool: ToolCase) {
    let mut rig = Rig::seeded(tool, &[(1, 1, "session-1", "working")], |guard| {
        guard.tmux(&["new-session", "-d", "-s", "oxherd-1", "sleep", "300"]);
        guard.tmux(&["new-session", "-d", "-s", "oxherd-7", "sleep", "300"]);
    });
    let before = read_state(&rig.env);

    // Nothing changed: the launch wrote nothing, and only the record is listed.
    assert_eq!(read_state(&rig.env), before);
    assert_eq!(rig.launched.app.sessions.sessions.len(), 1);
    // Eight rows: the no-tool notice wraps to two rows at this width, and the list still needs
    // room for the project, its session, the Unassigned header and the unrecorded agent.
    let rows = rig.screen(110, 8);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!("      ● Working  session-1  {}  project dir", tool.display),
        "{rows:?}"
    );
    // The unrecorded agent shows only under Unassigned, never as a session of the project.
    let unassigned = rows.iter().position(|row| row.contains("Unassigned"));
    let foreign = rows.iter().position(|row| row.contains("oxherd-7"));
    assert!(foreign.is_some(), "{rows:?}");
    assert!(unassigned < foreign, "{rows:?}");

    // A poll sees both agents and still touches nothing.
    let origin = rig.launched.services.timer.now();
    serialized(|| rig.launched.app.tick(origin, &mut rig.launched.services));
    serialized(|| {
        rig.launched
            .app
            .tick(origin + Duration::from_secs(2), &mut rig.launched.services)
    });
    assert_eq!(read_state(&rig.env), before);
    assert_eq!(rig.launched.app.sessions.sessions.len(), 1);
    assert!(rig.session_notices().is_empty());
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-7"]);
}

/// Calls `App::tick` on the launch's own timer until the first session is Exited and nothing is
/// stopping any more; panics after `within`. Returns how long that took and whether the stop was
/// seen in its forced phase on the way.
fn tick_until_stopped(rig: &mut Rig, within: Duration) -> (Duration, bool) {
    let started = std::time::Instant::now();
    let mut forced = false;
    loop {
        let now = rig.launched.services.timer.now();
        serialized(|| rig.launched.app.tick(now, &mut rig.launched.services));
        forced |= rig
            .launched
            .app
            .stopping
            .values()
            .any(|stopping| stopping.phase == StopPhase::Forced);
        if rig.launched.app.stopping.is_empty()
            && rig.launched.app.sessions.sessions[0].status == SessionStatus::Exited
        {
            return (started.elapsed(), forced);
        }
        assert!(
            started.elapsed() <= within,
            "still stopping after {within:?}: {:?}",
            rig.launched.app.stopping
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `S` then `y` on the selected row, with process spawns serialized against script writes.
fn stop_selected(rig: &mut Rig) {
    rig.press_char('S');
    assert!(
        matches!(rig.launched.app.mode, Mode::ConfirmStop(_)),
        "{:?}",
        rig.launched.app.mode
    );
    serialized(|| rig.press_char('y'));
}

fn stop_ends_a_cooperating_agent(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    let before = snapshot_dir(&rig.project);
    rig.create_default();
    wait_until("the agent runs", || !rig.guard.pane_pids().is_empty());
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(1)))
    );

    stop_selected(&mut rig);
    assert!(rig.launched.app.stopping.contains_key(&SessionId(1)));
    let rows = rig.screen(110, 6);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!(
            ">     ◌ Starting  session-1  {}  project dir  stopping…",
            tool.display
        ),
        "{rows:?}"
    );

    // The hang-up ends the agent long before the 5 s grace: no kill is ever sent.
    let (_, forced) = tick_until_stopped(&mut rig, Duration::from_secs(4));
    assert!(!forced);
    let rows = rig.screen(110, 6);
    assert_eq!(
        without_time(rows[1].trim_end()),
        format!(">     ○ Exited  session-1  {}  project dir", tool.display),
        "{rows:?}"
    );
    assert!(rig.session_notices().is_empty());
    assert_eq!(rig.state()["sessions"][0]["status"], "exited");
    // The host holds the ended pane, so its output can be read, until the session is deleted.
    assert_eq!(rig.host_panes(), ["oxherd-1 1"]);
    assert_eq!(snapshot_dir(&rig.project), before);
}

fn stop_escalates_for_an_agent_ignoring_hangup(tool: ToolCase) {
    let grace = Duration::from_millis(500);
    let mut rig = Rig::timed(
        tool,
        SessionTiming {
            poll: Duration::from_millis(50),
            grace,
            kill_wait: Duration::from_secs(5),
            ..SessionTiming::default()
        },
    );
    let ready = rig.out_file("ignoring-hangup");
    rig.agents.fake_agent_ignore_hup_ready(&ready);
    let before = snapshot_dir(&rig.project);
    rig.create_default();
    wait_until("the agent ignores hang-up", || ready.exists());

    stop_selected(&mut rig);
    let (elapsed, forced) = tick_until_stopped(&mut rig, Duration::from_secs(8));

    // The hang-up changed nothing; the kill came after the grace period and ended the agent.
    assert!(forced);
    assert!(elapsed >= grace - Duration::from_millis(100), "{elapsed:?}");
    assert_eq!(
        rig.launched.app.sessions.sessions[0].status,
        SessionStatus::Exited
    );
    assert!(rig.session_notices().is_empty());
    assert_eq!(rig.state()["sessions"][0]["status"], "exited");
    wait_until("the host holds the ended pane", || {
        rig.host_panes() == ["oxherd-1 1"]
    });
    assert_eq!(snapshot_dir(&rig.project), before);
}

fn stop_leaves_other_sessions_running(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    rig.create_default();
    rig.create_default();
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-2"]);

    rig.launched.app.selected = Some(Selected::Session(SessionId(1)));
    stop_selected(&mut rig);
    tick_until_stopped(&mut rig, Duration::from_secs(4));

    // The stopped agent's pane is held, ended; the other one still runs.
    assert_eq!(rig.host_panes(), ["oxherd-1 1", "oxherd-2 0"]);
    let statuses: Vec<_> = rig
        .launched
        .app
        .sessions
        .sessions
        .iter()
        .map(|session| session.status)
        .collect();
    assert_eq!(statuses, [SessionStatus::Exited, SessionStatus::Starting]);
}

/// Calls `App::tick` on the launch's own timer until `done` holds; panics after `within`.
fn tick_until(rig: &mut Rig, within: Duration, done: impl Fn(&Rig) -> bool) {
    let started = std::time::Instant::now();
    loop {
        let now = rig.launched.services.timer.now();
        serialized(|| rig.launched.app.tick(now, &mut rig.launched.services));
        if done(rig) {
            return;
        }
        assert!(
            started.elapsed() <= within,
            "not done after {within:?}: {:?}",
            rig.launched.app.stopping
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `X` then `y` on the selected row, with process spawns serialized against script writes.
fn delete_selected(rig: &mut Rig) {
    rig.press_char('X');
    assert!(
        matches!(rig.launched.app.mode, Mode::ConfirmDelete(_)),
        "{:?}",
        rig.launched.app.mode
    );
    serialized(|| rig.press_char('y'));
}

fn recorded_ids(rig: &Rig) -> Vec<u64> {
    rig.state()["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| session["id"].as_u64().unwrap())
        .collect()
}

fn delete_running_and_exited(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_sleep();
    let before = snapshot_dir(&rig.project);
    rig.create_default();
    rig.create_default();
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-2"]);
    wait_until("both agents run", || rig.guard.pane_pids().len() == 2);

    // A running session: the agent is ended first, then the record goes.
    rig.launched.app.selected = Some(Selected::Session(SessionId(1)));
    delete_selected(&mut rig);
    assert!(rig.launched.app.stopping.contains_key(&SessionId(1)));
    tick_until(&mut rig, Duration::from_secs(4), |rig| {
        rig.launched.app.sessions.get(SessionId(1)).is_none()
            && rig.launched.app.stopping.is_empty()
    });
    assert_eq!(rig.host_sessions(), ["oxherd-2"]);
    assert_eq!(recorded_ids(&rig), [2]);
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(2)))
    );
    assert!(rig.session_notices().is_empty());

    // An Exited session: its agent ended by Stop, then Delete removes the record only.
    stop_selected(&mut rig);
    tick_until_stopped(&mut rig, Duration::from_secs(4));
    assert_eq!(
        rig.launched.app.sessions.sessions[0].status,
        SessionStatus::Exited
    );
    delete_selected(&mut rig);
    assert!(rig.launched.app.sessions.sessions.is_empty());
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Project(oxherd::projects::ProjectId(1)))
    );
    assert!(recorded_ids(&rig).is_empty());
    assert_eq!(rig.guard.pane_count(), 0);
    assert!(rig.session_notices().is_empty());

    // Nothing in the project directory was touched, and the record is gone after a restart.
    assert_eq!(snapshot_dir(&rig.project), before);
    let mut rig = rig.relaunch();
    assert!(rig.launched.app.sessions.sessions.is_empty());
    assert_eq!(rig.state()["next_session_id"], 3);

    // Counters never reuse a deleted id.
    rig.create_default();
    assert_eq!(recorded_ids(&rig), [3]);
    assert_eq!(rig.host_sessions(), ["oxherd-3"]);
}

/// FR-035: when the guard drops, the socket is gone and so is every process group it recorded,
/// including the one of an agent that ignores hang-up. Checked here after the rig is gone, on this
/// test's own pids only.
fn dropping_the_host_guard_leaves_no_socket_and_no_process_group(tool: ToolCase) {
    let mut rig = Rig::new(tool);
    rig.agents.fake_agent_ignore_hup();
    rig.create_default();
    rig.create_default();
    let pids = rig.guard.pane_pids();
    let socket = rig.guard.socket_path();
    assert_eq!(pids.len(), 2, "{pids:?}");
    assert!(socket.exists());

    drop(rig);

    assert!(!socket.exists(), "{socket:?}");
    wait_for_groups_gone(&pids);
}

/// US1-6: a Claude Code session and an Antigravity session of one project run side by side, and
/// stopping one leaves the other as it was.
#[test]
fn a_claude_code_and_an_antigravity_session_in_one_project_are_independent() {
    let mut rig = Rig::new(common::CLAUDE_CODE);
    rig.agents.fake_agent_sleep();
    rig.agents.fake_agent_sleep_as(common::ANTIGRAVITY);
    rig.create_default();
    rig.tool = common::ANTIGRAVITY;
    rig.create_default();
    assert_eq!(rig.host_sessions(), ["oxherd-1", "oxherd-2"]);

    let rows = rig.screen(110, 8);
    assert_eq!(
        without_time(rows[1].trim_end()),
        "      ◌ Starting  session-1  Claude Code  project dir",
        "{rows:?}"
    );
    assert_eq!(
        without_time(rows[2].trim_end()),
        ">     ◌ Starting  session-2  Antigravity  project dir",
        "{rows:?}"
    );
    let state = rig.state();
    assert_eq!(state["sessions"][0]["tool"], "claude");
    assert_eq!(state["sessions"][1]["tool"], "antigravity");

    // Stop the Antigravity session: the Claude Code one keeps running, and the reverse.
    stop_selected(&mut rig);
    tick_until(&mut rig, Duration::from_secs(4), |rig| {
        rig.launched.app.sessions.sessions[1].status == SessionStatus::Exited
    });
    assert_eq!(rig.host_panes(), ["oxherd-1 0", "oxherd-2 1"]);
    assert_eq!(
        rig.launched.app.sessions.sessions[0].status,
        SessionStatus::Starting
    );
}

/// FR-006: the limit counts the live sessions of both tools together.
#[test]
fn the_session_limit_counts_both_tools_together() {
    let mut rig = Rig::new(common::CLAUDE_CODE);
    rig.agents.fake_agent_sleep();
    rig.agents.fake_agent_sleep_as(common::ANTIGRAVITY);
    for count in 0..10 {
        rig.tool = if count % 2 == 0 {
            common::CLAUDE_CODE
        } else {
            common::ANTIGRAVITY
        };
        rig.create_default();
    }
    assert_eq!(rig.launched.app.sessions.sessions.len(), 10);

    rig.press_char('n');

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    let limit = rig
        .session_notices()
        .iter()
        .flat_map(|notice| notice.lines.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        limit.starts_with("Cannot create a session: 10 of 10 sessions are not Exited (limit 10)."),
        "{limit}"
    );
    assert_eq!(rig.launched.app.sessions.sessions.len(), 10);
}

for_both_tools!(
    form_opens_with_tool_proposed_name_and_disabled_switch,
    confirm_starts_the_agent_in_the_project_dir_and_selects_the_row,
    fix_login_collides_with_Fix_Login,
    agent_gets_the_sentinel_and_no_argv_or_file_holds_it,
    stale_global_is_not_inherited,
    session_1_and_session_10_are_independent,
    a_present_handle_is_skipped_and_left_running,
    private_host_has_only_the_three_host_bindings,
    an_agent_that_exits_at_once_ends_in_the_host_listing,
    an_agent_that_exits_at_once_becomes_exited,
    ended_agent_shows_exited_within_two_seconds,
    relaunch_shows_live_and_exited,
    unrecorded_running_agent_is_not_listed_or_touched,
    stop_ends_a_cooperating_agent,
    stop_escalates_for_an_agent_ignoring_hangup,
    stop_leaves_other_sessions_running,
    delete_running_and_exited,
    dropping_the_host_guard_leaves_no_socket_and_no_process_group,
);

/// FR-001, FR-002: the form offers exactly the tools that are on `PATH` when `n` is pressed.
#[test]
fn form_offers_installed_tools_for_each_combination() {
    let cases: [(bool, bool, &[&str]); 4] = [
        (false, false, &[]),
        (true, false, &["Claude Code"]),
        (false, true, &["Antigravity"]),
        (true, true, &["Claude Code", "Antigravity"]),
    ];
    for (claude, antigravity, expected) in cases {
        let mut rig = Rig::new(common::CLAUDE_CODE);
        // A directory of its own: the machine running the test may have a real `claude` on `PATH`.
        let installed = FakeAgentDir::new();
        if claude {
            installed.fake_agent_sleep_as(common::CLAUDE_CODE);
        }
        if antigravity {
            installed.fake_agent_sleep_as(common::ANTIGRAVITY);
        }
        rig.launched.services.tools = ToolLookup::for_sessions(Some(installed.path_value()));
        rig.press_char('n');
        let offered: Vec<&str> = match &rig.launched.app.mode {
            Mode::NewSession(form) => form.tools.iter().map(|tool| tool.display_name).collect(),
            _ => Vec::new(),
        };
        assert_eq!(
            offered, expected,
            "claude {claude}, antigravity {antigravity}"
        );
        if expected.is_empty() {
            assert!(
                rig.launched
                    .app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter())
                    .any(
                        |line| line.starts_with("Cannot create a session: no supported agent tool")
                    ),
                "{:?}",
                rig.launched.app.notices
            );
        }
        if expected.len() == 2 {
            // FR-011, FR-012: a saved default tool is preselected, and the form edits no setting.
            rig.press_code(KeyCode::Esc);
            rig.launched.app.settings.default_tool = Some(ToolId::Antigravity);
            rig.launched.app.settings.default_isolation = false;
            let saved = rig.launched.app.settings;
            rig.press_char('n');
            let Mode::NewSession(form) = &rig.launched.app.mode else {
                panic!("the form is not open: {:?}", rig.launched.app.mode);
            };
            assert_eq!(
                form.chosen_tool().map(|tool| tool.id),
                Some(ToolId::Antigravity)
            );
            assert!(!form.isolated);
            assert_eq!(rig.launched.app.settings, saved);
        }
    }
}

/// Every key a user can bind as Detach (contracts/key-identity.md §4), applied as the chain of an
/// attach to one throwaway host: the host ends with exactly one root binding, `detach-client`, on
/// that key. A class that fails here is removed from the set (research KB-11); the set never grows.
#[test]
fn every_detach_key_binds_on_a_private_host() {
    use oxherd::session_host::config::{escape_arg, host_config, tmux_key_name};
    use oxherd::ui::keys::{HostKeys, Key};
    use oxherd::ui::theme::Theme;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    let mut keys = Vec::new();
    let codes = (0x20u8..0x7f)
        .map(|byte| KeyCode::Char(char::from(byte)))
        .chain((1..=12).map(KeyCode::F));
    for code in codes {
        for bits in 0..8u8 {
            let mut modifiers = KeyModifiers::NONE;
            for (bit, flag) in [
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
                KeyModifiers::SHIFT,
            ]
            .into_iter()
            .enumerate()
            {
                if bits & (1 << bit) != 0 {
                    modifiers |= flag;
                }
            }
            let key = Key { code, modifiers };
            if key.is_host_capable() {
                keys.push(key);
            }
        }
    }
    assert!(keys.len() > 200, "{}", keys.len());

    let guard = HostGuard::new();
    // The first chain also creates the host's only session, as `create` does.
    let mut first = true;
    for key in keys {
        let text = key.describe();
        println!("{text}");
        let name = tmux_key_name(key).unwrap_or_else(|| panic!("{text} has no tmux name"));
        // The three host keys differ (the validation of the bindings): the switch keys step aside
        // for the key under test.
        let free = |candidates: [&str; 3], taken: &[Key]| {
            candidates
                .into_iter()
                .map(|text| Key::parse(text).unwrap())
                .find(|candidate| !taken.contains(candidate))
                .unwrap()
        };
        let next = free(["Alt+.", "Alt+>", "F12"], &[key]);
        let keys = HostKeys {
            detach: key,
            next,
            previous: free(["Alt+,", "Alt+<", "F11"], &[key, next]),
        };
        let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
        let mut args = vec!["-f", "/dev/null"];
        args.extend(chain.iter().map(String::as_str));
        if first {
            args.extend([";", "new-session", "-d", "-s", "probe", "sleep 300"]);
            first = false;
        }
        guard.tmux(&args);

        // Three bindings, and exactly one of them leaves: the one on the key under test.
        let bindings = guard.tmux(&["list-keys", "-T", "root"]);
        assert_eq!(bindings.lines().count(), 3, "{text}: {bindings}");
        let detaching: Vec<&str> = bindings
            .lines()
            .filter(|line| line.trim_end().ends_with(" detach-client"))
            .collect();
        assert_eq!(detaching.len(), 1, "{text}: {bindings}");
        // Asked for by name, tmux answers with that single binding: it is on this key (and fails
        // when that key has none).
        let asked = guard.tmux(&["list-keys", "-T", "root", &escape_arg(&name)]);
        // Whitespace is normalized: tmux pads the columns of `list-keys`.
        let squeeze = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(squeeze(&asked), squeeze(detaching[0]), "{text}");
    }
}

/// A theme change reaches the bar of a running session in one global option, and a push with no
/// server running is not an error.
#[test]
fn the_status_style_push_restyles_a_running_host() {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::config::{host_config, status_style};
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::theme::Theme;

    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    // No server yet: nothing to restyle.
    gateway.set_status_style(Theme::Light).unwrap();

    let chain = host_config(
        KeyBindings::default().host_keys(),
        Theme::Dark,
        ColorDepth::Mono,
        HostMouse::Off,
    );
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    args.extend([";", "new-session", "-d", "-s", "probe", "sleep 300"]);
    guard.tmux(&args);
    let style = |guard: &HostGuard| {
        guard
            .tmux(&["show-options", "-gv", "status-style"])
            .trim_end()
            .to_string()
    };
    assert_eq!(style(&guard), status_style(Theme::Dark, ColorDepth::Mono));

    gateway.set_status_style(Theme::Light).unwrap();
    assert_eq!(style(&guard), status_style(Theme::Light, ColorDepth::Mono));
}

/// `set_bars` writes `@oxherd_bar` of each session it names, and the host draws it through
/// `status-left`: the hints, then one entry per session with the attached one bracketed at Mono
/// (feature 026, contracts/host-chain.md §5).
#[test]
fn set_bars_writes_the_bar_option_that_status_left_draws() {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::bar::{BarEntry, SessionBar, render};
    use oxherd::session_host::config::host_config;
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::theme::Theme;

    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    // No server yet: nothing to write, and no error.
    let keys = KeyBindings::default().host_keys();
    let entry = |text: &str, status, attached| BarEntry {
        text: text.to_string(),
        status,
        attached,
        token: None,
        target: None,
    };
    let bar_for = |name: &str, attached_second: bool| SessionBar {
        handle: Handle::listed(name),
        keys,
        left: None,
        entries: vec![
            entry("● alpha Working", SessionStatus::Working, !attached_second),
            entry("◆ beta Waiting", SessionStatus::Waiting, attached_second),
        ],
        right: None,
        next: None,
        previous: None,
        clickable: false,
    };
    gateway
        .set_bars(&[bar_for("one", false)], Theme::Dark)
        .unwrap();

    let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    args.extend([";", "new-session", "-d", "-s", "one", "sleep 300"]);
    args.extend([";", "new-session", "-d", "-s", "two", "sleep 300"]);
    guard.tmux(&args);

    gateway
        .set_bars(&[bar_for("one", false), bar_for("two", true)], Theme::Dark)
        .unwrap();

    let option = |session: &str| {
        guard
            .tmux(&[
                "show-options",
                "-t",
                &format!("={session}:"),
                "-v",
                "@oxherd_bar",
            ])
            .trim_end()
            .to_string()
    };
    assert_eq!(
        option("one"),
        render(&bar_for("one", false), Theme::Dark, ColorDepth::Mono)
    );
    assert_eq!(
        option("two"),
        render(&bar_for("two", true), Theme::Dark, ColorDepth::Mono)
    );
    let drawn = |session: &str| {
        guard
            .tmux(&[
                "display-message",
                "-p",
                "-t",
                &format!("={session}:"),
                "#{E:status-left}",
            ])
            .trim_end()
            .to_string()
    };
    assert_eq!(
        drawn("one"),
        "Ctrl+] Detach  Alt+, Prev  Alt+. Next  [● alpha Working]  ◆ beta Waiting"
    );
    assert_eq!(
        drawn("two"),
        "Ctrl+] Detach  Alt+, Prev  Alt+. Next  ● alpha Working  [◆ beta Waiting]"
    );

    // A session the host does not hold is a failure of the call, not of the manager.
    assert!(
        gateway
            .set_bars(&[bar_for("missing", false)], Theme::Dark)
            .is_err()
    );
}

/// A name that looks like a tmux format or style is drawn in the status row as typed: `#{x}`,
/// `#[bold]`, a lone `#`, and a trailing `;` that tmux would take for the end of a command
/// (feature 026, FR-009, SC-006). A real client attached to the host draws the row; a second
/// tmux server holds that client in a pane, so the row can be captured.
#[test]
fn names_that_look_like_code_are_drawn_in_the_status_row_as_typed() {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::bar::{BarEntry, SessionBar};
    use oxherd::session_host::config::host_config;
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::theme::Theme;

    let env = TempEnv::new();
    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    let keys = KeyBindings::default().host_keys();
    let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    args.extend([";", "new-session", "-d", "-s", "one", "sleep 300"]);
    guard.tmux(&args);

    // The texts hold no glyph: the capture would print a glyph as `_` without a UTF-8 locale.
    let entry = |text: &str, status, attached| BarEntry {
        text: text.to_string(),
        status,
        attached,
        token: None,
        target: None,
    };
    let bar = SessionBar {
        handle: Handle::listed("one"),
        keys,
        left: None,
        entries: vec![
            entry("a #{x} #[bold] b Working", SessionStatus::Working, true),
            entry("# Idle", SessionStatus::Idle, false),
            entry("#{session_name} Idle", SessionStatus::Idle, false),
            // The last entry ends in `;`: the project of a name that is shared.
            entry("z Exited - proj;", SessionStatus::Exited, false),
        ],
        right: None,
        next: None,
        previous: None,
        clickable: false,
    };
    gateway.set_bars(&[bar], Theme::Dark).unwrap();

    let outer = TmuxTestServer::new(&env);
    let attach = format!(
        "env -u TMUX {} -S {} attach -t =one",
        real_tmux().display(),
        guard.socket_path().display()
    );
    outer.new_session("outer", 160, 10, Some(&attach));
    let row = || {
        outer
            .capture_pane("=outer:")
            .lines()
            .find(|line| line.contains("Detach"))
            .map(|line| line.trim_end().to_string())
    };
    wait_until("the status row of the attached client", || row().is_some());
    assert_eq!(
        row().unwrap(),
        "Ctrl+] Detach  Alt+, Prev  Alt+. Next  [a #{x} #[bold] b Working]  # Idle  \
         #{session_name} Idle  z Exited - proj;"
    );
}

/// `set_bars` also gives each session its own key table, in which Detach, Next session and
/// Previous session are bound; the switch keys go to the neighbour of the session, or do nothing
/// when it has none, and a key change clears the old binding (feature 026, contracts/host-chain.md
/// §2, FR-014, FR-017).
#[test]
fn each_session_table_switches_to_its_neighbours() {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::bar::{BarEntry, SessionBar};
    use oxherd::session_host::config::host_config;
    use oxherd::ui::keys::{HostKeys, Key, KeyBindings};
    use oxherd::ui::theme::Theme;

    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    let keys = KeyBindings::default().host_keys();
    let bar = |name: &str, keys: HostKeys, next: Option<&str>, previous: Option<&str>| SessionBar {
        handle: Handle::listed(name),
        keys,
        left: None,
        entries: vec![BarEntry {
            text: format!("● {name} Working"),
            status: SessionStatus::Working,
            attached: true,
            token: None,
            target: None,
        }],
        right: None,
        next: next.map(Handle::listed),
        previous: previous.map(Handle::listed),
        clickable: false,
    };

    let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    for name in ["one", "two", "three", "solo"] {
        args.extend([";", "new-session", "-d", "-s", name, "sleep 300"]);
    }
    guard.tmux(&args);

    gateway
        .set_bars(
            &[
                bar("one", keys, Some("two"), Some("three")),
                bar("two", keys, Some("three"), Some("one")),
                bar("three", keys, Some("one"), Some("two")),
                bar("solo", keys, None, None),
            ],
            Theme::Dark,
        )
        .unwrap();

    let table = |session: &str| -> Vec<String> {
        let name = format!("oxherd-{session}");
        let mut lines: Vec<String> = guard
            .tmux(&["list-keys", "-T", &name])
            .lines()
            // Whitespace is normalized: tmux pads the columns of `list-keys` in some versions.
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        lines.sort();
        lines
    };
    let key_table = |session: &str| {
        guard
            .tmux(&[
                "show-options",
                "-t",
                &format!("={session}:"),
                "-v",
                "key-table",
            ])
            .trim()
            .to_string()
    };
    assert_eq!(key_table("one"), "oxherd-one");
    assert_eq!(
        table("one"),
        [
            "bind-key -T oxherd-one C-] detach-client",
            "bind-key -T oxherd-one M-, switch-client -t =three",
            "bind-key -T oxherd-one M-. switch-client -t =two",
        ]
    );
    assert_eq!(
        table("three"),
        [
            "bind-key -T oxherd-three C-] detach-client",
            "bind-key -T oxherd-three M-, switch-client -t =two",
            "bind-key -T oxherd-three M-. switch-client -t =one",
        ]
    );
    // No other session: both keys are the no-op, and still not sent to the agent.
    assert_eq!(
        table("solo"),
        [
            "bind-key -T oxherd-solo C-] detach-client",
            "bind-key -T oxherd-solo M-, refresh-client -S",
            "bind-key -T oxherd-solo M-. refresh-client -S",
        ]
    );

    // Other keys: the host keeps no binding for them, so they reach the pane (FR-017).
    assert_eq!(table("two").len(), 3);

    // A key change clears the old keys of the table (FR-014).
    let moved = HostKeys {
        detach: Key::parse("F10").unwrap(),
        next: Key::parse("F12").unwrap(),
        previous: Key::parse("F11").unwrap(),
    };
    gateway
        .set_bars(
            &[bar("one", moved, Some("two"), Some("three"))],
            Theme::Dark,
        )
        .unwrap();
    assert_eq!(
        table("one"),
        [
            "bind-key -T oxherd-one F10 detach-client",
            "bind-key -T oxherd-one F11 switch-client -t =three",
            "bind-key -T oxherd-one F12 switch-client -t =two",
        ]
    );
}

/// A handle that looks like code reaches `has-session` through the quoted target of the click
/// binding as typed: quotes, `$`, backslashes, `#{…}` and a trailing `;` all stay literal
/// (feature 028, contracts/host-chain.md §3). Runs on any tmux version.
///
/// tmux stores a session name vis-encoded (`x$HOME` is held as `x\$HOME`, `back\slash` as
/// `back\\slash`), and the host lists the stored form, so the handles the manager sees are the
/// stored names, read back here.
#[test]
fn a_quoted_target_reaches_a_session_named_like_code() {
    use oxherd::session_host::config::{escape_arg, quote_word};

    let guard = HostGuard::new();
    let names = [
        "a'b#|], c\"d",
        "x$HOME",
        "back\\slash",
        "ends;",
        "n#{session_name}",
    ];
    for name in names {
        // `new-session -s` expands formats, so a literal `#` is written `##`.
        let arg = escape_arg(&name.replace('#', "##"));
        guard.tmux(&["new-session", "-d", "-s", &arg, "sleep", "300"]);
    }
    let held = guard.tmux(&["list-sessions", "-F", "#{session_name}"]);
    let handles: Vec<&str> = held.lines().collect();
    assert_eq!(handles.len(), names.len(), "{held}");
    // A name without a `#{…}` of its own was not expanded, so `#{session_name}` stayed text.
    assert!(handles.contains(&"n#{session_name}"), "{held}");

    for handle in handles {
        let target = quote_word(&format!("={handle}"));
        // `-F 1` takes the command branch; a failed `has-session` makes the whole call fail.
        guard.tmux(&["if-shell", "-F", "1", &format!("has-session -t {target}")]);
    }
}

/// The `MouseDown1Status` binding of the table `oxherd-<session>`: the text after the key name, as
/// `list-keys` prints it, or `None` when the table has no such key.
fn click_binding(guard: &HostGuard, session: &str) -> Option<String> {
    use oxherd::session_host::config::CLICK_KEY;

    let table = format!("oxherd-{session}");
    guard
        .tmux(&["list-keys", "-T", &table])
        .lines()
        .find_map(|line| {
            let (_, rest) = line.split_once(&format!("{CLICK_KEY} "))?;
            Some(rest.trim().to_string())
        })
}

/// Runs the click binding of `session` as a click on the range `token` would, with the switch
/// replaced by a probe that records its target: the value of the global option `@clicked` is the
/// target of the `switch-client` that the click would run (empty when none ran).
fn click_probe(guard: &HostGuard, session: &str, token: &str) -> String {
    let binding = click_binding(guard, session).expect("the click binding");
    let command = binding
        .replace("#{mouse_status_range}", token)
        .replace("switch-client -t", "set-option -g @clicked")
        // `list-keys` prints the separator of the bound commands as `\;`; a command string takes
        // a bare `;`.
        .replace(" \\; ", " ; ");
    guard.tmux(&["set-option", "-g", "@clicked", ""]);
    guard.tmux(&["if-shell", "-F", "1", &command]);
    guard
        .tmux(&["show-options", "-gv", "@clicked"])
        .trim_end()
        .to_string()
}

/// The bars of the sessions `one`, `two` and `three`, one per session. With `clickable`, each
/// carries a click for every other session, as an attach with Mouse on writes them; without, none
/// does, as an attach with Mouse off writes them.
fn three_bars(clickable: bool) -> Vec<oxherd::session_host::bar::SessionBar> {
    use oxherd::session_host::bar::{BarEntry, SessionBar};
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::session_bar::RegionToken;

    let keys = KeyBindings::default().host_keys();
    let bar = |attached: &str| SessionBar {
        handle: Handle::listed(attached),
        keys,
        left: None,
        entries: [("one", "s1"), ("two", "s2"), ("three", "s3")]
            .into_iter()
            .map(|(name, token)| BarEntry {
                text: format!("● {name} Working"),
                status: SessionStatus::Working,
                attached: name == attached,
                token: (clickable && name != attached).then(|| RegionToken::new(token).unwrap()),
                target: (clickable && name != attached).then(|| Handle::listed(name)),
            })
            .collect(),
        right: None,
        next: None,
        previous: None,
        clickable,
    };
    vec![bar("one"), bar("two"), bar("three")]
}

/// Three sessions on a private host whose bars carry a click for each of the others, written with
/// the library the way an attach with Mouse on writes them.
fn host_with_click_bars() -> (HostGuard, TmuxGateway) {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::config::host_config;
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::theme::Theme;

    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    let keys = KeyBindings::default().host_keys();
    let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::On);
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    for name in ["one", "two", "three"] {
        args.extend([";", "new-session", "-d", "-s", name, "sleep 300"]);
    }
    guard.tmux(&args);
    gateway.set_bars(&three_bars(true), Theme::Dark).unwrap();
    (guard, gateway)
}

/// An attach with Mouse on binds `MouseDown1Status` in the table of each session, and running the
/// bound commands for each token reaches the session that the token names, and only that one
/// (feature 028, contracts/host-chain.md §2, research R11). Runs on any tmux version, the binding
/// being plain text.
#[test]
fn the_click_binding_reaches_the_session_each_token_names() {
    let (guard, _gateway) = host_with_click_bars();
    let binding = click_binding(&guard, "one").expect("the click binding of `one`");
    assert!(binding.contains("mouse_status_range"), "{binding}");
    assert_eq!(click_probe(&guard, "one", "s2"), "=two");
    assert_eq!(click_probe(&guard, "one", "s3"), "=three");
    assert_eq!(click_probe(&guard, "three", "s1"), "=one");
    // The attached entry has no token, so its own table never switches to itself.
    assert_eq!(click_probe(&guard, "one", "s1"), "");
    assert_eq!(click_probe(&guard, "two", "s2"), "");
}

/// An attach with Mouse off after one with Mouse on leaves the host with `mouse off` and no click
/// binding in any table (feature 028, FR-007). The attach is replayed without its last word: the
/// chain, then the bars, written to the live server as `attach` writes them.
#[test]
fn an_attach_with_mouse_off_after_one_with_on_removes_the_binding() {
    use oxherd::session_host::bar::session_commands;
    use oxherd::session_host::config::{CLICK_KEY, host_config};
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::theme::Theme;

    let (guard, _gateway) = host_with_click_bars();
    assert_eq!(guard.tmux(&["show-options", "-gv", "mouse"]).trim(), "on");
    for session in ["one", "two", "three"] {
        assert!(click_binding(&guard, session).is_some(), "{session}");
    }

    let keys = KeyBindings::default().host_keys();
    let mut words: Vec<String> = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
    words.push(";".to_string());
    words.extend(
        session_commands(&three_bars(false), Theme::Dark, ColorDepth::Mono)
            .iter()
            .map(|word| word.to_str().unwrap().to_string()),
    );
    let args: Vec<&str> = words.iter().map(String::as_str).collect();
    guard.tmux(&args);

    assert_eq!(guard.tmux(&["show-options", "-gv", "mouse"]).trim(), "off");
    for session in ["one", "two", "three"] {
        assert!(click_binding(&guard, session).is_none(), "{session}");
    }
    assert!(!guard.tmux(&["list-keys"]).contains(CLICK_KEY));
}

/// Runs the click binding of `session` for `token` exactly as bound, with the switch left in place.
/// `guard.tmux` fails the test when the command fails, so a click that errors cannot pass.
fn run_bound_click(guard: &HostGuard, session: &str, token: &str) {
    let binding = click_binding(guard, session).expect("the click binding");
    let command = binding
        .replace("#{mouse_status_range}", token)
        .replace(" \\; ", " ; ");
    guard.tmux(&["if-shell", "-F", "1", &command]);
}

/// US3, acceptance scenario 6, FR-011: a click whose token is not in the bar, or whose session was
/// removed after the bar was written, runs no `switch-client` and no command of it fails. Runs on any tmux version, the binding being plain text.
#[test]
fn a_click_on_an_unmapped_or_stale_token_runs_no_switch_and_no_error() {
    let (guard, _gateway) = host_with_click_bars();
    // The probe records the target of the `switch-client` the binding would run.
    for token in ["zz", "", "s9", "m", "u0"] {
        assert_eq!(click_probe(&guard, "one", token), "", "token {token:?}");
    }

    // `two` goes away after the bars were written: its token is still bound in the tables of the
    // others, and the guard of its pair expands to 0.
    guard.tmux(&["kill-session", "-t", "=two"]);
    assert_eq!(click_probe(&guard, "one", "s2"), "");
    assert_eq!(click_probe(&guard, "three", "s2"), "");
    // A token of a session that is still there still switches.
    assert_eq!(click_probe(&guard, "one", "s3"), "=three");

    // The command as bound, with no probe: a failed command fails `guard.tmux`, so none of these
    // may error. The host has no client here, so the messages of a real client are read by the
    // end-to-end test of the bound command.
    for (session, token) in [
        ("one", "zz"),
        ("one", ""),
        ("one", "s9"),
        ("one", "s2"),
        ("three", "s2"),
        ("one", "s1"),
    ] {
        run_bound_click(&guard, session, token);
    }
    // The other sessions are untouched.
    let held = guard.tmux(&["list-sessions", "-F", "#{session_name}"]);
    assert_eq!(held.lines().collect::<Vec<_>>(), ["one", "three"]);
}

/// The `(table, key)` of every binding in `list-keys` whose key is a mouse key: a name with
/// `Mouse`, `Wheel`, `DoubleClick` or `TripleClick` in it, with any `C-`, `M-` or `S-` prefix.
fn mouse_bindings(listing: &str) -> Vec<(String, String)> {
    listing
        .lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let table = words.get(words.iter().position(|word| *word == "-T")? + 1)?;
            // The key follows the table; `-r` and other flags come before `-T`.
            let key = words.get(words.iter().position(|word| word == table)? + 1)?;
            let mouse = ["Mouse", "Wheel", "DoubleClick", "TripleClick"]
                .iter()
                .any(|part| key.contains(part));
            mouse.then(|| (table.to_string(), key.to_string()))
        })
        .collect()
}

/// US4, SC-004, FR-009: after an attach with Mouse on, the one mouse key bound anywhere is
/// `MouseDown1Status`, and only in the tables `oxherd-<session>`. The pane, the menus, the wheel
/// and the modified clicks stay unbound, and the root table holds the three host keys and nothing
/// else. Runs on any tmux version, the binding being plain text.
#[test]
fn the_only_mouse_key_bound_is_the_status_click_in_the_session_tables() {
    use oxherd::session_host::config::CLICK_KEY;

    let (guard, _gateway) = host_with_click_bars();
    let listing = guard.tmux(&["list-keys"]);
    let mut found = mouse_bindings(&listing);
    found.sort();
    let expected: Vec<(String, String)> = ["one", "three", "two"]
        .iter()
        .map(|session| (format!("oxherd-{session}"), CLICK_KEY.to_string()))
        .collect();
    assert_eq!(found, expected, "{listing}");

    for name in [
        "MouseDown1Pane",
        "MouseDrag1Pane",
        "MouseDrag1Border",
        "MouseDragEnd1Pane",
        "WheelUpPane",
        "WheelDownPane",
        "MouseDown2Pane",
        "MouseDown3Pane",
        "MouseDown3Status",
        "DoubleClick1Pane",
        "TripleClick1Pane",
        "C-MouseDown1Status",
        "M-MouseDown1Status",
    ] {
        assert!(!listing.contains(name), "{name} is bound: {listing}");
    }

    let root = guard.tmux(&["list-keys", "-T", "root"]);
    assert_eq!(root.lines().count(), 3, "{root}");
    assert!(mouse_bindings(&root).is_empty(), "{root}");
}

/// US4, SC-006, FR-011: sessions named like formats or styles, and an unmanaged session whose name
/// has the separators of a style, reach the bar as text with their own tokens, and the click
/// binding finds each of them. The guard `#{N/s:<name>}` of each pair expands to `1` while the
/// session exists and to `0` once it is gone, and the bound command with `has-session` in place
/// of `switch-client` succeeds both times. Runs on any tmux version.
#[test]
fn odd_session_names_stay_text_and_click_to_the_right_session() {
    use oxherd::session_host::SessionGateway;
    use oxherd::session_host::bar::{BarEntry, SessionBar};
    use oxherd::session_host::config::{escape_arg, format_literal, host_config};
    use oxherd::ui::keys::KeyBindings;
    use oxherd::ui::session_bar::RegionToken;
    use oxherd::ui::theme::Theme;

    let guard = HostGuard::new();
    let gateway = TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        Vec::new(),
        Duration::from_secs(2),
    );
    let keys = KeyBindings::default().host_keys();
    let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::On);
    let mut args = vec!["-f", "/dev/null"];
    args.extend(chain.iter().map(String::as_str));
    args.extend([";", "new-session", "-d", "-s", "one", "sleep 300"]);
    guard.tmux(&args);

    let names = ["a#b", "#{x}", "#[bg=red]", "x;", "host|a], b c"];
    for name in names {
        // `new-session -s` expands formats, so a literal `#` is written `##`. A `#[` style stays
        // as typed through the expansion, so it is passed as it is.
        let arg = if name.contains("#[") {
            escape_arg(name)
        } else {
            escape_arg(&name.replace('#', "##"))
        };
        guard.tmux(&["new-session", "-d", "-s", &arg, "sleep", "300"]);
    }
    let held = guard.tmux(&["list-sessions", "-F", "#{session_name}"]);
    let handles: Vec<&str> = held.lines().filter(|handle| *handle != "one").collect();
    assert_eq!(handles.len(), names.len(), "{held}");

    let mut entries = vec![BarEntry {
        text: "● one Working".to_string(),
        status: SessionStatus::Working,
        attached: true,
        token: None,
        target: None,
    }];
    for (at, handle) in handles.iter().enumerate() {
        entries.push(BarEntry {
            text: format!("◇ {handle} Idle"),
            status: SessionStatus::Idle,
            attached: false,
            token: RegionToken::new(&format!("s{}", at + 2)),
            target: Some(Handle::listed(handle)),
        });
    }
    let bar = SessionBar {
        handle: Handle::listed("one"),
        keys,
        left: None,
        entries,
        right: None,
        next: None,
        previous: None,
        clickable: true,
    };
    gateway.set_bars(&[bar], Theme::Dark).unwrap();

    // The bar holds one range per clickable entry and no range of any name's own.
    let value = guard.tmux(&["show-options", "-qv", "-t", "=one:", "@oxherd_bar"]);
    assert_eq!(value.matches("#[range").count(), handles.len(), "{value}");
    assert_eq!(
        value.matches("#[norange]").count(),
        handles.len(),
        "{value}"
    );
    // A `#` of a name is written `##`, so no name starts a format or a style.
    assert!(!value.replace("##", "").contains("#{x}"), "{value}");
    assert!(!value.replace("##", "").contains("#[bg=red]"), "{value}");

    let guard_of = |handle: &str| {
        let format = format!("#{{N/s:{}}}", format_literal(handle));
        guard
            .tmux(&["display-message", "-p", &format])
            .trim()
            .to_string()
    };
    let binding = click_binding(&guard, "one").expect("the click binding");
    for (at, handle) in handles.iter().enumerate() {
        let token = format!("s{}", at + 2);
        assert!(
            binding.contains(&format!(",{token}}}")),
            "{token}: {binding}"
        );
        assert_eq!(guard_of(handle), "1", "{handle}");
        // `has-session` in place of `switch-client` takes the bound, quoted target; the call
        // fails the test when the target does not name a session.
        let command = binding
            .replace("#{mouse_status_range}", &token)
            .replace("switch-client -t", "has-session -t")
            .replace(" \\; ", " ; ");
        guard.tmux(&["if-shell", "-F", "1", &command]);
        // With the click's own guard, the pair runs `has-session` for this token only.
        guard.tmux(&[
            "if-shell",
            "-F",
            &format!("#{{==:{token},{token}}}"),
            &command,
        ]);
    }

    // The sessions go away: each guard expands to 0, and a click on its token runs nothing.
    for handle in &handles {
        guard.tmux(&["kill-session", "-t", &escape_arg(&format!("={handle}"))]);
        assert_eq!(guard_of(handle), "0", "{handle}");
    }
    for at in 0..handles.len() {
        run_bound_click(&guard, "one", &format!("s{}", at + 2));
    }
}
