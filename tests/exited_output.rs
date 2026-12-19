#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The final output of an ended session (feature 011, quickstart §3), in-process: `run_launch` on
//! a real private tmux host (one `HostGuard` socket per test), a fake agent tool that prints a
//! line and exits, key events fed to the `App`, and a real `FileSink` on a temp state directory.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::{Mode, OutputContent, Selected};
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use common::{
    ANTIGRAVITY, CLAUDE_CODE, HostGuard, IsolatedRig, TempEnv, ToolCase, canonical, choose_tool,
    git_output, key, launch_env, press, render_lines, seed_sessions, serialized, state_dir,
    type_text, wait_until, write_executable,
};

/// The locale of the user's terminal: tmux prints the tabs of its listing as `_` to a client whose
/// environment names no UTF-8 locale.
const LOCALE: &str = "C.UTF-8";

/// One project `api` in a temp home, a real private tmux host on its own socket, a launched main
/// screen, and fake agent tools on `PATH`. Fields drop in order: the launch first, then the host
/// guard (which kills every agent), then the environment directory.
struct Rig {
    launched: Launched,
    guard: HostGuard,
    env: TempEnv,
    tool: ToolCase,
}

impl Rig {
    /// A rig whose `tool` prints `line` and exits with `status`.
    fn failing_tool(tool: ToolCase, line: &str, status: i32) -> Self {
        Self::with_tool(tool, |env| {
            env.fake_tool_printing_and_exiting(tool.command, line, status);
        })
    }

    /// A rig whose `tool` prints `line` and then sleeps until it is stopped.
    fn sleeping_tool(tool: ToolCase, line: &str) -> Self {
        Self::with_tool(tool, |env| {
            env.fake_tool_printing_then_sleeping(tool.command, line);
        })
    }

    /// A rig where `install` writes the fake `tool`; the other session tool is installed too, so
    /// the form offers both.
    fn with_tool(tool: ToolCase, install: impl FnOnce(&TempEnv)) -> Self {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        env.symlink_real_tmux();
        install(&env);
        for other in [CLAUDE_CODE, ANTIGRAVITY] {
            if other.command != tool.command {
                env.fake_tool(other.command);
            }
        }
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
        let launched = launch(&env, &guard);
        Self {
            launched,
            guard,
            env,
            tool,
        }
    }

    /// Quits and starts oxherd again on the same state directory and the same host socket.
    fn relaunch(self) -> Self {
        let Self {
            launched,
            guard,
            env,
            tool,
        } = self;
        drop(launched);
        let launched = launch(&env, &guard);
        Self {
            launched,
            guard,
            env,
            tool,
        }
    }

    fn press_char(&mut self, c: char) {
        self.launched
            .app
            .handle_event(&key(c), &mut self.launched.services);
    }

    fn press_code(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.launched
            .app
            .handle_event(&press(code, modifiers), &mut self.launched.services);
    }

    /// `n`, then Enter: a session with the proposed name. Spawns are serialized against script
    /// writes in other test threads.
    fn create_default(&mut self) {
        self.press_char('n');
        choose_tool(
            &mut self.launched.app,
            &mut self.launched.services,
            self.tool,
        );
        serialized(|| self.press_code(KeyCode::Enter, KeyModifiers::NONE));
    }

