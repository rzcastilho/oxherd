#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Live status through the main screen, in-process: `run_launch` with a real throwaway tmux
//! server (one `HostGuard` socket per test), a fake `claude` that draws the screen a test puts in
//! its screen directory, key events fed to the `App`, and the observation tick driven by the real
//! clock. Every expectation is awaited with `wait_until_observed`; no wall-clock bound is asserted
//! here (the 2 s bound of SC-001 is checked in `tests/budgets.rs`).

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::projects::ProjectId;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::Selected;
use oxherd::ui::terminal::RecordingBell;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use common::{
    AntigravityRig, HostGuard, SENTINEL, TempEnv, canonical, fake_agent_with_screens, key,
    launch_env, press, read_state, real_tmux, render_lines, request_exit, sample_body,
    seed_sessions, seed_state, serialized, set_screen, set_screen_of, set_screen_text, state_dir,
    type_text, wait_until_observed, without_time,
};

/// The locale of the user's terminal; tmux prints control characters as `_` to a client whose
/// environment names no UTF-8 locale.
const LOCALE: &str = "C.UTF-8";

/// Rows of the screen the tests draw: tall enough for ten sessions and a five-line preview.
const HEIGHT: u16 = 24;

/// One project `api` in a temp home, a real private tmux host, a launched main screen, and a fake
/// `claude` whose screen the test sets. Fields drop in order: the launch first, then the host
/// guard (which kills every agent), then the environment.
struct Rig {
    launched: Launched,
    _guard: HostGuard,
    _env: TempEnv,
    screens: PathBuf,
    /// The monotonic time of the first tick; later ticks follow the real clock from there.
    started: Instant,
    origin: Duration,
}

impl Rig {
    fn new() -> Self {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let project = canonical(&{
            let dir = env.home().join("api");
            std::fs::create_dir_all(&dir).unwrap();
            dir
        });
        seed_sessions(
            &env,
            &[(1, "api", project.to_str().unwrap(), false, false)],
            &[],
        );
        let screens = fake_agent_with_screens(&env, "claude");
        let launched = launch(&env, &guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard: guard,
            _env: env,
            screens,
            started: Instant::now(),
            origin,
        }
    }

    fn press_char(&mut self, c: char) {
        self.launched
            .app
            .handle_event(&key(c), &mut self.launched.services);
    }

    fn confirm(&mut self) {
        serialized(|| {
            self.launched.app.handle_event(
                &press(KeyCode::Enter, KeyModifiers::NONE),
                &mut self.launched.services,
            );
        });
    }

    /// `n`, the name `name`, and Enter.
    fn create(&mut self, name: &str) {
        self.press_char('n');
        for _ in 0..40 {
            self.launched.app.handle_event(
                &press(KeyCode::Backspace, KeyModifiers::NONE),
                &mut self.launched.services,
            );
        }
        type_text(&mut self.launched.app, &mut self.launched.services, name);
        self.confirm();
    }

    fn tick(&mut self) {
        let now = self.origin + self.started.elapsed();
        serialized(|| self.launched.app.tick(now, &mut self.launched.services));
    }

