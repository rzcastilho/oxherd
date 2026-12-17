//! Test doubles of the workspace gateway: a scripted git runner and a file system that fails on
//! demand. Declared `#[cfg(test)]` in `mod.rs`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use crate::process::{ChildEnv, ProcessOutput, ProcessRunner, RunError, exit_status};

use super::fs::{EntryKind, StdWorkspaceFs, WorkspaceFs};
use super::{
    Availability, CreateError, CreatePlan, Inspection, Ledger, RemovalReport, RollbackReport,
    Unavailable, Workspace, WorkspaceGateway,
};

/// What one scripted git call does.
#[derive(Debug, Clone)]
pub enum Answer {
    /// The command ran and exited with `code`.
    Exit {
        code: i32,
        stdout: String,
        stderr: String,
    },
    /// The command could not be started.
    SpawnFails { kind: io::ErrorKind, text: String },
    /// The command was still running at the deadline.
    TimedOut,
}

impl Answer {
    /// Exit 0 printing `stdout`.
    pub fn ok(stdout: &str) -> Self {
        Self::exits(0, stdout, "")
    }

    pub fn exits(code: i32, stdout: &str, stderr: &str) -> Self {
        Self::Exit {
            code,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    pub fn spawn_fails(kind: io::ErrorKind, text: &str) -> Self {
        Self::SpawnFails {
            kind,
            text: text.to_string(),
        }
    }
}

#[derive(Debug, Default)]
struct RunnerState {
    answers: VecDeque<Answer>,
    calls: Vec<Vec<String>>,
    envs: Vec<ChildEnv>,
    programs: Vec<PathBuf>,
    inputs: Vec<Vec<u8>>,
}

/// A [`ProcessRunner`] that answers each call with the next scripted [`Answer`] and records the
/// program, arguments, and environment. A call with no answer left fails the test. Clones share
/// state, so a test keeps a handle on the runner it hands away.
#[derive(Debug, Clone, Default)]
pub struct ScriptedGitRunner {
    state: Rc<RefCell<RunnerState>>,
}

impl ScriptedGitRunner {
    pub fn new(answers: Vec<Answer>) -> Self {
        Self {
            state: Rc::new(RefCell::new(RunnerState {
                answers: answers.into(),
                ..RunnerState::default()
            })),
        }
    }

    /// The arguments of every call so far.
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.state.borrow().calls.clone()
    }

    /// The environment of every call so far.
    pub fn envs(&self) -> Vec<ChildEnv> {
        self.state.borrow().envs.clone()
    }

    /// The program of every call so far.
    pub fn programs(&self) -> Vec<PathBuf> {
        self.state.borrow().programs.clone()
    }

    /// The stdin input of every call so far: empty for a call made with `run`.
    pub fn inputs(&self) -> Vec<Vec<u8>> {
        self.state.borrow().inputs.clone()
    }

    /// How many scripted answers no call has used yet.
    pub fn unused(&self) -> usize {
        self.state.borrow().answers.len()
    }
}

impl ProcessRunner for ScriptedGitRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        _timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        let mut state = self.state.borrow_mut();
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        state.programs.push(program.to_path_buf());
        state.envs.push(env.clone());
        state.calls.push(args.clone());
        state.inputs.push(Vec::new());
        match state.answers.pop_front() {
            Some(Answer::Exit {
                code,
                stdout,
                stderr,
            }) => Ok(ProcessOutput {
                status: exit_status(code),
                stdout,
                stderr,
            }),
            Some(Answer::SpawnFails { kind, text }) => {
                Err(RunError::Spawn(io::Error::new(kind, text)))
            }
            Some(Answer::TimedOut) => Err(RunError::TimedOut),
            None => panic!("no scripted answer left for the git call {args:?}"),
        }
    }

    fn run_with_input(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: &[u8],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        let result = self.run(program, args, env, timeout);
        if let Some(last) = self.state.borrow_mut().inputs.last_mut() {
            *last = input.to_vec();
        }
        result
    }
}

/// A folder holding an executable named `git`, to be the `PATH` of a gateway whose runner is
/// scripted: the lookup needs a real file, the runner never runs it.
#[derive(Debug)]
pub struct FakeGitDir {
    dir: tempfile::TempDir,
}

impl FakeGitDir {
    pub fn new() -> Self {
        let dir = Self {
            dir: tempfile::tempdir().unwrap_or_else(|error| panic!("temporary folder: {error}")),
        };
        dir.install_git();
        dir
    }

    /// The `PATH` value that finds the fake git.
    pub fn path(&self) -> OsString {
        self.dir.path().as_os_str().to_owned()
    }

    /// The path of the fake git.
    pub fn git(&self) -> PathBuf {
        self.dir.path().join("git")
    }

    /// Makes git findable (executable).
    pub fn install_git(&self) {
        self.set_mode(0o755);
    }

