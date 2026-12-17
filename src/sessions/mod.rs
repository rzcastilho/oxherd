//! Sessions: ids, status, and the session list with its pure operations.

pub mod name;
pub mod prompt;
pub mod stop;
pub mod unassigned;

use crate::adapters::AgentTool;
use crate::adapters::antigravity::Antigravity;
use crate::adapters::claude_code::ClaudeCode;
use crate::projects::ProjectId;
use crate::session_counts::{SessionCounts, StatusCounts};
use crate::session_host::{AgentState, Handle, Liveness};
use crate::workspace::Workspace;

use self::prompt::PromptText;

/// Stable identifier of a session (data-model.md `Session.id`). Allocated from
/// [`SessionList::next_id`], never 0, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(pub u64);

/// The agent tool of a session (data-model.md `Session.tool`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolId {
    ClaudeCode,
    Antigravity,
}

impl ToolId {
    /// The stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Antigravity => "antigravity",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "claude" => Some(Self::ClaudeCode),
            "antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }

    /// The first saved-state format that can hold this tool (contracts/state-store.md §2).
    pub fn first_format_version(self) -> u32 {
        match self {
            Self::ClaudeCode => 1,
            Self::Antigravity => 8,
        }
    }

    /// The name shown to the user.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Antigravity => "Antigravity",
        }
    }

    /// The adapter of this tool: the only mapping from a session's tool to the code that reads its
    /// screen (contracts/tool-adapter.md).
    pub fn adapter(self) -> &'static dyn AgentTool {
        match self {
            Self::ClaudeCode => &ClaudeCode,
            Self::Antigravity => &Antigravity::SHIPPED,
        }
    }
}

/// Where a session is in its life (data-model.md "Session status"). An unknown status resolves to
/// Working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    Starting,
    Working,
    Waiting,
    Idle,
    Exited,
}

impl SessionStatus {
    /// The stored value (`data-model.md` `Session status.Stored value`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Idle => "idle",
            Self::Exited => "exited",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "starting" => Some(Self::Starting),
            "working" => Some(Self::Working),
            "waiting" => Some(Self::Waiting),
            "idle" => Some(Self::Idle),
            "exited" => Some(Self::Exited),
            _ => None,
        }
    }

    /// Every status but Exited: the session has an agent that may still run.
    pub fn is_live(self) -> bool {
        self != Self::Exited
    }
}

/// One agent session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// `Session.id`: at least 1, unique, never reused.
    pub id: SessionId,
    /// `Session.project`: a registered project.
    pub project: ProjectId,
    /// `Session.name`: validated by [`name::validate_session_name`]; the typed case is kept.
    pub name: String,
    /// `Session.tool`.
    pub tool: ToolId,
    /// `Session.isolated`: `true` iff `workspace` is set (data-model.md `Session.isolated`).
    pub isolated: bool,
    /// `Session.workspace`: the isolated copy of the project, when the session has one
    /// (data-model.md `Session.workspace`).
    pub workspace: Option<Workspace>,
    /// `Session.handle`: always `oxherd-<id>`.
    pub handle: Handle,
    /// `Session.status`.
    pub status: SessionStatus,
    /// `Session.status_since`: wall-clock seconds when the displayed status began; `None` when
    /// loaded from version 3 or 4 or never decided.
    pub status_since: Option<u64>,
    /// `Session.created_at`: seconds since the Unix epoch, from the injected clock.
    pub created_at: u64,
    /// `Session.pending_prompt`: a prompt held for delivery at the first Idle. `Some` only from a
    /// hold on a Starting session or a creation with an initial prompt; never on an Exited one.
    pub pending_prompt: Option<PromptText>,
}

/// Where a session runs, as its row shows it (data-model.md "Display location").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location<'a> {
    /// The project directory (no workspace).
    ProjectDir,
    /// The branch of a workspace that is still there.
    Branch(&'a str),
    /// A workspace that was removed automatically.
    Removed,
}

impl Session {
    pub fn location(&self) -> Location<'_> {
        match &self.workspace {
            None => Location::ProjectDir,
            Some(workspace) if workspace.removed => Location::Removed,
            Some(workspace) => Location::Branch(&workspace.branch),
        }
    }
}