    fn rows(&mut self) -> Vec<String> {
        render_lines(&mut self.launched.app, &self.launched.services, 110, HEIGHT)
            .iter()
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    /// `keys` pressed in Browse, one event each.
    fn press_keys(&mut self, keys: &str) {
        for c in keys.chars() {
            self.press_char(c);
        }
    }

    /// Quits and starts the manager again on the same state directory and the same host; the
    /// agents keep running and the screens stay as they are.
    fn relaunch(self) -> Self {
        let Self {
            launched,
            _guard,
            _env,
            screens,
            ..
        } = self;
        drop(launched);
        let launched = launch(&_env, &_guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard,
            _env,
            screens,
            started: Instant::now(),
            origin,
        }
    }

    /// The status text of each of `names` (symbol, status, and name, with no selection mark and
    /// no time column) and its time column, from the rows drawn now.
    fn statuses(&mut self, names: &[&str]) -> Vec<(String, String)> {
        let rows = self.rows();
        names
            .iter()
            .map(|name| {
                let row = rows
                    .iter()
                    .find(|line| line.contains(&format!("  {name}  Claude Code")))
                    .unwrap_or_else(|| panic!("no row for {name}: {rows:#?}"));
                let shown = without_time(row.trim_start_matches(['>', ' ']));
                let time = row.rsplit("  ").next().unwrap().to_string();
                (shown, time)
            })
            .collect()
    }

    /// Ticks until the rows of `names` show `expected` (the status text of `statuses`).
    fn wait_for_statuses(&mut self, what: &str, names: &[&str], expected: &[&str]) {
        wait_until_observed(
            what,
            || {
                self.tick();
                self.statuses(names)
                    .into_iter()
                    .map(|(shown, _)| shown)
                    .collect::<Vec<_>>()
            },
            |shown| shown == expected,
        );
    }

    /// Ticks until the row of `name` reads `row` (its time column aside) and the header holds
    /// `header`.
    fn wait_for_row(&mut self, what: &str, name: &str, row: &str, header: &str) {
        wait_until_observed(
            what,
            || {
                self.tick();
                let rows = self.rows();
                let session = rows
                    .iter()
                    .find(|line| line.contains(&format!("  {name}  Claude Code")))
                    .map(|line| without_time(line));
                (rows.iter().any(|line| line.contains(header)), session)
            },
            |(header_ok, session)| *header_ok && session.as_deref() == Some(row),
        );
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

/// Quickstart §3 steps a, b, c, d, and h.
#[test]
fn rows_follow_fake_agent_screens() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "starting-welcome-loading");
    rig.create("alpha");

    rig.wait_for_row(
        "the row to show Starting",
        "alpha",
        ">     ◌ Starting  alpha  Claude Code  project dir",
        "Starting 1  Working 0  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_row(
        "the row to show Idle",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );

    set_screen(&rig.screens, "working-thinking");
    rig.wait_for_row(
        "the row to show Working",
        "alpha",
        ">     ● Working  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "waiting-permission-bash");
    rig.wait_for_row(
        "the row to show Waiting",
        "alpha",
        ">     ◆ Waiting  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 1  Idle 0  Exited 0",
    );

    request_exit(&rig.screens);
    rig.wait_for_row(
        "the row to show Exited",
        "alpha",
        ">     ○ Exited  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
    );
    assert_eq!(
        rig.launched.app.sessions.sessions[0].status,
        SessionStatus::Exited
    );
}

/// The preview lines right under the row of session `name`: the rows after it indented by at
/// least eight spaces (a session row has its symbol in column 6, a header its fold sign in 2).
fn preview_under(rows: &[String], name: &str) -> Vec<String> {
    let Some(at) = rows
        .iter()
        .position(|line| line.contains(&format!("  {name}  Claude Code")))
    else {
        return Vec::new();
    };
    rows[at + 1..]
        .iter()
        .take_while(|line| line.starts_with("        ") && !line.trim().is_empty())
        .map(|line| line.trim_end().to_string())
        .collect()
}

/// Quickstart §3 steps d, e, and f.
#[test]
fn waiting_preview_fold_marker_and_the_w_jump() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "waiting-permission-bash");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Waiting",
        "alpha",
        ">     ◆ Waiting  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 1  Idle 0  Exited 0",
    );

    // d: the selected row's preview starts at the question.
    wait_until_observed(
        "the preview of the question",
        || {
            rig.tick();
            preview_under(&rig.rows(), "alpha")
        },
        |lines| lines.first().map(|line| line.trim_start()) == Some("Do you want to proceed?"),
    );
    let lines = preview_under(&rig.rows(), "alpha");
    assert_eq!(
        lines,
        [
            "         Do you want to proceed?",
            "         ❯ 1. Yes",
            "           2. Yes, and don't ask again for cargo test commands",
            "           3. No, and tell Claude what to do differently (esc)",
        ]
    );

    // e: a folded project says that one of its sessions waits.
    rig.press_char('f');
    let header = rig.rows()[0].clone();
    assert!(header.starts_with("> ▸ api"), "{header}");
    // The project is no repository, so `  no isolation` follows the marker.
    assert!(
        header.contains("Waiting 1  Idle 0  Exited 0  ! waiting"),
        "{header}"
    );

    // f: `w` from the header selects the session and unfolds its project.
    rig.press_char('w');
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(1)))
    );
    let rows = rig.rows();
    assert!(rows[0].starts_with("  ▾ api"), "{}", rows[0]);
    assert!(!rows[0].contains("! waiting"), "{}", rows[0]);
    assert!(
        rows[1].starts_with(">     ◆ Waiting  alpha  Claude Code"),
        "{}",
        rows[1]
    );
}

