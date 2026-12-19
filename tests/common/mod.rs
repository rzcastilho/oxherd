//! Shared helpers for the integration tests: temp environments, fake executables,
//! the binary runner, directory snapshots, a throwaway tmux server, and `wait_until`.
#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, LaunchEnv, Launched, run_launch};
use oxherd::platform::oxherd_home;
use oxherd::projects::ProjectId;
use oxherd::session_host::Handle;
use oxherd::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
use oxherd::ui::render::render_content as render;
use oxherd::ui::terminal::RecordingBell;
use oxherd::ui::{App, Selected, Services};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Span;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

/// Held while a process is spawned by tests that need their spawns in one order. Scripts are
/// written by [`write_executable`], which needs no lock.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

/// Runs `action` with [`SPAWN_LOCK`] held.
pub fn serialized<T>(action: impl FnOnce() -> T) -> T {
    let _held = SPAWN_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    action()
}

/// Writes the executable `path` through a child process, which opens, writes and closes it. This
/// test process never holds the script open for writing, so no child forked by another test
/// thread can inherit such a descriptor, and running the script never fails with "Text file
/// busy" (ETXTBSY), whatever spawns at the same time.
pub fn write_executable(path: &Path, body: impl AsRef<[u8]>, mode: u32) {
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$0\" && chmod \"$1\" \"$0\""])
        .arg(path)
        .arg(format!("{mode:o}"))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write as _;
        let mut stdin = writer.stdin.take().unwrap();
        stdin.write_all(body.as_ref()).unwrap();
    }
    let status = writer.wait().unwrap();
    assert!(status.success(), "writing {path:?}: {status}");
}

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const LIVENESS_DEADLINE: Duration = Duration::from_secs(10);

/// The real `$HOME/.oxherd` of the test process, when it existed before the first test environment
/// was made. A test that leaves `HOME` unset would create it; the residue check tells that apart
/// from a folder a person keeps there.
fn real_oxherd_home() -> Option<(PathBuf, bool)> {
    static AT_START: OnceLock<Option<(PathBuf, bool)>> = OnceLock::new();
    AT_START
        .get_or_init(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from)?;
            let folder = home.join(".oxherd");
            let existed = folder.exists();
            Some((folder, existed))
        })
        .clone()
}

/// A per-test temp directory with `bin/` (the whole `PATH`) and `home/`.
pub struct TempEnv {
    _dir: TempDir,
    /// The temp folder's canonical path: on macOS the temp folder sits under the `/var` symlink, and git
    /// and the shell report `/private/var`, so every path handed out starts from this one.
    root: PathBuf,
    /// Whether the test opted in to the main session (feature 023, P-A8): without it, the launch
    /// helpers seed a state with the setting off, so a screen keeps the rows the test expects.
    main_session: bool,
}

impl TempEnv {
    pub fn new() -> Self {
        let _ = real_oxherd_home();
        let dir = tempfile::Builder::new()
            .prefix("oxherd-test-")
            .tempdir()
            .unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        fs::create_dir(root.join("home")).unwrap();
        Self {
            _dir: dir,
            root,
            main_session: false,
        }
    }

    /// Opts in to the main session: the launch helpers leave the state as the test made it, so
    /// the setting keeps its default (on).
    pub fn with_main_session(mut self) -> Self {
        self.main_session = true;
        self
    }

    /// Whether the test opted in to the main session.
    pub fn main_session(&self) -> bool {
        self.main_session
    }

    /// Writes the default state of version 15 with `settings.main_session` off, unless the test
    /// opted in or already seeded a state of its own. Called by the helpers that start the manager
    /// on a terminal (P-A8, research MS-19): [`start_oxherd`] and [`launch_in_process`].
    fn seed_main_off_unless_opted_in(&self) {
        if !self.main_session && !state_dir(self).join("state.json").exists() {
            seed_state_main_off(self);
        }
    }

    /// Writes `home/.claude/settings.json` and `home/.claude.json` with fixed content and returns
    /// their hashes, to compare after a start (SC-006, research MS-19).
    pub fn seed_tool_config_sentinels(&self) -> ToolConfigSentinels {
        let home = self.home();
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::write(
            home.join(".claude/settings.json"),
            "{\"sentinel\": \"settings\"}\n",
        )
        .unwrap();
        fs::write(home.join(".claude.json"), "{\"sentinel\": \"claude\"}\n").unwrap();
        let sentinels = ToolConfigSentinels { home };
        let before = sentinels.hashes();
        assert!(before.iter().all(Option::is_some), "{before:?}");
        sentinels
    }

    pub fn root(&self) -> &Path {
        &self.root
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
        write_executable(&path, body, mode);
        path
    }

    /// tmux that logs `"$*"` to `$OXHERD_FAKE_TMUX_LOG`. It prints `tmux 3.4`
    /// for `-V` only. Every other command prints nothing and exits 0, which
    /// reads as an empty listing.
    pub fn fake_tmux_ok(&self) -> PathBuf {
        self.write_script(
            "tmux",
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$OXHERD_FAKE_TMUX_LOG\"\n\
             if [ \"$1\" = \"-V\" ]; then echo \"tmux 3.4\"; fi\n",
            0o755,
        )
    }

    /// Like [`Self::fake_tmux_ok`], but `list-panes` lists one live pane per host name in `hosts`.
    pub fn fake_tmux_listing(&self, hosts: &[&str]) -> PathBuf {
        let panes: String = hosts
            .iter()
            .map(|host| format!("printf '%s\\t1\\t0\\t\\n' '{host}'\n"))
            .collect();
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$OXHERD_FAKE_TMUX_LOG\"\n\
             if [ \"$1\" = \"-V\" ]; then echo \"tmux 3.4\"; fi\n\
             case \"$*\" in *list-panes*)\n{panes};;\nesac\n"
        );
        self.write_script("tmux", &body, 0o755)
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

    /// Fake agent tool that prints `line` and exits with `status`, as a tool that dies at launch.
    pub fn fake_tool_printing_and_exiting(&self, name: &str, line: &str, status: i32) -> PathBuf {
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' {}\nexit {status}\n",
            sh_quote(line)
        );
        self.write_script(name, &body, 0o755)
    }

    /// Fake agent tool that prints `line` and then sleeps until it is killed. `PATH` is the temp
    /// `bin/` only, so it sleeps through `/bin/sleep`.
    pub fn fake_tool_printing_then_sleeping(&self, name: &str, line: &str) -> PathBuf {
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' {}\nwhile :; do /bin/sleep 1; done\n",
            sh_quote(line)
        );
        self.write_script(name, &body, 0o755)
    }

    /// The file whose existence releases [`Self::fake_antigravity_waiting_for_ready`].
    pub fn antigravity_ready_trigger(&self) -> PathBuf {
        self.root().join("ready")
    }

    /// The file [`Self::fake_antigravity_waiting_for_ready`] copies its standard input to.
    pub fn antigravity_input_path(&self) -> PathBuf {
        self.root().join("input")
    }

    /// The file [`Self::fake_antigravity_recording_launch`] writes.
    pub fn antigravity_launch_record_path(&self) -> PathBuf {
        self.root().join("launch-record")
    }

    /// Fake `antigravity`: prints a `Loading workspace…` screen and waits until the file
    /// [`Self::antigravity_ready_trigger`] exists (the test decides when, not a timer), prints a
    /// bordered input box with `│ > │`, then copies standard input to
    /// [`Self::antigravity_input_path`]. `PATH` is the temp `bin/` only, so it uses `/bin/sleep`
    /// and `/bin/cat`.
    pub fn fake_antigravity_waiting_for_ready(&self) -> PathBuf {
        let body = format!(
            "#!/bin/sh\n\
             printf '%s\\n' 'Loading workspace…'\n\
             while [ ! -e {trigger} ]; do /bin/sleep 0.05; done\n\
             printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
             exec /bin/cat > {input}\n",
            trigger = sh_quote(&self.antigravity_ready_trigger().to_string_lossy()),
            input = sh_quote(&self.antigravity_input_path().to_string_lossy()),
        );
        self.write_script("agy", &body, 0o755)
    }

    /// Fake `antigravity` that records how it was started to
    /// [`Self::antigravity_launch_record_path`] as three lines (`args=<$#>`, `pwd=<directory>`,
    /// `marker=set|unset` for the environment variable `marker`), prints a ready input box, and
    /// sleeps until it is killed.
    pub fn fake_antigravity_recording_launch(&self, marker: &str) -> PathBuf {
        let body = format!(
            "#!/bin/sh\n\
             {{\n\
             printf 'args=%s\\n' \"$#\"\n\
             printf 'pwd=%s\\n' \"$(pwd)\"\n\
             if [ -n \"${{{marker}+x}}\" ]; then echo marker=set; else echo marker=unset; fi\n\
             }} > {record}\n\
             printf '%s\\n' '╭──────────╮' '│ >        │' '╰──────────╯'\n\
             while :; do /bin/sleep 1; done\n",
            record = sh_quote(&self.antigravity_launch_record_path().to_string_lossy()),
        );
        self.write_script("agy", &body, 0o755)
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

    /// Runs the binary with no terminal, so it never reaches the main screen and never starts a
    /// main session: it does not seed the setting off, which would also touch the disk a launch
    /// that fails early must leave as it was (SC-004).
    pub fn run_binary(&self) -> BinaryRun {
        run_command(self.binary_command())
    }

    /// Runs `oxherd ctl <args>` with this environment's own `HOME` and captures stdout, stderr
    /// and the exit code (feature 021).
    pub fn run_ctl(&self, args: &[&str]) -> BinaryRun {
        let mut command = self.binary_command();
        command.arg("ctl").args(args);
        run_command(command)
    }

    /// Runs `oxherd <args>` as given, for the forms that are not `ctl`.
    pub fn run_with_args(&self, args: &[&str]) -> BinaryRun {
        let mut command = self.binary_command();
        command.args(args);
        run_command(command)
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

/// A private `TMUX_TMPDIR` in `/tmp`. A socket path must fit `sun_path` (104 bytes on macOS),
/// and the default temp folder of macOS (`/var/folders/…/T/`) is too long for it.
fn tmux_tempdir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("/tmp")
        .unwrap()
}

/// A throwaway tmux server on socket `oxherd-test-<pid>-<n>` with its own `TMUX_TMPDIR` in
/// `/tmp`. Never touches the socket `oxherd`. `kill-server` on drop.
pub struct TmuxTestServer {
    socket: String,
    tmux_tmpdir: TempDir,
}

impl TmuxTestServer {
    pub fn new(_env: &TempEnv) -> Self {
        let n = SERVER_COUNTER.fetch_add(1, Ordering::SeqCst);
        let tmux_tmpdir = tmux_tempdir("oxherd-tmux-");
        Self {
            socket: format!("oxherd-test-{}-{}", std::process::id(), n),
            tmux_tmpdir,
        }
    }

    pub fn socket(&self) -> &str {
        &self.socket
    }

    /// The private `TMUX_TMPDIR` of this server. A binary started in one of its panes is given
    /// it too, so its session host (socket `oxherd`) is private to the test: never the one of
    /// the developer, and never the one of another test.
    pub fn tmux_tmpdir(&self) -> &Path {
        self.tmux_tmpdir.path()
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
            .env("TMUX_TMPDIR", self.tmux_tmpdir.path())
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
        // The session host of a binary started in a pane, when it made one.
        let _ = Command::new(real_tmux())
            .env_clear()
            .env("TMUX_TMPDIR", self.tmux_tmpdir.path())
            .env("PATH", "/usr/bin:/bin")
            .args(["-L", "oxherd", "kill-server"])
            .stdin(Stdio::null())
            .output();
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

// ---- project helpers that need no new library type ----

/// `fs::canonicalize` of `path`; expected paths are built from this, never from a literal.
pub fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

/// Runs git on `dir` with the host configuration switched off; returns its standard output.
pub fn git_output(dir: &Path, args: &[&str]) -> String {
    let output = serialized(|| {
        Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "init.defaultBranch=main",
                // No background maintenance after a commit: its lock file in `.git/objects`
                // would come and go between the snapshots a test compares.
                "-c",
                "maintenance.auto=false",
            ])
            .args(args)
            .output()
    })
    .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Like [`git_output`], for a command whose output does not matter.
fn git(dir: &Path, args: &[&str]) {
    git_output(dir, args);
}

/// `git init` in `dir` followed by an empty initial commit.
pub fn git_init(dir: &Path) {
    git(dir, &["init", "-q"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "init"]);
}

/// A new linked worktree of `repo` at `dir`, on a new branch named after `dir`.
pub fn git_worktree_add(repo: &Path, dir: &Path) {
    let branch = format!("wt-{}", dir.file_name().unwrap().to_string_lossy());
    git(
        repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            &branch,
            dir.to_str().unwrap(),
        ],
    );
}

#[derive(Serialize)]
struct StateFile<'a> {
    version: u32,
    next_project_id: u64,
    projects: Vec<StateProject<'a>>,
}

