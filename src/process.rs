//! Child process runner with timeout.

use std::ffi::OsStr;
use std::fmt::Debug;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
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

/// Runs one program to completion under a deadline.
pub trait ProcessRunner: Debug {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError>;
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
        timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(RunError::Spawn)?;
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
}

#[cfg(test)]
impl ScriptedRunner {
    pub fn new(outcome: impl Fn() -> Result<ProcessOutput, RunError> + 'static) -> Self {
        Self {
            outcome: Box::new(outcome),
            calls: std::cell::RefCell::new(Vec::new()),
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
        _timeout: Duration,
    ) -> Result<ProcessOutput, RunError> {
        self.calls.borrow_mut().push((
            program.to_path_buf(),
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        ));
        (self.outcome)()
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
        StdProcessRunner::new().run(Path::new("/bin/sh"), &argv, timeout)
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
        let error = StdProcessRunner::new().run(&path, &[], LONG).unwrap_err();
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

        let result = runner.run(Path::new("/bin/sh"), &[program.as_os_str()], timeout);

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
    fn std_timer_moves_forward() {
        let timer = StdPollTimer::default();
        let before = timer.now();
        timer.sleep(Duration::from_millis(1));
        assert!(timer.now() > before);
    }
}
