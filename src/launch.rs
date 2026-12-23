//! Ordered launch steps (FR-006).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Debug;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use crate::activity::{ActivityLog, FileLog};
use crate::adapters::{self, AgentTool, SUPPORTED_TOOLS, ToolLookup, ToolPresence};
use crate::clock::{Clock, SystemClock};
use crate::diagnostics;
use crate::error::LaunchError;
use crate::main_feed::MainFeed;
use crate::main_session::{LaunchPlan, MainSession, Presence, plan_launch};
use crate::platform::{self, Os};
use crate::process::{
    GroupSignals, PollTimer, ProcessRunner, StdForegroundRunner, StdPollTimer, StdProcessRunner,
    SystemSignals,
};
use crate::projects::ProjectList;
use crate::projects::availability::ProjectCheck;
use crate::projects::path::PathContext;
use crate::projects::probe::{DirProbe, StdDirProbe};
use crate::projects::reader::{DirReader, ThreadDirReader};
use crate::session_host::{
    self, AgentState, HostProbe, Liveness, PathProbe, SessionGateway, SessionHost,
    SessionHostStatus, TmuxGateway,
};
use crate::sessions::stop::SessionTiming;
use crate::sessions::unassigned::UnassignedList;
use crate::sessions::{SessionId, SessionList, SessionStatus, ToolId};
use crate::settings::Settings;
use crate::store::control::{ControlDir, ControlInbox};
use crate::store::{
    self, FileSink, InstanceGuard, SavedState, StateLocation, StateSink, StoredMain,
};
use crate::ui::terminal::TerminalBell;
use crate::ui::theme::{self, ColorFgBg};
use crate::ui::{App, HostWatch, MainOrigin, MainStart, Notice, Services};
use crate::workspace::GitWorkspaces;

/// Snapshot of the process environment, captured once in `main` and passed down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchEnv {
    /// `PATH`; unset means no executable is found.
    pub path: Option<OsString>,
    /// `HOME`; must be absolute and non-empty to resolve the `~/.oxherd` folder.
    pub home: Option<OsString>,
    /// `XDG_STATE_HOME`; Linux only, used when non-empty and absolute, and only to find the state
    /// of earlier versions (it does not move `~/.oxherd`).
    pub xdg_state_home: Option<OsString>,
    /// The directory the process started in; relative project paths resolve against it (P-19).
    pub launch_dir: Option<PathBuf>,
    /// The whole process environment, as it is at launch: what every agent receives (research
    /// S-05). Values only travel to tmux's client environment, never to argv or a file.
    pub agent_env: Vec<(OsString, OsString)>,
    /// The full path of the running program, written into the main session's instruction file so
    /// the agent can run `oxherd ctl` (feature 023, research MS-12). `None` when the system does not
    /// tell it.
    pub program: Option<PathBuf>,
}

impl LaunchEnv {
    /// Read `PATH`, `HOME`, `XDG_STATE_HOME`, the working directory, and the environment that
    /// agents inherit, and nothing else. Only `main` calls this (R-01).
    pub fn from_process() -> Self {
        Self {
            path: std::env::var_os("PATH"),
            home: std::env::var_os("HOME"),
            xdg_state_home: std::env::var_os("XDG_STATE_HOME"),
            launch_dir: std::env::current_dir().ok(),
            agent_env: std::env::vars_os().collect(),
            program: program_path(std::env::current_exe()),
        }
    }

    /// Where `~` and relative paths of the add input resolve to: `HOME` only when it is absolute
    /// (an empty value is not).
    pub fn path_context(&self) -> PathContext {
        PathContext {
            home: self
                .home
                .as_ref()
                .map(PathBuf::from)
                .filter(|home| home.is_absolute()),
            launch_dir: self.launch_dir.clone(),
        }
    }
}

/// The program path the system reported, or `None` when it could not be read (MS-12).
fn program_path(reported: std::io::Result<PathBuf>) -> Option<PathBuf> {
    reported.ok()
}

/// Whether standard input and output are terminals.
pub trait TerminalProbe: Debug {
    fn stdin_is_tty(&self) -> bool;
    fn stdout_is_tty(&self) -> bool;
}

/// The real process streams.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdTerminalProbe;

impl TerminalProbe for StdTerminalProbe {
    fn stdin_is_tty(&self) -> bool {
        io::stdin().is_terminal()
    }

    fn stdout_is_tty(&self) -> bool {
        io::stdout().is_terminal()
    }
}

/// A probe with fixed answers, for tests that must not depend on how they are run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedTerminalProbe {
    pub stdin_is_tty: bool,
    pub stdout_is_tty: bool,
}

impl FixedTerminalProbe {
    /// Both streams are terminals.
    pub const INTERACTIVE: Self = Self {
        stdin_is_tty: true,
        stdout_is_tty: true,
    };
}

impl TerminalProbe for FixedTerminalProbe {
    fn stdin_is_tty(&self) -> bool {
        self.stdin_is_tty
    }

    fn stdout_is_tty(&self) -> bool {
        self.stdout_is_tty
    }
}

/// Everything `run_launch` needs besides the environment. Later steps add their collaborators here.
#[derive(Debug)]
pub struct LaunchDeps {
    pub terminal: Box<dyn TerminalProbe>,
    /// Runs the session host probe.
    pub runner: Box<dyn ProcessRunner>,
    /// How long the session host probe may take.
    pub probe_timeout: Duration,
    /// The agent tools to detect, in the order notices name them.
    pub tools: &'static [&'static dyn AgentTool],
    /// Names damaged copies of saved state.
    pub clock: Box<dyn Clock>,
    /// Read-only directory checks, shared by the main screen's add input.
    pub dirs: Arc<dyn DirProbe>,
    /// Builds the reader the add input lists directories with.
    pub reader: fn() -> Box<dyn DirReader>,
    /// Builds the sink the main screen writes the project list through.
    pub sink: fn(&StateLocation) -> Box<dyn StateSink>,
    /// Builds the activity log the main screen records what it did to.
    pub activity: fn(&StateLocation) -> Box<dyn ActivityLog>,
    /// Builds the inbox the main screen serves `oxherd ctl` requests from.
    pub control: fn(&StateLocation) -> Box<dyn ControlInbox>,
    /// The tmux socket name of the private session host (`-L <name>`).
    pub socket_name: String,
    /// Builds the signals that end agents.
    pub signals: fn() -> Box<dyn GroupSignals>,
    /// Builds the monotonic timer of polls and stop deadlines.
    pub timer: fn() -> Box<dyn PollTimer>,
    /// How long polls, the grace period and the kill wait take.
    pub timing: SessionTiming,
    /// Builds the gateway to the session host.
    pub host: fn(HostSetup) -> Box<dyn SessionGateway>,
    /// Builds the probe the diagnostics view runs again, from the `PATH` value of the launch.
    pub host_probe: fn(Option<OsString>) -> Box<dyn HostProbe>,
}

/// What the production gateway is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSetup {
    /// The tmux executable the probe found.
    pub program: PathBuf,
    /// The tmux socket name of the private session host.
    pub socket_name: String,
    /// The environment agents receive.
    pub agent_env: Vec<(OsString, OsString)>,
}

fn system_signals() -> Box<dyn GroupSignals> {
    Box::new(SystemSignals)
}

fn thread_reader() -> Box<dyn DirReader> {
    Box::new(ThreadDirReader::new(Arc::new(StdDirProbe)))
}

fn std_timer() -> Box<dyn PollTimer> {
    Box::<StdPollTimer>::default()
}

fn tmux_gateway(setup: HostSetup) -> Box<dyn SessionGateway> {
    // The status line of an attached session is drawn at the depth the manager detected (FR-011).
    let depth = theme::ColorDepth::detect(&setup.agent_env);
    Box::new(
        TmuxGateway::new(
            Box::new(StdProcessRunner::new()),
            Box::new(StdForegroundRunner),
            setup.program,
            setup.socket_name,
            setup.agent_env,
            session_host::PROBE_TIMEOUT,
        )
        .with_depth(depth),
    )
}

/// The production probe of the session host: the launch probe again, on the same `PATH`.
fn path_probe(path: Option<OsString>) -> Box<dyn HostProbe> {
    Box::new(PathProbe::new(
        Box::new(StdProcessRunner::new()),
        path,
        session_host::PROBE_TIMEOUT,
    ))
}

/// The production sink: `state.json` in the state directory.
fn file_sink(location: &StateLocation) -> Box<dyn StateSink> {
    Box::new(FileSink::new(location.clone()))
}

/// The production activity log: `activity.log` in the state directory.
fn file_activity_log(location: &StateLocation) -> Box<dyn ActivityLog> {
    Box::new(FileLog::new(location.dir.clone()))
}

/// The production control inbox: the folders under `~/.oxherd/control`.
fn file_control_inbox(location: &StateLocation) -> Box<dyn ControlInbox> {
    Box::new(ControlDir::new(location))
}

impl Default for LaunchDeps {
    fn default() -> Self {
        Self {
            terminal: Box::new(StdTerminalProbe),
            runner: Box::new(StdProcessRunner::new()),
            probe_timeout: session_host::PROBE_TIMEOUT,
            tools: SUPPORTED_TOOLS,
            clock: Box::new(SystemClock),
            dirs: Arc::new(StdDirProbe),
            reader: thread_reader,
            sink: file_sink,
            activity: file_activity_log,
            control: file_control_inbox,
            socket_name: session_host::SOCKET_NAME.to_string(),
            signals: system_signals,
            timer: std_timer,
            timing: SessionTiming::default(),
            host: tmux_gateway,
            host_probe: path_probe,
        }
    }
}

/// What steps 1 and 6 found out about the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentReport {
    pub session_host: SessionHostStatus,
    pub tools: Vec<ToolPresence>,
}

/// What a successful launch hands to the caller: the state location, the instance guard (held
/// until the value is dropped, so the caller keeps this for the whole run), what the environment
/// check found, the main screen to run, and the collaborators it acts through.
#[derive(Debug)]
pub struct Launched {
    pub location: StateLocation,
    pub guard: InstanceGuard,
    pub environment: EnvironmentReport,
    pub app: App,
    pub services: Services,
}

