#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The local activity log (feature 014, quickstart §3), in-process: `run_launch` through
//! `LaunchDeps::default()` on a real private tmux host (one `HostGuard` socket per test), a real
//! git repository in a temp folder, a fake `claude`, key events fed to the `App`, and the real
//! `activity.log` in a temp state directory.

mod common;

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::sessions::stop::SessionTiming;
use oxherd::sessions::{SessionId, SessionStatus};
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};
use serde_json::Value;

use common::{
    CLAUDE_CODE, HostGuard, IsolatedRig, TempEnv, canonical, fake_agent_screens_recording,
    git_output, key, launch_env, press, real_tmux, render_lines, sample_body, seed_sessions,
    serialized, set_screen_text, state_dir, type_text, wait_until_observed,
};

/// Polls fast, so a test that ticks the app does not wait seconds for the first listing.
fn fast() -> SessionTiming {
    SessionTiming {
        poll: Duration::from_millis(20),
        ..SessionTiming::default()
    }
}

/// Replaces the proposed name `session-1` in the open form.
fn type_name(rig: &mut IsolatedRig, name: &str) {
    for _ in 0.."session-1".len() {
        rig.press_code(KeyCode::Backspace);
    }
    for c in name.chars() {
        rig.press_char(c);
    }
}

/// Every line of `<state dir>/activity.log`, parsed as JSON.
fn log_lines(rig: &IsolatedRig) -> Vec<Value> {
    let file = fs::File::open(state_dir(&rig.env).join("activity.log")).unwrap();
    BufReader::new(file)
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect()
}

