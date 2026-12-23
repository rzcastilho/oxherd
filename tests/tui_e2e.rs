#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! End-to-end checks of the main screen in a real pseudo-terminal: a throwaway tmux server runs
//! the built binary, and the tests read the pane with `capture-pane -p`.

mod common;

use common::{
    SCREEN_40X7, SCREEN_50X7, SESSION, TempEnv, TmuxTestServer, env_with_both_tools, exit_file,
    normalized, start_oxherd, wait_for_exit_file, wait_for_screen, wait_until, wait_until_observed,
};

/// After the process ended, the terminal is back to the main screen with a visible cursor.
fn assert_terminal_restored(server: &TmuxTestServer) {
    assert_eq!(server.display(SESSION, "#{alternate_on}"), "0");
    assert_eq!(server.display(SESSION, "#{cursor_flag}"), "1");
}

#[test]
fn shows_the_empty_main_screen_and_recenters_on_resize() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);

    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    server.tmux(&["resize-window", "-t", SESSION, "-x", "50"]);
    wait_for_screen(&server, "the screen re-centered at width 50", &SCREEN_50X7);
}

#[test]
fn q_quits_with_status_zero_and_restores_the_terminal() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    server.send_keys(SESSION, &["q"]);

    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");
    assert_terminal_restored(&server);
}

#[test]
fn ctrl_c_quits_with_status_zero_and_restores_the_terminal() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    server.send_keys(SESSION, &["C-c"]);

    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");
    assert_terminal_restored(&server);
}

/// The mouse modes the outer pane was last asked for: `(#{mouse_standard_flag}, #{mouse_sgr_flag})`,
/// that is `?1000` and `?1006`. The manager never asks for button-event (`?1002`) or any-motion
/// (`?1003`) tracking: `#{mouse_button_flag}` and `#{mouse_all_flag}`. (`#{mouse_any_flag}` is on for every
/// mouse tracking mode, `?1000` included, so it cannot tell them apart.)
fn mouse_flags(server: &TmuxTestServer) -> (String, String) {
    assert_eq!(server.display(SESSION, "#{mouse_button_flag}"), "0");
    assert_eq!(server.display(SESSION, "#{mouse_all_flag}"), "0");
    (
        server.display(SESSION, "#{mouse_standard_flag}"),
        server.display(SESSION, "#{mouse_sgr_flag}"),
    )
}

/// Whether the session host owns the mouse of the outer pane: with its `mouse` option on, tmux asks
/// for button-event tracking (`?1002`) in SGR form (`?1006`), whatever the agent in the pane asked
/// for, and never for any-motion tracking here. `#{mouse_standard_flag}` is not read, because
/// `?1002` replaces `?1000`.
fn host_owns_the_mouse(server: &TmuxTestServer) -> bool {
    server.display(
        SESSION,
        "#{mouse_button_flag} #{mouse_all_flag} #{mouse_sgr_flag}",
    ) == "1 0 1"
}

/// Scenario E of quickstart.md §3 (US5-3, FR-011): the list asks for mouse reports, and quitting
/// gives them back along with the rest of the terminal.
#[test]
fn quit_releases_mouse_reporting() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&server) == ("1".to_string(), "1".to_string())
    });

    server.send_keys(SESSION, &["q"]);

    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");
    assert_eq!(mouse_flags(&server), ("0".to_string(), "0".to_string()));
    assert_terminal_restored(&server);
}

/// The "60×8, Antigravity missing" example of contracts/main-screen.md.
const SCREEN_60X8_ANTIGRAVITY_MISSING: [&str; 8] = [
    "",
    "",
    "                   Add a project to begin",
    "",
    "",
    "⚠ Antigravity (agy) not found: sessions using Antigravity",
    "  cannot be created; install it and restart oxherd",
    " BROWSE  ? Help  a Add project  i Diagnostics  s Settings  q",
];

#[test]
fn shows_a_notice_when_antigravity_is_missing() {
    let env = TempEnv::new();
    env.symlink_real_tmux();
    env.fake_tool("claude");
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 60, 8);

    wait_for_screen(
        &server,
        "the 60x8 screen with the Antigravity notice",
        &SCREEN_60X8_ANTIGRAVITY_MISSING,
    );
}

/// US3 scenario 1: a second instance for the same user is refused while the first keeps running.
#[test]
fn a_second_instance_is_refused_and_the_first_is_unaffected() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    // Second instance in pane B: same `HOME`, its own exit file.
    let second_exit = env.root().join("exit-second");
    let command = format!(
        "env -i PATH='{path}' HOME='{home}' TERM=xterm-256color NO_COLOR=1 TMUX_TMPDIR='{tmpdir}' '{bin}'; echo exit=$? > '{exit}'; sleep 30",
        path = env.path_value().to_string_lossy(),
        home = env.home_value().to_string_lossy(),
        tmpdir = server.tmux_tmpdir().display(),
        bin = env!("CARGO_BIN_EXE_oxherd"),
        exit = second_exit.display(),
    );
    server.new_session("second", 80, 10, Some(&command));
    wait_until("the second instance's exit file", || second_exit.exists());

    assert_eq!(
        std::fs::read_to_string(&second_exit).unwrap().trim(),
        "exit=1"
    );
    let pane_b = server.capture_pane("second");
    assert!(
        pane_b.contains("error: another oxherd is already running for this user"),
        "{pane_b}"
    );
    // The first instance still shows its main screen and has not exited.
    wait_for_screen(&server, "the unchanged main screen", &SCREEN_40X7);
    assert!(!exit_file(&env).exists());
}

// ---- saved state (US4) ----

/// The state directory the binary resolves for `env`: `$HOME/.oxherd/state`.
fn state_dir(env: &TempEnv) -> std::path::PathBuf {
    common::state_dir(env)
}

/// The preserved copies of `state.json` in the state directory.
fn damaged_copies(env: &TempEnv) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(state_dir(env)) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("state.json.damaged-")
        })
        .collect()
}

const DAMAGED_SUMMARY: &str = "Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at";
const DAMAGED_NEXT_STEP: &str =
    "Running agents with no record are listed under Unassigned; add your projects again with a.";

#[test]
fn a_damaged_state_shows_a_notice_that_a_key_dismisses_and_a_relaunch_does_not_repeat() {
    let env = env_with_both_tools();
    let dir = state_dir(&env);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), b"not json").unwrap();
    let parse_error = serde_json::from_slice::<serde_json::Value>(b"not json")
        .unwrap_err()
        .to_string();
    let server = TmuxTestServer::new(&env);
    // Wide enough that the notice lines do not wrap.
    start_oxherd(&env, &server, 240, 10);

    wait_until_observed(
        "the damaged-state notice",
        || normalized(&server.capture_pane(SESSION)),
        |lines| lines.iter().any(|line| line.contains(DAMAGED_SUMMARY)),
    );
    let screen = normalized(&server.capture_pane(SESSION));
    let copies = damaged_copies(&env);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read(&copies[0]).unwrap(), b"not json");
    let summary = format!(
        "{DAMAGED_SUMMARY} {}. {DAMAGED_NEXT_STEP}",
        copies[0].display()
    );
    // The line is longer than the pane is wide, so it wraps at a space; the toast indents each
    // continuation line.
    let joined = screen
        .iter()
        .map(|line| line.trim_start())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(joined.contains(&summary), "{screen:?}");
    assert!(
        screen.iter().any(|line| line.contains(&parse_error)),
        "{screen:?}"
    );
    assert_eq!(
        screen.last().map(String::as_str),
        Some(" BROWSE  ? Help  a Add project  i Diagnostics  s Settings  q Quit")
    );

    // An ordinary key removes the notice; the rest of the screen stays.
    server.send_keys(SESSION, &["x"]);
    wait_until_observed(
        "the notice dismissed",
        || normalized(&server.capture_pane(SESSION)),
        |lines| !lines.iter().any(|line| line.contains("Saved state")),
    );
    let screen = normalized(&server.capture_pane(SESSION));
    assert!(
        screen
            .iter()
            .any(|line| line.contains("Add a project to begin"))
    );
    assert!(!screen.iter().any(|line| line.contains(&parse_error)));

    // `q` still quits with status 0.
    server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");

    // A relaunch finds the replacement state: no notice, no further copy.
    server.tmux(&["kill-session", "-t", SESSION]);
    std::fs::remove_file(exit_file(&env)).unwrap();
    start_oxherd(&env, &server, 240, 10);
    wait_until_observed(
        "the relaunched main screen",
        || normalized(&server.capture_pane(SESSION)),
        |lines| {
            lines
                .iter()
                .any(|line| line.contains("Add a project to begin"))
        },
    );
    let screen = normalized(&server.capture_pane(SESSION));
    assert!(
        !screen.iter().any(|line| line.contains("Saved state")),
        "{screen:?}"
    );
    assert_eq!(damaged_copies(&env).len(), 1);
}

#[test]
fn the_state_file_exists_with_version_16_before_quitting() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    let state = std::fs::read(state_dir(&env).join("state.json")).unwrap();

    let value: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "version": 17,
            "next_project_id": 1,
            "projects": [],
            "next_session_id": 1,
            "sessions": [],
            "main_session": null,
            "settings": {
                "theme": "system",
                "mouse_enabled": true,
                "bell_enabled": true,
                "animation": true,
                "default_tool": null,
                "default_isolation": true,
                "session_limit": 10,
                // `start_oxherd` seeds the setting off for a test that did not opt in (P-A8).
                "main_session": false,
                "main_events": true,
                "heartbeat_minutes": 15,
                "key_bindings": {
                    "add_project": ["a"],
                    "attach": ["Enter"],
                    "delete": ["X"],
                    "detach": ["Ctrl+]"],
                    "diagnostics": ["i"],
                    "fold": ["f"],
                    "help": ["?"],
                    "move_down": ["Down", "j"],
                    "move_up": ["Up", "k"],
                    "new_session": ["n"],
                    "next_session": ["Alt+."],
                    "next_waiting": ["w"],
                    "previous_session": ["Alt+,"],
                    "quick_prompt": ["p"],
                    "quit": ["q"],
                    "rename": ["r"],
                    "settings": ["s"],
                    "stop": ["S"]
                }
            }
        })
    );
    assert!(!exit_file(&env).exists());
}

