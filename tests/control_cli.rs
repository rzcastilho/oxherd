#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `oxherd ctl` against the real binary.

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use common::{
    FakeAgentDir, HostGuard, SESSION, TempEnv, TmuxTestServer, canonical, exit_file, real_tmux,
    response_files, seed_sessions, snapshot_dir, state_dir, wait_until, wait_until_observed,
};
use oxherd::control::args::USAGE;

/// US4-1, US4-2, SC-003: with no manager, the command waits for its timeout once, then fails with
/// the message and leaves no request behind. The test asserts the outcome, not the elapsed time.
#[test]
fn with_no_manager_ctl_list_fails_with_the_message_and_leaves_no_request() {
    let env = TempEnv::new();

    let run = env.run_ctl(&["list"]);

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "error: the manager is not running\n\
         unchanged: nothing was changed\n\
         next: start oxherd in a terminal, then run the command again\n"
    );
    let requests = env.home().join(".oxherd/control/requests");
    let left: Vec<_> = fs::read_dir(&requests)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "requests left behind: {left:?}");
}

/// US5-2 … US5-4, SC-007: every invalid form prints the usage text of contracts/cli.md §3 and
/// nothing else, exits 1, does not open the manager, and leaves `HOME` byte-identical.
#[test]
fn every_invalid_form_prints_usage_and_touches_nothing() {
    let forms: &[&[&str]] = &[
        &["ctl"],
        &["ctl", "output"],
        &["ctl", "output", ""],
        &["ctl", "list", "x"],
        &["ctl", "output", "a", "b"],
        &["ctl", "stop", "x"],
        &["list"],
        &["--help"],
        &["-h"],
        &["--version"],
        &["foo"],
    ];
    for form in forms {
        let env = TempEnv::new();
        let before = snapshot_dir(&env.home());

        let run = env.run_with_args(form);

        assert_eq!(run.code(), Some(1), "{form:?}: stderr: {}", run.stderr);
        assert_eq!(run.stdout, "", "{form:?}");
        assert_eq!(run.stderr, USAGE, "{form:?}");
        assert_eq!(
            snapshot_dir(&env.home()),
            before,
            "{form:?}: the disk was touched"
        );
    }
}

/// C-15, FR-009: an argument that is not valid UTF-8 is usage as well.
#[test]
fn an_argument_that_is_not_utf8_prints_usage_and_touches_nothing() {
    use std::os::unix::ffi::OsStringExt;

    let env = TempEnv::new();
    let before = snapshot_dir(&env.home());
    let mut command = env.binary_command();
    command
        .arg("ctl")
        .arg("output")
        .arg(std::ffi::OsString::from_vec(vec![b'a', 0xff]));

    let run = common::run_command(command);

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, USAGE);
    assert_eq!(snapshot_dir(&env.home()), before, "the disk was touched");
}

/// A manager in a private tmux server with fake agents, for the end-to-end run. Fields drop in
/// order: the pane that runs the binary first, then the host guard, which kills every agent and the
/// private session host, then the directories.
struct ManagerRun {
    server: TmuxTestServer,
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
}

impl ManagerRun {
    /// One project `api`, whose directory is created below `HOME`.
    fn new() -> Self {
        Self::with_project("api")
    }

    /// One project shown as `name`, whose directory `api` is created below `HOME`.
    fn with_project(name: &str) -> Self {
        let env = TempEnv::new();
        let agents = FakeAgentDir::new();
        symlink(real_tmux(), agents.path().join("tmux")).unwrap();
        // A second tool that is installed, so no missing-tool notice takes rows of the screen.
        common::write_executable(&agents.path().join("agy"), "#!/bin/sh\nexit 0\n", 0o755);
        let path = env.home().join("api");
        fs::create_dir_all(&path).unwrap();
        let path = canonical(&path).to_string_lossy().into_owned();
        seed_sessions(&env, &[(1, name, path.as_str(), false, false)], &[]);
        let guard = HostGuard::for_binary();
        let server = TmuxTestServer::new(&env);
        Self {
            server,
            guard,
            agents,
            env,
        }
    }

    /// `PATH` of the binary and of every agent: the fake agents, then tmux and the system tools.
    fn path(&self) -> OsString {
        let mut dirs = vec![self.agents.path().to_path_buf()];
        dirs.extend(real_tmux().parent().map(Path::to_path_buf));
        dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        std::env::join_paths(dirs).unwrap()
    }

    fn start(&self) {
        let command = format!(
            "env -i PATH='{}' HOME='{}' TERM=xterm-256color NO_COLOR=1 LANG=C.UTF-8 \
             TMUX_TMPDIR='{}' '{}'; echo exit=$? > '{}'; sleep 30",
            self.path().to_string_lossy(),
            self.env.home().display(),
            self.guard.tmux_tmpdir().unwrap().display(),
            env!("CARGO_BIN_EXE_oxherd"),
            exit_file(&self.env).display(),
        );
        self.server.new_session(SESSION, 120, 12, Some(&command));
    }

    fn screen(&self) -> String {
        self.server.capture_pane(SESSION)
    }

    fn wait_for_text(&self, what: &str, text: &str) {
        wait_until_observed(what, || self.screen(), |screen| screen.contains(text));
    }

    /// `n` and Enter: a session with the proposed name, selected once the row shows.
    fn create_session(&self, name: &str) {
        self.server.send_keys(SESSION, &["n"]);
        self.wait_for_text("the new-session form", "Enter Create");
        self.server.send_keys(SESSION, &["Enter"]);
        wait_until_observed(
            "the new session row",
            || self.screen(),
            |screen| !screen.contains("Enter Create") && screen.contains(name),
        );
    }

