//! Launch errors and their user-facing messages.

use std::fmt;
use std::io;
use std::path::PathBuf;

/// Why the session host probe failed (`SessionHostStatus::Unavailable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostUnavailableReason {
    /// No executable on `PATH`.
    NotFound,
    /// The OS refused to run it.
    SpawnFailed,
    /// Exited non-zero; `None` means it was ended by a signal.
    NonZeroExit(Option<i32>),
    /// Did not finish within the probe deadline.
    TimedOut,
}

/// One launch-time failure per variant; every one ends the process with status 1.
#[derive(Debug)]
pub enum LaunchError {
    SessionHostUnavailable {
        reason: HostUnavailableReason,
        /// Verbatim probe output or OS error; empty when there is nothing to show.
        detail: String,
    },
    StateDirUndetermined {
        detail: String,
    },
    StateDirUnusable {
        path: PathBuf,
        source: io::Error,
    },
    /// The one-time copy of the old `state.json` into the new state folder failed.
    StateCopyFailed {
        from: PathBuf,
        to_dir: PathBuf,
        source: io::Error,
    },
    AlreadyRunning {
        lock_path: PathBuf,
    },
    GuardFailed {
        lock_path: PathBuf,
        source: io::Error,
    },
    NotATerminal {
        stdin_is_tty: bool,
        stdout_is_tty: bool,
    },
    StateFromNewerVersion {
        path: PathBuf,
        found: u64,
        supported: u32,
    },
    StateUnusable {
        path: PathBuf,
        source: io::Error,
    },
}

/// The three required parts of a failure message, plus optional underlying detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMessage {
    pub failed: String,
    pub unchanged: String,
    pub next: String,
    pub detail: Option<String>,
}

impl UserMessage {
    /// Plain text for standard error: `error:` / `unchanged:` / `next:` and, when present,
    /// `detail:` followed by the detail verbatim (one trailing newline trimmed).
    pub fn render(&self) -> String {
        let mut text = format!(
            "error: {}\nunchanged: {}\nnext: {}\n",
            self.failed, self.unchanged, self.next
        );
        if let Some(detail) = &self.detail {
            text.push_str("detail:\n");
            text.push_str(detail.strip_suffix('\n').unwrap_or(detail));
            text.push('\n');
        }
        text
    }
}

/// Detail for a failed probe: its standard error, else its standard output, else empty.
pub fn probe_detail(stderr: &str, stdout: &str) -> String {
    if stderr.is_empty() { stdout } else { stderr }.to_string()
}

/// Message for a terminal I/O failure after the main screen opened.
pub fn terminal_failure(source: io::Error) -> UserMessage {
    UserMessage {
        failed: "the terminal stopped responding".to_string(),
        unchanged: "saved state was left unchanged".to_string(),
        next: "run oxherd again".to_string(),
        detail: Some(source.to_string()),
    }
}

