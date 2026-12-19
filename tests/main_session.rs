#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The main session against a real throwaway tmux host (feature 023). Scenarios E1–E15 are
//! those of quickstart.md §3: each launches in this process on a private tmux server (one `HostGuard`
//! socket per test) with a fake `claude` that sleeps, in a temporary `HOME`, and opts in to the
//! main session with `with_main_session()`. E11 and E12 are the control commands and the handle;
//! E13 seeds the setting off. E14 seeds a state of the previous format (version 14).

mod common;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::sessions::SessionStatus;
use oxherd::ui::{ListRow, NoticeKind, Selected};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use common::{
    BinaryRun, FakeAgentDir, HostGuard, TempEnv, canonical, launch_env, oxherd_dir, read_state,
    real_tmux, seed_sessions, serialized, state_dir, wait_until,
};

/// A temporary home, a directory of fake agents on `PATH`, and a private tmux host. Declare it
/// before the [`Launched`] taken from it: variables drop in reverse order, so the launch goes
/// first, then the guard (which kills every agent), then the directories.
struct Rig {
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
    /// `PATH` holds only the agents directory, with a link to tmux: the machine's own tools (a
    /// real `claude` may be installed beside tmux) are not found.
    isolated: bool,
}

impl Rig {
    /// A rig with a fake `claude` and a fake `agy` that sleep until they are killed, so the
    /// launch raises no missing-tools notice.
    fn new() -> Self {
        let rig = Self::without_tools();
        rig.agents.fake_agent_sleep();
        rig.agents.fake_agent_sleep_as(common::ANTIGRAVITY);
        rig
    }

    fn without_tools() -> Self {
        Self {
            guard: HostGuard::new(),
            agents: FakeAgentDir::new(),
            env: TempEnv::new().with_main_session(),
            isolated: false,
        }
    }

    /// A rig with no agent tool on `PATH` at all.
    fn with_no_tool_on_the_path() -> Self {
        let rig = Self {
            isolated: true,
            ..Self::without_tools()
        };
        std::os::unix::fs::symlink(real_tmux(), rig.agents.path().join("tmux")).unwrap();
        rig
    }

    /// `PATH` of the launch: the fake agents, the directory holding tmux, then the system ones.
    fn path(&self) -> OsString {
        if self.isolated {
            return self.agents.path().as_os_str().to_owned();
        }
        let mut dirs = vec![self.agents.path().to_path_buf()];
        dirs.extend(real_tmux().parent().map(Path::to_path_buf));
        dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        std::env::join_paths(dirs).unwrap()
    }

    /// `run_launch` in this process on this host.
    fn launch(&self) -> Launched {
        self.launch_as(None)
    }

    /// [`Rig::launch`] with `program` as the path of the running oxherd program, when given.
    fn launch_as(&self, program: Option<&Path>) -> Launched {
        let mut env = launch_env(&self.env, &self.env.home());
        if let Some(program) = program {
            env.program = Some(program.to_path_buf());
        }
        env.path = Some(self.path());
        // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
        env.agent_env = vec![
            (OsString::from("PATH"), self.path()),
            (OsString::from("HOME"), self.env.home_value()),
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ];
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            socket_name: self.guard.socket().to_string(),
            ..LaunchDeps::default()
        };
        serialized(|| run_launch(&env, &deps)).unwrap()
    }

    /// The tick that runs the create of the main session, after the first frame.
    fn tick(launched: &mut Launched) {
        serialized(|| {
            launched
                .app
                .tick(launched.services.timer.now(), &mut launched.services)
        });
    }

    /// `(session name, pane pid, dead)` of every pane of the host; empty when there is no server.
    /// The pid is 0 for a dead pane that tmux lists without one (macOS).
    fn panes(&self) -> Vec<(String, u32, bool)> {
        if self.guard.pane_count() == 0 {
            return Vec::new();
        }
        self.guard
            .tmux(&[
                "list-panes",
                "-a",
                "-F",
                "#{session_name} #{pane_pid} #{pane_dead}",
            ])
            .lines()
            .map(|line| {
                let mut fields = line.split(' ');
                let name = fields.next().unwrap().to_string();
                let pid = fields.next().unwrap();
                let dead = fields.next() == Some("1");
                let pid = match pid.parse() {
                    Ok(pid) => pid,
                    Err(_) => {
                        assert!(dead, "a live pane has a pid: {line:?}");
                        0
                    }
                };
                (name, pid, dead)
            })
            .collect()
    }

    /// The panes named `oxherd-main`.
    fn main_panes(&self) -> Vec<(String, u32, bool)> {
        self.panes()
            .into_iter()
            .filter(|(name, ..)| name == "oxherd-main")
            .collect()
    }

    fn folder(&self) -> PathBuf {
        oxherd_dir(&self.env).join("main")
    }

    /// The `main_session` of the saved state: `null` or the record.
    fn saved_main(&self) -> serde_json::Value {
        let state: serde_json::Value = serde_json::from_slice(&read_state(&self.env)).unwrap();
        state["main_session"].clone()
    }
}