/// Run the launch steps in order and stop at the first failure (FR-006):
///
/// 1. probe the session host
/// 2. resolve `~/.oxherd` and prepare it and its state folder
/// 3. acquire the instance guard
/// 4. require an interactive terminal
///    4a. copy the state of an earlier version into the new folder, once
/// 5. load or create saved state
///    5a. re-check each project's repository flag, and save once if any changed
///    5b. ask the session host once which agents run; live sessions whose agent ended become
///    Exited, with at most one save, and running sessions with no record are listed as
///    Unassigned, never saved
/// 6. detect agent tools
/// 7. open the main screen
///
/// Step 7 is the caller running [`crate::ui::run_main_screen`] on the returned `App` and
/// `Services`.
pub fn run_launch(env: &LaunchEnv, deps: &LaunchDeps) -> Result<Launched, LaunchError> {
    // Step 1: first, so that a missing session host leaves the disk untouched.
    let session_host =
        SessionHost::new(deps.runner.as_ref(), deps.probe_timeout).probe(env.path.as_deref());
    let tmux = match &session_host {
        SessionHostStatus::Available { program, .. } => program.clone(),
        SessionHostStatus::Unavailable { reason, detail } => {
            return Err(LaunchError::SessionHostUnavailable {
                reason: reason.clone(),
                detail: detail.clone(),
            });
        }
    };

    // Step 2.
    let root = platform::oxherd_home(env)
        .map_err(|detail| LaunchError::StateDirUndetermined { detail })?;
    let location = StateLocation::new(root);
    store::prepare_dir(&location)?;

    // Step 3: held in `Launched`, so until the process ends.
    let guard = InstanceGuard::acquire(&location)?;

    // Step 4: before any terminal setup.
    let (stdin_is_tty, stdout_is_tty) =
        (deps.terminal.stdin_is_tty(), deps.terminal.stdout_is_tty());
    if !(stdin_is_tty && stdout_is_tty) {
        return Err(LaunchError::NotATerminal {
            stdin_is_tty,
            stdout_is_tty,
        });
    }

    // Step 4a: after the guard and the terminal check, so that a held guard or a non-terminal
    // launch copies nothing. The old files are only read, and only while the new state is absent.
    store::import_legacy(
        &location,
        platform::legacy_state_dir(Os::current(), env).as_deref(),
    )?;

    // Step 5: after the terminal check, so that a launch that stops there never reads saved state.
    let loaded = store::load_or_create(&location, deps.clock.as_ref())?;

    // Step 5a: a directory may have become (or stopped being) a repository since the last run, or
    // may be gone: one pass finds both. A failed save never fails the launch: the new flags are
    // used for this run only. An inconclusive probe leaves a project available (feature 010).
    let mut sink = (deps.sink)(&location);
    let settings = Settings::from(&loaded.state.settings);
    let sessions = SessionList::from(&loaded.state);
    let ProjectCheck {
        projects,
        flags_changed,
        missing,
    } = ProjectList::from(&loaded.state).checked(deps.dirs.as_ref(), &BTreeSet::new());
    let recheck_notice = if flags_changed {
        let mut state = SavedState::from((&projects, &sessions, &settings));
        state.main_session = loaded.state.main_session.clone();
        match sink.save(&state) {
            Ok(()) => None,
            // The new file is in place but the directory flush failed.
            Err(error) if error.committed => {
                Some(Notice::save_unconfirmed(&location, &error.source))
            }
            Err(error) => Some(Notice::recheck_save_failed(&location, &error.source)),
        }
    } else {
        None
    };

    // Step 5b: agents outlive the manager, so a record may name an agent that ended meanwhile.
    // Neither a failed query nor a failed save fails the launch: both are notices.
    let host = (deps.host)(HostSetup {
        program: tmux,
        socket_name: deps.socket_name.clone(),
        agent_env: env.agent_env.clone(),
    });
    let launched_at = deps
        .clock
        .now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    // Step 6 comes first here, because the main session needs the tools: a missing tool is a
    // notice on the main screen, not a failure.
    let tools = adapters::detect(deps.tools, env.path.as_deref());
    let installed: Vec<ToolId> = tools
        .iter()
        .filter(|tool| tool.found.is_some())
        .filter_map(|tool| ToolId::parse(tool.id))
        .collect();
    let reconciled = reconcile_sessions(
        &projects,
        sessions,
        &settings,
        MainInputs {
            record: loaded.state.main_session.as_ref(),
            installed: &installed,
            default: settings.default_tool,
        },
        host.as_ref(),
        sink.as_mut(),
        &location,
        launched_at,
    );

    // Step 7 input: the damaged-state notice goes first, as on screen.
    let notices = loaded
        .damaged
        .iter()
        .map(Notice::damaged_state)
        .chain(recheck_notice)
        .chain(reconciled.notices)
        .chain(if reconciled.no_main_tool {
            Notice::missing_tools_without_main(&tools)
        } else {
            Notice::missing_tools(&tools)
        })
        .collect();
    let mut app = App::with_projects(notices, projects);
    app.sessions = reconciled.sessions;
    app.unassigned = reconciled.unassigned;
    app.host_watch = reconciled.host_watch;
    app.main = reconciled.main;
    app.main_start = reconciled.main_start;
    app.launched_at = launched_at;
    // A click on the bar needs tmux 3.4 or newer; an unknown version counts as older (C-22).
    app.host_status_clicks = matches!(
        &session_host,
        SessionHostStatus::Available {
            version: Some(version),
            ..
        } if version.has_status_clicks()
    );
    app.found_at_launch = reconciled.found_at_launch;
    // The terminal's signal is the `COLORFGBG` of the captured environment: no new read of the
    // process environment (ST-03). The resolved theme is held in `App`, never saved (W3).
    let theme_signal = ColorFgBg {
        value: env
            .agent_env
            .iter()
            .find(|(name, _)| name == "COLORFGBG")
            .map(|(_, value)| value.clone()),
    };
    app.depth = theme::ColorDepth::detect(&env.agent_env);
    app.set_theme(theme::resolve(settings.theme, &theme_signal));
    app.settings = settings;
    app.feed = MainFeed::new(launched_at, &app.settings);
    app.missing = missing;
    let services = Services {
        sink,
        dirs: Box::new(Arc::clone(&deps.dirs)),
        reader: (deps.reader)(),
        paths: env.path_context(),
        location: location.clone(),
        host,
        signals: (deps.signals)(),
        tools: ToolLookup::for_sessions(env.path.clone()),
        // git is not looked up here: a missing git never blocks launch (FR-002).
        workspaces: Box::new(GitWorkspaces::system(env.path.clone(), &env.agent_env)),
        timer: (deps.timer)(),
        clock: Box::new(SystemClock),
        timing: deps.timing,
        agent_env_names: env.agent_env.iter().map(|(name, _)| name.clone()).collect(),
        terminal_size: crate::ui::terminal_size,
        adapter: crate::sessions::ToolId::adapter,
        bell: Box::new(TerminalBell),
        theme_signal: Box::new(theme_signal),
        activity: (deps.activity)(&location),
        control: (deps.control)(&location),
        host_probe: (deps.host_probe)(env.path.clone()),
        terminal_facts: diagnostics::shipped_terminal_facts,
        program: env.program.clone(),
    };
    Ok(Launched {
        location,
        guard,
        environment: EnvironmentReport {
            session_host,
            tools,
        },
        app,
        services,
    })
}

/// What step 5b found.
struct Reconciled {
    sessions: SessionList,
    unassigned: UnassignedList,
    host_watch: HostWatch,
    /// The live records the launch listing shows alive: their first status decision of the run
    /// uses the launch rule for its time in status (FR-023).
    found_at_launch: BTreeSet<SessionId>,
    notices: Vec<Notice>,
    /// The main session of a launch that found it running (feature 023).
    main: Option<MainSession>,
    /// The create of the main session that the first tick runs.
    main_start: Option<MainStart>,
    /// The setting is on and no tool is installed: the missing-tools notice says that no main
    /// session is started (plan.md P-A5).
    no_main_tool: bool,
}

/// What the launch decision of the main session reads besides the host's answer.
struct MainInputs<'a> {
    /// The record the state file held, after validation.
    record: Option<&'a StoredMain>,
    /// The installed tools, in `SESSION_TOOLS` order.
    installed: &'a [ToolId],
    /// The default tool setting.
    default: Option<ToolId>,
}

