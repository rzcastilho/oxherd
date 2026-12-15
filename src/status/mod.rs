//! Live status of agent sessions: the screen text an adapter classifies, the sanitizer that
//! cleans it, the time in status, and the tracker that decides what a row shows. Later slices add
//! the preview.

pub mod bell;
pub mod elapsed;
pub mod preview;
pub mod sanitize;
pub mod screen;
pub mod wake;

use std::time::Duration;

use crate::adapters::{AgentTool, Capabilities, Classification, DetectedStatus, Verdict};
use crate::sessions::SessionStatus;

pub use preview::Preview;

/// How many equal observations in a row a verdict needs before it is displayed (FR-009).
pub const HOLD: u8 = 2;

/// What one observation of a session's screen says (`data-model.md` "Status tracker").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    Detected(DetectedStatus),
    Undecidable,
    /// The session's tool has no detection, but it recognizes readiness, and this screen is ready.
    Ready,
    /// The same kind of tool, and this screen is not ready.
    NotReady,
    /// The session's tool has no detection and no readiness.
    NoDetection,
}

/// What one screen says, from the displayed `status` of the session, the `capabilities` of its
/// adapter, the adapter's `classification` of the screen, and whether the screen is `ready`
/// (`data-model.md` "Observed mapping"). A tool with readiness leaves Starting only through
/// `ready`; after that, and for a tool without readiness, the classification alone decides.
pub fn observe(
    status: SessionStatus,
    capabilities: Capabilities,
    classification: Option<Classification>,
    ready: bool,
) -> Observed {
    let verdict = |classification: Classification| match classification.verdict {
        Verdict::Detected(detected) => Observed::Detected(detected),
        Verdict::Undecidable => Observed::Undecidable,
    };
    if !capabilities.readiness {
        return classification.map_or(Observed::NoDetection, verdict);
    }
    match (status == SessionStatus::Starting, ready, classification) {
        (true, false, _) => Observed::NotReady,
        (true, true, Some(classification)) => match verdict(classification) {
            Observed::Undecidable => Observed::Ready,
            detected => detected,
        },
        (_, true, None) => Observed::Ready,
        (_, false, None) => Observed::NotReady,
        (false, _, Some(classification)) => verdict(classification),
    }
}

/// A verdict that differs from the displayed status and has not held long enough yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    pub verdict: Observed,
    /// How many observations in a row showed `verdict`.
    pub count: u8,
    /// The wall second of the first of them: the time in status starts here once it is displayed.
    pub first_seen: u64,
}

/// What the tracker keeps per live session (`data-model.md` "Status tracker"). Plain values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observation {
    /// Hash of the last classified screen.
    pub hash: Option<u64>,
    /// The verdict of that screen, reused while the hash stays the same.
    pub last: Option<Classification>,
    /// Whether that screen asks the user to pick an option (`AgentTool::is_selection_dialog`).
    /// Never saved; `false` while there is no screen.
    pub selection: bool,
    /// Whether that screen shows the tool ready for typed input (`AgentTool::is_ready`). Never
    /// saved; `false` until a screen is seen. Read only in a tick that has a screen.
    pub ready: bool,
    /// A verdict not displayed yet.
    pub pending: Option<Pending>,
    /// The displayed `?` marker; only with Working.
    pub low_confidence: bool,
    /// The latest preview text, kept for every live session so a selection shows it at once.
    pub preview: Preview,
    /// The wall second of the first observation of this run: the time in status of a session
    /// that has no saved `status_since`.
    pub first_observed: Option<u64>,
    /// How many observations in a row agreed with the displayed status; saturating.
    pub agreeing: u8,
    /// Whether the baseline of this session was decided in this run: it held `HOLD` agreeing
    /// observations, or a change of its row was applied. Never goes back to `false`.
    pub decided: bool,
}

impl Observation {
    /// Forgets the verdict that is waiting to be displayed: an observation that failed, or a gap
    /// in time, means the equal observations before it no longer count (FR-009).
    pub fn forget_pending(&mut self) {
        self.pending = None;
        self.agreeing = 0;
    }

    /// Takes the outcome of one [`step`]: keeps its pending verdict and counts the observation
    /// that agreed with the display. Call it after reading `decided` for the bell, since a change
    /// applied here decides the baseline (FR-012).
    pub fn advance(&mut self, next: Step) {
        self.pending = next.pending;
        if next.pending.is_none() && next.change.is_none() {
            self.agreeing = self.agreeing.saturating_add(1);
        } else {
            self.agreeing = 0;
        }
        if self.agreeing >= HOLD || next.change.is_some() {
            self.decided = true;
        }
    }
}

