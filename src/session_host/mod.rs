//! tmux session host probe and socket namespace.

pub mod bar;
pub mod config;
#[cfg(test)]
pub mod fake;
pub mod listing;
mod output;
pub mod screens;
mod send;

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::Duration;

use self::bar::SessionBar;
use crate::error::{HostUnavailableReason, probe_detail};
use crate::process::{
    ChildEnv, ForegroundChild, ForegroundRunner, ProcessOutput, ProcessRunner, RunError,
};
use crate::search_path::find_executable;
use crate::sessions::SessionId;
use crate::sessions::prompt::PromptText;
use crate::ui::keys::HostKeys;
use crate::ui::theme::{ColorDepth, Theme};

pub use self::output::{FINAL_OUTPUT_ROWS, FinalOutput};
pub use self::screens::Screens;

/// The private tmux namespace: every server command oxherd runs passes `-L oxherd`.
pub const SOCKET_NAME: &str = "oxherd";

/// How long `tmux -V` may take before the host counts as not working.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// The executable looked up on `PATH`.
pub const PROGRAM: &str = "tmux";

/// The name of a session inside the private host: `oxherd-<id>`, derived from the id and never
/// from the session name (research S-02). Looked up by exact match only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Handle(String);

/// The name of the main session inside the private host (feature 023, research MS-02). The only
/// place this text appears in production code.
pub const MAIN_HANDLE: &str = "oxherd-main";

impl Handle {
    /// The handle of the main session: fixed, and never equal to [`Handle::of`] for any id.
    pub fn main() -> Self {
        Self(MAIN_HANDLE.to_string())
    }

    /// The constructor for a session the manager creates.
    pub fn of(id: SessionId) -> Self {
        Self(format!("oxherd-{}", id.0))
    }

    /// Wraps a name exactly as the host listed it. Used only for Unassigned sessions, which the
    /// manager did not create; never written to saved state.
    pub fn listed(name: &str) -> Self {
        Self(name.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One pane of the host, as `list-panes -a` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneInfo {
    pub pid: u32,
    /// The pane's process ended but the pane is still shown.
    pub dead: bool,
    /// Epoch second of the window's last output; `None` when the host gave no usable value.
    pub activity: Option<u64>,
}

/// A host command that did not work: which step, and the verbatim output or OS error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFailure {
    /// Names the step, as in "start the agent in the session host".
    pub what: String,
    /// Verbatim stderr, else stdout, else the OS error or `timed out after <n>s`.
    pub detail: String,
}

/// What asking the host which agents run found (research S-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Liveness {
    /// Every pane of the namespace by session name. Names that are not handles of a record are
    /// ignored by the callers (FR-029).
    Listing(BTreeMap<String, PaneInfo>),
    /// No tmux server answers: every handle is absent.
    NoServer,
    /// The host could not be asked; no status may change.
    Unknown(HostFailure, FailureCause),
}

/// Why the listing command gave no usable answer, without its text (spec 015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCause {
    /// The command could not be started.
    SpawnFailed,
    /// The command did not finish in time.
    TimedOut,
    /// The command exited with a failure; `None` when it ended without an exit code.
    Exited(Option<i32>),
    /// The command exited 0 but its output could not be read.
    Unreadable,
}

/// What a [`Liveness`] says about one handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// The pane process runs; `pid` is also its process group.
    Alive(u32),
    Ended,
    Unknown,
}

impl Liveness {
    /// The only interpretation the UI and the stop machine use: a listing with the handle and a
    /// live pane is `Alive`; a listing without it, a dead pane, or no server is `Ended`; a failed
    /// query is `Unknown`.
    pub fn state_of(&self, handle: &Handle) -> AgentState {
        match self {
            Self::Listing(panes) => match panes.get(handle.as_str()) {
                Some(PaneInfo {
                    pid, dead: false, ..
                }) => AgentState::Alive(*pid),
                Some(PaneInfo { dead: true, .. }) | None => AgentState::Ended,
            },
            Self::NoServer => AgentState::Ended,
            Self::Unknown(..) => AgentState::Unknown,
        }
    }
}

/// The tmux client of an attach as `list-clients` reports it (data-model.md `ClientView`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientView {
    /// The session the client is on now.
    pub session: Handle,
    /// The width of the client in columns.
    pub width: u16,
}

/// Whether the host takes the mouse for the bottom bar: the effective value of one create, attach
/// or `set_bars`, `On` only when the Mouse setting is on and the host reports status clicks
/// (data-model.md `HostMouse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostMouse {
    Off,
    On,
}

/// Everything the host needs to start an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRequest {
    pub handle: Handle,
    /// The tool executable found on `PATH` at confirm time.
    pub program: PathBuf,
    /// The project directory the agent starts in.
    pub dir: PathBuf,
    /// Columns and rows of the manager's terminal.
    pub size: (u16, u16),
    /// The first bar of the new session: the hints and its own entry. The full bar comes at the
    /// next attach or poll (plan P-A8).
    pub bar: SessionBar,
    /// The three host keys in force at this create (the chain binds them).
    pub keys: HostKeys,
    /// The theme in force at this create: the status line takes its key summary colors.
    pub theme: Theme,
    /// Whether the host takes the mouse for the bottom bar.
    pub mouse: HostMouse,
    /// Names of the environment variables the agent receives from the host's client.
    pub env_names: Vec<OsString>,
}

/// A started agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Created {
    /// The pane pid, greater than 1; also the process group of the agent.
    pub pid: u32,
}

/// The version of tmux as `tmux -V` reports it (data-model.md `HostVersion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostVersion {
    pub major: u16,
    pub minor: u16,
}

impl HostVersion {
    /// Reads `tmux <major>.<minor>[<letters>]` and `tmux next-<major>.<minor>`; any other output
    /// (`tmux master`, `tmux openbsd-7.5`, nothing) has no number to compare and gives `None`.
    pub fn parse(stdout: &str) -> Option<Self> {
        let rest = stdout.trim().strip_prefix("tmux ")?.trim_start();
        let rest = rest.strip_prefix("next-").unwrap_or(rest);
        let (major, minor) = rest.split_once('.')?;
        let digits = minor
            .find(|c: char| !c.is_ascii_digit())
            .map_or(minor, |end| &minor[..end]);
        Some(Self {
            major: major.parse().ok()?,
            minor: digits.parse().ok()?,
        })
    }

    /// Whether the host reports `#{mouse_status_range}` for a click on the status line: tmux 3.4
    /// or newer.
    pub fn has_status_clicks(self) -> bool {
        (self.major, self.minor) >= (3, 4)
    }
}

/// Whether the session host can be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionHostStatus {
    /// `program` ran `-V` and exited 0; `version` is read from its output, `None` when the output
    /// has no number (`tmux master`).
    Available {
        program: PathBuf,
        version: Option<HostVersion>,
    },
    /// Anything else; `detail` is the verbatim probe output or OS error, empty when there is none.
    Unavailable {
        reason: HostUnavailableReason,
        detail: String,
    },
}