    /// Makes git not findable again: the file stays but loses its execute permission.
    pub fn remove_git(&self) {
        self.set_mode(0o644);
    }

    fn set_mode(&self, mode: u32) {
        let git = self.git();
        std::fs::write(&git, "#!/bin/sh\n").unwrap_or_else(|error| panic!("fake git: {error}"));
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(mode))
            .unwrap_or_else(|error| panic!("fake git mode: {error}"));
    }
}

impl Default for FakeGitDir {
    fn default() -> Self {
        Self::new()
    }
}

/// The calls of [`WorkspaceFs`] a [`FaultyFs`] can fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsCall {
    EntryKind,
    Entries,
    CreateDir,
    RemoveEmptyDir,
    RemoveCreatedTree,
}

#[derive(Debug, Default)]
struct FaultyState {
    failing: Vec<(FsCall, io::ErrorKind)>,
    map: Option<(PathBuf, PathBuf)>,
    calls: Vec<String>,
}

/// A [`WorkspaceFs`] over the real file system that fails chosen calls and can rewrite a path
/// prefix in `canonical_location` (for example `/var/` to `/private/var/`, as macOS resolves
/// temporary folders). It records each call as `<call> <path>`. Clones share state.
#[derive(Debug, Clone, Default)]
pub struct FaultyFs {
    state: Rc<RefCell<FaultyState>>,
}

impl FaultyFs {
    /// Fails nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every `call` fail with an error of `kind`.
    pub fn failing(self, call: FsCall, kind: io::ErrorKind) -> Self {
        self.state.borrow_mut().failing.push((call, kind));
        self
    }

    /// Makes `canonical_location` answer `to` where the real location starts with `from`.
    pub fn mapping(self, from: &str, to: &str) -> Self {
        self.state.borrow_mut().map = Some((PathBuf::from(from), PathBuf::from(to)));
        self
    }

    /// Every call so far, as `<call> <path>`.
    pub fn calls(&self) -> Vec<String> {
        self.state.borrow().calls.clone()
    }

    fn enter(&self, call: FsCall, name: &str, path: &Path) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        state.calls.push(format!("{name} {}", path.display()));
        match state.failing.iter().find(|(failing, _)| *failing == call) {
            Some((_, kind)) => Err(os_error(*kind)),
            None => Ok(()),
        }
    }
}

/// An error of `kind` with the text the system gives it.
fn os_error(kind: io::ErrorKind) -> io::Error {
    match kind {
        io::ErrorKind::StorageFull => io::Error::from_raw_os_error(28),
        io::ErrorKind::PermissionDenied => io::Error::from_raw_os_error(13),
        other => io::Error::from(other),
    }
}

impl WorkspaceFs for FaultyFs {
    fn entry_kind(&self, path: &Path) -> io::Result<EntryKind> {
        self.enter(FsCall::EntryKind, "entry_kind", path)?;
        StdWorkspaceFs.entry_kind(path)
    }

    fn entries(&self, dir: &Path) -> io::Result<Vec<String>> {
        self.enter(FsCall::Entries, "entries", dir)?;
        StdWorkspaceFs.entries(dir)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.enter(FsCall::CreateDir, "create_dir", path)?;
        StdWorkspaceFs.create_dir(path)
    }

    fn canonical_location(&self, path: &Path) -> PathBuf {
        let real = StdWorkspaceFs.canonical_location(path);
        match &self.state.borrow().map {
            Some((from, to)) => match real.strip_prefix(from) {
                Ok(rest) => to.join(rest),
                Err(_) => real,
            },
            None => real,
        }
    }

    fn remove_empty_dir(&self, path: &Path) -> io::Result<()> {
        self.enter(FsCall::RemoveEmptyDir, "remove_empty_dir", path)?;
        StdWorkspaceFs.remove_empty_dir(path)
    }

    fn remove_created_tree(&self, path: &Path) -> io::Result<()> {
        self.enter(FsCall::RemoveCreatedTree, "remove_created_tree", path)?;
        StdWorkspaceFs.remove_created_tree(path)
    }
}

/// One call to a [`ScriptedWorkspaces`], with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceCall {
    Availability(PathBuf),
    HasUncommitted(PathBuf),
    Create(CreatePlan),
    Rollback(Ledger),
    Inspect {
        project: PathBuf,
        workspace: Workspace,
    },
    Remove {
        project: PathBuf,
        workspace: Workspace,
        force: bool,
    },
}

/// The answers of one method: each call takes the next, the last repeats.
#[derive(Debug, Clone)]
struct Queue<T> {
    answers: VecDeque<T>,
    last: Option<T>,
}

impl<T: Clone> Queue<T> {
    fn empty() -> Self {
        Self {
            answers: VecDeque::new(),
            last: None,
        }
    }

