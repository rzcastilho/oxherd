#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Missing project directories through the main screen, in-process: `run_launch` with a real
//! throwaway tmux server (one `HostGuard` socket per test), a real git repository whose parent is a
//! temp folder, fake agents, key events fed to the `App`, and a real `FileSink` on a temp state
//! directory. The directory is renamed on disk, and one availability pass is run by hand.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oxherd::projects::ProjectId;
use oxherd::session_host::{AgentState, Handle};
use oxherd::sessions::stop::SessionTiming;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::{Mode, NoticeKind, project_missing_line};

use common::{IsolatedRig, git_log_calls, git_output, read_state, snapshot_dir, without_time};

/// Where the project is renamed to: next to it, inside the rig's temp parent. The rig's residue
/// check allows only `api` and its workspaces folder there, so a test renames it back.
fn moved(rig: &IsolatedRig) -> PathBuf {
    rig.parent.path().join("api-moved")
}

/// One availability pass, as the run loop makes it when it is due.
fn pass(rig: &mut IsolatedRig) {
    let now = rig.launched.services.timer.now();
    rig.launched.app.next_check = Some(now);
    rig.launched
        .app
        .check_projects(now, &mut rig.launched.services);
}

/// The agent of session `id` is running, as the host says it.
fn agent_alive(rig: &IsolatedRig, id: u64) -> bool {
    let handle = Handle::of(SessionId(id));
    matches!(
        common::serialized(|| rig.launched.services.host.liveness()).state_of(&handle),
        AgentState::Alive(_)
    )
}

/// The session rows of the screen, with their time column.
fn session_rows(rig: &mut IsolatedRig) -> Vec<String> {
    rig.screen(110, 12)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .filter(|row| row.contains("Claude Code") && row.contains("session-"))
        .collect()
}

/// The header row of the project, trimmed.
fn header(rig: &mut IsolatedRig) -> String {
    rig.screen(140, 12)[0].trim_end().to_string()
}

/// The seconds of a row's time column (`45s`); rows of these tests are younger than a minute.
fn seconds(row: &str) -> u64 {
    let time = row.rsplit("  ").next().unwrap();
    time.strip_suffix('s').unwrap().parse().unwrap()
}

/// Two running sessions in the project, and the input the agents have received so far (none).
fn rig_with_two_sessions() -> (IsolatedRig, PathBuf) {
    let rig = IsolatedRig::new();
    let received = rig.env.root().join("received.txt");
    rig.agents.fake_agent_record(&received);
    let mut rig = rig;
    rig.create_default();
    rig.create_default();
    assert!(agent_alive(&rig, 1) && agent_alive(&rig, 2));
    (rig, received)
}

/// Scenario A, steps 1 to 4: the directory is renamed, one pass marks the project, and nothing
/// else changes: both agents keep running, no input reaches them, nothing is written.
#[test]
fn renamed_project_is_marked_and_its_sessions_keep_running() {
    let (mut rig, received) = rig_with_two_sessions();
    let rows_before = session_rows(&mut rig);
    assert_eq!(rows_before.len(), 2, "{rows_before:?}");
    assert!(!header(&mut rig).contains("missing"));
    let state_before = read_state(&rig.env);
    let files_before = snapshot_dir(&rig.project);
    let git_before = git_log_calls(&rig.git_log).len();

    fs::rename(&rig.project, moved(&rig)).unwrap();
    pass(&mut rig);

    assert_eq!(
        rig.launched.app.missing,
        [ProjectId(1)].into_iter().collect()
    );
    assert!(
        header(&mut rig)
            .ends_with("api  missing  Starting 2  Working 0  Waiting 0  Idle 0  Exited 0"),
        "{}",
        header(&mut rig)
    );
    // The rows keep their status and the time in it.
    let rows_after = session_rows(&mut rig);
    let names = |rows: &[String]| rows.iter().map(|row| without_time(row)).collect::<Vec<_>>();
    assert_eq!(names(&rows_after), names(&rows_before));
    for (before, after) in rows_before.iter().zip(&rows_after) {
        assert!(seconds(after) >= seconds(before), "{before:?} {after:?}");
    }
    assert!(agent_alive(&rig, 1) && agent_alive(&rig, 2));
    // No input, no write, no git, no change to the files.
    assert_eq!(fs::read(&received).unwrap(), b"");
    assert_eq!(read_state(&rig.env), state_before);
    assert_eq!(git_log_calls(&rig.git_log).len(), git_before);
    assert_eq!(snapshot_dir(&moved(&rig)), files_before);

    // Put it back for the rig's residue check.
    fs::rename(moved(&rig), &rig.project).unwrap();
}

/// Scenario A, step 5: renamed back, the next pass clears the mark and New session opens the form.
#[test]
fn restored_directory_clears_the_mark_and_new_session_works() {
    let (mut rig, _received) = rig_with_two_sessions();
    fs::rename(&rig.project, moved(&rig)).unwrap();
    pass(&mut rig);
    assert!(header(&mut rig).contains("api  missing  Starting 2"));

    fs::rename(moved(&rig), &rig.project).unwrap();
    let state_before = read_state(&rig.env);
    // The next pass is due one interval later.
    let interval = rig.launched.services.timing.project_check;
    let now = rig.launched.services.timer.now() + interval;
    rig.launched
        .app
        .check_projects(now, &mut rig.launched.services);

    assert!(rig.launched.app.missing.is_empty());
    assert!(
        !header(&mut rig).contains("missing"),
        "{}",
        header(&mut rig)
    );
    // Still a repository, so no flag changed and nothing was written.
    assert_eq!(read_state(&rig.env), state_before);
    rig.press_char('n');
    assert!(
        matches!(rig.launched.app.mode, Mode::NewSession(_)),
        "{:?}",
        rig.launched.app.mode
    );
    // The tools notice of this machine stays; no refusal was raised.
    assert!(
        rig.launched
            .app
            .notices
            .iter()
            .all(|notice| notice.kind == NoticeKind::MissingTools),
        "{:?}",
        rig.launched.app.notices
    );
    rig.press_code(ratatui::crossterm::event::KeyCode::Esc);
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert!(Path::new(&rig.project).is_dir());
}