    /// The `control_request` lines of the activity log, parsed.
    fn control_entries(&self) -> Vec<serde_json::Value> {
        let text =
            fs::read_to_string(state_dir(&self.env).join("activity.log")).unwrap_or_default();
        text.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|entry| entry["kind"] == "control_request")
            .collect()
    }
}

/// Quickstart §3 End to end, FR-024, FR-020: the manager runs in a private tmux with fake agents;
/// `oxherd ctl list` and `oxherd ctl output <name>` exit 0 with parseable JSON that holds the
/// seeded sessions, `responses/` is empty afterward, and the activity log gained one
/// `control_request` line per call.
#[test]
fn ctl_list_and_output_answer_from_a_running_manager() {
    let run = ManagerRun::new();
    common::write_executable(
        &run.agents.claude(),
        "#!/bin/sh\necho control-e2e-marker\nwhile :; do sleep 1; done\n",
        0o755,
    );
    run.start();
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.create_session("session-2");
    wait_until("the agent of session-1 to print its marker", || {
        run.guard
            .tmux(&["capture-pane", "-p", "-t", "=oxherd-1:"])
            .contains("control-e2e-marker")
    });
    assert!(run.control_entries().is_empty());

    let list = run.env.run_ctl(&["list"]);

    assert_eq!(list.code(), Some(0), "stderr: {}", list.stderr);
    assert_eq!(list.stderr, "");
    assert!(list.stdout.ends_with('\n'), "{}", list.stdout);
    let document: serde_json::Value = serde_json::from_str(&list.stdout).unwrap();
    assert_eq!(document["version"], 1);
    let projects = document["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1, "{document}");
    assert_eq!(projects[0]["name"], "api");
    let names: Vec<&str> = projects[0]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| session["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["session-1", "session-2"], "{document}");
    for session in projects[0]["sessions"].as_array().unwrap() {
        assert_eq!(session["project"], "api");
        assert_eq!(session["tool"], "claude");
        assert!(session["status"].is_string(), "{session}");
    }

    let output = run.env.run_ctl(&["output", "session-1"]);

    assert_eq!(output.code(), Some(0), "stderr: {}", output.stderr);
    assert_eq!(output.stderr, "");
    let document: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
    assert_eq!(document["version"], 1);
    assert_eq!(document["session"], "api/session-1");
    assert_eq!(document["source"], "screen");
    let lines: Vec<&str> = document["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line.as_str().unwrap())
        .collect();
    assert!(lines.contains(&"control-e2e-marker"), "{lines:?}");

    assert_eq!(response_files(&run.env), Vec::<String>::new());
    let entries = run.control_entries();
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0]["verb"], "list");
    assert_eq!(entries[0]["outcome"], "ok");
    assert!(entries[0].get("session").is_none(), "{}", entries[0]);
    assert_eq!(entries[1]["verb"], "output");
    assert_eq!(entries[1]["session"], "session-1");
    assert_eq!(entries[1]["outcome"], "ok");
}

/// US2-3, FR-007: an unknown name fails with the message, exit 1 and an empty stdout, and the
/// activity log holds one failed entry with its reason.
#[test]
fn ctl_output_of_an_unknown_name_fails_with_the_message() {
    let run = ManagerRun::new();
    run.start();
    run.wait_for_text("the project list", "▾ ");

    let output = run.env.run_ctl(&["output", "nope"]);

    assert_eq!(output.code(), Some(1), "stderr: {}", output.stderr);
    assert_eq!(output.stdout, "");
    assert!(
        output
            .stderr
            .starts_with("error: no session matches \"nope\"\n"),
        "{}",
        output.stderr
    );
    assert_eq!(response_files(&run.env), Vec::<String>::new());
    let entries = run.control_entries();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["verb"], "output");
    assert_eq!(entries[0]["session"], "nope");
    assert_eq!(entries[0]["outcome"], "failed");
    assert_eq!(entries[0]["reason"], "unknown_session");
}

/// SC-008: a project name and screen lines with quotes, backslashes and non-ASCII text come back
/// through the real binary as identical strings.
#[test]
fn ctl_documents_read_back_names_and_lines_with_special_characters() {
    const NAME: &str = "we\"b \\ ünï ✓";
    const LINE: &str = "say \"hi\" \\ ünï ✓";
    let run = ManagerRun::with_project(NAME);
    common::write_executable(
        &run.agents.claude(),
        "#!/bin/sh\nprintf '%s\\n' 'say \"hi\" \\ ünï ✓'\nwhile :; do sleep 1; done\n",
        0o755,
    );
    run.start();
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    wait_until("the agent to print its line", || {
        run.guard
            .tmux(&["capture-pane", "-p", "-t", "=oxherd-1:"])
            .contains("ünï")
    });

    let list = run.env.run_ctl(&["list"]);

    assert_eq!(list.code(), Some(0), "stderr: {}", list.stderr);
    let document: serde_json::Value = serde_json::from_str(&list.stdout).unwrap();
    assert_eq!(document["projects"][0]["name"], NAME);
    assert_eq!(document["projects"][0]["sessions"][0]["project"], NAME);

    let output = run.env.run_ctl(&["output", &format!("{NAME}/session-1")]);

    assert_eq!(output.code(), Some(0), "stderr: {}", output.stderr);
    let document: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
    assert_eq!(document["session"], format!("{NAME}/session-1"));
    let lines: Vec<&str> = document["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line.as_str().unwrap())
        .collect();
    assert!(lines.contains(&LINE), "{lines:?}");
}
