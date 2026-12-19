//! Child process runner with timeout.

use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often a running child is checked for exit.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// What a finished child left behind. Output is decoded lossily.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Why no [`ProcessOutput`] came back.
#[derive(Debug)]
pub enum RunError {
    /// The child could not be started (or its exit could not be observed).
    Spawn(io::Error),
    /// The child was still running at the deadline; it was killed and reaped.
    TimedOut,
}

/// The environment a child starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildEnv {
    /// The environment of this process.
    Inherit,
    /// Nothing inherited: exactly these variables.
    Exactly(Vec<(OsString, OsString)>),
}

impl ChildEnv {
    fn apply(&self, command: &mut Command) {
        if let Self::Exactly(vars) = self {
            command.env_clear().envs(vars.iter().map(|(k, v)| (k, v)));
        }
    }
}

/// Runs one program to completion under a deadline.
pub trait ProcessRunner: Debug {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError>;

    /// Like [`run`](Self::run), but the child's stdin is a pipe that carries `input` and then
    /// ends. A write error (the child closed stdin early) is ignored: the exit status decides.
    fn run_with_input(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: &[u8],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError>;
}

/// A child that runs with the terminal of this process.
pub trait ForegroundChild: Debug {
    /// `Ok(true)` once the child has exited (its status is not used); never blocks.
    fn try_wait(&mut self) -> io::Result<bool>;
    /// Blocks until the child exits.
    fn wait(&mut self) -> io::Result<()>;
    /// The process id of the child, when it has one.
    fn pid(&self) -> Option<u32> {
        None
    }
}

/// Starts one program with the terminal of this process and returns at once.
pub trait ForegroundRunner: Debug {
    /// Spawns `program` with stdin, stdout and stderr inherited and `env` applied.
    fn spawn_foreground(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
    ) -> io::Result<Box<dyn ForegroundChild>>;
}

/// Spawns real foreground children: stdin, stdout and stderr are inherited.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdForegroundRunner;

impl ForegroundRunner for StdForegroundRunner {
    fn spawn_foreground(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
    ) -> io::Result<Box<dyn ForegroundChild>> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        env.apply(&mut command);
        Ok(Box::new(StdForegroundChild(command.spawn()?)))
    }
}

#[derive(Debug)]
struct StdForegroundChild(Child);

impl ForegroundChild for StdForegroundChild {
    fn try_wait(&mut self) -> io::Result<bool> {
        self.0.try_wait().map(|status| status.is_some())
    }

    fn wait(&mut self) -> io::Result<()> {
        self.0.wait().map(|_| ())
    }

    fn pid(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

/// What a signal to a process group did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalOutcome {
    /// The signal was sent.
    Delivered,
    /// The group no longer exists (`ESRCH`); the next listing confirms the end.
    Gone,
}

/// Which signal was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSignal {
    Hangup,
    Kill,
}

/// Signals to the process group of an agent (research S-10). A pid of 0 or 1 is never signaled:
/// it would reach this process's own group or every process.
pub trait GroupSignals: Debug {
    /// The request to end: `SIGHUP`.
    fn hangup(&self, pid: u32) -> io::Result<SignalOutcome>;
    /// The forced end: `SIGKILL`.
    fn kill(&self, pid: u32) -> io::Result<SignalOutcome>;
}

/// `rustix::process::kill_process_group`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemSignals;

impl SystemSignals {
    fn send(pid: u32, signal: rustix::process::Signal) -> io::Result<SignalOutcome> {
        let group = i32::try_from(pid)
            .ok()
            .filter(|raw| *raw > 1)
            .and_then(rustix::process::Pid::from_raw)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("refusing to signal process group {pid}"),
                )
            })?;
        match rustix::process::kill_process_group(group, signal) {
            Ok(()) => Ok(SignalOutcome::Delivered),
            Err(rustix::io::Errno::SRCH) => Ok(SignalOutcome::Gone),
            Err(errno) => Err(io::Error::from(errno)),
        }
    }
}