/// A version-15 file is an older file: it loads and is not rewritten before the first change
/// (contracts/state-store.md §2). A regression guard (SC-008). The file has the main session off:
/// in a file from before version 15 that setting is absent and so on, and the start of the main
/// session after the first frame is itself a change, which adds its row and writes the state.
#[test]
fn a_version_15_state_file_loads_and_is_not_rewritten_before_the_first_change() {
    let env = env_with_both_tools();
    let dir = state_dir(&env);
    std::fs::create_dir_all(&dir).unwrap();
    let old = common::state_json_v15(1, &[], 1, &[], true, false);
    std::fs::write(dir.join("state.json"), &old).unwrap();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    assert_eq!(
        std::fs::read_to_string(dir.join("state.json")).unwrap(),
        old
    );
    assert!(damaged_copies(&env).is_empty());
    assert!(!exit_file(&env).exists());
}

/// The process started by the pane's shell: a child of `pane_pid` running the built binary.
#[cfg(target_os = "linux")]
fn oxherd_pid(pane_pid: u32) -> Option<u32> {
    let binary = std::fs::canonicalize(env!("CARGO_BIN_EXE_oxherd")).ok()?;
    std::fs::read_dir("/proc").ok()?.find_map(|entry| {
        let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The command name may contain spaces and parentheses; the fields start after the last `)`.
        let after_name = stat.rsplit_once(')')?.1;
        let parent: u32 = after_name.split_whitespace().nth(1)?.parse().ok()?;
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        (parent == pane_pid && exe == binary).then_some(pid)
    })
}

/// Inodes of the sockets a process holds open.
#[cfg(target_os = "linux")]
fn socket_inodes(pid: u32) -> Vec<u64> {
    std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|entry| {
            let target = std::fs::read_link(entry.ok()?.path()).ok()?;
            let text = target.to_str()?;
            text.strip_prefix("socket:[")?
                .strip_suffix(']')?
                .parse()
                .ok()
        })
        .collect()
}

/// Inodes listed in a `/proc/net/*` table, from the whitespace-separated column `inode_column`;
/// when `only_flags` is set, only rows whose `Flags` column (index 3) has all those bits.
#[cfg(target_os = "linux")]
fn table_inodes(table: &str, inode_column: usize, only_flags: Option<u64>) -> Vec<u64> {
    let text = std::fs::read_to_string(format!("/proc/net/{table}")).unwrap_or_default();
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let columns: Vec<&str> = line.split_whitespace().collect();
            if let Some(bits) = only_flags {
                let flags = u64::from_str_radix(columns.get(3)?, 16).ok()?;
                if flags & bits != bits {
                    return None;
                }
            }
            columns.get(inode_column)?.parse().ok()
        })
        .collect()
}

/// R-18 / US4 scenario 6: the running manager owns no network socket and no listening Unix
/// socket. (A connected Unix socket pair is allowed: crossterm uses one for signal wake-ups.)
#[cfg(target_os = "linux")]
#[test]
fn the_running_manager_holds_no_listening_or_network_socket() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);
    let pane_pid: u32 = server.display(SESSION, "#{pane_pid}").parse().unwrap();
    let mut pid = None;
    wait_until("the oxherd process", || {
        pid = oxherd_pid(pane_pid);
        pid.is_some()
    });
    let pid = pid.unwrap();

    let held = socket_inodes(pid);

    for table in ["tcp", "tcp6", "udp", "udp6"] {
        let network = table_inodes(table, 9, None);
        assert!(
            held.iter().all(|inode| !network.contains(inode)),
            "{table}: {held:?} vs {network:?}"
        );
    }
    let listening = table_inodes("unix", 6, Some(0x0001_0000));
    assert!(
        held.iter().all(|inode| !listening.contains(inode)),
        "listening unix sockets: {held:?} vs {listening:?}"
    );
}

// ---- projects (US1) ----

/// The 110×8 empty main screen: the hint is centered in the 7 list rows (row 3, column 44).
const SCREEN_110X8_EMPTY: [&str; 8] = [
    "",
    "",
    "",
    "                                            Add a project to begin",
    "",
    "",
    "",
    " BROWSE  ? Help  a Add project  i Diagnostics  s Settings  q Quit",
];

/// The Browse summary on a 110-column screen: the full line is 126 cells wide.
const SUMMARY_BROWSE: &str = " BROWSE  ? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagno";

const API_HEADER: &str =
    "▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session";
const NOTES_HEADER: &str = "▾ notes  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session";

/// A 110×8 main screen with the project headers (the first row first) and the Browse summary.
fn browse_screen(headers: &[String]) -> Vec<&str> {
    let mut lines: Vec<&str> = headers.iter().map(String::as_str).collect();
    lines.resize(7, "");
    lines.push(SUMMARY_BROWSE);
    lines
}

#[test]
fn projects_added_by_typing_and_by_paste_survive_a_restart() {
    let env = env_with_both_tools();
    let api = env.home().join("code/api");
    let notes = env.home().join("code/notes");
    std::fs::create_dir_all(&api).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    common::git_init(&api);
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 110, 8);
    wait_for_screen(&server, "the 110x8 empty main screen", &SCREEN_110X8_EMPTY);

    // Typed: `a`, the path, Enter.
    server.send_keys(SESSION, &["a"]);
    server.send_keys(SESSION, &["-l", "~/code/api"]);
    server.send_keys(SESSION, &["Enter"]);
    let first = [format!("> {API_HEADER}")];
    wait_for_screen(&server, "the api header", &browse_screen(&first));

    // Pasted: `a`, the path through a tmux buffer and a bracketed paste, Enter.
    server.send_keys(SESSION, &["a"]);
    server.tmux(&["set-buffer", "-b", "oxherd-path", "~/code/notes"]);
    server.tmux(&["paste-buffer", "-p", "-b", "oxherd-path", "-t", SESSION]);
    server.send_keys(SESSION, &["Enter"]);
    let both = [format!("  {API_HEADER}"), format!("> {NOTES_HEADER}")];
    wait_for_screen(&server, "both headers in order", &browse_screen(&both));

    // Quit, start again on the same state: both headers come back, the first selected.
    server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");
    server.tmux(&["kill-session", "-t", SESSION]);
    std::fs::remove_file(exit_file(&env)).unwrap();
    start_oxherd(&env, &server, 110, 8);
    let again = [format!("> {API_HEADER}"), format!("  {NOTES_HEADER}")];
    wait_for_screen(
        &server,
        "both headers after a restart",
        &browse_screen(&again),
    );
}

// ---- attach and detach (US2) ----

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{FakeAgentDir, HostGuard, canonical, real_tmux, seed_sessions};

/// The locale of the user's terminal: tmux draws non-ASCII text only for a UTF-8 client.
const LOCALE: &str = "C.UTF-8";

/// The key summary while a Working session is selected, as a 120-column screen shows it: the full
/// line is 123 cells wide.
const SUMMARY_WORKING: &str = " BROWSE  ? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnosti";

/// What the status line says first while attached, with the default host keys (contracts/
/// status-bar.md §1); the entries follow.
const HINTS: &str = "Ctrl+] Detach  Alt+, Prev  Alt+. Next  ";

/// A binary run for attach tests: its own private session host (per-test `TMUX_TMPDIR`), a
/// directory of fake agents plus the real `tmux` on `PATH`, and projects seeded into saved state.
/// Fields drop in order: the pane that runs the binary first, then the host guard, which kills every
/// agent and the private host, then the directories.
struct AttachRun {
    server: TmuxTestServer,
    guard: HostGuard,
    agents: FakeAgentDir,
    env: TempEnv,
}

impl AttachRun {
    /// `projects` are `(name, directory name below HOME)`; the directories are created.
    fn new(projects: &[(&str, &str)]) -> Self {
        Self::seeded(projects, &[])
    }

    /// Like [`AttachRun::new`], with `sessions` already in saved state: `(id, project id, name,
    /// status)`, project ids counting from 1 in the order of `projects`.
    fn seeded(projects: &[(&str, &str)], sessions: &[(u64, u64, &str, &str)]) -> Self {
        Self::seeded_in(TempEnv::new(), projects, sessions)
    }

    /// Like [`AttachRun::new`], with the main session on: the launch creates it (feature 023).
    fn with_main_session(projects: &[(&str, &str)]) -> Self {
        Self::seeded_in(TempEnv::new().with_main_session(), projects, &[])
    }

    fn seeded_in(
        env: TempEnv,
        projects: &[(&str, &str)],
        sessions: &[(u64, u64, &str, &str)],
    ) -> Self {
        let agents = FakeAgentDir::new();
        symlink(real_tmux(), agents.path().join("tmux")).unwrap();
        // A second tool that is installed, so no missing-tool notice takes rows of the screen.
        let antigravity = agents.path().join("agy");
        common::write_executable(&antigravity, "#!/bin/sh\nexit 0\n", 0o755);
        let rows: Vec<(u64, String, String)> = projects
            .iter()
            .enumerate()
            .map(|(index, (name, dir))| {
                let path = env.home().join(dir);
                fs::create_dir_all(&path).unwrap();
                (
                    index as u64 + 1,
                    (*name).to_string(),
                    canonical(&path).to_string_lossy().into_owned(),
                )
            })
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(id, name, path)| (*id, name.as_str(), path.as_str(), false, false))
            .collect();
        seed_sessions(&env, &rows, sessions);
        // Declared after `env`, dropped before it; the guard outlives the pane that runs the binary.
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

    /// Starts the binary in a detached `width`×`height` pane with `extra` added to its environment.
    fn start(&self, width: u16, height: u16, extra: &[(&str, &str)]) {
        let mut assignments = vec![
            format!("PATH='{}'", self.path().to_string_lossy()),
            format!("HOME='{}'", self.env.home().display()),
            "TERM=xterm-256color".to_string(),
            "NO_COLOR=1".to_string(),
            format!("LANG={LOCALE}"),
            format!(
                "TMUX_TMPDIR='{}'",
                self.guard.tmux_tmpdir().unwrap().display()
            ),
        ];
        assignments.extend(
            extra
                .iter()
                .map(|(name, value)| format!("{name}='{value}'")),
        );
        let command = format!(
            "env -i {} '{}'; echo exit=$? > '{}'; sleep 30",
            assignments.join(" "),
            env!("CARGO_BIN_EXE_oxherd"),
            exit_file(&self.env).display(),
        );
        self.server
            .new_session(SESSION, width, height, Some(&command));
    }

    /// A fake `claude` with this shell script body, for the agents of a kind `FakeAgentDir` has no
    /// writer for.
    fn write_agent(&self, body: &str) {
        let path = self.agents.claude();
        common::write_executable(&path, format!("#!/bin/sh\n{body}"), 0o755);
    }

