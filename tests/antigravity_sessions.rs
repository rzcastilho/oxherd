#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Antigravity sessions through the main screen, in-process: `run_launch` with a real throwaway
//! tmux server (one `HostGuard` socket per test), a fake `antigravity` shell script on `PATH`, key
//! events fed to the `App`, a real `FileSink` on a temp state directory.

mod common;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oxherd::sessions::SessionId;
use oxherd::ui::terminal::RecordingBell;
use oxherd::ui::{Effect, Mode, NoticeKind, OutputContent, Selected};

use common::{
    AGENT_MARKER, ANTIGRAVITY, AntigravityRig, canonical, seed_sessions_of, state_dir, wait_until,
};

/// A value no other run of the test shares.
fn random_marker() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("secret-{}-{nanos}", std::process::id())
}

/// The text of every file under `dir`, with its path.
fn files_under(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push((path.display().to_string(), fs::read(&path).unwrap()));
        }
    }
    found
}

/// FR-001, FR-002 (quickstart §3 A, steps 1 and 2): the agent runs with no arguments, in the
/// project directory, with the environment the manager was started with.
#[test]
fn antigravity_runs_with_no_arguments_in_the_workspace() {
    let mut rig = AntigravityRig::new(
        |env| {
            env.fake_antigravity_recording_launch(AGENT_MARKER);
        },
        &random_marker(),
    );
    rig.create_default();
    rig.tick_until_row("the Antigravity row", "Antigravity");

    let record = rig.env.antigravity_launch_record_path();
    wait_until("the fake to record its launch", || {
        fs::read_to_string(&record).is_ok_and(|text| text.lines().count() == 3)
    });
    let text = fs::read_to_string(&record).unwrap();
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "args=0".to_string(),
            format!("pwd={}", rig.project.display()),
            "marker=set".to_string(),
        ]
    );
}

/// Contracts/state-store.md §3: neither the environment of the agent nor what it printed is ever
/// saved.
#[test]
fn no_secret_or_output_in_state() {
    let secret = random_marker();
    let output = format!("agent-output-{secret}");
    let mut rig = AntigravityRig::new(
        |env| {
            let body = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' \"${AGENT_MARKER}\" '{output}'\n\
                 printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
                 while :; do /bin/sleep 1; done\n"
            );
            env.write_script("antigravity", &body, 0o755);
        },
        &secret,
    );
    rig.create_default();
    // Ready held for two observations: the row leaves Starting for Idle, so a save has happened since.
    rig.tick_until_row("the row to be Idle", "◇ Idle");
    let screen = rig.rows().join("\n");
    assert!(
        screen.contains("Antigravity"),
        "the session row shows the tool:\n{screen}"
    );

    let files = files_under(&state_dir(&rig.env));
    assert!(!files.is_empty());
    for (path, bytes) in files {
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(&secret), "{path} holds the secret");
        assert!(!text.contains("agent-output"), "{path} holds agent output");
    }
    assert_eq!(rig.state()["sessions"][0]["tool"], "antigravity");
    assert_eq!(rig.state()["version"], 8);
}

