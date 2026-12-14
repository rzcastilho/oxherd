//! Ordered launch steps (FR-006).

use std::ffi::OsString;
use std::fmt::Debug;
use std::io::{self, IsTerminal};
use std::time::Duration;

use crate::adapters::{self, AgentTool, SUPPORTED_TOOLS, ToolPresence};
use crate::clock::{Clock, SystemClock};
use crate::error::LaunchError;
use crate::platform::{self, Os};
use crate::process::{ProcessRunner, StdProcessRunner};
use crate::session_host::{self, SessionHost, SessionHostStatus};
use crate::store::{self, InstanceGuard, StateLocation};
use crate::ui::{App, Notice};

/// Snapshot of the process environment, captured once in `main` and passed down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchEnv {
    /// `PATH`; unset means no executable is found.
    pub path: Option<OsString>,
    /// `HOME`; must be absolute and non-empty to resolve the state directory.
    pub home: Option<OsString>,
    /// `XDG_STATE_HOME`; Linux only, used when non-empty and absolute.
    pub xdg_state_home: Option<OsString>,
}

impl LaunchEnv {
    /// Read `PATH`, `HOME` and `XDG_STATE_HOME`, and nothing else. Only `main` calls this (R-01).
    pub fn from_process() -> Self {
        Self {
            path: std::env::var_os("PATH"),
            home: std::env::var_os("HOME"),
            xdg_state_home: std::env::var_os("XDG_STATE_HOME"),
        }
    }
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
}

