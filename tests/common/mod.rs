//! Shared helpers for the integration tests: temp environments, fake executables,
//! the binary runner, directory snapshots, a throwaway tmux server, and `wait_until`.
#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const LIVENESS_DEADLINE: Duration = Duration::from_secs(10);

/// A per-test temp directory with `bin/` (the whole `PATH`) and `home/`.
pub struct TempEnv {
    dir: TempDir,
}

impl TempEnv {
    pub fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("oxherd-test-")
            .tempdir()
            .unwrap();
        fs::create_dir(dir.path().join("bin")).unwrap();
        fs::create_dir(dir.path().join("home")).unwrap();
        Self { dir }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn bin(&self) -> PathBuf {
        self.root().join("bin")
    }

    pub fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    /// Value for `PATH`: the temp `bin/` only.
    pub fn path_value(&self) -> OsString {
        self.bin().into_os_string()
    }

    /// Value for `HOME`.
    pub fn home_value(&self) -> OsString {
        self.home().into_os_string()
    }

    /// Value for `XDG_STATE_HOME` (the directory is not created).
    pub fn xdg_state_home_value(&self) -> OsString {
        self.root().join("xdg-state").into_os_string()
    }

    /// File the logging fake tmux appends to (`$OXHERD_FAKE_TMUX_LOG`).
    pub fn tmux_log_path(&self) -> PathBuf {
        self.root().join("fake-tmux.log")
    }

    pub fn tmux_log_lines(&self) -> Vec<String> {
        match fs::read_to_string(self.tmux_log_path()) {
            Ok(text) => text.lines().map(str::to_owned).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Writes `body` as an executable-or-not script named `name` in `bin/`.
    pub fn write_script(&self, name: &str, body: &str, mode: u32) -> PathBuf {
        let path = self.bin().join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    /// tmux that logs `"$*"` to `$OXHERD_FAKE_TMUX_LOG` and prints `tmux 3.4`.
    pub fn fake_tmux_ok(&self) -> PathBuf {
        self.write_script(
            "tmux",
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$OXHERD_FAKE_TMUX_LOG\"\necho \"tmux 3.4\"\n",
            0o755,
        )
    }

    /// tmux that prints `stderr_text` on stderr and exits 1.
    pub fn fake_tmux_failing(&self, stderr_text: &str) -> PathBuf {
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' '{}' >&2\nexit 1\n",
            stderr_text.replace('\'', "'\\''")
        );
        self.write_script("tmux", &body, 0o755)
    }

    /// tmux that exits non-zero with `stdout_text` on stdout and nothing on stderr.
    pub fn fake_tmux_failing_stdout(&self, stdout_text: &str) -> PathBuf {
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' '{}'\nexit 1\n",
            stdout_text.replace('\'', "'\\''")
        );
        self.write_script("tmux", &body, 0o755)
    }

    /// tmux that never answers. `PATH` is only the temp `bin/`, so `sleep` is
    /// addressed by absolute path.
    pub fn fake_tmux_slow(&self) -> PathBuf {
        self.write_script("tmux", "#!/bin/sh\nexec /bin/sleep 30\n", 0o755)
    }

    /// tmux that is present but not executable (mode `0644`).
    pub fn fake_tmux_not_executable(&self) -> PathBuf {
        self.write_script("tmux", "#!/bin/sh\necho \"tmux 3.4\"\n", 0o644)
    }

    /// tmux whose `#!` interpreter does not exist (spawn fails).
    pub fn fake_tmux_bad_interpreter(&self) -> PathBuf {
        self.write_script("tmux", "#!/nonexistent/oxherd-test-interpreter\n", 0o755)
    }

    /// Fake agent tool (`claude`, `antigravity`): `exit 0`.
    pub fn fake_tool(&self, name: &str) -> PathBuf {
        self.write_script(name, "#!/bin/sh\nexit 0\n", 0o755)
    }

    /// Symlink `bin/tmux` to the real tmux found on the test process `PATH`.
    pub fn symlink_real_tmux(&self) -> PathBuf {
        let link = self.bin().join("tmux");
        symlink(real_tmux(), &link).unwrap();
        link
    }

    /// A command running the built binary with a cleared environment holding only
    /// `PATH`, `HOME` and `OXHERD_FAKE_TMUX_LOG` (R-01, R-17).
    pub fn binary_command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oxherd"));
        command
            .env_clear()
            .env("PATH", self.path_value())
            .env("HOME", self.home_value())
            .env("OXHERD_FAKE_TMUX_LOG", self.tmux_log_path());
        command
    }

