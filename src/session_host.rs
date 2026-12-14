//! tmux session host probe and socket namespace.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

use crate::error::{HostUnavailableReason, probe_detail};
use crate::process::{ProcessRunner, RunError};
use crate::search_path::find_executable;

/// The private tmux namespace: every server command oxherd runs passes `-L oxherd`.
pub const SOCKET_NAME: &str = "oxherd";

/// How long `tmux -V` may take before the host counts as not working.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// The executable looked up on `PATH`.
pub const PROGRAM: &str = "tmux";

/// Arguments for a server command: the private namespace first, then `args`.
#[cfg_attr(not(test), allow(dead_code))] // The first server command arrives with sessions.
fn server_args<'a>(args: &[&'a str]) -> Vec<&'a str> {
    ["-L", SOCKET_NAME]
        .into_iter()
        .chain(args.iter().copied())
        .collect()
}

/// Whether the session host can be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionHostStatus {
    /// `program` ran `-V` and exited 0.
    Available { program: PathBuf },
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
        match self.runner.run(&program, &version, self.timeout) {
            Ok(output) if output.status.success() => SessionHostStatus::Available { program },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{ScriptedRunner, signal_status};
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;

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
                program: program.clone()
            }
        );
        assert_eq!(runner.calls(), [(program, vec![OsString::from("-V")])]);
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
    fn server_commands_start_in_the_private_namespace() {
        assert_eq!(
            server_args(&["list-sessions"]),
            ["-L", "oxherd", "list-sessions"]
        );
        assert_eq!(server_args(&[]), ["-L", "oxherd"]);
        assert_eq!(SOCKET_NAME, "oxherd");
    }
}
