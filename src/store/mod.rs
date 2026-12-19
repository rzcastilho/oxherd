//! Saved state location, loading, and damaged-state handling.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{Access, access};
use serde::{Deserialize, Serialize};

use crate::clock::{Clock, format_utc_timestamp};
use crate::error::LaunchError;
use crate::projects::name::{NameError, validate_name};
use crate::projects::{PathKey, Project, ProjectId, ProjectList};
use crate::session_host::Handle;
use crate::sessions::name::validate_session_name;
use crate::sessions::prompt::PromptText;
use crate::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
use crate::settings::{HeartbeatMinutes, SessionLimit, Settings, ThemeChoice};
use crate::ui::keys::{Action, Key, KeyBindings};
use crate::workspace::{ObjectId, Workspace, layout_matches};

mod atomic;
pub mod control;
mod guard;
pub mod main_folder;
mod sink;

pub use atomic::{WriteStep, no_hook, write_atomic};
pub use guard::InstanceGuard;
pub use sink::{FileSink, SaveError, StateSink};

/// The saved-state format this build reads and writes. Version 16 (024) is the version-15 schema
/// plus `settings.main_events` and `settings.heartbeat_minutes`. Version 15 (023) is the version-14 schema
/// plus the top-level `main_session` record and `settings.main_session`. Version 14 (020) is the version-13 schema
/// plus `settings.animation`. Version 13 (019) has the version-12 schema; it only marks files that
/// may hold workspaces of the new layout, which a version-12 build would reject as damaged.
pub const CURRENT_VERSION: u32 = 17;

/// The contents of `state.json`. Fields this build does not know are ignored when loading.
///
/// A version-1 file carries no project fields and a version-2 file no session fields: they load
/// as no projects (version 1) or their projects (version 2), with no sessions and
/// `next_session_id = 1`; a version-3 file loads with every session non-isolated
/// (contracts/state-store.md "Load classification"); a version-3 or version-4 file loads with every
/// `status_since` null; a file of version 1 to 5 loads with the bell on; a file of version 3 to 6
/// loads with no pending prompt; a file of version 1 to 8 loads with the defaults of the theme,
/// default tool, default isolation, and session limit, and a file of version 1 to 9 loads with the
/// mouse on, a file of version 1 to 10 loads with the default key bindings, and a file of version 11
/// loads with its key bindings plus a key for Diagnostics (contracts/state-store.md "Load
/// classification"). A version-12 file loads as it is: version 13 changed where new workspaces go,
/// not the schema, and a record of either layout is valid. A file of version 1 to 13 loads with the
/// animation on; version 14 requires `settings.animation`. A file of version 1 to 14 loads with no
/// main session record and the main session setting on; version 15 requires both keys
/// (contracts/state-format.md §4). A file of version 1 to 15 loads with the main events on and a
/// heartbeat of 15 minutes; version 16 requires both settings, and a `heartbeat_minutes` outside
/// 0 to 1440 loads as 15 in any version. `version` holds the number of the file that was read; every write
/// is version [`CURRENT_VERSION`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedState {
    pub version: u32,
    pub next_project_id: u64,
    pub projects: Vec<StoredProject>,
    pub next_session_id: u64,
    pub sessions: Vec<StoredSession>,
    /// The main session's record (data-model.md `SavedState.main_session`): required in version 15,
    /// `null` until a main session is created; a file of version 1 to 14 loads with `null`.
    #[serde(deserialize_with = "present_or_null")]
    pub main_session: Option<StoredMain>,
    /// Required in version 6, with all seven fields in version 11; a file of version 1 to 5 has none.
    pub settings: StoredSettings,
}

/// The settings as `state.json` holds them (data-model.md `Settings`). Strings and the limit stay
/// plain values here so that one this build does not know is reported by [`SavedState::validate`]
/// instead of failing to deserialize. Fields this build does not know are ignored when loading and
/// not written back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSettings {
    pub theme: String,
    pub mouse_enabled: bool,
    pub bell_enabled: bool,
    /// Required in version 14; a file of version 1 to 13 loads with `true`.
    pub animation: bool,
    /// `null` until a tool is chosen; an absent field is an error.
    #[serde(deserialize_with = "present_or_null")]
    pub default_tool: Option<String>,
    pub default_isolation: bool,
    pub session_limit: u64,
    /// Required in version 15; a file of version 1 to 14 loads with `true`.
    pub main_session: bool,
    /// Required in version 16; a file of version 1 to 15 loads with `true`.
    pub main_events: bool,
    /// Required in version 16, 0 to 1440; a file of version 1 to 15 loads with 15, and so does a
    /// value outside that range (specs/024 contracts/settings-and-state.md §4).
    pub heartbeat_minutes: u16,
    /// Stored action id to key texts; required in version 11 (contracts/state-store.md §1).
    pub key_bindings: BTreeMap<String, Vec<String>>,
}

impl Default for StoredSettings {
    fn default() -> Self {
        Self::from(&Settings::default())
    }
}

impl From<&Settings> for StoredSettings {
    fn from(settings: &Settings) -> Self {
        Self {
            theme: settings.theme.as_str().to_string(),
            mouse_enabled: settings.mouse_enabled,
            bell_enabled: settings.bell_enabled,
            animation: settings.animation,
            default_tool: settings.default_tool.map(|tool| tool.as_str().to_string()),
            default_isolation: settings.default_isolation,
            session_limit: settings.session_limit.get() as u64,
            main_session: settings.main_session,
            main_events: settings.main_events,
            heartbeat_minutes: settings.heartbeat_minutes.get(),
            key_bindings: settings.key_bindings.to_stored(),
        }
    }
}

/// The settings of a validated state. A value this build does not know falls back to its default;
/// validation at load makes that unreachable.
impl From<&StoredSettings> for Settings {
    fn from(stored: &StoredSettings) -> Self {
        let defaults = Self::default();
        Self {
            theme: ThemeChoice::parse(&stored.theme).unwrap_or(defaults.theme),
            mouse_enabled: stored.mouse_enabled,
            bell_enabled: stored.bell_enabled,
            animation: stored.animation,
            default_tool: stored.default_tool.as_deref().and_then(ToolId::parse),
            default_isolation: stored.default_isolation,
            session_limit: SessionLimit::parse(&stored.session_limit.to_string())
                .unwrap_or(defaults.session_limit),
            main_session: stored.main_session,
            main_events: stored.main_events,
            heartbeat_minutes: HeartbeatMinutes::parse(&stored.heartbeat_minutes.to_string())
                .unwrap_or(defaults.heartbeat_minutes),
            key_bindings: KeyBindings::from_stored(&stored.key_bindings)
                .unwrap_or(defaults.key_bindings),
        }
    }
}

/// The fields of a version-2 body. A `sessions` field, if any, is ignored.
#[derive(Debug, Deserialize)]
struct SavedStateV2 {
    version: u32,
    next_project_id: u64,
    projects: Vec<StoredProject>,
}

impl From<SavedStateV2> for SavedState {
    fn from(old: SavedStateV2) -> Self {
        Self {
            version: old.version,
            next_project_id: old.next_project_id,
            projects: old.projects,
            ..Self::default()
        }
    }
}

/// One session as `state.json` holds it. Strings stay strings here so that a value this build
/// does not know is reported by [`SavedState::validate`] instead of failing to deserialize.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSession {
    pub id: u64,
    pub project_id: u64,
    pub name: String,
    pub tool: String,
    pub isolated: bool,
    /// Required in version 4 (`null` for a non-isolated session); a version-3 file has none.
    #[serde(deserialize_with = "present_or_null")]
    pub workspace: Option<StoredWorkspace>,
    pub handle: String,
    pub status: String,
    /// Required in version 5 (`null` while the status has no known start); a version-3 or
    /// version-4 file has none.
    #[serde(deserialize_with = "present_or_null")]
    pub status_since: Option<u64>,
    pub created_at: u64,
    /// Required in version 7 (`null` when nothing is held); a file of version 3 to 6 has none. A
    /// string is prompt text: the only place where it is ever written (FR-020).
    #[serde(deserialize_with = "present_or_null")]
    pub pending_prompt: Option<String>,
}

/// The workspace of an isolated session as `state.json` holds it (data-model.md `Workspace`).
/// Strings stay strings so that a bad value is reported by [`SavedState::validate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredWorkspace {
    pub path: String,
    pub branch: String,
    pub base: String,
    pub removed: bool,
}

/// Makes a field an error when it is absent, while its value may be `null`: serde would read an
/// absent `Option` as `None`.
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// One project as `state.json` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredProject {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub repository: bool,
    pub folded: bool,
}

/// The main session as `state.json` holds it (data-model.md `StoredMain`). There is no handle: it
/// is always `oxherd-main`. Strings stay strings so that one this build does not know drops the
/// record instead of failing to deserialize.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMain {
    pub tool: String,
    pub status: String,
    /// The key is present; the value may be `null`.
    #[serde(deserialize_with = "present_or_null")]
    pub status_since: Option<u64>,
    pub created_at: u64,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            next_project_id: 1,
            projects: Vec::new(),
            next_session_id: 1,
            sessions: Vec::new(),
            main_session: None,
            settings: StoredSettings::default(),
        }
    }
}

/// What every write holds: both lists and the settings loaded at launch (contracts/state-store.md
/// "Writes").
impl From<(&ProjectList, &SessionList, &Settings)> for SavedState {
    fn from((projects, sessions, settings): (&ProjectList, &SessionList, &Settings)) -> Self {
        Self {
            version: CURRENT_VERSION,
            next_project_id: projects.next_id,
            projects: projects
                .projects
                .iter()
                .map(|project| StoredProject {
                    id: project.id.0,
                    name: project.name.clone(),
                    path: project.path.clone(),
                    repository: project.repository,
                    folded: project.folded,
                })
                .collect(),
            next_session_id: sessions.next_id,
            sessions: sessions
                .sessions
                .iter()
                .map(|session| StoredSession {
                    id: session.id.0,
                    project_id: session.project.0,
                    name: session.name.clone(),
                    tool: session.tool.as_str().to_string(),
                    isolated: session.isolated,
                    workspace: session.workspace.as_ref().map(|workspace| StoredWorkspace {
                        path: workspace.path.to_string_lossy().into_owned(),
                        branch: workspace.branch.clone(),
                        base: workspace.base.as_str().to_string(),
                        removed: workspace.removed,
                    }),
                    handle: session.handle.as_str().to_string(),
                    status: session.status.as_str().to_string(),
                    status_since: session.status_since,
                    created_at: session.created_at,
                    pending_prompt: session
                        .pending_prompt
                        .as_ref()
                        .map(|prompt| prompt.as_str().to_string()),
                })
                .collect(),
            main_session: None,
            settings: StoredSettings::from(settings),
        }
    }
}

impl SavedState {
    /// This state with the record of the main session (`None`: no record). The `From` of the
    /// lists leaves it out, so a write that holds the main session's record says so here.
    pub fn with_main(mut self, main: Option<&crate::main_session::MainSession>) -> Self {
        self.main_session = main.map(StoredMain::from);
        self
    }
}

impl From<&SavedState> for ProjectList {
    fn from(state: &SavedState) -> Self {
        Self {
            projects: state
                .projects
                .iter()
                .map(|stored| Project {
                    id: ProjectId(stored.id),
                    name: stored.name.clone(),
                    path: stored.path.clone(),
                    repository: stored.repository,
                    folded: stored.folded,
                })
                .collect(),
            next_id: state.next_project_id,
        }
    }
}

/// The sessions of a validated state. An entry with a value this build does not know is skipped;
/// validation at load makes that unreachable.
impl From<&SavedState> for SessionList {
    fn from(state: &SavedState) -> Self {
        Self {
            sessions: state
                .sessions
                .iter()
                .filter_map(|stored| {
                    let workspace = match &stored.workspace {
                        Some(workspace) => Some(Workspace {
                            path: PathBuf::from(&workspace.path),
                            branch: workspace.branch.clone(),
                            base: ObjectId::parse(&workspace.base)?,
                            removed: workspace.removed,
                        }),
                        None => None,
                    };
                    let status = SessionStatus::parse(&stored.status)?;
                    // A prompt held on an Exited session is never delivered: dropped here, and
                    // gone from the file at the next write. Validation made `parse` succeed.
                    let pending_prompt = match (&stored.pending_prompt, status) {
                        (Some(text), status) if status.is_live() => PromptText::parse(text).ok(),
                        _ => None,
                    };
                    Some(Session {
                        id: SessionId(stored.id),
                        project: ProjectId(stored.project_id),
                        name: stored.name.clone(),
                        tool: ToolId::parse(&stored.tool)?,
                        isolated: stored.isolated,
                        workspace,
                        handle: Handle::of(SessionId(stored.id)),
                        status,
                        status_since: stored.status_since,
                        created_at: stored.created_at,
                        pending_prompt,
                    })
                })
                .collect(),
            next_id: state.next_session_id,
        }
    }
}

impl SavedState {
    /// The first broken rule in array order, worded as in contracts/state-store.md "Validation
    /// reasons": the project rules first, then the session rules.
    fn validate(&self, worktrees: &Path) -> Result<(), String> {
        self.validate_projects()?;
        self.validate_sessions(worktrees)?;
        self.validate_settings()
    }

    /// The first broken rule of the settings (contracts/state-store.md §2).
    fn validate_settings(&self) -> Result<(), String> {
        let settings = &self.settings;
        if ThemeChoice::parse(&settings.theme).is_none() {
            return Err(format!(
                "settings: \"theme\" \"{}\" is not light, dark, or system",
                settings.theme
            ));
        }
        if let Some(tool) = &settings.default_tool
            && ToolId::parse(tool).is_none()
        {
            return Err(format!(
                "settings: \"default_tool\" \"{tool}\" is not a supported tool"
            ));
        }
        if SessionLimit::parse(&settings.session_limit.to_string()).is_err() {
            return Err(format!(
                "settings: \"session_limit\" {} is not between 1 and 9999",
                settings.session_limit
            ));
        }
        KeyBindings::from_stored(&settings.key_bindings)?;
        Ok(())
    }

    /// The first broken rule of the project fields (the version-2 rules).
    fn validate_projects(&self) -> Result<(), String> {
        let next = self.next_project_id;
        if next == 0 {
            return Err("\"next_project_id\" is 0".to_string());
        }
        let mut ids: HashMap<u64, usize> = HashMap::new();
        let mut paths: HashMap<PathKey, usize> = HashMap::new();
        for (i, project) in self.projects.iter().enumerate() {
            let id = project.id;
            if id == 0 {
                return Err(format!("projects[{i}]: \"id\" is 0"));
            }
            if id >= next {
                return Err(format!(
                    "projects[{i}]: \"id\" {id} is not below \"next_project_id\" {next}"
                ));
            }
            if let Some(j) = ids.insert(id, i) {
                return Err(format!(
                    "projects[{i}]: \"id\" {id} duplicates projects[{j}]"
                ));
            }
            if !Path::new(&project.path).is_absolute() {
                return Err(format!(
                    "projects[{i}]: \"path\" is not absolute: {}",
                    project.path
                ));
            }
            if let Some(j) = paths.insert(PathKey::of(&project.path), i) {
                return Err(format!(
                    "projects[{i}]: \"path\" duplicates projects[{j}] ({})",
                    self.projects[j].path
                ));
            }
            match validate_name(&project.name) {
                Err(NameError::Empty) => {
                    return Err(format!("projects[{i}]: \"name\" is empty"));
                }
                Err(NameError::ControlCharacters) => {
                    return Err(format!(
                        "projects[{i}]: \"name\" contains control characters"
                    ));
                }
                Err(NameError::TooLong { .. }) => {
                    return Err(format!(
                        "projects[{i}]: \"name\" is longer than 255 characters"
                    ));
                }
                Ok(trimmed) if trimmed != project.name => {
                    return Err(format!(
                        "projects[{i}]: \"name\" has surrounding whitespace"
                    ));
                }
                Ok(_) => {}
            }
        }
        Ok(())
    }

    /// Drops a main session record this build cannot use: a tool it does not know, or one the
    /// version cannot hold, or a status it does not know. No notice; the rest of the file loads
    /// (contracts/state-format.md §4).
    fn drop_invalid_main_session(&mut self) {
        let valid = self.main_session.as_ref().is_none_or(|record| {
            self.accepts_tool(&record.tool) && SessionStatus::parse(&record.status).is_some()
        });
        if !valid {
            self.main_session = None;
        }
    }

    /// Whether a file of this version may hold `tool` (contracts/state-store.md §2).
    fn accepts_tool(&self, tool: &str) -> bool {
        ToolId::parse(tool).is_some_and(|tool| self.version >= tool.first_format_version())
    }

    /// The first broken rule of the session fields (versions 3 to 8).
    fn validate_sessions(&self, worktrees: &Path) -> Result<(), String> {
        let next = self.next_session_id;
        if next == 0 {
            return Err("\"next_session_id\" is 0".to_string());
        }
        let mut ids: HashMap<u64, usize> = HashMap::new();
        let mut names: HashMap<(u64, String), usize> = HashMap::new();
        for (i, session) in self.sessions.iter().enumerate() {
            let id = session.id;
            if id == 0 {
                return Err(format!("sessions[{i}]: \"id\" is 0"));
            }
            if id >= next {
                return Err(format!(
                    "sessions[{i}]: \"id\" {id} is not below \"next_session_id\" {next}"
                ));
            }
            if ids.insert(id, i).is_some() {
                return Err(format!("sessions[{i}]: \"id\" {id} is used twice"));
            }
            let project = session.project_id;
            if !self.projects.iter().any(|stored| stored.id == project) {
                return Err(format!(
                    "sessions[{i}]: \"project_id\" {project} is not a registered project"
                ));
            }
            // Whitespace is not a name character, so a name that trimming would change breaks
            // the characters rule.
            match validate_session_name(&session.name, []) {
                Err(error) => {
                    return Err(format!("sessions[{i}]: \"name\" is invalid: {error}"));
                }
                Ok(trimmed) if trimmed != session.name => {
                    return Err(format!(
                        "sessions[{i}]: \"name\" is invalid: {}",
                        crate::sessions::name::SessionNameError::BadCharacters
                    ));
                }
                Ok(_) => {}
            }
            let key = (project, session.name.to_ascii_lowercase());
            if names.insert(key, i).is_some() {
                return Err(format!(
                    "sessions[{i}]: \"name\" \"{}\" is used twice in project {project} (names ignore letter case)",
                    session.name
                ));
            }
            if !self.accepts_tool(&session.tool) {
                return Err(format!(
                    "sessions[{i}]: \"tool\" \"{}\" is not a supported tool",
                    session.tool
                ));
            }
            self.validate_isolation(i, session, worktrees)?;
            if session.handle != Handle::of(SessionId(id)).as_str() {
                return Err(format!(
                    "sessions[{i}]: \"handle\" \"{}\" is not \"oxherd-{id}\"",
                    session.handle
                ));
            }
            if SessionStatus::parse(&session.status).is_none() {
                return Err(format!(
                    "sessions[{i}]: \"status\" \"{}\" is not \"starting\", \"working\", \"waiting\", \"idle\" or \"exited\"",
                    session.status
                ));
            }
            // Checked as strictly as typed input: a hand-edited value would otherwise be typed
            // into an agent. The reason never quotes the value.
            if let Some(text) = &session.pending_prompt
                && let Err(reason) = PromptText::parse(text)
            {
                return Err(format!("sessions[{i}]: \"pending_prompt\" {reason}"));
            }
        }
        Ok(())
    }