#[derive(Serialize)]
struct StateProject<'a> {
    id: u64,
    name: &'a str,
    path: &'a str,
    repository: bool,
    folded: bool,
}

/// A version-2 `state.json` (no session fields): what an earlier build wrote. Pretty, trailing
/// newline. Each project is `(id, name, path, repository, folded)`.
pub fn state_json_v2(next_project_id: u64, projects: &[(u64, &str, &str, bool, bool)]) -> String {
    let file = StateFile {
        version: 2,
        next_project_id,
        projects: projects
            .iter()
            .map(|&(id, name, path, repository, folded)| StateProject {
                id,
                name,
                path,
                repository,
                folded,
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    text
}

/// A version-13 `state.json` with no sessions and the default settings, as this build writes it
/// for projects alone. Each project is `(id, name, path, repository, folded)`.
pub fn state_json(next_project_id: u64, projects: &[(u64, &str, &str, bool, bool)]) -> String {
    state_json_v17(next_project_id, projects, 1, &[], true, false)
}

/// What a write holds after a seeded file was loaded and a project change was saved: the file of
/// [`state_json`], with the main session setting off as the seeds of the test helpers have it
/// (P-A8).
pub fn state_json_written(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
) -> String {
    state_json_v17(next_project_id, projects, 1, &[], true, false)
}

/// The `~/.oxherd` folder the binary resolves for `env`.
pub fn oxherd_dir(env: &TempEnv) -> PathBuf {
    let launch_env = LaunchEnv {
        path: Some(env.path_value()),
        home: Some(env.home_value()),
        xdg_state_home: None,
        launch_dir: None,
        agent_env: Vec::new(),
        program: None,
    };
    oxherd_home(&launch_env).unwrap()
}

/// The state directory the binary resolves for `env`: `$HOME/.oxherd/state`. The launch
/// environment sets no `XDG_STATE_HOME`.
pub fn state_dir(env: &TempEnv) -> PathBuf {
    oxherd_dir(env).join("state")
}

/// Creates the state directory (mode `0700`) and writes `text` as `state.json` (mode `0600`).
pub fn seed_state(env: &TempEnv, text: &str) {
    let dir = state_dir(env);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let file = dir.join("state.json");
    fs::write(&file, text).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The bytes of `state.json`.
pub fn read_state(env: &TempEnv) -> Vec<u8> {
    fs::read(state_dir(env).join("state.json")).unwrap()
}

/// The control folder the binary resolves for `env`: `$HOME/.oxherd/control`.
pub fn control_dir(env: &TempEnv) -> PathBuf {
    oxherd_dir(env).join("control")
}

/// The file names in `control/<folder>` (`requests` or `responses`), sorted; empty when the
/// folder is missing.
pub fn control_files(env: &TempEnv, folder: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(control_dir(env).join(folder)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The names in `control/requests`.
pub fn request_files(env: &TempEnv) -> Vec<String> {
    control_files(env, "requests")
}

/// The names in `control/responses`.
pub fn response_files(env: &TempEnv) -> Vec<String> {
    control_files(env, "responses")
}

/// Writes `bytes` as `control/requests/<name>` (mode `0600`), making the folders when missing,
/// the way a client or a stray file would leave it.
pub fn write_request_file(env: &TempEnv, name: &str, bytes: &[u8]) {
    let dir = control_dir(env).join("requests");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let file = dir.join(name);
    fs::write(&file, bytes).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
}

// ---- acting control verbs (feature 022): `ctl send`, `ctl spawn`, `ctl stop` ----

/// A project the test registered: its display name and its repository directory.
#[derive(Debug, Clone)]
pub struct RegisteredRepo {
    pub name: String,
    pub path: PathBuf,
}

/// Creates `<root>/<name>` as a git repository, with one empty commit when `with_commit` and
/// with none otherwise (an unborn branch), and registers every one of `repos` as a project of
/// `env` in a fresh `state.json`, with ids from 1 in the order given. Each item is
/// `(name, with_commit)`; the name is also the project's display name.
pub fn register_repositories(env: &TempEnv, repos: &[(&str, bool)]) -> Vec<RegisteredRepo> {
    let registered: Vec<RegisteredRepo> = repos
        .iter()
        .map(|&(name, with_commit)| {
            let path = env.root().join(name);
            fs::create_dir_all(&path).unwrap();
            if with_commit {
                git_init(&path);
            } else {
                git(&path, &["init", "-q"]);
            }
            RegisteredRepo {
                name: name.to_string(),
                path,
            }
        })
        .collect();
    let paths: Vec<String> = registered
        .iter()
        .map(|repo| repo.path.to_str().unwrap().to_string())
        .collect();
    let projects: Vec<(u64, &str, &str, bool, bool)> = registered
        .iter()
        .zip(&paths)
        .enumerate()
        .map(|(index, (repo, path))| {
            (
                index as u64 + 1,
                repo.name.as_str(),
                path.as_str(),
                true,
                false,
            )
        })
        .collect();
    seed_state(env, &state_json(projects.len() as u64 + 1, &projects));
    registered
}

/// One repository with an initial commit, registered as a project (see
/// [`register_repositories`]).
pub fn register_repository(env: &TempEnv, name: &str) -> RegisteredRepo {
    register_repositories(env, &[(name, true)]).remove(0)
}

/// One repository with no commit, registered as a project (see [`register_repositories`]).
pub fn register_repository_without_commit(env: &TempEnv, name: &str) -> RegisteredRepo {
    register_repositories(env, &[(name, false)]).remove(0)
}

/// Runs `oxherd ctl send <session> <prompt>`, capturing stdout, stderr and the exit code.
pub fn ctl_send(env: &TempEnv, session: &str, prompt: &str) -> BinaryRun {
    env.run_ctl(&["send", session, prompt])
}

/// Runs `oxherd ctl spawn <project> <name> <options…>`, capturing stdout, stderr and the exit
/// code. `options` are passed as given, for example `["--no-isolation", "--prompt", "go"]`.
pub fn ctl_spawn(env: &TempEnv, project: &str, name: &str, options: &[&str]) -> BinaryRun {
    let mut args = vec!["spawn", project, name];
    args.extend_from_slice(options);
    env.run_ctl(&args)
}

/// Runs `oxherd ctl stop <session>`, capturing stdout, stderr and the exit code.
pub fn ctl_stop(env: &TempEnv, session: &str) -> BinaryRun {
    env.run_ctl(&["stop", session])
}

/// What a test compares before and after a command that must change nothing: every entry under
/// the repository (the `.git` folder included) and under the `HOME` tree of the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoAndHomeSnapshot {
    pub repository: DirSnapshot,
    pub home: DirSnapshot,
}

/// The names, modes and bytes under `repository` and under `env`'s `HOME`.
pub fn snapshot_repo_and_home(env: &TempEnv, repository: &Path) -> RepoAndHomeSnapshot {
    RepoAndHomeSnapshot {
        repository: snapshot_dir(repository),
        home: snapshot_dir(&env.home()),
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
    " BROWSE  ? Help  a Add project  i Diagno",
];

/// The same screen at width 50: the hint starts at column `floor((50 - 22) / 2)` = 14.
pub const SCREEN_50X7: [&str; 7] = [
    "",
    "",
    "              Add a project to begin",
    "",
    "",
    "",
    " BROWSE  ? Help  a Add project  i Diagnostics  s S",
];

/// Environment with the real `tmux` plus fake `claude` and `antigravity` on `PATH`.
pub fn env_with_both_tools() -> TempEnv {
    let env = TempEnv::new();
    env.symlink_real_tmux();
    env.fake_tool("claude");
    env.fake_tool("agy");
    env
}

pub fn exit_file(env: &TempEnv) -> std::path::PathBuf {
    env.root().join("exit")
}

/// Starts the binary in a detached `width`×`height` pane. The shell records the exit status
/// in the exit file and then lingers, so the pane (and its terminal state) stays inspectable.
pub fn start_oxherd(env: &TempEnv, server: &TmuxTestServer, width: u16, height: u16) {
    env.seed_main_off_unless_opted_in();
    let command = format!(
        "env -i PATH='{path}' HOME='{home}' TERM=xterm-256color NO_COLOR=1 TMUX_TMPDIR='{tmpdir}' '{bin}'; echo exit=$? > '{exit}'; sleep 30",
        path = env.path_value().to_string_lossy(),
        home = env.home_value().to_string_lossy(),
        tmpdir = server.tmux_tmpdir().display(),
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

// ---- in-process launches and main-screen helpers ----

/// The launch environment of `env`, with `launch_dir` as the directory relative paths resolve
/// against.
pub fn launch_env(env: &TempEnv, launch_dir: &Path) -> LaunchEnv {
    LaunchEnv {
        path: Some(env.path_value()),
        home: Some(env.home_value()),
        xdg_state_home: None,
        launch_dir: Some(launch_dir.to_path_buf()),
        // What an agent inherits: enough for a fake `claude` script to find its tools.
        agent_env: vec![
            (OsString::from("PATH"), env.path_value()),
            (OsString::from("HOME"), env.home_value()),
        ],
        // A fixed path, so the texts the main session writes do not depend on the test binary.
        program: Some(PathBuf::from("/opt/oxherd/bin/oxherd")),
    }
}

/// Writes `name` into `bin/` unless it is already there, so a restart does not rewrite a script
/// the launch is about to run.
fn ensure_script(env: &TempEnv, name: &str, write: impl FnOnce()) {
    if !env.bin().join(name).exists() {
        write();
    }
}

/// `run_launch` in this process: an interactive terminal probe, a fake tmux that answers the
/// version probe, and fake agent tools, so no notice is raised besides the ones a test causes.
pub fn launch_in_process(env: &TempEnv, launch_dir: &Path) -> Launched {
    env.seed_main_off_unless_opted_in();
    ensure_script(env, "tmux", || {
        env.fake_tmux_ok();
    });
    ensure_script(env, "claude", || {
        env.fake_tool("claude");
    });
    ensure_script(env, "agy", || {
        env.fake_tool("agy");
    });
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch_env(env, launch_dir), &deps)).unwrap()
}

/// `services` with a [`RecordingBell`] in place of the terminal bell, and a clone of it to read
/// the rings from.
pub fn with_recording_bell(services: Services) -> (Services, RecordingBell) {
    let bell = RecordingBell::default();
    let services = Services {
        bell: Box::new(bell.clone()),
        ..services
    };
    (services, bell)
}

/// Drops the instance guard of `launched` and launches again on the same environment and launch
/// directory, as quitting and starting oxherd again would.
pub fn restart(env: &TempEnv, launched: Launched) -> Launched {
    let launch_dir = launched.services.paths.launch_dir.clone().unwrap();
    drop(launched);
    launch_in_process(env, &launch_dir)
}

/// `working` Working sessions of project `project`, named `session-1`, `session-2`, …, with the
/// handles and ids a saved state would hold.
pub fn working_sessions(project: u64, working: u64) -> SessionList {
    (1..=working).fold(SessionList::default(), |list, id| {
        list.with_added(Session {
            id: SessionId(id),
            project: ProjectId(project),
            name: format!("session-{id}"),
            tool: ToolId::ClaudeCode,
            isolated: false,
            workspace: None,
            handle: Handle::of(SessionId(id)),
            status: SessionStatus::Working,
            status_since: None,
            created_at: 1_797_239_287,
            pending_prompt: None,
        })
    })
}

/// The index in `app.projects` of the selected header; `None` when nothing or a session is
/// selected.
pub fn selected_index(app: &App) -> Option<usize> {
    match app.selected.clone()? {
        Selected::Project(id) => app.projects.index_of(id),
        Selected::Main | Selected::Session(_) | Selected::Unassigned(_) => None,
    }
}

/// A key press of the character `c`, without modifiers.
pub fn key(c: char) -> Event {
    press(KeyCode::Char(c), KeyModifiers::NONE)
}

/// A key press of `code` with `modifiers`.
pub fn press(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

/// Types `text` one character at a time.
/// With the new-session form open, picks `tool` the way a user does: Shift+Tab to the tool field,
/// Right until it shows `tool`, Tab back to the name. A machine may have a real `claude` on the
/// system `PATH`, so the form can offer both tools whichever fake the rig installed.
pub fn choose_tool(app: &mut App, services: &mut Services, tool: ToolCase) {
    for _ in 0..4 {
        let shown = match &app.mode {
            oxherd::ui::Mode::NewSession(form) => form.chosen_tool().map(|c| c.display_name),
            other => panic!("not the form: {other:?}"),
        };
        if shown == Some(tool.display) {
            return;
        }
        app.handle_event(&press(KeyCode::BackTab, KeyModifiers::SHIFT), services);
        app.handle_event(&press(KeyCode::Right, KeyModifiers::NONE), services);
        app.handle_event(&press(KeyCode::Tab, KeyModifiers::NONE), services);
    }
    panic!("the form does not offer {}", tool.display);
}

pub fn type_text(app: &mut App, services: &mut Services, text: &str) {
    for c in text.chars() {
        app.handle_event(&key(c), services);
    }
}

/// Delivers `text` as one bracketed-paste event.
pub fn paste(app: &mut App, services: &mut Services, text: &str) {
    app.handle_event(&Event::Paste(text.to_string()), services);
}

/// The screen of `app` at `width`×`height` as plain text, one string per row, padded to the width.
pub fn render_lines(app: &mut App, services: &Services, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| {
            let _ = render(frame, app, services);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut rows = Vec::new();
    for y in 0..height {
        let mut row = String::new();
        let mut skip = 0;
        for x in 0..width {
            if skip > 0 {
                // The cell after a wide character belongs to it.
                skip -= 1;
                continue;
            }
            let symbol = buffer[(x, y)].symbol();
            skip = Span::raw(symbol).width().saturating_sub(1);
            row.push_str(symbol);
        }
        rows.push(row);
    }
    rows
}

/// Expected rows padded with blanks to `width`, as the buffer holds them.
pub fn screen(width: usize, lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            let missing = width.saturating_sub(Span::raw(*line).width());
            format!("{line}{}", " ".repeat(missing))
        })
        .collect()
}

// ---- session host helpers (003) ----

/// Single-quotes `text` for `/bin/sh`.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A throwaway tmux server on socket `oxherd-t-<pid>-<n>`. On drop, also on panic, it kills the
/// process group of every pane (a fake agent that ignores hang-up cannot outlive a failed test),
/// then the server, then asserts the socket is gone. In-process tests use [`HostGuard::new`]
/// and pass [`HostGuard::socket`] as `LaunchDeps.socket_name`; binary tests use
/// [`HostGuard::with_tmux_tmpdir`] and run the binary with `TMUX_TMPDIR` set to
/// [`HostGuard::tmux_tmpdir`].
pub struct HostGuard {
    socket: String,
    tmux_tmpdir: Option<TempDir>,
    /// Every pane pid this guard has listed; each is a process group leader. The no-residue check
    /// covers exactly these, so it cannot be changed by processes of other tests or other hosts.
    recorded: Mutex<BTreeSet<i32>>,
}

impl HostGuard {
    fn next_socket() -> String {
        let n = SERVER_COUNTER.fetch_add(1, Ordering::SeqCst);
        format!("oxherd-t-{}-{}", std::process::id(), n)
    }

    /// A guard on the default tmux socket directory.
    pub fn new() -> Self {
        Self {
            socket: Self::next_socket(),
            tmux_tmpdir: None,
            recorded: Mutex::default(),
        }
    }

    /// A guard that owns a per-test `TMUX_TMPDIR`.
    pub fn with_tmux_tmpdir() -> Self {
        let dir = tmux_tempdir("oxherd-guard-");
        Self {
            socket: Self::next_socket(),
            tmux_tmpdir: Some(dir),
            recorded: Mutex::default(),
        }
    }

    /// A guard for the built binary, which uses the socket `oxherd` (its default): the guard owns a
    /// per-test `TMUX_TMPDIR` and addresses that socket in it.
    pub fn for_binary() -> Self {
        let dir = tmux_tempdir("oxherd-guard-");
        Self {
            socket: "oxherd".to_string(),
            tmux_tmpdir: Some(dir),
            recorded: Mutex::default(),
        }
    }

    pub fn socket(&self) -> &str {
        &self.socket
    }

    /// The `TMUX_TMPDIR` this guard owns, when it owns one.
    pub fn tmux_tmpdir(&self) -> Option<&Path> {
        self.tmux_tmpdir.as_ref().map(TempDir::path)
    }

    /// Where tmux creates the socket file.
    pub fn socket_path(&self) -> PathBuf {
        let base = match self.tmux_tmpdir() {
            Some(dir) => dir.to_path_buf(),
            None => {
                std::env::var_os("TMUX_TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
            }
        };
        base.join(format!("tmux-{}", rustix::process::getuid().as_raw()))
            .join(&self.socket)
    }

    fn tmux_output(&self, args: &[&str]) -> std::process::Output {
        let mut command = Command::new(real_tmux());
        command.env_remove("TMUX");
        if let Some(dir) = self.tmux_tmpdir() {
            command.env("TMUX_TMPDIR", dir);
        }
        command
            .arg("-L")
            .arg(&self.socket)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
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

    /// How many panes the server holds, dead ones included; 0 when there is no server. Unlike
    /// [`Self::pane_pids`] it counts a dead pane whose pid tmux no longer prints (tmux 3.8 with
    /// remain-on-exit). The pids it can read are recorded as `pane_pids` records them.
    pub fn pane_count(&self) -> usize {
        self.pane_pids();
        let output = self.tmux_output(&["list-panes", "-a", "-F", "#{pane_id}"]);
        if !output.status.success() {
            return 0;
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
    }

    /// The pid of every pane of every session on this server; empty when there is no server.
    /// Each pid is recorded for the no-residue check when the guard drops.
    pub fn pane_pids(&self) -> Vec<i32> {
        let output = self.tmux_output(&["list-panes", "-a", "-F", "#{pane_pid}"]);
        if !output.status.success() {
            return Vec::new();
        }
        let pids: Vec<i32> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        self.recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(pids.iter().copied().filter(|pid| *pid > 1));
        pids
    }

    /// Every pane pid this guard has listed so far.
    pub fn recorded_pids(&self) -> Vec<i32> {
        self.recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .copied()
            .collect()
    }
}

/// Whether no process of group `pid` exists any more (`ESRCH`).
pub fn process_group_gone(pid: i32) -> bool {
    match rustix::process::Pid::from_raw(pid) {
        Some(pid) => matches!(
            rustix::process::test_kill_process_group(pid),
            Err(rustix::io::Errno::SRCH)
        ),
        None => false,
    }
}

/// Waits for every process group of `pids` to be gone. Only the given pids are looked at: a
/// host-wide scan (`pgrep`) would see the fake agents of tests running in parallel threads.
pub fn wait_for_groups_gone(pids: &[i32]) {
    for pid in pids {
        wait_until(&format!("process group {pid} to be gone"), || {
            process_group_gone(*pid)
        });
    }
}

impl Default for HostGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HostGuard {
    fn drop(&mut self) {
        // Lists the panes, which records them; a pane that ended earlier was recorded when listed.
        for raw in self.pane_pids() {
            // Pid 0 and 1 would signal the caller's group or every process.
            if raw <= 1 {
                continue;
            }
            let Some(pid) = rustix::process::Pid::from_raw(raw) else {
                continue;
            };
            match rustix::process::kill_process_group(pid, rustix::process::Signal::KILL) {
                Ok(()) | Err(rustix::io::Errno::SRCH) => {}
                Err(error) => eprintln!("HostGuard: kill of process group {raw} failed: {error}"),
            }
        }
        let _ = self.tmux_output(&["kill-server"]);
        let socket = self.socket_path();
        // tmux leaves the socket file behind when its server exits, so "gone" means no server
        // answers on it; the stale file is then removed here and must be gone afterwards.
        let deadline = Instant::now() + LIVENESS_DEADLINE;
        while self.tmux_output(&["list-sessions"]).status.success() && Instant::now() < deadline {
            thread::sleep(POLL_INTERVAL);
        }
        let server_gone = !self.tmux_output(&["list-sessions"]).status.success();
        let removed = match fs::remove_file(&socket) {
            Ok(()) => true,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        };
        // A second panic while unwinding aborts the test binary and hides the first failure.
        if !thread::panicking() {
            assert!(server_gone, "a server still answers on socket {socket:?}");
            assert!(
                removed && !socket.exists(),
                "socket {socket:?} could not be removed"
            );
            wait_for_groups_gone(&self.recorded_pids());
        }
    }
}

/// A session tool the parity tests of 012 run against: the id the state file stores, the
/// executable name on `PATH`, and the name a session row and the form show for it.
#[derive(Debug, Clone, Copy)]
pub struct ToolCase {
    pub id: &'static str,
    pub command: &'static str,
    pub display: &'static str,
}

pub const CLAUDE_CODE: ToolCase = ToolCase {
    id: "claude",
    command: "claude",
    display: "Claude Code",
};

pub const ANTIGRAVITY: ToolCase = ToolCase {
    id: "antigravity",
    command: "agy",
    display: "Antigravity",
};

/// Runs each named `fn(ToolCase)` once per session tool, as the tests `<name>::claude_code` and
/// `<name>::antigravity`, so a scenario that holds for both tools is written once (SC-004).
#[macro_export]
macro_rules! for_both_tools {
    ($($name:ident),+ $(,)?) => {
        $(
            #[allow(non_snake_case)]
            mod $name {
                #[test]
                fn claude_code() {
                    super::$name($crate::common::CLAUDE_CODE);
                }

                #[test]
                fn antigravity() {
                    super::$name($crate::common::ANTIGRAVITY);
                }
            }
        )+
    };
}

/// A temp `PATH` directory named `oxherd-fake-agent-*` holding a fake agent tool (`claude` unless
/// built for another tool), so the residue check (`pgrep -f oxherd-fake-agent`) sees every shell
/// running one.
pub struct FakeAgentDir {
    dir: TempDir,
    command: &'static str,
}

/// Keeps the script shell alive until it is signalled, whatever the signal disposition.
const SLEEP_LOOP: &str = "while :; do sleep 1; done\n";

impl FakeAgentDir {
    pub fn new() -> Self {
        Self::for_tool(CLAUDE_CODE)
    }

    /// A directory whose fake agent is named after `tool`.
    pub fn for_tool(tool: ToolCase) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("oxherd-fake-agent-")
            .tempdir()
            .unwrap();
        Self {
            dir,
            command: tool.command,
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Value for `PATH`: this directory only.
    pub fn path_value(&self) -> OsString {
        self.path().as_os_str().to_owned()
    }

    /// The fake agent of this directory: `claude`, or the command of the tool it was built for.
    pub fn claude(&self) -> PathBuf {
        self.path().join(self.command)
    }

    fn write_claude(&self, body: &str) -> PathBuf {
        let path = self.claude();
        write_executable(&path, format!("#!/bin/sh\n{body}"), 0o755);
        path
    }

    /// Runs until it is killed; ends on hang-up.
    pub fn fake_agent_sleep(&self) -> PathBuf {
        self.write_claude(SLEEP_LOOP)
    }

    /// Like [`FakeAgentDir::fake_agent_sleep`], installed as `tool`: a directory can hold the fake
    /// agent of both session tools.
    pub fn fake_agent_sleep_as(&self, tool: ToolCase) -> PathBuf {
        let path = self.path().join(tool.command);
        write_executable(&path, format!("#!/bin/sh\n{SLEEP_LOOP}"), 0o755);
        path
    }

    /// Exits at once with status 0.
    pub fn fake_agent_exit(&self) -> PathBuf {
        self.write_claude("exit 0\n")
    }

    /// Ignores hang-up, so only `SIGKILL` ends it (research S-10).
    pub fn fake_agent_ignore_hup(&self) -> PathBuf {
        self.write_claude(&format!("trap '' HUP\n{SLEEP_LOOP}"))
    }

    /// Ignores hang-up like [`FakeAgentDir::fake_agent_ignore_hup`], and creates `ready` once it
    /// does, so a test never sends the hang-up before the trap is in place.
    pub fn fake_agent_ignore_hup_ready(&self, ready: &Path) -> PathBuf {
        let ready = sh_quote(&ready.to_string_lossy());
        self.write_claude(&format!("trap '' HUP\n: > {ready}\n{SLEEP_LOOP}"))
    }

    /// Records every byte it receives, `Ctrl+C` included, into `out`.
    pub fn fake_agent_record(&self, out: &Path) -> PathBuf {
        let out = sh_quote(&out.to_string_lossy());
        self.write_claude(&format!("OUT={out}\nstty raw -echo\nexec cat > \"$OUT\"\n"))
    }

    /// Writes its environment to `out`, then sleeps.
    pub fn fake_agent_env(&self, out: &Path) -> PathBuf {
        let out = sh_quote(&out.to_string_lossy());
        self.write_claude(&format!("env > {out}\n{SLEEP_LOOP}"))
    }

    /// Writes its working directory to `out`, then sleeps.
    pub fn fake_agent_pwd(&self, out: &Path) -> PathBuf {
        let out = sh_quote(&out.to_string_lossy());
        self.write_claude(&format!("pwd > {out}\n{SLEEP_LOOP}"))
    }
}

impl Default for FakeAgentDir {
    fn default() -> Self {
        Self::new()
    }
}

// ---- scripted screens (feature 005, research L-17) ----

/// Text planted in a fake agent screen to prove agent output is never written to disk (FR-024).
pub const SENTINEL: &str = "OXHERD-SENTINEL-7f3a";

/// Where the screens of the agents installed by [`fake_agent_with_screens`] live:
/// `current` is drawn, `exit` ends the agent.
pub fn screen_dir(env: &TempEnv) -> PathBuf {
    env.root().join("screens")
}

/// Installs a `/bin/sh` script named `name` (`claude`) in `env`'s `bin/` that draws
/// `current` of [`screen_dir`] after a cursor-home and clear, polls it every 100 ms, redraws when
/// its content changes, and exits once `exit` exists there. An agent whose tmux session is named
/// `<handle>` draws `current.<handle>` instead while that file exists (see [`set_screen_of`]).
/// Returns the screen directory, which starts with an empty `current`.
pub fn fake_agent_with_screens(env: &TempEnv, name: &str) -> PathBuf {
    let dir = screen_dir(env);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("current"), "").unwrap();
    let script = format!("#!/bin/sh\n{}", screens_shell(&dir));
    env.write_script(name, &script, 0o755);
    dir
}

/// The shell of the screen-drawing agent of [`fake_agent_with_screens`]: the helpers, the first
/// draw, and the poll loop, which ends once the `exit` file appears.
fn screens_shell(dir: &Path) -> String {
    format!(
        r#"SCREEN_DIR={dir}
NAME=$(tmux display-message -p -t "$TMUX_PANE" '#{{session_name}}' 2>/dev/null)
screen() {{
  if [ -n "$NAME" ] && [ -e "$SCREEN_DIR/current.$NAME" ]; then
    cat "$SCREEN_DIR/current.$NAME"
  else
    cat "$SCREEN_DIR/current"
  fi
}}
draw() {{
  printf '\033[H\033[2J'
  screen
}}
# Read `last` before the first draw: a screen set between the two is then seen as a change at the
# first poll. Read after the draw, it would be taken as already drawn and never shown.
last=$(screen)
draw
while [ ! -e "$SCREEN_DIR/exit" ]; do
  now=$(screen 2>/dev/null)
  if [ "$now" != "$last" ]; then
    draw
    last=$now
  fi
  sleep 0.1
done
"#,
        dir = sh_quote(&dir.to_string_lossy())
    )
}

/// Like [`fake_agent_with_screens`], and it also records every byte typed into its pane, verbatim,
/// by appending them to `out` (007 research Q-15). With `bracketed` it first turns bracketed paste
/// on (`ESC[?2004h`) as Claude Code does, so tmux wraps a paste in `ESC[200~ … ESC[201~`.
///
/// The screens are drawn from a background loop; the foreground sets the terminal raw and
/// records. A test that sends input waits until `out` exists, which is after `stty` ran. The
/// agent ends, killing the recorder, once `exit` exists in the returned screen directory.
pub fn fake_agent_screens_recording(
    env: &TempEnv,
    name: &str,
    out: &Path,
    bracketed: bool,
) -> PathBuf {
    let dir = screen_dir(env);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("current"), "").unwrap();
    let bracketed = if bracketed {
        "printf '\\033[?2004h'\n"
    } else {
        ""
    };
    let script = format!(
        "#!/bin/sh\nOUT={out}\n{bracketed}(\n{screens}kill $$\n) &\n: >> \"$OUT\"\nstty raw -echo\nexec cat >> \"$OUT\"\n",
        out = sh_quote(&out.to_string_lossy()),
        screens = screens_shell(&dir),
    );
    env.write_script(name, &script, 0o755);
    dir
}

/// The rows of `tests/samples/claude_code/<sample>.screen` below its `---` line.
pub fn sample_body(sample: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/samples/claude_code")
        .join(format!("{sample}.screen"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("sample {path:?}: {e}"));
    let (_, body) = text
        .split_once("\n---\n")
        .unwrap_or_else(|| panic!("sample {path:?} has no `---` line"));
    body.to_string()
}

/// The rows of `tests/samples/antigravity/<sample>.screen` below its `---` line.
pub fn antigravity_sample_body(sample: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/samples/antigravity")
        .join(format!("{sample}.screen"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("sample {path:?}: {e}"));
    let (_, body) = text
        .split_once("\n---\n")
        .unwrap_or_else(|| panic!("sample {path:?} has no `---` line"));
    body.to_string()
}

/// Switches the agent drawing in `dir` to the body of `sample` (a file name without extension in
/// `tests/samples/claude_code/`), by atomic rename so the agent never reads half a screen.
pub fn set_screen(dir: &Path, sample: &str) {
    set_screen_text(dir, &sample_body(sample));
}

/// Like [`set_screen`], for the agent of session `id` alone (the session of handle `oxherd-<id>`).
pub fn set_screen_of(dir: &Path, id: u64, sample: &str) {
    let staged = dir.join("current.new");
    fs::write(&staged, sample_body(sample)).unwrap();
    fs::rename(&staged, dir.join(format!("current.oxherd-{id}"))).unwrap();
}

/// Like [`set_screen`], for text built by the test.
pub fn set_screen_text(dir: &Path, text: &str) {
    let staged = dir.join("current.new");
    fs::write(&staged, text).unwrap();
    fs::rename(&staged, dir.join("current")).unwrap();
}

/// Asks the agent drawing in `dir` to exit at its next poll.
pub fn request_exit(dir: &Path) {
    fs::write(dir.join("exit"), "").unwrap();
}

#[derive(Serialize)]
struct StateFileV3<'a> {
    version: u32,
    next_project_id: u64,
    projects: Vec<StateProject<'a>>,
    next_session_id: u64,
    sessions: Vec<StateSession<'a>>,
}

#[derive(Serialize)]
struct StateSession<'a> {
    id: u64,
    project_id: u64,
    name: &'a str,
    tool: &'a str,
    isolated: bool,
    handle: String,
    status: &'a str,
    created_at: u64,
}

/// A version-3 `state.json` in the format of contracts/state-store.md: pretty, trailing newline.
/// Each project is `(id, name, path, repository, folded)`; each session is
/// `(id, project_id, name, status)` with tool `claude`, `isolated` false, handle `oxherd-<id>`
/// and `created_at` `1797239287 + id`.
pub fn state_json_v3(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[(u64, u64, &str, &str)],
) -> String {
    let file = StateFileV3 {
        version: 3,
        next_project_id,
        projects: projects
            .iter()
            .map(|&(id, name, path, repository, folded)| StateProject {
                id,
                name,
                path,
                repository,
                folded,
            })
            .collect(),
        next_session_id,
        sessions: sessions
            .iter()
            .map(|&(id, project_id, name, status)| StateSession {
                id,
                project_id,
                name,
                tool: "claude",
                isolated: false,
                handle: format!("oxherd-{id}"),
                status,
                created_at: 1_797_239_287 + id,
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    text
}

/// Seeds a v3 `state.json` holding `projects` and `sessions` (shapes as in [`state_json_v3`]);
/// both counters are one past the largest id.
pub fn seed_sessions(
    env: &TempEnv,
    projects: &[(u64, &str, &str, bool, bool)],
    sessions: &[(u64, u64, &str, &str)],
) {
    let next_project = projects.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let next_session = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    if env.main_session() {
        seed_state(
            env,
            &state_json_v3(next_project, projects, next_session, sessions),
        );
        return;
    }
    // A version-3 file has no settings to say that the main session is off: the same state in
    // version 16 does.
    let rows: Vec<SessionRowV5> = sessions
        .iter()
        .map(|&(id, project, name, status)| (id, project, name, status, None, None))
        .collect();
    seed_state(
        env,
        &state_json_v17(next_project, projects, next_session, &rows, true, false),
    );
}

/// Like [`seed_sessions`], with every session recorded as running `tool`. Antigravity needs a
/// version-8 file (contracts/state-store.md §1), so that case writes one.
pub fn seed_sessions_of(
    env: &TempEnv,
    tool: ToolCase,
    projects: &[(u64, &str, &str, bool, bool)],
    sessions: &[(u64, u64, &str, &str)],
) {
    if tool.command == CLAUDE_CODE.command {
        seed_sessions(env, projects, sessions);
        return;
    }
    let next_project = projects.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let next_session = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let rows: Vec<SessionRowV5> = sessions
        .iter()
        .map(|&(id, project, name, status)| (id, project, name, status, None, None))
        .collect();
    let text = state_json_v17(
        next_project,
        projects,
        next_session,
        &rows,
        true,
        env.main_session(),
    )
    .replace(
        "\"tool\": \"claude\"",
        &format!("\"tool\": \"{}\"", tool.id),
    );
    seed_state(env, &text);
}

// ---- the layout of workspaces since 019: `~/.oxherd/worktrees/<folder>-<hash>/<name>` ----

/// The project hash of `project`, from the `sha2` crate over the lower-cased path: the oracle of
/// FR-020. It never calls the crate's own code.
pub fn project_hash(project: &Path) -> String {
    let digest = Sha256::digest(project.to_string_lossy().to_lowercase().as_bytes());
    digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The branch a new isolated session `name` of `project` gets: `oxherd/<name>-<hash>`.
pub fn expected_branch(project: &Path, name: &str) -> String {
    format!("oxherd/{name}-{}", project_hash(project))
}

/// The worktree a new isolated session `name` of `project` gets for `env`:
/// `$HOME/.oxherd/worktrees/<project folder>-<hash>/<name>`.
pub fn expected_worktree(env: &TempEnv, project: &Path, name: &str) -> PathBuf {
    let folder = project
        .file_name()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default();
    oxherd_dir(env)
        .join("worktrees")
        .join(format!("{folder}-{}", project_hash(project)))
        .join(name)
}

/// A clone of the repository at `repo`, at `dir`.
pub fn git_clone(repo: &Path, dir: &Path) {
    git(
        repo,
        &["clone", "-q", repo.to_str().unwrap(), dir.to_str().unwrap()],
    );
}

/// A second checkout of the repository at `repo`, at `dir`: a linked worktree on a detached
/// `HEAD`, which is the top folder of its own working tree.
pub fn git_second_checkout(repo: &Path, dir: &Path) {
    git(
        repo,
        &["worktree", "add", "-q", "--detach", dir.to_str().unwrap()],
    );
}

// ---- isolated-workspace helpers (004): real git repositories, the recording git shim, saved state v4 ----

/// A repository `<parent>/<name>` with `commits` commits (none when 0), each changing `file.txt`.
/// Pass the `TempDir` that is the project's parent, so `<name>-oxherd` is removed with it.
/// The commits take their identity from `-c` options, never from the host configuration.
pub fn git_repo(parent: &TempDir, name: &str, commits: usize) -> PathBuf {
    let dir = parent.path().join(name);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    for number in 1..=commits {
        fs::write(dir.join("file.txt"), format!("commit {number}\n")).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", &format!("commit {number}")]);
    }
    dir
}

/// The full object id `HEAD` of `dir` resolves to.
pub fn git_head(dir: &Path) -> String {
    git_output(dir, &["rev-parse", "HEAD"]).trim().to_string()
}

/// A lightweight tag `name` on the `HEAD` of `dir`.
pub fn git_tag(dir: &Path, name: &str) {
    git(dir, &["tag", name]);
}

/// A remote-tracking ref `refs/remotes/origin/<name>` on the `HEAD` of `dir`, without a remote.
pub fn git_remote_ref(dir: &Path, name: &str) {
    git(
        dir,
        &["update-ref", &format!("refs/remotes/origin/{name}"), "HEAD"],
    );
}

/// Detaches `HEAD` in `dir`, makes one empty commit there, and returns its object id.
pub fn git_detached_commit(dir: &Path) -> String {
    git(dir, &["checkout", "-q", "--detach"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "detached"]);
    git_head(dir)
}

/// A second worktree of `repo` at `dir` with the existing `branch` checked out, even when a
/// worktree already has it (`--force`), so a test can make a branch "checked out elsewhere".
pub fn git_second_worktree(repo: &Path, dir: &Path, branch: &str) {
    git(
        repo,
        &[
            "worktree",
            "add",
            "-q",
            "--force",
            dir.to_str().unwrap(),
            branch,
        ],
    );
}

/// What a test compares before and after a refused or rolled-back operation: every ref, the
/// registered worktrees, and every file under the project's parent folder. The commands run
/// without the git shim, so they leave no trace in its log.
#[derive(Debug, PartialEq, Eq)]
pub struct RepoSnapshot {
    refs: String,
    worktrees: String,
    parent: DirSnapshot,
}

pub fn repo_snapshot(project: &Path) -> RepoSnapshot {
    let mut parent = snapshot_dir(project.parent().unwrap());
    // Deleting a branch makes git write `packed-refs` with its header line only. It holds no ref,
    // so a repository that has one is the repository that has none: `refs` above is what counts.
    let packed = PathBuf::from(project.file_name().unwrap()).join(".git/packed-refs");
    let header_only = matches!(
        parent.get(&packed),
        Some(EntrySnapshot::File { bytes, .. })
            if String::from_utf8_lossy(bytes).lines().all(|line| line.starts_with('#'))
    );
    if header_only {
        parent.remove(&packed);
    }
    RepoSnapshot {
        refs: git_output(project, &["for-each-ref"]),
        worktrees: git_output(project, &["worktree", "list", "--porcelain"]),
        parent,
    }
}

/// The shim written by [`install_git_shim`]; `@LOG@` and `@REAL_GIT@` are filled in. It logs one
/// line per call: every argument followed by a tab. The subcommand is the first argument that is
/// not an option and not the value of `-C` / `-c`; `OXHERD_TEST_GIT_FAIL` names a subcommand
/// (`branch`) or a subcommand and its first argument (`worktree add`).
const GIT_SHIM: &str = r#"#!/bin/sh
LOG=@LOG@
tab=$(printf '\t')
line=
for arg in "$@"; do line="$line$arg$tab"; done
printf '%s\n' "$line" >> "$LOG"
sub=
next=
skip=0
for arg in "$@"; do
  if [ "$skip" = 1 ]; then skip=0; continue; fi
  case "$arg" in
    -C|-c) skip=1 ;;
    -*) ;;
    *) if [ -z "$sub" ]; then sub=$arg; elif [ -z "$next" ]; then next=$arg; fi ;;
  esac
done
if [ -n "$OXHERD_TEST_GIT_FAIL" ]; then
  if [ "$OXHERD_TEST_GIT_FAIL" = "$sub" ] || [ "$OXHERD_TEST_GIT_FAIL" = "$sub $next" ]; then
    echo 'fatal: could not write: No space left on device' >&2
    exit 128
  fi
fi
exec @REAL_GIT@ "$@"
"#;

/// Writes a recording `git` into `dir` and returns the path of its log, `<dir>/git.log`. Put `dir`
/// first on the `PATH` the binary runs with. The real git is the first `git` on this process's
/// `PATH` that is not in `dir`.
pub fn install_git_shim(dir: &Path) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let real = std::env::split_paths(&path)
        .filter(|candidate| candidate != dir)
        .map(|candidate| candidate.join("git"))
        .find(|candidate| {
            fs::metadata(candidate)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
        .expect("a real git on PATH");
    let log = dir.join("git.log");
    let script = GIT_SHIM
        .replace("@LOG@", &sh_quote(&log.to_string_lossy()))
        .replace("@REAL_GIT@", &sh_quote(&real.to_string_lossy()));
    let shim = dir.join("git");
    write_executable(&shim, script, 0o755);
    log
}

/// Every call the shim logged, as its arguments. A missing log means no call.
pub fn git_log_calls(log: &Path) -> Vec<Vec<String>> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(|line| {
            line.split('\t')
                .filter(|arg| !arg.is_empty())
                .map(str::to_string)
                .collect()
        })
        .collect()
}

/// The subcommand of a logged call and the argument after it, found as the shim does.
fn git_subcommand(args: &[String]) -> (String, String) {
    let mut words = Vec::new();
    let mut skip = false;
    for arg in args {
        if skip {
            skip = false;
        } else if arg == "-C" || arg == "-c" {
            skip = true;
        } else if !arg.starts_with('-') {
            words.push(arg.clone());
        }
    }
    let mut words = words.into_iter();
    (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    )
}

/// Panics unless every logged call is one of the ten `GitOp` rows of contracts/git-gateway.md
/// (SC-007): `rev-parse`, `for-each-ref`, `worktree list|add|remove`, `status`, `rev-list`, `branch`.
pub fn assert_git_log_allowed(log: &Path) {
    for args in git_log_calls(log) {
        let (subcommand, next) = git_subcommand(&args);
        let allowed = match subcommand.as_str() {
            "rev-parse" | "for-each-ref" | "status" | "rev-list" | "branch" => true,
            "worktree" => matches!(next.as_str(), "list" | "add" | "remove"),
            _ => false,
        };
        assert!(allowed, "git call outside the allowed set: {args:?}");
    }
}

#[derive(Serialize)]
struct StateFileV4<'a> {
    version: u32,
    next_project_id: u64,
    projects: Vec<StateProject<'a>>,
    next_session_id: u64,
    sessions: Vec<StateSessionV4<'a>>,
}

#[derive(Serialize)]
struct StateSessionV4<'a> {
    id: u64,
    project_id: u64,
    name: &'a str,
    tool: &'a str,
    isolated: bool,
    workspace: Option<&'a WorkspaceRow>,
    handle: String,
    status: &'a str,
    created_at: u64,
}

/// The `workspace` object of a session in `state.json` version 4.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceRow {
    pub path: String,
    pub branch: String,
    pub base: String,
    pub removed: bool,
}

/// A version-4 `state.json` in the format of contracts/state-store.md: pretty, trailing newline.
/// Each project is `(id, name, path, repository, folded)`; each session is
/// `(id, project_id, name, status, workspace)` with tool `claude`, `isolated` true exactly when
/// `workspace` is set, handle `oxherd-<id>` and `created_at` `1797239287 + id`.
pub fn state_json_v4(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[(u64, u64, &str, &str, Option<WorkspaceRow>)],
) -> String {
    let file = StateFileV4 {
        version: 4,
        next_project_id,
        projects: projects
            .iter()
            .map(|&(id, name, path, repository, folded)| StateProject {
                id,
                name,
                path,
                repository,
                folded,
            })
            .collect(),
        next_session_id,
        sessions: sessions
            .iter()
            .map(|(id, project_id, name, status, workspace)| StateSessionV4 {
                id: *id,
                project_id: *project_id,
                name,
                tool: "claude",
                isolated: workspace.is_some(),
                workspace: workspace.as_ref(),
                handle: format!("oxherd-{id}"),
                status,
                created_at: 1_797_239_287 + id,
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    text
}

#[derive(Serialize)]
struct StateFileV5<'a> {
    version: u32,
    next_project_id: u64,
    projects: Vec<StateProject<'a>>,
    next_session_id: u64,
    sessions: Vec<StateSessionV5<'a>>,
    /// Version 6 and later; version 5 has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<serde_json::Value>,
}

#[derive(Serialize)]
struct StateSessionV5<'a> {
    id: u64,
    project_id: u64,
    name: &'a str,
    tool: &'a str,
    isolated: bool,
    workspace: Option<&'a WorkspaceRow>,
    handle: String,
    status: &'a str,
    status_since: Option<u64>,
    created_at: u64,
}

/// `(id, project_id, name, status, status_since, workspace)`, one session of [`state_json_v5`].
pub type SessionRowV5<'a> = (
    u64,
    u64,
    &'a str,
    &'a str,
    Option<u64>,
    Option<WorkspaceRow>,
);

/// A version-5 `state.json` in the format of contracts/state-store.md: pretty, trailing newline.
/// Each project is `(id, name, path, repository, folded)`; each session is
/// `(id, project_id, name, status, status_since, workspace)` with tool `claude`, `isolated` true
/// exactly when `workspace` is set, handle `oxherd-<id>` and `created_at` `1797239287 + id`.
pub fn state_json_v5(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
) -> String {
    state_json_with_settings(
        5,
        None,
        next_project_id,
        projects,
        next_session_id,
        sessions,
    )
}

/// A version-6 `state.json` of contracts/state-store.md holding `"settings": {"bell_enabled": …}`
/// last. Projects and sessions as in [`state_json_v5`].
pub fn state_json_v6(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    state_json_with_settings(
        6,
        Some(serde_json::json!({ "bell_enabled": bell_enabled })),
        next_project_id,
        projects,
        next_session_id,
        sessions,
    )
}

#[derive(Serialize)]
struct StateFileV7<'a> {
    version: u32,
    next_project_id: u64,
    projects: Vec<StateProject<'a>>,
    next_session_id: u64,
    sessions: Vec<StateSessionV7<'a>>,
    settings: serde_json::Value,
}

#[derive(Serialize)]
struct StateSessionV7<'a> {
    id: u64,
    project_id: u64,
    name: &'a str,
    tool: &'a str,
    isolated: bool,
    workspace: Option<&'a WorkspaceRow>,
    handle: String,
    status: &'a str,
    status_since: Option<u64>,
    created_at: u64,
    pending_prompt: Option<&'a str>,
}

/// `(id, project_id, name, status, status_since, workspace, pending_prompt)`, one session of
/// [`state_json_v7_with_prompts`].
pub type SessionRowV7<'a> = (
    u64,
    u64,
    &'a str,
    &'a str,
    Option<u64>,
    Option<WorkspaceRow>,
    Option<&'a str>,
);

/// A version-14 `state.json` of contracts/state-store.md, which is what every write of this build
/// holds: the version-12 file with the number raised and `animation` added.
pub fn state_json_v14(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    as_v14(&state_json_v12(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    ))
}

/// The version-14 form of a version-12 pretty `text`: the version number, and `animation` after
/// `bell_enabled`.
pub fn as_v14(text: &str) -> String {
    let text = text.replacen("\"version\": 12", "\"version\": 14", 1);
    let old = "\"bell_enabled\": ";
    let at = text
        .find(old)
        .expect("no bell_enabled in the settings record");
    let end = at + text[at..].find('\n').unwrap();
    let (head, tail) = text.split_at(end);
    format!("{head}\n    \"animation\": true,{tail}")
}

/// A version-15 `state.json` of contracts/state-format.md: the version-14 file with the number
/// raised, `"main_session": null` after `sessions`, and `settings.main_session` after
/// `session_limit`. `main_session` is that setting.
pub fn state_json_v15(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
    main_session: bool,
) -> String {
    as_v15(
        &state_json_v14(
            next_project_id,
            projects,
            next_session_id,
            sessions,
            bell_enabled,
        ),
        main_session,
    )
}

/// The version-15 form of a version-14 pretty `text`: the version number, `"main_session": null`
/// before `settings`, and the setting `main_session` after `session_limit`.
pub fn as_v15(text: &str, main_session: bool) -> String {
    let text = text.replacen("\"version\": 14", "\"version\": 15", 1);
    let text = text.replacen(
        "\n  \"settings\": {",
        "\n  \"main_session\": null,\n  \"settings\": {",
        1,
    );
    let old = "\"session_limit\": ";
    let at = text
        .find(old)
        .expect("no session_limit in the settings record");
    let end = at + text[at..].find('\n').unwrap();
    let (head, tail) = text.split_at(end);
    format!("{head}\n    \"main_session\": {main_session},{tail}")
}

/// A version-16 `state.json` of specs/024 contracts/settings-and-state.md, which is what every write
/// of this build holds: the version-15 file with the number raised and `main_events` (on) and
/// `heartbeat_minutes` (15) after `main_session`. `main_session` is that setting.
pub fn state_json_v16(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
    main_session: bool,
) -> String {
    as_v16(&state_json_v15(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
        main_session,
    ))
}

/// The version-16 form of a version-15 pretty `text`: the version number, and the settings
/// `main_events` and `heartbeat_minutes` after `main_session`.
pub fn as_v16(text: &str) -> String {
    let text = text.replacen("\"version\": 15", "\"version\": 16", 1);
    let old = "\n    \"main_session\": ";
    let at = text
        .find(old)
        .expect("no main_session in the settings record");
    let end = at + 1 + text[at + 1..].find('\n').unwrap();
    let (head, tail) = text.split_at(end);
    format!("{head}\n    \"main_events\": true,\n    \"heartbeat_minutes\": 15,{tail}")
}

/// Same arguments as [`state_json_v16`], in the current form: version 17.
pub fn state_json_v17(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
    main_session: bool,
) -> String {
    as_v17(&state_json_v16(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
        main_session,
    ))
}

/// The version-17 form of a version-16 pretty `text`: the version number, and the key bindings
/// `next_session` and `previous_session` in their sorted places.
pub fn as_v17(text: &str) -> String {
    text.replacen("\"version\": 16", "\"version\": 17", 1)
        .replacen(
            "      \"next_waiting\": [",
            "      \"next_session\": [\n        \"Alt+.\"\n      ],\n      \"next_waiting\": [",
            1,
        )
        .replacen(
            "      \"quick_prompt\": [",
            "      \"previous_session\": [\n        \"Alt+,\"\n      ],\n      \"quick_prompt\": [",
            1,
        )
}

/// Creates the state folder and writes the default state of version 17 with
/// `settings.main_session` off, so a launch starts no main session (P-A8, research MS-19).
pub fn seed_state_main_off(env: &TempEnv) {
    seed_state(env, &state_json_v17(1, &[], 1, &[], true, false));
}

/// The two tool configuration files a launch must never touch (FR-016, SC-006), with the hash of
/// each as it was when [`TempEnv::seed_tool_config_sentinels`] wrote it.
pub struct ToolConfigSentinels {
    home: PathBuf,
}

impl ToolConfigSentinels {
    /// The SHA-256 of `home/.claude/settings.json` and of `home/.claude.json`, `None` for a file
    /// that is gone.
    pub fn hashes(&self) -> [Option<String>; 2] {
        [".claude/settings.json", ".claude.json"].map(|name| {
            fs::read(self.home.join(name))
                .ok()
                .map(|bytes| format!("{:x}", Sha256::digest(bytes)))
        })
    }

    /// The hashes as they were written by the seed: both files unchanged and present.
    pub fn seeded_hashes() -> [String; 2] {
        [
            format!("{:x}", Sha256::digest(b"{\"sentinel\": \"settings\"}\n")),
            format!("{:x}", Sha256::digest(b"{\"sentinel\": \"claude\"}\n")),
        ]
    }

    /// Fails unless both files still hold exactly what the seed wrote.
    pub fn assert_unchanged(&self) {
        let [settings, claude] = Self::seeded_hashes();
        assert_eq!(
            self.hashes(),
            [Some(settings), Some(claude)],
            "a tool configuration file changed"
        );
    }
}

/// A version-12 `state.json` of contracts/state-store.md, the previous format: the fields of
/// [`state_json_v10`], and `key_bindings` with the sixteen default entries.
pub fn state_json_v12(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    as_v12(&state_json_v10(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    ))
}

/// The default `key_bindings` of a version-12 file as a JSON value.
pub fn default_key_bindings_value() -> serde_json::Value {
    let mut bindings: serde_json::Value = serde_json::from_str(DEFAULT_KEY_BINDINGS).unwrap();
    // The two switch keys of version 17.
    bindings["next_session"] = serde_json::json!(["Alt+."]);
    bindings["previous_session"] = serde_json::json!(["Alt+,"]);
    bindings
}

/// The default `key_bindings` object of a version-12 pretty `settings` record (sixteen actions;
/// [`default_key_bindings_value`] adds the two switch keys of version 17).
pub const DEFAULT_KEY_BINDINGS: &str = "{\n      \"add_project\": [\n        \"a\"\n      ],\n      \"attach\": [\n        \"Enter\"\n      ],\n      \"delete\": [\n        \"X\"\n      ],\n      \"detach\": [\n        \"Ctrl+]\"\n      ],\n      \"diagnostics\": [\n        \"i\"\n      ],\n      \"fold\": [\n        \"f\"\n      ],\n      \"help\": [\n        \"?\"\n      ],\n      \"move_down\": [\n        \"Down\",\n        \"j\"\n      ],\n      \"move_up\": [\n        \"Up\",\n        \"k\"\n      ],\n      \"new_session\": [\n        \"n\"\n      ],\n      \"next_waiting\": [\n        \"w\"\n      ],\n      \"quick_prompt\": [\n        \"p\"\n      ],\n      \"quit\": [\n        \"q\"\n      ],\n      \"rename\": [\n        \"r\"\n      ],\n      \"settings\": [\n        \"s\"\n      ],\n      \"stop\": [\n        \"S\"\n      ]\n    }";

/// The version-12 form of a version-10 pretty `text`: the version number, and the default
/// `key_bindings` after `session_limit`.
pub fn as_v12(text: &str) -> String {
    let text = text.replacen("\"version\": 10", "\"version\": 12", 1);
    let old = "\"session_limit\": 10\n  }";
    assert!(text.contains(old), "no default settings record in {text}");
    text.replacen(
        old,
        &format!("\"session_limit\": 10,\n    \"key_bindings\": {DEFAULT_KEY_BINDINGS}\n  }}"),
        1,
    )
}

/// A version-10 `state.json` of contracts/state-store.md, the previous format: the fields of [`state_json_v9`], and a `settings` record of the six fields, all default
/// but `bell_enabled`.
pub fn state_json_v10(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    as_v10(&state_json_v9(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    ))
}

/// The version-10 form of a version-9 pretty `text`: the version number, and `mouse_enabled`
/// (default on) after `theme`.
pub fn as_v10(text: &str) -> String {
    let text = text.replacen("\"version\": 9", "\"version\": 10", 1);
    let old = "\"theme\": \"system\",\n    \"bell_enabled\"";
    assert!(text.contains(old), "no default settings record in {text}");
    text.replacen(
        old,
        "\"theme\": \"system\",\n    \"mouse_enabled\": true,\n    \"bell_enabled\"",
        1,
    )
}

/// A version-9 `state.json` of contracts/state-store.md, the previous format: the fields of
/// [`state_json_v8`], and a `settings` record of the five fields, all default but `bell_enabled`.
pub fn state_json_v9(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    as_v9(&state_json_v8(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    ))
}

/// The version-9 form of a version-7 or version-8 pretty `text`: the version number, and the four
/// settings that version 9 added at their defaults after `bell_enabled` (which is kept).
pub fn as_v9(text: &str) -> String {
    let text = text
        .replacen("\"version\": 7", "\"version\": 9", 1)
        .replacen("\"version\": 8", "\"version\": 9", 1);
    for bell_enabled in [true, false] {
        let old = format!("\"settings\": {{\n    \"bell_enabled\": {bell_enabled}\n  }}");
        if text.contains(&old) {
            let new = format!(
                "\"settings\": {{\n    \"theme\": \"system\",\n    \"bell_enabled\": {bell_enabled},\n    \"default_tool\": null,\n    \"default_isolation\": true,\n    \"session_limit\": 10\n  }}"
            );
            return text.replacen(&old, &new, 1);
        }
    }
    panic!("no bell-only settings record in {text}");
}

/// A version-8 `state.json` of contracts/state-store.md, the previous format: the fields of
/// [`state_json_v7`], and the `tool` of every session is `claude`.
pub fn state_json_v8(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    state_json_v7(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    )
    .replacen("\"version\": 7", "\"version\": 8", 1)
}

/// Like [`state_json_v8`], with the `pending_prompt` of each session given.
pub fn state_json_v8_with_prompts(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV7],
    bell_enabled: bool,
) -> String {
    state_json_v7_with_prompts(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
    )
    .replacen("\"version\": 7", "\"version\": 8", 1)
}

/// A version-7 `state.json` of contracts/state-store.md, the previous format: as
/// [`state_json_v6`], with `"pending_prompt": null` last in every session.
pub fn state_json_v7(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
    bell_enabled: bool,
) -> String {
    let sessions: Vec<SessionRowV7> = sessions
        .iter()
        .map(|(id, project_id, name, status, since, workspace)| {
            (
                *id,
                *project_id,
                *name,
                *status,
                *since,
                workspace.clone(),
                None,
            )
        })
        .collect();
    state_json_v7_with_prompts(
        next_project_id,
        projects,
        next_session_id,
        &sessions,
        bell_enabled,
    )
}

/// Like [`state_json_v7`], with the `pending_prompt` of each session given: `Some(text)` writes
/// the string verbatim, `None` writes `null`.
pub fn state_json_v7_with_prompts(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV7],
    bell_enabled: bool,
) -> String {
    let file = StateFileV7 {
        version: 7,
        next_project_id,
        projects: projects
            .iter()
            .map(|&(id, name, path, repository, folded)| StateProject {
                id,
                name,
                path,
                repository,
                folded,
            })
            .collect(),
        next_session_id,
        sessions: sessions
            .iter()
            .map(
                |(id, project_id, name, status, status_since, workspace, pending_prompt)| {
                    StateSessionV7 {
                        id: *id,
                        project_id: *project_id,
                        name,
                        tool: "claude",
                        isolated: workspace.is_some(),
                        workspace: workspace.as_ref(),
                        handle: format!("oxherd-{id}"),
                        status,
                        status_since: *status_since,
                        created_at: 1_797_239_287 + id,
                        pending_prompt: *pending_prompt,
                    }
                },
            )
            .collect(),
        settings: serde_json::json!({ "bell_enabled": bell_enabled }),
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    text
}

/// An empty state of any `version` whose `settings` value is `settings` verbatim, or absent for
/// `None`: the damaged and newer files of contracts/state-store.md "Load classification".
pub fn state_json_with_raw_settings(version: u32, settings: Option<serde_json::Value>) -> String {
    state_json_with_settings(version, settings, 1, &[], 1, &[])
}

fn state_json_with_settings(
    version: u32,
    settings: Option<serde_json::Value>,
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[SessionRowV5],
) -> String {
    let file = StateFileV5 {
        version,
        settings,
        next_project_id,
        projects: projects
            .iter()
            .map(|&(id, name, path, repository, folded)| StateProject {
                id,
                name,
                path,
                repository,
                folded,
            })
            .collect(),
        next_session_id,
        sessions: sessions
            .iter()
            .map(
                |(id, project_id, name, status, status_since, workspace)| StateSessionV5 {
                    id: *id,
                    project_id: *project_id,
                    name,
                    tool: "claude",
                    isolated: workspace.is_some(),
                    workspace: workspace.as_ref(),
                    handle: format!("oxherd-{id}"),
                    status,
                    status_since: *status_since,
                    created_at: 1_797_239_287 + id,
                },
            )
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    text
}

/// The workspace of an isolated session `name` in the layout before 019, made with git: the branch
/// `oxherd/<name>` at `HEAD` and the worktree `<parent>/<project folder>-oxherd/<name>`.
pub fn create_earlier_workspace(project: &Path, name: &str) -> WorkspaceRow {
    let folder = project.file_name().unwrap().to_string_lossy().into_owned();
    let root = project.parent().unwrap().join(format!("{folder}-oxherd"));
    let row = WorkspaceRow {
        path: root.join(name).to_string_lossy().into_owned(),
        branch: format!("oxherd/{name}"),
        base: git_head(project),
        removed: false,
    };
    fs::create_dir_all(&root).unwrap();
    git(project, &["branch", "--no-track", &row.branch, &row.base]);
    git(project, &["worktree", "add", "-q", &row.path, &row.branch]);
    row
}

/// Seeds a version-4 state holding project 1 (`project`, a repository) and isolated session 1
/// named `name` with `status`, and creates its workspace with git: the branch `oxherd/<name>` at
/// `HEAD` and the worktree `<parent>/<project folder>-oxherd/<name>`. Returns the saved row.
/// A test that needs the folder gone removes it afterwards.
pub fn seed_isolated_session(
    env: &TempEnv,
    project: &Path,
    name: &str,
    status: &str,
) -> WorkspaceRow {
    let folder = project.file_name().unwrap().to_string_lossy().into_owned();
    let row = create_earlier_workspace(project, name);
    let path = project.to_string_lossy();
    seed_state(
        env,
        &state_json_v4(
            2,
            &[(1, &folder, &path, true, false)],
            2,
            &[(1, 1, name, status, Some(row.clone()))],
        ),
    );
    row
}

// ---- the isolated-workspace rig (004): one real repository, a real throwaway host, fake agents ----

/// The kind of project folder an [`IsolatedRig`] registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    /// The top folder of a repository with one commit.
    Repository,
    /// A repository with no commits yet.
    NoCommits,
    /// A folder that is not in a repository.
    PlainDir,
    /// A folder inside a repository, not its top folder.
    Subdirectory,
}

/// Whether the launch `PATH` of an [`IsolatedRig`] holds git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitOnPath {
    Yes,
    No,
}

/// Links to the only tools a launch without git needs into `dir`: tmux for the host and `sleep`
/// for the fake agents. Every other system directory is left off that `PATH`.
fn install_tools_without_git(dir: &Path) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["tmux", "sleep"] {
        let real = std::env::split_paths(&path)
            .map(|candidate| candidate.join(tool))
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("{tool} is not installed on PATH"));
        symlink(real, dir.join(tool)).unwrap();
    }
}

