//! Creation of a workspace, all or nothing: every effect is recorded in a ledger as it happens
//! and a failure undoes exactly what this attempt made (research W-06, W-07).

use std::path::{Path, PathBuf};

use super::collision::{Registered, canonical_matches, find_collision};
use super::fs::{EntryKind, WorkspaceFs};
use super::git::{Git, GitOp};
use super::remove::Remaining;
use super::{
    Availability, ObjectId, Workspace, branch_name, check_availability, workspace_path,
    workspace_root,
};

/// What to create: a workspace named `name` for the project at `project`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePlan {
    pub project: PathBuf,
    pub name: String,
}

/// What an attempt has made so far, and what it needs to undo it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ledger {
    pub project: PathBuf,
    pub name: String,
    /// `<parent>/<dirname>-oxherd`.
    pub root: PathBuf,
    /// `<root>/<name>`.
    pub target: PathBuf,
    /// `oxherd/<name>`.
    pub branch: String,
    /// This attempt created the shared folder.
    pub root_created: bool,
    /// The target folder existed before the worktree was added. `true` until proven otherwise, so
    /// that nothing is deleted on a guess.
    pub target_existed: bool,
    pub branch_created: bool,
    pub worktree_added: bool,
}

impl Ledger {
    /// The ledger of an attempt that has made nothing yet.
    pub fn for_plan(plan: &CreatePlan) -> Self {
        Self {
            project: plan.project.clone(),
            name: plan.name.clone(),
            root: workspace_root(&plan.project).unwrap_or_default(),
            target: workspace_path(&plan.project, &plan.name).unwrap_or_default(),
            branch: branch_name(&plan.name),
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
    SharedFolder,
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

/// Creates branch `oxherd/<name>` at the commit checked out in the project and a worktree for it,
/// in the order availability, collision pre-check, shared folder, branch, worktree. A failure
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
    use CreateStep::{Availability as AvailabilityStep, Branch, Collision, SharedFolder, Worktree};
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

    let root = ledger.root.clone();
    let target = ledger.target.clone();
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
    let parent = root.parent().unwrap_or(&root);
    let parent_entries = fs
        .entries(parent)
        .map_err(|error| folder_unreadable(parent, error))?;
    let entries = if root_state == EntryKind::Folder {
        fs.entries(&root)
            .map_err(|error| folder_unreadable(&root, error))?
    } else {
        Vec::new()
    };
    if let Some(what) = find_collision(
        &plan.name,
        &branches,
        &worktrees,
        root_state,
        &parent_entries,
        &entries,
        &fs.canonical_location(&target),
    ) {
        return Err(StepFailure::new(Collision, what, None));
    }

    if root_state == EntryKind::Absent {
        fs.create_dir(&root).map_err(|error| {
            StepFailure::new(
                SharedFolder,
                format!("the folder {} could not be created", root.display()),
                Some(error.to_string()),
            )
        })?;
        ledger.root_created = true;
    }

    git.run_ok(&GitOp::CreateBranch {
        project,
        name: &plan.name,
        base: &base,
    })
    .map_err(|detail| {
        StepFailure::new(
            Branch,
            format!("the branch {} could not be created", ledger.branch),
            Some(detail),
        )
    })?;
    ledger.branch_created = true;

    // Whatever cannot be read counts as "was there": rollback then leaves the folder alone.
    ledger.target_existed = !matches!(fs.entry_kind(&target), Ok(EntryKind::Absent));
    git.run_ok(&GitOp::AddWorktree {
        project,
        worktree: &target,
        name: &plan.name,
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
/// the branch, the shared folder. Every step is attempted even after an earlier one failed; each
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
            name: &ledger.name,
        })
    {
        remaining.push(Remaining::Branch {
            name: ledger.branch.clone(),
            checked_out_at: None,
            detail,
        });
    }

    // 4. The shared folder, only when this attempt made it.
    if ledger.root_created
        && let Err(error) = fs.remove_empty_dir(&ledger.root)
    {
        remaining.push(Remaining::Folder {
            path: ledger.root.clone(),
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

    /// An existing project `<tmp>/api`; nothing else exists yet.
    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir(real.join("api")).unwrap();
        Setup {
            git_dir: FakeGitDir::new(),
            plan: CreatePlan {
                project: real.join("api"),
                name: "fix".to_string(),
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
        let root = setup.real.join("api-oxherd");
        assert_eq!(
            workspace,
            Workspace {
                path: root.join("fix"),
                branch: "oxherd/fix".to_string(),
                base: ObjectId::parse(BASE).unwrap(),
                removed: false,
            }
        );
        assert!(root.is_dir());
        assert!(ledger.root_created && ledger.branch_created && ledger.worktree_added);
        assert!(!ledger.target_existed);
        let calls = subcommands(&runner);
        assert_eq!(calls[4], format!("branch --no-track oxherd/fix {BASE}"));
        assert_eq!(
            calls[5],
            format!("worktree add {} oxherd/fix", root.join("fix").display())
        );
        assert_eq!(calls.len(), 6);
    }

    #[test]
    fn an_existing_shared_folder_is_reused_and_never_removed() {
        let setup = setup();
        std::fs::create_dir(setup.real.join("api-oxherd")).unwrap();
        let answers = script(
            &setup,
            vec![Answer::ok(""), fail(), Answer::ok(""), Answer::ok("")],
        );
        let (git, _) = git_for(&setup, answers);
        let error = create(&git, &StdWorkspaceFs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Worktree);
        assert!(!error.ledger.root_created);
        assert!(setup.real.join("api-oxherd").is_dir());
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
        answers.push(branches(&["main", "oxherd/Fix"]));
        answers.push(Answer::ok(""));
        let (git, runner) = git_for(&setup, answers);
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(error.what, "branch oxherd/Fix already exists");
        assert_eq!(error.detail, None);
        assert!(error.rollback.is_clean());
        assert!(!fs.calls().iter().any(|call| call.starts_with("create_dir")));
        assert!(!setup.real.join("api-oxherd").exists());
        assert_eq!(runner.calls().len(), 4);
    }

    #[test]
    fn a_parent_entry_that_differs_from_the_shared_folder_only_by_case_is_a_collision() {
        let setup = setup();
        std::fs::create_dir(setup.real.join("API-oxherd")).unwrap();
        // On a case-insensitive volume (macOS) `API-oxherd` is the shared folder itself, which
        // rule 4 of `find_collision` accepts; the collision exists on a case-sensitive one only.
        if setup.real.join("api-oxherd").exists() {
            eprintln!("skipped: the volume of the temp folder ignores letter case");
            return;
        }
        let (git, runner) = git_for(&setup, script(&setup, Vec::new()));
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Collision);
        assert_eq!(
            error.what,
            format!(
                "folder {} already exists",
                setup.real.join("API-oxherd").display()
            )
        );
        assert!(!fs.calls().iter().any(|call| call.starts_with("create_dir")));
        assert!(
            !subcommands(&runner)
                .iter()
                .any(|call| call.starts_with("branch"))
        );
        assert!(!setup.real.join("api-oxherd").exists());
    }

    #[test]
    fn a_registration_under_the_real_path_collides_and_a_failing_rollback_removes_it_by_that_path()
    {
        let setup = setup();
        let mapped = format!("/private{}", setup.real.display());
        let fs = FaultyFs::new().mapping(setup.real.to_str().unwrap(), &mapped);
        let listed = Path::new(&mapped).join("api-oxherd").join("fix");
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
                Answer::ok(&worktree_record(&listed, Some("refs/heads/oxherd/fix"))),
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
    fn a_shared_folder_failure_rolls_back_nothing_and_names_the_os_text() {
        for kind in [ErrorKind::StorageFull, ErrorKind::PermissionDenied] {
            let setup = setup();
            let (git, runner) = git_for(&setup, script(&setup, Vec::new()));
            let fs = FaultyFs::new().failing(FsCall::CreateDir, kind);
            let error = create(&git, &fs, &setup.plan).unwrap_err();
            assert_eq!(error.step, CreateStep::SharedFolder);
            assert_eq!(
                error.what,
                format!(
                    "the folder {} could not be created",
                    setup.real.join("api-oxherd").display()
                )
            );
            let expected = match kind {
                ErrorKind::StorageFull => "No space left on device (os error 28)",
                _ => "Permission denied (os error 13)",
            };
            assert_eq!(error.detail.as_deref(), Some(expected));
            assert!(error.rollback.is_clean());
            assert_eq!(runner.calls().len(), 4);
            assert!(!setup.real.join("api-oxherd").exists());
        }
    }

    #[test]
    fn a_branch_failure_removes_only_the_shared_folder_it_made() {
        let setup = setup();
        let (git, runner) = git_for(&setup, script(&setup, vec![fail()]));
        let fs = FaultyFs::new();
        let error = create(&git, &fs, &setup.plan).unwrap_err();
        assert_eq!(error.step, CreateStep::Branch);
        assert_eq!(error.what, "the branch oxherd/fix could not be created");
        assert_eq!(error.detail.as_deref(), Some(FULL));
        assert!(error.rollback.is_clean());
        assert_eq!(runner.calls().len(), 5);
        assert!(!setup.real.join("api-oxherd").exists());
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
    fn a_worktree_failure_removes_the_branch_and_the_shared_folder() {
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
                setup.real.join("api-oxherd").join("fix").display()
            )
        );
        assert_eq!(error.detail.as_deref(), Some(FULL));
        assert!(error.rollback.is_clean());
        let calls = subcommands(&runner);
        assert_eq!(calls[6], "worktree list --porcelain -z");
        assert_eq!(calls[7], "branch -D oxherd/fix");
        assert_eq!(calls.len(), 8);
        assert!(!setup.real.join("api-oxherd").exists());
    }

    #[test]
    fn a_partial_worktree_is_removed_by_its_listed_path_and_a_leftover_folder_by_the_ledger() {
        let setup = setup();
        let root = setup.real.join("api-oxherd");
        let target = root.join("fix");
        std::fs::create_dir_all(target.join("half")).unwrap();
        let ledger = Ledger {
            root_created: true,
            target_existed: false,
            branch_created: true,
            worktree_added: false,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(&target, Some("refs/heads/oxherd/fix"))),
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
                "branch -D oxherd/fix".to_string(),
            ]
        );
        // The scripted git removed nothing, so the folder is still there for the ledger rule.
        assert_eq!(
            fs.calls(),
            [
                format!("entry_kind {}", target.display()),
                format!("remove_created_tree {}", target.display()),
                format!("remove_empty_dir {}", root.display()),
            ]
        );
        assert!(!root.exists());
    }

    #[test]
    fn a_folder_that_existed_before_is_never_removed_by_rollback() {
        let setup = setup();
        let target = setup.real.join("api-oxherd").join("fix");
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
        assert!(setup.real.join("api-oxherd").is_dir());
    }

    #[test]
    fn a_failed_rollback_step_still_runs_the_next_ones_and_reports_each_failure() {
        let setup = setup();
        let root = setup.real.join("api-oxherd");
        let target = root.join("fix");
        std::fs::create_dir_all(&target).unwrap();
        let ledger = Ledger {
            root_created: true,
            target_existed: false,
            branch_created: true,
            worktree_added: true,
            ..Ledger::for_plan(&setup.plan)
        };
        let (git, runner) = git_for(
            &setup,
            vec![
                Answer::ok(&worktree_record(&target, Some("refs/heads/oxherd/fix"))),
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
                    name: "oxherd/fix".to_string(),
                    checked_out_at: None,
                    detail: "error: branch is checked out".to_string()
                },
            ]
        );
        // The leftover folder keeps the shared folder from being empty.
        assert!(matches!(
            report.remaining.get(3),
            Some(Remaining::Folder { path, detail }) if *path == root && !detail.is_empty()
        ));
        assert_eq!(report.remaining.len(), 4);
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
        assert_eq!(subcommands(&runner)[1], "branch -D oxherd/fix");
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
        assert!(!setup.real.join("api-oxherd").exists());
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
