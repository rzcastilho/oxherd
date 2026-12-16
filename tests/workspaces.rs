#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Isolated workspaces through the main screen, in-process: `run_launch` with a real throwaway tmux
//! server (one `HostGuard` socket per test), a real git repository whose parent is a temp folder,
//! a recording `git` shim first on `PATH`, fake `claude` scripts, key events fed to the `App`, and
//! a real `FileSink` on a temp state directory. Every test ends by checking that git was only
//! ever asked for the operations of contracts/git-gateway.md.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::time::Duration;

use oxherd::session_host::{AgentState, Handle};
use oxherd::sessions::stop::SessionTiming;
use oxherd::sessions::{SessionId, SessionStatus};
use oxherd::ui::Mode;
use ratatui::crossterm::event::KeyCode;

use common::{
    GitOnPath, IsolatedRig, ProjectKind, ToolCase, assert_git_log_allowed, git_detached_commit,
    git_head, git_output, git_repo, repo_snapshot, snapshot_dir, wait_until, without_time,
};

/// Polls fast, so a test that ticks the app does not wait seconds for the first listing.
fn fast() -> SessionTiming {
    SessionTiming {
        poll: Duration::from_millis(20),
        ..SessionTiming::default()
    }
}

/// `path` as text, or an empty string while it is not there yet.
fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// Waits until the fake agent has written something into `out`; returns it, trimmed.
fn wait_for_text(out: &Path) -> String {
    wait_until("the agent's output file", || {
        !read_text(out).trim().is_empty()
    });
    read_text(out).trim().to_string()
}

/// The lines of the screen that hold `needle`.
fn rows_with(rig: &mut IsolatedRig, needle: &str) -> Vec<String> {
    rig.screen(110, 12)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .filter(|row| row.contains(needle))
        .collect()
}

/// [`rows_with`] for session rows, without their time column.
fn session_rows_with(rig: &mut IsolatedRig, needle: &str) -> Vec<String> {
    rows_with(rig, needle)
        .iter()
        .map(|row| without_time(row))
        .collect()
}

/// Every registered worktree path of the project, as git lists them.
fn worktree_paths(project: &Path) -> Vec<String> {
    git_output(project, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|line| line.strip_prefix("worktree ").map(str::to_string))
        .collect()
}

/// The names of the branches `oxherd/*`.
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

/// The project's files without git's own folder.
fn project_files(project: &Path) -> Vec<(String, Vec<u8>)> {
    snapshot_dir(project)
        .into_iter()
        .filter(|(path, _)| !path.starts_with(".git"))
        .map(|(path, entry)| {
            (
                path.display().to_string(),
                format!("{entry:?}").into_bytes(),
            )
        })
        .collect()
}

/// The handle's agent has ended, as the host says it.
fn agent_ended(rig: &IsolatedRig, id: u64) -> bool {
    let handle = Handle::of(SessionId(id));
    common::serialized(|| rig.launched.services.host.liveness()).state_of(&handle)
        == AgentState::Ended
}

fn isolated_session_runs_in_its_worktree(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    let head = git_head(&rig.project);
    let branch_before = git_output(&rig.project, &["branch", "--show-current"]);
    let files_before = project_files(&rig.project);

    rig.create_default();

    let workspace = rig.workspace_path("session-1");
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(wait_for_text(&out), workspace.display().to_string());
    // The branch starts at the commit that was checked out, and the worktree holds it.
    assert_eq!(
        git_output(&rig.project, &["rev-parse", "oxherd/session-1"]).trim(),
        head
    );
    assert_eq!(git_head(&workspace), head);
    assert_eq!(
        git_output(&workspace, &["branch", "--show-current"]).trim(),
        "oxherd/session-1"
    );
    assert!(worktree_paths(&rig.project).contains(&workspace.display().to_string()));
    // The row shows the branch in place of `project dir`.
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ◌ Starting  session-1  {}  oxherd/session-1",
            tool.display
        )]
    );
    // Saved state holds the workspace.
    let state = rig.state();
    let session = &state["sessions"][0];
    assert_eq!(state["version"], 10);
    assert_eq!(session["isolated"], true);
    assert_eq!(
        session["workspace"]["path"],
        workspace.display().to_string()
    );
    assert_eq!(session["workspace"]["branch"], "oxherd/session-1");
    assert_eq!(session["workspace"]["base"], head);
    assert_eq!(session["workspace"]["removed"], false);
    // The project itself is as it was.
    assert_eq!(git_head(&rig.project), head);
    assert_eq!(
        git_output(&rig.project, &["branch", "--show-current"]),
        branch_before
    );
    assert_eq!(project_files(&rig.project), files_before);
    assert_git_log_allowed(&rig.git_log);
}

fn uncommitted_changes_stay_in_the_project_dir(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    fs::write(rig.project.join("file.txt"), "edited\n").unwrap();
    fs::write(rig.project.join("new.txt"), "untracked\n").unwrap();
    let status = git_output(&rig.project, &["status", "--porcelain"]);

    rig.open_form();
    let note = format!(
        "Uncommitted changes in {} are not carried into the workspace.",
        rig.project.display()
    );
    assert_eq!(rows_with(&mut rig, "Uncommitted"), [note.as_str()]);
    rig.confirm();

    wait_for_text(&out);
    let workspace = rig.workspace_path("session-1");
    assert_eq!(
        fs::read_to_string(workspace.join("file.txt")).unwrap(),
        "commit 1\n"
    );
    assert!(!workspace.join("new.txt").exists());
    assert_eq!(
        fs::read_to_string(rig.project.join("file.txt")).unwrap(),
        "edited\n"
    );
    assert!(rig.project.join("new.txt").exists());
    assert_eq!(git_output(&rig.project, &["status", "--porcelain"]), status);
    assert_git_log_allowed(&rig.git_log);
}