/// The only way oxherd reaches tmux.
#[derive(Debug, Clone, Copy)]
pub struct SessionHost<'a> {
    runner: &'a dyn ProcessRunner,
    timeout: Duration,
}

impl<'a> SessionHost<'a> {
    pub fn new(runner: &'a dyn ProcessRunner, timeout: Duration) -> Self {
        Self { runner, timeout }
    }

    /// Looks tmux up on `path` and runs `tmux -V`. No server is started.
    pub fn probe(&self, path: Option<&OsStr>) -> SessionHostStatus {
        let unavailable =
            |reason, detail: String| SessionHostStatus::Unavailable { reason, detail };
        let Some(program) = find_executable(PROGRAM, path) else {
            return unavailable(HostUnavailableReason::NotFound, String::new());
        };
        let version: [&OsStr; 1] = [OsStr::new("-V")];
        match self
            .runner
            .run(&program, &version, &ChildEnv::Inherit, self.timeout)
        {
            Ok(output) if output.status.success() => SessionHostStatus::Available {
                version: HostVersion::parse(&output.stdout),
                program,
            },
            Ok(output) => unavailable(
                HostUnavailableReason::NonZeroExit(output.status.code()),
                probe_detail(&output.stderr, &output.stdout),
            ),
            Err(RunError::Spawn(error)) => {
                unavailable(HostUnavailableReason::SpawnFailed, error.to_string())
            }
            Err(RunError::TimedOut) => unavailable(HostUnavailableReason::TimedOut, String::new()),
        }
    }
}

/// The launch probe of the session host, run again on demand (spec 015).
pub trait HostProbe: Debug {
    /// Looks tmux up on `PATH` and runs `tmux -V`, bounded by the probe timeout. No server is
    /// started.
    fn probe(&self) -> SessionHostStatus;
}

/// The production [`HostProbe`]: the same lookup and `-V` run as [`SessionHost::probe`], with the
/// `PATH` value of the launch.
#[derive(Debug)]
pub struct PathProbe {
    runner: Box<dyn ProcessRunner>,
    path: Option<OsString>,
    timeout: Duration,
}

impl PathProbe {
    pub fn new(runner: Box<dyn ProcessRunner>, path: Option<OsString>, timeout: Duration) -> Self {
        Self {
            runner,
            path,
            timeout,
        }
    }
}

impl HostProbe for PathProbe {
    fn probe(&self) -> SessionHostStatus {
        SessionHost::new(&*self.runner, self.timeout).probe(self.path.as_deref())
    }
}

/// What the manager asks of the session host (contracts/session-host.md).
/// The tmux client of an attach, running with the terminal of this process.
pub trait AttachClient: Debug {
    /// `Ok(true)` once the client has exited, whatever its status; never blocks.
    fn try_wait(&mut self) -> io::Result<bool>;
    /// Blocks until the client exits.
    fn wait(&mut self) -> io::Result<()>;
    /// The process id of the client, which names it in `list-clients`; `None` when it has none.
    fn pid(&self) -> Option<u32> {
        None
    }
}

impl AttachClient for Box<dyn ForegroundChild> {
    fn try_wait(&mut self) -> io::Result<bool> {
        self.as_mut().try_wait()
    }

    fn wait(&mut self) -> io::Result<()> {
        self.as_mut().wait()
    }

    fn pid(&self) -> Option<u32> {
        self.as_ref().pid()
    }
}

pub trait SessionGateway: Debug {
    /// `list-panes -a` (S-09). Never fails: failures are [`Liveness::Unknown`].
    fn liveness(&self) -> Liveness;
    /// The creation chain (S-04 to S-06, S-14). `Ok` carries the pane pid, greater than 1.
    fn create(&self, request: &CreateRequest) -> Result<Created, HostFailure>;
    /// `kill-session` of exactly this handle. A handle that is already gone counts as `Ok`.
    fn remove(&self, handle: &Handle) -> Result<(), HostFailure>;
    /// The configuration chain (with `keys` as the host keys and the status line in the colors of
    /// `theme`), the `bars` of the sessions, and `attach-session`, started with inherited stdio.
    /// `mouse` is the effective mouse of this attach.
    /// Returns as soon as the client runs; the caller waits for it through the handle.
    fn attach(
        &self,
        handle: &Handle,
        bars: &[SessionBar],
        keys: HostKeys,
        theme: Theme,
        mouse: HostMouse,
    ) -> Result<Box<dyn AttachClient>, HostFailure>;
    /// One host call that sets the bar of every session of `bars` (contracts/host-chain.md §5).
    /// `Ok` also when no server runs, and with no bars nothing runs.
    fn set_bars(&self, bars: &[SessionBar], theme: Theme) -> Result<(), HostFailure>;
    /// The client whose process id is `pid`: the session it is on and its width
    /// (contracts/host-chain.md §6). `None` when the host does not list it. Never fails.
    fn attached_client(&self, pid: u32) -> Option<ClientView>;
    /// `set-option -g status-style` in the colors of `theme`: one global option restyles the bar
    /// of every running session at once. `Ok` also when no server runs.
    fn set_status_style(&self, theme: Theme) -> Result<(), HostFailure>;
    /// The visible screen of each handle, in one host call. Never fails: failures are
    /// [`Screens::Failed`]. An empty `handles` returns `Captured(empty)` without running tmux.
    fn screens(&self, handles: &[Handle]) -> Screens;
    /// Types `text` into the agent of `handle` as one paste, then one Enter (contracts/
    /// session-host.md §1). The caller has already decided that the session is live. `Ok` means
    /// the host accepted the input, not that the agent read it.
    fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure>;
    /// What the host still holds of the ended session `handle`, in one host call. Never fails:
    /// every failure is [`FinalOutput::Gone`].
    fn final_output(&self, handle: &Handle) -> FinalOutput;
    /// `detach-client -s` of exactly this handle: every client attached to it returns. `Ok` also
    /// when no client is attached, or the session or the server is gone.
    fn detach(&self, handle: &Handle) -> Result<(), HostFailure>;
}

/// What failed to start an agent.
const CREATE_WHAT: &str = "start the agent in the session host";
const REMOVE_WHAT: &str = "remove the session from the session host";
const ATTACH_WHAT: &str = "attach to the session";
const STYLE_WHAT: &str = "restyle the status line of the running sessions";
const BARS_WHAT: &str = "update the session bar";

/// Variables the host sets for its own terminals; they never travel to the agent by name.
const HOST_OWNED_VARS: [&str; 3] = ["TERM", "TMUX", "TMUX_PANE"];

/// Variables removed from the environment of every tmux child, so that the manager also works
/// inside the user's own tmux (FR-015).
const NESTING_VARS: [&str; 2] = ["TMUX", "TMUX_PANE"];

/// The production gateway: every command is `tmux -L <socket> …` through the injected runners,
/// with exactly the injected environment (minus [`NESTING_VARS`]). No environment value is ever
/// placed in argv.
#[derive(Debug)]
pub struct TmuxGateway {
    runner: Box<dyn ProcessRunner>,
    foreground: Box<dyn ForegroundRunner>,
    program: PathBuf,
    socket: String,
    env: Vec<(OsString, OsString)>,
    /// How long every call but `attach` may take.
    timeout: Duration,
    /// The color depth of the status line the host draws (contracts/theme-roles.md §5).
    depth: ColorDepth,
}

