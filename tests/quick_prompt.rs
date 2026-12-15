#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Quick prompt and Spawn with prompt against a real throwaway tmux server.
//!
//! Each test runs `run_launch` in this process over a private tmux socket (one `HostGuard` per
//! test), with a fake `claude` that draws the screen a test sets and records every byte typed
//! into its pane (`fake_agent_screens_recording`). Keys go in as events and the screen is drawn on
//! a `TestBackend`. Every expectation is awaited with `wait_until_observed`; no wall-clock bound
//! is asserted.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::session_host::{AgentState, Handle};
use oxherd::sessions::SessionId;
use oxherd::ui::Selected;
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};

use common::{
    CLAUDE_CODE, HostGuard, TempEnv, ToolCase, antigravity_sample_body, canonical, choose_tool,
    fake_agent_screens_recording, key, launch_env, paste, press, real_tmux, render_lines,
    request_exit, seed_sessions, serialized, set_screen, set_screen_text, type_text,
    wait_until_observed,
};

/// The locale of the user's terminal; tmux prints control characters as `_` to a client whose
/// environment names no UTF-8 locale.
const LOCALE: &str = "C.UTF-8";

const HEIGHT: u16 = 24;

/// What tmux adds around a pasted prompt when the agent turned bracketed paste on.
const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

/// One project `api` in a temp home, a real private tmux host, a launched main screen, and a fake
/// `claude` that draws the screen the test sets and records its input in `out`. Fields drop in
/// order: the launch first, then the host guard (which kills every agent), then the environment.
struct Rig {
    launched: Launched,
    _guard: HostGuard,
    _env: TempEnv,
    screens: PathBuf,
    /// Every byte the agent received, appended by the agent itself.
    out: PathBuf,
    /// The monotonic time of the first tick; later ticks follow the real clock from there.
    started: Instant,
    origin: Duration,
    /// The session tool the fake agent stands for, and the form picks.
    tool: ToolCase,
}

impl Rig {
    /// A rig whose agent has turned bracketed paste on (`bracketed`) or not.
    fn new(bracketed: bool) -> Self {
        Self::for_tool(CLAUDE_CODE, bracketed)
    }

    /// [`Rig::new`] with the fake agent installed as `tool`.
    fn for_tool(tool: ToolCase, bracketed: bool) -> Self {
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
        let screens = fake_agent_screens_recording(&env, tool.command, &out, bracketed);
        let launched = launch(&env, &guard);
        let origin = launched.services.timer.now();
        Self {
            launched,
            _guard: guard,
            _env: env,
            screens,
            out,
            started: Instant::now(),
            origin,
            tool,
        }
    }

    fn event(&mut self, event: &Event) {
        self.launched
            .app
            .handle_event(event, &mut self.launched.services);
    }

    fn press_char(&mut self, c: char) {
        self.event(&key(c));
    }

    fn press_code(&mut self, code: KeyCode) {
        self.event(&press(code, KeyModifiers::NONE));
    }

    /// Enter, with the host serialized: the confirm talks to tmux.
    fn confirm(&mut self) {
        serialized(|| self.press_code(KeyCode::Enter));
    }

    fn type_text(&mut self, text: &str) {
        type_text(&mut self.launched.app, &mut self.launched.services, text);
    }

    fn paste(&mut self, text: &str) {
        paste(&mut self.launched.app, &mut self.launched.services, text);
    }

    /// `n`, the name `name` in place of the proposed one, and Enter.
    fn create(&mut self, name: &str) {
        self.press_char('n');
        choose_tool(
            &mut self.launched.app,
            &mut self.launched.services,
            self.tool,
        );
        for _ in 0..40 {
            self.press_code(KeyCode::Backspace);
        }
        self.type_text(name);
        self.confirm();
    }

    fn tick(&mut self) {
        let now = self.origin + self.started.elapsed();
        self.launched.app.tick(now, &mut self.launched.services);
    }