    /// The `isolated` and `workspace` rules of session `i`. Before version 4 a session cannot be
    /// isolated at all (the 003 reason); from version 4 on the two fields must agree and the
    /// workspace must be exactly what its project and name derive (contracts/state-store.md).
    fn validate_isolation(
        &self,
        i: usize,
        session: &StoredSession,
        worktrees: &Path,
    ) -> Result<(), String> {
        if self.version < 4 {
            return match session.isolated {
                true => Err(format!(
                    "sessions[{i}]: \"isolated\" is true, which this version does not support"
                )),
                false => Ok(()),
            };
        }
        let Some(workspace) = &session.workspace else {
            return match session.isolated {
                true => Err(format!(
                    "sessions[{i}]: \"isolated\" is true but \"workspace\" is null"
                )),
                false => Ok(()),
            };
        };
        if !session.isolated {
            return Err(format!(
                "sessions[{i}]: \"isolated\" is false but \"workspace\" is set"
            ));
        }
        let matches = self
            .projects
            .iter()
            .find(|project| project.id == session.project_id)
            .is_some_and(|project| {
                layout_matches(
                    Path::new(&workspace.path),
                    &workspace.branch,
                    worktrees,
                    Path::new(&project.path),
                    &session.name,
                )
            });
        if !matches {
            return Err(format!(
                "sessions[{i}]: \"workspace\" (path \"{}\", branch \"{}\") matches neither the current nor the earlier layout",
                workspace.path, workspace.branch
            ));
        }
        if ObjectId::parse(&workspace.base).is_none() {
            return Err(format!(
                "sessions[{i}]: \"workspace.base\" \"{}\" is not a full hexadecimal commit id",
                workspace.base
            ));
        }
        Ok(())
    }
}

/// What reading `state.json` found (contracts/state-store.md "Load classification"). One value is
/// made per launch, so the size of `SavedState` costs nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum LoadOutcome {
    /// No file: first launch.
    Missing,
    Valid(SavedState),
    /// Unreadable or malformed; `error` is the reason, verbatim.
    Damaged {
        error: String,
    },
    /// Written by a newer version; `found` is its format number.
    Newer {
        found: u64,
    },
}

/// A `state.json` that could not be used and was renamed aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedCopy {
    /// `dir/state.json.damaged-YYYYMMDDTHHMMSSZ`, with `-2`, `-3`, … when that name is taken.
    pub path: PathBuf,
    /// Why the original could not be used, verbatim.
    pub error: String,
}

/// The state launch continues with, and the damaged copy kept on the way, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedState {
    pub state: SavedState,
    pub damaged: Option<DamagedCopy>,
}

/// Read and classify `state.json`. Only this file is read: never the temp file or damaged copies.
pub fn load(state_file: &Path, worktrees: &Path) -> LoadOutcome {
    let bytes = match fs::read(state_file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(err) => return damaged(err.to_string()),
    };
    if bytes.is_empty() {
        return damaged("the file is empty");
    }
    // The version is read from a generic value first, so that a newer file is recognized even
    // when the rest of its shape is unknown (R-08).
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => return damaged(err.to_string()),
    };
    let Some(object) = value.as_object() else {
        return damaged("the file does not hold a JSON object");
    };
    let found = match object.get("version") {
        None => return damaged("\"version\" is missing"),
        Some(version) => match version.as_u64() {
            Some(found) => found,
            None => return damaged("\"version\" is not an unsigned integer"),
        },
    };
    match found {
        0 => damaged("\"version\" is 0"),
        found if found > u64::from(CURRENT_VERSION) => LoadOutcome::Newer { found },
        // Version 1 predates projects: every other field is ignored and the file stays as it is
        // until the first change writes the current version (research P-01, S-01).
        1 => LoadOutcome::Valid(SavedState {
            version: 1,
            ..SavedState::default()
        }),
        // Version 2 predates sessions: valid by the project rules, zero sessions, not rewritten.
        2 => match serde_json::from_value::<SavedStateV2>(value) {
            Ok(old) => {
                let state = SavedState::from(old);
                match state.validate_projects() {
                    Ok(()) => LoadOutcome::Valid(state),
                    Err(reason) => damaged(reason),
                }
            }
            Err(err) => damaged(err.to_string()),
        },
        // Version 3 predates workspaces, version 4 live status, version 5 settings, version 6
        // pending prompts, version 9 the theme, default tool, default isolation, and session
        // limit, version 10 the mouse, and version 11 the key bindings: every session loads without
        // the first two (`workspace` and `status_since` null) and without a pending prompt (null),
        // a file older than 6 loads with the bell on, a file older than 9 loads with the defaults
        // of the four settings version 9 added, a file older than 10 loads with the mouse on, a
        // file older than 11 loads with the default key bindings, and the file stays as it is until
        // the first change writes the current version.
        3..=8 => {
            let mut value = value;
            if let Some(sessions) = value.get_mut("sessions").and_then(|v| v.as_array_mut()) {
                for session in sessions.iter_mut().filter_map(|v| v.as_object_mut()) {
                    if found == 3 {
                        session.insert("workspace".to_string(), serde_json::Value::Null);
                    }
                    if found <= 4 {
                        session.insert("status_since".to_string(), serde_json::Value::Null);
                    }
                    if found <= 6 {
                        session.insert("pending_prompt".to_string(), serde_json::Value::Null);
                    }
                }
            }
            if let Some(object) = value.as_object_mut().filter(|_| found <= 5) {
                object.insert(
                    "settings".to_string(),
                    serde_json::json!({ "bell_enabled": true }),
                );
            }
            if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
                insert_new_setting_defaults(settings);
            }
            insert_main_session_defaults(&mut value);
            insert_event_defaults(&mut value);
            normalize_heartbeat(&mut value);
            classify(value, worktrees)
        }
        // Version 9 holds the five settings of version 9 and no mouse, and version 10 the six of
        // version 10 and no key bindings: only what the file lacks is filled in, so a missing or
        // mistyped field of its own version is still reported.
        9 | 10 => {
            let mut value = value;
            insert_animation_default(&mut value);
            if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
                let defaults = StoredSettings::default();
                if found == 9 {
                    settings.insert(
                        "mouse_enabled".to_string(),
                        serde_json::Value::Bool(defaults.mouse_enabled),
                    );
                }
                if let Ok(key_bindings) = serde_json::to_value(&defaults.key_bindings) {
                    settings.insert("key_bindings".to_string(), key_bindings);
                }
            }
            insert_main_session_defaults(&mut value);
            insert_event_defaults(&mut value);
            normalize_heartbeat(&mut value);
            classify(value, worktrees)
        }
        // Version 11 holds every key binding but the Diagnostics action of version 12: it gets the
        // first key no other action of the file holds, so a remapped set stays valid.
        11 => {
            let mut value = value;
            insert_animation_default(&mut value);
            if let Some(bindings) = value
                .pointer_mut("/settings/key_bindings")
                .and_then(|v| v.as_object_mut())
            {
                insert_diagnostics_key(bindings);
                insert_switch_keys(bindings);
            }
            insert_main_session_defaults(&mut value);
            insert_event_defaults(&mut value);
            normalize_heartbeat(&mut value);
            classify(value, worktrees)
        }
        // Versions 12 and 13 have the schema of 14 without `animation`; a file of version 14
        // must hold it, so an absent or mistyped one is reported. A file of version 14 or older
        // lacks the two keys of version 15, which a version-15 file must hold; a file older than 16
        // lacks the two settings of version 16, which a version-16 file must hold; a file older
        // than 17 lacks the two switch keys of version 17, which a version-17 file must hold.
        _ => {
            let mut value = value;
            if found <= 16
                && let Some(bindings) = value
                    .pointer_mut("/settings/key_bindings")
                    .and_then(|v| v.as_object_mut())
            {
                insert_switch_keys(bindings);
            }
            if found <= 13 {
                insert_animation_default(&mut value);
            }
            if found <= 14 {
                insert_main_session_defaults(&mut value);
            }
            if found <= 15 {
                insert_event_defaults(&mut value);
            }
            normalize_heartbeat(&mut value);
            classify(value, worktrees)
        }
    }
}

/// Reads `value` as the current schema, drops a main session record that cannot be used, and
/// validates the rest.
fn classify(value: serde_json::Value, worktrees: &Path) -> LoadOutcome {
    match serde_json::from_value::<SavedState>(value) {
        Ok(mut state) => {
            state.drop_invalid_main_session();
            match state.validate(worktrees) {
                Ok(()) => LoadOutcome::Valid(state),
                Err(reason) => damaged(reason),
            }
        }
        Err(err) => damaged(err.to_string()),
    }
}

/// Gives a file older than version 15 no main session record and the main session setting on,
/// which version 15 added; a key the file already holds is left as it is (data-model.md §9).
fn insert_main_session_defaults(value: &mut serde_json::Value) {
    if let Some(object) = value.as_object_mut() {
        object
            .entry("main_session")
            .or_insert(serde_json::Value::Null);
    }
    if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
        settings
            .entry("main_session")
            .or_insert(serde_json::Value::Bool(true));
    }
}

/// Gives the `settings` object of a file older than version 16 the main events on and the
/// heartbeat at 15 minutes, which version 16 added; a key the file already holds is left as it is
/// (specs/024 data-model.md §9).
fn insert_event_defaults(value: &mut serde_json::Value) {
    if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
        settings
            .entry("main_events")
            .or_insert(serde_json::Value::Bool(true));
        settings
            .entry("heartbeat_minutes")
            .or_insert(serde_json::Value::from(HeartbeatMinutes::default().get()));
    }
}

/// Replaces a `heartbeat_minutes` that is not a whole number from 0 to 1440 with the default, so
/// that a bad value never damages the file (specs/024 contracts/settings-and-state.md §4). An
/// absent key is left absent: a version-16 file must hold it.
fn normalize_heartbeat(value: &mut serde_json::Value) {
    let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) else {
        return;
    };
    let Some(minutes) = settings.get_mut("heartbeat_minutes") else {
        return;
    };
    let valid = minutes
        .as_u64()
        .is_some_and(|number| HeartbeatMinutes::parse(&number.to_string()).is_ok());
    if !valid {
        *minutes = serde_json::Value::from(HeartbeatMinutes::default().get());
    }
}

/// Gives the `settings` object of a file older than version 14 the animation on, which version 14
/// added; an object that already holds a value is left as it is.
fn insert_animation_default(value: &mut serde_json::Value) {
    if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
        settings
            .entry("animation")
            .or_insert(serde_json::Value::Bool(true));
    }
}

/// Gives a version-11 `key_bindings` object a key for the Diagnostics action, which version 12
/// added: its default `i` when no action of the file holds it, else the first free key of `I`,
/// `F1` to `F12`. An object that already names the action, or holds every candidate, is left as it
/// is, and validation then reports what is wrong with it.
fn insert_diagnostics_key(bindings: &mut serde_json::Map<String, serde_json::Value>) {
    let id = Action::Diagnostics.stored_id();
    if bindings.contains_key(id) {
        return;
    }
    let held: Vec<Key> = bindings
        .values()
        .filter_map(|keys| keys.as_array())
        .flatten()
        .filter_map(|text| text.as_str().and_then(Key::parse))
        .collect();
    let candidates = ["i".to_string(), "I".to_string()]
        .into_iter()
        .chain((1..=12).map(|n| format!("F{n}")));
    for text in candidates {
        if Key::parse(&text).is_some_and(|key| !held.contains(&key)) {
            bindings.insert(id.to_string(), serde_json::json!([text]));
            return;
        }
    }
}

/// Gives a version 11 to 16 `key_bindings` object a key for Next session and for Previous session,
/// which version 17 added. Next session takes the first of `Alt+.`, `Alt+>`, `F12` that is not the
/// saved Detach key; Previous session takes the first of `Alt+,`, `Alt+<`, `F11` that is neither
/// the saved Detach key nor the key just given to Next session. A key held by a main-list action
/// does not count: a host key may share it. An id the object already holds is left as it is, and
/// validation then reports what is wrong with it.
fn insert_switch_keys(bindings: &mut serde_json::Map<String, serde_json::Value>) {
    let saved = |bindings: &serde_json::Map<String, serde_json::Value>, id: &str| {
        bindings
            .get(id)
            .and_then(|keys| keys.as_array())
            .and_then(|keys| keys.first())
            .and_then(|text| text.as_str())
            .and_then(Key::parse)
    };
    let detach = saved(bindings, Action::Detach.stored_id());
    for (action, candidates) in [
        (Action::NextSession, ["Alt+.", "Alt+>", "F12"]),
        (Action::PreviousSession, ["Alt+,", "Alt+<", "F11"]),
    ] {
        let id = action.stored_id();
        if bindings.contains_key(id) {
            continue;
        }
        let other = match action {
            Action::NextSession => Action::PreviousSession,
            _ => Action::NextSession,
        };
        let other = saved(bindings, other.stored_id());
        let free = candidates.into_iter().find(|text| {
            Key::parse(text).is_some_and(|key| Some(key) != detach && Some(key) != other)
        });
        if let Some(text) = free {
            bindings.insert(id.to_string(), serde_json::json!([text]));
        }
    }
}

/// Puts the defaults of the six settings that versions 9 to 11 added into the `settings` object
/// of a file older than 9, replacing any value of the same name (an older file cannot hold them).
fn insert_new_setting_defaults(settings: &mut serde_json::Map<String, serde_json::Value>) {
    if let Ok(serde_json::Value::Object(defaults)) = serde_json::to_value(StoredSettings::default())
    {
        settings.extend(
            defaults
                .into_iter()
                .filter(|(key, _)| key != "bell_enabled"),
        );
    }
}

fn damaged(error: impl Into<String>) -> LoadOutcome {
    LoadOutcome::Damaged {
        error: error.into(),
    }
}

/// Load saved state, or create it (launch step 5).
///
/// Missing: the default state is written. Valid: nothing is written. Damaged: the file is renamed
/// to a free `state.json.damaged-<timestamp>[-N]` name (never over an existing copy), the default
/// state is written, and the copy is reported. Newer: the file is left untouched and launch fails.
/// A failed rename or write is `StateUnusable`.
pub fn load_or_create(
    location: &StateLocation,
    clock: &dyn Clock,
) -> Result<LoadedState, LaunchError> {
    load_or_create_with(location, clock, |from, to| fs::rename(from, to))
}

/// [`load_or_create`] with the rename of a damaged file made by `rename`, so a test can fail it.
fn load_or_create_with(
    location: &StateLocation,
    clock: &dyn Clock,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<LoadedState, LaunchError> {
    let unusable = |source: io::Error| LaunchError::StateUnusable {
        path: location.state_file.clone(),
        source,
    };
    match load(&location.state_file, &location.worktrees) {
        LoadOutcome::Valid(state) => Ok(LoadedState {
            state,
            damaged: None,
        }),
        LoadOutcome::Missing => {
            write_default(location).map_err(unusable)?;
            Ok(LoadedState {
                state: SavedState::default(),
                damaged: None,
            })
        }
        LoadOutcome::Newer { found } => Err(LaunchError::StateFromNewerVersion {
            path: location.state_file.clone(),
            found,
            supported: CURRENT_VERSION,
        }),
        LoadOutcome::Damaged { error } => {
            let copy = free_damaged_name(location, clock).map_err(unusable)?;
            rename(&location.state_file, &copy).map_err(unusable)?;
            write_default(location).map_err(unusable)?;
            Ok(LoadedState {
                state: SavedState::default(),
                damaged: Some(DamagedCopy { path: copy, error }),
            })
        }
    }
}

/// The first of `state.json.damaged-<ts>`, `…-<ts>-2`, `…-<ts>-3`, … that does not exist.
/// The check cannot race with another oxherd: the instance guard is held.
fn free_damaged_name(location: &StateLocation, clock: &dyn Clock) -> io::Result<PathBuf> {
    let base = format!("state.json.damaged-{}", format_utc_timestamp(clock.now()));
    let mut candidate = location.dir.join(&base);
    let mut n = 2u32;
    loop {
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {
                candidate = location.dir.join(format!("{base}-{n}"));
                n += 1;
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(err) => return Err(err),
        }
    }
}

/// The default state, pretty-printed with a trailing newline.
fn write_default(location: &StateLocation) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(&SavedState::default()).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(&location.dir, "state.json", &bytes, &mut no_hook)
}

/// Copy the state of an earlier version into the new state folder, once (launch step 4a,
/// contracts/oxherd-home.md §3).
///
/// Nothing happens when the new `state.json` exists (any kind of entry, even a broken link: the
/// old folder is not read), or when the old one is absent or not a regular file. Otherwise the old
/// bytes are copied as they are, atomically, and the old path is returned. The old files are only
/// ever opened for reading. A failure removes a leftover `state.json.tmp` and is `StateCopyFailed`.
pub fn import_legacy(
    location: &StateLocation,
    legacy_dir: Option<&Path>,
) -> Result<Option<PathBuf>, LaunchError> {
    import_legacy_with(location, legacy_dir, &mut no_hook)
}

/// [`import_legacy`] with the atomic write stopped by `hook`, so a test can fail it at a step.
fn import_legacy_with(
    location: &StateLocation,
    legacy_dir: Option<&Path>,
    hook: &mut dyn FnMut(WriteStep) -> io::Result<()>,
) -> Result<Option<PathBuf>, LaunchError> {
    if fs::symlink_metadata(&location.state_file).is_ok() {
        return Ok(None);
    }
    let Some(legacy_dir) = legacy_dir else {
        return Ok(None);
    };
    let from = legacy_dir.join("state.json");
    // `metadata` follows a link, so a link to a regular file counts as one.
    if !fs::metadata(&from).is_ok_and(|meta| meta.is_file()) {
        return Ok(None);
    }
    let mut copy = || -> io::Result<()> {
        let bytes = fs::read(&from)?;
        write_atomic(&location.dir, "state.json", &bytes, hook)
    };
    match copy() {
        Ok(()) => Ok(Some(from)),
        Err(source) => {
            let _ = fs::remove_file(&location.temp_file);
            // A stop after the rename leaves the new file; the contract leaves none on failure.
            let _ = fs::remove_file(&location.state_file);
            Err(LaunchError::StateCopyFailed {
                from,
                to_dir: location.dir.clone(),
                source,
            })
        }
    }
}

/// Where oxherd keeps its own files (contracts/oxherd-home.md §1): the `~/.oxherd` folder, its
/// `state` folder with the saved state and its companions, and the `worktrees` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLocation {
    /// `StateLocation.root`: `<HOME>/.oxherd`.
    pub root: PathBuf,
    /// `StateLocation.dir`: `root/state`.
    pub dir: PathBuf,
    pub state_file: PathBuf,
    pub temp_file: PathBuf,
    pub lock_file: PathBuf,
    /// `StateLocation.worktrees`: `root/worktrees`. Launch does not create it.
    pub worktrees: PathBuf,
    /// `root/control`: where `oxherd ctl` hands requests to the manager (feature 021).
    pub control: PathBuf,
    /// `control/requests`: one file per request, written by the client.
    pub requests: PathBuf,
    /// `control/responses`: one file per answer, written by the manager.
    pub responses: PathBuf,
    /// `root/main`: the main session's folder (feature 023, contracts/main-folder.md §1). Launch
    /// does not create it; a create of the main session does.
    pub main: PathBuf,
}

impl StateLocation {
    /// The one place that joins `state`, `worktrees`, `control`, and the file names onto `root`.
    pub fn new(root: PathBuf) -> Self {
        let dir = root.join("state");
        let control = root.join("control");
        Self {
            requests: control.join("requests"),
            responses: control.join("responses"),
            control,
            state_file: dir.join("state.json"),
            temp_file: dir.join("state.json.tmp"),
            lock_file: dir.join("oxherd.lock"),
            worktrees: root.join("worktrees"),
            main: root.join("main"),
            dir,
            root,
        }
    }
}

/// Make the oxherd folder, its state folder, and the control folders exist, be private, and be
/// usable (launch step 2).
///
/// Missing parents get default modes. A folder created here gets mode `0700`; an existing one
/// loses its group and other bits. Any failure is `StateDirUnusable` naming the folder that failed.
pub fn prepare_dir(location: &StateLocation) -> Result<(), LaunchError> {
    for path in [
        &location.root,
        &location.dir,
        &location.control,
        &location.requests,
        &location.responses,
    ] {
        prepare(path).map_err(|source| LaunchError::StateDirUnusable {
            path: path.clone(),
            source,
        })?;
    }
    Ok(())
}

