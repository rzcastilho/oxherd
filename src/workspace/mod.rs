//! Isolated workspaces: the git worktree and branch of a session, and the gateway to git.

pub mod collision;
pub mod create;
pub mod fs;
pub mod git;
pub mod inspect;
pub mod parse;
pub mod remove;
mod sha256;

use std::ffi::OsString;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use crate::process::{ProcessRunner, StdProcessRunner};

pub use create::{CreateError, CreatePlan, CreateStep, Ledger, RollbackReport};
pub use inspect::Inspection;
pub use remove::{Remaining, RemovalReport};

use fs::{StdWorkspaceFs, WorkspaceFs, same_directory};
use git::{Git, GitOp};

/// The suffix of the shared folder that holds every workspace of a project in the earlier layout.
const LEGACY_ROOT_SUFFIX: &str = "-oxherd";
/// The prefix of the branch of every workspace.
const BRANCH_PREFIX: &str = "oxherd/";

/// The isolated copy of the project for one session (data-model.md `Workspace`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// `Workspace.path`: `<worktrees>/<project folder name>-<hash>/<session name>`, or in the
    /// earlier layout `<parent of project>/<project folder name>-oxherd/<session name>`. Read as
    /// saved, never rebuilt.
    pub path: PathBuf,
    /// `Workspace.branch`: `oxherd/<session name>-<hash>`, or in the earlier layout
    /// `oxherd/<session name>`. Read as saved, never rebuilt.
    pub branch: String,
    /// `Workspace.base`: the commit the branch started at.
    pub base: ObjectId,
    /// `Workspace.removed`: `true` only after the automatic removal succeeded.
    pub removed: bool,
}