    fn screen(&self) -> String {
        self.server.capture_pane(SESSION)
    }

    fn wait_for_text(&self, what: &str, text: &str) -> Duration {
        let started = Instant::now();
        wait_until_observed(what, || self.screen(), |screen| screen.contains(text));
        started.elapsed()
    }

    /// `n` and Enter: a session with the proposed name, selected once the row shows.
    fn create_session(&self, name: &str) {
        self.server.send_keys(SESSION, &["n"]);
        self.wait_for_text("the new-session form", "Enter Create");
        self.server.send_keys(SESSION, &["Enter"]);
        self.wait_for_text("the new session row", &format!("◌ Starting  {name}"));
    }

    /// Enter on the selected Working row; returns how long the hint took to show.
    fn attach(&self, hint: &str) -> Duration {
        let started = Instant::now();
        self.server.send_keys(SESSION, &["Enter"]);
        wait_until_observed(
            "the attached agent with the detach hint",
            || self.screen(),
            |screen| screen.contains(hint),
        );
        started.elapsed()
    }

    /// `Ctrl+]`; returns how long the list took to come back.
    fn detach(&self) -> Duration {
        self.detach_to(SUMMARY_WORKING)
    }

    /// `Ctrl+]`, then waits for the list to show `summary` (it is clipped on a narrow screen).
    fn detach_to(&self, summary: &str) -> Duration {
        let started = Instant::now();
        self.server.send_keys(SESSION, &["C-]"]);
        wait_until_observed(
            "the list after detaching",
            || self.screen(),
            |screen| screen.contains(summary),
        );
        started.elapsed()
    }

    /// The pid of the agent of session `id`, read from the private host.
    fn agent_pid(&self, id: u64) -> u32 {
        let target = format!("=oxherd-{id}:");
        self.guard
            .tmux(&["list-panes", "-t", &target, "-F", "#{pane_pid}"])
            .trim()
            .parse()
            .unwrap()
    }

    /// Removes the pane that ran the binary and starts the binary again on the same state and the
    /// same private host, as a user would after quitting.
    fn restart(&self, width: u16, height: u16) {
        let _ = self.server.tmux(&["kill-session", "-t", SESSION]);
        let _ = fs::remove_file(exit_file(&self.env));
        self.start(width, height, &[]);
    }

    /// Whether the pane of the agent of session `id` still runs.
    fn agent_runs(&self, id: u64) -> bool {
        let target = format!("=oxherd-{id}:");
        self.guard
            .tmux(&["list-panes", "-t", &target, "-F", "#{pane_dead}"])
            .trim()
            == "0"
    }
}

fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_default()
}

/// SC-003: attaching and detaching each take at most 500 ms.
const ATTACH_BUDGET: Duration = Duration::from_millis(500);

/// Fails when `elapsed`, the time of `what`, is over [`ATTACH_BUDGET`]. On macOS it only reports
/// the time, as `assert_budget` of `tests/budgets.rs` does: with a debug build the macOS CI runner
/// is several times slower than Linux (a detach took 740 ms, a resize 543 ms), so the budget is
/// judged on Linux, and every other check of a test still runs on macOS.
fn assert_attach_budget(elapsed: Duration, what: impl std::fmt::Display) {
    if cfg!(target_os = "macos") {
        eprintln!("budget not judged on macOS: {what} took {elapsed:?}");
    } else {
        assert!(elapsed <= ATTACH_BUDGET, "{what} took {elapsed:?}");
    }
}

#[test]
fn attach_sends_every_key_but_detach_and_returns() {
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    run.agents.fake_agent_record(&out);
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    let selected = run.screen();
    assert!(selected.contains("▌ ◌ Starting  session-1"), "{selected}");

    let attach = run.attach(HINTS);
    assert_attach_budget(attach, "attach");

    run.server.send_keys(SESSION, &["-l", "hello"]);
    run.server.send_keys(SESSION, &["C-c"]);
    wait_until("the agent to receive the text and Ctrl+C", || {
        read_bytes(&out) == b"hello\x03"
    });
    let detach = run.detach();
    assert_attach_budget(detach, "detach");

    // Every byte but the detach key arrived; the key itself did not.
    assert_eq!(read_bytes(&out), b"hello\x03");
    // Back on the list with the same row selected; the agent still runs.
    let list = run.screen();
    assert!(list.contains("▌ ◌ Starting  session-1"), "{list}");
    assert_eq!(run.server.display(SESSION, "#{alternate_on}"), "1");
    assert!(run.agent_runs(1));
    assert!(!exit_file(&run.env).exists());
}

/// SGR press then release of the left button at 1-based `(column, row)` of the pane.
fn click_bytes(column: u16, row: u16) -> String {
    format!("\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m")
}

/// Breaks a pending click pair, so the next press is a single click: opens the help overlay and
/// closes it, waiting for the screen after each key. A bare Escape would break the pair too, but
/// it shows nothing to wait for, and an Escape that the manager reads together with the bytes of
/// the next click is taken as the start of one sequence: the click is lost. Each wait here ends
/// only after the manager has read the key, so the Escape is read alone.
fn break_click_pair(run: &AttachRun) {
    run.server.send_keys(SESSION, &["?"]);
    run.wait_for_text("the help overlay", "?/Esc Close");
    run.server.send_keys(SESSION, &["Escape"]);
    wait_until_observed(
        "the list after the help overlay",
        || run.screen(),
        |screen| !screen.contains("?/Esc Close"),
    );
}

/// The line of `screen` that starts with the `>` selection marker (compact) or holds the `▌`
/// selection edge just inside the pane border (framed and two-pane), if any.
fn selected_line(screen: &str) -> Option<&str> {
    let lines = || screen.lines();
    lines()
        .find(|line| line.starts_with('>') || line.contains("││▌"))
        .or_else(|| lines().find(|line| line.starts_with("│▌")))
}

/// 020 US2 (chrome §9): at 80×24 the real terminal shows the framed screen, a header line, a
/// rounded pane and the mode pill, and a click inside the pane selects the row under it.
#[test]
fn the_framed_screen_shows_its_chrome_and_a_click_selects_a_row() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(80, 24, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&run.server) == ("1".to_string(), "1".to_string())
    });

    let screen = run.screen();
    let lines: Vec<&str> = screen.lines().collect();
    assert!(lines[0].starts_with(" oxherd"), "{screen}");
    assert!(lines[1].starts_with("╭ "), "{screen}");
    assert!(lines[22].starts_with("╰"), "{screen}");
    assert!(lines[23].starts_with(" BROWSE "), "{screen}");

    // Row 3 is the header of the project and row 4 its session: a click on row 4 selects it, and
    // a click on the border selects nothing.
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 4)]);
    wait_until_observed(
        "the session selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("session-1")),
    );
    break_click_pair(&run);
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 2)]);
    // A click that changes nothing leaves no trace; wait for a later effect, then look.
    break_click_pair(&run);
    assert!(
        selected_line(&run.screen()).is_some_and(|line| line.contains("session-1")),
        "a border click changes nothing"
    );
}

/// Scenario A of quickstart.md §3 (US1, FR-001 to FR-003, SC-001, SC-008): a click selects a row, a
/// click on a header folds and unfolds its project, and a double-click on a session attaches
/// exactly as Enter does and returns with that row selected. The pending pair is broken between the
/// steps, so no step depends on real time; the 500 ms edges are unit-tested with a fake timer.
#[test]
fn double_click_attaches_and_detach_returns_selected() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents
        .fake_agent_record(&run.env.root().join("agent-input"));
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.create_session("session-2");
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&run.server) == ("1".to_string(), "1".to_string())
    });

    // 120×12 is two-pane. Rows (1-based): 1 is the header line, 2 the pane borders; the project is
    // row 3 of the sidebar (column 10), and the cards of its sessions are rows 3-4 and 5-6 of the
    // Sessions pane (column 50). A click selects.
    run.server.send_keys(SESSION, &["-l", &click_bytes(50, 3)]);
    wait_until_observed(
        "the first session selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("session-1")),
    );
    run.server.send_keys(SESSION, &["-l", &click_bytes(50, 5)]);
    wait_until_observed(
        "the second session selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("session-2")),
    );

    // A click on the header selects it and folds the project; the counts stay.
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 3)]);
    wait_until_observed(
        "the folded header with its counts",
        || run.screen(),
        |screen| {
            !screen.contains("session-1")
                && selected_line(screen)
                    .is_some_and(|line| line.contains("▸ api") && line.contains("◌2"))
        },
    );
    // The pending pair is broken, so the next click is single.
    break_click_pair(&run);
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 3)]);
    wait_until_observed(
        "the unfolded header",
        || run.screen(),
        |screen| {
            screen.contains("session-1")
                && selected_line(screen).is_some_and(|line| line.contains("▾ api"))
        },
    );

    // Two presses on a session row attach to it, within the budget of Enter.
    let started = Instant::now();
    run.server.send_keys(
        SESSION,
        &[
            "-l",
            &format!("{}{}", click_bytes(50, 3), click_bytes(50, 3)),
        ],
    );
    wait_until_observed(
        "the attached agent with the detach hint",
        || run.screen(),
        |screen| screen.contains(HINTS),
    );
    let attach = started.elapsed();
    assert_attach_budget(attach, "double-click attach");

    run.server.send_keys(SESSION, &["C-]"]);
    wait_until_observed(
        "the list after detaching, with the same row selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("session-1")),
    );
    assert!(run.agent_runs(1));
    assert!(!exit_file(&run.env).exists());
}

/// 023 US2 (`contracts/main-screen.md` §2): in the two-pane layout the Projects pane lists Main
/// first, a click selects it, and a double-click attaches to it through the real mouse path. The
/// hint names Main, and detaching returns with Main selected.
#[test]
fn double_click_on_the_main_row_attaches() {
    let run = AttachRun::with_main_session(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(120, 12, &[]);
    run.wait_for_text("the Main entry", "Main");
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&run.server) == ("1".to_string(), "1".to_string())
    });

    // 120×12 is two-pane. Main is the first entry of the Projects pane: row 3 (1-based), column
    // 10. One click selects it, and the Sessions pane shows its card.
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 3)]);
    wait_until_observed(
        "Main selected",
        || run.screen(),
        |screen| {
            screen.contains("Sessions · Main")
                && selected_line(screen).is_some_and(|line| line.contains("Main"))
        },
    );
    break_click_pair(&run);

    // Two presses on the row attach, within the budget of Enter.
    let started = Instant::now();
    run.server.send_keys(
        SESSION,
        &[
            "-l",
            &format!("{}{}", click_bytes(10, 3), click_bytes(10, 3)),
        ],
    );
    wait_until_observed(
        "the attached Main with the detach hint",
        || run.screen(),
        |screen| screen.contains(HINTS) && screen.contains("Main "),
    );
    let attach = started.elapsed();
    assert_attach_budget(attach, "double-click attach");

    run.server.send_keys(SESSION, &["C-]"]);
    wait_until_observed(
        "the list after detaching, with Main selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("Main")),
    );
    assert!(!exit_file(&run.env).exists());
}

