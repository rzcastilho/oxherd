//! Creation of a workspace, all or nothing: every effect is recorded in a ledger as it happens
//! and a failure undoes exactly what this attempt made (research W-06, W-07).

use std::path::{Path, PathBuf};

use super::collision::{Registered, canonical_matches, find_collision};
use super::fs::{EntryKind, WorkspaceFs};
use super::git::{Git, GitOp};
use super::remove::Remaining;
use super::{
    Availability, ObjectId, ProjectHash, Workspace, branch_name, check_availability,
    project_folder, worktree_path,
};

/// What to create: a workspace named `name` for the project at `project`, under the worktrees
/// root `worktrees` (`StateLocation.worktrees`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePlan {
    pub project: PathBuf,
    pub name: String,
    pub worktrees: PathBuf,
}

/// What an attempt has made so far, and what it needs to undo it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ledger {
    pub project: PathBuf,
    pub name: String,
    /// The worktrees root, `~/.oxherd/worktrees`. It is made on demand.
    pub worktrees: PathBuf,
    /// This attempt created the worktrees root.
    pub worktrees_created: bool,
    /// `<worktrees>/<dirname>-<hash>`: the folder of the project.
    pub root: PathBuf,
    /// `<root>/<name>`.
    pub target: PathBuf,
    /// `oxherd/<name>-<hash>`, computed once here and used by every later step.
    pub branch: String,
    /// This attempt created the project folder.
    pub root_created: bool,
    /// The target folder existed before the worktree was added. `true` until proven otherwise, so
    /// that nothing is deleted on a guess.
    pub target_existed: bool,
    pub branch_created: bool,
    pub worktree_added: bool,
}

impl Ledger {
    /// The ledger of an attempt that has made nothing yet. The only place that computes the hash,
    /// the folders, and the branch of a new workspace.
    pub fn for_plan(plan: &CreatePlan) -> Self {
        Self {
            project: plan.project.clone(),
            name: plan.name.clone(),
            worktrees: plan.worktrees.clone(),
            worktrees_created: false,
            root: project_folder(&plan.worktrees, &plan.project),
            target: worktree_path(&plan.worktrees, &plan.project, &plan.name),
            branch: branch_name(&plan.name, &ProjectHash::of(&plan.project)),
            root_created: false,
            target_existed: true,
            branch_created: false,
            worktree_added: false,
        }
    }
}

/// The step that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateStep {
    Availability,
    Collision,
    ProjectFolder,
    Branch,
    Worktree,
}

/// What a rollback could not undo; empty means the repository and the folders are as they were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RollbackReport {
    pub remaining: Vec<Remaining>,
}

impl RollbackReport {
    pub fn is_clean(&self) -> bool {
        self.remaining.is_empty()
    }
}

/// A creation that failed, after its rollback ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateError {
    pub step: CreateStep,
    /// The `<what failed>` clause of FR-009.
    pub what: String,
    /// The verbatim git or OS text; `None` for a pre-check collision.
    pub detail: Option<String>,
    /// Boxed so that the error stays small in a `Result`.
    pub ledger: Box<Ledger>,
    pub rollback: RollbackReport,
}

/// The failure of one step, before its rollback.
struct StepFailure {
    step: CreateStep,
    what: String,
    detail: Option<String>,
}

impl StepFailure {
    fn new(step: CreateStep, what: impl Into<String>, detail: Option<String>) -> Self {
        Self {
            step,
            what: what.into(),
            detail,
        }
    }
}

/// Creates branch `oxherd/<name>-<hash>` at the commit checked out in the project and a worktree
/// for it, in the order availability, collision pre-check, project folder, branch, worktree. A failure
/// rolls back what was made and returns the error with the ledger and the rollback's result.
pub fn create(
    git: &Git,
    fs: &dyn WorkspaceFs,
    plan: &CreatePlan,
) -> Result<(Workspace, Ledger), CreateError> {
    let mut ledger = Ledger::for_plan(plan);
    match attempt(git, fs, plan, &mut ledger) {
        Ok(base) => {
            let workspace = Workspace {
                path: ledger.target.clone(),
                branch: ledger.branch.clone(),
                base,
                removed: false,
            };
            Ok((workspace, ledger))
        }
        Err(failure) => {
            let rollback = rollback(git, fs, &ledger);
            Err(CreateError {
                step: failure.step,
                what: failure.what,
                detail: failure.detail,
                ledger: Box::new(ledger),
                rollback,
            })
        }
    }
}

