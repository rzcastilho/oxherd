#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The Settings screen end to end, in-process: `run_launch` on a temp environment, key events fed
//! to the `App`, a real `FileSink`. A restart is a second `run_launch` on the same environment
//! (quickstart.md §3).

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::sessions::stop::SessionTiming;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::keys::Action;
use oxherd::ui::{Mode, NoticeKind, Selected};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use common::{
    CLAUDE_CODE, FakeAgentDir, HostGuard, TempEnv, canonical, choose_tool, launch_env,
    launch_in_process, press, read_state, real_tmux, render_lines, restart, seed_sessions,
    seed_state, serialized, state_json_v8, wait_until,
};

fn send(launched: &mut Launched, event: Event) {
    launched.app.handle_event(&event, &mut launched.services);
}

fn keys(launched: &mut Launched, codes: &[KeyCode]) {
    for code in codes {
        send(launched, press(*code, KeyModifiers::NONE));
    }
}

fn character(launched: &mut Launched, c: char) {
    keys(launched, &[KeyCode::Char(c)]);
}

/// The 80×24 screen of `launched` as the text of each row, without trailing blanks.
fn screen(launched: &mut Launched) -> Vec<String> {
    render_lines(&mut launched.app, &launched.services, 80, 24)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect()
}

/// The `settings` record of `state.json`.
fn saved_settings(env: &TempEnv) -> serde_json::Value {
    let state: serde_json::Value = serde_json::from_slice(&read_state(env)).unwrap();
    assert_eq!(state["version"], 16);
    state["settings"].clone()
}

/// 020 US3-8: turning the animation off in Settings is saved, and a relaunch shows it off.
#[test]
fn animation_off_survives_restart() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());
    assert!(launched.app.settings.animation);

    // `s`, Down x3 to Animation, Enter (off), Esc, `q`.
    character(&mut launched, 's');
    keys(&mut launched, &[KeyCode::Down; 3]);
    keys(&mut launched, &[KeyCode::Enter, KeyCode::Esc]);
    character(&mut launched, 'q');
    assert!(!launched.app.settings.animation);
    assert_eq!(saved_settings(&env)["animation"], false);

    let mut again = restart(&env, launched);
    assert!(!again.app.settings.animation);
    character(&mut again, 's');
    let rows = screen(&mut again);
    assert_eq!(rows[5], "  Animation         off");
}

/// 023 US5: Settings has nine items, the ninth is Main session, and Enter or Space on it is saved
/// at once, starts nothing and stops nothing, and survives a restart. The test ends with the
/// setting off so that the relaunch starts no agent.
#[test]
fn main_session_toggle_is_saved_and_applies_only_at_the_next_launch() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());
    assert!(!launched.app.settings.main_session);
    assert_eq!(launched.app.main_start, None);

    character(&mut launched, 's');
    keys(&mut launched, &[KeyCode::Down; 8]);
    let rows = screen(&mut launched);
    assert_eq!(rows[10], "> Main session      off (applies at next launch)");
    // Items 10 and 11 follow it: Down steps off the row and Up back on.
    keys(&mut launched, &[KeyCode::Down]);
    assert_eq!(
        screen(&mut launched)[10],
        "  Main session      off (applies at next launch)"
    );
    keys(&mut launched, &[KeyCode::Up]);
    assert_eq!(screen(&mut launched)[10], rows[10]);

    keys(&mut launched, &[KeyCode::Enter]);
    assert!(launched.app.settings.main_session);
    assert_eq!(saved_settings(&env)["main_session"], true);
    assert_eq!(
        screen(&mut launched)[10],
        "> Main session      on (applies at next launch)"
    );
    assert_eq!(launched.app.main_start, None);
    assert!(launched.app.main.is_none());
    assert!(launched.app.notices.is_empty());

    keys(&mut launched, &[KeyCode::Char(' ')]);
    assert!(!launched.app.settings.main_session);
    assert_eq!(saved_settings(&env)["main_session"], false);
    assert_eq!(launched.app.main_start, None);
    keys(&mut launched, &[KeyCode::Esc]);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);

    let mut again = restart(&env, launched);
    assert!(!again.app.settings.main_session);
    character(&mut again, 's');
    assert_eq!(
        screen(&mut again)[10],
        "  Main session      off (applies at next launch)"
    );
}