    /// Ticks until the first session shows Exited; panics after ten seconds.
    fn tick_until_exited(&mut self) {
        let started = Instant::now();
        loop {
            let now = self.launched.services.timer.now();
            serialized(|| self.launched.app.tick(now, &mut self.launched.services));
            if self
                .launched
                .app
                .sessions
                .get(SessionId(1))
                .is_some_and(|session| session.status == SessionStatus::Exited)
            {
                return;
            }
            assert!(
                started.elapsed() <= Duration::from_secs(10),
                "the session never showed Exited: {:?}",
                self.launched.app.sessions
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ticks until `done` holds for the app; panics after ten seconds.
    fn tick_until(&mut self, what: &str, done: impl Fn(&oxherd::ui::App) -> bool) {
        let started = Instant::now();
        loop {
            let now = self.launched.services.timer.now();
            serialized(|| self.launched.app.tick(now, &mut self.launched.services));
            if done(&self.launched.app) {
                return;
            }
            assert!(
                started.elapsed() <= Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn select_session_1(&mut self) {
        self.launched.app.selected = Some(Selected::Session(SessionId(1)));
    }

    fn screen(&mut self, width: u16, height: u16) -> Vec<String> {
        render_lines(
            &mut self.launched.app,
            &self.launched.services,
            width,
            height,
        )
    }

    /// The rows of the open view, or a panic naming the mode.
    fn view_rows(&self) -> Vec<String> {
        match &self.launched.app.mode {
            Mode::FinalOutput(view) => match &view.content {
                OutputContent::Lines(rows) => rows.clone(),
                other => panic!("not the rows: {other:?}"),
            },
            other => panic!("not the view: {other:?}"),
        }
    }

    /// Whatever the pane of session 1 holds now.
    fn pane_text(&self) -> String {
        self.guard
            .tmux(&["capture-pane", "-p", "-S", "-", "-t", "=oxherd-1:"])
    }
}

/// `run_launch` in this process on the rig's directories and host socket, with the environment of
/// a user's terminal.
fn launch(env: &TempEnv, guard: &HostGuard) -> Launched {
    let mut launch = launch_env(env, &env.home());
    launch.agent_env = vec![
        (OsString::from("PATH"), env.path_value()),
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

/// Whether any file under `dir` holds `needle`.
fn tree_holds(dir: &Path, needle: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path: PathBuf = entry.path();
        if path.is_dir() {
            tree_holds(&path, needle)
        } else {
            fs::read(&path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        }
    })
}

/// Quickstart scenario B: a tool that dies at launch with a login error. The user reads the error
/// in the view, nothing typed reaches the dead pane, the view survives a manager restart, leaves
/// no copy in the state directory, and Delete releases the held output.
fn a_login_error_is_readable_and_stays_inside_the_manager(tool: ToolCase) {
    let mut rig = Rig::failing_tool(tool, "Error: not logged in (sentinel-B)", 1);

    rig.create_default();
    rig.tick_until_exited();
    rig.select_session_1();

    // Enter shows the sentinel under the read-only header, and the detach key as the only action.
    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(rig.view_rows(), ["Error: not logged in (sentinel-B)"]);
    let rows = rig.screen(60, 6);
    assert_eq!(
        rows[0].trim_end(),
        "\"session-1\" — final output (read-only)"
    );
    assert_eq!(rows[1].trim_end(), "Error: not logged in (sentinel-B)");
    assert_eq!(rows[5].trim_end(), "Ctrl+] Back");

    // Typing, Enter, and `q` leave the view open and reach no pane.
    let before = rig.pane_text();
    type_text(&mut rig.launched.app, &mut rig.launched.services, "abc");
    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    rig.press_char('q');
    assert!(matches!(rig.launched.app.mode, Mode::FinalOutput(_)));
    assert!(!rig.launched.app.should_quit);
    assert_eq!(rig.pane_text(), before);
    assert!(!before.contains("abc"), "{before:?}");
    assert_eq!(rig.view_rows(), ["Error: not logged in (sentinel-B)"]);

    // Ctrl+] returns to the list with the same row selected.
    rig.press_code(KeyCode::Char(']'), KeyModifiers::CONTROL);
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(1)))
    );

    // A manager restart on the same socket: the host still holds the ended pane.
    let mut rig = rig.relaunch();
    rig.tick_until_exited();
    rig.select_session_1();
    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(rig.view_rows(), ["Error: not logged in (sentinel-B)"]);
    rig.press_code(KeyCode::Char('5'), KeyModifiers::CONTROL);
    assert_eq!(rig.launched.app.mode, Mode::Browse);

    // The manager never wrote the output anywhere it keeps state (FR-012, SC-007).
    assert!(
        !tree_holds(&state_dir(&rig.env), "sentinel-B"),
        "the state directory holds the output"
    );

    // Delete releases the held output (FR-018): the host no longer lists the session.
    assert_eq!(rig.guard.pane_count(), 1);
    rig.press_char('X');
    serialized(|| rig.press_char('y'));
    assert!(rig.launched.app.sessions.get(SessionId(1)).is_none());
    wait_until("the host releases the ended pane", || {
        rig.guard.pane_count() == 0
    });
}

/// Quickstart scenario C: the machine restarts after the agent ended, so the host holds nothing.
/// The Exited row says its output is no longer available and offers Delete, never a blank screen
/// (SC-003, SC-005); `X` opens the list's own question and `y` removes the row.
fn a_machine_restart_ends_in_the_gone_message_and_delete(tool: ToolCase) {
    let mut rig = Rig::failing_tool(tool, "Error: not logged in (sentinel-C)", 1);
    rig.create_default();
    rig.tick_until_exited();
    rig.guard.tmux(&["kill-server"]);

    let mut rig = rig.relaunch();
    rig.tick_until_exited();
    rig.select_session_1();

    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(
        &rig.launched.app.mode,
        Mode::FinalOutput(view) if view.content == OutputContent::Gone
    ));
    let rows = rig.screen(100, 4);
    assert_eq!(
        rows[0].trim_end(),
        "\"session-1\": final output no longer available. Press X to delete it, or Ctrl+] to go back."
    );
    assert_eq!(rows[3].trim_end(), "X Delete  Ctrl+] Back  Esc Back");

    // `X` opens the Delete question of the list, and `y` removes the row.
    rig.press_char('X');
    assert!(matches!(rig.launched.app.mode, Mode::ConfirmDelete(_)));
    serialized(|| rig.press_char('y'));
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert!(rig.launched.app.sessions.get(SessionId(1)).is_none());
}

/// Opens the view on session 1 of `rig`, which must be Exited, and returns the first rows of a
/// 100×6 screen.
fn open_view_on_isolated(rig: &mut IsolatedRig) -> Vec<String> {
    rig.launched.app.selected = Some(Selected::Session(SessionId(1)));
    rig.press_code(KeyCode::Enter);
    rig.screen(100, 6)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect()
}

/// Ticks until session 1 shows Exited.
fn isolated_tick_until_exited(rig: &mut IsolatedRig) {
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
}

/// Ctrl+] from the view, and the checks that the list is back with session 1 selected.
fn detach_to_the_list(rig: &mut IsolatedRig) {
    rig.launched.app.handle_event(
        &press(KeyCode::Char(']'), KeyModifiers::CONTROL),
        &mut rig.launched.services,
    );
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(SessionId(1)))
    );
}

/// Quickstart scenario A: a tool that dies at launch in an isolated project. The untouched
/// workspace is removed (feature 004), yet the host still holds the ended pane, so the error stays
/// readable (US3, FR-008).
fn a_failed_launch_in_an_isolated_project_leaves_its_error_readable(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    rig.write_agent("printf '%s\\n' 'fatal: bad install (sentinel-A)'\nexit 1\n");
    let workspace = rig.workspace_path("session-1");

    rig.create_default();
    isolated_tick_until_exited(&mut rig);

    // The workspace was untouched, so the 004 rule removed it: no folder, no branch.
    assert!(!workspace.exists(), "{workspace:?} was not removed");
    assert_eq!(
        git_output(&rig.project, &["branch", "--list", "oxherd/*"]).trim(),
        ""
    );

    let rows = open_view_on_isolated(&mut rig);
    assert_eq!(rows[0], "\"session-1\" — final output (read-only)");
    assert_eq!(rows[1], "fatal: bad install (sentinel-A)");
    assert_eq!(rows[5], "Ctrl+] Back");

    detach_to_the_list(&mut rig);
}

/// The second case of scenario A: the program cannot be run, so `/bin/sh` itself prints the line
/// that says why. That line is the output the user reads (FR-008).
fn a_program_that_cannot_run_shows_the_shells_own_error(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    // An interpreter that does not exist: `exec "$0"` fails inside the pane's shell.
    write_executable(
        &rig.agents.claude(),
        "#!/nonexistent/oxherd-test-interpreter\n",
        0o755,
    );

    rig.create_default();
    isolated_tick_until_exited(&mut rig);

    let rows = open_view_on_isolated(&mut rig);
    assert_eq!(rows[0], "\"session-1\" — final output (read-only)");
    // The pane is 80 columns wide, so a long path wraps over two rows of the held output.
    let line = format!("{}{}", rows[1], rows[2]);
    assert!(
        line.contains(tool.command),
        "the shell's line does not name the program: {rows:?}"
    );
    // macOS's /bin/sh reports a missing interpreter as "Undefined error: 0".
    assert!(
        line.contains("not found")
            || line.contains("No such file")
            || line.contains("Undefined error"),
        "the shell's line does not say why: {rows:?}"
    );
    assert_eq!(rows[5], "Ctrl+] Back");

    detach_to_the_list(&mut rig);
}

/// Quickstart scenario D: Stop keeps the output, and a dead pane with no record is an Exited
/// Unassigned row that can be read and deleted (FR-015, FR-018, E-16).
fn stop_keeps_the_output_and_an_unrecorded_dead_pane_is_an_exited_row(tool: ToolCase) {
    let mut rig = Rig::sleeping_tool(tool, "still here (sentinel-D)");
    rig.create_default();
    wait_until("the agent to print its line", || {
        rig.pane_text().contains("sentinel-D")
    });
    rig.select_session_1();

    // `S`, `y`: the agent is hung up, the row turns Exited, and the output is still readable.
    rig.press_char('S');
    serialized(|| rig.press_char('y'));
    rig.tick_until("the stopped session to show Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(rig.view_rows(), ["still here (sentinel-D)"]);
    rig.press_code(KeyCode::Char(']'), KeyModifiers::CONTROL);
    assert_eq!(rig.launched.app.mode, Mode::Browse);

    // A host session with no record whose program prints a line and exits. The server already
    // runs with `remain-on-exit on`, so its pane stays.
    rig.guard.tmux(&[
        "new-session",
        "-d",
        "-s",
        "orphan",
        "-x",
        "80",
        "-y",
        "24",
        "printf '%s\\n' 'orphan (sentinel-E)'",
    ]);
    wait_until("the orphan pane to end", || {
        rig.guard
            .tmux(&["display-message", "-p", "-t", "=orphan:", "#{pane_dead}"])
            .trim()
            == "1"
    });

    // A manager restart discovers it as an Exited Unassigned row.
    let mut rig = rig.relaunch();
    let orphan = oxherd::session_host::Handle::listed("orphan");
    assert_eq!(
        rig.launched
            .app
            .unassigned
            .get(&orphan)
            .map(|row| row.status),
        Some(SessionStatus::Exited)
    );
    rig.launched.app.selected = Some(Selected::Unassigned(orphan.clone()));
    rig.press_code(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(rig.view_rows(), ["orphan (sentinel-E)"]);
    rig.press_code(KeyCode::Char(']'), KeyModifiers::CONTROL);
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Unassigned(orphan.clone()))
    );

    // Delete releases the host entry and removes the row.
    rig.press_char('X');
    assert!(matches!(
        rig.launched.app.mode,
        Mode::ConfirmDeleteUnassigned(_)
    ));
    serialized(|| rig.press_char('y'));
    assert!(rig.launched.app.unassigned.get(&orphan).is_none());
    let listed = rig.guard.tmux(&["list-sessions", "-F", "#{session_name}"]);
    assert!(!listed.lines().any(|line| line == "orphan"), "{listed}");
}

/// The Quick prompt on an Exited session: refused with the one message, no input opens, and
/// nothing reaches the ended pane, whichever tool ran it.
fn quick_prompt_on_an_exited_session_is_refused(tool: ToolCase) {
    let mut rig = Rig::failing_tool(tool, "Error: not logged in (sentinel-F)", 1);
    rig.create_default();
    rig.tick_until_exited();
    rig.select_session_1();
    let before = rig.pane_text();

    rig.press_char('p');

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    let notices: Vec<String> = rig
        .launched
        .app
        .notices
        .iter()
        .flat_map(|notice| notice.lines.clone())
        .collect();
    assert_eq!(
        notices,
        ["\"session-1\" has exited; press Enter to view its last output, or X to delete it."]
    );
    assert_eq!(rig.pane_text(), before);
}

for_both_tools!(
    quick_prompt_on_an_exited_session_is_refused,
    a_login_error_is_readable_and_stays_inside_the_manager,
    a_machine_restart_ends_in_the_gone_message_and_delete,
    a_failed_launch_in_an_isolated_project_leaves_its_error_readable,
    a_program_that_cannot_run_shows_the_shells_own_error,
    stop_keeps_the_output_and_an_unrecorded_dead_pane_is_an_exited_row,
);