/// Scenario B: `n` on a project whose directory is gone is refused with the exact text. No form
/// opens, no agent is started, nothing is written, and the next key dismisses the notice.
#[test]
fn new_session_on_missing_project_is_refused_without_side_effects() {
    let mut rig = IsolatedRig::new();
    fs::rename(&rig.project, moved(&rig)).unwrap();
    pass(&mut rig);
    assert!(header(&mut rig).contains("api  missing"));
    let state_before = read_state(&rig.env);

    rig.press_char('n');

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    let refusals: Vec<_> = rig
        .launched
        .app
        .notices
        .iter()
        .filter(|notice| notice.kind == NoticeKind::Session)
        .collect();
    assert_eq!(refusals.len(), 1, "{:?}", rig.launched.app.notices);
    let path = rig.project.to_str().unwrap();
    assert_eq!(refusals[0].lines, [project_missing_line("api", path)]);
    assert!(refusals[0].lines[0].contains(path));
    // No host create request: the host has no pane at all.
    assert_eq!(
        common::serialized(|| rig.guard.pane_pids()),
        Vec::<i32>::new()
    );
    assert_eq!(read_state(&rig.env), state_before);

    rig.press_char('j');
    assert!(
        rig.launched
            .app
            .notices
            .iter()
            .all(|notice| notice.kind != NoticeKind::Session),
        "{:?}",
        rig.launched.app.notices
    );

    // Put it back for the rig's residue check.
    fs::rename(moved(&rig), &rig.project).unwrap();
}

/// Polls fast, so a test that ticks the app does not wait seconds for the first listing.
fn fast() -> SessionTiming {
    SessionTiming {
        poll: Duration::from_millis(20),
        ..SessionTiming::default()
    }
}

/// The names of the branches `oxherd/*` of the repository at `project`.
fn oxherd_branches(project: &Path) -> Vec<String> {
    git_output(
        project,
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

/// A rig with isolated session `session-1` whose agent was seen running and has ended since, so
/// Delete meets an Exited session with a workspace nothing removed automatically.
fn finished_isolated_session() -> IsolatedRig {
    let mut rig = IsolatedRig::build(&[], &[], fast());
    let stop = rig.env.root().join("stop");
    rig.write_agent(&format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done\nexit 0\n",
        stop.display()
    ));
    rig.create_default();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    fs::write(&stop, "").unwrap();
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
    rig
}

/// Scenario C: the project directory is renamed, `X` asks the question without counts, `k`
/// removes only the record. The worktree folder and the `oxherd/session-1` branch stay, and the
/// notice names them. Nothing is changed on disk and git is not asked anything more.
#[test]
fn delete_in_missing_project_leaves_worktree_and_branch() {
    let mut rig = finished_isolated_session();
    let workspace = rig.workspace_path("session-1");
    let branch = rig.branch("session-1");
    assert!(workspace.exists());
    assert_eq!(oxherd_branches(&rig.project), std::slice::from_ref(&branch));

    fs::rename(&rig.project, moved(&rig)).unwrap();
    pass(&mut rig);
    assert!(header(&mut rig).contains("api  missing"));
    let git_before = git_log_calls(&rig.git_log).len();
    let workspace_before = snapshot_dir(&workspace);
    let repository_before = snapshot_dir(&moved(&rig));

    rig.press_char('X');
    let rows: Vec<String> = rig
        .screen(400, 14)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect();
    let path = rig.project.display().to_string();
    let folder = workspace.display().to_string();
    let question = format!(
        "Could not check \"session-1\" for uncommitted changes or unmerged commits, because the project directory {path} is missing. Deleting removes the session from the list and leaves its workspace folder {folder} and branch {branch} in place."
    );
    assert!(rows.contains(&question), "{rows:#?}");
    assert_eq!(
        rows.last().unwrap(),
        "k Remove session, keep workspace  any other key Cancel"
    );
    // Asking is not a git call.
    assert_eq!(git_log_calls(&rig.git_log).len(), git_before);

    rig.press_char('k');
    rig.tick_until("the session to leave the list", |app| {
        app.sessions.get(SessionId(1)).is_none()
    });

    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    let notices: Vec<String> = rig
        .launched
        .app
        .notices
        .iter()
        .flat_map(|notice| notice.lines.clone())
        .collect();
    assert!(
        notices.contains(&format!(
            "Deleted session \"session-1\". Its workspace folder {folder} and branch {branch} were not cleaned up because the project directory {path} is missing; remove them yourself if you no longer need them."
        )),
        "{notices:#?}"
    );
    // The worktree folder, the repository and the branch are as they were, and git saw nothing.
    assert_eq!(snapshot_dir(&workspace), workspace_before);
    assert_eq!(snapshot_dir(&moved(&rig)), repository_before);
    assert_eq!(oxherd_branches(&moved(&rig)), std::slice::from_ref(&branch));
    assert_eq!(git_log_calls(&rig.git_log).len(), git_before);
    // The project stays in the list, still marked.
    assert_eq!(
        rig.launched.app.missing,
        [ProjectId(1)].into_iter().collect()
    );

    // Put it back for the rig's residue check.
    fs::rename(moved(&rig), &rig.project).unwrap();
}
