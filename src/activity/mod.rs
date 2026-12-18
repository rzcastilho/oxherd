//! The local activity log: what the manager did, one line per action (spec 014).
//!
//! [`Entry`] is a closed type with no field that can hold prompt text, a screen, a preview, or a
//! host failure message, so privacy holds by construction (research R-03). Only `src/ui/mod.rs`
//! records entries, and recording never fails (R-02).

pub mod encode;
pub mod file;

use std::cell::RefCell;
use std::fmt::Debug;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use crate::sessions::{SessionStatus, ToolId};

pub use file::{FileLog, LogLimit};

/// One logged action (data-model.md `Entry`). Optional fields are left out of the line when `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    SessionCreated {
        session: String,
        project: String,
        tool: ToolId,
    },
    SessionStopped {
        session: String,
        project: Option<String>,
    },
    SessionDeleted {
        session: String,
        project: Option<String>,
        workspace: Option<DeletedWorkspace>,
    },
    WorkspaceCreated {
        session: String,
        project: String,
        branch: String,
        path: PathBuf,
    },
    WorkspaceRemoved {
        session: String,
        project: String,
        branch: String,
        path: PathBuf,
    },
    PromptSent {
        session: String,
        project: String,
    },
    StatusChanged {
        session: String,
        project: String,
        from: SessionStatus,
        to: SessionStatus,
    },
    /// A failed action, with the text shown to the user (`message`).
    Failed {
        action: ErrorAction,
        subject: Subject,
        message: String,
    },
    /// A failed prompt delivery. It has a fixed reason and no message (FR-008).
    PromptFailed {
        session: String,
        project: String,
        reason: PromptFailure,
    },
    /// One answered control request (feature 021). It has no field for screen text, output, or the
    /// request body (FR-020).
    ControlRequest {
        verb: ControlVerb,
        /// The session argument as the request gave it; `None` for `list`, a malformed request,
        /// and a bad file name.
        session: Option<String>,
        outcome: ControlOutcome,
    },
}

/// The verb of a control entry. `Unknown` covers a malformed request, an unknown verb, and a bad
/// file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlVerb {
    List,
    Output,
    Send,
    Spawn,
    Stop,
    Unknown,
}

impl ControlVerb {
    /// The written value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Output => "output",
            Self::Send => "send",
            Self::Spawn => "spawn",
            Self::Stop => "stop",
            Self::Unknown => "unknown",
        }
    }
}

/// How a control request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlOutcome {
    Ok,
    Failed(ControlFailure),
}

impl ControlOutcome {
    /// The written value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed(_) => "failed",
        }
    }
}

/// Why a control request failed. Each reason is fixed text, so no entry carries free text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlFailure {
    UnknownSession,
    AmbiguousSession,
    ScreenUnreadable,
    OutputGone,
    MalformedRequest,
    UnknownVerb,
    BadName,
    AnswerNotWritten,
    SessionEnded,
    SessionStopping,
    PromptAlreadyHeld,
    UnassignedSession,
    BadPrompt,
    UnknownProject,
    AmbiguousProject,
    ProjectMissing,
    ToolUnavailable,
    SessionLimit,
    /// A session name that breaks a name rule; `BadName` is a request file name (feature 022,
    /// research CA-16).
    InvalidName,
    WorkspaceFailed,
    HostFailed,
    SignalFailed,
    NotSaved,
    /// `send` or `stop` named the main session, which the control interface never serves
    /// (feature 023, research MS-14).
    MainSession,
}

impl ControlFailure {
    /// The written value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownSession => "unknown_session",
            Self::AmbiguousSession => "ambiguous_session",
            Self::ScreenUnreadable => "screen_unreadable",
            Self::OutputGone => "output_gone",
            Self::MalformedRequest => "malformed_request",
            Self::UnknownVerb => "unknown_verb",
            Self::BadName => "bad_name",
            Self::AnswerNotWritten => "answer_not_written",
            Self::SessionEnded => "session_ended",
            Self::SessionStopping => "session_stopping",
            Self::PromptAlreadyHeld => "prompt_already_held",
            Self::UnassignedSession => "unassigned_session",
            Self::BadPrompt => "bad_prompt",
            Self::UnknownProject => "unknown_project",
            Self::AmbiguousProject => "ambiguous_project",
            Self::ProjectMissing => "project_missing",
            Self::ToolUnavailable => "tool_unavailable",
            Self::SessionLimit => "session_limit",
            Self::InvalidName => "invalid_name",
            Self::WorkspaceFailed => "workspace_failed",
            Self::HostFailed => "host_failed",
            Self::SignalFailed => "signal_failed",
            Self::NotSaved => "not_saved",
            Self::MainSession => "main_session",
        }
    }
}

/// The workspace of a deleted session that was not removed already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedWorkspace {
    pub outcome: WorkspaceOutcome,
    pub branch: String,
    pub path: PathBuf,
}

/// What became of the workspace when its session was deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceOutcome {
    /// The removal ran and nothing remains.
    Removed,
    /// The removal ran and something remains.
    PartlyRemoved,
    /// The choice kept the workspace.
    Kept,
}

impl WorkspaceOutcome {
    /// The written value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::PartlyRemoved => "partly_removed",
            Self::Kept => "kept",
        }
    }
}

/// What an error entry is about. Each field is left out of the line when `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subject {
    pub session: Option<String>,
    pub project: Option<String>,
    pub branch: Option<String>,
    pub path: Option<PathBuf>,
}

/// The action of an `error` entry. `send_prompt` is not here: only [`Entry::PromptFailed`]
/// writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    CreateSession,
    CreateWorkspace,
    RollbackWorkspace,
    StopSession,
    DeleteSession,
    RemoveWorkspace,
}