/// SGR wheel notch at 1-based `(column, row)` of the pane: button 65 is down, 64 is up.
fn wheel_bytes(down: bool) -> String {
    format!("\x1b[<{};5;3M", if down { 65 } else { 64 })
}

/// Scenario B of quickstart.md §3 (US2, FR-004, SC-002): on a list taller than the screen, wheel
/// notches scroll it and keep the selected row in view; after scrolling back to the first header,
/// `j` moves the selection one row from where the wheel left it.
#[test]
fn wheel_scrolls_a_long_list() {
    // 25 sessions in 3 projects: 28 list rows on a screen that shows fewer.
    let names: Vec<String> = (1..=25).map(|id| format!("s{id:02}")).collect();
    let counts = [("api", 9), ("web", 8), ("docs", 8)];
    let mut sessions = Vec::new();
    let mut display = Vec::new();
    let mut next = 0;
    for (index, (project, count)) in counts.iter().enumerate() {
        display.push((*project).to_string());
        for _ in 0..*count {
            sessions.push((
                next as u64 + 1,
                index as u64 + 1,
                names[next].as_str(),
                "exited",
            ));
            display.push(names[next].clone());
            next += 1;
        }
    }
    let run = AttachRun::seeded(
        &[("api", "api"), ("web", "web"), ("docs", "docs")],
        &sessions,
    );
    run.start(80, 10, &[]);
    run.wait_for_text("the first rows", "s01");
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&run.server) == ("1".to_string(), "1".to_string())
    });
    assert!(!run.screen().contains("s25"), "the list does not fit");
    let first_line = |screen: &str| screen.lines().next().unwrap_or_default().to_string();

    // Five notches down: the window starts at display row 15, and the selection is in view.
    for _ in 0..5 {
        run.server.send_keys(SESSION, &["-l", &wheel_bytes(true)]);
    }
    wait_until_observed(
        "the list scrolled by 15 rows",
        || run.screen(),
        |screen| first_line(screen).contains(&display[15]),
    );
    let screen = run.screen();
    assert!(
        selected_line(&screen).is_some_and(|line| line.contains(&display[15])),
        "the selection is the first row in view\n{screen}"
    );

    // Five notches up: back at the first header, with the selection at the last row in view.
    for _ in 0..5 {
        run.server.send_keys(SESSION, &["-l", &wheel_bytes(false)]);
    }
    wait_until_observed(
        "the list scrolled back to the first header",
        || run.screen(),
        |screen| first_line(screen).contains("api"),
    );
    let screen = run.screen();
    let window = screen
        .lines()
        .position(|line| line.starts_with('>'))
        .expect("a selected row is in view")
        + 1;
    assert!(
        window < display.len(),
        "the selection is the last row in view\n{screen}"
    );

    // `j` moves one row from there, not from where the selection was before the wheel.
    run.server.send_keys(SESSION, &["j"]);
    wait_until_observed(
        "the selection one row below the wheel's",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains(&display[window])),
    );
}

/// Scenario C of quickstart.md §3 (US3, FR-008, FR-009, SC-007): the outer pane's mouse flags
/// follow the setting: on for the list, off in Settings and after Mouse is turned off, a press
/// does nothing with mouse off, and the choice is in `state.json` and kept by a restart.
#[test]
fn outer_pane_mouse_flags_follow_the_setting() {
    let run = AttachRun::seeded(
        &[("api", "api")],
        &[(1, 1, "one", "exited"), (2, 1, "two", "exited")],
    );
    run.start(80, 10, &[]);
    run.wait_for_text("the list", "two");
    let on = ("1".to_string(), "1".to_string());
    let off = ("0".to_string(), "0".to_string());
    wait_until("the list asks for mouse reports", || {
        mouse_flags(&run.server) == on
    });

    // Settings releases the reports, and so does Mouse off after Esc.
    run.server.send_keys(SESSION, &["s"]);
    run.wait_for_text("Settings", "Mouse             on");
    wait_until("Settings releases the reports", || {
        mouse_flags(&run.server) == off
    });
    run.server.send_keys(SESSION, &["Down", "Enter"]);
    run.wait_for_text("Mouse off", "Mouse             off");
    assert_eq!(mouse_flags(&run.server), off);
    run.server.send_keys(SESSION, &["Escape"]);
    run.wait_for_text("the list", "▾ api");
    assert_eq!(mouse_flags(&run.server), off);

    // A press on the last row does nothing: `j` then moves from the header to the first session,
    // where a press-selected last row would leave it.
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 3)]);
    run.server.send_keys(SESSION, &["j"]);
    wait_until_observed(
        "the first session selected, so the press did nothing",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("one")),
    );
    assert_eq!(mouse_flags(&run.server), off);

    // Quit and start again on the same state: still off, shown in Settings, and kept in the file.
    run.server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&run.env).trim(), "exit=0");
    let state = fs::read(state_dir(&run.env).join("state.json")).unwrap();
    let state: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(state["version"], 17);
    assert_eq!(state["settings"]["mouse_enabled"], false);
    run.server.tmux(&["kill-session", "-t", SESSION]);
    fs::remove_file(exit_file(&run.env)).unwrap();
    run.start(80, 10, &[]);
    run.wait_for_text("the list after the restart", "two");
    run.server.send_keys(SESSION, &["s"]);
    run.wait_for_text("Settings after the restart", "Mouse             off");
    assert_eq!(mouse_flags(&run.server), off);
}

/// One run of scenario D of quickstart.md §3: two sessions, the second selected, then Enter.
/// `setting_on` is the Mouse setting; `agent_asks` is whether the fake agent requests mouse
/// reports (`?1000` and `?1006`) before it logs its input.
fn attached_mouse_run(setting_on: bool, agent_asks: bool) {
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    if agent_asks {
        let out = out.to_string_lossy().replace('\'', "'\\''");
        run.write_agent(&format!(
            "printf '\\033[?1000h\\033[?1006h'\nOUT='{out}'\nstty raw -echo\nexec cat > \"$OUT\"\n"
        ));
    } else {
        run.agents.fake_agent_record(&out);
    }
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.create_session("session-2");
    let on = ("1".to_string(), "1".to_string());
    let off = ("0".to_string(), "0".to_string());
    let following_the_setting = if setting_on { &on } else { &off };
    if !setting_on {
        run.server.send_keys(SESSION, &["s", "Down", "Enter"]);
        run.wait_for_text("Mouse off", "Mouse             off");
        run.server.send_keys(SESSION, &["Escape"]);
        run.wait_for_text("the list", "▾ api");
    }
    wait_until("the flags follow the setting on the list", || {
        mouse_flags(&run.server) == *following_the_setting
    });
    assert!(
        selected_line(&run.screen()).is_some_and(|line| line.contains("session-2")),
        "the new session is selected"
    );

    run.attach(HINTS);
    // The manager released its reports before the attach. With Mouse on, a host that reports status
    // clicks owns the mouse (027 C-6); otherwise only the agent can ask for it now.
    let host_mouse =
        setting_on && tmux_version().is_some_and(|version| version.has_status_clicks());
    let flags_while_attached = || {
        if host_mouse {
            host_owns_the_mouse(&run.server)
        } else {
            mouse_flags(&run.server) == *(if agent_asks { &on } else { &off })
        }
    };
    wait_until(
        "the flags follow the host or the agent while attached",
        flags_while_attached,
    );

    // A press on the row of session-1 goes to the agent or nowhere; the manager reads nothing. An
    // agent that never asked gets nothing, which the text typed after the press shows.
    run.server.send_keys(SESSION, &["-l", &click_bytes(10, 2)]);
    run.server.send_keys(SESSION, &["-l", "x"]);
    if agent_asks {
        wait_until("the agent to receive the press", || {
            let log = read_bytes(&out);
            log.windows(b"\x1b[<0;10;2M".len())
                .any(|window| window == b"\x1b[<0;10;2M")
                && log.ends_with(b"x")
        });
    } else {
        wait_until("the agent to receive the text and no press", || {
            read_bytes(&out) == b"x"
        });
    }
    assert!(
        flags_while_attached(),
        "the press changed the mouse flags of the outer pane"
    );

    run.server.send_keys(SESSION, &["C-]"]);
    wait_until_observed(
        "the list after detaching",
        || run.screen(),
        |screen| !screen.contains("Ctrl+] Detach") && selected_line(screen).is_some(),
    );
    wait_until("the flags follow the setting after detaching", || {
        mouse_flags(&run.server) == *following_the_setting
    });
    let list = run.screen();
    assert!(
        selected_line(&list).is_some_and(|line| line.contains("session-2")),
        "the press did not move the selection\n{list}"
    );
    assert!(run.agent_runs(2));
    assert!(!exit_file(&run.env).exists());
}

/// Scenario D of quickstart.md §3 (US5, FR-010, FR-011, SC-003): while attached the manager asks
/// for no mouse reports and acts on none; an agent that asks for them gets a press, also when the
/// host owns the mouse (027 FR-010), and the flags follow the setting again on return.
#[test]
fn attach_gives_the_mouse_to_the_agent_and_returns_it_by_the_setting() {
    attached_mouse_run(true, true);
}

/// Scenario D with the setting off: the agent still gets the mouse while attached.
#[test]
fn attach_gives_the_mouse_to_the_agent_with_the_setting_off() {
    attached_mouse_run(false, true);
}

/// Scenario D with an agent that never asks for the mouse: a press reaches no one, whether the host
/// owns the mouse (027 C-20) or, on a tmux without status clicks, the outer flags are `0`.
#[test]
fn attach_with_an_agent_that_never_asks_gives_it_no_mouse() {
    attached_mouse_run(true, false);
}

/// `utime + stime` of a process, in clock ticks, from `/proc/<pid>/stat` (the fields count after
/// the last `)`, as the command name may hold spaces and parentheses).
#[cfg(target_os = "linux")]
fn cpu_ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let rest: Vec<&str> = stat[stat.rfind(')').unwrap() + 1..]
        .split_whitespace()
        .collect();
    rest[11].parse::<u64>().unwrap() + rest[12].parse::<u64>().unwrap()
}