/// One project `api` that is a real git repository whose parent is a temp folder, a real throwaway
/// tmux host on its own socket, a recording `git` shim first on the launch `PATH`, fake agents,
/// and a launched main screen. Fields drop in order: the launch first, then the host guard (which
/// kills every agent), then the directories.
pub struct IsolatedRig {
    pub launched: Launched,
    pub guard: HostGuard,
    pub agents: FakeAgentDir,
    pub env: TempEnv,
    pub shim: TempDir,
    pub parent: TempDir,
    pub project: PathBuf,
    pub git_log: PathBuf,
    /// The session tool the rig's fake agent stands for, and the form picks.
    pub tool: ToolCase,
    /// The second project `api` of [`IsolatedRig::with_second_project`], in its own temp parent.
    pub second: Option<SecondProject>,
    /// Whether the rig was seeded with sessions of the layout before 019, whose folder
    /// `<parent>/api-oxherd` stays beside the project.
    earlier: bool,
}

/// Another folder of the repository of an [`IsolatedRig`], registered as project 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondKind {
    /// A linked worktree of the same repository (`git worktree add --detach`).
    Checkout,
    /// A clone of the repository.
    Clone,
}

/// What an [`IsolatedRig`] holds before it launches, besides project 1 (019).
#[derive(Debug, Clone, Copy, Default)]
pub enum Seeded<'a> {
    /// Nothing: an empty list.
    #[default]
    Nothing,
    /// One isolated session of the layout before 019 for each name (ids from 1), each with its real
    /// worktree and branch, in a version-12 state file.
    Earlier(&'a [&'a str]),
    /// One isolated session `name` whose saved workspace is in neither layout, in a version-12
    /// state file, and a running agent `oxherd-1` on the host.
    Unmatched(&'a str),
}

