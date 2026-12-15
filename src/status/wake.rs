//! The wall-clock span of a sleep and where a status that changed in it starts (feature 009,
//! `contracts/wake.md` §5).

use crate::sessions::SessionStatus;

/// The span in which a status that changed during sleep can have started: from the last tick
/// before the gap to the wake check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeSpan {
    /// The wall second of the last observation tick before the gap.
    pub before: u64,
    /// The wall second of the wake check.
    pub at: u64,
}

impl WakeSpan {
    /// The start of a status that changed during the sleep (FR-011).
    pub fn start(&self, status: SessionStatus, activity: Option<u64>) -> u64 {
        bounded_start(status, activity, self.before, self.at)
    }
}

/// The host's last output time for a new Waiting or Idle status, kept inside `lower..=upper`, the
/// only span in which the change can have happened; otherwise `upper`. A damaged pair with
/// `lower > upper` gives `upper`.
pub fn bounded_start(status: SessionStatus, activity: Option<u64>, lower: u64, upper: u64) -> u64 {
    match activity {
        Some(activity) if matches!(status, SessionStatus::Waiting | SessionStatus::Idle) => {
            activity.max(lower).min(upper)
        }
        _ => upper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOWER: u64 = 100;
    const UPPER: u64 = 200;

    #[test]
    fn bounded_start_waiting_with_activity_inside_uses_the_activity() {
        assert_eq!(
            bounded_start(SessionStatus::Waiting, Some(150), LOWER, UPPER),
            150
        );
    }

    #[test]
    fn bounded_start_idle_with_activity_inside_uses_the_activity() {
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(150), LOWER, UPPER),
            150
        );
    }

    #[test]
    fn bounded_start_keeps_activity_at_both_bounds() {
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(LOWER), LOWER, UPPER),
            LOWER
        );
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(UPPER), LOWER, UPPER),
            UPPER
        );
    }

    #[test]
    fn bounded_start_activity_below_the_span_gives_the_lower_bound() {
        assert_eq!(
            bounded_start(SessionStatus::Waiting, Some(LOWER - 1), LOWER, UPPER),
            LOWER
        );
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(0), LOWER, UPPER),
            LOWER
        );
    }

    #[test]
    fn bounded_start_activity_above_the_span_gives_the_upper_bound() {
        assert_eq!(
            bounded_start(SessionStatus::Waiting, Some(UPPER + 1), LOWER, UPPER),
            UPPER
        );
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(u64::MAX), LOWER, UPPER),
            UPPER
        );
    }

    #[test]
    fn bounded_start_without_activity_gives_the_upper_bound() {
        assert_eq!(
            bounded_start(SessionStatus::Waiting, None, LOWER, UPPER),
            UPPER
        );
        assert_eq!(
            bounded_start(SessionStatus::Idle, None, LOWER, UPPER),
            UPPER
        );
    }

    #[test]
    fn bounded_start_working_exited_and_starting_give_the_upper_bound() {
        for status in [
            SessionStatus::Working,
            SessionStatus::Exited,
            SessionStatus::Starting,
        ] {
            assert_eq!(bounded_start(status, Some(150), LOWER, UPPER), UPPER);
            assert_eq!(bounded_start(status, None, LOWER, UPPER), UPPER);
        }
    }

    #[test]
    fn bounded_start_with_a_damaged_pair_gives_the_upper_bound_without_panic() {
        assert_eq!(
            bounded_start(SessionStatus::Idle, Some(150), UPPER, LOWER),
            LOWER
        );
        assert_eq!(
            bounded_start(SessionStatus::Idle, None, UPPER, LOWER),
            LOWER
        );
    }

    #[test]
    fn wake_span_start_applies_the_wake_rule_at_both_bounds() {
        let span = WakeSpan {
            before: LOWER,
            at: UPPER,
        };
        assert_eq!(span.start(SessionStatus::Idle, Some(LOWER)), LOWER);
        assert_eq!(span.start(SessionStatus::Waiting, Some(UPPER)), UPPER);
        assert_eq!(span.start(SessionStatus::Working, Some(150)), UPPER);
    }

    #[test]
    fn wake_span_start_with_a_damaged_pair_gives_the_upper_bound_without_panic() {
        let span = WakeSpan {
            before: UPPER,
            at: LOWER,
        };
        assert_eq!(span.start(SessionStatus::Idle, Some(150)), LOWER);
    }
}
