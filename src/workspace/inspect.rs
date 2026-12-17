//! Inspection of a workspace: what it holds that deleting it would lose (research W-08, W-09).

use std::path::Path;

use super::ObjectId;
use super::Workspace;
use super::collision::canonical_matches;
use super::fs::{EntryKind, WorkspaceFs};
use super::git::Git;

/// What a workspace looks like now. Derived on demand, never stored (FR-025).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inspection {
    /// The folder is there.
    Present {
        /// Changed paths in the folder (W-08).
        changed: u64,
        /// Commits no other branch holds (W-09).
        unmerged: u64,
        /// The commit of the branch; `None` when the branch is gone.
        branch_tip: Option<ObjectId>,
        /// The commit checked out in the folder.
        head: ObjectId,
    },
    /// The folder is gone.
    FolderGone {
        branch_tip: Option<ObjectId>,
        unmerged: u64,
        /// git still lists a worktree at the path (a stale registration).
        registered: bool,
    },
    /// git or the file system could not say; `detail` is their text, verbatim.
    Unverified { detail: String },
}

impl Inspection {
    /// Whether the agent changed nothing (FR-012): the folder is there, no path is changed, and
    /// the branch and the checked-out commit are both still `base`.
    pub fn is_untouched(&self, base: &ObjectId) -> bool {
        matches!(
            self,
            Self::Present { changed: 0, branch_tip: Some(tip), head, .. }
                if tip == base && head == base
        )
    }
}

/// Looks at `workspace` of the repository at `project`.
pub fn inspect(
    git: &Git,
    fs: &dyn WorkspaceFs,
    project: &Path,
    workspace: &Workspace,
) -> Inspection {
    match look(git, fs, project, workspace) {
        Ok(inspection) => inspection,
        Err(detail) => Inspection::Unverified { detail },
    }
}