/// 024 US6: Settings has eleven items; items 10 and 11 apply at once, are saved, and survive a
/// restart.
#[test]
fn eleven_items_with_event_settings() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());
    assert!(launched.app.settings.main_events);
    assert_eq!(launched.app.settings.heartbeat_minutes.get(), 15);

    character(&mut launched, 's');
    keys(&mut launched, &[KeyCode::Down; 9]);
    let rows = screen(&mut launched);
    assert_eq!(rows[11], "> Main events       on");
    assert_eq!(rows[12], "  Heartbeat         15 min");

    keys(&mut launched, &[KeyCode::Enter]);
    assert!(!launched.app.settings.main_events);
    assert_eq!(saved_settings(&env)["main_events"], false);
    assert_eq!(screen(&mut launched)[11], "> Main events       off");
    assert!(launched.app.notices.is_empty());

    keys(&mut launched, &[KeyCode::Down, KeyCode::Enter]);
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         15");
    keys(&mut launched, &[KeyCode::Backspace; 2]);
    character(&mut launched, '5');
    keys(&mut launched, &[KeyCode::Enter]);
    assert_eq!(launched.app.settings.heartbeat_minutes.get(), 5);
    assert_eq!(saved_settings(&env)["heartbeat_minutes"], 5);
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         5 min");
    // Nothing after the eleventh item: a further Down stays on it.
    keys(&mut launched, &[KeyCode::Down]);
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         5 min");

    keys(&mut launched, &[KeyCode::Enter, KeyCode::Backspace]);
    character(&mut launched, '0');
    keys(&mut launched, &[KeyCode::Enter]);
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         0 (off)");
    assert_eq!(saved_settings(&env)["heartbeat_minutes"], 0);

    keys(&mut launched, &[KeyCode::Esc]);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);

    let mut again = restart(&env, launched);
    assert!(!again.app.settings.main_events);
    assert_eq!(again.app.settings.heartbeat_minutes.get(), 0);
    character(&mut again, 's');
    keys(&mut again, &[KeyCode::Down; 9]);
    let rows = screen(&mut again);
    assert_eq!(rows[11], "> Main events       off");
    assert_eq!(rows[12], "  Heartbeat         0 (off)");
}

/// 024 US6: a heartbeat entry that is not a whole number from 0 to 1440 is refused with the
/// exact text, the old value stays, and any next key clears the message.
#[test]
fn heartbeat_entry_refusal_through_the_settings_screen() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());
    character(&mut launched, 's');
    keys(&mut launched, &[KeyCode::Down; 10]);
    keys(
        &mut launched,
        &[KeyCode::Enter, KeyCode::Backspace, KeyCode::Backspace],
    );
    for c in "1441".chars() {
        character(&mut launched, c);
    }
    keys(&mut launched, &[KeyCode::Enter]);

    assert_eq!(launched.app.settings.heartbeat_minutes.get(), 15);
    assert!(matches!(launched.app.mode, Mode::Settings(_)));
    let shown = screen(&mut launched)[14..].join(" ");
    assert!(
        shown.contains(
            "Heartbeat must be a whole number of minutes from 0 to 1440. It stays 15. \
             Type a number from 0 to 1440 and press Enter, or press Esc to cancel."
        ),
        "{shown}"
    );
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         1441");

    keys(&mut launched, &[KeyCode::Tab]);
    let shown = screen(&mut launched)[14..].join(" ");
    assert!(!shown.contains("Heartbeat must be"), "{shown}");

    keys(&mut launched, &[KeyCode::Esc]);
    assert_eq!(screen(&mut launched)[12], "> Heartbeat         15 min");
    assert_eq!(launched.app.settings.heartbeat_minutes.get(), 15);
}