impl LaunchError {
    pub fn user_message(&self) -> UserMessage {
        match self {
            Self::SessionHostUnavailable { reason, detail } => {
                let failed = match reason {
                    HostUnavailableReason::NotFound => {
                        "tmux (the session host) was not found on PATH".to_string()
                    }
                    HostUnavailableReason::SpawnFailed => {
                        "tmux (the session host) could not be run".to_string()
                    }
                    HostUnavailableReason::NonZeroExit(Some(code)) => format!(
                        "tmux (the session host) is not working: \"tmux -V\" exited with status {code}"
                    ),
                    HostUnavailableReason::NonZeroExit(None) => {
                        "tmux (the session host) is not working: \"tmux -V\" was ended by a signal"
                            .to_string()
                    }
                    HostUnavailableReason::TimedOut => {
                        "tmux (the session host) is not working: \"tmux -V\" did not finish within 2 seconds"
                            .to_string()
                    }
                };
                UserMessage {
                    failed,
                    unchanged: "saved state was left unchanged".to_string(),
                    next: "install tmux, check that \"tmux -V\" works, then run oxherd again"
                        .to_string(),
                    detail: (!detail.is_empty()).then(|| detail.clone()),
                }
            }
            Self::StateDirUndetermined { detail } => UserMessage {
                failed: "cannot determine the oxherd folder ~/.oxherd".to_string(),
                unchanged: "nothing was created or changed".to_string(),
                next: "set HOME to your home directory (an absolute path), then run oxherd again"
                    .to_string(),
                detail: Some(detail.clone()),
            },
            Self::StateDirUnusable { path, source } => UserMessage {
                failed: format!("cannot use the oxherd folder {}", path.display()),
                unchanged: "nothing else was created or changed".to_string(),
                next: "check that the directory can be created and written by your user, then run oxherd again"
                    .to_string(),
                detail: Some(source.to_string()),
            },
            Self::StateCopyFailed {
                from,
                to_dir,
                source,
            } => UserMessage {
                failed: format!(
                    "cannot copy the saved state from {} to {}",
                    from.display(),
                    to_dir.display()
                ),
                unchanged: format!(
                    "{} was not changed and no saved state was written to {}",
                    from.display(),
                    to_dir.display()
                ),
                next: format!(
                    "check that {} can be written and has free space, then run oxherd again",
                    to_dir.display()
                ),
                detail: Some(source.to_string()),
            },
            Self::AlreadyRunning { lock_path } => UserMessage {
                failed: format!(
                    "another oxherd is already running for this user (lock {})",
                    lock_path.display()
                ),
                unchanged: "nothing was changed".to_string(),
                next: "switch to the running oxherd, or quit it and run oxherd again".to_string(),
                detail: None,
            },
            Self::GuardFailed { lock_path, source } => UserMessage {
                failed: format!(
                    "cannot check whether another oxherd is running (lock {})",
                    lock_path.display()
                ),
                unchanged: "nothing was changed".to_string(),
                next: format!(
                    "check that {} can be opened by your user, then run oxherd again",
                    lock_path.display()
                ),
                detail: Some(source.to_string()),
            },
            Self::NotATerminal {
                stdin_is_tty,
                stdout_is_tty,
            } => {
                let mut lines = Vec::new();
                if !stdin_is_tty {
                    lines.push("standard input is not a terminal");
                }
                if !stdout_is_tty {
                    lines.push("standard output is not a terminal");
                }
                UserMessage {
                    failed: "oxherd needs an interactive terminal".to_string(),
                    unchanged: "saved state was not read or changed".to_string(),
                    next: "run oxherd directly in a terminal, without redirecting its input or output"
                        .to_string(),
                    detail: (!lines.is_empty()).then(|| lines.join("\n")),
                }
            }
            Self::StateFromNewerVersion {
                path,
                found,
                supported,
            } => UserMessage {
                failed: format!(
                    "saved state was written by a newer oxherd version (format {found}, this build supports {supported})"
                ),
                unchanged: format!("saved state left unchanged at {}", path.display()),
                next: "run the newer oxherd or upgrade".to_string(),
                detail: None,
            },
            Self::StateUnusable { path, source } => {
                let dir = path.parent().unwrap_or(path);
                UserMessage {
                    failed: format!("cannot prepare saved state at {}", path.display()),
                    unchanged: "the existing state file, if any, was left in place".to_string(),
                    next: format!(
                        "check free disk space and permissions on {}, then run oxherd again",
                        dir.display()
                    ),
                    detail: Some(source.to_string()),
                }
            }
        }
    }
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message().failed)
    }
}

