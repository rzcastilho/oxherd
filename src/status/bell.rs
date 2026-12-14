//! The attention bell's decision (`contracts/bell.md`, `data-model.md` "Decision"): which displayed
//! changes ring, and when a ring is absorbed. Pure: no I/O, no clock of its own.

use std::time::Duration;

use crate::sessions::{SessionId, SessionStatus};

/// Whether a displayed change from `from` to `to` is one the user wants to hear: an agent that
/// was working now waits for input or is idle (FR-001, FR-002). Every other pair, and every
/// change to Exited, is silent.
pub fn qualifies(from: SessionStatus, to: SessionStatus) -> bool {
    from == SessionStatus::Working && matches!(to, SessionStatus::Waiting | SessionStatus::Idle)
}

/// One displayed change of one session in one observation tick, as the bell sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub id: SessionId,
    /// `qualifies(from, to)`.
    pub qualifies: bool,
    /// The session's baseline was decided before this change (FR-012).
    pub decided: bool,
    /// A Stop or Delete of the session is in progress.
    pub stopping: bool,
}

/// Which session is quiet because the user is, or just was, attached to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Attached {
    #[default]
    None,
    /// The attach is running.
    Now(SessionId),
    /// The list is back; the session stays quiet while `now ≤ until` (inclusive).
    Until(SessionId, Duration),
}

/// What the bell remembers between ticks. Plain values, dropped on quit (FR-011, FR-015).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BellState {
    /// `PollTimer` time of the last ring, or ring attempt; `None` before the first.
    pub last_rung: Option<Duration>,
    pub attached: Attached,
}

impl BellState {
    /// The attach of `id` is about to start: it is quiet until the client ends.
    pub fn attach_started(&mut self, id: SessionId) {
        self.attached = Attached::Now(id);
    }

    /// The attach of `id` ended and the list is back: `id` stays quiet until `until`.
    pub fn detached(&mut self, id: SessionId, until: Duration) {
        self.attached = Attached::Until(id, until);
    }

    /// One decision per observation tick: `true` means ring once now. A change that is quiet never
    /// touches `last_rung`; a change absorbed by the interval is dropped, never queued.
    pub fn decide(
        &mut self,
        candidates: &[Candidate],
        now: Duration,
        bell_enabled: bool,
        coalesce: Duration,
    ) -> bool {
        if !bell_enabled {
            return false;
        }
        if matches!(self.attached, Attached::Until(_, until) if now > until) {
            self.attached = Attached::None;
        }
        let ringing = candidates
            .iter()
            .any(|c| c.qualifies && c.decided && !c.stopping && !self.is_quiet(c.id));
        if !ringing {
            return false;
        }
        let open = match self.last_rung {
            None => true,
            Some(last) => now.saturating_sub(last) > coalesce,
        };
        if open {
            self.last_rung = Some(now);
        }
        open
    }

