#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Launch after a machine restart (feature 009, contracts/restart.md, quickstart §3 scenario C):
//! five saved records on real git worktrees, and a private throwaway tmux socket with no server
//! or with an empty one. Each test owns its host through a `HostGuard`.

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use oxherd::clock::FixedClock;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, Launched, run_launch};
use oxherd::projects::ProjectId;
use oxherd::sessions::{SessionId, SessionStatus, ToolId};
use oxherd::ui::{Mode, NoticeKind, Selected};
use tempfile::TempDir;

use common::{
    HostGuard, TempEnv, WorkspaceRow, canonical, git_head, git_output, git_repo, key, launch_env,
    press, read_state, render_lines, seed_state, serialized, snapshot_dir, state_dir,
    state_json_v7, wait_until, with_recording_bell, write_executable,
};

/// 2026-12-14T09:08:07Z, the wall second of the launch.
const FIXED_SECONDS: u64 = 1_797_239_287;

/// `(id, name, saved status, saved status_since)`: one record of every live status, and one that
/// was already Exited when the machine went down.
const RECORDS: [(u64, &str, &str, Option<u64>); 5] = [
    (1, "alpha", "working", Some(1_797_000_001)),
    (2, "bravo", "waiting", Some(1_797_000_002)),
    (3, "charlie", "idle", Some(1_797_000_003)),
    (4, "delta", "starting", Some(1_797_000_004)),
    (5, "echo", "exited", None),
];

/// One project `api` that is a real repository with a worktree on `oxherd/<name>` for each of
/// [`RECORDS`], the saved state that lists them, and a private host socket nothing runs on. Fields
/// drop in order: the host guard first, then the directories.
struct Restart {
    guard: HostGuard,
    env: TempEnv,
    parent: TempDir,
    project: PathBuf,
}

impl Restart {
    fn new() -> Self {
        let env = TempEnv::new();
        // In the canonical `/tmp`: the saved workspace paths must equal the derived ones.
        let parent = tempfile::Builder::new()
            .tempdir_in(canonical(Path::new("/tmp")))
            .unwrap();
        let project = canonical(&git_repo(&parent, "api", 1));
        let base = git_head(&project);
        let root = parent.path().join("api-oxherd");
        fs::create_dir_all(&root).unwrap();
        let workspaces: Vec<WorkspaceRow> = RECORDS
            .iter()
            .map(|(_, name, _, _)| {
                let row = WorkspaceRow {
                    path: canonical(&root).join(name).to_string_lossy().into_owned(),
                    branch: format!("oxherd/{name}"),
                    base: base.clone(),
                    removed: false,
                };
                git_output(&project, &["branch", "--no-track", &row.branch, &base]);
                git_output(&project, &["worktree", "add", "-q", &row.path, &row.branch]);
                row
            })
            .collect();
        let sessions: Vec<_> = RECORDS
            .iter()
            .zip(workspaces)
            .map(|(&(id, name, status, since), workspace)| {
                (id, 1, name, status, since, Some(workspace))
            })
            .collect();
        seed_state(
            &env,
            &state_json_v7(
                2,
                &[(1, "api", project.to_str().unwrap(), true, false)],
                6,
                &sessions,
                true,
            ),
        );
        Self {
            guard: HostGuard::new(),
            env,
            parent,
            project,
        }
    }

    /// The workspace folder of `name`.
    fn workspace(&self, name: &str) -> PathBuf {
        canonical(&self.parent.path().join("api-oxherd")).join(name)
    }

    /// A tmux server on the private socket with no session in it.
    fn start_empty_server(&self) {
        self.guard.tmux(&["new-session", "-d", "-s", "scratch"]);
        self.guard.tmux(&["set-option", "-g", "exit-empty", "off"]);
        self.guard.tmux(&["kill-session", "-t", "scratch"]);
        assert_eq!(self.guard.tmux(&["list-sessions"]), "");
    }

