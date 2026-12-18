//! Host sessions (running, or held after their agent ended) that no saved record claims: the Unassigned group (research R-04, R-05,
//! R-14). Reads `Liveness` values and runs nothing.

use std::cmp::Ordering;

use super::{SessionList, SessionStatus};
use crate::session_host::{Handle, Liveness, MAIN_HANDLE, PaneInfo};

/// One running (or since ended) host session without a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnassignedSession {
    /// The exact host name.
    pub handle: Handle,
    /// The pane process: the target of hangup and kill.
    pub pid: u32,
    /// Only Working or Exited.
    pub status: SessionStatus,
    /// Wall seconds when the status began: the discovery time, never the host's activity time.
    pub since: u64,
}

/// The Unassigned rows, always in natural order of their host names. Every operation returns a new
/// list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnassignedList {
    rows: Vec<UnassignedSession>,
}

impl UnassignedList {
    /// The list after one check of the host (R-05). A record of any status claims its handle, so a
    /// name is never shown as a record and as a row. Rows leave only through [`Self::without`].
    pub fn observed(&self, liveness: &Liveness, records: &SessionList, now: u64) -> UnassignedList {
        match liveness {
            Liveness::Unknown(..) => self.clone(),
            Liveness::NoServer => self.mapped(|row| row.exited_at(now)),
            Liveness::Listing(panes) => {
                let running = |name: &str| panes.get(name).filter(|pane| !pane.dead);
                let mut rows: Vec<UnassignedSession> = self
                    .rows
                    .iter()
                    .filter(|row| !claimed(records, row.handle.as_str()))
                    .map(|row| match (row.status, running(row.handle.as_str())) {
                        (SessionStatus::Working, Some(pane)) => UnassignedSession {
                            pid: pane.pid,
                            ..row.clone()
                        },
                        (SessionStatus::Working, None) => row.exited_at(now),
                        (_, Some(pane)) => found(row.handle.clone(), pane, now),
                        (_, None) => row.clone(),
                    })
                    .collect();
                for (name, pane) in panes {
                    if !claimed(records, name) && !self.holds(name) {
                        rows.push(found(Handle::listed(name), pane, now));
                    }
                }
                Self::sorted(rows)
            }
        }
    }

    /// Whether a row of any status has this exact name (R-09).
    pub fn holds(&self, name: &str) -> bool {
        self.rows.iter().any(|row| row.handle.as_str() == name)
    }

    pub fn get(&self, handle: &Handle) -> Option<&UnassignedSession> {
        self.rows.iter().find(|row| row.handle == *handle)
    }

    /// That row becomes Exited at `now`; a row that is already Exited is left as it is.
    pub fn with_exited(&self, handle: &Handle, now: u64) -> UnassignedList {
        Self {
            rows: self
                .rows
                .iter()
                .map(|row| {
                    if row.handle == *handle {
                        row.exited_at(now)
                    } else {
                        row.clone()
                    }
                })
                .collect(),
        }
    }

    /// The list without that row (Delete).
    pub fn without(&self, handle: &Handle) -> UnassignedList {
        Self {
            rows: self
                .rows
                .iter()
                .filter(|row| row.handle != *handle)
                .cloned()
                .collect(),
        }
    }

    /// Whether some row is Working.
    pub fn any_live(&self) -> bool {
        self.rows
            .iter()
            .any(|row| row.status == SessionStatus::Working)
    }

    /// The rows in display order.
    pub fn rows(&self) -> &[UnassignedSession] {
        &self.rows
    }

    fn mapped(&self, change: impl Fn(&UnassignedSession) -> UnassignedSession) -> UnassignedList {
        Self {
            rows: self.rows.iter().map(change).collect(),
        }
    }

    fn sorted(mut rows: Vec<UnassignedSession>) -> UnassignedList {
        rows.sort_by(|a, b| natural_cmp(a.handle.as_str(), b.handle.as_str()));
        Self { rows }
    }
}

impl UnassignedSession {
    /// This row as Exited from `now`; an Exited row is unchanged.
    fn exited_at(&self, now: u64) -> Self {
        if self.status == SessionStatus::Exited {
            return self.clone();
        }
        Self {
            status: SessionStatus::Exited,
            since: now,
            ..self.clone()
        }
    }
}

