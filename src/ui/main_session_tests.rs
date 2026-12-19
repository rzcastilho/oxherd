//! The main session in the main screen (feature 023, user story 1): the create in the first tick,
//! its failures, the observation of its status, and its place in the rows and the counts.

// The scan of `tests/architecture.rs` cuts a file at its first `#[cfg(test)]`: everything below is
// test code.
#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::activity::MemoryLog;
    use crate::process::RecordingSignals;
    use crate::projects::probe::fake::ScriptedProbe;
    use crate::session_counts::SessionCounts;
    use crate::session_host::fake::{HostCall, ScriptedHost};
    use crate::ui::keys::Key;
    use crate::ui::testing::{
        FakeTimer, MemorySink, app, main_program, script_main_absent, script_main_alive,
        script_main_ended, services_full, sessions, with_main_session,
    };
    use crate::ui::*;

    /// A press of `code` alone, as the terminal reports it.
    fn press(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// The time of the first tick, and the gap that makes every later poll due.
    const FIRST: Duration = Duration::from_secs(1);
    const GAP: Duration = Duration::from_secs(10);

    struct Rig {
        app: App,
        services: Services,
        sink: MemorySink,
        host: ScriptedHost,
        signals: RecordingSignals,
        log: MemoryLog,
        bell: crate::ui::terminal::RecordingBell,
        bin: tempfile::TempDir,
        /// Keeps the folder of the main session alive.
        _root: tempfile::TempDir,
    }

    impl Rig {
        /// A screen with the main session on, `claude` installed, and the create of the launch due
        /// at the next tick.
        fn new() -> Self {
            Self::over(MemorySink::default())
        }

        fn over(sink: MemorySink) -> Self {
            let bin = tempfile::tempdir().unwrap();
            let claude = bin.path().join("claude");
            fs::write(&claude, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
            let host = ScriptedHost::new();
            let signals = RecordingSignals::new();
            let log = MemoryLog::default();
            let bell = crate::ui::terminal::RecordingBell::default();
            let mut services = services_full(
                sink.clone(),
                ScriptedProbe::ok("/work/api"),
                host.clone(),
                signals.clone(),
                FakeTimer::default(),
            );
            services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
            services.activity = Box::new(log.clone());
            services.bell = Box::new(bell.clone());
            let mut app = app();
            let root = with_main_session(&mut app, &mut services);
            app.main_start = Some(MainStart {
                origin: MainOrigin::Launch,
                replace: false,
            });
            Self {
                app,
                services,
                sink,
                host,
                signals,
                log,
                bell,
                bin,
                _root: root,
            }
        }

        fn tick(&mut self, at: Duration) {
            self.app.tick(at, &mut self.services);
        }

        /// Ticks until the first poll after the create is due, `times` times over.
        fn polls(&mut self, times: u32) {
            for n in 1..=times {
                self.tick(GAP * n);
            }
        }

        fn folder(&self) -> PathBuf {
            self.services.location.main.clone()
        }

        fn main_kinds(&self) -> Vec<NoticeKind> {
            self.app
                .notices
                .iter()
                .map(|notice| notice.kind)
                .filter(|kind| *kind == NoticeKind::MainSession)
                .collect()
        }

        fn calls_of_the_host(&self) -> Vec<HostCall> {
            self.host.calls()
        }

        fn last_saved_main(&self) -> Option<crate::store::StoredMain> {
            self.sink
                .saved()
                .last()
                .and_then(|state| state.main_session.clone())
        }

        /// A rig whose main session was created and whose pane the host shows alive.
        fn running() -> Self {
            let mut rig = Self::new();
            rig.tick(FIRST);
            assert!(rig.app.main.is_some());
            script_main_alive(&rig.host);
            rig
        }
    }

    // ---- the create (T024, MS-07, MS-08) ----

    #[test]
    fn start_main_creates_after_first_tick() {
        let mut rig = Rig::new();
        // Nothing is created before the first tick: the first frame is not blocked.
        assert!(rig.host.calls().is_empty());
        assert!(!rig.folder().exists());
        assert_eq!(rig.app.main, None);

        rig.tick(FIRST);

        let requests = rig.host.create_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].handle, Handle::main());
        assert_eq!(requests[0].dir, rig.folder());
        assert_eq!(requests[0].program, rig.bin.path().join("claude"));
        assert_eq!(
            crate::session_host::bar::render(&requests[0].bar, Theme::Dark, ColorDepth::Mono),
            "Ctrl+] Detach  Alt+, Prev  Alt+. Next  [◌ Main Starting]"
        );
        let main = rig.app.main.expect("a Starting row");
        assert_eq!(main.status, SessionStatus::Starting);
        assert_eq!(main.tool, ToolId::ClaudeCode);
        assert_eq!(rig.app.main_start, None);
        // The record is saved with the create (status starting).
        let saved = rig.last_saved_main().expect("a record");
        assert_eq!(saved, crate::store::StoredMain::from(&main));
        assert_eq!(saved.status, "starting");
        // The agent counts for the host watch from the create on.
        assert!(rig.app.host_watch.live_at_last_check);
        // A later tick creates nothing more.
        script_main_alive(&rig.host);
        rig.tick(FIRST * 2);
        assert_eq!(rig.host.create_requests().len(), 1);
    }

    #[test]
    fn start_main_writes_the_folder_before_it_touches_the_host() {
        let mut rig = Rig::new();
        rig.tick(FIRST);

        let folder = rig.folder();
        let mode =
            |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        let managed = fs::read_to_string(folder.join("CLAUDE.md")).unwrap();
        assert_eq!(
            managed,
            fs::read_to_string(folder.join("AGENTS.md")).unwrap()
        );
        assert_eq!(
            managed,
            crate::main_session::instructions(&main_program()).unwrap()
        );
        assert_eq!(
            fs::read_to_string(folder.join("POLICY.md")).unwrap(),
            crate::main_session::policy_default()
        );
        assert_eq!(
            fs::read_to_string(folder.join("LEARNINGS.md")).unwrap(),
            crate::main_session::learnings_header()
        );
        // The permission file of the tool's adapter, with the program path in its rules.
        let permissions = fs::read_to_string(folder.join(".fake/permissions.json")).unwrap();
        assert!(permissions.contains("Bash(/opt/bin/oxherd ctl list:*)"));
        assert!(!permissions.contains("send"));
        for name in ["CLAUDE.md", "AGENTS.md", "POLICY.md", "LEARNINGS.md"] {
            assert_eq!(mode(&folder.join(name)), 0o600, "{name}");
        }
    }

    #[test]
    fn a_dead_pane_is_removed_before_the_agent_is_created() {
        let mut rig = Rig::new();
        rig.app.main_start = Some(MainStart {
            origin: MainOrigin::Launch,
            replace: true,
        });

        rig.tick(FIRST);

        let calls = rig.calls_of_the_host();
        assert!(matches!(
            calls.as_slice(),
            [HostCall::Remove(removed), HostCall::Create(created)]
                if *removed == Handle::main() && created.handle == Handle::main()
        ));
        assert!(rig.app.main.is_some());
        // Without a dead pane nothing is removed.
        let mut rig = Rig::new();
        rig.tick(FIRST);
        assert!(
            !rig.calls_of_the_host()
                .iter()
                .any(|call| matches!(call, HostCall::Remove(_)))
        );
    }

    #[test]
    fn a_dead_pane_that_cannot_be_removed_stops_the_create_with_one_notice() {
        let mut rig = Rig::new();
        rig.app.main_start = Some(MainStart {
            origin: MainOrigin::Launch,
            replace: true,
        });
        rig.host.push_remove(Err(HostFailure {
            what: "remove".to_string(),
            detail: "tmux said no".to_string(),
        }));

        rig.tick(FIRST);

        assert!(rig.host.create_requests().is_empty());
        assert_eq!(rig.app.main, None);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(rig.app.notices[0].lines[0].contains("the session host refused it (tmux said no)"));
        assert_eq!(rig.last_saved_main(), None);
    }

    #[test]
    fn exited_main_is_not_retried_by_itself() {
        let mut rig = Rig::new();
        rig.tick(FIRST);
        // The new agent ends at once.
        script_main_ended(&rig.host);

        rig.polls(3);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.host.create_requests().len(), 1);
        assert_eq!(rig.app.main_start, None);
        assert!(rig.main_kinds().is_empty());
    }

    #[test]
    fn a_failed_folder_stops_before_the_host_with_one_notice() {
        let mut rig = Rig::new();
        // The folder is a regular file.
        fs::write(rig.folder(), "in the way").unwrap();

        rig.tick(FIRST);

        assert!(rig.host.calls().is_empty());
        assert_eq!(rig.app.main, None);
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        let line = &rig.app.notices[0].lines[0];
        assert!(
            line.starts_with(&format!(
                "The main session could not be started: the folder {} could not be written (",
                rig.folder().display()
            )),
            "{line}"
        );
        assert!(
            line.ends_with("). Nothing was left running. Fix the cause and open oxherd again.")
        );
    }

    #[test]
    fn a_failed_file_stops_before_the_host_with_one_notice() {
        let mut rig = Rig::new();
        fs::create_dir_all(rig.folder()).unwrap();
        // The folder of the permission file is a regular file.
        fs::write(rig.folder().join(".fake"), "in the way").unwrap();

        rig.tick(FIRST);

        assert!(rig.host.calls().is_empty());
        assert_eq!(rig.app.main, None);
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(rig.app.notices[0].lines[0].contains(&format!(
            "the file {} could not be written (",
            rig.folder().join(".fake").display()
        )));
    }

    #[test]
    fn a_refusing_host_leaves_no_session_no_record_and_no_row() {
        let mut rig = Rig::new();
        rig.host.push_create(Err(HostFailure {
            what: "start the agent".to_string(),
            detail: "no space for new session".to_string(),
        }));

        rig.tick(FIRST);

        assert_eq!(rig.host.create_requests().len(), 1);
        assert_eq!(rig.app.main, None);
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(rig.app.notices[0].lines[0].contains(
            "the session host refused it (no space for new session). Nothing was left running."
        ));
        // The files written so far stay, complete.
        assert!(rig.folder().join("CLAUDE.md").exists());
        // No automatic retry.
        rig.polls(2);
        assert_eq!(rig.host.create_requests().len(), 1);
    }

    #[test]
    fn a_failed_save_kills_the_agent_and_removes_the_handle() {
        let mut rig = Rig::over(MemorySink::failing(false, "disk full"));

        rig.tick(FIRST);

        assert_eq!(rig.app.main, None);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(rig.app.notices[0].lines[0].contains("the state could not be saved (disk full)"));
        // The pid the host answered with is ended, then its handle is dropped.
        assert_eq!(rig.signals.calls().len(), 1);
        assert_eq!(
            rig.signals.calls()[0].0,
            crate::session_host::fake::DEFAULT_PID
        );
        assert!(
            rig.calls_of_the_host()
                .iter()
                .any(|call| matches!(call, HostCall::Remove(handle) if *handle == Handle::main()))
        );
    }

    #[test]
    fn an_unreadable_program_path_stops_before_any_file_or_host_call() {
        let mut rig = Rig::new();
        rig.services.program = None;

        rig.tick(FIRST);

        assert!(rig.host.calls().is_empty());
        assert!(!rig.folder().exists());
        assert_eq!(rig.app.main, None);
        assert!(rig.app.notices[0].lines[0].contains(
            "the path of the oxherd program could not be read. Nothing was left running."
        ));
    }

    #[test]
    fn a_second_failure_replaces_the_first_notice() {
        let mut rig = Rig::new();
        rig.services.program = None;
        rig.tick(FIRST);
        rig.app.main_start = Some(MainStart {
            origin: MainOrigin::Launch,
            replace: false,
        });
        rig.tick(FIRST * 2);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
    }

    // ---- observation, counts and rows (T025, MS-13, MS-01, C-4, C-30, FR-006) ----

    #[test]
    fn main_joins_the_single_screens_call_and_goes_to_working() {
        let mut rig = Rig::running();
        rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
        rig.host.set_screen(&Handle::main(), &["working"]);
        rig.host.set_screen(&Handle::of(SessionId(1)), &["working"]);
        rig.host
            .script_liveness([crate::session_host::fake::listing_named(&[
                ("oxherd-main", 4242, false, None),
                ("oxherd-1", 10, false, None),
            ])]);

        rig.polls(4);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Working);
        let captures: Vec<_> = rig
            .calls_of_the_host()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::Screens(handles) => Some(handles),
                _ => None,
            })
            .collect();
        // One capture call per poll, holding both handles.
        assert!(!captures.is_empty());
        for handles in &captures {
            assert!(handles.contains(&Handle::main()));
            assert!(handles.contains(&Handle::of(SessionId(1))));
        }
        // A change of status is saved with its record.
        assert_eq!(rig.last_saved_main().unwrap().status, "working");
    }

    #[test]
    fn unknown_output_resolves_to_working() {
        let mut rig = Rig::running();
        // An undecidable screen keeps a Starting session Starting, like any session; once it left
        // Starting, the same output shows Working (C-27).
        rig.app.main.as_mut().unwrap().status = SessionStatus::Idle;
        rig.host
            .set_screen(&Handle::main(), &["something nobody scripted"]);

        rig.polls(4);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Working);
    }

    #[test]
    fn main_follows_waiting_and_idle_like_any_session() {
        let mut rig = Rig::running();
        rig.host.set_screen(&Handle::main(), &["idle"]);
        rig.polls(4);
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Idle);

        rig.host.set_screen(&Handle::main(), &["waiting"]);
        rig.polls(8);
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Waiting);
        assert_eq!(rig.last_saved_main().unwrap().status, "waiting");
    }

    #[test]
    fn an_ended_pane_gives_exited_and_is_saved() {
        let mut rig = Rig::running();
        script_main_ended(&rig.host);

        rig.polls(1);

        let main = rig.app.main.unwrap();
        assert_eq!(main.status, SessionStatus::Exited);
        assert!(main.status_since.is_some());
        assert_eq!(rig.last_saved_main().unwrap().status, "exited");
    }

    #[test]
    fn a_vanished_pane_gives_exited_too() {
        let mut rig = Rig::running();
        script_main_absent(&rig.host);

        rig.polls(1);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
    }

    #[test]
    fn a_failed_query_changes_nothing() {
        let mut rig = Rig::running();
        rig.host
            .script_liveness([crate::session_host::fake::unknown("timed out")]);

        rig.polls(2);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Starting);
    }

    #[test]
    fn main_is_not_in_live_count() {
        let mut rig = Rig::running();
        rig.app.settings.session_limit = crate::settings::SessionLimit::parse("1").unwrap();
        rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
        // A full limit of one: Main is live, and the count is still the one project session.
        assert_eq!(rig.app.sessions.live_count(), 1);
        assert_eq!(rig.app.sessions.sessions.len(), 1);
        rig.app.sessions = SessionList::default();
        assert_eq!(rig.app.sessions.live_count(), 0);
        assert!(rig.app.main.is_some_and(|main| main.status.is_live()));
    }

    #[test]
    fn main_not_in_counts_or_waiting_flag() {
        let mut rig = Rig::running();
        rig.host.set_screen(&Handle::main(), &["waiting"]);

        rig.polls(6);

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Waiting);
        // No project session exists, so every count of a project stays empty.
        assert!(rig.app.sessions.sessions.is_empty());
        assert_eq!(rig.app.sessions.counts(ProjectId(1)), Default::default());
        // And the saved sessions hold nothing for Main.
        assert!(
            rig.sink
                .saved()
                .iter()
                .all(|state| state.sessions.is_empty())
        );
    }

    #[test]
    fn a_status_change_writes_no_activity_entry_and_rings_no_bell() {
        let mut rig = Rig::running();
        rig.host.set_screen(&Handle::main(), &["waiting"]);

        rig.polls(6);
        rig.host.set_screen(&Handle::main(), &["idle"]);
        rig.polls(12);

        assert!(rig.log.entries().is_empty(), "{:?}", rig.log.entries());
        assert_eq!(rig.bell.rings(), 0);
    }

    #[test]
    fn nothing_is_ever_sent_to_main_across_launch_tick_and_observe() {
        let mut rig = Rig::new();
        rig.tick(FIRST);
        script_main_alive(&rig.host);
        rig.host.set_screen(&Handle::main(), &["idle"]);

        rig.polls(6);

        assert!(rig.host.sent().is_empty());
        assert!(
            !rig.calls_of_the_host()
                .iter()
                .any(|call| matches!(call, HostCall::SendText { .. }))
        );
    }

    #[test]
    fn a_live_main_alone_keeps_the_polls_going_and_the_host_watch_armed() {
        let mut rig = Rig::running();
        assert!(rig.app.has_live_work());
        rig.polls(1);
        assert!(rig.app.host_watch.live_at_last_check);
        // The host server is gone: the loss is reported once, and Main shows Exited.
        rig.host.script_liveness([Liveness::NoServer]);
        rig.polls(2);
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(
            rig.app
                .notices
                .iter()
                .filter(|notice| notice.kind == NoticeKind::HostLost)
                .count(),
            1
        );
        // An Exited Main is no live work.
        assert!(!rig.app.has_live_work());
    }

    #[test]
    fn rows_put_main_first_and_folding_never_hides_it() {
        let mut rig = Rig::running();
        let list = crate::projects::ProjectList::default()
            .with_added("/work/api", true)
            .unwrap()
            .with_added("/work/web", true)
            .unwrap();
        let first = list.projects[0].id;
        rig.app.projects = list;
        rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);

        let rows = rig.app.visible_rows();
        assert_eq!(rows[0], Selected::Main);
        assert_eq!(rows[1], Selected::Project(first));
        assert_eq!(rig.app.display_rows()[0], ListRow::Main);

        rig.app.projects = rig.app.projects.with_toggled_fold(first);
        assert_eq!(rig.app.visible_rows()[0], Selected::Main);
        assert_eq!(rig.app.display_rows()[0], ListRow::Main);
        assert_eq!(
            rig.app
                .display_rows()
                .iter()
                .filter(|row| **row == ListRow::Main)
                .count(),
            1
        );
    }

    #[test]
    fn without_a_main_session_the_rows_are_as_before() {
        let mut rig = Rig::new();
        rig.app.projects = crate::projects::ProjectList::default()
            .with_added("/work/api", true)
            .unwrap();
        assert!(!rig.app.visible_rows().contains(&Selected::Main));
        assert!(!rig.app.display_rows().contains(&ListRow::Main));
    }

    #[test]
    fn the_initial_selection_is_unchanged_by_the_main_row() {
        let mut rig = Rig::running();
        let list = crate::projects::ProjectList::default()
            .with_added("/work/api", true)
            .unwrap();
        let first = list.projects[0].id;
        let selected_before = App::with_projects(Vec::new(), list.clone()).selected;
        assert_eq!(selected_before, Some(Selected::Project(first)));
        // The same list built while Main exists selects the same row.
        rig.app.selected = selected_before.clone();
        rig.app.projects = list;
        assert_eq!(rig.app.selected, selected_before);
        // Moving up from the first project reaches Main, and Down comes back.
        rig.app.handle_event(&press(KeyCode::Up), &mut rig.services);
        assert_eq!(rig.app.selected, Some(Selected::Main));
    }

    // ---- Enter, Stop, Delete and the Quick prompt on the Main row (US2, MS-16, P-A2) ----

    impl Rig {
        /// A running Main that the user has selected.
        fn selected() -> Self {
            let mut rig = Self::running();
            rig.app.selected = Some(Selected::Main);
            rig
        }

        /// A Main whose agent ended and whose row shows Exited, selected.
        fn exited() -> Self {
            let mut rig = Self::selected();
            script_main_ended(&rig.host);
            rig.polls(1);
            assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
            rig
        }

        fn key(&mut self, c: char) {
            self.app
                .handle_event(&press(KeyCode::Char(c)), &mut self.services);
        }

        fn enter(&mut self) {
            self.app
                .handle_event(&press(KeyCode::Enter), &mut self.services);
        }

        fn set_main_status(&mut self, status: SessionStatus) {
            self.app.main.as_mut().unwrap().status = status;
        }

        fn creates(&self) -> usize {
            self.host.create_requests().len()
        }

        fn session_notice_lines(&self) -> Vec<String> {
            self.app
                .notices
                .iter()
                .filter(|notice| notice.kind == NoticeKind::Session)
                .flat_map(|notice| notice.lines.clone())
                .collect()
        }
    }

    #[test]
    fn enter_on_live_main_attaches() {
        for status in [
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            let mut rig = Rig::selected();
            rig.set_main_status(status);

            rig.enter();

            assert_eq!(rig.app.effect, Some(Effect::AttachMain), "{status:?}");
            assert_eq!(rig.creates(), 1, "{status:?}");
        }
    }

    #[test]
    fn enter_on_exited_main_restarts_without_final_output() {
        let mut rig = Rig::exited();
        // The files are rewritten on the restart: a deleted managed file comes back.
        fs::remove_file(rig.folder().join("CLAUDE.md")).unwrap();
        rig.services.tools = ToolLookup::for_sessions(Some(rig.bin.path().as_os_str().to_owned()));

        rig.enter();

        assert_eq!(rig.app.effect, None);
        assert_eq!(rig.creates(), 2);
        let calls = rig.calls_of_the_host();
        assert!(
            !calls
                .iter()
                .any(|call| matches!(call, HostCall::FinalOutput(_)))
        );
        assert!(
            calls
                .iter()
                .any(|call| matches!(call, HostCall::Remove(handle) if *handle == Handle::main()))
        );
        assert_eq!(rig.app.mode, Mode::Browse);
        let main = rig.app.main.unwrap();
        assert_eq!(main.status, SessionStatus::Starting);
        assert_eq!(main.tool, ToolId::ClaudeCode);
        assert!(rig.folder().join("CLAUDE.md").exists());
        assert_eq!(rig.last_saved_main().unwrap().status, "starting");
        assert!(rig.main_kinds().is_empty());
        assert_eq!(rig.app.selected, Some(Selected::Main));
    }

    #[test]
    fn restart_without_tool_gives_one_notice_and_stays_exited() {
        let mut rig = Rig::exited();
        fs::remove_file(rig.bin.path().join("claude")).unwrap();

        rig.enter();
        rig.enter();

        assert_eq!(rig.creates(), 1);
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        let notice = rig
            .app
            .notices
            .iter()
            .find(|notice| notice.kind == NoticeKind::MainSession)
            .unwrap();
        assert!(
            notice.lines[0].starts_with(
                "The main session could not be started again: no supported agent tool is installed."
            ),
            "{:?}",
            notice.lines
        );
    }

    #[test]
    fn a_failed_restart_gives_one_notice_and_the_row_stays_exited() {
        // The host refuses.
        let mut rig = Rig::exited();
        rig.host.push_create(Err(HostFailure {
            what: "start the agent".to_string(),
            detail: "no space for new session".to_string(),
        }));
        rig.enter();
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        let line = rig.app.notices.last().unwrap().lines[0].clone();
        assert_eq!(
            line,
            "The main session could not be started again: the session host refused it (no space for new session). Main stays Exited; press Enter to try again."
        );
        assert_eq!(rig.last_saved_main().unwrap().status, "exited");

        // A file in the way.
        let mut rig = Rig::exited();
        let permission_folder = rig.folder().join(".fake");
        fs::remove_dir_all(&permission_folder).unwrap();
        fs::write(&permission_folder, "in the way").unwrap();
        rig.enter();
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(rig.app.notices.last().unwrap().lines[0].contains(&format!(
            "the file {} could not be written (",
            permission_folder.display()
        )));
        assert_eq!(rig.creates(), 1);

        // The state cannot be saved.
        let mut rig = Rig::over(MemorySink::default());
        rig.tick(FIRST);
        script_main_alive(&rig.host);
        rig.app.selected = Some(Selected::Main);
        script_main_ended(&rig.host);
        rig.polls(1);
        rig.sink.fail(false, "disk full");
        rig.enter();
        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.main_kinds(), [NoticeKind::MainSession]);
        assert!(
            rig.app.notices.last().unwrap().lines[0]
                .contains("the state could not be saved (disk full)")
        );
    }

    #[test]
    fn stop_and_delete_on_main_change_nothing() {
        let default = KeyBindings::default();
        let remapped = default
            .clone()
            .with(Action::Stop, Key::parse("z").unwrap())
            .with(Action::Remove, Key::parse("v").unwrap())
            .with(Action::Settings, Key::parse("o").unwrap());
        for (bindings, stop, delete, settings) in
            [(default, 'S', 'X', "s"), (remapped, 'z', 'v', "o")]
        {
            for exited in [false, true] {
                let mut rig = if exited {
                    Rig::exited()
                } else {
                    Rig::selected()
                };
                rig.app.settings.key_bindings = bindings;
                let before = (
                    rig.app.sessions.clone(),
                    rig.app.main,
                    rig.app.projects.clone(),
                );
                for c in [stop, delete] {
                    rig.key(c);
                    assert_eq!(rig.app.mode, Mode::Browse);
                    assert_eq!(rig.app.effect, None);
                    assert_eq!(
                        rig.session_notice_lines(),
                        [format!(
                            "Main is the main session: it ends when its agent exits, or when main_session is turned off in Settings ({settings}) and the agent exits."
                        )]
                    );
                    assert_eq!(
                        rig.app.notices.last().unwrap().dismiss,
                        Dismiss::OnNextNonQuitKey
                    );
                    // The notice goes on the next key.
                    rig.app
                        .handle_event(&press(KeyCode::Down), &mut rig.services);
                    rig.app.selected = Some(Selected::Main);
                }
                assert_eq!(
                    (
                        rig.app.sessions.clone(),
                        rig.app.main,
                        rig.app.projects.clone()
                    ),
                    before
                );
                assert_eq!(rig.creates(), 1);
                assert!(
                    !rig.calls_of_the_host()
                        .iter()
                        .any(|call| matches!(call, HostCall::Remove(_) | HostCall::Detach(_)))
                );
            }
        }
    }

    #[test]
    fn fold_new_session_and_rename_on_main_do_nothing() {
        let mut rig = Rig::selected();
        rig.app.projects = crate::projects::ProjectList::default()
            .with_added("/work/api", true)
            .unwrap();
        let before = (
            rig.app.projects.clone(),
            rig.app.sessions.clone(),
            rig.app.main,
        );
        for c in ['f', 'n', 'r'] {
            rig.key(c);
            assert_eq!(rig.app.mode, Mode::Browse, "{c}");
            assert!(rig.app.notices.is_empty(), "{c}");
        }
        assert_eq!(
            (
                rig.app.projects.clone(),
                rig.app.sessions.clone(),
                rig.app.main
            ),
            before
        );
        assert_eq!(rig.app.selected, Some(Selected::Main));
    }

    #[test]
    fn quick_prompt_on_working_waiting_and_idle_sends_at_once() {
        for status in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            let mut rig = Rig::selected();
            rig.set_main_status(status);
            let saved = rig.sink.saved().len();

            rig.key('p');
            assert!(matches!(rig.app.mode, Mode::QuickPrompt(_)), "{status:?}");
            for c in "go on".chars() {
                rig.key(c);
            }
            script_main_alive(&rig.host);
            rig.enter();

            let sent = rig.host.sent();
            assert_eq!(sent.len(), 1, "{status:?}");
            assert_eq!(sent[0].0, Handle::main());
            assert!(sent[0].1.contains("go on"), "{status:?}");
            assert_eq!(rig.app.mode, Mode::Browse, "{status:?}");
            assert_eq!(rig.app.selected, Some(Selected::Main));
            assert_eq!(rig.app.main.unwrap().status, status);
            // No activity entry, nothing held, nothing saved.
            assert!(rig.log.entries().is_empty(), "{:?}", rig.log.entries());
            assert_eq!(rig.sink.saved().len(), saved, "{status:?}");
            assert!(rig.app.sessions.sessions.is_empty());
        }
    }

    #[test]
    fn quick_prompt_on_a_starting_main_does_not_open_and_holds_nothing() {
        let mut rig = Rig::selected();
        rig.set_main_status(SessionStatus::Starting);
        let saved = rig.sink.saved().len();

        rig.key('p');

        assert_eq!(rig.app.mode, Mode::Browse);
        assert_eq!(
            rig.session_notice_lines(),
            ["Main is starting; send the prompt again when it is ready."]
        );
        assert!(rig.host.sent().is_empty());
        assert_eq!(rig.sink.saved().len(), saved);
        assert!(rig.log.entries().is_empty());
    }

    #[test]
    fn quick_prompt_on_an_exited_main_gives_the_exited_notice() {
        let mut rig = Rig::exited();

        rig.key('p');

        assert_eq!(rig.app.mode, Mode::Browse);
        assert_eq!(
            rig.session_notice_lines(),
            ["Main has exited; press Enter to start it again."]
        );
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn a_refused_quick_prompt_to_main_keeps_the_text_and_writes_no_entry() {
        let mut rig = Rig::selected();
        rig.set_main_status(SessionStatus::Working);
        rig.key('p');
        rig.key('x');
        script_main_alive(&rig.host);
        rig.host
            .push_send(Err(crate::ui::testing::send_failure("pane is dead")));

        rig.enter();

        let Mode::QuickPrompt(quick) = &rig.app.mode else {
            panic!("{:?}", rig.app.mode)
        };
        assert!(!quick.editor.is_empty());
        assert_eq!(quick.errors.len(), 1);
        assert!(rig.log.entries().is_empty());
    }

    #[test]
    fn the_ended_agent_after_an_attach_makes_main_exited_with_one_notice() {
        let mut rig = Rig::selected();
        rig.app.after_attach_main(
            &crate::session_host::fake::listing_named(&[(
                Handle::main().as_str(),
                crate::ui::testing::MAIN_PANE_PID,
                true,
                None,
            )]),
            true,
            &mut rig.services,
        );

        assert_eq!(rig.app.main.unwrap().status, SessionStatus::Exited);
        assert_eq!(rig.last_saved_main().unwrap().status, "exited");
        assert_eq!(
            rig.session_notice_lines(),
            ["The agent in Main ended. Main is now Exited; press Enter to start it again."]
        );
        assert_eq!(rig.app.selected, Some(Selected::Main));
        assert!(rig.log.entries().is_empty());
    }

    #[test]
    fn a_detach_while_main_runs_changes_nothing() {
        let mut rig = Rig::selected();
        script_main_alive(&rig.host);
        let liveness = rig.host.liveness();
        let before = rig.app.main;

        rig.app
            .after_attach_main(&liveness, true, &mut rig.services);

        assert_eq!(rig.app.main, before);
        assert!(rig.app.notices.is_empty());
    }

    #[test]
    fn target_is_live_follows_the_main_row() {
        let mut rig = Rig::selected();
        assert!(rig.app.target_is_live(&Handle::main()));
        rig.set_main_status(SessionStatus::Exited);
        assert!(!rig.app.target_is_live(&Handle::main()));
    }

    // ---- instruction files and permissions (US3, T045, C-10, C-11, C-14, C-23) ----

    impl Rig {
        /// The agent of Main ends at poll number `poll`, and Enter on the Exited row restarts it.
        fn end_and_restart(&mut self, poll: u32) {
            script_main_ended(&self.host);
            self.tick(GAP * poll);
            assert_eq!(self.app.main.unwrap().status, SessionStatus::Exited);
            self.services.tools =
                ToolLookup::for_sessions(Some(self.bin.path().as_os_str().to_owned()));
            self.app.selected = Some(Selected::Main);
            self.enter();
            assert_eq!(self.app.main.unwrap().status, SessionStatus::Starting);
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.folder().join(name)).unwrap()
        }
    }

    /// Every file under `root`, relative to it, sorted.
    fn files_under(root: &std::path::Path) -> Vec<PathBuf> {
        fn walk(dir: &std::path::Path, root: &std::path::Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else {
                    found.push(path.strip_prefix(root).unwrap().to_path_buf());
                }
            }
        }
        let mut found = Vec::new();
        walk(root, root, &mut found);
        found.sort();
        found
    }

    #[test]
    fn managed_files_rewritten_on_create_not_on_reuse() {
        let expected = crate::main_session::instructions(&main_program()).unwrap();

        // A reuse at launch does not even prepare the folder.
        let mut rig = Rig::new();
        rig.app.main = Some(crate::main_session::MainSession::starting(
            ToolId::ClaudeCode,
            0,
        ));
        rig.app.main_start = None;
        script_main_alive(&rig.host);
        rig.tick(FIRST);
        assert!(!rig.folder().exists());
        assert!(rig.host.create_requests().is_empty());

        // A create rewrites an edited `CLAUDE.md` and a deleted `AGENTS.md`.
        let mut rig = Rig::new();
        fs::create_dir_all(rig.folder()).unwrap();
        fs::write(rig.folder().join("CLAUDE.md"), "edited by hand").unwrap();
        rig.tick(FIRST);
        assert_eq!(rig.read("CLAUDE.md"), expected);
        assert_eq!(rig.read("AGENTS.md"), expected);

        // A restart rewrites them again, edited or deleted.
        script_main_alive(&rig.host);
        fs::write(rig.folder().join("AGENTS.md"), "edited by hand").unwrap();
        fs::remove_file(rig.folder().join("CLAUDE.md")).unwrap();
        rig.end_and_restart(1);
        assert_eq!(rig.read("CLAUDE.md"), expected);
        assert_eq!(rig.read("AGENTS.md"), expected);
    }

    #[test]
    fn kept_files_written_only_when_missing() {
        let mut rig = Rig::exited();
        fs::write(rig.folder().join("POLICY.md"), "my own policy\n").unwrap();
        let mut learnings = rig.read("LEARNINGS.md");
        learnings.push_str("- the tests are slow\n");
        fs::write(rig.folder().join("LEARNINGS.md"), &learnings).unwrap();

        // An edited file survives the restart, byte for byte.
        rig.services.tools = ToolLookup::for_sessions(Some(rig.bin.path().as_os_str().to_owned()));
        rig.enter();
        assert_eq!(rig.read("POLICY.md"), "my own policy\n");
        assert_eq!(rig.read("LEARNINGS.md"), learnings);

        // A deleted one is written again with its default.
        script_main_alive(&rig.host);
        fs::remove_file(rig.folder().join("POLICY.md")).unwrap();
        fs::remove_file(rig.folder().join("LEARNINGS.md")).unwrap();
        rig.end_and_restart(2);
        assert_eq!(rig.read("POLICY.md"), crate::main_session::policy_default());
        assert_eq!(
            rig.read("LEARNINGS.md"),
            crate::main_session::learnings_header()
        );
    }

    #[test]
    fn a_new_program_path_rewrites_both_files_and_the_permission_file() {
        let mut rig = Rig::new();
        rig.tick(FIRST);
        assert!(rig.read("CLAUDE.md").contains("/opt/bin/oxherd"));
        script_main_alive(&rig.host);

        let moved = PathBuf::from("/usr/local/bin/oxherd");
        rig.services.program = Some(moved.clone());
        rig.end_and_restart(1);

        let expected = crate::main_session::instructions(&moved).unwrap();
        assert_eq!(rig.read("CLAUDE.md"), expected);
        assert_eq!(rig.read("AGENTS.md"), expected);
        let permissions = rig.read(".fake/permissions.json");
        assert!(permissions.contains("Bash(/usr/local/bin/oxherd ctl list:*)"));
        for text in [
            rig.read("CLAUDE.md"),
            rig.read("AGENTS.md"),
            permissions.clone(),
        ] {
            assert!(!text.contains("/opt/bin/oxherd"), "{text}");
        }
    }

    #[test]
    fn antigravity_writes_the_instruction_files_and_no_claude_folder() {
        let mut rig = Rig::new();
        // Antigravity is the only tool installed, with its own adapter: it has no permission file.
        let agy = rig.bin.path().join("agy");
        fs::write(&agy, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&agy, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_file(rig.bin.path().join("claude")).unwrap();
        rig.services.adapter = ToolId::adapter;

        rig.tick(FIRST);

        assert_eq!(rig.main_kinds(), []);
        assert_eq!(rig.app.main.unwrap().tool, ToolId::Antigravity);
        let files: Vec<PathBuf> = ["AGENTS.md", "CLAUDE.md", "LEARNINGS.md", "POLICY.md"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(files_under(&rig.folder()), files);
        assert!(!rig.folder().join(".claude").exists());
        assert!(!rig.folder().join(".fake").exists());
    }

    #[test]
    fn a_missing_or_non_utf8_program_path_touches_neither_folder_nor_host() {
        use std::os::unix::ffi::OsStrExt;
        for program in [
            None,
            Some(PathBuf::from(std::ffi::OsStr::from_bytes(
                b"/opt/\xff/oxherd",
            ))),
        ] {
            let mut rig = Rig::new();
            rig.services.program = program.clone();

            rig.tick(FIRST);

            assert!(rig.host.calls().is_empty(), "{program:?}");
            assert!(!rig.folder().exists(), "{program:?}");
            assert_eq!(rig.app.main, None);
            assert_eq!(rig.main_kinds(), [NoticeKind::MainSession], "{program:?}");
            assert!(rig.sink.saved().is_empty());
        }
    }

    #[test]
    fn the_written_files_hold_only_fixed_text_and_the_path() {
        let mut rig = Rig::running();
        // Output on the screen of Main must never reach a file.
        rig.host
            .set_screen(&Handle::main(), &["SCREEN-SENTINEL token=abc123"]);
        script_main_alive(&rig.host);
        rig.tick(GAP);
        rig.end_and_restart(2);

        let expected_instructions = crate::main_session::instructions(&main_program()).unwrap();
        let permission = (rig.services.adapter)(ToolId::ClaudeCode)
            .folder_permissions("/opt/bin/oxherd")
            .unwrap();
        let expected: Vec<(PathBuf, String)> = vec![
            (PathBuf::from(".fake/permissions.json"), permission.text),
            (PathBuf::from("AGENTS.md"), expected_instructions.clone()),
            (PathBuf::from("CLAUDE.md"), expected_instructions),
            (
                PathBuf::from("LEARNINGS.md"),
                crate::main_session::learnings_header().to_string(),
            ),
            (
                PathBuf::from("POLICY.md"),
                crate::main_session::policy_default().to_string(),
            ),
        ];
        let found = files_under(&rig.folder());
        assert_eq!(
            found,
            expected
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>()
        );
        for (path, text) in expected {
            let written = fs::read_to_string(rig.folder().join(&path)).unwrap();
            assert_eq!(written, text, "{}", path.display());
            assert!(!written.contains("SCREEN-SENTINEL"), "{}", path.display());
            assert!(!written.contains("abc123"), "{}", path.display());
        }
    }
}