/// Step 5b (S-18): the sessions with every live record whose handle is absent or whose pane is
/// dead marked Exited, the running host sessions no record claims (the Unassigned group), and the
/// notices of what went wrong. The host is asked once, always, even with no live record, so a
/// session that lost its record is found (R-06). At most one write, and only when a status
/// changed; Unassigned sessions are never saved. A failed write keeps the new statuses for this
/// run (M-S-SAVE-STATUS); a failed query keeps every status and lists nothing (M-S-HOST-QUERY).
/// The host watch starts armed only when the host answered with a listing and something is live
/// after reconciling (FR-018).
#[allow(clippy::too_many_arguments)]
fn reconcile_sessions(
    projects: &ProjectList,
    sessions: SessionList,
    settings: &Settings,
    main: MainInputs<'_>,
    host: &dyn SessionGateway,
    sink: &mut dyn StateSink,
    location: &StateLocation,
    launched_at: u64,
) -> Reconciled {
    let liveness = host.liveness();
    if let Liveness::Unknown(failure, _) = &liveness {
        return Reconciled {
            sessions,
            unassigned: UnassignedList::default(),
            host_watch: HostWatch::default(),
            found_at_launch: BTreeSet::new(),
            notices: vec![Notice::host_query(failure)],
            main: None,
            main_start: None,
            no_main_tool: false,
        };
    }
    let found_at_launch = sessions
        .sessions
        .iter()
        .filter(|session| session.status.is_live())
        .filter(|session| matches!(liveness.state_of(&session.handle), AgentState::Alive(_)))
        .map(|session| session.id)
        .collect();
    let unassigned = UnassignedList::default().observed(&liveness, &sessions, launched_at);
    let changes: Vec<_> = sessions
        .ended_by(&liveness)
        .into_iter()
        .map(|id| (id, SessionStatus::Exited, launched_at))
        .collect();
    let sessions = if changes.is_empty() {
        sessions
    } else {
        sessions.with_displayed(&changes)
    };
    let plan = plan_launch(
        settings.main_session,
        Presence::of(&liveness),
        main.record,
        main.installed,
        main.default,
    );
    let mut main_notices = Vec::new();
    let (main_session, main_start) = match plan {
        LaunchPlan::Off { live_notice } => {
            if live_notice {
                main_notices.push(Notice::main_live_while_off());
            }
            (None, None)
        }
        LaunchPlan::HostUnknown | LaunchPlan::NoTool => (None, None),
        LaunchPlan::Create { replace } => (
            None,
            Some(MainStart {
                origin: MainOrigin::Launch,
                replace,
            }),
        ),
        // A reused session starts over as Starting: the next observation tells its status.
        LaunchPlan::Reuse { tool, .. } => {
            let session = match main
                .record
                .and_then(|stored| MainSession::try_from(stored).ok())
            {
                Some(saved) => MainSession {
                    tool,
                    status: SessionStatus::Starting,
                    status_since: Some(launched_at),
                    created_at: saved.created_at,
                },
                None => MainSession::starting(tool, launched_at),
            };
            (Some(session), None)
        }
    };
    // A reused session with no record gets one (C-27); nothing else about the main session is
    // written at launch.
    let record_main = matches!(plan, LaunchPlan::Reuse { record: false, .. });
    let host_watch = HostWatch {
        live_at_last_check: matches!(liveness, Liveness::Listing(_))
            && (unassigned.any_live()
                || main_session.is_some()
                || sessions
                    .sessions
                    .iter()
                    .any(|session| session.status.is_live())),
    };
    let mut notices = if changes.is_empty() && !record_main {
        Vec::new()
    } else {
        let mut state = SavedState::from((projects, &sessions, settings));
        state.main_session = if record_main {
            main_session.as_ref().map(StoredMain::from)
        } else {
            main.record.cloned()
        };
        sink.save(&state)
            .err()
            .map(|error| Notice::save_status_failed(location, &error.source))
            .into_iter()
            .collect()
    };
    notices.extend(main_notices);
    Reconciled {
        sessions,
        unassigned,
        host_watch,
        found_at_launch,
        notices,
        main: main_session,
        main_start,
        no_main_tool: plan == LaunchPlan::NoTool,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::HostUnavailableReason;
    use crate::process::{RunError, ScriptedRunner};
    use crate::ui::NoticeKind;
    use crate::ui::testing::selected_index;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    /// A temp directory laid out like a machine: `bin/` holds an executable `tmux` plus the
    /// agent tools named in `tools`, and `home/` is `HOME`.
    struct Machine {
        tmp: tempfile::TempDir,
        env: LaunchEnv,
    }

    impl Machine {
        fn new(tools: &[&str]) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let bin = tmp.path().join("bin");
            fs::create_dir(&bin).unwrap();
            for name in [session_host::PROGRAM].iter().chain(tools) {
                let path = bin.join(name);
                fs::write(&path, "#!/bin/sh\n").unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let env = LaunchEnv {
                path: Some(bin.into_os_string()),
                home: Some(tmp.path().join("home").into_os_string()),
                xdg_state_home: None,
                launch_dir: None,
                agent_env: Vec::new(),
                program: Some(PathBuf::from("/opt/oxherd/bin/oxherd")),
            };
            fs::create_dir(tmp.path().join("home")).unwrap();
            Self { tmp, env }
        }

        fn oxherd_home(&self) -> std::path::PathBuf {
            platform::oxherd_home(&self.env).unwrap()
        }

        fn state_dir(&self) -> std::path::PathBuf {
            self.oxherd_home().join("state")
        }

        fn home(&self) -> std::path::PathBuf {
            self.tmp.path().join("home")
        }
    }

    fn no_activity(_: &StateLocation) -> Box<dyn crate::activity::ActivityLog> {
        Box::new(crate::activity::NoActivityLog)
    }

    fn deps_with(terminal: FixedTerminalProbe, runner: ScriptedRunner) -> LaunchDeps {
        LaunchDeps {
            terminal: Box::new(terminal),
            runner: Box::new(runner),
            activity: no_activity,
            ..LaunchDeps::default()
        }
    }

    /// An interactive terminal and a tmux whose `-V` succeeds.
    fn interactive() -> LaunchDeps {
        deps_with(
            FixedTerminalProbe::INTERACTIVE,
            ScriptedRunner::exits(0, "tmux 3.4\n", ""),
        )
    }

    fn both_tools() -> Machine {
        Machine::new(&["claude", "agy"])
    }

    #[test]
    fn a_launch_with_no_git_on_the_path_succeeds_and_isolation_is_unavailable() {
        use crate::workspace::{Availability, Unavailable};
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        assert!(launched.app.notices.is_empty());
        assert_eq!(
            launched
                .services
                .workspaces
                .availability(machine.tmp.path()),
            Availability::Unavailable(Unavailable::GitMissing)
        );
    }

    #[test]
    fn prepares_the_resolved_state_directory() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let expected = machine.state_dir();
        assert_eq!(launched.location.dir, expected);
        assert_eq!(launched.location.root, machine.oxherd_home());
        for dir in [&launched.location.root, &expected] {
            let mode = fs::metadata(dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", dir.display());
        }
    }

    #[test]
    fn interactive_launch_with_both_tools_builds_an_empty_main_screen() {
        let machine = both_tools();
        let mut launched = run_launch(&machine.env, &interactive()).unwrap();
        // The time of launch, the feed built from it (tested below) and the planned create of the
        // main session (tested below) are the things a launch sets on an otherwise empty screen.
        launched.app.launched_at = 0;
        launched.app.feed = MainFeed::default();
        assert!(launched.app.main_start.is_some());
        launched.app.main_start = None;
        // No `NO_COLOR` and no `COLORTERM` in the machine's environment: 256 colors. The test
        // `App` is monochrome, so compare with that depth put back.
        assert_eq!(launched.app.depth, theme::ColorDepth::Indexed256);
        launched.app.depth = theme::ColorDepth::Mono;
        launched.app.set_theme(launched.app.theme);
        // The probe of the machine reports tmux 3.4, so the host takes a click on the bar.
        assert!(launched.app.host_status_clicks);
        launched.app.host_status_clicks = false;
        assert_eq!(launched.app, App::default());
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn a_tmux_without_status_clicks_or_without_a_version_gives_mouse_off_and_no_notice() {
        use crate::session_host::HostMouse;
        // 3.3a is older than 3.4; the others have no number to compare (C-22, FR-014).
        for output in ["tmux 3.3a\n", "tmux master\n", "tmux openbsd-7.5\n", "\n"] {
            let machine = both_tools();
            let deps = deps_with(
                FixedTerminalProbe::INTERACTIVE,
                ScriptedRunner::exits(0, output, ""),
            );
            let launched = run_launch(&machine.env, &deps).unwrap();
            assert!(!launched.app.host_status_clicks, "{output:?}");
            assert!(launched.app.settings.mouse_enabled, "{output:?}");
            assert_eq!(launched.app.effective_mouse(), HostMouse::Off, "{output:?}");
            assert!(launched.app.notices.is_empty(), "{output:?}");
        }
    }

    // ---- the color depth at launch (feature 020, FR-002, theme-roles D1) ----

    #[test]
    fn app_depth_is_detected_once_from_the_launch_environment() {
        let cases: [(&[(&str, &str)], theme::ColorDepth); 4] = [
            (&[], theme::ColorDepth::Indexed256),
            (&[("COLORTERM", "truecolor")], theme::ColorDepth::Rgb),
            (
                &[("COLORTERM", "24bit"), ("NO_COLOR", "1")],
                theme::ColorDepth::Mono,
            ),
            (
                &[("COLORTERM", "24bit"), ("NO_COLOR", "")],
                theme::ColorDepth::Rgb,
            ),
        ];
        for (pairs, expected) in cases {
            let mut machine = both_tools();
            for (name, value) in pairs {
                machine
                    .env
                    .agent_env
                    .push(((*name).into(), (*value).into()));
            }
            let launched = run_launch(&machine.env, &interactive()).unwrap();
            assert_eq!(launched.app.depth, expected, "{pairs:?}");
            assert_eq!(launched.app.palette.depth, expected, "{pairs:?}");
        }
    }

    #[test]
    fn depth_does_not_follow_the_environment_after_launch() {
        use crate::settings::ThemeChoice;
        let mut machine = both_tools();
        machine
            .env
            .agent_env
            .push(("COLORTERM".into(), "truecolor".into()));
        let mut launched = run_launch(&machine.env, &interactive()).unwrap();
        assert_eq!(launched.app.depth, theme::ColorDepth::Rgb);
        // A theme change leaves the depth as launched: nothing reads the environment again.
        let mut next = launched.app.settings;
        next.theme = if next.theme == ThemeChoice::Light {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        };
        launched
            .app
            .apply_settings_for_test(&launched.services, next);
        assert_eq!(launched.app.depth, theme::ColorDepth::Rgb);
        assert_eq!(launched.app.palette.depth, theme::ColorDepth::Rgb);
        assert_eq!(launched.app.palette.theme, launched.app.theme);
    }

    #[test]
    fn a_missing_terminal_stops_launch_after_the_state_directory_step() {
        let machine = both_tools();
        let cases = [(false, false), (true, false), (false, true)];
        for (stdin_is_tty, stdout_is_tty) in cases {
            let deps = deps_with(
                FixedTerminalProbe {
                    stdin_is_tty,
                    stdout_is_tty,
                },
                ScriptedRunner::exits(0, "tmux 3.4\n", ""),
            );
            let err = run_launch(&machine.env, &deps).unwrap_err();
            assert!(
                matches!(
                    err,
                    LaunchError::NotATerminal { stdin_is_tty: i, stdout_is_tty: o }
                        if i == stdin_is_tty && o == stdout_is_tty
                ),
                "{err:?}"
            );
        }
        // Step 2 ran before step 4.
        assert!(machine.state_dir().is_dir());
    }

    #[test]
    fn a_state_directory_failure_comes_before_the_terminal_check() {
        let machine = both_tools();
        let env = LaunchEnv {
            home: None,
            ..machine.env.clone()
        };
        let deps = deps_with(
            FixedTerminalProbe {
                stdin_is_tty: false,
                stdout_is_tty: false,
            },
            ScriptedRunner::exits(0, "tmux 3.4\n", ""),
        );
        let err = run_launch(&env, &deps).unwrap_err();
        assert!(
            matches!(err, LaunchError::StateDirUndetermined { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn missing_home_is_state_dir_undetermined() {
        let machine = both_tools();
        let env = LaunchEnv {
            home: None,
            ..machine.env.clone()
        };
        let err = run_launch(&env, &interactive()).unwrap_err();
        assert!(
            matches!(&err, LaunchError::StateDirUndetermined { detail } if detail == "HOME is not set"),
            "{err:?}"
        );
    }

    #[test]
    fn unusable_directory_is_state_dir_unusable() {
        let machine = both_tools();
        let home = machine.tmp.path().join("home-is-a-file");
        fs::write(&home, b"x").unwrap();
        let env = LaunchEnv {
            home: Some(home.into_os_string()),
            ..machine.env.clone()
        };
        let err = run_launch(&env, &interactive()).unwrap_err();
        assert!(
            matches!(err, LaunchError::StateDirUnusable { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn a_second_launch_for_the_same_state_directory_is_already_running() {
        let machine = both_tools();
        let first = run_launch(&machine.env, &interactive()).unwrap();

        let err = run_launch(&machine.env, &interactive()).unwrap_err();

        assert!(
            matches!(&err, LaunchError::AlreadyRunning { lock_path } if *lock_path == first.location.lock_file),
            "{err:?}"
        );
        drop(first);
        assert!(run_launch(&machine.env, &interactive()).is_ok());
    }

    #[test]
    fn the_guard_comes_before_the_terminal_check() {
        let machine = both_tools();
        let _first = run_launch(&machine.env, &interactive()).unwrap();
        let deps = deps_with(
            FixedTerminalProbe {
                stdin_is_tty: false,
                stdout_is_tty: false,
            },
            ScriptedRunner::exits(0, "tmux 3.4\n", ""),
        );

        let err = run_launch(&machine.env, &deps).unwrap_err();

        assert!(matches!(err, LaunchError::AlreadyRunning { .. }), "{err:?}");
    }

    #[test]
    fn from_process_reads_the_launch_variables_the_working_directory_and_the_agent_environment() {
        let env = LaunchEnv::from_process();
        assert_eq!(env.agent_env, std::env::vars_os().collect::<Vec<_>>());
        assert_eq!(env.path, std::env::var_os("PATH"));
        assert_eq!(env.home, std::env::var_os("HOME"));
        assert_eq!(env.xdg_state_home, std::env::var_os("XDG_STATE_HOME"));
        assert_eq!(env.launch_dir, std::env::current_dir().ok());
        assert_eq!(env.program, std::env::current_exe().ok());
    }

    #[test]
    fn a_test_environment_injects_a_fixed_program_path() {
        let machine = both_tools();
        assert_eq!(
            machine.env.program,
            Some(PathBuf::from("/opt/oxherd/bin/oxherd"))
        );
        let other = LaunchEnv {
            program: Some(PathBuf::from("/elsewhere/oxherd")),
            ..machine.env.clone()
        };
        assert_eq!(other.program, Some(PathBuf::from("/elsewhere/oxherd")));
    }

    #[test]
    fn a_program_path_the_system_cannot_read_is_none() {
        let reported = Err(std::io::Error::other("no /proc"));
        assert_eq!(program_path(reported), None);
        let reported = Ok(PathBuf::from("/usr/bin/oxherd"));
        assert_eq!(
            program_path(reported),
            Some(PathBuf::from("/usr/bin/oxherd"))
        );
    }

    // ---- projects ----

    #[test]
    fn the_launch_directory_is_carried_to_the_services() {
        let machine = both_tools();
        let env = LaunchEnv {
            launch_dir: Some(PathBuf::from("/work/here")),
            ..machine.env.clone()
        };
        let launched = run_launch(&env, &interactive()).unwrap();
        assert_eq!(
            launched.services.paths.launch_dir,
            Some(PathBuf::from("/work/here"))
        );
        assert_eq!(launched.services.location, launched.location);
    }

    #[test]
    fn home_is_a_path_context_only_when_absolute() {
        let env = |home: Option<&str>| LaunchEnv {
            home: home.map(Into::into),
            ..LaunchEnv::default()
        };
        assert_eq!(
            env(Some("/home/u")).path_context().home,
            Some(PathBuf::from("/home/u"))
        );
        assert_eq!(env(Some("relative/home")).path_context().home, None);
        assert_eq!(env(Some("")).path_context().home, None);
        assert_eq!(env(None).path_context().home, None);
    }

    #[test]
    fn two_saved_projects_start_with_the_first_selected() {
        let machine = both_tools();
        write_state(
            &machine,
            br#"{"version":2,"next_project_id":3,"projects":[
                {"id":1,"name":"api","path":"/home/dev/code/api","repository":true,"folded":false},
                {"id":2,"name":"notes","path":"/home/dev/notes","repository":false,"folded":true}]}"#,
        );

        let launched = run_launch(&machine.env, &interactive()).unwrap();

        let names: Vec<_> = launched
            .app
            .projects
            .projects
            .iter()
            .map(|project| project.name.as_str())
            .collect();
        assert_eq!(names, ["api", "notes"]);
        assert_eq!(launched.app.projects.next_id, 3);
        assert_eq!(selected_index(&launched.app), Some(0));
    }

    #[test]
    fn no_saved_projects_start_with_nothing_selected() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        assert!(launched.app.projects.projects.is_empty());
        assert_eq!(launched.app.selected, None);
    }

    // ---- steps 1 and 6 ----

    #[test]
    fn a_missing_session_host_stops_launch_before_anything_touches_the_disk() {
        let machine = both_tools();
        fs::remove_file(Path::new(machine.env.path.as_ref().unwrap()).join(session_host::PROGRAM))
            .unwrap();

        let err = run_launch(&machine.env, &interactive()).unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::SessionHostUnavailable { reason: HostUnavailableReason::NotFound, detail }
                    if detail.is_empty()
            ),
            "{err:?}"
        );
        assert_eq!(fs::read_dir(machine.home()).unwrap().count(), 0);

        // A damaged file is left byte for byte as it was: no copy, no default, no temp file.
        write_state(&machine, b"not json");
        let err = run_launch(&machine.env, &interactive()).unwrap_err();
        assert!(
            matches!(err, LaunchError::SessionHostUnavailable { .. }),
            "{err:?}"
        );
        assert_untouched(&machine, b"not json");
    }

    #[test]
    fn a_failing_session_host_comes_before_every_other_step() {
        // Neither a usable state directory nor a terminal exists, yet step 1 reports first.
        let machine = both_tools();
        let env = LaunchEnv {
            home: None,
            ..machine.env.clone()
        };
        let deps = deps_with(
            FixedTerminalProbe {
                stdin_is_tty: false,
                stdout_is_tty: false,
            },
            ScriptedRunner::exits(1, "", "tmux: broken\n"),
        );

        let err = run_launch(&env, &deps).unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::SessionHostUnavailable {
                    reason: HostUnavailableReason::NonZeroExit(Some(1)),
                    detail,
                } if detail == "tmux: broken\n"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn a_session_host_probe_timeout_is_a_launch_error() {
        let machine = both_tools();
        let deps = deps_with(
            FixedTerminalProbe::INTERACTIVE,
            ScriptedRunner::new(|| Err(RunError::TimedOut)),
        );
        let err = run_launch(&machine.env, &deps).unwrap_err();
        assert!(
            matches!(
                err,
                LaunchError::SessionHostUnavailable {
                    reason: HostUnavailableReason::TimedOut,
                    ..
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn the_report_lists_both_tools_in_order() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let bin = Path::new(machine.env.path.as_ref().unwrap());
        assert_eq!(
            launched.environment.session_host,
            SessionHostStatus::Available {
                program: bin.join(session_host::PROGRAM),
                version: Some(session_host::HostVersion { major: 3, minor: 4 }),
            }
        );
        let found: Vec<_> = launched
            .environment
            .tools
            .iter()
            .map(|tool| (tool.command, tool.found.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("claude", Some(bin.join("claude"))),
                ("agy", Some(bin.join("agy")))
            ]
        );
    }

    #[test]
    fn a_missing_tool_is_a_notice_not_a_failure() {
        let machine = Machine::new(&["claude"]);
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::MissingTools);
        assert!(notices[0].lines[0].starts_with("Antigravity (agy) not found"));
    }

    #[test]
    fn with_no_tool_found_launch_still_succeeds_with_the_neither_notice() {
        let machine = Machine::new(&[]);
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        assert_eq!(launched.app.notices.len(), 1);
        assert!(launched.app.notices[0].lines[0].starts_with("No supported agent tool found"));
    }

    // ---- step 5 and the whole ordered sequence ----

    use crate::clock::FixedClock;
    use crate::ui::{Dismiss, run};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use std::collections::VecDeque;
    use std::time::{Duration, UNIX_EPOCH};

    const DAMAGED_COPY: &str = "state.json.damaged-20261214T090807Z";

    fn fixed_clock_deps() -> LaunchDeps {
        LaunchDeps {
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287))),
            ..interactive()
        }
    }

    fn press(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn write_state(machine: &Machine, bytes: &[u8]) {
        fs::create_dir_all(machine.state_dir()).unwrap();
        fs::write(machine.state_dir().join("state.json"), bytes).unwrap();
    }

    // ---- step 5a: the repository re-check ----

    use crate::store::SaveError;
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// Every state saved through `RecordingSink` on this thread.
        static SAVED: RefCell<Vec<crate::store::SavedState>> = const { RefCell::new(Vec::new()) };
        /// `Some(committed)` makes every save fail that way.
        static FAILURE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    #[derive(Debug)]
    struct RecordingSink;

    impl StateSink for RecordingSink {
        fn save(&mut self, state: &crate::store::SavedState) -> Result<(), SaveError> {
            SAVED.with(|saved| saved.borrow_mut().push(state.clone()));
            match FAILURE.with(Cell::get) {
                None => Ok(()),
                Some(committed) => Err(SaveError {
                    committed,
                    source: io::Error::other("Disk full\nsecond line"),
                }),
            }
        }
    }

    fn recording_sink(_: &StateLocation) -> Box<dyn StateSink> {
        SAVED.with(|saved| saved.borrow_mut().clear());
        Box::new(RecordingSink)
    }

    fn recording_deps(failure: Option<bool>) -> LaunchDeps {
        FAILURE.with(|cell| cell.set(failure));
        LaunchDeps {
            sink: recording_sink,
            ..interactive()
        }
    }

    fn saves() -> Vec<crate::store::SavedState> {
        SAVED.with(|saved| saved.borrow().clone())
    }

    /// Writes a state with one project per `(directory, stored flag)`, directories under `home/`.
    fn state_with_projects(machine: &Machine, entries: &[(&str, bool)]) -> Vec<std::path::PathBuf> {
        let paths: Vec<_> = entries
            .iter()
            .map(|(name, _)| machine.home().join(name))
            .collect();
        let projects: Vec<String> = entries
            .iter()
            .zip(&paths)
            .enumerate()
            .map(|(index, ((name, flag), path))| {
                format!(
                    r#"{{"id":{},"name":"{name}","path":"{}","repository":{flag},"folded":false}}"#,
                    index + 1,
                    path.display()
                )
            })
            .collect();
        let state = format!(
            r#"{{"version":2,"next_project_id":{},"projects":[{}]}}"#,
            entries.len() + 1,
            projects.join(",")
        );
        write_state(machine, state.as_bytes());
        paths
    }

    fn flags(launched: &Launched) -> Vec<bool> {
        launched
            .app
            .projects
            .projects
            .iter()
            .map(|project| project.repository)
            .collect()
    }

    #[test]
    fn a_recheck_with_no_change_writes_nothing() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("plain", false), ("repo", true)]);
        fs::create_dir(&paths[0]).unwrap();
        fs::create_dir_all(paths[1].join(".git")).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(None)).unwrap();

        assert!(saves().is_empty());
        assert_eq!(flags(&launched), [false, true]);
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn one_changed_flag_is_saved_once_with_the_whole_state() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("plain", false), ("repo", false)]);
        fs::create_dir(&paths[0]).unwrap();
        fs::create_dir_all(paths[1].join(".git")).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(None)).unwrap();

        assert_eq!(flags(&launched), [false, true]);
        assert_eq!(
            saves(),
            [crate::store::SavedState::from((
                &launched.app.projects,
                &launched.app.sessions,
                &launched.app.settings
            ))]
        );
        assert_eq!(saves()[0].projects.len(), 2);
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn two_changed_flags_are_still_one_write() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("a", false), ("b", true)]);
        fs::create_dir_all(paths[0].join(".git")).unwrap();
        fs::create_dir(&paths[1]).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(None)).unwrap();

        assert_eq!(flags(&launched), [true, false]);
        assert_eq!(saves().len(), 1);
    }

    #[test]
    fn a_missing_project_directory_keeps_its_flag_and_writes_nothing() {
        let machine = both_tools();
        state_with_projects(&machine, &[("gone", true)]);

        let launched = run_launch(&machine.env, &recording_deps(None)).unwrap();

        assert_eq!(flags(&launched), [true]);
        assert!(saves().is_empty());
    }

    #[test]
    fn launch_marks_a_missing_project_before_the_first_frame() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("here", false), ("gone", true)]);
        fs::create_dir(&paths[0]).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(None)).unwrap();

        let ids: Vec<_> = launched
            .app
            .projects
            .projects
            .iter()
            .map(|project| project.id)
            .collect();
        assert_eq!(launched.app.missing, [ids[1]].into());
        // The mark is never saved, and a mark alone writes nothing.
        assert!(saves().is_empty());
        assert!(launched.app.notices.is_empty());
    }

    /// A probe that cannot tell about any path: every answer is `PermissionDenied`.
    #[derive(Debug)]
    struct DeniedProbe;

    impl DirProbe for DeniedProbe {
        fn canonicalize(&self, _path: &Path) -> io::Result<PathBuf> {
            Err(io::ErrorKind::PermissionDenied.into())
        }

        fn metadata_is_dir(&self, _path: &Path) -> io::Result<bool> {
            Err(io::ErrorKind::PermissionDenied.into())
        }

        fn list(&self, _path: &Path) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }

        fn git_entry(&self, _dir: &Path) -> io::Result<bool> {
            Err(io::ErrorKind::PermissionDenied.into())
        }

        fn read_entries(
            &self,
            _dir: &Path,
            _limit: usize,
        ) -> io::Result<crate::projects::probe::DirListing> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }

    #[test]
    fn launch_with_inconclusive_probe_shows_no_mark() {
        let machine = both_tools();
        state_with_projects(&machine, &[("locked", true)]);
        let deps = LaunchDeps {
            dirs: Arc::new(DeniedProbe),
            ..recording_deps(None)
        };

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(launched.app.missing.is_empty());
        assert_eq!(flags(&launched), [true]);
        assert!(saves().is_empty());
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn a_failed_recheck_save_keeps_the_new_flags_and_queues_the_notice() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("repo", false)]);
        fs::create_dir_all(paths[0].join(".git")).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(Some(false))).unwrap();

        assert_eq!(flags(&launched), [true]);
        let notices: Vec<_> = launched
            .app
            .notices
            .iter()
            .filter(|notice| notice.kind == NoticeKind::StateWrite)
            .collect();
        assert_eq!(notices.len(), 1);
        let state_file = launched.location.state_file.display();
        let dir = launched.location.dir.display();
        assert_eq!(
            notices[0].lines,
            [
                format!(
                    "Could not save updated repository flags to {state_file}. Saved state was left unchanged; the updated flags are used for this run only. Free disk space or fix permissions on {dir}, then restart oxherd."
                ),
                "Disk full".to_string(),
                "second line".to_string(),
            ]
        );
        assert_eq!(notices[0].dismiss, crate::ui::Dismiss::OnNextNonQuitKey);
    }

    #[test]
    fn an_unconfirmed_recheck_save_says_so_instead() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("repo", false)]);
        fs::create_dir_all(paths[0].join(".git")).unwrap();

        let launched = run_launch(&machine.env, &recording_deps(Some(true))).unwrap();

        assert_eq!(flags(&launched), [true]);
        assert_eq!(launched.app.notices.len(), 1);
        assert!(
            launched.app.notices[0].lines[0].contains("the save could not be confirmed on disk")
        );
    }

    #[test]
    fn the_recheck_and_the_main_screen_share_one_sink() {
        let machine = both_tools();
        let paths = state_with_projects(&machine, &[("repo", false)]);
        fs::create_dir_all(paths[0].join(".git")).unwrap();
        let mut launched = run_launch(&machine.env, &recording_deps(None)).unwrap();
        assert_eq!(saves().len(), 1);

        // The services' sink is the recording sink too: the next save lands after the first.
        launched
            .services
            .sink
            .save(&crate::store::SavedState::default())
            .unwrap();

        assert_eq!(saves().len(), 2);
    }

    #[test]
    fn a_first_launch_creates_the_default_state() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let state = fs::read_to_string(launched.location.state_file).unwrap();
        assert_eq!(
            state,
            "{\n  \"version\": 17,\n  \"next_project_id\": 1,\n  \"projects\": [],\n  \"next_session_id\": 1,\n  \"sessions\": [],\n  \"main_session\": null,\n  \"settings\": {\n    \"theme\": \"system\",\n    \"mouse_enabled\": true,\n    \"bell_enabled\": true,\n    \"animation\": true,\n    \"default_tool\": null,\n    \"default_isolation\": true,\n    \"session_limit\": 10,\n    \"main_session\": true,\n    \"main_events\": true,\n    \"heartbeat_minutes\": 15,\n    \"key_bindings\": {\n      \"add_project\": [\n        \"a\"\n      ],\n      \"attach\": [\n        \"Enter\"\n      ],\n      \"delete\": [\n        \"X\"\n      ],\n      \"detach\": [\n        \"Ctrl+]\"\n      ],\n      \"diagnostics\": [\n        \"i\"\n      ],\n      \"fold\": [\n        \"f\"\n      ],\n      \"help\": [\n        \"?\"\n      ],\n      \"move_down\": [\n        \"Down\",\n        \"j\"\n      ],\n      \"move_up\": [\n        \"Up\",\n        \"k\"\n      ],\n      \"new_session\": [\n        \"n\"\n      ],\n      \"next_session\": [\n        \"Alt+.\"\n      ],\n      \"next_waiting\": [\n        \"w\"\n      ],\n      \"previous_session\": [\n        \"Alt+,\"\n      ],\n      \"quick_prompt\": [\n        \"p\"\n      ],\n      \"quit\": [\n        \"q\"\n      ],\n      \"rename\": [\n        \"r\"\n      ],\n      \"settings\": [\n        \"s\"\n      ],\n      \"stop\": [\n        \"S\"\n      ]\n    }\n  }\n}\n"
        );
    }

    #[test]
    fn a_damaged_state_comes_before_the_missing_tools_notice() {
        let machine = Machine::new(&["claude"]);
        write_state(&machine, b"not json");

        let launched = run_launch(&machine.env, &fixed_clock_deps()).unwrap();

        let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, [NoticeKind::DamagedState, NoticeKind::MissingTools]);
        let damaged = &launched.app.notices[0];
        assert_eq!(damaged.dismiss, Dismiss::OnNextNonQuitKey);
        assert_eq!(
            damaged.lines[0],
            format!(
                "Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at {}. Running agents with no record are listed under Unassigned; add your projects again with a.",
                machine.state_dir().join(DAMAGED_COPY).display()
            )
        );
    }

    #[test]
    fn a_state_from_a_newer_version_stops_launch_at_step_5() {
        let machine = both_tools();
        write_state(&machine, b"{\"version\":18}");

        let err = run_launch(&machine.env, &interactive()).unwrap_err();

        assert!(
            matches!(
                err,
                LaunchError::StateFromNewerVersion {
                    found: 18,
                    supported: 17,
                    ..
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn a_failing_step_stops_the_sequence_before_the_later_ones_touch_saved_state() {
        // Steps 1 to 4 each fail with a damaged state file in place; none of them reads it.
        let damaged = b"not json";

        // Step 1: session host unavailable.
        let machine = both_tools();
        write_state(&machine, damaged);
        let deps = deps_with(
            FixedTerminalProbe::INTERACTIVE,
            ScriptedRunner::exits(1, "", "broken"),
        );
        let err = run_launch(&machine.env, &deps).unwrap_err();
        assert!(
            matches!(err, LaunchError::SessionHostUnavailable { .. }),
            "{err:?}"
        );
        assert_untouched(&machine, damaged);

        // Step 3: another instance holds the guard.
        let machine = both_tools();
        write_state(&machine, damaged);
        let location = StateLocation::new(machine.oxherd_home());
        let _held = InstanceGuard::acquire(&location).unwrap();
        let err = run_launch(&machine.env, &interactive()).unwrap_err();
        assert!(matches!(err, LaunchError::AlreadyRunning { .. }), "{err:?}");
        assert_untouched(&machine, damaged);

        // Step 4: no terminal.
        let machine = both_tools();
        write_state(&machine, damaged);
        let deps = deps_with(
            FixedTerminalProbe {
                stdin_is_tty: false,
                stdout_is_tty: true,
            },
            ScriptedRunner::exits(0, "tmux 3.4\n", ""),
        );
        let err = run_launch(&machine.env, &deps).unwrap_err();
        assert!(matches!(err, LaunchError::NotATerminal { .. }), "{err:?}");
        assert_untouched(&machine, damaged);
    }

    /// `state.json` still holds `bytes`, and no damaged copy or temp file exists.
    fn assert_untouched(machine: &Machine, bytes: &[u8]) {
        let dir = machine.state_dir();
        assert_eq!(fs::read(dir.join("state.json")).unwrap(), bytes);
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                matches!(name.as_str(), "state.json" | "oxherd.lock"),
                "unexpected {name}"
            );
        }
    }

    #[test]
    fn steps_5_to_7_run_the_main_screen_with_the_damaged_notice_until_a_key_dismisses_it() {
        let mut machine = Machine::new(&["claude"]);
        // Monochrome keeps the screen to the four pairs of the theme; color is covered elsewhere.
        machine.env.agent_env.push(("NO_COLOR".into(), "1".into()));
        write_state(&machine, b"[]");
        let mut launched = run_launch(&machine.env, &fixed_clock_deps()).unwrap();
        assert_eq!(launched.app.depth, theme::ColorDepth::Mono);
        // This test is about the notices: the create of the main session has its own tests.
        launched.app.main_start = None;
        let mut terminal = Terminal::new(TestBackend::new(60, 9)).unwrap();

        // The first screen shows both notices; `x` dismisses the damaged one; `q` ends the run.
        let mut events = VecDeque::from([press(KeyCode::Char('x')), press(KeyCode::Char('q'))]);
        run(
            &mut launched.app,
            &mut launched.services,
            &mut events,
            &mut terminal,
        )
        .unwrap();

        assert!(launched.app.should_quit);
        assert_eq!(launched.app.notices.len(), 1);
        // The screen left behind is the one drawn before `q`: damaged notice gone, tools notice kept.
        let width = 60;
        let row = |text: &str| format!("{text:<width$}");
        let buffer = terminal.backend().buffer();
        let symbols: Vec<String> = (0..9)
            .map(|y| (0..width).map(|x| buffer[(x as u16, y)].symbol()).collect())
            .collect();
        assert_eq!(
            symbols,
            [
                row(""),
                row(""),
                row("                   Add a project to begin"),
                row(""),
                row(""),
                row(""),
                row("⚠ Antigravity (agy) not found: sessions using Antigravity"),
                row("  cannot be created; install it and restart oxherd"),
                row(" BROWSE  ? Help  a Add project  i Diagnostics  s Settings  q"),
            ]
        );
        // Every style is a pair of the palette of the resolved theme (no COLORFGBG here: dark).
        let pairs = launched.app.theme.palette().pairs();
        assert!(buffer.content().iter().all(|cell| {
            pairs
                .iter()
                .any(|pair| (cell.fg, cell.bg) == (pair.fg, pair.bg))
        }));
        // A relaunch after the guard is released sees the replacement state: no notice.
        drop(launched);
        let again = run_launch(&machine.env, &fixed_clock_deps()).unwrap();
        assert_eq!(again.app.notices.len(), 1);
        assert_eq!(again.app.notices[0].kind, NoticeKind::MissingTools);
    }

    // ---- the theme at launch (feature 014, US2) ----

    use crate::settings::ThemeChoice;
    use crate::ui::theme::Theme;

    /// A version-9 state file holding only the theme `theme`.
    fn state_with_theme(theme: &str) -> String {
        format!(
            "{{\n  \"version\": 10,\n  \"next_project_id\": 1,\n  \"projects\": [],\n  \"next_session_id\": 1,\n  \"sessions\": [],\n  \"settings\": {{\n    \"theme\": \"{theme}\",\n    \"mouse_enabled\": true,\n    \"bell_enabled\": true,\n    \"animation\": true,\n    \"default_tool\": null,\n    \"default_isolation\": true,\n    \"session_limit\": 10\n  }}\n}}\n"
        )
    }

    /// Launches on `machine` with `COLORFGBG` set to `colorfgbg` when it is `Some`.
    fn launch_with_colorfgbg(machine: &mut Machine, colorfgbg: Option<&str>) -> Launched {
        if let Some(value) = colorfgbg {
            machine
                .env
                .agent_env
                .push(("COLORFGBG".into(), value.into()));
        }
        run_launch(&machine.env, &fixed_clock_deps()).unwrap()
    }

    #[test]
    fn first_run_theme_is_system() {
        let launched = launch_with_colorfgbg(&mut Machine::new(&["claude"]), None);
        assert_eq!(launched.app.settings.theme, ThemeChoice::System);
        // No signal: system draws dark.
        assert_eq!(launched.app.theme, Theme::Dark);
    }

    #[test]
    fn system_theme_follows_colorfgbg_at_launch() {
        for (value, expected) in [
            (Some("0;15"), Theme::Light),
            (Some("15;0"), Theme::Dark),
            (Some("default"), Theme::Dark),
            (None, Theme::Dark),
        ] {
            let launched = launch_with_colorfgbg(&mut Machine::new(&["claude"]), value);
            assert_eq!(
                launched.app.settings.theme,
                ThemeChoice::System,
                "{value:?}"
            );
            assert_eq!(launched.app.theme, expected, "{value:?}");
        }
    }

    #[test]
    fn a_saved_light_or_dark_theme_ignores_colorfgbg() {
        for (saved, colorfgbg, expected) in [
            ("light", "15;0", Theme::Light),
            ("dark", "0;15", Theme::Dark),
        ] {
            let mut machine = Machine::new(&["claude"]);
            write_state(&machine, state_with_theme(saved).as_bytes());
            let launched = launch_with_colorfgbg(&mut machine, Some(colorfgbg));
            assert_eq!(launched.app.theme, expected, "{saved}");
        }
    }

    #[test]
    fn launch_never_saves_the_resolved_theme() {
        let mut machine = Machine::new(&["claude"]);
        let bytes = state_with_theme("system");
        write_state(&machine, bytes.as_bytes());
        let launched = launch_with_colorfgbg(&mut machine, Some("0;15"));
        assert_eq!(launched.app.theme, Theme::Light);
        let on_disk = fs::read(&launched.location.state_file).unwrap();
        assert_eq!(on_disk, bytes.as_bytes());
    }

    // ---- step 5b: reconciling recorded sessions with the host ----

    use crate::session_host::fake::{HostCall, ScriptedHost, listing, listing_named, unknown};
    use crate::sessions::{SessionId, SessionStatus};

    thread_local! {
        /// The host `scripted_host` hands to the launch on this thread.
        static HOST: RefCell<ScriptedHost> = RefCell::new(ScriptedHost::new());
    }

    fn scripted_host(_: HostSetup) -> Box<dyn SessionGateway> {
        Box::new(HOST.with(|host| host.borrow().clone()))
    }

    /// A launch whose host answers `answers` in order and whose saves are recorded.
    fn reconcile_deps(
        answers: impl IntoIterator<Item = Liveness>,
        failure: Option<bool>,
    ) -> (LaunchDeps, ScriptedHost) {
        let host = ScriptedHost::new();
        host.script_liveness(answers);
        HOST.with(|cell| *cell.borrow_mut() = host.clone());
        let deps = LaunchDeps {
            host: scripted_host,
            ..recording_deps(failure)
        };
        (deps, host)
    }

    /// Writes a v3 state with one project and a session per `(id, status)`.
    fn state_with_sessions(machine: &Machine, statuses: &[(u64, &str)]) {
        let sessions: Vec<String> = statuses
            .iter()
            .map(|(id, status)| {
                format!(
                    r#"{{"id":{id},"project_id":1,"name":"s{id}","tool":"claude","isolated":false,"handle":"oxherd-{id}","status":"{status}","created_at":1797239287}}"#
                )
            })
            .collect();
        let next = statuses.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1;
        let path = machine.home().join("api");
        fs::create_dir(&path).unwrap();
        let state = format!(
            r#"{{"version":3,"next_project_id":2,"projects":[{{"id":1,"name":"api","path":"{}","repository":false,"folded":false}}],"next_session_id":{next},"sessions":[{}]}}"#,
            path.display(),
            sessions.join(",")
        );
        write_state(machine, state.as_bytes());
    }

    fn status_of(launched: &Launched, id: u64) -> SessionStatus {
        launched.app.sessions.get(SessionId(id)).unwrap().status
    }

    fn notice_kinds(launched: &Launched) -> Vec<NoticeKind> {
        launched.app.notices.iter().map(|n| n.kind).collect()
    }

    #[test]
    fn an_absent_or_dead_handle_becomes_exited_with_one_write() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working"), (2, "working"), (3, "working")]);
        let (deps, host) = reconcile_deps([listing(&[(1, 7, false), (3, 9, true)])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(status_of(&launched, 1), SessionStatus::Working);
        assert_eq!(status_of(&launched, 2), SessionStatus::Exited);
        assert_eq!(status_of(&launched, 3), SessionStatus::Exited);
        let saved = saves();
        assert_eq!(saved.len(), 1);
        assert_eq!(SessionList::from(&saved[0]), launched.app.sessions);
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn ended_sessions_of_every_live_status_become_exited_since_launch_time() {
        let machine = both_tools();
        state_with_sessions(
            &machine,
            &[
                (1, "starting"),
                (2, "working"),
                (3, "waiting"),
                (4, "idle"),
                (5, "exited"),
            ],
        );
        let (deps, host) = reconcile_deps([listing(&[(3, 9, false)])], None);
        let deps = LaunchDeps {
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_999))),
            ..deps
        };

        let launched = run_launch(&machine.env, &deps).unwrap();

        let shown = |id| {
            let session = launched.app.sessions.get(SessionId(id)).unwrap();
            (session.status, session.status_since)
        };
        assert_eq!(shown(1), (SessionStatus::Exited, Some(1_797_239_999)));
        assert_eq!(shown(2), (SessionStatus::Exited, Some(1_797_239_999)));
        assert_eq!(shown(3), (SessionStatus::Waiting, None));
        assert_eq!(shown(4), (SessionStatus::Exited, Some(1_797_239_999)));
        // Already Exited: untouched.
        assert_eq!(shown(5), (SessionStatus::Exited, None));
        // Every listed session belongs to a record: no Unassigned group.
        assert!(launched.app.unassigned.rows().is_empty());
        // One reconciliation write holds every change.
        let saved = saves();
        assert_eq!(saved.len(), 1);
        assert_eq!(SessionList::from(&saved[0]), launched.app.sessions);
        assert_eq!(host.calls(), [HostCall::Liveness]);
    }

    #[test]
    fn nothing_changed_means_no_write() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working"), (2, "exited")]);
        let (deps, _) = reconcile_deps([listing(&[(1, 7, false)])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(saves().is_empty());
        assert_eq!(status_of(&launched, 1), SessionStatus::Working);
        assert_eq!(status_of(&launched, 2), SessionStatus::Exited);
    }

    #[test]
    fn no_server_turns_every_working_session_exited() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working"), (2, "working"), (3, "exited")]);
        let (deps, _) = reconcile_deps([Liveness::NoServer], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        for id in [1, 2, 3] {
            assert_eq!(status_of(&launched, id), SessionStatus::Exited);
        }
        assert_eq!(saves().len(), 1);
    }

    #[test]
    fn an_unknown_answer_keeps_every_status_and_raises_one_host_query_notice() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working")]);
        let (deps, _) = reconcile_deps([unknown("timed out after 2s")], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(status_of(&launched, 1), SessionStatus::Working);
        assert!(saves().is_empty());
        assert_eq!(notice_kinds(&launched), [NoticeKind::HostQuery]);
        assert_eq!(
            launched.app.notices[0].lines.last().unwrap(),
            "timed out after 2s"
        );
    }

    #[test]
    fn a_failed_write_keeps_the_statuses_and_raises_the_save_notice() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working")]);
        let (deps, _) = reconcile_deps([listing(&[])], Some(false));

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(status_of(&launched, 1), SessionStatus::Exited);
        assert_eq!(notice_kinds(&launched), [NoticeKind::StateWrite]);
        let state_file = launched.location.state_file.display();
        let dir = launched.location.dir.display();
        assert_eq!(
            launched.app.notices[0].lines,
            [
                format!(
                    "Could not save session statuses to {state_file}. The new statuses are shown, but saved state was left unchanged; they are saved with the next change. Free disk space or fix permissions on {dir}."
                ),
                "Disk full".to_string(),
                "second line".to_string(),
            ]
        );
    }

    #[test]
    fn the_host_is_asked_once_even_when_no_session_is_live() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "exited")]);
        let (deps, host) = reconcile_deps([listing(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(saves().is_empty());
        assert_eq!(status_of(&launched, 1), SessionStatus::Exited);
    }

    #[test]
    fn an_unmatched_listed_handle_is_shown_but_never_saved() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working")]);
        let (deps, host) = reconcile_deps([listing(&[(1, 7, false), (9, 8, false)])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(saves().is_empty());
        assert_eq!(launched.app.sessions.sessions.len(), 1);
        assert_eq!(unassigned_names(&launched), ["oxherd-9"]);
        assert_eq!(host.calls(), [HostCall::Liveness]);
    }

    #[test]
    fn the_host_watch_starts_armed_only_with_a_live_listing() {
        let armed = |answer: Liveness, states: &[(u64, &str)]| {
            let machine = both_tools();
            state_with_sessions(&machine, states);
            let (deps, _host) = reconcile_deps([answer], None);
            run_launch(&machine.env, &deps)
                .unwrap()
                .app
                .host_watch
                .live_at_last_check
        };
        // A live record still listed, or only an Unassigned session.
        assert!(armed(listing(&[(1, 7, false)]), &[(1, "working")]));
        assert!(armed(
            listing_named(&[("scratch", 8, false, None)]),
            &[(1, "exited")]
        ));
        // An empty listing, a record that ended, no server, and a failed query arm nothing.
        assert!(!armed(listing(&[]), &[(1, "working")]));
        assert!(!armed(Liveness::NoServer, &[(1, "working")]));
        assert!(!armed(unknown("timed out"), &[(1, "working")]));
    }

    #[test]
    fn launch_records_its_time_and_the_records_found_alive() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working"), (2, "idle"), (3, "waiting")]);
        // 1 is listed alive, 2 has a dead pane, 3 is not listed.
        let (deps, _host) = reconcile_deps([listing(&[(1, 7, false), (2, 8, true)])], None);
        let launched = run_launch(&machine.env, &deps).unwrap();
        assert_eq!(launched.app.found_at_launch, BTreeSet::from([SessionId(1)]));
        assert_ne!(launched.app.launched_at, 0);
    }

    #[test]
    fn launch_builds_the_feed_from_its_time_and_the_settings_and_nobody_is_attached() {
        let machine = both_tools();
        let (deps, _host) = reconcile_deps([listing(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        let feed = &launched.app.feed;
        assert_ne!(launched.app.launched_at, 0);
        assert_eq!(feed.ledger.since, launched.app.launched_at);
        assert_eq!(feed.heartbeat_due, Some(launched.app.launched_at + 15 * 60));
        assert!(feed.queue.is_empty());
        assert!(feed.waiting_seen.is_empty());
        assert!(!launched.app.main_attached);
    }

    // ---- step 5b: discovery of sessions no record claims ----

    /// The host names of the Unassigned rows, in display order.
    fn unassigned_names(launched: &Launched) -> Vec<String> {
        launched
            .app
            .unassigned
            .rows()
            .iter()
            .map(|row| row.handle.as_str().to_string())
            .collect()
    }

    #[test]
    fn launch_lists_running_unmatched_sessions() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working")]);
        let (deps, host) = reconcile_deps(
            [listing_named(&[
                ("oxherd-1", 7, false, None),
                ("scratch", 8, false, None),
                ("oxherd-10", 9, false, None),
                ("oxherd-2", 10, false, None),
                ("gone", 11, true, None),
            ])],
            None,
        );
        let deps = LaunchDeps {
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_999))),
            ..deps
        };

        let launched = run_launch(&machine.env, &deps).unwrap();

        // Natural order; a dead pane is listed too, as an Exited row (E-16).
        assert_eq!(
            unassigned_names(&launched),
            ["gone", "oxherd-2", "oxherd-10", "scratch"]
        );
        for row in launched.app.unassigned.rows() {
            let status = if row.handle.as_str() == "gone" {
                SessionStatus::Exited
            } else {
                SessionStatus::Working
            };
            assert_eq!(row.status, status, "{}", row.handle.as_str());
            assert_eq!(row.since, 1_797_239_999);
        }
        // Discovery asks once, sends nothing, and saves nothing.
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(saves().is_empty());
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn newer_state_lists_no_unassigned() {
        let machine = both_tools();
        write_state(&machine, b"{\"version\":18}");
        let (deps, host) = reconcile_deps([listing_named(&[("scratch", 8, false, None)])], None);

        let err = run_launch(&machine.env, &deps).unwrap_err();

        assert!(
            matches!(err, LaunchError::StateFromNewerVersion { found: 18, .. }),
            "{err:?}"
        );
        // The launch stopped before it asked the host, and the file is as it was.
        assert!(host.calls().is_empty());
        assert_untouched(&machine, b"{\"version\":18}");
    }

    #[test]
    fn recorded_and_unmatched_shown_once_each() {
        let machine = both_tools();
        // A record of any status claims its handle: `oxherd-2` is Exited but still listed running.
        state_with_sessions(&machine, &[(1, "working"), (2, "exited")]);
        let (deps, _) = reconcile_deps(
            [listing_named(&[
                ("oxherd-1", 7, false, None),
                ("oxherd-2", 8, false, None),
                ("scratch", 9, false, None),
            ])],
            None,
        );

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(unassigned_names(&launched), ["scratch"]);
        assert_eq!(status_of(&launched, 1), SessionStatus::Working);
        assert_eq!(status_of(&launched, 2), SessionStatus::Exited);
        let rows = launched.app.visible_rows();
        assert_eq!(rows.len(), 4, "{rows:?}");
    }

    #[test]
    fn a_failed_query_lists_nothing_and_raises_one_notice_with_no_record_live() {
        let machine = both_tools();
        let (deps, _) = reconcile_deps([unknown("timed out after 2s")], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(launched.app.unassigned.rows().is_empty());
        assert_eq!(notice_kinds(&launched), [NoticeKind::HostQuery]);
    }

    #[test]
    fn the_recheck_write_and_the_reconcile_write_are_separate_and_whole() {
        let machine = both_tools();
        state_with_sessions(&machine, &[(1, "working")]);
        fs::create_dir_all(machine.home().join("api").join(".git")).unwrap();
        let (deps, _) = reconcile_deps([listing(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        let saved = saves();
        assert_eq!(saved.len(), 2);
        // The second write carries the rechecked flag and the new status together.
        assert_eq!(ProjectList::from(&saved[1]), launched.app.projects);
        assert!(launched.app.projects.projects[0].repository);
        assert_eq!(SessionList::from(&saved[1]), launched.app.sessions);
    }

    // ---- the main session at launch (feature 023, MS-06) ----

    use crate::main_session::MainSession;
    use crate::sessions::ToolId;
    use crate::store::StoredMain;
    use crate::ui::{ListRow, MainOrigin, MainStart};

    fn main_alive() -> Liveness {
        listing_named(&[("oxherd-main", 4242, false, None)])
    }

    fn main_dead() -> Liveness {
        listing_named(&[("oxherd-main", 4242, true, None)])
    }

    /// Writes a version-16 state with no project, the given record and the setting.
    fn write_main_state(machine: &Machine, record: Option<StoredMain>, enabled: bool) {
        let mut state = crate::store::SavedState {
            main_session: record,
            ..crate::store::SavedState::default()
        };
        state.settings.main_session = enabled;
        write_state(machine, serde_json::to_string(&state).unwrap().as_bytes());
    }

    fn stored(tool: &str, status: &str, created_at: u64) -> StoredMain {
        StoredMain {
            tool: tool.to_string(),
            status: status.to_string(),
            status_since: Some(created_at),
            created_at,
        }
    }

    #[test]
    fn a_running_main_session_is_reused_as_starting_and_gets_its_record() {
        let machine = both_tools();
        let (deps, host) = reconcile_deps([main_alive()], None);
        let deps = LaunchDeps {
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_999))),
            ..deps
        };

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(
            launched.app.main,
            Some(MainSession {
                tool: ToolId::ClaudeCode,
                status: SessionStatus::Starting,
                status_since: Some(1_797_239_999),
                created_at: 1_797_239_999,
            })
        );
        assert_eq!(launched.app.main_start, None);
        // The host is asked once, and neither created from nor removed.
        assert_eq!(host.calls(), [HostCall::Liveness]);
        // The record was missing: one write holds it (C-27).
        let saved = saves();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            saved[0].main_session,
            Some(stored("claude", "starting", 1_797_239_999))
        );
        // Never Unassigned, and it counts as live for the host watch.
        assert!(launched.app.unassigned.rows().is_empty());
        assert!(launched.app.host_watch.live_at_last_check);
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn a_running_main_session_with_a_record_keeps_its_tool_and_writes_nothing() {
        let machine = both_tools();
        write_main_state(&machine, Some(stored("antigravity", "idle", 77)), true);
        let (deps, _) = reconcile_deps([main_alive()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        let main = launched.app.main.unwrap();
        assert_eq!(main.tool, ToolId::Antigravity);
        assert_eq!(main.status, SessionStatus::Starting);
        assert_eq!(main.created_at, 77);
        assert!(saves().is_empty());
    }

    #[test]
    fn a_launch_with_no_main_session_plans_one_create_and_does_not_call_the_host() {
        let machine = both_tools();
        let (deps, host) = reconcile_deps([listing_named(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.main, None);
        assert_eq!(
            launched.app.main_start,
            Some(MainStart {
                origin: MainOrigin::Launch,
                replace: false
            })
        );
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(host.create_requests().is_empty());
        assert!(saves().is_empty());
        assert!(launched.app.notices.is_empty());
    }

    #[test]
    fn a_launch_on_a_version_14_state_shows_no_loss_notice_and_plans_the_main_session() {
        let machine = both_tools();
        let path = machine.home().join("api");
        fs::create_dir(&path).unwrap();
        let mut value = serde_json::to_value(crate::store::SavedState::default()).unwrap();
        value["version"] = 14.into();
        value["next_project_id"] = 2.into();
        value["projects"] = serde_json::json!([{
            "id": 1,
            "name": "api",
            "path": path.display().to_string(),
            "repository": false,
            "folded": false
        }]);
        value.as_object_mut().unwrap().remove("main_session");
        value["settings"]
            .as_object_mut()
            .unwrap()
            .remove("main_session");
        let text = serde_json::to_string_pretty(&value).unwrap();
        write_state(&machine, text.as_bytes());
        let (deps, host) = reconcile_deps([listing_named(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        // Nothing is lost and nothing is reported: the project is there, the setting loads on, and
        // the create of Main is planned for the first frame.
        assert!(
            launched.app.notices.is_empty(),
            "{:?}",
            launched.app.notices
        );
        assert_eq!(launched.app.projects.projects.len(), 1);
        assert_eq!(launched.app.projects.projects[0].name, "api");
        assert!(launched.app.settings.main_session);
        assert_eq!(launched.app.main, None);
        assert_eq!(
            launched.app.main_start,
            Some(MainStart {
                origin: MainOrigin::Launch,
                replace: false
            })
        );
        assert_eq!(host.calls(), [HostCall::Liveness]);
        // The load writes nothing: the version-14 file stays as it was until the first save.
        assert!(saves().is_empty());
        assert_eq!(
            fs::read(machine.state_dir().join("state.json")).unwrap(),
            text.as_bytes()
        );
    }

    #[test]
    fn a_dead_main_pane_is_planned_to_be_replaced() {
        let machine = both_tools();
        let (deps, host) = reconcile_deps([main_dead()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.main, None);
        assert_eq!(
            launched.app.main_start,
            Some(MainStart {
                origin: MainOrigin::Launch,
                replace: true
            })
        );
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(launched.app.unassigned.rows().is_empty());
    }

    #[test]
    fn an_unknown_host_answer_plans_no_main_session_and_adds_no_notice() {
        let machine = both_tools();
        let (deps, _) = reconcile_deps([unknown("timed out after 2s")], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert_eq!(notice_kinds(&launched), [NoticeKind::HostQuery]);
    }

    #[test]
    fn with_no_tool_installed_the_one_notice_says_that_no_main_session_is_started() {
        let machine = Machine::new(&[]);
        let (deps, host) = reconcile_deps([main_alive()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert_eq!(notice_kinds(&launched), [NoticeKind::MissingTools]);
        assert!(
            launched.app.notices[0].lines[0].contains("and no main session is started"),
            "{:?}",
            launched.app.notices[0].lines
        );
        // A live `oxherd-main` is left alone, and it is not listed as Unassigned (P-A3).
        assert!(launched.app.unassigned.rows().is_empty());
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(saves().is_empty());
    }

    #[test]
    fn with_a_tool_missing_the_notice_keeps_its_text() {
        let machine = Machine::new(&["claude"]);
        let (deps, _) = reconcile_deps([listing_named(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(notice_kinds(&launched), [NoticeKind::MissingTools]);
        assert!(!launched.app.notices[0].lines[0].contains("main session"));
    }

    #[test]
    fn with_the_setting_off_nothing_is_planned_and_a_live_session_is_told_once() {
        let machine = both_tools();
        write_main_state(&machine, Some(stored("claude", "idle", 5)), false);
        let (deps, host) = reconcile_deps([main_alive()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert_eq!(notice_kinds(&launched), [NoticeKind::MainSession]);
        assert!(launched.app.unassigned.rows().is_empty());
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(saves().is_empty());

        let machine = both_tools();
        write_main_state(&machine, None, false);
        let (deps, _) = reconcile_deps([listing_named(&[])], None);
        let launched = run_launch(&machine.env, &deps).unwrap();
        assert!(launched.app.notices.is_empty());
        assert_eq!(launched.app.main_start, None);
    }

    #[test]
    fn with_the_setting_off_and_a_live_session_the_one_notice_is_m_main_live_off() {
        let machine = both_tools();
        write_main_state(&machine, Some(stored("claude", "idle", 5)), false);
        let (deps, host) = reconcile_deps([main_alive()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(launched.app.notices, [Notice::main_live_while_off()]);
        // The pane is not stopped, not created again, and not an Unassigned row.
        assert_eq!(host.calls(), [HostCall::Liveness]);
        assert!(host.create_requests().is_empty());
        assert!(launched.app.unassigned.rows().is_empty());
        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert!(!launched.app.display_rows().contains(&ListRow::Main));
    }

    #[test]
    fn with_the_setting_off_a_live_session_leaves_the_record_unchanged_and_writes_nothing() {
        let machine = both_tools();
        write_main_state(&machine, Some(stored("claude", "idle", 5)), false);
        let before = fs::read(machine.state_dir().join("state.json")).unwrap();
        let (deps, _) = reconcile_deps([main_alive()], None);

        run_launch(&machine.env, &deps).unwrap();

        assert!(saves().is_empty());
        assert_eq!(
            fs::read(machine.state_dir().join("state.json")).unwrap(),
            before
        );
    }

    #[test]
    fn with_the_setting_off_an_ended_pane_gives_no_notice_and_no_row() {
        let machine = both_tools();
        write_main_state(&machine, Some(stored("claude", "idle", 5)), false);
        let (deps, host) = reconcile_deps([main_dead()], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(launched.app.notices.is_empty());
        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert!(launched.app.unassigned.rows().is_empty());
        assert!(host.create_requests().is_empty());
        assert_eq!(host.calls(), [HostCall::Liveness]);
    }

    #[test]
    fn with_the_setting_off_and_no_session_nothing_is_created_and_no_notice_is_raised() {
        let machine = both_tools();
        write_main_state(&machine, None, false);
        let (deps, host) = reconcile_deps([listing_named(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert!(launched.app.notices.is_empty());
        assert_eq!(launched.app.main, None);
        assert_eq!(launched.app.main_start, None);
        assert!(host.create_requests().is_empty());
        assert!(!launched.app.display_rows().contains(&ListRow::Main));
    }

    #[test]
    fn turning_the_setting_on_again_and_launching_creates_main() {
        let machine = both_tools();
        write_main_state(&machine, None, false);
        let (deps, _) = reconcile_deps([listing_named(&[])], None);
        let off = run_launch(&machine.env, &deps).unwrap();
        assert_eq!(off.app.main_start, None);
        // The first launch holds the lock of the state directory until it is dropped.
        drop(off);

        write_main_state(&machine, None, true);
        let (deps, _) = reconcile_deps([listing_named(&[])], None);
        let on = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(
            on.app.main_start,
            Some(MainStart {
                origin: MainOrigin::Launch,
                replace: false
            })
        );
        assert!(on.app.notices.is_empty());
    }

    #[test]
    fn a_status_write_at_launch_keeps_the_main_record() {
        let machine = both_tools();
        let path = machine.home().join("api");
        fs::create_dir(&path).unwrap();
        // A session record that the host does not show: its status is written at launch.
        let mut state = crate::store::SavedState {
            main_session: Some(stored("claude", "idle", 9)),
            ..crate::store::SavedState::default()
        };
        state.settings.main_session = false;
        let mut json = serde_json::to_value(&state).unwrap();
        json["next_project_id"] = 2.into();
        json["projects"] = serde_json::json!([{"id": 1, "name": "api", "path": path,
            "repository": false, "folded": false}]);
        json["next_session_id"] = 2.into();
        json["sessions"] = serde_json::json!([{"id": 1, "project_id": 1, "name": "s1",
            "tool": "claude", "isolated": false, "workspace": null, "handle": "oxherd-1",
            "status": "working", "status_since": null, "created_at": 5,
            "pending_prompt": null}]);
        write_state(&machine, json.to_string().as_bytes());
        let (deps, _) = reconcile_deps([listing_named(&[])], None);

        let launched = run_launch(&machine.env, &deps).unwrap();

        assert_eq!(status_of(&launched, 1), SessionStatus::Exited);
        let saved = saves();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].main_session, Some(stored("claude", "idle", 9)));
    }
}