/// A newly seen session: Working when its pane runs, Exited when the host holds it dead (E-16).
/// Its time in status starts at this check (C-14), not at the host's activity time.
fn found(handle: Handle, pane: &PaneInfo, now: u64) -> UnassignedSession {
    UnassignedSession {
        handle,
        pid: pane.pid,
        status: if pane.dead {
            SessionStatus::Exited
        } else {
            SessionStatus::Working
        },
        since: now,
    }
}

/// Whether a saved record, of any status, has this host name as its handle (C-3). The main
/// session's handle is always claimed: it has its own row and is never Unassigned (MS-05).
fn claimed(records: &SessionList, name: &str) -> bool {
    name == MAIN_HANDLE
        || records
            .sessions
            .iter()
            .any(|session| session.handle.as_str() == name)
}

/// Orders names with each run of ASCII digits by its number: `oxherd-2` before `oxherd-10`. Equal
/// numbers put the shorter run first, so `a7` comes before `a007`; other runs compare by `char`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (runs(a), runs(b));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let order = if is_digit_run(x) && is_digit_run(y) {
                    number_cmp(x, y)
                } else {
                    x.cmp(y)
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

fn is_digit_run(run: &str) -> bool {
    run.starts_with(|c: char| c.is_ascii_digit())
}

/// The maximal runs of ASCII digits and of other characters.
fn runs(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let digit = first.is_ascii_digit();
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digit)
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        rest = tail;
        Some(run)
    })
}

fn number_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    x.len()
        .cmp(&y.len())
        .then_with(|| x.cmp(y))
        .then_with(|| a.len().cmp(&b.len()))
}

/// The host name as shown: each control character and each Unicode format or separator character
/// that can hide or reorder text becomes `?` (C-9, R-14). Actions keep using the raw name.
pub fn display_host_name(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_control() || is_format_char(c) {
                '?'
            } else {
                c
            }
        })
        .collect()
}