impl std::error::Error for LaunchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::StateDirUnusable { source, .. }
            | Self::StateCopyFailed { source, .. }
            | Self::GuardFailed { source, .. }
            | Self::StateUnusable { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_err(text: &str) -> io::Error {
        io::Error::other(text)
    }

    /// The three required lines, in order, are the first three lines of the rendering (SC-009).
    fn three_lines(message: &UserMessage) -> Vec<String> {
        message.render().lines().take(3).map(String::from).collect()
    }

    fn host(reason: HostUnavailableReason, detail: &str) -> LaunchError {
        LaunchError::SessionHostUnavailable {
            reason,
            detail: detail.to_string(),
        }
    }

    const HOST_UNCHANGED: &str = "unchanged: saved state was left unchanged";
    const HOST_NEXT: &str =
        "next: install tmux, check that \"tmux -V\" works, then run oxherd again";

    #[test]
    fn host_not_found() {
        let m = host(HostUnavailableReason::NotFound, "").user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: tmux (the session host) was not found on PATH",
                HOST_UNCHANGED,
                HOST_NEXT
            ]
        );
        assert_eq!(m.detail, None);
        assert_eq!(m.render().lines().count(), 3);
    }

    #[test]
    fn host_spawn_failed_shows_os_error() {
        let m = host(
            HostUnavailableReason::SpawnFailed,
            "No such file or directory (os error 2)",
        )
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: tmux (the session host) could not be run",
                HOST_UNCHANGED,
                HOST_NEXT
            ]
        );
        assert_eq!(
            m.render(),
            "error: tmux (the session host) could not be run\n\
             unchanged: saved state was left unchanged\n\
             next: install tmux, check that \"tmux -V\" works, then run oxherd again\n\
             detail:\nNo such file or directory (os error 2)\n"
        );
    }

    #[test]
    fn host_non_zero_exit_with_code() {
        let m = host(
            HostUnavailableReason::NonZeroExit(Some(1)),
            "boom\nsecond line\n",
        )
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: tmux (the session host) is not working: \"tmux -V\" exited with status 1",
                HOST_UNCHANGED,
                HOST_NEXT
            ]
        );
        // Detail verbatim, several lines, one trailing newline trimmed.
        assert!(m.render().ends_with("detail:\nboom\nsecond line\n"));
    }

    #[test]
    fn host_non_zero_exit_by_signal() {
        let m = host(HostUnavailableReason::NonZeroExit(None), "").user_message();
        assert_eq!(
            three_lines(&m)[0],
            "error: tmux (the session host) is not working: \"tmux -V\" was ended by a signal"
        );
        assert_eq!(m.detail, None);
    }

    #[test]
    fn host_timed_out_has_no_detail() {
        let m = host(HostUnavailableReason::TimedOut, "").user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: tmux (the session host) is not working: \"tmux -V\" did not finish within 2 seconds",
                HOST_UNCHANGED,
                HOST_NEXT
            ]
        );
        assert_eq!(m.render().lines().count(), 3);
    }

    #[test]
    fn probe_detail_prefers_stderr_then_stdout_then_nothing() {
        assert_eq!(probe_detail("err\n", "out\n"), "err\n");
        assert_eq!(probe_detail("", "out\n"), "out\n");
        assert_eq!(probe_detail("", ""), "");
        // Empty probe output means the detail is omitted from the message.
        let m = host(
            HostUnavailableReason::NonZeroExit(Some(2)),
            &probe_detail("", ""),
        )
        .user_message();
        assert_eq!(m.detail, None);
    }

    #[test]
    fn state_dir_undetermined_names_home_and_oxherd() {
        let m = LaunchError::StateDirUndetermined {
            detail: "HOME is not set".to_string(),
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: cannot determine the oxherd folder ~/.oxherd",
                "unchanged: nothing was created or changed",
                "next: set HOME to your home directory (an absolute path), then run oxherd again"
            ]
        );
        assert!(m.render().ends_with("detail:\nHOME is not set\n"));
        assert!(!m.render().contains("XDG_STATE_HOME"));
    }

    #[test]
    fn state_dir_unusable() {
        let m = LaunchError::StateDirUnusable {
            path: PathBuf::from("/h/.oxherd/state"),
            source: io_err("Permission denied (os error 13)"),
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: cannot use the oxherd folder /h/.oxherd/state",
                "unchanged: nothing else was created or changed",
                "next: check that the directory can be created and written by your user, then run oxherd again"
            ]
        );
        assert!(
            m.render()
                .ends_with("detail:\nPermission denied (os error 13)\n")
        );
        assert!(!m.render().contains("XDG_STATE_HOME"));
    }

    #[test]
    fn state_copy_failed_message() {
        let error = LaunchError::StateCopyFailed {
            from: PathBuf::from("/h/.local/state/oxherd/state.json"),
            to_dir: PathBuf::from("/h/.oxherd/state"),
            source: io_err("No space left on device (os error 28)"),
        };
        let m = error.user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: cannot copy the saved state from /h/.local/state/oxherd/state.json to /h/.oxherd/state",
                "unchanged: /h/.local/state/oxherd/state.json was not changed and no saved state was written to /h/.oxherd/state",
                "next: check that /h/.oxherd/state can be written and has free space, then run oxherd again"
            ]
        );
        assert_eq!(
            m.detail.as_deref(),
            Some("No space left on device (os error 28)")
        );
        assert_eq!(
            std::error::Error::source(&error).unwrap().to_string(),
            "No space left on device (os error 28)"
        );
        assert_eq!(error.to_string(), m.failed);
        assert!(!m.render().contains("XDG_STATE_HOME"));
    }

    #[test]
    fn already_running_has_no_detail() {
        let m = LaunchError::AlreadyRunning {
            lock_path: PathBuf::from("/s/oxherd/oxherd.lock"),
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: another oxherd is already running for this user (lock /s/oxherd/oxherd.lock)",
                "unchanged: nothing was changed",
                "next: switch to the running oxherd, or quit it and run oxherd again"
            ]
        );
        assert_eq!(m.render().lines().count(), 3);
    }

    #[test]
    fn guard_failed() {
        let m = LaunchError::GuardFailed {
            lock_path: PathBuf::from("/s/oxherd/oxherd.lock"),
            source: io_err("Is a directory (os error 21)"),
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: cannot check whether another oxherd is running (lock /s/oxherd/oxherd.lock)",
                "unchanged: nothing was changed",
                "next: check that /s/oxherd/oxherd.lock can be opened by your user, then run oxherd again"
            ]
        );
        assert!(
            m.render()
                .ends_with("detail:\nIs a directory (os error 21)\n")
        );
    }

    #[test]
    fn not_a_terminal_one_detail_line_per_stream() {
        let both = LaunchError::NotATerminal {
            stdin_is_tty: false,
            stdout_is_tty: false,
        }
        .user_message();
        assert_eq!(
            both.render(),
            "error: oxherd needs an interactive terminal\n\
             unchanged: saved state was not read or changed\n\
             next: run oxherd directly in a terminal, without redirecting its input or output\n\
             detail:\nstandard input is not a terminal\nstandard output is not a terminal\n"
        );
        let only_out = LaunchError::NotATerminal {
            stdin_is_tty: true,
            stdout_is_tty: false,
        }
        .user_message();
        assert_eq!(
            only_out.detail.as_deref(),
            Some("standard output is not a terminal")
        );
        let only_in = LaunchError::NotATerminal {
            stdin_is_tty: false,
            stdout_is_tty: true,
        }
        .user_message();
        assert_eq!(
            only_in.detail.as_deref(),
            Some("standard input is not a terminal")
        );
    }

    #[test]
    fn state_from_newer_version() {
        let m = LaunchError::StateFromNewerVersion {
            path: PathBuf::from("/s/oxherd/state.json"),
            found: 7,
            supported: 6,
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: saved state was written by a newer oxherd version (format 7, this build supports 6)",
                "unchanged: saved state left unchanged at /s/oxherd/state.json",
                "next: run the newer oxherd or upgrade"
            ]
        );
        assert_eq!(m.render().lines().count(), 3);
    }

    #[test]
    fn state_unusable() {
        let m = LaunchError::StateUnusable {
            path: PathBuf::from("/s/oxherd/state.json"),
            source: io_err("No space left on device (os error 28)"),
        }
        .user_message();
        assert_eq!(
            three_lines(&m),
            [
                "error: cannot prepare saved state at /s/oxherd/state.json",
                "unchanged: the existing state file, if any, was left in place",
                "next: check free disk space and permissions on /s/oxherd, then run oxherd again"
            ]
        );
        assert!(
            m.render()
                .ends_with("detail:\nNo space left on device (os error 28)\n")
        );
    }

    #[test]
    fn terminal_failure_block() {
        let m = terminal_failure(io_err("Input/output error (os error 5)"));
        assert_eq!(
            m.render(),
            "error: the terminal stopped responding\n\
             unchanged: saved state was left unchanged\n\
             next: run oxherd again\n\
             detail:\nInput/output error (os error 5)\n"
        );
    }

    #[test]
    fn render_trims_only_one_trailing_newline() {
        let m = UserMessage {
            failed: "f".to_string(),
            unchanged: "u".to_string(),
            next: "n".to_string(),
            detail: Some("a\n\n".to_string()),
        };
        assert_eq!(
            m.render(),
            "error: f\nunchanged: u\nnext: n\ndetail:\na\n\n"
        );
    }

    #[test]
    fn display_is_the_error_line() {
        let e = LaunchError::AlreadyRunning {
            lock_path: PathBuf::from("/l"),
        };
        assert_eq!(
            e.to_string(),
            "another oxherd is already running for this user (lock /l)"
        );
    }
}
