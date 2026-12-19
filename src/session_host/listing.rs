//! Reading the answer of `list-panes -a` (research S-09).

use std::collections::BTreeMap;
use std::time::Duration;

use super::{ClientView, FailureCause, Handle, HostFailure, Liveness, PaneInfo};
use crate::error::probe_detail;
use crate::process::{ProcessOutput, RunError};

/// What the host is asked about: one tmux server command per question.
pub(super) const LIST_WHAT: &str = "list the running agents";

/// The format of `list-panes -a`: session name, pane pid, pane dead flag, window activity time, tab
/// separated.
pub(super) const LIST_FORMAT: &str =
    "#{session_name}\t#{pane_pid}\t#{pane_dead}\t#{window_activity}";

/// The format of `list-clients`: client pid, session name and width in columns, space separated.
pub(super) const CLIENT_FORMAT: &str = "#{client_pid} #{client_session} #{client_width}";

/// The two answers of tmux 3.3a when no server is running.
const NO_SERVER_PREFIXES: [&str; 2] = ["no server running on ", "error connecting to "];

/// What tmux says when the server runs and has no session: `list-panes -a` has no target to use.
const NO_SESSION_PREFIX: &str = "no current target";

/// Turns the outcome of the listing command into a [`Liveness`]. Never fails: every problem is
/// [`Liveness::Unknown`], which changes no session status.
pub(super) fn interpret(result: Result<ProcessOutput, RunError>, timeout: Duration) -> Liveness {
    let unknown = |detail: String, cause: FailureCause| {
        Liveness::Unknown(
            HostFailure {
                what: LIST_WHAT.to_string(),
                detail,
            },
            cause,
        )
    };
    let output = match result {
        Ok(output) => output,
        Err(RunError::Spawn(error)) => {
            return unknown(error.to_string(), FailureCause::SpawnFailed);
        }
        Err(RunError::TimedOut) => {
            return unknown(
                format!("timed out after {}s", timeout.as_secs()),
                FailureCause::TimedOut,
            );
        }
    };
    if !output.status.success() {
        if NO_SERVER_PREFIXES
            .iter()
            .any(|prefix| output.stderr.starts_with(prefix))
        {
            return Liveness::NoServer;
        }
        if output.stderr.starts_with(NO_SESSION_PREFIX) {
            return Liveness::Listing(BTreeMap::new());
        }
        let detail = probe_detail(&output.stderr, &output.stdout);
        return unknown(
            if detail.is_empty() {
                output.status.to_string()
            } else {
                detail
            },
            FailureCause::Exited(output.status.code()),
        );
    }
    match parse_panes(&output.stdout) {
        Some(panes) => Liveness::Listing(panes),
        None => unknown(
            probe_detail(&output.stderr, &output.stdout),
            FailureCause::Unreadable,
        ),
    }
}

/// `<name>\t<pid>\t<0|1>\t<activity>` per line, or `None` when any line does not have that shape.
/// The line is read from the right, so a name may hold a tab. The activity is advisory: a value
/// that is not a number only leaves it out. A dead pane may have no pid: tmux 3.8 prints an empty
/// `#{pane_pid}` once the process has ended. Its pid is then 0, which is never signaled.
fn parse_panes(stdout: &str) -> Option<BTreeMap<String, PaneInfo>> {
    let mut panes = BTreeMap::new();
    for line in stdout.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.rsplitn(4, '\t');
        let (activity, dead, pid, name) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        if name.is_empty() {
            return None;
        }
        let dead = match dead {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let pid = match pid {
            "" if dead => 0,
            pid => pid.parse::<u32>().ok()?,
        };
        let activity = activity.parse::<u64>().ok();
        panes.insert(
            name.to_string(),
            PaneInfo {
                pid,
                dead,
                activity,
            },
        );
    }
    Some(panes)
}