/// The five files a create writes for Claude Code, relative to the main folder.
const FILES: [&str; 5] = [
    "CLAUDE.md",
    "AGENTS.md",
    "POLICY.md",
    "LEARNINGS.md",
    ".claude/settings.json",
];

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The two sections of US5 (EH-18, `contracts/messages.md` §4): both message formats with an
/// example each, where they come from, and the `NEED:` rule.
fn assert_holds_formats_and_need_rule(text: &str) {
    for part in [
        "## Messages from the manager",
        "They come from the manager, not\nfrom the developer, and they are news, not orders.",
        "`[EVENT] api/fix-login: working -> waiting`",
        "      [HEARTBEAT] last 15 min\n      - started: web/ui\n",
        "## Asking for the developer",
        "end your reply with one line that starts with `NEED:`",
    ] {
        assert!(text.contains(part), "missing {part:?}");
    }
    assert!(
        text.find("## Control commands") < text.find("## Messages from the manager")
            && text.find("## Asking for the developer") < text.find("## What you do not do")
    );
}

fn modified(folder: &Path) -> Vec<SystemTime> {
    FILES
        .iter()
        .map(|file| fs::metadata(folder.join(file)).unwrap().modified().unwrap())
        .collect()
}

/// E1: an empty state and a fake `claude`: the launch plans the create, the first tick runs it,
/// and the host holds `oxherd-main` alive, the first row is Main, and the folder holds the files.
#[test]
fn e1_the_first_tick_creates_main_with_its_row_and_folder() {
    let rig = Rig::new();
    let mut launched = rig.launch();
    // The launch itself starts nothing: the create waits for the first frame.
    assert!(launched.app.main.is_none());
    assert!(launched.app.main_start.is_some());
    assert!(rig.main_panes().is_empty());

    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    assert_eq!(launched.app.display_rows()[0], ListRow::Main);
    let panes = rig.main_panes();
    assert_eq!(panes.len(), 1);
    assert!(!panes[0].2, "the pane is alive");
    assert_eq!(rig.panes().len(), 1);
    let folder = rig.folder();
    assert_eq!(mode(&folder), 0o700);
    for file in FILES {
        assert!(folder.join(file).is_file(), "{file}");
        assert_eq!(mode(&folder.join(file)), 0o600, "{file}");
    }
    assert_eq!(
        fs::read(folder.join("CLAUDE.md")).unwrap(),
        fs::read(folder.join("AGENTS.md")).unwrap()
    );
    for file in ["CLAUDE.md", "AGENTS.md"] {
        assert_holds_formats_and_need_rule(&fs::read_to_string(folder.join(file)).unwrap());
    }
    let permissions: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join(".claude/settings.json")).unwrap()).unwrap();
    assert_eq!(
        permissions["permissions"]["allow"],
        serde_json::json!([
            "Bash(/opt/oxherd/bin/oxherd ctl list:*)",
            "Bash(/opt/oxherd/bin/oxherd ctl output:*)"
        ])
    );
    // The record is saved with the create.
    assert_eq!(rig.saved_main()["tool"], "claude");
    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
}