/// `getconf CLK_TCK`, the unit of `utime` and `stime`.
#[cfg(target_os = "linux")]
fn clock_ticks_per_second() -> f64 {
    let output = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap()
}

/// The attached loop observes every half second and sleeps in between: over a 2 s window the
/// manager uses under 2% of one core.
#[cfg(target_os = "linux")]
#[test]
fn attached_idle_cpu_under_two_percent() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.attach(HINTS);
    let pane_pid: u32 = run.server.display(SESSION, "#{pane_pid}").parse().unwrap();
    let manager = oxherd_pid(pane_pid).expect("the manager process");

    let cpu_before = cpu_ticks(manager);
    let window_start = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    let elapsed_ticks = window_start.elapsed().as_secs_f64() * clock_ticks_per_second();
    let cpu_used = (cpu_ticks(manager) - cpu_before) as f64;

    assert!(
        cpu_used < elapsed_ticks * 0.02,
        "used {cpu_used} ticks of {elapsed_ticks:.0}"
    );
    let detach = run.detach();
    assert_attach_budget(detach, "detach");
}

/// The attached CPU reading needs `/proc`.
#[cfg(not(target_os = "linux"))]
#[test]
fn attached_idle_cpu_under_two_percent() {
    eprintln!("skipped: process CPU time is read from /proc, which exists on Linux only");
}

#[test]
fn resize_while_attached_reaches_the_agent() {
    let run = AttachRun::new(&[("api", "api")]);
    let size = run.env.root().join("agent-size");
    run.write_agent(&format!(
        "trap 'stty size > \"{}\"' WINCH\nwhile :; do sleep 1 & wait $!; done\n",
        size.display()
    ));
    run.start(80, 24, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.attach(HINTS);

    // The status line takes one row; the agent gets the rest. Each resize reaches it within the
    // attach budget (SC-005), measured around the wait with no fixed sleep.
    for (width, height, seen) in [(100, 30, "29 100"), (50, 20, "19 50")] {
        let started = Instant::now();
        run.server.tmux(&[
            "resize-window",
            "-t",
            SESSION,
            "-x",
            &width.to_string(),
            "-y",
            &height.to_string(),
        ]);
        wait_until(&format!("the agent to see {seen}"), || {
            fs::read_to_string(&size).is_ok_and(|text| text.trim() == seen)
        });
        let reached = started.elapsed();
        assert_attach_budget(reached, "resize");
    }

    // The list is laid out again at the new size: the key summary, clipped to 50 columns, is on
    // the last of twenty rows; the screen text has no trailing blanks, and column 50 is one.
    let clipped: String = SUMMARY_WORKING.chars().take(50).collect();
    let clipped = clipped.trim_end().to_string();
    run.detach_to(&clipped);
    let screen = run.screen();
    let rows: Vec<&str> = screen.lines().collect();
    assert_eq!(rows.len(), 20, "{screen}");
    assert_eq!(rows[19].trim_end(), clipped);
}

/// US4-3, FR-018, FR-019: the window shrinks below the minimum while attached; the agent still
/// gets its size and no message shows over it; on detach the message replaces the list, and the
/// list comes back, same row selected, when the window is large enough again.
#[test]
fn detach_below_the_minimum_shows_the_enlarge_message() {
    let run = AttachRun::new(&[("api", "api")]);
    let size = run.env.root().join("agent-size");
    run.write_agent(&format!(
        "trap 'stty size > \"{}\"' WINCH\nwhile :; do sleep 1 & wait $!; done\n",
        size.display()
    ));
    run.start(80, 24, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.attach(HINTS);

    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "25", "-y", "10"]);
    wait_until("the agent to see 9 25", || {
        fs::read_to_string(&size).is_ok_and(|text| text.trim() == "9 25")
    });
    assert!(!run.screen().contains("Window too small"));

    run.detach_to("Window too small");
    let small = run.screen();
    assert!(!small.contains("Quit"), "{small}");
    assert!(!small.contains("Help"), "{small}");

    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "80", "-y", "24"]);
    wait_until_observed(
        "the list with session-1 selected",
        || run.screen(),
        |screen| selected_line(screen).is_some_and(|line| line.contains("session-1")),
    );
    assert!(!run.screen().contains("Window too small"));
}

#[test]
fn agent_ending_while_attached_returns_with_notice() {
    let run = AttachRun::new(&[("api", "api")]);
    let flag = run.env.root().join("end-now");
    run.write_agent(&format!(
        "echo 'last words (sentinel-attached)'\nwhile [ ! -e '{}' ]; do sleep 0.1; done\n",
        flag.display()
    ));
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.attach(HINTS);

    fs::write(&flag, "").unwrap();

    run.wait_for_text(
        "the list with the ended notice",
        "The agent in \"session-1\" ended. The session is now Exited; press X to delete it.",
    );
    let screen = run.screen();
    assert!(screen.contains("○ Exited  session-1"), "{screen}");
    assert!(screen.contains("●0"), "{screen}");
    assert!(!exit_file(&run.env).exists());

    // The ended pane is still held: Enter on the row shows its final output, Ctrl+] returns.
    run.server.send_keys(SESSION, &["Enter"]);
    run.wait_for_text(
        "the final output view",
        "\"session-1\" — final output (read-only)",
    );
    let view = run.screen();
    assert!(view.contains("last words (sentinel-attached)"), "{view}");
    run.detach_to("1 exited");
    assert!(!exit_file(&run.env).exists());
}

#[test]
fn the_hint_shows_names_with_a_hash_or_a_trailing_semicolon_literally() {
    let run = AttachRun::new(&[("api", "api"), ("a#b", "hash"), ("c;", "semi")]);
    run.agents.fake_agent_sleep();
    // Wide enough for the three entries: a bar that is too long for the client is cut by the
    // host until the crowded bar is windowed.
    run.start(160, 12, &[]);
    run.wait_for_text("the project list", "▾ ");

    for (index, project) in ["api", "a#b", "c;"].into_iter().enumerate() {
        if index > 0 {
            // From the last row of the previous project to the next header.
            run.server.send_keys(SESSION, &["j"]);
        }
        run.create_session("session-1");
        run.attach(HINTS);
        let attached = run.screen();
        let last = attached.lines().last().unwrap().trim_end();
        // The attached entry is bracketed (the e2e run has no colour); a name shared with another
        // project's session carries its project, drawn literally.
        assert!(last.starts_with(HINTS), "{last}");
        if index == 0 {
            assert!(
                last.ends_with(']') && last.contains(" session-1 "),
                "{last}"
            );
        } else {
            assert!(last.contains(&format!(" · {project}]")), "{last}");
        }
        run.detach();
    }
}

#[test]
#[allow(non_snake_case)]
fn attach_works_with_TMUX_set() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(120, 12, &[("TMUX", "/dev/null/dummy,1,0")]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");

    run.attach(HINTS);
    run.detach();

    assert!(run.agent_runs(1));
}

#[test]
fn quit_and_kill_leave_agents_running() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    let pid = run.agent_pid(1);

    // Quit: the agent keeps running and a relaunch lists it.
    run.server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&run.env).trim(), "exit=0");
    assert!(run.agent_runs(1));
    assert_eq!(run.agent_pid(1), pid);
    run.restart(120, 12);
    run.wait_for_text(
        "the running session after a relaunch",
        "◌ Starting  session-1",
    );
    assert_eq!(run.agent_pid(1), pid);

    // Kill -9 of the manager: same outcome. The process list needs /proc, so Linux only.
    #[cfg(target_os = "linux")]
    {
        let pane_pid: u32 = run.server.display(SESSION, "#{pane_pid}").parse().unwrap();
        let manager = oxherd_pid(pane_pid).expect("the manager process");
        let status = std::process::Command::new("kill")
            .args(["-9", &manager.to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        wait_until("the manager to be gone", || {
            std::fs::read_to_string(format!("/proc/{manager}/stat"))
                .map_or(true, |stat| stat.contains(") Z "))
        });
        assert!(run.agent_runs(1));
        assert_eq!(run.agent_pid(1), pid);
        run.restart(120, 12);
        run.wait_for_text(
            "the running session after a kill and a relaunch",
            "◌ Starting  session-1",
        );
        assert_eq!(run.agent_pid(1), pid);
    }
}

/// Quickstart §3: add a project by typing its path, then `n` and Enter; the new session shows as
/// a Working row. The same flow as the scripted smoke run, through the built binary.
#[test]
fn smoke_run_adds_a_project_and_starts_a_session() {
    let run = AttachRun::new(&[]);
    let project = run.env.home().join("proj");
    fs::create_dir_all(&project).unwrap();
    run.agents.fake_agent_sleep();
    run.start(110, 20, &[]);
    run.wait_for_text("the empty main screen", "Add a project to begin");

    run.server.send_keys(SESSION, &["a"]);
    run.server
        .send_keys(SESSION, &["-l", &project.to_string_lossy()]);
    run.server.send_keys(SESSION, &["Enter"]);
    run.wait_for_text("the project header", "▾ proj");
    run.server.send_keys(SESSION, &["n", "Enter"]);

    run.wait_for_text("the new session row", "◌ Starting  session-1");
}

// ---- remappable key bindings (016) ----

/// Scenario A of specs/016-key-bindings/quickstart.md §3: remap Stop to `x` in Settings, see the
/// hint line, the old key inert and the new key in force, the saved file, and the key kept after a
/// restart.
#[test]
fn remapping_stop_to_x_is_in_force_saved_and_kept_after_a_restart() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(120, 28, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.wait_for_text("the Working summary", "S Stop");

    // Settings, Key bindings (Down x6), Enter; Stop (Down x9), Enter; the new key.
    run.server.send_keys(SESSION, &["s"]);
    run.wait_for_text("Settings", "Key bindings");
    run.server.send_keys(SESSION, &["Down"; 7]);
    run.server.send_keys(SESSION, &["Enter"]);
    run.wait_for_text("the section", "Reset to defaults");
    run.server.send_keys(SESSION, &["Down"; 9]);
    run.server.send_keys(SESSION, &["Enter"]);
    run.wait_for_text("the capture", "press a key");
    run.server.send_keys(SESSION, &["x"]);
    run.wait_for_text("the remapped row", "Stop                  x");

    // Back to the list: the hint line names `x`, not `S`.
    // One at a time: two Escapes in one burst reach the terminal parser as Alt+Esc.
    run.server.send_keys(SESSION, &["Escape"]);
    run.wait_for_text("Settings", "Session limit");
    run.server.send_keys(SESSION, &["Escape"]);
    run.wait_for_text("the hint line", "x Stop");
    assert!(!run.screen().contains("S Stop"), "{}", run.screen());

    // `S` does nothing; `x` asks to confirm. In order: had `S` opened the question, `x` would
    // have answered it with "no" and nothing would show.
    run.server.send_keys(SESSION, &["S", "x"]);
    run.wait_for_text("the stop question", "Stop \"session-1\"?");
    run.server.send_keys(SESSION, &["n"]);
    run.wait_for_text("the list again", "x Stop");

    // Saved with the new key.
    run.server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&run.env).trim(), "exit=0");
    let state: serde_json::Value =
        serde_json::from_slice(&fs::read(state_dir(&run.env).join("state.json")).unwrap()).unwrap();
    assert_eq!(state["version"], 17);
    assert_eq!(
        state["settings"]["key_bindings"]["stop"],
        serde_json::json!(["x"])
    );

    // A new manager on the same file still has `x` as Stop.
    run.restart(120, 24);
    run.wait_for_text("the running session after a relaunch", "session-1");
    run.server.send_keys(SESSION, &["Down"]);
    run.wait_for_text("the hint line after a restart", "x Stop");
    assert!(!run.screen().contains("S Stop"), "{}", run.screen());
}

