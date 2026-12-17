//! The git command line: the allow-list of operations, the environment they run in, and the text
//! of their failures (research W-02, W-03, W-17, W-19).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::{ChildEnv, ProcessOutput, ProcessRunner, RunError};
use crate::search_path::find_executable;

use super::ObjectId;
use super::parse::{
    Branch, WorktreeRecord, count_changed, parse_branches, parse_count, parse_object_id,
    parse_worktrees,
};

/// The deadline of every git command (research W-19).
pub const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// The text of a lookup that found no git.
pub const GIT_MISSING: &str = "git was not found on the search path.";

/// The variables that would redirect git away from the `-C` directory (research W-03).
const LOCATION_VARIABLES: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CEILING_DIRECTORIES",
];

/// Every git operation the manager runs, and nothing else (contracts/git-gateway.md "Allowed
/// operations"). There is no way to run another argv. `project` is the project directory, `dir`
/// and `worktree` the folder named, `branch` the saved branch of the workspace.
#[derive(Debug, Clone, Copy)]
pub enum GitOp<'a> {
    TopLevel {
        project: &'a Path,
    },
    HeadCommit {
        dir: &'a Path,
    },
    Branches {
        project: &'a Path,
    },
    Worktrees {
        project: &'a Path,
    },
    Status {
        dir: &'a Path,
    },
    UnmergedCount {
        project: &'a Path,
        tips: &'a [ObjectId],
        branch: &'a str,
    },
    CreateBranch {
        project: &'a Path,
        branch: &'a str,
        base: &'a ObjectId,
    },
    AddWorktree {
        project: &'a Path,
        worktree: &'a Path,
        branch: &'a str,
    },
    RemoveWorktree {
        project: &'a Path,
        worktree: &'a Path,
        force: bool,
    },
    DeleteBranch {
        project: &'a Path,
        branch: &'a str,
    },
}

impl GitOp<'_> {
    /// The arguments after the git executable; every list starts with `-C <dir>`.
    pub fn argv(&self) -> Vec<OsString> {
        let (dir, rest): (&Path, Vec<OsString>) = match *self {
            Self::TopLevel { project } => (project, words(&["rev-parse", "--show-toplevel"])),
            Self::HeadCommit { dir } => (
                dir,
                words(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]),
            ),
            Self::Branches { project } => (
                project,
                words(&[
                    "for-each-ref",
                    "--format=%(objectname) %(refname)",
                    "refs/heads",
                ]),
            ),
            Self::Worktrees { project } => {
                (project, words(&["worktree", "list", "--porcelain", "-z"]))
            }
            Self::Status { dir } => (
                dir,
                words(&[
                    "--no-optional-locks",
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "--untracked-files=all",
                ]),
            ),
            Self::UnmergedCount {
                project,
                tips,
                branch,
            } => {
                let mut rest = words(&["rev-list", "--count"]);
                rest.extend(tips.iter().map(|tip| OsString::from(tip.as_str())));
                rest.extend(words(&["--not"]));
                rest.push(format!("--exclude={branch}").into());
                rest.extend(words(&["--branches", "--remotes"]));
                (project, rest)
            }
            Self::CreateBranch {
                project,
                branch,
                base,
            } => {
                let mut rest = words(&["branch", "--no-track"]);
                rest.push(branch.into());
                rest.push(base.as_str().into());
                (project, rest)
            }
            Self::AddWorktree {
                project,
                worktree,
                branch,
            } => {
                let mut rest = words(&["worktree", "add"]);
                rest.push(worktree.into());
                rest.push(branch.into());
                (project, rest)
            }
            Self::RemoveWorktree {
                project,
                worktree,
                force,
            } => {
                let mut rest = words(&["worktree", "remove"]);
                if force {
                    rest.extend(words(&["--force"]));
                }
                rest.push(worktree.into());
                (project, rest)
            }
            Self::DeleteBranch { project, branch } => {
                let mut rest = words(&["branch", "-D"]);
                rest.push(branch.into());
                (project, rest)
            }
        };
        let mut argv = words(&["-C"]);
        argv.push(dir.into());
        argv.extend(rest);
        argv
    }

    /// The git subcommand, as failure texts name it.
    pub fn subcommand(&self) -> &'static str {
        match self {
            Self::TopLevel { .. } | Self::HeadCommit { .. } => "rev-parse",
            Self::Branches { .. } => "for-each-ref",
            Self::Worktrees { .. } | Self::AddWorktree { .. } | Self::RemoveWorktree { .. } => {
                "worktree"
            }
            Self::Status { .. } => "status",
            Self::UnmergedCount { .. } => "rev-list",
            Self::CreateBranch { .. } | Self::DeleteBranch { .. } => "branch",
        }
    }
}