/// E2, SC-002: a running main session is reused at every launch: one `oxherd-main`, the same pane
/// pid, and every file of the folder keeps its modification time.
#[test]
fn e2_a_launch_five_times_in_a_row_keeps_one_main_with_the_same_pid_and_files() {
    let rig = Rig::new();
    let (pid, times) = {
        let mut launched = rig.launch();
        Rig::tick(&mut launched);
        assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
        (rig.main_panes()[0].1, modified(&rig.folder()))
    };

    for _ in 0..5 {
        let mut launched = rig.launch();
        // Reused at launch: nothing is planned, and the row is there before the first frame.
        assert!(launched.app.main.is_some());
        assert!(launched.app.main_start.is_none());
        Rig::tick(&mut launched);
        let panes = rig.main_panes();
        assert_eq!(panes.len(), 1);
        assert_eq!(panes[0].1, pid);
        assert_eq!(rig.panes().len(), 1);
        assert_eq!(modified(&rig.folder()), times);
        assert!(
            launched.app.notices.is_empty(),
            "{:?}",
            launched.app.notices
        );
    }
}

/// E3, SC-003: with ten project sessions at a limit of ten, Main is still created, and
/// `oxherd ctl spawn` is refused for the limit, which Main does not use.
#[test]
fn e3_main_is_created_at_the_session_limit_and_takes_no_place_in_it() {
    let rig = Rig::new();
    let project = canonical(&{
        let dir = rig.env.home().join("api");
        fs::create_dir_all(&dir).unwrap();
        dir
    });
    let names: Vec<String> = (1..=10).map(|id| format!("session-{id}")).collect();
    let sessions: Vec<(u64, u64, &str, &str)> = (1..=10)
        .zip(&names)
        .map(|(id, name)| (id, 1, name.as_str(), "working"))
        .collect();
    seed_sessions(
        &rig.env,
        &[(1, "api", project.to_str().unwrap(), false, false)],
        &sessions,
    );
    for id in 1..=10 {
        rig.guard.tmux(&[
            "new-session",
            "-d",
            "-s",
            &format!("oxherd-{id}"),
            "sleep",
            "300",
        ]);
    }
    let mut launched = rig.launch();

    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    assert_eq!(rig.main_panes().len(), 1);
    assert_eq!(launched.app.sessions.live_count(), 10);
    // The ctl client waits for the manager's answer: serve it from this thread.
    let mut command = rig.env.binary_command();
    command.args(["ctl", "spawn", "api", "fix-login", "--no-isolation"]);
    let client = std::thread::spawn(move || common::run_command(command));
    let started = Instant::now();
    while !client.is_finished() {
        assert!(started.elapsed().as_secs() < 30, "no answer to ctl spawn");
        serialized(|| {
            launched.app.tick(
                launched.services.timer.now() + std::time::Duration::from_secs(1),
                &mut launched.services,
            )
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let run = client.join().unwrap();
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert!(
        run.stderr.to_lowercase().contains("limit"),
        "stderr: {}",
        run.stderr
    );
    assert_eq!(launched.app.sessions.live_count(), 10);
}

/// E4, SC-004: with no agent tool on `PATH` there is exactly one notice, the missing-tools one,
/// no Main row, and no `oxherd-main` in the host.
#[test]
fn e4_with_no_tool_there_is_one_notice_no_row_and_no_session() {
    let rig = Rig::with_no_tool_on_the_path();
    let mut launched = rig.launch();

    Rig::tick(&mut launched);

    let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [NoticeKind::MissingTools]);
    assert!(
        launched.app.notices[0].lines[0].contains("and no main session is started"),
        "{:?}",
        launched.app.notices[0].lines
    );
    assert!(launched.app.main.is_none());
    assert!(!launched.app.display_rows().contains(&ListRow::Main));
    assert_eq!(rig.guard.pane_count(), 0);
    assert!(!rig.folder().exists());
}

/// E5: an `oxherd-main` whose pane is dead is replaced: a new live pane with the same name, and
/// exactly one session of that name.
#[test]
fn e5_a_dead_pane_is_replaced_by_a_live_one() {
    let rig = Rig::new();
    rig.guard
        .tmux(&["new-session", "-d", "-s", "oxherd-main", "sleep", "300"]);
    rig.guard.tmux(&[
        "set-option",
        "-w",
        "-t",
        "oxherd-main",
        "remain-on-exit",
        "on",
    ]);
    let old = rig.main_panes()[0].1;
    let killed = Command::new("kill")
        .args(["-9", &old.to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    wait_until("the pane of oxherd-main to be dead", || {
        rig.main_panes().first().is_some_and(|pane| pane.2)
    });
    let mut launched = rig.launch();
    assert!(launched.app.main.is_none());

    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let panes = rig.main_panes();
    assert_eq!(panes.len(), 1);
    assert!(!panes[0].2, "the new pane is alive");
    assert_ne!(panes[0].1, old);
    assert!(launched.app.unassigned.rows().is_empty());
}

/// E6: a damaged `state.json` and a live `oxherd-main`: it is reused (same pid), is not listed
/// under Unassigned, and its tool is recorded in the state.
#[test]
fn e6_a_damaged_state_with_a_live_main_reuses_it_and_records_its_tool() {
    let rig = Rig::new();
    let claude = rig.agents.path().join("claude");
    rig.guard.tmux(&[
        "new-session",
        "-d",
        "-s",
        "oxherd-main",
        claude.to_str().unwrap(),
    ]);
    let pid = rig.main_panes()[0].1;
    common::seed_state(&rig.env, "this is not json");

    let mut launched = rig.launch();
    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    assert!(launched.app.unassigned.rows().is_empty());
    assert_eq!(rig.main_panes().len(), 1);
    assert_eq!(rig.main_panes()[0].1, pid);
    assert_eq!(rig.saved_main()["tool"], "claude");
    let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [NoticeKind::DamagedState]);
}

/// E7: `~/.oxherd/main` exists as a regular file: one notice, no Main row, no `oxherd-main` in the
/// host, no record, and nothing partial.
#[test]
fn e7_a_regular_file_in_place_of_the_folder_gives_one_notice_and_nothing_partial() {
    let rig = Rig::new();
    fs::create_dir_all(oxherd_dir(&rig.env)).unwrap();
    fs::write(rig.folder(), "in the way").unwrap();
    let mut launched = rig.launch();

    Rig::tick(&mut launched);

    let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        [NoticeKind::MainSession],
        "{:?}",
        launched.app.notices
    );
    assert!(launched.app.notices[0].lines[0].starts_with("The main session could not be started"));
    assert!(launched.app.main.is_none());
    assert!(!launched.app.display_rows().contains(&ListRow::Main));
    assert_eq!(rig.guard.pane_count(), 0);
    assert_eq!(fs::read_to_string(rig.folder()).unwrap(), "in the way");
    assert_eq!(rig.saved_main(), serde_json::Value::Null);
}

/// Kills the agent of `oxherd-main` and waits until its pane shows dead, then ticks until the row
/// of Main says Exited.
fn end_main(rig: &Rig, launched: &mut Launched) {
    let pid = rig.main_panes()[0].1;
    let killed = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    wait_until("the pane of oxherd-main to be dead", || {
        rig.main_panes().first().is_some_and(|pane| pane.2)
    });
    let base = launched.services.timer.now();
    let mut poll = 0;
    wait_until("the row of Main to show Exited", || {
        poll += 1;
        serialized(|| {
            launched.app.tick(
                base + Duration::from_secs(10 * poll),
                &mut launched.services,
            )
        });
        launched
            .app
            .main
            .is_some_and(|main| main.status == SessionStatus::Exited)
    });
}

/// Enter on the Main row: the restart of an Exited main session.
fn enter_on_main(launched: &mut Launched) {
    launched.app.selected = Some(Selected::Main);
    launched.app.handle_event(
        &Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        &mut launched.services,
    );
}

/// Every path under `root`, relative to it; links are listed, not followed.
fn all_paths(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(dir: &Path, root: &Path, found: &mut BTreeSet<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            found.insert(entry.path().strip_prefix(root).unwrap().to_path_buf());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), root, found);
            }
        }
    }
    let mut found = BTreeSet::new();
    walk(root, root, &mut found);
    found
}

