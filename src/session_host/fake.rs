//! A scripted session host for unit tests of its callers.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use super::{CreateRequest, Created, Handle, HostFailure, Liveness, PaneInfo, SessionGateway};
use crate::sessions::SessionId;

/// One call the code under test made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCall {
    Liveness,
    Create(CreateRequest),
    Remove(Handle),
    Attach { handle: Handle, hint: String },
}

/// The pid an unscripted `create` answers with.
pub const DEFAULT_PID: u32 = 4242;

#[derive(Debug)]
struct Script {
    /// Answers of `liveness`, in order; the last one repeats.
    liveness: VecDeque<Liveness>,
    create: VecDeque<Result<Created, HostFailure>>,
    remove: VecDeque<Result<(), HostFailure>>,
    attach: VecDeque<Result<(), HostFailure>>,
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
                    PaneInfo { pid, dead },
                )
            })
            .collect::<BTreeMap<_, _>>(),
    )
}

/// An `Unknown` answer.
pub fn unknown(detail: &str) -> Liveness {
    Liveness::Unknown(HostFailure {
        what: "list the running agents".to_string(),
        detail: detail.to_string(),
    })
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

    /// Queues the answer of the next unanswered `create`.
    pub fn push_create(&self, answer: Result<Created, HostFailure>) {
        self.script.borrow_mut().create.push_back(answer);
    }

    /// Queues the answer of the next unanswered `remove`.
    pub fn push_remove(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().remove.push_back(answer);
    }

    /// Queues the answer of the next unanswered `attach`.
    pub fn push_attach(&self, answer: Result<(), HostFailure>) {
        self.script.borrow_mut().attach.push_back(answer);
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<HostCall> {
        self.script.borrow().calls.clone()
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

    fn attach(&self, handle: &Handle, hint: &str) -> Result<(), HostFailure> {
        let mut script = self.script.borrow_mut();
        script.calls.push(HostCall::Attach {
            handle: handle.clone(),
            hint: hint.to_string(),
        });
        script.attach.pop_front().unwrap_or(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_host::AgentState;
    use std::path::PathBuf;

    fn request() -> CreateRequest {
        CreateRequest {
            handle: Handle::of(SessionId(1)),
            program: PathBuf::from("/bin/claude"),
            dir: PathBuf::from("/tmp"),
            size: (80, 24),
            hint: "h".to_string(),
            env_names: Vec::new(),
        }
    }

    fn handle(id: u64) -> Handle {
        Handle::of(SessionId(id))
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
        assert_eq!(host.attach(&handle(1), "h"), Err(failure));
        assert_eq!(host.attach(&handle(1), "h"), Ok(()));
    }

    #[test]
    fn every_call_is_recorded_in_order_with_the_full_request() {
        let host = ScriptedHost::new();
        let shared = host.clone();

        host.liveness();
        host.create(&request()).unwrap();
        host.remove(&handle(2)).unwrap();
        host.attach(&handle(3), "hint").unwrap();

        assert_eq!(
            shared.calls(),
            [
                HostCall::Liveness,
                HostCall::Create(request()),
                HostCall::Remove(handle(2)),
                HostCall::Attach {
                    handle: handle(3),
                    hint: "hint".to_string()
                },
            ]
        );
        assert_eq!(shared.create_requests(), [request()]);
    }

    #[test]
    fn a_dead_pane_in_a_listing_has_ended() {
        assert_eq!(
            listing(&[(1, 10, true)]).state_of(&handle(1)),
            AgentState::Ended
        );
        assert_eq!(unknown("x").state_of(&handle(1)), AgentState::Unknown);
    }
}