pub(crate) fn prepare(dir: &Path) -> io::Result<()> {
    match fs::metadata(dir) {
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "exists and is not a directory",
            ));
        }
        Ok(meta) => {
            let mode = meta.permissions().mode();
            if mode & 0o077 != 0 {
                fs::set_permissions(dir, fs::Permissions::from_mode(mode & !0o077))?;
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = dir.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::DirBuilder::new().mode(0o700).create(dir)?;
            // The creation mode is filtered by the umask; make it exactly 0700.
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Err(err) => return Err(err),
    }
    access(dir, Access::WRITE_OK | Access::EXEC_OK).map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn location_names() {
        let loc = StateLocation::new(PathBuf::from("/h/.oxherd"));
        assert_eq!(loc.root, PathBuf::from("/h/.oxherd"));
        assert_eq!(loc.dir, PathBuf::from("/h/.oxherd/state"));
        assert_eq!(loc.state_file, PathBuf::from("/h/.oxherd/state/state.json"));
        assert_eq!(
            loc.temp_file,
            PathBuf::from("/h/.oxherd/state/state.json.tmp")
        );
        assert_eq!(loc.lock_file, PathBuf::from("/h/.oxherd/state/oxherd.lock"));
        assert_eq!(loc.worktrees, PathBuf::from("/h/.oxherd/worktrees"));
    }

    #[test]
    fn location_names_the_control_folders() {
        let loc = StateLocation::new(PathBuf::from("/h/.oxherd"));
        assert_eq!(loc.control, PathBuf::from("/h/.oxherd/control"));
        assert_eq!(loc.requests, PathBuf::from("/h/.oxherd/control/requests"));
        assert_eq!(loc.responses, PathBuf::from("/h/.oxherd/control/responses"));
    }

    #[test]
    fn prepare_creates_the_control_folders_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        prepare_dir(&loc).unwrap();
        for folder in [&loc.control, &loc.requests, &loc.responses] {
            assert!(folder.is_dir(), "{folder:?}");
            assert_eq!(mode_of(folder), 0o700, "{folder:?}");
        }
    }

    #[test]
    fn existing_wider_control_folders_become_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&loc.requests).unwrap();
        fs::create_dir_all(&loc.responses).unwrap();
        fs::set_permissions(&loc.control, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&loc.requests, fs::Permissions::from_mode(0o770)).unwrap();
        fs::set_permissions(&loc.responses, fs::Permissions::from_mode(0o707)).unwrap();
        prepare_dir(&loc).unwrap();
        for folder in [&loc.control, &loc.requests, &loc.responses] {
            assert_eq!(mode_of(folder), 0o700, "{folder:?}");
        }
    }

    #[test]
    fn existing_private_control_folders_are_kept_with_their_files() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        prepare_dir(&loc).unwrap();
        fs::write(loc.requests.join("a.json"), b"{}").unwrap();
        prepare_dir(&loc).unwrap();
        assert_eq!(fs::read(loc.requests.join("a.json")).unwrap(), b"{}");
    }

    #[test]
    fn a_control_folder_that_cannot_be_prepared_fails_naming_it() {
        for broken in ["control", "requests", "responses"] {
            let tmp = tempfile::tempdir().unwrap();
            let loc = StateLocation::new(tmp.path().join(".oxherd"));
            fs::create_dir_all(&loc.requests).unwrap();
            fs::create_dir_all(&loc.responses).unwrap();
            let path = match broken {
                "control" => &loc.control,
                "requests" => &loc.requests,
                _ => &loc.responses,
            };
            fs::remove_dir(path).ok();
            fs::remove_dir_all(path).ok();
            fs::write(path, b"x").unwrap();
            let err = prepare_dir(&loc).unwrap_err();
            assert!(
                matches!(&err, LaunchError::StateDirUnusable { path: failed, .. } if failed == path),
                "{broken}: {err:?}"
            );
        }
    }

    #[test]
    fn prepare_creates_root_and_state_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join("a/b/.oxherd"));
        prepare_dir(&loc).unwrap();
        assert!(loc.root.is_dir());
        assert!(loc.dir.is_dir());
        assert_eq!(mode_of(&loc.root), 0o700);
        assert_eq!(mode_of(&loc.dir), 0o700);
        assert!(!loc.worktrees.exists(), "worktrees is made by creation");
    }

    #[test]
    fn existing_0755_root_and_state_become_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&loc.dir).unwrap();
        fs::set_permissions(&loc.root, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&loc.dir, fs::Permissions::from_mode(0o750)).unwrap();
        prepare_dir(&loc).unwrap();
        assert_eq!(mode_of(&loc.root), 0o700);
        assert_eq!(mode_of(&loc.dir), 0o700);
    }

    #[test]
    fn existing_private_root_and_state_are_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&loc.dir).unwrap();
        fs::set_permissions(&loc.root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&loc.dir, fs::Permissions::from_mode(0o700)).unwrap();
        prepare_dir(&loc).unwrap();
        assert_eq!(mode_of(&loc.root), 0o700);
        assert_eq!(mode_of(&loc.dir), 0o700);
    }

    #[test]
    fn existing_worktrees_folder_keeps_its_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&loc.worktrees).unwrap();
        fs::set_permissions(&loc.worktrees, fs::Permissions::from_mode(0o755)).unwrap();
        prepare_dir(&loc).unwrap();
        assert_eq!(mode_of(&loc.worktrees), 0o755);
    }

    #[test]
    fn file_in_place_of_root_fails_naming_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(".oxherd");
        fs::write(&root, b"x").unwrap();
        let err = prepare_dir(&StateLocation::new(root.clone())).unwrap_err();
        assert!(
            matches!(&err, LaunchError::StateDirUnusable { path, .. } if *path == root),
            "{err:?}"
        );
    }

    #[test]
    fn file_in_place_of_state_fails_naming_state() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir(&loc.root).unwrap();
        fs::write(&loc.dir, b"x").unwrap();
        let err = prepare_dir(&loc).unwrap_err();
        assert!(
            matches!(&err, LaunchError::StateDirUnusable { path, .. } if *path == loc.dir),
            "{err:?}"
        );
    }

    #[test]
    fn file_in_place_of_parent_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("home");
        fs::write(&parent, b"x").unwrap();
        let err = prepare_dir(&StateLocation::new(parent.join(".oxherd"))).unwrap_err();
        assert!(
            matches!(err, LaunchError::StateDirUnusable { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn read_only_parent_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("ro");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
        // A user who bypasses permission checks (root) cannot produce this failure.
        let bypassed = fs::File::create(parent.join("probe")).is_ok();
        let result = prepare_dir(&StateLocation::new(parent.join(".oxherd")));
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        if bypassed {
            return;
        }
        assert!(
            matches!(result, Err(LaunchError::StateDirUnusable { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn unwritable_existing_root_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(".oxherd");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o500)).unwrap();
        let bypassed = fs::File::create(root.join("probe")).is_ok();
        let result = prepare_dir(&StateLocation::new(root.clone()));
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        if bypassed {
            return;
        }
        assert!(
            matches!(&result, Err(LaunchError::StateDirUnusable { path, .. }) if *path == root),
            "{result:?}"
        );
    }

    // ---- load classification ----

    use crate::clock::FixedClock;
    use crate::settings::{HeartbeatMinutes, SessionLimit, ThemeChoice};
    use crate::ui::keys::{Action, Key, KeyBindings};
    use std::time::{Duration, UNIX_EPOCH};

    /// The worktrees root of the launches of these tests.
    const WORKTREES: &str = "/home/dev/.oxherd/worktrees";

    fn load_bytes(bytes: &[u8]) -> LoadOutcome {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("state.json");
        fs::write(&file, bytes).unwrap();
        load(&file, Path::new(WORKTREES))
    }

    fn damaged_error(bytes: &[u8]) -> String {
        match load_bytes(bytes) {
            LoadOutcome::Damaged { error } => error,
            other => panic!("expected Damaged for {bytes:?}, got {other:?}"),
        }
    }

    #[test]
    fn an_absent_file_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            load(&tmp.path().join("state.json"), Path::new(WORKTREES)),
            LoadOutcome::Missing
        );
    }

    #[test]
    fn version_1_is_valid_and_unknown_fields_are_ignored() {
        let empty = SavedState {
            version: 1,
            ..SavedState::default()
        };
        assert_eq!(
            load_bytes(b"{\"version\": 1}"),
            LoadOutcome::Valid(empty.clone())
        );
        assert_eq!(
            load_bytes(b"{\"version\":1,\"projects\":[1,2],\"x\":{\"y\":null}}"),
            LoadOutcome::Valid(empty)
        );
    }

    #[test]
    fn a_newer_version_is_newer_whatever_else_the_file_holds() {
        assert_eq!(
            load_bytes(b"{\"version\":18}"),
            LoadOutcome::Newer { found: 18 }
        );
        assert_eq!(
            load_bytes(b"{\"version\":99,\"x\":1}"),
            LoadOutcome::Newer { found: 99 }
        );
        // Larger than `u32`: still newer.
        assert_eq!(
            load_bytes(b"{\"version\":4294967296}"),
            LoadOutcome::Newer {
                found: 4_294_967_296
            }
        );
    }

    #[test]
    fn damaged_inputs_carry_their_reason() {
        assert_eq!(damaged_error(b""), "the file is empty");
        assert_eq!(
            damaged_error(b"not json"),
            serde_json::from_slice::<serde_json::Value>(b"not json")
                .unwrap_err()
                .to_string()
        );
        assert_eq!(damaged_error(b"[]"), "the file does not hold a JSON object");
        assert_eq!(
            damaged_error(b"\"text\""),
            "the file does not hold a JSON object"
        );
        assert_eq!(damaged_error(b"{}"), "\"version\" is missing");
        assert_eq!(
            damaged_error(b"{\"version\":\"1\"}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(
            damaged_error(b"{\"version\":-1}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(
            damaged_error(b"{\"version\":1.5}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(damaged_error(b"{\"version\":0}"), "\"version\" is 0");
    }

    #[test]
    fn a_directory_or_unreadable_file_is_damaged_with_the_os_error() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("state.json");
        fs::create_dir(&file).unwrap();
        let expected = io::Error::from_raw_os_error(21).to_string();
        assert_eq!(
            load(&file, Path::new(WORKTREES)),
            LoadOutcome::Damaged { error: expected }
        );
    }

    #[test]
    fn the_temp_file_and_damaged_copies_are_never_read() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("state.json.tmp"), b"garbage").unwrap();
        fs::write(tmp.path().join("state.json.damaged-20260101T000000Z"), b"x").unwrap();
        assert_eq!(
            load(&tmp.path().join("state.json"), Path::new(WORKTREES)),
            LoadOutcome::Missing
        );
    }

    // ---- load_or_create ----

    const FIXED_TIMESTAMP: &str = "20261214T090807Z";

    /// contracts/state-store.md "Default".
    const DEFAULT_TEXT: &str = "{\n  \"version\": 17,\n  \"next_project_id\": 1,\n  \"projects\": [],\n  \"next_session_id\": 1,\n  \"sessions\": [],\n  \"main_session\": null,\n  \"settings\": {\n    \"theme\": \"system\",\n    \"mouse_enabled\": true,\n    \"bell_enabled\": true,\n    \"animation\": true,\n    \"default_tool\": null,\n    \"default_isolation\": true,\n    \"session_limit\": 10,\n    \"main_session\": true,\n    \"main_events\": true,\n    \"heartbeat_minutes\": 15,\n    \"key_bindings\": {\n      \"add_project\": [\n        \"a\"\n      ],\n      \"attach\": [\n        \"Enter\"\n      ],\n      \"delete\": [\n        \"X\"\n      ],\n      \"detach\": [\n        \"Ctrl+]\"\n      ],\n      \"diagnostics\": [\n        \"i\"\n      ],\n      \"fold\": [\n        \"f\"\n      ],\n      \"help\": [\n        \"?\"\n      ],\n      \"move_down\": [\n        \"Down\",\n        \"j\"\n      ],\n      \"move_up\": [\n        \"Up\",\n        \"k\"\n      ],\n      \"new_session\": [\n        \"n\"\n      ],\n      \"next_session\": [\n        \"Alt+.\"\n      ],\n      \"next_waiting\": [\n        \"w\"\n      ],\n      \"previous_session\": [\n        \"Alt+,\"\n      ],\n      \"quick_prompt\": [\n        \"p\"\n      ],\n      \"quit\": [\n        \"q\"\n      ],\n      \"rename\": [\n        \"r\"\n      ],\n      \"settings\": [\n        \"s\"\n      ],\n      \"stop\": [\n        \"S\"\n      ]\n    }\n  }\n}\n";

    fn clock() -> FixedClock {
        FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287))
    }

    fn location(tmp: &tempfile::TempDir) -> StateLocation {
        let location = StateLocation::new(tmp.path().join("oxherd"));
        prepare_dir(&location).unwrap();
        location
    }

    fn copy_name(suffix: &str) -> String {
        format!("state.json.damaged-{FIXED_TIMESTAMP}{suffix}")
    }

    #[test]
    fn a_missing_file_is_created_with_the_default_state_and_mode_0600() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.state, SavedState::default());
        assert_eq!(loaded.damaged, None);
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
        assert_eq!(mode_of(&location.state_file), 0o600);
        assert!(!location.temp_file.exists());
    }

    #[test]
    fn a_valid_file_is_not_touched() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":1,\"x\":2}").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":1,\"x\":2}"
        );
    }

    #[test]
    fn a_damaged_file_is_renamed_aside_and_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"not json").unwrap();
        fs::set_permissions(&location.state_file, fs::Permissions::from_mode(0o640)).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        let copy = location.dir.join(copy_name(""));
        let damaged = loaded.damaged.unwrap();
        assert_eq!(damaged.path, copy);
        assert!(damaged.error.contains("expected"), "{}", damaged.error);
        assert_eq!(fs::read(&copy).unwrap(), b"not json");
        // The copy keeps the mode it had; the replacement is private.
        assert_eq!(mode_of(&copy), 0o640);
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
        assert_eq!(mode_of(&location.state_file), 0o600);
    }

    #[test]
    fn taken_damaged_names_are_skipped_never_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(location.dir.join(copy_name("")), b"first").unwrap();
        fs::write(location.dir.join(copy_name("-2")), b"second").unwrap();
        fs::write(&location.state_file, b"[]").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(
            loaded.damaged.unwrap().path,
            location.dir.join(copy_name("-3"))
        );
        assert_eq!(
            fs::read(location.dir.join(copy_name(""))).unwrap(),
            b"first"
        );
        assert_eq!(
            fs::read(location.dir.join(copy_name("-2"))).unwrap(),
            b"second"
        );
        assert_eq!(fs::read(location.dir.join(copy_name("-3"))).unwrap(), b"[]");
    }

    #[test]
    fn a_dangling_symlink_counts_as_a_taken_name() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        std::os::unix::fs::symlink("/nonexistent/target", location.dir.join(copy_name("")))
            .unwrap();
        fs::write(&location.state_file, b"[]").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(
            loaded.damaged.unwrap().path,
            location.dir.join(copy_name("-2"))
        );
    }

    #[test]
    fn a_newer_file_fails_launch_and_stays_exactly_as_it_was() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":18,\"x\":1}").unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::StateFromNewerVersion { path, found: 18, supported: 17 }
                    if *path == location.state_file
            ),
            "{err:?}"
        );
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":18,\"x\":1}"
        );
        let names: Vec<_> = fs::read_dir(&location.dir).unwrap().collect();
        assert_eq!(names.len(), 1, "{names:?}");
    }

    #[test]
    fn a_failed_write_is_state_unusable() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        // A directory where the temp file goes: removing it as a file fails.
        fs::create_dir(&location.temp_file).unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(
            matches!(&err, LaunchError::StateUnusable { path, .. } if *path == location.state_file),
            "{err:?}"
        );
    }

    #[test]
    fn a_failed_write_after_the_rename_keeps_the_damaged_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"not json").unwrap();
        fs::create_dir(&location.temp_file).unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(matches!(err, LaunchError::StateUnusable { .. }), "{err:?}");
        assert_eq!(
            fs::read(location.dir.join(copy_name(""))).unwrap(),
            b"not json"
        );
    }

    #[test]
    fn a_failed_rename_leaves_the_file_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"not json").unwrap();

        let err = load_or_create_with(&location, &clock(), |_, _| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::StateUnusable { path, source }
                    if *path == location.state_file
                        && source.kind() == io::ErrorKind::PermissionDenied
            ),
            "{err:?}"
        );
        assert_eq!(fs::read(&location.state_file).unwrap(), b"not json");
        // No damaged copy, no default file, no temp file: only the state file is there.
        let names: Vec<_> = fs::read_dir(&location.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["state.json"]);
    }

    // ---- version 2 ----

    fn stored(id: u64, name: &str, path: &str, repository: bool, folded: bool) -> StoredProject {
        StoredProject {
            id,
            name: name.to_string(),
            path: path.to_string(),
            repository,
            folded,
        }
    }

    /// A version-2 file: no session fields.
    fn state_text(next: u64, projects: &[StoredProject]) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "version": 2,
            "next_project_id": next,
            "projects": projects,
        }))
        .unwrap()
    }

    fn two_projects() -> Vec<StoredProject> {
        vec![
            stored(1, "api", "/home/dev/code/api", true, false),
            stored(2, "notes", "/home/dev/notes", false, true),
        ]
    }

    #[test]
    fn a_valid_version_2_file_loads_with_its_projects() {
        let text = state_text(3, &two_projects());
        assert_eq!(
            load_bytes(text.as_bytes()),
            LoadOutcome::Valid(SavedState {
                version: 2,
                next_project_id: 3,
                projects: two_projects(),
                next_session_id: 1,
                sessions: Vec::new(),
                main_session: None,
                settings: StoredSettings::default(),
            })
        );
    }

    #[test]
    fn version_2_unknown_fields_are_ignored_and_not_written_back() {
        let text = r#"{"version":2,"next_project_id":2,"extra":1,"projects":[
            {"id":1,"name":"api","path":"/a","repository":true,"folded":false,"color":"red"}]}"#;
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        let written = serde_json::to_string(&state).unwrap();
        assert!(
            !written.contains("extra") && !written.contains("color"),
            "{written}"
        );
    }

    #[test]
    fn the_default_and_pretty_output_match_the_contract_field_order() {
        let text = serde_json::to_string_pretty(&SavedState::default()).unwrap();
        assert_eq!(text + "\n", DEFAULT_TEXT);
        let text = serde_json::to_string_pretty(&SavedState {
            version: 3,
            next_project_id: 3,
            projects: two_projects(),
            next_session_id: 2,
            sessions: vec![stored_session(1, 1, "fix-login")],
            main_session: None,
            settings: StoredSettings::default(),
        })
        .unwrap();
        let order: Vec<usize> = [
            "\"version\"",
            "\"next_project_id\"",
            "\"projects\"",
            "\"id\"",
            "\"name\"",
            "\"path\"",
            "\"repository\"",
            "\"folded\"",
            "\"next_session_id\"",
            "\"sessions\"",
            "\"id\": 1,\n      \"project_id\"",
            "\"project_id\"",
            "\"name\": \"fix-login\"",
            "\"tool\"",
            "\"isolated\"",
            "\"handle\"",
            "\"status\"",
            "\"created_at\"",
        ]
        .iter()
        .map(|key| text.find(key).unwrap())
        .collect();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }

    #[test]
    fn a_version_2_body_that_does_not_deserialize_is_damaged_with_the_serde_error() {
        assert_eq!(
            damaged_error(b"{\"version\":2,\"next_project_id\":1}"),
            "missing field `projects`"
        );
        assert_eq!(
            damaged_error(b"{\"version\":2,\"projects\":[]}"),
            "missing field `next_project_id`"
        );
        assert!(
            damaged_error(
                br#"{"version":2,"next_project_id":2,"projects":[{"id":"1","name":"a","path":"/a","repository":true,"folded":false}]}"#
            )
            .starts_with("invalid type: string \"1\"")
        );
    }

    #[test]
    fn every_broken_rule_is_damaged_with_its_exact_reason() {
        let long = "x".repeat(256);
        let cases: Vec<(String, &str)> = vec![
            (state_text(0, &[]), "\"next_project_id\" is 0"),
            (
                state_text(2, &[stored(0, "a", "/a", true, false)]),
                "projects[0]: \"id\" is 0",
            ),
            (
                state_text(3, &[stored(5, "a", "/a", true, false)]),
                "projects[0]: \"id\" 5 is not below \"next_project_id\" 3",
            ),
            (
                state_text(
                    3,
                    &[
                        stored(1, "a", "/a", true, false),
                        stored(1, "b", "/b", true, false),
                    ],
                ),
                "projects[1]: \"id\" 1 duplicates projects[0]",
            ),
            (
                state_text(2, &[stored(1, "a", "rel/a", true, false)]),
                "projects[0]: \"path\" is not absolute: rel/a",
            ),
            (
                state_text(
                    3,
                    &[
                        stored(1, "a", "/tmp/x/api", true, false),
                        stored(2, "b", "/tmp/x/API", true, false),
                    ],
                ),
                "projects[1]: \"path\" duplicates projects[0] (/tmp/x/api)",
            ),
            (
                state_text(2, &[stored(1, "", "/a", true, false)]),
                "projects[0]: \"name\" is empty",
            ),
            (
                state_text(2, &[stored(1, "  ", "/a", true, false)]),
                "projects[0]: \"name\" is empty",
            ),
            (
                state_text(2, &[stored(1, "a\u{0}b", "/a", true, false)]),
                "projects[0]: \"name\" contains control characters",
            ),
            (
                state_text(2, &[stored(1, &long, "/a", true, false)]),
                "projects[0]: \"name\" is longer than 255 characters",
            ),
            (
                state_text(2, &[stored(1, " a", "/a", true, false)]),
                "projects[0]: \"name\" has surrounding whitespace",
            ),
        ];
        for (text, reason) in cases {
            assert_eq!(damaged_error(text.as_bytes()), reason);
        }
    }

    #[test]
    fn the_first_broken_rule_in_array_order_is_reported() {
        // Entry 1 has a bad name and entry 2 a duplicate id: entry 1 comes first.
        let text = state_text(
            4,
            &[
                stored(1, "a", "/a", true, false),
                stored(2, "", "/b", true, false),
                stored(1, "c", "/c", true, false),
            ],
        );
        assert_eq!(
            damaged_error(text.as_bytes()),
            "projects[1]: \"name\" is empty"
        );
    }

    #[test]
    fn a_name_of_255_wide_characters_is_valid() {
        let name = "日".repeat(255);
        let text = state_text(2, &[stored(1, &name, "/a", true, false)]);
        assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
    }

    #[test]
    fn saved_state_and_project_list_convert_both_ways_without_loss() {
        let state = SavedState {
            version: 5,
            next_project_id: 7,
            projects: two_projects(),
            next_session_id: 5,
            sessions: vec![
                stored_session(1, 1, "fix-login"),
                StoredSession {
                    status: "exited".to_string(),
                    status_since: Some(1_797_239_300),
                    ..stored_session(4, 2, "Notes-1")
                },
            ],
            main_session: None,
            settings: StoredSettings::default(),
        };
        let list = ProjectList::from(&state);
        assert_eq!(list.next_id, 7);
        assert_eq!(list.projects[1].id, ProjectId(2));
        assert_eq!(list.projects[1].name, "notes");
        assert!(list.projects[1].folded);
        let sessions = SessionList::from(&state);
        assert_eq!(sessions.next_id, 5);
        assert_eq!(sessions.sessions[1].id, SessionId(4));
        assert_eq!(sessions.sessions[1].project, ProjectId(2));
        assert_eq!(sessions.sessions[1].name, "Notes-1");
        assert_eq!(sessions.sessions[1].handle, Handle::of(SessionId(4)));
        assert_eq!(sessions.sessions[1].status, SessionStatus::Exited);
        assert_eq!(sessions.sessions[1].status_since, Some(1_797_239_300));
        assert_eq!(sessions.sessions[0].status_since, None);
        assert_eq!(
            SavedState::from((&list, &sessions, &Settings::default())),
            SavedState {
                version: 17,
                ..state
            }
        );
    }

    #[test]
    fn empty_lists_convert_to_the_default_state() {
        assert_eq!(
            SavedState::from((
                &ProjectList::default(),
                &SessionList::default(),
                &Settings::default()
            )),
            SavedState::default()
        );
    }

    #[test]
    fn a_write_carries_the_current_version_whatever_version_was_read() {
        let loaded = SavedState {
            version: 1,
            ..SavedState::default()
        };
        let written = SavedState::from((
            &ProjectList::from(&loaded),
            &SessionList::from(&loaded),
            &Settings::default(),
        ));
        assert_eq!(written.version, 17);
    }

    // ---- version 3 ----

    fn stored_session(id: u64, project_id: u64, name: &str) -> StoredSession {
        StoredSession {
            id,
            project_id,
            name: name.to_string(),
            tool: "claude".to_string(),
            isolated: false,
            workspace: None,
            handle: format!("oxherd-{id}"),
            status: "working".to_string(),
            status_since: None,
            created_at: 1_797_239_287,
            pending_prompt: None,
        }
    }

    /// A version-3 file over the two projects of `two_projects`: its sessions have no `workspace`
    /// and no `status_since` field.
    fn state_text_v3(next_session_id: u64, sessions: Vec<StoredSession>) -> String {
        let mut value = serde_json::to_value(SavedState {
            version: 3,
            next_project_id: 3,
            projects: two_projects(),
            next_session_id,
            sessions,
            main_session: None,
            settings: StoredSettings::default(),
        })
        .unwrap();
        for session in value["sessions"].as_array_mut().unwrap() {
            session.as_object_mut().unwrap().remove("workspace");
            session.as_object_mut().unwrap().remove("status_since");
        }
        serde_json::to_string_pretty(&value).unwrap()
    }

    #[test]
    fn a_valid_version_3_file_loads_with_its_sessions() {
        let sessions = vec![
            stored_session(1, 1, "fix-login"),
            StoredSession {
                status: "exited".to_string(),
                ..stored_session(2, 2, "A")
            },
        ];
        let text = state_text_v3(3, sessions.clone());
        assert_eq!(
            load_bytes(text.as_bytes()),
            LoadOutcome::Valid(SavedState {
                version: 3,
                next_project_id: 3,
                projects: two_projects(),
                next_session_id: 3,
                sessions,
                main_session: None,
                settings: StoredSettings::default(),
            })
        );
    }

    #[test]
    fn a_session_name_may_repeat_in_another_project() {
        let text = state_text_v3(
            3,
            vec![stored_session(1, 1, "same"), stored_session(2, 2, "same")],
        );
        assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
    }

    #[test]
    fn a_forty_character_name_is_valid() {
        let text = state_text_v3(2, vec![stored_session(1, 1, &"a".repeat(40))]);
        assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
    }

    #[test]
    fn version_3_unknown_fields_are_ignored_and_not_written_back() {
        let text = r#"{"version":3,"next_project_id":2,"extra":1,"projects":[
            {"id":1,"name":"api","path":"/a","repository":true,"folded":false}],
            "next_session_id":2,"sessions":[{"id":1,"project_id":1,"name":"a","tool":"claude",
            "isolated":false,"handle":"oxherd-1","status":"working","created_at":5,"pane":7}]}"#;
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        let written = serde_json::to_string(&state).unwrap();
        assert!(
            !written.contains("extra") && !written.contains("pane"),
            "{written}"
        );
    }

    #[test]
    fn a_version_2_sessions_field_is_ignored() {
        let text = r#"{"version":2,"next_project_id":2,"projects":[
            {"id":1,"name":"api","path":"/a","repository":true,"folded":false}],
            "sessions":[{"id":1}]}"#;
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state.version, 2);
        assert_eq!(SessionList::from(&state), SessionList::default());
    }

    #[test]
    fn a_version_3_body_that_does_not_deserialize_is_damaged_with_the_serde_error() {
        assert_eq!(
            damaged_error(br#"{"version":3,"next_project_id":1,"projects":[],"sessions":[]}"#),
            "missing field `next_session_id`"
        );
        assert_eq!(
            damaged_error(
                br#"{"version":3,"next_project_id":1,"projects":[],"next_session_id":1}"#
            ),
            "missing field `sessions`"
        );
        assert_eq!(
            damaged_error(
                br#"{"version":3,"next_project_id":2,"projects":[{"id":1,"name":"a","path":"/a","repository":true,"folded":false}],"next_session_id":2,"sessions":[{"id":1,"project_id":1,"name":"a","tool":"claude","isolated":false,"handle":"oxherd-1","status":"working"}]}"#
            ),
            "missing field `created_at`"
        );
        assert!(
            damaged_error(
                br#"{"version":3,"next_project_id":1,"projects":[],"next_session_id":"1","sessions":[]}"#
            )
            .starts_with("invalid type: string \"1\"")
        );
    }

    #[test]
    fn a_version_3_file_with_a_broken_project_rule_reports_the_project_reason_first() {
        let text = serde_json::to_string_pretty(&SavedState {
            version: 3,
            next_project_id: 0,
            projects: Vec::new(),
            next_session_id: 0,
            sessions: Vec::new(),
            main_session: None,
            settings: StoredSettings::default(),
        })
        .unwrap();
        assert_eq!(damaged_error(text.as_bytes()), "\"next_project_id\" is 0");
    }

    #[test]
    fn every_broken_session_rule_is_damaged_with_its_exact_reason() {
        let ok = |id, project, name: &str| stored_session(id, project, name);
        let with = |change: &dyn Fn(&mut StoredSession)| {
            let mut session = ok(1, 1, "a");
            change(&mut session);
            state_text_v3(2, vec![session])
        };
        let cases: Vec<(String, String)> = vec![
            (
                state_text_v3(0, Vec::new()),
                "\"next_session_id\" is 0".to_string(),
            ),
            (
                state_text_v3(2, vec![ok(0, 1, "a")]),
                "sessions[0]: \"id\" is 0".to_string(),
            ),
            (
                state_text_v3(3, vec![ok(5, 1, "a")]),
                "sessions[0]: \"id\" 5 is not below \"next_session_id\" 3".to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, "a")]).replace("\"next_session_id\": 2", "\"next_session_id\": 1"),
                "sessions[0]: \"id\" 1 is not below \"next_session_id\" 1".to_string(),
            ),
            (
                state_text_v3(3, vec![ok(1, 1, "a"), ok(1, 2, "b")]),
                "sessions[1]: \"id\" 1 is used twice".to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 9, "a")]),
                "sessions[0]: \"project_id\" 9 is not a registered project".to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, "")]),
                "sessions[0]: \"name\" is invalid: Name is required.".to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, &"a".repeat(41))]),
                "sessions[0]: \"name\" is invalid: Name must be at most 40 characters."
                    .to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, "a_b")]),
                "sessions[0]: \"name\" is invalid: Name may contain only letters, digits, and hyphens."
                    .to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, " a")]),
                "sessions[0]: \"name\" is invalid: Name may contain only letters, digits, and hyphens."
                    .to_string(),
            ),
            (
                state_text_v3(2, vec![ok(1, 1, "-a")]),
                "sessions[0]: \"name\" is invalid: Name must start with a letter or a digit."
                    .to_string(),
            ),
            (
                state_text_v3(3, vec![ok(1, 1, "Fix"), ok(2, 1, "fix")]),
                "sessions[1]: \"name\" \"fix\" is used twice in project 1 (names ignore letter case)"
                    .to_string(),
            ),
            (
                with(&|s| s.tool = "antigravity".to_string()),
                "sessions[0]: \"tool\" \"antigravity\" is not a supported tool".to_string(),
            ),
            (
                with(&|s| s.isolated = true),
                "sessions[0]: \"isolated\" is true, which this version does not support"
                    .to_string(),
            ),
            (
                with(&|s| s.handle = "oxherd-2".to_string()),
                "sessions[0]: \"handle\" \"oxherd-2\" is not \"oxherd-1\"".to_string(),
            ),
            (
                with(&|s| s.handle = "fix-login".to_string()),
                "sessions[0]: \"handle\" \"fix-login\" is not \"oxherd-1\"".to_string(),
            ),
            (
                with(&|s| s.status = "paused".to_string()),
                "sessions[0]: \"status\" \"paused\" is not \"starting\", \"working\", \"waiting\", \"idle\" or \"exited\"".to_string(),
            ),
        ];
        for (text, reason) in cases {
            assert_eq!(damaged_error(text.as_bytes()), reason);
        }
    }

    #[test]
    fn the_first_broken_session_rule_in_array_order_is_reported() {
        // Entry 1 has a bad name and entry 2 a duplicate id: entry 1 comes first. Within one
        // entry the id rules come before the name rules.
        let text = state_text_v3(
            4,
            vec![
                stored_session(1, 1, "a"),
                stored_session(2, 1, "-b"),
                stored_session(1, 1, "c"),
            ],
        );
        assert_eq!(
            damaged_error(text.as_bytes()),
            "sessions[1]: \"name\" is invalid: Name must start with a letter or a digit."
        );
        let text = state_text_v3(
            4,
            vec![
                stored_session(1, 1, "a"),
                StoredSession {
                    handle: "bad".to_string(),
                    ..stored_session(2, 9, "b")
                },
            ],
        );
        assert_eq!(
            damaged_error(text.as_bytes()),
            "sessions[1]: \"project_id\" 9 is not a registered project"
        );
    }

    #[test]
    fn a_version_3_file_is_valid_not_rewritten_at_load() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = state_text_v3(2, vec![stored_session(1, 1, "fix-login")]);
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(SessionList::from(&loaded.state).sessions.len(), 1);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn a_version_2_file_is_valid_not_rewritten_and_has_no_sessions() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = state_text(3, &two_projects());
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        let sessions = SessionList::from(&loaded.state);
        assert!(sessions.sessions.is_empty());
        assert_eq!(sessions.next_id, 1);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn a_version_1_file_is_valid_not_rewritten_and_not_damaged() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":1,\"projects\":[1,2]}").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(ProjectList::from(&loaded.state), ProjectList::default());
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":1,\"projects\":[1,2]}"
        );
        assert_eq!(SessionList::from(&loaded.state), SessionList::default());
    }

    // ---- version 4 ----

    const BASE: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";

    /// An isolated session of project 1 (`/home/dev/code/api`) with its derived workspace.
    fn isolated_session(id: u64, name: &str) -> StoredSession {
        StoredSession {
            isolated: true,
            workspace: Some(StoredWorkspace {
                path: format!("/home/dev/code/api-oxherd/{name}"),
                branch: format!("oxherd/{name}"),
                base: BASE.to_string(),
                removed: false,
            }),
            ..stored_session(id, 1, name)
        }
    }

    fn state_v4(next_session_id: u64, sessions: Vec<StoredSession>) -> SavedState {
        SavedState {
            version: 4,
            next_project_id: 3,
            projects: two_projects(),
            next_session_id,
            sessions,
            main_session: None,
            settings: StoredSettings::default(),
        }
    }

    /// A version-4 file: its sessions have no `status_since` field.
    fn state_text_v4(next_session_id: u64, sessions: Vec<StoredSession>) -> String {
        let mut value = serde_json::to_value(state_v4(next_session_id, sessions)).unwrap();
        for session in value["sessions"].as_array_mut().unwrap() {
            session.as_object_mut().unwrap().remove("status_since");
        }
        serde_json::to_string_pretty(&value).unwrap()
    }

    fn state_v5(next_session_id: u64, sessions: Vec<StoredSession>) -> SavedState {
        SavedState {
            version: 5,
            ..state_v4(next_session_id, sessions)
        }
    }

    fn state_text_v5(next_session_id: u64, sessions: Vec<StoredSession>) -> String {
        serde_json::to_string_pretty(&state_v5(next_session_id, sessions)).unwrap()
    }

    #[test]
    fn a_version_3_or_4_file_loads_with_a_null_status_since() {
        let with_since = |version: u32| {
            let text = match version {
                3 => state_text_v3(2, vec![stored_session(1, 1, "a")]),
                _ => state_text_v4(2, vec![stored_session(1, 1, "a")]),
            };
            assert!(!text.contains("status_since"));
            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid");
            };
            state
        };
        for version in [3, 4] {
            let state = with_since(version);
            assert_eq!(state.version, version);
            assert_eq!(state.sessions[0].status_since, None);
            assert_eq!(SessionList::from(&state).sessions[0].status_since, None);
        }
    }

    #[test]
    fn a_version_5_file_round_trips_status_since_including_null() {
        let sessions = vec![
            StoredSession {
                status_since: Some(1_797_239_300),
                ..stored_session(1, 1, "a")
            },
            stored_session(2, 1, "b"),
        ];
        let text = state_text_v5(3, sessions);
        assert!(text.contains("\"status_since\": 1797239300"));
        assert!(text.contains("\"status_since\": null"));
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state.version, 5);
        let list = SessionList::from(&state);
        assert_eq!(list.sessions[0].status_since, Some(1_797_239_300));
        assert_eq!(list.sessions[1].status_since, None);
        assert_eq!(
            SavedState::from((&ProjectList::from(&state), &list, &Settings::default())),
            SavedState {
                version: 17,
                ..state
            }
        );
    }

    #[test]
    fn every_stored_status_is_valid_in_every_version_from_3() {
        for status in ["starting", "working", "waiting", "idle", "exited"] {
            let session = StoredSession {
                status: status.to_string(),
                ..stored_session(1, 1, "a")
            };
            for text in [
                state_text_v3(2, vec![session.clone()]),
                state_text_v4(2, vec![session.clone()]),
                state_text_v5(2, vec![session.clone()]),
            ] {
                let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                    panic!("{status}: expected Valid");
                };
                assert_eq!(state.sessions[0].status, status);
            }
        }
    }

    #[test]
    fn a_version_5_session_needs_status_since_of_an_unsigned_integer_or_null() {
        let text = state_text_v5(2, vec![stored_session(1, 1, "a")]);
        let missing = text.replace("      \"status_since\": null,\n", "");
        assert_ne!(missing, text);
        assert!(damaged_error(missing.as_bytes()).starts_with("missing field `status_since`"));
        let wrong = text.replace("\"status_since\": null", "\"status_since\": \"5\"");
        assert!(
            damaged_error(wrong.as_bytes()).starts_with("invalid type: string \"5\", expected u64")
        );
    }

    #[test]
    fn a_valid_version_4_file_with_an_isolated_session_loads_and_round_trips() {
        let sessions = vec![
            stored_session(1, 2, "notes"),
            isolated_session(2, "fix-login"),
        ];
        let text = state_text_v4(3, sessions);
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state, state_v4(3, state.sessions.clone()));
        let list = SessionList::from(&state);
        let workspace = list.sessions[1].workspace.clone().unwrap();
        assert!(list.sessions[1].isolated);
        assert_eq!(
            workspace.path,
            PathBuf::from("/home/dev/code/api-oxherd/fix-login")
        );
        assert_eq!(workspace.branch, "oxherd/fix-login");
        assert_eq!(workspace.base.as_str(), BASE);
        assert!(!workspace.removed);
        assert_eq!(list.sessions[0].workspace, None);
        // A write is always the current version, with `status_since` null.
        let written = SavedState::from((&ProjectList::from(&state), &list, &Settings::default()));
        assert_eq!(
            written,
            SavedState {
                version: 17,
                ..state_v5(3, state.sessions.clone())
            }
        );
    }

    #[test]
    fn a_removed_workspace_is_valid_and_keeps_its_flag() {
        let mut session = isolated_session(1, "fix");
        session.workspace.as_mut().unwrap().removed = true;
        let text = state_text_v4(2, vec![session]);
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert!(
            SessionList::from(&state).sessions[0]
                .workspace
                .as_ref()
                .unwrap()
                .removed
        );
    }

    #[test]
    fn a_sha_256_base_is_valid() {
        let mut session = isolated_session(1, "fix");
        session.workspace.as_mut().unwrap().base = "ab".repeat(32);
        let text = state_text_v4(2, vec![session]);
        assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
    }

    #[test]
    fn every_workspace_rule_is_damaged_with_its_exact_reason() {
        let with = |change: &dyn Fn(&mut StoredSession)| {
            let mut session = isolated_session(1, "fix");
            change(&mut session);
            state_text_v4(2, vec![session])
        };
        let cases: Vec<(String, String)> = vec![
            (
                with(&|s| s.workspace = None),
                "sessions[0]: \"isolated\" is true but \"workspace\" is null".to_string(),
            ),
            (
                with(&|s| s.isolated = false),
                "sessions[0]: \"isolated\" is false but \"workspace\" is set".to_string(),
            ),
            (
                with(&|s| s.workspace.as_mut().unwrap().path = "/elsewhere/fix".to_string()),
                "sessions[0]: \"workspace\" (path \"/elsewhere/fix\", branch \"oxherd/fix\") matches neither the current nor the earlier layout"
                    .to_string(),
            ),
            (
                with(&|s| s.workspace.as_mut().unwrap().branch = "oxherd/Fix".to_string()),
                "sessions[0]: \"workspace\" (path \"/home/dev/code/api-oxherd/fix\", branch \"oxherd/Fix\") matches neither the current nor the earlier layout"
                    .to_string(),
            ),
            (
                with(&|s| s.workspace.as_mut().unwrap().base = "ABCDEF".to_string()),
                "sessions[0]: \"workspace.base\" \"ABCDEF\" is not a full hexadecimal commit id"
                    .to_string(),
            ),
        ];
        for (text, reason) in cases {
            assert_eq!(damaged_error(text.as_bytes()), reason);
        }
    }

    #[test]
    fn the_workspace_path_is_derived_from_the_project_of_the_session_and_the_typed_name() {
        let mut session = isolated_session(1, "Fix");
        session.project_id = 2;
        let text = state_text_v4(2, vec![session]);
        assert_eq!(
            damaged_error(text.as_bytes()),
            "sessions[0]: \"workspace\" (path \"/home/dev/code/api-oxherd/Fix\", branch \"oxherd/Fix\") matches neither the current nor the earlier layout"
        );
    }

    /// An isolated session of project 1 (`/home/dev/code/api`, hash `46dad666`) in the current
    /// layout.
    fn current_session(id: u64, name: &str) -> StoredSession {
        StoredSession {
            workspace: Some(StoredWorkspace {
                path: format!("{WORKTREES}/api-46dad666/{name}"),
                branch: format!("oxherd/{name}-46dad666"),
                base: BASE.to_string(),
                removed: false,
            }),
            ..isolated_session(id, name)
        }
    }

    // data-model.md `Workspace.path` and `Workspace.branch`; contracts/state-store.md §2.
    #[test]
    fn workspace_record_accepts_current_and_earlier_layouts() {
        let sessions = vec![
            current_session(1, "fix-login"),
            isolated_session(2, "fix-login-old"),
        ];
        for text in [
            state_text_v4(3, sessions.clone()),
            state_text_v5(3, sessions.clone()),
        ] {
            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid");
            };
            assert_eq!(state.sessions, sessions);
        }
    }

    #[test]
    fn mixed_or_foreign_workspace_record_is_damaged() {
        let reason = |path: &str, branch: &str| {
            format!(
                "sessions[0]: \"workspace\" (path \"{path}\", branch \"{branch}\") matches neither the current nor the earlier layout"
            )
        };
        let current_path = format!("{WORKTREES}/api-46dad666/fix");
        let cases = [
            // An earlier path with the current branch, and the other way round.
            ("/home/dev/code/api-oxherd/fix", "oxherd/fix-46dad666"),
            (current_path.as_str(), "oxherd/fix"),
            // A branch of another name or another hash.
            (current_path.as_str(), "oxherd/other-46dad666"),
            (current_path.as_str(), "oxherd/fix-70467eff"),
            // The current layout under another `HOME` text.
            (
                "/home/link/.oxherd/worktrees/api-46dad666/fix",
                "oxherd/fix-46dad666",
            ),
        ];
        for (path, branch) in cases {
            let mut session = isolated_session(1, "fix");
            let workspace = session.workspace.as_mut().unwrap();
            workspace.path = path.to_string();
            workspace.branch = branch.to_string();
            assert_eq!(
                damaged_error(state_text_v4(2, vec![session]).as_bytes()),
                reason(path, branch)
            );
        }
    }

    #[test]
    fn the_workspace_rules_come_after_tool_and_before_handle() {
        let mut bad_tool = isolated_session(1, "fix");
        bad_tool.tool = "vim".to_string();
        bad_tool.workspace = None;
        assert_eq!(
            damaged_error(state_text_v4(2, vec![bad_tool]).as_bytes()),
            "sessions[0]: \"tool\" \"vim\" is not a supported tool"
        );
        let mut bad_handle = isolated_session(1, "fix");
        bad_handle.handle = "x".to_string();
        bad_handle.workspace = None;
        assert_eq!(
            damaged_error(state_text_v4(2, vec![bad_handle]).as_bytes()),
            "sessions[0]: \"isolated\" is true but \"workspace\" is null"
        );
    }

    #[test]
    fn a_version_4_session_without_the_workspace_field_does_not_deserialize() {
        let mut value: serde_json::Value =
            serde_json::from_str(&state_text_v4(2, vec![stored_session(1, 1, "a")])).unwrap();
        value["sessions"][0]
            .as_object_mut()
            .unwrap()
            .remove("workspace");
        assert_eq!(
            damaged_error(value.to_string().as_bytes()),
            "missing field `workspace`"
        );
    }

    #[test]
    fn a_workspace_with_a_missing_field_is_damaged_with_the_serde_error() {
        let mut value: serde_json::Value =
            serde_json::from_str(&state_text_v4(2, vec![isolated_session(1, "fix")])).unwrap();
        value["sessions"][0]["workspace"]
            .as_object_mut()
            .unwrap()
            .remove("removed");
        assert_eq!(
            damaged_error(value.to_string().as_bytes()),
            "missing field `removed`"
        );
    }

    #[test]
    fn a_valid_version_3_file_loads_with_no_workspaces_and_keeps_its_version() {
        let text = state_text_v3(
            3,
            vec![stored_session(1, 1, "a"), stored_session(2, 2, "b")],
        );
        assert!(!text.contains("workspace"));
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state.version, 3);
        assert!(
            state
                .sessions
                .iter()
                .all(|s| !s.isolated && s.workspace.is_none())
        );
        assert!(
            SessionList::from(&state)
                .sessions
                .iter()
                .all(|s| s.workspace.is_none())
        );
    }

    #[test]
    fn a_version_3_file_ignores_a_workspace_field_and_still_refuses_an_isolated_session() {
        let mut value: serde_json::Value =
            serde_json::from_str(&state_text_v3(2, vec![stored_session(1, 1, "a")])).unwrap();
        value["sessions"][0]["workspace"] = serde_json::json!({"path": "/x"});
        let LoadOutcome::Valid(state) = load_bytes(value.to_string().as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state.sessions[0].workspace, None);

        let isolated = StoredSession {
            isolated: true,
            ..stored_session(1, 1, "a")
        };
        assert_eq!(
            damaged_error(state_text_v3(2, vec![isolated]).as_bytes()),
            "sessions[0]: \"isolated\" is true, which this version does not support"
        );
    }

    #[test]
    fn unknown_fields_of_a_session_and_a_workspace_are_ignored_and_not_written_back() {
        let mut value: serde_json::Value =
            serde_json::from_str(&state_text_v4(2, vec![isolated_session(1, "fix")])).unwrap();
        value["sessions"][0]["future"] = serde_json::json!(1);
        value["sessions"][0]["workspace"]["future"] = serde_json::json!(2);
        let LoadOutcome::Valid(state) = load_bytes(value.to_string().as_bytes()) else {
            panic!("expected Valid");
        };
        let written = serde_json::to_string(&SavedState::from((
            &ProjectList::from(&state),
            &SessionList::from(&state),
            &Settings::from(&state.settings),
        )))
        .unwrap();
        assert!(!written.contains("future"));
    }

    #[test]
    fn the_written_form_has_the_workspace_after_isolated_and_no_counts() {
        let text = state_text_v5(2, vec![isolated_session(1, "fix")]);
        let isolated = text.find("\"isolated\"").unwrap();
        let workspace = text.find("\"workspace\"").unwrap();
        let handle = text.find("\"handle\"").unwrap();
        let status = text.find("\"status\"").unwrap();
        let since = text.find("\"status_since\"").unwrap();
        let created = text.find("\"created_at\"").unwrap();
        assert!(isolated < workspace && workspace < handle);
        assert!(handle < status && status < since && since < created);
        for never in ["changed", "unmerged", "available", "uncommitted"] {
            assert!(!text.contains(never), "{never}");
        }
    }

    #[test]
    fn the_base_must_be_a_full_lower_case_hexadecimal_id() {
        for base in [
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(40),
            "g".repeat(40),
            String::new(),
        ] {
            let mut session = isolated_session(1, "fix");
            session.workspace.as_mut().unwrap().base = base.clone();
            assert_eq!(
                damaged_error(state_text_v4(2, vec![session]).as_bytes()),
                format!(
                    "sessions[0]: \"workspace.base\" \"{base}\" is not a full hexadecimal commit id"
                )
            );
        }
    }

    // ---- version 6: settings ----

    fn state_v6(bell_enabled: bool) -> SavedState {
        SavedState {
            version: 6,
            settings: StoredSettings {
                bell_enabled,
                ..StoredSettings::default()
            },
            ..state_v5(
                3,
                vec![stored_session(1, 1, "a"), stored_session(2, 1, "b")],
            )
        }
    }

    #[test]
    fn v6_round_trips_both_values() {
        for bell_enabled in [true, false] {
            let state = state_v6(bell_enabled);
            let text = serde_json::to_string_pretty(&state).unwrap();
            assert_eq!(load_bytes(text.as_bytes()), LoadOutcome::Valid(state));
        }
    }

    #[test]
    fn v6_keys_are_written_in_the_contract_order() {
        let text = serde_json::to_string(&state_v6(true)).unwrap();
        let keys = [
            "\"version\"",
            "\"next_project_id\"",
            "\"projects\"",
            "\"next_session_id\"",
            "\"sessions\"",
            "\"main_session\"",
            "\"settings\"",
        ];
        let at: Vec<usize> = keys.iter().map(|key| text.find(key).unwrap()).collect();
        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
        assert!(
            text.ends_with(
                "\"settings\":{\"theme\":\"system\",\"mouse_enabled\":true,\"bell_enabled\":true,\"animation\":true,\"default_tool\":null,\"default_isolation\":true,\"session_limit\":10,\"main_session\":true,\"main_events\":true,\"heartbeat_minutes\":15,\"key_bindings\":{\"add_project\":[\"a\"],\"attach\":[\"Enter\"],\"delete\":[\"X\"],\"detach\":[\"Ctrl+]\"],\"diagnostics\":[\"i\"],\"fold\":[\"f\"],\"help\":[\"?\"],\"move_down\":[\"Down\",\"j\"],\"move_up\":[\"Up\",\"k\"],\"new_session\":[\"n\"],\"next_session\":[\"Alt+.\"],\"next_waiting\":[\"w\"],\"previous_session\":[\"Alt+,\"],\"quick_prompt\":[\"p\"],\"quit\":[\"q\"],\"rename\":[\"r\"],\"settings\":[\"s\"],\"stop\":[\"S\"]}}}"
            ),
            "{text}"
        );
    }

    #[test]
    fn v6_unknown_fields_are_ignored_and_not_written_back() {
        let mut value = serde_json::to_value(state_v6(false)).unwrap();
        value["settings"]["volume"] = serde_json::json!(3);
        value["extra"] = serde_json::json!({ "x": 1 });
        let text = serde_json::to_string(&value).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(state, state_v6(false));
        let written = serde_json::to_string(&state).unwrap();
        assert!(
            !written.contains("volume") && !written.contains("extra"),
            "{written}"
        );
    }

    #[test]
    fn the_default_state_carries_the_bell_on() {
        let state = SavedState::default();
        assert_eq!(state.version, 17);
        assert!(state.settings.bell_enabled);
        assert_eq!(state.settings, StoredSettings::from(&Settings::default()));
    }

    #[test]
    fn every_write_carries_the_settings_it_is_given() {
        for bell_enabled in [true, false] {
            let settings = Settings {
                bell_enabled,
                ..Settings::default()
            };
            let state =
                SavedState::from((&ProjectList::default(), &SessionList::default(), &settings));
            assert_eq!(state.version, 17);
            assert_eq!(state.settings.bell_enabled, bell_enabled);
            assert_eq!(Settings::from(&state.settings), settings);
        }
    }

    #[test]
    fn a_version_5_file_loads_with_the_bell_on_and_is_not_a_newer_file() {
        let mut value = serde_json::to_value(state_v5(2, vec![stored_session(1, 1, "a")])).unwrap();
        value.as_object_mut().unwrap().remove("settings");
        let text = serde_json::to_string(&value).unwrap();
        assert!(!text.contains("settings"));
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(state.version, 5);
        assert!(state.settings.bell_enabled);
    }

    #[test]
    fn v6_without_settings_or_with_a_bad_bell_enabled_is_damaged() {
        let valid = serde_json::to_value(state_v6(true)).unwrap();
        let without_settings = {
            let mut value = valid.clone();
            value.as_object_mut().unwrap().remove("settings");
            value
        };
        let with_settings = |settings: serde_json::Value| {
            let mut value = valid.clone();
            value["settings"] = settings;
            value
        };
        for (value, reason) in [
            (without_settings, "missing field `settings`"),
            (
                with_settings(serde_json::json!({})),
                "missing field `bell_enabled`",
            ),
            (
                with_settings(serde_json::json!({ "bell_enabled": "yes" })),
                "invalid type: string \"yes\", expected a boolean",
            ),
            (
                with_settings(serde_json::json!({ "bell_enabled": 1 })),
                "invalid type: integer `1`, expected a boolean",
            ),
            (
                with_settings(serde_json::json!({ "bell_enabled": null })),
                "invalid type: null, expected a boolean",
            ),
        ] {
            let text = serde_json::to_string(&value).unwrap();
            assert!(
                damaged_error(text.as_bytes()).starts_with(reason),
                "{reason}"
            );
        }
    }

    // ---- version 7: pending prompts ----

    fn state_v7(sessions: Vec<StoredSession>) -> SavedState {
        SavedState {
            version: 7,
            next_session_id: sessions.len() as u64 + 1,
            sessions,
            ..state_v6(true)
        }
    }

    fn held(id: u64, name: &str, prompt: &str) -> StoredSession {
        StoredSession {
            pending_prompt: Some(prompt.to_string()),
            ..stored_session(id, 1, name)
        }
    }

    fn v7_value(sessions: Vec<StoredSession>) -> serde_json::Value {
        serde_json::to_value(state_v7(sessions)).unwrap()
    }

    // ---- version 8: the Antigravity tool ----

    fn state_v8(sessions: Vec<StoredSession>) -> SavedState {
        SavedState {
            version: 8,
            ..state_v7(sessions)
        }
    }

    fn with_tool(id: u64, name: &str, tool: &str) -> StoredSession {
        StoredSession {
            tool: tool.to_string(),
            ..stored_session(id, 1, name)
        }
    }

    #[test]
    fn v8_accepts_both_tools_and_round_trips_byte_stable() {
        let state = state_v8(vec![
            with_tool(1, "a", "claude"),
            with_tool(2, "b", "antigravity"),
            StoredSession {
                pending_prompt: Some("fix it".to_string()),
                ..with_tool(3, "c", "antigravity")
            },
        ]);
        let text = serde_json::to_string_pretty(&state).unwrap();
        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(loaded, state);
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), text);
        let list = SessionList::from(&loaded);
        assert_eq!(list.sessions[1].tool, ToolId::Antigravity);
        assert_eq!(
            SavedState::from((&ProjectList::from(&loaded), &list, &Settings::default())),
            SavedState {
                version: 17,
                ..loaded
            }
        );
    }

    #[test]
    fn v8_rejects_any_other_tool() {
        for tool in ["codex", "", "Antigravity", "claude-code"] {
            let text = serde_json::to_string(&state_v8(vec![with_tool(1, "a", tool)])).unwrap();
            assert_eq!(
                damaged_error(text.as_bytes()),
                format!("sessions[0]: \"tool\" \"{tool}\" is not a supported tool")
            );
        }
    }

    #[test]
    fn versions_1_to_7_accept_only_claude() {
        for version in 3..=7 {
            let mut state = state_v7(vec![with_tool(1, "a", "antigravity")]);
            state.version = version;
            let mut value = serde_json::to_value(&state).unwrap();
            // Older files lack the later fields; the loader adds them.
            let session = value["sessions"][0].as_object_mut().unwrap();
            if version == 3 {
                session.remove("workspace");
            }
            if version <= 4 {
                session.remove("status_since");
            }
            if version <= 6 {
                session.remove("pending_prompt");
            }
            if version <= 5 {
                value.as_object_mut().unwrap().remove("settings");
            }
            assert_eq!(
                damaged_error(value.to_string().as_bytes()),
                "sessions[0]: \"tool\" \"antigravity\" is not a supported tool",
                "version {version}"
            );
        }
    }

    #[test]
    fn a_version_7_file_loads_and_is_not_rewritten_until_the_first_change() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = serde_json::to_string_pretty(&state_v7(vec![held(1, "a", "go")])).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(loaded.state.version, 7);
        assert_eq!(SessionList::from(&loaded.state).sessions.len(), 1);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
        let written = SavedState::from((
            &ProjectList::from(&loaded.state),
            &SessionList::from(&loaded.state),
            &Settings::default(),
        ));
        assert_eq!(written.version, 17);
    }

    #[test]
    fn v7_round_trips_a_pending_prompt() {
        let state = state_v7(vec![
            held(1, "a", "run the tests\n\tand fix what fails  "),
            stored_session(2, 1, "b"),
        ]);
        let text = serde_json::to_string_pretty(&state).unwrap();
        assert!(text.contains("\"pending_prompt\": \"run the tests\\n\\tand fix what fails  \""));
        assert!(text.contains("\"pending_prompt\": null"));

        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(loaded, state);
        let list = SessionList::from(&loaded);
        assert_eq!(
            list.sessions[0]
                .pending_prompt
                .as_ref()
                .map(PromptText::as_str),
            Some("run the tests\n\tand fix what fails  ")
        );
        assert_eq!(list.sessions[1].pending_prompt, None);
    }

    #[test]
    fn v7_writes_the_pending_prompt_after_created_at() {
        let sessions = SessionList::from(&state_v7(vec![held(1, "a", "hello")]));
        let state = SavedState::from((
            &ProjectList::from(&state_v7(Vec::new())),
            &sessions,
            &Settings::default(),
        ));
        assert_eq!(state.version, 17);
        assert_eq!(state.sessions[0].pending_prompt.as_deref(), Some("hello"));
        let text = serde_json::to_string(&state.sessions[0]).unwrap();
        let created = text.find("\"created_at\"").unwrap();
        let pending = text.find("\"pending_prompt\"").unwrap();
        assert!(created < pending, "{text}");
        assert!(text.ends_with("\"pending_prompt\":\"hello\"}"), "{text}");
    }

    #[test]
    fn v7_missing_pending_prompt_is_damaged() {
        let mut value = v7_value(vec![stored_session(1, 1, "a")]);
        value["sessions"][0]
            .as_object_mut()
            .unwrap()
            .remove("pending_prompt");
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "missing field `pending_prompt`"
        );
    }

    #[test]
    fn v7_pending_prompt_of_another_type_is_damaged_with_serde_text() {
        let mut value = v7_value(vec![stored_session(1, 1, "a")]);
        value["sessions"][0]["pending_prompt"] = serde_json::json!(5);
        let text = serde_json::to_string(&value).unwrap();
        assert!(
            damaged_error(text.as_bytes())
                .starts_with("invalid type: integer `5`, expected a string"),
        );
    }

    #[test]
    fn v7_invalid_pending_prompt_is_damaged_and_the_reason_never_quotes_it() {
        let long = "x".repeat(50_001);
        for (prompt, reason) in [
            ("", "is empty"),
            (" \n\t", "is empty"),
            (long.as_str(), "is longer than 50000 characters"),
            ("secret\u{1b}[31m", "contains a control character"),
            ("secret\r\nsecret", "contains a control character"),
            ("secret\n", "ends with a line break"),
            ("secret \n  ", "ends with a line break"),
        ] {
            let text = serde_json::to_string(&v7_value(vec![
                stored_session(1, 1, "a"),
                held(2, "b", prompt),
            ]))
            .unwrap();
            let error = damaged_error(text.as_bytes());
            assert_eq!(error, format!("sessions[1]: \"pending_prompt\" {reason}"));
            assert!(!error.contains("secret"));
        }
    }

    #[test]
    fn v7_exited_with_prompt_drops_it() {
        let exited = StoredSession {
            status: "exited".to_string(),
            ..held(1, "a", "never delivered")
        };
        let state = state_v7(vec![exited, held(2, "b", "kept")]);
        let text = serde_json::to_string(&state).unwrap();

        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        let list = SessionList::from(&loaded);
        assert_eq!(list.sessions[0].status, SessionStatus::Exited);
        assert_eq!(list.sessions[0].pending_prompt, None);
        assert_eq!(
            list.sessions[1]
                .pending_prompt
                .as_ref()
                .map(PromptText::as_str),
            Some("kept")
        );
        // The next write removes the dropped prompt from the file.
        let written = SavedState::from((&ProjectList::from(&loaded), &list, &Settings::default()));
        assert_eq!(written.sessions[0].pending_prompt, None);
        assert_eq!(written.sessions[1].pending_prompt.as_deref(), Some("kept"));
    }

    #[test]
    fn v7_invalid_prompt_on_an_exited_session_is_still_damaged() {
        let exited = StoredSession {
            status: "exited".to_string(),
            ..held(1, "a", "ends with a break\n")
        };
        let text = serde_json::to_string(&state_v7(vec![exited])).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "sessions[0]: \"pending_prompt\" ends with a line break"
        );
    }

    #[test]
    fn versions_3_to_6_load_with_null_pending_prompts_and_keep_their_version() {
        for version in 3..=6u32 {
            let mut value = serde_json::to_value(SavedState {
                version,
                ..state_v6(false)
            })
            .unwrap();
            for session in value["sessions"].as_array_mut().unwrap() {
                let session = session.as_object_mut().unwrap();
                session.remove("pending_prompt");
                if version == 3 {
                    session.remove("workspace");
                }
                if version <= 4 {
                    session.remove("status_since");
                }
            }
            if version <= 5 {
                value.as_object_mut().unwrap().remove("settings");
            }
            let text = serde_json::to_string(&value).unwrap();
            assert!(!text.contains("pending_prompt"));

            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for version {version}");
            };

            assert_eq!(state.version, version);
            assert!(state.sessions.iter().all(|s| s.pending_prompt.is_none()));
            assert_eq!(state.settings.bell_enabled, version <= 5);
        }
    }

    // ---- version 9: theme, default tool, default isolation, session limit ----

    fn non_default_settings() -> StoredSettings {
        StoredSettings {
            theme: "dark".to_string(),
            mouse_enabled: true,
            bell_enabled: false,
            default_tool: Some("antigravity".to_string()),
            default_isolation: false,
            session_limit: 7,
            ..StoredSettings::default()
        }
    }

    fn state_v9(settings: StoredSettings) -> SavedState {
        SavedState {
            version: 9,
            settings,
            ..state_v8(vec![
                with_tool(1, "a", "claude"),
                with_tool(2, "b", "antigravity"),
            ])
        }
    }

    fn v9_value_with(settings: serde_json::Value) -> serde_json::Value {
        let mut value = serde_json::to_value(state_v9(StoredSettings::default())).unwrap();
        value["settings"] = settings;
        value
    }

    fn v9_settings_json() -> serde_json::Value {
        serde_json::json!({
            "theme": "light",
            "bell_enabled": true,
            "default_tool": "claude",
            "default_isolation": true,
            "session_limit": 25
        })
    }

    #[test]
    fn v9_round_trips_non_default_values_byte_stable() {
        let state = state_v9(non_default_settings());
        let text = serde_json::to_string_pretty(&state).unwrap();

        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(loaded, state);
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), text);
        assert_eq!(
            Settings::from(&loaded.settings),
            Settings {
                theme: ThemeChoice::Dark,
                bell_enabled: false,
                default_tool: Some(ToolId::Antigravity),
                default_isolation: false,
                session_limit: SessionLimit::parse("7").unwrap(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn v9_writes_the_five_settings_in_the_contract_order() {
        let text = serde_json::to_string(&state_v9(StoredSettings::default())).unwrap();
        assert!(
            text.ends_with(
                "\"settings\":{\"theme\":\"system\",\"mouse_enabled\":true,\"bell_enabled\":true,\"animation\":true,\"default_tool\":null,\"default_isolation\":true,\"session_limit\":10,\"main_session\":true,\"main_events\":true,\"heartbeat_minutes\":15,\"key_bindings\":{\"add_project\":[\"a\"],\"attach\":[\"Enter\"],\"delete\":[\"X\"],\"detach\":[\"Ctrl+]\"],\"diagnostics\":[\"i\"],\"fold\":[\"f\"],\"help\":[\"?\"],\"move_down\":[\"Down\",\"j\"],\"move_up\":[\"Up\",\"k\"],\"new_session\":[\"n\"],\"next_session\":[\"Alt+.\"],\"next_waiting\":[\"w\"],\"previous_session\":[\"Alt+,\"],\"quick_prompt\":[\"p\"],\"quit\":[\"q\"],\"rename\":[\"r\"],\"settings\":[\"s\"],\"stop\":[\"S\"]}}}"
            ),
            "{text}"
        );
    }

    #[test]
    fn every_write_carries_all_five_settings() {
        let settings = Settings::from(&non_default_settings());
        let state = SavedState::from((&ProjectList::default(), &SessionList::default(), &settings));
        assert_eq!(state.version, 17);
        assert_eq!(state.settings, non_default_settings());
        assert_eq!(Settings::from(&state.settings), settings);
    }

    #[test]
    fn the_default_state_carries_the_five_defaults() {
        let state = SavedState::default();
        assert_eq!(state.version, 17);
        assert_eq!(state.settings, StoredSettings::from(&Settings::default()));
        assert_eq!(state.settings.theme, "system");
        assert_eq!(state.settings.default_tool, None);
        assert!(state.settings.default_isolation);
        assert_eq!(state.settings.session_limit, 10);
    }

    #[test]
    fn versions_1_to_5_load_all_five_defaults() {
        for version in 1..=5u32 {
            let text = match version {
                1 => "{\"version\":1}".to_string(),
                2 => "{\"version\":2,\"next_project_id\":1,\"projects\":[]}".to_string(),
                _ => {
                    let mut value = serde_json::to_value(SavedState {
                        version,
                        ..state_v5(2, vec![stored_session(1, 1, "a")])
                    })
                    .unwrap();
                    value.as_object_mut().unwrap().remove("settings");
                    for session in value["sessions"].as_array_mut().unwrap() {
                        let session = session.as_object_mut().unwrap();
                        session.remove("pending_prompt");
                        if version == 3 {
                            session.remove("workspace");
                        }
                        if version <= 4 {
                            session.remove("status_since");
                        }
                    }
                    serde_json::to_string(&value).unwrap()
                }
            };

            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for version {version}");
            };

            assert_eq!(state.version, version);
            assert_eq!(
                Settings::from(&state.settings),
                Settings::default(),
                "version {version}"
            );
        }
    }

    #[test]
    fn versions_6_to_8_load_their_bell_and_four_defaults() {
        for version in 6..=8u32 {
            for bell_enabled in [true, false] {
                let mut value = serde_json::to_value(SavedState {
                    version,
                    ..state_v8(vec![stored_session(1, 1, "a")])
                })
                .unwrap();
                // An old file holds the bell only; any other settings field is ignored.
                value["settings"] =
                    serde_json::json!({ "bell_enabled": bell_enabled, "volume": 3 });
                let text = serde_json::to_string(&value).unwrap();

                let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                    panic!("expected Valid for version {version}");
                };

                assert_eq!(state.version, version);
                assert_eq!(
                    Settings::from(&state.settings),
                    Settings {
                        bell_enabled,
                        ..Settings::default()
                    },
                    "version {version}"
                );
            }
        }
    }

    #[test]
    fn versions_6_to_8_ignore_new_settings_fields_they_cannot_hold() {
        for version in 6..=8u32 {
            let mut value = serde_json::to_value(SavedState {
                version,
                ..state_v8(Vec::new())
            })
            .unwrap();
            value["settings"] = serde_json::json!({
                "bell_enabled": false,
                "theme": "dark",
                "default_tool": "antigravity",
                "default_isolation": false,
                "session_limit": 3
            });
            let text = serde_json::to_string(&value).unwrap();

            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for version {version}");
            };

            assert_eq!(
                Settings::from(&state.settings),
                Settings {
                    bell_enabled: false,
                    ..Settings::default()
                },
                "version {version}"
            );
        }
    }

    #[test]
    fn loading_an_older_file_does_not_rewrite_it() {
        for version in [5u32, 6, 8] {
            let tmp = tempfile::tempdir().unwrap();
            let location = location(&tmp);
            fs::create_dir_all(&location.dir).unwrap();
            let mut value = serde_json::to_value(SavedState {
                version,
                ..state_v8(vec![stored_session(1, 1, "a")])
            })
            .unwrap();
            if version <= 5 {
                value.as_object_mut().unwrap().remove("settings");
                value["sessions"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("pending_prompt");
            } else {
                value["settings"] = serde_json::json!({ "bell_enabled": false });
            }
            let text = serde_json::to_string_pretty(&value).unwrap();
            fs::write(&location.state_file, &text).unwrap();

            let loaded = load_or_create(&location, &clock()).unwrap();

            assert_eq!(loaded.damaged, None);
            assert_eq!(loaded.state.version, version);
            assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
        }
    }

    #[test]
    fn v9_with_all_five_fields_valid_loads() {
        let text = serde_json::to_string(&v9_value_with(v9_settings_json())).unwrap();
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        assert_eq!(
            Settings::from(&state.settings),
            Settings {
                theme: ThemeChoice::Light,
                bell_enabled: true,
                default_tool: Some(ToolId::ClaudeCode),
                default_isolation: true,
                session_limit: SessionLimit::parse("25").unwrap(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn v9_unknown_settings_fields_are_ignored_and_not_written_back() {
        let mut settings = v9_settings_json();
        settings["volume"] = serde_json::json!(3);
        let text = serde_json::to_string(&v9_value_with(settings)).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert!(!serde_json::to_string(&state).unwrap().contains("volume"));
    }

    #[test]
    fn v9_settings_without_a_field_is_damaged_naming_the_field() {
        for field in [
            "theme",
            "bell_enabled",
            "default_tool",
            "default_isolation",
            "session_limit",
        ] {
            let mut settings = v9_settings_json();
            settings.as_object_mut().unwrap().remove(field);
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert_eq!(
                damaged_error(text.as_bytes()),
                format!("missing field `{field}`")
            );
        }
    }

    #[test]
    fn v9_settings_without_the_record_is_damaged() {
        let mut value = v9_value_with(v9_settings_json());
        value.as_object_mut().unwrap().remove("settings");
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(damaged_error(text.as_bytes()), "missing field `settings`");
    }

    #[test]
    fn v9_settings_field_of_the_wrong_type_is_damaged() {
        for (field, replacement, reason) in [
            (
                "theme",
                serde_json::json!(1),
                "invalid type: integer `1`, expected a string",
            ),
            (
                "bell_enabled",
                serde_json::json!("yes"),
                "invalid type: string \"yes\", expected a boolean",
            ),
            (
                "default_tool",
                serde_json::json!(5),
                "invalid type: integer `5`, expected a string",
            ),
            (
                "default_isolation",
                serde_json::json!(1),
                "invalid type: integer `1`, expected a boolean",
            ),
            (
                "session_limit",
                serde_json::json!("10"),
                "invalid type: string \"10\", expected u64",
            ),
            (
                "session_limit",
                serde_json::json!(2.5),
                "invalid type: floating point `2.5`, expected u64",
            ),
            (
                "session_limit",
                serde_json::json!(null),
                "invalid type: null, expected u64",
            ),
        ] {
            let mut settings = v9_settings_json();
            settings[field] = replacement;
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert!(
                damaged_error(text.as_bytes()).starts_with(reason),
                "{field}: {reason}"
            );
        }
    }

    #[test]
    fn v9_unknown_theme_is_damaged() {
        for theme in ["", "Dark", "auto", "solarized"] {
            let mut settings = v9_settings_json();
            settings["theme"] = serde_json::json!(theme);
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert_eq!(
                damaged_error(text.as_bytes()),
                format!("settings: \"theme\" \"{theme}\" is not light, dark, or system")
            );
        }
    }

    #[test]
    fn v9_default_tool_that_is_not_a_session_tool_is_damaged() {
        for tool in ["", "gemini", "Claude", "claude "] {
            let mut settings = v9_settings_json();
            settings["default_tool"] = serde_json::json!(tool);
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert_eq!(
                damaged_error(text.as_bytes()),
                format!("settings: \"default_tool\" \"{tool}\" is not a supported tool")
            );
        }
    }

    #[test]
    fn v9_session_limit_outside_1_to_9999_is_damaged() {
        for limit in [0u64, 10_000, 99_999_999_999] {
            let mut settings = v9_settings_json();
            settings["session_limit"] = serde_json::json!(limit);
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert_eq!(
                damaged_error(text.as_bytes()),
                format!("settings: \"session_limit\" {limit} is not between 1 and 9999")
            );
        }
        for limit in [1u64, 9999] {
            let mut settings = v9_settings_json();
            settings["session_limit"] = serde_json::json!(limit);
            let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
            assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
        }
    }

    // ---- version 10: mouse_enabled ----

    fn state_v10(settings: StoredSettings) -> SavedState {
        SavedState {
            version: 10,
            settings,
            ..state_v9(StoredSettings::default())
        }
    }

    fn v10_settings_json() -> serde_json::Value {
        serde_json::json!({
            "theme": "light",
            "mouse_enabled": false,
            "bell_enabled": true,
            "default_tool": "claude",
            "default_isolation": true,
            "session_limit": 25
        })
    }

    fn v10_value_with(settings: serde_json::Value) -> serde_json::Value {
        let mut value = serde_json::to_value(state_v10(StoredSettings::default())).unwrap();
        value["settings"] = settings;
        value
    }

    #[test]
    fn v10_round_trips_mouse_off_byte_stable() {
        let state = state_v10(StoredSettings {
            mouse_enabled: false,
            ..non_default_settings()
        });
        let text = serde_json::to_string_pretty(&state).unwrap();

        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(loaded, state);
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), text);
        assert!(!Settings::from(&loaded.settings).mouse_enabled);
    }

    #[test]
    fn v10_writes_the_settings_with_mouse_after_theme() {
        let text = serde_json::to_string(&state_v10(StoredSettings::default())).unwrap();
        assert!(
            text.ends_with(
                "\"settings\":{\"theme\":\"system\",\"mouse_enabled\":true,\"bell_enabled\":true,\"animation\":true,\"default_tool\":null,\"default_isolation\":true,\"session_limit\":10,\"main_session\":true,\"main_events\":true,\"heartbeat_minutes\":15,\"key_bindings\":{\"add_project\":[\"a\"],\"attach\":[\"Enter\"],\"delete\":[\"X\"],\"detach\":[\"Ctrl+]\"],\"diagnostics\":[\"i\"],\"fold\":[\"f\"],\"help\":[\"?\"],\"move_down\":[\"Down\",\"j\"],\"move_up\":[\"Up\",\"k\"],\"new_session\":[\"n\"],\"next_session\":[\"Alt+.\"],\"next_waiting\":[\"w\"],\"previous_session\":[\"Alt+,\"],\"quick_prompt\":[\"p\"],\"quit\":[\"q\"],\"rename\":[\"r\"],\"settings\":[\"s\"],\"stop\":[\"S\"]}}}"
            ),
            "{text}"
        );
    }

    #[test]
    fn the_default_state_is_version_15_with_mouse_on() {
        let state = SavedState::default();
        assert_eq!(state.version, 17);
        assert!(state.settings.mouse_enabled);
        assert_eq!(state.settings, StoredSettings::from(&Settings::default()));
    }

    #[test]
    fn every_write_carries_the_mouse_setting() {
        for mouse_enabled in [true, false] {
            let settings = Settings {
                mouse_enabled,
                ..Settings::default()
            };
            let state =
                SavedState::from((&ProjectList::default(), &SessionList::default(), &settings));
            assert_eq!(state.version, 17);
            assert_eq!(state.settings.mouse_enabled, mouse_enabled);
            assert_eq!(Settings::from(&state.settings), settings);
        }
    }

    #[test]
    fn versions_1_to_8_load_with_mouse_on() {
        for version in 1..=8u32 {
            let text = match version {
                1 => "{\"version\":1}".to_string(),
                2 => "{\"version\":2,\"next_project_id\":1,\"projects\":[]}".to_string(),
                _ => {
                    let mut value = serde_json::to_value(SavedState {
                        version,
                        ..state_v8(vec![stored_session(1, 1, "a")])
                    })
                    .unwrap();
                    value["settings"] = serde_json::json!({ "bell_enabled": false });
                    for session in value["sessions"].as_array_mut().unwrap() {
                        let session = session.as_object_mut().unwrap();
                        if version <= 6 {
                            session.remove("pending_prompt");
                        }
                        if version == 3 {
                            session.remove("workspace");
                        }
                        if version <= 4 {
                            session.remove("status_since");
                        }
                    }
                    serde_json::to_string(&value).unwrap()
                }
            };

            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for version {version}");
            };

            assert_eq!(state.version, version);
            assert!(state.settings.mouse_enabled, "version {version}");
            assert!(
                Settings::from(&state.settings).mouse_enabled,
                "version {version}"
            );
        }
    }

    #[test]
    fn v9_with_all_five_fields_loads_with_mouse_on_and_keeps_the_five() {
        let text = serde_json::to_string(&v9_value_with(v9_settings_json())).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(state.version, 9);
        assert_eq!(
            Settings::from(&state.settings),
            Settings {
                theme: ThemeChoice::Light,
                mouse_enabled: true,
                bell_enabled: true,
                default_tool: Some(ToolId::ClaudeCode),
                default_isolation: true,
                session_limit: SessionLimit::parse("25").unwrap(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_mouse_enabled_inside_a_v9_file_is_replaced_by_the_default() {
        let mut settings = v9_settings_json();
        settings["mouse_enabled"] = serde_json::json!(false);
        let text = serde_json::to_string(&v9_value_with(settings)).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert!(state.settings.mouse_enabled);
    }

    #[test]
    fn a_v9_file_is_not_rewritten_at_load() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::create_dir_all(&location.dir).unwrap();
        let text = serde_json::to_string_pretty(&v9_value_with(v9_settings_json())).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(loaded.state.version, 9);
        assert!(loaded.state.settings.mouse_enabled);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn a_v9_file_lacking_a_field_stays_damaged_with_the_same_message() {
        let mut settings = v9_settings_json();
        settings.as_object_mut().unwrap().remove("session_limit");
        let text = serde_json::to_string(&v9_value_with(settings)).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "missing field `session_limit`"
        );
    }

    #[test]
    fn v10_with_all_six_fields_valid_loads() {
        let text = serde_json::to_string(&v10_value_with(v10_settings_json())).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(state.version, 10);
        assert!(!Settings::from(&state.settings).mouse_enabled);
    }

    #[test]
    fn v10_without_mouse_enabled_is_damaged() {
        let mut settings = v10_settings_json();
        settings.as_object_mut().unwrap().remove("mouse_enabled");
        let text = serde_json::to_string(&v10_value_with(settings)).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "missing field `mouse_enabled`"
        );
    }

    #[test]
    fn v10_mouse_enabled_that_is_not_a_boolean_is_damaged() {
        for (replacement, reason) in [
            (
                serde_json::json!("no"),
                "invalid type: string \"no\", expected a boolean",
            ),
            (
                serde_json::json!(0),
                "invalid type: integer `0`, expected a boolean",
            ),
            (
                serde_json::json!(null),
                "invalid type: null, expected a boolean",
            ),
        ] {
            let mut settings = v10_settings_json();
            settings["mouse_enabled"] = replacement;
            let text = serde_json::to_string(&v10_value_with(settings)).unwrap();
            assert!(
                damaged_error(text.as_bytes()).starts_with(reason),
                "{reason}"
            );
        }
    }

    // ---- version 11 and 12: key_bindings ----

    fn state_with(key_bindings: KeyBindings) -> SavedState {
        SavedState::from((
            &ProjectList::default(),
            &SessionList::default(),
            &Settings {
                key_bindings,
                ..Settings::default()
            },
        ))
    }

    fn value_with_key_bindings(key_bindings: serde_json::Value) -> serde_json::Value {
        let mut value = serde_json::to_value(state_with(KeyBindings::default())).unwrap();
        value["settings"]["key_bindings"] = key_bindings;
        value
    }

    fn remapped_stop() -> KeyBindings {
        KeyBindings::default().with(Action::Stop, Key::parse("Z").unwrap())
    }

    #[test]
    fn default_text_is_version_15() {
        let state = SavedState::default();
        assert_eq!(state.version, 17);
        assert_eq!(
            state.settings.key_bindings,
            KeyBindings::default().to_stored()
        );
        assert_eq!(
            serde_json::to_string_pretty(&state).unwrap() + "\n",
            DEFAULT_TEXT
        );
    }

    #[test]
    fn v15_round_trips_a_remapped_stop_byte_stable() {
        let state = state_with(remapped_stop());
        assert_eq!(state.version, 17);
        assert_eq!(state.settings.key_bindings["stop"], ["Z"]);
        let text = serde_json::to_string_pretty(&state).unwrap();

        let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(loaded, state);
        assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), text);
        assert_eq!(
            Settings::from(&loaded.settings).key_bindings,
            remapped_stop()
        );
    }

    #[test]
    fn every_write_carries_the_binding_set() {
        for key_bindings in [KeyBindings::default(), remapped_stop()] {
            let settings = Settings {
                key_bindings,
                ..Settings::default()
            };
            let state =
                SavedState::from((&ProjectList::default(), &SessionList::default(), &settings));
            assert_eq!(state.version, 17);
            assert_eq!(state.settings.key_bindings, key_bindings.to_stored());
            assert_eq!(Settings::from(&state.settings), settings);
        }
    }

    #[test]
    fn version_10_loads_with_default_bindings_and_is_not_rewritten() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::create_dir_all(&location.dir).unwrap();
        let text = serde_json::to_string_pretty(&v10_value_with(v10_settings_json())).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(loaded.state.version, 10);
        let settings = Settings::from(&loaded.state.settings);
        assert_eq!(settings.key_bindings, KeyBindings::default());
        // The six settings of version 10 are kept.
        assert!(!settings.mouse_enabled);
        assert_eq!(settings.theme, ThemeChoice::Light);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn a_key_bindings_inside_a_v10_file_is_replaced_by_the_default() {
        let mut settings = v10_settings_json();
        settings["key_bindings"] = serde_json::json!({ "stop": ["Z"] });
        let text = serde_json::to_string(&v10_value_with(settings)).unwrap();

        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };

        assert_eq!(
            state.settings.key_bindings,
            KeyBindings::default().to_stored()
        );
    }

    #[test]
    fn a_v10_file_lacking_a_field_stays_damaged_with_the_same_message() {
        let mut settings = v10_settings_json();
        settings.as_object_mut().unwrap().remove("session_limit");
        let text = serde_json::to_string(&v10_value_with(settings)).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "missing field `session_limit`"
        );
    }

    #[test]
    fn version_9_and_3_to_8_load_with_default_bindings() {
        let defaults = KeyBindings::default();
        for version in 3..=9u32 {
            let text = if version == 9 {
                serde_json::to_string(&v9_value_with(v9_settings_json())).unwrap()
            } else {
                let mut value = serde_json::to_value(SavedState {
                    version,
                    ..state_v8(vec![stored_session(1, 1, "a")])
                })
                .unwrap();
                value["settings"] = serde_json::json!({ "bell_enabled": false });
                for session in value["sessions"].as_array_mut().unwrap() {
                    let session = session.as_object_mut().unwrap();
                    if version <= 6 {
                        session.remove("pending_prompt");
                    }
                    if version == 3 {
                        session.remove("workspace");
                    }
                    if version <= 4 {
                        session.remove("status_since");
                    }
                }
                serde_json::to_string(&value).unwrap()
            };

            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for version {version}");
            };

            assert_eq!(state.version, version);
            assert_eq!(
                state.settings.key_bindings,
                defaults.to_stored(),
                "{version}"
            );
            assert_eq!(
                Settings::from(&state.settings).key_bindings,
                defaults,
                "{version}"
            );
        }
    }

    #[test]
    fn versions_1_and_2_load_with_default_bindings() {
        for text in [
            "{\"version\":1}",
            "{\"version\":2,\"next_project_id\":1,\"projects\":[]}",
        ] {
            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid for {text}");
            };
            assert_eq!(
                Settings::from(&state.settings).key_bindings,
                KeyBindings::default(),
                "{text}"
            );
        }
    }

    #[test]
    fn version_11_requires_key_bindings() {
        let mut value = serde_json::to_value(state_with(KeyBindings::default())).unwrap();
        value["settings"]
            .as_object_mut()
            .unwrap()
            .remove("key_bindings");
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(
            damaged_error(text.as_bytes()),
            "missing field `key_bindings`"
        );
    }

    #[test]
    fn damaged_key_bindings_table() {
        let defaults = KeyBindings::default().to_stored();
        let with = |edit: &dyn Fn(&mut serde_json::Value)| {
            let mut bindings = serde_json::to_value(&defaults).unwrap();
            edit(&mut bindings);
            let text = serde_json::to_string(&value_with_key_bindings(bindings)).unwrap();
            damaged_error(text.as_bytes())
        };
        // Rule 2: an id that is not one of the 16.
        assert_eq!(
            with(&|b| b["jump"] = serde_json::json!(["j"])),
            "settings.key_bindings has an unknown action \"jump\""
        );
        // Rule 3: one of the 16 ids missing.
        assert_eq!(
            with(&|b| {
                b.as_object_mut().unwrap().remove("fold");
            }),
            "settings.key_bindings has no keys for \"fold\""
        );
        // Rule 4: an empty list, and more than two texts.
        assert_eq!(
            with(&|b| b["fold"] = serde_json::json!([])),
            "settings.key_bindings.\"fold\" must hold 1 or 2 keys"
        );
        assert_eq!(
            with(&|b| b["fold"] = serde_json::json!(["x", "y", "z"])),
            "settings.key_bindings.\"fold\" must hold 1 or 2 keys"
        );
        // Rule 5: a text that is not a canonical key.
        for text in ["Ctrl+A", "Shift+X", "Page Up", "", "Ctrl+5"] {
            assert_eq!(
                with(&|b| b["fold"] = serde_json::json!([text])),
                format!("settings.key_bindings.\"fold\" has an unknown key \"{text}\""),
                "{text}"
            );
        }
        // Rule 6: the same key twice in one list.
        assert_eq!(
            with(&|b| b["fold"] = serde_json::json!(["x", "x"])),
            "settings.key_bindings.\"fold\" lists \"x\" twice"
        );
        // Rule 7: a key on two main-list actions.
        assert_eq!(
            with(&|b| b["fold"] = serde_json::json!(["q"])),
            "settings.key_bindings: \"q\" is on both \"fold\" and \"quit\""
        );
        // Rule 8: Detach outside the Detach set, or with two keys.
        assert_eq!(
            with(&|b| b["detach"] = serde_json::json!(["a"])),
            "settings.key_bindings.detach \"a\" cannot be Detach"
        );
        assert_eq!(
            with(&|b| b["detach"] = serde_json::json!(["Ctrl+]", "F5"])),
            "settings.key_bindings.detach \"Ctrl+] / F5\" cannot be Detach"
        );
        // Rule 9: Ctrl+c or Esc on any action.
        for reserved in ["Ctrl+c", "Esc"] {
            assert_eq!(
                with(&|b| b["fold"] = serde_json::json!([reserved])),
                format!("settings.key_bindings.\"fold\" uses the reserved key \"{reserved}\""),
                "{reserved}"
            );
        }
    }

    #[test]
    fn a_damaged_key_bindings_table_loads_the_defaults_and_keeps_the_file_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let mut bindings = serde_json::to_value(KeyBindings::default().to_stored()).unwrap();
        bindings["fold"] = serde_json::json!(["q"]);
        let text = serde_json::to_string(&value_with_key_bindings(bindings)).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        let damaged = loaded.damaged.unwrap();
        assert!(damaged.error.contains("is on both"), "{}", damaged.error);
        assert_eq!(fs::read_to_string(&damaged.path).unwrap(), text);
        assert_eq!(
            Settings::from(&loaded.state.settings).key_bindings,
            KeyBindings::default()
        );
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
    }

    #[test]
    fn version_18_is_newer() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":18}").unwrap();

        assert_eq!(
            load(&location.state_file, &location.worktrees),
            LoadOutcome::Newer { found: 18 }
        );
        let result = load_or_create(&location, &clock());
        assert!(
            matches!(
                result,
                Err(LaunchError::StateFromNewerVersion {
                    found: 18,
                    supported: 17,
                    ..
                })
            ),
            "{result:?}"
        );
        assert_eq!(fs::read(&location.state_file).unwrap(), b"{\"version\":18}");
    }

    /// A version-11 file: the current form without the Diagnostics binding.
    fn v11_text(edit: &dyn Fn(&mut serde_json::Value)) -> String {
        let mut value = serde_json::to_value(state_with(KeyBindings::default())).unwrap();
        value["version"] = serde_json::json!(11);
        let bindings = value["settings"]["key_bindings"].as_object_mut().unwrap();
        bindings.remove("diagnostics");
        edit(&mut value["settings"]["key_bindings"]);
        serde_json::to_string_pretty(&value).unwrap()
    }

    #[test]
    fn version_11_loads_with_diagnostics_on_i_and_is_not_rewritten() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::create_dir_all(&location.dir).unwrap();
        let text = v11_text(&|bindings| bindings["stop"] = serde_json::json!(["Z"]));
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(loaded.state.version, 11);
        assert_eq!(loaded.state.settings.key_bindings["diagnostics"], ["i"]);
        // The remap of the file is kept.
        assert_eq!(
            Settings::from(&loaded.state.settings).key_bindings,
            remapped_stop()
        );
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn version_11_gives_diagnostics_the_first_free_key() {
        let diagnostics = |edit: &dyn Fn(&mut serde_json::Value)| {
            let text = v11_text(edit);
            let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid: {text}");
            };
            state.settings.key_bindings["diagnostics"].clone()
        };
        assert_eq!(
            diagnostics(&|b| b["fold"] = serde_json::json!(["i"])),
            ["I"]
        );
        assert_eq!(
            diagnostics(&|b| {
                b["fold"] = serde_json::json!(["i"]);
                b["rename"] = serde_json::json!(["I"]);
            }),
            ["F1"]
        );
        // A file that already names the action keeps its key.
        assert_eq!(
            diagnostics(&|b| b["diagnostics"] = serde_json::json!(["d"])),
            ["d"]
        );
    }

    // ---- version 13 (019): the layout of workspaces changed, the schema did not ----

    /// The file the previous build wrote: the default state, numbered 12.
    fn v12_text() -> String {
        v13_text().replacen("\"version\": 13", "\"version\": 12", 1)
    }

    /// The file the build before 020 wrote: the default state, numbered 13, with no `animation`.
    fn v13_text() -> String {
        v14_default_text()
            .replacen("\"version\": 14", "\"version\": 13", 1)
            .replacen("    \"animation\": true,\n", "", 1)
    }

    #[test]
    fn version_12_file_loads_and_is_not_rewritten() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = v12_text();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(loaded.state.version, 12);
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
        let names: Vec<_> = fs::read_dir(&location.dir).unwrap().collect();
        assert_eq!(names.len(), 1, "{names:?}");
    }

    #[test]
    fn first_save_writes_version_15() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, v12_text()).unwrap();
        let loaded = load_or_create(&location, &clock()).unwrap().state;

        let saved = SavedState::from((
            &ProjectList::from(&loaded),
            &SessionList::from(&loaded),
            &Settings::from(&loaded.settings),
        ));
        FileSink::new(location.clone()).save(&saved).unwrap();

        assert_eq!(saved.version, 17);
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
    }

    // ---- version 14 (020): `settings.animation` ----

    /// Loads `text` as `state.json` in a fresh directory.
    fn load_text(text: &str) -> (LoadOutcome, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("state.json");
        fs::write(&path, text).unwrap();
        (load(&path, tmp.path()), tmp)
    }

    #[test]
    fn contract_state_store_2_versions_12_and_13_load_with_the_animation_on_and_are_not_rewritten()
    {
        for (text, version) in [(v12_text(), 12), (v13_text(), 13)] {
            let tmp = tempfile::tempdir().unwrap();
            let location = location(&tmp);
            fs::write(&location.state_file, &text).unwrap();

            let loaded = load_or_create(&location, &clock()).unwrap();

            assert_eq!(loaded.state.version, version);
            assert!(loaded.state.settings.animation);
            assert!(Settings::from(&loaded.state.settings).animation);
            assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
        }
    }

    #[test]
    fn older_files_load_with_the_animation_on() {
        // A version-5 file has no settings at all; 9, 10 and 11 hold part of them.
        for (name, text) in [
            (
                "v11",
                v13_text()
                    .replacen("\"version\": 13", "\"version\": 11", 1)
                    .replacen("      \"diagnostics\": [\n        \"i\"\n      ],\n", "", 1),
            ),
            (
                "v5",
                "{\"version\":5,\"next_project_id\":1,\"projects\":[],\"next_session_id\":1,\"sessions\":[]}"
                    .to_string(),
            ),
        ] {
            let (outcome, _tmp) = load_text(&text);
            match outcome {
                LoadOutcome::Valid(state) => assert!(state.settings.animation, "{name}"),
                other => panic!("{name}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_version_14_file_carries_its_animation_and_loads_it() {
        for value in [true, false] {
            let text = v14_default_text().replacen(
                "\"animation\": true",
                &format!("\"animation\": {value}"),
                1,
            );
            match load_text(&text).0 {
                LoadOutcome::Valid(state) => {
                    assert_eq!(state.version, 14);
                    assert_eq!(state.settings.animation, value);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_version_14_file_without_the_animation_or_with_a_non_boolean_is_damaged() {
        let absent = v14_default_text().replacen("    \"animation\": true,\n", "", 1);
        let not_boolean =
            v14_default_text().replacen("\"animation\": true", "\"animation\": \"on\"", 1);
        for (name, text) in [("absent", absent), ("not a boolean", not_boolean)] {
            assert!(
                matches!(load_text(&text).0, LoadOutcome::Damaged { .. }),
                "{name}"
            );
        }
    }

    #[test]
    fn s1_every_write_is_version_15_and_carries_the_animation() {
        for value in [true, false] {
            let settings = Settings {
                animation: value,
                ..Settings::default()
            };
            let state =
                SavedState::from((&ProjectList::default(), &SessionList::default(), &settings));
            assert_eq!(state.version, 17);
            let text = serde_json::to_string(&state).unwrap();
            assert!(text.contains(&format!("\"animation\":{value}")), "{text}");
        }
    }

    #[test]
    fn s2_a_version_13_file_changed_is_written_as_version_15_with_the_animation_on() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, v13_text()).unwrap();
        let loaded = load_or_create(&location, &clock()).unwrap().state;

        let saved = SavedState::from((
            &ProjectList::from(&loaded)
                .with_added("/work/api", true)
                .unwrap(),
            &SessionList::from(&loaded),
            &Settings::from(&loaded.settings),
        ));
        FileSink::new(location.clone()).save(&saved).unwrap();

        let text = fs::read_to_string(&location.state_file).unwrap();
        assert!(text.contains("\"version\": 17"), "{text}");
        assert!(text.contains("\"animation\": true"), "{text}");
    }

    // ---- version 15 (023): `main_session` and `settings.main_session` ----

    fn main_record() -> StoredMain {
        StoredMain {
            tool: "claude".to_string(),
            status: "idle".to_string(),
            status_since: Some(1_797_239_287),
            created_at: 1_797_239_200,
        }
    }

    /// A version-14 file holding a project, a session and non-default settings, with neither key
    /// version 15 added.
    fn v14_value() -> serde_json::Value {
        let state = SavedState {
            version: 14,
            next_project_id: 3,
            projects: two_projects(),
            next_session_id: 2,
            sessions: vec![stored_session(1, 1, "fix")],
            main_session: None,
            settings: non_default_settings(),
        };
        let mut value = serde_json::to_value(state).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("main_session");
        object["settings"]
            .as_object_mut()
            .unwrap()
            .remove("main_session");
        value
    }

    /// The default state of version 17 as a version-16 file: neither switch key, numbered 16.
    fn v16_default_text() -> String {
        DEFAULT_TEXT
            .replacen("\"version\": 17", "\"version\": 16", 1)
            .replacen(
                "      \"next_session\": [\n        \"Alt+.\"\n      ],\n",
                "",
                1,
            )
            .replacen(
                "      \"previous_session\": [\n        \"Alt+,\"\n      ],\n",
                "",
                1,
            )
    }

    /// The default state of version 15 as a version-14 file: no key of version 15, numbered 14.
    fn v14_default_text() -> String {
        v16_default_text()
            .replacen("\"version\": 16", "\"version\": 14", 1)
            .replacen("  \"main_session\": null,\n", "", 1)
            .replacen("    \"main_session\": true,\n", "", 1)
    }

    #[test]
    fn contract_state_format_3_the_default_text_is_version_16_with_every_key_in_order() {
        assert_eq!(CURRENT_VERSION, 17);
        let text = serde_json::to_string_pretty(&SavedState::default()).unwrap() + "\n";
        assert_eq!(text, DEFAULT_TEXT);
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle}"));
        assert!(at("\"sessions\"") < at("\"main_session\": null"));
        assert!(at("\"main_session\": null") < at("\"settings\""));
        assert!(at("\"session_limit\"") < at("\"main_session\": true"));
        assert!(at("\"main_session\": true") < at("\"main_events\": true"));
        assert!(at("\"main_events\": true") < at("\"heartbeat_minutes\": 15"));
        assert!(at("\"heartbeat_minutes\": 15") < at("\"key_bindings\""));
    }

    #[test]
    fn a_stored_main_round_trips_with_its_four_keys_in_order() {
        for status_since in [Some(1_797_239_287), None] {
            let state = SavedState {
                main_session: Some(StoredMain {
                    status_since,
                    ..main_record()
                }),
                ..SavedState::default()
            };
            let text = serde_json::to_string_pretty(&state).unwrap();
            let since = status_since.map_or("null".to_string(), |at| at.to_string());
            assert!(
                text.contains(&format!(
                    "  \"main_session\": {{\n    \"tool\": \"claude\",\n    \"status\": \"idle\",\n    \"status_since\": {since},\n    \"created_at\": 1797239200\n  }},\n  \"settings\""
                )),
                "{text}"
            );

            let LoadOutcome::Valid(loaded) = load_bytes(text.as_bytes()) else {
                panic!("expected Valid");
            };

            assert_eq!(loaded, state);
            assert_eq!(serde_json::to_string_pretty(&loaded).unwrap(), text);
        }
    }

    #[test]
    fn a_stored_main_of_each_tool_and_status_loads() {
        for tool in ["claude", "antigravity"] {
            for status in ["starting", "working", "waiting", "idle", "exited"] {
                let state = SavedState {
                    main_session: Some(StoredMain {
                        tool: tool.to_string(),
                        status: status.to_string(),
                        ..main_record()
                    }),
                    ..SavedState::default()
                };
                let text = serde_json::to_string_pretty(&state).unwrap();
                assert_eq!(
                    load_bytes(text.as_bytes()),
                    LoadOutcome::Valid(state),
                    "{tool} {status}"
                );
            }
        }
    }

    #[test]
    fn a_version_14_file_loads_with_no_main_session_and_the_setting_on_and_keeps_everything() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = serde_json::to_string_pretty(&v14_value()).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        let state = loaded.state;
        assert_eq!(state.version, 14);
        assert_eq!(state.main_session, None);
        assert!(state.settings.main_session);
        assert_eq!(state.projects, two_projects());
        assert_eq!(state.sessions, vec![stored_session(1, 1, "fix")]);
        assert_eq!(
            StoredSettings {
                main_session: true,
                ..non_default_settings()
            },
            state.settings
        );
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn files_of_every_older_version_load_with_the_main_session_defaults() {
        let v5 =
            "{\"version\":5,\"next_project_id\":1,\"projects\":[],\"next_session_id\":1,\"sessions\":[]}"
                .to_string();
        let v11 = v14_default_text()
            .replacen("\"version\": 14", "\"version\": 11", 1)
            .replacen("    \"animation\": true,\n", "", 1)
            .replacen("      \"diagnostics\": [\n        \"i\"\n      ],\n", "", 1);
        let v10 = v14_default_text()
            .replacen("\"version\": 14", "\"version\": 10", 1)
            .replacen("    \"animation\": true,\n", "", 1);
        for (name, text) in [
            ("v14", v14_default_text()),
            (
                "v13",
                v14_default_text().replacen("\"version\": 14", "\"version\": 13", 1),
            ),
            (
                "v12",
                v14_default_text().replacen("\"version\": 14", "\"version\": 12", 1),
            ),
            ("v11", v11),
            ("v10", v10),
            ("v5", v5),
            ("v1", "{\"version\":1}".to_string()),
        ] {
            match load_text(&text).0 {
                LoadOutcome::Valid(state) => {
                    assert_eq!(state.main_session, None, "{name}");
                    assert!(state.settings.main_session, "{name}");
                }
                other => panic!("{name}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_version_15_file_carries_its_setting_and_loads_it() {
        for value in [true, false] {
            let text = DEFAULT_TEXT.replacen(
                "\"main_session\": true",
                &format!("\"main_session\": {value}"),
                1,
            );
            match load_text(&text).0 {
                LoadOutcome::Valid(state) => {
                    assert_eq!(state.version, 17);
                    assert_eq!(state.settings.main_session, value);
                    assert_eq!(Settings::from(&state.settings).main_session, value);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_version_15_file_missing_either_key_is_damaged_kept_aside_and_replaced_with_defaults() {
        let no_record = DEFAULT_TEXT.replacen("  \"main_session\": null,\n", "", 1);
        let no_setting = DEFAULT_TEXT.replacen("    \"main_session\": true,\n", "", 1);
        let not_boolean =
            DEFAULT_TEXT.replacen("\"main_session\": true", "\"main_session\": \"on\"", 1);
        for (name, text) in [
            ("no record", no_record),
            ("no setting", no_setting),
            ("setting not a boolean", not_boolean),
        ] {
            assert!(
                matches!(load_text(&text).0, LoadOutcome::Damaged { .. }),
                "{name}"
            );

            let tmp = tempfile::tempdir().unwrap();
            let location = location(&tmp);
            fs::write(&location.state_file, &text).unwrap();
            let loaded = load_or_create(&location, &clock()).unwrap();
            let damaged = loaded.damaged.unwrap_or_else(|| panic!("{name}"));
            assert_eq!(fs::read_to_string(&damaged.path).unwrap(), text, "{name}");
            assert_eq!(loaded.state, SavedState::default(), "{name}");
            assert_eq!(
                fs::read_to_string(&location.state_file).unwrap(),
                DEFAULT_TEXT,
                "{name}"
            );
        }
    }

    #[test]
    fn a_record_with_an_unknown_tool_or_status_is_dropped_with_no_notice_and_the_rest_loads() {
        for (name, tool, status) in [
            ("tool", "emacs", "idle"),
            ("empty tool", "", "idle"),
            ("status", "claude", "napping"),
            ("empty status", "claude", ""),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let location = location(&tmp);
            let mut value = serde_json::to_value(SavedState {
                next_project_id: 3,
                projects: two_projects(),
                next_session_id: 2,
                sessions: vec![stored_session(1, 1, "fix")],
                settings: non_default_settings(),
                ..SavedState::default()
            })
            .unwrap();
            value["main_session"] = serde_json::json!({
                "tool": tool,
                "status": status,
                "status_since": null,
                "created_at": 1,
            });
            let text = serde_json::to_string_pretty(&value).unwrap();
            fs::write(&location.state_file, &text).unwrap();

            let loaded = load_or_create(&location, &clock()).unwrap();

            assert_eq!(loaded.damaged, None, "{name}");
            assert_eq!(loaded.state.main_session, None, "{name}");
            assert_eq!(loaded.state.projects, two_projects(), "{name}");
            assert_eq!(loaded.state.sessions.len(), 1, "{name}");
            assert_eq!(loaded.state.settings, non_default_settings(), "{name}");
            assert_eq!(
                fs::read_to_string(&location.state_file).unwrap(),
                text,
                "{name}"
            );
        }
    }

    // ---- version 17 (026): `next_session` and `previous_session` ----

    /// The `key_bindings` of a version-16 file with Detach on `detach`.
    fn v16_bindings(detach: &str) -> serde_json::Map<String, serde_json::Value> {
        let mut value: serde_json::Value = serde_json::from_str(&v16_default_text()).unwrap();
        let bindings = value["settings"]["key_bindings"].as_object_mut().unwrap();
        bindings.insert("detach".to_string(), serde_json::json!([detach]));
        bindings.clone()
    }

    fn switch_keys(bindings: &serde_json::Map<String, serde_json::Value>) -> (String, String) {
        let text = |id: &str| bindings[id][0].as_str().unwrap().to_string();
        (text("next_session"), text("previous_session"))
    }

    #[test]
    fn the_switch_keys_take_their_defaults_when_detach_does_not_hold_them() {
        let mut bindings = v16_bindings("Ctrl+]");
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("Alt+.".into(), "Alt+,".into()));
    }

    #[test]
    fn the_switch_keys_step_over_the_saved_detach_key() {
        let mut bindings = v16_bindings("Alt+.");
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("Alt+>".into(), "Alt+,".into()));

        let mut bindings = v16_bindings("Alt+,");
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("Alt+.".into(), "Alt+<".into()));

        // Detach on `F12`: Next keeps `Alt+.`; Detach on `Alt+>`: still `Alt+.`.
        let mut bindings = v16_bindings("F12");
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("Alt+.".into(), "Alt+,".into()));
    }

    #[test]
    fn a_main_list_key_does_not_block_a_switch_key() {
        // C-22: a host key may share a key with a main-list action.
        let mut bindings = v16_bindings("Ctrl+]");
        bindings.insert("fold".to_string(), serde_json::json!(["Alt+."]));
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("Alt+.".into(), "Alt+,".into()));
    }

    #[test]
    fn an_id_the_file_already_holds_is_left_as_it_is() {
        let mut bindings = v16_bindings("Ctrl+]");
        bindings.insert("next_session".to_string(), serde_json::json!(["F5"]));
        insert_switch_keys(&mut bindings);
        assert_eq!(switch_keys(&bindings), ("F5".into(), "Alt+,".into()));
    }

    // ---- version 16 (024): `settings.main_events` and `settings.heartbeat_minutes` ----

    /// The default state of version 16 as a version-15 file: neither key of version 16, numbered 15.
    fn v15_default_text() -> String {
        v16_default_text()
            .replacen("\"version\": 16", "\"version\": 15", 1)
            .replacen("    \"main_events\": true,\n", "", 1)
            .replacen("    \"heartbeat_minutes\": 15,\n", "", 1)
    }

    /// A version-15 file holding a project, a session, a main session record and non-default
    /// settings, with neither key version 16 added.
    fn v15_value() -> serde_json::Value {
        let state = SavedState {
            version: 15,
            next_project_id: 3,
            projects: two_projects(),
            next_session_id: 2,
            sessions: vec![stored_session(1, 1, "fix")],
            main_session: Some(main_record()),
            settings: StoredSettings {
                main_session: false,
                ..non_default_settings()
            },
        };
        let mut value = serde_json::to_value(state).unwrap();
        let settings = value["settings"].as_object_mut().unwrap();
        settings.remove("main_events");
        settings.remove("heartbeat_minutes");
        value
    }

    #[test]
    fn a_version_15_file_loads_with_the_event_defaults_and_keeps_everything() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = serde_json::to_string_pretty(&v15_value()).unwrap();
        fs::write(&location.state_file, &text).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        let state = loaded.state;
        assert_eq!(state.version, 15);
        assert!(state.settings.main_events);
        assert_eq!(state.settings.heartbeat_minutes, 15);
        assert_eq!(state.projects, two_projects());
        assert_eq!(state.sessions, vec![stored_session(1, 1, "fix")]);
        assert_eq!(state.main_session, Some(main_record()));
        assert_eq!(
            StoredSettings {
                main_session: false,
                ..non_default_settings()
            },
            state.settings
        );
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn files_of_every_older_version_load_with_the_event_defaults() {
        let v5 =
            "{\"version\":5,\"next_project_id\":1,\"projects\":[],\"next_session_id\":1,\"sessions\":[]}"
                .to_string();
        let v14 = v15_default_text()
            .replacen("\"version\": 15", "\"version\": 14", 1)
            .replacen("  \"main_session\": null,\n", "", 1)
            .replacen("    \"main_session\": true,\n", "", 1);
        for (name, text) in [
            ("v15", v15_default_text()),
            ("v14", v14.clone()),
            (
                "v13",
                v14.replacen("\"version\": 14", "\"version\": 13", 1)
                    .replacen("    \"animation\": true,\n", "", 1),
            ),
            ("v5", v5),
            ("v1", "{\"version\":1}".to_string()),
        ] {
            match load_text(&text).0 {
                LoadOutcome::Valid(state) => {
                    assert!(state.settings.main_events, "{name}");
                    assert_eq!(state.settings.heartbeat_minutes, 15, "{name}");
                }
                other => panic!("{name}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_version_16_file_with_both_keys_loads_as_is() {
        for (main_events, minutes) in [(true, 15), (false, 0), (true, 1440), (false, 1)] {
            let text = DEFAULT_TEXT
                .replacen(
                    "\"main_events\": true",
                    &format!("\"main_events\": {main_events}"),
                    1,
                )
                .replacen(
                    "\"heartbeat_minutes\": 15",
                    &format!("\"heartbeat_minutes\": {minutes}"),
                    1,
                );
            match load_text(&text).0 {
                LoadOutcome::Valid(state) => {
                    assert_eq!(state.version, 17);
                    assert_eq!(state.settings.main_events, main_events);
                    assert_eq!(state.settings.heartbeat_minutes, minutes);
                    let settings = Settings::from(&state.settings);
                    assert_eq!(settings.main_events, main_events);
                    assert_eq!(settings.heartbeat_minutes.get(), minutes);
                    assert_eq!(serde_json::to_string_pretty(&state).unwrap() + "\n", text);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn an_invalid_heartbeat_minutes_loads_15_keeps_the_rest_and_gives_no_notice() {
        let v17 = || {
            serde_json::to_value(SavedState {
                next_project_id: 3,
                projects: two_projects(),
                next_session_id: 2,
                sessions: vec![stored_session(1, 1, "fix")],
                settings: non_default_settings(),
                ..SavedState::default()
            })
            .unwrap()
        };
        let v14 = || {
            let mut value = v14_value();
            value["settings"]
                .as_object_mut()
                .unwrap()
                .insert("heartbeat_minutes".to_string(), serde_json::Value::Null);
            value
        };
        let v16 = || {
            let mut value = v17();
            value["version"] = serde_json::json!(16);
            let bindings = value["settings"]["key_bindings"].as_object_mut().unwrap();
            bindings.remove("next_session");
            bindings.remove("previous_session");
            value
        };
        for (version, base) in [(17, v17()), (16, v16()), (15, v15_value()), (14, v14())] {
            for bad in [
                serde_json::json!(2000),
                serde_json::json!(1441),
                serde_json::json!(-1),
                serde_json::json!("15"),
                serde_json::json!(1.5),
                serde_json::json!(null),
            ] {
                let tmp = tempfile::tempdir().unwrap();
                let location = location(&tmp);
                let mut value = base.clone();
                value["settings"]["heartbeat_minutes"] = bad.clone();
                let text = serde_json::to_string_pretty(&value).unwrap();
                fs::write(&location.state_file, &text).unwrap();

                let loaded = load_or_create(&location, &clock()).unwrap();

                let name = format!("v{version} {bad}");
                assert_eq!(loaded.damaged, None, "{name}");
                assert_eq!(loaded.state.version, version, "{name}");
                assert_eq!(loaded.state.settings.heartbeat_minutes, 15, "{name}");
                assert_eq!(loaded.state.settings.theme, "dark", "{name}");
                assert_eq!(loaded.state.settings.session_limit, 7, "{name}");
                assert_eq!(loaded.state.projects, two_projects(), "{name}");
                assert_eq!(loaded.state.sessions.len(), 1, "{name}");
                assert_eq!(
                    fs::read_to_string(&location.state_file).unwrap(),
                    text,
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_version_16_file_missing_either_key_or_with_a_non_boolean_is_damaged_kept_aside_and_replaced_with_defaults()
     {
        let no_events = DEFAULT_TEXT.replacen("    \"main_events\": true,\n", "", 1);
        let no_heartbeat = DEFAULT_TEXT.replacen("    \"heartbeat_minutes\": 15,\n", "", 1);
        let not_boolean =
            DEFAULT_TEXT.replacen("\"main_events\": true", "\"main_events\": \"on\"", 1);
        for (name, text) in [
            ("no main_events", no_events),
            ("no heartbeat_minutes", no_heartbeat),
            ("main_events not a boolean", not_boolean),
        ] {
            assert!(
                matches!(load_text(&text).0, LoadOutcome::Damaged { .. }),
                "{name}"
            );

            let tmp = tempfile::tempdir().unwrap();
            let location = location(&tmp);
            fs::write(&location.state_file, &text).unwrap();
            let loaded = load_or_create(&location, &clock()).unwrap();
            let damaged = loaded.damaged.unwrap_or_else(|| panic!("{name}"));
            assert_eq!(fs::read_to_string(&damaged.path).unwrap(), text, "{name}");
            assert_eq!(loaded.state, SavedState::default(), "{name}");
            assert_eq!(
                fs::read_to_string(&location.state_file).unwrap(),
                DEFAULT_TEXT,
                "{name}"
            );
        }
    }

    #[test]
    fn the_event_settings_round_trip_through_the_stored_settings() {
        let settings = Settings {
            main_events: false,
            heartbeat_minutes: HeartbeatMinutes::parse("0").unwrap(),
            ..Settings::default()
        };
        let stored = StoredSettings::from(&settings);
        assert!(!stored.main_events);
        assert_eq!(stored.heartbeat_minutes, 0);
        assert_eq!(Settings::from(&stored), settings);
    }

    #[test]
    fn a_version_18_file_is_newer_and_stays_byte_identical() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        let text = DEFAULT_TEXT.replacen("\"version\": 17", "\"version\": 18", 1);
        fs::write(&location.state_file, &text).unwrap();

        assert_eq!(
            load(&location.state_file, &location.worktrees),
            LoadOutcome::Newer { found: 18 }
        );
        let result = load_or_create(&location, &clock());
        assert!(
            matches!(
                result,
                Err(LaunchError::StateFromNewerVersion {
                    found: 18,
                    supported: 17,
                    ..
                })
            ),
            "{result:?}"
        );
        assert_eq!(fs::read_to_string(&location.state_file).unwrap(), text);
    }

    #[test]
    fn the_location_names_the_main_folder_under_the_root() {
        let location = StateLocation::new(PathBuf::from("/h/.oxherd"));
        assert_eq!(location.main, PathBuf::from("/h/.oxherd/main"));
    }

    // ---- import_legacy (feature 019, US4) ----

    /// A prepared location under `tmp`, and an old folder beside it.
    fn legacy_setup(tmp: &Path) -> (StateLocation, PathBuf) {
        let location = StateLocation::new(tmp.join("home/.oxherd"));
        prepare_dir(&location).unwrap();
        let old = tmp.join("old");
        fs::create_dir_all(&old).unwrap();
        (location, old)
    }

    const OLD_BYTES: &[u8] = b"{\"version\":12,\"marker\":\"old\"}";

    #[test]
    fn import_legacy_copies_a_regular_file_as_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        fs::write(old.join("state.json"), OLD_BYTES).unwrap();

        let from = import_legacy(&location, Some(&old)).unwrap();

        assert_eq!(from, Some(old.join("state.json")));
        assert_eq!(fs::read(&location.state_file).unwrap(), OLD_BYTES);
        assert_eq!(mode_of(&location.state_file), 0o600);
        assert_eq!(fs::read(old.join("state.json")).unwrap(), OLD_BYTES);
        assert!(!location.temp_file.exists());
    }

    #[test]
    fn import_legacy_copies_through_a_link_to_a_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        let target = tmp.path().join("elsewhere.json");
        fs::write(&target, OLD_BYTES).unwrap();
        std::os::unix::fs::symlink(&target, old.join("state.json")).unwrap();

        let from = import_legacy(&location, Some(&old)).unwrap();

        assert_eq!(from, Some(old.join("state.json")));
        assert_eq!(fs::read(&location.state_file).unwrap(), OLD_BYTES);
        assert!(
            !fs::symlink_metadata(&location.state_file)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn import_legacy_copies_bytes_without_parsing_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        fs::write(old.join("state.json"), b"not json at all").unwrap();

        import_legacy(&location, Some(&old)).unwrap();

        assert_eq!(fs::read(&location.state_file).unwrap(), b"not json at all");
    }

    #[test]
    fn import_legacy_is_a_no_op_when_the_new_state_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        fs::write(&location.state_file, b"new").unwrap();
        fs::write(old.join("state.json"), OLD_BYTES).unwrap();

        assert_eq!(import_legacy(&location, Some(&old)).unwrap(), None);
        assert_eq!(fs::read(&location.state_file).unwrap(), b"new");
    }

    #[test]
    fn import_legacy_is_a_no_op_when_the_new_state_is_a_broken_link_and_the_old_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        std::os::unix::fs::symlink(tmp.path().join("gone"), &location.state_file).unwrap();
        // A folder that cannot be read at all: reading it would be an error, not a no-op.
        let unreadable = tmp.path().join("no-such-old-folder");

        assert_eq!(import_legacy(&location, Some(&unreadable)).unwrap(), None);
        assert_eq!(import_legacy(&location, Some(&old)).unwrap(), None);
        assert!(
            fs::symlink_metadata(&location.state_file)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn import_legacy_is_a_no_op_when_the_old_file_is_absent_or_not_a_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());

        assert_eq!(import_legacy(&location, None).unwrap(), None);
        assert_eq!(import_legacy(&location, Some(&old)).unwrap(), None);

        fs::create_dir(old.join("state.json")).unwrap();
        assert_eq!(import_legacy(&location, Some(&old)).unwrap(), None);
        fs::remove_dir(old.join("state.json")).unwrap();

        std::os::unix::fs::symlink(tmp.path().join("gone"), old.join("state.json")).unwrap();
        assert_eq!(import_legacy(&location, Some(&old)).unwrap(), None);

        assert!(!location.state_file.exists());
        assert!(!location.temp_file.exists());
    }

    #[test]
    fn import_legacy_never_reads_the_other_old_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (location, old) = legacy_setup(tmp.path());
        fs::write(old.join("state.json"), OLD_BYTES).unwrap();
        for name in [
            "activity.log",
            "oxherd.lock",
            "state.json.damaged-20260101T000000Z",
        ] {
            fs::write(old.join(name), b"other").unwrap();
        }

        import_legacy(&location, Some(&old)).unwrap();

        let mut names: Vec<_> = fs::read_dir(&location.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["state.json"]);
        assert_eq!(fs::read(old.join("activity.log")).unwrap(), b"other");
    }

    #[test]
    fn import_legacy_failure_leaves_no_state_and_no_temp_and_the_old_bytes() {
        for stop_after in [WriteStep::TempWritten, WriteStep::TempFlushed] {
            let tmp = tempfile::tempdir().unwrap();
            let (location, old) = legacy_setup(tmp.path());
            fs::write(old.join("state.json"), OLD_BYTES).unwrap();

            let err = import_legacy_with(&location, Some(&old), &mut |step| {
                if step == stop_after {
                    Err(io::Error::other("disk full"))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();

            assert!(
                matches!(
                    &err,
                    LaunchError::StateCopyFailed { from, to_dir, source }
                        if *from == old.join("state.json")
                            && *to_dir == location.dir
                            && source.to_string() == "disk full"
                ),
                "{err:?}"
            );
            assert!(!location.state_file.exists(), "{stop_after:?}");
            assert!(!location.temp_file.exists(), "{stop_after:?}");
            assert_eq!(fs::read(old.join("state.json")).unwrap(), OLD_BYTES);
        }
    }
}