/// What a row shows: the status and whether the `?` marker goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Displayed {
    pub status: SessionStatus,
    pub low_confidence: bool,
}

/// A change of what a row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub shown: Displayed,
    /// The new time in status start; `None` when only the marker changed (FR-010).
    pub since: Option<u64>,
}

/// The result of one [`step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub pending: Option<Pending>,
    pub change: Option<Change>,
}

/// The status an observation shows when it holds (`data-model.md` "Per-observation transition"
/// step 2). An undecidable screen keeps a Starting session Starting and shows every other one as
/// Working with the `?` marker; a tool without detection is Working with the marker. A tool with
/// readiness keeps a Starting session Starting until its screen is ready, and shows every other
/// session as Working with the marker.
fn target(displayed: Displayed, observed: Observed) -> Displayed {
    match observed {
        Observed::Detected(detected) => Displayed {
            status: match detected {
                DetectedStatus::Working => SessionStatus::Working,
                DetectedStatus::Waiting => SessionStatus::Waiting,
                DetectedStatus::Idle => SessionStatus::Idle,
            },
            low_confidence: false,
        },
        Observed::Undecidable if displayed.status == SessionStatus::Starting => Displayed {
            status: SessionStatus::Starting,
            low_confidence: false,
        },
        Observed::NotReady if displayed.status == SessionStatus::Starting => Displayed {
            status: SessionStatus::Starting,
            low_confidence: false,
        },
        Observed::Undecidable | Observed::Ready | Observed::NotReady | Observed::NoDetection => {
            Displayed {
                status: SessionStatus::Working,
                low_confidence: true,
            }
        }
    }
}

/// One observation against what is displayed (`data-model.md` "Per-observation transition"): a
/// verdict that differs from the displayed one is displayed when it is seen `HOLD` times in a
/// row; a different verdict starts the count again. A tool without detection is displayed at
/// once, with no hold, and so is a readiness observation of a session that left Starting. Exited is terminal and nothing returns to Starting. `now` is the wall
/// second of this observation.
pub fn step(displayed: Displayed, pending: Option<Pending>, observed: Observed, now: u64) -> Step {
    if displayed.status == SessionStatus::Exited {
        return Step {
            pending: None,
            change: None,
        };
    }
    let target = target(displayed, observed);
    if target == displayed {
        return Step {
            pending: None,
            change: None,
        };
    }
    let seen = match pending {
        Some(held) if held.verdict == observed => Pending {
            count: held.count.saturating_add(1),
            ..held
        },
        _ => Pending {
            verdict: observed,
            count: 1,
            first_seen: now,
        },
    };
    let at_once = match observed {
        Observed::NoDetection => true,
        Observed::Ready | Observed::NotReady => displayed.status != SessionStatus::Starting,
        Observed::Detected(_) | Observed::Undecidable => false,
    };
    if seen.count < HOLD && !at_once {
        return Step {
            pending: Some(seen),
            change: None,
        };
    }
    Step {
        pending: None,
        change: Some(Change {
            shown: target,
            since: (target.status != displayed.status).then_some(seen.first_seen),
        }),
    }
}

/// The status a session must display before a held prompt is delivered to it: Idle for a tool
/// that recognizes Idle, otherwise Working (a ready Starting session is shown as Working `?`).
pub fn delivery_status(capabilities: Capabilities) -> SessionStatus {
    if capabilities.idle {
        SessionStatus::Idle
    } else {
        SessionStatus::Working
    }
}

/// Whether the tool's adapter cannot recognize Idle (`idle: false`), so a Working row says
/// `reduced status` (`data-model.md` "Session row flags"). It reads the declared capability only.
pub fn reduced_status(tool: &dyn AgentTool) -> bool {
    !tool.capabilities().idle
}

/// The wall second a row's time in status counts from (FR-025, `data-model.md` "Time in status"):
/// the saved start when there is one; otherwise `created_at` for a Starting session, or the first
/// observation of this run, or `now` before any observation.
pub fn status_start(
    status: SessionStatus,
    status_since: Option<u64>,
    created_at: u64,
    first_observed: Option<u64>,
    now: u64,
) -> u64 {
    status_since
        .or((status == SessionStatus::Starting).then_some(created_at))
        .or(first_observed)
        .unwrap_or(now)
}