/// Replaces the saved state of `run` with a version-12 file of its project `api` that binds each
/// `(stored action id, key text)` of `edits`, before the binary starts.
fn rebind_in_state(run: &AttachRun, edits: &[(&str, &str)]) {
    let project = canonical(&run.env.home().join("api"));
    let text = common::state_json_v17(
        2,
        &[(1, "api", &project.to_string_lossy(), false, false)],
        1,
        &[],
        true,
        false,
    );
    let mut state: serde_json::Value = serde_json::from_str(&text).unwrap();
    for (action, key) in edits {
        state["settings"]["key_bindings"][*action] = serde_json::json!([key]);
    }
    let mut text = serde_json::to_string_pretty(&state).unwrap();
    text.push('\n');
    common::seed_state(&run.env, &text);
}

/// What the attached user sees of the list once detached: `session-1` selected.
const SELECTED_SESSION_1: &str = "▌ ◌ Starting  session-1";

/// Sends the tmux key `key` to the attached pane, and returns how long the list took to come back
/// with `session-1` selected.
fn detach_with(run: &AttachRun, key: &str) -> Duration {
    let started = Instant::now();
    run.server.send_keys(SESSION, &[key]);
    wait_until_observed(
        "the list after detaching with the remapped key",
        || run.screen(),
        |screen| screen.contains(SELECTED_SESSION_1),
    );
    started.elapsed()
}

/// Scenario B of specs/016-key-bindings/quickstart.md §3 (US4): the remapped Detach key leaves the
/// session at its next attach, the old key reaches the agent, and the status line names the new
/// key. The same for an Alt key and for a function key, and for a key that Stop also holds.
#[test]
fn remapped_detach_detaches_and_the_old_key_reaches_the_agent() {
    // `Ctrl+\`: the old key is passed through to the agent, the new one leaves.
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    run.agents.fake_agent_record(&out);
    rebind_in_state(&run, &[("detach", "Ctrl+\\")]);
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");

    let attach = run.attach("Ctrl+\\ Detach  Alt+, Prev  Alt+. Next  ");
    assert_attach_budget(attach, "attach");
    assert!(!run.screen().contains("Ctrl+] Detach"), "{}", run.screen());

    run.server.send_keys(SESSION, &["C-]"]);
    wait_until("the agent to receive the former Detach key", || {
        read_bytes(&out) == [0x1d]
    });
    // Still attached: the status line shows, not the list.
    assert!(
        run.screen()
            .contains("Ctrl+\\ Detach  Alt+, Prev  Alt+. Next  ")
    );

    let detach = detach_with(&run, "C-\\");
    assert_attach_budget(detach, "detach");
    // The new key did not reach the agent either.
    assert_eq!(read_bytes(&out), [0x1d]);
    assert!(run.agent_runs(1));
    assert!(!exit_file(&run.env).exists());

    // An Alt key and a function key, one attach each; the host takes the key the user typed.
    for (stored, hint, key) in [("Alt+d", "Alt+d", "M-d"), ("F5", "F5", "F5")] {
        let run = AttachRun::new(&[("api", "api")]);
        let out = run.env.root().join("agent-input");
        run.agents.fake_agent_record(&out);
        rebind_in_state(&run, &[("detach", stored)]);
        run.start(120, 12, &[]);
        run.wait_for_text("the project list", "▾ ");
        run.create_session("session-1");

        run.attach(&format!("{hint} Detach  Alt+, Prev  Alt+. Next  "));
        let detach = detach_with(&run, key);
        assert_attach_budget(detach, format_args!("{stored}: detach"));
        assert!(read_bytes(&out).is_empty(), "{stored}");
        assert!(run.agent_runs(1), "{stored}");
    }

    // A key that is also another action's (spec US4 AS4): while attached it detaches, and the
    // other action does not run.
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    rebind_in_state(&run, &[("stop", "F5"), ("detach", "F5")]);
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");

    run.attach("F5 Detach  Alt+, Prev  Alt+. Next  ");
    let detach = detach_with(&run, "F5");
    assert_attach_budget(detach, "detach");
    let list = run.screen();
    assert!(!list.contains("Stop \"session-1\""), "{list}");
    assert!(run.agent_runs(1));
}

// ---- help overlay (017) ----

/// Quickstart §3 of specs/017-help-overlay: `?` opens the overlay at 80×24, `End` reaches the last
/// line, keys that act in the list do nothing (not even `q`), `Esc` returns to the list with the
/// same row selected, and `q` then quits with status 0 and a restored terminal.
#[test]
fn help_overlay_opens_and_closes_in_the_real_terminal() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(80, 24, &[]);
    run.wait_for_text("the browse summary", "? Help  a Add project  n New session");
    let before = run.screen();
    let selected = selected_line(&before).expect("a selected row").to_string();
    assert!(selected.contains("▾"), "{before}");

    run.server.send_keys(SESSION, &["?"]);
    run.wait_for_text("the overlay hint", "↑↓ Scroll  ?/Esc Close");
    let screen = run.screen();
    let lines: Vec<&str> = screen.lines().collect();
    assert!(lines[2].contains("Help"), "{screen}");
    assert!(lines[3].contains("List"), "{screen}");

    run.server.send_keys(SESSION, &["End"]);
    run.wait_for_text(
        "the last line of the overlay",
        "configuration before they reach oxherd.",
    );

    run.server.send_keys(SESSION, &["X", "q"]);
    // A key that the overlay ignores leaves no trace; wait for a later effect, then look.
    run.server.send_keys(SESSION, &["Home"]);
    run.wait_for_text("the top of the overlay", "List");
    let screen = run.screen();
    assert!(screen.contains("↑↓ Scroll  ?/Esc Close"), "{screen}");
    assert!(!screen.contains("Remove"), "{screen}");
    assert!(!exit_file(&run.env).exists(), "the process quit on `q`");

    run.server.send_keys(SESSION, &["Escape"]);
    run.wait_for_text("the browse summary", "? Help  a Add project  n New session");
    let screen = run.screen();
    assert_eq!(selected_line(&screen), Some(selected.as_str()), "{screen}");

    run.server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&run.env).trim(), "exit=0");
    assert_terminal_restored(&run.server);
}

/// How many tmux clients are attached to the host session of agent `id`.
fn attached_clients(run: &AttachRun, id: u64) -> String {
    let target = format!("=oxherd-{id}:");
    run.guard
        .tmux(&[
            "display-message",
            "-p",
            "-t",
            &target,
            "#{session_attached}",
        ])
        .trim()
        .to_string()
}

/// US2, SC-007: below 30×6 the list is replaced by the one message; only Quit acts; the list comes
/// back with the same row selected and `state.json` is not written by any of it.
#[test]
fn enlarge_message_replaces_and_restores_the_list_in_the_real_terminal() {
    let run = AttachRun::new(&[("api", "api")]);
    run.agents.fake_agent_sleep();
    run.start(80, 24, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    let state = common::read_state(&run.env);
    assert_eq!(attached_clients(&run, 1), "0");

    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "25", "-y", "10"]);
    run.wait_for_text("the enlarge message", "Window too small");
    let small = run.screen();
    assert!(!small.contains("Quit"), "{small}");
    assert!(!small.contains("Help"), "{small}");

    // Neither key acts; the message stays and nothing attaches.
    run.server.send_keys(SESSION, &["j", "Enter"]);
    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "26", "-y", "10"]);
    run.wait_for_text("the message for the new size", "26×10)");
    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "25", "-y", "10"]);
    run.wait_for_text("the message for 25×10", "25×10)");
    assert_eq!(run.screen(), small);
    assert_eq!(attached_clients(&run, 1), "0");

    run.server
        .tmux(&["resize-window", "-t", SESSION, "-x", "120", "-y", "12"]);
    run.wait_for_text("the list", "▌ ◌ Starting  session-1");
    assert!(!run.screen().contains("Window too small"));
    assert_eq!(common::read_state(&run.env), state);
}

// ---- diagnostics view (spec 015, quickstart scenario F) ----

#[test]
fn i_opens_diagnostics_and_esc_returns() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    // 30 rows: on macOS the temp paths start with `/private/var/folders/...`, wrap to a second
    // line each, and push the `Files` section below row 24.
    start_oxherd(&env, &server, 80, 30);
    let on_screen = |text: &'static str| {
        let server = &server;
        move || server.capture_pane(SESSION).contains(text)
    };
    wait_until(
        "the main screen with the diagnostics key",
        on_screen("i Diagnostics  s Settings  q Quit"),
    );

    server.send_keys(SESSION, &["i"]);
    wait_until(
        "the diagnostics view and its key summary",
        on_screen("↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back"),
    );
    let view = server.capture_pane(SESSION);
    for section in [
        "Diagnostics",
        "Agent tools",
        "Session host",
        "Terminal",
        "Files",
    ] {
        assert!(view.contains(section), "{section}: {view}");
    }

    server.send_keys(SESSION, &["Escape"]);
    wait_until(
        "the main screen with the diagnostics key",
        on_screen("i Diagnostics  s Settings  q Quit"),
    );
    assert!(!server.capture_pane(SESSION).contains("Agent tools"));

    server.send_keys(SESSION, &["q"]);
    assert_eq!(wait_for_exit_file(&env).trim(), "exit=0");
}

