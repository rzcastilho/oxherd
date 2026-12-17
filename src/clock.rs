//! Clock abstraction and UTC timestamp formatting.

use std::fmt::Debug;
use std::time::{SystemTime, UNIX_EPOCH};

/// The current time, injected so that damaged-copy names are known in tests (R-09).
pub trait Clock: Debug {
    fn now(&self) -> SystemTime;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// A clock that always answers the same time. Public rather than `#[cfg(test)]`: integration
/// tests pass it through `LaunchDeps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(pub SystemTime);

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

/// `YYYYMMDDTHHMMSSZ` in UTC. A time before the Unix epoch is formatted as the epoch.
pub fn format_utc_timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let (days, second_of_day) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        second_of_day / 3600,
        second_of_day % 3600 / 60,
        second_of_day % 60,
    )
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ` in UTC (RFC 3339). Milliseconds are rounded down. A time before
/// the Unix epoch is formatted as the epoch.
pub fn format_rfc3339_millis(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let (days, second_of_day) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        second_of_day / 3600,
        second_of_day % 3600 / 60,
        second_of_day % 60,
        elapsed.subsec_millis(),
    )
}

/// Proleptic Gregorian date of the day `days` after 1970-01-01 (days-to-civil-date algorithm).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    // Shift the epoch to 0000-03-01 so that the leap day is the last day of a year.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn the_epoch() {
        assert_eq!(format_utc_timestamp(UNIX_EPOCH), "19700101T000000Z");
    }

    #[test]
    fn the_leap_day_of_2000() {
        // 2000-02-29T12:00:00Z
        assert_eq!(format_utc_timestamp(at(951_825_600)), "20000229T120000Z");
    }

    #[test]
    fn the_leap_day_of_2024() {
        // 2024-02-29T23:59:59Z
        assert_eq!(format_utc_timestamp(at(1_709_251_199)), "20240229T235959Z");
    }

    #[test]
    fn the_day_after_a_leap_day() {
        // 2024-03-01T00:00:00Z
        assert_eq!(format_utc_timestamp(at(1_709_251_200)), "20240301T000000Z");
    }

    #[test]
    fn a_year_boundary() {
        // 1999-12-31T23:59:59Z and the second after it.
        assert_eq!(format_utc_timestamp(at(946_684_799)), "19991231T235959Z");
        assert_eq!(format_utc_timestamp(at(946_684_800)), "20000101T000000Z");
    }

    #[test]
    fn a_time_of_day_with_distinct_fields() {
        // 2026-12-14T09:08:07Z
        assert_eq!(format_utc_timestamp(at(1_797_239_287)), "20261214T090807Z");
    }

    #[test]
    fn a_time_before_the_epoch_is_the_epoch() {
        assert_eq!(
            format_utc_timestamp(UNIX_EPOCH - Duration::from_secs(1)),
            "19700101T000000Z"
        );
    }

    fn at_millis(millis: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(millis)
    }

    #[test]
    fn rfc3339_millis_the_epoch() {
        assert_eq!(
            format_rfc3339_millis(UNIX_EPOCH),
            "1970-01-01T00:00:00.000Z"
        );
    }

    #[test]
    fn rfc3339_millis_leap_days() {
        // 2000-02-29T12:00:00.001Z and 2024-02-29T23:59:59.999Z
        assert_eq!(
            format_rfc3339_millis(at_millis(951_825_600_001)),
            "2000-02-29T12:00:00.001Z"
        );
        assert_eq!(
            format_rfc3339_millis(at_millis(1_709_251_199_999)),
            "2024-02-29T23:59:59.999Z"
        );
    }

    #[test]
    fn rfc3339_millis_year_end() {
        assert_eq!(
            format_rfc3339_millis(at_millis(946_684_799_999)),
            "1999-12-31T23:59:59.999Z"
        );
        assert_eq!(
            format_rfc3339_millis(at_millis(946_684_800_000)),
            "2000-01-01T00:00:00.000Z"
        );
    }

    #[test]
    fn rfc3339_millis_rounds_down() {
        // 2026-12-14T09:08:07Z plus 123.999 ms: the sub-millisecond part is dropped.
        let time = at(1_797_239_287) + Duration::from_micros(123_999);
        assert_eq!(format_rfc3339_millis(time), "2026-12-14T09:08:07.123Z");
        let time = at(1_797_239_287) + Duration::from_nanos(999_999_999);
        assert_eq!(format_rfc3339_millis(time), "2026-12-14T09:08:07.999Z");
    }

    #[test]
    fn rfc3339_millis_before_the_epoch_is_the_epoch() {
        assert_eq!(
            format_rfc3339_millis(UNIX_EPOCH - Duration::from_millis(1)),
            "1970-01-01T00:00:00.000Z"
        );
    }

    #[test]
    fn the_fixed_clock_always_answers_its_time() {
        let clock = FixedClock(at(42));
        assert_eq!(clock.now(), at(42));
        assert_eq!(clock.now(), at(42));
    }

    #[test]
    fn the_system_clock_is_after_2025() {
        assert!(SystemClock.now() > at(1_735_689_600));
    }
}