fn look(
    git: &Git,
    fs: &dyn WorkspaceFs,
    project: &Path,
    workspace: &Workspace,
) -> Result<Inspection, String> {
    let branch = workspace.branch.as_str();
    let folder = &workspace.path;
    let branch_tip = git
        .branches(project)?
        .into_iter()
        .find(|listed| listed.name == branch)
        .map(|listed| listed.tip);
    let kind = fs.entry_kind(folder).map_err(|error| error.to_string())?;

    if kind == EntryKind::Absent {
        let target = fs.canonical_location(folder);
        let registered = git
            .worktrees(project)?
            .iter()
            .any(|record| canonical_matches(&fs.canonical_location(&record.path), &target));
        let unmerged = match &branch_tip {
            Some(tip) => git.unmerged(project, std::slice::from_ref(tip), branch)?,
            None => 0,
        };
        return Ok(Inspection::FolderGone {
            branch_tip,
            unmerged,
            registered,
        });
    }

    let head = git.head(folder)?;
    let changed = git.changed(folder)?;
    let tips: Vec<ObjectId> = branch_tip.iter().cloned().chain([head.clone()]).collect();
    let unmerged = git.unmerged(project, &tips, branch)?;
    Ok(Inspection::Present {
        changed,
        unmerged,
        branch_tip,
        head,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fake::{Answer, FakeGitDir, FaultyFs, FsCall, ScriptedGitRunner};
    use crate::workspace::fs::StdWorkspaceFs;
    use std::ffi::OsString;
    use std::path::PathBuf;

    const BASE: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";
    const MOVED: &str = "0123456789abcdef0123456789abcdef01234567";

    struct Setup {
        git_dir: FakeGitDir,
        _tmp: tempfile::TempDir,
        project: PathBuf,
        workspace: Workspace,
    }

    fn setup(folder_exists: bool) -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(tmp.path()).unwrap();
        let path = real.join("api-oxherd").join("fix");
        if folder_exists {
            std::fs::create_dir_all(&path).unwrap();
        }
        Setup {
            git_dir: FakeGitDir::new(),
            project: real.join("api"),
            workspace: Workspace {
                path,
                branch: "oxherd/fix".to_string(),
                base: ObjectId::parse(BASE).unwrap(),
                removed: false,
            },
            _tmp: tmp,
        }
    }

    fn run(
        setup: &Setup,
        fs: &dyn WorkspaceFs,
        answers: Vec<Answer>,
    ) -> (Inspection, ScriptedGitRunner) {
        let runner = ScriptedGitRunner::new(answers);
        let git = Git::new(
            Some(setup.git_dir.path()),
            &Vec::<(OsString, OsString)>::new(),
            Box::new(runner.clone()),
        );
        (inspect(&git, fs, &setup.project, &setup.workspace), runner)
    }

    fn branches(tip: Option<&str>) -> Answer {
        let mut text = format!("{BASE} refs/heads/main\n");
        if let Some(tip) = tip {
            text.push_str(&format!("{tip} refs/heads/oxherd/fix\n"));
        }
        Answer::ok(&text)
    }

    fn oid(text: &str) -> ObjectId {
        ObjectId::parse(text).unwrap()
    }

    #[test]
    fn the_unmerged_count_uses_the_saved_branch_of_a_legacy_and_of_a_new_record() {
        for branch in ["oxherd/fix", "oxherd/fix-70467eff"] {
            let legacy = setup(true);
            let setup = Setup {
                workspace: Workspace {
                    branch: branch.to_string(),
                    ..legacy.workspace.clone()
                },
                ..legacy
            };
            let listed = format!("{BASE} refs/heads/{branch}\n");
            let (found, runner) = run(
                &setup,
                &StdWorkspaceFs,
                vec![
                    Answer::ok(&listed),
                    Answer::ok(&format!("{MOVED}\n")),
                    Answer::ok(""),
                    Answer::ok("3\n"),
                ],
            );
            assert!(
                matches!(found, Inspection::Present { unmerged: 3, .. }),
                "{found:?}"
            );
            let calls = runner.calls();
            assert!(
                calls[3].contains(&format!("--exclude={branch}")),
                "{:?}",
                calls[3]
            );
        }
    }

    #[test]
    fn a_folder_gone_counts_unmerged_commits_of_the_saved_branch() {
        let legacy = setup(false);
        let setup = Setup {
            workspace: Workspace {
                branch: "oxherd/fix-70467eff".to_string(),
                ..legacy.workspace.clone()
            },
            ..legacy
        };
        let listed = format!("{BASE} refs/heads/oxherd/fix-70467eff\n");
        let (found, runner) = run(
            &setup,
            &StdWorkspaceFs,
            vec![Answer::ok(&listed), Answer::ok(""), Answer::ok("2\n")],
        );
        assert!(
            matches!(found, Inspection::FolderGone { unmerged: 2, .. }),
            "{found:?}"
        );
        assert!(
            runner.calls()[2].contains(&"--exclude=oxherd/fix-70467eff".to_string()),
            "{:?}",
            runner.calls()[2]
        );
    }

    #[test]
    fn a_present_folder_counts_changes_and_commits_from_both_tips() {
        let setup = setup(true);
        let (found, runner) = run(
            &setup,
            &StdWorkspaceFs,
            vec![
                branches(Some(BASE)),
                Answer::ok(&format!("{MOVED}\n")),
                Answer::ok("1 .M N... 100644 100644 100644 aaaa bbbb m\0? n\0"),
                Answer::ok("2\n"),
            ],
        );
        assert_eq!(
            found,
            Inspection::Present {
                changed: 2,
                unmerged: 2,
                branch_tip: Some(oid(BASE)),
                head: oid(MOVED),
            }
        );
        let calls = runner.calls();
        assert_eq!(calls[1][1], setup.workspace.path.to_str().unwrap());
        assert_eq!(calls[2][1], setup.workspace.path.to_str().unwrap());
        assert_eq!(
            calls[3][4..],
            [
                BASE,
                MOVED,
                "--not",
                "--exclude=oxherd/fix",
                "--branches",
                "--remotes"
            ]
        );
    }

    #[test]
    fn a_present_folder_whose_branch_is_gone_counts_from_the_head_alone() {
        let setup = setup(true);
        let (found, runner) = run(
            &setup,
            &StdWorkspaceFs,
            vec![
                branches(None),
                Answer::ok(&format!("{BASE}\n")),
                Answer::ok(""),
                Answer::ok("0\n"),
            ],
        );
        assert_eq!(
            found,
            Inspection::Present {
                changed: 0,
                unmerged: 0,
                branch_tip: None,
                head: oid(BASE),
            }
        );
        assert_eq!(runner.calls()[3][4..6], [BASE, "--not"]);
    }

    #[test]
    fn a_folder_gone_reports_the_registration_and_the_commits_of_the_branch() {
        let setup = setup(false);
        let record = format!(
            "worktree {}\0HEAD {BASE}\0detached\0\0",
            setup.workspace.path.display()
        );
        let (found, runner) = run(
            &setup,
            &StdWorkspaceFs,
            vec![
                branches(Some(MOVED)),
                Answer::ok(&record),
                Answer::ok("1\n"),
            ],
        );
        assert_eq!(
            found,
            Inspection::FolderGone {
                branch_tip: Some(oid(MOVED)),
                unmerged: 1,
                registered: true,
            }
        );
        assert_eq!(runner.calls()[2][4], MOVED);
    }

    #[test]
    fn a_folder_gone_without_a_branch_runs_no_count() {
        let setup = setup(false);
        let (found, runner) = run(
            &setup,
            &StdWorkspaceFs,
            vec![branches(None), Answer::ok("")],
        );
        assert_eq!(
            found,
            Inspection::FolderGone {
                branch_tip: None,
                unmerged: 0,
                registered: false,
            }
        );
        assert_eq!(runner.calls().len(), 2);
    }

    #[test]
    fn a_registration_under_the_real_path_counts_as_registered() {
        let setup = setup(false);
        let real = setup.workspace.path.to_str().unwrap().to_string();
        let fs = FaultyFs::new().mapping(
            setup
                .workspace
                .path
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .to_str()
                .unwrap(),
            &format!(
                "/private{}",
                setup
                    .workspace
                    .path
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .display()
            ),
        );
        let record = format!("worktree /private{real}\0HEAD {BASE}\0detached\0\0");
        let (found, _) = run(&setup, &fs, vec![branches(None), Answer::ok(&record)]);
        assert!(
            matches!(
                found,
                Inspection::FolderGone {
                    registered: true,
                    ..
                }
            ),
            "{found:?}"
        );
    }

    #[test]
    fn git_missing_is_unverified_without_running_anything() {
        let setup = setup(true);
        setup.git_dir.remove_git();
        let (found, runner) = run(&setup, &StdWorkspaceFs, Vec::new());
        assert_eq!(
            found,
            Inspection::Unverified {
                detail: "git was not found on the search path.".to_string()
            }
        );
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn any_failing_command_is_unverified_with_its_verbatim_detail() {
        let fail = || Answer::exits(128, "", "fatal: bad object\n");
        let present: [Vec<Answer>; 4] = [
            vec![fail()],
            vec![branches(Some(BASE)), fail()],
            vec![
                branches(Some(BASE)),
                Answer::ok(&format!("{BASE}\n")),
                fail(),
            ],
            vec![
                branches(Some(BASE)),
                Answer::ok(&format!("{BASE}\n")),
                Answer::ok(""),
                fail(),
            ],
        ];
        for answers in present {
            let (found, _) = run(&setup(true), &StdWorkspaceFs, answers);
            assert_eq!(
                found,
                Inspection::Unverified {
                    detail: "fatal: bad object".to_string()
                }
            );
        }
        let gone: [Vec<Answer>; 2] = [
            vec![branches(Some(BASE)), fail()],
            vec![branches(Some(BASE)), Answer::ok(""), fail()],
        ];
        for answers in gone {
            let (found, _) = run(&setup(false), &StdWorkspaceFs, answers);
            assert!(matches!(found, Inspection::Unverified { .. }));
        }
    }

    #[test]
    fn a_malformed_answer_or_a_file_system_failure_is_unverified() {
        let (found, _) = run(
            &setup(true),
            &StdWorkspaceFs,
            vec![Answer::ok("nonsense\n")],
        );
        assert!(matches!(found, Inspection::Unverified { .. }));
        let fs = FaultyFs::new().failing(FsCall::EntryKind, std::io::ErrorKind::PermissionDenied);
        let (found, _) = run(&setup(true), &fs, vec![branches(Some(BASE))]);
        assert_eq!(
            found,
            Inspection::Unverified {
                detail: "Permission denied (os error 13)".to_string()
            }
        );
    }

    #[test]
    fn a_timeout_is_unverified_with_its_text() {
        let (found, _) = run(&setup(true), &StdWorkspaceFs, vec![Answer::TimedOut]);
        assert_eq!(
            found,
            Inspection::Unverified {
                detail: "git for-each-ref did not finish within 30 seconds and was stopped."
                    .to_string()
            }
        );
    }

    fn present(changed: u64, tip: Option<&str>, head: &str) -> Inspection {
        Inspection::Present {
            changed,
            unmerged: 5,
            branch_tip: tip.map(oid),
            head: oid(head),
        }
    }

    #[test]
    fn untouched_needs_no_change_and_both_tips_at_the_base() {
        let base = oid(BASE);
        assert!(present(0, Some(BASE), BASE).is_untouched(&base));
        assert!(!present(1, Some(BASE), BASE).is_untouched(&base));
        assert!(!present(0, Some(MOVED), BASE).is_untouched(&base));
        assert!(!present(0, Some(BASE), MOVED).is_untouched(&base));
        assert!(!present(0, None, BASE).is_untouched(&base));
        let gone = Inspection::FolderGone {
            branch_tip: Some(oid(BASE)),
            unmerged: 0,
            registered: false,
        };
        assert!(!gone.is_untouched(&base));
        assert!(
            !Inspection::Unverified {
                detail: String::new()
            }
            .is_untouched(&base)
        );
    }
}