impl AttachRun {
    /// The session the host's client is on, read from the private host; empty with no client.
    fn client_session(&self) -> String {
        self.guard
            .tmux(&["list-clients", "-F", "#{client_session}"])
            .trim()
            .to_string()
    }

    /// Sends `key` to the outer pane, which reaches the inner client, and returns how long the
    /// client took to be on `expected`.
    fn switch_to(&self, key: &str, expected: &str) -> Duration {
        let started = Instant::now();
        self.server.send_keys(SESSION, &[key]);
        wait_until_observed(
            &format!("the client on {expected} after {key}"),
            || self.client_session(),
            |session| session == expected,
        );
        started.elapsed()
    }

    /// The text between the brackets of the bar's last row: the attached entry (the e2e run has no
    /// colour).
    fn attached_entry(&self) -> String {
        let screen = self.screen();
        let last = screen.lines().last().unwrap_or_default().to_string();
        // The hints hold `Ctrl+]`: the entry is between the first `[` and the `]` after it.
        let open = last.find('[').unwrap_or_default();
        let close = last[open..].find(']').map_or(last.len(), |at| open + at);
        last[open..close].to_string()
    }

    /// Three sessions `session-1` to `session-3` in one project, the host client attached to the
    /// selected one. The window is wide enough for the whole bar.
    fn attached_to_three(&self) -> String {
        self.agents.fake_agent_sleep();
        self.attach_three()
    }

    /// [`Self::attached_to_three`] with the agent of the caller, already written.
    fn attach_three(&self) -> String {
        self.start(160, 12, &[]);
        self.wait_for_text("the project list", "▾ ");
        for name in ["session-1", "session-2", "session-3"] {
            self.create_session(name);
        }
        self.attach(HINTS);
        wait_until("the client to be attached", || {
            !self.client_session().is_empty()
        });
        self.client_session()
    }
}

/// US2, SC-003: Next and Previous move the client along the bar and wrap at both ends, the list is
/// never drawn on the way, and each switch takes under 500 ms. After Detach, the list has the last
/// session the developer was on selected (FR-012).
#[test]
fn next_and_previous_move_along_the_cycle_and_wrap() {
    let run = AttachRun::new(&[("api", "api")]);
    let first = run.attached_to_three();
    let handles = ["oxherd-1", "oxherd-2", "oxherd-3"];
    let mut at = handles.iter().position(|handle| *handle == first).unwrap();

    // One lap and one step more in each direction: both ends wrap.
    for (key, step) in [("M-.", 1), ("M-,", handles.len() - 1)]
        .into_iter()
        .flat_map(|(key, step)| std::iter::repeat_n((key, step), handles.len() + 1))
    {
        at = (at + step) % handles.len();
        let elapsed = run.switch_to(key, handles[at]);
        assert_attach_budget(elapsed, format!("switch with {key}"));
        // The bar of the new session marks that session, and no list frame was drawn.
        let screen = run.screen();
        assert!(!screen.contains("▾ "), "{screen}");
        let entry = run.attached_entry();
        assert!(entry.contains(&format!("session-{} ", at + 1)), "{entry}");
    }

    // The manager follows the client at its next poll, then Detach leaves the list on that row.
    std::thread::sleep(Duration::from_millis(1200));
    run.detach_to(&format!("session-{}", at + 1));
    let list = run.screen();
    assert!(
        selected_line(&list).is_some_and(|line| line.contains(&format!("session-{}", at + 1))),
        "{list}"
    );
    assert!(handles.iter().all(|handle| {
        let id: u64 = handle.trim_start_matches("oxherd-").parse().unwrap();
        run.agent_runs(id)
    }));
}

/// US2-5, FR-011, FR-017: with no other session to go to, the switch keys do nothing and do not
/// reach the agent, while an ordinary key still does.
#[test]
fn the_switch_keys_with_no_other_session_send_nothing_to_the_agent() {
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    run.agents.fake_agent_record(&out);
    run.start(120, 12, &[]);
    run.wait_for_text("the project list", "▾ ");
    run.create_session("session-1");
    run.attach(HINTS);

    run.server.send_keys(SESSION, &["-l", "ab"]);
    run.server.send_keys(SESSION, &["M-.", "M-,"]);
    run.server.send_keys(SESSION, &["-l", "cd"]);

    wait_until("the agent to receive the ordinary keys", || {
        read_bytes(&out) == b"abcd"
    });
    assert_eq!(run.client_session(), "oxherd-1");
    run.detach();
    // Not one byte of the two switch keys, and not the detach key either.
    assert_eq!(read_bytes(&out), b"abcd");
}

