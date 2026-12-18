//! The JSON documents the manager answers with: the session list and the session output.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::projects::{Project, ProjectId, ProjectList};
use crate::sessions::unassigned::{UnassignedList, UnassignedSession};
use crate::sessions::{Location as Shown, Session, SessionId, SessionList, SessionStatus};
use crate::status::{Observation, status_start};

/// The `version` of every document (contracts/documents.md).
const VERSION: u64 = 1;

/// What the list document is built from: the in-memory state the main screen draws, so the two
/// cannot differ (research CR-12). Nothing here is read from disk or from the host.
#[derive(Debug, Clone, Copy)]
pub struct ListSource<'a> {
    pub projects: &'a ProjectList,
    pub sessions: &'a SessionList,
    pub unassigned: &'a UnassignedList,
    /// `App.missing`: the projects whose directory the latest check did not find.
    pub missing: &'a BTreeSet<ProjectId>,
    /// `App.observations`: where a session without a saved start counts its time from.
    pub observations: &'a BTreeMap<SessionId, Observation>,
    /// The injected wall clock, in seconds.
    pub now: u64,
}

/// `ListDocument`: every project and session, and the Unassigned sessions (data-model.md §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListDocument {
    pub version: u64,
    pub projects: Vec<ProjectEntry>,
    pub unassigned: Vec<UnassignedEntry>,
}

/// `ProjectEntry`: a project with its sessions; `sessions` is empty for a project without any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectEntry {
    pub name: String,
    pub path: String,
    pub missing: bool,
    pub sessions: Vec<SessionEntry>,
}

/// `SessionEntry`: one session as its main-screen row shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionEntry {
    pub name: String,
    /// The display name of the project.
    pub project: String,
    pub tool: String,
    pub status: String,
    /// Whole seconds in the status; `null` only when its start has no source (P-A2).
    pub status_seconds: Option<u64>,
    pub location: Location,
}

/// `Location`: where a session runs. A workspace removed automatically is still a workspace, with
/// `removed` true (P-A1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Location {
    Directory {
        path: String,
    },
    Workspace {
        branch: String,
        path: String,
        removed: bool,
    },
}

/// `UnassignedEntry`: a host session no record claims. Only the name, the status and the time are
/// known; the other fields are always `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnassignedEntry {
    /// The exact host handle.
    pub name: String,
    pub project: Option<String>,
    pub tool: Option<String>,
    pub status: String,
    pub status_seconds: Option<u64>,
    pub location: Option<Location>,
}

impl ListDocument {
    /// The projects in their main-screen order, each with its sessions in creation order (the
    /// order of `App::list_order`, whatever the folding), then the Unassigned rows.
    pub fn build(source: &ListSource<'_>) -> Self {
        Self {
            version: VERSION,
            projects: source
                .projects
                .projects
                .iter()
                .map(|project| ProjectEntry::of(project, source))
                .collect(),
            unassigned: source
                .unassigned
                .rows()
                .iter()
                .map(|row| UnassignedEntry::of(row, source.now))
                .collect(),
        }
    }
}

impl ProjectEntry {
    fn of(project: &Project, source: &ListSource<'_>) -> Self {
        Self {
            name: project.name.clone(),
            path: project.path.clone(),
            missing: source.missing.contains(&project.id),
            sessions: source
                .sessions
                .in_project(project.id)
                .map(|session| SessionEntry::of(session, project, source))
                .collect(),
        }
    }
}

impl SessionEntry {
    fn of(session: &Session, project: &Project, source: &ListSource<'_>) -> Self {
        let first_observed = source
            .observations
            .get(&session.id)
            .and_then(|observation| observation.first_observed);
        // `status_start` falls back to now when nothing gives the start; that is "unknown" here,
        // while the main screen shows it as 0s (P-A2).
        let known = session.status_since.is_some()
            || session.status == SessionStatus::Starting
            || first_observed.is_some();
        let start = status_start(
            session.status,
            session.status_since,
            session.created_at,
            first_observed,
            source.now,
        );
        Self {
            name: session.name.clone(),
            project: project.name.clone(),
            tool: session.tool.as_str().to_string(),
            status: session.status.as_str().to_string(),
            status_seconds: known.then(|| source.now.saturating_sub(start)),
            location: Location::of(session, project),
        }
    }
}