fn attempt(
    git: &Git,
    fs: &dyn WorkspaceFs,
    plan: &CreatePlan,
    ledger: &mut Ledger,
) -> Result<ObjectId, StepFailure> {
    use CreateStep::{
        Availability as AvailabilityStep, Branch, Collision, ProjectFolder, Worktree,
    };
    let project = plan.project.as_path();

    let base = match check_availability(git, project) {
        Availability::Available { base } => base,
        Availability::Unavailable(reason) => {
            let line = reason.reason_line(project);
            let line = line
                .strip_prefix("Isolation unavailable: ")
                .unwrap_or(&line);
            let line = line.strip_suffix('.').unwrap_or(line);
            return Err(StepFailure::new(
                AvailabilityStep,
                format!("isolation is no longer available ({line})"),
                None,
            ));
        }
    };

    let worktrees_root = ledger.worktrees.clone();
    let root = ledger.root.clone();
    let target = ledger.target.clone();
    let branch = ledger.branch.clone();
    let unreadable = |detail: String| {
        StepFailure::new(Collision, "the repository could not be read", Some(detail))
    };
    let folder_unreadable = |path: &Path, error: std::io::Error| {
        StepFailure::new(
            Collision,
            format!("the folder {} could not be read", path.display()),
            Some(error.to_string()),
        )
    };
    let branches = git.branches(project).map_err(unreadable)?;
    let worktrees: Vec<Registered> = git
        .worktrees(project)
        .map_err(unreadable)?
        .into_iter()
        .map(|record| Registered {
            canonical: fs.canonical_location(&record.path),
            listed: record.path,
        })
        .collect();
    let root_state = fs
        .entry_kind(&root)
        .map_err(|error| folder_unreadable(&root, error))?;
    let worktrees_state = fs
        .entry_kind(&worktrees_root)
        .map_err(|error| folder_unreadable(&worktrees_root, error))?;
    // The worktrees root is empty while it is absent: rule 4 then has nothing to check.
    let parent_entries = match worktrees_state {
        EntryKind::Absent => Vec::new(),
        _ => fs
            .entries(&worktrees_root)
            .map_err(|error| folder_unreadable(&worktrees_root, error))?,
    };
    let entries = if root_state == EntryKind::Folder {
        fs.entries(&root)
            .map_err(|error| folder_unreadable(&root, error))?
    } else {
        Vec::new()
    };
    if let Some(what) = find_collision(
        &plan.name,
        &branch,
        &branches,
        &worktrees,
        root_state,
        &parent_entries,
        &entries,
        &fs.canonical_location(&target),
    ) {
        return Err(StepFailure::new(Collision, what, None));
    }

    // `~/.oxherd` exists from launch, so each folder is one level and is recorded when made.
    let make = |path: &Path| {
        fs.create_dir(path).map_err(|error| {
            StepFailure::new(
                ProjectFolder,
                format!("the folder {} could not be created", path.display()),
                Some(error.to_string()),
            )
        })
    };
    if worktrees_state == EntryKind::Absent {
        make(&worktrees_root)?;
        ledger.worktrees_created = true;
    }
    if root_state == EntryKind::Absent {
        make(&root)?;
        ledger.root_created = true;
    }

    git.run_ok(&GitOp::CreateBranch {
        project,
        branch: &branch,
        base: &base,
    })
    .map_err(|detail| {
        StepFailure::new(
            Branch,
            format!("the branch {branch} could not be created"),
            Some(detail),
        )
    })?;
    ledger.branch_created = true;

    // Whatever cannot be read counts as "was there": rollback then leaves the folder alone.
    ledger.target_existed = !matches!(fs.entry_kind(&target), Ok(EntryKind::Absent));
    git.run_ok(&GitOp::AddWorktree {
        project,
        worktree: &target,
        branch: &branch,
    })
    .map_err(|detail| {
        StepFailure::new(
            Worktree,
            format!("the worktree {} could not be created", target.display()),
            Some(detail),
        )
    })?;
    ledger.worktree_added = true;
    Ok(base)
}