/// The options of [`IsolatedRig::assemble_with`] that most rigs leave at their default.
#[derive(Debug, Clone, Copy, Default)]
struct Extras<'a> {
    second: Option<SecondKind>,
    seeded: Seeded<'a>,
}

/// The second project of an [`IsolatedRig`]: `<parent>/api`, which has its own temp parent.
pub struct SecondProject {
    pub parent: TempDir,
    pub project: PathBuf,
}

impl IsolatedRig {
    /// A repository with one commit and the default timing.
    pub fn new() -> Self {
        Self::new_for(CLAUDE_CODE)
    }

    /// [`IsolatedRig::new`] with `tool` as the session tool.
    pub fn new_for(tool: ToolCase) -> Self {
        Self::build_for(
            tool,
            &[],
            &[],
            oxherd::sessions::stop::SessionTiming::default(),
        )
    }

    /// `extra_files` are committed too (`(relative path, content)`); `agent_env` is added to the
    /// launch environment snapshot, so it reaches both the agents and (minus the names git
    /// scrubs) git.
    pub fn build(
        extra_files: &[(&str, &str)],
        agent_env: &[(OsString, OsString)],
        timing: oxherd::sessions::stop::SessionTiming,
    ) -> Self {
        Self::build_for(CLAUDE_CODE, extra_files, agent_env, timing)
    }

