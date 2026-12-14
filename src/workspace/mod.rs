//! Isolated workspaces: the git worktree and branch of a session, and the gateway to git.

pub mod collision;
pub mod create;
pub mod fs;
pub mod git;
pub mod inspect;
pub mod parse;
pub mod remove;

use std::ffi::OsString;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use crate::process::{ProcessRunner, StdProcessRunner};

pub use create::{CreateError, CreatePlan, CreateStep, Ledger, RollbackReport};
pub use inspect::Inspection;
pub use remove::{Remaining, RemovalReport};

use fs::{StdWorkspaceFs, WorkspaceFs, same_directory};
use git::{Git, GitOp};

/// The suffix of the shared folder that holds every workspace of a project.
const ROOT_SUFFIX: &str = "-oxherd";
/// The prefix of the branch of every workspace.
const BRANCH_PREFIX: &str = "oxherd/";

/// The isolated copy of the project for one session (data-model.md `Workspace`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// `Workspace.path`: `<parent of project>/<final component of project>-oxherd/<session name>`.
    pub path: PathBuf,
    /// `Workspace.branch`: `oxherd/<session name>`.
    pub branch: String,
    /// `Workspace.base`: the commit the branch started at.
    pub base: ObjectId,
    /// `Workspace.removed`: `true` only after the automatic removal succeeded.
    pub removed: bool,
}

impl Workspace {
    /// Whether path and branch are exactly what `project_path` and session `name` derive
    /// (`Workspace.path`, `Workspace.branch`); load validation uses it.
    pub fn matches(&self, project_path: &Path, name: &str) -> bool {
        workspace_path(project_path, name).as_deref() == Some(self.path.as_path())
            && self.branch == branch_name(name)
    }

    /// The session name: the branch without its `oxherd/` prefix.
    pub fn session_name(&self) -> &str {
        self.branch
            .strip_prefix(BRANCH_PREFIX)
            .unwrap_or(&self.branch)
    }
}

/// A full object id (data-model.md `ObjectId`): 40 (SHA-1) or 64 (SHA-256) lower-case hexadecimal
/// characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(String);

impl ObjectId {
    /// `text` as an id; `None` unless it is exactly 40 or 64 characters of `[0-9a-f]`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        (matches!(text.len(), 40 | 64) && hex).then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ObjectId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `<parent>/<final component>-oxherd` of `project_path`; `None` when the path has no parent or
/// no final component (the `NoParent` reason).
pub fn workspace_root(project_path: &Path) -> Option<PathBuf> {
    let parent = project_path.parent()?;
    let mut dirname: OsString = project_path.file_name()?.to_owned();
    dirname.push(ROOT_SUFFIX);
    Some(parent.join(dirname))
}

/// `workspace_root(..)/<name>`.
pub fn workspace_path(project_path: &Path, name: &str) -> Option<PathBuf> {
    Some(workspace_root(project_path)?.join(name))
}

/// `oxherd/<name>`, in the typed case of the name.
pub fn branch_name(name: &str) -> String {
    format!("{BRANCH_PREFIX}{name}")
}

/// Whether a session can get a workspace now (data-model.md "Isolation availability"). Derived at
/// form open, form reopen, and confirm; never stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    Available { base: ObjectId },
    Unavailable(Unavailable),
}

/// Why isolation is not possible, in the order the checks run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    GitMissing,
    NotTopFolder,
    NoCommits,
    NoParent,
}

impl Unavailable {
    /// The line under the disabled switch (contracts/main-screen.md M-W-UNAVAILABLE-*).
    pub fn reason_line(self, path: &Path) -> String {
        match self {
            Self::GitMissing => {
                "Isolation unavailable: git was not found on the search path.".to_string()
            }
            Self::NotTopFolder => format!(
                "Isolation unavailable: {} is not the top folder of a git repository.",
                path.display()
            ),
            Self::NoCommits => {
                "Isolation unavailable: the repository has no commits yet.".to_string()
            }
            Self::NoParent => format!(
                "Isolation unavailable: {} has no parent folder for the workspace folder.",
                path.display()
            ),
        }
    }
}

/// The boundary between the manager and git for workspaces (data-model.md "WorkspaceGateway";
/// contracts/git-gateway.md has the exact commands of each method).
pub trait WorkspaceGateway: Debug {
    /// Whether `project` can get a workspace now (research W-04).
    fn availability(&self, project: &Path) -> Availability;