    fn rows(&mut self) -> Vec<String> {
        render_lines(&mut self.launched.app, &self.launched.services, 110, HEIGHT)
            .iter()
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    /// Ticks until a row reads `<status>  <name>  <tool>`.
    fn wait_for_status(&mut self, what: &str, status: &str, name: &str) {
        let wanted = format!("{status}  {name}  {}", self.tool.display);
        wait_until_observed(
            what,
            || {
                self.tick();
                self.rows()
            },
            |rows| rows.iter().any(|row| row.contains(&wanted)),
        );
    }

    /// The bytes the agent has received so far, as text (the tests send UTF-8 only).
    fn received(&self) -> String {
        String::from_utf8(fs::read(&self.out).unwrap_or_default()).unwrap()
    }

    /// Waits until the agent has received exactly `expected` in all, ticking the main screen
    /// meanwhile: a held prompt goes out on a tick.
    fn wait_for_received(&mut self, expected: &str) {
        wait_until_observed(
            "the agent to receive the prompt",
            || {
                self.tick();
                self.received()
            },
            |received| received.len() >= expected.len(),
        );
        assert_eq!(self.received(), expected);
    }

    /// The notice lines on the screen.
    fn screen_has(&mut self, text: &str) -> bool {
        self.rows().iter().any(|row| row.contains(text))
    }

    /// Creates `alpha` on a Waiting screen and waits for the row to show Waiting. The recording
    /// agent is raw by then, because a Waiting verdict takes several observations.
    fn waiting_session(&mut self) {
        set_screen(&self.screens, "waiting-question");
        self.create("alpha");
        self.wait_for_status("the row to show Waiting", "Waiting", "alpha");
        assert!(self.out.exists());
        assert_eq!(
            self.launched.app.selected,
            Some(Selected::Session(oxherd::sessions::SessionId(1)))
        );
    }

    /// A session `alpha` that takes a prompt at once: for Claude Code the Waiting screen of
    /// [`Rig::waiting_session`]; for Antigravity the ready screen, which leaves Starting for
    /// Working `?` after two observations (it never shows Waiting or Idle).
    fn live_session(&mut self) {
        if self.tool.command == CLAUDE_CODE.command {
            self.waiting_session();
            return;
        }
        set_screen_text(&self.screens, &antigravity_sample_body("ready-empty"));
        self.create("alpha");
        self.wait_for_status("the row to show Working ?", "Working ?", "alpha");
        assert!(self.out.exists());
        assert_eq!(
            self.launched.app.selected,
            Some(Selected::Session(oxherd::sessions::SessionId(1)))
        );
    }

    /// The screen of a session that is still starting: a login menu for Claude Code, a loading
    /// screen for Antigravity.
    fn show_starting(&self) {
        if self.tool.command == CLAUDE_CODE.command {
            set_screen(&self.screens, "starting-login");
        } else {
            set_screen_text(&self.screens, &antigravity_sample_body("starting-loading"));
        }
    }

    /// `p`, then `lines` typed with `Ctrl+J` between them, then Enter.
    fn send_lines(&mut self, lines: &[&str]) {
        self.press_char('p');
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                self.event(&press(KeyCode::Char('j'), KeyModifiers::CONTROL));
            }
            self.type_text(line);
        }
        self.confirm();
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

/// Quickstart §3 scenario 1.
fn waiting_session_receives_prompt_and_one_enter(tool: ToolCase) {
    let mut rig = Rig::for_tool(tool, true);
    rig.live_session();

    rig.send_lines(&["yes, run the tests"]);

    rig.wait_for_received(&format!("{PASTE_START}yes, run the tests{PASTE_END}\r"));
    assert!(rig.screen_has("Prompt sent to \"alpha\"."));
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(oxherd::sessions::SessionId(1)))
    );

    // The agent answers: the row follows its next screen. Antigravity's row is Working already.
    if tool.command == CLAUDE_CODE.command {
        set_screen(&rig.screens, "working-thinking");
        rig.wait_for_status("the row to show Working", "Working", "alpha");
    }
    // Nothing more was sent meanwhile.
    assert_eq!(
        rig.received(),
        format!("{PASTE_START}yes, run the tests{PASTE_END}\r")
    );
}