fn detached_head_is_the_base(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    let detached = git_detached_commit(&rig.project);

    rig.create_default();

    wait_for_text(&out);
    let workspace = rig.workspace_path("session-1");
    assert_eq!(
        git_output(&rig.project, &["rev-parse", "oxherd/session-1"]).trim(),
        detached
    );
    assert_eq!(git_head(&workspace), detached);
    assert_eq!(rig.state()["sessions"][0]["workspace"]["base"], detached);
    assert_git_log_allowed(&rig.git_log);
}

fn two_isolated_agents_never_see_each_others_files(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().to_path_buf();
    rig.write_agent(&format!(
        "n=$(basename \"$PWD\")\ntouch \"marker-$n\"\necho \"$PWD\" > '{}'/\"$n.pwd\"\nwhile :; do sleep 1; done\n",
        out.display()
    ));

    rig.create_default();
    rig.create_default();

    let first = wait_for_text(&out.join("session-1.pwd"));
    let second = wait_for_text(&out.join("session-2.pwd"));
    assert_ne!(first, second);
    let (one, two) = (
        rig.workspace_path("session-1"),
        rig.workspace_path("session-2"),
    );
    assert!(wait_until_file(&one.join("marker-session-1")));
    assert!(wait_until_file(&two.join("marker-session-2")));
    assert!(!one.join("marker-session-2").exists());
    assert!(!two.join("marker-session-1").exists());
    assert!(!rig.project.join("marker-session-1").exists());
    assert!(!rig.project.join("marker-session-2").exists());
    assert_eq!(
        oxherd_branches(&rig.project),
        ["oxherd/session-1", "oxherd/session-2"]
    );
    assert_git_log_allowed(&rig.git_log);
}

/// Waits for `path` to exist; `true` once it does (the wait panics when it never does).
fn wait_until_file(path: &Path) -> bool {
    wait_until("a file the agent made", || path.exists());
    true
}

fn agent_that_exits_at_once_leaves_no_workspace(tool: ToolCase) {
    let mut rig = IsolatedRig::build_for(tool, &[], &[], fast());
    rig.agents.fake_agent_exit();

    rig.create_default();
    // The agent is gone before the first listing that could show it alive.
    wait_until("the agent to end", || agent_ended(&rig, 1));
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });

    let workspace = rig.workspace_path("session-1");
    assert!(!workspace.exists());
    assert!(oxherd_branches(&rig.project).is_empty());
    assert_eq!(
        worktree_paths(&rig.project),
        [rig.project.display().to_string()]
    );
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ○ Exited  session-1  {}  workspace removed",
            tool.display
        )]
    );
    let workspace_state = &rig.state()["sessions"][0];
    assert_eq!(workspace_state["status"], "exited");
    assert_eq!(workspace_state["workspace"]["removed"], true);
    assert!(rig.launched.app.notices.iter().all(|notice| {
        !notice
            .lines
            .iter()
            .any(|line| line.contains("could not be removed"))
    }));
    assert_git_log_allowed(&rig.git_log);
}

fn agent_that_writes_and_exits_keeps_its_workspace(tool: ToolCase) {
    let mut rig = IsolatedRig::build_for(tool, &[], &[], fast());
    rig.write_agent("echo changed > new.txt\nexit 0\n");

    rig.create_default();
    wait_until("the agent to end", || agent_ended(&rig, 1));
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });

    let workspace = rig.workspace_path("session-1");
    assert_eq!(
        fs::read_to_string(workspace.join("new.txt")).unwrap(),
        "changed\n"
    );
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ○ Exited  session-1  {}  oxherd/session-1",
            tool.display
        )]
    );
    assert_eq!(rig.state()["sessions"][0]["workspace"]["removed"], false);
    assert_git_log_allowed(&rig.git_log);
}

fn git_dir_in_environment_cannot_redirect(tool: ToolCase) {
    // A second repository that every scrubbed variable points at.
    let other_parent = tempfile::tempdir().unwrap();
    let other = common::canonical(&git_repo(&other_parent, "other", 1));
    let git_dir = other.join(".git");
    let env: Vec<(OsString, OsString)> = [
        ("GIT_DIR", git_dir.clone()),
        ("GIT_WORK_TREE", other.clone()),
        ("GIT_INDEX_FILE", git_dir.join("index")),
        ("GIT_OBJECT_DIRECTORY", git_dir.join("objects")),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", git_dir.join("objects")),
        ("GIT_COMMON_DIR", git_dir.clone()),
        ("GIT_CEILING_DIRECTORIES", other_parent.path().to_path_buf()),
    ]
    .into_iter()
    .map(|(name, value)| (OsString::from(name), value.into_os_string()))
    .collect();
    let before = snapshot_dir(&other);
    let mut rig = IsolatedRig::build_for(tool, &[], &env, SessionTiming::default());
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);

    rig.create_default();

    // The workspace is the project's, and the other repository did not change by a byte.
    assert_eq!(
        wait_for_text(&out),
        common::canonical(&rig.workspace_path("session-1"))
            .display()
            .to_string()
    );
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert!(oxherd_branches(&other).is_empty());
    assert_eq!(snapshot_dir(&other), before);
    assert_git_log_allowed(&rig.git_log);
}

// ---- US2: Delete without losing work ----

/// The files of the "6 changed files" fixture; the ignored one is never counted.
const SIX_FILES: &[(&str, &str)] = &[
    ("a.txt", "a\n"),
    ("b.txt", "b\n"),
    ("c.txt", "c\n"),
    ("d.txt", "d\n"),
    (".gitignore", "ignored.log\n"),
];

/// A rig with isolated session `session-1` whose agent was seen running, has ended since, and
/// left the workspace as `prepare(project, workspace)` made it. Delete then meets an Exited
/// session, so nothing removes its workspace automatically.
fn finished_session(
    tool: ToolCase,
    extra_files: &[(&str, &str)],
    prepare: impl FnOnce(&Path, &Path),
) -> IsolatedRig {
    let mut rig = IsolatedRig::build_for(tool, extra_files, &[], fast());
    let stop = rig.env.root().join("stop");
    rig.write_agent(&format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done\nexit 0\n",
        stop.display()
    ));
    rig.create_default();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    prepare(&rig.project, &rig.workspace_path("session-1"));
    fs::write(&stop, "").unwrap();
    rig.tick_until("the session to be Exited", |app| {
        app.sessions
            .get(SessionId(1))
            .is_some_and(|session| session.status == SessionStatus::Exited)
    });
    rig
}

