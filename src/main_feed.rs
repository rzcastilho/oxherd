//! What the main session is told about the others (feature 024): the status-change events, the
//! heartbeat and the `NEED:` cue, and the rule that nothing is typed into a busy or attached prompt.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::time::Duration;

use crate::sessions::prompt::PROMPT_LIMIT;
use crate::sessions::{SessionId, SessionStatus};
use crate::settings::{HeartbeatMinutes, Settings};

/// The most entries the queue holds; the oldest is dropped first (data-model.md §2, C-8).
pub const QUEUE_CAP: usize = 100;

/// How long the delivery gate stays closed while Main shows Idle and was not seen busy (C-24).
const GATE_REOPEN: Duration = Duration::from_secs(60);

/// A project session as the lines name it, `<project>/<session>`, as displayed when it was
/// captured (data-model.md §3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    pub project: String,
    pub session: String,
}

impl Label {
    pub fn new(project: impl Into<String>, session: impl Into<String>) -> Self {
        Self {
            project: project.into(),
            session: session.into(),
        }
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.project, self.session)
    }
}

/// One entry that waits for Main: a finished event line, or the marker of a heartbeat whose text
/// is built at delivery (data-model.md §2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Queued {
    Event(String),
    #[default]
    Heartbeat,
}

/// The lines that wait for Main: at most [`QUEUE_CAP`] entries and at most one heartbeat marker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedQueue {
    entries: VecDeque<Queued>,
}

impl FeedQueue {
    /// Adds `entry` at the back; a full queue drops its oldest entry first, and a second heartbeat
    /// marker is not added.
    pub fn push(&mut self, entry: Queued) {
        if entry == Queued::Heartbeat && self.has_heartbeat() {
            return;
        }
        if self.entries.len() >= QUEUE_CAP {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn has_heartbeat(&self) -> bool {
        self.entries.contains(&Queued::Heartbeat)
    }

    /// The entries in queue order.
    pub fn iter(&self) -> impl Iterator<Item = &Queued> {
        self.entries.iter()
    }

    /// Removes every event line (the events were turned off).
    pub fn drop_events(&mut self) {
        self.entries.retain(|entry| *entry == Queued::Heartbeat);
    }

    /// Removes the heartbeat marker (the heartbeat was turned off).
    pub fn drop_heartbeat(&mut self) {
        self.entries.retain(|entry| *entry != Queued::Heartbeat);
    }

    /// Removes and returns every entry in queue order (a delivery).
    pub fn take_all(&mut self) -> Vec<Queued> {
        self.entries.drain(..).collect()
    }
}

/// The protection against a second submit while Main still shows the Idle of the last one
/// (data-model.md §4, C-24).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeliveryGate {
    /// The `PollTimer` time of the last delivery; `None` until the first one.
    pub closed_at: Option<Duration>,
    /// Whether Main was observed not Idle since `closed_at`.
    pub saw_busy: bool,
}

impl DeliveryGate {
    /// Notes one observed status of Main.
    pub fn observe(&mut self, status: SessionStatus) {
        if status != SessionStatus::Idle {
            self.saw_busy = true;
        }
    }

    /// Whether a delivery may happen at `now` with Main showing `status`.
    pub fn is_open(&self, now: Duration, status: SessionStatus) -> bool {
        match self.closed_at {
            None => true,
            Some(closed_at) => {
                (self.saw_busy && status == SessionStatus::Idle)
                    || now.saturating_sub(closed_at) >= GATE_REOPEN
            }
        }
    }

    /// Closes the gate after a delivery at `now`.
    pub fn closed(&mut self, now: Duration) {
        self.closed_at = Some(now);
        self.saw_busy = false;
    }
}

/// What changed in the window of the next heartbeat (data-model.md §3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeartbeatLedger {
    /// Wall seconds at the start of the window: launch, the last delivered heartbeat, or a reset.
    pub since: u64,
    /// Project sessions created in the window.
    pub started: BTreeMap<SessionId, Label>,
    /// Project sessions that went to Exited or were removed in the window.
    pub ended: BTreeMap<SessionId, Label>,
}

impl HeartbeatLedger {
    /// Starts a new window at `wall` with nothing in it.
    pub fn reset(&mut self, wall: u64) {
        self.since = wall;
        self.started.clear();
        self.ended.clear();
    }

    /// Notes that project session `id` was created in the window.
    pub fn started(&mut self, id: SessionId, label: Label) {
        self.started.insert(id, label);
    }

    /// Notes that project session `id` went to Exited or was removed in the window. The label is
    /// the one the session had at that moment.
    pub fn ended(&mut self, id: SessionId, label: Label) {
        self.ended.insert(id, label);
    }

    /// Whether nothing happened in the window and nobody is `waiting`.
    pub fn is_empty(&self, waiting: &[(Label, u64)]) -> bool {
        self.started.is_empty() && self.ended.is_empty() && waiting.is_empty()
    }
}