/// Scenario A of quickstart.md §3: change the bell, the session limit, and the default isolation,
/// close Settings, quit, launch again on the same state file, and see the values kept.
#[test]
fn values_survive_restart() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());

    // `s`, Down×2, Enter (bell off), Down×3 to Session limit, Enter, Backspace×2, `7`, Enter, Up,
    // Enter (default isolation off), Esc, `q`.
    character(&mut launched, 's');
    assert!(matches!(launched.app.mode, Mode::Settings(_)));
    keys(
        &mut launched,
        &[KeyCode::Down, KeyCode::Down, KeyCode::Enter],
    );
    keys(&mut launched, &[KeyCode::Down; 4]);
    keys(
        &mut launched,
        &[KeyCode::Enter, KeyCode::Backspace, KeyCode::Backspace],
    );
    character(&mut launched, '7');
    keys(
        &mut launched,
        &[KeyCode::Enter, KeyCode::Up, KeyCode::Enter],
    );
    keys(&mut launched, &[KeyCode::Esc]);
    assert_eq!(launched.app.mode, Mode::Browse);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);

    let settings = saved_settings(&env);
    assert_eq!(settings["theme"], "system");
    assert_eq!(settings["bell_enabled"], false);
    assert_eq!(settings["default_tool"], serde_json::Value::Null);
    assert_eq!(settings["default_isolation"], false);
    assert_eq!(settings["session_limit"], 7);

    let mut again = restart(&env, launched);
    character(&mut again, 's');
    let rows = screen(&mut again);
    assert_eq!(rows[0], "Settings");
    assert_eq!(rows[2], "> Theme             system");
    assert_eq!(rows[3], "  Mouse             on");
    assert_eq!(rows[4], "  Bell              off");
    assert_eq!(rows[5], "  Animation         on");
    assert_eq!(rows[7], "  Default isolation off");
    assert_eq!(rows[8], "  Session limit     7");
    assert_eq!(rows[9], "  Key bindings");
    assert_eq!(rows[10], "  Main session      off (applies at next launch)");
    assert_eq!(rows[23], "↑↓ Select  Enter/Space Change  Esc Back");
}

/// Settings, Key bindings, the row of `action` (Move up is the first), Enter: a capture is open.
fn start_capture(launched: &mut Launched, action: Action) {
    character(launched, 's');
    keys(launched, &[KeyCode::Down; 7]);
    keys(launched, &[KeyCode::Enter]);
    for _ in 0..action.index() {
        keys(launched, &[KeyCode::Down]);
    }
    keys(launched, &[KeyCode::Enter]);
}

/// FR-014 and SC-006: remap Stop to `x`, quit, start a new manager on the same
/// file, and see `x` still be Stop, in the keys, the saved file and the Key bindings rows.
#[test]
fn remapped_stop_survives_restart() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());

    start_capture(&mut launched, Action::Stop);
    character(&mut launched, 'x');
    assert_eq!(
        launched
            .app
            .settings
            .key_bindings
            .first_key(Action::Stop)
            .describe(),
        "x"
    );
    keys(&mut launched, &[KeyCode::Esc, KeyCode::Esc]);
    assert_eq!(launched.app.mode, Mode::Browse);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);

    let settings = saved_settings(&env);
    assert_eq!(settings["key_bindings"]["stop"], serde_json::json!(["x"]));
    assert_eq!(settings["key_bindings"]["delete"], serde_json::json!(["X"]));

    let mut again = restart(&env, launched);
    let bindings = again.app.settings.key_bindings;
    let x = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    let upper = KeyEvent::new(KeyCode::Char('S'), KeyModifiers::SHIFT);
    assert_eq!(bindings.action_for(&x), Some(Action::Stop));
    assert_eq!(bindings.action_for(&upper), None);

    character(&mut again, 's');
    keys(&mut again, &[KeyCode::Down; 7]);
    keys(&mut again, &[KeyCode::Enter]);
    let rows = screen(&mut again);
    assert_eq!(rows[0], "Key bindings");
    assert_eq!(rows[11], "  Stop                  x");
}

/// A left press at frame row `row`, column 3.
fn click(launched: &mut Launched, row: u16) {
    let event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 3,
        row,
        modifiers: KeyModifiers::NONE,
    };
    send(launched, Event::Mouse(event));
}