    /// Whether `project` has uncommitted changes; `Err` is the text of a failed check.
    fn has_uncommitted(&self, project: &Path) -> Result<bool, String>;

    /// Creates the branch and the worktree; on failure everything this attempt made is undone.
    fn create(&self, plan: &CreatePlan) -> Result<(Workspace, Ledger), CreateError>;

    /// Undoes what `ledger` records (a creation whose later steps failed).
    fn rollback(&self, ledger: &Ledger) -> RollbackReport;

    /// What `workspace` holds that removing it would lose.
    fn inspect(&self, project: &Path, workspace: &Workspace) -> Inspection;

    /// Removes the worktree, then the branch; `force` only for "delete everything".
    fn remove(&self, project: &Path, workspace: &Workspace, force: bool) -> RemovalReport;
}

/// [`WorkspaceGateway`] over the git command line and the file system.
#[derive(Debug)]
pub struct GitWorkspaces {
    git: Git,
    fs: Box<dyn WorkspaceFs>,
}

impl GitWorkspaces {
    /// `path` is the `PATH` value of the launch and `launch_env` its whole environment (research
    /// W-02, W-03); git is not looked up here.
    pub fn new(
        path: Option<OsString>,
        launch_env: &[(OsString, OsString)],
        runner: Box<dyn ProcessRunner>,
        fs: Box<dyn WorkspaceFs>,
    ) -> Self {
        Self {
            git: Git::new(path, launch_env, runner),
            fs,
        }
    }

    /// The production gateway: real processes and the real file system.
    pub fn system(path: Option<OsString>, launch_env: &[(OsString, OsString)]) -> Self {
        Self::new(
            path,
            launch_env,
            Box::new(StdProcessRunner::new()),
            Box::new(StdWorkspaceFs),
        )
    }
}

impl WorkspaceGateway for GitWorkspaces {
    fn availability(&self, project: &Path) -> Availability {
        check_availability(&self.git, project)
    }

    fn has_uncommitted(&self, project: &Path) -> Result<bool, String> {
        self.git.changed(project).map(|changed| changed > 0)
    }

    fn create(&self, plan: &CreatePlan) -> Result<(Workspace, Ledger), CreateError> {
        create::create(&self.git, self.fs.as_ref(), plan)
    }

    fn rollback(&self, ledger: &Ledger) -> RollbackReport {
        create::rollback(&self.git, self.fs.as_ref(), ledger)
    }

    fn inspect(&self, project: &Path, workspace: &Workspace) -> Inspection {
        inspect::inspect(&self.git, self.fs.as_ref(), project, workspace)
    }

    fn remove(&self, project: &Path, workspace: &Workspace, force: bool) -> RemovalReport {
        remove::remove(&self.git, self.fs.as_ref(), project, workspace, force)
    }
}

/// The checks of research W-04, in order; the first that fails is the answer: git is found, the
/// repository's top folder is `project` itself, a commit is checked out, `project` has a parent.
fn check_availability(git: &Git, project: &Path) -> Availability {
    if git.executable().is_none() {
        return Availability::Unavailable(Unavailable::GitMissing);
    }
    let top = git
        .run(&GitOp::TopLevel { project })
        .ok()
        .filter(|output| output.status.success())
        .map(|output| output.stdout);
    let is_top = top.as_deref().is_some_and(|printed| {
        same_directory(
            Path::new(printed.strip_suffix('\n').unwrap_or(printed)),
            project,
        )
    });
    if !is_top {
        return Availability::Unavailable(Unavailable::NotTopFolder);
    }
    let Ok(base) = git.head(project) else {
        return Availability::Unavailable(Unavailable::NoCommits);
    };
    if workspace_root(project).is_none() {
        return Availability::Unavailable(Unavailable::NoParent);
    }
    Availability::Available { base }
}

#[cfg(test)]
pub mod fake;

#[cfg(test)]
mod tests {
    use super::*;

    const SHA1: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";

    #[test]
    fn paths_and_branch_are_derived_from_the_project_path_and_the_typed_name() {
        let project = Path::new("/home/dev/Code/My-Api");
        assert_eq!(
            workspace_root(project),
            Some(PathBuf::from("/home/dev/Code/My-Api-oxherd"))
        );
        assert_eq!(
            workspace_path(project, "Fix-Login"),
            Some(PathBuf::from("/home/dev/Code/My-Api-oxherd/Fix-Login"))
        );
        assert_eq!(branch_name("Fix-Login"), "oxherd/Fix-Login");
    }

