//! The main session feed in the main screen (feature 024): events, delivery gate, heartbeat and cue.
//! The scenarios and their test names are listed in quickstart.md §4.

// The scan of `tests/architecture.rs` cuts a file at its first `#[cfg(test)]`: everything below is
// test code.
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    use crate::activity::{Entry, MemoryLog};
    use crate::adapters::{AgentTool, Classification, ScriptedTool};
    use crate::main_feed::MainFeed;
    use crate::main_session::MainSession;
    use crate::process::RecordingSignals;
    use crate::projects::probe::fake::ScriptedProbe;
    use crate::session_host::fake::{ScriptedClient, ScriptedHost, listing_named};
    use crate::settings::HeartbeatMinutes;
    use crate::ui::terminal::RecordingBell;
    use crate::ui::testing::{
        FeedTime, MemorySink, NOW_SECONDS, RecordingScreen, app, install_tools, send_failure,
        sent_to_main, services_full, sessions, unassigned_rows, with_main_session,
    };
    use crate::ui::*;

    /// The time of the first tick, and the time between polls (the default poll interval, so a
    /// stop that is waiting for its agent stays inside its grace for a few polls).
    const FIRST: Duration = Duration::from_secs(1);
    const POLL: Duration = Duration::from_secs(1);
    const MAIN_PID: u32 = 4242;

    struct Rig {
        app: App,
        services: Services,
        host: ScriptedHost,
        signals: RecordingSignals,
        log: MemoryLog,
        /// The poll timer and the wall clock, moved together by [`Rig::poll`].
        time: FeedTime,
        /// Keeps the folder of the main session alive.
        _root: tempfile::TempDir,
        /// Keeps the folder of the installed tools alive once a session is started.
        bin: Option<tempfile::TempDir>,
    }

    impl Rig {
        /// The project `api` with one session per `(id, name, status)` row, in order, and a main
        /// session that shows Idle with its pane alive. The first tick is done, so every later
        /// [`Rig::poll`] is a poll.
        fn new(rows: &[(u64, &str, SessionStatus)]) -> Self {
            let host = ScriptedHost::new();
            let signals = RecordingSignals::new();
            let log = MemoryLog::default();
            let time = FeedTime::new();
            let mut services = services_full(
                MemorySink::default(),
                ScriptedProbe::ok("/work/api"),
                host.clone(),
                signals.clone(),
                time.timer.clone(),
            );
            services.clock = Box::new(time.clock.clone());
            services.activity = Box::new(log.clone());
            let mut app = app();
            // The events alone, as before the heartbeat: [`Rig::with_heartbeat`] turns it on.
            app.settings.heartbeat_minutes = heartbeat_minutes(0);
            let root = with_main_session(&mut app, &mut services);
            app.projects = app
                .projects
                .with_added("/work/api", true)
                .expect("a project that is not registered yet");
            let project = app.projects.projects[0].id.0;
            let rows: Vec<_> = rows
                .iter()
                .map(|&(id, name, status)| (id, project, name, status))
                .collect();
            app.sessions = sessions(&rows);
            app.main = Some(MainSession {
                status: SessionStatus::Idle,
                status_since: Some(NOW_SECONDS),
                ..MainSession::starting(ToolId::ClaudeCode, NOW_SECONDS)
            });
            host.set_screen(&Handle::main(), &["idle"]);
            let mut rig = Self {
                app,
                services,
                host,
                signals,
                log,
                time,
                _root: root,
                bin: None,
            };
            let ids: Vec<_> = rows.iter().map(|row| (row.0, false)).collect();
            rig.panes(&ids);
            rig.time.advance(FIRST);
            rig.app.tick(FIRST, &mut rig.services);
            rig
        }

        /// [`Rig::new`] with a heartbeat every `minutes`, the first one due `minutes` after the
        /// first tick, as for a manager that launched then.
        fn with_heartbeat(rows: &[(u64, &str, SessionStatus)], minutes: u16) -> Self {
            let mut rig = Self::new(rows);
            rig.relaunch_feed(minutes);
            rig
        }

        /// A feed that starts now with a heartbeat every `minutes`: the state of a manager that
        /// launched at this wall second.
        fn relaunch_feed(&mut self, minutes: u16) {
            self.app.settings.heartbeat_minutes = heartbeat_minutes(minutes);
            self.app.launched_at = self.wall();
            self.app.feed = MainFeed::new(self.wall(), &self.app.settings);
        }

        /// The wall second the clock shows.
        fn wall(&self) -> u64 {
            self.time.wall()
        }

        /// Without a main session: no row, no pane.
        fn without_main(rows: &[(u64, &str, SessionStatus)]) -> Self {
            let mut rig = Self::new(rows);
            rig.app.main = None;
            rig
        }

        /// The panes the host lists from the next poll on: the main session alive, and each
        /// `(session id, dead)`.
        fn panes(&self, sessions: &[(u64, bool)]) {
            self.panes_and(sessions, &[]);
        }

        /// [`Rig::panes`] with `others` as panes of the host that no record owns.
        fn panes_and(&self, sessions: &[(u64, bool)], others: &[(&str, u32, bool)]) {
            let names: Vec<(String, u32, bool)> = sessions
                .iter()
                .map(|&(id, dead)| {
                    (
                        Handle::of(SessionId(id)).as_str().to_string(),
                        10 + id as u32,
                        dead,
                    )
                })
                .collect();
            let main = Handle::main();
            let mut panes: Vec<(&str, u32, bool, Option<u64>)> =
                vec![(main.as_str(), MAIN_PID, false, None)];
            panes.extend(
                names
                    .iter()
                    .map(|(name, pid, dead)| (name.as_str(), *pid, *dead, None)),
            );
            panes.extend(
                others
                    .iter()
                    .map(|&(name, pid, dead)| (name, pid, dead, None)),
            );
            self.host.script_liveness([listing_named(&panes)]);
        }

        /// The screen of session `id` from the next capture on: a first row of the scripted tool.
        fn screen(&self, id: u64, row: &str) {
            self.host.set_screen(&Handle::of(SessionId(id)), &[row]);
        }

        fn poll(&mut self, times: u32) {
            for _ in 0..times {
                self.time.advance(POLL);
                self.app.tick(self.time.timer.now(), &mut self.services);
            }
        }

        fn sent(&self) -> Vec<String> {
            sent_to_main(&self.host)
        }

        /// Polls until session `id` shows `status` (at most 10 polls), with its screen scripted
        /// as `row`.
        fn session_shows(&mut self, id: u64, row: &str, status: SessionStatus) {
            self.screen(id, row);
            for _ in 0..10 {
                if self.status_of(id) == status {
                    return;
                }
                self.poll(1);
            }
            assert_eq!(self.status_of(id), status, "session {id} after 10 polls");
        }

        /// Polls until Main shows `status` (at most 10 polls), with its screen scripted as `row`.
        fn main_shows(&mut self, row: &str, status: SessionStatus) {
            self.host.set_screen(&Handle::main(), &[row]);
            for _ in 0..10 {
                if self.app.main.map(|main| main.status) == Some(status) {
                    return;
                }
                self.poll(1);
            }
            assert_eq!(self.app.main.map(|main| main.status), Some(status));
        }

        /// Main is shown with the given pane state from the next poll on.
        fn main_pane(&self, ids: &[(u64, bool)], main_dead: bool) {
            let names: Vec<(String, u32, bool)> = ids
                .iter()
                .map(|&(id, dead)| {
                    (
                        Handle::of(SessionId(id)).as_str().to_string(),
                        10 + id as u32,
                        dead,
                    )
                })
                .collect();
            let main = Handle::main();
            let mut panes: Vec<(&str, u32, bool, Option<u64>)> =
                vec![(main.as_str(), MAIN_PID, main_dead, None)];
            panes.extend(
                names
                    .iter()
                    .map(|(name, pid, dead)| (name.as_str(), *pid, *dead, None)),
            );
            self.host.script_liveness([listing_named(&panes)]);
        }

        /// Sessions `ids` go from Working to Waiting, one after the other, and the lines wait.
        fn working_then_waiting(&mut self, ids: &[u64]) {
            for &id in ids {
                self.session_shows(id, "working", Working);
            }
            for &id in ids {
                self.session_shows(id, "waiting", Waiting);
            }
        }

        fn status_of(&self, id: u64) -> SessionStatus {
            self.app
                .sessions
                .get(SessionId(id))
                .expect("the session")
                .status
        }

        /// Puts the settings of `change` in force the way the settings screen does.
        fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
            let mut next = self.app.settings;
            change(&mut next);
            self.app.apply_settings_for_test(&self.services, next);
        }

        /// The messages sent to Main that hold a heartbeat.
        fn heartbeats(&self) -> Vec<String> {
            self.sent()
                .into_iter()
                .filter(|message| message.contains("[HEARTBEAT]"))
                .collect()
        }

        /// The panes the host lists from the next poll on: Main and every session of the list,
        /// alive, but for the ids of `dead`.
        fn panes_but(&self, dead: &[u64]) {
            let ids: Vec<(u64, bool)> = self
                .app
                .sessions
                .sessions
                .iter()
                .map(|session| (session.id.0, dead.contains(&session.id.0)))
                .collect();
            self.panes(&ids);
        }

        /// Starts a session of project `api` called `name`, the way the screen (`Origin::Screen`)
        /// or `ctl spawn` (`Origin::Control`) does, and lists its pane as alive.
        fn start(&mut self, name: &str, origin: Origin) -> SessionId {
            if self.bin.is_none() {
                self.bin = Some(install_tools(&mut self.services, &["claude"]));
            }
            let project = self.app.projects.projects[0].clone();
            let spec = StartSpec {
                tool: ToolId::ClaudeCode,
                isolated: false,
                prompt: None,
            };
            let id = self
                .app
                .start_session(spec, &project, name, origin, &mut self.services)
                .unwrap_or_else(|_| panic!("the start of {name}"));
            self.panes_but(&[]);
            id
        }
    }

    use SessionStatus::{Exited, Idle, Starting, Waiting, Working};

    fn heartbeat_minutes(minutes: u16) -> HeartbeatMinutes {
        HeartbeatMinutes::parse(&minutes.to_string()).expect("minutes from 0 to 1440")
    }

    // ---- events (T015, EH-02, EH-05, EH-22) ----

    #[test]
    fn working_to_waiting_sends_one_event() {
        let mut rig = Rig::new(&[(1, "fix-login", Working)]);
        rig.screen(1, "working");
        rig.poll(3);
        assert!(rig.sent().is_empty());

        rig.screen(1, "waiting");
        rig.poll(2);

        assert_eq!(rig.status_of(1), Waiting);
        assert_eq!(rig.sent(), ["[EVENT] api/fix-login: working -> waiting"]);
        assert!(rig.app.feed.queue.is_empty());
        // Nothing else follows, however long Main stays Idle.
        rig.poll(10);
        assert_eq!(rig.sent().len(), 1);
        assert_eq!(rig.host.sent().len(), 1);
    }

    #[test]
    fn working_to_idle_and_exited_send_events() {
        let mut rig = Rig::new(&[(1, "one", Working), (2, "two", Working)]);
        rig.screen(1, "working");
        rig.screen(2, "working");
        rig.poll(3);
        assert!(rig.sent().is_empty());

        // Session 1 holds Idle at the second poll; the pane of session 2 ends at the same poll.
        // The ended row is found first, and the line of the first row still comes first.
        rig.screen(1, "idle");
        rig.poll(1);
        rig.panes(&[(1, false), (2, true)]);
        rig.poll(1);

        assert_eq!(rig.status_of(1), Idle);
        assert_eq!(rig.status_of(2), Exited);
        assert_eq!(
            rig.sent(),
            ["[EVENT] api/one: working -> idle\n[EVENT] api/two: working -> exited"]
        );
        assert_eq!(rig.host.sent().len(), 1);
    }

    #[test]
    fn other_changes_give_no_event() {
        let mut rig = Rig::new(&[
            (1, "to-working", Idle),
            (2, "from-waiting", Waiting),
            (3, "from-idle", Idle),
            (4, "from-starting", Starting),
        ]);
        rig.screen(1, "working");
        rig.screen(2, "idle");
        rig.screen(3, "waiting");
        rig.screen(4, "idle");

        rig.poll(6);

        assert_eq!(rig.status_of(1), Working);
        assert_eq!(rig.status_of(2), Idle);
        assert_eq!(rig.status_of(3), Waiting);
        assert_eq!(rig.status_of(4), Idle);
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn main_change_gives_no_event() {
        let mut rig = Rig::new(&[]);
        rig.app.main.as_mut().expect("Main").status = Working;

        // Working to Idle of Main, then Idle to Waiting, then Waiting to Idle.
        rig.poll(4);
        assert_eq!(rig.app.main.expect("Main").status, Idle);
        rig.host.set_screen(&Handle::main(), &["waiting"]);
        rig.poll(4);
        assert_eq!(rig.app.main.expect("Main").status, Waiting);

        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn unassigned_gives_no_event() {
        let mut rig = Rig::new(&[]);
        rig.app.unassigned = unassigned_rows(&[("stray", 11, false)]);
        rig.panes_and(&[], &[("stray", 11, false)]);
        rig.poll(2);
        // The agent of the row ends: Working to Exited.
        rig.panes_and(&[], &[("stray", 11, true)]);
        rig.poll(2);

        let row = rig.app.unassigned.get(&Handle::listed("stray"));
        assert_eq!(row.map(|row| row.status), Some(Exited));
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn stop_and_delete_give_no_event() {
        let mut rig = Rig::new(&[
            (1, "stopped", Working),
            (2, "gone", Working),
            (3, "deleted", Working),
        ]);
        for id in 1..=3 {
            rig.screen(id, "working");
        }
        rig.poll(3);

        // A Stop that finds the pane ended (`begin_stop` marks it Exited itself), a Stop that
        // the poll finds ended, and a Delete that the poll finds ended; the screen of the second
        // one shows Idle meanwhile.
        rig.panes(&[(1, true), (2, false), (3, false)]);
        rig.app
            .begin_stop(SessionId(1), &mut rig.services)
            .expect("the stop of an ended pane");
        assert_eq!(rig.status_of(1), Exited);
        rig.app
            .begin_stop(SessionId(2), &mut rig.services)
            .expect("the stop of a live pane");
        let intent = DeleteIntent {
            choice: DeleteChoice::Delete,
            told_changed: 0,
            told_unmerged: 0,
        };
        rig.app
            .delete_confirmed(SessionId(3), intent, &mut rig.services);
        assert!(!rig.signals.calls().is_empty());
        rig.screen(2, "idle");
        rig.screen(3, "waiting");
        rig.poll(2);
        rig.panes(&[(1, true), (2, true), (3, true)]);
        rig.poll(3);

        assert_eq!(rig.status_of(2), Exited);
        assert!(rig.app.sessions.get(SessionId(3)).is_none());
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn launch_baseline_gives_no_event() {
        let mut rig = Rig::new(&[(1, "found", Working)]);
        // The record said Working when the manager started; the first screen says Idle.
        rig.app.found_at_launch = std::collections::BTreeSet::from([SessionId(1)]);
        rig.screen(1, "idle");

        rig.poll(4);

        assert_eq!(rig.status_of(1), Idle);
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn no_main_queues_nothing() {
        let mut rig = Rig::without_main(&[(1, "one", Working)]);
        rig.screen(1, "working");
        rig.poll(3);

        rig.screen(1, "waiting");
        rig.poll(4);

        assert_eq!(rig.status_of(1), Waiting);
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
        assert!(rig.app.notices.is_empty(), "{:?}", rig.app.notices);
    }

    #[test]
    fn shell_special_name_is_sent_verbatim() {
        let name = "$(touch x); \"'";
        let mut rig = Rig::new(&[(1, name, Working)]);
        rig.screen(1, "working");
        rig.poll(3);

        rig.screen(1, "waiting");
        rig.poll(2);

        assert_eq!(
            rig.sent(),
            [format!("[EVENT] api/{name}: working -> waiting")]
        );
    }

    #[test]
    fn no_activity_entries() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.screen(1, "working");
        rig.poll(3);
        rig.screen(1, "waiting");
        rig.poll(2);
        assert_eq!(rig.sent().len(), 1);

        // The one change of the row is in the log, and nothing about the event, its delivery or
        // the queue.
        let entries = rig.log.entries();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert!(matches!(
            entries[0].1,
            Entry::StatusChanged {
                from: Working,
                to: Waiting,
                ..
            }
        ));
    }

    // ---- delivery holds (T019, EH-06 to EH-08, contracts/delivery.md) ----

    const THREE: [(u64, &str, SessionStatus); 3] = [
        (1, "one", Working),
        (2, "two", Working),
        (3, "three", Working),
    ];
    const THREE_LINES: &str = "[EVENT] api/one: working -> waiting\n\
        [EVENT] api/two: working -> waiting\n\
        [EVENT] api/three: working -> waiting";

    /// Three sessions that show Working, with the screens set and the polls done.
    fn three_working() -> Rig {
        let mut rig = Rig::new(&THREE);
        for id in 1..=3 {
            rig.screen(id, "working");
        }
        rig.poll(3);
        assert!(rig.sent().is_empty());
        rig
    }

    #[test]
    fn attached_holds_then_one_message() {
        let mut rig = three_working();
        for id in 1..=3 {
            rig.screen(id, "waiting");
        }
        rig.host.push_attach(Ok(ScriptedClient::after(60)));
        let screen = RecordingScreen::over(&rig.host);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 8)).expect("a terminal");

        perform(
            Effect::AttachMain,
            &mut rig.app,
            &mut rig.services,
            &mut terminal,
            &screen,
        )
        .expect("the attach to Main");

        // The attached loop saw the three changes and typed nothing; the flag is down again.
        assert!(!rig.app.main_attached);
        assert_eq!(rig.status_of(1), Waiting);
        assert_eq!(rig.status_of(2), Waiting);
        assert_eq!(rig.status_of(3), Waiting);
        assert_eq!(rig.app.feed.queue.len(), 3);
        assert!(rig.host.sent().is_empty());

        // The next poll after the detach sends the three lines as one message, in row order.
        rig.poll(1);
        assert_eq!(rig.sent(), [THREE_LINES]);
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn working_main_holds() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.main_shows("working", Working);
        rig.working_then_waiting(&[1]);
        rig.poll(5);
        assert_eq!(rig.app.feed.queue.len(), 1);
        assert!(rig.host.sent().is_empty());

        rig.main_shows("idle", Idle);
        rig.poll(1);

        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
    }

    #[test]
    fn starting_and_exited_hold() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.session_shows(1, "working", Working);

        // Starting: the screen says nothing the tool knows yet.
        rig.app.main = Some(MainSession::starting(ToolId::ClaudeCode, NOW_SECONDS));
        rig.host.set_screen(&Handle::main(), &["undecidable"]);
        rig.session_shows(1, "waiting", Waiting);
        rig.poll(3);
        assert_eq!(rig.app.main.map(|main| main.status), Some(Starting));
        assert_eq!(rig.app.feed.queue.len(), 1);
        assert!(rig.host.sent().is_empty());

        // Exited: the pane of Main ends.
        rig.main_pane(&[(1, false)], true);
        rig.poll(3);
        assert_eq!(rig.app.main.map(|main| main.status), Some(Exited));
        assert_eq!(rig.app.feed.queue.len(), 1);
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn pane_not_alive_holds() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.session_shows(1, "working", Working);
        // Main still shows Idle, but its pane is gone from the host listing.
        rig.host.script_liveness([listing_named(&[(
            Handle::of(SessionId(1)).as_str(),
            11,
            false,
            None,
        )])]);

        rig.session_shows(1, "waiting", Waiting);
        rig.poll(3);

        assert!(rig.host.sent().is_empty());
        assert_eq!(rig.app.feed.queue.len(), 1);
    }

    #[test]
    fn three_changes_one_poll_row_order() {
        let mut rig = three_working();
        // The screens change in reverse; the three lines come in list row order, as one message.
        for id in [3, 2, 1] {
            rig.screen(id, "waiting");
        }
        rig.poll(2);

        assert_eq!(rig.sent(), [THREE_LINES]);
        assert_eq!(rig.host.sent().len(), 1);
    }

    #[test]
    fn no_second_message_on_stale_idle() {
        let mut rig = Rig::new(&[(1, "one", Working), (2, "two", Working)]);
        rig.working_then_waiting(&[1]);
        rig.poll(1);
        assert_eq!(rig.sent().len(), 1);

        // Main still shows Idle: it never showed anything else since the message. A new line
        // waits, however many polls pass inside the 60 s.
        rig.working_then_waiting(&[2]);
        rig.poll(20);

        assert_eq!(rig.sent().len(), 1);
        assert_eq!(rig.app.feed.queue.len(), 1);
    }

    #[test]
    fn sixty_seconds_reopen() {
        let mut rig = Rig::new(&[(1, "one", Working), (2, "two", Working)]);
        rig.working_then_waiting(&[1]);
        rig.poll(1);
        assert_eq!(rig.sent().len(), 1);
        rig.working_then_waiting(&[2]);
        rig.poll(20);
        assert_eq!(rig.sent().len(), 1);

        rig.poll(60);

        assert_eq!(
            rig.sent(),
            [
                "[EVENT] api/one: working -> waiting",
                "[EVENT] api/two: working -> waiting"
            ]
        );
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn send_failure_keeps_lines_and_retries_silently() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.session_shows(1, "working", Working);
        rig.host.push_send(Err(send_failure("pane is dead")));

        rig.session_shows(1, "waiting", Waiting);

        // The send at the poll that showed Waiting failed: lines kept, gate open, nothing said anywhere.
        assert!(rig.host.sent().is_empty());
        assert_eq!(rig.app.feed.queue.len(), 1);
        assert_eq!(rig.app.feed.gate.closed_at, None);
        assert!(rig.app.notices.is_empty(), "{:?}", rig.app.notices);
        // Only the status change of the row is in the log, as without a failure.
        assert_eq!(rig.log.entries().len(), 1, "{:?}", rig.log.entries());

        // The next poll sends the same line.
        rig.poll(1);
        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.app.notices.is_empty());
    }

    #[test]
    fn queue_holds_100_after_1000_changes_while_main_is_busy() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.main_shows("working", Working);
        rig.session_shows(1, "working", Working);
        for _ in 0..1000 {
            rig.session_shows(1, "waiting", Waiting);
            rig.session_shows(1, "working", Working);
        }

        assert_eq!(rig.app.feed.queue.len(), 100);
        assert!(rig.host.sent().is_empty());

        rig.main_shows("idle", Idle);
        rig.poll(1);

        let sent = rig.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].lines().count(), 100);
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn closing_the_manager_loses_the_queue() {
        let mut rig = Rig::new(&[(1, "one", Working)]);
        rig.main_shows("working", Working);
        rig.working_then_waiting(&[1]);
        assert_eq!(rig.app.feed.queue.len(), 1);

        // A new manager over the same host and the same records: nothing is replayed.
        let mut next = app();
        next.settings = rig.app.settings;
        next.projects = rig.app.projects.clone();
        next.sessions = rig.app.sessions.clone();
        next.main = rig.app.main;
        rig.app = next;
        rig.main_shows("idle", Idle);
        rig.poll(5);

        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
    }

    // ---- the heartbeat (T023, EH-09 to EH-12) ----

    #[test]
    fn heartbeat_lists_started_and_waiting() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Working)], 15);
        let launch = rig.wall();
        rig.session_shows(1, "working", Working);
        rig.poll(150);
        rig.session_shows(1, "waiting", Waiting);
        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
        rig.start("fresh", Origin::Screen);

        rig.poll(900);

        assert_eq!(
            rig.sent(),
            [
                "[EVENT] api/one: working -> waiting".to_string(),
                "[HEARTBEAT] last 15 min\n- started: api/fresh\n- waiting: api/one for 12 min"
                    .to_string()
            ]
        );
        // The window starts again and the next heartbeat is one interval away.
        assert!(rig.app.feed.ledger.started.is_empty());
        assert_eq!(rig.app.feed.ledger.since, launch + 900);
        assert_eq!(rig.app.feed.heartbeat_due, Some(launch + 1_800));
    }

    #[test]
    fn empty_interval_sends_nothing() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Working), (2, "two", Idle)], 15);
        rig.screen(1, "working");
        rig.screen(2, "idle");

        rig.poll(2_000);

        assert!(rig.host.sent().is_empty());
        assert!(rig.app.feed.queue.is_empty());
        // The deadline went on, so the check is not made at every poll.
        let due = rig.app.feed.heartbeat_due.expect("a deadline");
        assert!(due > rig.wall() && due <= rig.wall() + 900);
    }

    #[test]
    fn held_heartbeat_folds() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Working)], 15);
        rig.main_shows("working", Working);
        rig.session_shows(1, "working", Working);
        rig.session_shows(1, "waiting", Waiting);

        rig.poll(900);

        // Main is busy: the event line and the marker wait.
        assert!(rig.host.sent().is_empty());
        assert!(rig.app.feed.queue.has_heartbeat());
        assert_eq!(rig.app.feed.queue.len(), 2);

        rig.main_shows("idle", Idle);
        rig.poll(1);

        let seen = rig.app.feed.waiting_seen[&SessionId(1)];
        let minutes = (rig.wall() - seen) / 60;
        assert_eq!(
            rig.sent(),
            [format!(
                "[EVENT] api/one: working -> waiting\n[HEARTBEAT] last 15 min\n- waiting: api/one for {minutes} min"
            )]
        );
        assert_eq!(rig.host.sent().len(), 1);
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn held_heartbeat_rebuilt() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Waiting)], 15);
        rig.main_shows("working", Working);
        rig.screen(1, "waiting");
        rig.poll(900);
        assert!(rig.app.feed.queue.has_heartbeat());

        // While Main is busy the session goes back to work and another one starts: the text is
        // built from what is true when it is typed.
        rig.session_shows(1, "working", Working);
        rig.start("fresh", Origin::Control);
        rig.main_shows("idle", Idle);
        rig.poll(1);

        assert_eq!(
            rig.sent(),
            ["[HEARTBEAT] last 15 min\n- started: api/fresh"]
        );
    }

    #[test]
    fn held_heartbeat_that_became_empty_is_removed_without_sending() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Waiting)], 15);
        rig.main_shows("working", Working);
        rig.screen(1, "waiting");
        rig.poll(900);
        assert!(rig.app.feed.queue.has_heartbeat());

        // The only thing to report is gone before Main is ready.
        rig.session_shows(1, "working", Working);
        rig.main_shows("idle", Idle);
        rig.poll(3);

        assert!(rig.host.sent().is_empty());
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn sleep_gives_one_heartbeat() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Idle)], 15);
        rig.start("fresh", Origin::Screen);
        rig.poll(2);

        // The machine sleeps for ten intervals: only the wall clock sees it.
        rig.time.clock.advance(Duration::from_secs(10 * 15 * 60));
        rig.poll(3);

        assert_eq!(
            rig.heartbeats(),
            ["[HEARTBEAT] last 150 min\n- started: api/fresh"]
        );

        // Nothing more for a whole interval after it.
        rig.poll(800);
        assert_eq!(rig.heartbeats().len(), 1);
        assert!(rig.app.feed.queue.is_empty());
    }

    #[test]
    fn first_heartbeat_after_relaunch() {
        let mut rig = Rig::new(&[(1, "old", Idle)]);
        rig.poll(1_000);

        // A new manager over the same records: its window starts at its launch.
        let (settings, projects, sessions, main) = (
            rig.app.settings,
            rig.app.projects.clone(),
            rig.app.sessions.clone(),
            rig.app.main,
        );
        rig.app = app();
        rig.app.settings = settings;
        rig.app.projects = projects;
        rig.app.sessions = sessions;
        rig.app.main = main;
        rig.relaunch_feed(15);
        rig.poll(300);
        rig.start("new", Origin::Screen);
        rig.poll(1);
        assert!(rig.host.sent().is_empty());

        rig.poll(700);

        assert_eq!(rig.sent(), ["[HEARTBEAT] last 15 min\n- started: api/new"]);
    }

    #[test]
    fn started_and_ended_in_one_window() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Idle)], 15);
        let quick = rig.start("quick", Origin::Screen);
        rig.poll(5);

        rig.panes_but(&[quick.0]);
        rig.poll(5);
        assert_eq!(rig.status_of(quick.0), Exited);
        rig.poll(900);

        assert_eq!(
            rig.sent(),
            ["[HEARTBEAT] last 15 min\n- started: api/quick\n- ended: api/quick"]
        );
    }

    #[test]
    fn stop_counts_as_ended() {
        let mut rig = Rig::with_heartbeat(&[(1, "stopped", Working), (2, "deleted", Working)], 15);
        rig.screen(1, "working");
        rig.screen(2, "working");
        rig.poll(3);

        rig.app
            .begin_stop(SessionId(1), &mut rig.services)
            .expect("the stop of a live pane");
        let intent = DeleteIntent {
            choice: DeleteChoice::Delete,
            told_changed: 0,
            told_unmerged: 0,
        };
        rig.app
            .delete_confirmed(SessionId(2), intent, &mut rig.services);
        rig.panes(&[(1, true), (2, true)]);
        rig.poll(5);
        assert_eq!(rig.status_of(1), Exited);
        assert!(rig.app.sessions.get(SessionId(2)).is_none());
        // Neither gave an event line.
        assert!(rig.host.sent().is_empty());

        rig.poll(900);

        // The deleted session keeps the name it had before it was removed.
        assert_eq!(
            rig.sent(),
            ["[HEARTBEAT] last 15 min\n- ended: api/stopped\n- ended: api/deleted"]
        );
    }

    #[test]
    fn heartbeat_skips_main_and_unassigned() {
        let mut rig = Rig::with_heartbeat(&[], 15);
        // Main works and rests, and a pane that no record owns shows up and dies.
        rig.main_shows("working", Working);
        rig.main_shows("idle", Idle);
        rig.panes_and(&[], &[("stray", 77, false)]);
        rig.poll(5);
        rig.panes_and(&[], &[("stray", 77, true)]);
        rig.poll(5);

        rig.poll(2_000);

        assert!(rig.host.sent().is_empty());
        assert!(rig.app.feed.ledger.started.is_empty());
        assert!(rig.app.feed.ledger.ended.is_empty());
        assert!(rig.app.feed.waiting_seen.is_empty());
    }

    #[test]
    fn waiting_at_launch_counts_from_launch() {
        let mut rig = Rig::new(&[(1, "one", Waiting)]);
        let launched = rig.wall();
        // The manager was closed for an hour while the session waited.
        rig.app
            .sessions
            .sessions
            .iter_mut()
            .for_each(|session| session.status_since = Some(launched - 3_600));
        rig.relaunch_feed(15);
        rig.app.found_at_launch = std::collections::BTreeSet::from([SessionId(1)]);
        rig.screen(1, "waiting");

        rig.poll(1);

        assert_eq!(rig.app.feed.waiting_seen[&SessionId(1)], launched);
        rig.poll(899);
        assert_eq!(
            rig.sent(),
            ["[HEARTBEAT] last 15 min\n- waiting: api/one for 15 min"]
        );
    }

    #[test]
    fn started_by_ctl_spawn_counts() {
        let mut rig = Rig::with_heartbeat(&[], 15);

        let spawned = rig.start("by-ctl", Origin::Control);
        let typed = rig.start("by-screen", Origin::Screen);

        assert_eq!(rig.app.feed.ledger.started.len(), 2);
        assert_eq!(
            rig.app.feed.ledger.started[&spawned].to_string(),
            "api/by-ctl"
        );
        rig.poll(900);
        assert_eq!(
            rig.sent(),
            ["[HEARTBEAT] last 15 min\n- started: api/by-ctl\n- started: api/by-screen"]
        );
        assert!(spawned < typed);
    }

    // ---- the settings take effect at once (T026b, EH-16, C-12, C-28) ----

    /// A rig whose Main is busy, with one event line and a heartbeat waiting for it: session 1
    /// went Working to Waiting, and the heartbeat has the session waiting to report.
    fn busy_with_both() -> Rig {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Working)], 15);
        rig.main_shows("working", Working);
        rig.session_shows(1, "working", Working);
        rig.session_shows(1, "waiting", Waiting);
        rig.poll(900);
        assert_eq!(rig.app.feed.queue.len(), 2);
        assert!(rig.app.feed.queue.has_heartbeat());
        rig
    }

    #[test]
    fn events_off_keeps_heartbeat() {
        let mut rig = busy_with_both();

        rig.change_settings(|settings| settings.main_events = false);
        rig.poll(1);
        rig.main_shows("idle", Idle);
        rig.poll(1);

        let sent = rig.sent();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].starts_with("[HEARTBEAT] last "), "{}", sent[0]);
        assert!(!sent[0].contains("[EVENT]"));
        assert!(sent[0].contains("- waiting: api/one for "));
    }

    #[test]
    fn heartbeat_zero_keeps_events() {
        let mut rig = busy_with_both();

        rig.change_settings(|settings| settings.heartbeat_minutes = heartbeat_minutes(0));
        assert!(!rig.app.feed.queue.has_heartbeat());
        assert_eq!(rig.app.feed.heartbeat_due, None);
        rig.main_shows("idle", Idle);
        rig.poll(1);

        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
        // No heartbeat is due for as long as it stays off.
        rig.poll(2_000);
        assert_eq!(rig.sent().len(), 1);
    }

    #[test]
    fn both_off_sends_nothing() {
        let mut rig = busy_with_both();

        rig.change_settings(|settings| {
            settings.main_events = false;
            settings.heartbeat_minutes = heartbeat_minutes(0);
        });
        rig.main_shows("idle", Idle);
        rig.poll(2_000);

        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
        // Changes that happen with both off are not queued either.
        rig.session_shows(1, "working", Working);
        rig.session_shows(1, "idle", Idle);
        rig.poll(2);
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn interval_change_applies_at_once() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Idle)], 15);
        rig.start("fresh", Origin::Screen);
        rig.poll(60);
        let changed_at = rig.wall();

        rig.change_settings(|settings| settings.heartbeat_minutes = heartbeat_minutes(5));
        assert_eq!(rig.app.feed.heartbeat_due, Some(changed_at + 300));
        rig.poll(299);
        assert!(rig.host.sent().is_empty());
        rig.poll(1);

        // The window is the same one: the ledger was kept, and it began at the launch.
        assert_eq!(rig.sent(), ["[HEARTBEAT] last 6 min\n- started: api/fresh"]);
    }

    #[test]
    fn heartbeat_restarts_from_zero_to_positive() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Idle)], 0);
        rig.start("early", Origin::Screen);
        rig.poll(600);
        assert_eq!(rig.app.feed.heartbeat_due, None);
        let turned_on = rig.wall();

        rig.change_settings(|settings| settings.heartbeat_minutes = heartbeat_minutes(10));

        // What happened while it was off is not in the first one (C-28).
        assert_eq!(rig.app.feed.heartbeat_due, Some(turned_on + 600));
        assert_eq!(rig.app.feed.ledger.since, turned_on);
        assert!(rig.app.feed.ledger.started.is_empty());
        rig.poll(300);
        rig.start("late", Origin::Screen);
        rig.poll(300);

        assert_eq!(rig.sent(), ["[HEARTBEAT] last 10 min\n- started: api/late"]);
    }

    #[test]
    fn setting_change_within_one_poll() {
        let mut rig = Rig::with_heartbeat(&[(1, "one", Working)], 15);
        rig.main_shows("working", Working);
        rig.session_shows(1, "working", Working);
        rig.session_shows(1, "waiting", Waiting);
        assert_eq!(rig.app.feed.queue.len(), 1);

        // Turned off and on again between two polls: the queued line is gone at the next poll,
        // and a change after the second one is queued again.
        rig.change_settings(|settings| settings.main_events = false);
        assert!(rig.app.feed.queue.is_empty());
        rig.change_settings(|settings| settings.main_events = true);
        rig.session_shows(1, "working", Working);
        rig.session_shows(1, "idle", Idle);

        assert_eq!(
            rig.app.feed.queue.iter().cloned().collect::<Vec<_>>(),
            [Queued::Event(
                "[EVENT] api/one: working -> idle".to_string()
            )]
        );
    }

    // ---- the settings screen reaches the same path (T044, EH-16) ----

    impl Rig {
        /// Presses `codes` on the main screen, the way the developer does.
        fn keys(&mut self, codes: &[KeyCode]) {
            for code in codes {
                let event = Event::Key(KeyEvent::new(*code, KeyModifiers::NONE));
                self.app.handle_event(&event, &mut self.services);
            }
        }

        /// Opens Settings and selects item `number` (1 to 11).
        fn open_settings_item(&mut self, number: usize) {
            self.keys(&[KeyCode::Char('s')]);
            for _ in 1..number {
                self.keys(&[KeyCode::Down]);
            }
        }
    }

    #[test]
    fn settings_screen_main_events_item_reaches_the_feed() {
        let mut rig = busy_with_both();

        rig.open_settings_item(10);
        rig.keys(&[KeyCode::Enter]);
        assert!(!rig.app.settings.main_events);
        rig.keys(&[KeyCode::Esc]);
        rig.poll(1);
        rig.main_shows("idle", Idle);
        rig.poll(1);

        // The same result as `events_off_keeps_heartbeat`: no event line, the heartbeat stays.
        let sent = rig.sent();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].starts_with("[HEARTBEAT] last "), "{}", sent[0]);
        assert!(!sent[0].contains("[EVENT]"));
    }

    #[test]
    fn settings_screen_heartbeat_item_reaches_the_feed() {
        let mut rig = busy_with_both();

        rig.open_settings_item(11);
        rig.keys(&[KeyCode::Enter, KeyCode::Backspace, KeyCode::Backspace]);
        rig.keys(&[KeyCode::Char('0'), KeyCode::Enter]);
        assert!(rig.app.settings.heartbeat_minutes.is_off());
        rig.keys(&[KeyCode::Esc]);

        // The same result as `heartbeat_zero_keeps_events`.
        assert!(!rig.app.feed.queue.has_heartbeat());
        assert_eq!(rig.app.feed.heartbeat_due, None);
        rig.main_shows("idle", Idle);
        rig.poll(1);
        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
    }

    // ---- the NEED: cue (T033, EH-13 to EH-15, contracts/escalation-cue.md) ----

    /// Main's tool whose reply ends with a `NEED:` line, for every screen.
    static NEED_TOOL: ScriptedTool = ScriptedTool::new(&[
        ("working", Some(Classification::working())),
        ("waiting", Some(Classification::waiting(None))),
        ("idle", Some(Classification::idle())),
    ])
    .with_selections(&["waiting"])
    .with_reply("NEED: approve the migration?");

    /// Main's tool whose reply ends with a plain line, for every screen.
    static PLAIN_TOOL: ScriptedTool = ScriptedTool::new(&[
        ("working", Some(Classification::working())),
        ("waiting", Some(Classification::waiting(None))),
        ("idle", Some(Classification::idle())),
    ])
    .with_selections(&["waiting"])
    .with_reply("Done. The plan is in PLAN.md.");

    fn need_adapter(_: ToolId) -> &'static dyn AgentTool {
        &NEED_TOOL
    }

    fn plain_adapter(_: ToolId) -> &'static dyn AgentTool {
        &PLAIN_TOOL
    }

    /// A rig whose main session ends its replies with `NEED:`, and the bell it rings.
    fn need_rig(rows: &[(u64, &str, SessionStatus)]) -> (Rig, RecordingBell) {
        let mut rig = Rig::new(rows);
        let bell = RecordingBell::default();
        rig.services.bell = Box::new(bell.clone());
        rig.services.adapter = need_adapter;
        (rig, bell)
    }

    #[test]
    fn need_cue_waits_and_rings_once() {
        let (mut rig, bell) = need_rig(&[]);
        rig.main_shows("working", Working);
        assert_eq!(bell.rings(), 0);

        rig.main_shows("idle", Waiting);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 1);
        // The cue is still shown: no second ring, and the row stays Waiting.
        rig.poll(10);
        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 1);
    }

    #[test]
    fn cue_clears_on_working() {
        let (mut rig, bell) = need_rig(&[]);
        rig.main_shows("working", Working);
        rig.main_shows("idle", Waiting);

        // The developer answers: Main works again, and nothing rings for it.
        rig.main_shows("working", Working);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Working));
        assert_eq!(bell.rings(), 1);
    }

    #[test]
    fn need_not_last_stays_idle() {
        let (mut rig, bell) = need_rig(&[]);
        rig.services.adapter = plain_adapter;
        rig.main_shows("working", Working);

        rig.main_shows("idle", Idle);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Idle));
        assert_eq!(bell.rings(), 0);
    }

    #[test]
    fn idle_without_need_does_not_ring() {
        let (mut rig, bell) = need_rig(&[]);
        rig.services.adapter = plain_adapter;
        rig.main_shows("working", Working);
        rig.main_shows("idle", Idle);
        assert_eq!(bell.rings(), 0);

        // Also after a cue that was shown and cleared: the next plain Idle is silent.
        rig.services.adapter = need_adapter;
        rig.main_shows("working", Working);
        rig.main_shows("idle", Waiting);
        assert_eq!(bell.rings(), 1);
        rig.main_shows("working", Working);
        rig.services.adapter = plain_adapter;
        rig.main_shows("idle", Idle);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Idle));
        assert_eq!(bell.rings(), 1);
    }

    #[test]
    fn cue_with_bell_off() {
        let (mut rig, bell) = need_rig(&[]);
        rig.app.settings.bell_enabled = false;
        rig.main_shows("working", Working);

        rig.main_shows("idle", Waiting);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 0);
    }

    #[test]
    fn cue_while_attached_does_not_ring() {
        let (mut rig, bell) = need_rig(&[]);
        rig.main_shows("working", Working);
        rig.host.set_screen(&Handle::main(), &["idle"]);
        rig.host.push_attach(Ok(ScriptedClient::after(60)));
        let screen = RecordingScreen::over(&rig.host);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 8)).expect("a terminal");

        perform(
            Effect::AttachMain,
            &mut rig.app,
            &mut rig.services,
            &mut terminal,
            &screen,
        )
        .expect("the attach to Main");

        // The attached loop saw the cue: the row is Waiting and the bell stayed quiet, then and
        // inside the quiet time after the detach.
        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 0);
        rig.poll(1);
        assert_eq!(bell.rings(), 0);
    }

    #[test]
    fn cue_at_launch_does_not_ring() {
        let (mut rig, bell) = need_rig(&[]);
        // A manager that just launched: Main was saved Working, and nothing was observed yet.
        rig.app.main = rig.app.main.map(|main| MainSession {
            status: Working,
            ..main
        });
        rig.app.main_observation = Observation::default();

        rig.main_shows("idle", Waiting);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 0);
    }

    #[test]
    fn antigravity_need_is_ignored() {
        // The adapter of Antigravity gives no last reply line, so a `NEED:` in its output is no
        // cue (C-11): the scripted tool below answers like it, with none.
        let mut rig = Rig::new(&[]);
        let bell = RecordingBell::default();
        rig.services.bell = Box::new(bell.clone());
        rig.app.main = rig.app.main.map(|main| MainSession {
            tool: ToolId::Antigravity,
            ..main
        });
        rig.main_shows("working", Working);

        rig.main_shows("idle", Idle);
        rig.poll(5);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Idle));
        assert_eq!(bell.rings(), 0);
    }

    #[test]
    fn cue_waiting_holds() {
        let (mut rig, _bell) = need_rig(&[(1, "one", Working)]);
        rig.main_shows("working", Working);
        rig.main_shows("idle", Waiting);

        rig.working_then_waiting(&[1]);
        rig.poll(10);

        // A Waiting Main receives nothing, however long it waits.
        assert!(rig.host.sent().is_empty());
        assert_eq!(rig.app.feed.queue.len(), 1);
    }

    #[test]
    fn cue_holds_events() {
        let (mut rig, _bell) = need_rig(&[(1, "one", Working)]);
        rig.main_shows("working", Working);
        rig.main_shows("idle", Waiting);
        rig.working_then_waiting(&[1]);
        rig.poll(3);
        assert!(rig.host.sent().is_empty());

        // The developer answers and Main finishes with a plain line: the held line is delivered.
        rig.main_shows("working", Working);
        rig.services.adapter = plain_adapter;
        rig.main_shows("idle", Idle);
        rig.poll(2);

        assert_eq!(rig.sent(), ["[EVENT] api/one: working -> waiting"]);
    }

    #[test]
    fn cue_with_events_off() {
        let (mut rig, bell) = need_rig(&[]);
        rig.app.settings.main_events = false;
        rig.main_shows("working", Working);

        rig.main_shows("idle", Waiting);
        rig.poll(3);

        assert_eq!(rig.app.main.map(|main| main.status), Some(Waiting));
        assert_eq!(bell.rings(), 1);
    }

    #[test]
    fn cue_gives_no_event() {
        let (mut rig, _bell) = need_rig(&[]);
        rig.main_shows("working", Working);
        rig.main_shows("idle", Waiting);
        rig.main_shows("working", Working);
        rig.poll(5);

        // Nothing queued, nothing sent, and nothing in the activity log (EH-14, FR-020).
        assert!(rig.app.feed.queue.is_empty());
        assert!(rig.host.sent().is_empty());
        assert!(rig.log.entries().is_empty(), "{:?}", rig.log.entries());
    }
}