/// The sessions in order of creation (all projects mixed). Every operation returns a new list;
/// none mutates, so the caller applies a result only after it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionList {
    pub sessions: Vec<Session>,
    /// The id the next session gets at least; greater than every id in `sessions`.
    pub next_id: u64,
}

impl Default for SessionList {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            next_id: 1,
        }
    }
}

impl SessionList {
    /// The list with `session` at the end and the counter moved past its id.
    pub fn with_added(&self, session: Session) -> Self {
        let mut next = self.clone();
        next.next_id = next.next_id.max(session.id.0.saturating_add(1));
        next.sessions.push(session);
        next
    }

    /// The list with every `(id, status, since)` change applied at once. A change that would
    /// leave Exited is ignored (FR-014); so is a change to an unknown id. A session that becomes
    /// Exited loses its pending prompt (FR-011). The order of the sessions never changes (FR-006).
    pub fn with_displayed(&self, changes: &[(SessionId, SessionStatus, u64)]) -> Self {
        let mut next = self.clone();
        for session in &mut next.sessions {
            if session.status == SessionStatus::Exited {
                continue;
            }
            if let Some((_, status, since)) = changes.iter().find(|(id, _, _)| *id == session.id) {
                session.status = *status;
                session.status_since = Some(*since);
                if *status == SessionStatus::Exited {
                    session.pending_prompt = None;
                }
            }
        }
        next
    }

    /// The list with the pending prompt of session `id` set to `prompt`; an unknown id leaves the
    /// list as it is.
    pub fn with_pending(&self, id: SessionId, prompt: Option<PromptText>) -> Self {
        let mut next = self.clone();
        if let Some(session) = next.sessions.iter_mut().find(|session| session.id == id) {
            session.pending_prompt = prompt;
        }
        next
    }

    /// The list with the workspace of session `id` marked removed (FR-012); any other id, and a
    /// session without a workspace, is left as it is.
    pub fn with_workspace_removed(&self, id: SessionId) -> Self {
        let mut next = self.clone();
        if let Some(workspace) = next
            .sessions
            .iter_mut()
            .filter(|session| session.id == id)
            .find_map(|session| session.workspace.as_mut())
        {
            workspace.removed = true;
        }
        next
    }

    /// The list without session `id`; the others keep their order and `next_id` stays.
    pub fn without(&self, id: SessionId) -> Self {
        let mut next = self.clone();
        next.sessions.retain(|session| session.id != id);
        next
    }

    pub fn get(&self, id: SessionId) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    /// The sessions of `project`, in creation order.
    pub fn in_project(&self, project: ProjectId) -> impl Iterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |session| session.project == project)
    }

    /// How many sessions, in all projects, are not Exited (the limit, FR-006).
    pub fn live_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|session| session.status != SessionStatus::Exited)
            .count()
    }

    /// Whether `project` has a session that is not Exited (the shared-files warning, FR-007).
    pub fn has_live_in(&self, project: ProjectId) -> bool {
        self.in_project(project)
            .any(|session| session.status != SessionStatus::Exited)
    }

    /// Whether `project` has a session that is not Exited and runs in the project directory (the
    /// shared-files warning, FR-004): isolated sessions do not share files with a new one.
    pub fn shares_project_dir(&self, project: ProjectId) -> bool {
        self.in_project(project)
            .any(|session| session.status != SessionStatus::Exited && session.workspace.is_none())
    }

    /// Every session of `project`, Exited included (the remove gate of 002).
    pub fn total_in(&self, project: ProjectId) -> usize {
        self.in_project(project).count()
    }

    /// The sessions that are not Exited and the host says have ended (research S-09, S-18):
    /// handle absent, pane dead, or no server. An `Unknown` answer ends none, and a handle of no
    /// record is never looked at (FR-029).
    pub fn ended_by(&self, liveness: &Liveness) -> Vec<SessionId> {
        self.sessions
            .iter()
            .filter(|session| session.status.is_live())
            .filter(|session| liveness.state_of(&session.handle) == AgentState::Ended)
            .map(|session| session.id)
            .collect()
    }

    /// The smallest id from `next_id` on for which `present` is false (research S-02): a handle
    /// that already exists in the host is never reused.
    pub fn first_free_id(&self, present: impl Fn(SessionId) -> bool) -> SessionId {
        let mut id = self.next_id.max(1);
        while present(SessionId(id)) {
            id += 1;
        }
        SessionId(id)
    }
}