    pub fn run_binary(&self) -> BinaryRun {
        run_command(self.binary_command())
    }
}

/// Real tmux found by walking the test process `PATH` (only to locate it).
pub fn real_tmux() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("tmux"))
        .find(|candidate| candidate.is_file())
        .expect("tmux is not installed on PATH")
}

pub struct BinaryRun {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl BinaryRun {
    pub fn code(&self) -> Option<i32> {
        self.status.code()
    }
}

/// Runs `command` with piped stdio and returns status, stdout and stderr.
pub fn run_command(mut command: Command) -> BinaryRun {
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.wait_with_output().unwrap();
    BinaryRun {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntrySnapshot {
    Dir { mode: u32 },
    File { mode: u32, bytes: Vec<u8> },
    Symlink { target: PathBuf },
}

pub type DirSnapshot = BTreeMap<PathBuf, EntrySnapshot>;

/// Names, modes and bytes of everything under `root` (paths relative to `root`).
/// A missing `root` yields an empty snapshot.
pub fn snapshot_dir(root: &Path) -> DirSnapshot {
    let mut entries = DirSnapshot::new();
    collect_snapshot(root, root, &mut entries);
    entries
}

fn collect_snapshot(root: &Path, dir: &Path, entries: &mut DirSnapshot) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir {
        let path = entry.unwrap().path();
        let relative = path.strip_prefix(root).unwrap().to_path_buf();
        let metadata = fs::symlink_metadata(&path).unwrap();
        let mode = metadata.permissions().mode() & 0o7777;
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&path).unwrap();
            entries.insert(relative, EntrySnapshot::Symlink { target });
        } else if metadata.is_dir() {
            entries.insert(relative, EntrySnapshot::Dir { mode });
            collect_snapshot(root, &path, entries);
        } else {
            let bytes = fs::read(&path).unwrap();
            entries.insert(relative, EntrySnapshot::File { mode, bytes });
        }
    }
}

static SERVER_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A throwaway tmux server on socket `oxherd-test-<pid>-<n>` with `TMUX_TMPDIR`
/// inside the test temp dir. Never touches the socket `oxherd`. `kill-server` on drop.
pub struct TmuxTestServer {
    socket: String,
    tmux_tmpdir: PathBuf,
}

impl TmuxTestServer {
    pub fn new(env: &TempEnv) -> Self {
        let n = SERVER_COUNTER.fetch_add(1, Ordering::SeqCst);
        let tmux_tmpdir = env.root().join("tmux-tmp");
        fs::create_dir_all(&tmux_tmpdir).unwrap();
        fs::set_permissions(&tmux_tmpdir, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            socket: format!("oxherd-test-{}-{}", std::process::id(), n),
            tmux_tmpdir,
        }
    }

    pub fn socket(&self) -> &str {
        &self.socket
    }

