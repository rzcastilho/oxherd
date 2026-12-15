//! Time in status: the format of the time column and the slow-start rule (research L-12).

use crate::sessions::SessionStatus;

/// How long a session may stay Starting before its row says so (FR-011).
pub const SLOW_START_SECONDS: u64 = 30;

/// The time in status as the row shows it: the single largest unit, integer division
/// (`45s`, `12m`, `3h`, `2d`).
pub fn format_elapsed(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86_399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// Whether a row shows `slow start`: Starting for more than 30 seconds since `since`. A clock that
/// went backward gives no slow start.
pub fn slow_start(status: SessionStatus, since: u64, now: u64) -> bool {
    status == SessionStatus::Starting && now.saturating_sub(since) > SLOW_START_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_switch_at_their_boundaries() {
        let cases = [
            (0, "0s"),
            (45, "45s"),
            (59, "59s"),
            (60, "1m"),
            (719, "11m"),
            (720, "12m"),
            (3599, "59m"),
            (3600, "1h"),
            (10_800, "3h"),
            (86_399, "23h"),
            (86_400, "1d"),
            (172_800 + 5, "2d"),
        ];
        for (seconds, text) in cases {
            assert_eq!(format_elapsed(seconds), text, "{seconds} seconds");
        }
    }

    #[test]
    fn backward_clock_gives_zero_seconds() {
        let since: u64 = 1_000;
        let now: u64 = 990;
        assert_eq!(format_elapsed(now.saturating_sub(since)), "0s");
        assert!(!slow_start(SessionStatus::Starting, since, now));
    }

    #[test]
    fn future_start_shows_zero_seconds() {
        let now: u64 = 1_000;
        let since = now + 60;
        assert_eq!(format_elapsed(now.saturating_sub(since)), "0s");
    }

    #[test]
    fn three_day_gap_shows_3d() {
        assert_eq!(format_elapsed(3 * 86_400), "3d");
        assert_eq!(format_elapsed(3 * 86_400 + 3_599), "3d");
    }

    #[test]
    fn u32_max_gap_does_not_panic() {
        assert_eq!(format_elapsed(u64::from(u32::MAX)), "49710d");
    }

    #[test]
    fn u64_max_does_not_panic() {
        assert_eq!(format_elapsed(u64::MAX), "213503982334601d");
    }

    #[test]
    fn slow_start_needs_more_than_30_seconds_of_starting() {
        assert!(!slow_start(SessionStatus::Starting, 100, 130));
        assert!(slow_start(SessionStatus::Starting, 100, 131));
        assert!(!slow_start(SessionStatus::Working, 100, 1_000));
        assert!(!slow_start(SessionStatus::Exited, 100, 1_000));
    }
}