fn multi_line_prompt_arrives_as_one_paste_and_one_enter(tool: ToolCase) {
    let mut rig = Rig::for_tool(tool, true);
    rig.live_session();

    rig.send_lines(&["line one", "line two", "line three"]);

    rig.wait_for_received(&format!(
        "{PASTE_START}line one\nline two\nline three{PASTE_END}\r"
    ));
}

/// Quickstart §3 scenario 2.
fn plain_agent_receives_text_then_cr(tool: ToolCase) {
    let mut rig = Rig::for_tool(tool, false);
    rig.live_session();

    rig.send_lines(&["line one", "line two"]);

    rig.wait_for_received("line one\nline two\r");
}

fn shell_and_slash_characters_arrive_unchanged(tool: ToolCase) {
    let mut rig = Rig::for_tool(tool, false);
    rig.live_session();

    let mut expected = String::new();
    for prompt in [
        "/help $HOME",
        "!ls -la",
        "`id`; echo $(whoami) && rm -rf * | tee 'a' \"b\" \\n",
        "~/ #{session_name} %1 ; send-keys Enter",
    ] {
        rig.press_char('p');
        rig.type_text(prompt);
        rig.confirm();
        expected.push_str(prompt);
        expected.push('\r');
        rig.wait_for_received(&expected);
    }

    // The largest prompt the input takes, as one paste.
    let big = "0123456789".repeat(5_000);
    assert_eq!(big.chars().count(), 50_000);
    rig.press_char('p');
    rig.paste(&big);
    rig.confirm();
    expected.push_str(&big);
    expected.push('\r');
    rig.wait_for_received(&expected);
}

impl Rig {
    /// `p` on the project header, `prompt` typed into the form's initial prompt field, and Enter.
    /// The form proposes the name, so the session is `session-1`.
    fn spawn_with_prompt(&mut self, prompt: &str) {
        assert_eq!(
            self.launched.app.selected,
            Some(Selected::Project(oxherd::projects::ProjectId(1)))
        );
        self.press_char('p');
        self.type_text(prompt);
        self.confirm();
    }

    /// The `pending_prompt` of the saved session `index`, as the state file holds it.
    fn saved_pending_prompt(&self, index: usize) -> serde_json::Value {
        let state: serde_json::Value =
            serde_json::from_slice(&common::read_state(&self._env)).unwrap();
        state["sessions"][index]["pending_prompt"].clone()
    }
}

/// Quickstart §3 scenario 3.
#[test]
fn spawn_with_prompt_starting_then_working() {
    let mut rig = Rig::new(true);
    set_screen(&rig.screens, "starting-login");

    rig.spawn_with_prompt("fix the login bug");

    // The row is Starting, selected, and the prompt is saved but not sent.
    assert_eq!(
        rig.launched.app.selected,
        Some(Selected::Session(oxherd::sessions::SessionId(1)))
    );
    assert!(rig.screen_has("Starting  session-1  Claude Code"));
    assert_eq!(
        rig.saved_pending_prompt(0),
        serde_json::json!("fix the login bug")
    );

    // The agent shows its ready screen: the prompt arrives once and the saved copy is cleared.
    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_received(&format!("{PASTE_START}fix the login bug{PASTE_END}\r"));
    assert!(rig.screen_has("Held prompt sent to \"session-1\"."));
    assert_eq!(rig.saved_pending_prompt(0), serde_json::Value::Null);

    // The agent starts on the task: the row follows it to Working, and nothing more is sent.
    set_screen(&rig.screens, "working-thinking");
    rig.wait_for_status("the row to show Working", "Working", "session-1");
    assert_eq!(
        rig.received(),
        format!("{PASTE_START}fix the login bug{PASTE_END}\r")
    );
}