/// Undoes what `ledger` says an attempt made, in reverse order: the worktree, a partial folder,
/// the branch, the project folder, the worktrees root. Every step is attempted even after an earlier one failed; each
/// failure is reported with its verbatim text.
pub fn rollback(git: &Git, fs: &dyn WorkspaceFs, ledger: &Ledger) -> RollbackReport {
    let mut remaining = Vec::new();
    let project = ledger.project.as_path();
    let target = ledger.target.as_path();

    // 1. The worktree. Only a branch that was created can have had a worktree added for it.
    if ledger.branch_created {
        let record = match git.worktrees(project) {
            Ok(records) => {
                let wanted = fs.canonical_location(target);
                records
                    .into_iter()
                    .find(|record| canonical_matches(&fs.canonical_location(&record.path), &wanted))
                    .map(|record| record.path)
            }
            Err(detail) => {
                remaining.push(Remaining::Folder {
                    path: target.to_path_buf(),
                    detail,
                });
                None
            }
        };
        let path = record.or_else(|| ledger.worktree_added.then(|| target.to_path_buf()));
        if let Some(path) = path
            && let Err(detail) = git.run_ok(&GitOp::RemoveWorktree {
                project,
                worktree: &path,
                force: true,
            })
        {
            remaining.push(Remaining::Folder { path, detail });
        }
    }

    // 2. A folder git left behind, only when this attempt made it.
    if !ledger.target_existed
        && !matches!(fs.entry_kind(target), Ok(EntryKind::Absent))
        && let Err(error) = fs.remove_created_tree(target)
    {
        remaining.push(Remaining::Folder {
            path: target.to_path_buf(),
            detail: error.to_string(),
        });
    }

    // 3. The branch.
    if ledger.branch_created
        && let Err(detail) = git.run_ok(&GitOp::DeleteBranch {
            project,
            branch: &ledger.branch,
        })
    {
        remaining.push(Remaining::Branch {
            name: ledger.branch.clone(),
            checked_out_at: None,
            detail,
        });
    }

    // 4. The project folder, only when this attempt made it.
    if ledger.root_created
        && let Err(error) = fs.remove_empty_dir(&ledger.root)
    {
        remaining.push(Remaining::Folder {
            path: ledger.root.clone(),
            detail: error.to_string(),
        });
    }

    // 5. The worktrees root, only when this attempt made it.
    if ledger.worktrees_created
        && let Err(error) = fs.remove_empty_dir(&ledger.worktrees)
    {
        remaining.push(Remaining::Folder {
            path: ledger.worktrees.clone(),
            detail: error.to_string(),
        });
    }

    RollbackReport { remaining }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fake::{Answer, FakeGitDir, FaultyFs, FsCall, ScriptedGitRunner};
    use crate::workspace::fs::StdWorkspaceFs;
    use crate::workspace::{ProjectHash, project_folder};
    use std::ffi::OsString;
    use std::io::ErrorKind;

    const BASE: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";
    const FULL: &str = "fatal: could not write: No space left on device";

    struct Setup {
        git_dir: FakeGitDir,
        _tmp: tempfile::TempDir,
        real: PathBuf,
        plan: CreatePlan,
    }

    impl Setup {
        /// The worktrees root; it does not exist until a creation makes it.
        fn worktrees(&self) -> &Path {
            &self.plan.worktrees
        }

        /// The folder of the project under the worktrees root.
        fn folder(&self) -> PathBuf {
            project_folder(self.worktrees(), &self.plan.project)
        }

        /// The folder of the project in the worktrees root, in capital letters.
        fn folder_upper(&self) -> PathBuf {
            let name = self
                .folder()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_uppercase();
            self.worktrees().join(name)
        }

        /// The branch of session `fix`.
        fn branch(&self) -> String {
            branch_name("fix", &ProjectHash::of(&self.plan.project))
        }
    }

    /// An existing project `<tmp>/api` and an existing `<tmp>/.oxherd` (as after a launch); the
    /// worktrees root `<tmp>/.oxherd/worktrees` does not exist yet.
    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir(real.join("api")).unwrap();
        std::fs::create_dir(real.join(".oxherd")).unwrap();
        Setup {
            git_dir: FakeGitDir::new(),
            plan: CreatePlan {
                project: real.join("api"),
                name: "fix".to_string(),
                worktrees: real.join(".oxherd").join("worktrees"),
            },
            real,
            _tmp: tmp,
        }
    }

    fn git_for(setup: &Setup, answers: Vec<Answer>) -> (Git, ScriptedGitRunner) {
        let runner = ScriptedGitRunner::new(answers);
        (
            Git::new(
                Some(setup.git_dir.path()),
                &Vec::<(OsString, OsString)>::new(),
                Box::new(runner.clone()),
            ),
            runner,
        )
    }

    /// The two availability answers of a repository whose top folder is the project.
    fn available(setup: &Setup) -> Vec<Answer> {
        vec![
            Answer::ok(&format!("{}\n", setup.plan.project.display())),
            Answer::ok(&format!("{BASE}\n")),
        ]
    }

    fn branches(listed: &[&str]) -> Answer {
        Answer::ok(
            &listed
                .iter()
                .map(|name| format!("{BASE} refs/heads/{name}\n"))
                .collect::<String>(),
        )
    }

    fn worktree_record(path: &Path, branch: Option<&str>) -> String {
        let branch = branch.map_or(String::new(), |branch| format!("branch {branch}\0"));
        format!("worktree {}\0HEAD {BASE}\0{branch}\0", path.display())
    }

    /// The git subcommands of every call, without the `-C <dir>` prefix.
    fn subcommands(runner: &ScriptedGitRunner) -> Vec<String> {
        runner
            .calls()
            .iter()
            .map(|call| call[2..].join(" "))
            .collect()
    }

    /// The answers of a creation up to and including the worktree step, then `rest`.
    fn script(setup: &Setup, rest: Vec<Answer>) -> Vec<Answer> {
        let mut answers = available(setup);
        answers.push(branches(&["main"]));
        answers.push(Answer::ok(&worktree_record(
            &setup.plan.project,
            Some("refs/heads/main"),
        )));
        answers.extend(rest);
        answers
    }

    fn fail() -> Answer {
        Answer::exits(128, "", &format!("{FULL}\n"))
    }

    #[test]
    fn a_creation_runs_the_steps_in_order_and_returns_the_workspace_and_the_ledger() {
        let setup = setup();
        let (git, runner) = git_for(&setup, script(&setup, vec![Answer::ok(""), Answer::ok("")]));
        let (workspace, ledger) = create(&git, &StdWorkspaceFs, &setup.plan).unwrap();
        let folder = setup.folder();
        let branch = setup.branch();
        assert_eq!(
            workspace,
            Workspace {
                path: folder.join("fix"),
                branch: branch.clone(),
                base: ObjectId::parse(BASE).unwrap(),
                removed: false,
            }
        );
        assert!(folder.is_dir());
        assert!(ledger.worktrees_created && ledger.root_created);
        assert!(ledger.branch_created && ledger.worktree_added);
        assert!(!ledger.target_existed);
        let calls = subcommands(&runner);
        assert_eq!(calls[4], format!("branch --no-track {branch} {BASE}"));
        assert_eq!(
            calls[5],
            format!("worktree add {} {branch}", folder.join("fix").display())
        );
        assert_eq!(calls.len(), 6);
    }

    // data-model.md `Ledger.worktrees`, `Ledger.root`, `Ledger.target`, `Ledger.branch`.
    #[test]
    fn the_ledger_computes_branch_and_path_once_from_plan() {
        let plan = CreatePlan {
            project: PathBuf::from("/work/app"),
            name: "Fix-Login".to_string(),
            worktrees: PathBuf::from("/home/u/.oxherd/worktrees"),
        };
        let ledger = Ledger::for_plan(&plan);
        assert_eq!(ledger.worktrees, PathBuf::from("/home/u/.oxherd/worktrees"));
        assert_eq!(
            ledger.root,
            PathBuf::from("/home/u/.oxherd/worktrees/app-70467eff")
        );
        assert_eq!(
            ledger.target,
            PathBuf::from("/home/u/.oxherd/worktrees/app-70467eff/Fix-Login")
        );
        assert_eq!(ledger.branch, "oxherd/Fix-Login-70467eff");
        assert!(!ledger.worktrees_created && !ledger.root_created);
        assert!(ledger.target_existed && !ledger.branch_created && !ledger.worktree_added);
    }

    #[test]
    fn the_step_project_folder_creates_the_worktrees_root_then_the_project_folder() {
        let setup = setup();
        let (git, _) = git_for(&setup, script(&setup, vec![Answer::ok(""), Answer::ok("")]));
        let fs = FaultyFs::new();
        let (_, ledger) = create(&git, &fs, &setup.plan).unwrap();
        assert!(ledger.worktrees_created && ledger.root_created);
        assert_eq!(ledger.worktrees, setup.worktrees());
        assert_eq!(ledger.root, setup.folder());
        let made: Vec<String> = fs
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("create_dir"))
            .collect();
        assert_eq!(
            made,
            [
                format!("create_dir {}", setup.worktrees().display()),
                format!("create_dir {}", setup.folder().display()),
            ]
        );
    }

    #[test]
    fn the_workspace_holds_the_path_and_the_branch_of_the_ledger() {
        let setup = setup();
        let (git, _) = git_for(&setup, script(&setup, vec![Answer::ok(""), Answer::ok("")]));
        let (workspace, ledger) = create(&git, &StdWorkspaceFs, &setup.plan).unwrap();
        assert_eq!(workspace.path, ledger.target);
        assert_eq!(workspace.branch, ledger.branch);
        assert_eq!(workspace.path, setup.folder().join("fix"));
    }

    #[test]
    fn an_existing_worktrees_root_and_project_folder_are_used_and_not_recorded_as_made() {
        let setup = setup();
        std::fs::create_dir_all(setup.folder()).unwrap();
        let (git, _) = git_for(&setup, script(&setup, vec![Answer::ok(""), Answer::ok("")]));
        let (_, ledger) = create(&git, &StdWorkspaceFs, &setup.plan).unwrap();
        assert!(!ledger.worktrees_created && !ledger.root_created);
    }

    #[test]
    fn an_existing_project_folder_is_reused_and_never_removed() {
        let setup = setup();
        std::fs::create_dir_all(setup.folder()).unwrap();
        let answers = script(
            &setup,
            vec![Answer::ok(""), fail(), Answer::ok(""), Answer::ok("")],
        );
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Worktree);
        assert!(!error.ledger.root_created && !error.ledger.worktrees_created);
        assert!(setup.folder().is_dir());
    }

    #[test]
    fn availability_lost_before_the_confirm_stops_the_creation_with_the_reason() {
        let setup = setup();
        let (git, runner) = git_for(
            &setup,
            vec![Answer::exits(128, "", "fatal: not a git repository\n")],
        );
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Availability);
        assert_eq!(
            error.what,
            format!(
                "isolation is no longer available ({} is not the top folder of a git repository)",
                setup.plan.project.display()
            )
        );
        assert_eq!(error.detail, None);
        assert!(error.rollback.is_clean());
        assert_eq!(runner.calls().len(), 1);
    }

    #[test]
    fn git_missing_at_confirm_is_the_availability_failure() {
        let setup = setup();
        setup.git_dir.remove_git();
        let (git, _) = git_for(&setup, Vec::new());
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Availability);
        assert_eq!(
            error.what,
            "isolation is no longer available (git was not found on the search path)"
        );
    }

    #[test]
    fn a_failed_listing_in_the_pre_check_reports_the_repository_could_not_be_read() {
        let setup = setup();
        let mut answers = available(&setup);
        answers.push(Answer::exits(128, "", "fatal: bad ref\n"));
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(error.what, "the repository could not be read");
        assert_eq!(error.detail.as_deref(), Some("fatal: bad ref"));
        assert!(error.rollback.is_clean());

        let mut answers = available(&setup);
        answers.push(branches(&[]));
        answers.push(Answer::TimedOut);
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.what, "the repository could not be read");
        assert_eq!(
            error.detail.as_deref(),
            Some("git worktree did not finish within 30 seconds and was stopped.")
        );
    }

    #[test]
    fn a_collision_stops_before_any_write() {
        let setup = setup();
        let mut answers = available(&setup);
        let upper = setup.branch().to_uppercase().replace("OXHERD/", "oxherd/");
        answers.push(branches(&["main", &upper]));
        answers.push(Answer::ok(""));
        let (git, runner) = git_for(&setup, answers);
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(error.what, format!("branch {upper} already exists"));
        assert_eq!(error.detail, None);
        assert!(error.rollback.is_clean());
        assert!(!fs.calls().iter().any(|call| call.starts_with("create_dir")));
        assert!(!setup.worktrees().exists());
        assert_eq!(runner.calls().len(), 4);
    }

    #[test]
    fn a_worktrees_entry_that_differs_from_the_project_folder_only_by_case_is_a_collision() {
        let setup = setup();
        std::fs::create_dir_all(setup.folder_upper()).unwrap();
        // On a case-insensitive volume (macOS) the capital-letter folder is the project folder
        // itself, which rule 4 of `find_collision` accepts; the collision exists on a
        // case-sensitive one only.
        if setup.folder().exists() {
            eprintln!("skipped: the volume of the temp folder ignores letter case");
            return;
        }
        let (git, runner) = git_for(&setup, script(&setup, Vec::new()));
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(
            error.what,
            format!("folder {} already exists", setup.folder_upper().display())
        );
        assert!(!fs.calls().iter().any(|call| call.starts_with("create_dir")));
        assert!(
            !subcommands(&runner)
                .iter()
                .any(|call| call.starts_with("branch"))
        );
        assert!(!setup.folder().exists());
    }

    #[test]
    fn a_registration_under_the_real_path_collides_and_a_failing_rollback_removes_it_by_that_path()
    {
        let setup = setup();
        let mapped = format!("/private{}", setup.real.display());
        let fs = FaultyFs::new().mapping(setup.real.to_str().unwrap(), &mapped);
        let listed = PathBuf::from(format!("/private{}", setup.folder().join("fix").display()));
        let mut answers = available(&setup);
        answers.push(branches(&["main"]));
        answers.push(Answer::ok(&worktree_record(&listed, Some("refs/heads/x"))));
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(
            error.what,
            format!(
                "git already has a worktree registered at {}",
                listed.display()
            )
        );

        // The same mapping lets rollback find the record and name it as git listed it.
        let ledger = Ledger {
            branch_created: true,
            root_created: false,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(
                    &listed,
                    Some(&format!("refs/heads/{}", setup.branch())),
                )),
                Answer::ok(""),
                Answer::ok(""),
            ],
        );
        let report = rollback(&git, &fs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(
            subcommands(&runner)[1],
            format!("worktree remove --force {}", listed.display())
        );
    }

    #[test]
    fn a_project_folder_failure_rolls_back_nothing_and_names_the_os_text() {
        for kind in [ErrorKind::StorageFull, ErrorKind::PermissionDenied] {
            let setup = setup();
            let (git, runner) = git_for(&setup, script(&setup, Vec::new()));
            let fs = FaultyFs::new().failing(FsCall::CreateDir, kind);
            let error = create(&git, &fs, &setup.plan).unwrap_err();
            assert_eq!(error.step, CreateStep::ProjectFolder);
            // The worktrees root is the first folder to make.
            assert_eq!(
                error.what,
                format!(
                    "the folder {} could not be created",
                    setup.worktrees().display()
                )
            );
            let expected = match kind {
                ErrorKind::StorageFull => "No space left on device (os error 28)",
                _ => "Permission denied (os error 13)",
            };
            assert_eq!(error.detail.as_deref(), Some(expected));
            assert!(error.rollback.is_clean());
            assert_eq!(runner.calls().len(), 4);
            assert!(!setup.worktrees().exists());
        }
    }

    #[test]
    fn a_project_folder_failure_under_an_existing_root_names_the_project_folder() {
        let setup = setup();
        std::fs::create_dir(setup.worktrees()).unwrap();
        let (git, _) = git_for(&setup, script(&setup, Vec::new()));
        let fs = FaultyFs::new().failing(FsCall::CreateDir, ErrorKind::PermissionDenied);
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::ProjectFolder);
        assert_eq!(
            error.what,
            format!(
                "the folder {} could not be created",
                setup.folder().display()
            )
        );
        assert!(error.rollback.is_clean());
        assert!(setup.worktrees().is_dir());
    }

    #[test]
    fn a_branch_failure_removes_only_the_folders_it_made() {
        let setup = setup();
        let (git, runner) = git_for(&setup, script(&setup, vec![fail()]));
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Branch);
        assert_eq!(
            error.what,
            format!("the branch {} could not be created", setup.branch())
        );
        assert_eq!(error.detail.as_deref(), Some(FULL));
        assert!(error.rollback.is_clean());
        assert_eq!(runner.calls().len(), 5);
        assert!(!setup.worktrees().exists());
        assert!(
            fs.calls()
                .iter()
                .any(|call| call.starts_with("remove_empty_dir"))
        );
        assert!(
            !fs.calls()
                .iter()
                .any(|call| call.starts_with("remove_created_tree"))
        );
    }

    #[test]
    fn a_worktree_failure_removes_the_branch_and_the_folders() {
        let setup = setup();
        // create-branch ok, add-worktree fails, rollback: list, delete branch.
        let answers = script(
            &setup,
            vec![Answer::ok(""), fail(), Answer::ok(""), Answer::ok("")],
        );
        let (git, runner) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Worktree);
        assert_eq!(
            error.what,
            format!(
                "the worktree {} could not be created",
                setup.folder().join("fix").display()
            )
        );
        assert_eq!(error.detail.as_deref(), Some(FULL));
        assert!(error.rollback.is_clean());
        let calls = subcommands(&runner);
        assert_eq!(calls[6], "worktree list --porcelain -z");
        assert_eq!(calls[7], format!("branch -D {}", setup.branch()));
        assert_eq!(calls.len(), 8);
        assert!(!setup.worktrees().exists());
    }

    #[test]
    fn a_partial_worktree_is_removed_by_its_listed_path_and_a_leftover_folder_by_the_ledger() {
        let setup = setup();
        let root = setup.folder();
        let target = root.join("fix");
        std::fs::create_dir_all(target.join("half")).unwrap();
        let ledger = Ledger {
            worktrees_created: true,
            root_created: true,
            target_existed: false,
            branch_created: true,
            worktree_added: false,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(
                    &target,
                    Some(&format!("refs/heads/{}", setup.branch())),
                )),
                Answer::ok(""),
                Answer::ok(""),
            ],
        );
        let fs = FaultyFs::new();
        let report = rollback(&git, &fs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(
            subcommands(&runner),
            [
                "worktree list --porcelain -z".to_string(),
                format!("worktree remove --force {}", target.display()),
                format!("branch -D {}", setup.branch()),
            ]
        );
        // The scripted git removed nothing, so the folder is still there for the ledger rule.
        assert_eq!(
            fs.calls(),
            [
                format!("entry_kind {}", target.display()),
                format!("remove_created_tree {}", target.display()),
                format!("remove_empty_dir {}", root.display()),
                format!("remove_empty_dir {}", setup.worktrees().display()),
            ]
        );
        assert!(!root.exists() && !setup.worktrees().exists());
    }

    #[test]
    fn a_folder_that_existed_before_is_never_removed_by_rollback() {
        let setup = setup();
        let target = setup.folder().join("fix");
        std::fs::create_dir_all(&target).unwrap();
        let ledger = Ledger {
            target_existed: true,
            branch_created: true,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, _) = git_for(&setup, vec![Answer::ok(""), Answer::ok("")]);
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert!(report.is_clean());
        assert!(target.is_dir());
        assert!(setup.folder().is_dir());
    }

    // FR-007: nothing is created, listed, or probed beside the project.
    #[test]
    fn creation_touches_no_path_beside_the_project() {
        let setup = setup();
        let (git, _) = git_for(&setup, script(&setup, vec![Answer::ok(""), Answer::ok("")]));
        let fs = FaultyFs::new();
        create(&git, &fs, &setup.plan).unwrap();
        let parent = setup.plan.project.parent().unwrap();
        let beside: Vec<String> = fs
            .calls()
            .into_iter()
            .filter(|call| {
                call.split_once(' ')
                    .is_some_and(|(_, path)| Path::new(path).parent() == Some(parent))
                    || call.ends_with(&format!(" {}", parent.display()))
            })
            .collect();
        assert!(beside.is_empty(), "{beside:?}");
    }

    // data-model.md `Ledger.root_created` and `Ledger.worktrees_created`.
    fn made_by_this_attempt(setup: &Setup, root: bool, worktrees: bool) -> Ledger {
        std::fs::create_dir_all(setup.folder()).unwrap();
        Ledger {
            root_created: root,
            worktrees_created: worktrees,
            ..Ledger::for_plan(&setup.plan)
        }
    }

    #[test]
    fn rollback_removes_a_project_folder_it_created() {
        let setup = setup();
        let ledger = made_by_this_attempt(&setup, true, false);
        let (git, _) = git_for(&setup, Vec::new());
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert!(!setup.folder().exists());
        assert!(setup.worktrees().is_dir());
    }

    #[test]
    fn rollback_keeps_a_project_folder_that_existed() {
        let setup = setup();
        let ledger = made_by_this_attempt(&setup, false, false);
        let (git, _) = git_for(&setup, Vec::new());
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert!(setup.folder().is_dir());
    }

    #[test]
    fn rollback_removes_a_worktrees_root_it_created() {
        let setup = setup();
        let ledger = made_by_this_attempt(&setup, true, true);
        let (git, _) = git_for(&setup, Vec::new());
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert!(!setup.folder().exists() && !setup.worktrees().exists());
        // The home folder above it stays.
        assert!(setup.real.join(".oxherd").is_dir());
    }

    #[test]
    fn rollback_keeps_a_worktrees_root_that_existed() {
        let setup = setup();
        let ledger = made_by_this_attempt(&setup, true, false);
        let (git, _) = git_for(&setup, Vec::new());
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert!(report.is_clean(), "{report:?}");
        assert!(!setup.folder().exists());
        assert!(setup.worktrees().is_dir());
    }

    #[test]
    fn a_failed_rollback_step_still_runs_the_next_ones_and_reports_each_failure() {
        let setup = setup();
        let root = setup.folder();
        let target = root.join("fix");
        std::fs::create_dir_all(&target).unwrap();
        let ledger = Ledger {
            worktrees_created: true,
            root_created: true,
            target_existed: false,
            branch_created: true,
            worktree_added: true,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(
                    &target,
                    Some(&format!("refs/heads/{}", setup.branch())),
                )),
                Answer::exits(128, "", "fatal: cannot remove\n"),
                Answer::exits(1, "", "error: branch is checked out\n"),
            ],
        );
        let fs = FaultyFs::new().failing(FsCall::RemoveCreatedTree, ErrorKind::PermissionDenied);
        let report = rollback(&git, &fs, &ledger);
        assert_eq!(runner.calls().len(), 3);
        assert_eq!(
            report.remaining[..3],
            [
                Remaining::Folder {
                    path: target.clone(),
                    detail: "fatal: cannot remove".to_string()
                },
                Remaining::Folder {
                    path: target.clone(),
                    detail: "Permission denied (os error 13)".to_string()
                },
                Remaining::Branch {
                    name: setup.branch(),
                    checked_out_at: None,
                    detail: "error: branch is checked out".to_string()
                },
            ]
        );
        // The leftover folder keeps the project folder, then the worktrees root, from being
        // empty.
        assert!(matches!(
            report.remaining.get(3),
            Some(Remaining::Folder { path, detail }) if *path == root && !detail.is_empty()
        ));
        assert!(matches!(
            report.remaining.get(4),
            Some(Remaining::Folder { path, detail })
                if path == setup.worktrees() && !detail.is_empty()
        ));
        assert_eq!(report.remaining.len(), 5);
    }

    #[test]
    fn a_failed_worktree_listing_in_rollback_is_reported_and_the_branch_is_still_removed() {
        let setup = setup();
        let ledger = Ledger {
            branch_created: true,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(&setup, vec![fail(), Answer::ok("")]);
        let report = rollback(&git, &StdWorkspaceFs, &ledger);
        assert_eq!(
            report.remaining,
            [Remaining::Folder {
                path: ledger.target.clone(),
                detail: FULL.to_string()
            }]
        );
        assert_eq!(
            subcommands(&runner)[1],
            format!("branch -D {}", setup.branch())
        );
    }

    #[test]
    fn a_timeout_in_a_step_is_rolled_back_like_any_failure() {
        let setup = setup();
        let answers = script(
            &setup,
            vec![
                Answer::ok(""),
                Answer::TimedOut,
                Answer::ok(""),
                Answer::ok(""),
            ],
        );
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Worktree);
        assert_eq!(
            error.detail.as_deref(),
            Some("git worktree did not finish within 30 seconds and was stopped.")
        );
        assert!(error.rollback.is_clean());
        assert!(!setup.worktrees().exists());
    }

    #[test]
    fn a_rollback_with_an_empty_ledger_does_nothing() {
        let setup = setup();
        let (git, runner) = git_for(&setup, Vec::new());
        let report = rollback(&git, &StdWorkspaceFs, &Ledger::for_plan(&setup.plan));
        assert!(report.is_clean());
        assert!(runner.calls().is_empty());
    }
}