/// The whole screen, trailing blanks cut, wide enough that no question wraps.
fn screen_rows(rig: &mut IsolatedRig) -> Vec<String> {
    rig.screen(200, 14)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect()
}

/// `X` on the selected session, then the screen.
fn ask_to_delete(rig: &mut IsolatedRig) -> Vec<String> {
    rig.press_char('X');
    screen_rows(rig)
}

/// Waits until session 1 has left the list.
fn wait_for_deletion(rig: &mut IsolatedRig) {
    rig.tick_until("the session to leave the list", |app| {
        app.sessions.get(SessionId(1)).is_none()
    });
}

const SUMMARY_DIRTY: &str =
    "k Keep workspace and branch  d Delete everything  any other key Cancel";
const SUMMARY_CLEAN: &str = "y Delete  any other key Cancel";

/// Changes in the workspace that make exactly the six changed files of the spec fixture.
fn make_six_changes(_project: &Path, workspace: &Path) {
    let append = |name: &str, text: &str| {
        let path = workspace.join(name);
        let mut content = fs::read_to_string(&path).unwrap();
        content.push_str(text);
        fs::write(path, content).unwrap();
    };
    append("a.txt", "edited\n");
    append("b.txt", "staged\n");
    git_output(workspace, &["add", "b.txt"]);
    append("b.txt", "and edited again\n");
    fs::remove_file(workspace.join("c.txt")).unwrap();
    git_output(workspace, &["mv", "d.txt", "d2.txt"]);
    fs::create_dir(workspace.join("newdir")).unwrap();
    fs::write(workspace.join("newdir/one.txt"), "1\n").unwrap();
    fs::write(workspace.join("newdir/two.txt"), "2\n").unwrap();
    fs::write(workspace.join("ignored.log"), "noise\n").unwrap();
}

/// One commit in the workspace that no other branch holds.
fn commit_in_workspace(workspace: &Path) {
    fs::write(workspace.join("work.txt"), "work\n").unwrap();
    git_output(workspace, &["add", "work.txt"]);
    git_output(workspace, &["commit", "-q", "-m", "work"]);
}

/// Whether the log holds a call that removes a worktree or deletes a branch.
fn removal_logged(rig: &IsolatedRig) -> bool {
    common::git_log_calls(&rig.git_log).iter().any(|call| {
        call.windows(2)
            .any(|pair| pair[0] == "worktree" && pair[1] == "remove")
            || call.iter().any(|arg| arg == "-D")
    })
}

fn clean_delete_removes_worktree_and_branch(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |_, _| {});
    let workspace = rig.workspace_path("session-1");
    assert!(workspace.exists());

    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.contains(
            &"Delete \"session-1\"? Its workspace and branch oxherd/session-1 will be removed."
                .to_string()
        )
    );
    assert_eq!(rows.last().unwrap(), SUMMARY_CLEAN);
    rig.press_char('y');
    wait_for_deletion(&mut rig);

    // SC-008: no file and no branch is left behind.
    assert!(!workspace.exists());
    assert!(oxherd_branches(&rig.project).is_empty());
    assert_eq!(
        worktree_paths(&rig.project),
        [rig.project.display().to_string()]
    );
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert_git_log_allowed(&rig.git_log);
}

fn delete_dialog_counts_changed(tool: ToolCase) {
    let mut rig = finished_session(tool, SIX_FILES, make_six_changes);
    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.contains(&"\"session-1\" has 6 changed files that exist nowhere else.".to_string()),
        "{rows:#?}"
    );
    assert_eq!(rows.last().unwrap(), SUMMARY_DIRTY);
    assert_git_log_allowed(&rig.git_log);
}

fn delete_dialog_counts_unmerged(tool: ToolCase) {
    let counted = "\"session-1\" has 1 unmerged commit that exist nowhere else.";
    let clean = "Delete \"session-1\"? Its workspace and branch oxherd/session-1 will be removed.";
    // (what else holds the commit, whether it is counted)
    type Protect = fn(&Path, &Path);
    let cases: [(&str, Protect, bool); 6] = [
        ("only the branch", |_, _| {}, true),
        (
            "a tag",
            |_, workspace| common::git_tag(workspace, "keep-it"),
            true,
        ),
        (
            "a remote-tracking branch",
            |_, workspace| common::git_remote_ref(workspace, "feature"),
            false,
        ),
        (
            "another oxherd branch",
            |_, workspace| {
                git_output(workspace, &["branch", "oxherd/other"]);
            },
            false,
        ),
        (
            "the project's branch",
            |project, workspace| {
                let tip = git_head(workspace);
                git_output(project, &["merge", "-q", "--ff-only", &tip]);
            },
            false,
        ),
        (
            "nothing but a detached HEAD",
            |_, workspace| {
                // The branch goes back to the base; the commit is only the worktree's HEAD.
                let tip = git_head(workspace);
                git_output(workspace, &["checkout", "-q", "--detach", &tip]);
                git_output(workspace, &["branch", "-f", "oxherd/session-1", "HEAD~1"]);
            },
            true,
        ),
    ];
    for (held_by, protect, is_counted) in cases {
        let mut rig = finished_session(tool, &[], |project, workspace| {
            commit_in_workspace(workspace);
            protect(project, workspace);
        });
        let rows = ask_to_delete(&mut rig);
        if is_counted {
            assert!(rows.contains(&counted.to_string()), "{held_by}: {rows:#?}");
            assert_eq!(rows.last().unwrap(), SUMMARY_DIRTY, "{held_by}");
        } else {
            assert!(rows.contains(&clean.to_string()), "{held_by}: {rows:#?}");
            assert_eq!(rows.last().unwrap(), SUMMARY_CLEAN, "{held_by}");
        }
        assert_git_log_allowed(&rig.git_log);
    }
}

