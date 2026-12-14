//! Reading the visible screen of every live session in one host call (research L-01,
//! contracts/session-host.md "Production argv" and "Answer parsing").

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::time::Duration;

use super::{Handle, HostFailure, TmuxGateway, config};
use crate::process::{ProcessOutput, RunError};
use crate::status::sanitize::sanitize;
use crate::status::screen::ScreenText;

/// What failed when the screens could not be read.
pub(super) const SCREENS_WHAT: &str = "read the agents' screens";

/// The detail of an answer that does not frame correctly.
const UNEXPECTED_FORMAT: &str = "the session host answered in an unexpected format";

/// What one capture call returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screens {
    /// The visible screen of every requested handle.
    Captured(BTreeMap<Handle, ScreenText>),
    /// The call timed out, exited non-zero, could not start, or answered in a shape that is not
    /// the expected frames. Never carries agent text.
    Failed(HostFailure),
}

/// The arguments after `-L <socket>` for `handles`, in order: per handle `display-message` of the
/// session name and pane height, then `capture-pane` of the visible screen, every command
/// separated by `;`. No `-e -S -E -J -N`: plain text of the visible screen only.
pub(super) fn argv(handles: &[Handle]) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    for handle in handles {
        if !args.is_empty() {
            args.push(OsString::from(config::SEPARATOR));
        }
        let target = format!("={}:", handle.as_str());
        args.extend(
            ["display-message", "-p", "-t"]
                .map(OsString::from)
                .into_iter()
                .chain([
                    OsString::from(&target),
                    OsString::from("#{session_name} #{pane_height}"),
                    OsString::from(config::SEPARATOR),
                    OsString::from("capture-pane"),
                    OsString::from("-p"),
                    OsString::from("-t"),
                    OsString::from(target),
                ]),
        );
    }
    args
}

/// Turns the outcome of the capture command for `handles` into [`Screens`]. Never fails: every
/// problem is [`Screens::Failed`].
pub(super) fn interpret(
    handles: &[Handle],
    result: Result<ProcessOutput, RunError>,
    timeout: Duration,
) -> Screens {
    let failed = |detail: String| {
        Screens::Failed(HostFailure {
            what: SCREENS_WHAT.to_string(),
            detail,
        })
    };
    let output = match result {
        Ok(output) => output,
        Err(RunError::Spawn(error)) => return failed(error.to_string()),
        Err(RunError::TimedOut) => {
            return failed(format!("timed out after {}s", timeout.as_secs()));
        }
    };
    if !output.status.success() {
        // Never stdout: tmux prints the frames it captured before the command that failed.
        let detail = sanitized_lines(&output.stderr);
        return failed(if detail.is_empty() {
            output.status.to_string()
        } else {
            detail
        });
    }
    match parse_frames(handles, &output.stdout) {
        Some(screens) => Screens::Captured(screens),
        None => failed(UNEXPECTED_FORMAT.to_string()),
    }
}

/// `text` with every line sanitized and the trailing white space dropped.
fn sanitized_lines(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(sanitize).collect();
    lines.join("\n").trim_end().to_string()
}

/// One frame per handle, in order: the header `<name> <height>`, then exactly `height` rows. The
/// whole of `stdout` must be consumed; `None` when it is not shaped so.
fn parse_frames(handles: &[Handle], stdout: &str) -> Option<BTreeMap<Handle, ScreenText>> {
    // Every row ends with a newline, so the last piece is empty and is not a row.
    let lines: Vec<&str> = stdout.split('\n').collect();
    let rows_available = lines.len() - 1;
    let mut next = 0;
    let mut screens = BTreeMap::new();
    for handle in handles {
        let (name, height) = lines.get(next)?.split_once(' ')?;
        if name != handle.as_str() || !height.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let height: usize = height.parse().ok()?;
        let first = next.checked_add(1)?;
        let end = first.checked_add(height)?;
        if end > rows_available {
            return None;
        }
        screens.insert(handle.clone(), ScreenText::from_rows(&lines[first..end]));
        next = end;
    }
    // Nothing may follow the last frame but the empty piece after its newline.
    (next == rows_available).then_some(screens)
}

