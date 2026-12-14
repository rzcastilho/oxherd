//! Test doubles for the main screen: an in-memory state sink, a fake count provider, and a
//! ready-made `Services`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::rc::Rc;

use crate::projects::ProjectId;
use crate::projects::path::PathContext;
use crate::projects::probe::fake::ScriptedProbe;
use crate::session_counts::{NoSessions, SessionCounts, StatusCounts};
use crate::store::{SaveError, SavedState, StateLocation, StateSink};

use super::Services;

#[derive(Debug, Default)]
struct SinkState {
    saved: Vec<SavedState>,
    /// `(committed, os message)` of the failure every save returns, when set.
    failure: Option<(bool, String)>,
}

/// A sink that records every save. Clones share one record, so a test keeps a handle after
/// boxing a clone into `Services`.
#[derive(Debug, Clone, Default)]
pub(crate) struct MemorySink {
    inner: Rc<RefCell<SinkState>>,
}

impl MemorySink {
    /// A sink whose every save fails with `message`; `committed` says whether the new file is
    /// in place (a failure after the rename).
    pub(crate) fn failing(committed: bool, message: &str) -> Self {
        let sink = Self::default();
        sink.inner.borrow_mut().failure = Some((committed, message.to_string()));
        sink
    }

    /// Every state saved so far, oldest first (a committed failure counts as saved).
    pub(crate) fn saved(&self) -> Vec<SavedState> {
        self.inner.borrow().saved.clone()
    }
}

impl StateSink for MemorySink {
    fn save(&mut self, state: &SavedState) -> Result<(), SaveError> {
        let mut inner = self.inner.borrow_mut();
        match inner.failure.clone() {
            None => {
                inner.saved.push(state.clone());
                Ok(())
            }
            Some((committed, message)) => {
                if committed {
                    inner.saved.push(state.clone());
                }
                Err(SaveError {
                    committed,
                    source: io::Error::other(message),
                })
            }
        }
    }
}

/// Counts from a table; ids not in it have no sessions.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeCounts(pub HashMap<ProjectId, StatusCounts>);

impl SessionCounts for FakeCounts {
    fn counts(&self, project: ProjectId) -> StatusCounts {
        self.0.get(&project).copied().unwrap_or_default()
    }
}

/// The state location the messages of the tests name.
pub(crate) fn location() -> StateLocation {
    StateLocation::new("/s/oxherd".into())
}

/// Services over `sink` and `probe`, no sessions, and `/home/dev` and `/work` as the home and
/// launch directories.
pub(crate) fn services_over(sink: MemorySink, probe: ScriptedProbe) -> Services {
    Services {
        sink: Box::new(sink),
        counts: Box::new(NoSessions),
        dirs: Box::new(probe),
        paths: PathContext {
            home: Some("/home/dev".into()),
            launch_dir: Some("/work".into()),
        },
        location: location(),
    }
}

/// Services over `sink`, no sessions, and a probe that accepts everything.
pub(crate) fn services_with(sink: MemorySink) -> Services {
    Services {
        paths: PathContext::default(),
        ..services_over(sink, ScriptedProbe::ok("/canonical"))
    }
}

/// Services whose session counts come from `counts`.
pub(crate) fn services_with_counts(counts: FakeCounts) -> Services {
    Services {
        counts: Box::new(counts),
        ..services()
    }
}

/// Services over a fresh in-memory sink.
pub(crate) fn services() -> Services {
    services_with(MemorySink::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_counts_answers_from_its_table_and_zero_otherwise() {
        let working = StatusCounts {
            working: 3,
            ..StatusCounts::default()
        };
        let counts = FakeCounts(HashMap::from([(ProjectId(2), working)]));
        assert_eq!(counts.counts(ProjectId(2)), working);
        assert_eq!(counts.counts(ProjectId(1)), StatusCounts::default());
    }
}
