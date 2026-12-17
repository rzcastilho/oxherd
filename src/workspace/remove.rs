//! Removal of a workspace: the worktree first, the branch second (research W-10).

use std::path::{Path, PathBuf};

use super::Workspace;
use super::collision::canonical_matches;
use super::fs::{EntryKind, WorkspaceFs};
use super::git::{Git, GitOp};

/// What a removal did and what it could not do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemovalReport {
    /// The workspace folder was not there when the removal started.
    pub folder_already_gone: bool,
    /// The branch was not there when the removal started.
    pub branch_already_gone: bool,
    /// The folder was gone but git still listed it; that registration, and no other, was removed.
    pub stale_registration_removed: bool,
    pub remaining: Vec<Remaining>,
}

/// Something a removal or a rollback could not remove, with git's or the OS's own text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remaining {
    Folder {
        path: PathBuf,
        detail: String,
    },
    Branch {
        name: String,
        /// The worktree that has the branch checked out, when git lists one.
        checked_out_at: Option<PathBuf>,
        detail: String,
    },
}

/// Removes the worktree of `workspace`, then its branch, both as saved. Nothing is retried and
/// `--force` is used only when `force` is set (FR-022).
pub fn remove(
    git: &Git,
    fs: &dyn WorkspaceFs,
    project: &Path,
    workspace: &Workspace,
    force: bool,
) -> RemovalReport {
    let mut report = RemovalReport::default();
    let branch = workspace.branch.as_str();
    let folder = &workspace.path;

    // The folder, or its stale registration.
    let present = !matches!(fs.entry_kind(folder), Ok(EntryKind::Absent));
    if present {
        if let Err(detail) = git.run_ok(&GitOp::RemoveWorktree {
            project,
            worktree: folder,
            force,
        }) {
            report.remaining.push(Remaining::Folder {
                path: folder.clone(),
                detail,
            });
        }
    } else {
        report.folder_already_gone = true;
        match git.worktrees(project) {
            Ok(records) => {
                let target = fs.canonical_location(folder);
                let stale = records.iter().find(|record| {
                    canonical_matches(&fs.canonical_location(&record.path), &target)
                });
                if let Some(record) = stale {
                    match git.run_ok(&GitOp::RemoveWorktree {
                        project,
                        worktree: &record.path,
                        force: false,
                    }) {
                        Ok(_) => report.stale_registration_removed = true,
                        Err(detail) => report.remaining.push(Remaining::Folder {
                            path: record.path.clone(),
                            detail,
                        }),
                    }
                }
            }
            Err(detail) => report.remaining.push(Remaining::Folder {
                path: folder.clone(),
                detail,
            }),
        }
    }

    // The branch.
    match git.branches(project) {
        Ok(branches) if branches.iter().any(|listed| listed.name == branch) => {
            if let Err(detail) = git.run_ok(&GitOp::DeleteBranch { project, branch }) {
                let checked_out_at = git.worktrees(project).ok().and_then(|records| {
                    let refname = format!("refs/heads/{branch}");
                    records
                        .into_iter()
                        .find(|record| record.branch.as_deref() == Some(refname.as_str()))
                        .map(|record| record.path)
                });
                report.remaining.push(Remaining::Branch {
                    name: branch.to_string(),
                    checked_out_at,
                    detail,
                });
            }
        }
        Ok(_) => report.branch_already_gone = true,
        Err(detail) => report.remaining.push(Remaining::Branch {
            name: branch.to_string(),
            checked_out_at: None,
            detail,
        }),
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::ObjectId;
    use crate::workspace::fake::{Answer, FakeGitDir, FaultyFs, ScriptedGitRunner};
    use crate::workspace::fs::StdWorkspaceFs;
    use std::ffi::OsString;

    const OID: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";

    struct Setup {
        _git_dir: FakeGitDir,
        tmp: tempfile::TempDir,
        project: PathBuf,
        workspace: Workspace,
    }

    /// A project with a workspace folder that exists on disk when `folder_exists`.
    fn setup(folder_exists: bool) -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(tmp.path()).unwrap();
        let project = real.join("api");
        std::fs::create_dir(&project).unwrap();
        let path = real.join("api-oxherd").join("fix");
        if folder_exists {
            std::fs::create_dir_all(&path).unwrap();
        }
        Setup {
            _git_dir: FakeGitDir::new(),
            workspace: Workspace {
                path,
                branch: "oxherd/fix".to_string(),
                base: ObjectId::parse(OID).unwrap(),
                removed: false,
            },
            project,
            tmp,
        }
    }

    fn git_for(setup: &Setup, answers: Vec<Answer>) -> (Git, ScriptedGitRunner) {
        let runner = ScriptedGitRunner::new(answers);
        (
            Git::new(
                Some(setup._git_dir.path()),
                &Vec::<(OsString, OsString)>::new(),
                Box::new(runner.clone()),
            ),
            runner,
        )
    }

    fn branches(listed: &[&str]) -> Answer {
        Answer::ok(
            &listed
                .iter()
                .map(|name| format!("{OID} refs/heads/{name}\n"))
                .collect::<String>(),
        )
    }

    fn worktree_record(path: &Path, branch: Option<&str>) -> String {
        let branch = branch.map_or(String::new(), |branch| format!("branch {branch}\0"));
        format!("worktree {}\0HEAD {OID}\0{branch}\0", path.display())
    }

    fn subcommands(runner: &ScriptedGitRunner) -> Vec<String> {
        runner
            .calls()
            .iter()
            .map(|call| call[2..].join(" "))
            .collect()
    }

    /// The record of a session created since 019: path under the worktrees root, hashed branch.
    fn new_layout(setup: &Setup) -> Workspace {
        Workspace {
            path: setup.tmp.path().join(".oxherd/worktrees/api-70467eff/fix"),
            branch: "oxherd/fix-70467eff".to_string(),
            ..setup.workspace.clone()
        }
    }

    #[test]
    fn a_legacy_record_and_a_new_record_each_remove_their_own_saved_branch() {
        for (branch, workspace) in [
            ("oxherd/fix", setup(true).workspace),
            ("oxherd/fix-70467eff", new_layout(&setup(true))),
        ] {
            let setup = setup(true);
            let workspace = Workspace {
                path: setup.workspace.path.clone(),
                ..workspace
            };
            let (git, runner) = git_for(
                &setup,
                vec![
                    Answer::ok(""),
                    // The other layout's branch is listed too, and is left alone.
                    branches(&["main", "oxherd/fix", "oxherd/fix-70467eff"]),
                    Answer::ok(""),
                ],
            );
            let report = remove(&git, &StdWorkspaceFs, &setup.project, &workspace, false);
            assert_eq!(report, RemovalReport::default(), "{branch}");
            assert_eq!(
                subcommands(&runner)[2],
                format!("branch -D {branch}"),
                "{branch}"
            );
        }
    }

    #[test]
    fn a_new_record_whose_branch_is_gone_is_reported_gone_while_a_legacy_branch_stays() {
        let setup = setup(true);
        let workspace = Workspace {
            path: setup.workspace.path.clone(),
            ..new_layout(&setup)
        };
        let (git, runner) = git_for(
            &setup,
            vec![Answer::ok(""), branches(&["main", "oxherd/fix"])],
        );
        let report = remove(&git, &StdWorkspaceFs, &setup.project, &workspace, false);
        assert!(report.branch_already_gone);
        assert_eq!(subcommands(&runner).len(), 2);
    }

    #[test]
    fn remaining_branch_names_the_saved_branch_of_a_new_record() {
        let setup = setup(true);
        let workspace = Workspace {
            path: setup.workspace.path.clone(),
            ..new_layout(&setup)
        };
        let (git, _) = git_for(
            &setup,
            vec![
                Answer::ok(""),
                branches(&["oxherd/fix-70467eff"]),
                Answer::exits(1, "", "error: branch is checked out\n"),
                Answer::ok(""),
            ],
        );
        let report = remove(&git, &StdWorkspaceFs, &setup.project, &workspace, false);
        assert_eq!(
            report.remaining,
            [Remaining::Branch {
                name: "oxherd/fix-70467eff".to_string(),
                checked_out_at: None,
                detail: "error: branch is checked out".to_string(),
            }]
        );
    }

    #[test]
    fn a_clean_removal_takes_the_worktree_then_the_branch() {
        let setup = setup(true);
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(""),
                branches(&["main", "oxherd/fix"]),
                Answer::ok(""),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(report, RemovalReport::default());
        assert_eq!(
            subcommands(&runner),
            [
                format!("worktree remove {}", setup.workspace.path.display()),
                "for-each-ref --format=%(objectname) %(refname) refs/heads".to_string(),
                "branch -D oxherd/fix".to_string(),
            ]
        );
        assert_eq!(runner.unused(), 0);
    }

    #[test]
    fn delete_everything_forces_only_the_worktree_removal() {
        let setup = setup(true);
        let (git, runner) = git_for(
            &setup,
            vec![Answer::ok(""), branches(&["oxherd/fix"]), Answer::ok("")],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            true,
        );
        assert_eq!(report, RemovalReport::default());
        let calls = subcommands(&runner);
        assert_eq!(
            calls[0],
            format!("worktree remove --force {}", setup.workspace.path.display())
        );
        assert!(calls.iter().skip(1).all(|call| !call.contains("--force")));
    }

    #[test]
    fn a_folder_already_gone_without_a_registration_removes_only_the_branch() {
        let setup = setup(false);
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(&setup.project, Some("refs/heads/main"))),
                branches(&["oxherd/fix"]),
                Answer::ok(""),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report,
            RemovalReport {
                folder_already_gone: true,
                ..RemovalReport::default()
            }
        );
        assert_eq!(subcommands(&runner)[2], "branch -D oxherd/fix");
        assert!(
            !subcommands(&runner)
                .iter()
                .any(|call| call.starts_with("worktree remove"))
        );
    }

    #[test]
    fn a_folder_already_gone_with_a_registration_removes_that_registration_then_the_branch() {
        let setup = setup(false);
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(
                    &setup.workspace.path,
                    Some("refs/heads/oxherd/fix"),
                )),
                Answer::ok(""),
                branches(&["oxherd/fix"]),
                Answer::ok(""),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            true,
        );
        assert_eq!(
            report,
            RemovalReport {
                folder_already_gone: true,
                stale_registration_removed: true,
                ..RemovalReport::default()
            }
        );
        // No second force for a stale registration, whatever the user chose.
        assert_eq!(
            subcommands(&runner)[1],
            format!("worktree remove {}", setup.workspace.path.display())
        );
    }

    #[test]
    fn a_stale_registration_under_the_real_path_is_found_through_the_canonical_location() {
        let setup = setup(false);
        let real = setup.tmp.path().canonicalize().unwrap();
        let listed = Path::new("/private")
            .join(real.strip_prefix("/").unwrap())
            .join("api-oxherd")
            .join("fix");
        let fs = FaultyFs::new().mapping(
            real.to_str().unwrap(),
            &format!("/private{}", real.display()),
        );
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(&listed, Some("refs/heads/oxherd/fix"))),
                Answer::ok(""),
                branches(&["oxherd/fix"]),
                Answer::ok(""),
            ],
        );
        let report = remove(&git, &fs, &setup.project, &setup.workspace, false);
        assert!(report.stale_registration_removed);
        assert!(report.remaining.is_empty());
        let calls = subcommands(&runner);
        assert_eq!(calls[1], format!("worktree remove {}", listed.display()));
        assert_eq!(calls[3], "branch -D oxherd/fix");
    }

    #[test]
    fn a_branch_already_gone_is_reported_and_not_deleted() {
        let setup = setup(true);
        let (git, runner) = git_for(&setup, vec![Answer::ok(""), branches(&["main"])]);
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report,
            RemovalReport {
                branch_already_gone: true,
                ..RemovalReport::default()
            }
        );
        assert_eq!(runner.calls().len(), 2);
    }

    #[test]
    fn a_refused_branch_deletion_names_where_the_branch_is_checked_out() {
        let setup = setup(true);
        let elsewhere = setup.tmp.path().join("elsewhere");
        let (git, _) = git_for(
            &setup,
            vec![
                Answer::ok(""),
                branches(&["oxherd/fix"]),
                Answer::exits(
                    1,
                    "",
                    "error: Cannot delete branch 'oxherd/fix' checked out at '/x'\n",
                ),
                Answer::ok(&worktree_record(&elsewhere, Some("refs/heads/oxherd/fix"))),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report.remaining,
            [Remaining::Branch {
                name: "oxherd/fix".to_string(),
                checked_out_at: Some(elsewhere),
                detail: "error: Cannot delete branch 'oxherd/fix' checked out at '/x'".to_string(),
            }]
        );
    }

    #[test]
    fn a_refused_folder_removal_is_reported_and_the_branch_is_still_attempted() {
        let setup = setup(true);
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::exits(
                    128,
                    "",
                    "fatal: cannot remove: it contains modified files\n",
                ),
                branches(&["oxherd/fix"]),
                Answer::ok(""),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report.remaining,
            [Remaining::Folder {
                path: setup.workspace.path.clone(),
                detail: "fatal: cannot remove: it contains modified files".to_string(),
            }]
        );
        assert_eq!(subcommands(&runner)[2], "branch -D oxherd/fix");
    }

    #[test]
    fn a_failed_stale_registration_removal_names_the_registration_path_with_git_text() {
        let setup = setup(false);
        let (git, _) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(&setup.workspace.path, None)),
                Answer::exits(128, "", "fatal: not allowed\n"),
                branches(&[]),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report.remaining,
            [Remaining::Folder {
                path: setup.workspace.path.clone(),
                detail: "fatal: not allowed".to_string(),
            }]
        );
        assert!(report.branch_already_gone);
    }

    #[test]
    fn every_failure_carries_the_verbatim_text_even_a_timeout_or_a_spawn_error() {
        let setup = setup(true);
        let (git, _) = git_for(
            &setup,
            vec![
                Answer::TimedOut,
                Answer::spawn_fails(
                    std::io::ErrorKind::PermissionDenied,
                    "Permission denied (os error 13)",
                ),
            ],
        );
        let report = remove(
            &git,
            &StdWorkspaceFs,
            &setup.project,
            &setup.workspace,
            false,
        );
        assert_eq!(
            report.remaining,
            [
                Remaining::Folder {
                    path: setup.workspace.path.clone(),
                    detail: "git worktree did not finish within 30 seconds and was stopped."
                        .to_string(),
                },
                Remaining::Branch {
                    name: "oxherd/fix".to_string(),
                    checked_out_at: None,
                    detail: "Permission denied (os error 13)".to_string(),
                },
            ]
        );
    }
}
