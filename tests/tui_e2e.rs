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

/// The "60×8, Antigravity missing" example of contracts/main-screen.md.
const SCREEN_60X8_ANTIGRAVITY_MISSING: [&str; 8] = [
    "",
    "",
    "                   Add a project to begin",
    "",
    "",
    "Antigravity (antigravity) not found: sessions using",
    "Antigravity cannot be created; install it and restart oxherd",
    "a Add project  q Quit",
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
        "env -i PATH='{path}' HOME='{home}' TERM=xterm-256color '{bin}'; echo exit=$? > '{exit}'; sleep 30",
        path = env.path_value().to_string_lossy(),
        home = env.home_value().to_string_lossy(),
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

/// The state directory the binary resolves for `env` (no `XDG_STATE_HOME` is set).
fn state_dir(env: &TempEnv) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        env.home().join("Library/Application Support/oxherd")
    } else {
        env.home().join(".local/state/oxherd")
    }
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

const DAMAGED_SUMMARY: &str =
    "Saved state could not be read; defaults were loaded. Damaged copy kept at";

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
    let summary = format!("{DAMAGED_SUMMARY} {}", copies[0].display());
    assert!(screen.contains(&summary), "{screen:?}");
    assert!(
        screen.iter().any(|line| line.contains(&parse_error)),
        "{screen:?}"
    );
    assert_eq!(
        screen.last().map(String::as_str),
        Some("a Add project  q Quit")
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
fn the_state_file_exists_with_version_2_before_quitting() {
    let env = env_with_both_tools();
    let server = TmuxTestServer::new(&env);
    start_oxherd(&env, &server, 40, 7);
    wait_for_screen(&server, "the 40x7 empty main screen", &SCREEN_40X7);

    let state = std::fs::read(state_dir(&env).join("state.json")).unwrap();

    let value: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(
        value,
        serde_json::json!({"version": 2, "next_project_id": 1, "projects": []})
    );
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
    "a Add project  q Quit",
];

const SUMMARY_BROWSE: &str = "a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit";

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