/// SC-005: with ten sessions, one `w` press reaches the one that waits and shows its question.
#[test]
fn ten_sessions_one_waiting_w_selects_it() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "idle-empty");
    for number in 1..=10 {
        rig.create(&format!("agent{number:02}"));
    }
    set_screen_of(&rig.screens, 7, "waiting-permission-bash");
    wait_until_observed(
        "nine Idle sessions and one Waiting",
        || {
            rig.tick();
            rig.rows()[0].clone()
        },
        |header| header.contains("Starting 0  Working 0  Waiting 1  Idle 9  Exited 0"),
    );

    // Back to the top, then one key.
    rig.press_keys(&"k".repeat(12));
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Project(oxherd::projects::ProjectId(1)))
    );
    rig.press_char('w');

    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(7)))
    );
    let rows = rig.rows();
    let preview = preview_under(&rows, "agent07");
    assert_eq!(
        preview.first().map(|line| line.trim_start()),
        Some("Do you want to proceed?"),
        "{rows:#?}"
    );
    assert_eq!(preview.len(), 4, "{preview:?}");
    // No attach happened: the manager still owns the terminal.
    assert!(rig.launched.app.effect.is_none());
}

/// Quickstart §3 step g: a layout the classifier does not know is Working with `?`, and a
/// recognized screen clears the marker again.
#[test]
fn unrecognized_layout_shows_working_question_mark() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "idle-empty");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Idle",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );

    set_screen(&rig.screens, "unrecognized-updated-layout");
    rig.wait_for_row(
        "the row to show Working with a question mark",
        "alpha",
        ">     ● Working ?  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_row(
        "the question mark to go with the recognized screen",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );
}

/// SC-004: a screen with an activity cue and a dialog together is never shown as Waiting or Idle.
#[test]
fn conflicting_activity_and_dialog_never_shows_waiting_or_idle() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "working-thinking");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Working",
        "alpha",
        ">     ● Working  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "conflicting-activity-and-dialog");
    let mut shown = Vec::new();
    wait_until_observed(
        "the row to show Working with a question mark",
        || {
            rig.tick();
            let rows = rig.rows();
            shown.extend(rows.iter().cloned());
            rows.iter()
                .any(|line| line.contains("● Working ?  alpha  Claude Code"))
        },
        |marked| *marked,
    );
    // Keep observing the same screen: it never settles on Waiting or Idle.
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        rig.tick();
        shown.extend(rig.rows());
        std::thread::sleep(Duration::from_millis(100));
    }
    for line in shown
        .iter()
        .filter(|line| line.contains("  alpha  Claude Code"))
    {
        assert!(
            !line.contains("◆ Waiting") && !line.contains("◇ Idle"),
            "{line}"
        );
    }
    assert_eq!(
        rig.launched.app.sessions.sessions[0].status,
        SessionStatus::Working
    );
}

/// The seconds of the wall clock, as the manager saves `status_since`.
fn wall_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// US4-1 and US4-2: an unrecognized startup screen (login) stays Starting and, once the status is
/// older than 30 seconds, says `slow start`; the flag goes when the agent becomes ready.
#[test]
fn starting_login_stays_starting_and_turns_slow() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "starting-login");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Starting",
        "alpha",
        ">     ◌ Starting  alpha  Claude Code  project dir",
        "Starting 1  Working 0  Waiting 0  Idle 0  Exited 0",
    );

    // Age the start of the status instead of sleeping 30 seconds.
    rig.launched.app.sessions.sessions[0].status_since = Some(wall_seconds() - 31);
    rig.wait_for_row(
        "the row to show slow start",
        "alpha",
        ">     ◌ Starting slow start  alpha  Claude Code  project dir",
        "Starting 1  Working 0  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_row(
        "the row to show Idle without the flag",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );
}

/// US4-3: a trust dialog on the startup screen is Waiting, not Starting.
#[test]
fn starting_trust_shows_waiting() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "starting-trust");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Waiting",
        "alpha",
        ">     ◆ Waiting  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 1  Idle 0  Exited 0",
    );
}

/// US4-4: a loading welcome screen is Starting until the agent shows its empty prompt.
#[test]
fn welcome_loading_then_idle_empty() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "starting-welcome-loading");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Starting",
        "alpha",
        ">     ◌ Starting  alpha  Claude Code  project dir",
        "Starting 1  Working 0  Waiting 0  Idle 0  Exited 0",
    );

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_row(
        "the row to show Idle",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );
}

