//! Ending an agent: the escalation as a pure state machine (research S-11).

use std::time::Duration;

use super::SessionId;
use crate::session_host::{AgentState, Handle};

/// How long each part of a stop takes (data-model.md `SessionTiming`). Tests inject others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTiming {
    /// Between two observation ticks while any session is not Exited or a stop is in progress.
    pub poll: Duration,
    /// From the hang-up to the kill.
    pub grace: Duration,
    /// From the kill to the failure report.
    pub kill_wait: Duration,
    /// The closed interval in which a second qualifying change does not ring again.
    pub coalesce: Duration,
    /// How long after the list returns from an attach the attached session stays quiet.
    pub detach_quiet: Duration,
    /// The longest sleep of the attached loop between two checks of the tmux client.
    pub attach_check: Duration,
    /// The closed interval after a wake check in which at most one bell rings (feature 009).
    pub wake_window: Duration,
    /// Between two availability passes over the project directories (feature 010).
    pub project_check: Duration,
    /// Between two checks of the control inbox (feature 021).
    pub control_check: Duration,
}

impl Default for SessionTiming {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(500),
            grace: Duration::from_secs(5),
            kill_wait: Duration::from_secs(2),
            coalesce: Duration::from_secs(1),
            detach_quiet: Duration::from_secs(1),
            attach_check: Duration::from_millis(50),
            wake_window: Duration::from_secs(2),
            project_check: Duration::from_secs(2),
            control_check: Duration::from_millis(500),
        }
    }
}

/// What has been sent to the agent so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopPhase {
    /// The hang-up.
    Requested,
    /// The kill.
    Forced,
}

/// What the end of the agent leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopThen {
    /// Stop: the session becomes Exited.
    MarkExited,
    /// Delete: the record is removed.
    Delete,
}

/// A stop in progress (data-model.md "Stop escalation").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopping {
    pub id: SessionId,
    /// The process group signaled; greater than 1.
    pub pid: u32,
    pub phase: StopPhase,
    /// On the `PollTimer` clock: start plus grace, or kill time plus kill wait.
    pub deadline: Duration,
    pub then: StopThen,
}

/// What a stop does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopStep {
    /// Nothing yet.
    Wait,
    /// The grace is over and the agent still runs: send the kill (see [`Stopping::forced`]).
    SendKill,
    /// The agent is gone.
    Ended,
    /// The kill did not end the agent in time.
    Failed,
}

impl Stopping {
    /// A stop whose hang-up was just sent at `now`.
    pub fn requested(
        id: SessionId,
        pid: u32,
        now: Duration,
        timing: &SessionTiming,
        then: StopThen,
    ) -> Self {
        Self {
            id,
            pid,
            phase: StopPhase::Requested,
            deadline: now + timing.grace,
            then,
        }
    }

    /// The same stop after the kill was sent at `now`.
    pub fn forced(&self, now: Duration, timing: &SessionTiming) -> Self {
        Self {
            phase: StopPhase::Forced,
            deadline: now + timing.kill_wait,
            ..*self
        }
    }
}

/// A stop in progress on a session the manager has no record of (data-model.md §5). It is
/// identified by the name the host listed, not by a session id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnassignedStop {
    pub handle: Handle,
    /// The process group signaled; greater than 1.
    pub pid: u32,
    pub phase: StopPhase,
    /// On the `PollTimer` clock: start plus grace, or kill time plus kill wait.
    pub deadline: Duration,
    pub then: StopThen,
}

impl UnassignedStop {
    /// A stop whose hang-up was just sent at `now`.
    pub fn requested(
        handle: Handle,
        pid: u32,
        now: Duration,
        timing: &SessionTiming,
        then: StopThen,
    ) -> Self {
        Self {
            handle,
            pid,
            phase: StopPhase::Requested,
            deadline: now + timing.grace,
            then,
        }
    }

    /// The same stop after the kill was sent at `now`.
    pub fn forced(&self, now: Duration, timing: &SessionTiming) -> Self {
        Self {
            phase: StopPhase::Forced,
            deadline: now + timing.kill_wait,
            ..self.clone()
        }
    }
}