/// Mouse off survives a restart (US3-6, SC-007): turn it off in Settings, quit, start again on the
/// same state directory, and see `Mouse off` in Settings and a press that does nothing.
#[test]
fn mouse_off_survives_restart() {
    let env = TempEnv::new();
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
    let mut launched = launch_in_process(&env, &env.home());
    assert!(launched.app.settings.mouse_enabled);

    // `s`, Down (Mouse), Enter (off), Esc, `q`.
    character(&mut launched, 's');
    keys(
        &mut launched,
        &[KeyCode::Down, KeyCode::Enter, KeyCode::Esc],
    );
    assert!(!launched.app.settings.mouse_enabled);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);
    assert_eq!(saved_settings(&env)["mouse_enabled"], false);

    let mut again = restart(&env, launched);
    assert!(!again.app.settings.mouse_enabled);
    assert!(!again.app.wants_mouse());
    // The list is drawn so the press has a row to hit; with mouse on, a press on the project
    // header would fold it.
    let before = (again.app.selected.clone(), again.app.projects.clone());
    screen(&mut again);
    click(&mut again, 0);
    click(&mut again, 0);
    assert_eq!(
        (again.app.selected.clone(), again.app.projects.clone()),
        before
    );

    character(&mut again, 's');
    let rows = screen(&mut again);
    assert_eq!(rows[2], "> Theme             system");
    assert_eq!(rows[3], "  Mouse             off");
}

/// One project `api` in a temp home, a real private tmux host, a launched main screen, and a
/// directory of fake agents on `PATH`. Fields drop in order: the launch, then the host guard
/// (which kills every agent), then the agent and environment directories.
struct HostRig {
    launched: Launched,
    guard: HostGuard,
    _agents: FakeAgentDir,
    _env: TempEnv,
}

impl HostRig {
    fn new() -> Self {
        let env = TempEnv::new();
        let agents = FakeAgentDir::for_tool(CLAUDE_CODE);
        agents.fake_agent_sleep();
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
        let launched = launch(&env, &guard, &agents);
        Self {
            launched,
            guard,
            _agents: agents,
            _env: env,
        }
    }

    fn press_char(&mut self, c: char) {
        self.launched
            .app
            .handle_event(&common::key(c), &mut self.launched.services);
    }

    /// `n`, then Enter: a session with the proposed name, with process spawns serialized against
    /// script writes in other test threads.
    fn create_default(&mut self) {
        self.press_char('n');
        choose_tool(
            &mut self.launched.app,
            &mut self.launched.services,
            CLAUDE_CODE,
        );
        serialized(|| keys(&mut self.launched, &[KeyCode::Enter]));
    }

    /// Settings, Session limit, the entry replaced by `digits`, Enter, Esc.
    fn set_limit(&mut self, digits: &str) {
        character(&mut self.launched, 's');
        keys(&mut self.launched, &[KeyCode::Down; 6]);
        keys(&mut self.launched, &[KeyCode::Enter]);
        keys(&mut self.launched, &[KeyCode::Backspace; 5]);
        for c in digits.chars() {
            character(&mut self.launched, c);
        }
        keys(&mut self.launched, &[KeyCode::Enter, KeyCode::Esc]);
        assert_eq!(self.launched.app.mode, Mode::Browse);
    }