fn delete_dialog_counts_both(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |_, workspace| {
        commit_in_workspace(workspace);
        fs::write(workspace.join("file.txt"), "edited\n").unwrap();
    });
    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.contains(
            &"\"session-1\" has 1 changed file and 1 unmerged commit that exist nowhere else."
                .to_string()
        ),
        "{rows:#?}"
    );
    assert_git_log_allowed(&rig.git_log);
}

fn keep_releases_workspace_untouched(tool: ToolCase) {
    let mut rig = finished_session(tool, SIX_FILES, make_six_changes);
    let workspace = rig.workspace_path("session-1");
    let files_before = snapshot_dir(&workspace);
    let branch_before = git_output(&rig.project, &["rev-parse", "oxherd/session-1"]);

    ask_to_delete(&mut rig);
    rig.press_char('k');
    wait_for_deletion(&mut rig);

    // SC-008: the session is gone and the workspace is exactly as it was.
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert_eq!(snapshot_dir(&workspace), files_before);
    assert_eq!(
        git_output(&rig.project, &["rev-parse", "oxherd/session-1"]),
        branch_before
    );
    assert!(worktree_paths(&rig.project).contains(&workspace.display().to_string()));
    assert!(!removal_logged(&rig));
    // Keep says nothing about the workspace (the missing-tool notice of the host is not ours).
    assert!(rig.launched.app.notices.iter().all(|notice| {
        notice
            .lines
            .iter()
            .all(|line| !line.contains("workspace") && !line.contains("Deleted"))
    }));
    assert_git_log_allowed(&rig.git_log);
}

fn delete_everything_removes_dirty_workspace(tool: ToolCase) {
    let mut rig = finished_session(tool, SIX_FILES, |project, workspace| {
        // The commit first: it would take the staged changes with it.
        commit_in_workspace(workspace);
        make_six_changes(project, workspace);
    });
    let workspace = rig.workspace_path("session-1");
    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.contains(
            &"\"session-1\" has 6 changed files and 1 unmerged commit that exist nowhere else."
                .to_string()
        ),
        "{rows:#?}"
    );
    rig.press_char('d');
    wait_for_deletion(&mut rig);

    assert!(!workspace.exists());
    assert!(oxherd_branches(&rig.project).is_empty());
    assert_eq!(
        worktree_paths(&rig.project),
        [rig.project.display().to_string()]
    );
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert_git_log_allowed(&rig.git_log);
}

fn delete_running_agent_ends_then_rechecks(tool: ToolCase) {
    let mut rig = IsolatedRig::build_for(tool, &[], &[], fast());
    // The agent writes a file while it is being stopped.
    rig.write_agent("trap 'echo late > late.txt; exit 0' HUP\nwhile :; do sleep 0.05; done\n");
    rig.create_default();
    rig.tick_until("the agent to be seen running", |app| {
        app.unobserved.is_empty()
    });
    let workspace = rig.workspace_path("session-1");

    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.contains(
            &"Delete \"session-1\"? Its agent is still running and will be ended first. Its workspace and branch oxherd/session-1 will be removed."
                .to_string()
        ),
        "{rows:#?}"
    );
    rig.press_char('y');
    rig.tick_until("the decision to be asked again", |app| {
        matches!(app.mode, Mode::ConfirmDelete(_)) && app.stopping.is_empty()
    });

    // Nothing was removed; the dialog reports what the agent wrote on its way out.
    assert_eq!(
        fs::read_to_string(workspace.join("late.txt")).unwrap(),
        "late\n"
    );
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert!(rig.launched.app.sessions.get(SessionId(1)).is_some());
    let rows = screen_rows(&mut rig);
    assert!(
        rows.contains(&"\"session-1\" has 1 changed file that exist nowhere else.".to_string()),
        "{rows:#?}"
    );
    assert_eq!(rows.last().unwrap(), SUMMARY_DIRTY);
    assert!(!removal_logged(&rig));
    assert_git_log_allowed(&rig.git_log);
}

fn default_keys_delete_nothing(tool: ToolCase) {
    let mut rig = finished_session(tool, SIX_FILES, make_six_changes);
    let workspace = rig.workspace_path("session-1");
    let files_before = snapshot_dir(&workspace);
    let state_before = rig.state();
    for answer in [
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Char('x'),
        KeyCode::Char('Y'),
        KeyCode::Char('D'),
        KeyCode::Char('y'),
    ] {
        ask_to_delete(&mut rig);
        rig.press_code(answer);
        assert_eq!(rig.launched.app.mode, Mode::Browse, "{answer:?}");
    }

    // SC-005: no key but `k` and `d` did anything.
    assert_eq!(snapshot_dir(&workspace), files_before);
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert_eq!(rig.state(), state_before);
    assert!(rig.launched.app.sessions.get(SessionId(1)).is_some());
    assert!(!removal_logged(&rig));
    assert_git_log_allowed(&rig.git_log);
}

// ---- choosing isolation, with clear limits (US3) ----

/// The rows of the open form that hold the switch and the reason under it.
fn switch_rows(rig: &mut IsolatedRig) -> Vec<String> {
    let rows: Vec<String> = rig
        .screen(110, 12)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect();
    let at = rows
        .iter()
        .position(|row| {
            row.ends_with("Isolated workspace: off") || row.ends_with("Isolated workspace: on")
        })
        .expect("the switch row is on the screen");
    rows[at..=at + 1].to_vec()
}

