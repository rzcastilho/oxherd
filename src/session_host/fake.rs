//! A scripted session host for unit tests of its callers.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;

use super::{
    AttachClient, CreateRequest, Created, FailureCause, FinalOutput, Handle, HostFailure,
    HostProbe, Liveness, PaneInfo, Screens, SessionGateway, SessionHostStatus,
};
use crate::error::HostUnavailableReason;
use crate::sessions::SessionId;
use crate::sessions::prompt::PromptText;
use crate::status::screen::ScreenText;
use crate::ui::keys::Key;
use crate::ui::theme::Theme;

/// One call the code under test made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCall {
    Liveness,
    Create(CreateRequest),
    Remove(Handle),
    Attach {
        handle: Handle,
        hint: String,
        detach: Key,
        theme: Theme,
    },
    StatusStyle(Theme),
    Screens(Vec<Handle>),
    SendText {
        handle: Handle,
        text: String,
    },
    FinalOutput(Handle),
    Detach(Handle),
}

/// The tmux client of a scripted attach: `try_wait` answers `Ok(false)` for the first `polls`
/// calls, then `Ok(true)`, or an error when it was made with [`ScriptedClient::failing_after`]
/// (`wait` returns either way).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedClient {
    polls: usize,
    fails: bool,
}

impl ScriptedClient {
    /// Exits after `polls` calls of `try_wait`.
    pub fn after(polls: usize) -> Self {
        Self {
            polls,
            fails: false,
        }
    }

    /// Answers `try_wait` with an error instead of exiting, after `polls` calls.
    pub fn failing_after(polls: usize) -> Self {
        Self { polls, fails: true }
    }
}

impl AttachClient for ScriptedClient {
    fn try_wait(&mut self) -> io::Result<bool> {
        if self.polls > 0 {
            self.polls -= 1;
            Ok(false)
        } else if self.fails {
            Err(io::Error::other("scripted try_wait failure"))
        } else {
            Ok(true)
        }
    }