impl Workspace {
    /// Whether path and branch are exactly one of the two layouts that `project_path` and session
    /// `name` derive (`Workspace.path`, `Workspace.branch`); see [`layout_matches`].
    pub fn matches(&self, worktrees: &Path, project_path: &Path, name: &str) -> bool {
        layout_matches(&self.path, &self.branch, worktrees, project_path, name)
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

/// The 8-character lower-case hexadecimal identifier of a project path (data-model.md
/// `ProjectHash`): the first 4 bytes of the SHA-256 of the lower-cased path. It tells apart two
/// folders or clones of one repository that share a final folder name and a session name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectHash(String);

impl ProjectHash {
    /// The hash of `project`, the saved `Project.path`.
    pub fn of(project: &Path) -> Self {
        let digest = sha256::digest(project.to_string_lossy().to_lowercase().as_bytes());
        Self(
            digest
                .iter()
                .take(4)
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }
}

impl std::fmt::Display for ProjectHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `<final component of project>` of `project`, or empty for `/`.
fn folder_name(project: &Path) -> OsString {
    project.file_name().map(OsString::from).unwrap_or_default()
}

/// `<worktrees>/<final component of project>-<hash>`: the folder of the worktrees of a project.
pub fn project_folder(worktrees: &Path, project: &Path) -> PathBuf {
    let mut folder = folder_name(project);
    folder.push(format!("-{}", ProjectHash::of(project)));
    worktrees.join(folder)
}

/// `project_folder(..)/<name>`.
pub fn worktree_path(worktrees: &Path, project: &Path, name: &str) -> PathBuf {
    project_folder(worktrees, project).join(name)
}

/// `oxherd/<name>-<hash>`, in the typed case of the name. The only place that formats a branch.
pub fn branch_name(name: &str, hash: &ProjectHash) -> String {
    format!("{BRANCH_PREFIX}{name}-{hash}")
}

/// The path of a session of the earlier layout: `<parent>/<final component>-oxherd/<name>`; `None`
/// when the project has no parent or no final component.
fn legacy_path(project: &Path, name: &str) -> Option<PathBuf> {
    let parent = project.parent()?;
    let mut dirname: OsString = project.file_name()?.to_owned();
    dirname.push(LEGACY_ROOT_SUFFIX);
    Some(parent.join(dirname).join(name))
}

/// The branch of a session of the earlier layout: `oxherd/<name>`.
fn legacy_branch(name: &str) -> String {
    format!("{BRANCH_PREFIX}{name}")
}

/// Whether `path` and `branch` are, as exact text, the workspace of session `name` of `project`
/// in the current layout or in the earlier one (contracts/state-store.md §2). A record that
/// mixes the two, or names anything else, matches neither. Load validation uses it.
pub fn layout_matches(
    path: &Path,
    branch: &str,
    worktrees: &Path,
    project: &Path,
    name: &str,
) -> bool {
    let current = worktree_path(worktrees, project, name);
    if path.as_os_str() == current.as_os_str()
        && branch == branch_name(name, &ProjectHash::of(project))
    {
        return true;
    }
    legacy_path(project, name).is_some_and(|earlier| path.as_os_str() == earlier.as_os_str())
        && branch == legacy_branch(name)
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
/// repository's top folder is `project` itself, a commit is checked out.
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
    Availability::Available { base }
}

#[cfg(test)]
pub mod fake;

#[cfg(test)]
mod tests {
    use super::*;

    const SHA1: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";

    #[test]
    fn project_hash_reference_values() {
        for (project, hash) in [
            ("/work/app", "70467eff"),
            ("/Work/App", "70467eff"),
            ("/home/dev/code/api", "46dad666"),
        ] {
            assert_eq!(ProjectHash::of(Path::new(project)).to_string(), hash);
        }
        for project in ["/", "/a", "/Ärger/ÖL", "/work/app with spaces", "/x/y/z"] {
            let hash = ProjectHash::of(Path::new(project)).to_string();
            assert_eq!(hash.len(), 8, "{project}");
            assert!(
                hash.bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                "{project}: {hash}"
            );
        }
    }

    const WORKTREES: &str = "/home/u/.oxherd/worktrees";

    #[test]
    fn the_builders_give_the_names_of_contracts_workspace_naming_section_2() {
        let worktrees = Path::new(WORKTREES);
        let project = Path::new("/work/app");
        let hash = ProjectHash::of(project);
        assert_eq!(
            project_folder(worktrees, project),
            PathBuf::from("/home/u/.oxherd/worktrees/app-70467eff")
        );
        assert_eq!(
            worktree_path(worktrees, project, "Fix-Login"),
            PathBuf::from("/home/u/.oxherd/worktrees/app-70467eff/Fix-Login")
        );
        // The session name keeps its typed case; the hash is lower-case.
        assert_eq!(branch_name("Fix-Login", &hash), "oxherd/Fix-Login-70467eff");
    }

    #[test]
    fn a_project_at_the_filesystem_root_has_a_folder_that_starts_with_the_hash_separator() {
        let worktrees = Path::new(WORKTREES);
        let root = Path::new("/");
        let hash = ProjectHash::of(root);
        assert_eq!(
            project_folder(worktrees, root),
            worktrees.join(format!("-{hash}"))
        );
        assert_eq!(
            worktree_path(worktrees, root, "a"),
            worktrees.join(format!("-{hash}")).join("a")
        );
    }

    fn workspace() -> Workspace {
        Workspace {
            path: PathBuf::from("/home/u/.oxherd/worktrees/app-70467eff/fix-login"),
            branch: "oxherd/fix-login-70467eff".to_string(),
            base: ObjectId::parse(SHA1).unwrap(),
            removed: false,
        }
    }

    fn matches(path: &str, branch: &str) -> bool {
        layout_matches(
            Path::new(path),
            branch,
            Path::new(WORKTREES),
            Path::new("/work/app"),
            "fix-login",
        )
    }

    // data-model.md `Workspace.path` and `Workspace.branch`; the rows of contracts/state-store.md §4.
    #[test]
    fn layout_matches_the_current_layout() {
        assert!(matches(
            "/home/u/.oxherd/worktrees/app-70467eff/fix-login",
            "oxherd/fix-login-70467eff"
        ));
    }

    #[test]
    fn layout_matches_the_earlier_layout() {
        assert!(matches("/work/app-oxherd/fix-login", "oxherd/fix-login"));
    }

    #[test]
    fn layout_matches_no_mixed_record() {
        assert!(!matches(
            "/work/app-oxherd/fix-login",
            "oxherd/fix-login-70467eff"
        ));
        assert!(!matches(
            "/home/u/.oxherd/worktrees/app-70467eff/fix-login",
            "oxherd/fix-login"
        ));
    }

    #[test]
    fn layout_matches_no_foreign_record() {
        assert!(!matches(
            "/home/u/.oxherd/worktrees/app-70467eff/fix-login",
            "oxherd/other-70467eff"
        ));
        assert!(!matches("/elsewhere/fix-login", "oxherd/fix-login"));
    }

    #[test]
    fn layout_matches_nothing_written_under_another_home_text() {
        assert!(!matches(
            "/home/link/.oxherd/worktrees/app-70467eff/fix-login",
            "oxherd/fix-login-70467eff"
        ));
    }

    #[test]
    fn layout_matches_compares_exact_text() {
        assert!(!matches(
            "/home/u/.oxherd/worktrees/app-70467eff/fix-login/",
            "oxherd/fix-login-70467eff"
        ));
        assert!(!matches(
            "/home/u/.oxherd/worktrees/app-70467eff/Fix-Login",
            "oxherd/fix-login-70467eff"
        ));
        assert!(!matches(
            "/home/u/.oxherd/worktrees/app-70467EFF/fix-login",
            "oxherd/fix-login-70467EFF"
        ));
    }

    #[test]
    fn the_earlier_layout_needs_a_parent_and_a_final_component() {
        let worktrees = Path::new(WORKTREES);
        assert!(!layout_matches(
            Path::new("-oxherd/a"),
            "oxherd/a",
            worktrees,
            Path::new("/"),
            "a"
        ));
    }

    #[test]
    fn workspace_matches_delegates_to_the_layout_check() {
        let worktrees = Path::new(WORKTREES);
        let project = Path::new("/work/app");
        assert!(workspace().matches(worktrees, project, "fix-login"));
        assert!(!workspace().matches(worktrees, project, "other"));
        assert!(!workspace().matches(worktrees, Path::new("/work/app2"), "fix-login"));
        let legacy = Workspace {
            path: PathBuf::from("/work/app-oxherd/fix-login"),
            branch: "oxherd/fix-login".to_string(),
            ..workspace()
        };
        assert!(legacy.matches(worktrees, project, "fix-login"));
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
    fn no_commit_is_the_third_reason() {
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

    // FR-007: the worktrees live under the home folder, so a project needs no parent folder.
    #[test]
    fn a_repository_at_the_filesystem_root_is_available() {
        assert_eq!(
            unavailable(vec![top(Path::new("/")), head()], Path::new("/")),
            (
                Availability::Available {
                    base: ObjectId::parse(SHA1).unwrap()
                },
                2
            )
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