    /// `run_launch` in this process on the private host: real tmux, fake agent tools, an
    /// interactive terminal, and the fixed clock.
    fn launch(&self) -> Launched {
        let env = &self.env;
        if !env.bin().join("tmux").exists() {
            env.symlink_real_tmux();
            // Delete and a new isolated session run git on the launch `PATH`.
            symlink(real_git(), env.bin().join("git")).unwrap();
            env.fake_tool("claude");
            env.fake_tool("antigravity");
        }
        let mut launch = launch_env(env, &env.home());
        launch.agent_env = vec![
            (OsString::from("PATH"), env.path_value()),
            (OsString::from("HOME"), env.home_value()),
            // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ];
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(FIXED_SECONDS))),
            socket_name: self.guard.socket().to_string(),
            ..LaunchDeps::default()
        };
        serialized(|| run_launch(&launch, &deps)).unwrap()
    }

    /// The names of the branches `oxherd/*`.
    fn oxherd_branches(&self) -> Vec<String> {
        git_output(
            &self.project,
            &[
                "for-each-ref",
                "--format=%(refname:short)",
                "refs/heads/oxherd",
            ],
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    /// Every registered worktree path of the project, as git lists them.
    fn worktree_paths(&self) -> Vec<String> {
        git_output(&self.project, &["worktree", "list", "--porcelain"])
            .lines()
            .filter_map(|line| line.strip_prefix("worktree ").map(str::to_string))
            .collect()
    }

    /// A key press on `launched`, with process spawns serialized against script writes elsewhere.
    fn press_char(launched: &mut Launched, c: char) {
        serialized(|| launched.app.handle_event(&key(c), &mut launched.services));
    }

    /// Runs the loop's ticks on `launched` until `done` holds.
    fn tick_until(launched: &mut Launched, what: &str, mut done: impl FnMut(&Launched) -> bool) {
        wait_until(what, || {
            let now = launched.services.timer.now();
            serialized(|| launched.app.tick(now, &mut launched.services));
            done(launched)
        });
    }

    /// The state file as JSON.
    fn saved(&self) -> serde_json::Value {
        serde_json::from_slice(&read_state(&self.env)).unwrap()
    }

    /// Identity of the state file on disk: a save writes a new file and renames it into place.
    fn state_file_identity(&self) -> (u64, i64, i64) {
        let metadata = fs::metadata(state_dir(&self.env).join("state.json")).unwrap();
        (metadata.ino(), metadata.mtime(), metadata.mtime_nsec())
    }
}

/// The first `git` found on the `PATH` of the test process.
fn real_git() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|candidate| candidate.is_file())
        .expect("git is not installed on PATH")
}

/// The `status_since` every record has after a launch with nothing live (contracts/restart.md §2).
fn launched_since(saved: Option<u64>) -> Option<u64> {
    saved.map(|_| FIXED_SECONDS)
}

/// Every record of `launched` shows Exited with its identity unchanged, and nothing is on the
/// notice list (FR-014, FR-016, FR-017).
fn assert_rows_exited(restart: &Restart, launched: &Launched) {
    let sessions = &launched.app.sessions;
    assert_eq!(sessions.sessions.len(), RECORDS.len());
    for &(id, name, _, since) in &RECORDS {
        let session = sessions.get(SessionId(id)).unwrap();
        assert_eq!(session.status, SessionStatus::Exited, "{name}");
        assert_eq!(session.status_since, launched_since(since), "{name}");
        assert_eq!(session.project, ProjectId(1), "{name}");
        assert_eq!(session.name, name);
        assert_eq!(session.tool, ToolId::ClaudeCode, "{name}");
        assert!(session.isolated, "{name}");
        let workspace = session.workspace.as_ref().unwrap();
        assert_eq!(workspace.branch, format!("oxherd/{name}"));
        assert_eq!(workspace.path, restart.workspace(name), "{name}");
        assert!(!workspace.removed, "{name}");
    }
    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert!(launched.app.unassigned.rows().is_empty());
}

/// The screen of `launched` shows one Exited row per record and no other status.
fn assert_screen_exited(launched: &mut Launched) {
    let screen = render_lines(&mut launched.app, &launched.services, 110, 14);
    for &(_, name, _, _) in &RECORDS {
        let rows: Vec<&String> = screen.iter().filter(|row| row.contains(name)).collect();
        assert_eq!(rows.len(), 1, "{name}: {screen:#?}");
        assert!(rows[0].contains("Exited"), "{name}: {screen:#?}");
    }
    // The project row counts every status, so only the session rows are looked at.
    for status in ["Working", "Waiting", "Idle", "Starting"] {
        assert!(
            screen
                .iter()
                .filter(|row| row.contains("Claude Code"))
                .all(|row| !row.contains(status)),
            "{status}: {screen:#?}"
        );
    }
}