impl TmuxGateway {
    /// The visible screen of each of `handles` in one `tmux` call; an empty request runs nothing.
    pub(super) fn capture_screens(&self, handles: &[Handle]) -> Screens {
        if handles.is_empty() {
            return Screens::Captured(BTreeMap::new());
        }
        let result = self.run(&self.argv(&argv(handles)));
        interpret(handles, result, self.timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{ScriptedForeground, ScriptedRunner, exit_status, signal_status};
    use crate::sessions::SessionId;
    use std::io;
    use std::path::PathBuf;
    use std::rc::Rc;

    const SOCKET: &str = "oxherd-t-1";
    const TIMEOUT: Duration = Duration::from_secs(2);

    fn handle(id: u64) -> Handle {
        Handle::of(SessionId(id))
    }

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn gateway(runner: &Rc<ScriptedRunner>) -> TmuxGateway {
        TmuxGateway::new(
            Box::new(Rc::clone(runner)),
            Box::new(ScriptedForeground::exits(0)),
            PathBuf::from("/usr/bin/tmux"),
            SOCKET.to_string(),
            vec![(OsString::from("PATH"), OsString::from("/bin"))],
            TIMEOUT,
        )
    }

    fn answer(handles: &[Handle], code: i32, stdout: &str, stderr: &str) -> Screens {
        interpret(
            handles,
            Ok(ProcessOutput {
                status: exit_status(code),
                stdout: stdout.to_string(),
                stderr: stderr.to_string(),
            }),
            TIMEOUT,
        )
    }

    fn failure(screens: Screens) -> HostFailure {
        match screens {
            Screens::Failed(failure) => failure,
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    fn captured(screens: Screens) -> BTreeMap<Handle, ScreenText> {
        match screens {
            Screens::Captured(screens) => screens,
            other => panic!("expected Captured, got {other:?}"),
        }
    }

    fn rows_of(screens: &BTreeMap<Handle, ScreenText>, id: u64) -> Vec<&str> {
        screens[&handle(id)]
            .rows
            .iter()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn screens_argv_is_exact() {
        let runner = Rc::new(ScriptedRunner::exits(
            0,
            "oxherd-1 2\nhello\n\noxherd-3 1\nbye\n",
            "",
        ));
        let screens = gateway(&runner).capture_screens(&[handle(1), handle(3)]);
        assert!(matches!(screens, Screens::Captured(_)));

        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, PathBuf::from("/usr/bin/tmux"));
        assert_eq!(
            calls[0].1,
            os(&[
                "-L",
                SOCKET,
                "display-message",
                "-p",
                "-t",
                "=oxherd-1:",
                "#{session_name} #{pane_height}",
                ";",
                "capture-pane",
                "-p",
                "-t",
                "=oxherd-1:",
                ";",
                "display-message",
                "-p",
                "-t",
                "=oxherd-3:",
                "#{session_name} #{pane_height}",
                ";",
                "capture-pane",
                "-p",
                "-t",
                "=oxherd-3:",
            ])
        );
        // The environment is the injected one, as for `liveness`.
        assert_eq!(
            runner.envs(),
            [crate::process::ChildEnv::Exactly(vec![(
                OsString::from("PATH"),
                OsString::from("/bin")
            )])]
        );
        let flags: Vec<_> = calls[0]
            .1
            .iter()
            .filter(|arg| ["-e", "-S", "-E", "-J", "-N"].contains(&arg.to_str().unwrap()))
            .collect();
        assert!(flags.is_empty(), "{flags:?}");
    }

    #[test]
    fn empty_request_runs_nothing() {
        let runner = Rc::new(ScriptedRunner::exits(1, "", "must not run"));
        let screens = gateway(&runner).capture_screens(&[]);
        assert_eq!(screens, Screens::Captured(BTreeMap::new()));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn one_handle_has_no_separator_before_its_first_command() {
        assert_eq!(argv(&[handle(2)]).first().unwrap(), "display-message");
        assert_eq!(argv(&[handle(2)]).len(), 10);
        assert!(argv(&[]).is_empty());
    }

    #[test]
    fn frames_become_screens_in_request_order() {
        let screens = captured(answer(
            &[handle(1), handle(3)],
            0,
            "oxherd-1 3\nhello\n\n  world\noxherd-3 2\n\n> prompt\n",
            "",
        ));
        assert_eq!(rows_of(&screens, 1), ["hello", "", "  world"]);
        assert_eq!(rows_of(&screens, 3), ["", "> prompt"]);
    }

    #[test]
    fn a_zero_height_frame_is_an_empty_screen() {
        let screens = captured(answer(&[handle(1)], 0, "oxherd-1 0\n", ""));
        assert!(screens[&handle(1)].rows.is_empty());
    }

    #[test]
    fn rows_are_sanitized_and_trimmed() {
        let screens = captured(answer(
            &[handle(1)],
            0,
            "oxherd-1 2\n\u{1b}[31mred\u{1b}[0m   \n\u{1b}]0;title\u{7}ok\n",
            "",
        ));
        assert_eq!(rows_of(&screens, 1), ["red", "ok"]);
    }

    #[test]
    fn malformed_frames_are_failed_with_the_unexpected_format_detail() {
        let two = [handle(1), handle(2)];
        for (label, handles, stdout) in [
            ("wrong name", &two[..1], "oxherd-2 1\nrow\n"),
            ("name order", &two[..], "oxherd-2 1\nrow\noxherd-1 1\nrow\n"),
            ("bad height", &two[..1], "oxherd-1 x\nrow\n"),
            ("negative height", &two[..1], "oxherd-1 -1\n"),
            ("missing height", &two[..1], "oxherd-1\nrow\n"),
            ("empty height", &two[..1], "oxherd-1 \nrow\n"),
            ("short rows", &two[..1], "oxherd-1 3\na\nb\n"),
            ("no trailing newline", &two[..1], "oxherd-1 1\nrow"),
            ("trailing output", &two[..1], "oxherd-1 1\nrow\nextra\n"),
            ("trailing blank line", &two[..1], "oxherd-1 1\nrow\n\n"),
            ("missing second frame", &two[..], "oxherd-1 1\nrow\n"),
            ("empty output", &two[..1], ""),
            (
                "huge height",
                &two[..1],
                "oxherd-1 99999999999999999999999\nrow\n",
            ),
            (
                "height past the output",
                &two[..1],
                "oxherd-1 4000000000\nrow\n",
            ),
        ] {
            let failed = failure(answer(handles, 0, stdout, ""));
            assert_eq!(failed.what, "read the agents' screens", "{label}");
            assert_eq!(
                failed.detail, "the session host answered in an unexpected format",
                "{label}"
            );
        }
    }

    #[test]
    fn forged_frame_text_inside_a_row_stays_a_row() {
        let screens = captured(answer(
            &[handle(1), handle(2)],
            0,
            "oxherd-1 3\noxherd-2 1\nfake row\noxherd-9 4\noxherd-2 1\nreal\n",
            "",
        ));
        assert_eq!(
            rows_of(&screens, 1),
            ["oxherd-2 1", "fake row", "oxherd-9 4"]
        );
        assert_eq!(rows_of(&screens, 2), ["real"]);
    }

    #[test]
    fn a_non_zero_exit_reports_stderr_never_stdout() {
        let failed = failure(answer(
            &[handle(1), handle(9)],
            1,
            "oxherd-1 1\nSECRET-AGENT-TEXT\n",
            "can't find session: oxherd-9\n",
        ));
        assert_eq!(failed.what, "read the agents' screens");
        assert_eq!(failed.detail, "can't find session: oxherd-9");
        assert!(!failed.detail.contains("SECRET"));
    }

    #[test]
    fn a_non_zero_exit_without_stderr_reports_the_exit_status_not_stdout() {
        let failed = failure(answer(
            &[handle(1)],
            1,
            "oxherd-1 1\nSECRET-AGENT-TEXT\n",
            "",
        ));
        assert_eq!(failed.detail, exit_status(1).to_string());
        assert!(!failed.detail.contains("SECRET"));
        let killed = failure(interpret(
            &[handle(1)],
            Ok(ProcessOutput {
                status: signal_status(9),
                stdout: "SECRET".to_string(),
                stderr: String::new(),
            }),
            TIMEOUT,
        ));
        assert_eq!(killed.detail, signal_status(9).to_string());
    }

    #[test]
    fn the_stderr_detail_is_sanitized_line_by_line() {
        let failed = failure(answer(
            &[handle(1)],
            1,
            "",
            "first \u{1b}[31mline\u{1b}[0m\nsecond\u{7}line\n\n",
        ));
        assert_eq!(failed.detail, "first line\nsecondline");
    }

    #[test]
    fn a_spawn_error_carries_the_os_text() {
        let failed = failure(interpret(
            &[handle(1)],
            Err(RunError::Spawn(io::Error::new(
                io::ErrorKind::NotFound,
                "No such file or directory (os error 2)",
            ))),
            TIMEOUT,
        ));
        assert_eq!(failed.what, "read the agents' screens");
        assert_eq!(failed.detail, "No such file or directory (os error 2)");
    }

    #[test]
    fn a_timeout_says_how_long_it_waited() {
        let failed = failure(interpret(&[handle(1)], Err(RunError::TimedOut), TIMEOUT));
        assert_eq!(failed.detail, "timed out after 2s");
    }

    #[test]
    fn rows_and_columns_are_capped() {
        let mut stdout = String::from("oxherd-1 600\n");
        for i in 0..600 {
            stdout.push_str(&format!("row {i}\n"));
        }
        stdout.push_str("oxherd-2 1\n");
        stdout.push_str(&"日".repeat(1500));
        stdout.push('\n');
        let screens = captured(answer(&[handle(1), handle(2)], 0, &stdout, ""));
        let first = &screens[&handle(1)];
        assert_eq!(first.rows.len(), 500);
        assert_eq!(first.rows[499], "row 499");
        // The rows past the cap were consumed: the second frame still parsed.
        assert_eq!(screens[&handle(2)].rows[0].chars().count(), 1000);
    }
}