fn text<'a>(line: &'a Value, field: &str) -> &'a str {
    line[field].as_str().unwrap_or_else(|| {
        panic!("no text field `{field}` in {line}");
    })
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ` (FR-009).
fn is_rfc3339_millis(time: &str) -> bool {
    let shape = b"dddd-dd-ddTdd:dd:dd.dddZ";
    time.len() == shape.len()
        && time.bytes().zip(shape).all(|(byte, shape)| match shape {
            b'd' => byte.is_ascii_digit(),
            other => byte == *other,
        })
}

/// Replaces the fake `claude` of `rig` with one that draws the ready screen of Claude Code once
/// and then waits, so the row leaves Starting.
fn ready_agent(rig: &IsolatedRig) {
    let screen = rig.env.root().join("ready-screen");
    fs::write(&screen, sample_body("idle-empty")).unwrap();
    rig.write_agent(&format!(
        "printf '\\033[H\\033[2J'\ncat '{}'\nexec sleep 600\n",
        screen.display()
    ));
}

/// Ticks the app for `span` of real time, as the run loop does.
fn tick_for(rig: &mut IsolatedRig, span: Duration) {
    let start = Instant::now();
    while start.elapsed() < span {
        let now = rig.launched.services.timer.now();
        serialized(|| rig.launched.app.tick(now, &mut rig.launched.services));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn status_of(rig: &IsolatedRig, id: u64) -> Option<SessionStatus> {
    rig.launched
        .app
        .sessions
        .get(SessionId(id))
        .map(|session| session.status)
}

/// Quickstart scenario A: an isolated session is created, stopped, and deleted.
#[test]
fn create_stop_delete_isolated_session_logs_each_action_in_order() {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    ready_agent(&rig);
    let workspace = rig.workspace_path("fix-login");
    let branch = rig.branch("fix-login");

    rig.open_form();
    type_name(&mut rig, "fix-login");
    rig.confirm();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    rig.tick_until("a displayed status other than Starting", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status != SessionStatus::Starting)
    });

    rig.press_char('S');
    rig.press_char('y');
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
    assert_eq!(status_of(&rig, 1), Some(SessionStatus::Exited));

    rig.press_char('X');
    rig.press_char('y');
    rig.tick_until("the session to leave the list", |app| {
        app.sessions.get(SessionId(1)).is_none()
    });
    assert!(!workspace.exists());

    let lines = log_lines(&rig);
    for line in &lines {
        assert!(is_rfc3339_millis(text(line, "time")), "{line}");
        text(line, "kind");
        text(line, "session");
    }
    let acted: Vec<&Value> = lines
        .iter()
        .filter(|line| !matches!(text(line, "kind"), "status_changed" | "error"))
        .collect();
    let kinds: Vec<&str> = acted.iter().map(|line| text(line, "kind")).collect();
    assert_eq!(
        kinds,
        [
            "workspace_created",
            "session_created",
            "session_stopped",
            "session_deleted",
            "workspace_removed",
        ]
    );
    for line in &acted {
        assert_eq!(text(line, "session"), "fix-login", "{line}");
    }
    assert_eq!(text(acted[0], "branch"), branch);
    assert_eq!(text(acted[0], "path"), workspace.to_str().unwrap());
    assert_eq!(text(acted[1], "tool"), "claude");
    assert_eq!(text(acted[1], "project"), "api");
    assert_eq!(text(acted[3], "workspace"), "removed");
    assert_eq!(text(acted[3], "branch"), branch);
    assert_eq!(text(acted[4], "branch"), branch);

    // Unfiltered, the status changes of scenario A sit between the actions: from Starting before
    // the stop, and to Exited after it.
    let mut groups: Vec<(&str, Vec<&Value>)> = Vec::new();
    for line in &lines {
        let kind = text(line, "kind");
        match groups.last_mut() {
            Some((last, run)) if *last == kind && kind == "status_changed" => run.push(line),
            _ => groups.push((kind, vec![line])),
        }
    }
    let order: Vec<&str> = groups.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        order,
        [
            "workspace_created",
            "session_created",
            "status_changed",
            "session_stopped",
            "status_changed",
            "session_deleted",
            "workspace_removed",
        ],
        "{lines:#?}"
    );
    let before_stop = &groups[2].1;
    assert_eq!(text(before_stop[0], "from"), "starting");
    let after_stop = &groups[4].1;
    assert_eq!(text(after_stop[after_stop.len() - 1], "to"), "exited");
    // Each change starts where the one before ended, and `from` is never `to`.
    let changes: Vec<&Value> = lines
        .iter()
        .filter(|line| text(line, "kind") == "status_changed")
        .collect();
    for pair in changes.windows(2) {
        assert_eq!(text(pair[0], "to"), text(pair[1], "from"), "{pair:?}");
    }
    for change in changes {
        assert_ne!(text(change, "from"), text(change, "to"), "{change}");
        assert_eq!(text(change, "project"), "api");
    }
}

/// Quickstart scenario C.2: git refuses to delete the branch, and its own message is logged.
#[test]
fn failed_branch_deletion_logs_gits_message() {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    let workspace = rig.workspace_path("fix-login");
    let branch = rig.branch("fix-login");

    rig.open_form();
    type_name(&mut rig, "fix-login");
    rig.confirm();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    rig.press_char('S');
    rig.press_char('y');
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });

    // The folder is gone and unregistered, and a second worktree holds the branch.
    fs::remove_dir_all(&workspace).unwrap();
    git_output(&rig.project, &["worktree", "prune"]);
    let second = workspace.with_file_name("second");
    git_output(
        &rig.project,
        &[
            "worktree",
            "add",
            "-q",
            &second.display().to_string(),
            &branch,
        ],
    );

    rig.press_char('X');
    rig.press_char('y');
    rig.tick_until("the session to leave the list", |app| {
        app.sessions.get(SessionId(1)).is_none()
    });

    // What git says when it is asked the same thing.
    let refused = serialized(|| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(&rig.project)
            .args(["branch", "-D", &branch])
            .output()
            .unwrap()
    });
    assert!(!refused.status.success());
    let gits = String::from_utf8(refused.stderr).unwrap();

    let lines = log_lines(&rig);
    let kinds: Vec<&str> = lines
        .iter()
        .map(|line| text(line, "kind"))
        .filter(|kind| *kind != "status_changed")
        .collect();
    assert_eq!(
        kinds,
        [
            "workspace_created",
            "session_created",
            "session_stopped",
            "session_deleted",
            "workspace_removed",
            "error",
        ],
        "{lines:#?}"
    );
    let deleted = lines
        .iter()
        .find(|line| text(line, "kind") == "session_deleted")
        .unwrap();
    assert_eq!(text(deleted, "workspace"), "partly_removed");
    let error = lines.last().unwrap();
    assert_eq!(text(error, "kind"), "error");
    assert_eq!(text(error, "action"), "remove_workspace");
    assert_eq!(text(error, "session"), "fix-login");
    assert_eq!(text(error, "project"), "api");
    assert_eq!(text(error, "branch"), branch);
    assert!(error.get("path").is_none(), "{error}");
    assert_eq!(text(error, "message").trim_end(), gits.trim_end());
    // The git text names the branch.
    assert!(text(error, "message").contains(&branch));
}

/// FR-019, SC-007: a manager with nothing happening writes no entry, with and without a session.
#[test]
fn idle_manager_writes_no_entries() {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    ready_agent(&rig);
    let log = state_dir(&rig.env).join("activity.log");
    tick_for(&mut rig, Duration::from_millis(300));
    assert!(!log.exists(), "no file before anything happens");

    rig.open_form();
    type_name(&mut rig, "fix-login");
    rig.confirm();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    rig.tick_until("a displayed status other than Starting", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status != SessionStatus::Starting)
    });
    let before = fs::read(&log).unwrap();
    tick_for(&mut rig, Duration::from_millis(500));
    assert_eq!(fs::read(&log).unwrap(), before);
}

/// One project `api`, a real private tmux host, and a fake `claude` that draws the screen the test
/// sets (always with `MARKER-SCREEN-44d1` on its last row) and records what it is typed.
struct PromptRig {
    launched: Launched,
    _guard: HostGuard,
    env: TempEnv,
    screens: PathBuf,
    out: PathBuf,
    started: Instant,
    origin: Duration,
}

impl PromptRig {
    fn new() -> Self {
        let env = TempEnv::new();
        let guard = HostGuard::new();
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
        let screens = fake_agent_screens_recording(&env, CLAUDE_CODE.command, &out, true);
        let launched = Self::launch(&env, &guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard: guard,
            env,
            screens,
            out,
            started: Instant::now(),
            origin,
        }
    }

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
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ];
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            socket_name: guard.socket().to_string(),
            ..LaunchDeps::default()
        };
        serialized(|| run_launch(&launch, &deps)).unwrap()
    }

    /// Draws the claude-code sample `sample`, then the screen marker on a last row.
    fn show(&self, sample: &str) {
        let body = sample_body(sample);
        set_screen_text(
            &self.screens,
            &format!("{}\nMARKER-SCREEN-44d1\n", body.trim_end()),
        );
    }

    fn event(&mut self, event: &Event) {
        serialized(|| {
            self.launched
                .app
                .handle_event(event, &mut self.launched.services);
        });
    }

    fn press_code(&mut self, code: KeyCode) {
        self.event(&press(code, KeyModifiers::NONE));
    }

    fn tick(&mut self) {
        let now = self.origin + self.started.elapsed();
        serialized(|| self.launched.app.tick(now, &mut self.launched.services));
    }

    /// `key` (`n` or `p`) on the selection, `text` typed, and Enter.
    fn open_and_confirm(&mut self, open: char, text: Option<&str>) {
        self.event(&key(open));
        if let Some(text) = text {
            serialized(|| type_text(&mut self.launched.app, &mut self.launched.services, text));
        }
        self.press_code(KeyCode::Enter);
    }

    fn received(&self) -> String {
        String::from_utf8(fs::read(&self.out).unwrap_or_default()).unwrap()
    }

    fn wait_for_received(&mut self, what: &str, text: &str) {
        wait_until_observed(
            what,
            || {
                self.tick();
                self.received()
            },
            |received| received.contains(text),
        );
    }

    fn rows(&mut self) -> Vec<String> {
        render_lines(&mut self.launched.app, &self.launched.services, 110, 24)
    }
}

/// Quickstart scenario B: a Quick, an initial, and a held prompt, and a screen with its own marker.
/// All three prompts reach the agent, and no marker reaches the log.
#[test]
fn no_prompt_or_screen_marker_reaches_the_log() {
    let mut rig = PromptRig::new();

    // The initial prompt is held for a Starting session and delivered at its ready screen.
    rig.show("starting-login");
    rig.open_and_confirm('p', Some("MARKER-INIT-91c2"));
    rig.show("idle-empty");
    rig.wait_for_received("the initial prompt", "MARKER-INIT-91c2");

    // The Quick prompt goes to the Idle session at once.
    wait_until_observed(
        "session-1 to show Idle",
        || {
            rig.tick();
            rig.rows()
        },
        |rows| rows.iter().any(|row| row.contains("Idle  session-1")),
    );
    rig.open_and_confirm('p', Some("MARKER-QUICK-7f3a"));
    rig.wait_for_received("the Quick prompt", "MARKER-QUICK-7f3a");

    // A second session is Starting: a Quick prompt is held, then delivered at the ready screen.
    rig.show("starting-login");
    rig.open_and_confirm('n', None);
    rig.open_and_confirm('p', Some("MARKER-HELD-0b5e"));
    rig.show("idle-empty");
    rig.wait_for_received("the held prompt", "MARKER-HELD-0b5e");

    let text = fs::read_to_string(state_dir(&rig.env).join("activity.log")).unwrap();
    assert!(!text.contains("MARKER"), "{text}");
    let sent = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["kind"] == "prompt_sent")
        .count();
    assert!(sent >= 1, "{text}");
}

/// What the user and the saved state show after scenario A: the notices, the statuses at each
/// stage, the saved `state.json`, and the screen. Machine paths are replaced, so two runs compare.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    notices: Vec<String>,
    statuses: Vec<Option<SessionStatus>>,
    saved: String,
}

/// Creates, stops, and deletes `fix-login` through real tmux, with `activity.log` a directory when
/// `blocked`. The screen must never mention the log.
fn scenario_outcome(blocked: bool) -> (Outcome, bool) {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    ready_agent(&rig);
    let log = state_dir(&rig.env).join("activity.log");
    if blocked {
        fs::create_dir(&log).unwrap();
    }
    let mut statuses = Vec::new();

    rig.open_form();
    type_name(&mut rig, "fix-login");
    rig.confirm();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    rig.tick_until("a displayed status other than Starting", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status != SessionStatus::Starting)
    });
    statuses.push(status_of(&rig, 1));

    rig.press_char('S');
    rig.press_char('y');
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
    statuses.push(status_of(&rig, 1));

    rig.press_char('X');
    rig.press_char('y');
    rig.tick_until("the session to leave the list", |app| {
        app.sessions.get(SessionId(1)).is_none()
    });
    statuses.push(status_of(&rig, 1));

    let parent = rig.parent.path().display().to_string();
    let screen = render_lines(&mut rig.launched.app, &rig.launched.services, 100, 30).join("\n");
    assert!(!screen.contains("activity"), "{screen}");
    let notices: Vec<String> = rig
        .launched
        .app
        .notices
        .iter()
        .map(|notice| format!("{notice:?}").replace(&parent, "<parent>"))
        .collect();
    for notice in &notices {
        assert!(!notice.contains("activity"), "{notice}");
    }
    let saved = fs::read_to_string(state_dir(&rig.env).join("state.json"))
        .unwrap()
        .replace(&parent, "<parent>");
    assert_eq!(log.is_dir(), blocked, "the blocked log stays a directory");
    (
        Outcome {
            notices,
            statuses,
            saved,
        },
        log.is_file(),
    )
}

/// FR-015, FR-016: the first entry creates `activity.log` beside `state.json`, readable by the
/// user alone.
#[test]
fn log_is_created_in_the_state_dir() {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    ready_agent(&rig);
    let dir = state_dir(&rig.env);
    let log = dir.join("activity.log");
    assert!(!log.exists());

    rig.open_form();
    type_name(&mut rig, "fix-login");
    rig.confirm();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });

    assert!(log.is_file(), "{:?}", fs::read_dir(&dir).unwrap().count());
    assert_eq!(log.parent(), Some(dir.as_path()));
    assert!(dir.join("state.json").is_file());
    assert_eq!(
        fs::metadata(&log).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!log_lines(&rig).is_empty());
}

/// Quickstart scenario E.3, SC-006: with `activity.log` a directory, the same actions give the same
/// notices, statuses, and saved state as with a writable log, and nothing mentions the log.
#[test]
fn unwritable_log_changes_no_action() {
    let (writable, wrote) = scenario_outcome(false);
    let (blocked, wrote_blocked) = scenario_outcome(true);
    assert!(wrote, "the writable run must have written its log");
    assert!(!wrote_blocked, "the blocked log is a directory, not a file");
    assert_eq!(blocked, writable);
}