/// FR-020, C-13: with the manager process killed while a client is attached, the switch keys and
/// Detach still work, because only the host takes part, and every session stays alive.
#[cfg(target_os = "linux")]
#[test]
fn the_switch_and_detach_work_without_the_manager() {
    let run = AttachRun::new(&[("api", "api")]);
    let first = run.attached_to_three();
    let pane_pid: u32 = run.server.display(SESSION, "#{pane_pid}").parse().unwrap();
    let manager = oxherd_pid(pane_pid).expect("the manager process");
    let killed = std::process::Command::new("kill")
        .args(["-9", &manager.to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    wait_until("the manager to be gone", || oxherd_pid(pane_pid).is_none());

    let handles = ["oxherd-1", "oxherd-2", "oxherd-3"];
    let at = handles.iter().position(|handle| *handle == first).unwrap();
    let next = handles[(at + 1) % handles.len()];
    let after = handles[(at + 2) % handles.len()];
    run.switch_to("M-.", next);
    run.switch_to("M-.", after);
    run.switch_to("M-,", next);

    run.server.send_keys(SESSION, &["C-]"]);
    wait_until("the client to detach", || run.client_session().is_empty());
    assert!((1..=3).all(|id| run.agent_runs(id)));
}

/// FR-023: an agent that ends while attached detaches the client and the list comes back with the
/// "now Exited" notice, as before. The client does not move to another session by itself.
#[test]
fn an_agent_ending_while_attached_does_not_switch() {
    let run = AttachRun::new(&[("api", "api")]);
    let attached = run.attached_to_three();
    let id: u64 = attached.trim_start_matches("oxherd-").parse().unwrap();
    let killed = std::process::Command::new("kill")
        .args(["-9", &run.agent_pid(id).to_string()])
        .status()
        .unwrap();
    assert!(killed.success());

    run.wait_for_text(
        "the list with the ended notice",
        &format!(
            "The agent in \"session-{id}\" ended. The session is now Exited; press X to delete it."
        ),
    );
    // No client is left on any session, and the other agents run.
    assert_eq!(run.client_session(), "");
    let screen = run.screen();
    assert!(
        screen.contains(&format!("○ Exited  session-{id}")),
        "{screen}"
    );
    assert!(
        (1..=3)
            .filter(|other| *other != id)
            .all(|other| run.agent_runs(other))
    );
}

/// The version of the tmux on `PATH`, as the manager reads it.
fn tmux_version() -> Option<oxherd::session_host::HostVersion> {
    let output = std::process::Command::new(real_tmux())
        .arg("-V")
        .output()
        .unwrap();
    oxherd::session_host::HostVersion::parse(&String::from_utf8_lossy(&output.stdout))
}

impl AttachRun {
    /// The `MouseDown1Status` binding of the table of the session `handle`, as `list-keys` prints
    /// it, or `None` when it has none.
    fn click_binding(&self, handle: &str) -> Option<String> {
        use oxherd::session_host::config::CLICK_KEY;

        let table = format!("oxherd-{handle}");
        self.guard
            .tmux(&["list-keys", "-T", &table])
            .lines()
            .find_map(|line| {
                let (_, rest) = line.split_once(&format!("{CLICK_KEY} "))?;
                Some(rest.trim().to_string())
            })
    }

    /// Runs the click binding of the session the client is on as a press on the range `token`
    /// would, on the host (the bound command goes to the one attached client).
    fn run_click(&self, token: &str) {
        // The manager writes its own bars on a change (at Mouse on, a tmux of 3.4 or newer); the
        // bars of the test are written right before each press, so no write comes between.
        self.write_click_bars();
        let on = self.client_session();
        let binding = self.click_binding(&on).expect("the click binding");
        // `list-keys` prints the command separator as `\;`; a command string takes a bare `;`.
        let command = binding
            .replace("#{mouse_status_range}", token)
            .replace(" \\; ", " ; ");
        self.guard.tmux(&["if-shell", "-F", "1", &command]);
    }

    /// The messages of the host's client, which hold the error of a command that failed there.
    fn host_messages(&self) -> String {
        self.guard.tmux(&["show-messages"])
    }

    /// Writes clickable bars for the three sessions with the library's commands, as an attach with
    /// Mouse on would: each bar has a token `s<n>` for the other sessions, one more for a session that
    /// is not there (`s9`), and the Next and Previous targets of the cycle.
    fn write_click_bars(&self) {
        use oxherd::session_host::Handle;
        use oxherd::session_host::bar::{BarEntry, SessionBar, session_commands};
        use oxherd::sessions::SessionStatus;
        use oxherd::ui::keys::KeyBindings;
        use oxherd::ui::session_bar::RegionToken;
        use oxherd::ui::theme::Theme;

        let keys = KeyBindings::default().host_keys();
        let ids = [1u64, 2, 3];
        let bar = |attached: u64| {
            let neighbour = |step: usize| {
                let at = ids.iter().position(|id| *id == attached).unwrap();
                Handle::listed(&format!("oxherd-{}", ids[(at + step) % ids.len()]))
            };
            let entries = ids
                .iter()
                .copied()
                .chain([9])
                .map(|id| BarEntry {
                    text: format!("● session-{id} Working"),
                    status: SessionStatus::Working,
                    attached: id == attached,
                    token: (id != attached).then(|| RegionToken::new(&format!("s{id}")).unwrap()),
                    target: (id != attached).then(|| Handle::listed(&format!("oxherd-{id}"))),
                })
                .collect();
            SessionBar {
                handle: Handle::listed(&format!("oxherd-{attached}")),
                keys,
                left: None,
                entries,
                right: None,
                next: Some(neighbour(1)),
                previous: Some(neighbour(2)),
                clickable: true,
            }
        };
        // The words that `set_bars` runs, sent through the guard, which knows the private host of
        // this run (a gateway of the test process would talk to another socket directory).
        let words = session_commands(
            &[bar(1), bar(2), bar(3)],
            Theme::Dark,
            oxherd::ui::theme::ColorDepth::Mono,
        );
        let args: Vec<&str> = words.iter().map(|word| word.to_str().unwrap()).collect();
        self.guard.tmux(&args);
    }
}

/// US1, acceptance scenarios 1 and 6, SC-002 (research R11), on any tmux version: the command bound
/// to `MouseDown1Status` moves a real client to the session of the token, and an unmapped token, an
/// empty one (a press outside every range), the token of a session that is not there and the
/// attached entry (no token) leave the client where it is with no error in the host's messages.
/// Next, Previous and Detach still work afterwards. Only tmux's own range hit test is left to
/// [`a_click_on_an_entry_of_the_bar_switches_to_it`].
#[test]
fn the_bound_click_command_switches_a_real_client_and_ignores_other_tokens() {
    let run = AttachRun::new(&[("api", "api")]);
    let first = run.attached_to_three();
    run.write_click_bars();
    assert!(
        run.click_binding(&first).is_some(),
        "{first}: {}",
        run.guard.tmux(&["list-keys"])
    );

    let target = if first == "oxherd-3" {
        "oxherd-1"
    } else {
        "oxherd-3"
    };
    run.run_click(&format!("s{}", target.trim_start_matches("oxherd-")));
    wait_until_observed(
        "the client on the clicked session",
        || run.client_session(),
        |session| session == target,
    );
    // No list frame was drawn on the way.
    assert!(!run.screen().contains("▾ "), "{}", run.screen());

    for token in [
        "zz",
        "",
        "s9",
        &format!("s{}", target.trim_start_matches("oxherd-")),
    ] {
        run.run_click(token);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(run.client_session(), target, "token {token:?}");
        let messages = run.host_messages();
        assert!(
            !messages.contains("can't find") && !messages.contains("unknown"),
            "token {token:?}: {messages}"
        );
    }

    // The keys of the table still work.
    let ids = ["oxherd-1", "oxherd-2", "oxherd-3"];
    let at = ids.iter().position(|id| *id == target).unwrap();
    run.switch_to("M-.", ids[(at + 1) % ids.len()]);
    run.switch_to("M-,", target);
    run.server.send_keys(SESSION, &["C-]"]);
    wait_until("the client to detach", || run.client_session().is_empty());
    assert!((1..=3).all(|id| run.agent_runs(id)));
}

/// US1, SC-001, SC-004 (research R11): a left click on the third entry of the bar moves the client
/// there with no list frame in between. Branches on the tmux version, since a click on the status
/// line needs 3.4 or newer: on an older tmux the manager leaves `mouse` off and binds no click, so
/// the same click does nothing.
#[test]
fn a_click_on_an_entry_of_the_bar_switches_to_it() {
    let run = AttachRun::new(&[("api", "api")]);
    let first = run.attached_to_three();
    let clicks = tmux_version().is_some_and(|version| version.has_status_clicks());

    let screen = run.screen();
    let rows = screen.lines().count() as u16;
    let status = screen.lines().last().unwrap_or_default().to_string();
    let first_number: u64 = first.trim_start_matches("oxherd-").parse().unwrap();
    let wanted = if first_number == 3 { 1 } else { 3 };
    let at = status
        .find(&format!("session-{wanted} "))
        .unwrap_or_else(|| panic!("an entry for session-{wanted}: {status}"));
    let column = status[..at].chars().count() as u16 + 2;
    run.server
        .send_keys(SESSION, &["-l", &click_bytes(column, rows)]);

    if clicks {
        wait_until_observed(
            "the client on the clicked session",
            || run.client_session(),
            |session| *session == format!("oxherd-{wanted}"),
        );
        assert!(!run.screen().contains("▾ "), "{}", run.screen());
    } else {
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(run.client_session(), first);
        assert_eq!(run.guard.tmux(&["show", "-gv", "mouse"]).trim(), "off");
        assert!(run.click_binding(&first).is_none());
    }
}

/// SGR press then release of `button` (0 left, 2 right, plus 8 for Alt and 16 for Ctrl) at 1-based
/// `(column, row)`.
fn button_bytes(button: u8, column: u16, row: u16) -> String {
    format!("\x1b[<{button};{column};{row}M\x1b[<{button};{column};{row}m")
}

/// The 1-based column of the first cell of `needle` in `row`, plus `offset` cells.
fn column_of(row: &str, needle: &str, offset: usize) -> u16 {
    let at = row
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in the status row: {row}"));
    (row[..at].chars().count() + 1 + offset) as u16
}

/// US3, FR-003, FR-004, SC-002, C-5: a click on the hints, on a gap between entries and on the
/// attached entry, and a right button, a bare release, a Ctrl press and an Alt press on an entry
/// that is switchable, leave the client where it is and send nothing to the agent. Next, Previous
/// and Detach still work afterwards. The same outcomes hold on any tmux version: with 3.4 or newer
/// the binding ignores each of these presses, and on an older one `mouse` is off and nothing is
/// bound. Only tmux's own range hit test on 3.4 or newer decides the first case there; the
/// container (3.3a) takes the second.
#[test]
fn clicks_that_must_do_nothing_leave_the_session_and_the_agent_alone() {
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    run.agents.fake_agent_record(&out);
    let first = run.attach_three();
    let number = |handle: &str| -> u64 { handle.trim_start_matches("oxherd-").parse().unwrap() };
    let other = if number(&first) == 3 { 1 } else { 3 };

    let screen = run.screen();
    let rows = screen.lines().count() as u16;
    let status = screen.lines().last().unwrap_or_default().to_string();
    // The hints end with two spaces; the first two spaces after them lie between two entries.
    let entries = status.find("Next  ").unwrap() + "Next  ".len();
    let gap = column_of(&status[entries..], "  ", 0) + status[..entries].chars().count() as u16;
    let hints = column_of(&status, "Detach", 1);
    let attached = column_of(&status, "[", 1);
    let switchable = column_of(&status, &format!("session-{other} "), 1);
    assert!(
        hints < attached && gap > 0,
        "hints {hints}, gap {gap}, attached {attached}: {status}"
    );

    let left = |column| button_bytes(0, column, rows);
    let presses = [
        left(hints),
        left(gap),
        left(attached),
        // Right button, press and release.
        button_bytes(2, switchable, rows),
        // A release with no press before it.
        format!("\x1b[<0;{switchable};{rows}m"),
        // Ctrl and Alt with the left button.
        button_bytes(16, switchable, rows),
        button_bytes(8, switchable, rows),
    ];
    for press in presses {
        run.server.send_keys(SESSION, &["-l", &press]);
    }
    // An ordinary key after the presses: when it reaches the agent as the only byte, the presses
    // went nowhere, and it reaches the agent of the session the client is still on.
    run.server.send_keys(SESSION, &["-l", "x"]);
    wait_until("the agent to receive the text and no press", || {
        read_bytes(&out) == b"x"
    });
    assert_eq!(run.client_session(), first);
    let host_messages = run.host_messages();
    assert!(
        !host_messages.contains("can't find") && !host_messages.contains("unknown"),
        "{host_messages}"
    );

    // The keys of the table still work.
    let ids = ["oxherd-1", "oxherd-2", "oxherd-3"];
    let at = ids.iter().position(|id| *id == first).unwrap();
    run.switch_to("M-.", ids[(at + 1) % ids.len()]);
    run.switch_to("M-,", &first);
    run.server.send_keys(SESSION, &["C-]"]);
    wait_until("the client to detach", || run.client_session().is_empty());
    assert!((1..=3).all(|id| run.agent_runs(id)));
}

/// One run of US4 (C-6, C-20, FR-009, research R6): with the host mouse on, a press, a release and
/// a wheel step inside the pane reach an agent that asked for mouse reports, as the agent's own
/// bytes, and reach no one when the agent did not ask. The pane is not in a mode afterwards: no
/// pane binding turns the wheel into copy mode. On tmux older than 3.4 the manager keeps the host
/// mouse off, so the run sets it on the private host directly; the passthrough is the same there
/// (the version gate keeps the feature off, not the pane). A version that forwards differently is
/// to be left out in `HostVersion::has_status_clicks`.
fn pane_mouse_run(agent_asks: bool) {
    let run = AttachRun::new(&[("api", "api")]);
    let out = run.env.root().join("agent-input");
    if agent_asks {
        let out = out.to_string_lossy().replace('\'', "'\\''");
        run.write_agent(&format!(
            "printf '\\033[?1000h\\033[?1006h'\nOUT='{out}'\nstty raw -echo\nexec cat > \"$OUT\"\n"
        ));
    } else {
        run.agents.fake_agent_record(&out);
    }
    let first = run.attach_three();
    if tmux_version().is_some_and(|version| version.has_status_clicks()) {
        assert_eq!(run.guard.tmux(&["show", "-gv", "mouse"]).trim(), "on");
    } else {
        run.guard.tmux(&["set-option", "-g", "mouse", "on"]);
    }

    // Inside the pane: row 2 is above the status row of the bar.
    let (press, release, wheel) = ("\x1b[<0;10;2M", "\x1b[<0;10;2m", "\x1b[<64;10;2M");
    for bytes in [press, release, wheel] {
        run.server.send_keys(SESSION, &["-l", bytes]);
    }
    run.server.send_keys(SESSION, &["-l", "x"]);
    if agent_asks {
        wait_until("the agent to receive the press, release and wheel", || {
            let log = read_bytes(&out);
            [press, release, wheel].iter().all(|bytes| {
                log.windows(bytes.len())
                    .any(|window| window == bytes.as_bytes())
            }) && log.ends_with(b"x")
        });
    } else {
        wait_until("the agent to receive the text and nothing else", || {
            read_bytes(&out) == b"x"
        });
    }

    let target = format!("={first}:");
    let in_mode = run
        .guard
        .tmux(&["display-message", "-p", "-t", &target, "#{pane_in_mode}"]);
    assert_eq!(in_mode.trim(), "0", "the pane is in a mode");
    assert_eq!(run.client_session(), first);
    run.server.send_keys(SESSION, &["C-]"]);
    wait_until("the client to detach", || run.client_session().is_empty());
}

#[test]
fn a_pane_that_asked_for_the_mouse_gets_press_release_and_wheel() {
    pane_mouse_run(true);
}

#[test]
fn a_pane_without_mouse_mode_gets_nothing_from_the_mouse() {
    pane_mouse_run(false);
}