/// What to do at `now` given what the host says about the agent. An `Unknown` answer counts as
/// still running: only a definitive answer ends a stop.
pub fn decide(now: Duration, state: AgentState, phase: StopPhase, deadline: Duration) -> StopStep {
    if state == AgentState::Ended {
        return StopStep::Ended;
    }
    if now < deadline {
        return StopStep::Wait;
    }
    match phase {
        StopPhase::Requested => StopStep::SendKill,
        StopPhase::Forced => StopStep::Failed,
    }
}

/// [`decide`] for a stop on a recorded session.
pub fn step(now: Duration, state: AgentState, stopping: &Stopping) -> StopStep {
    decide(now, state, stopping.phase, stopping.deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: SessionId = SessionId(3);
    const TIMING: SessionTiming = SessionTiming {
        poll: Duration::from_millis(10),
        grace: Duration::from_millis(50),
        kill_wait: Duration::from_millis(20),
        coalesce: Duration::from_secs(1),
        detach_quiet: Duration::from_secs(1),
        attach_check: Duration::from_millis(50),
        wake_window: Duration::from_secs(2),
        project_check: Duration::from_secs(2),
        control_check: Duration::from_millis(500),
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn requested() -> Stopping {
        Stopping::requested(ID, 4242, ms(1000), &TIMING, StopThen::MarkExited)
    }

    fn forced() -> Stopping {
        requested().forced(ms(1050), &TIMING)
    }

    #[test]
    fn the_defaults_are_one_second_five_seconds_and_two_seconds() {
        let timing = SessionTiming::default();
        assert_eq!(timing.poll, Duration::from_millis(500));
        assert_eq!(timing.grace, Duration::from_secs(5));
        assert_eq!(timing.kill_wait, Duration::from_secs(2));
    }

    #[test]
    fn the_control_check_defaults_to_half_a_second() {
        assert_eq!(
            SessionTiming::default().control_check,
            Duration::from_millis(500)
        );
    }

    #[test]
    fn a_requested_stop_has_its_deadline_at_start_plus_grace() {
        let stopping = requested();
        assert_eq!(stopping.phase, StopPhase::Requested);
        assert_eq!(stopping.deadline, ms(1050));
        assert_eq!((stopping.id, stopping.pid), (ID, 4242));
        assert_eq!(stopping.then, StopThen::MarkExited);
    }

    #[test]
    fn a_forced_stop_has_its_deadline_at_kill_time_plus_kill_wait_and_keeps_the_rest() {
        let stopping = Stopping::requested(ID, 4242, ms(1000), &TIMING, StopThen::Delete)
            .forced(ms(1055), &TIMING);
        assert_eq!(stopping.phase, StopPhase::Forced);
        assert_eq!(stopping.deadline, ms(1075));
        assert_eq!((stopping.id, stopping.pid), (ID, 4242));
        assert_eq!(stopping.then, StopThen::Delete);
    }

    #[test]
    fn the_default_timing_gives_the_documented_deadlines() {
        let timing = SessionTiming::default();
        let stopping =
            Stopping::requested(ID, 7, Duration::from_secs(10), &timing, StopThen::Delete);
        assert_eq!(stopping.deadline, Duration::from_secs(15));
        let stopping = stopping.forced(Duration::from_secs(15), &timing);
        assert_eq!(stopping.deadline, Duration::from_secs(17));
    }

    /// Both phases against ended, running past the deadline, and running before it, for each
    /// answer that is not `Ended`.
    #[test]
    fn the_step_table() {
        let running = [AgentState::Alive(4242), AgentState::Unknown];
        for (label, stopping, past, expected_late) in [
            ("requested", requested(), ms(1050), StopStep::SendKill),
            ("forced", forced(), ms(1070), StopStep::Failed),
        ] {
            let before = stopping.deadline - ms(1);
            // Ended wins at every time, even after the deadline.
            for now in [ms(0), before, past, past + ms(500)] {
                assert_eq!(
                    step(now, AgentState::Ended, &stopping),
                    StopStep::Ended,
                    "{label} at {now:?}"
                );
            }
            for state in running {
                assert_eq!(
                    step(before, state, &stopping),
                    StopStep::Wait,
                    "{label} {state:?}"
                );
                assert_eq!(
                    step(past, state, &stopping),
                    expected_late,
                    "{label} {state:?}"
                );
                assert_eq!(
                    step(past + ms(500), state, &stopping),
                    expected_late,
                    "{label} {state:?} long after"
                );
            }
        }
    }

    #[test]
    fn the_deadline_itself_counts_as_passed() {
        let stopping = requested();
        assert_eq!(
            step(stopping.deadline, AgentState::Alive(4242), &stopping),
            StopStep::SendKill
        );
        assert_eq!(
            step(
                stopping.deadline - ms(1),
                AgentState::Alive(4242),
                &stopping
            ),
            StopStep::Wait
        );
    }

    #[test]
    fn an_unknown_answer_never_ends_a_stop() {
        for stopping in [requested(), forced()] {
            for now in [ms(0), ms(1050), ms(5000)] {
                assert_ne!(step(now, AgentState::Unknown, &stopping), StopStep::Ended);
            }
        }
    }

    #[test]
    fn time_is_the_injected_monotonic_clock_not_the_wall_clock() {
        // A stop started late on the timer's clock still gets a full grace period.
        let late = Stopping::requested(
            ID,
            7,
            Duration::from_secs(3600),
            &SessionTiming::default(),
            StopThen::MarkExited,
        );
        assert_eq!(
            step(Duration::from_secs(3604), AgentState::Alive(7), &late),
            StopStep::Wait
        );
        assert_eq!(
            step(Duration::from_secs(3605), AgentState::Alive(7), &late),
            StopStep::SendKill
        );
    }

    fn unassigned(then: StopThen) -> UnassignedStop {
        UnassignedStop::requested(Handle::listed("scratch"), 4242, ms(1000), &TIMING, then)
    }

    #[test]
    fn decide_is_the_step_table_without_a_target() {
        let running = [AgentState::Alive(4242), AgentState::Unknown];
        for (phase, deadline, late) in [
            (StopPhase::Requested, ms(1050), StopStep::SendKill),
            (StopPhase::Forced, ms(1070), StopStep::Failed),
        ] {
            for now in [ms(0), deadline - ms(1), deadline, deadline + ms(500)] {
                assert_eq!(
                    decide(now, AgentState::Ended, phase, deadline),
                    StopStep::Ended
                );
                for state in running {
                    let expected = if now < deadline { StopStep::Wait } else { late };
                    assert_eq!(
                        decide(now, state, phase, deadline),
                        expected,
                        "{phase:?} {state:?} at {now:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_step_wrapper_matches_decide() {
        for stopping in [requested(), forced()] {
            for state in [AgentState::Alive(1), AgentState::Unknown, AgentState::Ended] {
                for now in [
                    ms(0),
                    stopping.deadline - ms(1),
                    stopping.deadline,
                    ms(9000),
                ] {
                    assert_eq!(
                        step(now, state, &stopping),
                        decide(now, state, stopping.phase, stopping.deadline)
                    );
                }
            }
        }
    }

    #[test]
    fn an_unassigned_requested_stop_has_its_deadline_at_start_plus_grace() {
        let stop = unassigned(StopThen::Delete);
        assert_eq!(stop.phase, StopPhase::Requested);
        assert_eq!(stop.deadline, ms(1050));
        assert_eq!((stop.handle.as_str(), stop.pid), ("scratch", 4242));
        assert_eq!(stop.then, StopThen::Delete);
    }

    #[test]
    fn an_unassigned_forced_stop_moves_the_deadline_and_keeps_the_rest() {
        let stop = unassigned(StopThen::MarkExited).forced(ms(1055), &TIMING);
        assert_eq!(stop.phase, StopPhase::Forced);
        assert_eq!(stop.deadline, ms(1075));
        assert_eq!((stop.handle.as_str(), stop.pid), ("scratch", 4242));
        assert_eq!(stop.then, StopThen::MarkExited);
    }
}
