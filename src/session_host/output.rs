//! Reading what the host still holds of an ended session, and detaching the clients of one
//! (contracts/session-host.md §2 and §3, research E-02 to E-08).

use std::ffi::OsString;
use std::time::Duration;

use super::{Handle, HostFailure, TmuxGateway, no_server};
use crate::process::{ProcessOutput, RunError};
use crate::status::sanitize::sanitize;
use crate::status::screen::MAX_COLUMNS;

/// The most rows of final output the manager keeps: the last ones.
pub const FINAL_OUTPUT_ROWS: usize = 500;

/// What failed when the clients of an ended session could not be detached.
const DETACH_WHAT: &str = "detach from the ended session";

/// The start of the row tmux writes on the last row of a dead pane (FR-020).
const DEAD_PANE_LINE: &str = "Pane is dead";

/// What the host still holds for one ended session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalOutput {
    /// The rows, oldest first. Empty when the agent drew nothing.
    Held(Vec<String>),
    /// The host does not hold it, cannot be reached, or the read failed or timed out. Carries no
    /// text.
    Gone,
}

/// The arguments after `-L <socket>` for the read of `handle`: its header, then its pane with
/// the history. No `-e -J -N`: plain text, no escapes.
pub(super) fn argv(handle: &Handle) -> Vec<OsString> {
    let target = format!("={}:", handle.as_str());
    [
        "display-message",
        "-p",
        "-t",
        &target,
        "#{session_name} #{pane_dead} #{history_size} #{pane_height}",
        ";",
        "capture-pane",
        "-p",
        "-S",
        "-",
        "-t",
        &target,
    ]
    .map(OsString::from)
    .into()
}

/// Turns the outcome of the read for `handle` into [`FinalOutput`]. Never fails: every problem is
/// [`FinalOutput::Gone`], and stdout is not read unless the command succeeded.
pub(super) fn interpret(handle: &Handle, result: Result<ProcessOutput, RunError>) -> FinalOutput {
    match result {
        Ok(output) if output.status.success() => {
            parse(handle, &output.stdout).unwrap_or(FinalOutput::Gone)
        }
        _ => FinalOutput::Gone,
    }
}

/// The header `<name> <dead> <history> <height>` and exactly `history + height` rows, with nothing
/// after them. `None` when the frame does not parse.
fn parse(handle: &Handle, stdout: &str) -> Option<FinalOutput> {
    let lines: Vec<&str> = stdout.split('\n').collect();
    // Every row ends with a newline, so the last piece is empty and is not a row.
    let (last, lines) = lines.split_last()?;
    if !last.is_empty() {
        return None;
    }
    let (header, rows) = lines.split_first()?;
    let mut fields = header.split(' ');
    let name = fields.next()?;
    let dead = fields.next()?;
    let history = count(fields.next()?)?;
    let height = count(fields.next()?)?;
    if fields.next().is_some() || name != handle.as_str() {
        return None;
    }
    if rows.len() != history.checked_add(height)? {
        return None;
    }
    match dead {
        "1" => Some(FinalOutput::Held(held_rows(rows))),
        "0" => Some(FinalOutput::Gone),
        _ => None,
    }
}