impl Location {
    fn of(session: &Session, project: &Project) -> Self {
        match (session.location(), &session.workspace) {
            (Shown::ProjectDir, _) | (_, None) => Self::Directory {
                path: project.path.clone(),
            },
            (shown, Some(workspace)) => Self::Workspace {
                branch: workspace.branch.clone(),
                path: workspace.path.to_string_lossy().into_owned(),
                removed: shown == Shown::Removed,
            },
        }
    }
}

impl UnassignedEntry {
    fn of(row: &UnassignedSession, now: u64) -> Self {
        Self {
            name: row.handle.as_str().to_string(),
            project: None,
            tool: None,
            status: row.status.as_str().to_string(),
            status_seconds: Some(now.saturating_sub(row.since)),
            location: None,
        }
    }
}

/// Where the lines of an output document come from (data-model.md §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputSource {
    /// The visible screen of a session that is not Exited.
    Screen,
    /// The final output the host holds for an Exited session.
    Final,
}

/// `OutputDocument`: the screen or final output of one session (data-model.md §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputDocument {
    pub version: u64,
    /// `<project>/<session>` for a record, the raw handle for an Unassigned session.
    pub session: String,
    pub status: String,
    pub source: OutputSource,
    /// Rows top first, as the host returned them: no escape sequences, no further cut (C-9).
    pub lines: Vec<String>,
}

impl OutputDocument {
    pub fn of_record(
        project: &Project,
        session: &Session,
        source: OutputSource,
        lines: Vec<String>,
    ) -> Self {
        Self {
            version: VERSION,
            session: format!("{}/{}", project.name, session.name),
            status: session.status.as_str().to_string(),
            source,
            lines,
        }
    }

    pub fn of_unassigned(
        row: &UnassignedSession,
        source: OutputSource,
        lines: Vec<String>,
    ) -> Self {
        Self {
            version: VERSION,
            session: row.handle.as_str().to_string(),
            status: row.status.as_str().to_string(),
            source,
            lines,
        }
    }
}

/// How a `send` prompt was taken (data-model.md §7). Neither value says the agent read it (C-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// The session host accepted the input now.
    Sent,
    /// Kept as the pending prompt of a Starting session, delivered at its first Idle.
    Held,
}

/// `SendDocument`: the answer to a `send` request (data-model.md §7). It holds no prompt text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SendDocument {
    pub version: u64,
    /// `<project>/<session>`.
    pub session: String,
    pub delivery: Delivery,
}

impl SendDocument {
    pub fn of_record(project: &Project, session: &Session, delivery: Delivery) -> Self {
        Self::named(format!("{}/{}", project.name, session.name), delivery)
    }

    /// The document of the session called `session` (`<project>/<session>`).
    pub fn named(session: String, delivery: Delivery) -> Self {
        Self {
            version: VERSION,
            session,
            delivery,
        }
    }
}

/// What a `stop` request did (data-model.md §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopOutcome {
    /// The stop sequence started now.
    Stopping,
    /// A stop sequence was already running; no second signal was sent.
    AlreadyStopping,
    /// The agent had already ended; the session is now Exited (C-13).
    Exited,
}

/// `StopDocument`: the answer to a `stop` request (data-model.md §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StopDocument {
    pub version: u64,
    /// `<project>/<session>`, or the handle of an Unassigned session.
    pub session: String,
    pub outcome: StopOutcome,
}

impl StopDocument {
    pub fn of_record(project: &Project, session: &Session, outcome: StopOutcome) -> Self {
        Self::named(format!("{}/{}", project.name, session.name), outcome)
    }

    /// The document of the session called `session`.
    pub fn named(session: String, outcome: StopOutcome) -> Self {
        Self {
            version: VERSION,
            session,
            outcome,
        }
    }
}