/// Everything the manager keeps to tell Main what happens to the others. Memory only: never saved,
/// logged or written to a file (data-model.md §1, C-7, C-16).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MainFeed {
    pub queue: FeedQueue,
    pub ledger: HeartbeatLedger,
    pub gate: DeliveryGate,
    /// The wall second at which the next heartbeat is built; `None` while the heartbeat is off.
    pub heartbeat_due: Option<u64>,
    /// The wall second each project session was first seen Waiting in this run.
    pub waiting_seen: BTreeMap<SessionId, u64>,
}

impl MainFeed {
    /// The feed of a manager that launched at wall second `launch_wall`.
    pub fn new(launch_wall: u64, settings: &Settings) -> Self {
        let minutes = settings.heartbeat_minutes;
        Self {
            ledger: HeartbeatLedger {
                since: launch_wall,
                ..HeartbeatLedger::default()
            },
            heartbeat_due: (!minutes.is_off()).then(|| launch_wall + u64::from(minutes.get()) * 60),
            ..Self::default()
        }
    }

    /// Whether the heartbeat is due at wall second `wall`; when it is, the next deadline is one
    /// interval after `wall`. A heartbeat that waits in the queue is never doubled, and a clock set
    /// back moves the deadline instead of stretching it (contracts/delivery.md §1, EH-09).
    pub fn heartbeat_ready(&mut self, wall: u64, minutes: HeartbeatMinutes) -> bool {
        if minutes.is_off() {
            self.heartbeat_due = None;
            return false;
        }
        let interval = u64::from(minutes.get()) * 60;
        let Some(due) = self.heartbeat_due else {
            return false;
        };
        if wall + interval < due {
            self.heartbeat_due = Some(wall + interval);
            return false;
        }
        if wall < due || self.queue.has_heartbeat() {
            return false;
        }
        self.heartbeat_due = Some(wall + interval);
        true
    }

    /// Keeps `waiting_seen` to the sessions of `waiting` (project sessions displayed Waiting):
    /// a new one is counted from `launched_at` when it is in `at_launch`, from `wall` otherwise.
    pub fn observe_waiting(
        &mut self,
        waiting: &[SessionId],
        at_launch: &BTreeSet<SessionId>,
        launched_at: u64,
        wall: u64,
    ) {
        self.waiting_seen.retain(|id, _| waiting.contains(id));
        for id in waiting {
            let first_seen = if at_launch.contains(id) {
                launched_at
            } else {
                wall
            };
            self.waiting_seen.entry(*id).or_insert(first_seen);
        }
    }

    /// Applies a change of settings at once (EH-16, C-12, C-28).
    pub fn settings_changed(&mut self, old: &Settings, new: &Settings, wall: u64) {
        let (before, after) = (old.heartbeat_minutes, new.heartbeat_minutes);
        if old.main_events && !new.main_events {
            self.queue.drop_events();
        }
        let events_back = !old.main_events && new.main_events;
        if after.is_off() {
            if !before.is_off() {
                self.queue.drop_heartbeat();
            }
            self.heartbeat_due = None;
            if events_back {
                self.ledger.reset(wall);
            }
        } else if before.is_off() || events_back {
            self.heartbeat_due = Some(wall + u64::from(after.get()) * 60);
            self.ledger.reset(wall);
        } else if before != after {
            self.heartbeat_due = Some(wall + u64::from(after.get()) * 60);
        }
    }
}

/// One displayed status change and what decides whether it becomes a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventCandidate {
    pub from: SessionStatus,
    pub to: SessionStatus,
    /// The change is the first status after launch (a baseline), not a change.
    pub baseline: bool,
    /// A Stop or Delete is in progress for the session.
    pub silenced: bool,
    /// The session is a project session: not Main, not Unassigned.
    pub project_session: bool,
    /// The manager has a main session.
    pub main_exists: bool,
    /// `settings.main_events` is on.
    pub events_on: bool,
}

/// Whether `candidate` becomes an event line (contracts/messages.md §1).
pub fn event_filter(candidate: &EventCandidate) -> bool {
    candidate.from == SessionStatus::Working
        && matches!(
            candidate.to,
            SessionStatus::Waiting | SessionStatus::Idle | SessionStatus::Exited
        )
        && !candidate.baseline
        && !candidate.silenced
        && candidate.project_session
        && candidate.main_exists
        && candidate.events_on
}

/// The event line of a session that stopped working (contracts/messages.md §1). Names are copied
/// as displayed; nothing is quoted or escaped.
pub fn event_line(label: &Label, to: SessionStatus) -> String {
    format!("[EVENT] {label}: working -> {}", to.as_str())
}