/// US4-5: the agent exiting while Starting is Exited at the next tick.
#[test]
fn exit_while_starting_shows_exited() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "starting-login");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Starting",
        "alpha",
        ">     ◌ Starting  alpha  Claude Code  project dir",
        "Starting 1  Working 0  Waiting 0  Idle 0  Exited 0",
    );

    request_exit(&rig.screens);
    rig.wait_for_row(
        "the row to show Exited",
        "alpha",
        ">     ○ Exited  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
    );
}

/// The saved `state.json` as JSON.
fn saved_state(env: &TempEnv) -> serde_json::Value {
    serde_json::from_slice(&read_state(env)).unwrap()
}

/// Writes `state` back as `state.json`, in the saved format (pretty, trailing newline).
fn save_state(env: &TempEnv, state: &serde_json::Value) {
    let mut text = serde_json::to_string_pretty(state).unwrap();
    text.push('\n');
    seed_state(env, &text);
}

/// US6-1…3 and SC-010, quickstart §3 last paragraph: a session in Working, one in Waiting, and
/// one in Idle; the manager quits; one screen changes and one agent ends while it is closed;
/// the relaunched manager shows each row as it is now, and keeps the time of the one that did
/// not change.
#[test]
fn relaunch_shows_current_screens() {
    let mut rig = Rig::new();
    set_screen_of(&rig.screens, 1, "working-thinking");
    set_screen_of(&rig.screens, 2, "waiting-permission-bash");
    set_screen_of(&rig.screens, 3, "idle-empty");
    for name in ["alpha", "beta", "gamma"] {
        rig.create(name);
    }
    let names = ["alpha", "beta", "gamma"];
    rig.wait_for_statuses(
        "Working, Waiting, and Idle rows",
        &names,
        &[
            "● Working  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
            "◇ Idle  gamma  Claude Code  project dir",
        ],
    );

    // While the manager is closed: beta's status is ten minutes old, alpha's screen asks a
    // question, and gamma's agent ends.
    let mut state = saved_state(&rig._env);
    let waiting_since = wall_seconds() - 600;
    state["sessions"][1]["status_since"] = serde_json::json!(waiting_since);
    save_state(&rig._env, &state);
    set_screen_of(&rig.screens, 1, "waiting-question");
    rig._guard.tmux(&["kill-session", "-t", "oxherd-3"]);
    let launch_wall = wall_seconds();
    let mut rig = rig.relaunch();

    // Before any verdict has held, a row shows what was saved; an ended agent is Exited at once.
    let shown: Vec<_> = rig
        .statuses(&names)
        .into_iter()
        .map(|(shown, _)| shown)
        .collect();
    assert_eq!(
        shown,
        [
            "● Working  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
            "○ Exited  gamma  Claude Code  project dir",
        ]
        .map(String::from),
        "an agent that ended while closed is Exited at launch"
    );
    rig.wait_for_statuses(
        "the current screens",
        &names,
        &[
            "◆ Waiting  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
            "○ Exited  gamma  Claude Code  project dir",
        ],
    );

    let sessions = &rig.launched.app.sessions.sessions;
    assert_eq!(
        sessions[1].status_since,
        Some(waiting_since),
        "an unchanged status keeps its saved start"
    );
    assert!(
        sessions[0].status_since.unwrap() >= launch_wall,
        "a changed status starts at its first observation"
    );
    assert_eq!(rig.statuses(&names)[1].1, "10m");
    let saved = saved_state(&rig._env);
    assert_eq!(saved["version"], 16);
    assert_eq!(saved["sessions"][0]["status"], "waiting");
    assert_eq!(saved["sessions"][2]["status"], "exited");
}