    #[test]
    fn a_path_without_a_parent_has_no_workspace_root() {
        assert_eq!(workspace_root(Path::new("/")), None);
        assert_eq!(workspace_path(Path::new("/"), "a"), None);
    }

    #[test]
    fn a_top_level_folder_has_the_filesystem_root_as_parent() {
        assert_eq!(
            workspace_path(Path::new("/api"), "a"),
            Some(PathBuf::from("/api-oxherd/a"))
        );
    }

    fn workspace() -> Workspace {
        Workspace {
            path: PathBuf::from("/home/dev/api-oxherd/fix-login"),
            branch: "oxherd/fix-login".to_string(),
            base: ObjectId::parse(SHA1).unwrap(),
            removed: false,
        }
    }

    #[test]
    fn matches_is_true_when_path_and_branch_are_the_derived_values() {
        assert!(workspace().matches(Path::new("/home/dev/api"), "fix-login"));
    }

    #[test]
    fn matches_is_false_per_field() {
        let project = Path::new("/home/dev/api");
        let wrong_path = Workspace {
            path: PathBuf::from("/home/dev/api-oxherd/other"),
            ..workspace()
        };
        let wrong_branch = Workspace {
            branch: "oxherd/Fix-Login".to_string(),
            ..workspace()
        };
        assert!(!wrong_path.matches(project, "fix-login"));
        assert!(!wrong_branch.matches(project, "fix-login"));
        assert!(!workspace().matches(Path::new("/home/dev/api2"), "fix-login"));
        assert!(!workspace().matches(Path::new("/"), "fix-login"));
    }

    #[test]
    fn an_object_id_is_40_or_64_lower_case_hex_characters() {
        let sha256 = "a".repeat(64);
        assert_eq!(ObjectId::parse(SHA1).unwrap().as_str(), SHA1);
        assert_eq!(ObjectId::parse(&sha256).unwrap().to_string(), sha256);
        for refused in [
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(40),
            "g".repeat(40),
            String::new(),
            format!("{} ", "a".repeat(39)),
        ] {
            assert_eq!(ObjectId::parse(&refused), None, "{refused:?}");
        }
    }

    #[test]
    fn every_unavailable_variant_has_its_reason_line() {
        let path = Path::new("/home/dev/api");
        assert_eq!(
            Unavailable::GitMissing.reason_line(path),
            "Isolation unavailable: git was not found on the search path."
        );
        assert_eq!(
            Unavailable::NotTopFolder.reason_line(path),
            "Isolation unavailable: /home/dev/api is not the top folder of a git repository."
        );
        assert_eq!(
            Unavailable::NoCommits.reason_line(path),
            "Isolation unavailable: the repository has no commits yet."
        );
        assert_eq!(
            Unavailable::NoParent.reason_line(Path::new("/")),
            "Isolation unavailable: / has no parent folder for the workspace folder."
        );
    }

    // ---- the gateway ----

    use super::fake::{Answer, FakeGitDir, ScriptedGitRunner};
    use std::os::unix::fs::symlink;

    fn gateway(dir: &FakeGitDir, answers: Vec<Answer>) -> (GitWorkspaces, ScriptedGitRunner) {
        let runner = ScriptedGitRunner::new(answers);
        (
            GitWorkspaces::new(
                Some(dir.path()),
                &[],
                Box::new(runner.clone()),
                Box::new(StdWorkspaceFs),
            ),
            runner,
        )
    }