    fn wait(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The pid an unscripted `create` answers with.
pub const DEFAULT_PID: u32 = 4242;

#[derive(Debug)]
struct Script {
    /// Answers of `liveness`, in order; the last one repeats.
    liveness: VecDeque<Liveness>,
    create: VecDeque<Result<Created, HostFailure>>,
    remove: VecDeque<Result<(), HostFailure>>,
    attach: VecDeque<Result<ScriptedClient, HostFailure>>,
    /// Answers of `screens`, in order; the last one repeats. Empty: `Captured(empty)`.
    screens: VecDeque<Screens>,
    /// Answers of `send_text`, in order; empty: `Ok(())`.
    send: VecDeque<Result<(), HostFailure>>,
    /// The sends that were answered `Ok`.
    sent: Vec<(Handle, String)>,
    /// Answers of `final_output`, in order; the last one repeats. Empty: `Gone`.
    final_output: VecDeque<FinalOutput>,
    /// Answers of `detach`, in order; empty: `Ok(())`.
    detach: VecDeque<Result<(), HostFailure>>,
    /// Answers of `set_status_style`, in order; empty: `Ok(())`.
    status_style: VecDeque<Result<(), HostFailure>>,
    calls: Vec<HostCall>,
}

/// Answers from a script and records every call. Clones share the script and the record, so a
/// test keeps one while the app owns the other.
#[derive(Debug, Clone)]
pub struct ScriptedHost {
    script: Rc<RefCell<Script>>,
}

impl Default for ScriptedHost {
    /// No server, creation succeeds with [`DEFAULT_PID`], removal and attach succeed.
    fn default() -> Self {
        Self {
            script: Rc::new(RefCell::new(Script {
                liveness: VecDeque::from([Liveness::NoServer]),
                create: VecDeque::new(),
                remove: VecDeque::new(),
                attach: VecDeque::new(),
                screens: VecDeque::new(),
                send: VecDeque::new(),
                sent: Vec::new(),
                final_output: VecDeque::new(),
                detach: VecDeque::new(),
                status_style: VecDeque::new(),
                calls: Vec::new(),
            })),
        }
    }
}

/// A `Listing` with one pane per `(session id, pid, dead)`.
pub fn listing(panes: &[(u64, u32, bool)]) -> Liveness {
    Liveness::Listing(
        panes
            .iter()
            .map(|&(id, pid, dead)| {
                (
                    Handle::of(SessionId(id)).as_str().to_string(),
                    PaneInfo {
                        pid,
                        dead,
                        activity: None,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>(),
    )
}

/// A `Listing` with one pane per `(host name, pid, dead, activity)`, for names that are not
/// handles of the manager and for scripted activity times.
pub fn listing_named(panes: &[(&str, u32, bool, Option<u64>)]) -> Liveness {
    Liveness::Listing(
        panes
            .iter()
            .map(|&(name, pid, dead, activity)| {
                (
                    name.to_string(),
                    PaneInfo {
                        pid,
                        dead,
                        activity,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>(),
    )
}

/// An `Unknown` answer, with the cause of a command that exited 1.
pub fn unknown(detail: &str) -> Liveness {
    unknown_with_cause(detail, FailureCause::Exited(Some(1)))
}

/// An `Unknown` answer with the given cause.
pub fn unknown_with_cause(detail: &str, cause: FailureCause) -> Liveness {
    Liveness::Unknown(
        HostFailure {
            what: "list the running agents".to_string(),
            detail: detail.to_string(),
        },
        cause,
    )
}

impl ScriptedHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next `liveness` calls answer `answers` in order; the last answer repeats. Replaces
    /// what was scripted before.
    pub fn script_liveness(&self, answers: impl IntoIterator<Item = Liveness>) {
        let answers: VecDeque<Liveness> = answers.into_iter().collect();
        if !answers.is_empty() {
            self.script.borrow_mut().liveness = answers;
        }
    }

    /// The next `screens` calls answer `answers` in order; the last answer repeats. Replaces what
    /// was scripted before. The answer is given as scripted, whatever handles were asked for.
    pub fn script_screens(&self, answers: impl IntoIterator<Item = Screens>) {
        let answers: VecDeque<Screens> = answers.into_iter().collect();
        if !answers.is_empty() {
            self.script.borrow_mut().screens = answers;
        }
    }

    /// Sets the visible screen of `handle` in the answer that repeats (the last one scripted): a
    /// `Captured` answer gains or replaces the entry, any other answer (or none) becomes a
    /// `Captured` with just this entry.
    pub fn set_screen(&self, handle: &Handle, rows: &[&str]) {
        let screen = ScreenText::from_rows(rows);
        let mut script = self.script.borrow_mut();
        match script.screens.back_mut() {
            Some(Screens::Captured(screens)) => {
                screens.insert(handle.clone(), screen);
            }
            _ => {
                script.screens.pop_back();
                script.screens.push_back(Screens::Captured(BTreeMap::from([(
                    handle.clone(),
                    screen,
                )])));
            }
        }
    }

    /// Queues the answer of the next unanswered `create`.
    pub fn push_create(&self, answer: Result<Created, HostFailure>) {
        self.script.borrow_mut().create.push_back(answer);
    }

    /// Queues the answer of the next unanswered `remove`.
    pub fn push_remove(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().remove.push_back(answer);
    }

    /// Queues the answer of the next unanswered `attach`; an unscripted one is
    /// `ScriptedClient::after(0)`, a client that exits at once.
    pub fn push_attach(&self, answer: Result<ScriptedClient, HostFailure>) {
        self.script.borrow_mut().attach.push_back(answer);
    }

    /// Queues the answer of the next unanswered `send_text`; an unscripted one is `Ok(())`.
    pub fn push_send(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().send.push_back(answer);
    }

    /// Queues the answer of the next unanswered `final_output`; the last one queued repeats, and
    /// an unscripted host answers `Gone`.
    pub fn push_final_output(&self, answer: FinalOutput) {
        self.script.borrow_mut().final_output.push_back(answer);
    }

    /// Queues the answer of the next unanswered `detach`; an unscripted one is `Ok(())`.
    pub fn push_detach(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().detach.push_back(answer);
    }

    /// Queues the answer of the next unanswered `set_status_style`; an unscripted one is `Ok(())`.
    pub fn push_status_style(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().status_style.push_back(answer);
    }

    /// The theme of every `set_status_style`, in order.
    pub fn status_styles(&self) -> Vec<Theme> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::StatusStyle(theme) => Some(theme),
                _ => None,
            })
            .collect()
    }

    /// The handle and text of every `send_text` that answered `Ok`, in order.
    pub fn sent(&self) -> Vec<(Handle, String)> {
        self.script.borrow().sent.clone()
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<HostCall> {
        self.script.borrow().calls.clone()
    }

    /// The Detach key of every `attach` so far, in order.
    pub fn attach_keys(&self) -> Vec<Key> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::Attach { detach, .. } => Some(detach),
                _ => None,
            })
            .collect()
    }

    /// The requests of every `create` so far.
    pub fn create_requests(&self) -> Vec<CreateRequest> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::Create(request) => Some(request),
                _ => None,
            })
            .collect()
    }
}

impl SessionGateway for ScriptedHost {
    fn liveness(&self) -> Liveness {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Liveness);
        if script.liveness.len() > 1 {
            script.liveness.pop_front()
        } else {
            script.liveness.front().cloned()
        }
        .unwrap_or(Liveness::NoServer)
    }