/// E8, SC-006: the developer's own tool configuration (`~/.claude/settings.json` and
/// `~/.claude.json`) keeps its bytes across the create, a restart and five reuses, and nothing new
/// appears in the home outside `~/.oxherd/`.
#[test]
fn e8_the_developers_tool_configuration_is_never_touched() {
    let rig = Rig::new();
    let sentinels = rig.env.seed_tool_config_sentinels();
    let before = all_paths(&rig.env.home());
    {
        let mut launched = rig.launch();
        Rig::tick(&mut launched);
        assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
        sentinels.assert_unchanged();

        // A restart: the agent ends and Enter on the Exited row starts it again.
        let old = rig.main_panes()[0].1;
        end_main(&rig, &mut launched);
        enter_on_main(&mut launched);
        assert_eq!(
            launched.app.main.unwrap().status,
            SessionStatus::Starting,
            "{:?}",
            launched.app.notices
        );
        assert_ne!(rig.main_panes()[0].1, old);
        sentinels.assert_unchanged();
    }

    for _ in 0..5 {
        let mut launched = rig.launch();
        Rig::tick(&mut launched);
        assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
        sentinels.assert_unchanged();
    }

    let new: Vec<PathBuf> = all_paths(&rig.env.home())
        .difference(&before)
        .cloned()
        .collect();
    assert!(!new.is_empty());
    for path in &new {
        assert!(path.starts_with(".oxherd"), "{}", path.display());
    }
}