impl GroupSignals for SystemSignals {
    fn hangup(&self, pid: u32) -> io::Result<SignalOutcome> {
        Self::send(pid, rustix::process::Signal::HUP)
    }

    fn kill(&self, pid: u32) -> io::Result<SignalOutcome> {
        Self::send(pid, rustix::process::Signal::KILL)
    }
}

/// The clock and sleep behind the poll loop, so tests can drive the deadline without waiting.
pub trait PollTimer: Debug {
    /// Time on a monotonic clock, from an arbitrary fixed origin.
    fn now(&self) -> Duration;
    fn sleep(&self, duration: Duration);
}

/// `Instant` and `thread::sleep`.
#[derive(Debug, Clone, Copy)]
pub struct StdPollTimer {
    origin: Instant,
}

impl Default for StdPollTimer {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl PollTimer for StdPollTimer {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// Spawns real processes: stdin is null, stdout and stderr are piped and drained on their own
/// threads so a chatty child cannot block on a full pipe.
#[derive(Debug)]
pub struct StdProcessRunner {
    timer: Box<dyn PollTimer>,
}

impl StdProcessRunner {
    pub fn new() -> Self {
        Self::with_timer(Box::<StdPollTimer>::default())
    }

    pub fn with_timer(timer: Box<dyn PollTimer>) -> Self {
        Self { timer }
    }
}

impl Default for StdProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessRunner for StdProcessRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.run_child(program, args, env, None, timeout)
    }

    fn run_with_input(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: &[u8],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.run_child(program, args, env, Some(input), timeout)
    }
}

impl StdProcessRunner {
    /// `run` and `run_with_input`: the same spawn, capture, deadline, and kill. Without `input`
    /// stdin is null.
    fn run_child(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        env.apply(&mut command);
        let mut child = command.spawn().map_err(RunError::Spawn)?;
        if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
            // Written on its own thread so a child that does not read cannot block this one.
            // A write error is ignored by design; the thread ends when the pipe closes.
            let input = input.to_vec();
            thread::spawn(move || {
                let _ = stdin.write_all(&input);
            });
        }
        let stdout = child.stdout.take().map(drain);
        let stderr = child.stderr.take().map(drain);

        let deadline = self.timer.now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(error) => {
                    // Best effort: the child is of no use once its state cannot be read.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(RunError::Spawn(error));
                }
            }
            if self.timer.now() >= deadline {
                // The readers are not joined: a grandchild that inherited a pipe could keep it
                // open. They end on their own when the pipe closes.
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::TimedOut);
            }
            self.timer.sleep(POLL_INTERVAL);
        };

        Ok(ProcessOutput {
            status,
            stdout: collect(stdout),
            stderr: collect(stderr),
        })
    }
}