    fn create(&self, request: &CreateRequest) -> Result<Created, HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Create(request.clone()));
        script
            .create
            .pop_front()
            .unwrap_or(Ok(Created { pid: DEFAULT_PID }))
    }

    fn remove(&self, handle: &Handle) -> Result<(), HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Remove(handle.clone()));
        script.remove.pop_front().unwrap_or(Ok(()))
    }

    fn screens(&self, handles: &[Handle]) -> Screens {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Screens(handles.to_vec()));
        if script.screens.len() > 1 {
            script.screens.pop_front()
        } else {
            script.screens.front().cloned()
        }
        .unwrap_or_else(|| Screens::Captured(BTreeMap::new()))
    }

    fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::SendText {
            handle: handle.clone(),
            text: text.as_str().to_string(),
        });
        let answer = script.send.pop_front().unwrap_or(Ok(()));
        if answer.is_ok() {
            script
                .sent
                .push((handle.clone(), text.as_str().to_string()));
        }
        answer
    }

    fn final_output(&self, handle: &Handle) -> FinalOutput {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::FinalOutput(handle.clone()));
        if script.final_output.len() > 1 {
            script.final_output.pop_front()
        } else {
            script.final_output.front().cloned()
        }
        .unwrap_or(FinalOutput::Gone)
    }

    fn detach(&self, handle: &Handle) -> Result<(), HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Detach(handle.clone()));
        script.detach.pop_front().unwrap_or(Ok(()))
    }

    fn set_status_style(&self, theme: Theme) -> Result<(), HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::StatusStyle(theme));
        script.status_style.pop_front().unwrap_or(Ok(()))
    }

    fn attach(
        &self,
        handle: &Handle,
        hint: &str,
        detach: Key,
        theme: Theme,
    ) -> Result<Box<dyn AttachClient>, HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Attach {
            handle: handle.clone(),
            hint: hint.to_string(),
            detach,
            theme,
        });
        script
            .attach
            .pop_front()
            .unwrap_or_else(|| Ok(ScriptedClient::after(0)))
            .map(|client| Box::new(client) as Box<dyn AttachClient>)
    }
}

/// A [`HostProbe`] that answers one fixed status and counts its calls. Clones share the count, so
/// a test keeps one while the app owns the other.
#[derive(Debug, Clone)]
pub struct FixedProbe {
    status: SessionHostStatus,
    calls: Rc<RefCell<usize>>,
}

impl FixedProbe {
    fn answering(status: SessionHostStatus) -> Self {
        Self {
            status,
            calls: Rc::new(RefCell::new(0)),
        }
    }

    /// A probe that finds the host at `program`.
    pub fn available(program: &str) -> Self {
        Self::answering(SessionHostStatus::Available {
            program: PathBuf::from(program),
        })
    }