    fn is_quiet(&self, id: SessionId) -> bool {
        match self.attached {
            Attached::None => false,
            Attached::Now(attached) | Attached::Until(attached, _) => attached == id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::{Exited, Idle, Starting, Waiting, Working};

    const COALESCE: Duration = Duration::from_secs(1);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn change(id: u64, from: SessionStatus, to: SessionStatus) -> Candidate {
        Candidate {
            id: SessionId(id),
            qualifies: qualifies(from, to),
            decided: true,
            stopping: false,
        }
    }

    /// A Working → Idle change of session `id`.
    fn ringing(id: u64) -> Candidate {
        change(id, Working, Idle)
    }

    fn decide(state: &mut BellState, candidates: &[Candidate], now: Duration) -> bool {
        state.decide(candidates, now, true, COALESCE)
    }

    /// Runs `ticks` (time in ms, candidates) and returns the times of the bells.
    fn bells(state: &mut BellState, ticks: &[(u64, Vec<Candidate>)]) -> Vec<u64> {
        ticks
            .iter()
            .filter(|(at, candidates)| decide(state, candidates, ms(*at)))
            .map(|(at, _)| *at)
            .collect()
    }

    #[test]
    fn working_to_waiting_and_idle_ring() {
        for to in [Waiting, Idle] {
            assert!(qualifies(Working, to));
            let mut state = BellState::default();
            assert!(decide(&mut state, &[change(1, Working, to)], ms(500)));
        }
        // Working with the `?` marker is Working (US1-5): the pair is the same.
        let mut state = BellState::default();
        assert!(decide(&mut state, &[change(1, Working, Idle)], ms(500)));
    }

    #[test]
    fn every_other_pair_is_silent() {
        let all = [Starting, Working, Waiting, Idle, Exited];
        for from in all {
            for to in all {
                let expected = from == Working && (to == Waiting || to == Idle);
                assert_eq!(qualifies(from, to), expected, "{from:?} -> {to:?}");
                let mut state = BellState::default();
                assert_eq!(
                    decide(&mut state, &[change(1, from, to)], ms(500)),
                    expected,
                    "{from:?} -> {to:?}"
                );
            }
        }
    }

    #[test]
    fn q1_bell_off_rings_nothing_and_changes_nothing() {
        let mut state = BellState {
            last_rung: None,
            attached: Attached::Until(SessionId(9), ms(1_000)),
        };
        let before = state.clone();
        assert!(!state.decide(&[ringing(1)], ms(5_000), false, COALESCE));
        // Not even the expiry of the quiet window happened: nothing changes (Q1 comes first).
        assert_eq!(state, before);
    }

    #[test]
    fn q2_an_undecided_baseline_is_silent_and_leaves_the_interval_alone() {
        let mut state = BellState::default();
        let undecided = Candidate {
            decided: false,
            ..ringing(1)
        };
        assert!(!decide(&mut state, &[undecided], ms(500)));
        assert_eq!(state.last_rung, None);
        // It did not start an interval: the next ringing change rings at once.
        assert!(decide(&mut state, &[ringing(2)], ms(600)));
    }

    #[test]
    fn q3_a_stopping_session_is_silent_and_leaves_the_interval_alone() {
        let mut state = BellState::default();
        let stopping = Candidate {
            stopping: true,
            ..ringing(1)
        };
        assert!(!decide(&mut state, &[stopping], ms(500)));
        assert_eq!(state.last_rung, None);
        assert!(decide(&mut state, &[ringing(2)], ms(600)));
    }

    #[test]
    fn q4_the_attached_session_is_silent_and_leaves_the_interval_alone() {
        let mut state = BellState::default();
        state.attach_started(SessionId(1));
        assert!(!decide(&mut state, &[ringing(1)], ms(500)));
        assert_eq!(state.last_rung, None);
        assert!(decide(&mut state, &[ringing(2)], ms(600)));
    }

    #[test]
    fn a_quiet_change_beside_a_ringing_one_does_not_hide_it() {
        let mut state = BellState::default();
        let stopping = Candidate {
            stopping: true,
            ..ringing(1)
        };
        assert!(decide(&mut state, &[stopping, ringing(2)], ms(500)));
    }

    #[test]
    fn a_non_qualifying_change_is_not_a_candidate_to_ring() {
        let mut state = BellState::default();
        assert!(!decide(&mut state, &[change(1, Idle, Working)], ms(500)));
        assert_eq!(state.last_rung, None);
    }

    #[test]
    fn detach_window_is_inclusive() {
        // Exactly 1 s after the list came back: silent.
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(10_000) + ms(1_000));
        assert!(!decide(&mut state, &[ringing(1)], ms(11_000)));
        assert_eq!(state.attached, Attached::Until(SessionId(1), ms(11_000)));

        // 1 ms later: rings, and the window is gone.
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(11_000));
        assert!(decide(&mut state, &[ringing(1)], ms(11_001)));
        assert_eq!(state.attached, Attached::None);
    }