/// Reads `pipe` to its end on a new thread.
fn drain<R: Read + Send + 'static>(mut pipe: R) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        // A read error ends the capture; what was read so far is still the output.
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn collect(reader: Option<JoinHandle<Vec<u8>>>) -> String {
    let bytes = reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A runner for unit tests of its callers: it returns what `outcome` makes and records each call.
#[cfg(test)]
pub struct ScriptedRunner {
    outcome: Box<dyn Fn() -> Result<ProcessOutput, RunError>>,
    calls: std::cell::RefCell<Vec<(std::path::PathBuf, Vec<std::ffi::OsString>)>>,
    envs: std::cell::RefCell<Vec<ChildEnv>>,
    inputs: std::cell::RefCell<Vec<Vec<u8>>>,
}

#[cfg(test)]
impl ScriptedRunner {
    pub fn new(outcome: impl Fn() -> Result<ProcessOutput, RunError> + 'static) -> Self {
        Self {
            outcome: Box::new(outcome),
            calls: std::cell::RefCell::new(Vec::new()),
            envs: std::cell::RefCell::new(Vec::new()),
            inputs: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// A child that exited with `code`, printing `stdout` and `stderr`.
    pub fn exits(code: i32, stdout: &str, stderr: &str) -> Self {
        let (stdout, stderr) = (stdout.to_string(), stderr.to_string());
        Self::new(move || {
            Ok(ProcessOutput {
                status: exit_status(code),
                stdout: stdout.clone(),
                stderr: stderr.clone(),
            })
        })
    }

    /// A runner that answers call *n* with the *n*-th `(exit code, stdout, stderr)`, and every
    /// call after the last with the last.
    pub fn sequence(answers: &[(i32, &str, &str)]) -> Self {
        let answers: Vec<(i32, String, String)> = answers
            .iter()
            .map(|(code, stdout, stderr)| (*code, stdout.to_string(), stderr.to_string()))
            .collect();
        let next = std::cell::Cell::new(0usize);
        Self::new(move || {
            let index = next.get().min(answers.len().saturating_sub(1));
            next.set(next.get() + 1);
            let (code, stdout, stderr) = answers[index].clone();
            Ok(ProcessOutput {
                status: exit_status(code),
                stdout,
                stderr,
            })
        })
    }

    /// The environment of every call so far.
    pub fn envs(&self) -> Vec<ChildEnv> {
        self.envs.borrow().clone()
    }

    /// The stdin input of every call so far, in call order: empty for a call made with `run`.
    pub fn inputs(&self) -> Vec<Vec<u8>> {
        self.inputs.borrow().clone()
    }

    /// The program and arguments of every call so far.
    pub fn calls(&self) -> Vec<(std::path::PathBuf, Vec<std::ffi::OsString>)> {
        self.calls.borrow().clone()
    }
}

#[cfg(test)]
impl Debug for ScriptedRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScriptedRunner")
    }
}

#[cfg(test)]
impl ProcessRunner for ScriptedRunner {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        _timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.envs.borrow_mut().push(env.clone());
        self.calls.borrow_mut().push((
            program.to_path_buf(),
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        ));
        self.inputs.borrow_mut().push(Vec::new());
        (self.outcome)()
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
        if let Some(last) = self.inputs.borrow_mut().last_mut() {
            *last = input.to_vec();
        }
        result
    }
}

/// The status of a child that exited with `code`.
#[cfg(test)]
pub fn exit_status(code: i32) -> ExitStatus {
    std::os::unix::process::ExitStatusExt::from_raw(code << 8)
}

/// The status of a child ended by `signal`.
#[cfg(test)]
pub fn signal_status(signal: i32) -> ExitStatus {
    std::os::unix::process::ExitStatusExt::from_raw(signal)
}

/// Lets a test keep a handle on the runner it gave away.
#[cfg(test)]
impl ProcessRunner for std::rc::Rc<ScriptedRunner> {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.as_ref().run(program, args, env, timeout)
    }

    fn run_with_input(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
        input: &[u8],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.as_ref()
            .run_with_input(program, args, env, input, timeout)
    }
}

/// A foreground runner for unit tests of its callers: it answers `outcome` (an error fails the
/// spawn, an exit status gives a child that has already exited) and records each call (program,
/// arguments, environment).
#[cfg(test)]
#[derive(Clone)]
pub struct ScriptedForeground {
    outcome: std::rc::Rc<dyn Fn() -> io::Result<ExitStatus>>,
    calls: std::rc::Rc<std::cell::RefCell<Vec<ForegroundCall>>>,
}

/// One call to a [`ScriptedForeground`].
#[cfg(test)]
pub type ForegroundCall = (std::path::PathBuf, Vec<OsString>, ChildEnv);

#[cfg(test)]
impl ScriptedForeground {
    pub fn new(outcome: impl Fn() -> io::Result<ExitStatus> + 'static) -> Self {
        Self {
            outcome: std::rc::Rc::new(outcome),
            calls: std::rc::Rc::default(),
        }
    }