    /// A probe that finds the host unusable for `reason`, with no detail.
    pub fn unavailable(reason: HostUnavailableReason) -> Self {
        Self::answering(SessionHostStatus::Unavailable {
            reason,
            detail: String::new(),
        })
    }

    /// How many times `probe` was called, on this probe and on every clone of it.
    pub fn calls(&self) -> usize {
        *self.calls.borrow()
    }
}

impl HostProbe for FixedProbe {
    fn probe(&self) -> SessionHostStatus {
        *self.calls.borrow_mut() += 1;
        self.status.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_host::AgentState;
    use std::path::PathBuf;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    fn detach() -> Key {
        Key::default_detach()
    }

    fn request() -> CreateRequest {
        CreateRequest {
            handle: Handle::of(SessionId(1)),
            program: PathBuf::from("/bin/claude"),
            dir: PathBuf::from("/tmp"),
            size: (80, 24),
            hint: "h".to_string(),
            detach: detach(),
            theme: Theme::Dark,
            env_names: Vec::new(),
        }
    }

    fn handle(id: u64) -> Handle {
        Handle::of(SessionId(id))
    }

    #[test]
    fn fixed_probe_counts_calls_across_clones() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let clone = probe.clone();
        assert_eq!(probe.calls(), 0);
        assert_eq!(
            probe.probe(),
            SessionHostStatus::Available {
                program: PathBuf::from("/usr/bin/tmux")
            }
        );
        clone.probe();
        assert_eq!((probe.calls(), clone.calls()), (2, 2));
        let down = FixedProbe::unavailable(HostUnavailableReason::TimedOut);
        assert_eq!(
            down.probe(),
            SessionHostStatus::Unavailable {
                reason: HostUnavailableReason::TimedOut,
                detail: String::new()
            }
        );
        assert_eq!(down.calls(), 1);
    }

    #[test]
    fn send_text_records_every_call_and_lists_the_successes() {
        let host = ScriptedHost::new();
        let failure = HostFailure {
            what: "send the prompt".to_string(),
            detail: "boom".to_string(),
        };
        host.push_send(Err(failure.clone()));
        let text = PromptText::parse("hello\nworld").unwrap();

        assert_eq!(host.send_text(&handle(1), &text), Err(failure));
        assert_eq!(host.send_text(&handle(2), &text), Ok(()));

        assert_eq!(
            host.calls(),
            [
                HostCall::SendText {
                    handle: handle(1),
                    text: "hello\nworld".to_string()
                },
                HostCall::SendText {
                    handle: handle(2),
                    text: "hello\nworld".to_string()
                },
            ]
        );
        assert_eq!(host.sent(), [(handle(2), "hello\nworld".to_string())]);
    }

    #[test]
    fn final_output_answers_in_order_repeats_the_last_and_defaults_to_gone() {
        let host = ScriptedHost::new();
        assert_eq!(host.final_output(&handle(1)), FinalOutput::Gone);

        host.push_final_output(FinalOutput::Held(vec!["one".to_string()]));
        host.push_final_output(FinalOutput::Held(Vec::new()));
        assert_eq!(
            host.final_output(&handle(1)),
            FinalOutput::Held(vec!["one".to_string()])
        );
        assert_eq!(host.final_output(&handle(2)), FinalOutput::Held(Vec::new()));
        assert_eq!(host.final_output(&handle(3)), FinalOutput::Held(Vec::new()));
    }

    #[test]
    fn detach_answers_from_its_queue_then_succeeds() {
        let host = ScriptedHost::new();
        let failure = HostFailure {
            what: "detach from the ended session".to_string(),
            detail: "boom".to_string(),
        };
        host.push_detach(Err(failure.clone()));
        assert_eq!(host.detach(&handle(1)), Err(failure));
        assert_eq!(host.detach(&handle(1)), Ok(()));
        assert_eq!(host.detach(&handle(1)), Ok(()));
    }

    #[test]
    fn final_output_and_detach_calls_are_recorded_with_their_handles() {
        let host = ScriptedHost::new();
        host.final_output(&handle(1));
        let _ = host.detach(&handle(2));
        host.final_output(&handle(3));
        assert_eq!(
            host.calls(),
            [
                HostCall::FinalOutput(handle(1)),
                HostCall::Detach(handle(2)),
                HostCall::FinalOutput(handle(3)),
            ]
        );
    }