/// Whether the wall time between two observation ticks is too long to trust the verdicts held
/// across it (the machine slept, `data-model.md` "Other events"): more than five intervals.
/// `previous` and `now` are wall seconds.
pub fn is_wall_gap(previous: Option<u64>, now: u64, interval: Duration) -> bool {
    previous.is_some_and(|before| {
        u128::from(now.saturating_sub(before)) * 1000 > interval.as_millis() * 5
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKING: Observed = Observed::Detected(DetectedStatus::Working);
    const WAITING: Observed = Observed::Detected(DetectedStatus::Waiting);
    const IDLE: Observed = Observed::Detected(DetectedStatus::Idle);

    fn shown(status: SessionStatus) -> Displayed {
        Displayed {
            status,
            low_confidence: false,
        }
    }

    /// Feeds `observations` (one per second from `start`) to `step`, returning what is displayed
    /// at the end, the time in status start, and the pending record.
    fn run(
        mut displayed: Displayed,
        observations: &[Observed],
        start: u64,
    ) -> (Displayed, Option<u64>, Option<Pending>) {
        let mut pending = None;
        let mut since = None;
        for (offset, observed) in observations.iter().enumerate() {
            let outcome = step(displayed, pending, *observed, start + offset as u64);
            pending = outcome.pending;
            if let Some(change) = outcome.change {
                displayed = change.shown;
                since = change.since.or(since);
            }
        }
        (displayed, since, pending)
    }

    #[test]
    fn hold_one_different_observation_changes_nothing() {
        let (displayed, since, pending) = run(shown(SessionStatus::Working), &[IDLE], 100);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(since, None);
        assert_eq!(
            pending,
            Some(Pending {
                verdict: IDLE,
                count: 1,
                first_seen: 100
            })
        );
    }

    #[test]
    fn hold_alternation_never_displays() {
        let flapping = [IDLE, WORKING, IDLE, WORKING, IDLE, WORKING, IDLE];
        let (displayed, since, _) = run(shown(SessionStatus::Working), &flapping, 100);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(since, None);
    }

    #[test]
    fn hold_two_equal_observations_apply() {
        let (displayed, since, pending) = run(shown(SessionStatus::Working), &[IDLE, IDLE], 100);
        assert_eq!(displayed, shown(SessionStatus::Idle));
        assert_eq!(since, Some(100));
        assert_eq!(pending, None);
    }

    #[test]
    fn hold_unchanged_hash_observation_counts() {
        // The caller feeds the reused verdict of an unchanged screen as one more observation.
        let first = step(shown(SessionStatus::Idle), None, WAITING, 7);
        let second = step(shown(SessionStatus::Idle), first.pending, WAITING, 8);
        assert_eq!(
            second.change.map(|change| change.shown),
            Some(shown(SessionStatus::Waiting))
        );
    }

    #[test]
    fn hold_a_different_verdict_restarts_the_count() {
        let (displayed, _, pending) = run(shown(SessionStatus::Working), &[IDLE, WAITING], 100);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(
            pending,
            Some(Pending {
                verdict: WAITING,
                count: 1,
                first_seen: 101
            })
        );
    }

    #[test]
    fn hold_the_displayed_status_clears_pending() {
        let (displayed, _, pending) = run(shown(SessionStatus::Working), &[IDLE, WORKING], 100);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(pending, None);
    }

    #[test]
    fn waiting_to_idle_directly() {
        let (displayed, since, _) = run(shown(SessionStatus::Waiting), &[IDLE, IDLE], 50);
        assert_eq!(displayed, shown(SessionStatus::Idle));
        assert_eq!(since, Some(50));
    }

    #[test]
    fn idle_to_waiting_directly() {
        let (displayed, since, _) = run(shown(SessionStatus::Idle), &[WAITING, WAITING], 50);
        assert_eq!(displayed, shown(SessionStatus::Waiting));
        assert_eq!(since, Some(50));
    }

    #[test]
    fn starting_leaves_for_any_detected_status() {
        for (observed, status) in [
            (WORKING, SessionStatus::Working),
            (WAITING, SessionStatus::Waiting),
            (IDLE, SessionStatus::Idle),
        ] {
            let (displayed, _, _) = run(shown(SessionStatus::Starting), &[observed, observed], 1);
            assert_eq!(displayed, shown(status));
        }
    }

    #[test]
    fn never_back_to_starting() {
        for from in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            for observed in [WORKING, WAITING, IDLE] {
                let outcome = step(shown(from), None, observed, 1);
                let next = step(shown(from), outcome.pending, observed, 2);
                let status = next.change.map_or(from, |change| change.shown.status);
                assert_ne!(status, SessionStatus::Starting);
            }
        }
    }

    #[test]
    fn exited_is_terminal() {
        let (displayed, since, pending) = run(
            shown(SessionStatus::Exited),
            &[WORKING, WORKING, IDLE, IDLE],
            9,
        );
        assert_eq!(displayed, shown(SessionStatus::Exited));
        assert_eq!(since, None);
        assert_eq!(pending, None);
    }

    #[test]
    fn since_is_first_seen() {
        // Seen first at 200, held at 203 (a hold of two with a failed gap in between does not
        // exist here): the time in status starts at the first sighting.
        let first = step(shown(SessionStatus::Working), None, WAITING, 200);
        let second = step(shown(SessionStatus::Working), first.pending, WAITING, 203);
        let change = second.change.expect("the verdict held");
        assert_eq!(change.shown, shown(SessionStatus::Waiting));
        assert_eq!(change.since, Some(200));
    }

    const UNDECIDABLE: Observed = Observed::Undecidable;

    fn marked() -> Displayed {
        Displayed {
            status: SessionStatus::Working,
            low_confidence: true,
        }
    }

    #[test]
    fn undecidable_shows_working_with_marker_after_two_observations() {
        for from in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            let (displayed, _, pending) = run(shown(from), &[UNDECIDABLE], 10);
            assert_eq!(displayed, shown(from), "one observation changes nothing");
            assert!(pending.is_some());
            let (displayed, _, pending) = run(shown(from), &[UNDECIDABLE, UNDECIDABLE], 10);
            assert_eq!(displayed, marked());
            assert_eq!(pending, None);
        }
    }

    #[test]
    fn undecidable_never_shows_waiting_or_idle() {
        let screens = [UNDECIDABLE; 6];
        for from in [
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            let (displayed, _, _) = run(shown(from), &screens, 1);
            assert!(
                !matches!(
                    displayed.status,
                    SessionStatus::Waiting | SessionStatus::Idle
                ),
                "{from:?} became {displayed:?}"
            );
        }
    }

    #[test]
    fn undecidable_marker_is_cleared_when_a_recognized_status_holds() {
        let (displayed, since, _) = run(marked(), &[WORKING, WORKING], 30);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(since, None);
        let (displayed, since, _) = run(marked(), &[IDLE, IDLE], 30);
        assert_eq!(displayed, shown(SessionStatus::Idle));
        assert_eq!(since, Some(30));
    }

    #[test]
    fn undecidable_does_not_restart_the_time_in_status() {
        // Working to Working-with-marker is a marker-only change: no new `since`.
        let (displayed, since, _) = run(
            shown(SessionStatus::Working),
            &[UNDECIDABLE, UNDECIDABLE],
            40,
        );
        assert_eq!(displayed, marked());
        assert_eq!(since, None);
        // From Idle the status changes, so the time starts at the first undecidable sighting.
        let (_, since, _) = run(shown(SessionStatus::Idle), &[UNDECIDABLE, UNDECIDABLE], 40);
        assert_eq!(since, Some(40));
    }

    #[test]
    fn undecidable_alternating_with_a_recognized_status_never_displays() {
        let flapping = [UNDECIDABLE, IDLE, UNDECIDABLE, IDLE, UNDECIDABLE];
        let (displayed, _, _) = run(shown(SessionStatus::Working), &flapping, 1);
        assert_eq!(displayed, shown(SessionStatus::Working));
    }

    #[test]
    fn conflicting_cues_never_pick_waiting_or_idle() {
        // Conflicting cues classify as undecidable; a row that showed Waiting or Idle does not
        // keep showing it, and one that showed Working never moves to either.
        let (displayed, _, _) = run(shown(SessionStatus::Working), &[UNDECIDABLE; 4], 1);
        assert_eq!(displayed, marked());
        let (displayed, _, _) = run(shown(SessionStatus::Waiting), &[UNDECIDABLE; 4], 1);
        assert_eq!(displayed, marked());
    }

    #[test]
    fn no_detection_is_working_marked_at_once() {
        for from in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Starting,
        ] {
            let outcome = step(shown(from), None, Observed::NoDetection, 77);
            if from == SessionStatus::Working {
                assert_eq!(outcome.change.unwrap().since, None);
            } else {
                assert_eq!(outcome.change.unwrap().since, Some(77));
            }
            assert_eq!(outcome.change.unwrap().shown, marked());
            assert_eq!(outcome.pending, None);
        }
        // Later observations keep it.
        let outcome = step(marked(), None, Observed::NoDetection, 78);
        assert_eq!(outcome.change, None);
    }

    #[test]
    fn failed_observation_restarts_hold() {
        let mut observation = Observation::default();
        let first = step(shown(SessionStatus::Working), observation.pending, IDLE, 1);
        observation.pending = first.pending;
        observation.forget_pending();
        let second = step(shown(SessionStatus::Working), observation.pending, IDLE, 2);
        assert_eq!(
            second.change, None,
            "the sighting before the failure is forgotten"
        );
        assert_eq!(second.pending.map(|pending| pending.count), Some(1));
    }

    #[test]
    fn wall_gap_clears_pending() {
        let half = Duration::from_millis(500);
        assert!(!is_wall_gap(None, 1000, half));
        assert!(!is_wall_gap(Some(1000), 1000, half));
        assert!(
            !is_wall_gap(Some(1000), 1002, half),
            "2 s is within 5 × 500 ms"
        );
        assert!(is_wall_gap(Some(1000), 1003, half));
        assert!(
            !is_wall_gap(Some(1000), 900, half),
            "a backward clock is no gap"
        );
        assert!(is_wall_gap(Some(0), 3600, half), "an hour of sleep");
    }

    #[test]
    fn starting_stays_starting_while_undecidable() {
        let (displayed, since, pending) = run(shown(SessionStatus::Starting), &[UNDECIDABLE; 5], 1);
        assert_eq!(displayed, shown(SessionStatus::Starting));
        assert_eq!(since, None);
        assert_eq!(pending, None);
    }

    #[test]
    fn starting_to_idle_when_ready() {
        let (displayed, since, _) = run(
            shown(SessionStatus::Starting),
            &[UNDECIDABLE, IDLE, IDLE],
            5,
        );
        assert_eq!(displayed, shown(SessionStatus::Idle));
        assert_eq!(since, Some(6));
    }

    #[test]
    fn starting_to_working_when_confident_working_holds() {
        let (displayed, _, _) = run(shown(SessionStatus::Starting), &[WORKING], 5);
        assert_eq!(displayed, shown(SessionStatus::Starting));
        let (displayed, since, _) = run(shown(SessionStatus::Starting), &[WORKING, WORKING], 5);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(since, Some(5));
    }

    #[test]
    fn starting_to_waiting_on_dialog() {
        let (displayed, _, _) = run(shown(SessionStatus::Starting), &[WAITING, WAITING], 5);
        assert_eq!(displayed, shown(SessionStatus::Waiting));
    }

    #[test]
    fn starting_ends_exited() {
        // Liveness moves a session to Exited; from there no observation changes it.
        let (displayed, _, _) = run(shown(SessionStatus::Exited), &[UNDECIDABLE, IDLE, IDLE], 5);
        assert_eq!(displayed, shown(SessionStatus::Exited));
    }

    /// The retained bytes of an app whose one agent printed `rows` rows of 1000 characters.
    fn retained_after_output_of(rows: usize) -> usize {
        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::Handle;
        use crate::session_host::fake::{ScriptedHost, listing};
        use crate::sessions::SessionId;
        use crate::ui::App;
        use crate::ui::testing::{FakeTimer, MemorySink, services_full, sessions};
        use std::time::Duration;

        let host = ScriptedHost::new();
        let mut services = services_full(
            MemorySink::default(),
            ScriptedProbe::ok("/work/api"),
            host.clone(),
            RecordingSignals::new(),
            FakeTimer::default(),
        );
        let mut app = App {
            sessions: sessions(&[(1, 1, "one", SessionStatus::Working)]),
            next_poll: Some(Duration::from_secs(1)),
            ..App::default()
        };
        host.script_liveness([listing(&[(1, 7, false)])]);
        let line = "x".repeat(1000);
        let output: Vec<&str> = (0..rows).map(|_| line.as_str()).collect();
        host.set_screen(&Handle::of(SessionId(1)), &output);
        app.tick(Duration::from_secs(1), &mut services);
        app.retained_bytes()
    }

    #[test]
    fn retained_bytes_flat_1mb_vs_100mb() {
        // 1 MB and 100 MB of printed rows: the capture path caps the screen, the preview caps
        // the lines, so what the tracker keeps does not depend on the volume (SC-008, FR-023).
        let small = retained_after_output_of(1_000);
        let large = retained_after_output_of(100_000);
        assert_eq!(small, large);
        let bound = 8 * 1000 * 4; // 8 lines of 1000 characters, 4 bytes at most per character
        assert!(large > 0 && large <= bound, "{large} bytes");
    }

    /// Feeds `observed` to `observation` as the app does: one `step`, then `advance`.
    fn observe_once(
        observation: &mut Observation,
        displayed: Displayed,
        observed: Observed,
        now: u64,
    ) -> Step {
        let next = step(displayed, observation.pending, observed, now);
        observation.advance(next);
        next
    }

    #[test]
    fn agreeing_counts_observations_that_match_the_display() {
        let mut observation = Observation::default();
        assert_eq!((observation.agreeing, observation.decided), (0, false));
        let working = shown(SessionStatus::Working);
        observe_once(&mut observation, working, WORKING, 1);
        assert_eq!((observation.agreeing, observation.decided), (1, false));
        observe_once(&mut observation, working, WORKING, 2);
        assert_eq!((observation.agreeing, observation.decided), (2, true));
    }

    #[test]
    fn agreeing_saturates() {
        let mut observation = Observation::default();
        for second in 0..300 {
            observe_once(&mut observation, shown(SessionStatus::Idle), IDLE, second);
        }
        assert_eq!(observation.agreeing, u8::MAX);
        assert!(observation.decided);
    }

    #[test]
    fn agreeing_restarts_on_pending() {
        let mut observation = Observation::default();
        let working = shown(SessionStatus::Working);
        observe_once(&mut observation, working, WORKING, 1);
        observe_once(&mut observation, working, IDLE, 2);
        assert_eq!(observation.agreeing, 0);
        assert!(observation.pending.is_some());
        assert!(
            !observation.decided,
            "one agreeing observation is not a hold"
        );
    }

    #[test]
    fn agreeing_restarts_on_change_and_the_change_decides() {
        let mut observation = Observation::default();
        let working = shown(SessionStatus::Working);
        observe_once(&mut observation, working, IDLE, 1);
        assert!(!observation.decided);
        let next = observe_once(&mut observation, working, IDLE, 2);
        assert!(next.change.is_some());
        assert_eq!(observation.agreeing, 0);
        assert!(
            observation.decided,
            "an applied change decides the baseline"
        );
    }

    #[test]
    fn agreeing_restarts_on_forget_pending_but_decided_stays() {
        let mut observation = Observation::default();
        let working = shown(SessionStatus::Working);
        observe_once(&mut observation, working, WORKING, 1);
        observe_once(&mut observation, working, WORKING, 2);
        assert!(observation.decided);
        observe_once(&mut observation, working, WORKING, 3);
        observation.forget_pending();
        assert_eq!(observation.agreeing, 0);
        assert!(observation.decided, "decided is never cleared");
    }

    #[test]
    fn decided_needs_the_agreeing_count_after_a_failure() {
        let mut observation = Observation::default();
        let working = shown(SessionStatus::Working);
        observe_once(&mut observation, working, WORKING, 1);
        observation.forget_pending();
        observe_once(&mut observation, working, WORKING, 2);
        assert_eq!(observation.agreeing, 1);
        assert!(
            !observation.decided,
            "the sighting before the failure is forgotten"
        );
        observe_once(&mut observation, working, WORKING, 3);
        assert!(observation.decided);
    }

    #[test]
    fn a_new_record_starts_undecided() {
        let observation = Observation::default();
        assert_eq!(observation.agreeing, 0);
        assert!(!observation.decided);
    }

    #[test]
    fn marker_only_change_keeps_since() {
        let marked = Displayed {
            status: SessionStatus::Working,
            low_confidence: true,
        };
        let (displayed, since, _) = run(marked, &[WORKING, WORKING], 5);
        assert_eq!(displayed, shown(SessionStatus::Working));
        assert_eq!(since, None);
    }

    const READY: Observed = Observed::Ready;
    const NOT_READY: Observed = Observed::NotReady;

    #[test]
    fn starting_ready_once_stays_starting() {
        let (displayed, since, pending) = run(shown(SessionStatus::Starting), &[READY], 5);
        assert_eq!(displayed, shown(SessionStatus::Starting));
        assert_eq!(since, None);
        assert_eq!(pending.map(|held| held.count), Some(1));
    }

    #[test]
    fn starting_ready_twice_is_working_marked() {
        let (displayed, since, pending) = run(shown(SessionStatus::Starting), &[READY, READY], 5);
        assert_eq!(displayed, marked());
        assert_eq!(since, Some(5), "the time starts at the first Ready");
        assert_eq!(pending, None);
    }

    #[test]
    fn starting_ready_startup_ready_stays_starting() {
        let (displayed, _, pending) = run(
            shown(SessionStatus::Starting),
            &[READY, NOT_READY, READY],
            5,
        );
        assert_eq!(displayed, shown(SessionStatus::Starting));
        assert_eq!(
            pending.map(|held| (held.count, held.first_seen)),
            Some((1, 7))
        );
    }

    #[test]
    fn starting_not_ready_forever_stays_starting() {
        let (displayed, since, pending) = run(shown(SessionStatus::Starting), &[NOT_READY; 50], 1);
        assert_eq!(displayed, shown(SessionStatus::Starting));
        assert_eq!(since, None);
        assert_eq!(pending, None);
    }

    #[test]
    fn after_starting_readiness_observations_are_working_marked_at_once() {
        for from in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            for observed in [READY, NOT_READY] {
                let outcome = step(shown(from), None, observed, 9);
                let change = outcome.change.expect("shown at once");
                assert_eq!(change.shown, marked(), "{from:?} {observed:?}");
                assert_eq!(outcome.pending, None);
                let since = (from != SessionStatus::Working).then_some(9);
                assert_eq!(change.since, since, "{from:?} {observed:?}");
            }
        }
        for observed in [READY, NOT_READY] {
            assert_eq!(step(marked(), None, observed, 10).change, None);
        }
    }

    #[test]
    fn delivery_status_is_idle_with_idle_and_working_without() {
        for (idle, readiness) in [(true, true), (true, false), (false, true), (false, false)] {
            let expected = if idle {
                SessionStatus::Idle
            } else {
                SessionStatus::Working
            };
            assert_eq!(
                delivery_status(Capabilities { readiness, idle }),
                expected,
                "idle {idle}, readiness {readiness}"
            );
        }
    }

    // ---- observe (contracts/status-pipeline.md §1, data-model.md "Observed mapping") ----

    const ALL_STATUSES: [SessionStatus; 5] = [
        SessionStatus::Starting,
        SessionStatus::Working,
        SessionStatus::Waiting,
        SessionStatus::Idle,
        SessionStatus::Exited,
    ];

    fn caps(readiness: bool) -> Capabilities {
        Capabilities {
            readiness,
            idle: true,
        }
    }

    const ANSWERS: [Option<Classification>; 5] = [
        None,
        Some(Classification::working()),
        Some(Classification::waiting(None)),
        Some(Classification::idle()),
        Some(Classification::undecidable()),
    ];

    fn detected_of(answer: Classification) -> Observed {
        match answer.verdict {
            Verdict::Detected(status) => Observed::Detected(status),
            Verdict::Undecidable => Observed::Undecidable,
        }
    }

    /// P1: without readiness the result is the mapping before feature 013.
    #[test]
    fn observe_p1_without_readiness_equals_the_old_mapping() {
        for status in ALL_STATUSES {
            for ready in [false, true] {
                for answer in ANSWERS {
                    let expected = answer.map_or(Observed::NoDetection, detected_of);
                    assert_eq!(
                        observe(status, caps(false), answer, ready),
                        expected,
                        "{status:?} ready={ready} {answer:?}"
                    );
                }
            }
        }
    }

    /// P2: with readiness and no classification the result is `Ready` or `NotReady`.
    #[test]
    fn observe_p2_readiness_without_classification_equals_the_old_mapping() {
        for status in ALL_STATUSES {
            assert_eq!(
                observe(status, caps(true), None, true),
                Observed::Ready,
                "{status:?}"
            );
            assert_eq!(
                observe(status, caps(true), None, false),
                Observed::NotReady,
                "{status:?}"
            );
        }
    }

    /// P3: Starting and not ready is `NotReady`, whatever the classification.
    #[test]
    fn observe_p3_starting_not_ready_is_not_ready_for_any_answer() {
        for answer in ANSWERS.into_iter().flatten() {
            assert_eq!(
                observe(SessionStatus::Starting, caps(true), Some(answer), false),
                Observed::NotReady,
                "{answer:?}"
            );
        }
    }

    /// P4: Starting and ready takes a detected verdict as it is.
    #[test]
    fn observe_p4_starting_ready_detected_is_detected() {
        for status in [
            DetectedStatus::Working,
            DetectedStatus::Waiting,
            DetectedStatus::Idle,
        ] {
            let answer = match status {
                DetectedStatus::Working => Classification::working(),
                DetectedStatus::Waiting => Classification::waiting(None),
                DetectedStatus::Idle => Classification::idle(),
            };
            assert_eq!(
                observe(SessionStatus::Starting, caps(true), Some(answer), true),
                Observed::Detected(status)
            );
        }
    }

    /// P5: Starting and ready with an undecidable screen is `Ready`.
    #[test]
    fn observe_p5_starting_ready_undecidable_is_ready() {
        assert_eq!(
            observe(
                SessionStatus::Starting,
                caps(true),
                Some(Classification::undecidable()),
                true
            ),
            Observed::Ready
        );
    }

    /// P6: after Starting, the classification alone decides and `ready` is ignored.
    #[test]
    fn observe_p6_after_starting_only_the_classification_counts() {
        for status in ALL_STATUSES
            .into_iter()
            .filter(|status| *status != SessionStatus::Starting)
        {
            for ready in [false, true] {
                for answer in ANSWERS.into_iter().flatten() {
                    assert_eq!(
                        observe(status, caps(true), Some(answer), ready),
                        detected_of(answer),
                        "{status:?} ready={ready} {answer:?}"
                    );
                }
            }
        }
    }

    /// The 8 rows of the table, one by one.
    #[test]
    fn observe_maps_the_eight_rows_of_the_table() {
        let some = |answer| Some(answer);
        let rows: [(bool, SessionStatus, bool, Option<Classification>, Observed); 8] = [
            (
                true,
                SessionStatus::Starting,
                false,
                some(Classification::idle()),
                Observed::NotReady,
            ),
            (
                true,
                SessionStatus::Starting,
                true,
                some(Classification::waiting(None)),
                WAITING,
            ),
            (
                true,
                SessionStatus::Starting,
                true,
                some(Classification::undecidable()),
                Observed::Ready,
            ),
            (
                true,
                SessionStatus::Working,
                true,
                some(Classification::idle()),
                IDLE,
            ),
            (
                false,
                SessionStatus::Working,
                false,
                some(Classification::undecidable()),
                Observed::Undecidable,
            ),
            (true, SessionStatus::Idle, true, None, Observed::Ready),
            (true, SessionStatus::Idle, false, None, Observed::NotReady),
            (
                false,
                SessionStatus::Starting,
                true,
                None,
                Observed::NoDetection,
            ),
        ];
        for (readiness, status, ready, answer, expected) in rows {
            assert_eq!(
                observe(status, caps(readiness), answer, ready),
                expected,
                "{readiness} {status:?} {ready} {answer:?}"
            );
        }
    }

    // ---- reduced_status (data-model.md "Session row flags", research.md R-04) ----

    #[test]
    fn reduced_status_is_true_iff_the_adapter_declares_no_idle() {
        use crate::adapters::antigravity::{Antigravity, StatusMode};
        use crate::adapters::claude_code::ClaudeCode;
        use crate::adapters::{AgentTool, FakeDetection, FakeTool};

        static READINESS_ONLY: FakeDetection = FakeDetection::ready_on(&[]);
        static SCRIPTED: FakeDetection = FakeDetection::new(&[]);
        static NO_DETECTION: FakeDetection = FakeDetection::WITHOUT_DETECTION;
        static READINESS_AND_IDLE: FakeDetection =
            FakeDetection::ready_on(&[]).with_capabilities(Capabilities {
                readiness: true,
                idle: true,
            });
        let cases: [(&str, &dyn AgentTool, bool); 8] = [
            ("readiness fake", &READINESS_ONLY, true),
            ("scripted fake", &SCRIPTED, false),
            ("fake without detection", &NO_DETECTION, true),
            ("readiness and idle fake", &READINESS_AND_IDLE, false),
            ("named fake tool", &FakeTool::new("Fake", "fake"), true),
            ("Claude Code", &ClaudeCode, false),
            (
                "Antigravity full",
                &Antigravity::new(StatusMode::Full),
                false,
            ),
            (
                "Antigravity reduced",
                &Antigravity::new(StatusMode::Reduced),
                true,
            ),
        ];
        for (name, tool, expected) in cases {
            assert_eq!(reduced_status(tool), expected, "{name}");
            assert_eq!(reduced_status(tool), !tool.capabilities().idle, "{name}");
        }
    }
}
