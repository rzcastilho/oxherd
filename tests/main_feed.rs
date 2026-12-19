#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The main session feed against a real throwaway tmux host (feature 024). Scenarios F1–F5 are
//! those of quickstart.md §3.
//!
//! Each test launches in this process on a private tmux server (one `HostGuard` socket per test),
//! in a temporary `HOME`, with a fake `claude` that draws the screen the test sets and records
//! every byte typed into its pane. The main session and the project session run the same fake:
//! the project session draws its own screen, and only the main session is ever typed into. The
//! fake does not turn bracketed paste on, so what it records is the pasted text plus the Enter.
//! The tests remove their server and folders on drop.
//!
//! A session name cannot hold shell characters (`validate_session_name`), so the characters of F2
//! ride in the other half of the label: the name of the project.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::projects::ProjectId;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::Selected;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use common::{
    HostGuard, TempEnv, canonical, fake_agent_screens_recording, key, launch_env, press, real_tmux,
    seed_sessions, serialized, set_screen, set_screen_of, type_text, wait_until_observed,
};

/// The locale of the user's terminal; tmux prints control characters as `_` to a client whose
/// environment names no UTF-8 locale.
const LOCALE: &str = "C.UTF-8";

/// A project name with the characters a shell would act on.
const SPECIAL: &str = "$(touch x); \"'";

/// One project in a temp home, a real private tmux host, a launched main screen, and the fake
/// `claude`. Fields drop in order: the launch first, then the host guard (which kills every
/// agent), then the environment.
struct Rig {
    launched: Launched,
    _guard: HostGuard,
    env: TempEnv,
    screens: PathBuf,
    /// Every byte any agent received, appended by the agent itself.
    out: PathBuf,
    /// The directory of the project.
    project_dir: PathBuf,
    /// The monotonic time of the first tick; later ticks follow the real clock from there.
    started: Instant,
    origin: Duration,
}

impl Rig {
    /// A rig whose project is shown as `project_name`, with the main session on or off. The main
    /// session draws an idle frame; the project session draws the working frame from its first
    /// screen on.
    fn new(project_name: &str, main_session: bool) -> Self {
        let env = if main_session {
            TempEnv::new().with_main_session()
        } else {
            TempEnv::new()
        };
        let guard = HostGuard::new();
        let project_dir = canonical(&{
            let dir = env.home().join("api");
            fs::create_dir_all(&dir).unwrap();
            dir
        });
        seed_sessions(
            &env,
            &[(1, project_name, project_dir.to_str().unwrap(), false, false)],
            &[],
        );
        // Both tools are installed, so the launch raises no missing-tools notice.
        env.fake_tool(common::ANTIGRAVITY.command);
        let out = env.root().join("agent-input");
        let screens = fake_agent_screens_recording(&env, "claude", &out, false);
        set_screen(&screens, "idle-empty");
        set_screen_of(&screens, 1, "working-thinking");
        let launched = launch(&env, &guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard: guard,
            env,
            screens,
            out,
            project_dir,
            started: Instant::now(),
            origin,
        }
    }

    fn tick(&mut self) {
        let now = self.origin + self.started.elapsed();
        serialized(|| self.launched.app.tick(now, &mut self.launched.services));
    }