impl TmuxGateway {
    pub fn new(
        runner: Box<dyn ProcessRunner>,
        foreground: Box<dyn ForegroundRunner>,
        program: PathBuf,
        socket: String,
        env: Vec<(OsString, OsString)>,
        timeout: Duration,
    ) -> Self {
        let env = env
            .into_iter()
            .filter(|(name, _)| !NESTING_VARS.iter().any(|var| name == OsStr::new(var)))
            .collect();
        Self {
            runner,
            foreground,
            program,
            socket,
            env,
            timeout,
            depth: ColorDepth::Mono,
        }
    }

    /// The same gateway drawing the status line of a session at `depth`.
    #[must_use]
    pub fn with_depth(mut self, depth: ColorDepth) -> Self {
        self.depth = depth;
        self
    }

    fn child_env(&self) -> ChildEnv {
        ChildEnv::Exactly(self.env.clone())
    }

    /// `-L <socket>` and then `args`.
    fn argv(&self, args: &[OsString]) -> Vec<OsString> {
        let mut argv = vec![OsString::from("-L"), OsString::from(&self.socket)];
        argv.extend(args.iter().cloned());
        argv
    }

    fn run(&self, argv: &[OsString]) -> Result<ProcessOutput, RunError> {
        let args: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();
        self.runner
            .run(&self.program, &args, &self.child_env(), self.timeout)
    }

    /// The names in the global environment of the server, for unsetting (S-05). The values are
    /// dropped on the spot.
    fn global_environment_names(&self) -> Result<Vec<String>, HostFailure> {
        let argv = self.argv(&words(&["show-environment", "-g"]));
        match self.run(&argv) {
            Ok(output) if output.status.success() => Ok(env_names(&output.stdout)),
            Ok(output) if no_server(&output.stderr) => Ok(Vec::new()),
            other => Err(failure_from(CREATE_WHAT, other, self.timeout)),
        }
    }

    /// The arguments of the creation chain (after `-L <socket>`).
    fn create_args(&self, request: &CreateRequest, stale: &[String]) -> Vec<OsString> {
        let mut args = words(&["-f", "/dev/null"]);
        for name in stale {
            args.extend(words(&[
                "set-environment",
                "-g",
                "-u",
                name,
                config::SEPARATOR,
            ]));
        }
        args.extend(
            config::host_config(request.keys, request.theme, self.depth, request.mouse)
                .iter()
                .map(OsString::from),
        );
        args.extend(words(&[
            config::SEPARATOR,
            "set-option",
            "-g",
            "update-environment",
        ]));
        args.push(update_environment(&request.env_names));
        args.extend(words(&[
            config::SEPARATOR,
            "new-session",
            "-d",
            "-s",
            request.handle.as_str(),
            "-c",
        ]));
        args.push(escape_os(request.dir.as_os_str()));
        args.extend(words(&[
            "-x",
            &request.size.0.to_string(),
            "-y",
            &request.size.1.to_string(),
        ]));
        args.extend(words(&[
            "-P",
            "-F",
            "#{pane_pid}",
            "--",
            "/bin/sh",
            "-c",
            "exec \"$0\"",
        ]));
        args.push(escape_os(request.program.as_os_str()));
        args.push(OsString::from(config::SEPARATOR));
        args.extend(bar::option_command(&request.bar, request.theme, self.depth));
        args
    }
}

impl SessionGateway for TmuxGateway {
    fn liveness(&self) -> Liveness {
        let mut args = words(&["list-panes", "-a", "-F"]);
        args.push(OsString::from(listing::LIST_FORMAT));
        listing::interpret(self.run(&self.argv(&args)), self.timeout)
    }

    fn screens(&self, handles: &[Handle]) -> Screens {
        self.capture_screens(handles)
    }

    fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure> {
        self.send_prompt(handle, text)
    }

    fn final_output(&self, handle: &Handle) -> FinalOutput {
        self.read_final_output(handle)
    }

    fn detach(&self, handle: &Handle) -> Result<(), HostFailure> {
        self.detach_clients(handle)
    }

    fn create(&self, request: &CreateRequest) -> Result<Created, HostFailure> {
        let stale = self.global_environment_names()?;
        let argv = self.argv(&self.create_args(request, &stale));
        let output = match self.run(&argv) {
            Ok(output) if output.status.success() => output,
            other => return Err(failure_from(CREATE_WHAT, other, self.timeout)),
        };
        let pid = output
            .stdout
            .lines()
            .next()
            .and_then(|line| line.trim().parse::<u32>().ok())
            .filter(|pid| *pid > 1);
        match pid {
            Some(pid) => Ok(Created { pid }),
            None => {
                // The host accepted the command but there is no agent to signal: do not leave
                // its session behind. A failure of this clean-up is not worth a second message.
                let _ = self.remove(&request.handle);
                Err(HostFailure {
                    what: CREATE_WHAT.to_string(),
                    detail: if output.stdout.is_empty() {
                        "the session host did not report the agent's process id".to_string()
                    } else {
                        output.stdout
                    },
                })
            }
        }
    }

    fn remove(&self, handle: &Handle) -> Result<(), HostFailure> {
        let args = vec![
            OsString::from("kill-session"),
            OsString::from("-t"),
            OsString::from(format!("={}", handle.as_str())),
        ];
        match self.run(&self.argv(&args)) {
            Ok(output)
                if output.status.success()
                    || output.stderr.contains("can't find session")
                    || no_server(&output.stderr) =>
            {
                Ok(())
            }
            other => Err(failure_from(REMOVE_WHAT, other, self.timeout)),
        }
    }

    fn set_status_style(&self, theme: Theme) -> Result<(), HostFailure> {
        let mut args = words(&["set-option", "-g", "status-style"]);
        args.push(OsString::from(config::status_style(theme, self.depth)));
        args.push(OsString::from(config::SEPARATOR));
        args.extend(words(&["set-option", "-g", "status-left"]));
        args.push(OsString::from(config::STATUS_LEFT));
        match self.run(&self.argv(&args)) {
            Ok(output) if output.status.success() || no_server(&output.stderr) => Ok(()),
            other => Err(failure_from(STYLE_WHAT, other, self.timeout)),
        }
    }

    fn set_bars(&self, bars: &[SessionBar], theme: Theme) -> Result<(), HostFailure> {
        let args = bar::session_commands(bars, theme, self.depth);
        if args.is_empty() {
            return Ok(());
        }
        match self.run(&self.argv(&args)) {
            Ok(output) if output.status.success() || no_server(&output.stderr) => Ok(()),
            other => Err(failure_from(BARS_WHAT, other, self.timeout)),
        }
    }

