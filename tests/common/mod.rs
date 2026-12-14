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
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oxherd::launch::{FixedTerminalProbe, LaunchDeps, LaunchEnv, Launched, run_launch};
use oxherd::platform::{Os, state_dir_for};
use oxherd::projects::ProjectId;
use oxherd::session_host::Handle;
use oxherd::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
use oxherd::ui::render::render;
use oxherd::ui::{App, Selected, Services};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Span;
use serde::Serialize;
use tempfile::TempDir;

/// Held while a script is written and while a process is spawned. A child forked in one test
/// thread inherits the descriptors another thread has open for writing, and running a script
/// that is still open for writing fails with "Text file busy"; the lock keeps the two apart.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

/// Runs `action` with [`SPAWN_LOCK`] held.
pub fn serialized<T>(action: impl FnOnce() -> T) -> T {
    let _held = SPAWN_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    action()
}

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
        serialized(|| {
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        });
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

// ---- project helpers that need no new library type ----

/// `fs::canonicalize` of `path`; expected paths are built from this, never from a literal.
pub fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

/// Runs git on `dir` with the host configuration switched off.
fn git(dir: &Path, args: &[&str]) {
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

/// A version-3 `state.json` with no sessions, as this build writes it for projects alone.
/// Each project is `(id, name, path, repository, folded)`.
pub fn state_json(next_project_id: u64, projects: &[(u64, &str, &str, bool, bool)]) -> String {
    state_json_v3(next_project_id, projects, 1, &[])
}

/// The state directory the binary resolves for `env`; the launch environment sets no `XDG_STATE_HOME`.
pub fn state_dir(env: &TempEnv) -> PathBuf {
    let launch_env = LaunchEnv {
        path: Some(env.path_value()),
        home: Some(env.home_value()),
        xdg_state_home: None,
        launch_dir: None,
        agent_env: Vec::new(),
    };
    state_dir_for(Os::current(), &launch_env).unwrap()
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
    "a Add project  q Quit",
];

/// The same screen at width 50: the hint starts at column `floor((50 - 22) / 2)` = 14.
pub const SCREEN_50X7: [&str; 7] = [
    "",
    "",
    "              Add a project to begin",
    "",
    "",
    "",
    "a Add project  q Quit",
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
    ensure_script(env, "tmux", || {
        env.fake_tmux_ok();
    });
    ensure_script(env, "claude", || {
        env.fake_tool("claude");
    });
    ensure_script(env, "antigravity", || {
        env.fake_tool("antigravity");
    });
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        ..LaunchDeps::default()
    };
    serialized(|| run_launch(&launch_env(env, launch_dir), &deps)).unwrap()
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
            handle: Handle::of(SessionId(id)),
            status: SessionStatus::Working,
            created_at: 1_797_239_287,
        })
    })
}

/// The index in `app.projects` of the selected header; `None` when nothing or a session is
/// selected.
pub fn selected_index(app: &App) -> Option<usize> {
    match app.selected? {
        Selected::Project(id) => app.projects.index_of(id),
        Selected::Session(_) => None,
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
    terminal.draw(|frame| render(frame, app, services)).unwrap();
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
        let dir = tempfile::Builder::new()
            .prefix("oxherd-guard-")
            .tempdir()
            .unwrap();
        Self {
            socket: Self::next_socket(),
            tmux_tmpdir: Some(dir),
            recorded: Mutex::default(),
        }
    }

    /// A guard for the built binary, which uses the socket `oxherd` (its default): the guard owns a
    /// per-test `TMUX_TMPDIR` and addresses that socket in it.
    pub fn for_binary() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("oxherd-guard-")
            .tempdir()
            .unwrap();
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

/// A temp `PATH` directory named `oxherd-fake-agent-*` holding a fake `claude`, so the
/// residue check (`pgrep -f oxherd-fake-agent`) sees every shell running one.
pub struct FakeAgentDir {
    dir: TempDir,
}

/// Keeps the script shell alive until it is signalled, whatever the signal disposition.
const SLEEP_LOOP: &str = "while :; do sleep 1; done\n";

impl FakeAgentDir {
    pub fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("oxherd-fake-agent-")
            .tempdir()
            .unwrap();
        Self { dir }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Value for `PATH`: this directory only.
    pub fn path_value(&self) -> OsString {
        self.path().as_os_str().to_owned()
    }

    pub fn claude(&self) -> PathBuf {
        self.path().join("claude")
    }

    fn write_claude(&self, body: &str) -> PathBuf {
        let path = self.claude();
        serialized(|| {
            fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        });
        path
    }

    /// Runs until it is killed; ends on hang-up.
    pub fn fake_agent_sleep(&self) -> PathBuf {
        self.write_claude(SLEEP_LOOP)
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
    seed_state(
        env,
        &state_json_v3(next_project, projects, next_session, sessions),
    );
}