/// E9: the edits of the developer to `POLICY.md` and `LEARNINGS.md` survive the restart, and
/// `CLAUDE.md` is written again after the agent exits and Enter is pressed on the Exited row.
#[test]
fn e9_edits_are_kept_and_claude_md_is_rewritten_after_the_agent_exits() {
    let rig = Rig::new();
    let mut launched = rig.launch();
    Rig::tick(&mut launched);
    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let folder = rig.folder();
    let managed = fs::read(folder.join("CLAUDE.md")).unwrap();
    assert_holds_formats_and_need_rule(std::str::from_utf8(&managed).unwrap());
    fs::write(folder.join("POLICY.md"), "my own policy\n").unwrap();
    let mut learnings = fs::read_to_string(folder.join("LEARNINGS.md")).unwrap();
    learnings.push_str("- the tests are slow\n");
    fs::write(folder.join("LEARNINGS.md"), &learnings).unwrap();
    fs::write(folder.join("CLAUDE.md"), "edited by hand").unwrap();
    let old = rig.main_panes()[0].1;

    end_main(&rig, &mut launched);
    enter_on_main(&mut launched);

    assert_eq!(
        launched.app.main.unwrap().status,
        SessionStatus::Starting,
        "{:?}",
        launched.app.notices
    );
    let panes = rig.main_panes();
    assert_eq!(panes.len(), 1);
    assert!(!panes[0].2, "the new pane is alive");
    assert_ne!(panes[0].1, old);
    assert_eq!(
        fs::read_to_string(folder.join("POLICY.md")).unwrap(),
        "my own policy\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join("LEARNINGS.md")).unwrap(),
        learnings
    );
    assert_eq!(fs::read(folder.join("CLAUDE.md")).unwrap(), managed);
    assert_eq!(fs::read(folder.join("AGENTS.md")).unwrap(), managed);
    assert_holds_formats_and_need_rule(&fs::read_to_string(folder.join("AGENTS.md")).unwrap());
}