/// D10, FR-013 to FR-015, SC-003 (quickstart §3 A, steps 3 to 5): a prompt held at creation
/// reaches the agent once, after it is ready and not before, and a restart does not send it again.
#[test]
fn held_prompt_is_delivered_once_after_ready() {
    const PROMPT: &str = "summarize the failing tests";
    let mut rig = AntigravityRig::new(
        |env| {
            env.fake_antigravity_waiting_for_ready();
        },
        &random_marker(),
    );
    let input = rig.env.antigravity_input_path();
    let received = || fs::read_to_string(&input).unwrap_or_default();
    rig.create_with_prompt(PROMPT);

    // The agent shows its startup screen for at least four polls: the row stays Starting and
    // nothing is typed.
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        rig.tick();
        thread::sleep(Duration::from_millis(50));
    }
    let row = rig.row_with("Antigravity").expect("the session row");
    assert!(row.contains("Starting"), "{row}");
    assert_eq!(received(), "");
    assert_eq!(rig.state()["sessions"][0]["pending_prompt"], PROMPT);

    // The agent is ready.
    fs::write(rig.env.antigravity_ready_trigger(), "").unwrap();
    let row = rig.tick_until_row("the row to be Idle", "◇ Idle");
    assert!(row.contains("Antigravity"), "{row}");
    wait_until("the prompt to reach the agent", || {
        rig.tick();
        received().contains(PROMPT)
    });
    // More polls: it is still one copy.
    for _ in 0..20 {
        rig.tick();
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(received().matches(PROMPT).count(), 1, "{:?}", received());
    let state = rig.state();
    assert_eq!(
        state["sessions"][0]["pending_prompt"],
        serde_json::Value::Null
    );
    assert_eq!(state["version"], 8);

    // A restart finds nothing held and sends nothing.
    let mut rig = rig.restart();
    rig.tick_until_row("the Antigravity row", "Antigravity");
    for _ in 0..20 {
        rig.tick();
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(received().matches(PROMPT).count(), 1, "{:?}", received());
    assert_eq!(
        rig.state()["sessions"][0]["pending_prompt"],
        serde_json::Value::Null
    );
}

/// FR-017, SC-011: a saved running session whose agent is asking for permission when oxherd starts
/// again shows Waiting, and the difference rings no bell.
#[test]
fn relaunch_shows_waiting_without_bell() {
    let mut rig = AntigravityRig::new(
        |env| {
            let body = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
                 while [ ! -e '{work}' ]; do /bin/sleep 0.05; done\n\
                 printf '\\033[2J\\033[H'\n\
                 printf '%s\\n' '⠋ Compiling the crate… (esc to interrupt)'\n\
                 while [ ! -e '{ask}' ]; do /bin/sleep 0.05; done\n\
                 printf '\\033[2J\\033[H'\n\
                 printf '%s\\n' ' Antigravity wants to run a command:' '' '   cargo test' '' \
                 ' Do you want to allow this?' ' ❯ 1. Yes' '   2. No'\n\
                 while :; do /bin/sleep 1; done\n",
                work = env.root().join("work").display(),
                ask = env.root().join("ask").display(),
            );
            env.write_script("antigravity", &body, 0o755);
        },
        &random_marker(),
    );
    rig.create_default();
    rig.tick_until_row("the row to be Idle", "◇ Idle");
    fs::write(rig.env.root().join("work"), "").unwrap();
    rig.tick_until_row("the row to be Working", "● Working");
    assert_eq!(rig.state()["sessions"][0]["status"], "working");
    // The agent asks while oxherd is not running.
    fs::write(rig.env.root().join("ask"), "").unwrap();

    let mut rig = rig.restart();
    let bell = RecordingBell::default();
    rig.launched.services.bell = Box::new(bell.clone());
    rig.tick_until_row("the row to be Waiting", "◆ Waiting");
    for _ in 0..10 {
        rig.tick();
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(bell.rings(), 0);
    let row = rig.row_with("Antigravity").expect("the session row");
    assert!(row.contains("◆ Waiting"), "{row}");
}

/// FR-016, FR-017 (quickstart §3 C): ended Antigravity records stay as `Exited` rows while the
/// executable is missing, the launch says so, and the form offers the tool that is installed.
#[test]
fn uninstalled_antigravity_ended_records_show_exited() {
    let mut rig = AntigravityRig::new(
        |env| {
            let project = canonical(&env.home().join("api"));
            seed_sessions_of(
                env,
                ANTIGRAVITY,
                &[(1, "api", project.to_str().unwrap(), false, false)],
                &[(1, 1, "first", "exited"), (2, 1, "second", "exited")],
            );
            env.fake_tool("claude");
        },
        &random_marker(),
    );

    let rows = rig.rows();
    let exited: Vec<_> = rows
        .iter()
        .filter(|row| row.contains("Exited") && row.contains("Antigravity"))
        .collect();
    assert_eq!(exited.len(), 2, "{rows:?}");
    let notice = rig
        .launched
        .app
        .notices
        .iter()
        .find(|notice| notice.kind == NoticeKind::MissingTools)
        .expect("the missing-tool notice");
    assert!(
        notice.lines[0].starts_with("Antigravity (antigravity) not found: sessions using"),
        "{:?}",
        notice.lines
    );

    rig.press_char('n');
    match &rig.launched.app.mode {
        Mode::NewSession(form) => {
            let offered: Vec<_> = form.tools.iter().map(|tool| tool.display_name).collect();
            assert_eq!(offered, ["Claude Code"]);
        }
        other => panic!("not the form: {other:?}"),
    }
}

/// FR-017: removing the executable does not touch an agent that already runs. Its row stays live
/// and Attach still works.
#[test]
fn running_agent_stays_live_after_executable_removed() {
    let mut rig = AntigravityRig::new(
        |env| {
            env.fake_antigravity_recording_launch(AGENT_MARKER);
        },
        &random_marker(),
    );
    rig.create_default();
    rig.tick_until_row("the row to be Idle", "◇ Idle");

    fs::remove_file(rig.env.bin().join("antigravity")).unwrap();
    for _ in 0..20 {
        rig.tick();
        thread::sleep(Duration::from_millis(50));
    }
    let row = rig.row_with("Antigravity").expect("the session row");
    assert!(row.contains("◇ Idle"), "{row}");
    assert!(!row.contains("Exited"), "{row}");

    rig.confirm();
    assert_eq!(rig.launched.app.effect, Some(Effect::Attach(SessionId(1))));
}

/// FR-019: an Antigravity that fails at launch is an `Exited` row, and what it printed is
/// readable in the final output view.
#[test]
fn antigravity_failing_at_launch_is_exited_with_output() {
    const LINE: &str = "Error: cannot start (sentinel-AG)";
    let mut rig = AntigravityRig::new(
        |env| {
            env.fake_tool_printing_and_exiting("antigravity", LINE, 1);
        },
        &random_marker(),
    );
    rig.create_default();
    rig.tick_until_row("the row to be Exited", "○ Exited");

    rig.launched.app.selected = Some(Selected::Session(SessionId(1)));
    rig.confirm();
    match &rig.launched.app.mode {
        Mode::FinalOutput(view) => {
            assert_eq!(view.content, OutputContent::Lines(vec![LINE.to_string()]));
        }
        other => panic!("not the final output view: {other:?}"),
    }
}