    /// Ticks for about `seconds` seconds of the real clock.
    fn tick_for(&mut self, seconds: u64) {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            self.tick();
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// `n` on the project, the name `name` in place of the proposed one, and Enter.
    fn create(&mut self, name: &str) {
        self.launched.app.selected = Some(Selected::Project(ProjectId(1)));
        let app = &mut self.launched.app;
        let services = &mut self.launched.services;
        app.handle_event(&key('n'), services);
        for _ in 0..40 {
            app.handle_event(&press(KeyCode::Backspace, KeyModifiers::NONE), services);
        }
        type_text(app, services, name);
        serialized(|| app.handle_event(&press(KeyCode::Enter, KeyModifiers::NONE), services));
    }

    fn main_status(&self) -> Option<SessionStatus> {
        self.launched.app.main.map(|main| main.status)
    }

    fn session_status(&self) -> Option<SessionStatus> {
        self.launched
            .app
            .sessions
            .get(SessionId(1))
            .map(|session| session.status)
    }

    /// Ticks until the main session shows Idle.
    fn wait_for_main_idle(&mut self) {
        wait_until_observed(
            "the main session to show Idle",
            || {
                self.tick();
                self.main_status()
            },
            |status| *status == Some(SessionStatus::Idle),
        );
    }

    /// Ticks until the project session shows `status`.
    fn wait_for_session(&mut self, status: SessionStatus) {
        wait_until_observed(
            "the project session to show the status",
            || {
                self.tick();
                (self.session_status(), self.launched.app.notices.clone())
            },
            |(shown, _)| *shown == Some(status),
        );
    }

    /// The bytes the agents have received so far.
    fn received(&self) -> Vec<u8> {
        fs::read(&self.out).unwrap_or_default()
    }

    /// Ticks until `expected` bytes have arrived, then checks that they are exactly `expected`.
    fn wait_for_received(&mut self, expected: &str) {
        wait_until_observed(
            "Main to receive the message",
            || {
                self.tick();
                self.received()
            },
            |received| received.len() >= expected.len(),
        );
        assert_eq!(String::from_utf8(self.received()).unwrap(), expected);
    }

    /// Ticks until every project session of `ids` shows `status`.
    fn wait_for_sessions(&mut self, ids: &[u64], status: SessionStatus) {
        wait_until_observed(
            "the project sessions to show the status",
            || {
                self.tick();
                ids.iter()
                    .map(|&id| {
                        self.launched
                            .app
                            .sessions
                            .get(SessionId(id))
                            .map(|session| session.status)
                    })
                    .collect::<Vec<_>>()
            },
            |shown| shown.iter().all(|shown| *shown == Some(status)),
        );
    }

    /// Closes the manager and launches a new one over the same host, state and folders. The
    /// agents keep running in the host; only the memory of the manager is gone.
    fn relaunch(self) -> Self {
        let Self {
            launched,
            _guard,
            env,
            screens,
            out,
            project_dir,
            ..
        } = self;
        drop(launched);
        let launched = launch(&env, &_guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard,
            env,
            screens,
            out,
            project_dir,
            started: Instant::now(),
            origin,
        }
    }

    /// Every place a shell would have created `x` if it had run a part of a name.
    fn no_file_x(&self) {
        let folders = [
            self.project_dir.clone(),
            self.env.home(),
            self.env.root().to_path_buf(),
            self.launched.services.location.main.clone(),
        ];
        for folder in folders {
            assert!(!folder.join("x").exists(), "{}", folder.display());
        }
    }
}

/// `run_launch` in this process on the rig's directories and host socket.
fn launch(env: &TempEnv, guard: &HostGuard) -> Launched {
    let mut path_dirs = vec![env.bin()];
    path_dirs.extend(real_tmux().parent().map(Path::to_path_buf));
    path_dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    let path = std::env::join_paths(path_dirs).unwrap();
    let mut launch = launch_env(env, &env.home());
    launch.path = Some(path.clone());
    launch.agent_env = vec![
        (OsString::from("PATH"), path),
        (OsString::from("HOME"), env.home_value()),
        (OsString::from("LANG"), OsString::from(LOCALE)),
    ];
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        socket_name: guard.socket().to_string(),
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch, &deps)).unwrap()
}

/// F1, SC-001: Main is Idle and not attached, a project session goes from Working to Waiting, and
/// the pane of Main receives exactly the event line and one Enter, once.
#[test]
fn f1_one_event_line_and_one_enter_reach_an_idle_main() {
    let mut rig = Rig::new("api", true);
    rig.wait_for_main_idle();
    rig.create("alpha");
    rig.wait_for_session(SessionStatus::Working);
    assert!(rig.received().is_empty());

    set_screen_of(&rig.screens, 1, "waiting-question");

    rig.wait_for_received("[EVENT] api/alpha: working -> waiting\r");
    // Nothing follows: the line is sent once.
    rig.tick_for(3);
    assert_eq!(
        String::from_utf8(rig.received()).unwrap(),
        "[EVENT] api/alpha: working -> waiting\r"
    );
}