/// `field` as a number, only when it is made of ASCII digits.
fn count(field: &str) -> Option<usize> {
    if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

/// The rows of a dead pane as the view shows them: without the dead-pane line, each one cleaned,
/// without trailing empty rows, and at most the last [`FINAL_OUTPUT_ROWS`].
fn held_rows(rows: &[&str]) -> Vec<String> {
    let rows = match rows.split_last() {
        Some((last, rest)) if last.starts_with(DEAD_PANE_LINE) => rest,
        _ => rows,
    };
    let mut rows: Vec<String> = rows.iter().map(|row| clean_row(row)).collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    let skip = rows.len().saturating_sub(FINAL_OUTPUT_ROWS);
    rows.drain(..skip);
    rows
}

/// `raw` without control sequences, cut to [`MAX_COLUMNS`] characters, without trailing spaces.
/// Unlike `ScreenText`, a row of box-drawing characters is kept: it is output.
fn clean_row(raw: &str) -> String {
    let clean = sanitize(raw);
    let cut = clean
        .char_indices()
        .nth(MAX_COLUMNS)
        .map_or(clean.len(), |(end, _)| end);
    clean[..cut].trim_end_matches(' ').to_string()
}

/// The arguments after `-L <socket>` that detach every client of `handle`.
pub(super) fn detach_argv(handle: &Handle) -> Vec<OsString> {
    ["detach-client", "-s", &format!("={}", handle.as_str())]
        .map(OsString::from)
        .into()
}

/// The answer of the detach command: `Ok` when it worked or when there is nothing to detach from.
pub(super) fn detach_answer(
    result: Result<ProcessOutput, RunError>,
    timeout: Duration,
) -> Result<(), HostFailure> {
    let detail = match result {
        Ok(output) if output.status.success() => return Ok(()),
        Ok(output) if gone_from_host(&output.stderr) => return Ok(()),
        Ok(output) => {
            let detail = output.stderr.trim().to_string();
            if detail.is_empty() {
                output.status.to_string()
            } else {
                sanitize(&detail)
            }
        }
        Err(RunError::Spawn(error)) => error.to_string(),
        Err(RunError::TimedOut) => format!("timed out after {}s", timeout.as_secs()),
    };
    Err(HostFailure {
        what: DETACH_WHAT.to_string(),
        detail,
    })
}

/// tmux says one of these when the server or the session is not there.
fn gone_from_host(stderr: &str) -> bool {
    no_server(stderr)
        || stderr.starts_with("server exited unexpectedly")
        || stderr.contains("can't find session")
}

impl TmuxGateway {
    /// What the host holds of the ended session `handle`, in one `tmux` call.
    pub(super) fn read_final_output(&self, handle: &Handle) -> FinalOutput {
        interpret(handle, self.run(&self.argv(&argv(handle))))
    }

    /// Detaches every client of `handle`.
    pub(super) fn detach_clients(&self, handle: &Handle) -> Result<(), HostFailure> {
        detach_answer(self.run(&self.argv(&detach_argv(handle))), self.timeout)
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

    fn output(code: i32, stdout: &str, stderr: &str) -> Result<ProcessOutput, RunError> {
        Ok(ProcessOutput {
            status: exit_status(code),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        })
    }

    /// The answer of a successful read of `oxherd-<id>`.
    fn read(id: u64, stdout: &str) -> FinalOutput {
        interpret(&handle(id), output(0, stdout, ""))
    }

    fn held(rows: &[&str]) -> FinalOutput {
        FinalOutput::Held(rows.iter().map(ToString::to_string).collect())
    }

    // ---- final_output: argv ----

    #[test]
    fn final_output_argv_is_exact() {
        let runner = Rc::new(ScriptedRunner::exits(0, "oxherd-1 1 0 1\n\n", ""));
        assert_eq!(
            gateway(&runner).read_final_output(&handle(1)),
            FinalOutput::Held(Vec::new())
        );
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
                "#{session_name} #{pane_dead} #{history_size} #{pane_height}",
                ";",
                "capture-pane",
                "-p",
                "-S",
                "-",
                "-t",
                "=oxherd-1:",
            ])
        );
        let flags: Vec<_> = calls[0]
            .1
            .iter()
            .filter(|arg| matches!(arg.to_str(), Some("-e" | "-J" | "-N")))
            .collect();
        assert!(flags.is_empty(), "{flags:?}");
    }

    // ---- final_output: the contract examples ----

    #[test]
    fn a_failed_launch_shows_its_error_without_the_dead_pane_line() {
        let stdout = "oxherd-1 1 1 8\n\
            /bin/sh: 1: exec: /nonexistent/claude: not found\n\
            \n\n\n\n\n\n\n\
            Pane is dead (status 127, Tue Dec 15 10:00:00 2026)\n";
        assert_eq!(
            read(1, stdout),
            held(&["/bin/sh: 1: exec: /nonexistent/claude: not found"])
        );
    }

    #[test]
    fn rows_scrolled_into_history_are_kept_and_the_clipped_dead_line_is_dropped() {
        let stdout = "oxherd-3 1 6 5\n\
            row1\nrow2\nrow3\nrow4\nrow5\nrow6\nrow7\n\
            red text that is lon\ng enough to wrap\n\
            \n\
            Pane is dead (status\n";
        assert_eq!(
            read(3, stdout),
            held(&[
                "row1",
                "row2",
                "row3",
                "row4",
                "row5",
                "row6",
                "row7",
                "red text that is lon",
                "g enough to wrap"
            ])
        );
    }

    #[test]
    fn only_the_dead_pane_line_is_empty_output() {
        let stdout =
            "oxherd-4 1 0 6\n\n\n\n\n\nPane is dead (status 0, Tue Dec 15 10:00:00 2026)\n";
        assert_eq!(read(4, stdout), held(&[]));
    }

    #[test]
    fn whitespace_only_output_is_empty_output() {
        let stdout = "oxherd-4 1 0 4\n   \n\t\n \n\x1b[31m\x1b[0m\n";
        assert_eq!(read(4, stdout), held(&[]));
    }

    #[test]
    fn a_failed_command_is_gone() {
        for (code, stderr) in [
            (1, "can't find session: oxherd-9"),
            (1, "no server running on /tmp/tmux-1000/oxherd"),
            (
                1,
                "error connecting to /tmp/tmux-1000/oxherd (No such file or directory)",
            ),
            (1, "server exited unexpectedly"),
            (2, ""),
        ] {
            assert_eq!(
                interpret(&handle(9), output(code, "", stderr)),
                FinalOutput::Gone,
                "{stderr}"
            );
        }
    }

    #[test]
    fn stdout_of_a_failed_command_is_never_read() {
        // tmux prints the frames captured before the command that failed.
        let stdout = "oxherd-1 1 0 1\nsecret agent text\nPane is dead (status 1)\n";
        assert_eq!(
            interpret(&handle(1), output(1, stdout, "can't find session")),
            FinalOutput::Gone
        );
        assert_eq!(
            interpret(
                &handle(1),
                Ok(ProcessOutput {
                    status: signal_status(9),
                    stdout: stdout.to_string(),
                    stderr: String::new(),
                })
            ),
            FinalOutput::Gone
        );
    }

    #[test]
    fn a_spawn_error_and_a_timeout_are_gone() {
        let spawn = Err(RunError::Spawn(io::Error::from_raw_os_error(2)));
        assert_eq!(interpret(&handle(1), spawn), FinalOutput::Gone);
        assert_eq!(
            interpret(&handle(1), Err(RunError::TimedOut)),
            FinalOutput::Gone
        );
    }

    #[test]
    fn a_header_naming_another_session_is_gone() {
        assert_eq!(
            read(1, "oxherd-2 1 0 1\nrow\nPane is dead (status 1)\n"),
            FinalOutput::Gone
        );
        // Exact match: a handle that only starts the same is another session.
        assert_eq!(
            read(1, "oxherd-10 1 0 1\nrow\nPane is dead (status 1)\n"),
            FinalOutput::Gone
        );
    }

    #[test]
    fn a_live_pane_is_gone() {
        assert_eq!(read(1, "oxherd-1 0 0 2\n$ \n\n"), FinalOutput::Gone);
        assert_eq!(
            read(1, "oxherd-1 0 0 2\nPane is dead (status 1)\n\n"),
            FinalOutput::Gone,
            "words of a live screen are not a dead pane"
        );
    }

    #[test]
    fn a_frame_that_does_not_parse_is_gone() {
        let cases = [
            ("", "empty stdout"),
            ("\n", "no header"),
            ("oxherd-1 1 0 1\nrow\nPane is dead", "no final newline"),
            (
                "oxherd-1 1 0 1\nrow\nPane is dead\n\n",
                "extra trailing row",
            ),
            (
                "oxherd-1 1 0 2\nrow\nPane is dead\nmore\n",
                "more rows than counted",
            ),
            (
                "oxherd-1 1 0 3\nrow\nPane is dead\n",
                "fewer rows than counted",
            ),
            ("oxherd-1 1 x 2\nrow\nPane is dead\n", "non-digit history"),
            ("oxherd-1 1 0 y\nrow\nPane is dead\n", "non-digit height"),
            ("oxherd-1 1 -0 2\nrow\nPane is dead\n", "signed count"),
            ("oxherd-1 1 +0 2\nrow\nPane is dead\n", "signed count"),
            ("oxherd-1 1  2\nrow\nPane is dead\n", "empty count"),
            (
                "oxherd-1 2 0 2\nrow\nPane is dead\n",
                "pane_dead is not 0 or 1",
            ),
            (
                "oxherd-1 true 0 2\nrow\nPane is dead\n",
                "pane_dead is not a digit",
            ),
            ("oxherd-1 1 0\nrow\n", "missing field"),
            ("oxherd-1 1 0 1 9\nrow\n", "extra field"),
            ("oxherd-1\n", "name only"),
            (
                "oxherd-1 1 99999999999999999999999 2\nrow\n",
                "count past usize",
            ),
        ];
        for (stdout, why) in cases {
            assert_eq!(read(1, stdout), FinalOutput::Gone, "{why}");
        }
    }

    // ---- final_output: the rows ----

    #[test]
    fn dead_pane_line_is_dropped_only_from_the_last_row() {
        let stdout = "oxherd-1 1 0 3\n\
            Pane is dead because I said so\n\
            real output\n\
            Pane is dead (status 1, Tue Dec 15 10:00:00 2026)\n";
        assert_eq!(
            read(1, stdout),
            held(&["Pane is dead because I said so", "real output"])
        );
        // Agent text on the last row of a dead pane that is not the line is kept.
        let stdout = "oxherd-1 1 0 2\nfirst\nthe pane is dead, sadly\n";
        assert_eq!(read(1, stdout), held(&["first", "the pane is dead, sadly"]));
    }

    #[test]
    fn dead_pane_line_is_dropped_when_clipped_at_width_20() {
        let stdout = "oxherd-1 1 0 2\nfatal: bad install\nPane is dead (status\n";
        assert_eq!(read(1, stdout), held(&["fatal: bad install"]));
    }

    #[test]
    fn trailing_blank_rows_are_removed_and_the_last_rows_kept() {
        let rows: Vec<String> = (0..FINAL_OUTPUT_ROWS + 30)
            .map(|i| format!("line {i}"))
            .collect();
        let total = rows.len() + 3 + 1;
        let stdout = format!(
            "oxherd-1 1 {} 4\n{}\n   \n\n\nPane is dead (status 0)\n",
            total - 4,
            rows.join("\n")
        );
        let FinalOutput::Held(kept) = read(1, &stdout) else {
            panic!("expected Held");
        };
        assert_eq!(kept.len(), FINAL_OUTPUT_ROWS);
        assert_eq!(kept[0], "line 30");
        assert_eq!(
            kept[FINAL_OUTPUT_ROWS - 1],
            format!("line {}", FINAL_OUTPUT_ROWS + 29)
        );
    }

    #[test]
    fn blank_rows_inside_the_output_stay() {
        let stdout = "oxherd-1 1 0 5\nfirst\n\n  \nlast\n\n";
        assert_eq!(read(1, stdout), held(&["first", "", "", "last"]));
    }

    #[test]
    fn a_row_of_box_drawing_is_output() {
        let stdout = "oxherd-1 1 0 3\n╭────╮\n│    │\n╰────╯\n";
        assert_eq!(read(1, stdout), held(&["╭────╮", "│    │", "╰────╯"]));
    }

    #[test]
    fn rows_are_cut_and_trimmed() {
        let long = "x".repeat(MAX_COLUMNS + 50);
        let stdout = format!("oxherd-1 1 0 2\n{long}\n  padded   \n");
        let FinalOutput::Held(rows) = read(1, &stdout) else {
            panic!("expected Held");
        };
        assert_eq!(rows[0].chars().count(), MAX_COLUMNS);
        assert_eq!(rows[1], "  padded");
    }

    #[test]
    fn escape_sequences_never_survive() {
        let stdout = "oxherd-1 1 0 6\n\
            \x1b[31mred\x1b[0m\n\
            a\x1b]0;title\x07b\n\
            c\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\d\n\
            e\u{9b}31mf\n\
            g\u{9d}0;t\u{9c}h\n\
            \x1bPdcs\x1b\\i\x7fj\x08k\n";
        let FinalOutput::Held(rows) = read(1, stdout) else {
            panic!("expected Held");
        };
        assert_eq!(rows, ["red", "ab", "clinkd", "ef", "gh", "ijk"]);
        for row in &rows {
            assert!(
                !row.chars().any(|c| c.is_control()),
                "control character in {row:?}"
            );
        }
    }

    // ---- detach ----

    #[test]
    fn detach_argv_is_exact() {
        let runner = Rc::new(ScriptedRunner::exits(0, "", ""));
        assert_eq!(gateway(&runner).detach_clients(&handle(7)), Ok(()));
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            os(&["-L", SOCKET, "detach-client", "-s", "=oxherd-7"])
        );
    }

    #[test]
    fn detach_is_ok_when_it_worked_or_there_is_nothing_to_detach_from() {
        for (code, stderr) in [
            (0, ""),
            (1, "no server running on /tmp/tmux-1000/oxherd"),
            (
                1,
                "error connecting to /tmp/tmux-1000/oxherd (No such file or directory)",
            ),
            (1, "server exited unexpectedly"),
            (1, "can't find session: oxherd-7"),
        ] {
            assert_eq!(
                detach_answer(output(code, "", stderr), TIMEOUT),
                Ok(()),
                "{stderr}"
            );
        }
    }

    #[test]
    fn a_failed_detach_names_the_step_and_keeps_the_answer() {
        let failure = detach_answer(output(1, "", "unknown flag\n"), TIMEOUT).unwrap_err();
        assert_eq!(failure.what, "detach from the ended session");
        assert_eq!(failure.detail, "unknown flag");

        let failure = detach_answer(output(3, "", ""), TIMEOUT).unwrap_err();
        assert_eq!(failure.what, "detach from the ended session");
        assert_eq!(failure.detail, exit_status(3).to_string());

        let failure = detach_answer(Err(RunError::TimedOut), TIMEOUT).unwrap_err();
        assert_eq!(failure.what, "detach from the ended session");
        assert_eq!(failure.detail, "timed out after 2s");

        let spawn = Err(RunError::Spawn(io::Error::from_raw_os_error(2)));
        let failure = detach_answer(spawn, TIMEOUT).unwrap_err();
        assert_eq!(failure.detail, io::Error::from_raw_os_error(2).to_string());
    }
}