    /// Runs `tmux -L <socket> <args>` and returns stdout; panics on a non-zero exit.
    pub fn tmux(&self, args: &[&str]) -> String {
        let output = self.tmux_output(args);
        assert!(
            output.status.success(),
            "tmux {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn tmux_output(&self, args: &[&str]) -> std::process::Output {
        Command::new(real_tmux())
            .env_clear()
            .env("TMUX_TMPDIR", &self.tmux_tmpdir)
            .env("PATH", "/usr/bin:/bin")
            .arg("-L")
            .arg(&self.socket)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    /// `new-session -d -s <name> -x <width> -y <height> [shell_command]`.
    pub fn new_session(&self, name: &str, width: u16, height: u16, shell_command: Option<&str>) {
        let (width, height) = (width.to_string(), height.to_string());
        let mut args = vec!["new-session", "-d", "-s", name, "-x", &width, "-y", &height];
        if let Some(command) = shell_command {
            args.push(command);
        }
        self.tmux(&args);
    }

    /// `capture-pane -p -t <target>`.
    pub fn capture_pane(&self, target: &str) -> String {
        self.tmux(&["capture-pane", "-p", "-t", target])
    }

    pub fn send_keys(&self, target: &str, keys: &[&str]) {
        let mut args = vec!["send-keys", "-t", target];
        args.extend_from_slice(keys);
        self.tmux(&args);
    }

    /// `display -p -t <target> <format>` without the trailing newline.
    pub fn display(&self, target: &str, format: &str) -> String {
        let out = self.tmux(&["display", "-p", "-t", target, format]);
        out.strip_suffix('\n').unwrap_or(&out).to_owned()
    }
}

impl Drop for TmuxTestServer {
    fn drop(&mut self) {
        let _ = self.tmux_output(&["kill-server"]);
    }
}

/// Re-checks `predicate` every 20 ms and returns as soon as it holds. The 10 s
/// deadline is a liveness guard: on expiry the test panics naming `what`.
pub fn wait_until(what: &str, predicate: impl FnMut() -> bool) {
    wait_until_observed(what, predicate, |held| *held);
}

/// Like [`wait_until`], but `observe` yields a value that `done` judges; the panic
/// on expiry names `what` and the last observed value.
pub fn wait_until_observed<T: Debug>(
    what: &str,
    mut observe: impl FnMut() -> T,
    done: impl Fn(&T) -> bool,
) {
    let start = Instant::now();
    loop {
        let observed = observe();
        if done(&observed) {
            return;
        }
        if start.elapsed() >= LIVENESS_DEADLINE {
            panic!("wait_until timed out waiting for {what}; last observed: {observed:?}");
        }
        thread::sleep(POLL_INTERVAL);
    }
}

// ---- main screen helpers shared by `tui_e2e` and `budgets` ----

/// Pane name used by the throwaway server.
pub const SESSION: &str = "main";

/// The 40×7 example of contracts/main-screen.md (both tools present, valid state).
pub const SCREEN_40X7: [&str; 7] = [
    "",
    "",
    "         Add a project to begin",
    "",
    "",
    "",
    "q Quit",
];

/// The same screen at width 50: the hint starts at column `floor((50 - 22) / 2)` = 14.
pub const SCREEN_50X7: [&str; 7] = [
    "",
    "",
    "              Add a project to begin",
    "",
    "",
    "",
    "q Quit",
];

/// Environment with the real `tmux` plus fake `claude` and `antigravity` on `PATH`.
pub fn env_with_both_tools() -> TempEnv {
    let env = TempEnv::new();
    env.symlink_real_tmux();
    env.fake_tool("claude");
    env.fake_tool("antigravity");
    env
}

pub fn exit_file(env: &TempEnv) -> std::path::PathBuf {
    env.root().join("exit")
}

/// Starts the binary in a detached `width`×`height` pane. The shell records the exit status
/// in the exit file and then lingers, so the pane (and its terminal state) stays inspectable.
pub fn start_oxherd(env: &TempEnv, server: &TmuxTestServer, width: u16, height: u16) {
    let command = format!(
        "env -i PATH='{path}' HOME='{home}' TERM=xterm-256color '{bin}'; echo exit=$? > '{exit}'; sleep 30",
        path = env.path_value().to_string_lossy(),
        home = env.home_value().to_string_lossy(),
        bin = env!("CARGO_BIN_EXE_oxherd"),
        exit = exit_file(env).display(),
    );
    server.new_session(SESSION, width, height, Some(&command));
}

/// Screen text without trailing blanks on each line or trailing empty lines, so the
/// comparison does not depend on how tmux pads the captured rows.
pub fn normalized(screen: &str) -> Vec<String> {
    let mut lines: Vec<String> = screen
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

pub fn expected(lines: &[&str]) -> Vec<String> {
    normalized(&lines.join("\n"))
}

pub fn wait_for_screen(server: &TmuxTestServer, what: &str, lines: &[&str]) {
    let want = expected(lines);
    wait_until_observed(
        what,
        || normalized(&server.capture_pane(SESSION)),
        |seen| *seen == want,
    );
}

pub fn wait_for_exit_file(env: &TempEnv) -> String {
    let path = exit_file(env);
    // The shell creates the file before it writes the status: wait for the content.
    wait_until_observed(
        "the exit file",
        || fs::read_to_string(&path).ok(),
        |content| content.as_deref().is_some_and(|text| !text.is_empty()),
    );
    fs::read_to_string(&path).unwrap()
}