fn words(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

/// `launch` without the variables that name a repository or work tree.
pub fn scrubbed_environment(launch: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
    launch
        .iter()
        .filter(|(name, _)| {
            !LOCATION_VARIABLES
                .iter()
                .any(|hidden| name.as_os_str() == OsStr::new(hidden))
        })
        .cloned()
        .collect()
}

/// The text of a git command that ran and exited non-zero: stderr without one trailing newline;
/// if that is empty, stdout likewise; if both are, a statement of the exit status.
pub fn failure_detail(subcommand: &str, output: &ProcessOutput) -> String {
    let trimmed = |text: &str| text.strip_suffix('\n').unwrap_or(text).to_string();
    let (stderr, stdout) = (trimmed(&output.stderr), trimmed(&output.stdout));
    if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else if let Some(code) = output.status.code() {
        format!("git {subcommand} exited with status {code}.")
    } else {
        format!("git {subcommand} ended without an exit status.")
    }
}

/// Runs the operations of [`GitOp`]: finds git on every call, scrubs the environment, and bounds
/// the time.
#[derive(Debug)]
pub struct Git {
    path: Option<OsString>,
    env: Vec<(OsString, OsString)>,
    runner: Box<dyn ProcessRunner>,
}

impl Git {
    /// `path` is the `PATH` value of the launch; `launch_env` the whole launch environment, which
    /// is scrubbed here.
    pub fn new(
        path: Option<OsString>,
        launch_env: &[(OsString, OsString)],
        runner: Box<dyn ProcessRunner>,
    ) -> Self {
        Self {
            path,
            env: scrubbed_environment(launch_env),
            runner,
        }
    }

    /// The git on the search path now; never cached (research W-02).
    pub fn executable(&self) -> Option<PathBuf> {
        find_executable("git", self.path.as_deref())
    }

    /// Runs `op`. `Err` holds the text of a command that did not run to an exit: git missing, the
    /// OS error of the spawn, or the timeout. A non-zero exit is an `Ok` the caller judges.
    pub fn run(&self, op: &GitOp<'_>) -> Result<ProcessOutput, String> {
        let program = self.executable().ok_or_else(|| GIT_MISSING.to_string())?;
        let argv = op.argv();
        let args: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();
        self.runner
            .run(
                &program,
                &args,
                &ChildEnv::Exactly(self.env.clone()),
                GIT_TIMEOUT,
            )
            .map_err(|error| match error {
                RunError::Spawn(error) => error.to_string(),
                RunError::TimedOut => format!(
                    "git {} did not finish within 30 seconds and was stopped.",
                    op.subcommand()
                ),
            })
    }

    /// Runs `op` and returns its stdout when it exited with 0; any other outcome is the failure
    /// text.
    pub fn run_ok(&self, op: &GitOp<'_>) -> Result<String, String> {
        let output = self.run(op)?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(failure_detail(op.subcommand(), &output))
        }
    }

    /// The local branches of the repository of `project`.
    pub fn branches(&self, project: &Path) -> Result<Vec<Branch>, String> {
        parse_branches(&self.run_ok(&GitOp::Branches { project })?)
    }

    /// The worktrees registered in the repository of `project`.
    pub fn worktrees(&self, project: &Path) -> Result<Vec<WorktreeRecord>, String> {
        parse_worktrees(&self.run_ok(&GitOp::Worktrees { project })?)
    }

    /// The commit checked out in `dir`; any failure, including no commit, is its text.
    pub fn head(&self, dir: &Path) -> Result<ObjectId, String> {
        parse_object_id(&self.run_ok(&GitOp::HeadCommit { dir })?)
    }

    /// How many paths in `dir` are changed.
    pub fn changed(&self, dir: &Path) -> Result<u64, String> {
        count_changed(&self.run_ok(&GitOp::Status { dir })?)
    }

    /// How many commits reachable from `tips` no other branch holds (research W-09).
    pub fn unmerged(&self, project: &Path, tips: &[ObjectId], branch: &str) -> Result<u64, String> {
        parse_count(&self.run_ok(&GitOp::UnmergedCount {
            project,
            tips,
            branch,
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::exit_status;
    use crate::workspace::fake::{Answer, FakeGitDir, ScriptedGitRunner};

    const BASE: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";
    const P: &str = "/home/dev/api";
    const W: &str = "/home/dev/api-oxherd/fix";

    fn strings(argv: Vec<OsString>) -> Vec<String> {
        argv.into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    fn argv(op: GitOp<'_>) -> Vec<String> {
        strings(op.argv())
    }

    #[test]
    fn every_operation_has_its_exact_argv() {
        let (p, w) = (Path::new(P), Path::new(W));
        let base = ObjectId::parse(BASE).unwrap();
        let tip = ObjectId::parse(&"b".repeat(40)).unwrap();
        let tip_text = "b".repeat(40);
        let both = [base.clone(), tip.clone()];
        let only_tip = [tip.clone()];
        let table: Vec<(GitOp, Vec<&str>)> = vec![
            (
                GitOp::TopLevel { project: p },
                vec!["-C", P, "rev-parse", "--show-toplevel"],
            ),
            (
                GitOp::HeadCommit { dir: w },
                vec!["-C", W, "rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            ),
            (
                GitOp::Branches { project: p },
                vec![
                    "-C",
                    P,
                    "for-each-ref",
                    "--format=%(objectname) %(refname)",
                    "refs/heads",
                ],
            ),
            (
                GitOp::Worktrees { project: p },
                vec!["-C", P, "worktree", "list", "--porcelain", "-z"],
            ),
            (
                GitOp::Status { dir: w },
                vec![
                    "-C",
                    W,
                    "--no-optional-locks",
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "--untracked-files=all",
                ],
            ),
            (
                GitOp::UnmergedCount {
                    project: p,
                    tips: &both,
                    branch: "oxherd/fix-70467eff",
                },
                vec![
                    "-C",
                    P,
                    "rev-list",
                    "--count",
                    BASE,
                    &tip_text,
                    "--not",
                    "--exclude=oxherd/fix-70467eff",
                    "--branches",
                    "--remotes",
                ],
            ),
            (
                GitOp::UnmergedCount {
                    project: p,
                    tips: &only_tip,
                    branch: "oxherd/Fix-Login-46dad666",
                },
                vec![
                    "-C",
                    P,
                    "rev-list",
                    "--count",
                    &tip_text,
                    "--not",
                    "--exclude=oxherd/Fix-Login-46dad666",
                    "--branches",
                    "--remotes",
                ],
            ),
            (
                GitOp::CreateBranch {
                    project: p,
                    branch: "oxherd/fix-70467eff",
                    base: &base,
                },
                vec!["-C", P, "branch", "--no-track", "oxherd/fix-70467eff", BASE],
            ),
            (
                GitOp::AddWorktree {
                    project: p,
                    worktree: w,
                    branch: "oxherd/fix-70467eff",
                },
                vec!["-C", P, "worktree", "add", W, "oxherd/fix-70467eff"],
            ),
            (
                GitOp::RemoveWorktree {
                    project: p,
                    worktree: w,
                    force: false,
                },
                vec!["-C", P, "worktree", "remove", W],
            ),
            (
                GitOp::RemoveWorktree {
                    project: p,
                    worktree: w,
                    force: true,
                },
                vec!["-C", P, "worktree", "remove", "--force", W],
            ),
            (
                GitOp::DeleteBranch {
                    project: p,
                    branch: "oxherd/fix-70467eff",
                },
                vec!["-C", P, "branch", "-D", "oxherd/fix-70467eff"],
            ),
        ];
        for (op, expected) in table {
            assert_eq!(argv(op), expected, "{op:?}");
        }
    }

    #[test]
    fn force_appears_only_in_the_forced_removal() {
        let (p, w) = (Path::new(P), Path::new(W));
        let base = ObjectId::parse(BASE).unwrap();
        let ops = [
            GitOp::TopLevel { project: p },
            GitOp::HeadCommit { dir: w },
            GitOp::Branches { project: p },
            GitOp::Worktrees { project: p },
            GitOp::Status { dir: w },
            GitOp::UnmergedCount {
                project: p,
                tips: std::slice::from_ref(&base),
                branch: "oxherd/fix-70467eff",
            },
            GitOp::CreateBranch {
                project: p,
                branch: "oxherd/fix-70467eff",
                base: &base,
            },
            GitOp::AddWorktree {
                project: p,
                worktree: w,
                branch: "oxherd/fix-70467eff",
            },
            GitOp::RemoveWorktree {
                project: p,
                worktree: w,
                force: false,
            },
            GitOp::DeleteBranch {
                project: p,
                branch: "oxherd/fix-70467eff",
            },
        ];
        for op in ops {
            let argv = argv(op);
            assert_eq!(&argv[..1], ["-C"], "{op:?}");
            assert!(
                !argv.iter().any(|arg| arg == "--force" || arg == "-f"),
                "{op:?}"
            );
            assert!(!argv.iter().any(|arg| arg.contains("submodule")), "{op:?}");
        }
    }

    #[test]
    fn the_subcommand_is_the_first_word_after_the_options() {
        let (p, w) = (Path::new(P), Path::new(W));
        assert_eq!(GitOp::Status { dir: w }.subcommand(), "status");
        assert_eq!(GitOp::Worktrees { project: p }.subcommand(), "worktree");
        assert_eq!(
            GitOp::DeleteBranch {
                project: p,
                branch: "x"
            }
            .subcommand(),
            "branch"
        );
    }

    fn named(name: &str, value: &str) -> (OsString, OsString) {
        (OsString::from(name), OsString::from(value))
    }

    #[test]
    fn the_environment_loses_the_seven_location_variables_and_nothing_else() {
        let mut launch = vec![named("PATH", "/bin"), named("HOME", "/home/dev")];
        launch.extend(
            LOCATION_VARIABLES
                .iter()
                .map(|name| named(name, "/elsewhere")),
        );
        launch.push(named("GIT_AUTHOR_NAME", "dev"));
        assert_eq!(
            scrubbed_environment(&launch),
            [
                named("PATH", "/bin"),
                named("HOME", "/home/dev"),
                named("GIT_AUTHOR_NAME", "dev")
            ]
        );
    }

    fn output(code: i32, stdout: &str, stderr: &str) -> ProcessOutput {
        ProcessOutput {
            status: exit_status(code),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    #[test]
    fn the_failure_detail_prefers_stderr_then_stdout_then_the_status() {
        assert_eq!(
            failure_detail("branch", &output(128, "out\n", "fatal: bad\n")),
            "fatal: bad"
        );
        assert_eq!(
            failure_detail("branch", &output(1, "out line\n", "\n")),
            "out line"
        );
        assert_eq!(
            failure_detail("branch", &output(3, "", "")),
            "git branch exited with status 3."
        );
    }

    #[test]
    fn only_one_trailing_newline_is_trimmed() {
        assert_eq!(
            failure_detail("branch", &output(1, "", "first\nsecond\n\n")),
            "first\nsecond\n"
        );
    }

    #[test]
    fn a_child_ended_by_a_signal_has_no_exit_status_to_state() {
        let ended = ProcessOutput {
            status: crate::process::signal_status(9),
            stdout: String::new(),
            stderr: String::new(),
        };
        assert_eq!(
            failure_detail("status", &ended),
            "git status ended without an exit status."
        );
    }

    fn git(dir: &FakeGitDir, answers: Vec<Answer>) -> (Git, ScriptedGitRunner) {
        let runner = ScriptedGitRunner::new(answers);
        (
            Git::new(
                Some(dir.path()),
                &[named("PATH", "/bin"), named("GIT_DIR", "/elsewhere")],
                Box::new(runner.clone()),
            ),
            runner,
        )
    }

    #[test]
    fn run_executes_the_op_in_the_scrubbed_environment() {
        let dir = FakeGitDir::new();
        let (git, runner) = git(&dir, vec![Answer::ok("done\n")]);
        let out = git
            .run(&GitOp::TopLevel {
                project: Path::new(P),
            })
            .unwrap();
        assert_eq!(out.stdout, "done\n");
        assert_eq!(runner.calls(), [["-C", P, "rev-parse", "--show-toplevel"]]);
        assert_eq!(
            runner.envs(),
            [ChildEnv::Exactly(vec![named("PATH", "/bin")])]
        );
        assert_eq!(runner.programs(), [dir.git()]);
    }

    #[test]
    fn run_ok_returns_stdout_on_success_and_the_detail_on_failure() {
        let dir = FakeGitDir::new();
        let (git, _) = git(
            &dir,
            vec![Answer::ok("a\n"), Answer::exits(128, "", "fatal: no\n")],
        );
        let op = GitOp::Branches {
            project: Path::new(P),
        };
        assert_eq!(git.run_ok(&op), Ok("a\n".to_string()));
        assert_eq!(git.run_ok(&op), Err("fatal: no".to_string()));
    }

    #[test]
    fn a_spawn_failure_is_the_os_text_and_a_timeout_has_its_own() {
        let dir = FakeGitDir::new();
        let (git, _) = git(
            &dir,
            vec![
                Answer::spawn_fails(
                    std::io::ErrorKind::PermissionDenied,
                    "Permission denied (os error 13)",
                ),
                Answer::TimedOut,
            ],
        );
        let op = GitOp::Worktrees {
            project: Path::new(P),
        };
        assert_eq!(git.run(&op).unwrap_err(), "Permission denied (os error 13)");
        assert_eq!(
            git.run(&op).unwrap_err(),
            "git worktree did not finish within 30 seconds and was stopped."
        );
    }

    #[test]
    fn git_is_looked_up_on_every_call() {
        let dir = FakeGitDir::new();
        let (git, runner) = git(&dir, vec![Answer::ok(""), Answer::ok("")]);
        let op = GitOp::Branches {
            project: Path::new(P),
        };
        assert!(git.run(&op).is_ok());
        dir.remove_git();
        assert_eq!(git.run(&op).unwrap_err(), GIT_MISSING);
        assert_eq!(runner.calls().len(), 1);
        dir.install_git();
        assert!(git.run(&op).is_ok());
    }

    #[test]
    fn an_unset_search_path_finds_no_git() {
        let git = Git::new(None, &[], Box::new(ScriptedGitRunner::new(Vec::new())));
        assert_eq!(git.executable(), None);
        assert_eq!(
            git.run(&GitOp::Branches {
                project: Path::new(P)
            })
            .unwrap_err(),
            GIT_MISSING
        );
    }
}