/// `SpawnDocument`: the answer to a `spawn` request (data-model.md §7). It holds no prompt text,
/// only whether one is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpawnDocument {
    pub version: u64,
    /// `<project display name>/<name>`; `<name>` is the trimmed name as saved.
    pub session: String,
    /// The display name of the project.
    pub project: String,
    pub project_path: String,
    /// The stored value of the tool that was started.
    pub tool: String,
    pub location: Location,
    /// An initial prompt is held for the first Idle.
    pub prompt_pending: bool,
}

impl SpawnDocument {
    /// The document of the Starting `session` that was just saved in `project`.
    pub fn of_record(project: &Project, session: &Session) -> Self {
        Self {
            version: VERSION,
            session: format!("{}/{}", project.name, session.name),
            project: project.name.clone(),
            project_path: project.path.clone(),
            tool: session.tool.as_str().to_string(),
            location: Location::of(session, project),
            prompt_pending: session.pending_prompt.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{Value, json};

    use super::*;
    use crate::projects::{Project, ProjectId, ProjectList};
    use crate::session_host::{Handle, Liveness, PaneInfo};
    use crate::sessions::unassigned::UnassignedList;
    use crate::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
    use crate::status::Observation;
    use crate::workspace::{ObjectId, Workspace};

    const NOW: u64 = 1_797_239_387;

    fn project(id: u64, name: &str, path: &str) -> Project {
        Project {
            id: ProjectId(id),
            name: name.to_string(),
            path: path.to_string(),
            repository: true,
            folded: false,
        }
    }

    fn session(id: u64, project: u64, name: &str, status: SessionStatus) -> Session {
        Session {
            id: SessionId(id),
            project: ProjectId(project),
            name: name.to_string(),
            tool: ToolId::ClaudeCode,
            isolated: false,
            workspace: None,
            handle: Handle::of(SessionId(id)),
            status,
            status_since: Some(NOW - 90),
            created_at: NOW - 1_000,
            pending_prompt: None,
        }
    }

    fn workspace(removed: bool) -> Workspace {
        Workspace {
            path: "/home/u/.oxherd/worktrees/web-1a2b/fix-login".into(),
            branch: "oxherd/fix-login".to_string(),
            base: ObjectId::parse(&"a".repeat(40)).unwrap(),
            removed,
        }
    }

    fn isolated(id: u64, project: u64, name: &str, removed: bool) -> Session {
        let mut session = session(id, project, name, SessionStatus::Waiting);
        session.isolated = true;
        session.workspace = Some(workspace(removed));
        session
    }

    fn projects(list: &[Project]) -> ProjectList {
        ProjectList {
            projects: list.to_vec(),
            next_id: list.len() as u64 + 1,
        }
    }

    fn sessions(list: Vec<Session>) -> SessionList {
        list.into_iter()
            .fold(SessionList::default(), |all, one| all.with_added(one))
    }

    /// The document for a state without observations or Unassigned rows.
    fn document(projects: &ProjectList, sessions: &SessionList) -> Value {
        build(projects, sessions, &BTreeSet::new(), &BTreeMap::new())
    }

    fn build(
        projects: &ProjectList,
        sessions: &SessionList,
        missing: &BTreeSet<ProjectId>,
        observations: &BTreeMap<SessionId, Observation>,
    ) -> Value {
        let unassigned = UnassignedList::default();
        let source = ListSource {
            projects,
            sessions,
            unassigned: &unassigned,
            missing,
            observations,
            now: NOW,
        };
        serde_json::to_value(ListDocument::build(&source)).unwrap()
    }

    #[test]
    fn the_document_has_the_shape_of_the_contract() {
        let web = project(1, "web", "/home/u/src/web");
        let api = project(2, "api", "/home/u/src/api");
        let mut fix = isolated(1, 1, "fix-login", false);
        fix.status_since = Some(NOW - 90);
        let mut docs = session(2, 1, "docs", SessionStatus::Working);
        docs.tool = ToolId::Antigravity;
        docs.status_since = Some(NOW - 12);
        let value = document(&projects(&[web, api]), &sessions(vec![fix, docs]));
        assert_eq!(
            value,
            json!({
                "version": 1,
                "projects": [
                    {
                        "name": "web",
                        "path": "/home/u/src/web",
                        "missing": false,
                        "sessions": [
                            {"name": "fix-login", "project": "web", "tool": "claude",
                             "status": "waiting", "status_seconds": 90,
                             "location": {"kind": "workspace", "branch": "oxherd/fix-login",
                                          "path": "/home/u/.oxherd/worktrees/web-1a2b/fix-login",
                                          "removed": false}},
                            {"name": "docs", "project": "web", "tool": "antigravity",
                             "status": "working", "status_seconds": 12,
                             "location": {"kind": "directory", "path": "/home/u/src/web"}},
                        ]
                    },
                    {"name": "api", "path": "/home/u/src/api", "missing": false, "sessions": []},
                ],
                "unassigned": [],
            })
        );
    }

    #[test]
    fn every_status_has_its_stored_name() {
        let list = [
            (SessionStatus::Starting, "starting"),
            (SessionStatus::Working, "working"),
            (SessionStatus::Waiting, "waiting"),
            (SessionStatus::Idle, "idle"),
            (SessionStatus::Exited, "exited"),
        ];
        let all = sessions(
            list.iter()
                .enumerate()
                .map(|(index, (status, _))| session(index as u64 + 1, 1, "s", *status))
                .collect(),
        );
        let value = document(&projects(&[project(1, "web", "/w")]), &all);
        let shown: Vec<&str> = value["projects"][0]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["status"].as_str().unwrap())
            .collect();
        assert_eq!(shown, list.map(|(_, name)| name));
    }

    #[test]
    fn a_project_with_no_sessions_lists_an_empty_array() {
        let value = document(
            &projects(&[project(1, "web", "/w")]),
            &SessionList::default(),
        );
        assert_eq!(value["projects"][0]["sessions"], json!([]));
    }

    #[test]
    fn sessions_follow_the_project_order_then_creation_order() {
        let list = sessions(vec![
            session(1, 2, "b1", SessionStatus::Idle),
            session(2, 1, "a1", SessionStatus::Idle),
            session(3, 2, "b2", SessionStatus::Idle),
        ]);
        let value = document(
            &projects(&[project(1, "a", "/a"), project(2, "b", "/b")]),
            &list,
        );
        let names = |index: usize| -> Vec<String> {
            value["projects"][index]["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry["name"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(names(0), ["a1"]);
        assert_eq!(names(1), ["b1", "b2"]);
    }

    #[test]
    fn a_missing_project_is_marked() {
        let missing = BTreeSet::from([ProjectId(2)]);
        let value = build(
            &projects(&[project(1, "a", "/a"), project(2, "b", "/b")]),
            &SessionList::default(),
            &missing,
            &BTreeMap::new(),
        );
        assert_eq!(value["projects"][0]["missing"], false);
        assert_eq!(value["projects"][1]["missing"], true);
    }

    #[test]
    fn a_removed_workspace_is_a_workspace_with_removed_true() {
        let value = document(
            &projects(&[project(1, "web", "/w")]),
            &sessions(vec![isolated(1, 1, "fix-login", true)]),
        );
        assert_eq!(
            value["projects"][0]["sessions"][0]["location"],
            json!({"kind": "workspace", "branch": "oxherd/fix-login",
                   "path": "/home/u/.oxherd/worktrees/web-1a2b/fix-login", "removed": true})
        );
    }

    #[test]
    fn the_saved_start_counts_the_seconds_in_the_status() {
        let mut one = session(1, 1, "a", SessionStatus::Waiting);
        one.status_since = Some(NOW - 90);
        let value = document(&projects(&[project(1, "w", "/w")]), &sessions(vec![one]));
        assert_eq!(value["projects"][0]["sessions"][0]["status_seconds"], 90);
    }

    #[test]
    fn a_session_without_a_saved_start_counts_from_the_first_observation() {
        let mut one = session(1, 1, "a", SessionStatus::Working);
        one.status_since = None;
        let observations = BTreeMap::from([(
            SessionId(1),
            Observation {
                first_observed: Some(NOW - 30),
                ..Observation::default()
            },
        )]);
        let value = build(
            &projects(&[project(1, "w", "/w")]),
            &sessions(vec![one]),
            &BTreeSet::new(),
            &observations,
        );
        assert_eq!(value["projects"][0]["sessions"][0]["status_seconds"], 30);
    }

    #[test]
    fn a_starting_session_without_a_saved_start_counts_from_its_creation() {
        let mut one = session(1, 1, "a", SessionStatus::Starting);
        one.status_since = None;
        one.created_at = NOW - 45;
        let value = document(&projects(&[project(1, "w", "/w")]), &sessions(vec![one]));
        assert_eq!(value["projects"][0]["sessions"][0]["status_seconds"], 45);
    }

    #[test]
    fn the_seconds_are_null_only_when_the_start_has_no_source() {
        let mut one = session(1, 1, "a", SessionStatus::Working);
        one.status_since = None;
        let value = document(&projects(&[project(1, "w", "/w")]), &sessions(vec![one]));
        assert_eq!(
            value["projects"][0]["sessions"][0]["status_seconds"],
            Value::Null
        );
    }

    #[test]
    fn a_start_in_the_future_counts_zero_seconds() {
        let mut one = session(1, 1, "a", SessionStatus::Working);
        one.status_since = Some(NOW + 5);
        let value = document(&projects(&[project(1, "w", "/w")]), &sessions(vec![one]));
        assert_eq!(value["projects"][0]["sessions"][0]["status_seconds"], 0);
    }

    #[test]
    fn unassigned_rows_have_a_handle_a_status_and_nulls() {
        let records = SessionList::default();
        let listing = Liveness::Listing(BTreeMap::from([
            (
                "oxherd-17".to_string(),
                PaneInfo {
                    pid: 7,
                    dead: false,
                    activity: None,
                },
            ),
            (
                "oxherd-9".to_string(),
                PaneInfo {
                    pid: 8,
                    dead: true,
                    activity: None,
                },
            ),
        ]));
        let unassigned = UnassignedList::default().observed(&listing, &records, NOW - 300);
        let projects = projects(&[]);
        let source = ListSource {
            projects: &projects,
            sessions: &records,
            unassigned: &unassigned,
            missing: &BTreeSet::new(),
            observations: &BTreeMap::new(),
            now: NOW,
        };
        let value = serde_json::to_value(ListDocument::build(&source)).unwrap();
        assert_eq!(
            value["unassigned"],
            json!([
                {"name": "oxherd-9", "project": null, "tool": null, "status": "exited",
                 "status_seconds": 300, "location": null},
                {"name": "oxherd-17", "project": null, "tool": null, "status": "working",
                 "status_seconds": 300, "location": null},
            ])
        );
    }

    #[test]
    fn names_with_special_characters_read_back_identical() {
        let name = "q\"uote\\ new\nline tab\t bell\u{7} café 日本";
        let path = "/home/u/\"odd\"\nfolder/ü";
        let value = document(
            &projects(&[project(1, name, path)]),
            &sessions(vec![session(1, 1, name, SessionStatus::Idle)]),
        );
        let text = serde_json::to_string(&value).unwrap();
        assert!(!text.contains('\n'), "the printed document is one line");
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["projects"][0]["name"], name);
        assert_eq!(back["projects"][0]["path"], path);
        assert_eq!(back["projects"][0]["sessions"][0]["name"], name);
        assert_eq!(back["projects"][0]["sessions"][0]["project"], name);
    }

    fn lines(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|row| row.to_string()).collect()
    }

    #[test]
    fn the_output_document_has_the_shape_of_the_contract() {
        let web = project(1, "web", "/home/u/src/web");
        let one = session(1, 1, "fix-login", SessionStatus::Waiting);
        let document = OutputDocument::of_record(
            &web,
            &one,
            OutputSource::Screen,
            lines(&[
                "Do you want to run this command?",
                "\u{276f} 1. Yes",
                "  2. No",
            ]),
        );
        assert_eq!(
            serde_json::to_value(document).unwrap(),
            json!({"version": 1, "session": "web/fix-login", "status": "waiting",
                   "source": "screen",
                   "lines": ["Do you want to run this command?", "\u{276f} 1. Yes", "  2. No"]})
        );
    }

    #[test]
    fn an_exited_record_reads_as_final() {
        let web = project(1, "web", "/w");
        let one = session(1, 1, "fix", SessionStatus::Exited);
        let value = serde_json::to_value(OutputDocument::of_record(
            &web,
            &one,
            OutputSource::Final,
            lines(&["done"]),
        ))
        .unwrap();
        assert_eq!(value["status"], "exited");
        assert_eq!(value["source"], "final");
    }

    #[test]
    fn an_unassigned_session_is_named_by_its_raw_handle() {
        let listing = Liveness::Listing(BTreeMap::from([(
            "oxherd-17".to_string(),
            PaneInfo {
                pid: 7,
                dead: false,
                activity: None,
            },
        )]));
        let unassigned =
            UnassignedList::default().observed(&listing, &SessionList::default(), NOW - 300);
        let value = serde_json::to_value(OutputDocument::of_unassigned(
            &unassigned.rows()[0],
            OutputSource::Screen,
            Vec::new(),
        ))
        .unwrap();
        assert_eq!(
            value,
            json!({"version": 1, "session": "oxherd-17", "status": "working",
                   "source": "screen", "lines": []})
        );
    }

    #[test]
    fn output_lines_read_back_identical() {
        let rows = lines(&[
            "q\"uote\\ tab\t bell\u{7}",
            "new\nline",
            "café 日本 \u{1f600}",
            "",
        ]);
        let web = project(1, "we\"b", "/w");
        let one = session(1, 1, "a\nb", SessionStatus::Idle);
        let document = OutputDocument::of_record(&web, &one, OutputSource::Screen, rows.clone());
        let text = serde_json::to_string(&document).unwrap();
        assert!(!text.contains('\n'), "the printed document is one line");
        let back: Value = serde_json::from_str(&text).unwrap();
        let read: Vec<String> = back["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_str().unwrap().to_string())
            .collect();
        assert_eq!(read, rows);
        assert_eq!(back["session"], "we\"b/a\nb");
    }

    #[test]
    fn send_document_has_the_shape_of_the_contract() {
        let api = project(1, "api", "/home/u/src/api");
        let one = session(1, 1, "fix-login", SessionStatus::Waiting);
        let sent = serde_json::to_value(SendDocument::of_record(&api, &one, Delivery::Sent));
        assert_eq!(
            sent.unwrap(),
            json!({"version": 1, "session": "api/fix-login", "delivery": "sent"})
        );
        let held = serde_json::to_value(SendDocument::of_record(&api, &one, Delivery::Held));
        assert_eq!(
            held.unwrap(),
            json!({"version": 1, "session": "api/fix-login", "delivery": "held"})
        );
    }

    #[test]
    fn send_document_names_read_back_identical() {
        let web = project(1, "we\"b é", "/w");
        let one = session(1, 1, "a\"日本", SessionStatus::Idle);
        let document = SendDocument::of_record(&web, &one, Delivery::Sent);
        let text = serde_json::to_string(&document).unwrap();
        assert!(!text.contains('\n'), "the printed document is one line");
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["session"], "we\"b é/a\"日本");
    }

    fn spawned(project: &Project, session: &Session) -> Value {
        serde_json::to_value(SpawnDocument::of_record(project, session)).unwrap()
    }

    #[test]
    fn spawn_document_of_a_workspace_has_the_shape_of_the_contract() {
        let api = project(1, "api", "/home/u/src/api");
        let mut one = session(1, 1, "fix-login", SessionStatus::Starting);
        one.isolated = true;
        one.workspace = Some(Workspace {
            path: "/home/u/.oxherd/worktrees/api/fix-login".into(),
            branch: "oxherd/fix-login-1a2b3c".to_string(),
            base: ObjectId::parse(&"a".repeat(40)).unwrap(),
            removed: false,
        });
        one.pending_prompt = Some(crate::sessions::prompt::PromptText::parse("go").unwrap());
        assert_eq!(
            spawned(&api, &one),
            json!({
                "version": 1,
                "session": "api/fix-login",
                "project": "api",
                "project_path": "/home/u/src/api",
                "tool": "claude",
                "location": {
                    "kind": "workspace",
                    "branch": "oxherd/fix-login-1a2b3c",
                    "path": "/home/u/.oxherd/worktrees/api/fix-login",
                    "removed": false
                },
                "prompt_pending": true
            })
        );
    }

    #[test]
    fn spawn_document_of_a_project_directory_has_the_shape_of_the_contract() {
        let api = project(1, "api", "/home/u/src/api");
        let mut one = session(1, 1, "quick-look", SessionStatus::Starting);
        one.tool = ToolId::Antigravity;
        assert_eq!(
            spawned(&api, &one),
            json!({
                "version": 1,
                "session": "api/quick-look",
                "project": "api",
                "project_path": "/home/u/src/api",
                "tool": "antigravity",
                "location": {"kind": "directory", "path": "/home/u/src/api"},
                "prompt_pending": false
            })
        );
    }

    #[test]
    fn spawn_document_says_a_prompt_is_pending_only_when_one_is_held() {
        let api = project(1, "api", "/a");
        let mut one = session(1, 1, "x", SessionStatus::Starting);
        assert_eq!(spawned(&api, &one)["prompt_pending"], false);
        one.pending_prompt = Some(crate::sessions::prompt::PromptText::parse("go").unwrap());
        assert_eq!(spawned(&api, &one)["prompt_pending"], true);
    }

    #[test]
    fn spawn_document_holds_no_prompt_text() {
        let api = project(1, "api", "/a");
        let mut one = session(1, 1, "x", SessionStatus::Starting);
        one.pending_prompt =
            Some(crate::sessions::prompt::PromptText::parse("secret words").unwrap());
        let text = serde_json::to_string(&spawned(&api, &one)).unwrap();
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn spawn_document_names_read_back_identical() {
        let web = project(1, "we\"b é", "/w \"x\"/日本");
        let one = session(1, 1, "a\"日本", SessionStatus::Starting);
        let text = serde_json::to_string(&SpawnDocument::of_record(&web, &one)).unwrap();
        assert!(!text.contains('\n'), "the printed document is one line");
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["session"], "we\"b é/a\"日本");
        assert_eq!(back["project"], "we\"b é");
        assert_eq!(back["project_path"], "/w \"x\"/日本");
        assert_eq!(back["location"]["path"], "/w \"x\"/日本");
    }

    #[test]
    fn stop_document_has_the_shapes_of_the_contract() {
        let api = project(1, "api", "/home/u/src/api");
        let one = session(1, 1, "fix-login", SessionStatus::Working);
        let stopping =
            serde_json::to_value(StopDocument::of_record(&api, &one, StopOutcome::Stopping));
        assert_eq!(
            stopping.unwrap(),
            json!({"version": 1, "session": "api/fix-login", "outcome": "stopping"})
        );
        let already = serde_json::to_value(StopDocument::of_record(
            &api,
            &one,
            StopOutcome::AlreadyStopping,
        ));
        assert_eq!(
            already.unwrap(),
            json!({"version": 1, "session": "api/fix-login", "outcome": "already_stopping"})
        );
        let unassigned = serde_json::to_value(StopDocument::named(
            "oxherd-7".to_string(),
            StopOutcome::Exited,
        ));
        assert_eq!(
            unassigned.unwrap(),
            json!({"version": 1, "session": "oxherd-7", "outcome": "exited"})
        );
    }

    #[test]
    fn stop_document_names_read_back_identical() {
        let web = project(1, "we\"b é", "/w");
        let one = session(1, 1, "a\"日本", SessionStatus::Working);
        let document = StopDocument::of_record(&web, &one, StopOutcome::Stopping);
        let text = serde_json::to_string(&document).unwrap();
        assert!(!text.contains('\n'), "the printed document is one line");
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["session"], "we\"b é/a\"日本");
    }
}
