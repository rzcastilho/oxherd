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
        &["ctl", "stop"],
        // contracts/cli.md §1 "anything else" (US6-1 … US6-3).
        &["ctl", "send"],
        &["ctl", "send", "x"],
        &["ctl", "send", "x", "a", "b"],
        &["ctl", "send", "", "p"],
        &["ctl", "stop", "a", "b"],
        &["ctl", "stop", ""],
        &["ctl", "spawn"],
        &["ctl", "spawn", "p"],
        &["ctl", "spawn", "p", "n", "extra"],
        &["ctl", "spawn", "", "n"],
        &["ctl", "spawn", "p", ""],
        &["ctl", "spawn", "p", "n", "--tool"],
        &["ctl", "spawn", "p", "n", "--prompt"],
        &[
            "ctl", "spawn", "p", "n", "--tool", "claude", "--tool", "claude",
        ],
        &["ctl", "spawn", "p", "n", "--no-isolation", "--no-isolation"],
        &["ctl", "spawn", "p", "n", "--verbose"],
        &["ctl", "delete", "x"],
        &["ctl", "cleanup"],
        &["ctl", "settings"],
        &["list"],
        &["--help"],
        &["-h"],
        &["--version", "x"],
        &["-V"],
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

/// US6-6, FR-009, SC-007: with no manager an action ends with the message that says it may still
/// have been carried out, and leaves no request behind. The real binary waits for its timeout, so
/// this is the one action that does.
#[test]
fn with_no_manager_ctl_stop_says_the_action_may_still_have_been_carried_out() {
    let env = TempEnv::new();

    let run = common::ctl_stop(&env, "x");

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "error: the manager did not answer\n\
         unchanged: the action may still have been carried out\n\
         next: run oxherd ctl list to check, then run the command again if needed\n"
    );
    let requests = env.home().join(".oxherd/control/requests");
    let left: Vec<_> = fs::read_dir(&requests)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "requests left behind: {left:?}");
}