    /// [`IsolatedRig::build`] with `tool` as the session tool.
    pub fn build_for(
        tool: ToolCase,
        extra_files: &[(&str, &str)],
        agent_env: &[(OsString, OsString)],
        timing: oxherd::sessions::stop::SessionTiming,
    ) -> Self {
        Self::assemble(
            tool,
            ProjectKind::Repository,
            GitOnPath::Yes,
            extra_files,
            agent_env,
            timing,
        )
    }

    /// A project of `kind`, with git on the launch `PATH` or not, and the default timing.
    pub fn with_project(kind: ProjectKind, on_path: GitOnPath) -> Self {
        Self::with_project_for(CLAUDE_CODE, kind, on_path)
    }

    /// [`IsolatedRig::with_project`] with `tool` as the session tool.
    pub fn with_project_for(tool: ToolCase, kind: ProjectKind, on_path: GitOnPath) -> Self {
        Self::assemble(
            tool,
            kind,
            on_path,
            &[],
            &[],
            oxherd::sessions::stop::SessionTiming::default(),
        )
    }

    /// A repository with one commit as project 1, and a second folder of it (a checkout or a
    /// clone, with a temp parent of its own) as project 2.
    pub fn with_second_project(tool: ToolCase, kind: SecondKind) -> Self {
        Self::assemble_with(
            tool,
            ProjectKind::Repository,
            GitOnPath::Yes,
            &[],
            &[],
            oxherd::sessions::stop::SessionTiming::default(),
            Extras {
                second: Some(kind),
                ..Extras::default()
            },
        )
    }