/// E10: with Antigravity as the only tool the instruction files exist and there is no `.claude/`
/// folder in the main folder.
#[test]
fn e10_antigravity_only_writes_instruction_files_and_no_claude_folder() {
    let rig = Rig {
        isolated: true,
        ..Rig::without_tools()
    };
    std::os::unix::fs::symlink(real_tmux(), rig.agents.path().join("tmux")).unwrap();
    rig.agents.fake_agent_sleep_as(common::ANTIGRAVITY);
    let mut launched = rig.launch();

    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let folder = rig.folder();
    for file in ["CLAUDE.md", "AGENTS.md", "POLICY.md", "LEARNINGS.md"] {
        assert!(folder.join(file).is_file(), "{file}");
        assert_eq!(mode(&folder.join(file)), 0o600, "{file}");
    }
    assert_eq!(
        fs::read(folder.join("CLAUDE.md")).unwrap(),
        fs::read(folder.join("AGENTS.md")).unwrap()
    );
    assert!(!folder.join(".claude").exists());
    assert_eq!(rig.saved_main()["tool"], "antigravity");
    assert_eq!(rig.main_panes().len(), 1);
}

/// E15: a program path with a space and an accent is written verbatim in `CLAUDE.md`, and
/// `.claude/settings.json` is valid JSON that holds it.
#[test]
fn e15_a_program_path_with_a_space_and_an_accent_is_written_verbatim() {
    let rig = Rig::new();
    let program = Path::new("/opt/oxherd dir/é/oxherd");
    let mut launched = rig.launch_as(Some(program));

    Rig::tick(&mut launched);

    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let folder = rig.folder();
    let instructions = fs::read_to_string(folder.join("CLAUDE.md")).unwrap();
    assert!(
        instructions.contains("The oxherd program is `/opt/oxherd dir/é/oxherd`."),
        "{instructions}"
    );
    assert!(instructions.contains("`/opt/oxherd dir/é/oxherd ctl list`"));
    let permissions: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join(".claude/settings.json")).unwrap()).unwrap();
    assert_eq!(
        permissions["permissions"]["allow"][0],
        "Bash(/opt/oxherd dir/é/oxherd ctl list:*)"
    );
}

/// Runs `oxherd ctl <args>` against the manager of `launched` and returns its result: the command
/// runs on a thread, and this one ticks the app, which serves the control inbox, until it ends.
fn ctl_while_ticking(rig: &Rig, launched: &mut Launched, args: &[&str]) -> BinaryRun {
    let mut command = rig.env.binary_command();
    command.arg("ctl").args(args);
    let run = std::thread::spawn(move || common::run_command(command));
    let base = launched.services.timer.now();
    let mut poll = 0;
    while !run.is_finished() {
        poll += 1;
        serialized(|| {
            launched.app.tick(
                base + Duration::from_secs(10 * poll),
                &mut launched.services,
            )
        });
        std::thread::sleep(Duration::from_millis(20));
    }
    run.join().unwrap()
}

/// The `(verb, session, outcome, reason)` of every `control_request` line of the activity log.
fn control_entries(rig: &Rig) -> Vec<(String, String, String, Option<String>)> {
    let text = fs::read_to_string(state_dir(&rig.env).join("activity.log")).unwrap_or_default();
    text.lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|entry| entry["kind"] == "control_request")
        .map(|entry| {
            let field = |name: &str| entry[name].as_str().map(str::to_string);
            (
                field("verb").unwrap(),
                field("session").unwrap(),
                field("outcome").unwrap(),
                field("reason"),
            )
        })
        .collect()
}