    #[test]
    fn liveness_answers_in_order_and_repeats_the_last() {
        let host = ScriptedHost::new();
        host.script_liveness([listing(&[(1, 10, false)]), Liveness::NoServer]);
        assert_eq!(host.liveness().state_of(&handle(1)), AgentState::Alive(10));
        assert_eq!(host.liveness(), Liveness::NoServer);
        assert_eq!(host.liveness(), Liveness::NoServer);
    }

    #[test]
    fn the_default_host_has_no_server() {
        assert_eq!(ScriptedHost::new().liveness(), Liveness::NoServer);
    }

    #[test]
    fn create_remove_and_attach_answer_from_their_queues_then_succeed() {
        let host = ScriptedHost::new();
        let failure = HostFailure {
            what: "start the agent in the session host".to_string(),
            detail: "boom".to_string(),
        };
        host.push_create(Err(failure.clone()));
        host.push_remove(Err(failure.clone()));
        host.push_attach(Err(failure.clone()));

        assert_eq!(host.create(&request()), Err(failure.clone()));
        assert_eq!(host.create(&request()), Ok(Created { pid: DEFAULT_PID }));
        assert_eq!(host.remove(&handle(1)), Err(failure.clone()));
        assert_eq!(host.remove(&handle(1)), Ok(()));
        assert_eq!(
            host.attach(&handle(1), "h", detach(), Theme::Dark)
                .unwrap_err(),
            failure
        );
        assert!(
            host.attach(&handle(1), "h", detach(), Theme::Dark)
                .unwrap()
                .try_wait()
                .unwrap()
        );
    }

    #[test]
    fn a_scripted_client_exits_or_fails_after_its_polls() {
        let mut client = ScriptedClient::after(2);
        assert!(!client.try_wait().unwrap());
        assert!(!client.try_wait().unwrap());
        assert!(client.try_wait().unwrap());
        client.wait().unwrap();

        let mut client = ScriptedClient::failing_after(1);
        assert!(!client.try_wait().unwrap());
        assert!(client.try_wait().is_err());
        client.wait().unwrap();
    }

    #[test]
    fn every_call_is_recorded_in_order_with_the_full_request() {
        let host = ScriptedHost::new();
        let shared = host.clone();

        host.liveness();
        host.create(&request()).unwrap();
        host.remove(&handle(2)).unwrap();
        host.attach(&handle(3), "hint", detach(), Theme::Light)
            .unwrap();
        host.set_status_style(Theme::Light).unwrap();

        assert_eq!(
            shared.calls(),
            [
                HostCall::Liveness,
                HostCall::Create(request()),
                HostCall::Remove(handle(2)),
                HostCall::Attach {
                    handle: handle(3),
                    hint: "hint".to_string(),
                    detach: detach(),
                    theme: Theme::Light,
                },
                HostCall::StatusStyle(Theme::Light),
            ]
        );
        assert_eq!(shared.create_requests(), [request()]);
    }

    fn failed(detail: &str) -> Screens {
        Screens::Failed(HostFailure {
            what: "read the agents' screens".to_string(),
            detail: detail.to_string(),
        })
    }

    fn rows(screens: &Screens, id: u64) -> Vec<String> {
        match screens {
            Screens::Captured(map) => map[&handle(id)].rows.clone(),
            other => panic!("expected Captured, got {other:?}"),
        }
    }

    #[test]
    fn the_default_screens_answer_is_captured_empty() {
        let host = ScriptedHost::new();
        assert_eq!(
            host.screens(&[handle(1)]),
            Screens::Captured(BTreeMap::new())
        );
        assert_eq!(host.screens(&[]), Screens::Captured(BTreeMap::new()));
    }