impl ErrorAction {
    /// The written value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreateSession => "create_session",
            Self::CreateWorkspace => "create_workspace",
            Self::RollbackWorkspace => "rollback_workspace",
            Self::StopSession => "stop_session",
            Self::DeleteSession => "delete_session",
            Self::RemoveWorkspace => "remove_workspace",
        }
    }
}

/// Why a prompt could not be delivered (research R-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptFailure {
    HostRefused,
    SessionGone,
    HostUnreachable,
    Stopping,
    AlreadyHeld,
    NotSaved,
}

impl PromptFailure {
    /// The fixed text of the reason. It never holds the underlying message.
    pub fn reason(self) -> &'static str {
        match self {
            Self::HostRefused => "the session host refused the input",
            Self::SessionGone => "the session no longer exists",
            Self::HostUnreachable => "the session host could not be asked whether the session runs",
            Self::Stopping => "the session is being stopped",
            Self::AlreadyHeld => "a prompt is already held for the session",
            Self::NotSaved => "the prompt could not be saved",
        }
    }
}

/// Where entries go. `record` never fails and never panics: a failure is handled inside the
/// implementation and never reaches the caller (FR-018).
pub trait ActivityLog: Debug {
    fn record(&mut self, at: SystemTime, entry: &Entry);
}

/// A log that keeps its entries in memory. Clones share the entries, so a test keeps a clone to
/// read what the app recorded. Public rather than `#[cfg(test)]`, like `FixedClock`.
#[derive(Debug, Clone, Default)]
pub struct MemoryLog {
    entries: Rc<RefCell<Vec<(SystemTime, Entry)>>>,
}

impl MemoryLog {
    /// A copy of the entries recorded so far, in order.
    pub fn entries(&self) -> Vec<(SystemTime, Entry)> {
        self.entries.borrow().clone()
    }
}

impl ActivityLog for MemoryLog {
    fn record(&mut self, at: SystemTime, entry: &Entry) {
        self.entries.borrow_mut().push((at, entry.clone()));
    }
}

/// A log that records nothing, for services whose test does not look at the log.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoActivityLog;

impl ActivityLog for NoActivityLog {
    fn record(&mut self, _at: SystemTime, _entry: &Entry) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn stopped(session: &str) -> Entry {
        Entry::SessionStopped {
            session: session.to_string(),
            project: None,
        }
    }

    #[test]
    fn memory_log_keeps_order() {
        let mut log = MemoryLog::default();
        let (first, second) = (UNIX_EPOCH, UNIX_EPOCH + Duration::from_secs(1));
        log.record(first, &stopped("a"));
        log.record(second, &stopped("b"));
        assert_eq!(
            log.entries(),
            vec![(first, stopped("a")), (second, stopped("b"))]
        );
    }

    #[test]
    fn memory_log_clones_share_storage() {
        let mut log = MemoryLog::default();
        let reader = log.clone();
        log.record(UNIX_EPOCH, &stopped("a"));
        assert_eq!(reader.entries(), vec![(UNIX_EPOCH, stopped("a"))]);
    }

    #[test]
    fn memory_log_entries_are_a_copy() {
        let mut log = MemoryLog::default();
        let before = log.entries();
        log.record(UNIX_EPOCH, &stopped("a"));
        assert!(before.is_empty());
        assert_eq!(log.entries().len(), 1);
    }

    #[test]
    fn no_activity_log_records_nothing() {
        let mut log = NoActivityLog;
        log.record(UNIX_EPOCH, &stopped("a"));
        assert_eq!(format!("{log:?}"), "NoActivityLog");
    }

    #[test]
    fn prompt_failure_reason_texts() {
        let table = [
            (
                PromptFailure::HostRefused,
                "the session host refused the input",
            ),
            (PromptFailure::SessionGone, "the session no longer exists"),
            (
                PromptFailure::HostUnreachable,
                "the session host could not be asked whether the session runs",
            ),
            (PromptFailure::Stopping, "the session is being stopped"),
            (
                PromptFailure::AlreadyHeld,
                "a prompt is already held for the session",
            ),
            (PromptFailure::NotSaved, "the prompt could not be saved"),
        ];
        for (failure, text) in table {
            assert_eq!(failure.reason(), text);
        }
    }

    #[test]
    fn written_names_of_actions_and_outcomes() {
        let actions = [
            (ErrorAction::CreateSession, "create_session"),
            (ErrorAction::CreateWorkspace, "create_workspace"),
            (ErrorAction::RollbackWorkspace, "rollback_workspace"),
            (ErrorAction::StopSession, "stop_session"),
            (ErrorAction::DeleteSession, "delete_session"),
            (ErrorAction::RemoveWorkspace, "remove_workspace"),
        ];
        for (action, name) in actions {
            assert_eq!(action.as_str(), name);
        }
        let outcomes = [
            (WorkspaceOutcome::Removed, "removed"),
            (WorkspaceOutcome::PartlyRemoved, "partly_removed"),
            (WorkspaceOutcome::Kept, "kept"),
        ];
        for (outcome, name) in outcomes {
            assert_eq!(outcome.as_str(), name);
        }
    }

    #[test]
    fn written_names_of_control_verbs_and_outcomes() {
        let verbs = [
            (ControlVerb::List, "list"),
            (ControlVerb::Output, "output"),
            (ControlVerb::Unknown, "unknown"),
        ];
        for (verb, name) in verbs {
            assert_eq!(verb.as_str(), name);
        }
        assert_eq!(ControlOutcome::Ok.as_str(), "ok");
        assert_eq!(
            ControlOutcome::Failed(ControlFailure::BadName).as_str(),
            "failed"
        );
        assert_eq!(ControlFailure::BadName.as_str(), "bad_name");
    }
}