    /// A client that exited with `code`.
    pub fn exits(code: i32) -> Self {
        Self::new(move || Ok(exit_status(code)))
    }

    pub fn calls(&self) -> Vec<ForegroundCall> {
        self.calls.borrow().clone()
    }
}

#[cfg(test)]
impl Debug for ScriptedForeground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScriptedForeground")
    }
}

#[cfg(test)]
impl ForegroundRunner for ScriptedForeground {
    fn spawn_foreground(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &ChildEnv,
    ) -> io::Result<Box<dyn ForegroundChild>> {
        self.calls.borrow_mut().push((
            program.to_path_buf(),
            args.iter().map(|arg| (*arg).to_owned()).collect(),
            env.clone(),
        ));
        (self.outcome)().map(|_| Box::new(ExitedChild) as Box<dyn ForegroundChild>)
    }
}

/// A scripted child that has already exited.
#[cfg(test)]
#[derive(Debug)]
struct ExitedChild;

#[cfg(test)]
impl ForegroundChild for ExitedChild {
    fn try_wait(&mut self) -> io::Result<bool> {
        Ok(true)
    }

    fn wait(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Signals that are only recorded: each call is answered from the scripted results in order,
/// then with `Delivered`. Clones share the record.
#[cfg(test)]
#[derive(Clone, Default)]
pub struct RecordingSignals {
    calls: std::rc::Rc<std::cell::RefCell<Vec<(u32, GroupSignal)>>>,
    results: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<io::Result<SignalOutcome>>>>,
}

#[cfg(test)]
impl RecordingSignals {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next unanswered call gets `result`.
    pub fn push_result(&self, result: io::Result<SignalOutcome>) {
        self.results.borrow_mut().push_back(result);
    }

    pub fn calls(&self) -> Vec<(u32, GroupSignal)> {
        self.calls.borrow().clone()
    }

    fn record(&self, pid: u32, signal: GroupSignal) -> io::Result<SignalOutcome> {
        self.calls.borrow_mut().push((pid, signal));
        self.results
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(SignalOutcome::Delivered))
    }
}

#[cfg(test)]
impl Debug for RecordingSignals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecordingSignals")
    }
}

#[cfg(test)]
impl GroupSignals for RecordingSignals {
    fn hangup(&self, pid: u32) -> io::Result<SignalOutcome> {
        self.record(pid, GroupSignal::Hangup)
    }