    /// `X` then `y` on session `id`, then ticks until its agent has ended and its record is gone.
    fn delete(&mut self, id: u64) {
        self.launched.app.selected = Some(Selected::Session(SessionId(id)));
        self.press_char('X');
        assert!(
            matches!(self.launched.app.mode, Mode::ConfirmDelete(_)),
            "{:?}",
            self.launched.app.mode
        );
        serialized(|| self.press_char('y'));
        let started = std::time::Instant::now();
        loop {
            let now = self.launched.services.timer.now();
            serialized(|| self.launched.app.tick(now, &mut self.launched.services));
            if self.launched.app.sessions.get(SessionId(id)).is_none()
                && self.launched.app.stopping.is_empty()
            {
                return;
            }
            assert!(
                started.elapsed() <= Duration::from_secs(4),
                "session {id} not deleted: {:?}",
                self.launched.app.stopping
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The names of the sessions of this test's tmux server, sorted.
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

/// `run_launch` in this process on the rig's directories and host socket.
fn launch(env: &TempEnv, guard: &HostGuard, agents: &FakeAgentDir) -> Launched {
    let mut dirs: Vec<PathBuf> = vec![agents.path().to_path_buf()];
    dirs.extend(real_tmux().parent().map(Path::to_path_buf));
    dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    let path = std::env::join_paths(dirs).unwrap();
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
        timing: SessionTiming::default(),
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch, &deps)).unwrap()
}

/// Scenario B of quickstart.md §3: five live sessions, the limit lowered to 3. All five keep
/// running, `n` is refused with `5 of 3`, and after three are deleted `n` opens the form.
#[test]
fn limit_three_with_five_running() {
    let mut rig = HostRig::new();
    for _ in 0..5 {
        rig.create_default();
    }
    assert_eq!(rig.launched.app.sessions.sessions.len(), 5);
    wait_until("five agents run", || rig.guard.pane_pids().len() == 5);
    let hosted = rig.host_sessions();
    assert_eq!(hosted.len(), 5, "{hosted:?}");

    rig.set_limit("3");

    // Lowering the limit stopped nothing: every record is live and the host lists the same five.
    assert_eq!(rig.launched.app.settings.session_limit.get(), 3);
    assert_eq!(rig.launched.app.sessions.live_count(), 5);
    assert!(
        rig.launched
            .app
            .sessions
            .sessions
            .iter()
            .all(|session| session.status != SessionStatus::Exited)
    );
    assert_eq!(rig.host_sessions(), hosted);
    assert_eq!(rig.guard.pane_pids().len(), 5);

    rig.press_char('n');
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    let notice = rig
        .launched
        .app
        .notices
        .iter()
        .find(|notice| notice.kind == NoticeKind::Session)
        .expect("the limit notice");
    assert_eq!(
        notice.lines,
        [
            "Cannot create a session: 5 of 3 sessions are not Exited (limit 3). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s)."
        ]
    );
    assert_eq!(rig.host_sessions(), hosted);

    for id in 1..=3 {
        rig.delete(id);
    }
    assert_eq!(rig.launched.app.sessions.live_count(), 2);
    assert_eq!(rig.host_sessions().len(), 2);

    rig.press_char('n');
    assert!(
        matches!(rig.launched.app.mode, Mode::NewSession(_)),
        "{:?}",
        rig.launched.app.mode
    );
}

/// Scenario D of quickstart.md §3: a file of version 8 is read, shown with the defaults of the new
/// settings, and left byte for byte as it was.
#[test]
fn older_file_untouched_and_defaults_shown() {
    let env = TempEnv::new();
    let old = state_json_v8(1, &[], 1, &[], false);
    seed_state(&env, &old);
    let mut launched = launch_in_process(&env, &env.home());

    character(&mut launched, 's');
    let rows = screen(&mut launched);
    assert_eq!(rows[2], "> Theme             system");
    assert_eq!(rows[3], "  Mouse             on");
    assert_eq!(rows[4], "  Bell              off");
    assert_eq!(rows[5], "  Animation         on");
    assert_eq!(rows[7], "  Default isolation on");
    assert_eq!(rows[8], "  Session limit     10");
    assert_eq!(rows[9], "  Key bindings");
    assert_eq!(rows[10], "  Main session      on (applies at next launch)");
    keys(&mut launched, &[KeyCode::Esc]);
    character(&mut launched, 'q');
    assert!(launched.app.should_quit);

    assert_eq!(read_state(&env), old.as_bytes());
}

/// A save that fails leaves the old value on screen and in force (FR-004), through the real sink:
/// the state file is made a directory so the rename fails.
#[test]
fn a_failing_save_keeps_the_old_value_on_screen() {
    let env = TempEnv::new();
    let mut launched = launch_in_process(&env, &env.home());
    let state_file = launched.location.state_file.clone();
    std::fs::remove_file(&state_file).unwrap();
    std::fs::create_dir(&state_file).unwrap();

    character(&mut launched, 's');
    keys(
        &mut launched,
        &[KeyCode::Down, KeyCode::Down, KeyCode::Enter],
    );

    assert!(launched.app.settings.bell_enabled);
    assert!(matches!(launched.app.mode, Mode::Settings(_)));
    assert_eq!(launched.app.notices.len(), 1);
    assert!(
        launched.app.notices[0].lines[0].starts_with("Could not save the bell setting to "),
        "{:?}",
        launched.app.notices[0].lines
    );
    let rows = screen(&mut launched);
    assert_eq!(rows[4], "> Bell              on");
}