/// Opens the form of `kind` and asserts the disabled switch with `reason`; then confirms and
/// asserts the session runs in the project directory.
fn assert_switch_disabled(tool: ToolCase, kind: ProjectKind, git: GitOnPath, reason: &str) {
    let mut rig = IsolatedRig::with_project_for(tool, kind, git);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    let project_before = project_files(&rig.project);

    rig.open_form();
    assert_eq!(
        switch_rows(&mut rig),
        ["  Isolated workspace: off", reason],
        "{kind:?}"
    );
    // The switch cannot be reached: Tab cycles Tool and Name only.
    rig.press_code(KeyCode::Tab);
    rig.press_code(KeyCode::Tab);
    assert_eq!(switch_rows(&mut rig)[0], "  Isolated workspace: off");
    rig.confirm();

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(wait_for_text(&out), rig.project.display().to_string());
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ◌ Starting  session-1  {}  project dir",
            tool.display
        )]
    );
    assert_eq!(project_files(&rig.project), project_before);
    assert!(!rig.parent.path().join("api-oxherd").exists());
    assert_eq!(rig.state()["sessions"][0]["isolated"], false);
    assert_eq!(
        rig.state()["sessions"][0]["workspace"],
        serde_json::Value::Null
    );
    assert_git_log_allowed(&rig.git_log);
}

fn switch_disabled_plain_dir(tool: ToolCase) {
    let mut rig = IsolatedRig::with_project_for(tool, ProjectKind::PlainDir, GitOnPath::Yes);
    rig.open_form();
    let reason = format!(
        "Isolation unavailable: {} is not the top folder of a git repository.",
        rig.project.display()
    );
    assert_eq!(
        switch_rows(&mut rig),
        ["  Isolated workspace: off", reason.as_str()]
    );
    assert!(!rig.parent.path().join("api-oxherd").exists());
    assert_git_log_allowed(&rig.git_log);
}

fn switch_disabled_no_commits(tool: ToolCase) {
    assert_switch_disabled(
        tool,
        ProjectKind::NoCommits,
        GitOnPath::Yes,
        "Isolation unavailable: the repository has no commits yet.",
    );
}

fn switch_disabled_subdirectory(tool: ToolCase) {
    let mut rig = IsolatedRig::with_project_for(tool, ProjectKind::Subdirectory, GitOnPath::Yes);
    rig.open_form();
    let reason = format!(
        "Isolation unavailable: {} is not the top folder of a git repository.",
        rig.project.display()
    );
    assert_eq!(
        switch_rows(&mut rig),
        ["  Isolated workspace: off", reason.as_str()]
    );
    assert!(!rig.parent.path().join("api-oxherd").exists());
    assert_git_log_allowed(&rig.git_log);
}

fn switch_disabled_no_git(tool: ToolCase) {
    assert_switch_disabled(
        tool,
        ProjectKind::Repository,
        GitOnPath::No,
        "Isolation unavailable: git was not found on the search path.",
    );
}

fn switch_off_runs_in_project_dir_without_branch(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    let head = git_head(&rig.project);
    let branch_before = git_output(&rig.project, &["branch", "--show-current"]);
    let files_before = project_files(&rig.project);
    let worktrees_before = worktree_paths(&rig.project);

    rig.open_form();
    assert_eq!(switch_rows(&mut rig)[0], "  Isolated workspace: on");
    // Name, then the switch: Space turns it off.
    rig.press_code(KeyCode::Tab);
    rig.press_char(' ');
    assert_eq!(switch_rows(&mut rig)[0], "> Isolated workspace: off");
    rig.confirm();

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(wait_for_text(&out), rig.project.display().to_string());
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ◌ Starting  session-1  {}  project dir",
            tool.display
        )]
    );
    assert!(oxherd_branches(&rig.project).is_empty());
    assert_eq!(worktree_paths(&rig.project), worktrees_before);
    assert!(!rig.parent.path().join("api-oxherd").exists());
    assert_eq!(git_head(&rig.project), head);
    assert_eq!(
        git_output(&rig.project, &["branch", "--show-current"]),
        branch_before
    );
    assert_eq!(project_files(&rig.project), files_before);
    let state = rig.state();
    assert_eq!(state["sessions"][0]["isolated"], false);
    assert_git_log_allowed(&rig.git_log);
}

fn no_git_still_creates_project_dir_sessions(tool: ToolCase) {
    let mut rig = IsolatedRig::with_project_for(tool, ProjectKind::Repository, GitOnPath::No);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);

    rig.create_default();
    assert_eq!(wait_for_text(&out), rig.project.display().to_string());
    // A second session is made the same way and the first one's agent keeps running.
    rig.create_default();

    assert_eq!(rig.launched.app.sessions.sessions.len(), 2);
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert!(oxherd_branches(&rig.project).is_empty());
    assert!(!rig.parent.path().join("api-oxherd").exists());
    assert!(
        rig.launched
            .app
            .sessions
            .sessions
            .iter()
            .all(|session| !session.isolated && session.workspace.is_none())
    );
    assert_git_log_allowed(&rig.git_log);
}

// ---- creation that fails (US4) ----

const SUMMARY_FAILED: &str = "n Different name  p Run in project directory  any other key Cancel";

/// The first rows of the creation-failure dialog down to its key summary, trailing blanks cut,
/// wide enough that nothing wraps; panics when the dialog is not open.
fn failure_rows(rig: &mut IsolatedRig) -> Vec<String> {
    assert!(
        matches!(rig.launched.app.mode, Mode::CreateFailed(_)),
        "not the creation-failure dialog: {:?}",
        rig.launched.app.mode
    );
    let rows: Vec<String> = rig
        .screen(400, 14)
        .into_iter()
        .map(|row| row.trim_end().to_string())
        .collect();
    let at = rows
        .iter()
        .position(|row| row.starts_with("Could not create an isolated workspace"))
        .expect("the dialog text is on the screen");
    rows[at..]
        .iter()
        .filter(|row| !row.is_empty())
        .cloned()
        .collect()
}

/// M-W-CREATE-FAILED for `name` and `what`.
fn failed_summary(name: &str, what: &str) -> String {
    format!(
        "Could not create an isolated workspace for \"{name}\": {what}. Nothing was created and the repository is unchanged."
    )
}

/// Replaces the proposed name `session-1` in the open form.
fn type_name(rig: &mut IsolatedRig, name: &str) {
    for _ in 0.."session-1".len() {
        rig.press_code(KeyCode::Backspace);
    }
    for c in name.chars() {
        rig.press_char(c);
    }
}