/// US6-4: a version-4 `state.json` (no `status_since`) loads and shows live statuses; the file
/// stays as it is until the first change, then reports version 11.
#[test]
fn v4_state_loads_and_is_saved_as_v12_after_the_first_change() {
    let mut rig = Rig::new();
    set_screen_of(&rig.screens, 1, "working-thinking");
    set_screen_of(&rig.screens, 2, "waiting-permission-bash");
    for name in ["alpha", "beta"] {
        rig.create(name);
    }
    let names = ["alpha", "beta"];
    rig.wait_for_statuses(
        "Working and Waiting rows",
        &names,
        &[
            "● Working  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
        ],
    );

    let mut state = saved_state(&rig._env);
    state["version"] = serde_json::json!(4);
    for session in state["sessions"].as_array_mut().unwrap() {
        session.as_object_mut().unwrap().remove("status_since");
    }
    save_state(&rig._env, &state);
    let mut rig = rig.relaunch();

    let shown: Vec<_> = rig
        .statuses(&names)
        .into_iter()
        .map(|(shown, _)| shown)
        .collect();
    assert_eq!(
        shown,
        [
            "● Working  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
        ]
        .map(String::from)
    );
    assert_eq!(saved_state(&rig._env)["version"], 4, "not rewritten yet");

    set_screen_of(&rig.screens, 1, "idle-empty");
    rig.wait_for_statuses(
        "the changed screen",
        &names,
        &[
            "◇ Idle  alpha  Claude Code  project dir",
            "◆ Waiting  beta  Claude Code  project dir",
        ],
    );
    let saved = saved_state(&rig._env);
    assert_eq!(saved["version"], 16);
    assert!(saved["sessions"][0]["status_since"].is_u64());
    assert!(saved["sessions"][1]["status_since"].is_null());
}

/// Every file under `dir`, recursively, with its bytes.
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found
}

/// FR-024, SC-009: a screen carrying `SENTINEL` and raw escape sequences is observed, and nothing
/// of it reaches the disk: no file of the state directory holds the sentinel or byte `0x1b`, and
/// each session in `state.json` holds only the fields of the data model (the observation adds
/// `status` and `status_since`, never text).
#[test]
fn agent_output_never_written() {
    let mut rig = Rig::new();
    let screen = format!(
        "\x1b[1;31m{SENTINEL}\x1b[0m \x1b]0;{SENTINEL}\x07\n{}",
        sample_body("working-thinking")
    );
    set_screen_text(&rig.screens, &screen);
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Working",
        "alpha",
        ">     ● Working  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );
    // A few more ticks, so any write the observation makes has been made.
    for _ in 0..3 {
        rig.tick();
        std::thread::sleep(Duration::from_millis(550));
    }

    let files = files_under(&state_dir(&rig._env));
    assert!(!files.is_empty());
    for (path, bytes) in &files {
        assert!(
            !bytes
                .windows(SENTINEL.len())
                .any(|w| w == SENTINEL.as_bytes()),
            "{path:?} holds the sentinel"
        );
        assert!(!bytes.contains(&0x1b), "{path:?} holds an escape byte");
    }
    let state = saved_state(&rig._env);
    let sessions = state["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    let mut keys: Vec<&str> = sessions[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "created_at",
            "handle",
            "id",
            "isolated",
            "name",
            "pending_prompt",
            "project_id",
            "status",
            "status_since",
            "tool",
            "workspace",
        ]
    );
    assert_eq!(sessions[0]["status"], "working");
    assert!(sessions[0]["status_since"].is_u64());
}