    /// A repository with one commit and one isolated session of the layout before 019 for each of
    /// `names`, saved in a version-12 file and backed by real worktrees and branches.
    pub fn with_earlier_sessions(tool: ToolCase, names: &[&str]) -> Self {
        Self::assemble_with(
            tool,
            ProjectKind::Repository,
            GitOnPath::Yes,
            &[],
            &[],
            oxherd::sessions::stop::SessionTiming::default(),
            Extras {
                seeded: Seeded::Earlier(names),
                ..Extras::default()
            },
        )
    }

    /// A repository with one commit, a saved isolated session `name` whose workspace is in neither
    /// layout, and a running agent `oxherd-1` on the host.
    pub fn with_unmatched_session(tool: ToolCase, name: &str) -> Self {
        Self::assemble_with(
            tool,
            ProjectKind::Repository,
            GitOnPath::Yes,
            &[],
            &[],
            oxherd::sessions::stop::SessionTiming::default(),
            Extras {
                seeded: Seeded::Unmatched(name),
                ..Extras::default()
            },
        )
    }

    fn assemble(
        tool: ToolCase,
        kind: ProjectKind,
        on_path: GitOnPath,
        extra_files: &[(&str, &str)],
        agent_env: &[(OsString, OsString)],
        timing: oxherd::sessions::stop::SessionTiming,
    ) -> Self {
        Self::assemble_with(
            tool,
            kind,
            on_path,
            extra_files,
            agent_env,
            timing,
            Extras::default(),
        )
    }