/// Whether `line`, the last line of the main session's last reply, asks for the developer:
/// `NEED:` after leading blanks, case-sensitive (`contracts/escalation-cue.md` §2).
pub fn has_need_cue(line: &str) -> bool {
    line.trim_start().starts_with("NEED:")
}

/// The message for `entries`: each entry rendered, in queue order, joined with `\n`, no trailing
/// newline (contracts/messages.md §3). `heartbeat` is the text of the heartbeat, built at
/// delivery; a heartbeat entry with no text adds nothing. A message over `PROMPT_LIMIT`
/// characters loses item lines of the heartbeat from the end, and `- and <K> more` takes their
/// place; event lines are never cut (P-A5).
pub fn message_text(entries: &[Queued], heartbeat: Option<&str>) -> String {
    let render = |heartbeat: Option<&str>| {
        entries
            .iter()
            .filter_map(|entry| match entry {
                Queued::Event(line) => Some(line.as_str()),
                Queued::Heartbeat => heartbeat,
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let text = render(heartbeat);
    let Some(heartbeat) = heartbeat else {
        return text;
    };
    if text.chars().count() <= PROMPT_LIMIT {
        return text;
    }
    let lines: Vec<&str> = heartbeat.lines().collect();
    let (header, items) = lines
        .split_first()
        .map_or((heartbeat, &[][..]), |(h, i)| (*h, i));
    for kept in (0..items.len()).rev() {
        let mut cut: Vec<String> = vec![header.to_string()];
        cut.extend(items[..kept].iter().map(|item| item.to_string()));
        cut.push(format!("- and {} more", items.len() - kept));
        let text = render(Some(&cut.join("\n")));
        if text.chars().count() <= PROMPT_LIMIT || kept == 0 {
            return text;
        }
    }
    text
}

/// The text of the heartbeat for a window that started at `ledger.since`, built at `wall`
/// (contracts/messages.md §2). `waiting` holds each project session displayed Waiting, in
/// `SessionId` order, with the wall second it was first seen Waiting. `None` when there is
/// nothing to report.
pub fn heartbeat_text(
    ledger: &HeartbeatLedger,
    waiting: &[(Label, u64)],
    wall: u64,
) -> Option<String> {
    if ledger.is_empty(waiting) {
        return None;
    }
    let mut lines = vec![format!(
        "[HEARTBEAT] last {} min",
        wall.saturating_sub(ledger.since) / 60
    )];
    lines.extend(
        ledger
            .started
            .values()
            .map(|label| format!("- started: {label}")),
    );
    lines.extend(
        ledger
            .ended
            .values()
            .map(|label| format!("- ended: {label}")),
    );
    lines.extend(waiting.iter().map(|(label, seen)| {
        format!(
            "- waiting: {label} for {} min",
            wall.saturating_sub(*seen) / 60
        )
    }));
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{HeartbeatMinutes, Settings};

    const ALL: [SessionStatus; 5] = [
        SessionStatus::Starting,
        SessionStatus::Working,
        SessionStatus::Waiting,
        SessionStatus::Idle,
        SessionStatus::Exited,
    ];

    fn label(project: &str, session: &str) -> Label {
        Label::new(project, session)
    }

    fn event(text: &str) -> Queued {
        Queued::Event(text.to_string())
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Every combination of the filter inputs gives a line only when the change is Working to
    /// Waiting, Idle or Exited and every other condition holds (contracts/messages.md §1).
    #[test]
    fn event_filter_matrix() {
        let mut lines = 0;
        for from in ALL {
            for to in ALL {
                for flags in 0..32u8 {
                    let candidate = EventCandidate {
                        from,
                        to,
                        baseline: flags & 1 != 0,
                        silenced: flags & 2 != 0,
                        project_session: flags & 4 != 0,
                        main_exists: flags & 8 != 0,
                        events_on: flags & 16 != 0,
                    };
                    let expected = from == SessionStatus::Working
                        && matches!(
                            to,
                            SessionStatus::Waiting | SessionStatus::Idle | SessionStatus::Exited
                        )
                        && !candidate.baseline
                        && !candidate.silenced
                        && candidate.project_session
                        && candidate.main_exists
                        && candidate.events_on;
                    assert_eq!(event_filter(&candidate), expected, "{candidate:?}");
                    lines += usize::from(expected);
                }
            }
        }
        // Three statuses, one set of flags.
        assert_eq!(lines, 3);
    }

    #[test]
    fn event_line_text_and_lower_case_statuses() {
        let api = label("api", "fix-login");
        assert_eq!(
            event_line(&api, SessionStatus::Waiting),
            "[EVENT] api/fix-login: working -> waiting"
        );
        assert_eq!(
            event_line(&label("web", "ui"), SessionStatus::Idle),
            "[EVENT] web/ui: working -> idle"
        );
        assert_eq!(
            event_line(&label("web", "ui"), SessionStatus::Exited),
            "[EVENT] web/ui: working -> exited"
        );
    }

    #[test]
    fn event_line_keeps_a_session_name_with_shell_characters_verbatim() {
        let name = "$(touch x); \"'";
        assert_eq!(
            event_line(&label("web", name), SessionStatus::Exited),
            format!("[EVENT] web/{name}: working -> exited")
        );
    }

    #[test]
    fn a_label_renders_as_project_slash_session() {
        let label = label("api", "fix");
        assert_eq!(label.project, "api");
        assert_eq!(label.session, "fix");
        assert_eq!(label.to_string(), "api/fix");
    }

    #[test]
    fn queue_keeps_last_100_of_1000() {
        let mut queue = FeedQueue::default();
        for number in 0..1000 {
            queue.push(event(&format!("line {number}")));
        }
        assert_eq!(QUEUE_CAP, 100);
        assert_eq!(queue.len(), 100);
        let taken = queue.take_all();
        assert_eq!(taken.first(), Some(&event("line 900")));
        assert_eq!(taken.last(), Some(&event("line 999")));
        assert!(queue.is_empty());
    }

    #[test]
    fn a_full_queue_drops_the_oldest_entry_for_a_heartbeat_too() {
        let mut queue = FeedQueue::default();
        for number in 0..100 {
            queue.push(event(&format!("line {number}")));
        }
        queue.push(Queued::Heartbeat);
        let taken = queue.take_all();
        assert_eq!(taken.len(), 100);
        assert_eq!(taken.first(), Some(&event("line 1")));
        assert_eq!(taken.last(), Some(&Queued::Heartbeat));
    }

    #[test]
    fn drop_events_keeps_the_heartbeat_and_drop_heartbeat_keeps_the_events() {
        let mut queue = FeedQueue::default();
        queue.push(event("a"));
        queue.push(Queued::Heartbeat);
        queue.push(event("b"));

        queue.drop_events();

        assert_eq!(queue.take_all(), [Queued::Heartbeat]);

        queue.push(event("a"));
        queue.push(Queued::Heartbeat);
        queue.push(event("b"));

        queue.drop_heartbeat();

        assert_eq!(queue.take_all(), [event("a"), event("b")]);
    }

    #[test]
    fn the_queue_holds_at_most_one_heartbeat() {
        let mut queue = FeedQueue::default();
        queue.push(Queued::Heartbeat);
        queue.push(event("a"));
        queue.push(Queued::Heartbeat);

        assert!(queue.has_heartbeat());
        assert_eq!(queue.take_all(), [Queued::Heartbeat, event("a")]);
        assert!(!queue.has_heartbeat());
    }

    #[test]
    fn take_all_returns_the_entries_in_order_and_empties_the_queue() {
        let mut queue = FeedQueue::default();
        queue.push(event("a"));
        queue.push(event("b"));

        assert_eq!(queue.take_all(), [event("a"), event("b")]);
        assert_eq!(queue.take_all(), []);
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn gate_states() {
        let mut gate = DeliveryGate::default();
        // Never delivered: open, whatever Main shows.
        assert!(gate.is_open(secs(0), SessionStatus::Idle));

        gate.closed(secs(100));
        assert!(!gate.is_open(secs(100), SessionStatus::Idle));
        // Still Idle, no busy seen: closed until 60 s pass.
        gate.observe(SessionStatus::Idle);
        assert!(!gate.is_open(secs(101), SessionStatus::Idle));
        assert!(!gate.is_open(secs(159), SessionStatus::Idle));
        assert!(gate.is_open(secs(160), SessionStatus::Idle));
        assert!(gate.is_open(secs(1000), SessionStatus::Idle));

        // Busy then Idle opens at once.
        gate.observe(SessionStatus::Working);
        assert!(!gate.is_open(secs(102), SessionStatus::Working));
        assert!(gate.is_open(secs(102), SessionStatus::Idle));

        // Any non-Idle status counts as busy.
        for busy in [
            SessionStatus::Starting,
            SessionStatus::Waiting,
            SessionStatus::Exited,
        ] {
            let mut gate = DeliveryGate::default();
            gate.closed(secs(5));
            gate.observe(busy);
            assert!(gate.saw_busy, "{busy:?}");
            assert!(gate.is_open(secs(6), SessionStatus::Idle), "{busy:?}");
        }

        // A new delivery closes it again and forgets the busy mark.
        gate.closed(secs(200));
        assert!(!gate.saw_busy);
        assert!(!gate.is_open(secs(201), SessionStatus::Idle));
    }

    #[test]
    fn message_layout_and_order() {
        let entries = [
            event("[EVENT] api/fix-login: working -> waiting"),
            event("[EVENT] web/ui: working -> idle"),
            Queued::Heartbeat,
        ];
        let heartbeat =
            "[HEARTBEAT] last 15 min\n- started: web/ui\n- waiting: api/fix-login for 0 min";

        let text = message_text(&entries, Some(heartbeat));

        assert_eq!(
            text,
            "[EVENT] api/fix-login: working -> waiting\n[EVENT] web/ui: working -> idle\n[HEARTBEAT] last 15 min\n- started: web/ui\n- waiting: api/fix-login for 0 min"
        );
        assert!(!text.ends_with('\n'));
        assert!(text.starts_with("[EVENT]"));
    }

    #[test]
    fn a_message_starts_with_the_tag_of_its_first_entry() {
        let heartbeat = "[HEARTBEAT] last 5 min\n- ended: api/x";
        let text = message_text(
            &[Queued::Heartbeat, event("[EVENT] a/b: working -> idle")],
            Some(heartbeat),
        );
        assert_eq!(
            text,
            "[HEARTBEAT] last 5 min\n- ended: api/x\n[EVENT] a/b: working -> idle"
        );
        assert!(text.starts_with("[HEARTBEAT]"));
    }

    #[test]
    fn a_heartbeat_entry_without_text_adds_nothing_and_an_empty_list_gives_an_empty_message() {
        assert_eq!(
            message_text(
                &[event("[EVENT] a/b: working -> idle"), Queued::Heartbeat],
                None
            ),
            "[EVENT] a/b: working -> idle"
        );
        assert_eq!(message_text(&[], None), "");
        assert_eq!(message_text(&[Queued::Heartbeat], None), "");
    }

    #[test]
    fn a_new_feed_starts_empty_with_the_deadline_one_interval_after_launch() {
        let feed = MainFeed::new(1_000, &Settings::default());

        assert!(feed.queue.is_empty());
        assert_eq!(feed.ledger.since, 1_000);
        assert!(feed.ledger.started.is_empty());
        assert!(feed.ledger.ended.is_empty());
        assert_eq!(feed.gate, DeliveryGate::default());
        assert_eq!(feed.heartbeat_due, Some(1_000 + 15 * 60));
        assert!(feed.waiting_seen.is_empty());
    }

    #[test]
    fn a_new_feed_has_no_deadline_when_the_heartbeat_is_off() {
        let settings = Settings {
            heartbeat_minutes: HeartbeatMinutes::parse("0").unwrap(),
            ..Settings::default()
        };

        assert_eq!(MainFeed::new(1_000, &settings).heartbeat_due, None);
    }

    #[test]
    fn the_ledger_reset_moves_the_window_and_clears_both_maps() {
        let mut ledger = HeartbeatLedger {
            since: 10,
            ..HeartbeatLedger::default()
        };
        ledger.started.insert(SessionId(1), label("api", "a"));
        ledger.ended.insert(SessionId(2), label("api", "b"));

        ledger.reset(500);

        assert_eq!(ledger.since, 500);
        assert!(ledger.started.is_empty());
        assert!(ledger.ended.is_empty());
    }

    // ---- the heartbeat (EH-09 to EH-12, EH-16) ----

    fn minutes(value: u16) -> HeartbeatMinutes {
        HeartbeatMinutes::parse(&value.to_string()).unwrap()
    }

    fn settings(events: bool, heartbeat: u16) -> Settings {
        Settings {
            main_events: events,
            heartbeat_minutes: minutes(heartbeat),
            ..Settings::default()
        }
    }

    fn ledger_since(since: u64) -> HeartbeatLedger {
        HeartbeatLedger {
            since,
            ..HeartbeatLedger::default()
        }
    }

    #[test]
    fn heartbeat_text_has_the_sections_in_order_with_whole_minutes() {
        let mut ledger = ledger_since(1_000);
        ledger.started(SessionId(1), label("web", "ui"));
        ledger.ended(SessionId(2), label("api", "old-task"));
        let wall = 1_000 + 15 * 60 + 59;
        let waiting = [(label("api", "fix-login"), wall - 12 * 60 - 30)];

        let text = heartbeat_text(&ledger, &waiting, wall);

        assert_eq!(
            text.as_deref(),
            Some(
                "[HEARTBEAT] last 15 min\n- started: web/ui\n- ended: api/old-task\n- waiting: api/fix-login for 12 min"
            )
        );
    }

    #[test]
    fn heartbeat_text_leaves_out_the_sections_that_are_empty() {
        let mut ledger = ledger_since(0);
        ledger.ended(SessionId(2), label("api", "old-task"));
        assert_eq!(
            heartbeat_text(&ledger, &[], 300).as_deref(),
            Some("[HEARTBEAT] last 5 min\n- ended: api/old-task")
        );

        let ledger = ledger_since(0);
        assert_eq!(
            heartbeat_text(&ledger, &[(label("web", "ui"), 0)], 300).as_deref(),
            Some("[HEARTBEAT] last 5 min\n- waiting: web/ui for 5 min")
        );

        let mut ledger = ledger_since(0);
        ledger.started(SessionId(1), label("web", "ui"));
        assert_eq!(
            heartbeat_text(&ledger, &[], 300).as_deref(),
            Some("[HEARTBEAT] last 5 min\n- started: web/ui")
        );
    }

    #[test]
    fn heartbeat_text_lists_the_items_in_session_id_order() {
        let mut ledger = ledger_since(0);
        ledger.started(SessionId(10), label("api", "ten"));
        ledger.started(SessionId(2), label("api", "two"));
        ledger.ended(SessionId(30), label("api", "thirty"));
        ledger.ended(SessionId(4), label("api", "four"));

        assert_eq!(
            heartbeat_text(&ledger, &[], 60).as_deref(),
            Some(
                "[HEARTBEAT] last 1 min\n- started: api/two\n- started: api/ten\n- ended: api/four\n- ended: api/thirty"
            )
        );
    }

    #[test]
    fn heartbeat_minutes_are_rounded_down_and_never_negative() {
        let mut ledger = ledger_since(1_000);
        ledger.started(SessionId(1), label("web", "ui"));

        let header = |wall| {
            heartbeat_text(&ledger, &[], wall)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .to_string()
        };

        assert_eq!(header(1_000), "[HEARTBEAT] last 0 min");
        assert_eq!(header(1_059), "[HEARTBEAT] last 0 min");
        assert_eq!(header(1_060), "[HEARTBEAT] last 1 min");
        assert_eq!(header(1_119), "[HEARTBEAT] last 1 min");
        // A clock set back past the window start.
        assert_eq!(header(10), "[HEARTBEAT] last 0 min");
        // A session seen Waiting less than a minute ago.
        assert_eq!(
            heartbeat_text(&ledger_since(0), &[(label("a", "b"), 100)], 159).as_deref(),
            Some("[HEARTBEAT] last 2 min\n- waiting: a/b for 0 min")
        );
    }

    #[test]
    fn heartbeat_text_is_none_when_there_is_nothing_to_report() {
        assert_eq!(heartbeat_text(&ledger_since(0), &[], 10_000), None);
    }

    fn crowded_heartbeat(items: usize) -> String {
        let mut ledger = ledger_since(0);
        for number in 0..items {
            ledger.started(
                SessionId(number as u64),
                label("project", &format!("{}{number:05}", "s".repeat(100))),
            );
        }
        heartbeat_text(&ledger, &[], 900).unwrap()
    }

    #[test]
    fn a_message_over_the_limit_loses_heartbeat_items_from_the_end() {
        let heartbeat = crowded_heartbeat(1_000);
        assert!(heartbeat.chars().count() > PROMPT_LIMIT);

        let text = message_text(&[Queued::Heartbeat], Some(&heartbeat));

        assert!(text.chars().count() <= PROMPT_LIMIT);
        // The cut is as small as it can be: one more item would not fit.
        assert!(text.chars().count() > PROMPT_LIMIT - 200);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "[HEARTBEAT] last 15 min");
        let kept = lines.len() - 2;
        let last = lines[lines.len() - 1];
        assert_eq!(last, format!("- and {} more", 1_000 - kept));
        // What is kept is the head of the list, in order.
        assert!(lines[1].ends_with("00000"));
        assert!(lines[kept].ends_with(&format!("{:05}", kept - 1)));
    }

    #[test]
    fn a_message_within_the_limit_is_not_cut() {
        let heartbeat = crowded_heartbeat(10);

        let text = message_text(&[Queued::Heartbeat], Some(&heartbeat));

        assert_eq!(text, heartbeat);
        assert!(!text.contains("more"));
    }

    #[test]
    fn event_lines_are_never_cut() {
        let long = |number: usize| {
            event(&format!(
                "[EVENT] {}{number}: working -> idle",
                "e".repeat(600)
            ))
        };
        let events: Vec<Queued> = (0..90).map(long).collect();
        let heartbeat = crowded_heartbeat(50);

        let mut entries = events.clone();
        entries.push(Queued::Heartbeat);
        let text = message_text(&entries, Some(&heartbeat));

        for entry in &events {
            let Queued::Event(line) = entry else {
                unreachable!()
            };
            assert!(text.contains(line.as_str()), "{line}");
        }
        // The events alone are over the limit: the heartbeat is down to its header and the count.
        assert!(
            text.ends_with("[HEARTBEAT] last 15 min\n- and 50 more"),
            "{text}"
        );

        // The heartbeat first: the same.
        let mut entries = vec![Queued::Heartbeat];
        entries.extend(events.iter().cloned());
        let text = message_text(&entries, Some(&heartbeat));
        assert!(
            text.starts_with("[HEARTBEAT] last 15 min\n- and 50 more\n[EVENT]"),
            "{text}"
        );
        assert_eq!(text.matches("[EVENT]").count(), 90);
    }

    #[test]
    fn the_ledger_records_a_session_in_both_sections_and_resets_to_the_wall() {
        let mut ledger = ledger_since(10);
        assert!(ledger.is_empty(&[]));

        ledger.started(SessionId(3), label("api", "quick"));
        ledger.ended(SessionId(3), label("api", "quick"));

        assert_eq!(ledger.started.len(), 1);
        assert_eq!(ledger.ended.len(), 1);
        assert!(!ledger.is_empty(&[]));
        assert_eq!(
            heartbeat_text(&ledger, &[], 70).as_deref(),
            Some("[HEARTBEAT] last 1 min\n- started: api/quick\n- ended: api/quick")
        );

        ledger.reset(500);

        assert_eq!(ledger.since, 500);
        assert!(ledger.is_empty(&[]));
    }

    #[test]
    fn the_ledger_keeps_the_latest_label_of_a_session_and_is_not_empty_with_a_waiting_session() {
        let mut ledger = ledger_since(0);
        ledger.ended(SessionId(1), label("api", "before"));
        ledger.ended(SessionId(1), label("api", "after"));
        assert_eq!(ledger.ended.len(), 1);
        assert_eq!(ledger.ended[&SessionId(1)], label("api", "after"));

        ledger.reset(0);
        assert!(ledger.is_empty(&[]));
        assert!(!ledger.is_empty(&[(label("api", "w"), 0)]));
    }

    #[test]
    fn no_deadline_when_the_heartbeat_is_off() {
        let mut feed = MainFeed::new(1_000, &settings(true, 0));

        assert!(!feed.heartbeat_ready(1_000_000, minutes(0)));
        assert_eq!(feed.heartbeat_due, None);
    }

    #[test]
    fn the_heartbeat_is_due_at_the_deadline_and_the_next_one_counts_from_now() {
        let mut feed = MainFeed::new(1_000, &settings(true, 15));
        assert_eq!(feed.heartbeat_due, Some(1_900));

        assert!(!feed.heartbeat_ready(1_899, minutes(15)));
        assert_eq!(feed.heartbeat_due, Some(1_900));

        assert!(feed.heartbeat_ready(1_903, minutes(15)));
        // From now, not from the old deadline.
        assert_eq!(feed.heartbeat_due, Some(1_903 + 900));
        assert!(!feed.heartbeat_ready(1_904, minutes(15)));
    }

    #[test]
    fn a_wall_jump_over_many_intervals_gives_one_heartbeat() {
        let mut feed = MainFeed::new(1_000, &settings(true, 15));
        let after_sleep = 1_000 + 10 * 15 * 60 + 7;

        assert!(feed.heartbeat_ready(after_sleep, minutes(15)));
        assert!(!feed.heartbeat_ready(after_sleep + 1, minutes(15)));
        assert!(!feed.heartbeat_ready(after_sleep + 899, minutes(15)));
        assert!(feed.heartbeat_ready(after_sleep + 900, minutes(15)));
    }

    #[test]
    fn a_clock_set_back_moves_the_deadline_instead_of_stretching_it() {
        let mut feed = MainFeed::new(100_000, &settings(true, 15));
        assert_eq!(feed.heartbeat_due, Some(100_900));

        // The clock goes back a day: the deadline is one interval from the new now.
        assert!(!feed.heartbeat_ready(14_000, minutes(15)));
        assert_eq!(feed.heartbeat_due, Some(14_900));
        assert!(feed.heartbeat_ready(14_900, minutes(15)));
    }

    #[test]
    fn no_heartbeat_is_built_while_one_waits() {
        let mut feed = MainFeed::new(1_000, &settings(true, 15));
        feed.queue.push(Queued::Heartbeat);

        assert!(!feed.heartbeat_ready(5_000, minutes(15)));
        // The deadline stays passed: the next heartbeat is built as soon as the first is gone.
        assert_eq!(feed.heartbeat_due, Some(1_900));

        feed.queue.take_all();
        assert!(feed.heartbeat_ready(5_001, minutes(15)));
    }

    #[test]
    fn waiting_seen_counts_from_launch_for_a_session_found_waiting_then_from_first_sight() {
        let mut feed = MainFeed::new(500, &settings(true, 15));
        let at_launch = BTreeSet::from([SessionId(1)]);

        feed.observe_waiting(&[SessionId(1), SessionId(2)], &at_launch, 500, 2_000);

        assert_eq!(feed.waiting_seen[&SessionId(1)], 500);
        assert_eq!(feed.waiting_seen[&SessionId(2)], 2_000);

        // Seen again: the first second stays.
        feed.observe_waiting(&[SessionId(1), SessionId(2)], &BTreeSet::new(), 500, 3_000);
        assert_eq!(feed.waiting_seen[&SessionId(1)], 500);
        assert_eq!(feed.waiting_seen[&SessionId(2)], 2_000);
    }

    #[test]
    fn waiting_seen_forgets_a_session_that_is_no_longer_waiting() {
        let mut feed = MainFeed::new(500, &settings(true, 15));
        feed.observe_waiting(&[SessionId(1), SessionId(2)], &BTreeSet::new(), 500, 1_000);

        feed.observe_waiting(&[SessionId(2)], &BTreeSet::new(), 500, 1_100);

        assert_eq!(
            feed.waiting_seen.keys().copied().collect::<Vec<_>>(),
            [SessionId(2)]
        );
        // Waiting again later counts from the new sighting.
        feed.observe_waiting(&[SessionId(1), SessionId(2)], &BTreeSet::new(), 500, 1_200);
        assert_eq!(feed.waiting_seen[&SessionId(1)], 1_200);
        assert_eq!(feed.waiting_seen[&SessionId(2)], 1_000);
    }

    /// A feed with an event and a heartbeat in its queue, one started session in the ledger, and
    /// the deadline of `settings`.
    fn busy_feed(settings: &Settings) -> MainFeed {
        let mut feed = MainFeed::new(1_000, settings);
        feed.queue.push(event("[EVENT] api/a: working -> idle"));
        feed.queue.push(Queued::Heartbeat);
        feed.ledger.started(SessionId(1), label("api", "a"));
        feed
    }

    #[test]
    fn events_on_to_off_drops_the_event_lines_only() {
        let old = settings(true, 15);
        let mut feed = busy_feed(&old);

        feed.settings_changed(&old, &settings(false, 15), 2_000);

        assert_eq!(feed.queue.take_all(), [Queued::Heartbeat]);
        assert_eq!(feed.heartbeat_due, Some(1_000 + 900));
        assert_eq!(feed.ledger.since, 1_000);
        assert_eq!(feed.ledger.started.len(), 1);
    }

    #[test]
    fn minutes_to_zero_drops_the_heartbeat_and_clears_the_deadline() {
        let old = settings(true, 15);
        let mut feed = busy_feed(&old);

        feed.settings_changed(&old, &settings(true, 0), 2_000);

        assert_eq!(
            feed.queue.take_all(),
            [event("[EVENT] api/a: working -> idle")]
        );
        assert_eq!(feed.heartbeat_due, None);
    }

    #[test]
    fn minutes_from_zero_restart_the_deadline_and_the_ledger() {
        let old = settings(true, 0);
        let mut feed = busy_feed(&old);
        assert_eq!(feed.heartbeat_due, None);

        feed.settings_changed(&old, &settings(true, 15), 5_000);

        assert_eq!(feed.heartbeat_due, Some(5_000 + 900));
        assert_eq!(feed.ledger.since, 5_000);
        assert!(feed.ledger.started.is_empty());
        assert!(feed.ledger.ended.is_empty());
    }

    #[test]
    fn events_off_to_on_restart_the_deadline_and_the_ledger() {
        let old = settings(false, 15);
        let mut feed = busy_feed(&old);

        feed.settings_changed(&old, &settings(true, 15), 5_000);

        assert_eq!(feed.heartbeat_due, Some(5_000 + 900));
        assert_eq!(feed.ledger.since, 5_000);
        assert!(feed.ledger.started.is_empty());
    }

    #[test]
    fn a_new_interval_moves_the_deadline_and_keeps_the_ledger() {
        let old = settings(true, 15);
        let mut feed = busy_feed(&old);

        feed.settings_changed(&old, &settings(true, 5), 2_000);

        assert_eq!(feed.heartbeat_due, Some(2_000 + 300));
        assert_eq!(feed.ledger.since, 1_000);
        assert_eq!(feed.ledger.started.len(), 1);
        assert_eq!(feed.queue.len(), 2);
    }

    #[test]
    fn a_settings_change_that_touches_neither_setting_changes_nothing() {
        let old = settings(true, 15);
        let mut feed = busy_feed(&old);
        let before = feed.clone();

        let other = Settings {
            bell_enabled: !old.bell_enabled,
            ..settings(true, 15)
        };
        feed.settings_changed(&old, &other, 9_000);

        assert_eq!(feed, before);
    }

    // ---- has_need_cue (US4, data-model.md §7) ----

    #[test]
    fn has_need_cue_is_case_sensitive_and_ignores_leading_blanks() {
        for line in [
            "NEED: approve the migration?",
            "NEED:",
            "  NEED: indented",
            "\tNEED: tab",
            "NEED:no space",
        ] {
            assert!(has_need_cue(line), "{line:?}");
        }
        for line in [
            "need: lower",
            "Need: mixed",
            "NEEDED",
            "NEED",
            "NEED :",
            "I NEED: x",
            "- NEED: bullet",
            "",
        ] {
            assert!(!has_need_cue(line), "{line:?}");
        }
    }
}