    /// A project folder `<tmp>/api`, with `<tmp>` already canonical.
    fn project() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let project = std::fs::canonicalize(tmp.path()).unwrap().join("api");
        std::fs::create_dir(&project).unwrap();
        (tmp, project)
    }

    fn top(path: &Path) -> Answer {
        Answer::ok(&format!("{}\n", path.display()))
    }

    fn head() -> Answer {
        Answer::ok(&format!("{SHA1}\n"))
    }

    #[test]
    fn a_repository_with_a_commit_is_available_at_its_checked_out_commit() {
        let (_tmp, project) = project();
        let dir = FakeGitDir::new();
        let (gateway, runner) = gateway(&dir, vec![top(&project), head()]);
        assert_eq!(
            gateway.availability(&project),
            Availability::Available {
                base: ObjectId::parse(SHA1).unwrap()
            }
        );
        let calls = runner.calls();
        assert_eq!(calls[0][2..], ["rev-parse", "--show-toplevel"]);
        assert_eq!(
            calls[1][2..],
            ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]
        );
    }

    fn unavailable(answers: Vec<Answer>, project: &Path) -> (Availability, usize) {
        let dir = FakeGitDir::new();
        let (gateway, runner) = gateway(&dir, answers);
        let found = gateway.availability(project);
        (found, runner.calls().len())
    }

    #[test]
    fn git_missing_is_the_first_reason_and_runs_nothing() {
        let (_tmp, project) = project();
        let dir = FakeGitDir::new();
        dir.remove_git();
        let (gateway, runner) = gateway(&dir, Vec::new());
        assert_eq!(
            gateway.availability(&project),
            Availability::Unavailable(Unavailable::GitMissing)
        );
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn a_failing_top_level_or_another_folder_is_not_the_top_folder_and_stops_there() {
        let (_tmp, project) = project();
        let not_top = Availability::Unavailable(Unavailable::NotTopFolder);
        assert_eq!(
            unavailable(
                vec![Answer::exits(128, "", "fatal: not a git repository\n")],
                &project
            ),
            (not_top.clone(), 1)
        );
        // A repository whose top folder is above the project (a subdirectory project).
        let parent = project.parent().unwrap().to_path_buf();
        assert_eq!(
            unavailable(vec![top(&parent), head()], &project),
            (not_top.clone(), 1)
        );
        // A path that does not exist, or an empty answer.
        assert_eq!(
            unavailable(vec![top(&project.join("gone")), head()], &project),
            (not_top.clone(), 1)
        );
        assert_eq!(
            unavailable(vec![Answer::ok("")], &project),
            (not_top.clone(), 1)
        );
        assert_eq!(unavailable(vec![Answer::TimedOut], &project), (not_top, 1));
    }

    #[test]
    fn no_commit_is_the_third_reason_and_comes_before_no_parent() {
        let (_tmp, project) = project();
        let none = Availability::Unavailable(Unavailable::NoCommits);
        assert_eq!(
            unavailable(vec![top(&project), Answer::exits(1, "", "")], &project),
            (none.clone(), 2)
        );
        assert_eq!(
            unavailable(
                vec![top(Path::new("/")), Answer::exits(1, "", "")],
                Path::new("/")
            ),
            (none, 2)
        );
        // An answer that is not an object id is no commit either.
        assert_eq!(
            unavailable(vec![top(&project), Answer::ok("HEAD\n")], &project).0,
            Availability::Unavailable(Unavailable::NoCommits)
        );
    }

    #[test]
    fn a_top_folder_without_a_parent_has_no_place_for_the_workspace_folder() {
        assert_eq!(
            unavailable(vec![top(Path::new("/")), head()], Path::new("/")),
            (Availability::Unavailable(Unavailable::NoParent), 2)
        );
    }

    #[test]
    fn a_symlinked_project_directory_equals_its_top_level() {
        let (tmp, project) = project();
        let link = project.parent().unwrap().join("link");
        symlink(&project, &link).unwrap();
        let dir = FakeGitDir::new();
        let (gateway, _) = gateway(&dir, vec![top(&project), head()]);
        assert!(matches!(
            gateway.availability(&link),
            Availability::Available { .. }
        ));
        drop(tmp);
    }

    #[test]
    fn git_removed_between_two_calls_is_seen_by_the_second() {
        let (_tmp, project) = project();
        let dir = FakeGitDir::new();
        let (gateway, _) = gateway(&dir, vec![top(&project), head()]);
        assert!(matches!(
            gateway.availability(&project),
            Availability::Available { .. }
        ));
        dir.remove_git();
        assert_eq!(
            gateway.availability(&project),
            Availability::Unavailable(Unavailable::GitMissing)
        );
        dir.install_git();
    }

    #[test]
    fn has_uncommitted_is_true_when_a_path_changed_false_when_clean_and_the_text_on_failure() {
        let (_tmp, project) = project();
        let dir = FakeGitDir::new();
        let (gateway, runner) = gateway(
            &dir,
            vec![
                Answer::ok("1 .M N... 100644 100644 100644 aaaa bbbb m\0"),
                Answer::ok(""),
                Answer::exits(128, "", "fatal: index file corrupt\n"),
            ],
        );
        assert_eq!(gateway.has_uncommitted(&project), Ok(true));
        assert_eq!(gateway.has_uncommitted(&project), Ok(false));
        assert_eq!(
            gateway.has_uncommitted(&project),
            Err("fatal: index file corrupt".to_string())
        );
        assert_eq!(runner.calls()[0][2], "--no-optional-locks");
    }
}