/// Whether the log holds a call that creates a branch or a worktree.
fn creation_logged(rig: &IsolatedRig) -> bool {
    common::git_log_calls(&rig.git_log).iter().any(|call| {
        call.iter().any(|arg| arg == "--no-track")
            || call
                .windows(2)
                .any(|pair| pair[0] == "worktree" && pair[1] == "add")
    })
}

/// Confirms the form and asserts the dialog shows `what` (and `os` lines) with nothing written:
/// the repository and the folder tree equal `before`, no session, no state entry.
fn assert_creation_refused(
    rig: &mut IsolatedRig,
    name: &str,
    what: &str,
    os: &[&str],
    before: &common::RepoSnapshot,
) {
    rig.confirm();
    let mut expected = vec![failed_summary(name, what)];
    expected.extend(os.iter().map(|line| line.to_string()));
    expected.push(SUMMARY_FAILED.to_string());
    assert_eq!(failure_rows(rig), expected);
    assert_eq!(&repo_snapshot(&rig.project), before);
    assert!(rig.launched.app.sessions.sessions.is_empty());
    assert_eq!(rig.state()["sessions"], serde_json::json!([]));
    assert_git_log_allowed(&rig.git_log);
}

fn collision_branch(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    git_output(&rig.project, &["branch", "oxherd/session-1"]);
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        "branch oxherd/session-1 already exists",
        &[],
        &before,
    );
    assert!(!rig.parent.path().join("api-oxherd").exists());
}

fn collision_folder(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let target = rig.workspace_path("session-1");
    fs::create_dir_all(&target).unwrap();
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        &format!("folder {} already exists", target.display()),
        &[],
        &before,
    );
    assert!(target.is_dir(), "the folder that was there stays");
    assert!(oxherd_branches(&rig.project).is_empty());
}

fn collision_case_only(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    git_output(&rig.project, &["branch", "oxherd/Fix-Login"]);
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    type_name(&mut rig, "fix-login");
    assert_creation_refused(
        &mut rig,
        "fix-login",
        "branch oxherd/Fix-Login already exists",
        &[],
        &before,
    );
}

fn collision_oxherd_branch(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    git_output(&rig.project, &["branch", "Oxherd"]);
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        "branch Oxherd already exists",
        &[],
        &before,
    );
}

fn collision_registered_worktree(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let target = rig.workspace_path("session-1");
    // A worktree of another branch registered at the target whose folder was then removed by
    // hand: git still lists it.
    git_output(
        &rig.project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "elsewhere",
            target.to_str().unwrap(),
        ],
    );
    fs::remove_dir_all(&target).unwrap();
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        &format!(
            "git already has a worktree registered at {}",
            target.display()
        ),
        &[],
        &before,
    );
    assert!(!oxherd_branches(&rig.project).contains(&"oxherd/session-1".to_string()));
}

fn collision_root_is_file(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let root = rig.parent.path().join("api-oxherd");
    fs::write(&root, "not a folder\n").unwrap();
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        &format!("folder {} already exists", root.display()),
        &[],
        &before,
    );
    assert!(root.is_file());
}

fn collision_root_case_only(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let sibling = rig.parent.path().join("API-oxherd");
    fs::create_dir(&sibling).unwrap();
    if rig.parent.path().join("api-oxherd").exists() {
        println!(
            "skipped: the temporary volume is case-insensitive, so API-oxherd is the shared folder and is reused"
        );
        return;
    }
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        &format!("folder {} already exists", sibling.display()),
        &[],
        &before,
    );
    assert!(!rig.parent.path().join("api-oxherd").exists());
}

/// A rig whose git fails for `subcommand` with the shim's disk-full text.
fn rig_failing_git(tool: ToolCase, subcommand: &str) -> IsolatedRig {
    IsolatedRig::build_for(
        tool,
        &[],
        &[(
            OsString::from("OXHERD_TEST_GIT_FAIL"),
            OsString::from(subcommand),
        )],
        SessionTiming::default(),
    )
}

const DISK_FULL: &str = "fatal: could not write: No space left on device";

fn disk_full_at_branch_leaves_repository_unchanged(tool: ToolCase) {
    let mut rig = rig_failing_git(tool, "branch");
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    assert_creation_refused(
        &mut rig,
        "session-1",
        "the branch oxherd/session-1 could not be created",
        &[DISK_FULL],
        &before,
    );
    assert!(!rig.parent.path().join("api-oxherd").exists());
}

fn disk_full_at_worktree_leaves_repository_unchanged(tool: ToolCase) {
    let mut rig = rig_failing_git(tool, "worktree add");
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    let target = rig.workspace_path("session-1");
    assert_creation_refused(
        &mut rig,
        "session-1",
        &format!("the worktree {} could not be created", target.display()),
        &[DISK_FULL],
        &before,
    );
    assert!(oxherd_branches(&rig.project).is_empty());
    assert!(!rig.parent.path().join("api-oxherd").exists());
}

fn read_only_parent_leaves_repository_unchanged(tool: ToolCase) {
    use std::os::unix::fs::PermissionsExt;

    // Folder permissions do not stop root.
    let uid = fs::metadata("/proc/self").map(|meta| std::os::unix::fs::MetadataExt::uid(&meta));
    if uid.is_ok_and(|uid| uid == 0) {
        println!("skipped: running as root, which ignores folder permissions");
        return;
    }
    let mut rig = IsolatedRig::new_for(tool);
    let parent = rig.parent.path().to_path_buf();
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
    rig.confirm();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();

    let root = parent.join("api-oxherd");
    let rows = failure_rows(&mut rig);
    assert_eq!(
        rows[0],
        failed_summary(
            "session-1",
            &format!("the folder {} could not be created", root.display())
        )
    );
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows[1].contains("Permission denied"), "{}", rows[1]);
    assert_eq!(rows[2], SUMMARY_FAILED);
    assert_eq!(repo_snapshot(&rig.project), before);
    assert!(rig.launched.app.sessions.sessions.is_empty());
    assert_git_log_allowed(&rig.git_log);
}