    fn attached_client(&self, pid: u32) -> Option<ClientView> {
        let mut args = words(&["list-clients", "-F"]);
        args.push(OsString::from(listing::CLIENT_FORMAT));
        let output = self.run(&self.argv(&args)).ok()?;
        if !output.status.success() {
            return None;
        }
        listing::parse_clients(&output.stdout, pid)
    }

    fn attach(
        &self,
        handle: &Handle,
        bars: &[SessionBar],
        keys: HostKeys,
        theme: Theme,
        mouse: HostMouse,
    ) -> Result<Box<dyn AttachClient>, HostFailure> {
        let mut args = words(&["-f", "/dev/null"]);
        args.extend(
            config::host_config(keys, theme, self.depth, mouse)
                .iter()
                .map(OsString::from),
        );
        let commands = bar::session_commands(bars, theme, self.depth);
        if !commands.is_empty() {
            args.push(OsString::from(config::SEPARATOR));
            args.extend(commands);
        }
        args.extend(words(&[
            config::SEPARATOR,
            "attach-session",
            "-t",
            &format!("={}", handle.as_str()),
        ]));
        let argv = self.argv(&args);
        let args: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();
        self.foreground
            .spawn_foreground(&self.program, &args, &self.child_env())
            .map(|child| Box::new(child) as Box<dyn AttachClient>)
            .map_err(|error| HostFailure {
                what: ATTACH_WHAT.to_string(),
                detail: error.to_string(),
            })
    }
}

