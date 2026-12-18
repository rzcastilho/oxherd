//! Serving the acting control verbs (`send`, `spawn`, `stop`) from the main-screen cores.

use std::path::Path;

use crate::activity::{ControlFailure, ControlOutcome, ErrorAction};
use crate::control::documents::{Delivery, SendDocument, SpawnDocument, StopDocument, StopOutcome};
use crate::control::prompt;
use crate::control::resolve::{
    ProjectResolveError, ResolveError, Target, resolve, resolve_project,
};
use crate::control::{Answer, ErrorMessage, RequestId};
use crate::projects::availability::{DirState, dir_state};
use crate::session_host::MAIN_HANDLE;
use crate::sessions::name::validate_session_name;
use crate::sessions::stop::StopThen;
use crate::sessions::{SessionStatus, ToolId};
use crate::workspace::Availability;

use super::{
    App, HoldError, Origin, Services, StartCause, StartError, StartSpec, StopBegun, StopRefusal,
    TargetRefusal, create_failure_lines, installed_tool_ids, missing_tool_lines, no_dir_lines,
    project_missing_line, record_failed, record_remaining, remaining_detail_lines, remaining_items,
    session_subject,
};

/// The fields of a `spawn` request. It has no `Debug`, so the prompt text cannot reach a log.
pub(super) struct SpawnRequest<'a> {
    pub(super) project: &'a str,
    pub(super) name: &'a str,
    pub(super) tool: Option<&'a str>,
    pub(super) isolation: bool,
    pub(super) prompt: Option<&'a str>,
}

impl App {
    /// The answer to a `send` request for `session` (data-model.md §5) and what the activity log
    /// records of it. The checks run in the order of research CA-08: the session, the prompt
    /// rules, the state of the target; then the prompt is held for a Starting session or sent.
    /// The main screen is not touched: no mode, selection, or notice changes (C-3).
    pub(super) fn send_answer(
        &mut self,
        id: &RequestId,
        session: &str,
        text: &str,
        services: &mut Services,
    ) -> (Answer, ControlOutcome) {
        let fail = |failure: ControlFailure, message: ErrorMessage| {
            (
                Answer::failed(id.clone(), message),
                ControlOutcome::Failed(failure),
            )
        };
        // The main session is never served, whether or not it runs (feature 023, MS-14).
        if session.eq_ignore_ascii_case(MAIN_HANDLE) {
            return fail(
                ControlFailure::MainSession,
                ErrorMessage::main_session_send(),
            );
        }
        let target = match resolve(session, &self.projects, &self.sessions, &self.unassigned) {
            Ok(Target::Record(target)) => target,
            Ok(Target::Unassigned(handle)) => {
                return fail(
                    ControlFailure::UnassignedSession,
                    ErrorMessage::unassigned_session(handle.as_str()),
                );
            }
            Err(ResolveError::Unknown { argument }) => {
                return fail(
                    ControlFailure::UnknownSession,
                    ErrorMessage::unknown_session(&argument).nothing_sent(),
                );
            }
            Err(ResolveError::Ambiguous {
                argument,
                candidates,
            }) => {
                return fail(
                    ControlFailure::AmbiguousSession,
                    ErrorMessage::ambiguous_session(&argument, &candidates).nothing_sent(),
                );
            }
        };
        // A resolved record is in the list; if not, nothing is named.
        let Some(record) = self.sessions.get(target) else {
            return fail(
                ControlFailure::UnknownSession,
                ErrorMessage::unknown_session(session).nothing_sent(),
            );
        };
        let name = record.name.clone();
        let status = record.status;
        let full = format!("{}/{name}", self.project_name_of(record));
        let prompt = match prompt::accept(text) {
            Ok(prompt) => prompt,
            Err(refusal) => {
                return fail(
                    ControlFailure::BadPrompt,
                    ErrorMessage::bad_prompt(&refusal),
                );
            }
        };
        if let Err(refusal) = self.check_prompt_target(target, services) {
            self.record_prompt_failed(services, target, &name, refusal.failure());
            return match refusal {
                TargetRefusal::Stopping => fail(
                    ControlFailure::SessionStopping,
                    ErrorMessage::session_stopping(&full),
                ),
                TargetRefusal::Gone => fail(
                    ControlFailure::SessionEnded,
                    ErrorMessage::session_ended(&full),
                ),
                TargetRefusal::HostUnreachable(detail) => fail(
                    ControlFailure::HostFailed,
                    ErrorMessage::prompt_host_failed(&full, &detail),
                ),
            };
        }
        let delivery = if status == SessionStatus::Starting {
            // A hold whose save is unconfirmed is still held; the warning is the main screen's
            // and is not raised for a served request (P-A3).
            match self.hold_prompt(target, &name, prompt, services) {
                Ok(_unconfirmed) => Delivery::Held,
                Err(HoldError::AlreadyHeld) => {
                    return fail(
                        ControlFailure::PromptAlreadyHeld,
                        ErrorMessage::prompt_already_held(&full),
                    );
                }
                Err(HoldError::NotSaved(error)) => {
                    return fail(
                        ControlFailure::NotSaved,
                        ErrorMessage::prompt_not_saved(&full, &error.source.to_string()),
                    );
                }
            }
        } else {
            match self.deliver_prompt(target, &name, &prompt, services) {
                Ok(()) => Delivery::Sent,
                Err(failure) => {
                    return fail(
                        ControlFailure::HostFailed,
                        ErrorMessage::prompt_host_failed(&full, &failure.detail),
                    );
                }
            }
        };
        // A document holds only strings, numbers, booleans and nulls under string keys, which
        // always serialize.
        let document =
            serde_json::to_value(SendDocument::named(full, delivery)).unwrap_or_default();
        (Answer::ok(id.clone(), document), ControlOutcome::Ok)
    }

    /// The answer to a `spawn` request (data-model.md §4) and what the activity log records of
    /// it. The checks run in the order of C-21 and only the first failure is reported; nothing is
    /// created before the last one. The session is then started by the same core as the new-session
    /// form, for `Origin::Control`, so the screen is not touched (C-3).
    pub(super) fn spawn_answer(
        &mut self,
        id: &RequestId,
        request: &SpawnRequest<'_>,
        services: &mut Services,
    ) -> (Answer, ControlOutcome) {
        let fail = |failure: ControlFailure, message: ErrorMessage| {
            (
                Answer::failed(id.clone(), message),
                ControlOutcome::Failed(failure),
            )
        };
        // 1. The project.
        let project = match resolve_project(request.project, &self.projects) {
            Ok(project) => project,
            Err(ProjectResolveError::Unknown { argument }) => {
                return fail(
                    ControlFailure::UnknownProject,
                    ErrorMessage::unknown_project(&argument),
                );
            }
            Err(ProjectResolveError::Ambiguous { argument, paths }) => {
                return fail(
                    ControlFailure::AmbiguousProject,
                    ErrorMessage::ambiguous_project(&argument, &paths),
                );
            }
        };
        // A resolved project is in the list; if not, nothing is named.
        let Some(project) = self
            .projects
            .index_of(project)
            .map(|index| self.projects.projects[index].clone())
        else {
            return fail(
                ControlFailure::UnknownProject,
                ErrorMessage::unknown_project(request.project),
            );
        };
        // 2. The initial prompt, when there is one: an empty value is refused too.
        let prompt = match request.prompt.map(prompt::accept).transpose() {
            Ok(prompt) => prompt,
            Err(refusal) => {
                return fail(
                    ControlFailure::BadPrompt,
                    ErrorMessage::bad_initial_prompt(&refusal),
                );
            }
        };
        let name = request.name.trim();
        let subject = session_subject(name, Some(&project.name));
        // 3. The project directory. The main screen records the same failed creation.
        match dir_state(services.dirs.as_ref(), Path::new(&project.path)) {
            DirState::Present => {}
            DirState::Missing => {
                self.missing.insert(project.id);
                let lines = vec![project_missing_line(&project.name, &project.path)];
                record_failed(services, ErrorAction::CreateSession, &subject, &lines);
                return fail(
                    ControlFailure::ProjectMissing,
                    ErrorMessage::project_missing(&project.name, None),
                );
            }
            DirState::Inconclusive(error) => {
                let lines = no_dir_lines(&project.path, Some(&error));
                record_failed(services, ErrorAction::CreateSession, &subject, &lines);
                return fail(
                    ControlFailure::ProjectMissing,
                    ErrorMessage::project_missing(&project.name, Some(&error.to_string())),
                );
            }
        }
        // 4. The tool: the one asked for, else the user's default, else the first installed.
        let installed = installed_tool_ids(services);
        let chosen = match request.tool {
            Some(argument) => ToolId::parse(argument).filter(|tool| installed.contains(tool)),
            None => self
                .settings
                .default_tool
                .filter(|tool| installed.contains(tool))
                .or_else(|| installed.first().copied()),
        };
        let Some(tool) = chosen else {
            let asked = request.tool.and_then(ToolId::parse);
            let lines = missing_tool_lines(name, asked, &services.tools);
            record_failed(services, ErrorAction::CreateSession, &subject, &lines);
            let message = match request.tool {
                Some(argument) if !installed.is_empty() => {
                    let values: Vec<&str> = installed.iter().map(|tool| tool.as_str()).collect();
                    ErrorMessage::tool_not_installed(argument, &values)
                }
                _ => ErrorMessage::no_tool_installed(&services.tools.display_names()),
            };
            return fail(ControlFailure::ToolUnavailable, message);
        };
        // 5. The session limit, which wins over a bad name.
        let limit = self.settings.session_limit.get();
        if self.sessions.live_count() >= limit {
            return fail(
                ControlFailure::SessionLimit,
                ErrorMessage::session_limit(limit),
            );
        }
        // 6. The name.
        let existing = self
            .sessions
            .in_project(project.id)
            .map(|session| session.name.as_str());
        let name = match validate_session_name(request.name, existing) {
            Ok(name) => name,
            Err(error) => {
                return fail(
                    ControlFailure::InvalidName,
                    ErrorMessage::invalid_name(&error),
                );
            }
        };
        let subject = session_subject(&name, Some(&project.name));
        let full = format!("{}/{name}", project.name);
        // 7. Isolation as the form would pre-select it, then the creation.
        let isolated = request.isolation
            && self.settings.default_isolation
            && matches!(
                services.workspaces.availability(Path::new(&project.path)),
                Availability::Available { .. }
            );
        let spec = StartSpec {
            tool,
            isolated,
            prompt,
        };
        match self.start_session(spec, &project, &name, Origin::Control, services) {
            Ok(started) => {
                let Some(session) = self.sessions.get(started) else {
                    return fail(
                        ControlFailure::NotSaved,
                        ErrorMessage::session_not_saved(&full, &[], None),
                    );
                };
                // A document holds only strings, numbers, booleans and nulls under string keys,
                // which always serialize.
                let document = serde_json::to_value(SpawnDocument::of_record(&project, session))
                    .unwrap_or_default();
                (Answer::ok(id.clone(), document), ControlOutcome::Ok)
            }
            Err(StartError::Workspace(error)) => {
                let lines = create_failure_lines(
                    &name,
                    &error.what,
                    error.detail.as_deref(),
                    &error.rollback,
                );
                record_failed(services, ErrorAction::CreateWorkspace, &subject, &lines);
                record_remaining(
                    services,
                    ErrorAction::RollbackWorkspace,
                    &subject,
                    &error.rollback.remaining,
                );
                let mut detail = vec![error.what.clone()];
                if let Some(text) = &error.detail {
                    detail.extend(text.lines().map(str::to_string));
                }
                detail.extend(remaining_detail_lines(&error.rollback.remaining));
                let remains = (!error.rollback.is_clean()).then(|| {
                    format!(
                        "undoing the attempt also failed; these remain: {}. Remove them yourself",
                        remaining_items(&error.rollback.remaining)
                    )
                });
                fail(
                    ControlFailure::WorkspaceFailed,
                    ErrorMessage::workspace_failed(&full, &detail, remains.as_deref()),
                )
            }
            Err(StartError::Inline {
                lines,
                cause,
                remains,
            }) => {
                // The first line is the main screen's summary; the rest is the reason and the
                // rollback text.
                let detail = match cause {
                    StartCause::Check => &lines[..],
                    StartCause::Host | StartCause::NotSaved => lines.get(1..).unwrap_or_default(),
                };
                match cause {
                    StartCause::Check | StartCause::Host => fail(
                        ControlFailure::HostFailed,
                        ErrorMessage::session_host_failed(&full, detail, remains.as_deref()),
                    ),
                    StartCause::NotSaved => fail(
                        ControlFailure::NotSaved,
                        ErrorMessage::session_not_saved(&full, detail, remains.as_deref()),
                    ),
                }
            }
        }
    }