/// E11: with Main running, `ctl send oxherd-main` and `ctl stop oxherd-main` both exit 1 with the
/// refusal; the pane received no input and is the same live pane; the log holds two failed
/// entries with the reason `main_session`.
#[test]
fn e11_the_control_commands_refuse_a_running_main() {
    let rig = Rig::without_tools();
    let record = rig.env.root().join("main-input");
    rig.agents.fake_agent_record(&record);
    rig.agents.fake_agent_sleep_as(common::ANTIGRAVITY);
    let mut launched = rig.launch();
    Rig::tick(&mut launched);
    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);
    let pane = rig.main_panes();
    assert_eq!(pane.len(), 1);
    wait_until("the agent of Main to open its input record", || {
        record.exists()
    });

    let sent = ctl_while_ticking(&rig, &mut launched, &["send", "oxherd-main", "hi"]);
    let stopped = ctl_while_ticking(&rig, &mut launched, &["stop", "oxherd-main"]);

    assert_eq!(sent.code(), Some(1), "stderr: {}", sent.stderr);
    assert_eq!(sent.stdout, "");
    assert_eq!(
        sent.stderr,
        "error: oxherd-main is the main session; it cannot be sent to through the control interface\n\
         unchanged: nothing was sent\n\
         next: attach to Main in oxherd to talk to the main session\n"
    );
    assert_eq!(stopped.code(), Some(1), "stderr: {}", stopped.stderr);
    assert_eq!(stopped.stdout, "");
    assert_eq!(
        stopped.stderr,
        "error: oxherd-main is the main session; it cannot be stopped through the control interface\n\
         unchanged: the session is unchanged\n\
         next: attach to Main in oxherd and exit its agent, or turn main_session off in Settings\n"
    );
    // Nothing reached the pane, and it is the same pane, alive.
    assert_eq!(fs::read(&record).unwrap(), b"");
    assert_eq!(rig.main_panes(), pane);
    assert!(!rig.main_panes()[0].2, "the pane is alive");
    assert_eq!(launched.app.main.unwrap().status, SessionStatus::Starting);
    assert_eq!(
        control_entries(&rig),
        [
            (
                "send".to_string(),
                "oxherd-main".to_string(),
                "failed".to_string(),
                Some("main_session".to_string())
            ),
            (
                "stop".to_string(),
                "oxherd-main".to_string(),
                "failed".to_string(),
                Some("main_session".to_string())
            ),
        ]
    );
    let log = fs::read_to_string(state_dir(&rig.env).join("activity.log")).unwrap();
    assert!(!log.contains("\"hi\""), "the prompt reached the log: {log}");
}

/// E12: project `api` has a session named `oxherd-main`: `ctl send api/oxherd-main hi` is served
/// as in feature 022, the prompt reaches that session's pane, and Main is not involved.
#[test]
fn e12_a_qualified_oxherd_main_is_an_ordinary_session() {
    let rig = Rig::new();
    let project = canonical(&{
        let dir = rig.env.home().join("api");
        fs::create_dir_all(&dir).unwrap();
        dir
    });
    seed_sessions(
        &rig.env,
        &[(1, "api", project.to_str().unwrap(), false, false)],
        &[(1, 1, "oxherd-main", "working")],
    );
    let record = rig.env.root().join("session-input");
    rig.guard.tmux(&[
        "new-session",
        "-d",
        "-s",
        "oxherd-1",
        &format!(
            "stty raw -echo; exec cat > '{}'",
            record.display().to_string().replace('\'', "'\\''")
        ),
    ]);
    let mut launched = rig.launch();
    Rig::tick(&mut launched);
    assert!(launched.app.main.is_some(), "{:?}", launched.app.notices);

    let sent = ctl_while_ticking(&rig, &mut launched, &["send", "api/oxherd-main", "hi"]);

    assert_eq!(sent.code(), Some(0), "stderr: {}", sent.stderr);
    let document: serde_json::Value = serde_json::from_str(&sent.stdout).unwrap();
    assert_eq!(
        document,
        serde_json::json!({"version": 1, "session": "api/oxherd-main", "delivery": "sent"})
    );
    wait_until("the session to receive the prompt", || {
        fs::read(&record).is_ok_and(|bytes| bytes == b"hi\r")
    });
    assert_eq!(
        control_entries(&rig),
        [(
            "send".to_string(),
            "api/oxherd-main".to_string(),
            "ok".to_string(),
            None
        )]
    );
}