impl SessionCounts for SessionList {
    fn counts(&self, project: ProjectId) -> StatusCounts {
        let mut counts = StatusCounts::default();
        for session in self.in_project(project) {
            match session.status {
                SessionStatus::Starting => counts.starting += 1,
                SessionStatus::Working => counts.working += 1,
                SessionStatus::Waiting => counts.waiting += 1,
                SessionStatus::Idle => counts.idle += 1,
                SessionStatus::Exited => counts.exited += 1,
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_host::{FailureCause, HostFailure, PaneInfo};
    use crate::workspace::ObjectId;
    use std::collections::BTreeMap;

    const API: ProjectId = ProjectId(1);
    const NOTES: ProjectId = ProjectId(2);

    fn session(id: u64, project: ProjectId, status: SessionStatus) -> Session {
        Session {
            id: SessionId(id),
            project,
            name: format!("s{id}"),
            tool: ToolId::ClaudeCode,
            isolated: false,
            workspace: None,
            handle: Handle::of(SessionId(id)),
            status,
            status_since: None,
            created_at: 1_797_239_287,
            pending_prompt: None,
        }
    }

    fn prompt(text: &str) -> PromptText {
        PromptText::parse(text).unwrap()
    }

    fn workspace(name: &str, removed: bool) -> Workspace {
        Workspace {
            path: format!("/w/api-oxherd/{name}").into(),
            branch: format!("oxherd/{name}"),
            base: ObjectId::parse(&"a".repeat(40)).unwrap(),
            removed,
        }
    }

    /// `session(..)` with a workspace named after it.
    fn isolated(id: u64, project: ProjectId, status: SessionStatus) -> Session {
        let mut session = session(id, project, status);
        session.isolated = true;
        session.workspace = Some(workspace(&session.name, false));
        session
    }

    fn list(sessions: &[(u64, ProjectId, SessionStatus)]) -> SessionList {
        sessions
            .iter()
            .fold(SessionList::default(), |list, (id, project, status)| {
                list.with_added(session(*id, *project, *status))
            })
    }

    #[test]
    fn stored_values() {
        assert_eq!(ToolId::ClaudeCode.as_str(), "claude");
        assert_eq!(ToolId::parse("claude"), Some(ToolId::ClaudeCode));
        assert_eq!(ToolId::Antigravity.as_str(), "antigravity");
        assert_eq!(ToolId::parse("antigravity"), Some(ToolId::Antigravity));
        assert_eq!(ToolId::parse("codex"), None);
        assert_eq!(ToolId::parse(""), None);
        assert_eq!(ToolId::ClaudeCode.display_name(), "Claude Code");
        assert_eq!(ToolId::Antigravity.display_name(), "Antigravity");
        for tool in [ToolId::ClaudeCode, ToolId::Antigravity] {
            assert_eq!(ToolId::parse(tool.as_str()), Some(tool));
            assert_eq!(tool.adapter().id(), tool.as_str());
            assert!(tool.first_format_version() <= crate::store::CURRENT_VERSION);
            assert_eq!(tool.adapter().display_name(), tool.display_name());
        }
        assert_eq!(SessionStatus::Working.as_str(), "working");
        assert_eq!(SessionStatus::Exited.as_str(), "exited");
        assert_eq!(
            SessionStatus::parse("working"),
            Some(SessionStatus::Working)
        );
        assert_eq!(SessionStatus::parse("exited"), Some(SessionStatus::Exited));
        assert_eq!(SessionStatus::parse("paused"), None);
    }

    #[test]
    fn the_five_statuses_round_trip_through_their_stored_values() {
        for (status, stored) in [
            (SessionStatus::Starting, "starting"),
            (SessionStatus::Working, "working"),
            (SessionStatus::Waiting, "waiting"),
            (SessionStatus::Idle, "idle"),
            (SessionStatus::Exited, "exited"),
        ] {
            assert_eq!(status.as_str(), stored);
            assert_eq!(SessionStatus::parse(stored), Some(status));
            assert_eq!(status.is_live(), status != SessionStatus::Exited);
        }
        assert_eq!(SessionStatus::parse("Idle"), None);
        assert_eq!(SessionStatus::parse(""), None);
    }

    #[test]
    fn a_new_list_is_empty_and_counts_from_one() {
        let list = SessionList::default();
        assert!(list.sessions.is_empty());
        assert_eq!(list.next_id, 1);
    }

    #[test]
    fn with_added_appends_and_moves_the_counter_past_the_id() {
        let list = list(&[(1, API, SessionStatus::Working)]);
        assert_eq!(list.next_id, 2);
        let list = list.with_added(session(5, NOTES, SessionStatus::Working));
        assert_eq!(list.next_id, 6);
        let ids: Vec<_> = list.sessions.iter().map(|s| s.id.0).collect();
        assert_eq!(ids, [1, 5]);
    }

    #[test]
    fn with_added_never_lowers_the_counter() {
        let list = SessionList {
            sessions: Vec::new(),
            next_id: 10,
        }
        .with_added(session(3, API, SessionStatus::Working));
        assert_eq!(list.next_id, 10);
    }

    #[test]
    fn operations_leave_the_original_untouched() {
        let before = list(&[(1, API, SessionStatus::Working)]);
        let copy = before.clone();
        let _ = before.with_added(session(2, API, SessionStatus::Working));
        let _ = before.with_displayed(&[(SessionId(1), SessionStatus::Exited, 9)]);
        let _ = before.without(SessionId(1));
        assert_eq!(before, copy);
    }

    #[test]
    fn with_displayed_applies_every_change_at_once() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Working),
            (3, NOTES, SessionStatus::Working),
        ]);
        let next = list.with_displayed(&[
            (SessionId(1), SessionStatus::Exited, 100),
            (SessionId(3), SessionStatus::Waiting, 120),
        ]);
        let shown: Vec<_> = next
            .sessions
            .iter()
            .map(|s| (s.status, s.status_since))
            .collect();
        assert_eq!(
            shown,
            [
                (SessionStatus::Exited, Some(100)),
                (SessionStatus::Working, None),
                (SessionStatus::Waiting, Some(120)),
            ]
        );
    }

    #[test]
    fn status_change_keeps_order() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, NOTES, SessionStatus::Starting),
            (3, API, SessionStatus::Idle),
        ]);
        let next = list.with_displayed(&[
            (SessionId(3), SessionStatus::Waiting, 5),
            (SessionId(1), SessionStatus::Idle, 6),
            (SessionId(2), SessionStatus::Working, 7),
        ]);
        let ids: Vec<_> = next.sessions.iter().map(|s| s.id.0).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(next.next_id, list.next_id);
    }

    #[test]
    fn exited_never_returns_to_a_live_status() {
        let list = list(&[(1, API, SessionStatus::Exited)]);
        for status in [
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ] {
            assert_eq!(list.with_displayed(&[(SessionId(1), status, 9)]), list);
        }
    }

    #[test]
    fn with_pending_sets_and_clears_only_that_session() {
        let list = SessionList::default()
            .with_added(session(1, API, SessionStatus::Starting))
            .with_added(session(2, API, SessionStatus::Starting));

        let held = list.with_pending(SessionId(2), Some(prompt("run the tests")));
        assert_eq!(held.get(SessionId(1)).unwrap().pending_prompt, None);
        assert_eq!(
            held.get(SessionId(2)).unwrap().pending_prompt,
            Some(prompt("run the tests"))
        );
        // The source list is unchanged.
        assert_eq!(list.get(SessionId(2)).unwrap().pending_prompt, None);

        // A second hold replaces the first: at most one prompt per session.
        let replaced = held.with_pending(SessionId(2), Some(prompt("other")));
        assert_eq!(
            replaced.get(SessionId(2)).unwrap().pending_prompt,
            Some(prompt("other"))
        );

        let cleared = held.with_pending(SessionId(2), None);
        assert_eq!(cleared, list);

        // An unknown id changes nothing.
        assert_eq!(held.with_pending(SessionId(9), None), held);
    }

    #[test]
    fn with_displayed_clears_the_pending_prompt_when_a_session_becomes_exited() {
        let list = SessionList::default()
            .with_added(session(1, API, SessionStatus::Starting))
            .with_added(session(2, API, SessionStatus::Starting))
            .with_pending(SessionId(1), Some(prompt("a")))
            .with_pending(SessionId(2), Some(prompt("b")));

        let next = list.with_displayed(&[
            (SessionId(1), SessionStatus::Exited, 50),
            (SessionId(2), SessionStatus::Waiting, 50),
        ]);

        assert_eq!(next.get(SessionId(1)).unwrap().pending_prompt, None);
        // Any other status keeps the prompt until it is delivered or discarded.
        assert_eq!(
            next.get(SessionId(2)).unwrap().pending_prompt,
            Some(prompt("b"))
        );
    }

    #[test]
    fn with_displayed_ignores_an_unknown_id() {
        let list = list(&[(1, API, SessionStatus::Working)]);
        assert_eq!(
            list.with_displayed(&[(SessionId(9), SessionStatus::Exited, 3)]),
            list
        );
    }

    fn pane(id: u64, dead: bool) -> (String, PaneInfo) {
        (
            Handle::of(SessionId(id)).as_str().to_string(),
            PaneInfo {
                pid: 7,
                dead,
                activity: None,
            },
        )
    }

    #[test]
    fn ended_by_names_live_sessions_whose_handle_is_absent_or_dead() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Working),
            (3, API, SessionStatus::Working),
            (4, API, SessionStatus::Exited),
        ]);
        let listing = Liveness::Listing(BTreeMap::from([pane(1, false), pane(3, true)]));
        assert_eq!(list.ended_by(&listing), [SessionId(2), SessionId(3)]);
    }

    #[test]
    fn ended_by_names_every_non_exited_status() {
        let list = list(&[
            (1, API, SessionStatus::Starting),
            (2, API, SessionStatus::Working),
            (3, API, SessionStatus::Waiting),
            (4, API, SessionStatus::Idle),
            (5, API, SessionStatus::Exited),
        ]);
        assert_eq!(
            list.ended_by(&Liveness::NoServer),
            [SessionId(1), SessionId(2), SessionId(3), SessionId(4)]
        );
    }

    #[test]
    fn ended_by_with_no_server_names_every_working_session() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Exited),
        ]);
        assert_eq!(list.ended_by(&Liveness::NoServer), [SessionId(1)]);
    }

    #[test]
    fn ended_by_an_unknown_answer_names_none() {
        let list = list(&[(1, API, SessionStatus::Working)]);
        let unknown = Liveness::Unknown(
            HostFailure {
                what: "list".to_string(),
                detail: "timed out after 2s".to_string(),
            },
            FailureCause::TimedOut,
        );
        assert!(list.ended_by(&unknown).is_empty());
    }

    #[test]
    fn ended_by_ignores_listed_handles_without_a_record() {
        let list = list(&[(1, API, SessionStatus::Working)]);
        let listing = Liveness::Listing(BTreeMap::from([pane(1, false), pane(9, true)]));
        assert!(list.ended_by(&listing).is_empty());
    }

    #[test]
    fn without_removes_one_record_and_keeps_the_counter() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Exited),
        ]);
        let next = list.without(SessionId(2));
        let ids: Vec<_> = next.sessions.iter().map(|s| s.id.0).collect();
        assert_eq!(ids, [1]);
        assert_eq!(next.next_id, 3);
        assert_eq!(list.without(SessionId(9)), list);
    }

    #[test]
    fn in_project_keeps_creation_order() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, NOTES, SessionStatus::Working),
            (3, API, SessionStatus::Exited),
        ]);
        let ids: Vec<_> = list.in_project(API).map(|s| s.id.0).collect();
        assert_eq!(ids, [1, 3]);
        assert_eq!(list.in_project(ProjectId(9)).count(), 0);
    }

    #[test]
    fn live_count_spans_projects_and_skips_exited() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, NOTES, SessionStatus::Working),
            (3, API, SessionStatus::Exited),
        ]);
        assert_eq!(list.live_count(), 2);
        assert_eq!(SessionList::default().live_count(), 0);
    }

    #[test]
    fn has_live_in_is_per_project() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, NOTES, SessionStatus::Exited),
        ]);
        assert!(list.has_live_in(API));
        assert!(!list.has_live_in(NOTES));
        assert!(!list.has_live_in(ProjectId(9)));
    }

    #[test]
    fn total_in_counts_exited_too() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Exited),
            (3, NOTES, SessionStatus::Exited),
        ]);
        assert_eq!(list.total_in(API), 2);
        assert_eq!(list.total_in(NOTES), 1);
        assert_eq!(list.total_in(ProjectId(9)), 0);
    }

    #[test]
    fn counts_fill_all_five_fields() {
        let list = list(&[
            (1, API, SessionStatus::Working),
            (2, API, SessionStatus::Working),
            (3, API, SessionStatus::Exited),
            (4, NOTES, SessionStatus::Working),
            (5, API, SessionStatus::Starting),
            (6, API, SessionStatus::Waiting),
            (7, API, SessionStatus::Waiting),
            (8, API, SessionStatus::Idle),
        ]);
        assert_eq!(
            list.counts(API),
            StatusCounts {
                starting: 1,
                working: 2,
                waiting: 2,
                idle: 1,
                exited: 1,
            }
        );
        assert_eq!(list.counts(NOTES).working, 1);
        assert_eq!(list.counts(ProjectId(9)), StatusCounts::default());
    }

    #[test]
    fn live_count_counts_every_non_exited_status() {
        let list = list(&[
            (1, API, SessionStatus::Starting),
            (2, API, SessionStatus::Waiting),
            (3, API, SessionStatus::Idle),
            (4, API, SessionStatus::Exited),
        ]);
        assert_eq!(list.live_count(), 3);
        assert!(list.has_live_in(API));
    }

    #[test]
    fn first_free_id_starts_at_the_counter_and_skips_present_handles() {
        let list = SessionList {
            sessions: Vec::new(),
            next_id: 3,
        };
        assert_eq!(list.first_free_id(|_| false), SessionId(3));
        assert_eq!(
            list.first_free_id(|id| matches!(id.0, 3 | 4 | 6)),
            SessionId(5)
        );
    }

    #[test]
    fn location_is_the_project_dir_a_branch_or_removed() {
        let plain = session(1, API, SessionStatus::Working);
        assert_eq!(plain.location(), Location::ProjectDir);
        let mut with = isolated(2, API, SessionStatus::Working);
        assert_eq!(with.location(), Location::Branch("oxherd/s2"));
        with.workspace = Some(workspace("s2", true));
        assert_eq!(with.location(), Location::Removed);
    }

    #[test]
    fn with_workspace_removed_touches_only_the_named_session_and_keeps_every_other_field() {
        let list = SessionList::default()
            .with_added(isolated(1, API, SessionStatus::Working))
            .with_added(isolated(2, API, SessionStatus::Exited))
            .with_added(session(3, API, SessionStatus::Working));
        let next = list.with_workspace_removed(SessionId(2));
        assert_eq!(next.sessions[0], list.sessions[0]);
        assert_eq!(next.sessions[2], list.sessions[2]);
        let mut expected = list.sessions[1].clone();
        if let Some(workspace) = expected.workspace.as_mut() {
            workspace.removed = true;
        }
        assert_eq!(next.sessions[1], expected);
        assert_eq!(next.next_id, list.next_id);
        assert_eq!(list.with_workspace_removed(SessionId(9)), list);
        // A session without a workspace has nothing to mark.
        assert_eq!(list.with_workspace_removed(SessionId(3)), list);
    }

    #[test]
    fn shares_project_dir_ignores_isolated_and_exited_sessions() {
        let list = SessionList::default()
            .with_added(isolated(1, API, SessionStatus::Working))
            .with_added(session(2, API, SessionStatus::Exited))
            .with_added(session(3, NOTES, SessionStatus::Working));
        assert!(!list.shares_project_dir(API));
        assert!(list.shares_project_dir(NOTES));
        assert!(!list.shares_project_dir(ProjectId(9)));
        assert!(
            list.with_added(session(4, API, SessionStatus::Working))
                .shares_project_dir(API)
        );
    }

    #[test]
    fn live_count_counts_isolated_sessions() {
        let list = SessionList::default()
            .with_added(isolated(1, API, SessionStatus::Working))
            .with_added(session(2, API, SessionStatus::Working))
            .with_added(isolated(3, API, SessionStatus::Exited));
        assert_eq!(list.live_count(), 2);
    }
}