    fn assemble_with(
        tool: ToolCase,
        kind: ProjectKind,
        on_path: GitOnPath,
        extra_files: &[(&str, &str)],
        agent_env: &[(OsString, OsString)],
        timing: oxherd::sessions::stop::SessionTiming,
        extras: Extras,
    ) -> Self {
        let env = TempEnv::new();
        let agents = FakeAgentDir::for_tool(tool);
        // A fake agent must be installed, or `n` refuses with "no supported agent tool". A test
        // that needs another fake agent overwrites this one.
        agents.fake_agent_sleep();
        let guard = HostGuard::new();
        // In the canonical `/tmp`: oxherd shows canonical paths, and on macOS the default temp
        // folder is both a symlink (`/var` to `/private/var`) and long enough to cut screen rows.
        let parent = tempfile::Builder::new()
            .tempdir_in(canonical(Path::new("/tmp")))
            .unwrap();
        let project = match kind {
            ProjectKind::Repository => canonical(&git_repo(&parent, "api", 1)),
            ProjectKind::NoCommits => canonical(&git_repo(&parent, "api", 0)),
            ProjectKind::PlainDir => {
                let dir = parent.path().join("api");
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("file.txt"), "plain\n").unwrap();
                canonical(&dir)
            }
            ProjectKind::Subdirectory => {
                let top = git_repo(&parent, "api", 1);
                let dir = top.join("service");
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("file.txt"), "service\n").unwrap();
                git(&top, &["add", "-A"]);
                git(&top, &["commit", "-q", "-m", "service"]);
                canonical(&dir)
            }
        };
        for (relative, content) in extra_files {
            fs::write(project.join(relative), content).unwrap();
        }
        if !extra_files.is_empty() {
            git(&project, &["add", "-A"]);
            git(&project, &["commit", "-q", "-m", "extra"]);
        }
        let shim = tempfile::Builder::new()
            .prefix("oxherd-git-shim-")
            .tempdir()
            .unwrap();
        let git_log = match on_path {
            GitOnPath::Yes => install_git_shim(shim.path()),
            GitOnPath::No => {
                install_tools_without_git(shim.path());
                shim.path().join("git.log")
            }
        };
        let repository = kind != ProjectKind::PlainDir;
        let second = extras.second.map(|second_kind| {
            let parent = tempfile::Builder::new()
                .tempdir_in(canonical(Path::new("/tmp")))
                .unwrap();
            let dir = parent.path().join("api");
            match second_kind {
                SecondKind::Checkout => git_second_checkout(&project, &dir),
                SecondKind::Clone => git_clone(&project, &dir),
            }
            SecondProject {
                project: canonical(&dir),
                parent,
            }
        });
        let mut projects = vec![(1, "api", project.to_str().unwrap(), repository, false)];
        if let Some(second) = &second {
            projects.push((2, "api-two", second.project.to_str().unwrap(), true, false));
        }
        match extras.seeded {
            Seeded::Nothing => seed_sessions(&env, &projects, &[]),
            Seeded::Earlier(names) => {
                let rows: Vec<SessionRowV5> = names
                    .iter()
                    .zip(1..)
                    .map(|(name, id)| {
                        let row = create_earlier_workspace(&project, name);
                        (id, 1, *name, "exited", None, Some(row))
                    })
                    .collect();
                let next_session = rows.len() as u64 + 1;
                seed_state(
                    &env,
                    &state_json_v12(2, &projects, next_session, &rows, true),
                );
            }
            Seeded::Unmatched(name) => {
                let elsewhere = parent.path().join("elsewhere").join(name);
                let row = WorkspaceRow {
                    path: elsewhere.to_string_lossy().into_owned(),
                    branch: format!("oxherd/{name}"),
                    base: git_head(&project),
                    removed: false,
                };
                seed_state(
                    &env,
                    &state_json_v12(
                        2,
                        &projects,
                        2,
                        &[(1, 1, name, "working", None, Some(row))],
                        true,
                    ),
                );
                let program = agents.claude();
                guard.tmux(&[
                    "new-session",
                    "-d",
                    "-s",
                    "oxherd-1",
                    "-x",
                    "80",
                    "-y",
                    "24",
                    "-c",
                    &env.home().to_string_lossy(),
                    &program.to_string_lossy(),
                ]);
            }
        }
        let earlier = matches!(extras.seeded, Seeded::Earlier(_));
        let launched = Self::launch(&env, &guard, &agents, &shim, on_path, agent_env, timing);
        Self {
            launched,
            guard,
            agents,
            env,
            shim,
            parent,
            project,
            git_log,
            tool,
            second,
            earlier,
        }
    }

    /// `PATH` of the launch and of the agents: the git shim, the fake agents, the directory holding
    /// tmux, then the system directories. Without git: the fake agents and the shim directory,
    /// which then holds only links to tmux and `sleep` (see [`install_tools_without_git`]).
    fn path(agents: &FakeAgentDir, shim: &TempDir, on_path: GitOnPath) -> OsString {
        let mut dirs = vec![shim.path().to_path_buf(), agents.path().to_path_buf()];
        if on_path == GitOnPath::Yes {
            dirs.extend(real_tmux().parent().map(Path::to_path_buf));
            dirs.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        }
        std::env::join_paths(dirs).unwrap()
    }

    fn launch(
        env: &TempEnv,
        guard: &HostGuard,
        agents: &FakeAgentDir,
        shim: &TempDir,
        on_path: GitOnPath,
        agent_env: &[(OsString, OsString)],
        timing: oxherd::sessions::stop::SessionTiming,
    ) -> Launched {
        let path = Self::path(agents, shim, on_path);
        let mut launch = launch_env(env, &env.home());
        launch.path = Some(path.clone());
        launch.agent_env = vec![
            (OsString::from("PATH"), path),
            (OsString::from("HOME"), env.home_value()),
            // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ];
        launch.agent_env.extend(agent_env.iter().cloned());
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            socket_name: guard.socket().to_string(),
            timing,
            ..LaunchDeps::default()
        };
        serialized(|| run_launch(&launch, &deps)).unwrap()
    }

    /// `$HOME/.oxherd/worktrees/api-<hash>/<name>`.
    pub fn workspace_path(&self, name: &str) -> PathBuf {
        expected_worktree(&self.env, &self.project, name)
    }

    /// `oxherd/<name>-<hash>`.
    pub fn branch(&self, name: &str) -> String {
        expected_branch(&self.project, name)
    }

    /// The folder that holds the worktrees of the project: `$HOME/.oxherd/worktrees/api-<hash>`.
    pub fn project_folder(&self) -> PathBuf {
        self.workspace_path("x").parent().unwrap().to_path_buf()
    }

    /// A key press, with process spawns (git, tmux) serialized against script writes in other
    /// test threads.
    pub fn press_char(&mut self, c: char) {
        serialized(|| {
            self.launched
                .app
                .handle_event(&key(c), &mut self.launched.services);
        });
    }

    pub fn press_code(&mut self, code: KeyCode) {
        serialized(|| {
            self.launched.app.handle_event(
                &press(code, KeyModifiers::NONE),
                &mut self.launched.services,
            );
        });
    }

    pub fn confirm(&mut self) {
        self.press_code(KeyCode::Enter);
    }

    /// `n`, with the form's tool picked as this rig's.
    pub fn open_form(&mut self) {
        self.press_char('n');
        serialized(|| {
            choose_tool(
                &mut self.launched.app,
                &mut self.launched.services,
                self.tool,
            );
        });
    }

    /// `n`, then Enter: a session with the proposed name and the switch as the form offers it.
    pub fn create_default(&mut self) {
        self.open_form();
        self.confirm();
    }

    pub fn screen(&mut self, width: u16, height: u16) -> Vec<String> {
        render_lines(
            &mut self.launched.app,
            &self.launched.services,
            width,
            height,
        )
    }

    /// The saved state as JSON.
    pub fn state(&self) -> serde_json::Value {
        serde_json::from_slice(&read_state(&self.env)).unwrap()
    }

    /// Replaces the fake `claude` with `body` (a shell script body).
    pub fn write_agent(&self, body: &str) {
        let path = self.agents.claude();
        write_executable(&path, format!("#!/bin/sh\n{body}"), 0o755);
    }

    /// Runs the loop's ticks until `done` holds: each pass moves the app on by the real timer.
    pub fn tick_until(&mut self, what: &str, mut done: impl FnMut(&App) -> bool) {
        wait_until(what, || {
            let now = self.launched.services.timer.now();
            serialized(|| self.launched.app.tick(now, &mut self.launched.services));
            done(&self.launched.app)
        });
    }
}