    fn scripted(answers: Vec<T>) -> Self {
        Self {
            answers: answers.into(),
            last: None,
        }
    }

    fn next(&mut self) -> Option<T> {
        if let Some(answer) = self.answers.pop_front() {
            self.last = Some(answer);
        }
        self.last.clone()
    }
}

#[derive(Debug)]
struct WorkspacesState {
    availability: Queue<Availability>,
    has_uncommitted: Queue<Result<bool, String>>,
    create: Queue<Result<(Workspace, Ledger), CreateError>>,
    rollback: Queue<RollbackReport>,
    inspect: Queue<Inspection>,
    remove: Queue<RemovalReport>,
    calls: Vec<WorkspaceCall>,
}

/// A [`WorkspaceGateway`] with scripted answers per method that records every call. A method with
/// no script answers: isolation unavailable (git missing), no uncommitted changes, a clean
/// rollback, and an empty removal report; `create` and `inspect` fail the test, as an answer
/// cannot be invented for them. Clones share state, so a test keeps a handle on the double it
/// hands away. The default gateway of the `src/ui/` tests.
#[derive(Debug, Clone)]
pub struct ScriptedWorkspaces {
    state: Rc<RefCell<WorkspacesState>>,
}

impl Default for ScriptedWorkspaces {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedWorkspaces {
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(WorkspacesState {
                availability: Queue::empty(),
                has_uncommitted: Queue::empty(),
                create: Queue::empty(),
                rollback: Queue::empty(),
                inspect: Queue::empty(),
                remove: Queue::empty(),
                calls: Vec::new(),
            })),
        }
    }

    pub fn with_availability(self, answers: Vec<Availability>) -> Self {
        self.state.borrow_mut().availability = Queue::scripted(answers);
        self
    }

    pub fn with_has_uncommitted(self, answers: Vec<Result<bool, String>>) -> Self {
        self.state.borrow_mut().has_uncommitted = Queue::scripted(answers);
        self
    }

    pub fn with_create(self, answers: Vec<Result<(Workspace, Ledger), CreateError>>) -> Self {
        self.state.borrow_mut().create = Queue::scripted(answers);
        self
    }

    pub fn with_rollback(self, answers: Vec<RollbackReport>) -> Self {
        self.state.borrow_mut().rollback = Queue::scripted(answers);
        self
    }

    pub fn with_inspect(self, answers: Vec<Inspection>) -> Self {
        self.state.borrow_mut().inspect = Queue::scripted(answers);
        self
    }

    pub fn with_remove(self, answers: Vec<RemovalReport>) -> Self {
        self.state.borrow_mut().remove = Queue::scripted(answers);
        self
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<WorkspaceCall> {
        self.state.borrow().calls.clone()
    }
}

impl WorkspaceGateway for ScriptedWorkspaces {
    fn availability(&self, project: &Path) -> Availability {
        let mut state = self.state.borrow_mut();
        state
            .calls
            .push(WorkspaceCall::Availability(project.to_path_buf()));
        state
            .availability
            .next()
            .unwrap_or(Availability::Unavailable(Unavailable::GitMissing))
    }

    fn has_uncommitted(&self, project: &Path) -> Result<bool, String> {
        let mut state = self.state.borrow_mut();
        state
            .calls
            .push(WorkspaceCall::HasUncommitted(project.to_path_buf()));
        state.has_uncommitted.next().unwrap_or(Ok(false))
    }

    fn create(&self, plan: &CreatePlan) -> Result<(Workspace, Ledger), CreateError> {
        let mut state = self.state.borrow_mut();
        state.calls.push(WorkspaceCall::Create(plan.clone()));
        state
            .create
            .next()
            .unwrap_or_else(|| panic!("no scripted answer for create({plan:?})"))
    }

    fn rollback(&self, ledger: &Ledger) -> RollbackReport {
        let mut state = self.state.borrow_mut();
        state.calls.push(WorkspaceCall::Rollback(ledger.clone()));
        state.rollback.next().unwrap_or_default()
    }

    fn inspect(&self, project: &Path, workspace: &Workspace) -> Inspection {
        let mut state = self.state.borrow_mut();
        state.calls.push(WorkspaceCall::Inspect {
            project: project.to_path_buf(),
            workspace: workspace.clone(),
        });
        state
            .inspect
            .next()
            .unwrap_or_else(|| panic!("no scripted answer for inspect({workspace:?})"))
    }