fn is_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::ProjectId;
    use crate::session_host::fake::{listing_named, unknown};
    use crate::sessions::{Session, SessionId, ToolId};

    fn record(id: u64, status: SessionStatus) -> Session {
        Session {
            id: SessionId(id),
            project: ProjectId(1),
            name: format!("s{id}"),
            tool: ToolId::ClaudeCode,
            isolated: false,
            workspace: None,
            handle: Handle::of(SessionId(id)),
            status,
            status_since: None,
            created_at: 10,
            pending_prompt: None,
        }
    }

    fn records(sessions: &[Session]) -> SessionList {
        sessions
            .iter()
            .cloned()
            .fold(SessionList::default(), |list, session| {
                list.with_added(session)
            })
    }

    fn names(list: &UnassignedList) -> Vec<&str> {
        list.rows().iter().map(|row| row.handle.as_str()).collect()
    }

    fn found(panes: &[(&str, u32, bool, Option<u64>)], now: u64) -> UnassignedList {
        UnassignedList::default().observed(&listing_named(panes), &SessionList::default(), now)
    }

    /// The listing never depends on the main session's setting or record, so every combination
    /// (setting on or off, a main record or none, state loaded or damaged and so with no
    /// records at all) gives the same rows: `oxherd-main` is never listed (SC-012, MS-05).
    #[test]
    fn unassigned_never_lists_main() {
        let panes = [
            (crate::session_host::MAIN_HANDLE, 11, false, Some(5)),
            ("oxherd-1", 12, false, Some(5)),
            ("stray", 13, false, Some(5)),
        ];
        let live = listing_named(&panes);
        let dead = listing_named(&[(crate::session_host::MAIN_HANDLE, 11, true, None)]);
        let with_record = records(&[record(1, SessionStatus::Working)]);
        for known in [&with_record, &SessionList::default()] {
            let list = UnassignedList::default().observed(&live, known, 100);
            assert!(!list.holds(crate::session_host::MAIN_HANDLE));
            assert!(list.get(&Handle::main()).is_none());
            assert!(names(&list).iter().all(|name| *name != "oxherd-main"));
            // A later check, with the pane live and then dead, still lists nothing of Main.
            let again = list.observed(&live, known, 101);
            assert!(!again.holds(crate::session_host::MAIN_HANDLE));
            let ended = again.observed(&dead, known, 102);
            assert!(!ended.holds(crate::session_host::MAIN_HANDLE));
        }
        // The other host session without a record is still found.
        let damaged = UnassignedList::default().observed(&live, &SessionList::default(), 100);
        assert_eq!(names(&damaged), ["oxherd-1", "stray"]);
        // A dead Main pane alone gives an empty list.
        let only_dead = UnassignedList::default().observed(&dead, &SessionList::default(), 100);
        assert!(only_dead.rows().is_empty());
    }

    #[test]
    fn natural_order_sorts_digit_runs_numerically() {
        assert_eq!(natural_cmp("oxherd-2", "oxherd-10"), Ordering::Less);
        assert_eq!(natural_cmp("oxherd-10", "oxherd-2"), Ordering::Greater);
        assert_eq!(natural_cmp("oxherd-10", "scratch"), Ordering::Less);
        assert_eq!(natural_cmp("a7", "a007"), Ordering::Less);
        assert_eq!(natural_cmp("a007", "a8"), Ordering::Less);
        assert_eq!(natural_cmp("same", "same"), Ordering::Equal);
        assert_eq!(natural_cmp("a1b", "a1"), Ordering::Greater);

        let list = found(
            &[
                ("scratch", 1, false, None),
                ("oxherd-10", 2, false, None),
                ("oxherd-2", 3, false, None),
                ("oxherd-1", 4, false, None),
            ],
            5,
        );
        assert_eq!(
            names(&list),
            ["oxherd-1", "oxherd-2", "oxherd-10", "scratch"]
        );
    }

    #[test]
    fn a_record_of_any_status_claims_its_handle() {
        let records = records(&[
            record(1, SessionStatus::Working),
            record(2, SessionStatus::Exited),
        ]);
        let liveness = listing_named(&[
            ("oxherd-1", 10, false, None),
            ("oxherd-2", 11, false, None),
            ("oxherd-3", 12, false, None),
        ]);
        let list = UnassignedList::default().observed(&liveness, &records, 100);
        assert_eq!(names(&list), ["oxherd-3"]);
    }

    #[test]
    fn a_row_a_record_now_claims_is_dropped() {
        let list = found(&[("oxherd-1", 10, false, None)], 100);
        let records = records(&[record(1, SessionStatus::Working)]);
        let liveness = listing_named(&[("oxherd-1", 10, false, None)]);
        assert!(list.observed(&liveness, &records, 101).rows().is_empty());
    }

    #[test]
    fn dead_unrecorded_pane_is_an_exited_row() {
        let list = found(&[("dead", 1, true, None), ("alive", 2, false, None)], 100);
        assert_eq!(names(&list), ["alive", "dead"]);
        assert_eq!(list.rows()[0].status, SessionStatus::Working);
        assert_eq!(list.rows()[1].status, SessionStatus::Exited);
        assert_eq!(list.rows()[1].since, 100);

        // A dead pane that a record of any status claims is still not a row.
        let records = records(&[
            record(1, SessionStatus::Working),
            record(2, SessionStatus::Exited),
        ]);
        let liveness = listing_named(&[
            ("oxherd-1", 10, true, None),
            ("oxherd-2", 11, true, None),
            ("oxherd-3", 12, true, None),
        ]);
        let list = UnassignedList::default().observed(&liveness, &records, 100);
        assert_eq!(names(&list), ["oxherd-3"]);

        // An Exited row stays through later checks, until `without`.
        let list = found(&[("dead", 1, true, None)], 100);
        let still = listing_named(&[("dead", 1, true, None)]);
        let list = list.observed(&still, &SessionList::default(), 200);
        assert_eq!(list.rows()[0].status, SessionStatus::Exited);
        assert_eq!(list.rows()[0].since, 100);
        let list = list.observed(&listing_named(&[]), &SessionList::default(), 300);
        assert_eq!(names(&list), ["dead"]);
        assert!(list.without(&Handle::listed("dead")).rows().is_empty());

        // The same name running again is Working.
        let again = listing_named(&[("dead", 9, false, None)]);
        let list = list.observed(&again, &SessionList::default(), 400);
        assert_eq!(list.rows()[0].status, SessionStatus::Working);
        assert_eq!(list.rows()[0].pid, 9);
    }

    #[test]
    fn ended_row_stays_exited_until_deleted() {
        let list = found(&[("scratch", 7, false, None)], 100);
        assert_eq!(list.rows()[0].status, SessionStatus::Working);

        let gone = listing_named(&[]);
        let list = list.observed(&gone, &SessionList::default(), 200);
        assert_eq!(list.rows()[0].status, SessionStatus::Exited);
        assert_eq!(list.rows()[0].since, 200);

        let list = list.observed(&gone, &SessionList::default(), 300);
        assert_eq!(list.rows()[0].status, SessionStatus::Exited);
        assert_eq!(list.rows()[0].since, 200);

        let dead = listing_named(&[("scratch", 7, true, None)]);
        let list = list.observed(&dead, &SessionList::default(), 400);
        assert_eq!(list.rows()[0].since, 200);

        let list = list.without(&Handle::listed("scratch"));
        assert!(list.rows().is_empty());
        assert!(!list.holds("scratch"));
    }

    #[test]
    fn a_dead_pane_turns_a_working_row_exited() {
        let list = found(&[("scratch", 7, false, None)], 100);
        let dead = listing_named(&[("scratch", 7, true, None)]);
        let list = list.observed(&dead, &SessionList::default(), 150);
        assert_eq!(list.rows()[0].status, SessionStatus::Exited);
        assert_eq!(list.rows()[0].since, 150);
    }

    #[test]
    fn no_server_marks_every_row_exited() {
        let list = found(&[("a", 1, false, None), ("b", 2, false, None)], 100);
        let list = list.observed(&Liveness::NoServer, &SessionList::default(), 250);
        assert_eq!(list.rows().len(), 2);
        assert!(
            list.rows()
                .iter()
                .all(|row| { row.status == SessionStatus::Exited && row.since == 250 })
        );
        assert!(!list.any_live());
    }

    #[test]
    fn unknown_changes_nothing() {
        let list = found(&[("a", 1, false, None), ("b", 2, false, None)], 100);
        let after = list.observed(&unknown("boom"), &SessionList::default(), 250);
        assert_eq!(after, list);
        assert!(after.any_live());
    }

    #[test]
    fn exited_name_running_again_is_a_new_row() {
        let list =
            found(&[("scratch", 7, false, None)], 100).with_exited(&Handle::listed("scratch"), 200);
        let again = listing_named(&[("scratch", 9, false, None)]);
        let list = list.observed(&again, &SessionList::default(), 300);
        assert_eq!(list.rows().len(), 1);
        let row = &list.rows()[0];
        assert_eq!(
            (row.status, row.pid, row.since),
            (SessionStatus::Working, 9, 300)
        );
    }

    #[test]
    fn with_exited_changes_one_row_once() {
        let list = found(&[("a", 1, false, None), ("b", 2, false, None)], 100);
        let list = list.with_exited(&Handle::listed("a"), 200);
        let list = list.with_exited(&Handle::listed("a"), 300);
        let a = list.get(&Handle::listed("a")).unwrap();
        assert_eq!((a.status, a.since), (SessionStatus::Exited, 200));
        let b = list.get(&Handle::listed("b")).unwrap();
        assert_eq!((b.status, b.since), (SessionStatus::Working, 100));
        assert!(list.any_live());
        assert!(list.holds("a"));
        assert!(list.get(&Handle::listed("c")).is_none());
    }

    #[test]
    fn display_host_name_replaces_control_and_format_chars() {
        assert_eq!(display_host_name("scratch"), "scratch");
        assert_eq!(display_host_name("a\tb\nc\u{1b}d"), "a?b?c?d");
        assert_eq!(display_host_name("a\u{200b}b\u{202e}c\u{feff}d"), "a?b?c?d");
        assert_eq!(display_host_name("x\u{ad}y\u{2028}z\u{2060}w"), "x?y?z?w");
        assert_eq!(display_host_name("\u{fff9}\u{fffb}"), "??");
        assert_eq!(display_host_name("ação-é"), "ação-é");
    }

    #[test]
    fn unassigned_since_is_discovery_time() {
        let list = found(&[("scratch", 7, false, Some(40))], 500);
        assert_eq!(list.rows()[0].since, 500);
        assert_eq!(list.rows()[0].pid, 7);
    }
}