impl IsolatedRig {
    /// Panics on residue (SC-008): a `*-oxherd` or `.oxherd` folder outside the test's own
    /// `TempDir`s, an entry in the project's temp parent beside the project, or a shim log outside
    /// the shim's own `TempDir`.
    pub fn assert_no_residue(&self) {
        let parent = self.parent.path();
        if let Some(outside) = parent.parent() {
            assert!(
                !outside.join("api-oxherd").exists(),
                "a workspaces folder was left outside the project's temp parent: {:?}",
                outside.join("api-oxherd")
            );
            assert!(
                !outside.join(".oxherd").exists(),
                "an oxherd folder was left outside the test's temp directory: {:?}",
                outside.join(".oxherd")
            );
        }
        if let Some((folder, existed)) = real_oxherd_home() {
            assert!(
                existed || !folder.exists(),
                "a test created the real oxherd folder: {folder:?}"
            );
        }
        let mut entries: Vec<String> = fs::read_dir(parent)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert!(
            entries
                .iter()
                .all(|name| name == "api" || (self.earlier && name == "api-oxherd")),
            "the project's temp parent holds more than the project: {entries:?}"
        );
        assert!(
            self.git_log.starts_with(self.shim.path()),
            "the git shim logs outside its own TempDir: {:?}",
            self.git_log
        );
        assert!(
            !self.project.join("git.log").exists() && !parent.join("git.log").exists(),
            "the git shim wrote its log next to the project"
        );
    }
}

impl Drop for IsolatedRig {
    /// Runs before the fields drop, so the folders are still there to look at. A check while
    /// unwinding would hide the first failure.
    fn drop(&mut self) {
        if !thread::panicking() {
            self.assert_no_residue();
        }
    }
}

impl Default for IsolatedRig {
    fn default() -> Self {
        Self::new()
    }
}

/// A session row without its trailing `  <time>` column (`45s`, `12m`, `3h`, `2d`). The time of a
/// real run depends on the wall clock, so the tests compare the rest of the row; a row with no
/// time column fails the test.
pub fn without_time(row: &str) -> String {
    let row = row.trim_end();
    let (rest, time) = row
        .rsplit_once("  ")
        .unwrap_or_else(|| panic!("no time column in {row:?}"));
    let digits = time.strip_suffix(['s', 'm', 'h', 'd']).unwrap_or("");
    assert!(
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()),
        "no time column in {row:?}"
    );
    rest.to_string()
}

// ---- Antigravity sessions (012): one project, a real throwaway tmux host, fake `antigravity` ----

/// One plain-directory project `api` in a temp home, a real private tmux host on its own socket, a
/// launched main screen, and only a fake `antigravity` (from the [`TempEnv`] helpers) installed.
/// `marker` is exported to every agent, so a test can tell what an agent inherited. Fields drop in
/// order: the launch first, then the host guard (which kills every agent), then the directories.
pub struct AntigravityRig {
    pub launched: Launched,
    pub guard: HostGuard,
    pub env: TempEnv,
    pub project: PathBuf,
    marker_value: String,
}

/// The variable [`AntigravityRig`] exports to its agents.
pub const AGENT_MARKER: &str = "OXHERD_TEST_SECRET";

impl AntigravityRig {
    /// Launches the main screen. Write the fake `antigravity` into `env.bin()` first with
    /// `install`, which runs after the directories exist and before the launch looks for tools.
    pub fn new(install: impl FnOnce(&TempEnv), marker_value: &str) -> Self {
        let env = TempEnv::new();
        let guard = HostGuard::new();
        let project = canonical(&{
            let dir = env.home().join("api");
            fs::create_dir_all(&dir).unwrap();
            dir
        });
        seed_state(
            &env,
            &state_json(2, &[(1, "api", project.to_str().unwrap(), false, false)]),
        );
        env.symlink_real_tmux();
        install(&env);
        let launched = Self::launch(&env, &guard, marker_value);
        Self {
            launched,
            guard,
            env,
            project,
            marker_value: marker_value.to_string(),
        }
    }

    /// Runs the launch on the rig's tmux socket, as starting oxherd does.
    fn launch(env: &TempEnv, guard: &HostGuard, marker_value: &str) -> Launched {
        // The temp `bin/` only, so a `claude` of the machine running the test is never found.
        let path = env.path_value();
        let mut launch = launch_env(env, &env.home());
        launch.path = Some(path.clone());
        launch.agent_env = vec![
            (OsString::from("PATH"), path),
            (OsString::from("HOME"), env.home_value()),
            // tmux prints the tabs of its listing as `_` to a client with no UTF-8 locale.
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
            (OsString::from(AGENT_MARKER), OsString::from(marker_value)),
        ];
        let deps = LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            socket_name: guard.socket().to_string(),
            ..LaunchDeps::default()
        };
        serialized(|| run_launch(&launch, &deps)).unwrap()
    }

    /// Quits and starts oxherd again on the same state, tmux server, and agents.
    pub fn restart(self) -> Self {
        let Self {
            launched,
            guard,
            env,
            project,
            marker_value,
        } = self;
        drop(launched);
        let launched = Self::launch(&env, &guard, &marker_value);
        Self {
            launched,
            guard,
            env,
            project,
            marker_value,
        }
    }

    /// A key press, with process spawns serialized against script writes in other test threads.
    pub fn press_char(&mut self, c: char) {
        serialized(|| {
            self.launched
                .app
                .handle_event(&key(c), &mut self.launched.services);
        });
    }

    pub fn confirm(&mut self) {
        serialized(|| {
            self.launched.app.handle_event(
                &press(KeyCode::Enter, KeyModifiers::NONE),
                &mut self.launched.services,
            );
        });
    }

    /// `n`, then Enter: the first installed tool, the proposed name.
    pub fn create_default(&mut self) {
        self.press_char('n');
        self.confirm();
    }

    /// `p` on the project header, `prompt` typed into the form's initial prompt field, and Enter:
    /// a session with the proposed name and the first installed tool, holding `prompt`.
    pub fn create_with_prompt(&mut self, prompt: &str) {
        self.press_char('p');
        serialized(|| {
            type_text(&mut self.launched.app, &mut self.launched.services, prompt);
        });
        self.confirm();
    }

    /// One observation tick on the real timer.
    pub fn tick(&mut self) {
        let now = self.launched.services.timer.now();
        serialized(|| self.launched.app.tick(now, &mut self.launched.services));
    }

    /// The main screen at 110×14.
    pub fn rows(&mut self) -> Vec<String> {
        render_lines(&mut self.launched.app, &self.launched.services, 110, 14)
    }

    /// The first row that holds `text`, if any.
    pub fn row_with(&mut self, text: &str) -> Option<String> {
        self.rows().into_iter().find(|row| row.contains(text))
    }

    /// Ticks until a row holds `text`, and returns that row.
    pub fn tick_until_row(&mut self, what: &str, text: &str) -> String {
        let mut found = None;
        wait_until(what, || {
            self.tick();
            found = self.row_with(text);
            found.is_some()
        });
        found.unwrap()
    }

    /// The saved state as JSON.
    pub fn state(&self) -> serde_json::Value {
        serde_json::from_slice(&read_state(&self.env)).unwrap()
    }
}