fn words(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

/// The value of `update-environment`: the names the agent receives, sorted, space-joined. The
/// names the host owns are left out, and so is anything that cannot be a name in a list.
fn update_environment(names: &[OsString]) -> OsString {
    let mut kept: Vec<&[u8]> = names
        .iter()
        .map(|name| name.as_bytes())
        .filter(|name| {
            !name.is_empty()
                && !name
                    .iter()
                    .any(|byte| byte.is_ascii_whitespace() || *byte == b'=')
                && !HOST_OWNED_VARS.iter().any(|var| var.as_bytes() == *name)
        })
        .collect();
    kept.sort_unstable();
    kept.dedup();
    OsString::from_vec(kept.join(&b' '))
}

/// [`config::escape_arg`] for a path.
fn escape_os(value: &OsStr) -> OsString {
    match value.as_bytes().strip_suffix(b";") {
        Some(head) => {
            let mut bytes = head.to_vec();
            bytes.extend_from_slice(b"\\;");
            OsString::from_vec(bytes)
        }
        None => value.to_os_string(),
    }
}

/// The names `show-environment -g` lists: `NAME=value`, or `-NAME` for a removed variable. Only
/// names that are plain identifiers are kept, so each can be passed on as one argument.
fn env_names(stdout: &str) -> Vec<String> {
    let mut names: Vec<String> = stdout
        .lines()
        .filter_map(|line| {
            let name = line.strip_prefix('-').unwrap_or(line);
            let name = name.split_once('=').map_or(name, |(name, _)| name);
            is_identifier(name).then(|| name.to_string())
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// tmux 3.3a says one of these when no server runs (S-09).
fn no_server(stderr: &str) -> bool {
    stderr.starts_with("no server running on ") || stderr.starts_with("error connecting to ")
}

/// The failure of a host command that did not succeed: stderr verbatim, else stdout, else the
/// exit status, the OS error, or `timed out after <n>s`.
fn failure_from(
    what: &str,
    result: Result<ProcessOutput, RunError>,
    timeout: Duration,
) -> HostFailure {
    let detail = match result {
        Ok(output) => {
            let detail = probe_detail(&output.stderr, &output.stdout);
            if detail.is_empty() {
                output.status.to_string()
            } else {
                detail
            }
        }
        Err(RunError::Spawn(error)) => error.to_string(),
        Err(RunError::TimedOut) => format!("timed out after {}s", timeout.as_secs()),
    };
    HostFailure {
        what: what.to_string(),
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{ScriptedRunner, signal_status};
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_main_handle_is_oxherd_main() {
        assert_eq!(Handle::main().as_str(), "oxherd-main");
        assert_eq!(MAIN_HANDLE, "oxherd-main");
    }

    #[test]
    fn the_main_handle_differs_from_the_handle_of_every_session_id() {
        let main = Handle::main();
        for id in [0, 1, 2, 9, 10, 1000, u64::MAX] {
            assert_ne!(main, Handle::of(SessionId(id)), "{id}");
        }
    }

    fn version(major: u16, minor: u16) -> HostVersion {
        HostVersion { major, minor }
    }

    #[test]
    fn host_version_parses_the_numbered_forms() {
        assert_eq!(HostVersion::parse("tmux 3.3a\n"), Some(version(3, 3)));
        assert_eq!(HostVersion::parse("tmux 3.4"), Some(version(3, 4)));
        assert_eq!(HostVersion::parse("tmux next-3.6\n"), Some(version(3, 6)));
        assert_eq!(HostVersion::parse("  tmux 10.12  "), Some(version(10, 12)));
    }

    #[test]
    fn host_version_refuses_every_other_form() {
        for text in [
            "tmux master",
            "tmux openbsd-7.5",
            "",
            "\n",
            "tmux",
            "tmux 3",
            "3.4",
        ] {
            assert_eq!(HostVersion::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn status_clicks_need_tmux_3_4_or_newer() {
        assert!(!version(3, 3).has_status_clicks());
        assert!(!version(2, 9).has_status_clicks());
        assert!(version(3, 4).has_status_clicks());
        assert!(version(3, 6).has_status_clicks());
        assert!(version(4, 0).has_status_clicks());
    }

    /// A directory holding an executable `tmux`, and its `PATH` value.
    fn with_tmux() -> (tempfile::TempDir, OsString) {
        let tmp = tempfile::tempdir().unwrap();
        let tmux = tmp.path().join(PROGRAM);
        fs::write(&tmux, "").unwrap();
        fs::set_permissions(&tmux, fs::Permissions::from_mode(0o755)).unwrap();
        let path = tmp.path().as_os_str().to_owned();
        (tmp, path)
    }

    fn probe(runner: &ScriptedRunner, path: &OsStr) -> SessionHostStatus {
        SessionHost::new(runner, PROBE_TIMEOUT).probe(Some(path))
    }

    fn unavailable(reason: HostUnavailableReason, detail: &str) -> SessionHostStatus {
        SessionHostStatus::Unavailable {
            reason,
            detail: detail.to_string(),
        }
    }

    #[test]
    fn tmux_not_on_path_is_not_found_and_never_run() {
        let tmp = tempfile::tempdir().unwrap();
        let runner = ScriptedRunner::exits(0, "tmux 3.4\n", "");
        let status = probe(&runner, tmp.path().as_os_str());
        assert_eq!(status, unavailable(HostUnavailableReason::NotFound, ""));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn a_spawn_error_carries_the_os_error() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::new(|| Err(RunError::Spawn(io::Error::from_raw_os_error(2))));
        let status = probe(&runner, &path);
        let os_error = io::Error::from_raw_os_error(2).to_string();
        assert_eq!(
            status,
            unavailable(HostUnavailableReason::SpawnFailed, &os_error)
        );
    }

    #[test]
    fn exit_zero_is_available_and_runs_only_the_version_flag() {
        let (tmp, path) = with_tmux();
        let runner = ScriptedRunner::exits(0, "tmux 3.4\n", "");
        let status = probe(&runner, &path);
        let program = tmp.path().join(PROGRAM);
        assert_eq!(
            status,
            SessionHostStatus::Available {
                program: program.clone(),
                version: Some(version(3, 4)),
            }
        );
        assert_eq!(runner.calls(), [(program, vec![OsString::from("-V")])]);
    }

    #[test]
    fn the_probe_keeps_the_version_of_the_output() {
        let (_tmp, path) = with_tmux();
        for (stdout, expected) in [
            ("tmux 3.3a\n", Some(version(3, 3))),
            ("tmux next-3.6\n", Some(version(3, 6))),
            ("tmux master\n", None),
            ("", None),
        ] {
            let runner = ScriptedRunner::exits(0, stdout, "");
            let SessionHostStatus::Available { version, .. } = probe(&runner, &path) else {
                panic!("{stdout:?} should be available");
            };
            assert_eq!(version, expected, "{stdout:?}");
        }
    }

    #[test]
    fn a_failed_probe_shows_stderr_verbatim() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::exits(1, "ignored\n", "broken install\nsecond line\n");
        assert_eq!(
            probe(&runner, &path),
            unavailable(
                HostUnavailableReason::NonZeroExit(Some(1)),
                "broken install\nsecond line\n"
            )
        );
    }

    #[test]
    fn a_failed_probe_without_stderr_falls_back_to_stdout() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::exits(2, "only stdout\n", "");
        assert_eq!(
            probe(&runner, &path),
            unavailable(HostUnavailableReason::NonZeroExit(Some(2)), "only stdout\n")
        );
    }

    #[test]
    fn a_failed_probe_without_output_has_no_detail() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::exits(1, "", "");
        assert_eq!(
            probe(&runner, &path),
            unavailable(HostUnavailableReason::NonZeroExit(Some(1)), "")
        );
    }

    #[test]
    fn a_signal_exit_has_no_code() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::new(|| {
            Ok(crate::process::ProcessOutput {
                status: signal_status(9),
                stdout: String::new(),
                stderr: String::new(),
            })
        });
        assert_eq!(
            probe(&runner, &path),
            unavailable(HostUnavailableReason::NonZeroExit(None), "")
        );
    }

    #[test]
    fn a_timeout_has_no_detail() {
        let (_tmp, path) = with_tmux();
        let runner = ScriptedRunner::new(|| Err(RunError::TimedOut));
        assert_eq!(
            probe(&runner, &path),
            unavailable(HostUnavailableReason::TimedOut, "")
        );
    }

    #[test]
    fn path_probe_matches_session_host_probe() {
        type Make = fn() -> ScriptedRunner;
        let cases: [(&str, Make); 5] = [
            ("available", || ScriptedRunner::exits(0, "tmux 3.4\n", "")),
            ("non-zero exit", || ScriptedRunner::exits(1, "", "broken\n")),
            ("spawn failure", || {
                ScriptedRunner::new(|| Err(RunError::Spawn(io::Error::from_raw_os_error(2))))
            }),
            ("timeout", || {
                ScriptedRunner::new(|| Err(RunError::TimedOut))
            }),
            ("not found", || ScriptedRunner::exits(0, "tmux 3.4\n", "")),
        ];
        for (name, make) in cases {
            let (_tmp, with) = with_tmux();
            let empty = tempfile::tempdir().unwrap();
            let path = if name == "not found" {
                empty.path().as_os_str().to_owned()
            } else {
                with
            };
            let expected = SessionHost::new(&make(), PROBE_TIMEOUT).probe(Some(&path));
            let actual = PathProbe::new(Box::new(make()), Some(path), PROBE_TIMEOUT).probe();
            assert_eq!(actual, expected, "{name}");
        }
        let none = PathProbe::new(
            Box::new(ScriptedRunner::exits(0, "", "")),
            None,
            PROBE_TIMEOUT,
        );
        assert_eq!(
            none.probe(),
            SessionHost::new(&ScriptedRunner::exits(0, "", ""), PROBE_TIMEOUT).probe(None)
        );
    }

    // ---- gateway ----

    use crate::process::ScriptedForeground;
    use crate::ui::keys::{Key, KeyBindings};
    use std::rc::Rc;

    const SOCKET: &str = "oxherd-t-1";

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn pair(name: &str, value: &str) -> (OsString, OsString) {
        (OsString::from(name), OsString::from(value))
    }

    fn agent_env() -> Vec<(OsString, OsString)> {
        vec![
            pair("PATH", "/bin:/usr/bin"),
            pair("TERM", "xterm-256color"),
            pair("TMUX", "/tmp/tmux-1000/default,1,0"),
            pair("TMUX_PANE", "%3"),
            pair("SENTINEL", "s3cr3t-value"),
        ]
    }

    /// The environment every tmux child gets: the injected one without the nesting variables.
    fn child_env() -> ChildEnv {
        ChildEnv::Exactly(vec![
            pair("PATH", "/bin:/usr/bin"),
            pair("TERM", "xterm-256color"),
            pair("SENTINEL", "s3cr3t-value"),
        ])
    }

    struct Rig {
        gateway: TmuxGateway,
        runner: Rc<ScriptedRunner>,
        foreground: ScriptedForeground,
    }

    fn rig_from(runner: ScriptedRunner, foreground: ScriptedForeground) -> Rig {
        let runner = Rc::new(runner);
        let gateway = TmuxGateway::new(
            Box::new(Rc::clone(&runner)),
            Box::new(foreground.clone()),
            PathBuf::from("/usr/bin/tmux"),
            SOCKET.to_string(),
            agent_env(),
            Duration::from_secs(2),
        );
        Rig {
            gateway,
            runner,
            foreground,
        }
    }

    fn rig_with(answers: &[(i32, &str, &str)]) -> Rig {
        rig_from(
            ScriptedRunner::sequence(answers),
            ScriptedForeground::exits(0),
        )
    }

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    /// The Detach key every test that does not care about it passes.
    /// The default host keys with `detach` as the key that leaves.
    fn keys_with(detach: Key) -> HostKeys {
        HostKeys {
            detach,
            ..KeyBindings::default().host_keys()
        }
    }

    fn keys() -> HostKeys {
        KeyBindings::default().host_keys()
    }

    fn request(id: u64) -> CreateRequest {
        CreateRequest {
            handle: Handle::of(SessionId(id)),
            program: PathBuf::from("/opt/bin/claude"),
            dir: PathBuf::from("/home/dev/code/api"),
            size: (120, 40),
            bar: bar::sample(&Handle::of(SessionId(id))),
            keys: keys(),
            theme: Theme::Dark,
            mouse: HostMouse::Off,
            env_names: ["TMUX_PANE", "SENTINEL", "TERM", "PATH", "TMUX", "HOME"]
                .iter()
                .map(OsString::from)
                .collect(),
        }
    }

    /// The program and arguments of the `n`-th call.
    fn call(rig: &Rig, n: usize) -> (PathBuf, Vec<OsString>) {
        rig.runner.calls()[n].clone()
    }

    fn chain_with(prefix: &[&str], suffix: &[&str]) -> Vec<OsString> {
        let mut args = os(prefix);
        args.extend(
            config::host_config(keys(), Theme::Dark, ColorDepth::Mono, HostMouse::Off)
                .iter()
                .map(OsString::from),
        );
        args.extend(os(suffix));
        args
    }

    #[test]
    fn the_list_command_is_exact_and_runs_with_the_injected_environment() {
        let rig = rig_with(&[(0, "oxherd-1\t4242\t0\t1700000000\n", "")]);

        let liveness = rig.gateway.liveness();

        assert_eq!(
            call(&rig, 0),
            (
                PathBuf::from("/usr/bin/tmux"),
                os(&[
                    "-L",
                    SOCKET,
                    "list-panes",
                    "-a",
                    "-F",
                    "#{session_name}\t#{pane_pid}\t#{pane_dead}\t#{window_activity}"
                ])
            )
        );
        assert_eq!(rig.runner.envs(), [child_env()]);
        assert_eq!(
            liveness.state_of(&Handle::of(SessionId(1))),
            AgentState::Alive(4242)
        );
    }

    #[test]
    fn the_nesting_variables_never_reach_a_tmux_child() {
        let rig = rig_with(&[(0, "", "")]);
        rig.gateway.liveness();
        let ChildEnv::Exactly(vars) = &rig.runner.envs()[0] else {
            panic!("expected an exact environment");
        };
        assert!(
            vars.iter()
                .all(|(name, _)| name != "TMUX" && name != "TMUX_PANE")
        );
        assert_eq!(vars.len(), 3);
    }

    #[test]
    fn create_first_reads_the_global_environment_names() {
        let rig = rig_from(
            ScriptedRunner::sequence(&[
                (1, "", "no server running on /tmp/x\n"),
                (0, "4242\n", ""),
            ]),
            ScriptedForeground::exits(0),
        );

        rig.gateway.create(&request(1)).unwrap();

        assert_eq!(
            call(&rig, 0),
            (
                PathBuf::from("/usr/bin/tmux"),
                os(&["-L", SOCKET, "show-environment", "-g"])
            )
        );
        assert_eq!(rig.runner.envs(), [child_env(), child_env()]);
    }

    #[test]
    fn the_creation_chain_is_exact() {
        let global = "PATH=/bin\nOLDVAR=stale\n-REMOVED\nBASH_FUNC_x%%=() { :; }\nTERM=xterm\n";
        let rig = rig_with(&[(0, global, ""), (0, "4242\n", "")]);

        let created = rig.gateway.create(&request(7)).unwrap();

        assert_eq!(created, Created { pid: 4242 });
        let mut expected = os(&["-L", SOCKET, "-f", "/dev/null"]);
        for name in ["OLDVAR", "PATH", "REMOVED", "TERM"] {
            expected.extend(os(&["set-environment", "-g", "-u", name, ";"]));
        }
        expected.extend(chain_with(
            &[],
            &[
                ";",
                "set-option",
                "-g",
                "update-environment",
                "HOME PATH SENTINEL",
                ";",
                "new-session",
                "-d",
                "-s",
                "oxherd-7",
                "-c",
                "/home/dev/code/api",
                "-x",
                "120",
                "-y",
                "40",
                "-P",
                "-F",
                "#{pane_pid}",
                "--",
                "/bin/sh",
                "-c",
                "exec \"$0\"",
                "/opt/bin/claude",
                ";",
                "set-option",
                "-t",
                "=oxherd-7:",
                "@oxherd_bar",
                &rendered(7),
            ],
        ));
        assert_eq!(call(&rig, 1), (PathBuf::from("/usr/bin/tmux"), expected));
    }

    #[test]
    fn an_empty_global_environment_unsets_nothing() {
        let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
        rig.gateway.create(&request(1)).unwrap();
        let args = call(&rig, 1).1;
        assert_eq!(args[..4], os(&["-L", SOCKET, "-f", "/dev/null"]));
        assert_eq!(args[4], OsString::from("set-option"));
    }

    #[test]
    fn no_environment_value_appears_in_any_argument() {
        let rig = rig_with(&[
            (0, "SENTINEL=s3cr3t-value\nPATH=/bin\n", ""),
            (0, "4242\n", ""),
        ]);
        rig.gateway.create(&request(1)).unwrap();
        rig.gateway.remove(&Handle::of(SessionId(1))).unwrap();
        rig.gateway.liveness();
        rig.gateway
            .attach(
                &Handle::of(SessionId(1)),
                &[],
                keys(),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap();
        let everything: Vec<OsString> = rig
            .runner
            .calls()
            .into_iter()
            .chain(
                rig.foreground
                    .calls()
                    .into_iter()
                    .map(|(program, args, _)| (program, args)),
            )
            .flat_map(|(_, args)| args)
            .collect();
        for arg in &everything {
            let text = arg.to_string_lossy();
            assert!(!text.contains("s3cr3t-value"), "{text}");
            assert!(!text.contains("/bin:/usr/bin"), "{text}");
            assert!(!text.contains("xterm-256color"), "{text}");
        }
        // The names, on the other hand, are there.
        assert!(everything.contains(&OsString::from("HOME PATH SENTINEL")));
    }

    #[test]
    fn a_trailing_semicolon_in_the_directory_the_tool_or_the_bar_is_escaped() {
        let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
        let mut request = request(1);
        request.dir = PathBuf::from("/home/dev/odd;");
        request.program = PathBuf::from("/opt/bin/claude;");
        request.bar.entries[0].text = "● pro#j; Working;".to_string();
        request.bar.entries[0].attached = false;
        rig.gateway.create(&request).unwrap();
        let args = call(&rig, 1).1;
        assert!(args.contains(&OsString::from("/home/dev/odd\\;")));
        assert!(args.contains(&OsString::from("/opt/bin/claude\\;")));
        let value = args.last().and_then(|word| word.to_str()).unwrap();
        assert!(value.ends_with("● pro##j; Working\\;"), "{value}");
    }

    #[test]
    fn session_1_and_session_10_are_addressed_exactly() {
        let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
        rig.gateway.create(&request(1)).unwrap();
        rig.gateway.remove(&Handle::of(SessionId(1))).unwrap();
        rig.gateway
            .attach(
                &Handle::of(SessionId(1)),
                &[bar_of(1)],
                keys(),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap();

        let create = call(&rig, 1).1;
        assert!(create.contains(&OsString::from("oxherd-1")));
        assert!(create.contains(&OsString::from("=oxherd-1:")));
        assert!(
            !create
                .iter()
                .any(|arg| arg == "oxherd-10" || arg == "=oxherd-10")
        );
        assert_eq!(
            call(&rig, 2).1,
            os(&["-L", SOCKET, "kill-session", "-t", "=oxherd-1"])
        );
        let attach = &rig.foreground.calls()[0].1;
        assert_eq!(attach.last(), Some(&OsString::from("=oxherd-1")));
        assert!(attach.contains(&OsString::from("=oxherd-1:")));

        rig.gateway.remove(&Handle::of(SessionId(10))).unwrap();
        assert_eq!(
            call(&rig, 3).1,
            os(&["-L", SOCKET, "kill-session", "-t", "=oxherd-10"])
        );
    }

    fn create_failure(answers: &[(i32, &str, &str)]) -> (HostFailure, Rig) {
        let rig = rig_with(answers);
        let failure = rig.gateway.create(&request(5)).unwrap_err();
        (failure, rig)
    }

    #[test]
    fn a_created_session_answers_with_the_first_line_pid() {
        let rig = rig_with(&[(0, "", ""), (0, "4242\nextra\n", "")]);
        assert_eq!(
            rig.gateway.create(&request(1)).unwrap(),
            Created { pid: 4242 }
        );
        assert_eq!(rig.runner.calls().len(), 2);
    }

    #[test]
    fn a_failed_create_shows_stderr_verbatim_and_removes_nothing() {
        let (failure, rig) =
            create_failure(&[(0, "", ""), (1, "out\n", "duplicate session: oxherd-5\n")]);
        assert_eq!(failure.what, "start the agent in the session host");
        assert_eq!(failure.detail, "duplicate session: oxherd-5\n");
        assert_eq!(rig.runner.calls().len(), 2);
    }

    #[test]
    fn a_failed_create_without_stderr_falls_back_to_stdout() {
        let (failure, _) = create_failure(&[(0, "", ""), (1, "only stdout\n", "")]);
        assert_eq!(failure.detail, "only stdout\n");
    }

    #[test]
    fn a_missing_or_unusable_pid_removes_the_handle_and_fails() {
        for stdout in ["", "\n", "abc\n", "0\n", "1\n", "-4\n"] {
            let (failure, rig) = create_failure(&[(0, "", ""), (0, stdout, ""), (0, "", "")]);
            assert_eq!(
                failure.what, "start the agent in the session host",
                "{stdout:?}"
            );
            assert!(!failure.detail.is_empty(), "{stdout:?}");
            assert_eq!(rig.runner.calls().len(), 3, "{stdout:?}");
            assert_eq!(
                call(&rig, 2).1,
                os(&["-L", SOCKET, "kill-session", "-t", "=oxherd-5"]),
                "{stdout:?}"
            );
        }
    }

    #[test]
    fn a_timeout_or_spawn_error_while_creating_is_a_host_failure() {
        let rig = rig_from(
            ScriptedRunner::new(|| Err(RunError::TimedOut)),
            ScriptedForeground::exits(0),
        );
        let failure = rig.gateway.create(&request(1)).unwrap_err();
        assert_eq!(failure.what, "start the agent in the session host");
        assert_eq!(failure.detail, "timed out after 2s");
        // The environment query failed, so no chain ran.
        assert_eq!(rig.runner.calls().len(), 1);

        let rig = rig_from(
            ScriptedRunner::new(|| Err(RunError::Spawn(io::Error::from_raw_os_error(2)))),
            ScriptedForeground::exits(0),
        );
        let failure = rig.gateway.create(&request(1)).unwrap_err();
        assert_eq!(failure.detail, io::Error::from_raw_os_error(2).to_string());
    }

    #[test]
    fn a_failed_environment_query_stops_before_the_chain() {
        let (failure, rig) = create_failure(&[(1, "", "protocol version mismatch\n")]);
        assert_eq!(failure.detail, "protocol version mismatch\n");
        assert_eq!(rig.runner.calls().len(), 1);
    }

    #[test]
    fn remove_answers() {
        let handle = Handle::of(SessionId(3));
        for (code, stderr, ok) in [
            (0, "", true),
            (1, "can't find session: =oxherd-3\n", true),
            (1, "no server running on /tmp/x\n", true),
            (
                1,
                "error connecting to /tmp/x (No such file or directory)\n",
                true,
            ),
            (1, "server exited unexpectedly\n", false),
        ] {
            let rig = rig_with(&[(code, "", stderr)]);
            let result = rig.gateway.remove(&handle);
            assert_eq!(result.is_ok(), ok, "{stderr:?}");
            if let Err(failure) = result {
                assert_eq!(failure.what, "remove the session from the session host");
                assert_eq!(failure.detail, stderr);
            }
        }
        let rig = rig_from(
            ScriptedRunner::new(|| Err(RunError::TimedOut)),
            ScriptedForeground::exits(0),
        );
        assert_eq!(
            rig.gateway.remove(&handle).unwrap_err().detail,
            "timed out after 2s"
        );
    }

    #[test]
    fn attach_spawns_the_same_argv() {
        let rig = rig_with(&[(0, "", "")]);

        let mut client = rig
            .gateway
            .attach(
                &Handle::of(SessionId(7)),
                &[bar::sample(&Handle::of(SessionId(7)))],
                keys(),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap();
        // The client is returned as it runs; the scripted one has already exited.
        assert!(client.try_wait().unwrap());
        client.wait().unwrap();

        let mut suffix = vec![";".to_string()];
        suffix.extend(bar_words(7));
        suffix.extend([";", "attach-session", "-t", "=oxherd-7"].map(String::from));
        let expected = chain_with(&["-L", SOCKET, "-f", "/dev/null"], &strs(&suffix));
        assert_eq!(
            rig.foreground.calls(),
            [(PathBuf::from("/usr/bin/tmux"), expected, child_env())]
        );
        // The foreground runner is the only one used.
        assert!(rig.runner.calls().is_empty());
    }

    #[test]
    fn a_client_that_exits_with_any_status_is_ok() {
        for code in [0, 1, 255] {
            let rig = rig_from(
                ScriptedRunner::exits(0, "", ""),
                ScriptedForeground::exits(code),
            );
            assert!(
                rig.gateway
                    .attach(
                        &Handle::of(SessionId(1)),
                        &[],
                        keys(),
                        Theme::Dark,
                        HostMouse::Off
                    )
                    .is_ok()
            );
        }
    }

    #[test]
    fn an_attach_that_cannot_start_is_a_host_failure() {
        let rig = rig_from(
            ScriptedRunner::exits(0, "", ""),
            ScriptedForeground::new(|| Err(io::Error::from_raw_os_error(2))),
        );
        let failure = rig
            .gateway
            .attach(
                &Handle::of(SessionId(1)),
                &[],
                keys(),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap_err();
        assert_eq!(failure.what, "attach to the session");
        assert_eq!(failure.detail, io::Error::from_raw_os_error(2).to_string());
    }

    #[test]
    fn environment_names_come_from_names_only() {
        assert_eq!(
            env_names("A=1\n-B\nC=x=y\n=bad\n9X=1\nD E=1\nA=2\n"),
            ["A", "B", "C"]
        );
        assert!(env_names("").is_empty());
    }

    #[test]
    fn update_environment_is_sorted_without_the_host_owned_names() {
        let names: Vec<OsString> = ["Z", "TERM", "A", "TMUX", "TMUX_PANE", "A", "B C", "D=E", ""]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(update_environment(&names), OsString::from("A Z"));
        assert_eq!(update_environment(&[]), OsString::new());
    }

    /// The words of the configuration chain inside `args`: from the first `set-option prefix` on,
    /// up to the `escape-time` value.
    fn chain_in(args: &[OsString]) -> Vec<OsString> {
        let start = args.iter().position(|word| word == "prefix").unwrap() - 2;
        let end = args.iter().position(|word| word == "escape-time").unwrap() + 2;
        args[start..end].to_vec()
    }

    #[test]
    fn create_args_use_the_given_detach_key() {
        for text in ["Ctrl+\\", "Alt+d", "F5", "Alt+;"] {
            let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
            let mut request = request(1);
            request.keys = keys_with(key(text));

            rig.gateway.create(&request).unwrap();

            let expected: Vec<OsString> = config::host_config(
                keys_with(key(text)),
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off,
            )
            .iter()
            .map(OsString::from)
            .collect();
            assert_eq!(chain_in(&call(&rig, 1).1), expected, "{text}");
        }
        // And not the default one.
        let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
        let mut request = request(1);
        request.keys = keys_with(key("Ctrl+\\"));
        rig.gateway.create(&request).unwrap();
        assert!(!call(&rig, 1).1.contains(&OsString::from("C-]")));
    }

    #[test]
    fn attach_args_use_the_given_detach_key() {
        for text in ["Ctrl+\\", "Alt+d", "F5", "Alt+;"] {
            let rig = rig_with(&[(0, "", "")]);

            rig.gateway
                .attach(
                    &Handle::of(SessionId(7)),
                    &[],
                    keys_with(key(text)),
                    Theme::Dark,
                    HostMouse::Off,
                )
                .unwrap();

            let args = rig.foreground.calls()[0].1.clone();
            let expected: Vec<OsString> = config::host_config(
                keys_with(key(text)),
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off,
            )
            .iter()
            .map(OsString::from)
            .collect();
            assert_eq!(chain_in(&args), expected, "{text}");
            assert_eq!(args[args.len() - 1], OsString::from("=oxherd-7"));
        }
        let rig = rig_with(&[(0, "", "")]);
        rig.gateway
            .attach(
                &Handle::of(SessionId(7)),
                &[],
                keys_with(key("Ctrl+\\")),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap();
        assert!(!rig.foreground.calls()[0].1.contains(&OsString::from("C-]")));
    }

    fn bar_of(id: u64) -> SessionBar {
        bar::sample(&Handle::of(SessionId(id)))
    }

    fn rendered(id: u64) -> String {
        bar::render(&bar_of(id), Theme::Dark, ColorDepth::Mono)
    }

    /// What `session_commands` writes for `bar_of(id)`: the option, then its key table with the
    /// no-op switch keys.
    fn bar_words(id: u64) -> Vec<String> {
        let handle = Handle::of(SessionId(id));
        let mut words: Vec<String> = ["set-option", "-t", &format!("={}:", handle.as_str())]
            .into_iter()
            .map(String::from)
            .collect();
        words.extend(["@oxherd_bar".to_string(), rendered(id), ";".to_string()]);
        words.extend(config::session_key_table(
            &handle,
            keys(),
            None,
            None,
            HostMouse::Off,
            &[],
        ));
        words
    }

    fn strs(words: &[String]) -> Vec<&str> {
        words.iter().map(String::as_str).collect()
    }

    #[test]
    fn create_ends_with_the_first_bar_of_the_new_session() {
        let rig = rig_with(&[(0, "", ""), (0, "4242\n", "")]);
        rig.gateway.create(&request(3)).unwrap();
        let args = call(&rig, 1).1;
        let tail = &args[args.len() - 6..];
        assert_eq!(
            tail,
            os(&[
                ";",
                "set-option",
                "-t",
                "=oxherd-3:",
                "@oxherd_bar",
                &rendered(3)
            ])
        );
    }

    #[test]
    fn attach_carries_the_bar_of_every_session_before_attach_session() {
        let rig = rig_with(&[(0, "", "")]);
        rig.gateway
            .attach(
                &Handle::of(SessionId(2)),
                &[bar_of(1), bar_of(2)],
                keys(),
                Theme::Dark,
                HostMouse::Off,
            )
            .unwrap();
        let mut suffix = vec![";".to_string()];
        suffix.extend(bar_words(1));
        suffix.push(";".to_string());
        suffix.extend(bar_words(2));
        suffix.extend([";", "attach-session", "-t", "=oxherd-2"].map(String::from));
        let expected = chain_with(&["-L", SOCKET, "-f", "/dev/null"], &strs(&suffix));
        assert_eq!(rig.foreground.calls()[0].1, expected);
    }

    #[test]
    fn set_bars_is_one_tmux_call_for_every_bar() {
        let rig = rig_with(&[(0, "", "")]);
        rig.gateway
            .set_bars(&[bar_of(1), bar_of(2)], Theme::Dark)
            .unwrap();
        assert_eq!(rig.runner.calls().len(), 1);
        let mut words = vec!["-L".to_string(), SOCKET.to_string()];
        words.extend(bar_words(1));
        words.push(";".to_string());
        words.extend(bar_words(2));
        assert_eq!(call(&rig, 0).1, os(&strs(&words)));
    }

    #[test]
    fn set_bars_with_no_bar_runs_nothing() {
        let rig = rig_with(&[]);
        rig.gateway.set_bars(&[], Theme::Dark).unwrap();
        assert!(rig.runner.calls().is_empty());
    }

    #[test]
    fn set_bars_is_ok_without_a_server_and_fails_on_other_errors() {
        let rig = rig_with(&[(1, "", "no server running on /tmp/tmux-1000/oxherd")]);
        assert_eq!(rig.gateway.set_bars(&[bar_of(1)], Theme::Dark), Ok(()));
        let rig = rig_with(&[(1, "", "can't find session: oxherd-1")]);
        let failure = rig.gateway.set_bars(&[bar_of(1)], Theme::Dark).unwrap_err();
        assert_eq!(failure.what, "update the session bar");
    }

    #[test]
    fn attached_client_asks_list_clients_and_picks_the_pid() {
        let rig = rig_with(&[(0, "10 oxherd-1 100\n11 oxherd-main 90\n", "")]);
        assert_eq!(
            rig.gateway.attached_client(11),
            Some(ClientView {
                session: Handle::main(),
                width: 90
            })
        );
        assert_eq!(
            call(&rig, 0).1,
            os(&[
                "-L",
                SOCKET,
                "list-clients",
                "-F",
                "#{client_pid} #{client_session} #{client_width}"
            ])
        );
    }

    #[test]
    fn attached_client_is_none_without_a_server_or_a_match() {
        let rig = rig_with(&[(1, "", "no server running on /tmp/x")]);
        assert_eq!(rig.gateway.attached_client(11), None);
        let rig = rig_with(&[(0, "10 oxherd-1 100\n", "")]);
        assert_eq!(rig.gateway.attached_client(11), None);
    }
}