/// E13: the setting is off and a live `oxherd-main` runs: no Main row, the pane is not listed as
/// Unassigned and stays alive (same pid), exactly one notice, and the state file is untouched.
#[test]
fn e13_setting_off_with_a_live_main_shows_one_notice_and_leaves_the_pane_alone() {
    let rig = Rig::new();
    common::seed_state_main_off(&rig.env);
    let seeded = read_state(&rig.env);
    let claude = rig.agents.path().join("claude");
    rig.guard.tmux(&[
        "new-session",
        "-d",
        "-s",
        "oxherd-main",
        claude.to_str().unwrap(),
    ]);
    let pid = rig.main_panes()[0].1;

    let mut launched = rig.launch();
    Rig::tick(&mut launched);
    Rig::tick(&mut launched);

    assert!(launched.app.main.is_none());
    assert!(!launched.app.display_rows().contains(&ListRow::Main));
    assert!(launched.app.unassigned.rows().is_empty());
    let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [NoticeKind::MainSession]);
    assert!(
        launched.app.notices[0].lines[0]
            .starts_with("A main session is still running although main_session is off."),
        "{:?}",
        launched.app.notices
    );
    assert_eq!(rig.main_panes().len(), 1);
    assert_eq!(rig.main_panes()[0].1, pid);
    assert!(!rig.main_panes()[0].2, "the pane is still alive");
    assert_eq!(read_state(&rig.env), seeded);
    assert!(!rig.folder().exists(), "no main folder is written");
}

/// E14, US6-3 (FR-020, C-18): a state saved by the previous format opens with its project and
/// settings, shows no loss notice and starts Main; the next save is the current version with the record
/// and the setting, written atomically and private.
#[test]
fn e14_a_version_14_state_starts_main_and_the_next_save_is_version_17() {
    let rig = Rig::new();
    let api = rig.env.home().join("api");
    fs::create_dir_all(&api).unwrap();
    let path = api.to_str().unwrap().to_string();
    let seeded = common::state_json_v14(2, &[(1, "api", &path, false, false)], 1, &[], false);
    assert!(!seeded.contains("main_session"));
    common::seed_state(&rig.env, &seeded);

    let mut launched = rig.launch();
    // The load writes nothing: the file is the version-14 one until Main is created.
    assert_eq!(read_state(&rig.env), seeded.as_bytes());
    Rig::tick(&mut launched);

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert!(launched.app.main.is_some());
    assert_eq!(launched.app.display_rows()[0], ListRow::Main);
    assert_eq!(launched.app.projects.projects.len(), 1);
    assert_eq!(rig.main_panes().len(), 1);
    let saved: serde_json::Value = serde_json::from_slice(&read_state(&rig.env)).unwrap();
    assert_eq!(saved["version"], 17);
    assert_eq!(saved["main_session"]["tool"], "claude");
    assert_eq!(saved["settings"]["main_session"], true);
    assert_eq!(saved["settings"]["bell_enabled"], false);
    assert_eq!(saved["projects"][0]["name"], "api");
    let state = state_dir(&rig.env);
    assert_eq!(mode(&state.join("state.json")), 0o600);
    assert!(!state.join("state.json.tmp").exists());
    assert!(
        fs::read_dir(&state).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("state.json.damaged")),
        "no damaged copy"
    );
}