    fn kill(&self, pid: u32) -> io::Result<SignalOutcome> {
        self.record(pid, GroupSignal::Kill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::ExitStatusExt;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(30);

    /// Writes `body` as a script in `dir`. Tests run it as `sh <script>`, never by executing the
    /// file: a file that is still open for writing in a parallel test thread (inherited across a
    /// concurrent fork) cannot be executed ("Text file busy").
    fn script(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("script");
        fs::write(&path, format!("{body}\n")).unwrap();
        path
    }

    fn run_sh(script: &Path, args: &[&str], timeout: Duration) -> Result<ProcessOutput, RunError> {
        let mut argv: Vec<&OsStr> = vec![script.as_os_str()];
        argv.extend(args.iter().map(OsStr::new));
        StdProcessRunner::new().run(Path::new("/bin/sh"), &argv, &ChildEnv::Inherit, timeout)
    }

    fn run_script(body: &str, timeout: Duration) -> Result<ProcessOutput, RunError> {
        let dir = tempfile::tempdir().unwrap();
        run_sh(&script(dir.path(), body), &[], timeout)
    }

    #[test]
    fn exit_zero_returns_both_streams() {
        let output = run_script("echo out; echo err >&2", LONG).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, "out\n");
        assert_eq!(output.stderr, "err\n");
    }

    #[test]
    fn arguments_reach_the_child() {
        let dir = tempfile::tempdir().unwrap();
        let path = script(dir.path(), "echo \"$*\"");
        let output = run_sh(&path, &["-V", "x"], LONG).unwrap();
        assert_eq!(output.stdout, "-V x\n");
    }

    #[test]
    fn stdin_is_null() {
        // `cat` ends at once only when stdin is at end of file.
        let output = run_script("cat; echo done", LONG).unwrap();
        assert_eq!(output.stdout, "done\n");
    }

    #[test]
    fn run_with_input_feeds_stdin_and_ignores_broken_pipe() {
        let dir = tempfile::tempdir().unwrap();

        // The child reads all of its stdin: the bytes arrive whole, binary-safe, then EOF.
        let path = script(dir.path(), "cat");
        let input = "line one\nline \u{e9}\u{65e5}\n\u{1b}[200~raw";
        let output = StdProcessRunner::new()
            .run_with_input(
                Path::new("/bin/sh"),
                &[path.as_os_str()],
                &ChildEnv::Inherit,
                input.as_bytes(),
                LONG,
            )
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, input);

        // The child closes stdin without reading, and the input is larger than a pipe buffer:
        // the write fails with a broken pipe, which is ignored, and the exit status decides.
        let path = script(dir.path(), "exec 0<&-; echo closed; exit 4");
        let big = vec![b'x'; 300_000];
        let output = StdProcessRunner::new()
            .run_with_input(
                Path::new("/bin/sh"),
                &[path.as_os_str()],
                &ChildEnv::Inherit,
                &big,
                LONG,
            )
            .unwrap();
        assert_eq!(output.status.code(), Some(4));
        assert_eq!(output.stdout, "closed\n");

        // `head -c 0` exits at once without reading.
        let output = StdProcessRunner::new()
            .run_with_input(
                Path::new("/bin/sh"),
                &[OsStr::new("-c"), OsStr::new("head -c 0; echo done")],
                &ChildEnv::Inherit,
                &big,
                LONG,
            )
            .unwrap();
        assert_eq!(output.stdout, "done\n");
    }

    #[test]
    fn scripted_runner_records_inputs_in_call_order() {
        let runner = ScriptedRunner::exits(0, "", "");
        let program = Path::new("/bin/prog");
        runner
            .run_with_input(program, &[], &ChildEnv::Inherit, b"first", LONG)
            .unwrap();
        runner.run(program, &[], &ChildEnv::Inherit, LONG).unwrap();
        runner
            .run_with_input(program, &[], &ChildEnv::Inherit, b"third", LONG)
            .unwrap();
        assert_eq!(
            runner.inputs(),
            [b"first".to_vec(), Vec::new(), b"third".to_vec()]
        );
        assert_eq!(runner.calls().len(), 3);
    }