#[test]
fn starting_login_screen_receives_zero_bytes() {
    let mut rig = Rig::new(true);
    set_screen(&rig.screens, "starting-login");

    rig.spawn_with_prompt("do not type this into a login menu");

    // Wait until the observation of the session has decided its baseline (several agreeing
    // ticks of the login screen), then check that nothing reached the agent.
    wait_until_observed(
        "the login screen to be observed",
        || {
            rig.tick();
            rig.launched
                .app
                .observations
                .get(&oxherd::sessions::SessionId(1))
                .is_some_and(|observation| observation.decided)
        },
        |decided| *decided,
    );
    assert!(rig.screen_has("Starting  session-1  Claude Code"));
    assert_eq!(rig.received(), "");
    assert_eq!(
        rig.saved_pending_prompt(0),
        serde_json::json!("do not type this into a login menu")
    );
}

/// SC-003: the prompt is delivered once the agent shows its ready screen, however long that takes.
#[test]
fn held_prompt_reaches_agent_after_idle() {
    let mut rig = Rig::new(true);
    set_screen(&rig.screens, "starting-welcome-loading");

    rig.spawn_with_prompt("write the changelog");
    rig.wait_for_status("the row to show Starting", "Starting", "session-1");
    assert_eq!(rig.received(), "");

    // The agent works through a screen of its own first; a held prompt waits through Working.
    set_screen(&rig.screens, "working-thinking");
    rig.wait_for_status("the row to show Working", "Working", "session-1");
    assert_eq!(rig.received(), "");

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_received(&format!("{PASTE_START}write the changelog{PASTE_END}\r"));
    assert_eq!(rig.saved_pending_prompt(0), serde_json::Value::Null);
}

impl Rig {
    /// Quits and starts the manager again on the same state directory and the same host; the
    /// agent keeps running, its screen stays as set, and its record file keeps growing.
    fn relaunch(self) -> Self {
        let Self {
            launched,
            _guard,
            _env,
            screens,
            out,
            tool,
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
            out,
            started: Instant::now(),
            origin,
            tool,
        }
    }

    /// Every file under the state directory, as bytes, with its path.
    fn state_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut dirs = vec![common::state_dir(&self._env)];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let bytes = fs::read(&path).unwrap();
                    files.push((path, bytes));
                }
            }
        }
        files
    }
}

/// Quickstart §3 scenario 4: a prompt held for a Starting session survives a manager restart,
/// and the agent receives it exactly once.
#[test]
fn relaunch_while_held_delivers_once() {
    let mut rig = Rig::new(true);
    set_screen(&rig.screens, "starting-login");
    rig.create("alpha");
    rig.wait_for_status("the row to show Starting", "Starting", "alpha");

    rig.send_lines(&["hold this for the agent"]);

    assert!(rig.screen_has("Prompt held for \"alpha\"; it will be sent when the agent is ready."));
    assert_eq!(
        rig.saved_pending_prompt(0),
        serde_json::json!("hold this for the agent")
    );
    assert_eq!(rig.received(), "");

    // Quit and start again while the agent still shows its startup screen.
    let mut rig = rig.relaunch();
    rig.wait_for_status("the row to show Starting", "Starting", "alpha");
    assert_eq!(rig.received(), "");
    assert_eq!(
        rig.saved_pending_prompt(0),
        serde_json::json!("hold this for the agent")
    );

    // The agent is ready: the prompt arrives once.
    let expected = format!("{PASTE_START}hold this for the agent{PASTE_END}\r");
    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_received(&expected);
    assert_eq!(rig.saved_pending_prompt(0), serde_json::Value::Null);

    // Another restart finds nothing held: no second delivery.
    let mut rig = rig.relaunch();
    rig.wait_for_status("the row to show Idle", "Idle", "alpha");
    assert_eq!(rig.received(), expected);
    assert_eq!(rig.saved_pending_prompt(0), serde_json::Value::Null);
}