    fn remove(&self, project: &Path, workspace: &Workspace, force: bool) -> RemovalReport {
        let mut state = self.state.borrow_mut();
        state.calls.push(WorkspaceCall::Remove {
            project: project.to_path_buf(),
            workspace: workspace.clone(),
            force,
        });
        state.remove.next().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runner_answers_in_order_and_records_every_call() {
        let runner = ScriptedGitRunner::new(vec![Answer::ok("a"), Answer::exits(1, "", "bad")]);
        let env = ChildEnv::Exactly(Vec::new());
        let args = [OsStr::new("-C"), OsStr::new("/p")];
        let first = runner
            .run(Path::new("/g"), &args, &env, Duration::from_secs(1))
            .unwrap();
        let second = runner
            .run(Path::new("/g"), &args, &env, Duration::from_secs(1))
            .unwrap();
        assert_eq!((first.stdout.as_str(), first.status.success()), ("a", true));
        assert_eq!(
            (second.stderr.as_str(), second.status.success()),
            ("bad", false)
        );
        assert_eq!(runner.calls().len(), 2);
        assert_eq!(runner.unused(), 0);
    }

    #[test]
    #[should_panic(expected = "no scripted answer left")]
    fn a_call_without_an_answer_fails_the_test() {
        let _ = ScriptedGitRunner::new(Vec::new()).run(
            Path::new("/g"),
            &[],
            &ChildEnv::Inherit,
            Duration::from_secs(1),
        );
    }

    #[test]
    fn the_faulty_fs_fails_the_chosen_call_with_the_chosen_kind() {
        let tmp = tempfile::tempdir().unwrap();
        let fs = FaultyFs::new().failing(FsCall::CreateDir, io::ErrorKind::StorageFull);
        let error = fs.create_dir(&tmp.path().join("x")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert!(!tmp.path().join("x").exists());
        assert!(fs.entries(tmp.path()).is_ok());
        assert_eq!(fs.calls().len(), 2);
    }

    #[test]
    fn the_faulty_fs_rewrites_the_prefix_of_a_canonical_location() {
        let fs = FaultyFs::new().mapping("/var/", "/private/var/");
        assert_eq!(
            fs.canonical_location(Path::new("/var/folders/x/api-oxherd")),
            Path::new("/private/var/folders/x/api-oxherd")
        );
        assert_eq!(
            fs.canonical_location(Path::new("/usr/x")),
            Path::new("/usr/x")
        );
    }

    #[test]
    fn the_fake_git_is_findable_until_it_loses_its_permission() {
        let dir = FakeGitDir::new();
        let found =
            |dir: &FakeGitDir| crate::search_path::find_executable("git", Some(&dir.path()));
        assert_eq!(found(&dir), Some(dir.git()));
        dir.remove_git();
        assert_eq!(found(&dir), None);
        dir.install_git();
        assert_eq!(found(&dir), Some(dir.git()));
    }

    fn workspace() -> Workspace {
        Workspace {
            path: PathBuf::from("/w/api-oxherd/fix"),
            branch: "oxherd/fix".to_string(),
            base: super::super::ObjectId::parse(&"a".repeat(40)).unwrap(),
            removed: false,
        }
    }

    #[test]
    fn scripted_workspaces_answer_in_order_repeat_the_last_and_record_every_call() {
        let gateway = ScriptedWorkspaces::new()
            .with_has_uncommitted(vec![Ok(true), Err("fatal".to_string())])
            .with_inspect(vec![Inspection::Unverified {
                detail: "x".to_string(),
            }]);
        let shared = gateway.clone();
        let project = Path::new("/w/api");
        assert_eq!(shared.has_uncommitted(project), Ok(true));
        assert_eq!(shared.has_uncommitted(project), Err("fatal".to_string()));
        assert_eq!(shared.has_uncommitted(project), Err("fatal".to_string()));
        for _ in 0..2 {
            assert_eq!(
                shared.inspect(project, &workspace()),
                Inspection::Unverified {
                    detail: "x".to_string()
                }
            );
        }
        assert_eq!(gateway.calls().len(), 5);
        assert_eq!(
            gateway.calls()[3],
            WorkspaceCall::Inspect {
                project: project.to_path_buf(),
                workspace: workspace()
            }
        );
    }

    #[test]
    fn an_unscripted_gateway_has_quiet_defaults() {
        let gateway = ScriptedWorkspaces::new();
        let project = Path::new("/w/api");
        assert_eq!(
            gateway.availability(project),
            Availability::Unavailable(Unavailable::GitMissing)
        );
        assert_eq!(gateway.has_uncommitted(project), Ok(false));
        let ledger = Ledger::for_plan(&CreatePlan {
            project: project.to_path_buf(),
            name: "fix".to_string(),
            worktrees: PathBuf::from("/home/u/.oxherd/worktrees"),
        });
        assert!(gateway.rollback(&ledger).is_clean());
        assert_eq!(
            gateway.remove(project, &workspace(), true),
            RemovalReport::default()
        );
        assert_eq!(
            gateway.calls().last(),
            Some(&WorkspaceCall::Remove {
                project: project.to_path_buf(),
                workspace: workspace(),
                force: true
            })
        );
    }
}