fn run_in_project_dir_after_collision(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    git_output(&rig.project, &["branch", "oxherd/session-1"]);
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    rig.confirm();
    assert!(matches!(rig.launched.app.mode, Mode::CreateFailed(_)));

    rig.press_char('p');

    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(wait_for_text(&out), rig.project.display().to_string());
    assert_eq!(
        session_rows_with(&mut rig, "session-1"),
        [format!(
            ">     ◌ Starting  session-1  {}  project dir",
            tool.display
        )]
    );
    let state = rig.state();
    assert_eq!(state["sessions"][0]["name"], "session-1");
    assert_eq!(state["sessions"][0]["isolated"], false);
    assert_eq!(state["sessions"][0]["workspace"], serde_json::Value::Null);
    assert_eq!(repo_snapshot(&rig.project), before);
    assert!(!creation_logged(&rig));
    assert_git_log_allowed(&rig.git_log);
}

fn different_name_after_collision_creates_nothing_until_confirmed(tool: ToolCase) {
    let mut rig = IsolatedRig::new_for(tool);
    let out = rig.env.root().join("pwd.txt");
    rig.agents.fake_agent_pwd(&out);
    git_output(&rig.project, &["branch", "oxherd/session-1"]);
    let before = repo_snapshot(&rig.project);
    rig.open_form();
    rig.confirm();
    assert!(matches!(rig.launched.app.mode, Mode::CreateFailed(_)));

    rig.open_form();

    // The form is back with the same name and the switch on, and nothing has been made.
    assert!(matches!(rig.launched.app.mode, Mode::NewSession(_)));
    assert_eq!(
        switch_rows(&mut rig)[0],
        "  Isolated workspace: on",
        "same switch state"
    );
    assert!(
        rows_with(&mut rig, "Name: session-1")
            .iter()
            .any(|row| row.starts_with("> ")),
        "the focus is on the name"
    );
    assert_eq!(repo_snapshot(&rig.project), before);
    assert!(!creation_logged(&rig));
    assert!(rig.launched.app.sessions.sessions.is_empty());
    assert_eq!(rig.state()["sessions"], serde_json::json!([]));

    // A name that is free now makes the workspace.
    rig.press_char('2');
    rig.confirm();
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert_eq!(
        wait_for_text(&out),
        rig.workspace_path("session-12").display().to_string()
    );
    assert!(oxherd_branches(&rig.project).contains(&"oxherd/session-12".to_string()));
    assert_git_log_allowed(&rig.git_log);
}

// ---- US5: Delete when parts of the workspace are already gone ----

/// The lines of every Delete notice the app holds (the missing-tool notice of the host is not
/// ours).
fn notice_lines(rig: &IsolatedRig) -> Vec<String> {
    rig.launched
        .app
        .notices
        .iter()
        .filter(|notice| {
            notice
                .lines
                .first()
                .is_some_and(|line| line.starts_with("Deleted"))
        })
        .flat_map(|notice| notice.lines.iter().cloned())
        .collect()
}

/// Removes the workspace folder the way a user would, by hand; git keeps its registration.
fn remove_folder_by_hand(_project: &Path, workspace: &Path) {
    fs::remove_dir_all(workspace).unwrap();
}

fn delete_after_folder_removed_cleans_registration_and_branch(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], remove_folder_by_hand);
    let workspace = rig.workspace_path("session-1");
    assert!(!workspace.exists());

    // Nothing is lost: the plain question.
    let rows = ask_to_delete(&mut rig);
    assert_eq!(rows.last().unwrap(), SUMMARY_CLEAN, "{rows:#?}");
    rig.press_char('y');
    wait_for_deletion(&mut rig);

    assert_eq!(
        notice_lines(&rig),
        [format!(
            "Deleted \"session-1\". Its workspace folder {} was already gone; removed the stale registration and the leftover branch oxherd/session-1.",
            workspace.display()
        )]
    );
    // SC-009: the list and the disk agree.
    assert!(oxherd_branches(&rig.project).is_empty());
    assert_eq!(
        worktree_paths(&rig.project),
        [rig.project.display().to_string()]
    );
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert_git_log_allowed(&rig.git_log);
}

fn folder_gone_with_unmerged_commits_asks_first(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |project, workspace| {
        commit_in_workspace(workspace);
        remove_folder_by_hand(project, workspace);
    });
    let tip = git_output(&rig.project, &["rev-parse", "oxherd/session-1"]);

    let rows = ask_to_delete(&mut rig);
    // Only the commits are counted: there is no folder to hold changed files.
    assert!(
        rows.contains(&"\"session-1\" has 1 unmerged commit that exist nowhere else.".to_string()),
        "{rows:#?}"
    );
    assert_eq!(rows.last().unwrap(), SUMMARY_DIRTY);

    // Any other key cancels with nothing changed.
    rig.press_char('x');
    assert_eq!(rig.launched.app.mode, Mode::Browse);
    assert!(rig.launched.app.sessions.get(SessionId(1)).is_some());
    assert_eq!(
        git_output(&rig.project, &["rev-parse", "oxherd/session-1"]),
        tip
    );
    assert!(!removal_logged(&rig));
    assert!(notice_lines(&rig).is_empty());
    assert_git_log_allowed(&rig.git_log);
}