/// Quickstart §3 scenario 6: once delivered, the prompt text is nowhere in the state directory.
#[test]
fn prompt_text_absent_from_state_after_delivery() {
    const SENTINEL: &str = "SENTINEL-7f3a91c2-do-not-persist";

    let mut rig = Rig::new(true);
    set_screen(&rig.screens, "starting-login");
    rig.create("alpha");
    rig.wait_for_status("the row to show Starting", "Starting", "alpha");
    rig.send_lines(&[SENTINEL]);

    // While it is held, the saved state is the one place that has it.
    let held = rig
        .state_files()
        .iter()
        .filter(|(_, bytes)| String::from_utf8_lossy(bytes).contains(SENTINEL))
        .count();
    assert_eq!(held, 1, "only state.json holds a pending prompt");

    set_screen(&rig.screens, "idle-empty");
    rig.wait_for_received(&format!("{PASTE_START}{SENTINEL}{PASTE_END}\r"));
    assert_eq!(rig.saved_pending_prompt(0), serde_json::Value::Null);

    for (path, bytes) in rig.state_files() {
        assert!(
            !String::from_utf8_lossy(&bytes).contains(SENTINEL),
            "the prompt text is still in {}",
            path.display()
        );
    }
}

/// Quickstart §3 scenario 5: the agent ends while the input is open. The confirm is refused, the
/// text stays in the panel, and nothing reaches the agent's record or the saved state.
fn agent_exits_while_input_open_keeps_text(tool: ToolCase) {
    const TEXT: &str = "SENTINEL-still-wanted";

    let mut rig = Rig::for_tool(tool, true);
    rig.live_session();
    let received = rig.received();
    let state = common::read_state(&rig._env);

    rig.press_char('p');
    rig.type_text(TEXT);
    request_exit(&rig.screens);
    // The pane ends. No tick runs, so the row still shows Waiting and only the host knows.
    let handle = Handle::of(SessionId(1));
    wait_until_observed(
        "the agent's pane to end",
        || serialized(|| rig.launched.services.host.liveness()).state_of(&handle),
        |state| !matches!(state, AgentState::Alive(_)),
    );

    rig.confirm();

    let rows = rig.rows();
    let message =
        "\"alpha\" has exited; nothing was sent. Your text is still here; Esc discards it.";
    assert!(rows.iter().any(|row| row.contains(message)), "{rows:#?}");
    assert!(
        rows.iter().any(|row| row.contains("Prompt to \"alpha\"")),
        "{rows:#?}"
    );
    assert!(rows.iter().any(|row| row.contains(TEXT)), "{rows:#?}");
    // Nothing went to the agent, and nothing was saved.
    assert_eq!(rig.received(), received);
    assert_eq!(common::read_state(&rig._env), state);

    // Esc discards the text, as the message says.
    rig.press_code(KeyCode::Esc);
    assert!(!rig.screen_has(TEXT));
}

/// FR-007 and the single-prompt rule: a session that already holds a prompt refuses another, and
/// nothing reaches the agent while it starts, whichever tool it runs.
fn a_second_prompt_to_a_session_that_holds_one_is_refused(tool: ToolCase) {
    let mut rig = Rig::for_tool(tool, true);
    rig.show_starting();
    rig.create("alpha");
    rig.wait_for_status("the row to show Starting", "Starting", "alpha");
    rig.send_lines(&["first"]);
    assert!(rig.screen_has("Prompt held for \"alpha\"; it will be sent when the agent is ready."));

    rig.send_lines(&["second"]);

    assert!(rig.screen_has(
        "\"alpha\" already has a held prompt; this one was not sent. Your text is still here; Esc discards it."
    ));
    assert_eq!(rig.saved_pending_prompt(0), serde_json::json!("first"));
    assert_eq!(rig.received(), "");
}

for_both_tools!(
    waiting_session_receives_prompt_and_one_enter,
    multi_line_prompt_arrives_as_one_paste_and_one_enter,
    plain_agent_receives_text_then_cr,
    shell_and_slash_characters_arrive_unchanged,
    agent_exits_while_input_open_keeps_text,
    a_second_prompt_to_a_session_that_holds_one_is_refused,
);