    /// The answer to a `stop` request for `session` (data-model.md §6) and what the activity log
    /// records of it. It starts the same polite-then-forced sequence as the stop key, with no
    /// confirmation, and answers when the hang-up is sent, not when the agent has ended (C-13).
    /// The main screen is not touched: no mode, selection, or notice changes (C-3).
    pub(super) fn stop_answer(
        &mut self,
        id: &RequestId,
        session: &str,
        services: &mut Services,
    ) -> (Answer, ControlOutcome) {
        let fail = |failure: ControlFailure, message: ErrorMessage| {
            (
                Answer::failed(id.clone(), message.session_unchanged()),
                ControlOutcome::Failed(failure),
            )
        };
        // The main session is never stopped through the control interface (feature 023, MS-14).
        if session.eq_ignore_ascii_case(MAIN_HANDLE) {
            return fail(
                ControlFailure::MainSession,
                ErrorMessage::main_session_stop(),
            );
        }
        let (full, begun) = match resolve(session, &self.projects, &self.sessions, &self.unassigned)
        {
            Ok(Target::Record(target)) => {
                // A resolved record is in the list; if not, nothing is named.
                let Some(record) = self.sessions.get(target) else {
                    return fail(
                        ControlFailure::UnknownSession,
                        ErrorMessage::unknown_session(session),
                    );
                };
                let full = format!("{}/{}", self.project_name_of(record), record.name);
                (full, self.begin_stop(target, services))
            }
            Ok(Target::Unassigned(handle)) => {
                let full = handle.as_str().to_string();
                // Only a Working row has an agent to stop, unless its stop is running already.
                let working = self
                    .unassigned
                    .get(&handle)
                    .is_some_and(|row| row.status == SessionStatus::Working);
                let begun = if working || self.unassigned_stops.contains_key(&handle) {
                    self.begin_unassigned_stop(&handle, StopThen::MarkExited, services)
                } else {
                    Err(StopRefusal::Ended)
                };
                (full, begun)
            }
            Err(ResolveError::Unknown { argument }) => {
                return fail(
                    ControlFailure::UnknownSession,
                    ErrorMessage::unknown_session(&argument),
                );
            }
            Err(ResolveError::Ambiguous {
                argument,
                candidates,
            }) => {
                return fail(
                    ControlFailure::AmbiguousSession,
                    ErrorMessage::ambiguous_session(&argument, &candidates),
                );
            }
        };
        let outcome = match begun {
            Ok(StopBegun::Stopping) => StopOutcome::Stopping,
            Ok(StopBegun::AlreadyStopping) => StopOutcome::AlreadyStopping,
            Ok(StopBegun::Exited) => StopOutcome::Exited,
            Err(StopRefusal::Ended) => {
                return fail(
                    ControlFailure::SessionEnded,
                    ErrorMessage::session_ended(&full),
                );
            }
            Err(StopRefusal::HostFailed(failure)) => {
                return fail(
                    ControlFailure::HostFailed,
                    ErrorMessage::stop_host_failed(&full, &failure.detail),
                );
            }
            Err(StopRefusal::SignalFailed(error)) => {
                return fail(
                    ControlFailure::SignalFailed,
                    ErrorMessage::stop_signal_failed(&full, &error.to_string()),
                );
            }
        };
        // A document holds only strings, numbers, booleans and nulls under string keys, which
        // always serialize.
        let document = serde_json::to_value(StopDocument::named(full, outcome)).unwrap_or_default();
        (Answer::ok(id.clone(), document), ControlOutcome::Ok)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use serde_json::{Value, json};

    use super::*;
    use crate::activity::{ControlVerb, Entry, ErrorAction, MemoryLog, PromptFailure};
    use crate::control::{ErrorMessage, Request};
    use crate::main_session::MainSession;
    use std::path::PathBuf;

    use crate::process::{GroupSignal, RecordingSignals};
    use crate::projects::{ProjectId, ProjectList};
    use crate::session_host::Liveness;
    use crate::session_host::fake::{HostCall, ScriptedHost, listing, listing_named, unknown};
    use crate::sessions::stop::{StopPhase, StopThen, Stopping};
    use crate::sessions::{SessionId, SessionStatus};
    use crate::sessions::{SessionList, ToolId};
    use crate::ui::testing::{
        FakeTimer, MemoryInbox, MemorySink, ProjectDir, SharedClock, adapter_without_detection,
        failed_workspace, install_tools, isolation_available, made_workspace, put_screen,
        register_project, script_workspaces, send_failure, services_with_inbox, sessions_holding,
        set_default_isolation, set_default_tool, set_project_dir, set_session_limit,
        unassigned_rows,
    };
    use crate::ui::{Mode, Notice, Selected};
    use crate::workspace::fake::{ScriptedWorkspaces, WorkspaceCall};
    use crate::workspace::{Remaining, RollbackReport};

    const BASE: u64 = 1_800_000_000;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// An app over the doubles the control tests use, with the inbox and the log kept in hand.
    struct Rig {
        app: App,
        services: Services,
        inbox: MemoryInbox,
        log: MemoryLog,
        sink: MemorySink,
        host: ScriptedHost,
        /// The end signals `services` sends.
        signals: RecordingSignals,
        /// The fake workspace gateway of `services`.
        workspaces: ScriptedWorkspaces,
        /// The poll timer of `services`, kept to read the time and to move it.
        timer: FakeTimer,
        /// The folder the session tools are found in, kept alive for the test.
        _bin: Option<tempfile::TempDir>,
        /// Requests served so far: the next request id and the next control check time.
        served: u64,
    }

    impl Rig {
        fn new() -> Self {
            let (services, inbox) = services_with_inbox();
            let log = MemoryLog::default();
            let sink = MemorySink::default();
            let host = ScriptedHost::new();
            let workspaces = ScriptedWorkspaces::new();
            let signals = RecordingSignals::new();
            let timer = FakeTimer::default();
            let services = Services {
                activity: Box::new(log.clone()),
                clock: Box::new(SharedClock::new(at(BASE))),
                timer: Box::new(timer.clone()),
                signals: Box::new(signals.clone()),
                sink: Box::new(sink.clone()),
                host: Box::new(host.clone()),
                workspaces: Box::new(workspaces.clone()),
                ..services
            };
            Self {
                app: App::default(),
                services,
                inbox,
                log,
                sink,
                host,
                signals,
                workspaces,
                timer,
                _bin: None,
                served: 0,
            }
        }

        /// One project `/work/api` with `one` (id 1) in `status`, holding `held`, and `two` (id 2)
        /// Working. The host lists both alive, and the first poll is due at one second.
        fn over(status: SessionStatus, held: Option<&str>) -> Self {
            let mut rig = Self::new();
            let projects = ProjectList::default()
                .with_added("/work/api", true)
                .expect("a project");
            rig.app = App::with_projects(Vec::new(), projects);
            rig.app.sessions = sessions_holding(&[
                (1, 1, "one", status, held),
                (2, 1, "two", SessionStatus::Working, None),
            ]);
            rig.app.next_poll = Some(Duration::from_secs(1));
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig
        }

        /// Serves one `send` request and returns its answer. Each call is a new control check.
        fn send(&mut self, session: &str, text: &str) -> Answer {
            self.serve("send", Request::send(session, text))
        }

        /// Serves `request` alone in a control check of its own and returns its answer.
        fn serve(&mut self, verb: &str, request: Request) -> Answer {
            self.served += 1;
            let id = format!("{verb}-{}", self.served);
            self.inbox.add_request(&id, &request.encode(), at(BASE - 1));
            self.check(10_000 + self.served * 1_000);
            self.answers()
                .into_iter()
                .find(|answer| answer.id.as_str() == id)
                .expect("the request is answered")
        }

        /// What the host was sent, as text.
        fn sent(&self) -> Vec<String> {
            self.host.sent().into_iter().map(|(_, text)| text).collect()
        }

        fn status(&self) -> SessionStatus {
            self.app.sessions.get(SessionId(1)).expect("one").status
        }

        fn held(&self) -> Option<String> {
            self.app
                .sessions
                .get(SessionId(1))
                .expect("one")
                .pending_prompt
                .as_ref()
                .map(|text| text.as_str().to_string())
        }

        fn tick(&mut self, now: Duration) {
            self.app.tick(now, &mut self.services);
        }

        /// The entries about a prompt: what the main screen records of a send.
        fn prompt_entries(&self) -> Vec<Entry> {
            self.log
                .entries()
                .into_iter()
                .map(|(_, entry)| entry)
                .filter(|entry| {
                    matches!(entry, Entry::PromptSent { .. } | Entry::PromptFailed { .. })
                })
                .collect()
        }

        fn request(&self, id: &str, body: &str) {
            self.inbox.add_request(id, body.as_bytes(), at(BASE - 1));
        }

        /// Runs the control check due at `now` milliseconds.
        fn check(&mut self, now_ms: u64) {
            self.app
                .serve_control(Duration::from_millis(now_ms), &mut self.services);
        }

        /// The `(verb, session, outcome)` of every control entry, in order.
        fn control_entries(&self) -> Vec<(ControlVerb, Option<String>, ControlOutcome)> {
            self.log
                .entries()
                .into_iter()
                .filter_map(|(_, entry)| match entry {
                    Entry::ControlRequest {
                        verb,
                        session,
                        outcome,
                    } => Some((verb, session, outcome)),
                    _ => None,
                })
                .collect()
        }

        fn answers(&self) -> Vec<Answer> {
            self.inbox
                .answers()
                .iter()
                .map(|(_, bytes)| Answer::decode(bytes).expect("an answer"))
                .collect()
        }
    }

    const SEND: &str = r#"{"verb":"send","session":"api/fix","prompt":"yes"}"#;
    const SPAWN: &str = r#"{"verb":"spawn","project":"api","name":"fix-login"}"#;
    const STOP: &str = r#"{"verb":"stop","session":"fix-login"}"#;

    #[test]
    fn send_spawn_and_stop_are_routed_and_answered_exactly_once() {
        let mut rig = Rig::new();
        rig.request("a-send", SEND);
        rig.request("b-spawn", SPAWN);
        rig.request("c-stop", STOP);
        rig.check(0);
        let answers = rig.answers();
        let ids: Vec<&str> = answers.iter().map(|answer| answer.id.as_str()).collect();
        assert_eq!(ids, ["a-send", "b-spawn", "c-stop"]);
        assert!(rig.inbox.requests_left().is_empty());
        // A second check finds nothing to serve again.
        rig.check(500);
        assert_eq!(rig.answers().len(), 3);
        assert_eq!(rig.control_entries().len(), 3);
    }

    #[test]
    fn each_acting_request_records_one_control_entry_with_its_argument() {
        let mut rig = Rig::new();
        rig.request("a", SEND);
        rig.request(
            "b",
            r#"{"verb":"spawn","project":"/p/api","name":"Fix Me"}"#,
        );
        rig.request("c", STOP);
        rig.check(0);
        let entries = rig.control_entries();
        let verbs_and_sessions: Vec<(ControlVerb, Option<&str>)> = entries
            .iter()
            .map(|(verb, session, _)| (*verb, session.as_deref()))
            .collect();
        assert_eq!(
            verbs_and_sessions,
            [
                (ControlVerb::Send, Some("api/fix")),
                (ControlVerb::Spawn, Some("/p/api/Fix Me")),
                (ControlVerb::Stop, Some("fix-login")),
            ]
        );
    }

    #[test]
    fn a_failed_answer_write_discards_an_acting_request_and_never_repeats_it() {
        for (body, verb) in [
            (SEND, ControlVerb::Send),
            (SPAWN, ControlVerb::Spawn),
            (STOP, ControlVerb::Stop),
        ] {
            let mut rig = Rig::new();
            rig.request("act", body);
            rig.inbox.fail_answers(true);
            rig.check(0);
            // The request is gone at once, whatever the answer did.
            assert!(rig.inbox.requests_left().is_empty(), "{verb:?}");
            assert_eq!(rig.inbox.deleted(), ["act.json"], "{verb:?}");
            assert!(rig.inbox.answers().is_empty(), "{verb:?}");
            let entries = rig.control_entries();
            assert_eq!(entries.len(), 1, "{verb:?}");
            assert_eq!(entries[0].0, verb);
            assert_eq!(
                entries[0].2,
                ControlOutcome::Failed(ControlFailure::AnswerNotWritten)
            );
            // A second check, even with answers working again, does not serve it a second time.
            rig.inbox.fail_answers(false);
            rig.check(500);
            assert!(rig.inbox.answers().is_empty(), "{verb:?}");
            assert_eq!(rig.control_entries().len(), 1, "{verb:?}");
        }
    }

    #[test]
    fn a_failed_answer_write_keeps_a_read_for_the_next_check() {
        let mut rig = Rig::new();
        rig.request("read", r#"{"verb":"list"}"#);
        rig.inbox.fail_answers(true);
        rig.check(0);
        assert_eq!(rig.inbox.requests_left(), ["read.json"]);
        let entries = rig.control_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].2,
            ControlOutcome::Failed(ControlFailure::AnswerNotWritten)
        );
        rig.inbox.fail_answers(false);
        rig.check(500);
        assert_eq!(rig.answers().len(), 1);
        assert!(rig.inbox.requests_left().is_empty());
        let entries = rig.control_entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].2, ControlOutcome::Ok);
    }

    #[test]
    fn an_unknown_verb_with_a_failed_answer_write_stays_like_a_read() {
        let mut rig = Rig::new();
        rig.request("odd", r#"{"verb":"restart"}"#);
        rig.inbox.fail_answers(true);
        rig.check(0);
        assert_eq!(rig.inbox.requests_left(), ["odd.json"]);
    }

    // ---- send (US1, data-model.md §5) ----

    const TEXT: &str = "yes, run the tests";

    fn document(answer: &Answer) -> &Value {
        assert!(answer.ok, "{:?}", answer.error);
        answer
            .document
            .as_ref()
            .expect("an ok answer has a document")
    }

    fn failure(answer: &Answer) -> &ErrorMessage {
        assert!(!answer.ok);
        assert!(answer.document.is_none());
        answer.error.as_ref().expect("a failed answer has an error")
    }

    /// The outcome of the last control entry.
    fn last_outcome(rig: &Rig) -> ControlOutcome {
        rig.control_entries().pop().expect("a control entry").2
    }

    fn sent_entry() -> Entry {
        Entry::PromptSent {
            session: "one".to_string(),
            project: "api".to_string(),
        }
    }

    fn failed_entry(reason: PromptFailure) -> Entry {
        Entry::PromptFailed {
            session: "one".to_string(),
            project: "api".to_string(),
            reason,
        }
    }

    /// A refusal: the failure code of its control entry, the answer's `unchanged`, and nothing
    /// sent.
    fn assert_refused(rig: &Rig, answer: &Answer, code: ControlFailure) {
        assert_eq!(failure(answer).unchanged, "nothing was sent");
        assert_eq!(last_outcome(rig), ControlOutcome::Failed(code));
        assert!(rig.host.sent().is_empty());
    }

    #[test]
    fn a_waiting_idle_or_working_target_is_sent_the_exact_text_once() {
        for status in [
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Working,
        ] {
            let mut rig = Rig::over(status, None);
            let answer = rig.send("one", TEXT);
            assert_eq!(
                document(&answer),
                &json!({"version": 1, "session": "api/one", "delivery": "sent"}),
                "{status:?}"
            );
            assert_eq!(
                rig.host.sent(),
                [(
                    crate::session_host::Handle::of(SessionId(1)),
                    TEXT.to_string()
                )],
                "{status:?}"
            );
            assert_eq!(rig.prompt_entries(), [sent_entry()], "{status:?}");
            assert_eq!(last_outcome(&rig), ControlOutcome::Ok, "{status:?}");
            // Nothing else changed: no save, no notice, no mode change, same status.
            assert!(rig.sink.saved().is_empty(), "{status:?}");
            assert!(rig.app.notices.is_empty(), "{status:?}");
            assert_eq!(rig.status(), status);
        }
    }

    #[test]
    fn serving_a_send_leaves_the_screen_state_alone() {
        let mut rig = Rig::over(SessionStatus::Waiting, None);
        rig.app.selected = Some(super::super::Selected::Session(SessionId(2)));
        let (mode, selected) = (rig.app.mode.clone(), rig.app.selected.clone());
        rig.send("one", TEXT);
        assert_eq!(rig.app.mode, mode);
        assert_eq!(rig.app.selected, selected);
        let mut starting = Rig::over(SessionStatus::Starting, None);
        starting.send("one", TEXT);
        assert_eq!(starting.app.mode, mode);
        assert!(starting.app.notices.is_empty());
    }

    #[test]
    fn a_starting_target_holds_the_prompt_and_the_next_idle_tick_delivers_it() {
        let mut rig = Rig::over(SessionStatus::Starting, None);
        let answer = rig.send("one", TEXT);
        assert_eq!(
            document(&answer),
            &json!({"version": 1, "session": "api/one", "delivery": "held"})
        );
        // Kept, saved before it was announced, never sent, and not recorded as sent yet.
        assert_eq!(rig.held().as_deref(), Some(TEXT));
        assert_eq!(rig.sink.saved_prompt(1), Some(Some(TEXT.to_string())));
        assert!(rig.host.sent().is_empty());
        assert!(rig.prompt_entries().is_empty());
        assert_eq!(last_outcome(&rig), ControlOutcome::Ok);
        assert!(rig.app.notices.is_empty());

        put_screen(&rig.host, 1, "idle");
        rig.tick(Duration::from_secs(1));
        rig.tick(Duration::from_millis(1_500));
        assert_eq!(rig.status(), SessionStatus::Idle);
        assert_eq!(rig.sent(), [TEXT]);
        assert_eq!(rig.held(), None);
        assert_eq!(rig.prompt_entries(), [sent_entry()]);
    }

    #[test]
    fn a_starting_target_of_a_tool_without_detection_is_sent_to_at_once() {
        // Such a session is Working from the first tick on; it never shows Starting (spec C-6).
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.services.adapter = adapter_without_detection;
        put_screen(&rig.host, 1, "anything");
        rig.tick(Duration::from_secs(1));
        assert_eq!(rig.status(), SessionStatus::Working);
        let answer = rig.send("one", TEXT);
        assert_eq!(document(&answer)["delivery"], "sent");
        assert_eq!(rig.sent(), [TEXT]);
        assert_eq!(rig.held(), None);
    }

    #[test]
    fn a_target_that_left_starting_with_a_held_prompt_takes_the_send_at_once() {
        let mut rig = Rig::over(SessionStatus::Starting, Some("held one"));
        rig.app.sessions =
            rig.app
                .sessions
                .with_displayed(&[(SessionId(1), SessionStatus::Working, 5)]);
        let answer = rig.send("one", TEXT);
        assert_eq!(document(&answer)["delivery"], "sent");
        assert_eq!(rig.sent(), [TEXT]);
        // The held prompt stays held for the first Idle.
        assert_eq!(rig.held().as_deref(), Some("held one"));
        assert!(rig.sink.saved().is_empty());
    }

    #[test]
    fn line_endings_are_normalised_and_trailing_line_breaks_dropped() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.send("one", "a\r\nb\n\n");
        assert_eq!(rig.sent(), ["a\nb"]);
    }

    #[test]
    fn quotes_substitutions_line_breaks_and_non_ascii_arrive_unchanged() {
        let text = "say \"hi\" 'there' $(rm -rf /) `ls` ${HOME}\nline two\t— café 日本 \u{1f600}";
        let mut rig = Rig::over(SessionStatus::Idle, None);
        let answer = rig.send("one", text);
        assert_eq!(document(&answer)["delivery"], "sent");
        assert_eq!(rig.sent(), [text]);
        let held = {
            let mut rig = Rig::over(SessionStatus::Starting, None);
            rig.send("one", text);
            rig.held()
        };
        assert_eq!(held.as_deref(), Some(text));
    }

    #[test]
    fn an_exited_target_is_refused_as_ended() {
        let mut rig = Rig::over(SessionStatus::Exited, None);
        let answer = rig.send("one", TEXT);
        assert_eq!(failure(&answer).failed, "the session api/one has ended");
        assert_refused(&rig, &answer, ControlFailure::SessionEnded);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::SessionGone)]
        );
    }

    #[test]
    fn a_target_being_stopped_is_refused() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.app.stopping.insert(
            SessionId(1),
            Stopping::requested(
                SessionId(1),
                7,
                Duration::ZERO,
                &rig.services.timing,
                StopThen::MarkExited,
            ),
        );
        let answer = rig.send("one", TEXT);
        assert_eq!(failure(&answer).failed, "api/one is being stopped");
        assert_refused(&rig, &answer, ControlFailure::SessionStopping);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::Stopping)]
        );
    }

    #[test]
    fn a_second_prompt_for_a_starting_target_is_refused_and_the_first_stays() {
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.send("one", "first");
        let saved = rig.sink.saved().len();
        let answer = rig.send("one", "second");
        assert_eq!(
            failure(&answer).failed,
            "api/one already holds a prompt for when it is ready"
        );
        assert_refused(&rig, &answer, ControlFailure::PromptAlreadyHeld);
        assert_eq!(rig.held().as_deref(), Some("first"));
        assert_eq!(rig.sink.saved().len(), saved);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::AlreadyHeld)]
        );
    }

    #[test]
    fn a_bad_prompt_is_refused_before_any_host_query_and_never_quoted() {
        let long = "a".repeat(50_001);
        let cases = [
            ("", "the prompt is empty"),
            (" \t\r\n ", "the prompt is empty"),
            (long.as_str(), "the prompt is longer than 50000 characters"),
            (
                "secret-token \u{1b}[31m",
                "the prompt contains a control character",
            ),
        ];
        for (text, rule) in cases {
            let mut rig = Rig::over(SessionStatus::Idle, None);
            let answer = rig.send("one", text);
            assert_eq!(failure(&answer).failed, rule);
            assert_refused(&rig, &answer, ControlFailure::BadPrompt);
            // The host was not asked anything, and nothing was saved.
            assert!(rig.host.calls().is_empty(), "{rule}");
            assert!(rig.sink.saved().is_empty(), "{rule}");
            assert!(rig.prompt_entries().is_empty(), "{rule}");
            let encoded = String::from_utf8(answer.encode()).expect("UTF-8");
            assert!(!encoded.contains("secret-token"), "{encoded}");
        }
        // A prompt of exactly 50,000 characters is accepted.
        let mut rig = Rig::over(SessionStatus::Idle, None);
        let answer = rig.send("one", &"a".repeat(50_000));
        assert_eq!(document(&answer)["delivery"], "sent");
    }

    #[test]
    fn an_unknown_or_ambiguous_session_is_refused_with_the_021_messages() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        let answer = rig.send("nope", TEXT);
        assert_eq!(failure(&answer).failed, "no session matches \"nope\"");
        assert_refused(&rig, &answer, ControlFailure::UnknownSession);

        let projects = ProjectList::default()
            .with_added("/work/api", true)
            .and_then(|list| list.with_added("/work/web", true))
            .expect("projects");
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.app.projects = projects;
        rig.app.sessions = sessions_holding(&[
            (1, 1, "one", SessionStatus::Idle, None),
            (3, 2, "one", SessionStatus::Idle, None),
        ]);
        let answer = rig.send("one", TEXT);
        assert_eq!(
            failure(&answer).failed,
            "\"one\" matches more than one session"
        );
        assert_refused(&rig, &answer, ControlFailure::AmbiguousSession);
        // A qualified name picks one.
        rig.host
            .script_liveness([listing(&[(1, 7, false), (3, 9, false)])]);
        let answer = rig.send("web/one", TEXT);
        assert_eq!(document(&answer)["session"], "web/one");
    }

    #[test]
    fn an_unassigned_target_is_refused_without_a_host_call() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.app.unassigned = unassigned_rows(&[("oxherd-7", 9, false)]);
        for text in [TEXT, ""] {
            let answer = rig.send("oxherd-7", text);
            assert_eq!(
                failure(&answer).failed,
                "oxherd-7 was not started by oxherd"
            );
            assert_refused(&rig, &answer, ControlFailure::UnassignedSession);
        }
        assert!(rig.host.calls().is_empty());
        assert!(rig.sink.saved().is_empty());
    }

    #[test]
    fn the_checks_run_in_the_order_of_p_a1() {
        // The prompt rules come before the state of the target.
        let mut rig = Rig::over(SessionStatus::Exited, None);
        let answer = rig.send("one", "");
        assert_eq!(failure(&answer).failed, "the prompt is empty");
        assert!(rig.host.calls().is_empty());
        // The session is resolved before the prompt is read.
        let answer = rig.send("nope", "");
        assert_eq!(failure(&answer).failed, "no session matches \"nope\"");
    }

    #[test]
    fn an_ended_or_missing_pane_is_refused_as_ended_with_nothing_sent() {
        for liveness in [
            listing(&[(1, 7, true), (2, 8, false)]),
            listing(&[(2, 8, false)]),
            Liveness::NoServer,
        ] {
            let mut rig = Rig::over(SessionStatus::Working, None);
            rig.host.script_liveness([liveness]);
            let answer = rig.send("one", TEXT);
            assert_eq!(failure(&answer).failed, "the session api/one has ended");
            assert_refused(&rig, &answer, ControlFailure::SessionEnded);
            assert_eq!(
                rig.prompt_entries(),
                [failed_entry(PromptFailure::SessionGone)]
            );
        }
    }

    #[test]
    fn an_unknown_liveness_is_a_host_failure_with_the_host_reason() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.host.script_liveness([unknown("no answer from tmux")]);
        let answer = rig.send("one", TEXT);
        let error = failure(&answer);
        assert_eq!(error.failed, "the prompt could not be sent to api/one");
        assert!(
            error
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("no answer from tmux")),
            "{error:?}"
        );
        assert_refused(&rig, &answer, ControlFailure::HostFailed);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::HostUnreachable)]
        );
    }

    #[test]
    fn a_host_that_refuses_the_input_is_a_host_failure_and_never_quotes_the_text() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.host.push_send(Err(send_failure("no such pane")));
        let answer = rig.send("one", "secret-token please");
        let error = failure(&answer);
        assert_eq!(error.failed, "the prompt could not be sent to api/one");
        assert_eq!(error.detail.as_deref(), Some("no such pane"));
        assert_refused(&rig, &answer, ControlFailure::HostFailed);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::HostRefused)]
        );
        let encoded = String::from_utf8(answer.encode()).expect("UTF-8");
        assert!(!encoded.contains("secret-token"), "{encoded}");
        assert!(!format!("{:?}", rig.log.entries()).contains("secret-token"));
    }

    #[test]
    fn a_held_prompt_that_cannot_be_saved_holds_nothing() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.services.sink = Box::new(sink.clone());
        let answer = rig.send("one", TEXT);
        let error = failure(&answer);
        assert_eq!(error.failed, "the prompt for api/one could not be held");
        assert!(
            error
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("No space left on device")),
            "{error:?}"
        );
        assert_refused(&rig, &answer, ControlFailure::NotSaved);
        // The saved state and the memory are unchanged.
        assert_eq!(rig.held(), None);
        assert_eq!(sink.saved_prompt(1), None);
        assert_eq!(
            rig.prompt_entries(),
            [failed_entry(PromptFailure::NotSaved)]
        );
        // Once the disk has room, the same send holds it.
        sink.heal();
        let answer = rig.send("one", TEXT);
        assert_eq!(document(&answer)["delivery"], "held");
        assert_eq!(rig.held().as_deref(), Some(TEXT));
    }

    #[test]
    fn a_hold_whose_save_is_unconfirmed_answers_held_and_raises_no_notice_for_the_send() {
        let sink = MemorySink::failing(true, "sync failed");
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.services.sink = Box::new(sink);
        let answer = rig.send("one", TEXT);
        assert_eq!(document(&answer)["delivery"], "held");
        assert_eq!(rig.held().as_deref(), Some(TEXT));
        assert!(rig.sent().is_empty());
        // The prompt is not announced on the main screen (P-A3).
        assert!(rig.app.notices.iter().all(|notice| {
            notice
                .lines
                .iter()
                .all(|line| !line.contains("Prompt held"))
        }));
    }

    #[test]
    fn a_send_asks_the_host_once_and_sends_once() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.send("one", TEXT);
        let calls = rig.host.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| matches!(call, HostCall::Liveness))
                .count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| matches!(call, HostCall::SendText { .. }))
                .count(),
            1
        );
    }

    // ---- spawn (US2, data-model.md §4) ----

    const PROMPT: &str = "fix the login test";

    impl Rig {
        /// Project `api` (`/work/api`, present) with `claude` installed, isolation available, and
        /// the workspace of `fix-login` ready to be made. The first poll is due at one second.
        fn spawning() -> Self {
            let mut rig = Self::new();
            rig._bin = Some(install_tools(&mut rig.services, &["claude"]));
            register_project(
                &mut rig.app,
                &mut rig.services,
                "/work/api",
                ProjectDir::Present,
            );
            rig.workspaces = script_workspaces(
                &mut rig.services,
                isolation_available(),
                vec![Ok(made_workspace("/work/api", "fix-login"))],
            );
            rig.app.next_poll = Some(Duration::from_secs(1));
            rig
        }

        /// Serves a `spawn` with the options the command line has and returns its answer.
        fn spawn_with(
            &mut self,
            project: &str,
            name: &str,
            tool: Option<&str>,
            isolation: bool,
            prompt: Option<&str>,
        ) -> Answer {
            self.serve(
                "spawn",
                Request::spawn(project, name, tool, isolation, prompt),
            )
        }

        /// Serves `spawn <project> <name>` with every option at its default.
        fn spawn(&mut self, project: &str, name: &str) -> Answer {
            self.spawn_with(project, name, None, true, None)
        }

        fn entries(&self) -> Vec<Entry> {
            self.log
                .entries()
                .into_iter()
                .map(|(_, entry)| entry)
                .collect()
        }

        /// The entries of failed actions with their action.
        fn failed_actions(&self) -> Vec<ErrorAction> {
            self.entries()
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Failed { action, .. } => Some(action),
                    _ => None,
                })
                .collect()
        }

        fn workspace_calls(&self) -> Vec<WorkspaceCall> {
            self.workspaces.calls()
        }

        /// No agent, no record, and nothing saved.
        fn no_session(&self, sessions: &SessionList) {
            assert!(self.host.create_requests().is_empty(), "no agent");
            assert!(self.sink.saved().is_empty(), "nothing saved");
            assert_eq!(&self.app.sessions, sessions, "no record");
        }

        /// Nothing was created: no workspace either.
        fn created_nothing(&self, sessions: &SessionList) {
            assert!(
                self.workspace_calls()
                    .iter()
                    .all(|call| !matches!(call, WorkspaceCall::Create(_))),
                "no workspace"
            );
            self.no_session(sessions);
        }
    }

    /// A refused `spawn`: the failure code of its control entry, the answer's `failed` text, and
    /// `unchanged`.
    fn assert_spawn_refused(rig: &Rig, answer: &Answer, code: ControlFailure, failed: &str) {
        assert_eq!(failure(answer).failed, failed);
        assert_eq!(failure(answer).unchanged, "nothing was created");
        assert_eq!(last_outcome(rig), ControlOutcome::Failed(code));
    }

    fn seeded(rig: &mut Rig, rows: &[(u64, &str, SessionStatus)]) -> SessionList {
        let rows: Vec<_> = rows
            .iter()
            .map(|&(id, name, status)| (id, 1, name, status, None))
            .collect();
        rig.app.sessions = sessions_holding(&rows);
        rig.app.sessions.clone()
    }

    #[test]
    fn an_unknown_project_is_refused_and_quoted_as_given() {
        let mut rig = Rig::spawning();
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("no\u{1b}pe", "fix-login");
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::UnknownProject,
            "no project matches \"nope\"",
        );
        assert_eq!(
            failure(&answer).next,
            "run oxherd ctl list to see the project names"
        );
        rig.created_nothing(&before);
        assert!(rig.failed_actions().is_empty(), "the screen records none");
    }

    #[test]
    fn a_project_name_shared_by_two_projects_is_refused_with_every_directory() {
        let mut rig = Rig::spawning();
        register_project(
            &mut rig.app,
            &mut rig.services,
            "/other/api",
            ProjectDir::Present,
        );
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("API", "fix-login");
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::AmbiguousProject,
            "\"API\" matches more than one project",
        );
        assert_eq!(
            failure(&answer).detail.as_deref(),
            Some("/work/api\n/other/api")
        );
        rig.created_nothing(&before);
        // The directory names one of them.
        let answer = rig.spawn_with("/OTHER/API/", "fix-login", None, false, None);
        assert_eq!(document(&answer)["project_path"], "/other/api");
    }

    #[test]
    fn a_project_whose_directory_is_missing_is_refused_and_marked_missing() {
        let mut rig = Rig::spawning();
        set_project_dir(&mut rig.services, ProjectDir::Missing);
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("api", "fix-login");
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::ProjectMissing,
            "the directory of project api is missing",
        );
        assert!(rig.app.missing.contains(&ProjectId(1)));
        assert_eq!(rig.failed_actions(), [ErrorAction::CreateSession]);
        rig.created_nothing(&before);
    }

    #[test]
    fn a_project_directory_that_cannot_be_checked_is_refused_with_the_os_reason() {
        let mut rig = Rig::spawning();
        set_project_dir(&mut rig.services, ProjectDir::Inconclusive);
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("api", "fix-login");
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::ProjectMissing,
            "the directory of project api could not be checked",
        );
        assert_eq!(
            failure(&answer).detail.as_deref(),
            Some("Permission denied (os error 13)")
        );
        assert!(rig.app.missing.is_empty(), "an unclear check marks nothing");
        assert_eq!(rig.failed_actions(), [ErrorAction::CreateSession]);
        rig.created_nothing(&before);
    }

    #[test]
    fn an_empty_or_blank_initial_prompt_is_refused() {
        for prompt in ["", "   ", " \t\n "] {
            let mut rig = Rig::spawning();
            let before = rig.app.sessions.clone();
            let answer = rig.spawn_with("api", "fix-login", None, true, Some(prompt));
            assert_spawn_refused(
                &rig,
                &answer,
                ControlFailure::BadPrompt,
                "the initial prompt is empty",
            );
            assert_eq!(
                failure(&answer).next,
                "fix the prompt, or leave out --prompt"
            );
            rig.created_nothing(&before);
        }
        let mut rig = Rig::spawning();
        let answer = rig.spawn_with("api", "fix-login", None, true, Some("a\u{1b}b"));
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::BadPrompt,
            "the initial prompt contains a control character",
        );
    }

    #[test]
    fn no_installed_tool_is_refused() {
        let mut rig = Rig::spawning();
        rig._bin = Some(install_tools(&mut rig.services, &[]));
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("api", "fix-login");
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::ToolUnavailable,
            "no agent tool is installed",
        );
        assert_eq!(rig.failed_actions(), [ErrorAction::CreateSession]);
        rig.created_nothing(&before);
    }

    #[test]
    fn a_tool_that_is_not_installed_or_not_spelled_exactly_is_refused_with_the_installed_values() {
        for tool in ["Claude", "vim", "antigravity", ""] {
            let mut rig = Rig::spawning();
            let before = rig.app.sessions.clone();
            let answer = rig.spawn_with("api", "fix-login", Some(tool), true, None);
            assert_spawn_refused(
                &rig,
                &answer,
                ControlFailure::ToolUnavailable,
                &format!("the tool \"{tool}\" is not installed"),
            );
            assert_eq!(failure(&answer).next, "use --tool with one of: claude");
            assert_eq!(
                rig.failed_actions(),
                [ErrorAction::CreateSession],
                "{tool:?}"
            );
            rig.created_nothing(&before);
        }
    }

    #[test]
    fn a_default_tool_that_is_not_installed_falls_back_to_the_first_installed_tool() {
        let mut rig = Rig::spawning();
        set_default_tool(&mut rig.app, Some(ToolId::Antigravity));
        let answer = rig.spawn_with("api", "fix-login", None, false, None);
        assert_eq!(document(&answer)["tool"], "claude");
        let saved = rig.sink.saved();
        assert_eq!(saved[0].sessions[0].tool, "claude");
        assert_eq!(
            rig.app.settings.default_tool,
            Some(ToolId::Antigravity),
            "the saved default is never written"
        );
    }

    #[test]
    fn the_default_tool_is_used_when_installed_and_else_the_first_installed() {
        for (default, expected) in [
            (Some(ToolId::Antigravity), "antigravity"),
            (Some(ToolId::ClaudeCode), "claude"),
            (None, "claude"),
        ] {
            let mut rig = Rig::spawning();
            rig._bin = Some(install_tools(&mut rig.services, &["claude", "agy"]));
            set_default_tool(&mut rig.app, default);
            let answer = rig.spawn_with("api", "fix-login", None, false, None);
            assert_eq!(document(&answer)["tool"], expected, "{default:?}");
        }
        let mut rig = Rig::spawning();
        rig._bin = Some(install_tools(&mut rig.services, &["claude", "agy"]));
        let answer = rig.spawn_with("api", "fix-login", Some("antigravity"), false, None);
        assert_eq!(document(&answer)["tool"], "antigravity");
    }

    #[test]
    fn the_session_limit_is_refused_and_wins_over_a_bad_name() {
        let mut rig = Rig::spawning();
        set_session_limit(&mut rig.app, 1);
        let before = seeded(&mut rig, &[(5, "other", SessionStatus::Working)]);
        for name in ["fix-login", "bad name"] {
            let answer = rig.spawn("api", name);
            assert_spawn_refused(
                &rig,
                &answer,
                ControlFailure::SessionLimit,
                "the session limit of 1 is reached",
            );
            rig.created_nothing(&before);
        }
        // Exited sessions do not count.
        seeded(&mut rig, &[(5, "other", SessionStatus::Exited)]);
        let answer = rig.spawn_with("api", "fix-login", None, false, None);
        assert!(answer.ok, "{:?}", answer.error);
    }

    #[test]
    fn a_bad_or_taken_name_is_refused_with_the_rule_that_failed() {
        let long = "a".repeat(41);
        let cases = [
            (
                "FIX-LOGIN",
                "the name \"fix-login\" already exists in this project (names ignore letter case)",
            ),
            (
                "fix login",
                "the name may contain only letters, digits, and hyphens",
            ),
            ("-fix", "the name must start with a letter or a digit"),
            (long.as_str(), "the name must be at most 40 characters"),
            ("", "the name is required"),
            ("   ", "the name is required"),
            (
                "fix\u{e9}",
                "the name may contain only letters, digits, and hyphens",
            ),
        ];
        for (name, failed) in cases {
            let mut rig = Rig::spawning();
            let before = seeded(&mut rig, &[(5, "fix-login", SessionStatus::Exited)]);
            let answer = rig.spawn("api", name);
            assert_spawn_refused(&rig, &answer, ControlFailure::InvalidName, failed);
            assert_eq!(failure(&answer).next, "choose another name");
            rig.created_nothing(&before);
        }
    }

    #[test]
    fn only_the_first_failing_check_is_reported() {
        // (setup, request, expected code): each line has every later check failing as well.
        let mut rig = Rig::spawning();
        set_session_limit(&mut rig.app, 1);
        let before = seeded(&mut rig, &[(5, "other", SessionStatus::Working)]);
        let answer = rig.spawn_with("nope", "bad name", Some("vim"), true, Some(""));
        assert_spawn_refused(
            &rig,
            &answer,
            ControlFailure::UnknownProject,
            "no project matches \"nope\"",
        );

        set_project_dir(&mut rig.services, ProjectDir::Missing);
        rig._bin = Some(install_tools(&mut rig.services, &[]));
        let answer = rig.spawn_with("api", "bad name", Some("vim"), true, Some(""));
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::BadPrompt)
        );
        assert!(!answer.ok);
        assert!(
            rig.app.missing.is_empty(),
            "the directory was not looked at yet"
        );

        let answer = rig.spawn_with("api", "bad name", Some("vim"), true, None);
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::ProjectMissing)
        );
        assert!(!answer.ok);

        set_project_dir(&mut rig.services, ProjectDir::Present);
        let answer = rig.spawn_with("api", "bad name", Some("vim"), true, None);
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::ToolUnavailable)
        );
        assert!(!answer.ok);

        rig._bin = Some(install_tools(&mut rig.services, &["claude"]));
        let answer = rig.spawn_with("api", "bad name", Some("claude"), true, None);
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::SessionLimit)
        );
        assert!(!answer.ok);
        rig.created_nothing(&before);
    }

    #[test]
    fn the_isolation_state_is_not_asked_before_the_checks_pass() {
        let mut rig = Rig::spawning();
        let before = rig.app.sessions.clone();
        rig.spawn("api", "bad name");
        assert!(
            rig.workspace_calls().is_empty(),
            "{:?}",
            rig.workspace_calls()
        );
        rig.created_nothing(&before);
    }

    // ---- spawn: creation (US2-1, 3, 4, 7, 9, 14, FR-014, FR-016, C-3) ----

    #[test]
    fn a_spawn_in_a_workspace_starts_the_session_and_delivers_its_prompt_at_the_first_idle() {
        let mut rig = Rig::spawning();
        let (made, _) = made_workspace("/work/api", "fix-login");
        rig.host
            .script_liveness([Liveness::NoServer, listing(&[(1, 7, false)])]);
        let answer = rig.spawn_with("api", "fix-login", None, true, Some(PROMPT));
        assert_eq!(
            document(&answer),
            &json!({
                "version": 1,
                "session": "api/fix-login",
                "project": "api",
                "project_path": "/work/api",
                "tool": "claude",
                "location": {
                    "kind": "workspace",
                    "branch": made.branch,
                    "path": made.path,
                    "removed": false
                },
                "prompt_pending": true
            })
        );
        let session = rig.app.sessions.get(SessionId(1)).expect("the new session");
        assert_eq!(session.status, SessionStatus::Starting);
        assert_eq!(session.name, "fix-login");
        assert_eq!(session.tool, ToolId::ClaudeCode);
        assert!(session.isolated);
        let stored = session.workspace.as_ref().expect("its workspace");
        assert_eq!(stored.branch, made.branch);
        assert_eq!(rig.held().as_deref(), Some(PROMPT));
        assert_eq!(rig.sink.saved_prompt(1), Some(Some(PROMPT.to_string())));
        let entries = rig.entries();
        assert!(entries.contains(&Entry::WorkspaceCreated {
            session: "fix-login".to_string(),
            project: "api".to_string(),
            branch: made.branch.clone(),
            path: made.path.clone(),
        }));
        assert!(entries.contains(&Entry::SessionCreated {
            session: "fix-login".to_string(),
            project: "api".to_string(),
            tool: ToolId::ClaudeCode,
        }));
        assert_eq!(
            rig.control_entries(),
            [(
                ControlVerb::Spawn,
                Some("api/fix-login".to_string()),
                ControlOutcome::Ok
            )]
        );
        assert_eq!(rig.host.create_requests()[0].dir, made.path);
        // The prompt is not sent before the agent is ready, then once at the first Idle.
        assert!(rig.sent().is_empty());
        put_screen(&rig.host, 1, "idle");
        rig.tick(Duration::from_secs(1));
        rig.tick(Duration::from_millis(1_500));
        assert_eq!(rig.status(), SessionStatus::Idle);
        assert_eq!(rig.sent(), [PROMPT]);
        assert_eq!(rig.held(), None);
    }

    #[test]
    fn the_name_is_saved_trimmed() {
        let mut rig = Rig::spawning();
        let answer = rig.spawn_with("api", "  fix-login \t", None, false, None);
        assert_eq!(document(&answer)["session"], "api/fix-login");
        assert_eq!(
            rig.app.sessions.get(SessionId(1)).map(|s| s.name.as_str()),
            Some("fix-login")
        );
    }

    #[test]
    fn a_spawn_without_a_prompt_holds_none() {
        let mut rig = Rig::spawning();
        let answer = rig.spawn("api", "fix-login");
        assert_eq!(document(&answer)["prompt_pending"], false);
        assert_eq!(rig.held(), None);
    }

    #[test]
    fn isolation_is_used_only_when_asked_available_and_the_user_default() {
        use crate::workspace::{Availability, Unavailable};

        struct Case {
            name: &'static str,
            isolation: bool,
            default_isolation: bool,
            availability: Availability,
            isolated: bool,
        }
        let cases = [
            Case {
                name: "isolated",
                isolation: true,
                default_isolation: true,
                availability: isolation_available(),
                isolated: true,
            },
            Case {
                name: "--no-isolation",
                isolation: false,
                default_isolation: true,
                availability: isolation_available(),
                isolated: false,
            },
            Case {
                name: "default off",
                isolation: true,
                default_isolation: false,
                availability: isolation_available(),
                isolated: false,
            },
            Case {
                name: "not a repository",
                isolation: true,
                default_isolation: true,
                availability: Availability::Unavailable(Unavailable::NotTopFolder),
                isolated: false,
            },
            Case {
                name: "no commit",
                isolation: true,
                default_isolation: true,
                availability: Availability::Unavailable(Unavailable::NoCommits),
                isolated: false,
            },
        ];
        for case in cases {
            let mut rig = Rig::spawning();
            rig.workspaces = script_workspaces(
                &mut rig.services,
                case.availability,
                vec![Ok(made_workspace("/work/api", "quick-look"))],
            );
            set_default_isolation(&mut rig.app, case.default_isolation);
            let answer = rig.spawn_with("api", "quick-look", None, case.isolation, None);
            let location = &document(&answer)["location"];
            let creates = rig
                .workspace_calls()
                .iter()
                .filter(|call| matches!(call, WorkspaceCall::Create(_)))
                .count();
            let session = &rig.sink.saved()[0].sessions[0];
            if case.isolated {
                assert_eq!(location["kind"], "workspace", "{}", case.name);
                assert_eq!(creates, 1, "{}", case.name);
                assert!(session.isolated, "{}", case.name);
            } else {
                assert_eq!(
                    location,
                    &json!({"kind": "directory", "path": "/work/api"}),
                    "{}",
                    case.name
                );
                assert_eq!(creates, 0, "{}", case.name);
                assert!(
                    !session.isolated && session.workspace.is_none(),
                    "{}",
                    case.name
                );
                assert_eq!(
                    rig.host.create_requests()[0].dir,
                    PathBuf::from("/work/api"),
                    "{}",
                    case.name
                );
                assert!(
                    !rig.entries()
                        .iter()
                        .any(|entry| matches!(entry, Entry::WorkspaceCreated { .. })),
                    "{}",
                    case.name
                );
            }
        }
    }

    /// The git text and what failed that a workspace failure carries.
    const BRANCH_EXISTS: &str = "fatal: a branch named 'oxherd/fix-login' already exists";

    #[test]
    fn a_workspace_that_cannot_be_made_is_an_error_answer_with_no_fallback() {
        let mut rig = Rig::spawning();
        rig.workspaces = script_workspaces(
            &mut rig.services,
            isolation_available(),
            vec![Err(failed_workspace(
                "/work/api",
                "fix-login",
                "the branch already exists",
                Some(BRANCH_EXISTS),
                RollbackReport::default(),
            ))],
        );
        let before = rig.app.sessions.clone();
        let answer = rig.spawn_with("api", "fix-login", None, true, Some(PROMPT));
        let error = failure(&answer);
        assert_eq!(
            error.failed,
            "the workspace for api/fix-login could not be created"
        );
        assert_eq!(error.unchanged, "nothing was created");
        assert_eq!(
            error.next,
            "fix the cause, or run again with --no-isolation"
        );
        assert_eq!(
            error.detail.as_deref(),
            Some(format!("the branch already exists\n{BRANCH_EXISTS}").as_str())
        );
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::WorkspaceFailed)
        );
        // No fallback to the project directory, no agent, no record, nothing saved.
        rig.no_session(&before);
        assert_eq!(rig.failed_actions(), [ErrorAction::CreateWorkspace]);
        assert!(!format!("{error:?}").contains(PROMPT));
    }

    #[test]
    fn a_workspace_failure_that_left_parts_names_them() {
        let mut rig = Rig::spawning();
        let rollback = RollbackReport {
            remaining: vec![Remaining::Branch {
                name: "oxherd/fix-login".to_string(),
                checked_out_at: None,
                detail: "error: cannot delete".to_string(),
            }],
        };
        rig.workspaces = script_workspaces(
            &mut rig.services,
            isolation_available(),
            vec![Err(failed_workspace(
                "/work/api",
                "fix-login",
                "the worktree could not be added",
                Some("fatal: x"),
                rollback,
            ))],
        );
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("api", "fix-login");
        let error = failure(&answer);
        assert!(
            error.unchanged.contains("branch oxherd/fix-login"),
            "{error:?}"
        );
        assert!(
            error
                .detail
                .as_deref()
                .unwrap_or_default()
                .contains("error: cannot delete")
        );
        rig.no_session(&before);
        assert_eq!(
            rig.failed_actions(),
            [ErrorAction::CreateWorkspace, ErrorAction::RollbackWorkspace]
        );
    }

    #[test]
    fn a_host_that_cannot_start_the_agent_rolls_the_workspace_back() {
        let mut rig = Rig::spawning();
        rig.host.push_create(Err(send_failure("tmux: no server")));
        let before = rig.app.sessions.clone();
        let answer = rig.spawn("api", "fix-login");
        let error = failure(&answer);
        assert_eq!(
            error.failed,
            "the session api/fix-login could not be started"
        );
        assert_eq!(error.unchanged, "nothing was created");
        assert_eq!(error.detail.as_deref(), Some("tmux: no server"));
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::HostFailed)
        );
        let rolled = rig
            .workspace_calls()
            .into_iter()
            .filter(|call| matches!(call, WorkspaceCall::Rollback(_)))
            .count();
        assert_eq!(rolled, 1);
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.app.sessions, before);
        assert_eq!(rig.failed_actions(), [ErrorAction::CreateSession]);
    }

    #[test]
    fn a_rollback_that_leaves_parts_after_a_host_failure_names_them() {
        let mut rig = Rig::spawning();
        rig.host.push_create(Err(send_failure("tmux: no server")));
        rig.workspaces = ScriptedWorkspaces::new()
            .with_availability(vec![isolation_available()])
            .with_create(vec![Ok(made_workspace("/work/api", "fix-login"))])
            .with_rollback(vec![RollbackReport {
                remaining: vec![Remaining::Folder {
                    path: "/s/.oxherd/worktrees/fix-login".into(),
                    detail: "rm: busy".to_string(),
                }],
            }]);
        rig.services.workspaces = Box::new(rig.workspaces.clone());
        let answer = rig.spawn("api", "fix-login");
        let error = failure(&answer);
        assert!(
            error
                .unchanged
                .contains("folder /s/.oxherd/worktrees/fix-login"),
            "{error:?}"
        );
        assert!(
            error
                .detail
                .as_deref()
                .unwrap_or_default()
                .contains("rm: busy")
        );
        assert!(rig.sink.saved().is_empty());
        assert_eq!(
            rig.failed_actions(),
            [ErrorAction::CreateSession, ErrorAction::RollbackWorkspace]
        );
    }

    #[test]
    fn a_record_that_cannot_be_saved_ends_the_agent_and_rolls_the_workspace_back() {
        let mut rig = Rig::spawning();
        rig.services.sink = Box::new(MemorySink::failing(false, "disk full"));
        let before = rig.app.sessions.clone();
        let answer = rig.spawn_with("api", "fix-login", None, true, Some(PROMPT));
        let error = failure(&answer);
        assert_eq!(error.failed, "the session api/fix-login could not be saved");
        assert_eq!(error.unchanged, "nothing was created");
        assert!(
            error
                .detail
                .as_deref()
                .unwrap_or_default()
                .contains("disk full")
        );
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::NotSaved)
        );
        assert_eq!(rig.app.sessions, before);
        assert!(
            rig.workspace_calls()
                .iter()
                .any(|call| matches!(call, WorkspaceCall::Rollback(_)))
        );
        assert!(
            rig.host
                .calls()
                .iter()
                .any(|call| matches!(call, HostCall::Remove(_)))
        );
        assert!(!format!("{error:?}").contains(PROMPT));
    }

    #[test]
    fn two_spawns_with_one_name_start_one_session_whatever_the_order() {
        let mut rig = Rig::spawning();
        for (id, name) in [("a-first", "fix-login"), ("b-second", "FIX-LOGIN")] {
            let body = Request::spawn("api", name, None, false, None).encode();
            rig.inbox.add_request(id, &body, at(BASE - 1));
        }
        rig.check(0);
        let answers = rig.answers();
        assert!(answers[0].ok, "{:?}", answers[0].error);
        assert!(!answers[1].ok);
        assert!(
            failure(&answers[1]).failed.contains("already exists"),
            "{:?}",
            answers[1].error
        );
        assert_eq!(rig.app.sessions.live_count(), 1);
        assert_eq!(rig.host.create_requests().len(), 1);
    }

    #[test]
    fn two_spawns_for_one_free_place_start_one_session() {
        let mut rig = Rig::spawning();
        set_session_limit(&mut rig.app, 1);
        for (id, name) in [("a-first", "one"), ("b-second", "two")] {
            let body = Request::spawn("api", name, None, false, None).encode();
            rig.inbox.add_request(id, &body, at(BASE - 1));
        }
        rig.check(0);
        let answers = rig.answers();
        assert!(answers[0].ok, "{:?}", answers[0].error);
        assert_eq!(
            failure(&answers[1]).failed,
            "the session limit of 1 is reached"
        );
        assert_eq!(rig.app.sessions.live_count(), 1);
        assert_eq!(rig.host.create_requests().len(), 1);
    }

    #[test]
    fn serving_a_spawn_leaves_the_overlay_the_selection_the_folding_and_the_notices_alone() {
        use crate::ui::help_screen::HelpView;

        for sink in [
            MemorySink::default(),
            MemorySink::failing(true, "sync failed"),
        ] {
            let mut rig = Rig::spawning();
            rig.services.sink = Box::new(sink);
            seeded(&mut rig, &[(5, "other", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(5)));
            rig.app.mode = Mode::Help(HelpView::new());
            rig.app.projects.projects[0].folded = true;
            rig.app.notices.push(Notice::session_stopping("kept"));
            let (mode, selected, notices) = (
                rig.app.mode.clone(),
                rig.app.selected.clone(),
                rig.app.notices.clone(),
            );
            let answer = rig.spawn_with("api", "fix-login", None, true, Some(PROMPT));
            assert!(answer.ok, "{:?}", answer.error);
            assert_eq!(rig.app.mode, mode);
            assert_eq!(rig.app.selected, selected);
            assert_eq!(rig.app.notices, notices);
            assert!(rig.app.projects.projects[0].folded, "still folded");
            assert!(
                rig.app.sessions.get(SessionId(6)).is_some()
                    || rig.app.sessions.get(SessionId(1)).is_some()
            );
        }
    }

    #[test]
    fn a_refused_spawn_leaves_the_screen_alone_too() {
        use crate::ui::help_screen::HelpView;

        let mut rig = Rig::spawning();
        set_project_dir(&mut rig.services, ProjectDir::Missing);
        rig.app.mode = Mode::Help(HelpView::new());
        rig.app.notices.push(Notice::session_stopping("kept"));
        let (mode, selected, notices) = (
            rig.app.mode.clone(),
            rig.app.selected.clone(),
            rig.app.notices.clone(),
        );
        rig.spawn("api", "fix-login");
        assert_eq!(rig.app.mode, mode);
        assert_eq!(rig.app.selected, selected);
        assert_eq!(rig.app.notices, notices);
    }

    // ----- stop (US3, data-model.md §6) -----

    impl Rig {
        /// Serves one `stop` request and returns its answer.
        fn stop(&mut self, session: &str) -> Answer {
            self.serve("stop", Request::stop(session))
        }

        /// The `Failed` entries of the log, as `(action, session, message)`.
        fn failed_entries(&self) -> Vec<(ErrorAction, Option<String>, String)> {
            self.log
                .entries()
                .into_iter()
                .filter_map(|(_, entry)| match entry {
                    Entry::Failed {
                        action,
                        subject,
                        message,
                    } => Some((action, subject.session, message)),
                    _ => None,
                })
                .collect()
        }

        /// The entries that say a session was stopped.
        fn stopped_entries(&self) -> Vec<Entry> {
            self.log
                .entries()
                .into_iter()
                .map(|(_, entry)| entry)
                .filter(|entry| matches!(entry, Entry::SessionStopped { .. }))
                .collect()
        }

        /// Scratch is an Unassigned, Working session the host lists as `scratch`, pid 501.
        fn with_scratch(exited: bool) -> Self {
            let mut rig = Self::new();
            rig.app.unassigned = unassigned_rows(&[("scratch", 501, exited)]);
            rig.host
                .script_liveness([listing_named(&[("scratch", 501, false, None)])]);
            rig
        }

        fn error_of(answer: &Answer) -> &ErrorMessage {
            assert!(!answer.ok, "{answer:?}");
            answer.error.as_ref().expect("an error answer")
        }
    }

    fn stop_document(session: &str, outcome: &str) -> Value {
        json!({"version": 1, "session": session, "outcome": outcome})
    }

    #[test]
    fn a_live_session_is_hung_up_at_once_and_killed_after_the_grace() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        let screen = (rig.app.mode.clone(), rig.app.selected.clone());
        let answer = rig.stop("api/one");
        assert!(answer.ok, "{answer:?}");
        assert_eq!(answer.document, Some(stop_document("api/one", "stopping")));
        // No confirmation, one hang-up, and the row waits for the agent to end.
        assert_eq!(rig.signals.calls(), [(7, GroupSignal::Hangup)]);
        assert_eq!(rig.status(), SessionStatus::Working);
        let stopping = rig.app.stopping[&SessionId(1)];
        assert_eq!(
            (
                stopping.pid,
                stopping.phase,
                stopping.deadline,
                stopping.then
            ),
            (
                7,
                StopPhase::Requested,
                Duration::from_secs(5),
                StopThen::MarkExited
            )
        );
        assert_eq!(
            rig.control_entries(),
            [(
                ControlVerb::Stop,
                Some("api/one".to_string()),
                ControlOutcome::Ok
            )]
        );
        // The main screen is not touched (C-3).
        assert_eq!((rig.app.mode.clone(), rig.app.selected.clone()), screen);
        assert!(rig.app.notices.is_empty());

        // Still running when the grace is over: the kill goes out.
        rig.tick(Duration::from_secs(5));
        assert_eq!(
            rig.signals.calls(),
            [(7, GroupSignal::Hangup), (7, GroupSignal::Kill)]
        );
        let stopping = rig.app.stopping[&SessionId(1)];
        assert_eq!(
            (stopping.phase, stopping.deadline),
            (StopPhase::Forced, Duration::from_secs(7))
        );

        // The next listing no longer has it: the session is Exited and the stop is done.
        rig.host.script_liveness([listing(&[(2, 8, false)])]);
        rig.tick(Duration::from_millis(5500));
        assert_eq!(rig.status(), SessionStatus::Exited);
        assert!(rig.app.stopping.is_empty());
        assert!(rig.app.notices.is_empty());
    }

    #[test]
    fn a_repeat_during_the_grace_period_succeeds_and_signals_nothing_more() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        assert!(rig.stop("api/one").ok);
        let answer = rig.stop("one");
        assert!(answer.ok, "{answer:?}");
        assert_eq!(
            answer.document,
            Some(stop_document("api/one", "already_stopping"))
        );
        assert_eq!(rig.signals.calls(), [(7, GroupSignal::Hangup)]);
        let outcomes: Vec<_> = rig
            .control_entries()
            .into_iter()
            .map(|(_, _, outcome)| outcome)
            .collect();
        assert_eq!(outcomes, [ControlOutcome::Ok, ControlOutcome::Ok]);
    }

    #[test]
    fn a_stop_that_delete_started_also_answers_already_stopping() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        let timing = rig.services.timing;
        rig.app.stopping.insert(
            SessionId(1),
            Stopping::requested(SessionId(1), 7, Duration::ZERO, &timing, StopThen::Delete),
        );
        let answer = rig.stop("api/one");
        assert_eq!(
            answer.document,
            Some(stop_document("api/one", "already_stopping"))
        );
        assert!(rig.signals.calls().is_empty());
        assert_eq!(rig.app.stopping[&SessionId(1)].then, StopThen::Delete);
    }

    #[test]
    fn an_exited_session_has_ended_and_nothing_is_signaled() {
        let mut rig = Rig::over(SessionStatus::Exited, None);
        let answer = rig.stop("api/one");
        let error = Rig::error_of(&answer);
        assert_eq!(error.failed, "the session api/one has ended");
        assert_eq!(error.unchanged, "the session is unchanged");
        assert_eq!(error.next, "run oxherd ctl list to see the live sessions");
        assert!(rig.signals.calls().is_empty());
        assert!(rig.host.calls().is_empty(), "the host is not asked");
        assert_eq!(
            rig.control_entries()[0].2,
            ControlOutcome::Failed(ControlFailure::SessionEnded)
        );
    }

    #[test]
    fn stopping_discards_a_held_prompt_and_saves_that() {
        let mut rig = Rig::over(SessionStatus::Starting, Some("later"));
        assert!(rig.held().is_some());
        let answer = rig.stop("api/one");
        assert!(answer.ok, "{answer:?}");
        assert_eq!(rig.held(), None);
        let saved = rig.sink.saved();
        let last = saved.last().expect("the discard is saved");
        assert!(
            last.sessions
                .iter()
                .all(|session| session.pending_prompt.is_none())
        );
    }

    #[test]
    fn a_host_that_cannot_be_asked_fails_the_stop_and_changes_nothing() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.host.script_liveness([unknown("no server")]);
        let answer = rig.stop("api/one");
        let error = Rig::error_of(&answer);
        assert_eq!(
            error.failed,
            "the stop of api/one did not start: the session host could not be asked"
        );
        assert_eq!(error.unchanged, "the session is unchanged");
        assert_eq!(error.detail.as_deref(), Some("no server"));
        assert!(rig.signals.calls().is_empty());
        assert!(rig.app.stopping.is_empty());
        assert_eq!(rig.status(), SessionStatus::Working);
        assert!(rig.app.notices.is_empty(), "the screen is not touched");
        let failed = rig.failed_entries();
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].0, ErrorAction::StopSession);
        assert_eq!(
            rig.control_entries()[0].2,
            ControlOutcome::Failed(ControlFailure::HostFailed)
        );
    }

    #[test]
    fn a_hangup_that_cannot_be_sent_fails_the_stop_and_changes_nothing() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.signals.push_result(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "no permission",
        )));
        let answer = rig.stop("api/one");
        let error = Rig::error_of(&answer);
        assert_eq!(
            error.failed,
            "the stop of api/one did not start: the end signal could not be sent"
        );
        assert_eq!(error.unchanged, "the session is unchanged");
        assert_eq!(error.next, "run the command again");
        assert_eq!(error.detail.as_deref(), Some("no permission"));
        assert!(rig.app.stopping.is_empty());
        assert_eq!(rig.status(), SessionStatus::Working);
        assert!(rig.app.notices.is_empty(), "the screen is not touched");
        let failed = rig.failed_entries();
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].0, ErrorAction::StopSession);
        assert_eq!(
            rig.control_entries()[0].2,
            ControlOutcome::Failed(ControlFailure::SignalFailed)
        );
    }

    #[test]
    fn an_agent_that_has_already_ended_makes_the_session_exited_at_once() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.host.script_liveness([listing(&[(2, 8, false)])]);
        let answer = rig.stop("api/one");
        assert!(answer.ok, "{answer:?}");
        assert_eq!(answer.document, Some(stop_document("api/one", "exited")));
        assert_eq!(rig.status(), SessionStatus::Exited);
        assert!(rig.signals.calls().is_empty());
        assert!(rig.app.stopping.is_empty());
        assert!(rig.app.notices.is_empty(), "the screen is not touched");
        assert_eq!(
            rig.stopped_entries(),
            [Entry::SessionStopped {
                session: "one".to_string(),
                project: Some("api".to_string()),
            }]
        );
    }

    #[test]
    fn stop_refuses_an_unknown_or_ambiguous_session_with_the_021_messages() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        let answer = rig.stop("nope");
        let error = Rig::error_of(&answer);
        assert_eq!(error.failed, "no session matches \"nope\"");
        assert_eq!(error.unchanged, "the session is unchanged");
        assert_eq!(
            rig.control_entries()[0].2,
            ControlOutcome::Failed(ControlFailure::UnknownSession)
        );

        let projects = ProjectList::default()
            .with_added("/work/api", true)
            .and_then(|list| list.with_added("/work/web", true))
            .expect("two projects");
        rig.app = App::with_projects(Vec::new(), projects);
        rig.app.sessions = sessions_holding(&[
            (1, 1, "one", SessionStatus::Working, None),
            (3, 2, "one", SessionStatus::Working, None),
        ]);
        let answer = rig.stop("one");
        let error = Rig::error_of(&answer);
        assert_eq!(error.failed, "\"one\" matches more than one session");
        assert_eq!(error.unchanged, "the session is unchanged");
        assert_eq!(
            rig.control_entries()[1].2,
            ControlOutcome::Failed(ControlFailure::AmbiguousSession)
        );
        assert!(rig.signals.calls().is_empty());
    }

    #[test]
    fn a_working_unassigned_session_is_stopped_by_its_handle() {
        let mut rig = Rig::with_scratch(false);
        let answer = rig.stop("scratch");
        assert!(answer.ok, "{answer:?}");
        assert_eq!(answer.document, Some(stop_document("scratch", "stopping")));
        assert_eq!(rig.signals.calls(), [(501, GroupSignal::Hangup)]);
        let stop =
            rig.app.unassigned_stops[&crate::session_host::Handle::listed("scratch")].clone();
        assert_eq!(
            (stop.pid, stop.phase, stop.deadline, stop.then),
            (
                501,
                StopPhase::Requested,
                Duration::from_secs(5),
                StopThen::MarkExited
            )
        );
        assert!(rig.sink.saved().is_empty(), "nothing is saved");
        assert!(rig.app.notices.is_empty());

        rig.tick(Duration::from_secs(5));
        assert_eq!(
            rig.signals.calls(),
            [(501, GroupSignal::Hangup), (501, GroupSignal::Kill)]
        );
    }

    #[test]
    fn an_unassigned_session_that_is_being_stopped_answers_already_stopping() {
        let mut rig = Rig::with_scratch(false);
        assert!(rig.stop("scratch").ok);
        let answer = rig.stop("scratch");
        assert_eq!(
            answer.document,
            Some(stop_document("scratch", "already_stopping"))
        );
        assert_eq!(rig.signals.calls(), [(501, GroupSignal::Hangup)]);
    }

    #[test]
    fn an_exited_unassigned_session_has_ended() {
        let mut rig = Rig::with_scratch(true);
        let answer = rig.stop("scratch");
        let error = Rig::error_of(&answer);
        assert_eq!(error.failed, "the session scratch has ended");
        assert_eq!(error.unchanged, "the session is unchanged");
        assert!(rig.signals.calls().is_empty());
        assert!(rig.app.unassigned_stops.is_empty());
    }

    #[test]
    fn an_unassigned_agent_that_has_already_ended_is_marked_exited() {
        let mut rig = Rig::with_scratch(false);
        rig.host.script_liveness([listing_named(&[])]);
        let answer = rig.stop("scratch");
        assert_eq!(answer.document, Some(stop_document("scratch", "exited")));
        assert_eq!(rig.app.unassigned.rows()[0].status, SessionStatus::Exited);
        assert!(rig.signals.calls().is_empty());
        assert_eq!(
            rig.stopped_entries(),
            [Entry::SessionStopped {
                session: "scratch".to_string(),
                project: None,
            }]
        );
    }

    #[test]
    fn a_send_after_a_stop_of_the_same_session_is_refused_as_stopping() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        assert!(rig.stop("api/one").ok);
        let answer = rig.send("api/one", "go on");
        let error = Rig::error_of(&answer);
        assert_eq!(error.failed, "api/one is being stopped");
        assert!(rig.sent().is_empty());
    }

    // ----- every manager state (US4, FR-020, FR-021, SC-002, SC-008) -----

    use std::io;

    use crate::process::PollTimer;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    use crate::session_host::{AttachClient, Handle};
    use crate::status::bell::{Attached, Ringer};
    use crate::ui::form::FormFocus;
    use crate::ui::help_screen::HelpView;
    use crate::ui::input::TextInput;
    use crate::ui::{
        CreateFailure, DeleteDecision, OutputContent, OutputTarget, OutputView, Prompt,
        prompt_already_held_line,
    };

    const SEND_ONE: &str = r#"{"verb":"send","session":"api/one","prompt":"from the script"}"#;
    const STOP_TWO: &str = r#"{"verb":"stop","session":"api/two"}"#;
    /// A `spawn` in the project directory: the ticks of these tests would ask the fake workspace
    /// gateway to inspect a workspace, which has no scripted answer.
    const SPAWN_HERE: &str =
        r#"{"verb":"spawn","project":"api","name":"fix-login","isolation":false}"#;

    /// The three acting requests the tests of this section serve, against `Rig::serving_all`.
    const ACTING: [(&str, &str); 3] = [
        ("send", SEND_ONE),
        ("spawn", SPAWN_HERE),
        ("stop", STOP_TWO),
    ];

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn press(rig: &mut Rig, code: KeyCode) {
        let event = Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        rig.app.handle_event(&event, &mut rig.services);
    }

    impl Rig {
        /// `Rig::over` with what a `spawn` needs too: `claude` installed, isolation available, and
        /// the workspace of `fix-login` ready. The host lists the agents of the sessions 1 and 2
        /// and of 3, which is the one a `spawn` starts.
        fn serving_all() -> Self {
            let mut rig = Self::over(SessionStatus::Working, None);
            rig._bin = Some(install_tools(&mut rig.services, &["claude"]));
            set_project_dir(&mut rig.services, ProjectDir::Present);
            rig.workspaces = script_workspaces(
                &mut rig.services,
                isolation_available(),
                vec![Ok(made_workspace("/work/api", "fix-login"))],
            );
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false), (3, 9, false)])]);
            rig
        }

        /// Adds `body` as request `id` and runs the loop's ticks every 50 ms of timer time from
        /// `from` until the answer is there, for at most 2 s. Returns the answer.
        fn answered_by_ticks(&mut self, id: &str, body: &str, from: Duration) -> Answer {
            self.request(id, body);
            let mut waited = Duration::ZERO;
            while waited <= Duration::from_secs(2) {
                self.tick(from + waited);
                if let Some(answer) = self
                    .answers()
                    .into_iter()
                    .find(|answer| answer.id.as_str() == id)
                {
                    return answer;
                }
                waited += ms(50);
            }
            panic!("{id} was not answered within 2 s");
        }
    }

    /// The tmux client of an attach during which a script runs `oxherd ctl` in another terminal:
    /// on its `ARRIVES`-th poll it adds the request, and it notes the timer time at which the
    /// answer is first there. It ends 2 s of timer time after the request, so an answer that is
    /// late shows as no answer.
    #[derive(Debug)]
    struct ScriptRunning {
        inbox: MemoryInbox,
        timer: FakeTimer,
        id: String,
        body: Vec<u8>,
        polls: usize,
        sent_at: Option<Duration>,
        answered_at: Option<Duration>,
    }

    impl ScriptRunning {
        const ARRIVES: usize = 3;

        fn new(rig: &Rig, id: &str, body: &str) -> Self {
            Self {
                inbox: rig.inbox.clone(),
                timer: rig.timer.clone(),
                id: id.to_string(),
                body: body.as_bytes().to_vec(),
                polls: 0,
                sent_at: None,
                answered_at: None,
            }
        }
    }

    impl AttachClient for ScriptRunning {
        fn try_wait(&mut self) -> io::Result<bool> {
            self.polls += 1;
            let now = self.timer.now();
            if self.polls == Self::ARRIVES {
                self.inbox.add_request(&self.id, &self.body, at(BASE - 1));
                self.sent_at = Some(now);
            }
            let answered = self
                .inbox
                .answers()
                .iter()
                .any(|(answered, _)| *answered == self.id);
            if answered && self.answered_at.is_none() {
                self.answered_at = Some(now);
            }
            Ok(self
                .sent_at
                .is_some_and(|sent| now >= sent + Duration::from_secs(2)))
        }

        fn wait(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn each_acting_verb_is_answered_within_two_seconds_while_the_user_is_attached() {
        for (verb, body) in ACTING {
            let mut rig = Rig::serving_all();
            rig.app.bell.attach_started(Ringer::Session(SessionId(1)));
            let (mode, selected, notices) = (
                rig.app.mode.clone(),
                rig.app.selected.clone(),
                rig.app.notices.clone(),
            );
            let mut client = ScriptRunning::new(&rig, "attached-1", body);

            // No event source is passed: the attached loop reads no key (research S-13).
            crate::ui::wait_for_client(
                &mut client,
                &mut rig.app,
                &mut rig.services,
                &Handle::of(SessionId(1)),
            );

            let (sent, answered) = (
                client.sent_at.expect("the request was added"),
                client
                    .answered_at
                    .unwrap_or_else(|| panic!("{verb}: no answer")),
            );
            assert!(
                answered - sent <= Duration::from_secs(2),
                "{verb}: answered after {:?}",
                answered - sent
            );
            let answers = rig.answers();
            assert_eq!(answers.len(), 1, "{verb}");
            assert!(answers[0].ok, "{verb}: {:?}", answers[0].error);
            // The user is still attached and nothing of the screen moved.
            assert_eq!(
                rig.app.bell.attached,
                Attached::Now(Ringer::Session(SessionId(1))),
                "{verb}"
            );
            assert!(
                rig.host
                    .calls()
                    .iter()
                    .all(|call| !matches!(call, HostCall::Detach(_) | HostCall::Attach { .. })),
                "{verb}: {:?}",
                rig.host.calls()
            );
            assert_eq!(rig.app.mode, mode, "{verb}");
            assert_eq!(rig.app.selected, selected, "{verb}");
            assert_eq!(rig.app.notices, notices, "{verb}");
            assert_eq!(rig.control_entries().len(), 1, "{verb}");
        }
    }

    #[test]
    fn what_each_acting_verb_does_is_done_while_the_user_is_attached() {
        let mut rig = Rig::serving_all();
        rig.app.bell.attach_started(Ringer::Session(SessionId(1)));
        for (index, (_, body)) in ACTING.into_iter().enumerate() {
            let mut client = ScriptRunning::new(&rig, &format!("attached-{index}"), body);
            crate::ui::wait_for_client(
                &mut client,
                &mut rig.app,
                &mut rig.services,
                &Handle::of(SessionId(1)),
            );
        }
        assert_eq!(rig.sent(), ["from the script"], "the prompt was typed");
        assert_eq!(rig.host.create_requests().len(), 1, "one agent was started");
        assert!(
            rig.app
                .sessions
                .sessions
                .iter()
                .any(|session| session.name == "fix-login"),
            "the session was recorded"
        );
        assert!(
            rig.app.stopping.contains_key(&SessionId(2)),
            "the stop is in progress"
        );
        assert_eq!(
            rig.app.bell.attached,
            Attached::Now(Ringer::Session(SessionId(1)))
        );
    }

    /// Puts `rig` in the mode called `which`, built the way the main screen builds it.
    fn put_mode(rig: &mut Rig, which: &str) {
        match which {
            "browse" => {}
            "input" => rig.app.mode = Mode::Input(Prompt::add_path()),
            "confirm remove" => rig.app.mode = Mode::ConfirmRemove(ProjectId(1)),
            "new session" => {
                rig.app.selected = Some(Selected::Project(ProjectId(1)));
                rig.app
                    .open_session_form(&rig.services, FormFocus::Name, true);
            }
            "quick prompt" => {
                rig.app.selected = Some(Selected::Session(SessionId(1)));
                rig.app.open_quick_prompt(&rig.services);
            }
            "confirm stop" => rig.app.mode = Mode::ConfirmStop(SessionId(1)),
            "confirm delete" => {
                rig.app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) });
            }
            "confirm stop unassigned" => {
                rig.app.mode = Mode::ConfirmStopUnassigned(Handle::listed("scratch"));
            }
            "confirm delete unassigned" => {
                rig.app.mode = Mode::ConfirmDeleteUnassigned(Handle::listed("scratch"));
            }
            "create failed" => {
                rig.app.selected = Some(Selected::Project(ProjectId(1)));
                rig.app
                    .open_session_form(&rig.services, FormFocus::Name, true);
                let Mode::NewSession(form) = rig.app.mode.clone() else {
                    panic!("the form did not open");
                };
                let error = failed_workspace(
                    "/work/api",
                    "fix",
                    "create the workspace",
                    Some("fatal: no"),
                    RollbackReport::default(),
                );
                rig.app.mode = Mode::CreateFailed(CreateFailure::new(&form, "fix", error));
            }
            "final output" => {
                rig.app.mode = Mode::FinalOutput(OutputView {
                    target: OutputTarget::Session(SessionId(2)),
                    name: "two".to_string(),
                    content: OutputContent::Empty,
                });
            }
            "settings" => rig.app.open_settings(&rig.services),
            "help" => rig.app.mode = Mode::Help(HelpView::new()),
            "diagnostics" => rig.app.open_diagnostics(&rig.services),
            other => panic!("no mode called {other}"),
        }
    }

    const MODES: [&str; 14] = [
        "browse",
        "input",
        "confirm remove",
        "new session",
        "quick prompt",
        "confirm stop",
        "confirm delete",
        "confirm stop unassigned",
        "confirm delete unassigned",
        "create failed",
        "final output",
        "settings",
        "help",
        "diagnostics",
    ];

    #[test]
    fn every_acting_verb_is_answered_in_every_mode_and_leaves_the_screen_alone() {
        for which in MODES {
            for (verb, body) in ACTING {
                let mut rig = Rig::serving_all();
                rig.app.projects.projects[0].folded = true;
                put_mode(&mut rig, which);
                let (mode, selected, notices, folded) = (
                    rig.app.mode.clone(),
                    rig.app.selected.clone(),
                    rig.app.notices.clone(),
                    rig.app.projects.projects[0].folded,
                );

                let answer = rig.answered_by_ticks(&format!("{verb}-in-mode"), body, ms(1_000));

                assert!(answer.ok, "{which}, {verb}: {:?}", answer.error);
                assert_eq!(rig.app.mode, mode, "{which}, {verb}: mode");
                assert_eq!(rig.app.selected, selected, "{which}, {verb}: selected");
                assert_eq!(rig.app.notices, notices, "{which}, {verb}: notices");
                assert_eq!(
                    rig.app.projects.projects[0].folded, folded,
                    "{which}, {verb}: folding"
                );
            }
        }
    }

    /// A text typed into the open input, one key per character.
    fn type_text(rig: &mut Rig, text: &str) {
        for character in text.chars() {
            press(rig, KeyCode::Char(character));
        }
    }

    #[test]
    fn an_open_quick_prompt_stays_open_and_shows_its_own_result_on_confirm() {
        // The script holds a prompt for a Starting session; the user's own then meets it (C-23).
        let mut rig = Rig::over(SessionStatus::Starting, None);
        put_mode(&mut rig, "quick prompt");
        type_text(&mut rig, "mine");
        let open = rig.app.mode.clone();

        let answer = rig.send("api/one", "theirs");

        assert!(answer.ok, "{:?}", answer.error);
        assert_eq!(document(&answer)["delivery"], "held");
        assert_eq!(rig.app.mode, open, "the input is as the user left it");
        press(&mut rig, KeyCode::Enter);
        let Mode::QuickPrompt(quick) = &rig.app.mode else {
            panic!("the input closed: {:?}", rig.app.mode);
        };
        assert_eq!(quick.errors, [prompt_already_held_line("one")]);
        assert_eq!(
            rig.held().as_deref(),
            Some("theirs"),
            "the held prompt stays"
        );
        assert!(rig.sent().is_empty());
    }

    #[test]
    fn an_open_stop_question_stays_open_and_shows_its_own_result_on_confirm() {
        let mut rig = Rig::over(SessionStatus::Working, None);
        put_mode(&mut rig, "confirm stop");

        let answer = rig.stop("api/one");

        assert!(answer.ok, "{:?}", answer.error);
        assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        press(&mut rig, KeyCode::Char('y'));
        assert_eq!(rig.app.mode, Mode::Browse);
        assert_eq!(rig.app.notices, [Notice::session_stopping("one")]);
    }

    #[test]
    fn an_open_new_session_form_stays_open_and_shows_its_own_result_on_confirm() {
        let mut rig = Rig::serving_all();
        put_mode(&mut rig, "new session");
        let Mode::NewSession(form) = &mut rig.app.mode else {
            panic!("the form did not open");
        };
        form.name = TextInput::with_text("fix-login".to_string());
        let open = rig.app.mode.clone();

        let answer = rig.spawn_with("api", "fix-login", None, false, None);

        assert!(answer.ok, "{:?}", answer.error);
        assert_eq!(rig.app.mode, open, "the form is as the user left it");
        press(&mut rig, KeyCode::Enter);
        let Mode::NewSession(form) = &rig.app.mode else {
            panic!("the form closed: {:?}", rig.app.mode);
        };
        assert_eq!(form.errors.len(), 1, "{:?}", form.errors);
        assert!(
            form.errors[0].contains("already exists"),
            "{:?}",
            form.errors
        );
        assert_eq!(
            rig.app
                .sessions
                .sessions
                .iter()
                .filter(|session| session.name == "fix-login")
                .count(),
            1,
            "the user's confirm created nothing"
        );
    }

    // ----- order and races (US4-3, C-21, CA-18) -----

    #[test]
    fn requests_are_answered_oldest_first_with_one_answer_each() {
        let mut rig = Rig::serving_all();
        // The ages are not the order of the names, nor of the verbs.
        rig.inbox
            .add_request("c-stop", STOP_TWO.as_bytes(), at(BASE - 30));
        rig.inbox
            .add_request("a-send", SEND_ONE.as_bytes(), at(BASE - 10));
        rig.inbox
            .add_request("b-spawn", SPAWN.as_bytes(), at(BASE - 20));

        rig.check(0);

        let ids: Vec<String> = rig
            .answers()
            .iter()
            .map(|answer| answer.id.as_str().to_string())
            .collect();
        assert_eq!(ids, ["c-stop", "b-spawn", "a-send"]);
        assert!(rig.answers().iter().all(|answer| answer.ok));
        assert_eq!(
            rig.control_entries()
                .into_iter()
                .map(|(verb, _, _)| verb)
                .collect::<Vec<_>>(),
            [ControlVerb::Stop, ControlVerb::Spawn, ControlVerb::Send]
        );
        rig.check(5_000);
        assert_eq!(rig.answers().len(), 3, "nothing is answered twice");
    }

    #[test]
    fn two_sends_for_a_starting_session_hold_the_first_and_refuse_the_second() {
        for (first, second) in [("a-first", "b-second"), ("b-first", "a-second")] {
            let mut rig = Rig::over(SessionStatus::Starting, None);
            for (id, text, age) in [(first, "one text", 20), (second, "other text", 10)] {
                let body = Request::send("api/one", text).encode();
                rig.inbox.add_request(id, &body, at(BASE - age));
            }

            rig.check(0);

            let answers = rig.answers();
            assert_eq!(answers[0].id.as_str(), first);
            assert!(answers[0].ok, "{:?}", answers[0].error);
            assert_eq!(document(&answers[0])["delivery"], "held");
            assert!(!answers[1].ok);
            assert_eq!(
                failure(&answers[1]).failed,
                "api/one already holds a prompt for when it is ready"
            );
            assert_eq!(rig.held().as_deref(), Some("one text"));
            assert!(rig.sent().is_empty());
        }
    }

    #[test]
    fn two_spawns_with_one_name_in_either_order_start_one_session() {
        for (first, second) in [("fix-login", "FIX-LOGIN"), ("FIX-LOGIN", "fix-login")] {
            let mut rig = Rig::serving_all();
            for (id, name, age) in [("a-first", first, 20), ("b-second", second, 10)] {
                let body = Request::spawn("api", name, None, false, None).encode();
                rig.inbox.add_request(id, &body, at(BASE - age));
            }

            rig.check(0);

            let answers = rig.answers();
            assert!(answers[0].ok, "{:?}", answers[0].error);
            assert!(!answers[1].ok);
            assert!(failure(&answers[1]).failed.contains("already exists"));
            assert_eq!(rig.host.create_requests().len(), 1);
            assert_eq!(
                rig.app
                    .sessions
                    .sessions
                    .iter()
                    .filter(|session| session.name.eq_ignore_ascii_case("fix-login"))
                    .count(),
                1
            );
        }
    }

    #[test]
    fn spawns_for_one_free_place_never_take_the_live_count_over_the_limit() {
        for requests in 2..=4 {
            let mut rig = Rig::serving_all();
            // Two live sessions and a limit of three leave one place.
            set_session_limit(&mut rig.app, 3);
            for number in 0..requests {
                let body =
                    Request::spawn("api", &format!("new-{number}"), None, false, None).encode();
                rig.inbox
                    .add_request(&format!("spawn-{number}"), &body, at(BASE - 30 + number));
            }

            rig.check(0);

            let answers = rig.answers();
            assert_eq!(answers.len() as u64, requests);
            assert!(answers[0].ok, "{:?}", answers[0].error);
            for refused in &answers[1..] {
                assert!(!refused.ok);
                assert_eq!(failure(refused).failed, "the session limit of 3 is reached");
            }
            assert_eq!(rig.app.sessions.live_count(), 3, "{requests} requests");
            assert_eq!(rig.host.create_requests().len(), 1, "{requests} requests");
        }
    }

    // ---- recording (US5, contracts/activity-log.md §2) ----

    /// A prompt no other text of the tests contains.
    const MARKER: &str = "zq-marker-7731-prompt";

    /// The kind of an entry, as far as these tests tell entries apart.
    fn kind(entry: &Entry) -> &'static str {
        match entry {
            Entry::PromptSent { .. } => "prompt_sent",
            Entry::PromptFailed { .. } => "prompt_failed",
            Entry::WorkspaceCreated { .. } => "workspace_created",
            Entry::SessionCreated { .. } => "session_created",
            Entry::SessionStopped { .. } => "session_stopped",
            Entry::Failed { .. } => "failed",
            Entry::ControlRequest { .. } => "control_request",
            _ => "other",
        }
    }

    impl Rig {
        fn kinds(&self) -> Vec<&'static str> {
            self.entries().iter().map(kind).collect()
        }

        /// The log, as it is written to the file.
        fn log_lines(&self) -> String {
            self.log
                .entries()
                .iter()
                .map(|(at, entry)| {
                    String::from_utf8(crate::activity::encode::encode(*at, entry))
                        .expect("a log line is UTF-8")
                })
                .collect()
        }
    }

    #[test]
    fn each_served_action_adds_one_control_entry_after_the_main_screen_entries() {
        let mut rig = Rig::serving_all();
        set_session_limit(&mut rig.app, 3);
        assert!(rig.send("api/one", TEXT).ok);
        assert_eq!(rig.kinds(), ["prompt_sent", "control_request"]);
        assert!(rig.spawn_with("api", "fix-login", None, true, None).ok);
        assert_eq!(
            rig.kinds(),
            [
                "prompt_sent",
                "control_request",
                "workspace_created",
                "session_created",
                "control_request",
            ]
        );
        assert!(rig.stop("api/two").ok);
        let refused = rig.spawn("api", "x y");
        assert_spawn_refused(
            &rig,
            &refused,
            ControlFailure::SessionLimit,
            "the session limit of 3 is reached",
        );
        // The refused spawn adds its control entry and nothing else.
        let kinds = rig.kinds();
        assert_eq!(kinds.last(), Some(&"control_request"));
        assert_eq!(kinds[kinds.len() - 2], "control_request");
        assert_eq!(
            rig.control_entries(),
            [
                (
                    ControlVerb::Send,
                    Some("api/one".to_string()),
                    ControlOutcome::Ok
                ),
                (
                    ControlVerb::Spawn,
                    Some("api/fix-login".to_string()),
                    ControlOutcome::Ok
                ),
                (
                    ControlVerb::Stop,
                    Some("api/two".to_string()),
                    ControlOutcome::Ok
                ),
                (
                    ControlVerb::Spawn,
                    Some("api/x y".to_string()),
                    ControlOutcome::Failed(ControlFailure::SessionLimit)
                ),
            ]
        );
        let lines = rig.log_lines();
        assert!(lines.contains(
            r#""kind":"control_request","verb":"spawn","session":"api/x y","outcome":"failed","reason":"session_limit""#
        ));
    }

    #[test]
    fn a_refusal_before_any_main_screen_step_adds_only_the_control_entry() {
        type Case = (&'static str, fn(&mut Rig) -> Answer, ControlFailure);
        let cases: [Case; 8] = [
            (
                "unknown session",
                |rig| rig.send("nope", TEXT),
                ControlFailure::UnknownSession,
            ),
            (
                "bad prompt",
                |rig| rig.send("one", " "),
                ControlFailure::BadPrompt,
            ),
            (
                "unassigned target",
                |rig| {
                    rig.app.unassigned = unassigned_rows(&[("oxherd-7", 9, false)]);
                    rig.send("oxherd-7", TEXT)
                },
                ControlFailure::UnassignedSession,
            ),
            (
                "unknown project",
                |rig| rig.spawn("nope", "fix-login"),
                ControlFailure::UnknownProject,
            ),
            (
                "bad name",
                |rig| rig.spawn("api", "fix login"),
                ControlFailure::InvalidName,
            ),
            (
                "session limit",
                |rig| {
                    set_session_limit(&mut rig.app, 2);
                    rig.spawn("api", "fix-login")
                },
                ControlFailure::SessionLimit,
            ),
            (
                "bad initial prompt",
                |rig| rig.spawn_with("api", "fix-login", None, true, Some(" ")),
                ControlFailure::BadPrompt,
            ),
            (
                "unknown stop target",
                |rig| rig.stop("nope"),
                ControlFailure::UnknownSession,
            ),
        ];
        for (label, serve, code) in cases {
            let mut rig = Rig::serving_all();
            let answer = serve(&mut rig);
            assert!(!answer.ok, "{label}");
            assert_eq!(rig.kinds(), ["control_request"], "{label}");
            assert_eq!(last_outcome(&rig), ControlOutcome::Failed(code), "{label}");
        }
    }

    #[test]
    fn already_stopping_is_ok_and_writes_no_stopped_entry() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        assert!(rig.stop("api/one").ok);
        let answer = rig.stop("api/one");
        assert_eq!(
            answer.document,
            Some(stop_document("api/one", "already_stopping"))
        );
        assert!(rig.stopped_entries().is_empty());
        let outcomes: Vec<_> = rig
            .control_entries()
            .into_iter()
            .map(|(_, _, outcome)| outcome)
            .collect();
        assert_eq!(outcomes, [ControlOutcome::Ok, ControlOutcome::Ok]);
    }

    /// The failure code the last control entry of `rig` records.
    fn code_of(rig: &Rig) -> &'static str {
        match last_outcome(rig) {
            ControlOutcome::Failed(code) => code.as_str(),
            ControlOutcome::Ok => panic!("a failure was expected"),
        }
    }

    #[test]
    fn every_failure_code_of_the_contract_is_produced_by_some_case() {
        let mut seen: Vec<&'static str> = Vec::new();

        // The session argument.
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.send("nope", TEXT);
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.app.projects = ProjectList::default()
            .with_added("/work/api", true)
            .and_then(|list| list.with_added("/work/web", true))
            .expect("projects");
        rig.app.sessions = sessions_holding(&[
            (1, 1, "one", SessionStatus::Idle, None),
            (3, 2, "one", SessionStatus::Idle, None),
        ]);
        rig.send("one", TEXT);
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.app.unassigned = unassigned_rows(&[("oxherd-7", 9, false)]);
        rig.send("oxherd-7", TEXT);
        seen.push(code_of(&rig));

        // `send`.
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.send("one", "");
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.app.stopping.insert(
            SessionId(1),
            Stopping::requested(
                SessionId(1),
                7,
                Duration::ZERO,
                &rig.services.timing,
                StopThen::MarkExited,
            ),
        );
        rig.send("one", TEXT);
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Exited, None);
        rig.send("one", TEXT);
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.send("one", "first");
        rig.send("one", "second");
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.services.sink = Box::new(MemorySink::failing(false, "no space"));
        rig.send("one", TEXT);
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.host.push_send(Err(send_failure("no such pane")));
        rig.send("one", TEXT);
        seen.push(code_of(&rig));

        // `spawn`.
        let mut rig = Rig::spawning();
        rig.spawn("nope", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        register_project(
            &mut rig.app,
            &mut rig.services,
            "/other/api",
            ProjectDir::Present,
        );
        rig.spawn("api", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        set_project_dir(&mut rig.services, ProjectDir::Missing);
        rig.spawn("api", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        rig._bin = Some(install_tools(&mut rig.services, &[]));
        rig.spawn("api", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        set_session_limit(&mut rig.app, 1);
        seeded(&mut rig, &[(5, "other", SessionStatus::Working)]);
        rig.spawn("api", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        rig.spawn("api", "fix login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        rig.workspaces = script_workspaces(
            &mut rig.services,
            isolation_available(),
            vec![Err(failed_workspace(
                "/work/api",
                "fix-login",
                "the branch already exists",
                None,
                RollbackReport::default(),
            ))],
        );
        rig.spawn("api", "fix-login");
        seen.push(code_of(&rig));
        let mut rig = Rig::spawning();
        rig.spawn_with("api", "fix-login", None, true, Some(" "));
        seen.push(code_of(&rig));

        // `stop`.
        let mut rig = Rig::over(SessionStatus::Working, None);
        rig.signals.push_result(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "no permission",
        )));
        rig.stop("api/one");
        seen.push(code_of(&rig));
        let mut rig = Rig::over(SessionStatus::Exited, None);
        rig.stop("api/one");
        assert_eq!(code_of(&rig), "session_ended");

        // A request whose answer cannot be written.
        let mut rig = Rig::new();
        rig.request("act", SEND);
        rig.inbox.fail_answers(true);
        rig.check(0);
        seen.push(code_of(&rig));

        // A request that cannot be read as one.
        let mut rig = Rig::new();
        rig.request("odd", r#"{"verb":"restart"}"#);
        rig.request("bad", "not json");
        rig.inbox.add_file("notes.txt", b"x", at(BASE - 1));
        rig.check(0);
        seen.extend(rig.control_entries().into_iter().filter_map(
            |(_, _, outcome)| match outcome {
                ControlOutcome::Failed(code) => Some(code.as_str()),
                ControlOutcome::Ok => None,
            },
        ));

        for code in [
            "unknown_session",
            "ambiguous_session",
            "unassigned_session",
            "bad_prompt",
            "session_stopping",
            "session_ended",
            "prompt_already_held",
            "not_saved",
            "host_failed",
            "unknown_project",
            "ambiguous_project",
            "project_missing",
            "tool_unavailable",
            "session_limit",
            "invalid_name",
            "workspace_failed",
            "signal_failed",
            "answer_not_written",
            "malformed_request",
            "unknown_verb",
            "bad_name",
        ] {
            assert!(seen.contains(&code), "no case produces {code}: {seen:?}");
        }
    }

    #[test]
    fn a_prompt_text_is_in_no_log_line_answer_message_or_debug_output() {
        // A send that is delivered and one that is refused, and a spawn with a prompt that is
        // started and one that is refused.
        let mut rig = Rig::serving_all();
        set_session_limit(&mut rig.app, 3);
        let sent = rig.send("api/one", MARKER);
        let spawned = rig.spawn_with("api", "fix-login", None, true, Some(MARKER));
        let refused = rig.spawn_with("api", "fix-login", None, true, Some(MARKER));
        let missing = rig.send("nope", MARKER);
        assert!(sent.ok && spawned.ok && !refused.ok && !missing.ok);
        for answer in [&sent, &spawned, &refused, &missing] {
            let encoded = String::from_utf8(answer.encode()).expect("UTF-8");
            assert!(!encoded.contains(MARKER), "{encoded}");
            assert!(!format!("{answer:?}").contains(MARKER));
        }
        assert!(!rig.log_lines().contains(MARKER));
        assert!(!format!("{:?}", rig.log.entries()).contains(MARKER));

        // A host that refuses the input and a hold that cannot be saved.
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.host.push_send(Err(send_failure("no such pane")));
        let answer = rig.send("one", MARKER);
        assert!(!format!("{answer:?}").contains(MARKER));
        assert!(!rig.log_lines().contains(MARKER));
        let mut rig = Rig::over(SessionStatus::Starting, None);
        rig.services.sink = Box::new(MemorySink::failing(false, "no space"));
        let answer = rig.send("one", MARKER);
        assert!(!format!("{answer:?}").contains(MARKER));
        assert!(!rig.log_lines().contains(MARKER));

        // The request types never print the text.
        for request in [
            Request::send("one", MARKER),
            Request::spawn("api", "fix-login", None, false, Some(MARKER)),
        ] {
            assert!(!format!("{request:?}").contains(MARKER));
        }
    }

    // ----- malformed requests (US7, FR-022, C-4, C-15) -----

    use crate::control::{MAX_ACTION_REQUEST_BYTES, MAX_REQUEST_BYTES};

    /// `body` followed by spaces up to `length` bytes: still one JSON object.
    fn padded(body: &str, length: usize) -> String {
        format!("{body}{}", " ".repeat(length - body.len()))
    }

    #[test]
    fn a_malformed_action_request_is_answered_changes_nothing_and_the_next_one_is_served() {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        let before = rig.app.sessions.clone();
        let cases = [
            (
                "no-prompt",
                r#"{"verb":"send","session":"one"}"#.to_string(),
            ),
            ("no-name", r#"{"verb":"spawn","project":"api"}"#.to_string()),
            (
                "prompt-type",
                r#"{"verb":"send","session":"one","prompt":5}"#.to_string(),
            ),
            (
                "isolation-type",
                r#"{"verb":"spawn","project":"api","name":"fix","isolation":"yes"}"#.to_string(),
            ),
            (
                "send-over",
                padded(
                    r#"{"verb":"send","session":"one","prompt":"x"}"#,
                    MAX_ACTION_REQUEST_BYTES + 1,
                ),
            ),
            (
                "stop-over",
                padded(r#"{"verb":"stop","session":"two"}"#, MAX_REQUEST_BYTES + 1),
            ),
            ("list-over", padded(r#"{"verb":"list"}"#, 100 * 1024)),
        ];
        for (id, body) in &cases {
            rig.request(id, body);
        }
        rig.check(0);

        let answers = rig.answers();
        assert_eq!(answers.len(), cases.len());
        for answer in &answers {
            let message = failure(answer);
            assert_eq!(
                message.failed,
                "malformed request",
                "{}",
                answer.id.as_str()
            );
            assert_eq!(message.unchanged, "nothing was changed");
        }
        assert!(rig.inbox.requests_left().is_empty());
        assert_eq!(rig.control_entries().len(), cases.len());
        assert!(
            rig.control_entries()
                .iter()
                .all(|(verb, session, outcome)| {
                    *verb == ControlVerb::Unknown
                        && session.is_none()
                        && *outcome == ControlOutcome::Failed(ControlFailure::MalformedRequest)
                })
        );

        // No session was started, stopped, or typed into; nothing was saved or made.
        assert!(rig.host.calls().is_empty());
        assert!(rig.host.sent().is_empty());
        assert!(rig.workspaces.calls().is_empty());
        assert!(rig.signals.calls().is_empty());
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.app.sessions, before);

        // A control character in the prompt is the prompt error, and sends nothing.
        let control = rig.send("one", "a\u{1b}b");
        assert_eq!(
            failure(&control).failed,
            "the prompt contains a control character"
        );
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::BadPrompt)
        );
        assert!(rig.host.calls().is_empty());
        assert!(rig.sink.saved().is_empty());
        assert_eq!(rig.app.sessions, before);

        // The manager keeps serving: the next valid request is answered and acted on.
        let valid = rig.send("one", TEXT);
        assert_eq!(document(&valid)["delivery"], "sent");
        assert_eq!(rig.sent(), [TEXT]);
    }

    // ---- the main session is refused (US4, contracts/cli.md §1) ----

    const MAIN_SPELLINGS: [&str; 3] = ["oxherd-main", "OXHERD-MAIN", "Oxherd-Main"];

    /// `rig` with a running main session: the host lists `oxherd-main` alive next to the sessions.
    fn rig_with_running_main() -> Rig {
        let mut rig = Rig::over(SessionStatus::Idle, None);
        rig.app.main = Some(MainSession::starting(ToolId::ClaudeCode, 1));
        rig.host.script_liveness([listing_named(&[(
            crate::session_host::MAIN_HANDLE,
            4242,
            false,
            None,
        )])]);
        rig
    }

    /// The failure of the last control entry is `MainSession` and the main session is unchanged.
    fn assert_main_refused(rig: &Rig, verb: ControlVerb, session: &str) {
        let entry = rig.control_entries().pop().expect("a control entry");
        assert_eq!(
            entry,
            (
                verb,
                Some(session.to_string()),
                ControlOutcome::Failed(ControlFailure::MainSession)
            )
        );
        assert!(rig.host.calls().is_empty(), "the host is not asked");
        assert!(rig.host.sent().is_empty(), "nothing is typed");
        assert!(rig.signals.calls().is_empty(), "no signal is sent");
        assert!(rig.app.unassigned_stops.is_empty(), "no stop begins");
        assert!(rig.sink.saved().is_empty(), "nothing is saved");
    }

    #[test]
    fn send_refuses_the_main_session_in_any_ascii_case_before_resolution() {
        for running in [true, false] {
            for spelling in MAIN_SPELLINGS {
                let mut rig = if running {
                    rig_with_running_main()
                } else {
                    Rig::over(SessionStatus::Idle, None)
                };
                assert_eq!(rig.app.main.is_some(), running);
                let answer = rig.send(spelling, TEXT);
                assert_eq!(
                    failure(&answer),
                    &ErrorMessage::main_session_send(),
                    "{spelling} {running}"
                );
                assert_main_refused(&rig, ControlVerb::Send, spelling);
                // The refusal comes before the prompt rules: an empty text gets the same answer.
                let answer = rig.send(spelling, "");
                assert_eq!(failure(&answer), &ErrorMessage::main_session_send());
            }
        }
    }

    #[test]
    fn stop_refuses_the_main_session_in_any_ascii_case_before_resolution() {
        for running in [true, false] {
            for spelling in MAIN_SPELLINGS {
                let mut rig = if running {
                    rig_with_running_main()
                } else {
                    Rig::over(SessionStatus::Idle, None)
                };
                let answer = rig.stop(spelling);
                assert_eq!(
                    Rig::error_of(&answer),
                    &ErrorMessage::main_session_stop(),
                    "{spelling} {running}"
                );
                assert_main_refused(&rig, ControlVerb::Stop, spelling);
                assert_eq!(rig.app.main.is_some(), running);
            }
        }
    }

    #[test]
    fn the_refusal_leaves_the_main_session_and_the_screen_unchanged() {
        let mut rig = rig_with_running_main();
        let main = rig.app.main;
        let screen = (
            rig.app.mode.clone(),
            rig.app.selected.clone(),
            rig.app.notices.clone(),
        );
        rig.send("oxherd-main", TEXT);
        rig.stop("oxherd-main");
        assert_eq!(rig.app.main, main);
        assert_eq!(
            (
                rig.app.mode.clone(),
                rig.app.selected.clone(),
                rig.app.notices.clone()
            ),
            screen
        );
    }

    #[test]
    fn each_refusal_writes_one_failed_entry_with_no_prompt_text() {
        let mut rig = rig_with_running_main();
        rig.send("oxherd-main", TEXT);
        rig.stop("oxherd-main");
        assert_eq!(
            rig.control_entries(),
            [
                (
                    ControlVerb::Send,
                    Some("oxherd-main".to_string()),
                    ControlOutcome::Failed(ControlFailure::MainSession)
                ),
                (
                    ControlVerb::Stop,
                    Some("oxherd-main".to_string()),
                    ControlOutcome::Failed(ControlFailure::MainSession)
                ),
            ]
        );
        for (_, entry) in rig.log.entries() {
            assert!(!format!("{entry:?}").contains(TEXT), "{entry:?}");
        }
    }

    #[test]
    fn qualified_oxherd_main_resolves() {
        let mut rig = Rig::new();
        let projects = ProjectList::default()
            .with_added("/work/api", true)
            .expect("a project");
        rig.app = App::with_projects(Vec::new(), projects);
        rig.app.sessions = sessions_holding(&[(1, 1, "oxherd-main", SessionStatus::Idle, None)]);
        rig.host.script_liveness([listing(&[(1, 7, false)])]);
        let answer = rig.send("api/oxherd-main", TEXT);
        assert_eq!(
            document(&answer),
            &json!({"version": 1, "session": "api/oxherd-main", "delivery": "sent"})
        );
        assert_eq!(rig.sent(), [TEXT]);
        assert_eq!(last_outcome(&rig), ControlOutcome::Ok);
    }

    #[test]
    fn the_bare_main_handle_is_refused_even_when_a_project_session_has_that_name() {
        let mut rig = Rig::new();
        let projects = ProjectList::default()
            .with_added("/work/api", true)
            .expect("a project");
        rig.app = App::with_projects(Vec::new(), projects);
        rig.app.sessions = sessions_holding(&[(1, 1, "oxherd-main", SessionStatus::Working, None)]);
        rig.host.script_liveness([listing(&[(1, 7, false)])]);
        let answer = rig.send("OXHERD-MAIN", TEXT);
        assert_eq!(failure(&answer), &ErrorMessage::main_session_send());
        let answer = rig.stop("OXHERD-MAIN");
        assert_eq!(Rig::error_of(&answer), &ErrorMessage::main_session_stop());
        assert!(rig.host.sent().is_empty());
        assert!(rig.signals.calls().is_empty());
        assert_eq!(
            rig.app.sessions.get(SessionId(1)).expect("kept").status,
            SessionStatus::Working
        );
    }

    #[test]
    fn output_of_the_main_session_is_an_unknown_session() {
        let mut rig = rig_with_running_main();
        let answer = rig.serve("output", Request::output("oxherd-main"));
        assert_eq!(
            Rig::error_of(&answer).failed,
            "no session matches \"oxherd-main\""
        );
        assert_eq!(
            last_outcome(&rig),
            ControlOutcome::Failed(ControlFailure::UnknownSession)
        );
    }

    #[test]
    fn the_list_document_holds_no_entry_for_a_running_main_session() {
        let mut rig = rig_with_running_main();
        let answer = rig.serve("list", Request::list());
        let text = document(&answer).to_string();
        assert!(!text.contains("oxherd-main"), "{text}");
        assert_eq!(last_outcome(&rig), ControlOutcome::Ok);
    }
}