/// F2, SC-006: shell characters in a name reach the agent byte for byte, and no shell runs them.
#[test]
fn f2_shell_characters_in_a_name_are_recorded_byte_for_byte() {
    let mut rig = Rig::new(SPECIAL, true);
    rig.wait_for_main_idle();
    rig.create("alpha");
    rig.wait_for_session(SessionStatus::Working);

    set_screen_of(&rig.screens, 1, "waiting-question");

    rig.wait_for_received(&format!("[EVENT] {SPECIAL}/alpha: working -> waiting\r"));
    rig.tick_for(2);
    rig.no_file_x();
}

/// F4: with the main session off nothing is queued, nothing is typed into any pane, and no notice
/// is raised.
#[test]
fn f4_no_main_session_means_no_send_and_no_notice() {
    let mut rig = Rig::new("api", false);
    rig.create("alpha");
    rig.wait_for_session(SessionStatus::Working);

    set_screen_of(&rig.screens, 1, "waiting-question");
    rig.wait_for_session(SessionStatus::Waiting);
    rig.tick_for(4);

    assert!(rig.launched.app.main.is_none());
    assert!(rig.received().is_empty());
    assert!(
        rig.launched.app.notices.is_empty(),
        "{:?}",
        rig.launched.app.notices
    );
}

/// F3, SC-002: while the developer is attached to Main through the manager, three sessions go to
/// Waiting and nothing reaches Main; after the detach one message holds the three lines in row
/// order.
///
/// The attach itself is the flag `App.main_attached` that `perform_main` raises around its client:
/// a client of the private host needs a terminal that a test does not have. The flag is
/// proved to follow `perform_main` by `ui::main_feed_tests::attached_holds_then_one_message`.
#[test]
fn f3_attached_holds_every_line_then_one_message_after_the_detach() {
    let mut rig = Rig::new("api", true);
    rig.wait_for_main_idle();
    for id in [2, 3] {
        set_screen_of(&rig.screens, id, "working-thinking");
    }
    for name in ["alpha", "beta", "gamma"] {
        rig.create(name);
    }
    rig.wait_for_sessions(&[1, 2, 3], SessionStatus::Working);
    assert!(rig.received().is_empty());

    rig.launched.app.main_attached = true;
    for id in [1, 2, 3] {
        set_screen_of(&rig.screens, id, "waiting-question");
    }
    rig.wait_for_sessions(&[1, 2, 3], SessionStatus::Waiting);
    rig.tick_for(3);
    assert!(rig.received().is_empty());

    rig.launched.app.main_attached = false;

    // The text of the paste is the three lines in row order; the host types its line breaks as
    // Enter, and the message ends with one Enter.
    let lines = [
        "[EVENT] api/alpha: working -> waiting",
        "[EVENT] api/beta: working -> waiting",
        "[EVENT] api/gamma: working -> waiting",
    ];
    wait_until_observed(
        "Main to receive the message",
        || {
            rig.tick();
            rig.received()
        },
        |received| received.ends_with(b"gamma: working -> waiting\r"),
    );
    let received = String::from_utf8(rig.received()).unwrap();
    assert_eq!(
        received.replace('\r', "\n"),
        format!("{}\n", lines.join("\n"))
    );
    // Nothing follows: one message.
    rig.tick_for(3);
    assert_eq!(String::from_utf8(rig.received()).unwrap(), received);
}

/// F5, SC-009: lines are queued while Main is held, the manager is closed and launched again, and
/// nothing from before the restart ever reaches Main.
#[test]
fn f5_closing_the_manager_loses_the_queue() {
    let mut rig = Rig::new("api", true);
    rig.wait_for_main_idle();
    rig.create("alpha");
    rig.wait_for_session(SessionStatus::Working);

    rig.launched.app.main_attached = true;
    set_screen_of(&rig.screens, 1, "waiting-question");
    rig.wait_for_session(SessionStatus::Waiting);
    rig.tick_for(2);
    assert_eq!(rig.launched.app.feed.queue.len(), 1);
    assert!(rig.received().is_empty());

    let mut rig = rig.relaunch();
    rig.wait_for_main_idle();
    rig.tick_for(4);

    assert!(rig.launched.app.feed.queue.is_empty());
    assert!(rig.received().is_empty());
}