    #[test]
    fn screens_answer_in_order_and_repeat_the_last() {
        let host = ScriptedHost::new();
        host.script_screens([failed("first"), Screens::Captured(BTreeMap::new())]);
        assert_eq!(host.screens(&[handle(1)]), failed("first"));
        assert_eq!(
            host.screens(&[handle(1)]),
            Screens::Captured(BTreeMap::new())
        );
        assert_eq!(
            host.screens(&[handle(1)]),
            Screens::Captured(BTreeMap::new())
        );
        // An empty script leaves the previous one in place.
        host.script_screens([]);
        assert_eq!(
            host.screens(&[handle(1)]),
            Screens::Captured(BTreeMap::new())
        );
    }

    #[test]
    fn set_screen_replaces_the_entry_of_the_repeating_answer() {
        let host = ScriptedHost::new();
        host.set_screen(&handle(1), &["one"]);
        host.set_screen(&handle(2), &["two", "rows  "]);
        let answer = host.screens(&[handle(1), handle(2)]);
        assert_eq!(rows(&answer, 1), ["one"]);
        assert_eq!(rows(&answer, 2), ["two", "rows"]);

        host.set_screen(&handle(1), &["changed"]);
        let answer = host.screens(&[handle(1), handle(2)]);
        assert_eq!(rows(&answer, 1), ["changed"]);
        assert_eq!(rows(&answer, 2), ["two", "rows"]);
    }

    #[test]
    fn set_screen_after_a_failed_answer_starts_a_captured_one() {
        let host = ScriptedHost::new();
        host.script_screens([failed("boom")]);
        host.set_screen(&handle(3), &["x"]);
        assert_eq!(rows(&host.screens(&[handle(3)]), 3), ["x"]);
    }

    #[test]
    fn set_screen_changes_only_the_repeating_answer() {
        let host = ScriptedHost::new();
        host.script_screens([failed("once"), Screens::Captured(BTreeMap::new())]);
        host.set_screen(&handle(1), &["later"]);
        assert_eq!(host.screens(&[handle(1)]), failed("once"));
        assert_eq!(rows(&host.screens(&[handle(1)]), 1), ["later"]);
    }

    #[test]
    fn screens_calls_are_recorded_with_their_handles() {
        let host = ScriptedHost::new();
        host.liveness();
        host.screens(&[handle(1), handle(3)]);
        host.screens(&[]);
        assert_eq!(
            host.calls(),
            [
                HostCall::Liveness,
                HostCall::Screens(vec![handle(1), handle(3)]),
                HostCall::Screens(Vec::new()),
            ]
        );
    }

    #[test]
    fn a_named_listing_keeps_names_and_activity() {
        let liveness = listing_named(&[("scratch", 7, false, Some(99)), ("a\tb", 8, true, None)]);
        let Liveness::Listing(panes) = &liveness else {
            panic!("expected Listing, got {liveness:?}");
        };
        assert_eq!(panes["scratch"].activity, Some(99));
        assert_eq!(panes["a\tb"].activity, None);
        assert_eq!(
            liveness.state_of(&Handle::listed("scratch")),
            AgentState::Alive(7)
        );
        assert_eq!(
            liveness.state_of(&Handle::listed("a\tb")),
            AgentState::Ended
        );
        assert_eq!(
            listing(&[(1, 10, false)]),
            listing_named(&[("oxherd-1", 10, false, None)])
        );
    }

    #[test]
    fn a_dead_pane_in_a_listing_has_ended() {
        assert_eq!(
            listing(&[(1, 10, true)]).state_of(&handle(1)),
            AgentState::Ended
        );
        assert_eq!(unknown("x").state_of(&handle(1)), AgentState::Unknown);
    }

    #[test]
    fn the_detach_key_of_every_create_and_attach_is_recorded() {
        let host = ScriptedHost::new();
        let mut asked = request();
        asked.detach = key("Ctrl+\\");

        host.create(&asked).unwrap();
        host.attach(&handle(1), "h", key("F5"), Theme::Dark)
            .unwrap();
        host.attach(&handle(2), "h", key("Alt+d"), Theme::Dark)
            .unwrap();

        assert_eq!(host.create_requests()[0].detach, key("Ctrl+\\"));
        assert_eq!(host.attach_keys(), [key("F5"), key("Alt+d")]);
    }
}