impl Default for LaunchDeps {
    fn default() -> Self {
        Self {
            terminal: Box::new(StdTerminalProbe),
            runner: Box::new(StdProcessRunner::new()),
            probe_timeout: session_host::PROBE_TIMEOUT,
            tools: SUPPORTED_TOOLS,
            clock: Box::new(SystemClock),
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
/// check found, and the main screen to run.
#[derive(Debug)]
pub struct Launched {
    pub location: StateLocation,
    pub guard: InstanceGuard,
    pub environment: EnvironmentReport,
    pub app: App,
}

/// Run the launch steps in order and stop at the first failure (FR-006):
///
/// 1. probe the session host
/// 2. resolve and prepare the state directory
/// 3. acquire the instance guard
/// 4. require an interactive terminal
/// 5. load or create saved state
/// 6. detect agent tools
/// 7. open the main screen
///
/// Step 7 is the caller running [`crate::ui::run_main_screen`] on the returned `App`.
pub fn run_launch(env: &LaunchEnv, deps: &LaunchDeps) -> Result<Launched, LaunchError> {
    // Step 1: first, so that a missing session host leaves the disk untouched.
    let session_host =
        SessionHost::new(deps.runner.as_ref(), deps.probe_timeout).probe(env.path.as_deref());
    if let SessionHostStatus::Unavailable { reason, detail } = session_host {
        return Err(LaunchError::SessionHostUnavailable { reason, detail });
    }

    // Step 2.
    let dir = platform::state_dir_for(Os::current(), env)
        .map_err(|detail| LaunchError::StateDirUndetermined { detail })?;
    let location = StateLocation::new(dir);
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

    // Step 5: after the terminal check, so that a launch that stops there never reads saved state.
    let loaded = store::load_or_create(&location, deps.clock.as_ref())?;

    // Step 6: a missing tool is a notice on the main screen, not a failure.
    let tools = adapters::detect(deps.tools, env.path.as_deref());

    // Step 7 input: the damaged-state notice goes first, as on screen.
    let notices = loaded
        .damaged
        .iter()
        .map(Notice::damaged_state)
        .chain(Notice::missing_tools(&tools))
        .collect();
    let app = App::new(notices);
    Ok(Launched {
        location,
        guard,
        environment: EnvironmentReport {
            session_host,
            tools,
        },
        app,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::HostUnavailableReason;
    use crate::process::{RunError, ScriptedRunner};
    use crate::ui::NoticeKind;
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
            };
            fs::create_dir(tmp.path().join("home")).unwrap();
            Self { tmp, env }
        }

        fn state_dir(&self) -> std::path::PathBuf {
            platform::state_dir_for(Os::current(), &self.env).unwrap()
        }

        fn home(&self) -> std::path::PathBuf {
            self.tmp.path().join("home")
        }
    }

    fn deps_with(terminal: FixedTerminalProbe, runner: ScriptedRunner) -> LaunchDeps {
        LaunchDeps {
            terminal: Box::new(terminal),
            runner: Box::new(runner),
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
        Machine::new(&["claude", "antigravity"])
    }

    #[test]
    fn prepares_the_resolved_state_directory() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let expected = machine.state_dir();
        assert_eq!(launched.location.dir, expected);
        let mode = fs::metadata(&expected).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn interactive_launch_with_both_tools_builds_an_empty_main_screen() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        assert_eq!(launched.app, App::default());
        assert!(launched.app.notices.is_empty());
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
    fn from_process_reads_only_the_three_variables() {
        let env = LaunchEnv::from_process();
        assert_eq!(env.path, std::env::var_os("PATH"));
        assert_eq!(env.home, std::env::var_os("HOME"));
        assert_eq!(env.xdg_state_home, std::env::var_os("XDG_STATE_HOME"));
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
                program: bin.join(session_host::PROGRAM)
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
                ("antigravity", Some(bin.join("antigravity")))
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
        assert!(notices[0].lines[0].starts_with("Antigravity (antigravity) not found"));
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

    #[test]
    fn a_first_launch_creates_the_default_state() {
        let machine = both_tools();
        let launched = run_launch(&machine.env, &interactive()).unwrap();
        let state = fs::read_to_string(launched.location.state_file).unwrap();
        assert_eq!(state, "{\n  \"version\": 1\n}\n");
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
                "Saved state could not be read; defaults were loaded. Damaged copy kept at {}",
                machine.state_dir().join(DAMAGED_COPY).display()
            )
        );
    }

    #[test]
    fn a_state_from_a_newer_version_stops_launch_at_step_5() {
        let machine = both_tools();
        write_state(&machine, b"{\"version\":2}");

        let err = run_launch(&machine.env, &interactive()).unwrap_err();

        assert!(
            matches!(
                err,
                LaunchError::StateFromNewerVersion {
                    found: 2,
                    supported: 1,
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
        let location = StateLocation::new(machine.state_dir());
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
        let machine = Machine::new(&["claude"]);
        write_state(&machine, b"[]");
        let mut launched = run_launch(&machine.env, &fixed_clock_deps()).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(60, 9)).unwrap();

        // The first screen shows both notices; `x` dismisses the damaged one; `q` ends the run.
        let mut events = VecDeque::from([press(KeyCode::Char('x')), press(KeyCode::Char('q'))]);
        run(&mut launched.app, &mut events, &mut terminal).unwrap();

        assert!(launched.app.should_quit);
        assert_eq!(launched.app.notices.len(), 1);
        // The screen left behind is the one drawn before `q`: damaged notice gone, tools notice kept.
        let width = 60;
        let row = |text: &str| format!("{text:<width$}");
        terminal.backend().assert_buffer_lines([
            row(""),
            row(""),
            row("                   Add a project to begin"),
            row(""),
            row(""),
            row(""),
            row("Antigravity (antigravity) not found: sessions using"),
            row("Antigravity cannot be created; install it and restart oxherd"),
            row("q Quit"),
        ]);
        // A relaunch after the guard is released sees the replacement state: no notice.
        drop(launched);
        let again = run_launch(&machine.env, &fixed_clock_deps()).unwrap();
        assert_eq!(again.app.notices.len(), 1);
        assert_eq!(again.app.notices[0].kind, NoticeKind::MissingTools);
    }
}