    #[test]
    fn a_non_zero_exit_is_not_an_error() {
        let output = run_script("echo bad >&2; exit 3", LONG).unwrap();
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stderr, "bad\n");
    }

    #[test]
    fn a_signal_exit_has_no_code() {
        let output = run_script("kill -9 $$", LONG).unwrap();
        assert_eq!(output.status.code(), None);
        assert_eq!(output.status.signal(), Some(9));
    }

    #[test]
    fn output_larger_than_a_pipe_buffer_does_not_block_the_child() {
        let output = run_script("head -c 300000 /dev/zero | tr '\\0' x", LONG).unwrap();
        assert_eq!(output.stdout.len(), 300_000);
    }

    #[test]
    fn a_bad_interpreter_is_a_spawn_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script");
        fs::write(&path, "#!/nonexistent/oxherd-test-interpreter\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let error = StdProcessRunner::new()
            .run(&path, &[], &ChildEnv::Inherit, LONG)
            .unwrap_err();
        assert!(matches!(error, RunError::Spawn(_)), "{error:?}");
    }

    /// Virtual time: `sleep` advances `now` and records the call, and never waits.
    /// Before the first advance it waits for the child to announce itself, so the kill is
    /// aimed at the process that runs `exec sleep`.
    #[derive(Debug, Clone)]
    struct VirtualTimer {
        now: Rc<Cell<Duration>>,
        sleeps: Rc<RefCell<Vec<Duration>>>,
        ready_file: PathBuf,
    }

    impl PollTimer for VirtualTimer {
        fn now(&self) -> Duration {
            self.now.get()
        }

        fn sleep(&self, duration: Duration) {
            if self.sleeps.borrow().is_empty() {
                while !fs::read_to_string(&self.ready_file).is_ok_and(|text| text.ends_with('\n')) {
                    thread::yield_now();
                }
            }
            self.sleeps.borrow_mut().push(duration);
            self.now.set(self.now.get() + duration);
        }
    }

    #[test]
    fn a_child_still_running_at_the_deadline_is_killed_and_reaped() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let program = script(
            dir.path(),
            &format!("echo $$ > '{}'\nexec /bin/sleep 30", pid_file.display()),
        );
        let timer = VirtualTimer {
            now: Rc::new(Cell::new(Duration::ZERO)),
            sleeps: Rc::default(),
            ready_file: pid_file.clone(),
        };
        let runner = StdProcessRunner::with_timer(Box::new(timer.clone()));
        let timeout = Duration::from_secs(2);

        let result = runner.run(
            Path::new("/bin/sh"),
            &[program.as_os_str()],
            &ChildEnv::Inherit,
            timeout,
        );

        assert!(matches!(result, Err(RunError::TimedOut)), "{result:?}");
        assert!(
            timer.now.get() >= timeout,
            "stopped at {:?}",
            timer.now.get()
        );
        assert!(timer.sleeps.borrow().iter().all(|d| *d == POLL_INTERVAL));
        // `kill -0` succeeds for a running process and for an unreaped zombie alike, so a
        // failure proves the child was both killed and waited for before `run` returned.
        let pid = fs::read_to_string(&pid_file).unwrap();
        let probe = Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!probe.success(), "process {} still exists", pid.trim());
    }

    #[test]
    fn exactly_clears_the_environment_and_sets_only_the_listed_variables() {
        let dir = tempfile::tempdir().unwrap();
        let path = script(
            dir.path(),
            "echo \"A=$A\"; echo \"HOME=$HOME\"; echo \"PATH=$PATH\"",
        );
        let env = ChildEnv::Exactly(vec![(OsString::from("A"), OsString::from("one"))]);
        let output = StdProcessRunner::new()
            .run(Path::new("/bin/sh"), &[path.as_os_str()], &env, LONG)
            .unwrap();
        // `sh` fills in a default PATH when none is set; HOME stays empty.
        assert!(
            output.stdout.starts_with("A=one\nHOME=\n"),
            "{:?}",
            output.stdout
        );
    }

    #[test]
    fn inherit_passes_this_process_environment() {
        let dir = tempfile::tempdir().unwrap();
        let path = script(dir.path(), "test -n \"$PATH\" && echo inherited");
        let output = run_sh(&path, &[], LONG).unwrap();
        assert_eq!(output.stdout, "inherited\n");
    }

    #[test]
    fn spawn_foreground_try_wait_then_exit() {
        let dir = tempfile::tempdir().unwrap();

        // (a) held on a gate file: still running until the file exists.
        let gate = dir.path().join("gate");
        let gated = format!(
            "while [ ! -e '{}' ]; do sleep 0.05; done; exit 3",
            gate.display()
        );
        let mut child = StdForegroundRunner
            .spawn_foreground(
                Path::new("/bin/sh"),
                &[OsStr::new("-c"), OsStr::new(&gated)],
                &ChildEnv::Inherit,
            )
            .unwrap();
        assert!(!child.try_wait().unwrap());
        assert!(!child.try_wait().unwrap());
        fs::write(&gate, "").unwrap();
        while !child.try_wait().unwrap() {
            thread::sleep(Duration::from_millis(10));
        }
        child.wait().unwrap();

        // (b) exits at once: only the final answer is asserted.
        let mut child = StdForegroundRunner
            .spawn_foreground(
                Path::new("/bin/sh"),
                &[OsStr::new("-c"), OsStr::new("exit 3")],
                &ChildEnv::Inherit,
            )
            .unwrap();
        let mut answer = child.try_wait().unwrap();
        while !answer {
            thread::sleep(Duration::from_millis(10));
            answer = child.try_wait().unwrap();
        }
        assert!(answer);
        child.wait().unwrap();
    }

    #[test]
    fn a_foreground_child_gets_exactly_the_given_environment() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let path = script(
            dir.path(),
            &format!("echo \"$A|$HOME\" > '{}'", out.display()),
        );
        let env = ChildEnv::Exactly(vec![(OsString::from("A"), OsString::from("one"))]);
        let mut child = StdForegroundRunner
            .spawn_foreground(Path::new("/bin/sh"), &[path.as_os_str()], &env)
            .unwrap();
        child.wait().unwrap();
        assert_eq!(fs::read_to_string(out).unwrap(), "one|\n");
    }

    #[test]
    fn a_missing_foreground_program_is_an_io_error() {
        let error = StdForegroundRunner
            .spawn_foreground(
                Path::new("/nonexistent/oxherd-test"),
                &[],
                &ChildEnv::Inherit,
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn pid_zero_and_one_are_refused_without_a_syscall() {
        for pid in [0, 1] {
            for result in [SystemSignals.hangup(pid), SystemSignals.kill(pid)] {
                let error = result.unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "pid {pid}");
                assert!(error.to_string().contains(&pid.to_string()));
            }
        }
    }

    #[test]
    fn a_pid_that_does_not_fit_a_pid_t_is_refused() {
        let error = SystemSignals.kill(u32::MAX).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    /// Starts `sleep` as the leader of a new process group.
    fn sleeper() -> std::process::Child {
        use std::os::unix::process::CommandExt;
        Command::new("sleep")
            .arg("30")
            .process_group(0)
            .stdin(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn hangup_reaches_the_group_of_a_real_child() {
        let mut child = sleeper();
        let outcome = SystemSignals.hangup(child.id()).unwrap();
        assert_eq!(outcome, SignalOutcome::Delivered);
        assert_eq!(child.wait().unwrap().signal(), Some(1));
    }

    #[test]
    fn kill_reaches_the_group_of_a_real_child() {
        let mut child = sleeper();
        let outcome = SystemSignals.kill(child.id()).unwrap();
        assert_eq!(outcome, SignalOutcome::Delivered);
        assert_eq!(child.wait().unwrap().signal(), Some(9));
    }

    #[test]
    fn a_group_that_is_gone_is_not_an_error() {
        let mut child = sleeper();
        let pid = child.id();
        child.kill().unwrap();
        child.wait().unwrap();
        // The child is reaped, so the group no longer exists.
        assert_eq!(SystemSignals.hangup(pid).unwrap(), SignalOutcome::Gone);
        assert_eq!(SystemSignals.kill(pid).unwrap(), SignalOutcome::Gone);
    }

    #[test]
    fn recording_signals_record_and_answer_in_order() {
        let signals = RecordingSignals::new();
        signals.push_result(Ok(SignalOutcome::Gone));
        signals.push_result(Err(io::Error::from_raw_os_error(1)));
        assert_eq!(signals.hangup(7).unwrap(), SignalOutcome::Gone);
        assert!(signals.kill(7).is_err());
        assert_eq!(signals.kill(8).unwrap(), SignalOutcome::Delivered);
        assert_eq!(
            signals.calls(),
            [
                (7, GroupSignal::Hangup),
                (7, GroupSignal::Kill),
                (8, GroupSignal::Kill)
            ]
        );
    }

    #[test]
    fn std_timer_moves_forward() {
        let timer = StdPollTimer::default();
        let before = timer.now();
        timer.sleep(Duration::from_millis(1));
        assert!(timer.now() > before);
    }
}