/// US6-1: the forms that look odd but are valid reach the manager, which refuses them with its own
/// message and not with the usage text. `ctl send x --help` takes `--help` as the prompt.
#[test]
fn the_passed_through_forms_are_served_by_the_manager_not_refused_as_usage() {
    let run = ManagerRun::new();
    run.start();
    run.wait_for_text("the project list", "▾ ");
    let forms: &[(&[&str], &str)] = &[
        (&["send", "x", ""], "error: no session matches \"x\"\n"),
        (
            &["send", "x", "--help"],
            "error: no session matches \"x\"\n",
        ),
        (
            &["spawn", "api", "n", "--prompt", ""],
            "error: the initial prompt is empty\n",
        ),
        (
            &["spawn", "api", "n", "--tool", "vim"],
            "error: the tool \"vim\" is not installed\n",
        ),
    ];
    for (args, expected) in forms {
        let output = run.env.run_ctl(args);

        assert_eq!(
            output.code(),
            Some(1),
            "{args:?}: stderr: {}",
            output.stderr
        );
        assert_eq!(output.stdout, "", "{args:?}");
        assert_ne!(output.stderr, USAGE, "{args:?}");
        assert!(
            output.stderr.starts_with(expected),
            "{args:?}: {}",
            output.stderr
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
        let path = env.home().join("api");
        fs::create_dir_all(&path).unwrap();
        let path = canonical(&path).to_string_lossy().into_owned();
        seed_sessions(&env, &[(1, name, path.as_str(), false, false)], &[]);
        Self::over(env)
    }

    /// One project `api`: a git repository with a commit, registered in the saved state of a
    /// fresh environment.
    fn with_repository() -> (Self, common::RegisteredRepo) {
        let env = TempEnv::new();
        let repository = common::register_repository(&env, "api");
        (Self::over(env), repository)
    }

    /// The run over `env`, whose saved state is seeded: fake agents next to the real tmux, and a
    /// private tmux server for the pane that runs the binary.
    fn over(env: TempEnv) -> Self {
        let agents = FakeAgentDir::new();
        symlink(real_tmux(), agents.path().join("tmux")).unwrap();
        // A second tool that is installed, so no missing-tool notice takes rows of the screen.
        common::write_executable(&agents.path().join("agy"), "#!/bin/sh\nexit 0\n", 0o755);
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

    /// The `control_request` entries once `count` of them are of `verb` (`None` counts every
    /// verb). The manager writes the answer before the entry, so the entry of a call may not be
    /// in the log yet when `oxherd ctl` returns: waiting here keeps a read after the last call
    /// from depending on that order.
    fn control_entries_after(&self, count: usize, verb: Option<&str>) -> Vec<serde_json::Value> {
        let mut entries = Vec::new();
        wait_until(&format!("{count} control_request entries"), || {
            entries = self.control_entries();
            let counted = entries
                .iter()
                .filter(|entry| verb.is_none_or(|verb| entry["verb"] == verb))
                .count();
            counted >= count
        });
        entries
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
    let entries = run.control_entries_after(2, None);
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
    let entries = run.control_entries_after(1, None);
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

/// A fake `claude` that draws a screen the detection reads as Idle, then records every byte typed
/// into its pane in the returned file. The row of the session reads Idle once the manager has seen
/// the screen twice, so a prompt sent after that goes out at once.
fn idle_recording_agent(run: &ManagerRun) -> PathBuf {
    let screen = run.env.root().join("idle-screen");
    fs::write(&screen, common::sample_body("idle-empty")).unwrap();
    let record = run.env.root().join("agent-input");
    common::write_executable(
        &run.agents.claude(),
        format!(
            "#!/bin/sh\nprintf '\\033[H\\033[2J'\ncat '{screen}'\n: >> '{record}'\nstty raw -echo\nexec cat >> '{record}'\n",
            screen = screen.display(),
            record = record.display(),
        ),
        0o755,
    );
    record
}

/// US1-1, US1-12, FR-012, FR-024, quickstart §3 End to end: `ctl send` of a prompt with quotes,
/// `$(…)`, backticks, a line break, and non-ASCII text reaches the agent unchanged and prints one
/// `sent` document with exit 0; a refusal exits 1 with an empty stdout, and no prompt text reaches
/// the activity log.
#[test]
fn ctl_send_types_the_prompt_into_the_agent_unchanged() {
    const TEXT: &str =
        "say \"hi\" 'there' $(echo pwned) `echo pwned2` ${HOME}\nline two — café 日本";
    let run = ManagerRun::new();
    let record = idle_recording_agent(&run);
    run.start();
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.wait_for_text("the Idle row", "Idle  session-1");

    let sent = run.env.run_ctl(&["send", "session-1", TEXT]);

    assert_eq!(sent.code(), Some(0), "stderr: {}", sent.stderr);
    assert_eq!(sent.stderr, "");
    assert!(sent.stdout.ends_with('\n'), "{}", sent.stdout);
    assert_eq!(sent.stdout.lines().count(), 1, "{}", sent.stdout);
    let document: serde_json::Value = serde_json::from_str(&sent.stdout).unwrap();
    assert_eq!(
        document,
        serde_json::json!({"version": 1, "session": "api/session-1", "delivery": "sent"})
    );
    // The paste and one Enter: the text as given, then a carriage return.
    let expected = format!("{TEXT}\r");
    wait_until_observed(
        "the agent to receive the prompt",
        || fs::read(&record).unwrap_or_default(),
        |received| received.len() >= expected.len(),
    );
    assert_eq!(fs::read(&record).unwrap(), expected.as_bytes());
    assert_eq!(response_files(&run.env), Vec::<String>::new());

    let empty = run.env.run_ctl(&["send", "session-1", ""]);

    assert_eq!(empty.code(), Some(1), "stderr: {}", empty.stderr);
    assert_eq!(empty.stdout, "");
    assert!(
        empty.stderr.starts_with("error: the prompt is empty\n"),
        "{}",
        empty.stderr
    );
    assert!(
        empty.stderr.contains("nothing was sent"),
        "{}",
        empty.stderr
    );
    let unknown = run.env.run_ctl(&["send", "nope", "hello"]);
    assert_eq!(unknown.code(), Some(1), "stderr: {}", unknown.stderr);
    assert_eq!(unknown.stdout, "");
    assert!(
        unknown
            .stderr
            .starts_with("error: no session matches \"nope\"\n"),
        "{}",
        unknown.stderr
    );
    // Nothing more reached the agent.
    assert_eq!(fs::read(&record).unwrap(), expected.as_bytes());

    let entries = run.control_entries_after(3, None);
    let shown: Vec<(&str, &str, Option<&str>)> = entries
        .iter()
        .map(|entry| {
            (
                entry["verb"].as_str().unwrap(),
                entry["outcome"].as_str().unwrap(),
                entry["reason"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("send", "ok", None),
            ("send", "failed", Some("bad_prompt")),
            ("send", "failed", Some("unknown_session")),
        ]
    );
    let log = fs::read_to_string(state_dir(&run.env).join("activity.log")).unwrap_or_default();
    assert!(!log.contains("pwned"), "the prompt reached the log: {log}");
    assert!(
        !log.contains("line two"),
        "the prompt reached the log: {log}"
    );
}

/// The branches `oxherd` made in `repository`, one name per line.
fn oxherd_branches(repository: &Path) -> String {
    common::git_output(repository, &["branch", "--list", "oxherd/*"])
        .lines()
        .map(|line| line.trim_start_matches(['*', '+', ' ']))
        .collect::<Vec<_>>()
        .join("\n")
}

/// US2-1, US2-14, FR-012, quickstart §3 End to end: `ctl spawn api fix-login --prompt …` against a
/// real repository exits 0 and prints one `spawn` document; `ctl list` shows the session on its own
/// branch, the branch and the worktree exist, and the agent receives the prompt at its first Idle.
#[test]
fn ctl_spawn_starts_a_session_on_its_own_branch_and_delivers_the_prompt() {
    const PROMPT: &str = "fix the login test, \"quoted\" $(echo pwned) café";
    let (run, repository) = ManagerRun::with_repository();
    let record = idle_recording_agent(&run);
    run.start();
    run.wait_for_text("the project list", "▾ ");

    let spawned = common::ctl_spawn(&run.env, "api", "fix-login", &["--prompt", PROMPT]);

    assert_eq!(spawned.code(), Some(0), "stderr: {}", spawned.stderr);
    assert_eq!(spawned.stderr, "");
    assert!(spawned.stdout.ends_with('\n'), "{}", spawned.stdout);
    assert_eq!(spawned.stdout.lines().count(), 1, "{}", spawned.stdout);
    let document: serde_json::Value = serde_json::from_str(&spawned.stdout).unwrap();
    assert_eq!(document["version"], 1);
    assert_eq!(document["session"], "api/fix-login");
    assert_eq!(document["project"], "api");
    assert_eq!(document["project_path"], repository.path.to_str().unwrap());
    assert_eq!(document["tool"], "claude");
    assert_eq!(document["prompt_pending"], true);
    let location = &document["location"];
    assert_eq!(location["kind"], "workspace");
    assert_eq!(location["removed"], false);
    let branch = location["branch"].as_str().unwrap().to_string();
    assert!(branch.starts_with("oxherd/fix-login"), "{branch}");
    let workspace = PathBuf::from(location["path"].as_str().unwrap());
    assert!(workspace.is_dir(), "{}", workspace.display());
    assert_eq!(oxherd_branches(&repository.path), branch);
    assert_eq!(response_files(&run.env), Vec::<String>::new());

    let listed = run.env.run_ctl(&["list"]);
    assert_eq!(listed.code(), Some(0), "stderr: {}", listed.stderr);
    let list: serde_json::Value = serde_json::from_str(&listed.stdout).unwrap();
    let sessions = list["projects"][0]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "{list}");
    assert_eq!(sessions[0]["name"], "fix-login");
    assert_eq!(sessions[0]["location"]["kind"], "workspace");
    assert_eq!(sessions[0]["location"]["branch"], branch.as_str());

    // The prompt reaches the agent once, at its first Idle: the text, then one Enter.
    let expected = format!("{PROMPT}\r");
    wait_until_observed(
        "the agent to receive the initial prompt",
        || fs::read(&record).unwrap_or_default(),
        |received| received.len() >= expected.len(),
    );
    assert_eq!(fs::read(&record).unwrap(), expected.as_bytes());
    let entries = run.control_entries_after(2, None);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0]["verb"], "spawn");
    assert_eq!(entries[0]["outcome"], "ok");
    let log = fs::read_to_string(state_dir(&run.env).join("activity.log")).unwrap_or_default();
    assert!(!log.contains("pwned"), "the prompt reached the log: {log}");
}

/// US2-3: `--no-isolation` runs in the project directory and creates no branch and no worktree.
#[test]
fn ctl_spawn_without_isolation_creates_no_branch() {
    let (run, repository) = ManagerRun::with_repository();
    idle_recording_agent(&run);
    run.start();
    run.wait_for_text("the project list", "▾ ");

    let spawned = common::ctl_spawn(&run.env, "api", "quick-look", &["--no-isolation"]);

    assert_eq!(spawned.code(), Some(0), "stderr: {}", spawned.stderr);
    let document: serde_json::Value = serde_json::from_str(&spawned.stdout).unwrap();
    assert_eq!(document["session"], "api/quick-look");
    assert_eq!(document["prompt_pending"], false);
    assert_eq!(
        document["location"],
        serde_json::json!({"kind": "directory", "path": repository.path.to_str().unwrap()})
    );
    assert_eq!(oxherd_branches(&repository.path), "");
    let worktrees = common::git_output(&repository.path, &["worktree", "list", "--porcelain"]);
    assert_eq!(worktrees.matches("worktree ").count(), 1, "{worktrees}");
}

/// Everything a refused `spawn` must leave as it was: the repository (the files and the refs), the
/// worktrees folder, the saved state, and the panes of the host.
fn before_and_after(run: &ManagerRun, repository: &Path) -> impl PartialEq + std::fmt::Debug {
    let state = fs::read(state_dir(&run.env).join("state.json")).unwrap();
    (
        snapshot_dir(repository),
        common::git_output(repository, &["for-each-ref"]),
        common::git_output(repository, &["worktree", "list", "--porcelain"]),
        snapshot_dir(&common::oxherd_dir(&run.env).join("worktrees")),
        state,
        run.guard.pane_count(),
    )
}

/// US2-7, SC-005, FR-014: a branch that makes the workspace impossible makes `spawn` exit 1 with
/// the reason, and the repository, the saved state, and the host are as before.
#[test]
fn ctl_spawn_that_cannot_make_its_workspace_changes_nothing() {
    const PROMPT: &str = "secret prompt text";
    let (run, repository) = ManagerRun::with_repository();
    idle_recording_agent(&run);
    // A branch called `oxherd` stands in the way of every `oxherd/<name>` branch.
    common::git_output(&repository.path, &["branch", "oxherd"]);
    run.start();
    run.wait_for_text("the project list", "▾ ");
    let before = before_and_after(&run, &repository.path);

    let refused = common::ctl_spawn(&run.env, "api", "fix-login", &["--prompt", PROMPT]);

    assert_eq!(refused.code(), Some(1), "stderr: {}", refused.stderr);
    assert_eq!(refused.stdout, "");
    assert!(
        refused
            .stderr
            .starts_with("error: the workspace for api/fix-login could not be created\n"),
        "{}",
        refused.stderr
    );
    assert!(
        refused.stderr.contains("branch oxherd already exists"),
        "{}",
        refused.stderr
    );
    assert!(
        refused.stderr.contains("nothing was created"),
        "{}",
        refused.stderr
    );
    assert!(!refused.stderr.contains(PROMPT), "{}", refused.stderr);
    assert!(
        before == before_and_after(&run, &repository.path),
        "the repository, the saved state, or the host changed"
    );
    let listed = run.env.run_ctl(&["list"]);
    let list: serde_json::Value = serde_json::from_str(&listed.stdout).unwrap();
    assert_eq!(list["projects"][0]["sessions"], serde_json::json!([]));
    let entries = run.control_entries();
    assert_eq!(entries[0]["verb"], "spawn");
    assert_eq!(entries[0]["outcome"], "failed");
    assert_eq!(entries[0]["reason"], "workspace_failed");
    let log = fs::read_to_string(state_dir(&run.env).join("activity.log")).unwrap_or_default();
    assert!(!log.contains(PROMPT), "the prompt reached the log: {log}");
}

/// US3-1, US3-2, US3-6, FR-016, quickstart §3 End to end: `ctl stop` of a live fake agent that
/// ignores the hang-up exits 0 with `stopping`; a repeat during the grace period exits 0 with
/// `already_stopping`; `ctl list` later shows the session `exited`; `ctl stop` of the Exited
/// session exits 1 with the message.
#[test]
fn ctl_stop_ends_the_session_and_a_repeat_or_a_late_stop_says_so() {
    let run = ManagerRun::new();
    // The agent ignores the hang-up, so the stop is still running when the repeat arrives and the
    // kill after the grace period ends it.
    common::write_executable(
        &run.agents.claude(),
        "#!/bin/sh\ntrap '' HUP\necho stop-e2e-marker\nwhile :; do sleep 1; done\n",
        0o755,
    );
    run.start();
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    wait_until("the agent of session-1 to print its marker", || {
        run.guard
            .tmux(&["capture-pane", "-p", "-t", "=oxherd-1:"])
            .contains("stop-e2e-marker")
    });

    let stopped = run.env.run_ctl(&["stop", "session-1"]);

    assert_eq!(stopped.code(), Some(0), "stderr: {}", stopped.stderr);
    assert_eq!(stopped.stderr, "");
    assert_eq!(stopped.stdout.lines().count(), 1, "{}", stopped.stdout);
    let document: serde_json::Value = serde_json::from_str(&stopped.stdout).unwrap();
    assert_eq!(
        document,
        serde_json::json!({"version": 1, "session": "api/session-1", "outcome": "stopping"})
    );

    let repeat = run.env.run_ctl(&["stop", "session-1"]);

    assert_eq!(repeat.code(), Some(0), "stderr: {}", repeat.stderr);
    assert_eq!(repeat.stderr, "");
    let document: serde_json::Value = serde_json::from_str(&repeat.stdout).unwrap();
    assert_eq!(
        document,
        serde_json::json!({"version": 1, "session": "api/session-1", "outcome": "already_stopping"})
    );

    // The kill follows the grace period, and the next observation shows the session Exited.
    wait_until_observed(
        "the session to be exited",
        || run.env.run_ctl(&["list"]).stdout,
        |listed| {
            serde_json::from_str::<serde_json::Value>(listed)
                .map(|list| list["projects"][0]["sessions"][0]["status"] == "exited")
                .unwrap_or(false)
        },
    );

    let late = run.env.run_ctl(&["stop", "session-1"]);

    assert_eq!(late.code(), Some(1), "stderr: {}", late.stderr);
    assert_eq!(late.stdout, "");
    assert!(
        late.stderr
            .starts_with("error: the session api/session-1 has ended\n"),
        "{}",
        late.stderr
    );
    assert!(
        late.stderr.contains("the session is unchanged"),
        "{}",
        late.stderr
    );
    assert_eq!(response_files(&run.env), Vec::<String>::new());

    let shown: Vec<(String, String, Option<String>)> = run
        .control_entries_after(3, Some("stop"))
        .iter()
        .filter(|entry| entry["verb"] == "stop")
        .map(|entry| {
            (
                entry["verb"].as_str().unwrap().to_string(),
                entry["outcome"].as_str().unwrap().to_string(),
                entry["reason"].as_str().map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("stop".to_string(), "ok".to_string(), None),
            ("stop".to_string(), "ok".to_string(), None),
            (
                "stop".to_string(),
                "failed".to_string(),
                Some("session_ended".to_string())
            ),
        ]
    );
}

/// US4-1, US4-2, SC-009: `ctl send oxherd-main` and `ctl stop oxherd-main`, in any ASCII case,
/// exit 1 with an empty stdout and the three-part message on stderr, whether or not a main session
/// exists; the activity log gains one failed entry each, with the reason `main_session`.
#[test]
fn ctl_send_and_stop_refuse_the_main_session() {
    let run = ManagerRun::new();
    run.start();
    run.wait_for_text("the project list", "▾ ");

    let send = run.env.run_ctl(&["send", "oxherd-main", "hi"]);
    let stop = run.env.run_ctl(&["stop", "OXHERD-MAIN"]);

    assert_eq!(send.code(), Some(1), "stderr: {}", send.stderr);
    assert_eq!(send.stdout, "");
    assert_eq!(
        send.stderr,
        "error: oxherd-main is the main session; it cannot be sent to through the control interface\n\
         unchanged: nothing was sent\n\
         next: attach to Main in oxherd to talk to the main session\n"
    );
    assert_eq!(stop.code(), Some(1), "stderr: {}", stop.stderr);
    assert_eq!(stop.stdout, "");
    assert_eq!(
        stop.stderr,
        "error: oxherd-main is the main session; it cannot be stopped through the control interface\n\
         unchanged: the session is unchanged\n\
         next: attach to Main in oxherd and exit its agent, or turn main_session off in Settings\n"
    );
    let shown: Vec<(String, String, Option<String>)> = run
        .control_entries_after(2, None)
        .iter()
        .map(|entry| {
            (
                entry["verb"].as_str().unwrap().to_string(),
                entry["outcome"].as_str().unwrap().to_string(),
                entry["reason"].as_str().map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "send".to_string(),
                "failed".to_string(),
                Some("main_session".to_string())
            ),
            (
                "stop".to_string(),
                "failed".to_string(),
                Some("main_session".to_string())
            ),
        ]
    );
    assert_eq!(response_files(&run.env), Vec::<String>::new());
}