fn branch_checked_out_elsewhere_is_reported(tool: ToolCase) {
    let elsewhere = std::cell::RefCell::new(None);
    let mut rig = finished_session(tool, &[], |project, workspace| {
        // The folder is gone and unregistered; a second worktree holds the branch.
        fs::remove_dir_all(workspace).unwrap();
        git_output(project, &["worktree", "prune"]);
        let second = workspace.with_file_name("second");
        git_output(
            project,
            &[
                "worktree",
                "add",
                "-q",
                &second.display().to_string(),
                "oxherd/session-1",
            ],
        );
        *elsewhere.borrow_mut() = Some(fs::canonicalize(second).unwrap());
    });
    let second = elsewhere.into_inner().unwrap();
    let workspace = rig.workspace_path("session-1");

    ask_to_delete(&mut rig);
    rig.press_char('y');
    wait_for_deletion(&mut rig);

    let lines = notice_lines(&rig);
    assert_eq!(
        lines[0],
        format!(
            "Deleted \"session-1\", but part of its workspace could not be removed. Still on disk: branch oxherd/session-1 (checked out at {}). Nothing else was changed. Remove them yourself when you no longer need them.",
            second.display()
        )
    );
    // The text of git's own refusal follows, verbatim.
    assert!(lines.len() > 1, "{lines:#?}");
    assert!(
        lines[1..]
            .iter()
            .any(|line| line.contains("oxherd/session-1"))
    );

    // SC-009: the list holds no session and the disk holds exactly what was reported.
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert!(second.exists());
    assert!(!workspace.exists());
    let listed = worktree_paths(&rig.project);
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(listed.contains(&second.display().to_string()));
    assert_git_log_allowed(&rig.git_log);
}

fn locked_worktree_is_reported(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |project, workspace| {
        git_output(
            project,
            &["worktree", "lock", &workspace.display().to_string()],
        );
    });
    let workspace = rig.workspace_path("session-1");

    ask_to_delete(&mut rig);
    rig.press_char('y');
    wait_for_deletion(&mut rig);

    let lines = notice_lines(&rig);
    assert_eq!(
        lines[0],
        format!(
            "Deleted \"session-1\", but part of its workspace could not be removed. Still on disk: folder {0}, branch oxherd/session-1 (checked out at {0}). Nothing else was changed. Remove them yourself when you no longer need them.",
            workspace.display()
        )
    );
    assert!(
        lines[1..].iter().any(|line| line.contains("locked")),
        "{lines:#?}"
    );

    // Nothing was forced: the folder, its registration, and the branch are all still there.
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert!(workspace.exists());
    assert_eq!(oxherd_branches(&rig.project), ["oxherd/session-1"]);
    assert!(worktree_paths(&rig.project).contains(&workspace.display().to_string()));
    assert_git_log_allowed(&rig.git_log);
}

fn project_dir_gone_offers_only_keep(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |project, _| {
        fs::remove_dir_all(project).unwrap();
    });
    let workspace = rig.workspace_path("session-1");
    let files_before = snapshot_dir(&workspace);

    let rows = ask_to_delete(&mut rig);
    assert!(
        rows.iter().any(|row| row.starts_with(&format!(
            "Could not verify the workspace of \"session-1\", so it will not be deleted. Its folder {} and branch oxherd/session-1 are left as they are.",
            workspace.display()
        ))),
        "{rows:#?}"
    );
    assert_eq!(
        rows.last().unwrap(),
        "k Remove session, keep workspace  any other key Cancel"
    );

    // Neither `y` nor `d` does anything.
    for key in ['y', 'd'] {
        rig.press_char(key);
        assert!(rig.launched.app.sessions.get(SessionId(1)).is_some());
        rig.press_char('X');
    }
    rig.press_char('k');
    wait_for_deletion(&mut rig);

    // No file or branch was touched.
    assert_eq!(snapshot_dir(&workspace), files_before);
    assert!(!removal_logged(&rig));
    assert!(rig.state()["sessions"].as_array().unwrap().is_empty());
    assert!(notice_lines(&rig).is_empty());
    assert_git_log_allowed(&rig.git_log);
}

/// SC-008 of 004: after a create and a delete, the temp parent holds only the project and the
/// (empty) workspaces folder, and the shim wrote only into its own `TempDir`. The `HostGuard`
/// cleanup runs when the rig drops at the end of the test.
fn create_and_delete_leave_no_residue_outside_the_temp_parent(tool: ToolCase) {
    let mut rig = finished_session(tool, &[], |_, _| {});
    let workspace = rig.workspace_path("session-1");
    rig.assert_no_residue();

    rig.press_char('X');
    rig.press_char('y');
    wait_for_deletion(&mut rig);

    assert!(!workspace.exists());
    rig.assert_no_residue();
    assert!(!common::git_log_calls(&rig.git_log).is_empty());
    assert!(rig.git_log.starts_with(rig.shim.path()));
    assert_git_log_allowed(&rig.git_log);
}

for_both_tools!(
    isolated_session_runs_in_its_worktree,
    uncommitted_changes_stay_in_the_project_dir,
    detached_head_is_the_base,
    two_isolated_agents_never_see_each_others_files,
    agent_that_exits_at_once_leaves_no_workspace,
    agent_that_writes_and_exits_keeps_its_workspace,
    git_dir_in_environment_cannot_redirect,
    clean_delete_removes_worktree_and_branch,
    delete_dialog_counts_changed,
    delete_dialog_counts_unmerged,
    delete_dialog_counts_both,
    keep_releases_workspace_untouched,
    delete_everything_removes_dirty_workspace,
    delete_running_agent_ends_then_rechecks,
    default_keys_delete_nothing,
    switch_disabled_plain_dir,
    switch_disabled_no_commits,
    switch_disabled_subdirectory,
    switch_disabled_no_git,
    switch_off_runs_in_project_dir_without_branch,
    no_git_still_creates_project_dir_sessions,
    collision_branch,
    collision_folder,
    collision_case_only,
    collision_oxherd_branch,
    collision_registered_worktree,
    collision_root_is_file,
    collision_root_case_only,
    disk_full_at_branch_leaves_repository_unchanged,
    disk_full_at_worktree_leaves_repository_unchanged,
    read_only_parent_leaves_repository_unchanged,
    run_in_project_dir_after_collision,
    different_name_after_collision_creates_nothing_until_confirmed,
    delete_after_folder_removed_cleans_registration_and_branch,
    folder_gone_with_unmerged_commits_asks_first,
    branch_checked_out_elsewhere_is_reported,
    locked_worktree_is_reported,
    project_dir_gone_offers_only_keep,
    create_and_delete_leave_no_residue_outside_the_temp_parent,
);