/// The client whose pid is `pid` in the answer of `list-clients`, one `<pid> <session> <width>`
/// per line. The session is what is between the first and the last space, so a name may hold
/// spaces. `None` when no line names `pid`, and when the line of `pid` does not have that shape.
pub(super) fn parse_clients(stdout: &str, pid: u32) -> Option<ClientView> {
    stdout.lines().find_map(|line| {
        let (listed, rest) = line.split_once(' ')?;
        if listed.parse::<u32>().ok()? != pid {
            return None;
        }
        let (session, width) = rest.rsplit_once(' ')?;
        if session.is_empty() {
            return None;
        }
        Some(ClientView {
            session: Handle::listed(session),
            width: width.parse().ok()?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{exit_status, signal_status};
    use crate::session_host::{AgentState, Handle};
    use crate::sessions::SessionId;
    use std::io;

    const TIMEOUT: Duration = Duration::from_secs(2);

    fn answer(code: i32, stdout: &str, stderr: &str) -> Liveness {
        interpret(
            Ok(ProcessOutput {
                status: exit_status(code),
                stdout: stdout.to_string(),
                stderr: stderr.to_string(),
            }),
            TIMEOUT,
        )
    }

    fn failure(liveness: Liveness) -> HostFailure {
        match liveness {
            Liveness::Unknown(failure, _) => failure,
            other => panic!("expected Unknown, got {other:?}"),
        }
    }

    fn state(liveness: &Liveness, id: u64) -> AgentState {
        liveness.state_of(&Handle::of(SessionId(id)))
    }

    #[test]
    fn a_listing_maps_handles_to_pid_and_dead_flag() {
        let liveness = answer(
            0,
            "oxherd-1\t4242\t0\t\noxherd-2\t4243\t1\t\nuser-thing\t9\t0\t\n",
            "",
        );
        let Liveness::Listing(panes) = &liveness else {
            panic!("expected Listing, got {liveness:?}");
        };
        assert_eq!(
            panes["oxherd-1"],
            PaneInfo {
                pid: 4242,
                dead: false,
                activity: None
            }
        );
        assert_eq!(
            panes["oxherd-2"],
            PaneInfo {
                pid: 4243,
                dead: true,
                activity: None
            }
        );
        assert_eq!(panes.len(), 3);
    }

    #[test]
    fn a_dead_pane_without_a_pid_is_ended() {
        // tmux 3.8 with remain-on-exit: the dead pane keeps no pid.
        let liveness = answer(0, "oxherd-1\t\t1\t1797337618\noxherd-2\t4243\t0\t\n", "");
        let Liveness::Listing(panes) = &liveness else {
            panic!("expected Listing, got {liveness:?}");
        };
        assert_eq!(
            panes["oxherd-1"],
            PaneInfo {
                pid: 0,
                dead: true,
                activity: Some(1_797_337_618)
            }
        );
        assert_eq!(state(&liveness, 1), AgentState::Ended);
        assert_eq!(state(&liveness, 2), AgentState::Alive(4243));
    }

    #[test]
    fn a_live_pane_without_a_pid_is_unknown() {
        let liveness = answer(0, "oxherd-1\t\t0\t\n", "");
        assert_eq!(failure(liveness).what, "list the running agents");
    }

    #[test]
    fn activity_is_parsed() {
        let liveness = answer(0, "oxherd-1\t4242\t0\t1700000000\n", "");
        let Liveness::Listing(panes) = &liveness else {
            panic!("expected Listing, got {liveness:?}");
        };
        assert_eq!(panes["oxherd-1"].activity, Some(1_700_000_000));
    }

    #[test]
    fn bad_activity_is_none() {
        for activity in ["", "abc", "-5", "1.5", "99999999999999999999999"] {
            let stdout = format!("oxherd-1\t4242\t0\t{activity}\n");
            let liveness = answer(0, &stdout, "");
            let Liveness::Listing(panes) = &liveness else {
                panic!("expected Listing for {activity:?}, got {liveness:?}");
            };
            assert_eq!(panes["oxherd-1"].activity, None, "{activity:?}");
            assert_eq!(state(&liveness, 1), AgentState::Alive(4242), "{activity:?}");
        }
    }

    #[test]
    fn name_with_tab_is_read_whole() {
        let liveness = answer(0, "a\tb\tc\t4242\t0\t1700000000\n", "");
        let Liveness::Listing(panes) = &liveness else {
            panic!("expected Listing, got {liveness:?}");
        };
        assert_eq!(
            panes["a\tb\tc"],
            PaneInfo {
                pid: 4242,
                dead: false,
                activity: Some(1_700_000_000)
            }
        );
    }

    #[test]
    fn no_current_target_is_an_empty_listing() {
        let liveness = answer(1, "", "no current target\n");
        assert_eq!(liveness, Liveness::Listing(BTreeMap::new()));
        assert_eq!(state(&liveness, 1), AgentState::Ended);
        // The no-server texts still win, and an exit of zero is never read as this answer.
        assert_eq!(
            answer(1, "", "no server running on /x\n"),
            Liveness::NoServer
        );
        assert!(matches!(
            answer(1, "", "other no current target\n"),
            Liveness::Unknown(..)
        ));
    }

    #[test]
    fn a_live_pane_is_alive_with_its_pid() {
        let liveness = answer(0, "oxherd-1\t4242\t0\t\n", "");
        assert_eq!(state(&liveness, 1), AgentState::Alive(4242));
    }

    #[test]
    fn a_dead_pane_has_ended() {
        let liveness = answer(0, "oxherd-1\t4242\t1\t\n", "");
        assert_eq!(state(&liveness, 1), AgentState::Ended);
    }

    #[test]
    fn an_absent_handle_has_ended() {
        let liveness = answer(0, "oxherd-2\t4243\t0\t\n", "");
        assert_eq!(state(&liveness, 1), AgentState::Ended);
        assert_eq!(state(&answer(0, "", ""), 1), AgentState::Ended);
    }

    #[test]
    fn a_handle_never_matches_by_prefix() {
        let liveness = answer(0, "oxherd-10\t4242\t0\t\n", "");
        assert_eq!(state(&liveness, 1), AgentState::Ended);
        assert_eq!(state(&liveness, 10), AgentState::Alive(4242));
        let liveness = answer(0, "oxherd-1\t4242\t0\t\n", "");
        assert_eq!(state(&liveness, 10), AgentState::Ended);
    }

    #[test]
    fn an_unparsable_line_is_unknown_with_the_output_verbatim() {
        for stdout in [
            "oxherd-1\tabc\t0\t1\n",
            "oxherd-1\t4242\n",
            "oxherd-1\t4242\t0\n",
            "oxherd-1\t4242\t2\t1\n",
            "\t4242\t0\t1\n",
            "garbage\n",
            "oxherd-1\t-5\t0\t1\n",
        ] {
            let liveness = answer(0, stdout, "");
            assert_eq!(failure(liveness.clone()).detail, stdout, "{stdout:?}");
            assert_eq!(state(&liveness, 1), AgentState::Unknown, "{stdout:?}");
        }
    }

    #[test]
    fn one_bad_line_spoils_the_whole_listing() {
        let liveness = answer(0, "oxherd-1\t4242\t0\t\nnot a line\n", "");
        assert!(matches!(liveness, Liveness::Unknown(..)));
    }

    #[test]
    fn both_no_server_texts_mean_no_server() {
        for stderr in [
            "no server running on /tmp/tmux-1000/oxherd\n",
            "error connecting to /tmp/tmux-1000/oxherd (No such file or directory)\n",
        ] {
            let liveness = answer(1, "", stderr);
            assert_eq!(liveness, Liveness::NoServer, "{stderr:?}");
            assert_eq!(state(&liveness, 1), AgentState::Ended);
        }
    }

    #[test]
    fn a_no_server_text_with_exit_zero_is_not_no_server() {
        assert!(matches!(
            answer(0, "", "no server running on /x\n"),
            Liveness::Listing(_)
        ));
    }

    #[test]
    fn any_other_failure_is_unknown_with_stderr_verbatim() {
        let failure = failure(answer(
            1,
            "ignored\n",
            "protocol version mismatch\nsecond\n",
        ));
        assert_eq!(failure.what, "list the running agents");
        assert_eq!(failure.detail, "protocol version mismatch\nsecond\n");
    }

    #[test]
    fn a_failure_without_stderr_falls_back_to_stdout_then_the_exit_status() {
        assert_eq!(
            failure(answer(1, "only stdout\n", "")).detail,
            "only stdout\n"
        );
        assert_eq!(
            failure(answer(3, "", "")).detail,
            exit_status(3).to_string()
        );
        let signaled = interpret(
            Ok(ProcessOutput {
                status: signal_status(9),
                stdout: String::new(),
                stderr: String::new(),
            }),
            TIMEOUT,
        );
        assert_eq!(failure(signaled).detail, signal_status(9).to_string());
    }

    #[test]
    fn a_spawn_error_carries_the_os_text() {
        let liveness = interpret(
            Err(RunError::Spawn(io::Error::from_raw_os_error(2))),
            TIMEOUT,
        );
        assert_eq!(
            failure(liveness).detail,
            io::Error::from_raw_os_error(2).to_string()
        );
    }

    fn cause(liveness: Liveness) -> FailureCause {
        match liveness {
            Liveness::Unknown(_, cause) => cause,
            other => panic!("expected Unknown, got {other:?}"),
        }
    }

    #[test]
    fn failure_cause_spawn_error_is_spawn_failed() {
        let liveness = interpret(
            Err(RunError::Spawn(io::Error::from_raw_os_error(2))),
            TIMEOUT,
        );
        assert_eq!(cause(liveness), FailureCause::SpawnFailed);
    }

    #[test]
    fn failure_cause_timeout_is_timed_out() {
        let liveness = interpret(Err(RunError::TimedOut), TIMEOUT);
        assert_eq!(cause(liveness), FailureCause::TimedOut);
    }

    #[test]
    fn failure_cause_non_zero_exit_carries_the_code() {
        let liveness = answer(3, "", "protocol version mismatch\n");
        assert_eq!(cause(liveness), FailureCause::Exited(Some(3)));
    }

    #[test]
    fn failure_cause_signal_exit_has_no_code() {
        let signaled = interpret(
            Ok(ProcessOutput {
                status: signal_status(9),
                stdout: String::new(),
                stderr: String::new(),
            }),
            TIMEOUT,
        );
        assert_eq!(cause(signaled), FailureCause::Exited(None));
    }

    #[test]
    fn failure_cause_unparsable_output_is_unreadable() {
        let liveness = answer(0, "garbage\n", "");
        assert_eq!(cause(liveness), FailureCause::Unreadable);
    }

    #[test]
    fn a_timeout_says_how_long_it_waited() {
        let liveness = interpret(Err(RunError::TimedOut), TIMEOUT);
        let failure = failure(liveness.clone());
        assert_eq!(failure.what, "list the running agents");
        assert_eq!(failure.detail, "timed out after 2s");
        assert_eq!(state(&liveness, 1), AgentState::Unknown);
    }

    #[test]
    fn the_client_of_the_pid_gives_its_session_and_width() {
        let stdout = "4021 oxherd-3 120\n4022 oxherd-main 80\n";
        assert_eq!(
            parse_clients(stdout, 4022),
            Some(ClientView {
                session: Handle::main(),
                width: 80
            })
        );
        assert_eq!(
            parse_clients(stdout, 4021).map(|view| view.width),
            Some(120)
        );
    }

    #[test]
    fn a_session_name_with_spaces_is_kept_whole() {
        assert_eq!(
            parse_clients("7 my old run 99 100\n", 7),
            Some(ClientView {
                session: Handle::listed("my old run 99"),
                width: 100
            })
        );
    }

    #[test]
    fn no_line_for_the_pid_is_none() {
        assert_eq!(parse_clients("", 7), None);
        assert_eq!(parse_clients("8 oxherd-1 80\n", 7), None);
    }

    #[test]
    fn a_line_that_does_not_parse_is_none() {
        assert_eq!(parse_clients("7 oxherd-1 wide\n", 7), None);
        assert_eq!(parse_clients("7 oxherd-1\n", 7), None);
        assert_eq!(parse_clients("7  80\n", 7), None);
        assert_eq!(parse_clients("7\n", 7), None);
    }
}