/// Quickstart §3.1: a detached session whose agent goes from Working to Idle sounds one bell, and
/// its first Starting → Working change sounds none.
#[test]
fn detached_working_to_idle_rings_once() {
    let mut rig = Rig::new();
    let bell = RecordingBell::default();
    rig.launched.services.bell = Box::new(bell.clone());
    set_screen(&rig.screens, "working-thinking");
    rig.create("alpha");

    rig.wait_for_row(
        "the row to show Working",
        "alpha",
        ">     ● Working  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );
    assert_eq!(bell.rings(), 0, "Starting to Working never rings");

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_row(
        "the row to show Idle",
        "alpha",
        ">     ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );
    assert_eq!(bell.rings(), 1);
}

/// Quickstart §3.2: four agents that finish together sound one bell, and every row still shows
/// Idle with its own time in status. The interval is set to 60 s so the count does not depend on
/// how far apart in real time the ticks display the rows.
#[test]
fn four_sessions_finishing_together_ring_once() {
    let mut rig = Rig::new();
    let bell = RecordingBell::default();
    rig.launched.services.bell = Box::new(bell.clone());
    rig.launched.services.timing.coalesce = Duration::from_secs(60);
    let names = ["alpha", "beta", "gamma", "delta"];
    for (index, name) in names.iter().enumerate() {
        set_screen_of(&rig.screens, index as u64 + 1, "working-thinking");
        rig.create(name);
    }
    rig.wait_for_statuses(
        "four Working rows",
        &names,
        &[
            "● Working  alpha  Claude Code  project dir",
            "● Working  beta  Claude Code  project dir",
            "● Working  gamma  Claude Code  project dir",
            "● Working  delta  Claude Code  project dir",
        ],
    );
    assert_eq!(bell.rings(), 0, "Starting to Working never rings");

    for index in 1..=names.len() as u64 {
        set_screen_of(&rig.screens, index, "idle-empty");
    }
    rig.wait_for_statuses(
        "four Idle rows",
        &names,
        &[
            "◇ Idle  alpha  Claude Code  project dir",
            "◇ Idle  beta  Claude Code  project dir",
            "◇ Idle  gamma  Claude Code  project dir",
            "◇ Idle  delta  Claude Code  project dir",
        ],
    );
    assert_eq!(bell.rings(), 1);
    let sessions = &rig.launched.app.sessions.sessions;
    assert_eq!(sessions.len(), names.len());
    for session in sessions {
        assert!(session.status_since.is_some(), "{}", session.name);
    }
    for (_, time) in rig.statuses(&names) {
        assert!(!time.is_empty(), "each row shows its time in status");
    }
}

/// Quickstart §3.3: a session saved as Working whose agent finished while no manager ran shows
/// Idle after the launch without a bell: the first status this run decides is no news.
#[test]
fn relaunch_rings_nothing() {
    let mut rig = Rig::new();
    set_screen(&rig.screens, "working-thinking");
    rig.create("alpha");
    rig.wait_for_row(
        "the row to show Working",
        "alpha",
        ">     ● Working  alpha  Claude Code  project dir",
        "Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
    );

    // While the manager is closed the agent finishes.
    set_screen(&rig.screens, "idle-empty");
    let mut rig = rig.relaunch();
    let bell = RecordingBell::default();
    rig.launched.services.bell = Box::new(bell.clone());

    rig.wait_for_row(
        "the row to show Idle",
        "alpha",
        "      ◇ Idle  alpha  Claude Code  project dir",
        "Starting 0  Working 0  Waiting 0  Idle 1  Exited 0",
    );
    assert_eq!(bell.rings(), 0);
    rig.tick();
    assert_eq!(bell.rings(), 0, "nothing new on a later tick either");
}

/// FR-009, FR-010, FR-011, SC-001 of 013: a real tmux pane running a fake `antigravity` that shows
/// its ready box, then a working screen, then a permission request, each when the test says so.
/// The row shows Waiting, one bell reaches the terminal sink, `w` selects the row from the project
/// header, and its preview starts at the question.
#[test]
fn antigravity_waiting_rings_and_w_jumps() {
    let mut rig = AntigravityRig::new(
        |env| {
            let body = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
                 while [ ! -e '{work}' ]; do /bin/sleep 0.05; done\n\
                 printf '\\033[2J\\033[H'\n\
                 printf '%s\\n' '● Reading src/parser.rs' '' '⠋ Working on the change… (esc to interrupt)'\n\
                 while [ ! -e '{ask}' ]; do /bin/sleep 0.05; done\n\
                 printf '\\033[2J\\033[H'\n\
                 printf '%s\\n' ' Antigravity wants to run a command:' '' '   cargo test' '' \
                 ' Do you want to allow this?' ' ❯ 1. Yes' '   2. No'\n\
                 while :; do /bin/sleep 1; done\n",
                work = env.root().join("work").display(),
                ask = env.root().join("ask").display(),
            );
            env.write_script("agy", &body, 0o755);
        },
        "unused",
    );
    let bell = RecordingBell::default();
    rig.launched.services.bell = Box::new(bell.clone());
    rig.create_default();
    rig.tick_until_row("the row to show Idle", "◇ Idle");

    std::fs::write(rig.env.root().join("work"), "").unwrap();
    rig.tick_until_row("the row to show Working", "● Working");
    assert_eq!(bell.rings(), 0, "Idle to Working never rings");

    std::fs::write(rig.env.root().join("ask"), "").unwrap();
    rig.tick_until_row("the row to show Waiting", "◆ Waiting");
    assert_eq!(bell.rings(), 1);
    rig.tick();
    assert_eq!(bell.rings(), 1, "nothing new on a later tick");

    let id = rig.launched.app.sessions.sessions[0].id;
    rig.launched.app.selected = Some(Selected::Project(ProjectId(1)));
    rig.press_char('w');
    assert_eq!(rig.launched.app.selected, Some(Selected::Session(id)));
    let rows = rig.rows();
    let at = rows
        .iter()
        .position(|row| row.contains("◆ Waiting"))
        .unwrap();
    assert_eq!(
        rows[at + 1].trim(),
        "Do you want to allow this?",
        "{rows:#?}"
    );
}