/// The state file holds the launch result: Exited with the `status_since` of the contract.
fn assert_saved_exited(restart: &Restart) {
    let saved = restart.saved();
    let sessions = saved["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), RECORDS.len());
    for (session, &(id, name, _, since)) in sessions.iter().zip(&RECORDS) {
        assert_eq!(session["id"], id, "{name}");
        assert_eq!(session["status"], "exited", "{name}");
        assert_eq!(
            session["status_since"],
            serde_json::json!(launched_since(since)),
            "{name}"
        );
        assert_eq!(session["name"], name);
        assert_eq!(session["workspace"]["branch"], format!("oxherd/{name}"));
    }
}

#[test]
fn restart_shows_every_record_exited_no_server() {
    let restart = Restart::new();
    // The machine just started: no tmux server exists on the socket.
    assert!(restart.guard.pane_pids().is_empty());

    let mut launched = restart.launch();

    assert_rows_exited(&restart, &launched);
    assert_screen_exited(&mut launched);
    assert_saved_exited(&restart);
}

#[test]
fn restart_shows_every_record_exited_empty_server() {
    let restart = Restart::new();
    restart.start_empty_server();

    let mut launched = restart.launch();

    assert_rows_exited(&restart, &launched);
    assert_screen_exited(&mut launched);
    assert_saved_exited(&restart);
}

#[test]
fn restart_launch_changes_no_workspace_or_branch() {
    let restart = Restart::new();
    let branches = restart.oxherd_branches();
    let worktrees = restart.worktree_paths();
    assert_eq!(branches.len(), RECORDS.len());
    assert_eq!(worktrees.len(), RECORDS.len() + 1);
    let before = snapshot_dir(restart.parent.path());

    let launched = restart.launch();

    // Project, worktrees and their files: byte for byte the same. The state file is elsewhere.
    assert_eq!(snapshot_dir(restart.parent.path()), before);
    assert_eq!(restart.oxherd_branches(), branches);
    assert_eq!(restart.worktree_paths(), worktrees);
    // No record is dropped.
    assert_eq!(launched.app.sessions.sessions.len(), RECORDS.len());
    for &(_, name, _, _) in &RECORDS {
        assert!(restart.workspace(name).is_dir(), "{name}");
    }
}

#[test]
fn restart_launch_rings_no_bell_and_shows_no_notice() {
    let restart = Restart::new();
    let launched = restart.launch();
    let Launched {
        mut app,
        services,
        location: _,
        guard: _instance,
        environment: _,
    } = launched;
    let (mut services, bell) = with_recording_bell(services);

    // The host-lost message needs a live session at a previous check; nothing was live.
    assert!(app.notices.is_empty(), "{:?}", app.notices);
    assert!(
        app.notices
            .iter()
            .all(|notice| notice.kind != NoticeKind::HostLost)
    );
    // Later ticks add nothing: no agent is live, so the loop has no work.
    for _ in 0..3 {
        let now = services.timer.now();
        serialized(|| app.tick(now, &mut services));
    }
    assert_eq!(bell.rings(), 0);
    assert!(app.notices.is_empty(), "{:?}", app.notices);
}

#[test]
fn relaunch_after_restart_shows_same_rows() {
    let restart = Restart::new();
    let first = restart.launch();
    assert_rows_exited(&restart, &first);
    let saved = read_state(&restart.env);
    let identity = restart.state_file_identity();
    drop(first);

    let mut second = restart.launch();

    assert_rows_exited(&restart, &second);
    assert_screen_exited(&mut second);
    // Nothing changed, so nothing was saved: same bytes, same file, same modification time.
    assert_eq!(read_state(&restart.env), saved);
    assert_eq!(restart.state_file_identity(), identity);
}

#[test]
fn restart_with_missing_workspace_launches_exited() {
    let restart = Restart::new();
    // One worktree folder was removed by hand; git still has its branch and its registration.
    fs::remove_dir_all(restart.workspace("charlie")).unwrap();

    let mut launched = restart.launch();

    // The launch did not fail: every row is Exited, the record keeps its workspace.
    let sessions = &launched.app.sessions;
    assert_eq!(sessions.sessions.len(), RECORDS.len());
    for &(id, name, _, _) in &RECORDS {
        let session = sessions.get(SessionId(id)).unwrap();
        assert_eq!(session.status, SessionStatus::Exited, "{name}");
        assert!(session.workspace.is_some(), "{name}");
    }
    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert_screen_exited(&mut launched);
    assert_saved_exited(&restart);
    // The launch did not create the folder again, and the branch is intact.
    assert!(!restart.workspace("charlie").exists());
    assert_eq!(restart.oxherd_branches().len(), RECORDS.len());
}

/// Selects session `id` and presses `X`; the screen then holds the delete question.
fn ask_to_delete(launched: &mut Launched, id: u64) -> Vec<String> {
    launched.app.selected = Some(Selected::Session(SessionId(id)));
    Restart::press_char(launched, 'X');
    render_lines(&mut launched.app, &launched.services, 200, 14)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect()
}

#[test]
fn restart_then_delete_keep_and_remove_then_new_session() {
    let restart = Restart::new();
    let mut launched = restart.launch();
    assert_rows_exited(&restart, &launched);
    // An uncommitted file in each workspace: only then Delete offers Keep and Delete everything.
    fs::write(restart.workspace("alpha").join("kept.txt"), "kept\n").unwrap();
    fs::write(restart.workspace("bravo").join("lost.txt"), "lost\n").unwrap();
    let kept_files = snapshot_dir(&restart.workspace("alpha"));
    let kept_head = git_output(&restart.project, &["rev-parse", "oxherd/alpha"]);

    // Row 1: Delete, keep the workspace. The row goes; the folder, its files and the branch stay.
    let rows = ask_to_delete(&mut launched, 1);
    assert!(
        rows.contains(&"\"alpha\" has 1 changed file that exist nowhere else.".to_string()),
        "{rows:#?}"
    );
    Restart::press_char(&mut launched, 'k');
    Restart::tick_until(&mut launched, "alpha to leave the list", |launched| {
        launched.app.sessions.get(SessionId(1)).is_none()
    });
    assert!(restart.workspace("alpha").is_dir());
    assert_eq!(snapshot_dir(&restart.workspace("alpha")), kept_files);
    assert_eq!(
        git_output(&restart.project, &["rev-parse", "oxherd/alpha"]),
        kept_head
    );
    assert!(
        restart
            .oxherd_branches()
            .contains(&"oxherd/alpha".to_string())
    );

    // Row 2: Delete everything. The warning shows first; folder and branch go after the answer.
    let rows = ask_to_delete(&mut launched, 2);
    assert!(
        rows.contains(&"\"bravo\" has 1 changed file that exist nowhere else.".to_string()),
        "{rows:#?}"
    );
    assert!(
        restart.workspace("bravo").is_dir(),
        "nothing is removed before the answer"
    );
    Restart::press_char(&mut launched, 'd');
    Restart::tick_until(&mut launched, "bravo to leave the list", |launched| {
        launched.app.sessions.get(SessionId(2)).is_none()
    });
    assert!(!restart.workspace("bravo").exists());
    assert!(
        !restart
            .oxherd_branches()
            .contains(&"oxherd/bravo".to_string())
    );
    assert!(
        !restart
            .worktree_paths()
            .contains(&restart.workspace("bravo").display().to_string())
    );

    // The other three records are untouched, and a new isolated session starts normally.
    write_executable(
        &restart.env.bin().join("claude"),
        "#!/bin/sh\nwhile :; do sleep 1; done\n",
        0o755,
    );
    Restart::press_char(&mut launched, 'n');
    assert!(matches!(launched.app.mode, Mode::NewSession(_)));
    serialized(|| {
        launched.app.handle_event(
            &press(KeyCode::Enter, KeyModifiers::NONE),
            &mut launched.services,
        );
    });
    assert_eq!(launched.app.mode, Mode::Browse);
    let fresh = launched
        .app
        .sessions
        .sessions
        .iter()
        .find(|session| !RECORDS.iter().any(|&(id, ..)| id == session.id.0))
        .expect("the new session is in the list");
    // A name of its own: no collision with the kept workspace or any other saved one.
    assert!(RECORDS.iter().all(|&(_, name, ..)| name != fresh.name));
    let workspace = fresh.workspace.as_ref().expect("an isolated workspace");
    assert!(Path::new(&workspace.path).is_dir());
    assert_ne!(Path::new(&workspace.path), restart.workspace("alpha"));
    assert!(restart.workspace("alpha").is_dir());
    for name in ["charlie", "delta", "echo"] {
        assert!(restart.workspace(name).is_dir(), "{name}");
    }
}