    #[test]
    fn until_expiry_resets_to_none_even_without_a_candidate() {
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(11_000));
        assert!(!decide(&mut state, &[], ms(11_001)));
        assert_eq!(state.attached, Attached::None);
    }

    #[test]
    fn the_window_is_only_for_the_session_that_was_attached() {
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(11_000));
        assert!(decide(&mut state, &[ringing(2)], ms(10_500)));
    }

    #[test]
    fn a_new_attach_replaces_the_window() {
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(11_000));
        state.attach_started(SessionId(2));
        assert_eq!(state.attached, Attached::Now(SessionId(2)));
        assert!(decide(&mut state, &[ringing(1)], ms(10_500)));
    }

    #[test]
    fn coalescing_edges() {
        // Exactly 1 s after the bell: absorbed.
        let mut state = BellState::default();
        assert_eq!(
            bells(
                &mut state,
                &[(500, vec![ringing(1)]), (1_500, vec![ringing(2)])]
            ),
            [500]
        );
        // 1.5 s after: rings.
        let mut state = BellState::default();
        assert_eq!(
            bells(
                &mut state,
                &[(500, vec![ringing(1)]), (2_000, vec![ringing(2)])]
            ),
            [500, 2_000]
        );
    }

    #[test]
    fn an_absorbed_change_is_not_queued() {
        let mut state = BellState::default();
        assert_eq!(
            bells(
                &mut state,
                &[
                    (500, vec![ringing(1)]),
                    (1_000, vec![ringing(2)]),
                    // Interval over, but nothing changed: nothing rings for the absorbed one.
                    (2_000, vec![]),
                    (2_500, vec![]),
                ]
            ),
            [500]
        );
        assert_eq!(state.last_rung, Some(ms(500)));
    }

    #[test]
    fn attached_change_does_not_touch_the_interval() {
        // A attached and B in the same tick: one ring, for B.
        let mut state = BellState::default();
        state.attach_started(SessionId(1));
        assert_eq!(
            bells(&mut state, &[(500, vec![ringing(1), ringing(2)])]),
            [500]
        );

        // A first, B half a second later: B rings at once, A started no interval.
        let mut state = BellState::default();
        state.attach_started(SessionId(1));
        assert_eq!(
            bells(
                &mut state,
                &[(500, vec![ringing(1)]), (1_000, vec![ringing(2)])]
            ),
            [1_000]
        );
    }

    #[test]
    fn stream_every_400ms_for_10s() {
        let mut state = BellState::default();
        let ticks: Vec<_> = (1..=25).map(|n| (n * 400, vec![ringing(n)])).collect();
        let rung = bells(&mut state, &ticks);
        assert!(!rung.is_empty());
        for pair in rung.windows(2) {
            assert!(pair[1] - pair[0] > 1_000, "{pair:?}");
        }
        // Each bell is on a tick that has a change.
        assert!(rung.iter().all(|at| ticks.iter().any(|(t, _)| t == at)));
    }

    #[test]
    fn worked_examples() {
        // US1-1/2: one session.
        let mut state = BellState::default();
        assert_eq!(bells(&mut state, &[(500, vec![ringing(1)])]), [500]);

        // US1-4: Working → Waiting → Working → Idle.
        let mut state = BellState::default();
        assert_eq!(
            bells(
                &mut state,
                &[
                    (500, vec![change(1, Working, Waiting)]),
                    (2_000, vec![change(1, Waiting, Working)]),
                    (4_000, vec![change(1, Working, Idle)]),
                ]
            ),
            [500, 4_000]
        );

        // US3-1: four together over two ticks.
        let mut state = BellState::default();
        assert_eq!(
            bells(
                &mut state,
                &[
                    (500, vec![ringing(1), ringing(2)]),
                    (1_000, vec![ringing(3), ringing(4)]),
                ]
            ),
            [500]
        );

        // US2-3: list back at 10.0 s, change at 11.0 s.
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(10_000) + ms(1_000));
        assert!(bells(&mut state, &[(11_000, vec![ringing(1)])]).is_empty());

        // US2-4: list back at 10.0 s, change at 11.5 s.
        let mut state = BellState::default();
        state.detached(SessionId(1), ms(11_000));
        assert_eq!(bells(&mut state, &[(11_500, vec![ringing(1)])]), [11_500]);

        // US4-7: relaunch, the first held verdict is Idle: the baseline was not decided.
        let mut state = BellState::default();
        let first = Candidate {
            decided: false,
            ..ringing(1)
        };
        assert!(bells(&mut state, &[(500, vec![first])]).is_empty());

        // B-02: Working held, later Working → Idle.
        assert_eq!(bells(&mut state, &[(3_000, vec![ringing(1)])]), [3_000]);

        // US4-9: stopping.
        let mut state = BellState::default();
        let stopping = Candidate {
            stopping: true,
            ..ringing(1)
        };
        assert!(bells(&mut state, &[(500, vec![stopping])]).is_empty());

        // US5-2: off.
        let mut state = BellState::default();
        assert!(!state.decide(&[ringing(1)], ms(500), false, COALESCE));
    }
}
