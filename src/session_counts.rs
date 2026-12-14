//! Per-project session status counts (contracts/session-count-provider.md); `SessionList` is the provider.

use std::fmt::Debug;

use crate::projects::ProjectId;

/// How many sessions of one project are in each status, in the order the header shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub starting: u32,
    pub working: u32,
    pub waiting: u32,
    pub idle: u32,
    pub exited: u32,
}

impl StatusCounts {
    /// Sum of the five counts, as `u64` so it cannot overflow.
    pub fn total(&self) -> u64 {
        [
            self.starting,
            self.working,
            self.waiting,
            self.idle,
            self.exited,
        ]
        .into_iter()
        .map(u64::from)
        .sum()
    }
}

/// Where the main screen reads session counts from. Counts are never stored or cached.
pub trait SessionCounts: Debug {
    /// Counts for one project; an unknown id yields all zeros.
    fn counts(&self, project: ProjectId) -> StatusCounts;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_sums_the_five_counts() {
        let counts = StatusCounts {
            starting: 1,
            working: 2,
            waiting: 3,
            idle: 4,
            exited: 5,
        };
        assert_eq!(counts.total(), 15);
        assert_eq!(StatusCounts::default().total(), 0);
    }

    #[test]
    fn total_does_not_overflow() {
        let counts = StatusCounts {
            starting: u32::MAX,
            working: u32::MAX,
            waiting: u32::MAX,
            idle: u32::MAX,
            exited: u32::MAX,
        };
        assert_eq!(counts.total(), 5 * u64::from(u32::MAX));
    }
}
