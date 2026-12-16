//! Main screen state and event loop.

pub mod bindings_screen;
pub mod editor;
pub mod form;
pub mod help_screen;
pub mod input;
pub mod keys;
pub mod mouse;
pub mod render;
pub mod settings_screen;
pub mod terminal;
#[cfg(test)]
pub(crate) mod testing;
pub mod theme;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent,
};

use crate::adapters::{AgentTool, ToolLookup, ToolPresence};
use crate::clock::Clock;
use crate::process::{GroupSignals, PollTimer, SignalOutcome};
use crate::projects::availability::{DirState, dir_state};
use crate::projects::name::{NameError, validate_name};
pub use crate::projects::path::PathContext;
use crate::projects::path::interpret_path;
use crate::projects::probe::DirProbe;
use crate::projects::{Duplicate, Project, ProjectId, ProjectList};
use crate::session_host::config::hint_text;
use crate::session_host::{
    AgentState, AttachClient, CreateRequest, FinalOutput, Handle, HostFailure, Liveness, Screens,
    SessionGateway,
};
use crate::sessions::name::{propose_name, validate_session_name};
use crate::sessions::prompt::PromptText;
use crate::sessions::stop::{
    SessionTiming, StopStep, StopThen, Stopping, UnassignedStop, decide, step,
};
use crate::sessions::unassigned::{UnassignedList, display_host_name};
use crate::sessions::{Session, SessionId, SessionList, SessionStatus, ToolId};
use crate::settings::Settings;
use crate::status::bell::{BellState, Candidate, qualifies};
use crate::status::wake::WakeSpan;
use crate::status::{Displayed, HOLD, Observation, Preview};
use crate::store::{DamagedCopy, SaveError, SavedState, StateLocation, StateSink};
use crate::workspace::{
    Availability, CreateError, CreatePlan, Inspection, Remaining, RemovalReport, RollbackReport,
    Workspace, WorkspaceGateway,
};

use self::editor::{PromptEditor, TooLong};
use self::form::{FormFocus, FormIsolation, SessionForm, ToolChoice};
use self::help_screen::{HelpKey, HelpView};
use self::input::TextInput;
use self::keys::{Action, Key, KeyBindings, is_force_quit};
use self::mouse::{ClickPair, DOUBLE_CLICK, DrawnLine, DrawnList, MouseIntent};
use self::settings_screen::{SettingsItem, SettingsKey, SettingsView};
use self::terminal::{BellOutput, CrosstermControl, NoScreen, Screen, TerminalSession};
use self::theme::{Theme, ThemeSignal};

/// What a notice reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    MissingTools,
    DamagedState,
    /// The session host disappeared while sessions were live (FR-018).
    HostLost,
    /// A save of the project list failed or could not be confirmed.
    StateWrite,
    /// The session host could not be asked which agents run; at most one exists.
    HostQuery,
    /// A refusal or an outcome of a session action.
    Session,
    /// A duplicate add or a refused removal.
    Project,
}

/// When a notice leaves the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dismiss {
    /// Stays for the whole run.
    Never,
    /// Goes away on the next key press that is not Quit.
    OnNextNonQuitKey,
}

/// A message shown above the key summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// The first line is the manager's summary; the lines after it are verbatim detail.
    pub lines: Vec<String>,
    pub dismiss: Dismiss,
}

impl Notice {
    /// The notice for tools that were not found, or `None` when every tool was.
    ///
    /// One missing tool is named with what it blocks; with every tool missing, the notice says
    /// that no session can be created at all. (With two supported tools, those are the only
    /// cases.)
    pub fn missing_tools(tools: &[ToolPresence]) -> Option<Self> {
        let missing: Vec<&ToolPresence> =
            tools.iter().filter(|tool| tool.found.is_none()).collect();
        let line = match missing.as_slice() {
            [] => return None,
            [tool] => format!(
                "{name} ({command}) not found: sessions using {name} cannot be created; install it and restart oxherd",
                name = tool.display_name,
                command = tool.command,
            ),
            _ => {
                let listed: Vec<String> = tools
                    .iter()
                    .map(|tool| format!("{}: {}", tool.display_name, tool.command))
                    .collect();
                let names: Vec<&str> = tools.iter().map(|tool| tool.display_name).collect();
                format!(
                    "No supported agent tool found ({}): no sessions can be created; install {} and restart oxherd",
                    listed.join(", "),
                    names.join(" or "),
                )
            }
        };
        Some(Self {
            kind: NoticeKind::MissingTools,
            lines: vec![line],
            dismiss: Dismiss::Never,
        })
    }

    /// The notice for a saved state that could not be read: what happened, that the damaged file
    /// was kept unchanged and where, and what to do next (FR-012, FR-026). The reason follows,
    /// verbatim, one line per line of the error.
    pub fn damaged_state(copy: &DamagedCopy) -> Self {
        let summary = format!(
            "Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at {}. Running agents with no record are listed under Unassigned; add your projects again with a.",
            copy.path.display()
        );
        let mut lines = vec![summary];
        lines.extend(copy.error.lines().map(str::to_string));
        Self {
            kind: NoticeKind::DamagedState,
            lines,
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// The session host disappeared while something was live: what happened to the sessions, what
    /// was left on disk, and what to do next (FR-019, FR-021).
    pub fn host_lost() -> Self {
        Self {
            kind: NoticeKind::HostLost,
            lines: vec!["The session host (tmux) is gone, and the agents it held have ended: their sessions are lost and now show Exited. oxherd does not recover them automatically. Saved sessions, and the workspaces and branches of isolated sessions, were left on disk. Delete the Exited sessions with X, then create new ones with n.".to_string()],
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// M-DUP: the path is already registered; the existing project was selected instead.
    pub fn duplicate_project(existing: &Project) -> Self {
        Self {
            kind: NoticeKind::Project,
            lines: vec![format!(
                "{} is already registered as \"{}\"; selected it",
                existing.path, existing.name
            )],
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// M-REFUSE: the project still has sessions, so it was not removed.
    pub fn remove_refused(project: &Project, sessions: u64) -> Self {
        let count = if sessions == 1 {
            "1 session".to_string()
        } else {
            format!("{sessions} sessions")
        };
        Self {
            kind: NoticeKind::Project,
            lines: vec![format!(
                "Cannot remove \"{}\": it has {count}. Nothing was changed. Delete its sessions first.",
                project.name
            )],
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// M-SAVE as a notice (fold and remove): the change was not applied.
    pub fn save_failed(location: &StateLocation, source: &io::Error) -> Self {
        Self::state_write(save_failed_lines(location, source))
    }

    /// M-SET-SAVE: a settings change was not saved, so nothing changed. `old` is the value as
    /// Settings shows it.
    pub fn setting_save_failed(
        location: &StateLocation,
        item: SettingsItem,
        old: &str,
        source: &io::Error,
    ) -> Self {
        let item = item.saved_name();
        let summary = format!(
            "Could not save the {item} setting to {}. Nothing was changed: {item} stays {old}. Free disk space or fix permissions on {}, then try again.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// M-KB-SAVE: a key-bindings change was not saved, so the previous bindings stay in force.
    pub fn key_bindings_save_failed(location: &StateLocation, source: &io::Error) -> Self {
        let summary = format!(
            "Could not save the key bindings to {}. Nothing was changed: the previous key bindings stay in force. Free disk space or fix permissions on {}, then try again.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// M-SAVE-UNCONFIRMED: the file was replaced but the directory flush failed.
    pub fn save_unconfirmed(location: &StateLocation, source: &io::Error) -> Self {
        let summary = format!(
            "The project list was saved to {}, but the save could not be confirmed on disk. The change is shown, but may be lost if the machine stops before the next save. Check free space and permissions on {}.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// M-RECHECK-SAVE: the launch re-check could not save the repository flags it found.
    pub fn recheck_save_failed(location: &StateLocation, source: &io::Error) -> Self {
        let summary = format!(
            "Could not save updated repository flags to {}. Saved state was left unchanged; the updated flags are used for this run only. Free disk space or fix permissions on {}, then restart oxherd.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// M-P-MISSING: New session or Quick prompt on a project whose directory is missing.
    pub fn project_missing(name: &str, path: &str) -> Self {
        Self::session(vec![project_missing_line(name, path)])
    }

    /// M-P-MISSING-DELETED: a session of a missing project was deleted; its workspace folder and
    /// branch were left in place because the project directory could not be reached.
    pub fn deleted_project_missing(name: &str, workspace: &Workspace, path: &str) -> Self {
        Self::session(vec![format!(
            "Deleted session \"{name}\". Its workspace folder {} and branch {} were not cleaned up because the project directory {path} is missing; remove them yourself if you no longer need them.",
            workspace.path.display(),
            workspace.branch,
        )])
    }

    /// M-S-LIMIT: no session can be created while the limit is reached.
    pub fn session_limit(count: usize, limit: usize, bindings: &KeyBindings) -> Self {
        Self::session(vec![limit_line(count, limit, bindings)])
    }

    /// M-S-NO-TOOL: none of the tools a session can use is installed. `commands` are the names
    /// that were looked for and `names` the display names, in the same order.
    pub fn no_tool(commands: &[&str], names: &[&str], bindings: &KeyBindings) -> Self {
        let new_session = bindings.key_for(Action::NewSession).unwrap_or_default();
        Self::session(vec![format!(
            "Cannot create a session: no supported agent tool is installed (looked for: {}). Nothing was created. Install {}, then press {new_session} again.",
            commands.join(", "),
            names.join(" or ")
        )])
    }

    /// M-S-EXITED: Stop or the Quick prompt on a session whose agent has ended. The keys are
    /// the ones bound to Attach and Remove.
    pub fn session_exited(name: &str, bindings: &KeyBindings) -> Self {
        let attach = bindings.key_for(Action::Attach).unwrap_or_default();
        let remove = bindings.key_for(Action::Remove).unwrap_or_default();
        Self::session(vec![format!(
            "\"{name}\" has exited; press {attach} to view its last output, or {remove} to delete it."
        )])
    }

    /// M-S-ENDED: the agent ended while the user was attached to it.
    pub fn session_ended(name: &str, bindings: &KeyBindings) -> Self {
        let remove = bindings.key_for(Action::Remove).unwrap_or_default();
        Self::session(vec![format!(
            "The agent in \"{name}\" ended. The session is now Exited; press {remove} to delete it."
        )])
    }

    /// M-S-STOPPING: Attach, Stop, or Delete on a session whose agent is being ended.
    pub fn session_stopping(name: &str) -> Self {
        Self::session(vec![session_stopping_line(name)])
    }

    /// M-S-KILL-FAILED: the agent could not be ended, so the session was left running. `detail` is
    /// the OS text, when there is one.
    pub fn kill_failed(name: &str, detail: Option<&str>) -> Self {
        let summary = format!(
            "Could not end the agent in \"{name}\". The session was left running. Try Stop again, or end the process yourself."
        );
        Self::session(match detail {
            Some(detail) => with_detail_lines(summary, detail),
            None => vec![summary],
        })
    }

    /// M-S-SAVE-DELETE: the record could not be removed from saved state, so it was kept.
    pub fn delete_failed(
        name: &str,
        location: &StateLocation,
        source: &io::Error,
        bindings: &KeyBindings,
    ) -> Self {
        let remove = bindings.key_for(Action::Remove).unwrap_or_default();
        let summary = format!(
            "Could not delete \"{name}\": saved state could not be written to {}. The session was kept and saved state was left unchanged. Free disk space or fix permissions on {}, then press {remove} again.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// M-W-AUTO-REMAINS: the agent ended before it changed anything, but removing its workspace
    /// failed in part. `report` holds what is still on disk and git's or the OS's text for each.
    pub fn workspace_auto_remains(
        name: &str,
        report: &RemovalReport,
        bindings: &KeyBindings,
    ) -> Self {
        let remove = bindings.key_for(Action::Remove).unwrap_or_default();
        let summary = format!(
            "The agent in \"{name}\" ended before it changed anything, but its workspace could not be removed. Still on disk: {}. The session is Exited; press {remove} to delete it.",
            remaining_items(&report.remaining),
        );
        let mut lines = vec![summary];
        lines.extend(remaining_detail_lines(&report.remaining));
        Self::session(lines)
    }

    /// M-W-REMAINS, M-W-GONE-BRANCH, or M-W-GONE-ALL: what a Delete found or left of the
    /// workspace of `name`. `None` when everything was present and removed, which says nothing.
    pub fn workspace_deleted(
        name: &str,
        workspace: &Workspace,
        report: &RemovalReport,
    ) -> Option<Self> {
        let target = workspace.path.display();
        let branch = &workspace.branch;
        let registration = if report.stale_registration_removed {
            "the stale registration and "
        } else {
            ""
        };
        if !report.remaining.is_empty() {
            let summary = format!(
                "Deleted \"{name}\", but part of its workspace could not be removed. Still on disk: {}. Nothing else was changed. Remove them yourself when you no longer need them.",
                remaining_items(&report.remaining),
            );
            let mut lines = vec![summary];
            lines.extend(remaining_detail_lines(&report.remaining));
            return Some(Self::session(lines));
        }
        if !report.folder_already_gone {
            return None;
        }
        let summary = if report.branch_already_gone {
            let registration = if report.stale_registration_removed {
                "; removed the stale registration"
            } else {
                ""
            };
            format!(
                "Deleted \"{name}\". Its workspace folder {target} and branch {branch} were already gone{registration}."
            )
        } else {
            format!(
                "Deleted \"{name}\". Its workspace folder {target} was already gone; removed {registration}the leftover branch {branch}."
            )
        };
        Some(Self::session(vec![summary]))
    }

    /// M-S-HOST-QUERY: the host could not say which agents run, so no status changed.
    pub fn host_query(failure: &HostFailure) -> Self {
        Self {
            kind: NoticeKind::HostQuery,
            lines: with_detail_lines(
                "Could not ask the session host which agents are running. Session statuses were left unchanged. oxherd asks again every half second; if this keeps happening, quit and restart oxherd.".to_string(),
                &failure.detail,
            ),
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// M-L-SCREENS: the host could not capture the agents' screens, so no status changed.
    pub fn screens_failed(failure: &HostFailure) -> Self {
        Self {
            kind: NoticeKind::HostQuery,
            lines: with_detail_lines(
                "Could not read the agents' screens from the session host. Session statuses were left unchanged. oxherd tries again every half second; if this keeps happening, quit and restart oxherd.".to_string(),
                &failure.detail,
            ),
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    /// M-L-NONE-WAITING: `w` found no Waiting session.
    pub fn none_waiting() -> Self {
        Self::session(vec!["No session is waiting.".to_string()])
    }

    /// M-S-SAVE-STATUS: new statuses are shown but could not be written.
    pub fn save_status_failed(location: &StateLocation, source: &io::Error) -> Self {
        let summary = format!(
            "Could not save session statuses to {}. The new statuses are shown, but saved state was left unchanged; they are saved with the next change. Free disk space or fix permissions on {}.",
            location.state_file.display(),
            location.dir.display(),
        );
        Self::state_write(with_os_lines(summary, source))
    }

    /// FR-025 sent: a Quick prompt reached the session host. The text is never repeated.
    pub fn prompt_sent(name: &str) -> Self {
        Self::session(vec![format!("Prompt sent to \"{name}\".")])
    }

    /// FR-025 held: a Quick prompt to a Starting session is kept until the agent is ready.
    pub fn prompt_held(name: &str) -> Self {
        Self::session(vec![format!(
            "Prompt held for \"{name}\"; it will be sent when the agent is ready."
        )])
    }

    /// FR-025 held prompt delivered: the observation tick sent it.
    pub fn held_prompt_sent(name: &str) -> Self {
        Self::session(vec![format!("Held prompt sent to \"{name}\".")])
    }

    /// FR-025 held prompt delivery failure, raised once per prompt. `failure.detail` is the
    /// host's text, verbatim.
    pub fn held_prompt_failed(name: &str, failure: &HostFailure) -> Self {
        Self::session(vec![format!(
            "Could not send the held prompt to \"{name}\": {}. It stays held and will be retried; attach to check the agent.",
            failure.detail
        )])
    }

    fn session(lines: Vec<String>) -> Self {
        Self {
            kind: NoticeKind::Session,
            lines,
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }

    fn state_write(lines: Vec<String>) -> Self {
        Self {
            kind: NoticeKind::StateWrite,
            lines,
            dismiss: Dismiss::OnNextNonQuitKey,
        }
    }
}

/// M-SAVE: the summary line, then the OS error verbatim, one line per line of the error.
/// Shown inline under the add and rename inputs, and as a notice for fold and remove.
pub fn save_failed_lines(location: &StateLocation, source: &io::Error) -> Vec<String> {
    let summary = format!(
        "Could not save the project list to {}. The project list was left unchanged. Free disk space or fix permissions on {}, then try again.",
        location.state_file.display(),
        location.dir.display(),
    );
    with_os_lines(summary, source)
}

/// M-S-STOPPING: the one text of the notice and of the Quick prompt input (003 verbatim).
pub fn session_stopping_line(name: &str) -> String {
    format!("\"{name}\" is being stopped; wait until it shows Exited.")
}

/// FR-025 second pending refused: the input stays open.
pub fn prompt_already_held_line(name: &str) -> String {
    format!(
        "\"{name}\" already has a held prompt; this one was not sent. Your text is still here; Esc discards it."
    )
}

/// FR-025 exited during input: the input stays open.
pub fn prompt_exited_line(name: &str) -> String {
    format!("\"{name}\" has exited; nothing was sent. Your text is still here; Esc discards it.")
}

/// FR-025 delivery failure: the input stays open. `detail` is the host's text, verbatim.
pub fn prompt_send_failed_line(name: &str, detail: &str) -> String {
    format!(
        "Could not send to \"{name}\": {detail}. Nothing was sent; your text is still here. Try again, or Esc to discard it."
    )
}

/// FR-025 selection warning, shown inside the input while the agent asks for a selection.
pub fn prompt_selection_line(name: &str) -> String {
    format!(
        "\"{name}\" is asking for a selection; typed text may not answer it. Esc, then Enter on the session to attach."
    )
}

/// FR-025 limit refused, in the input or in the form.
pub fn prompt_limit_line() -> String {
    "Text is limited to 50,000 characters; that addition was not inserted. Shorten the text or paste a smaller part."
        .to_string()
}

fn with_os_lines(summary: String, source: &io::Error) -> Vec<String> {
    with_detail_lines(summary, &source.to_string())
}

/// The summary line, then `detail` verbatim, one line per line of it.
fn with_detail_lines(summary: String, detail: &str) -> Vec<String> {
    let mut lines = vec![summary];
    lines.extend(detail.lines().map(str::to_string));
    lines
}

/// M-S-LIMIT.
fn limit_line(count: usize, limit: usize, bindings: &KeyBindings) -> String {
    let settings = bindings.key_for(Action::Settings).unwrap_or_default();
    format!(
        "Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press {settings})."
    )
}

/// M-P-MISSING: the one text of the refusal notice and of the form's inline error line.
pub fn project_missing_line(name: &str, path: &str) -> String {
    format!(
        "Cannot create a session in \"{name}\": its directory {path} no longer exists. Nothing was created. Restore or rename the directory back to {path} and the \"missing\" mark clears, or, once the project has no sessions, remove it from the list and add it again at its new location."
    )
}

/// M-S-NO-DIR: the project directory is gone or is not a directory; `source` is the OS error when
/// there was one.
fn no_dir_lines(path: &str, source: Option<&io::Error>) -> Vec<String> {
    let summary = format!(
        "Cannot create a session: {path} does not exist or is not a directory. Nothing was created. Restore the directory, then try again."
    );
    match source {
        Some(source) => with_os_lines(summary, source),
        None => vec![summary],
    }
}

/// M-S-START-TOOL: the executable `command` of the chosen tool, shown as `display_name`, is gone.
fn start_tool_lines(name: &str, command: &str, display_name: &str) -> Vec<String> {
    vec![format!(
        "Could not create session \"{name}\": the executable \"{command}\" was not found on PATH. Nothing was created and no agent is left running. Install {display_name}, then press Enter again."
    )]
}

/// M-S-START-TOOL for the tool `chosen` (the first session tool when the form has none).
fn missing_tool_lines(name: &str, chosen: Option<ToolId>, tools: &ToolLookup) -> Vec<String> {
    let commands = tools.commands();
    let names = tools.display_names();
    let at = chosen
        .and_then(|id| tools.ids().iter().position(|stored| *stored == id.as_str()))
        .unwrap_or(0);
    start_tool_lines(name, commands[at], names[at])
}

/// M-S-START-QUERY.
fn start_query_lines(name: &str, failure: &HostFailure) -> Vec<String> {
    with_detail_lines(
        format!(
            "Could not create session \"{name}\": the session host could not be asked which agents are running. Nothing was created and no agent is left running. Press Enter to try again; if this keeps happening, quit and restart oxherd."
        ),
        &failure.detail,
    )
}

/// M-S-START-HOST.
fn start_host_lines(name: &str, failure: &HostFailure) -> Vec<String> {
    with_detail_lines(
        format!(
            "Could not create session \"{name}\": the session host could not start the agent. Nothing was created and no agent is left running. Press Enter to try again, or press Esc to cancel."
        ),
        &failure.detail,
    )
}

/// M-S-START-SAVE.
fn start_save_lines(name: &str, location: &StateLocation, source: &io::Error) -> Vec<String> {
    with_os_lines(
        format!(
            "Could not create session \"{name}\": saved state could not be written to {}. Nothing was created and no agent is left running. Free disk space or fix permissions on {}, then press Enter again.",
            location.state_file.display(),
            location.dir.display(),
        ),
        source,
    )
}

/// M-S-ROLLBACK: the save failed and the agent that was started could not be ended. The OS text
/// of the failed kill comes first, then the one of the failed save.
fn rollback_lines(
    name: &str,
    location: &StateLocation,
    kill: &io::Error,
    save: &io::Error,
) -> Vec<String> {
    let mut lines = with_os_lines(
        format!(
            "Could not create session \"{name}\": saved state could not be written to {}, and the agent that was started could not be ended. Nothing was saved; the agent may still be running in the session host. Quit oxherd and end the process yourself.",
            location.state_file.display(),
        ),
        kill,
    );
    lines.extend(save.to_string().lines().map(str::to_string));
    lines
}

/// The items of M-W-REMAINS, comma-separated: `folder <path>` and `branch oxherd/<name>`, with
/// `(checked out at <path>)` when git named the worktree that holds the branch.
fn remaining_items(remaining: &[Remaining]) -> String {
    remaining
        .iter()
        .map(|item| match item {
            Remaining::Folder { path, .. } => format!("folder {}", path.display()),
            Remaining::Branch {
                name,
                checked_out_at: Some(path),
                ..
            } => format!("branch {name} (checked out at {})", path.display()),
            Remaining::Branch { name, .. } => format!("branch {name}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The verbatim text of each failed step, one line per line of it, in the order of `remaining`.
fn remaining_detail_lines(remaining: &[Remaining]) -> Vec<String> {
    remaining
        .iter()
        .flat_map(|item| match item {
            Remaining::Folder { detail, .. } | Remaining::Branch { detail, .. } => detail.lines(),
        })
        .map(str::to_string)
        .collect()
}

/// A workspace that could not be created (data-model.md "Creation failure"): the form it came
/// from, and what the dialog of FR-009 says. Transient; never saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateFailure {
    /// The form as it was confirmed, so `n` can reopen it with the same tool, name, and switch.
    pub form: SessionForm,
    /// The session name the workspace was for.
    pub name: String,
    /// The `<what failed>` clause.
    pub what: String,
    /// The verbatim git or OS text; `None` for a pre-check collision.
    pub detail: Option<String>,
    /// What undoing the attempt could not remove; empty means the repository is unchanged.
    pub leftovers: RollbackReport,
}

impl CreateFailure {
    fn new(form: &SessionForm, name: &str, error: CreateError) -> Self {
        let mut form = form.clone();
        form.errors.clear();
        Self {
            form,
            name: name.to_string(),
            what: error.what,
            detail: error.detail,
            leftovers: error.rollback,
        }
    }

    /// M-W-CREATE-FAILED followed by the verbatim text, or M-W-ROLLBACK followed by the verbatim
    /// text of each undo step that failed.
    pub fn lines(&self) -> Vec<String> {
        let name = &self.name;
        let what = &self.what;
        if self.leftovers.is_clean() {
            let summary = format!(
                "Could not create an isolated workspace for \"{name}\": {what}. Nothing was created and the repository is unchanged."
            );
            return match &self.detail {
                Some(detail) => with_detail_lines(summary, detail),
                None => vec![summary],
            };
        }
        let mut lines = vec![format!(
            "Could not create an isolated workspace for \"{name}\": {what}. Undoing the attempt also failed; these remain: {}. Remove them yourself, or press n or p to continue without them.",
            remaining_items(&self.leftovers.remaining),
        )];
        lines.extend(remaining_detail_lines(&self.leftovers.remaining));
        lines
    }
}

/// The sentence that ends the summary line of a start that failed after its workspace existed.
const WORKSPACE_REMOVED_AGAIN: &str = " The isolated workspace was removed again.";

/// `lines` (a 003 start failure) told that its workspace is gone again, or what could not be
/// undone: the sentence goes at the end of the summary line, the failed steps' text at the end.
fn with_rollback_outcome(mut lines: Vec<String>, rollback: &RollbackReport) -> Vec<String> {
    if let Some(summary) = lines.first_mut() {
        if rollback.is_clean() {
            summary.push_str(WORKSPACE_REMOVED_AGAIN);
        } else {
            summary.push_str(&format!(
                " The isolated workspace could not be removed again; these remain: {}. Remove them yourself.",
                remaining_items(&rollback.remaining),
            ));
        }
    }
    lines.extend(remaining_detail_lines(&rollback.remaining));
    lines
}

/// M-NAME-*: why a new display name was refused, naming the name that was kept. Shown inline
/// under the rename input.
pub fn name_error_lines(error: NameError, old: &str) -> Vec<String> {
    let line = match error {
        NameError::Empty => format!(
            "The name is empty. The name \"{old}\" was kept. Type a name and press Enter, or press Esc to cancel."
        ),
        NameError::ControlCharacters => format!(
            "The name contains control characters. The name \"{old}\" was kept. Remove them and press Enter, or press Esc to cancel."
        ),
        NameError::TooLong { length } => format!(
            "The name is longer than 255 characters ({length}). The name \"{old}\" was kept. Shorten it and press Enter, or press Esc to cancel."
        ),
    };
    vec![line]
}

/// M-CONFIRM: the question shown while a removal waits for `y`.
pub fn confirm_remove_line(project: &Project) -> String {
    format!(
        "Remove project \"{}\" from oxherd? Files in {} are not touched.",
        project.name, project.path
    )
}

/// M-S-CONFIRM-STOP: the question shown while a stop waits for `y`.
pub fn confirm_stop_line(name: &str) -> String {
    format!("Stop \"{name}\"? Its agent will be ended. Files are not touched.")
}

/// The question shown while the delete of an Unassigned session waits for `y`
/// (contracts/main-screen.md §5): a running one is ended and removed from the session host, an
/// Exited one only leaves the list.
pub fn confirm_delete_unassigned_line(name: &str, running: bool) -> String {
    if running {
        format!(
            "Delete \"{name}\"? It has no record in oxherd: its running session will be ended and removed from the session host. Files are not touched."
        )
    } else {
        format!("Delete \"{name}\"? It is removed from the list. Files are not touched.")
    }
}

/// M-S-CONFIRM-DELETE, or M-S-CONFIRM-DELETE-RUNNING while the agent still runs: the question
/// shown while a delete waits for `y`.
pub fn confirm_delete_line(name: &str, running: bool) -> String {
    if running {
        format!(
            "Delete \"{name}\"? Its agent is still running and will be ended first. Files are not touched."
        )
    } else {
        format!("Delete \"{name}\"? Files are not touched.")
    }
}

/// M-W-CONFIRM-CLEAN, or M-W-CONFIRM-CLEAN-RUNNING while the agent still runs: the question shown
/// when the workspace holds nothing that exists nowhere else.
pub fn confirm_clean_line(name: &str, running: bool) -> String {
    let ended_first = if running {
        " Its agent is still running and will be ended first."
    } else {
        ""
    };
    format!(
        "Delete \"{name}\"?{ended_first} Its workspace and branch oxherd/{name} will be removed."
    )
}

/// M-W-DIRTY: what would be lost, with the clause of a zero count left out, and the note that
/// the agent is ended first while it runs.
pub fn dirty_line(name: &str, changed: u64, unmerged: u64, running: bool) -> String {
    let counted = |count: u64, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    let mut parts = Vec::new();
    if changed > 0 {
        parts.push(counted(changed, "changed file", "changed files"));
    }
    if unmerged > 0 {
        parts.push(counted(unmerged, "unmerged commit", "unmerged commits"));
    }
    let mut line = format!(
        "\"{name}\" has {} that exist nowhere else.",
        parts.join(" and ")
    );
    if running {
        line.push_str(" Its agent is still running and will be ended first.");
    }
    line
}

/// M-W-UNVERIFIED: the workspace could not be checked, so Delete only offers to keep it. `detail`
/// follows verbatim, one line per line of it.
pub fn unverified_lines(name: &str, workspace: &Workspace, detail: &str) -> Vec<String> {
    with_detail_lines(
        format!(
            "Could not verify the workspace of \"{name}\", so it will not be deleted. Its folder {} and branch {} are left as they are.",
            workspace.path.display(),
            workspace.branch,
        ),
        detail,
    )
}

/// M-P-MISSING-DELETE: the project directory is missing, so the workspace of `name` could not be
/// checked. Deleting removes the record only; the workspace folder and branch stay.
pub fn missing_delete_lines(
    name: &str,
    workspace: &Workspace,
    path: &str,
    running: bool,
) -> Vec<String> {
    let ended_first = if running {
        " Its agent is still running and will be ended first."
    } else {
        ""
    };
    vec![format!(
        "Could not check \"{name}\" for uncommitted changes or unmerged commits, because the project directory {path} is missing. Deleting removes the session from the list and leaves its workspace folder {} and branch {} in place.{ended_first}",
        workspace.path.display(),
        workspace.branch,
    )]
}

/// M-P-MISSING-PLAIN: the line added under the plain delete question of a missing project.
pub fn missing_plain_line(path: &str) -> String {
    format!("The project directory {path} is missing; Delete removes no files.")
}

/// What an open text input is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// The path of a project to register.
    AddPath,
    /// The new display name of a project.
    Rename(ProjectId),
}

impl PromptKind {
    /// The text before the input on its row.
    pub fn label(self) -> &'static str {
        match self {
            Self::AddPath => "Add project path: ",
            Self::Rename(_) => "Rename project: ",
        }
    }
}

/// An open text input: what it is for, what was typed, and why the last confirm was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub kind: PromptKind,
    pub input: TextInput,
    /// Shown above the input row; empty until a confirm fails.
    pub errors: Vec<String>,
}

impl Prompt {
    /// An empty input for adding a project.
    pub fn add_path() -> Self {
        Self {
            kind: PromptKind::AddPath,
            input: TextInput::default(),
            errors: Vec::new(),
        }
    }

    /// An input for renaming project `id`, holding its current name with the cursor at the end.
    pub fn rename(id: ProjectId, current: &str) -> Self {
        Self {
            kind: PromptKind::Rename(id),
            input: TextInput::with_text(current.to_string()),
            errors: Vec::new(),
        }
    }
}

/// The open Quick prompt input: the session it is for, and the text not yet sent (data-model.md
/// §3). Its `Debug` output never shows the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickPrompt {
    /// The session that was selected when the input opened. It never changes.
    pub target: SessionId,
    /// The session's name when the input opened, for the title and the messages.
    pub name: String,
    pub editor: PromptEditor,
    /// In-input messages; the next key that changes the text or the cursor clears them.
    pub errors: Vec<String>,
}

impl QuickPrompt {
    fn new(target: SessionId, name: String) -> Self {
        Self {
            target,
            name,
            editor: PromptEditor::new(),
            errors: Vec::new(),
        }
    }

    /// Applies a key to the text. A key that changes nothing keeps the messages; one that
    /// would pass the limit leaves the text as it was and shows the limit message.
    fn edit(&mut self, key: KeyEvent) {
        let before = (!self.errors.is_empty()).then(|| self.editor.clone());
        match self.editor.apply_key(key) {
            Ok(()) => {
                if before.is_some_and(|before| before != self.editor) {
                    self.errors.clear();
                }
            }
            Err(TooLong) => self.errors = vec![prompt_limit_line()],
        }
    }

    /// Inserts pasted text at the cursor, or refuses it whole with the limit message.
    fn paste(&mut self, text: &str) {
        match self.editor.insert_str(text) {
            Ok(()) => self.errors.clear(),
            Err(TooLong) => self.errors = vec![prompt_limit_line()],
        }
    }
}

/// What the keyboard is doing right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Mode {
    /// Moving through the project list.
    #[default]
    Browse,
    /// Typing into a text input.
    Input(Prompt),
    /// Waiting for `y` to remove the project; any other key cancels.
    ConfirmRemove(ProjectId),
    /// The new-session form is open.
    NewSession(SessionForm),
    /// Typing a prompt for the agent of a session.
    QuickPrompt(QuickPrompt),
    /// Waiting for `y` to stop the agent of the session; any other key cancels.
    ConfirmStop(SessionId),
    /// Waiting for the answer to the delete question of this decision; any key that is not one of
    /// its answers cancels.
    ConfirmDelete(DeleteDecision),
    /// Waiting for `y` to stop the session the host listed under this name, which has no record;
    /// any other key cancels.
    ConfirmStopUnassigned(Handle),
    /// Waiting for `y` to delete the Unassigned session of this name; any other key cancels.
    ConfirmDeleteUnassigned(Handle),
    /// A workspace could not be created: `n` asks for another name, `p` runs in the project
    /// directory, any other key cancels.
    CreateFailed(CreateFailure),
    /// The last output of an ended session, or the message that stands in for it, drawn by the
    /// manager itself. Read-only: the detach key leaves it.
    FinalOutput(OutputView),
    /// The Settings screen is open in place of the list.
    Settings(SettingsView),
    /// The help overlay is open above the list.
    Help(HelpView),
}

/// The row a final output view belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputTarget {
    /// A recorded session.
    Session(SessionId),
    /// An Unassigned row, by the name the host listed.
    Unassigned(Handle),
}

/// What the final output screen shows (data-model.md "OutputView"). Built once from one host read
/// when Enter is pressed on an Exited row, never refreshed, and dropped with the mode, so the
/// rows live only while the screen is open (FR-012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputView {
    pub target: OutputTarget,
    /// The display name: the session name, or the sanitized host name of an Unassigned row.
    pub name: String,
    pub content: OutputContent,
}

/// What the host held for an ended session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputContent {
    /// The last rows the agent drew, oldest first; at least one.
    Lines(Vec<String>),
    /// The agent drew nothing (FR-006).
    Empty,
    /// The host holds nothing for this session (FR-005).
    Gone,
}

/// What Delete asks about one session, from what its workspace holds (data-model.md "Delete
/// decision"). Transient: never saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteDecision {
    /// No workspace, or one already removed: the 003 question, no git.
    Plain { id: SessionId },
    /// The workspace holds nothing that exists nowhere else (both counts 0).
    Clean { id: SessionId },
    /// The workspace holds changed files or commits that exist nowhere else.
    Dirty {
        id: SessionId,
        changed: u64,
        unmerged: u64,
    },
    /// The workspace could not be checked; `detail` is the verbatim text.
    Unverified { id: SessionId, detail: String },
    /// The project directory is missing and the session has a workspace that was not removed:
    /// nothing is checked and only the record can go. `path` is the project path when the
    /// question opened.
    ProjectMissing { id: SessionId, path: String },
    /// The project directory is missing and there is no workspace to look at: the plain question
    /// with a note that no file is touched.
    PlainProjectMissing { id: SessionId, path: String },
}

impl DeleteDecision {
    pub fn id(&self) -> SessionId {
        match self {
            Self::Plain { id }
            | Self::Clean { id }
            | Self::Dirty { id, .. }
            | Self::Unverified { id, .. }
            | Self::ProjectMissing { id, .. }
            | Self::PlainProjectMissing { id, .. } => *id,
        }
    }

    /// The decision for what `inspection` found; `FolderGone` counts only its commits.
    fn from_inspection(id: SessionId, inspection: Inspection) -> Self {
        match inspection {
            Inspection::Present {
                changed, unmerged, ..
            } => Self::counted(id, changed, unmerged),
            Inspection::FolderGone { unmerged, .. } => Self::counted(id, 0, unmerged),
            Inspection::Unverified { detail } => Self::Unverified { id, detail },
        }
    }

    fn counted(id: SessionId, changed: u64, unmerged: u64) -> Self {
        if changed == 0 && unmerged == 0 {
            Self::Clean { id }
        } else {
            Self::Dirty {
                id,
                changed,
                unmerged,
            }
        }
    }

    /// What a key answers: `y` for a plain or clean question, `k` and `d` for a dirty one, `k`
    /// for an unverified or a missing-project one, `y` for the plain missing-project one. No
    /// modifier acts; every other key cancels.
    fn intent_for(&self, key: &KeyEvent) -> Option<DeleteIntent> {
        if !key.modifiers.is_empty() {
            return None;
        }
        let KeyCode::Char(pressed) = key.code else {
            return None;
        };
        let (choice, told_changed, told_unmerged) = match (self, pressed) {
            (Self::Plain { .. } | Self::Clean { .. } | Self::PlainProjectMissing { .. }, 'y') => {
                (DeleteChoice::Delete, 0, 0)
            }
            (
                Self::Dirty {
                    changed, unmerged, ..
                },
                'd',
            ) => (DeleteChoice::DeleteEverything, *changed, *unmerged),
            (
                Self::Dirty {
                    changed, unmerged, ..
                },
                'k',
            ) => (DeleteChoice::Keep, *changed, *unmerged),
            (Self::Unverified { .. }, 'k') => (DeleteChoice::Keep, 0, 0),
            (Self::ProjectMissing { .. }, 'k') => (DeleteChoice::KeepUnchecked, 0, 0),
            _ => return None,
        };
        Some(DeleteIntent {
            choice,
            told_changed,
            told_unmerged,
        })
    }

    /// Whether a new check found more to lose than the user was told, or could not check at all
    /// (FR-018).
    fn exceeds(&self, told: &DeleteIntent) -> bool {
        match self {
            Self::Plain { .. }
            | Self::Clean { .. }
            | Self::ProjectMissing { .. }
            | Self::PlainProjectMissing { .. } => false,
            Self::Dirty {
                changed, unmerged, ..
            } => *changed > told.told_changed || *unmerged > told.told_unmerged,
            Self::Unverified { .. } => true,
        }
    }
}

/// What the user chose in a delete decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteChoice {
    /// `y`: remove the workspace and branch only when git agrees nothing is lost.
    Delete,
    /// `d`: remove them even though work is lost.
    DeleteEverything,
    /// `k`: remove the session only; the workspace and branch stay.
    Keep,
    /// `k` in a missing project: the same, and the notice says the workspace was not cleaned up.
    KeepUnchecked,
}

impl DeleteChoice {
    /// Whether the choice removes the workspace and branch.
    fn removes_workspace(self) -> bool {
        matches!(self, Self::Delete | Self::DeleteEverything)
    }
}

/// A delete choice waiting for the agent to end, with the counts the user was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeleteIntent {
    pub choice: DeleteChoice,
    pub told_changed: u64,
    pub told_unmerged: u64,
}

/// Work the run loop does for the screen, because only it owns the terminal (research S-13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Give the whole terminal to the agent of this session until the user detaches.
    Attach(SessionId),
    /// The same for the running host session of this name, which has no record.
    AttachUnassigned(Handle),
}

/// A selectable row of the list: a project header, one of its sessions, or an Unassigned session.
/// Selection is by id (an Unassigned session by its host name), so it survives insertions and
/// removals (research S-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    Project(ProjectId),
    Session(SessionId),
    Unassigned(Handle),
}

/// A row of the drawn list: every selectable row, plus the header of the Unassigned group, which
/// is never selected (research R-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRow {
    Project(ProjectId),
    Session(SessionId),
    UnassignedHeader,
    Unassigned(Handle),
}

impl ListRow {
    /// The selection this row stands for; `None` for the Unassigned header.
    pub(crate) fn selection(&self) -> Option<Selected> {
        match self {
            Self::Project(id) => Some(Selected::Project(*id)),
            Self::Session(id) => Some(Selected::Session(*id)),
            Self::UnassignedHeader => None,
            Self::Unassigned(handle) => Some(Selected::Unassigned(handle.clone())),
        }
    }
}

/// What the manager knows of the session host between checks: whether anything was live at the
/// last one. Only then does a vanished server count as a loss; the last agent ending on its own
/// leaves the host up with an empty listing (FR-018a).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostWatch {
    pub live_at_last_check: bool,
}

/// Main screen state: plain values only, so it stays comparable. Collaborators are in [`Services`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct App {
    pub notices: Vec<Notice>,
    pub should_quit: bool,
    pub projects: ProjectList,
    /// The recorded sessions; loaded from saved state and written with every change.
    pub sessions: SessionList,
    /// The running host sessions no record claims, found at launch and on every poll; never
    /// saved (FR-001, FR-008).
    pub unassigned: UnassignedList,
    /// The selected row; `None` with no projects. Not persisted.
    pub selected: Option<Selected>,
    /// Index into [`App::display_rows`] of the first row shown (research P-13, S-16).
    pub offset: usize,
    pub mode: Mode,
    /// The stops in progress, by session (research S-11). Dropped, never finished, on quit.
    pub stopping: BTreeMap<SessionId, Stopping>,
    /// The stops in progress on Unassigned sessions, by host name. Dropped on quit like
    /// `stopping`.
    pub unassigned_stops: BTreeMap<Handle, UnassignedStop>,
    /// Host-lost detection: whether anything was live at the last check.
    pub host_watch: HostWatch,
    /// One more host check is due at once, because a manager action may have left a running
    /// session without a record (research R-06). Cleared by the next check.
    pub recheck: bool,
    /// When the next liveness query is due, on the timer's clock; `None` until one is scheduled.
    pub next_poll: Option<Duration>,
    /// What the run loop must do next; taken by the loop.
    pub effect: Option<Effect>,
    /// Isolated sessions created in this run that no listing has shown alive yet (research W-12).
    /// Only these can be removed automatically; never saved, so a restart removes nothing.
    pub unobserved: BTreeSet<SessionId>,
    /// The delete choices waiting for their agent to end, by session. Dropped, never finished, on
    /// quit.
    pub pending_delete: BTreeMap<SessionId, DeleteIntent>,
    /// What the tracker keeps of each live session's screen (research L-03, L-04); never saved.
    pub observations: BTreeMap<SessionId, Observation>,
    /// The wall second of the previous observation tick: a long gap since it means the machine
    /// slept, and no verdict seen before it still counts (FR-009).
    pub last_tick_wall: Option<u64>,
    /// The saved settings, carried unchanged by every write of saved state.
    pub settings: Settings,
    /// The theme the manager draws with, resolved from `settings.theme`; never saved (W3).
    pub theme: Theme,
    /// What the attention bell remembers between ticks; never saved.
    pub bell: BellState,
    /// The sessions whose held prompt already got its one failure notice (FR-013). A session
    /// leaves when its prompt is delivered or discarded; never saved.
    pub held_failures: BTreeSet<SessionId>,
    /// The wall second of launch: the start shown for a status found different at launch and
    /// the upper bound of the host's activity time (FR-023).
    pub launched_at: u64,
    /// The records that were alive in the launch listing and have not had their first status
    /// decision of this run yet. That decision uses the launch rule (research R-10); never saved.
    pub found_at_launch: BTreeSet<SessionId>,
    /// The span of the latest wake while any session still uses the wake start rule (FR-011);
    /// never saved.
    pub wake: Option<WakeSpan>,
    /// The sessions alive at the latest wake check whose next status change takes its start from
    /// `wake` (research R-07). A session leaves at its first change, after `HOLD` agreeing
    /// observations, or when it ends; never saved.
    pub woken: BTreeSet<SessionId>,
    /// The projects whose directory was found missing by the latest availability pass or by a
    /// fresh probe at a point of no return (feature 010). Never saved.
    pub missing: BTreeSet<ProjectId>,
    /// When the next availability pass is due, on the timer's clock; `None` with no projects or
    /// before the first schedule.
    pub next_check: Option<Duration>,
    /// What the last draw put in the list area, so a mouse press is matched to what the user saw;
    /// written by `render`, never saved (data-model.md `DrawnList`).
    pub drawn: DrawnList,
    /// The first press of a possible double-click; never saved (data-model.md `ClickPair`).
    pub click: Option<ClickPair>,
    /// Whether the last draw showed the enlarge message instead of the list (window below the
    /// minimum size, in Browse); written by `render`, never saved (data-model.md `App.too_small`).
    /// While it is set only Quit and `Ctrl+C` act and the mouse does nothing.
    pub too_small: bool,
}

/// The collaborators the main screen acts through, injected so tests can fake each of them
/// (research P-12).
#[derive(Debug)]
pub struct Services {
    /// Where every change of the project list is written.
    pub sink: Box<dyn StateSink>,
    /// Read-only directory checks of the add input.
    pub dirs: Box<dyn DirProbe>,
    pub paths: PathContext,
    /// Names the state file and directory in messages.
    pub location: StateLocation,
    /// The private session host: the only way to list, start, remove, and attach agents.
    pub host: Box<dyn SessionGateway>,
    /// Hang-up and kill of an agent's process group.
    pub signals: Box<dyn GroupSignals>,
    /// Looks the session tools up on `PATH` on every call.
    pub tools: ToolLookup,
    /// The git gateway of isolated workspaces: the only way to create, inspect, and remove them.
    pub workspaces: Box<dyn WorkspaceGateway>,
    /// Monotonic time of polls and stop deadlines.
    pub timer: Box<dyn PollTimer>,
    /// The time `created_at` is taken from.
    pub clock: Box<dyn Clock>,
    pub timing: SessionTiming,
    /// The names of the environment variables an agent receives (`LaunchEnv.agent_env`, names only).
    pub agent_env_names: Vec<OsString>,
    /// Columns and rows of the terminal, for the size an agent starts with.
    pub terminal_size: fn() -> (u16, u16),
    /// The adapter that reads the screen of a session's tool: the only way a screen is classified.
    pub adapter: fn(ToolId) -> &'static dyn AgentTool,
    /// The attention bell: the only way a bell reaches the terminal.
    pub bell: Box<dyn BellOutput>,
    /// What the terminal reports about its background: the only way "system" is resolved.
    pub theme_signal: Box<dyn ThemeSignal>,
}

/// What [`App::commit`] did with a change.
#[derive(Debug)]
pub enum CommitOutcome {
    /// Saved and applied.
    Applied,
    /// Applied because the new file is in place, but the save could not be confirmed on disk; the
    /// notice says so and the caller raises it.
    AppliedUnconfirmed(Notice),
    /// Not saved, so not applied.
    NotApplied(SaveError),
}

/// A displayed status change of one session in one tick, as the attention bell sees it.
#[derive(Clone, Copy)]
struct Transition {
    id: SessionId,
    from: SessionStatus,
    to: SessionStatus,
    /// Whether the session's baseline was decided before this change (FR-012).
    decided: bool,
}

/// What one observation found: the displayed statuses that changed, with the wall second each
/// began, and every such change as a [`Transition`], for the attention bell.
#[derive(Default)]
struct TickChanges {
    displayed: Vec<(SessionId, SessionStatus, u64)>,
    transitions: Vec<Transition>,
}

/// A held prompt that is due for delivery in this tick.
struct DuePrompt {
    id: SessionId,
    name: String,
    handle: Handle,
    prompt: PromptText,
}

impl App {
    pub fn new(notices: Vec<Notice>) -> Self {
        Self {
            notices,
            ..Self::default()
        }
    }

    /// The main screen over a loaded project list: the first project is selected, if any.
    pub fn with_projects(notices: Vec<Notice>, projects: ProjectList) -> Self {
        let selected = projects
            .projects
            .first()
            .map(|project| Selected::Project(project.id));
        Self {
            notices,
            projects,
            selected,
            ..Self::default()
        }
    }

    /// Writes `next` to saved state and shows it only if the write committed (FR-017, P-11): a
    /// failure before the rename leaves the list as it was; one after it applies the list, since
    /// the file on disk already holds it.
    pub fn commit(&mut self, services: &mut Services, next: ProjectList) -> CommitOutcome {
        match services
            .sink
            .save(&SavedState::from((&next, &self.sessions, &self.settings)))
        {
            Ok(()) => {
                self.projects = next;
                CommitOutcome::Applied
            }
            Err(error) if error.committed => {
                self.projects = next;
                CommitOutcome::AppliedUnconfirmed(Notice::save_unconfirmed(
                    &services.location,
                    &error.source,
                ))
            }
            Err(error) => CommitOutcome::NotApplied(error),
        }
    }

    /// [`App::commit`] for the session list: writes `next` and shows it only if the write
    /// committed (Q-10). A failure before the rename leaves the sessions as they were.
    fn commit_sessions(&mut self, services: &mut Services, next: SessionList) -> CommitOutcome {
        match services
            .sink
            .save(&SavedState::from((&self.projects, &next, &self.settings)))
        {
            Ok(()) => {
                self.sessions = next;
                CommitOutcome::Applied
            }
            Err(error) if error.committed => {
                self.sessions = next;
                CommitOutcome::AppliedUnconfirmed(Notice::save_unconfirmed(
                    &services.location,
                    &error.source,
                ))
            }
            Err(error) => CommitOutcome::NotApplied(error),
        }
    }

    /// [`App::commit`] for the settings: writes `next` and uses it only if the write committed
    /// (FR-004, ST-06). A failure before the rename leaves the settings as they were.
    fn commit_settings(&mut self, services: &mut Services, next: Settings) -> CommitOutcome {
        match services
            .sink
            .save(&SavedState::from((&self.projects, &self.sessions, &next)))
        {
            Ok(()) => {
                self.apply_settings(services, next);
                CommitOutcome::Applied
            }
            Err(error) if error.committed => {
                self.apply_settings(services, next);
                CommitOutcome::AppliedUnconfirmed(Notice::save_unconfirmed(
                    &services.location,
                    &error.source,
                ))
            }
            Err(error) => CommitOutcome::NotApplied(error),
        }
    }

    /// Puts `next` in force. The theme is resolved again only when the chosen theme changed, and
    /// the terminal signal is read only when that choice is `System` (contracts/theme.md R1).
    fn apply_settings(&mut self, services: &Services, next: Settings) {
        if next.theme != self.settings.theme {
            self.theme = theme::resolve(next.theme, services.theme_signal.as_ref());
        }
        self.settings = next;
    }

    /// Whether anything can change by itself: a session or an Unassigned session that is not
    /// Exited, a stop in progress, or a check that is due at once.
    fn has_live_work(&self) -> bool {
        !self.stopping.is_empty()
            || !self.unassigned_stops.is_empty()
            || self.recheck
            || self.unassigned.any_live()
            || self
                .sessions
                .sessions
                .iter()
                .any(|session| session.status.is_live())
    }

    /// How long the loop may wait for input from `now` on: until the next observation tick while
    /// any session is not Exited or a stop runs (at once when none is scheduled yet), or until the
    /// earliest stop deadline if that comes first; `None` (wait for input) when nothing can
    /// change by itself (research S-12).
    ///
    /// The availability pass wakes the loop too, also with nothing live (feature 010, research
    /// R-06): the earlier of the two wake times wins.
    ///
    /// An open key capture wakes it too, at its deadline (research KB-07).
    pub fn next_wake(&self, now: Duration) -> Option<Duration> {
        let wake = match (self.next_poll_wake(now), self.next_check_wake(now)) {
            (Some(poll), Some(check)) => Some(poll.min(check)),
            (poll, check) => poll.or(check),
        };
        match (wake, self.next_capture_wake(now)) {
            (Some(wake), Some(capture)) => Some(wake.min(capture)),
            (wake, capture) => wake.or(capture),
        }
    }

    /// The time left to the deadline of an open key capture; `None` with no capture open.
    fn next_capture_wake(&self, now: Duration) -> Option<Duration> {
        let Mode::Settings(view) = &self.mode else {
            return None;
        };
        let deadline = view.bindings.as_ref()?.deadline()?;
        Some(deadline.saturating_sub(now))
    }

    /// The time left until the next availability pass: at once when none is scheduled yet;
    /// `None` with no projects, since nothing is ever checked then (C-3).
    fn next_check_wake(&self, now: Duration) -> Option<Duration> {
        if self.projects.projects.is_empty() {
            return None;
        }
        Some(self.next_check.unwrap_or(now).saturating_sub(now))
    }

    /// [`App::next_wake`] without the availability pass: what the attached loop sleeps by. It
    /// never runs the pass, so a check deadline that had passed would make it sleep zero every
    /// round (research R-06).
    fn next_poll_wake(&self, now: Duration) -> Option<Duration> {
        if !self.has_live_work() {
            return None;
        }
        let poll = self.next_poll.unwrap_or(now);
        let due = self
            .stopping
            .values()
            .map(|stopping| stopping.deadline)
            .chain(self.unassigned_stops.values().map(|stop| stop.deadline))
            .fold(poll, Duration::min);
        Some(due.saturating_sub(now))
    }

    /// Runs what time has made due. The poll schedule follows the live work: it starts at `now`
    /// plus one poll interval when work appears, moves on by one interval each time it comes
    /// due, and is dropped when there is none. A due poll asks the host once which agents run
    /// (research S-09, S-12).
    pub fn tick(&mut self, now: Duration, services: &mut Services) {
        // A capture that waited too long ends with its message, whatever else is live (KB-07).
        if let Mode::Settings(view) = &mut self.mode
            && let Some(section) = &mut view.bindings
        {
            section.expire(now, &self.settings);
        }
        if !self.has_live_work() {
            self.next_poll = None;
            self.last_tick_wall = None;
            return;
        }
        let poll_due = matches!(self.next_poll, Some(due) if now >= due);
        // A stop whose deadline has passed does not wait for the next poll to escalate.
        let stop_due = self
            .stopping
            .values()
            .any(|stopping| now >= stopping.deadline)
            || self
                .unassigned_stops
                .values()
                .any(|stop| now >= stop.deadline);
        if self.next_poll.is_none() || poll_due || stop_due {
            self.next_poll = Some(now + services.timing.poll);
        }
        if poll_due || stop_due {
            self.poll_host(now, services);
        }
    }

    /// Runs the availability pass when it is due (research R-05). With no projects nothing is
    /// scheduled; the first call with projects only schedules, since launch already ran a pass;
    /// a due call runs one pass and schedules the next. The pass marks and unmarks projects in
    /// `missing`, and writes the repository flags it found once, if any changed (R-08). It
    /// never calls `SessionGateway` or `WorkspaceGateway` and raises no notice for a project that
    /// is missing or could not be probed (FR-005, FR-006, FR-008).
    pub fn check_projects(&mut self, now: Duration, services: &mut Services) {
        if self.projects.projects.is_empty() {
            self.next_check = None;
            return;
        }
        match self.next_check {
            None => {
                self.next_check = Some(now + services.timing.project_check);
                return;
            }
            Some(due) if now < due => return,
            Some(_) => {}
        }
        self.next_check = Some(now + services.timing.project_check);
        let check = self.projects.checked(services.dirs.as_ref(), &self.missing);
        self.missing = check.missing;
        if !check.flags_changed {
            return;
        }
        // Whatever the write does, the new flags are used: the next pass then finds no
        // difference, so a failed write is told once and not retried (C-5).
        match services.sink.save(&SavedState::from((
            &check.projects,
            &self.sessions,
            &self.settings,
        ))) {
            Ok(()) => {}
            Err(error) if error.committed => self
                .notices
                .push(Notice::save_unconfirmed(&services.location, &error.source)),
            Err(error) => self.notices.push(Notice::recheck_save_failed(
                &services.location,
                &error.source,
            )),
        }
        self.projects = check.projects;
    }

    /// One observation tick (research L-02): one liveness query, then one screen capture of every
    /// live agent. Every stop in progress takes its next step, and every live session whose agent
    /// ended becomes Exited. The statuses that changed, the Exited ones included, are written
    /// once, with no notice (the user is in the list and sees the row change). A held prompt
    /// whose session now shows Idle is delivered, save first (see [`App::apply_tick`]). A wall gap
    /// since the last tick is a wake: the verdicts held across it are forgotten and the bell opens
    /// its wake window. An isolated
    /// session that ended before any listing showed it alive and left its workspace untouched has
    /// the workspace removed, in the same write (research W-12). A failed query changes no status
    /// and raises the host-query notice; a stop counts the agent as still running (research
    /// S-11).
    fn poll_host(&mut self, now: Duration, services: &mut Services) {
        let liveness = services.host.liveness();
        let wall = wall_seconds(services);
        let before = self.last_tick_wall;
        let slept = crate::status::is_wall_gap(before, wall, services.timing.poll);
        self.last_tick_wall = Some(wall);
        if let Liveness::Unknown(failure) = &liveness {
            self.raise_host_query(failure);
        }
        if slept || matches!(liveness, Liveness::Unknown(_)) {
            self.forget_pending();
        }
        // The wake check opens the bell's wake window: the changes it and the next ticks find
        // make one bell (FR-005). It asks the host for nothing more and raises no notice.
        if slept {
            self.bell.woke(now, services.timing.wake_window);
        }
        // The sessions that can have changed during the sleep take their start from its span.
        if let (true, Some(before)) = (slept, before) {
            self.wake = Some(WakeSpan { before, at: wall });
            self.woken = self
                .sessions
                .sessions
                .iter()
                .filter(|session| session.status.is_live())
                .filter(|session| {
                    matches!(liveness.state_of(&session.handle), AgentState::Alive(_))
                })
                .map(|session| session.id)
                .collect();
        }
        self.recheck = false;
        let candidates = self.first_observations(&liveness);
        // Observed before the stops advance: a Delete that finishes in this pass removes its
        // record or row afterwards. The other way round, the listing (taken before the remove)
        // still shows the dead pane and would bring it back as an Exited Unassigned row (E-16).
        self.unassigned = self.unassigned.observed(&liveness, &self.sessions, wall);
        self.advance_stops(now, &liveness, services);
        self.advance_unassigned_stops(now, &liveness, services);
        let ended = self.sessions.ended_by(&liveness);
        let removed = self.remove_untouched_workspaces(&candidates, &ended, services);
        let mut changes: Vec<_> = ended
            .iter()
            .map(|id| (*id, SessionStatus::Exited, wall))
            .collect();
        let seen = self.observe(&liveness, &ended, wall, services);
        self.woken.retain(|id| !ended.contains(id));
        if self.woken.is_empty() {
            self.wake = None;
        }
        changes.extend(seen.displayed);
        self.ring_bell(&seen.transitions, now, services);
        self.apply_tick(&changes, &removed, &liveness, services);
        self.watch_host(&liveness);
    }

    /// The host-lost rule of this tick's answer, after its changes are applied: a listing records
    /// whether anything is live; `NoServer` right after something was live is the one loss, and
    /// the rows it ended were already marked Exited at this check's time; a failed query leaves
    /// the watch as it was (FR-018 to FR-022).
    fn watch_host(&mut self, liveness: &Liveness) {
        match liveness {
            Liveness::Listing(_) => {
                self.host_watch.live_at_last_check = self.unassigned.any_live()
                    || self
                        .sessions
                        .sessions
                        .iter()
                        .any(|session| session.status.is_live());
            }
            Liveness::NoServer => {
                if self.host_watch.live_at_last_check {
                    self.notices.push(Notice::host_lost());
                }
                self.host_watch.live_at_last_check = false;
            }
            Liveness::Unknown(_) => {}
        }
    }

    /// The preview lines of session `id` for its displayed status: the question of a Waiting
    /// session that has one, otherwise the tail of its screen (FR-015). `None` before the first
    /// observation and for an Exited session.
    pub fn preview_lines(&self, id: SessionId) -> Option<&[String]> {
        let status = self.sessions.get(id)?.status;
        if status == SessionStatus::Exited {
            return None;
        }
        let observation = self.observations.get(&id)?;
        observation.hash?;
        Some(observation.preview.lines(status == SessionStatus::Waiting))
    }

    /// The bytes of preview text the tracker keeps: bounded per live session, whatever the agents
    /// print (FR-023, SC-008).
    pub fn retained_bytes(&self) -> usize {
        self.observations
            .values()
            .map(|observation| observation.preview.retained_bytes())
            .sum()
    }

    /// One decision of the attention bell for the tick's `transitions`, taken between the
    /// observation and the write of the changes: at most one bell, rung here and never in a draw
    /// (`contracts/bell.md`). The rows, counts, and saved state do not depend on it (FR-010).
    fn ring_bell(&mut self, transitions: &[Transition], now: Duration, services: &mut Services) {
        let candidates: Vec<Candidate> = transitions
            .iter()
            .map(|transition| Candidate {
                id: transition.id,
                qualifies: qualifies(transition.from, transition.to),
                decided: transition.decided,
                stopping: self.stopping.contains_key(&transition.id),
            })
            .collect();
        let ring = self.bell.decide(
            &candidates,
            now,
            self.settings.bell_enabled,
            services.timing.coalesce,
        );
        if ring {
            services.bell.ring();
        }
    }

    /// Classifies the screen of every live session the listing shows alive, with one capture call
    /// (research L-01, L-02), and returns the displayed statuses that changed with the wall
    /// second they began, and the status each of them changed from. A screen equal to the last
    /// one reuses its verdict (research L-03). An ended session loses its observation.
    fn observe(
        &mut self,
        liveness: &Liveness,
        ended: &[SessionId],
        wall: u64,
        services: &mut Services,
    ) -> TickChanges {
        self.observations.retain(|id, _| {
            !ended.contains(id)
                && self
                    .sessions
                    .get(*id)
                    .is_some_and(|session| session.status.is_live())
        });
        let alive: Vec<(SessionId, ToolId, Handle)> = self
            .sessions
            .sessions
            .iter()
            .filter(|session| session.status.is_live())
            .filter(|session| matches!(liveness.state_of(&session.handle), AgentState::Alive(_)))
            .map(|session| (session.id, session.tool, session.handle.clone()))
            .collect();
        // A selection is claimed only for a screen seen in this tick.
        for (id, observation) in &mut self.observations {
            if !alive.iter().any(|(alive_id, ..)| alive_id == id) {
                observation.selection = false;
            }
        }
        if alive.is_empty() {
            return TickChanges::default();
        }
        let handles: Vec<Handle> = alive.iter().map(|(_, _, handle)| handle.clone()).collect();
        let mut screens = match services.host.screens(&handles) {
            Screens::Captured(screens) => screens,
            Screens::Failed(failure) => {
                self.forget_pending();
                for observation in self.observations.values_mut() {
                    observation.selection = false;
                }
                // A stop in progress ends its agent on purpose, and the last agent's end takes
                // the host server with it, so a capture that fails then is no news (FR-027).
                if !alive.iter().any(|(id, ..)| self.stopping.contains_key(id)) {
                    self.raise_screens_failed(&failure);
                }
                return TickChanges::default();
            }
        };
        let mut seen = TickChanges::default();
        for (id, tool, handle) in alive {
            let Some(screen) = screens.remove(&handle) else {
                if let Some(observation) = self.observations.get_mut(&id) {
                    observation.forget_pending();
                    observation.selection = false;
                }
                continue;
            };
            let Some(session) = self.sessions.get(id) else {
                continue;
            };
            let saved_start = session.status_since.unwrap_or(session.created_at);
            let observation = self.observations.entry(id).or_default();
            observation.first_observed.get_or_insert(wall);
            if observation.hash != Some(screen.hash) {
                observation.hash = Some(screen.hash);
                let adapter = (services.adapter)(tool);
                observation.last = adapter.classify(&screen);
                observation.selection = adapter.is_selection_dialog(&screen);
                observation.ready = adapter.is_ready(&screen);
                observation.preview =
                    Preview::from_screen(&screen, observation.last.and_then(|last| last.question));
            }
            let observed = crate::status::observe(
                session.status,
                (services.adapter)(tool).capabilities(),
                observation.last,
                observation.ready,
            );
            let from = session.status;
            let displayed = Displayed {
                status: from,
                low_confidence: observation.low_confidence,
            };
            let next = crate::status::step(displayed, observation.pending, observed, wall);
            // Read before `advance`: the change that decides the baseline is checked against the
            // baseline as it was.
            let decided = observation.decided;
            observation.advance(next);
            // A woken session whose status held through `HOLD` observations did not change.
            if observation.agreeing >= HOLD {
                self.woken.remove(&id);
            }
            // A record found alive at launch leaves the launch rule at its first status change, or
            // when its baseline is decided with none (FR-024).
            let at_launch = self.found_at_launch.contains(&id);
            if at_launch && (next.change.is_some() || observation.decided) {
                self.found_at_launch.remove(&id);
            }
            if let Some(change) = next.change {
                observation.low_confidence = change.shown.low_confidence;
                if let Some(since) = change.since {
                    let activity = || match liveness {
                        Liveness::Listing(panes) => {
                            panes.get(handle.as_str()).and_then(|pane| pane.activity)
                        }
                        _ => None,
                    };
                    // The wake rule wins over the launch rule (research R-07).
                    let since = if let (true, Some(span)) = (self.woken.remove(&id), self.wake) {
                        span.start(change.shown.status, activity())
                    } else if at_launch {
                        launch_status_start(
                            change.shown.status,
                            activity(),
                            saved_start,
                            self.launched_at,
                        )
                    } else {
                        since
                    };
                    seen.displayed.push((id, change.shown.status, since));
                    seen.transitions.push(Transition {
                        id,
                        from,
                        to: change.shown.status,
                        decided,
                    });
                }
            }
        }
        seen
    }

    /// Settles `unobserved` against one listing: a session shown alive, a session that is being
    /// stopped (the user saw it run), and a session no longer Working are not unobserved any
    /// more. What is left and is shown ended is the set whose workspace may be removed; one the
    /// listing could not speak for stays in `unobserved` for the next listing.
    fn first_observations(&mut self, liveness: &Liveness) -> Vec<SessionId> {
        let mut ended = Vec::new();
        for id in self.unobserved.clone() {
            let state = self.sessions.get(id).and_then(|session| {
                (session.status.is_live() && !self.stopping.contains_key(&id))
                    .then(|| liveness.state_of(&session.handle))
            });
            match state {
                Some(AgentState::Unknown) => {}
                Some(AgentState::Ended) => {
                    self.unobserved.remove(&id);
                    ended.push(id);
                }
                Some(AgentState::Alive(_)) | None => {
                    self.unobserved.remove(&id);
                }
            }
        }
        ended
    }

    /// FR-012: of `candidates` (isolated sessions whose agent ended before it was seen running),
    /// the ones in `ended` whose workspace is untouched lose it: worktree, then branch, without
    /// `--force`. Returns the sessions whose workspace was removed completely; a step that failed
    /// raises M-W-AUTO-REMAINS and the session keeps its branch on its row.
    fn remove_untouched_workspaces(
        &mut self,
        candidates: &[SessionId],
        ended: &[SessionId],
        services: &mut Services,
    ) -> Vec<SessionId> {
        let mut removed = Vec::new();
        for id in candidates.iter().filter(|id| ended.contains(id)) {
            let Some(session) = self.sessions.get(*id) else {
                continue;
            };
            let Some(workspace) = session.workspace.as_ref().filter(|w| !w.removed) else {
                continue;
            };
            let Some(project) = self.project_path_of(session) else {
                continue;
            };
            // Never run git in a directory that is gone or cannot be read; the record is kept.
            match dir_state(services.dirs.as_ref(), &project) {
                DirState::Present => {}
                DirState::Missing => {
                    self.missing.insert(session.project);
                    continue;
                }
                DirState::Inconclusive(_) => continue,
            }
            let inspection = services.workspaces.inspect(&project, workspace);
            if !inspection.is_untouched(&workspace.base) {
                continue;
            }
            let report = services.workspaces.remove(&project, workspace, false);
            if report.remaining.is_empty() {
                removed.push(*id);
            } else {
                self.notices.push(Notice::workspace_auto_remains(
                    &session.name,
                    &report,
                    &self.settings.key_bindings,
                ));
            }
        }
        removed
    }

    /// Takes the next step of every stop in progress (research S-11). An ended agent finishes its
    /// stop here and is shown as Exited by the caller; the kill goes out when the grace is over;
    /// a kill that did not end the agent in time, or could not be sent, drops the stop and says so.
    fn advance_stops(&mut self, now: Duration, liveness: &Liveness, services: &mut Services) {
        let stops: Vec<Stopping> = self.stopping.values().copied().collect();
        for stopping in stops {
            let Some(session) = self.sessions.get(stopping.id) else {
                self.stopping.remove(&stopping.id);
                self.pending_delete.remove(&stopping.id);
                continue;
            };
            let name = session.name.clone();
            match step(now, liveness.state_of(&session.handle), &stopping) {
                StopStep::Wait => {}
                StopStep::Ended => {
                    self.stopping.remove(&stopping.id);
                    if stopping.then == StopThen::Delete {
                        self.finish_delete(stopping.id, liveness, services);
                    }
                }
                StopStep::SendKill => {
                    match send_signal(services.signals.as_ref(), stopping.pid, true) {
                        // `Gone` is the group having ended already: the next listing confirms it.
                        Ok(_) => {
                            self.stopping
                                .insert(stopping.id, stopping.forced(now, &services.timing));
                        }
                        Err(error) => {
                            self.stopping.remove(&stopping.id);
                            self.pending_delete.remove(&stopping.id);
                            self.notices
                                .push(Notice::kill_failed(&name, Some(&error.to_string())));
                        }
                    }
                }
                StopStep::Failed => {
                    self.stopping.remove(&stopping.id);
                    self.pending_delete.remove(&stopping.id);
                    self.notices.push(Notice::kill_failed(&name, None));
                }
            }
        }
    }

    /// Takes the next step of every stop in progress on an Unassigned session, as
    /// [`App::advance_stops`] does for recorded ones (research R-08). An ended agent finishes its
    /// stop; the kill goes out when the grace is over; a kill that failed or did not end the agent
    /// in time drops the stop and says so.
    fn advance_unassigned_stops(
        &mut self,
        now: Duration,
        liveness: &Liveness,
        services: &mut Services,
    ) {
        let stops: Vec<UnassignedStop> = self.unassigned_stops.values().cloned().collect();
        for stop in stops {
            let name = display_host_name(stop.handle.as_str());
            let state = liveness.state_of(&stop.handle);
            match decide(now, state, stop.phase, stop.deadline) {
                StopStep::Wait => {}
                StopStep::Ended => {
                    self.unassigned_stops.remove(&stop.handle);
                    self.finish_unassigned(&stop.handle, stop.then, liveness, services);
                }
                StopStep::SendKill => {
                    match send_signal(services.signals.as_ref(), stop.pid, true) {
                        // `Gone` is the group having ended already: the next listing confirms it.
                        Ok(_) => {
                            self.unassigned_stops
                                .insert(stop.handle.clone(), stop.forced(now, &services.timing));
                        }
                        Err(error) => {
                            self.unassigned_stops.remove(&stop.handle);
                            self.notices
                                .push(Notice::kill_failed(&name, Some(&error.to_string())));
                        }
                    }
                }
                StopStep::Failed => {
                    self.unassigned_stops.remove(&stop.handle);
                    self.notices.push(Notice::kill_failed(&name, None));
                }
            }
        }
    }

    /// The agent of the Unassigned session `handle` is gone: Stop shows its row as Exited; Delete
    /// removes the host entry if the listing still shows one, then the row. Nothing is saved and
    /// no file is touched (FR-007, FR-008). An entry that cannot be removed leaves a check due at
    /// once, so a session that still runs reappears within the poll (C-12).
    fn finish_unassigned(
        &mut self,
        handle: &Handle,
        then: StopThen,
        liveness: &Liveness,
        services: &mut Services,
    ) {
        match then {
            StopThen::MarkExited => {
                self.unassigned = self.unassigned.with_exited(handle, wall_seconds(services));
            }
            StopThen::Delete => {
                let shown = matches!(
                    liveness,
                    Liveness::Listing(panes) if panes.contains_key(handle.as_str())
                );
                if shown && services.host.remove(handle).is_err() {
                    self.schedule_recheck(services);
                }
                let rows = self.visible_rows();
                self.unassigned = self.unassigned.without(handle);
                self.reselect_after_removal(&rows, &Selected::Unassigned(handle.clone()));
            }
        }
    }

    /// Asks for one more host check at once (research R-06).
    fn schedule_recheck(&mut self, services: &Services) {
        self.recheck = true;
        self.next_poll = Some(services.timer.now());
    }

    /// When `gone` was the selected row of `rows` (the rows before its removal), selects the row
    /// now at its place, else the one before it.
    fn reselect_after_removal(&mut self, rows: &[Selected], gone: &Selected) {
        if self.selected.as_ref() != Some(gone) {
            return;
        }
        let position = rows.iter().position(|row| row == gone);
        let rows = self.visible_rows();
        self.selected = position.and_then(|index| {
            rows.get(index)
                .or_else(|| index.checked_sub(1).and_then(|before| rows.get(before)))
                .cloned()
        });
    }

    /// Applies one terminal event. The caller redraws after every event, so a resize needs no
    /// work here beyond ending a pending double-click. Key presses act, and a paste goes into an
    /// open input; mouse events act on the list ([`App::handle_mouse`]); focus events are ignored.
    pub fn handle_event(&mut self, event: &Event, services: &mut Services) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                self.click = None;
                self.handle_key(key, services);
            }
            Event::Mouse(mouse) => self.handle_mouse(mouse, services),
            Event::Resize(..) => self.click = None,
            Event::Paste(text) => match &mut self.mode {
                Mode::Input(prompt) => prompt.input.insert_str(text),
                Mode::NewSession(form) => {
                    if form.paste(text).is_err() {
                        form.errors = vec![prompt_limit_line()];
                    }
                }
                Mode::QuickPrompt(quick) => quick.paste(text),
                _ => {}
            },
            _ => {}
        }
    }

    /// One mouse event (`contracts/main-screen-mouse.md`). It acts only on the list, in
    /// `Mode::Browse` and with the setting on; in any other mode it does nothing and ends a
    /// pending double-click. A left press and a wheel notch act here; the other kinds change
    /// nothing.
    fn handle_mouse(&mut self, event: &MouseEvent, services: &mut Services) {
        if self.mode != Mode::Browse {
            self.click = None;
            return;
        }
        if self.too_small {
            return;
        }
        if !self.settings.mouse_enabled {
            return;
        }
        match mouse::intent(event) {
            MouseIntent::LeftPress { row } => self.left_press(row, services),
            MouseIntent::OtherPress => self.click = None,
            MouseIntent::Wheel { down } => self.wheel(down),
            MouseIntent::Inert => {}
        }
    }

    /// One wheel notch: scrolls the list by [`mouse::WHEEL_STEP`] rows and, when that pushes the
    /// selected row out of view, selects the nearest row still in view. The pointer position does
    /// not matter, and a pending double-click stays. A notch that moves nothing changes nothing.
    fn wheel(&mut self, down: bool) {
        let rows = self.display_rows();
        let scrolled = mouse::scroll(
            self.offset,
            self.selected.as_ref(),
            &rows,
            usize::from(self.drawn.height),
            down,
        );
        let Some(scrolled) = scrolled else {
            return;
        };
        self.dismiss_notices();
        self.offset = scrolled.offset;
        if scrolled.select.is_some() {
            self.selected = scrolled.select;
        }
    }

    /// A left press on frame row `row`. A selectable row is selected and a project header also
    /// folds or unfolds; the second press on the same row within [`DOUBLE_CLICK`] attaches to a
    /// session as Enter does. A press anywhere else does nothing and ends the pending pair.
    fn left_press(&mut self, row: u16, services: &mut Services) {
        let target = match mouse::hit(&self.drawn, row) {
            Some(DrawnLine::Row(row)) => row.selection(),
            Some(DrawnLine::Preview) | None => None,
        };
        let Some(target) = target else {
            self.click = None;
            return;
        };
        self.dismiss_notices();
        let now = services.timer.now();
        let completes_pair = self.click.take().is_some_and(|pair| {
            pair.target == target && now.saturating_sub(pair.at) <= DOUBLE_CLICK
        });
        let is_header = matches!(target, Selected::Project(_));
        self.selected = Some(target.clone());
        if completes_pair {
            // On a header the first press already toggled the fold.
            if !is_header {
                self.request_attach(services);
            }
            return;
        }
        self.click = Some(ClickPair { target, at: now });
        if is_header {
            self.toggle_fold(services);
        }
    }

    /// One key press. `Ctrl+C` quits from every mode; any other press first removes the notices
    /// that go on the next key, then acts.
    fn handle_key(&mut self, key: &KeyEvent, services: &mut Services) {
        if is_force_quit(key) {
            // No key of Settings quits the manager (A-ST3): Esc, then `q`. In the Key bindings
            // section the press reaches it: during a capture `Ctrl+C` is the reserved key
            // (KB-08); outside one it does nothing.
            match &self.mode {
                Mode::Settings(view) if view.bindings.is_some() => {
                    self.handle_settings_key(key, services);
                }
                Mode::Settings(_) => {}
                _ => self.quit(),
            }
            return;
        }
        match &self.mode {
            Mode::Browse => {
                let action = self.settings.key_bindings.action_for(key);
                if action == Some(Action::Quit) {
                    self.quit();
                    return;
                }
                if self.too_small {
                    return;
                }
                self.dismiss_notices();
                match action {
                    Some(Action::AddProject) => self.mode = Mode::Input(Prompt::add_path()),
                    Some(Action::NewSession) => self.open_new_session(services),
                    Some(Action::QuickPrompt) => self.open_quick_prompt(services),
                    Some(Action::Attach) => self.request_attach(services),
                    Some(Action::Stop) => self.request_stop(),
                    Some(Action::Rename) => self.open_rename(),
                    Some(Action::Remove) => self.request_delete_or_remove(services),
                    Some(Action::SelectUp) => self.select_previous(),
                    Some(Action::SelectDown) => self.select_next(),
                    Some(Action::Fold) => self.toggle_fold(services),
                    Some(Action::NextWaiting) => self.select_next_waiting(services),
                    Some(Action::Settings) => self.open_settings(services),
                    Some(Action::Help) => self.mode = Mode::Help(HelpView::new()),
                    _ => {}
                }
            }
            Mode::Settings(_) => {
                self.dismiss_notices();
                self.handle_settings_key(key, services);
            }
            Mode::Help(_) => {
                self.dismiss_notices();
                if let Mode::Help(view) = &mut self.mode
                    && view.key(key, &self.settings.key_bindings) == HelpKey::Close
                {
                    self.mode = Mode::Browse;
                }
            }
            Mode::Input(_) => {
                self.dismiss_notices();
                self.handle_input_key(key, services);
            }
            Mode::NewSession(_) => {
                self.dismiss_notices();
                self.handle_form_key(key, services);
            }
            Mode::QuickPrompt(_) => {
                self.dismiss_notices();
                self.handle_quick_prompt_key(key, services);
            }
            Mode::ConfirmRemove(id) => {
                let id = *id;
                self.dismiss_notices();
                if key.code == KeyCode::Char('y') && key.modifiers.is_empty() {
                    self.remove_confirmed(id, services);
                } else {
                    self.mode = Mode::Browse;
                }
            }
            Mode::ConfirmStop(id) => {
                let id = *id;
                self.dismiss_notices();
                if key.code == KeyCode::Char('y') && key.modifiers.is_empty() {
                    self.stop_confirmed(id, services);
                } else {
                    self.mode = Mode::Browse;
                }
            }
            Mode::ConfirmDelete(decision) => {
                let decision = decision.clone();
                self.dismiss_notices();
                match decision.intent_for(key) {
                    Some(intent) => self.delete_confirmed(decision.id(), intent, services),
                    None => self.mode = Mode::Browse,
                }
            }
            Mode::ConfirmStopUnassigned(handle) => {
                let handle = handle.clone();
                self.dismiss_notices();
                self.mode = Mode::Browse;
                if key.code == KeyCode::Char('y') && key.modifiers.is_empty() {
                    self.end_unassigned(&handle, StopThen::MarkExited, services);
                }
            }
            Mode::ConfirmDeleteUnassigned(handle) => {
                let handle = handle.clone();
                self.dismiss_notices();
                self.mode = Mode::Browse;
                if key.code == KeyCode::Char('y') && key.modifiers.is_empty() {
                    self.end_unassigned(&handle, StopThen::Delete, services);
                }
            }
            // Read-only: nothing here reaches the host, a session, or the saved state (FR-002,
            // FR-009). Notices stay as they are, except where Delete opens its question. The
            // detach key leaves every screen; Esc and Delete act only on "no longer available".
            Mode::FinalOutput(view) => {
                let gone = view.content == OutputContent::Gone;
                let target = view.target.clone();
                let bindings = self.settings.key_bindings;
                // Detach is checked first, so a key that is both Detach and Delete leaves.
                if Key::from_event(key) == Some(bindings.detach())
                    || (gone && key.code == KeyCode::Esc && key.modifiers.is_empty())
                {
                    self.mode = Mode::Browse;
                } else if gone && bindings.action_for(key) == Some(Action::Remove) {
                    self.dismiss_notices();
                    match target {
                        OutputTarget::Session(id) => self.request_delete(id, services),
                        OutputTarget::Unassigned(handle) => self.request_delete_unassigned(&handle),
                    }
                }
            }
            Mode::CreateFailed(failure) => {
                let failure = failure.clone();
                self.dismiss_notices();
                match key.code {
                    KeyCode::Char('n') if key.modifiers.is_empty() => {
                        self.reopen_form(failure.form, services);
                    }
                    KeyCode::Char('p') if key.modifiers.is_empty() => {
                        self.run_in_project_dir(failure.form, services);
                    }
                    _ => self.mode = Mode::Browse,
                }
            }
        }
    }

    /// `s`: opens Settings with the first item selected. The installed tools are looked up now,
    /// once (ST-14).
    fn open_settings(&mut self, services: &Services) {
        self.mode = Mode::Settings(SettingsView::new(installed_tool_ids(services)));
    }

    /// One key in Settings: the view says what it asks for. A change is saved first and shown
    /// only if the save committed; a failed save leaves the old value on screen and in force.
    fn handle_settings_key(&mut self, key: &KeyEvent, services: &mut Services) {
        let now = services.timer.now();
        let Mode::Settings(view) = &mut self.mode else {
            return;
        };
        match view.key(key, now, &self.settings) {
            SettingsKey::Nothing => {}
            SettingsKey::Close => self.mode = Mode::Browse,
            SettingsKey::Change(next) => {
                let item = view.selected;
                let old = view.value_text(item, &self.settings);
                let committed = match self.commit_settings(services, next) {
                    CommitOutcome::Applied => true,
                    CommitOutcome::AppliedUnconfirmed(notice) => {
                        self.notices.push(notice);
                        true
                    }
                    CommitOutcome::NotApplied(error) if item == SettingsItem::KeyBindings => {
                        self.notices.push(Notice::key_bindings_save_failed(
                            &services.location,
                            &error.source,
                        ));
                        false
                    }
                    CommitOutcome::NotApplied(error) => {
                        self.notices.push(Notice::setting_save_failed(
                            &services.location,
                            item,
                            &old,
                            &error.source,
                        ));
                        false
                    }
                };
                // A committed tool change looks the installed tools up once more (ST-14).
                if committed && item == SettingsItem::DefaultTool {
                    let installed = installed_tool_ids(services);
                    if let Mode::Settings(view) = &mut self.mode {
                        view.set_installed(installed);
                    }
                }
            }
        }
    }

    /// Quit leaves every agent as it is. A stop in progress is abandoned: the hang-up already sent
    /// is not undone, and nothing more is sent or written (research S-11).
    fn quit(&mut self) {
        self.stopping.clear();
        self.unassigned_stops.clear();
        self.pending_delete.clear();
        self.should_quit = true;
    }

    /// The selectable rows of the list, top to bottom: each project header, then, when the project
    /// is unfolded, its sessions in creation order; after all projects, the Unassigned sessions.
    pub fn visible_rows(&self) -> Vec<Selected> {
        let mut rows = Vec::new();
        for project in &self.projects.projects {
            rows.push(Selected::Project(project.id));
            if !project.folded {
                rows.extend(
                    self.sessions
                        .in_project(project.id)
                        .map(|session| Selected::Session(session.id)),
                );
            }
        }
        rows.extend(
            self.unassigned
                .rows()
                .iter()
                .map(|row| Selected::Unassigned(row.handle.clone())),
        );
        rows
    }

    /// Whether the terminal should be asked for mouse reports now: the setting is on and the screen
    /// shows the list. Settings and the final output replace the list, so they ask for none;
    /// forms, inputs, and confirmations are drawn over the list and keep them (research MS-02).
    pub fn wants_mouse(&self) -> bool {
        self.settings.mouse_enabled
            && !matches!(self.mode, Mode::Settings(_) | Mode::FinalOutput(_))
    }

    /// The rows the list draws: [`App::visible_rows`] with the header of the Unassigned group
    /// before its rows. The header is not selectable, so movement uses `visible_rows`.
    pub fn display_rows(&self) -> Vec<ListRow> {
        let mut rows = Vec::new();
        for row in self.visible_rows() {
            if matches!(row, Selected::Unassigned(_)) && !rows.contains(&ListRow::UnassignedHeader)
            {
                rows.push(ListRow::UnassignedHeader);
            }
            rows.push(match row {
                Selected::Project(id) => ListRow::Project(id),
                Selected::Session(id) => ListRow::Session(id),
                Selected::Unassigned(handle) => ListRow::Unassigned(handle),
            });
        }
        rows
    }

    /// The project of the selected row: the project itself, or the one a session belongs to. An
    /// Unassigned session belongs to no project.
    pub fn selected_project(&self) -> Option<&Project> {
        let id = match self.selected.clone()? {
            Selected::Project(id) => id,
            Selected::Session(id) => self.sessions.get(id)?.project,
            Selected::Unassigned(_) => return None,
        };
        self.projects
            .index_of(id)
            .map(|index| &self.projects.projects[index])
    }

    /// The selected project, only when the selected row is its header.
    fn selected_header(&self) -> Option<&Project> {
        match self.selected.clone()? {
            Selected::Project(id) => self
                .projects
                .index_of(id)
                .map(|index| &self.projects.projects[index]),
            Selected::Session(_) | Selected::Unassigned(_) => None,
        }
    }

    /// Moves the selection up one row; the first stays selected (no wrap). A selection that is no
    /// row any more (nothing is selected, or its row is gone) goes to the first row.
    fn select_previous(&mut self) {
        self.select_by(|index, _| index.saturating_sub(1));
    }

    /// Moves the selection down one row; the last stays selected (no wrap).
    fn select_next(&mut self) {
        self.select_by(|index, last| (index + 1).min(last));
    }

    fn select_by(&mut self, target: impl Fn(usize, usize) -> usize) {
        let rows = self.visible_rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let current = self
            .selected
            .as_ref()
            .and_then(|selected| rows.iter().position(|row| row == selected));
        self.selected = Some(rows[current.map_or(0, |index| target(index, last))].clone());
    }

    /// Every session in list order whatever the folding: the sessions of each project, projects
    /// in their order (research L-14).
    pub fn list_order(&self) -> Vec<SessionId> {
        self.projects
            .projects
            .iter()
            .flat_map(|project| self.sessions.in_project(project.id))
            .map(|session| session.id)
            .collect()
    }

    /// `w` (FR-018): selects the next Waiting session after the selection, wrapping once. A
    /// header starts before the first session of its project and nothing selected starts at the
    /// top. The project of the session it finds is unfolded and saved like `f` does. When the
    /// selected session is the only one waiting nothing changes; when none is, a notice says so.
    fn select_next_waiting(&mut self, services: &mut Services) {
        let order = self.list_order();
        let start = match self.selected.clone() {
            None => 0,
            // The Unassigned rows come after every session: the search starts again at the top.
            Some(Selected::Unassigned(_)) => order.len(),
            Some(Selected::Session(id)) => order
                .iter()
                .position(|candidate| *candidate == id)
                .map_or(0, |index| index + 1),
            Some(Selected::Project(id)) => order
                .iter()
                .position(|candidate| {
                    self.sessions
                        .get(*candidate)
                        .is_some_and(|session| session.project == id)
                })
                .unwrap_or_else(|| self.sessions_before(id)),
        };
        let waiting = (0..order.len())
            .map(|step| order[(start + step) % order.len()])
            .find(|id| {
                self.sessions
                    .get(*id)
                    .is_some_and(|session| session.status == SessionStatus::Waiting)
            });
        let Some(id) = waiting else {
            self.notices.push(Notice::none_waiting());
            return;
        };
        if self.selected == Some(Selected::Session(id)) {
            return;
        }
        let Some(project) = self.sessions.get(id).map(|session| session.project) else {
            return;
        };
        let folded = self
            .projects
            .index_of(project)
            .is_some_and(|index| self.projects.projects[index].folded);
        if folded {
            let next = self.projects.with_toggled_fold(project);
            match self.commit(services, next) {
                CommitOutcome::Applied => {}
                CommitOutcome::AppliedUnconfirmed(notice) => self.notices.push(notice),
                CommitOutcome::NotApplied(error) => {
                    self.notices
                        .push(Notice::save_failed(&services.location, &error.source));
                    return;
                }
            }
        }
        // The next draw scrolls the row into view.
        self.selected = Some(Selected::Session(id));
    }

    /// How many sessions belong to projects listed before project `id`: where the sessions of a
    /// project without any would start in [`App::list_order`].
    fn sessions_before(&self, id: ProjectId) -> usize {
        self.projects
            .projects
            .iter()
            .take_while(|project| project.id != id)
            .map(|project| self.sessions.in_project(project.id).count())
            .sum()
    }

    /// Folds or unfolds the project of the selected row and saves the list. On a session row the
    /// project is folded and its header is selected. A failed save leaves the list as it was and
    /// says so in a notice.
    fn toggle_fold(&mut self, services: &mut Services) {
        let Some(project) = self.selected_project() else {
            return;
        };
        let (id, from_session) = (project.id, self.selected_header().is_none());
        let next = self.projects.with_toggled_fold(id);
        match self.commit(services, next) {
            CommitOutcome::Applied => {}
            CommitOutcome::AppliedUnconfirmed(notice) => self.notices.push(notice),
            CommitOutcome::NotApplied(error) => {
                self.notices
                    .push(Notice::save_failed(&services.location, &error.source));
                return;
            }
        }
        if from_session {
            self.selected = Some(Selected::Project(id));
        }
    }

    /// Opens the rename input for the selected project, holding its current name. A session row
    /// does nothing.
    fn open_rename(&mut self) {
        if let Some(project) = self.selected_header() {
            self.mode = Mode::Input(Prompt::rename(project.id, &project.name));
        }
    }

    /// `X` on a project header: asks for confirmation when the project has no sessions, and says
    /// why not otherwise.
    fn request_remove(&mut self) {
        if self.refuse_if_stopping() {
            return;
        }
        let Some(project) = self.selected_header() else {
            return;
        };
        let sessions = self.sessions.total_in(project.id) as u64;
        if sessions == 0 {
            self.mode = Mode::ConfirmRemove(project.id);
        } else {
            self.notices.push(Notice::remove_refused(project, sessions));
        }
    }

    /// `y` in the confirmation: counts are read again, because sessions may have appeared since
    /// `X` (P-10). Then the list without the project is saved. The key leaves the confirmation
    /// either way.
    fn remove_confirmed(&mut self, id: ProjectId, services: &mut Services) {
        self.mode = Mode::Browse;
        let Some(index) = self.projects.index_of(id) else {
            return;
        };
        let sessions = self.sessions.total_in(id) as u64;
        if sessions > 0 {
            let notice = Notice::remove_refused(&self.projects.projects[index], sessions);
            self.notices.push(notice);
            return;
        }
        let next = self.projects.without(id);
        match self.commit(services, next) {
            CommitOutcome::Applied => self.select_after_removal(index),
            CommitOutcome::AppliedUnconfirmed(notice) => {
                self.select_after_removal(index);
                self.notices.push(notice);
            }
            CommitOutcome::NotApplied(error) => self
                .notices
                .push(Notice::save_failed(&services.location, &error.source)),
        }
    }

    /// Selects what took the place of the removed project at `index`, else the one before it.
    fn select_after_removal(&mut self, index: usize) {
        let projects = &self.projects.projects;
        self.selected = projects
            .get(index)
            .or_else(|| index.checked_sub(1).and_then(|before| projects.get(before)))
            .map(|project| Selected::Project(project.id));
    }

    fn dismiss_notices(&mut self) {
        self.notices
            .retain(|notice| notice.dismiss != Dismiss::OnNextNonQuitKey);
    }

    /// A key press while a text input is open.
    fn handle_input_key(&mut self, key: &KeyEvent, services: &mut Services) {
        let Mode::Input(prompt) = &mut self.mode else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.mode = Mode::Browse,
            KeyCode::Enter => self.confirm_input(services),
            KeyCode::Backspace => prompt.input.backspace(),
            KeyCode::Left => prompt.input.left(),
            KeyCode::Right => prompt.input.right(),
            // Printable text only: Ctrl and Alt chords do nothing.
            KeyCode::Char(c) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                prompt.input.insert_char(c);
            }
            _ => {}
        }
    }

    /// Enter in the open input.
    fn confirm_input(&mut self, services: &mut Services) {
        let Mode::Input(prompt) = &self.mode else {
            return;
        };
        match prompt.kind {
            PromptKind::AddPath => {
                let text = prompt.input.text.clone();
                self.confirm_add(&text, services);
            }
            PromptKind::Rename(id) => {
                let text = prompt.input.text.clone();
                self.confirm_rename(id, &text, services);
            }
        }
    }

    /// Renames project `id` to the name typed into the rename input, or says in the input why
    /// not. A name that is the same after trimming closes the input and writes nothing.
    fn confirm_rename(&mut self, id: ProjectId, text: &str, services: &mut Services) {
        let Some(current) = self
            .projects
            .index_of(id)
            .map(|index| self.projects.projects[index].name.clone())
        else {
            self.mode = Mode::Browse;
            return;
        };
        let name = match validate_name(text) {
            Ok(name) => name,
            Err(error) => {
                self.show_input_errors(name_error_lines(error, &current));
                return;
            }
        };
        if name == current {
            self.mode = Mode::Browse;
            return;
        }
        let next = self.projects.with_renamed(id, &name);
        match self.commit(services, next) {
            CommitOutcome::Applied => self.mode = Mode::Browse,
            CommitOutcome::AppliedUnconfirmed(notice) => {
                self.mode = Mode::Browse;
                self.notices.push(notice);
            }
            CommitOutcome::NotApplied(error) => {
                self.show_input_errors(save_failed_lines(&services.location, &error.source));
            }
        }
    }

    /// Registers the directory typed into the add input, or says in the input why not.
    fn confirm_add(&mut self, text: &str, services: &mut Services) {
        let valid = match interpret_path(text, &services.paths, services.dirs.as_ref()) {
            Ok(valid) => valid,
            Err(error) => {
                self.show_input_errors(error.lines());
                return;
            }
        };
        let next = match self.projects.with_added(&valid.canonical, valid.repository) {
            Ok(next) => next,
            Err(Duplicate { index }) => {
                self.mode = Mode::Browse;
                self.selected = Some(Selected::Project(self.projects.projects[index].id));
                self.notices
                    .push(Notice::duplicate_project(&self.projects.projects[index]));
                return;
            }
        };
        let outcome = self.commit(services, next);
        match outcome {
            CommitOutcome::Applied => self.show_added(),
            CommitOutcome::AppliedUnconfirmed(notice) => {
                self.show_added();
                self.notices.push(notice);
            }
            CommitOutcome::NotApplied(error) => {
                self.show_input_errors(save_failed_lines(&services.location, &error.source));
            }
        }
    }

    /// Closes the input and selects the project that was just added at the bottom.
    fn show_added(&mut self) {
        self.mode = Mode::Browse;
        self.selected = self
            .projects
            .projects
            .last()
            .map(|project| Selected::Project(project.id));
    }

    /// Replaces the inline error lines of the open input.
    fn show_input_errors(&mut self, errors: Vec<String>) {
        if let Mode::Input(prompt) = &mut self.mode {
            prompt.errors = errors;
        }
    }

    /// `n`: opens the form for the project of the selected row, or says why not: no tool is
    /// installed (FR-002), or the limit is reached (FR-006). With no projects nothing happens.
    fn open_new_session(&mut self, services: &Services) {
        self.open_session_form(services, FormFocus::Name, false);
    }

    /// The form of `n` and of `p` on a header: the refusals in the order of
    /// contracts/main-screen.md §1, then the form with the keys going to `focus`. With
    /// `check_dir` the project directory is checked too, as `p` has no later chance to say so
    /// before the user has typed a task.
    fn open_session_form(&mut self, services: &Services, focus: FormFocus, check_dir: bool) {
        let Some((project, name, path)) = self.selected_project().map(|project| {
            (
                project.id,
                project.name.clone(),
                PathBuf::from(&project.path),
            )
        }) else {
            return;
        };
        if self.missing.contains(&project) {
            self.notices
                .push(Notice::project_missing(&name, &path.to_string_lossy()));
            return;
        }
        let tools = tool_choices(services);
        if tools.is_empty() {
            self.notices.push(Notice::no_tool(
                &services.tools.commands(),
                &services.tools.display_names(),
                &self.settings.key_bindings,
            ));
            return;
        }
        let live = self.sessions.live_count();
        if live >= self.settings.session_limit.get() {
            self.notices.push(Notice::session_limit(
                live,
                self.settings.session_limit.get(),
                &self.settings.key_bindings,
            ));
            return;
        }
        if check_dir {
            let notice = match dir_state(services.dirs.as_ref(), &path) {
                DirState::Present => None,
                DirState::Missing => {
                    self.missing.insert(project);
                    Some(Notice::project_missing(&name, &path.to_string_lossy()))
                }
                DirState::Inconclusive(error) => Some(Notice::session(no_dir_lines(
                    &path.to_string_lossy(),
                    Some(&error),
                ))),
            };
            if let Some(notice) = notice {
                self.notices.push(notice);
                return;
            }
        }
        let proposal = propose_name(
            self.sessions
                .in_project(project)
                .map(|session| session.name.as_str()),
        );
        let shared = self.sessions.shares_project_dir(project);
        let isolation = form_isolation(services, &path);
        self.mode = Mode::NewSession(
            SessionForm::new(project, tools, proposal, shared)
                .with_tool(self.settings.default_tool)
                .with_isolation(isolation)
                .with_isolated_default(self.settings.default_isolation)
                .with_focus(focus),
        );
    }

    /// `p` on a project header: the new-session form with the focus on the initial prompt. On a
    /// session row that is not Exited: opens the Quick prompt input for it, empty. With no
    /// projects, nothing happens.
    fn open_quick_prompt(&mut self, services: &Services) {
        let Some(Selected::Session(id)) = self.selected else {
            if matches!(self.selected, Some(Selected::Project(_))) {
                self.open_session_form(services, FormFocus::Prompt, true);
            }
            return;
        };
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        if !session.status.is_live() {
            self.notices.push(Notice::session_exited(
                &session.name,
                &self.settings.key_bindings,
            ));
            return;
        }
        if self.is_being_stopped(id) {
            self.notices.push(Notice::session_stopping(&session.name));
            return;
        }
        let quick = QuickPrompt::new(id, session.name.clone());
        self.mode = Mode::QuickPrompt(quick);
    }

    /// Whether session `id` has a Stop or a Delete in progress.
    fn is_being_stopped(&self, id: SessionId) -> bool {
        self.stopping.contains_key(&id) || self.pending_delete.contains_key(&id)
    }

    /// A key press while the Quick prompt input is open: `Esc` drops the text, `Enter` sends it,
    /// and everything else edits it. `Tab` and the other chords the editor ignores do nothing.
    fn handle_quick_prompt_key(&mut self, key: &KeyEvent, services: &mut Services) {
        match key.code {
            KeyCode::Esc => self.mode = Mode::Browse,
            KeyCode::Enter if key.modifiers.is_empty() => self.confirm_quick_prompt(services),
            _ => {
                if let Mode::QuickPrompt(quick) = &mut self.mode {
                    quick.edit(*key);
                }
            }
        }
    }

    /// Enter in the Quick prompt input (contracts/main-screen.md §4). An empty text closes the
    /// input with nothing sent and no notice. A Starting session holds the text until its agent
    /// is ready. A Working, Waiting, or Idle session is sent the text at once: on success the
    /// input closes, the target is selected, and the notice says so; on failure the input stays
    /// open with the text and the host's error.
    fn confirm_quick_prompt(&mut self, services: &mut Services) {
        let Mode::QuickPrompt(quick) = &self.mode else {
            return;
        };
        let Some(prompt) = quick.editor.submission() else {
            self.mode = Mode::Browse;
            return;
        };
        let (target, name) = (quick.target, quick.name.clone());
        if let Err(line) = self.check_prompt_target(target, &name, services) {
            self.quick_prompt_errors(vec![line]);
            return;
        }
        let Some(session) = self.sessions.get(target) else {
            return;
        };
        if session.status == SessionStatus::Starting {
            self.hold_quick_prompt(target, &name, prompt, services);
            return;
        }
        match services.host.send_text(&session.handle, &prompt) {
            Ok(()) => self.close_quick_prompt(target, Notice::prompt_sent(&name)),
            Err(failure) => {
                self.quick_prompt_errors(vec![prompt_send_failed_line(&name, &failure.detail)]);
            }
        }
    }

    /// Rows 2 to 4 of contracts/main-screen.md §4: the line that refuses the send, or `Ok` when
    /// the target may be written to. The host is asked once and nothing is written (research
    /// Q-12): an ended pane, no server, an Exited row, or a vanished session is "exited", and a
    /// listing that failed is a host failure with the host's own text.
    fn check_prompt_target(
        &self,
        target: SessionId,
        name: &str,
        services: &Services,
    ) -> Result<(), String> {
        if self.is_being_stopped(target) {
            return Err(session_stopping_line(name));
        }
        let Some(session) = self.sessions.get(target) else {
            return Err(prompt_exited_line(name));
        };
        if session.status == SessionStatus::Exited {
            return Err(prompt_exited_line(name));
        }
        match services.host.liveness() {
            Liveness::Unknown(failure) => Err(prompt_send_failed_line(name, &failure.detail)),
            liveness => match liveness.state_of(&session.handle) {
                AgentState::Alive(_) => Ok(()),
                AgentState::Ended | AgentState::Unknown => Err(prompt_exited_line(name)),
            },
        }
    }

    /// Rows 5 and 6 of contracts/main-screen.md §4: a prompt for a Starting session becomes its
    /// pending prompt, saved before it is announced (Q-10). A second one is refused, and a save
    /// that did not commit holds nothing; both keep the input open with the text.
    fn hold_quick_prompt(
        &mut self,
        target: SessionId,
        name: &str,
        prompt: PromptText,
        services: &mut Services,
    ) {
        let already = self
            .sessions
            .get(target)
            .is_some_and(|session| session.pending_prompt.is_some());
        if already {
            self.quick_prompt_errors(vec![prompt_already_held_line(name)]);
            return;
        }
        let next = self.sessions.with_pending(target, Some(prompt));
        match self.commit_sessions(services, next) {
            CommitOutcome::Applied => {}
            CommitOutcome::AppliedUnconfirmed(notice) => self.notices.push(notice),
            CommitOutcome::NotApplied(error) => {
                self.quick_prompt_errors(save_failed_lines(&services.location, &error.source));
                return;
            }
        }
        self.close_quick_prompt(target, Notice::prompt_held(name));
    }

    /// Closes the Quick prompt input after a send or a hold: the target is selected, the list has
    /// the focus, and `notice` says what happened.
    fn close_quick_prompt(&mut self, target: SessionId, notice: Notice) {
        self.mode = Mode::Browse;
        self.selected = Some(Selected::Session(target));
        self.notices.push(notice);
    }

    /// Shows `lines` in the open Quick prompt input, which keeps its text.
    fn quick_prompt_errors(&mut self, lines: Vec<String>) {
        if let Mode::QuickPrompt(quick) = &mut self.mode {
            quick.errors = lines;
        }
    }

    /// A key press while the new-session form is open: `Esc` closes it and writes nothing,
    /// `Enter` creates the session, everything else edits the form.
    fn handle_form_key(&mut self, key: &KeyEvent, services: &mut Services) {
        match key.code {
            KeyCode::Esc => self.mode = Mode::Browse,
            KeyCode::Enter => self.confirm_session(services),
            _ => {
                if let Mode::NewSession(form) = &mut self.mode {
                    // The limit message goes at the next key, which may add it again.
                    if form.errors == [prompt_limit_line()] {
                        form.errors.clear();
                    }
                    if form.handle_key(key).is_err() {
                        form.errors = vec![prompt_limit_line()];
                    }
                }
            }
        }
    }

    /// Enter in the form (research S-03): the name is checked first, then the limit again, then
    /// the agent is started. A failure keeps the form open with its text; a limit that was
    /// reached in the meantime closes it and says so in a notice.
    fn confirm_session(&mut self, services: &mut Services) {
        let Mode::NewSession(form) = &self.mode else {
            return;
        };
        let form = form.clone();
        let Some(project) = self
            .projects
            .index_of(form.project)
            .map(|index| self.projects.projects[index].clone())
        else {
            self.mode = Mode::Browse;
            return;
        };
        let existing = self
            .sessions
            .in_project(project.id)
            .map(|session| session.name.as_str());
        let name = match validate_session_name(&form.name.text, existing) {
            Ok(name) => name,
            Err(error) => {
                self.show_form_errors(vec![error.to_string()]);
                return;
            }
        };
        let live = self.sessions.live_count();
        if live >= self.settings.session_limit.get() {
            self.mode = Mode::Browse;
            self.notices.push(Notice::session_limit(
                live,
                self.settings.session_limit.get(),
                &self.settings.key_bindings,
            ));
            return;
        }
        match self.start_session(&form, &project, &name, services) {
            Ok(()) => {}
            Err(StartError::Inline(lines)) => self.show_form_errors(lines),
            Err(StartError::Workspace(error)) => {
                self.mode = Mode::CreateFailed(CreateFailure::new(&form, &name, error));
            }
        }
    }

    /// `n` in the creation-failure dialog: the form again with the same tool, name, and switch
    /// state, focus on the name, and the live check of the project run anew. Nothing is created.
    fn reopen_form(&mut self, form: SessionForm, services: &Services) {
        let Some(path) = self
            .projects
            .index_of(form.project)
            .map(|index| PathBuf::from(&self.projects.projects[index].path))
        else {
            self.mode = Mode::Browse;
            return;
        };
        let switch = form.isolated;
        let mut form = form.with_isolation(form_isolation(services, &path));
        form.isolated = switch && form.isolation_enabled();
        form.focus = FormFocus::Name;
        form.errors.clear();
        form.shared_warning = self.sessions.shares_project_dir(form.project);
        self.mode = Mode::NewSession(form);
    }

    /// `p` in the creation-failure dialog: the 003 creation in the project directory with the
    /// same name and tool. A failure leaves the form open with the switch off and the 003 lines.
    fn run_in_project_dir(&mut self, mut form: SessionForm, services: &mut Services) {
        form.isolated = false;
        form.errors.clear();
        self.mode = Mode::NewSession(form);
        self.confirm_session(services);
    }

    /// Steps 3 to 8 of S-03: the tool and the directory are checked, a workspace is made when the
    /// switch is on, the host is asked for a free id, the agent is started, and the record is
    /// saved. A failure after the workspace exists ends the agent again and rolls the workspace
    /// back. `Err` carries the inline lines; the form stays open.
    fn start_session(
        &mut self,
        form: &SessionForm,
        project: &Project,
        name: &str,
        services: &mut Services,
    ) -> Result<(), StartError> {
        let tool = form
            .chosen_tool()
            .ok_or_else(|| missing_tool_lines(name, None, &services.tools))?;
        let program = services
            .tools
            .installed()
            .into_iter()
            .find(|presence| ToolId::parse(presence.id) == Some(tool.id))
            .and_then(|presence| presence.found)
            .ok_or_else(|| missing_tool_lines(name, Some(tool.id), &services.tools))?;
        match dir_state(services.dirs.as_ref(), Path::new(&project.path)) {
            DirState::Present => {}
            DirState::Missing => {
                self.missing.insert(project.id);
                return Err(vec![project_missing_line(&project.name, &project.path)].into());
            }
            DirState::Inconclusive(error) => {
                return Err(no_dir_lines(&project.path, Some(&error)).into());
            }
        }
        // The switch is only ever on while isolation was available when the form opened; the
        // gateway checks again, so a project that stopped qualifying fails here (FR-002).
        let made = if form.isolated {
            let plan = CreatePlan {
                project: PathBuf::from(&project.path),
                name: name.to_string(),
            };
            let made = services
                .workspaces
                .create(&plan)
                .map_err(StartError::Workspace)?;
            Some(made)
        } else {
            None
        };
        let workspace = made.as_ref().map(|(workspace, _)| workspace);
        match self.start_agent(form, program, project, name, workspace, services) {
            Ok(()) => Ok(()),
            Err(failure) => Err(StartError::Inline(match made {
                None => failure.lines,
                Some((workspace, ledger)) => {
                    if failure.agent_may_run {
                        // The agent may still be using the folder: leave it, and say so.
                        let mut lines = failure.lines;
                        if let Some(summary) = lines.first_mut() {
                            summary.push_str(&format!(
                                " Its isolated workspace {} was left in place.",
                                workspace.path.display()
                            ));
                        }
                        lines
                    } else {
                        let rollback = services.workspaces.rollback(&ledger);
                        with_rollback_outcome(failure.lines, &rollback)
                    }
                }
            })),
        }
    }

    /// Steps 5 to 8 of S-03: the host is asked for a free id, the agent is started in the
    /// workspace folder (or the project directory), and the record is saved, with the form's
    /// initial prompt held when it has one. A save that did not commit ends the agent again.
    fn start_agent(
        &mut self,
        form: &SessionForm,
        program: PathBuf,
        project: &Project,
        name: &str,
        workspace: Option<&Workspace>,
        services: &mut Services,
    ) -> Result<(), StartFailure> {
        let tool = form
            .chosen_tool()
            .ok_or_else(|| StartFailure::ended(missing_tool_lines(name, None, &services.tools)))?;
        let pending_prompt = form.prompt.submission();
        // A name an Unassigned row still shows is never given to a new record, whether or not the
        // listing has it (R-09).
        let shown = |id| self.unassigned.holds(Handle::of(id).as_str());
        let id = match services.host.liveness() {
            Liveness::Unknown(failure) => {
                return Err(StartFailure::ended(start_query_lines(name, &failure)));
            }
            Liveness::NoServer => self.sessions.first_free_id(shown),
            Liveness::Listing(panes) => self
                .sessions
                .first_free_id(|id| panes.contains_key(Handle::of(id).as_str()) || shown(id)),
        };
        let handle = Handle::of(id);
        let request = CreateRequest {
            handle: handle.clone(),
            program,
            dir: workspace.map_or_else(|| PathBuf::from(&project.path), |w| w.path.clone()),
            size: (services.terminal_size)(),
            hint: hint_text(name, &project.name, self.settings.key_bindings.detach()),
            detach: self.settings.key_bindings.detach(),
            env_names: services.agent_env_names.clone(),
        };
        let created = services
            .host
            .create(&request)
            .map_err(|failure| StartFailure::ended(start_host_lines(name, &failure)))?;
        // The host just answered with a running session, so a loss before the next poll is still
        // reported (FR-018).
        self.host_watch.live_at_last_check = true;
        let created_at = wall_seconds(services);
        let session = Session {
            id,
            project: project.id,
            name: name.to_string(),
            tool: tool.id,
            isolated: workspace.is_some(),
            workspace: workspace.cloned(),
            handle: handle.clone(),
            status: SessionStatus::Starting,
            status_since: Some(created_at),
            created_at,
            // Held in the same save that adds the session: a failed save holds nothing (Q-12).
            pending_prompt,
        };
        let sessions = self.sessions.with_added(session);
        let projects = if project.folded {
            self.projects.with_toggled_fold(project.id)
        } else {
            self.projects.clone()
        };
        match services
            .sink
            .save(&SavedState::from((&projects, &sessions, &self.settings)))
        {
            Ok(()) => {}
            Err(error) if error.committed => self
                .notices
                .push(Notice::save_unconfirmed(&services.location, &error.source)),
            Err(error) => {
                // The record never existed, so the agent that was just started must not outlive
                // it: end it, then drop its host entry.
                return Err(match services.signals.kill(created.pid) {
                    Ok(_) => {
                        // A host entry that cannot be removed is dead and unrecorded: the next
                        // creation skips its handle (S-02). It is checked again at once, in case
                        // it still runs: then it is an Unassigned session (C-12).
                        if services.host.remove(&handle).is_err() {
                            self.schedule_recheck(services);
                        }
                        StartFailure::ended(start_save_lines(
                            name,
                            &services.location,
                            &error.source,
                        ))
                    }
                    Err(kill) => {
                        self.schedule_recheck(services);
                        StartFailure {
                            lines: rollback_lines(name, &services.location, &kill, &error.source),
                            agent_may_run: true,
                        }
                    }
                });
            }
        }
        self.projects = projects;
        self.sessions = sessions;
        if workspace.is_some() {
            self.unobserved.insert(id);
        }
        self.selected = Some(Selected::Session(id));
        self.mode = Mode::Browse;
        Ok(())
    }

    /// `Enter` on a session row: a Working session is attached by the run loop; an Exited one
    /// opens its final output. A header does nothing.
    fn request_attach(&mut self, services: &Services) {
        if let Some(Selected::Unassigned(handle)) = self.selected.clone() {
            self.request_attach_unassigned(&handle, services);
            return;
        }
        let Some(Selected::Session(id)) = self.selected else {
            return;
        };
        if self.refuse_if_stopping() {
            return;
        }
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        if session.status.is_live() {
            self.effect = Some(Effect::Attach(id));
        } else {
            let (name, handle) = (session.name.clone(), session.handle.clone());
            self.open_final_output(OutputTarget::Session(id), name, &handle, services);
        }
    }

    /// `Enter` on an Unassigned row: a row whose stop is running says so; a Working one is
    /// attached by the run loop; an Exited one opens its final output.
    fn request_attach_unassigned(&mut self, handle: &Handle, services: &Services) {
        let Some(row) = self.unassigned.get(handle) else {
            return;
        };
        let name = display_host_name(handle.as_str());
        if self.unassigned_stops.contains_key(handle) {
            self.notices.push(Notice::session_stopping(&name));
        } else if row.status == SessionStatus::Working {
            self.effect = Some(Effect::AttachUnassigned(handle.clone()));
        } else {
            self.open_final_output(
                OutputTarget::Unassigned(handle.clone()),
                name,
                handle,
                services,
            );
        }
    }

    /// Reads what the host holds for the ended session at `handle`, once, and opens the screen
    /// for it. No terminal handover, no client, no write (E-09).
    fn open_final_output(
        &mut self,
        target: OutputTarget,
        name: String,
        handle: &Handle,
        services: &Services,
    ) {
        let content = match services.host.final_output(handle) {
            FinalOutput::Held(rows) if rows.is_empty() => OutputContent::Empty,
            FinalOutput::Held(rows) => OutputContent::Lines(rows),
            FinalOutput::Gone => OutputContent::Gone,
        };
        self.mode = Mode::FinalOutput(OutputView {
            target,
            name,
            content,
        });
    }

    /// When the selected row is a session that is being stopped: says so in a notice and returns
    /// true, so the caller changes nothing (FR-020).
    fn refuse_if_stopping(&mut self) -> bool {
        let Some(Selected::Session(id)) = self.selected else {
            return false;
        };
        if !self.stopping.contains_key(&id) {
            return false;
        }
        if let Some(session) = self.sessions.get(id) {
            self.notices.push(Notice::session_stopping(&session.name));
        }
        true
    }

    /// `S` on a session row: a Working session asks for confirmation; an Exited one says that only
    /// Delete is left; one that is being stopped says so. A header does nothing.
    fn request_stop(&mut self) {
        if let Some(Selected::Unassigned(handle)) = self.selected.clone() {
            self.request_unassigned(&handle, |app, handle| {
                app.mode = Mode::ConfirmStopUnassigned(handle);
            });
            return;
        }
        let Some(Selected::Session(id)) = self.selected else {
            return;
        };
        if self.refuse_if_stopping() {
            return;
        }
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        match session.status {
            status if status.is_live() => self.mode = Mode::ConfirmStop(id),
            _ => self.notices.push(Notice::session_exited(
                &session.name,
                &self.settings.key_bindings,
            )),
        }
    }

    /// `X`: on a session row asks to delete it; on a header it is the project removal of 002.
    fn request_delete_or_remove(&mut self, services: &mut Services) {
        match self.selected.clone() {
            Some(Selected::Session(id)) => self.request_delete(id, services),
            Some(Selected::Unassigned(handle)) => self.request_delete_unassigned(&handle),
            _ => self.request_remove(),
        }
    }

    /// `S` on an Unassigned row: a row whose stop is running says so; an Exited one says that it
    /// has exited (C-11); a Working one is handed to `act`.
    fn request_unassigned(&mut self, handle: &Handle, act: impl FnOnce(&mut Self, Handle)) {
        let Some(row) = self.unassigned.get(handle) else {
            return;
        };
        let name = display_host_name(handle.as_str());
        if self.unassigned_stops.contains_key(handle) {
            self.notices.push(Notice::session_stopping(&name));
        } else if row.status == SessionStatus::Working {
            act(self, handle.clone());
        } else {
            self.notices
                .push(Notice::session_exited(&name, &self.settings.key_bindings));
        }
    }

    /// `X` on an Unassigned row: asks for confirmation, Working or Exited; a row whose stop is
    /// running says so instead.
    fn request_delete_unassigned(&mut self, handle: &Handle) {
        if self.unassigned.get(handle).is_none() {
            return;
        }
        if self.unassigned_stops.contains_key(handle) {
            self.notices
                .push(Notice::session_stopping(&display_host_name(
                    handle.as_str(),
                )));
        } else {
            self.mode = Mode::ConfirmDeleteUnassigned(handle.clone());
        }
    }

    /// `y` in the stop or delete question of an Unassigned session: the host is asked first,
    /// because the agent may have ended since the key. A live agent gets the hang-up and a stop
    /// that ends as `then` says; an ended one is finished at once; a failed query changes nothing
    /// (contracts/main-screen.md §5). The workspace service is never called and nothing is saved.
    fn end_unassigned(&mut self, handle: &Handle, then: StopThen, services: &mut Services) {
        if self.unassigned.get(handle).is_none() {
            return;
        }
        let name = display_host_name(handle.as_str());
        if self.unassigned_stops.contains_key(handle) {
            self.notices.push(Notice::session_stopping(&name));
            return;
        }
        let liveness = services.host.liveness();
        match liveness.state_of(handle) {
            AgentState::Ended => self.finish_unassigned(handle, then, &liveness, services),
            AgentState::Unknown => {
                if let Liveness::Unknown(failure) = &liveness {
                    self.raise_host_query(failure);
                }
            }
            AgentState::Alive(pid) => match send_signal(services.signals.as_ref(), pid, false) {
                // `Gone` is the group having ended already: the next listing confirms it.
                Ok(_) => {
                    let stop = UnassignedStop::requested(
                        handle.clone(),
                        pid,
                        services.timer.now(),
                        &services.timing,
                        then,
                    );
                    self.unassigned_stops.insert(handle.clone(), stop);
                }
                Err(error) => self
                    .notices
                    .push(Notice::kill_failed(&name, Some(&error.to_string()))),
            },
        }
    }

    /// The directory of the project `session` belongs to.
    fn project_path_of(&self, session: &Session) -> Option<PathBuf> {
        self.projects
            .index_of(session.project)
            .map(|index| PathBuf::from(&self.projects.projects[index].path))
    }

    /// `X` on a session row: a session with a workspace is inspected, and the question says what
    /// would be lost (FR-014, FR-015, FR-023); one without, or whose workspace was removed, asks
    /// the 003 question without touching git. A session that is being stopped says so instead.
    fn request_delete(&mut self, id: SessionId, services: &mut Services) {
        if self.refuse_if_stopping() {
            return;
        }
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let workspace = session.workspace.as_ref().filter(|w| !w.removed);
        let project = self.project_path_of(session);
        // A missing project is not looked at: no git check, and Delete touches no file.
        let decision = match (workspace, project) {
            (workspace, Some(project)) if self.missing.contains(&session.project) => {
                let path = project.to_string_lossy().into_owned();
                if workspace.is_some() {
                    DeleteDecision::ProjectMissing { id, path }
                } else {
                    DeleteDecision::PlainProjectMissing { id, path }
                }
            }
            (Some(workspace), Some(project)) => DeleteDecision::from_inspection(
                id,
                services.workspaces.inspect(&project, workspace),
            ),
            _ => DeleteDecision::Plain { id },
        };
        self.mode = Mode::ConfirmDelete(decision);
    }

    /// An answer in the delete question: the host is asked first, because the agent may have ended
    /// (or, for an Exited row, a leftover may still run). An agent that is gone has its record
    /// removed at once; a live one gets the hang-up and a stop that ends in the removal, with
    /// `intent` kept until then; a failed query changes nothing. The key leaves the question
    /// either way.
    fn delete_confirmed(&mut self, id: SessionId, intent: DeleteIntent, services: &mut Services) {
        self.mode = Mode::Browse;
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let name = session.name.clone();
        if self.stopping.contains_key(&id) {
            self.notices.push(Notice::session_stopping(&name));
            return;
        }
        let liveness = services.host.liveness();
        match liveness.state_of(&session.handle) {
            AgentState::Ended => {
                self.pending_delete.insert(id, intent);
                self.finish_delete(id, &liveness, services);
            }
            AgentState::Unknown => {
                if let Liveness::Unknown(failure) = &liveness {
                    self.raise_host_query(failure);
                }
            }
            AgentState::Alive(pid) => match send_signal(services.signals.as_ref(), pid, false) {
                // `Gone` is the group having ended already: the next listing confirms it.
                Ok(_) => {
                    let stopping = Stopping::requested(
                        id,
                        pid,
                        services.timer.now(),
                        &services.timing,
                        StopThen::Delete,
                    );
                    self.pending_delete.insert(id, intent);
                    self.stopping.insert(id, stopping);
                    self.discard_held_prompt(id, services);
                }
                Err(error) => self
                    .notices
                    .push(Notice::kill_failed(&name, Some(&error.to_string()))),
            },
        }
    }

    /// The agent of session `id` is gone. A session with a workspace that is being deleted is
    /// checked again first, and when more would be lost than the user was told (or the check
    /// fails) the question is asked again and nothing is removed (FR-018). Then the host entry is
    /// removed if the listing still shows one, the record is removed with one write, and only
    /// after that the workspace is removed (`force` only for "delete everything"); the next
    /// visible row (else the previous one) is selected when this row was. A write that fails
    /// keeps the record, shown as Exited since its agent has ended, says so, and removes nothing.
    fn finish_delete(&mut self, id: SessionId, liveness: &Liveness, services: &mut Services) {
        let intent = self.pending_delete.remove(&id);
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let name = session.name.clone();
        let handle = session.handle.clone();
        let project_id = session.project;
        let tracked = session
            .workspace
            .clone()
            .filter(|workspace| !workspace.removed)
            .zip(self.project_path_of(session));
        // Without a recorded choice nothing is removed from disk.
        let choice = intent.map_or(DeleteChoice::Keep, |intent| intent.choice);
        if let (Some((workspace, project)), Some(told)) = (&tracked, intent)
            && told.choice.removes_workspace()
        {
            // A directory that went away since the question was asked is not inspected: the
            // question is asked again as the missing-project one and nothing is removed.
            if matches!(
                dir_state(services.dirs.as_ref(), project),
                DirState::Missing
            ) {
                self.missing.insert(project_id);
                if self.mode == Mode::Browse {
                    self.mode = Mode::ConfirmDelete(DeleteDecision::ProjectMissing {
                        id,
                        path: project.to_string_lossy().into_owned(),
                    });
                }
                return;
            }
            let now = DeleteDecision::from_inspection(
                id,
                services.workspaces.inspect(project, workspace),
            );
            if now.exceeds(&told) {
                // A form or input the user has open is not replaced; they ask again with X.
                if self.mode == Mode::Browse {
                    self.mode = Mode::ConfirmDelete(now);
                }
                return;
            }
        }
        let shown =
            matches!(liveness, Liveness::Listing(panes) if panes.contains_key(handle.as_str()));
        if shown {
            // A host entry that cannot be removed is dead and unrecorded: the next creation skips
            // its handle (S-02). It is checked again at once, in case it still runs: then it is
            // an Unassigned session (C-12).
            if services.host.remove(&handle).is_err() {
                self.schedule_recheck(services);
            }
        }
        let rows = self.visible_rows();
        let next = self.sessions.without(id);
        let state = SavedState::from((&self.projects, &next, &self.settings));
        if let Err(error) = services.sink.save(&state) {
            self.sessions = self.sessions.with_displayed(&[(
                id,
                SessionStatus::Exited,
                wall_seconds(services),
            )]);
            self.notices.push(Notice::delete_failed(
                &name,
                &services.location,
                &error.source,
                &self.settings.key_bindings,
            ));
            return;
        }
        self.sessions = next;
        self.observations.remove(&id);
        self.held_failures.remove(&id);
        if self.selected == Some(Selected::Session(id)) {
            let position = rows.iter().position(|row| *row == Selected::Session(id));
            let rows = self.visible_rows();
            self.selected = position.and_then(|index| {
                rows.get(index)
                    .or_else(|| index.checked_sub(1).and_then(|before| rows.get(before)))
                    .cloned()
            });
        }
        if let Some((workspace, project)) = tracked {
            if choice.removes_workspace() {
                let report = services.workspaces.remove(
                    &project,
                    &workspace,
                    choice == DeleteChoice::DeleteEverything,
                );
                // The session has left the list whatever the report says; nothing is retried
                // (FR-021, FR-022).
                self.notices
                    .extend(Notice::workspace_deleted(&name, &workspace, &report));
            } else if choice == DeleteChoice::KeepUnchecked {
                self.notices.push(Notice::deleted_project_missing(
                    &name,
                    &workspace,
                    &project.to_string_lossy(),
                ));
            }
        }
    }

    /// `y` in the stop confirmation: the host is asked first, because the agent may have ended
    /// since `S`. An ended agent becomes Exited with one write; a live one gets the hang-up and a
    /// stop in progress; a failed query changes nothing. The key leaves the confirmation either way.
    fn stop_confirmed(&mut self, id: SessionId, services: &mut Services) {
        self.mode = Mode::Browse;
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let name = session.name.clone();
        if !session.status.is_live() {
            self.notices
                .push(Notice::session_exited(&name, &self.settings.key_bindings));
            return;
        }
        if self.stopping.contains_key(&id) {
            self.notices.push(Notice::session_stopping(&name));
            return;
        }
        let liveness = services.host.liveness();
        match liveness.state_of(&session.handle) {
            AgentState::Ended => {
                self.mark_exited(&[id], services);
                self.notices
                    .push(Notice::session_exited(&name, &self.settings.key_bindings));
            }
            AgentState::Unknown => {
                if let Liveness::Unknown(failure) = &liveness {
                    self.raise_host_query(failure);
                }
            }
            AgentState::Alive(pid) => match send_signal(services.signals.as_ref(), pid, false) {
                // `Gone` is the group having ended already: the next listing confirms it.
                Ok(_) => {
                    let stopping = Stopping::requested(
                        id,
                        pid,
                        services.timer.now(),
                        &services.timing,
                        StopThen::MarkExited,
                    );
                    self.stopping.insert(id, stopping);
                    self.discard_held_prompt(id, services);
                }
                Err(error) => self
                    .notices
                    .push(Notice::kill_failed(&name, Some(&error.to_string()))),
            },
        }
    }

    /// What the host says after the user came back from an attach (research S-13, S-17). An agent
    /// that ended becomes Exited with one write and a notice; one that still runs changes
    /// nothing; a failed query raises the host-query notice and changes nothing. The same row
    /// stays selected. `live_before` is whether the session was live when the attach started: a
    /// tick of the attached loop may have marked it Exited already, and the notice is still due.
    pub fn after_attach(
        &mut self,
        id: SessionId,
        liveness: Liveness,
        live_before: bool,
        services: &mut Services,
    ) {
        self.click = None;
        self.check_projects_at_once(services);
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        // The user was in the agent's terminal: it has been seen running.
        self.unobserved.remove(&id);
        // What the agent did while the user was in it shows at the next tick, which runs at once.
        self.next_poll = Some(services.timer.now());
        if !session.status.is_live() {
            if live_before {
                self.notices.push(Notice::session_ended(
                    &session.name,
                    &self.settings.key_bindings,
                ));
            }
            return;
        }
        match liveness.state_of(&session.handle) {
            AgentState::Alive(_) => {}
            AgentState::Unknown => {
                if let Liveness::Unknown(failure) = &liveness {
                    self.raise_host_query(failure);
                }
            }
            AgentState::Ended => {
                let ended = Notice::session_ended(&session.name, &self.settings.key_bindings);
                self.mark_exited(&[id], services);
                self.notices.push(ended);
            }
        }
    }

    /// Whether the session or Unassigned row behind `handle` still counts as live. A handle with
    /// no record and no row counts as live: nothing is known to have ended.
    fn target_is_live(&self, handle: &Handle) -> bool {
        match self
            .sessions
            .sessions
            .iter()
            .find(|session| session.handle == *handle)
        {
            Some(session) => session.status.is_live(),
            None => self
                .unassigned
                .get(handle)
                .is_none_or(|row| row.status == SessionStatus::Working),
        }
    }

    /// Makes the availability pass run before the next draw, so the list shown right after a
    /// detach already has the right marks (C-4, research R-07).
    fn check_projects_at_once(&mut self, services: &Services) {
        if !self.projects.projects.is_empty() {
            self.next_check = Some(services.timer.now());
        }
    }

    /// What the host says after the user came back from attaching to the Unassigned session
    /// `handle`. An agent that ended makes its row Exited, with a notice; one that still runs
    /// changes nothing; a failed query raises the host-query notice. The same row stays selected,
    /// and nothing is saved. `live_before` is as for [`App::after_attach`].
    pub fn after_attach_unassigned(
        &mut self,
        handle: &Handle,
        liveness: &Liveness,
        live_before: bool,
        services: &Services,
    ) {
        self.click = None;
        self.check_projects_at_once(services);
        let Some(row) = self.unassigned.get(handle) else {
            return;
        };
        if row.status != SessionStatus::Working {
            if live_before {
                self.notices.push(Notice::session_ended(
                    &display_host_name(handle.as_str()),
                    &self.settings.key_bindings,
                ));
            }
            return;
        }
        match liveness.state_of(handle) {
            AgentState::Alive(_) => {}
            AgentState::Unknown => {
                if let Liveness::Unknown(failure) = liveness {
                    self.raise_host_query(failure);
                }
            }
            AgentState::Ended => {
                self.unassigned = self.unassigned.with_exited(handle, wall_seconds(services));
                self.notices.push(Notice::session_ended(
                    &display_host_name(handle.as_str()),
                    &self.settings.key_bindings,
                ));
            }
        }
    }

    /// Shows `ids` as Exited and writes the lists once. A write that fails leaves the statuses
    /// shown and says so; they are written with the next change.
    fn mark_exited(&mut self, ids: &[SessionId], services: &mut Services) {
        self.mark_ended(ids, &[], services);
    }

    /// [`App::mark_exited`] that also records the workspaces of `removed` as removed, in the same
    /// write.
    fn mark_ended(&mut self, ids: &[SessionId], removed: &[SessionId], services: &mut Services) {
        let now = wall_seconds(services);
        let changes: Vec<_> = ids
            .iter()
            .map(|id| (*id, SessionStatus::Exited, now))
            .collect();
        for id in ids {
            self.observations.remove(id);
        }
        // Not an observation: no agent counts as alive here, so no held prompt is delivered.
        self.apply_tick(&changes, removed, &Liveness::NoServer, services);
    }

    /// Shows `changes` (status and start of the time in status), records the workspaces of
    /// `removed` as removed, delivers the held prompts that are due, and writes the lists once.
    /// A write that fails leaves the statuses shown and says so; they are written with the next
    /// change.
    ///
    /// Delivery is at most once (contracts/delivery.md, research Q-09). A session is due when it
    /// holds a prompt, now displays `status::delivery_status` of its tool (Idle with idle
    /// recognition, otherwise Working), `liveness` shows its agent alive, and no stop or delete
    /// of it is under way. The due prompts are cleared in the state that is saved, in the same
    /// write as the changes, and only after that write succeeded is each sent. A write that fails
    /// sends nothing; the prompts stay held and are tried again at the next observation. A send
    /// that fails puts its prompt back, saves again, and says so once per prompt. A tick with no
    /// change and nothing due writes nothing.
    fn apply_tick(
        &mut self,
        changes: &[(SessionId, SessionStatus, u64)],
        removed: &[SessionId],
        liveness: &Liveness,
        services: &mut Services,
    ) {
        let mut shown = self.sessions.with_displayed(changes);
        for id in removed {
            shown = shown.with_workspace_removed(*id);
        }
        // A prompt that is gone (Exited, delivered, discarded) is no longer waiting for its notice.
        self.held_failures.retain(|id| {
            shown
                .get(*id)
                .is_some_and(|session| session.pending_prompt.is_some())
        });
        let due = self.due_prompts(&shown, liveness, services);
        if changes.is_empty() && due.is_empty() {
            return;
        }
        // Whatever the write does, the statuses are shown and the prompts are still held.
        self.sessions = shown.clone();
        let cleared = due
            .iter()
            .fold(shown, |list, due| list.with_pending(due.id, None));
        let state = SavedState::from((&self.projects, &cleared, &self.settings));
        if let Err(error) = services.sink.save(&state) {
            self.raise_save_status_failed(services, &error.source);
            return;
        }
        self.sessions = cleared;
        let mut failed = false;
        for due in due {
            match services.host.send_text(&due.handle, &due.prompt) {
                Ok(()) => {
                    self.held_failures.remove(&due.id);
                    self.notices.push(Notice::held_prompt_sent(&due.name));
                }
                Err(failure) => {
                    failed = true;
                    self.sessions = self.sessions.with_pending(due.id, Some(due.prompt));
                    if self.held_failures.insert(due.id) {
                        self.notices
                            .push(Notice::held_prompt_failed(&due.name, &failure));
                    }
                }
            }
        }
        if failed {
            let state = SavedState::from((&self.projects, &self.sessions, &self.settings));
            if let Err(error) = services.sink.save(&state) {
                self.raise_save_status_failed(services, &error.source);
            }
        }
    }

    /// The held prompts of `sessions` that [`App::apply_tick`] may deliver now, in session order.
    fn due_prompts(
        &self,
        sessions: &SessionList,
        liveness: &Liveness,
        services: &Services,
    ) -> Vec<DuePrompt> {
        sessions
            .sessions
            .iter()
            .filter(|session| {
                session.status
                    == crate::status::delivery_status(
                        (services.adapter)(session.tool).capabilities(),
                    )
            })
            .filter(|session| matches!(liveness.state_of(&session.handle), AgentState::Alive(_)))
            .filter(|session| {
                !self.stopping.contains_key(&session.id)
                    && !self.pending_delete.contains_key(&session.id)
            })
            .filter_map(|session| {
                Some(DuePrompt {
                    id: session.id,
                    name: session.name.clone(),
                    handle: session.handle.clone(),
                    prompt: session.pending_prompt.clone()?,
                })
            })
            .collect()
    }

    /// Raises M-S-SAVE-STATUS unless the same notice is showing already: a write that keeps
    /// failing is tried at every observation, and must not stack a notice each time.
    fn raise_save_status_failed(&mut self, services: &Services, source: &io::Error) {
        let notice = Notice::save_status_failed(&services.location, source);
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    /// Discards the held prompt of session `id` and forgets its failure notice (research Q-14):
    /// a Stop or a Delete has begun. The change is written once; a write that fails leaves the
    /// prompt discarded in memory and says so.
    fn discard_held_prompt(&mut self, id: SessionId, services: &mut Services) {
        self.held_failures.remove(&id);
        if self
            .sessions
            .get(id)
            .is_none_or(|session| session.pending_prompt.is_none())
        {
            return;
        }
        self.sessions = self.sessions.with_pending(id, None);
        let state = SavedState::from((&self.projects, &self.sessions, &self.settings));
        if let Err(error) = services.sink.save(&state) {
            self.raise_save_status_failed(services, &error.source);
        }
    }

    /// Replaces the host-query notice, if any: at most one exists.
    fn raise_host_query(&mut self, failure: &HostFailure) {
        self.notices
            .retain(|notice| notice.kind != NoticeKind::HostQuery);
        self.notices.push(Notice::host_query(failure));
    }

    /// Raises M-L-SCREENS in place of any other host-query notice (at most one exists).
    fn raise_screens_failed(&mut self, failure: &HostFailure) {
        self.notices
            .retain(|notice| notice.kind != NoticeKind::HostQuery);
        self.notices.push(Notice::screens_failed(failure));
    }

    /// An observation that failed leaves no verdict half held: every live session starts its hold
    /// again (FR-009).
    fn forget_pending(&mut self) {
        for observation in self.observations.values_mut() {
            observation.forget_pending();
        }
    }

    /// Replaces the inline error lines of the open form.
    fn show_form_errors(&mut self, errors: Vec<String>) {
        if let Mode::NewSession(form) = &mut self.mode {
            form.errors = errors;
        }
    }
}

/// Sends the hang-up, or the kill when `kill` is set, to the process group of an agent. A pid of 1
/// or less is refused here, before any signal goes out, so no stop can ever reach the manager's
/// own group or every process (research S-10).
/// The injected clock as seconds since the Unix epoch (0 before it).
fn wall_seconds(services: &Services) -> u64 {
    services
        .clock
        .now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The start of a status found different at launch (FR-023, research R-10): the host's last
/// output time for a new Waiting or Idle status, kept inside `saved_start..=launched_at`, the only
/// span in which the change can have happened; otherwise the time of launch.
fn launch_status_start(
    status: SessionStatus,
    activity: Option<u64>,
    saved_start: u64,
    launched_at: u64,
) -> u64 {
    crate::status::wake::bounded_start(status, activity, saved_start, launched_at)
}

fn send_signal(signals: &dyn GroupSignals, pid: u32, kill: bool) -> io::Result<SignalOutcome> {
    if pid <= 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing to signal process group {pid}"),
        ));
    }
    if kill {
        signals.kill(pid)
    } else {
        signals.hangup(pid)
    }
}

/// The size of the real terminal, as a new agent starts with; 80 by 24 when it cannot be read.
pub fn terminal_size() -> (u16, u16) {
    ratatui::crossterm::terminal::size().unwrap_or((80, 24))
}

/// Why `start_session` did not start the agent.
enum StartError {
    /// The form stays open and shows these lines.
    Inline(Vec<String>),
    /// The workspace could not be created: the creation-failure dialog takes over.
    Workspace(CreateError),
}

impl From<Vec<String>> for StartError {
    fn from(lines: Vec<String>) -> Self {
        Self::Inline(lines)
    }
}

/// A start that failed after the first host query: the inline lines, and whether the agent that
/// was started could not be ended (so nothing it may be using can be removed).
struct StartFailure {
    lines: Vec<String>,
    agent_may_run: bool,
}

impl StartFailure {
    /// No agent runs any more.
    fn ended(lines: Vec<String>) -> Self {
        Self {
            lines,
            agent_may_run: false,
        }
    }
}

/// What the live check says about isolation for the project at `path`: availability, and, only
/// when it is available, the one uncommitted-changes check (a failed check shows no note).
fn form_isolation(services: &Services, path: &Path) -> FormIsolation {
    let availability = services.workspaces.availability(path);
    let uncommitted = match availability {
        Availability::Available { .. } => services.workspaces.has_uncommitted(path).ok(),
        Availability::Unavailable(_) => None,
    };
    FormIsolation::from_checks(availability, uncommitted)
}

/// The session tools that are installed now, in `SESSION_TOOLS` order, as Settings shows them.
fn installed_tool_ids(services: &Services) -> Vec<ToolId> {
    services
        .tools
        .installed()
        .into_iter()
        .filter_map(|presence| ToolId::parse(presence.id))
        .collect()
}

/// The session tools that are installed now, as the form offers them.
fn tool_choices(services: &Services) -> Vec<ToolChoice> {
    services
        .tools
        .installed()
        .into_iter()
        .filter_map(|presence| {
            ToolId::parse(presence.id).map(|id| ToolChoice {
                id,
                display_name: presence.display_name,
            })
        })
        .collect()
}

/// Where terminal events come from.
pub trait EventSource {
    /// The next event, waiting at most `timeout`: `Ok(None)` means the wait timed out. With no
    /// timeout the call blocks until an event arrives.
    fn next(&mut self, timeout: Option<Duration>) -> io::Result<Option<Event>>;
}

/// A scripted source for tests: events in order, then an end-of-input error. The timeout is
/// ignored: this source never times out.
impl EventSource for VecDeque<Event> {
    fn next(&mut self, _timeout: Option<Duration>) -> io::Result<Option<Event>> {
        self.pop_front()
            .map(Some)
            .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))
    }
}

/// Terminal events from crossterm: `poll` for the timeout, then `read`. With no timeout the
/// call blocks in `read`, so an idle screen wakes up for nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct CrosstermEvents;

impl EventSource for CrosstermEvents {
    fn next(&mut self, timeout: Option<Duration>) -> io::Result<Option<Event>> {
        match timeout {
            None => event::read().map(Some),
            Some(timeout) => {
                if event::poll(timeout)? {
                    event::read().map(Some)
                } else {
                    Ok(None)
                }
            }
        }
    }
}

/// [`run_with_screen`] with no terminal to hand over: an attach still runs the host's client, but
/// nothing leaves the main screen first. For loops that have no real terminal.
pub fn run<B, E>(
    app: &mut App,
    services: &mut Services,
    events: &mut E,
    terminal: &mut Terminal<B>,
) -> io::Result<()>
where
    B: Backend,
    B::Error: Send + Sync + 'static,
    E: EventSource + ?Sized,
{
    run_with_screen(app, services, events, terminal, &NoScreen)
}

/// Draws, waits for one event or for the next time-driven wake-up, handles the event, runs
/// [`App::tick`], and performs the effect the event asked for, until Quit. Quit ends the loop
/// right after its event: nothing is ticked, drawn or read after it.
pub fn run_with_screen<B, E>(
    app: &mut App,
    services: &mut Services,
    events: &mut E,
    terminal: &mut Terminal<B>,
    screen: &dyn Screen,
) -> io::Result<()>
where
    B: Backend,
    B::Error: Send + Sync + 'static,
    E: EventSource + ?Sized,
{
    loop {
        screen.set_mouse_reports(app.wants_mouse());
        terminal
            .draw(|frame| {
                let plan = render::render(frame, app, services);
                let area = frame.area();
                theme::paint(frame.buffer_mut(), area, &plan, app.theme.palette());
            })
            .map_err(io::Error::other)?;
        let timeout = app.next_wake(services.timer.now());
        if let Some(event) = events.next(timeout)? {
            app.handle_event(&event, services);
            if app.should_quit {
                return Ok(());
            }
        }
        app.tick(services.timer.now(), services);
        app.check_projects(services.timer.now(), services);
        if let Some(effect) = app.effect.take() {
            perform(effect, app, services, terminal, screen)?;
            // A detach set the pass due: it runs before the next draw (C-4).
            app.check_projects(services.timer.now(), services);
        }
    }
}

/// Waits for the tmux client of an attach in small steps and keeps observing meanwhile, so the
/// other sessions still ring (`contracts/session-host.md`). No event is read and nothing is
/// drawn. A failed check does not take the terminal back early: it falls back to a blocking
/// wait.
///
/// The host holds an ended pane, so the client no longer returns by itself when the agent ends
/// (FR-019): after the first tick in which `target` is no longer live, its clients are detached,
/// once. A failed detach changes nothing; the client stays until the user leaves it (A-E5).
fn wait_for_client(
    client: &mut dyn AttachClient,
    app: &mut App,
    services: &mut Services,
    target: &Handle,
) {
    let mut detached = false;
    loop {
        match client.try_wait() {
            Ok(true) => return,
            Err(_) => {
                let _ = client.wait();
                return;
            }
            Ok(false) => {
                let now = services.timer.now();
                app.tick(now, services);
                if !detached && !app.target_is_live(target) {
                    detached = true;
                    let _ = services.host.detach(target);
                }
                let check = services.timing.attach_check;
                services.timer.sleep(
                    app.next_poll_wake(now)
                        .map_or(check, |wake| wake.min(check)),
                );
            }
        }
    }
}

/// Does what `effect` asks. An attach hands the terminal to the host's client: suspend, attach,
/// wait for the client while observing, resume, clear, then one question to the host. No event is
/// read in between, so the manager consumes no input while the agent has the terminal (research
/// S-13).
fn perform<B>(
    effect: Effect,
    app: &mut App,
    services: &mut Services,
    terminal: &mut Terminal<B>,
    screen: &dyn Screen,
) -> io::Result<()>
where
    B: Backend,
    B::Error: Send + Sync + 'static,
{
    let id = match effect {
        Effect::Attach(id) => id,
        Effect::AttachUnassigned(handle) => {
            return perform_unassigned(&handle, app, services, terminal, screen);
        }
    };
    let Some(session) = app.sessions.get(id) else {
        return Ok(());
    };
    let handle = session.handle.clone();
    let live_before = session.status.is_live();
    let project_name = app
        .projects
        .index_of(session.project)
        .map_or("", |index| app.projects.projects[index].name.as_str());
    let hint = hint_text(
        &session.name,
        project_name,
        app.settings.key_bindings.detach(),
    );
    app.bell.attach_started(id);
    screen.suspend()?;
    // A client that could not even start leaves the user on the list; the question to the host
    // below says whether the agent still runs.
    if let Ok(mut client) = services
        .host
        .attach(&handle, &hint, app.settings.key_bindings.detach())
    {
        wait_for_client(client.as_mut(), app, services, &handle);
    }
    screen.resume()?;
    terminal.clear().map_err(io::Error::other)?;
    // Also after a client that did not start: the quiet window is the same.
    app.bell
        .detached(id, services.timer.now() + services.timing.detach_quiet);
    let liveness = services.host.liveness();
    app.after_attach(id, liveness, live_before, services);
    Ok(())
}

/// An attach to a host session with no record: the same steps as [`perform`], with the hint
/// `Unassigned` as its group, and no bell bookkeeping, since Unassigned rows never ring.
fn perform_unassigned<B>(
    handle: &Handle,
    app: &mut App,
    services: &mut Services,
    terminal: &mut Terminal<B>,
    screen: &dyn Screen,
) -> io::Result<()>
where
    B: Backend,
    B::Error: Send + Sync + 'static,
{
    let hint = hint_text(
        &display_host_name(handle.as_str()),
        "Unassigned",
        app.settings.key_bindings.detach(),
    );
    let live_before = app
        .unassigned
        .get(handle)
        .is_some_and(|row| row.status == SessionStatus::Working);
    screen.suspend()?;
    if let Ok(mut client) = services
        .host
        .attach(handle, &hint, app.settings.key_bindings.detach())
    {
        wait_for_client(client.as_mut(), app, services, handle);
    }
    screen.resume()?;
    terminal.clear().map_err(io::Error::other)?;
    let liveness = services.host.liveness();
    app.after_attach_unassigned(handle, &liveness, live_before, services);
    Ok(())
}

/// Runs the main screen on the real terminal. The terminal is restored before this returns,
/// also when the loop fails, so the caller can print the error on a normal screen.
pub fn run_main_screen(app: &mut App, services: &mut Services) -> io::Result<()> {
    let session = TerminalSession::open(Arc::new(CrosstermControl))?;
    let result = Terminal::new(CrosstermBackend::new(io::stdout())).and_then(|mut terminal| {
        run_with_screen(app, services, &mut CrosstermEvents, &mut terminal, &session)
    });
    drop(session);
    result
}

#[cfg(test)]
mod tests {
    use super::testing::{
        MemorySink, location, select_index, selected_index, send_failure, services, services_with,
    };
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn key_of_kind(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent::new_with_kind(code, modifiers, kind))
    }

    fn presence(
        display_name: &'static str,
        command: &'static str,
        installed: bool,
    ) -> ToolPresence {
        ToolPresence {
            id: if command == "agy" {
                "antigravity"
            } else {
                command
            },
            display_name,
            command,
            found: installed.then(|| std::path::PathBuf::from("/usr/bin").join(command)),
        }
    }

    /// Claude Code then Antigravity, as `SUPPORTED_TOOLS` orders them.
    fn both_tools(claude: bool, antigravity: bool) -> Vec<ToolPresence> {
        vec![
            presence("Claude Code", "claude", claude),
            presence("Antigravity", "agy", antigravity),
        ]
    }

    fn only_line(notice: Notice) -> String {
        assert_eq!(notice.kind, NoticeKind::MissingTools);
        assert_eq!(notice.dismiss, Dismiss::Never);
        assert_eq!(notice.lines.len(), 1);
        notice.lines.into_iter().next().unwrap()
    }

    #[test]
    fn both_tools_found_means_no_notice() {
        assert_eq!(Notice::missing_tools(&both_tools(true, true)), None);
    }

    #[test]
    fn no_tools_to_check_means_no_notice() {
        assert_eq!(Notice::missing_tools(&[]), None);
    }

    #[test]
    fn missing_antigravity_names_only_antigravity() {
        let notice = Notice::missing_tools(&both_tools(true, false)).unwrap();
        assert_eq!(
            only_line(notice),
            "Antigravity (agy) not found: sessions using Antigravity cannot be created; install it and restart oxherd"
        );
    }

    #[test]
    fn missing_claude_code_names_only_claude_code() {
        let notice = Notice::missing_tools(&both_tools(false, true)).unwrap();
        assert_eq!(
            only_line(notice),
            "Claude Code (claude) not found: sessions using Claude Code cannot be created; install it and restart oxherd"
        );
    }

    #[test]
    fn neither_tool_found_says_no_session_can_be_created() {
        let notice = Notice::missing_tools(&both_tools(false, false)).unwrap();
        assert_eq!(
            only_line(notice),
            "No supported agent tool found (Claude Code: claude, Antigravity: agy): no sessions can be created; install Claude Code or Antigravity and restart oxherd"
        );
    }

    fn damaged_copy(error: &str) -> DamagedCopy {
        DamagedCopy {
            path: std::path::PathBuf::from("/s/oxherd/state.json.damaged-20261214T090807Z"),
            error: error.to_string(),
        }
    }

    #[test]
    fn the_damaged_state_notice_names_the_copy_and_quotes_the_error() {
        let notice = Notice::damaged_state(&damaged_copy("expected value at line 1 column 1"));
        assert_eq!(notice.kind, NoticeKind::DamagedState);
        assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
        assert_eq!(
            notice.lines,
            [
                "Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at /s/oxherd/state.json.damaged-20261214T090807Z. Running agents with no record are listed under Unassigned; add your projects again with a.",
                "expected value at line 1 column 1",
            ]
        );
    }

    #[test]
    fn a_multi_line_error_keeps_each_line() {
        let notice = Notice::damaged_state(&damaged_copy("first\nsecond\n"));
        assert_eq!(&notice.lines[1..], ["first", "second"]);
    }

    #[test]
    fn messages_are_exact() {
        // Notices: one line each, the 003 notice rules (shown until the next non-quit key).
        for (notice, text) in [
            (
                Notice::prompt_sent("fix-login"),
                "Prompt sent to \"fix-login\".",
            ),
            (
                Notice::prompt_held("fix-login"),
                "Prompt held for \"fix-login\"; it will be sent when the agent is ready.",
            ),
            (
                Notice::held_prompt_sent("fix-login"),
                "Held prompt sent to \"fix-login\".",
            ),
            (
                Notice::held_prompt_failed(
                    "fix-login",
                    &send_failure("no server running on /tmp/x"),
                ),
                "Could not send the held prompt to \"fix-login\": no server running on /tmp/x. It stays held and will be retried; attach to check the agent.",
            ),
        ] {
            assert_eq!(notice.kind, NoticeKind::Session);
            assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(notice.lines, [text]);
        }

        // In-input and in-form lines.
        assert_eq!(
            prompt_already_held_line("fix-login"),
            "\"fix-login\" already has a held prompt; this one was not sent. Your text is still here; Esc discards it."
        );
        assert_eq!(
            prompt_exited_line("fix-login"),
            "\"fix-login\" has exited; nothing was sent. Your text is still here; Esc discards it."
        );
        assert_eq!(
            prompt_send_failed_line("fix-login", "can't find pane: oxherd-3"),
            "Could not send to \"fix-login\": can't find pane: oxherd-3. Nothing was sent; your text is still here. Try again, or Esc to discard it."
        );
        assert_eq!(
            prompt_selection_line("fix-login"),
            "\"fix-login\" is asking for a selection; typed text may not answer it. Esc, then Enter on the session to attach."
        );
        assert_eq!(
            prompt_limit_line(),
            "Text is limited to 50,000 characters; that addition was not inserted. Shorten the text or paste a smaller part."
        );

        // The being-stopped and exited texts are the 003 ones, in the notice and in the input.
        assert_eq!(
            session_stopping_line("fix-login"),
            "\"fix-login\" is being stopped; wait until it shows Exited."
        );
        assert_eq!(
            Notice::session_stopping("fix-login").lines,
            [session_stopping_line("fix-login")]
        );
        assert_eq!(
            Notice::session_exited("fix-login", &KeyBindings::default()).lines,
            ["\"fix-login\" has exited; press Enter to view its last output, or X to delete it."]
        );
    }

    #[test]
    fn no_message_contains_prompt_text() {
        use super::editor::PromptEditor;
        use crate::sessions::prompt::PromptText;

        // A message constructor takes a name and a host failure, never a `PromptText` or a
        // `PromptEditor` (data-model.md §11). The sentinel is the prompt; it is held where a
        // constructor could never reach it, and every message built around it stays clean.
        let sentinel = "SENTINEL-prompt-text-7f3a";
        let mut editor = PromptEditor::new();
        editor.insert_str(sentinel).unwrap();
        let held = PromptText::parse(sentinel).unwrap();
        let failure = send_failure("host says no");

        let mut messages = vec![
            prompt_already_held_line("s"),
            prompt_exited_line("s"),
            prompt_send_failed_line("s", &failure.detail),
            prompt_selection_line("s"),
            prompt_limit_line(),
            session_stopping_line("s"),
        ];
        for notice in [
            Notice::prompt_sent("s"),
            Notice::prompt_held("s"),
            Notice::held_prompt_sent("s"),
            Notice::held_prompt_failed("s", &failure),
        ] {
            messages.extend(notice.lines);
        }

        for message in &messages {
            assert!(!message.contains(sentinel), "{message}");
        }
        // Their own `Debug` output is clean too, so a stray `{:?}` leaks nothing.
        for debug in [format!("{editor:?}"), format!("{held:?}")] {
            assert!(!debug.contains(sentinel), "{debug}");
        }
    }

    fn damaged_notice() -> Notice {
        Notice::damaged_state(&damaged_copy("bad"))
    }

    #[test]
    fn an_ordinary_key_press_dismisses_the_damaged_notice_only() {
        let mut app = App::new(vec![damaged_notice(), missing_tools_notice()]);
        app.handle_event(
            &key(KeyCode::Char('x'), KeyModifiers::NONE),
            &mut services(),
        );
        assert_eq!(app.notices, [missing_tools_notice()]);
        assert!(!app.should_quit);
    }

    #[test]
    fn a_non_character_key_dismisses_too() {
        let mut app = App::new(vec![damaged_notice()]);
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut services());
        assert!(app.notices.is_empty());
    }

    #[test]
    fn release_repeat_resize_mouse_focus_and_paste_do_not_dismiss() {
        let mut app = App::new(vec![damaged_notice()]);
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            app.handle_event(
                &key_of_kind(KeyCode::Char('x'), KeyModifiers::NONE, kind),
                &mut services(),
            );
        }
        app.handle_event(&Event::Resize(50, 10), &mut services());
        app.handle_event(&Event::FocusGained, &mut services());
        app.handle_event(&Event::Paste("x".to_string()), &mut services());
        assert_eq!(app.notices, [damaged_notice()]);
    }

    #[test]
    fn quit_keys_exit_without_dismissing() {
        for event in [
            key(KeyCode::Char('q'), KeyModifiers::NONE),
            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let mut app = App::new(vec![damaged_notice()]);
            app.handle_event(&event, &mut services());
            assert!(app.should_quit);
            assert_eq!(app.notices, [damaged_notice()]);
        }
    }

    #[test]
    fn missing_tools_survives_every_key() {
        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(
            &key(KeyCode::Char('x'), KeyModifiers::NONE),
            &mut services(),
        );
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut services());
        assert_eq!(app.notices, [missing_tools_notice()]);
    }

    fn missing_tools_notice() -> Notice {
        Notice {
            kind: NoticeKind::MissingTools,
            lines: vec!["Antigravity (agy) not found".to_string()],
            dismiss: Dismiss::Never,
        }
    }

    /// Reads and handles events until Quit, as the run loop does, and returns the app.
    fn drain(mut app: App, events: &mut VecDeque<Event>) -> App {
        while !app.should_quit {
            let event = events.next(None).unwrap().unwrap();
            app.handle_event(&event, &mut services());
        }
        app
    }

    #[test]
    fn q_quits() {
        let mut app = App::default();
        app.handle_event(
            &key(KeyCode::Char('q'), KeyModifiers::NONE),
            &mut services(),
        );
        assert!(app.should_quit);
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = App::default();
        app.handle_event(
            &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &mut services(),
        );
        assert!(app.should_quit);
    }

    #[test]
    fn shift_q_does_not_quit() {
        let mut app = App::default();
        app.handle_event(
            &key(KeyCode::Char('Q'), KeyModifiers::SHIFT),
            &mut services(),
        );
        assert!(!app.should_quit);
    }

    #[test]
    fn other_keys_do_not_quit() {
        let mut app = App::default();
        app.handle_event(
            &key(KeyCode::Char('x'), KeyModifiers::NONE),
            &mut services(),
        );
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut services());
        assert!(!app.should_quit);
    }

    #[test]
    fn key_releases_and_repeats_do_not_quit() {
        let mut app = App::default();
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            app.handle_event(
                &key_of_kind(KeyCode::Char('q'), KeyModifiers::NONE, kind),
                &mut services(),
            );
            app.handle_event(
                &key_of_kind(KeyCode::Char('c'), KeyModifiers::CONTROL, kind),
                &mut services(),
            );
        }
        assert!(!app.should_quit);
    }

    #[test]
    fn resize_changes_nothing() {
        let mut app = App::new(vec![missing_tools_notice()]);
        let before = app.clone();
        app.handle_event(&Event::Resize(50, 10), &mut services());
        assert_eq!(app, before);
    }

    #[test]
    fn mouse_focus_and_paste_are_ignored() {
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
        let mut app = App::default();
        app.handle_event(&Event::FocusGained, &mut services());
        app.handle_event(&Event::FocusLost, &mut services());
        app.handle_event(&Event::Paste("q".to_string()), &mut services());
        app.handle_event(
            &Event::Mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            }),
            &mut services(),
        );
        assert!(!app.should_quit);
    }

    #[test]
    fn quit_works_while_a_notice_is_shown() {
        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(
            &key(KeyCode::Char('q'), KeyModifiers::NONE),
            &mut services(),
        );
        assert!(app.should_quit);

        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(
            &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &mut services(),
        );
        assert!(app.should_quit);
    }

    #[test]
    fn quit_after_exactly_one_event_reads_nothing_more() {
        let mut events = VecDeque::from([
            key(KeyCode::Char('q'), KeyModifiers::NONE),
            key(KeyCode::Char('x'), KeyModifiers::NONE),
        ]);
        let app = drain(App::default(), &mut events);
        assert!(app.should_quit);
        assert_eq!(events.len(), 1, "the second event must stay unread");
    }

    #[test]
    fn scripted_source_ends_with_an_error() {
        let mut events = VecDeque::new();
        let error = events.next(None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn run_redraws_after_a_resize() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events = VecDeque::from([
            Event::Resize(40, 7),
            key(KeyCode::Char('x'), KeyModifiers::NONE),
            key(KeyCode::Char('q'), KeyModifiers::NONE),
        ]);
        run(
            &mut App::default(),
            &mut services(),
            &mut events,
            &mut terminal,
        )
        .unwrap();
        // One draw before each of the three reads; none after Quit.
        assert_eq!(terminal.get_frame().count(), 3);
        assert!(events.is_empty());
    }

    #[test]
    fn run_ends_on_q_without_another_draw_or_read() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events = VecDeque::from([
            key(KeyCode::Char('q'), KeyModifiers::NONE),
            key(KeyCode::Char('x'), KeyModifiers::NONE),
        ]);
        let mut app = App::default();
        run(&mut app, &mut services(), &mut events, &mut terminal).unwrap();
        assert!(app.should_quit);
        assert_eq!(terminal.get_frame().count(), 1);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn run_leaves_the_screen_drawn_before_the_last_event() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events = VecDeque::from([key(KeyCode::Char('q'), KeyModifiers::NONE)]);
        run(
            &mut App::default(),
            &mut services(),
            &mut events,
            &mut terminal,
        )
        .unwrap();
        let buffer = terminal.backend().buffer();
        let symbols: Vec<String> = (0..7)
            .map(|y| (0..40).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        assert_eq!(
            symbols,
            [
                " ".repeat(40),
                " ".repeat(40),
                format!("{:<40}", "         Add a project to begin"),
                " ".repeat(40),
                " ".repeat(40),
                " ".repeat(40),
                format!("{:<40}", "? Help  a Add project  s Settings  q Qui"),
            ]
        );
        // Every style is a pair of the palette the screen is drawn with (P1).
        let pairs = Theme::Dark.palette().pairs();
        assert!(buffer.content().iter().all(|cell| {
            pairs
                .iter()
                .any(|pair| (cell.fg, cell.bg) == (pair.fg, pair.bg))
        }));
    }

    #[test]
    fn run_returns_an_event_source_error() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events: VecDeque<Event> = VecDeque::new();
        let error = run(
            &mut App::default(),
            &mut services(),
            &mut events,
            &mut terminal,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    // ---- the change protocol and its messages ----

    fn list_with_api() -> ProjectList {
        ProjectList::default()
            .with_added("/tmp/x/api", true)
            .unwrap()
    }

    #[test]
    fn a_failing_sink_leaves_the_list_as_it_was() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink.clone());
        let mut app = App::default();

        let outcome = app.commit(&mut services, list_with_api());

        let CommitOutcome::NotApplied(error) = outcome else {
            panic!("expected NotApplied, got {outcome:?}");
        };
        assert!(!error.committed);
        assert_eq!(app.projects, ProjectList::default());
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn a_committed_failure_applies_the_list_and_returns_the_unconfirmed_notice() {
        let sink = MemorySink::failing(true, "Input/output error (os error 5)");
        let mut services = services_with(sink.clone());
        let mut app = App::default();

        let outcome = app.commit(&mut services, list_with_api());

        let CommitOutcome::AppliedUnconfirmed(notice) = outcome else {
            panic!("expected AppliedUnconfirmed, got {outcome:?}");
        };
        assert_eq!(app.projects, list_with_api());
        assert_eq!(notice.kind, NoticeKind::StateWrite);
        assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
        assert_eq!(notice.lines.len(), 2);
        assert_eq!(sink.saved().len(), 1);
    }

    #[test]
    fn a_successful_save_applies_the_list_and_writes_the_whole_state() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = App::default();

        let outcome = app.commit(&mut services, list_with_api());

        assert!(matches!(outcome, CommitOutcome::Applied), "{outcome:?}");
        assert_eq!(app.projects, list_with_api());
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &list_with_api(),
                &SessionList::default(),
                &Settings::default()
            ))]
        );
    }

    #[test]
    fn the_save_failed_text_is_exact_with_a_two_line_os_error() {
        let source = io::Error::other("Disk full\nsecond line");
        let notice = Notice::save_failed(&location(), &source);
        assert_eq!(notice.kind, NoticeKind::StateWrite);
        assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
        assert_eq!(
            notice.lines,
            [
                "Could not save the project list to /s/oxherd/state.json. The project list was left unchanged. Free disk space or fix permissions on /s/oxherd, then try again.",
                "Disk full",
                "second line",
            ]
        );
        assert_eq!(save_failed_lines(&location(), &source), notice.lines);
    }

    #[test]
    fn the_save_unconfirmed_text_is_exact_with_a_two_line_os_error() {
        let source = io::Error::other("Disk full\nsecond line");
        let notice = Notice::save_unconfirmed(&location(), &source);
        assert_eq!(notice.kind, NoticeKind::StateWrite);
        assert_eq!(
            notice.lines,
            [
                "The project list was saved to /s/oxherd/state.json, but the save could not be confirmed on disk. The change is shown, but may be lost if the machine stops before the next save. Check free space and permissions on /s/oxherd.",
                "Disk full",
                "second line",
            ]
        );
    }

    #[test]
    fn the_recheck_save_text_is_exact_with_a_two_line_os_error() {
        let source = io::Error::other("Disk full\nsecond line");
        let notice = Notice::recheck_save_failed(&location(), &source);
        assert_eq!(notice.kind, NoticeKind::StateWrite);
        assert_eq!(
            notice.lines,
            [
                "Could not save updated repository flags to /s/oxherd/state.json. Saved state was left unchanged; the updated flags are used for this run only. Free disk space or fix permissions on /s/oxherd, then restart oxherd.",
                "Disk full",
                "second line",
            ]
        );
    }

    #[test]
    fn a_new_app_browses_with_no_selection_and_no_scroll() {
        let app = App::new(Vec::new());
        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.selected, None);
        assert_eq!(app.offset, 0);
        assert_eq!(app.projects, ProjectList::default());
    }

    #[test]
    fn state_write_and_project_notices_go_on_the_next_key_and_tools_stay() {
        let mut app = App::new(vec![
            Notice::save_failed(&location(), &io::Error::other("x")),
            Notice {
                kind: NoticeKind::Project,
                lines: vec!["dup".to_string()],
                dismiss: Dismiss::OnNextNonQuitKey,
            },
            missing_tools_notice(),
        ]);
        app.handle_event(
            &key(KeyCode::Char('x'), KeyModifiers::NONE),
            &mut services(),
        );
        assert_eq!(app.notices, [missing_tools_notice()]);
    }

    // ---- the add flow ----

    use super::testing::services_over;
    use crate::projects::probe::fake::{Fault, ScriptedProbe};
    use crate::projects::{Project, ProjectId};

    fn char_key(c: char) -> Event {
        key(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn type_chars(app: &mut App, services: &mut Services, text: &str) {
        for c in text.chars() {
            app.handle_event(&char_key(c), services);
        }
    }

    fn enter(app: &mut App, services: &mut Services) {
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), services);
    }

    fn open_prompt(app: &App) -> &Prompt {
        match &app.mode {
            Mode::Input(prompt) => prompt,
            other => panic!("expected an open input, found {other:?}"),
        }
    }

    /// Services whose probe canonicalizes every path to `canonical`.
    fn services_for(sink: &MemorySink, canonical: &str) -> Services {
        services_over(sink.clone(), ScriptedProbe::ok(canonical))
    }

    /// An app in Browse over projects at `paths`, the first selected.
    fn app_over(paths: &[&str]) -> App {
        let list = paths.iter().fold(ProjectList::default(), |list, path| {
            list.with_added(path, true).unwrap()
        });
        App::with_projects(Vec::new(), list)
    }

    /// Opens the add input and types `text` into it.
    fn with_typed(app: &mut App, services: &mut Services, text: &str) {
        app.handle_event(&char_key('a'), services);
        type_chars(app, services, text);
    }

    #[test]
    fn a_opens_an_empty_add_input_with_or_without_projects() {
        for mut app in [App::default(), app_over(&["/a/one"])] {
            app.handle_event(&char_key('a'), &mut services());
            assert_eq!(app.mode, Mode::Input(Prompt::add_path()));
        }
    }

    #[test]
    fn printable_characters_including_q_and_shifted_ones_are_inserted() {
        let mut app = App::default();
        let mut services = services();
        app.handle_event(&char_key('a'), &mut services);

        type_chars(&mut app, &mut services, "q~/é");
        app.handle_event(&key(KeyCode::Char('A'), KeyModifiers::SHIFT), &mut services);

        assert_eq!(open_prompt(&app).input.text, "q~/éA");
        assert!(!app.should_quit);
    }

    #[test]
    fn control_and_alt_chords_insert_nothing() {
        let mut app = App::default();
        let mut services = services();
        app.handle_event(&char_key('a'), &mut services);

        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            app.handle_event(&key(KeyCode::Char('x'), modifiers), &mut services);
        }

        assert_eq!(app.mode, Mode::Input(Prompt::add_path()));
    }

    #[test]
    fn paste_inserts_at_the_cursor_control_characters_included() {
        let mut app = App::default();
        let mut services = services();
        with_typed(&mut app, &mut services, "ad");
        app.handle_event(&key(KeyCode::Left, KeyModifiers::NONE), &mut services);

        app.handle_event(&Event::Paste("b\nc".to_string()), &mut services);

        assert_eq!(open_prompt(&app).input.text, "ab\ncd");
        assert_eq!(open_prompt(&app).input.cursor, 4);
    }

    #[test]
    fn paste_outside_an_input_is_ignored_and_dismisses_nothing() {
        let mut app = App::new(vec![damaged_notice()]);
        app.handle_event(&Event::Paste("~/x".to_string()), &mut services());
        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.notices, [damaged_notice()]);
    }

    #[test]
    fn backspace_and_arrows_edit_the_input() {
        let mut app = App::default();
        let mut services = services();
        with_typed(&mut app, &mut services, "abc");

        app.handle_event(&key(KeyCode::Left, KeyModifiers::NONE), &mut services);
        app.handle_event(&key(KeyCode::Backspace, KeyModifiers::NONE), &mut services);
        assert_eq!(open_prompt(&app).input.text, "ac");
        app.handle_event(&key(KeyCode::Right, KeyModifiers::NONE), &mut services);
        app.handle_event(&key(KeyCode::Right, KeyModifiers::NONE), &mut services);
        assert_eq!(open_prompt(&app).input.cursor, 2);
    }

    #[test]
    fn keys_that_do_nothing_in_the_input_leave_it_as_it_was() {
        let mut app = App::default();
        let mut services = services();
        with_typed(&mut app, &mut services, "abc");
        let before = app.clone();

        for code in [
            KeyCode::Tab,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Delete,
            KeyCode::F(1),
        ] {
            app.handle_event(&key(code, KeyModifiers::NONE), &mut services);
        }

        assert_eq!(app, before);
    }

    #[test]
    fn escape_closes_the_input_and_writes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = app_over(&["/a/one"]);
        let before = app.projects.clone();
        with_typed(&mut app, &mut services, "~/code/api");

        app.handle_event(&key(KeyCode::Esc, KeyModifiers::NONE), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects, before);
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn ctrl_c_quits_from_the_input_writing_nothing() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = App::new(vec![damaged_notice()]);
        with_typed(&mut app, &mut services, "~/code/api");
        // Typing dismissed the notice; raise one again to see that Ctrl+C leaves it.
        app.notices.push(damaged_notice());

        app.handle_event(
            &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &mut services,
        );

        assert!(app.should_quit);
        assert!(app.projects.projects.is_empty());
        assert!(sink.saved().is_empty());
        assert_eq!(app.notices, [damaged_notice()]);
    }

    #[test]
    fn enter_on_a_path_error_keeps_the_input_and_shows_the_inline_lines() {
        let sink = MemorySink::default();
        let mut probe = ScriptedProbe::ok("/canonical/api");
        probe.canonicalize = Err(Fault::new(
            io::ErrorKind::NotFound,
            "No such file or directory (os error 2)",
        ));
        let mut services = services_over(sink.clone(), probe);
        let mut app = App::default();
        with_typed(&mut app, &mut services, "~/code/nope");

        enter(&mut app, &mut services);

        let prompt = open_prompt(&app);
        assert_eq!(prompt.input.text, "~/code/nope");
        assert_eq!(
            prompt.errors,
            [
                "Cannot open /home/dev/code/nope. No project was added. Check the path and press Enter, or press Esc to cancel.",
                "No such file or directory (os error 2)",
            ]
        );
        assert!(app.projects.projects.is_empty());
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn enter_on_empty_text_is_the_empty_error() {
        let mut app = App::default();
        let mut services = services();
        app.handle_event(&char_key('a'), &mut services);

        enter(&mut app, &mut services);

        assert_eq!(open_prompt(&app).errors.len(), 1);
        assert!(open_prompt(&app).errors[0].starts_with("No path entered."));
    }

    #[test]
    fn a_later_confirm_replaces_the_inline_error() {
        let mut app = App::default();
        let mut services = services();
        app.handle_event(&char_key('a'), &mut services);
        enter(&mut app, &mut services);
        assert!(open_prompt(&app).errors[0].starts_with("No path entered."));

        type_chars(&mut app, &mut services, "/x");
        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects.len(), 1);
    }

    #[test]
    fn a_valid_path_is_saved_then_shown_unfolded_at_the_bottom_and_selected() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = app_over(&["/a/one", "/a/two"]);
        select_index(&mut app, 0);
        with_typed(&mut app, &mut services, "~/code/api");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects.len(), 3);
        let added = &app.projects.projects[2];
        assert_eq!(
            *added,
            Project {
                id: ProjectId(3),
                name: "api".to_string(),
                path: "/canonical/api".to_string(),
                repository: true,
                folded: false,
            }
        );
        assert_eq!(selected_index(&app), Some(2));
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );
    }

    #[test]
    fn the_first_project_of_an_empty_list_is_selected() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = App::default();
        with_typed(&mut app, &mut services, "/canonical/api");

        enter(&mut app, &mut services);

        assert_eq!(selected_index(&app), Some(0));
    }

    #[test]
    fn a_duplicate_selects_the_existing_project_keeps_its_fold_and_writes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/Canonical/API");
        let mut app = app_over(&["/canonical/api", "/a/two"]);
        let folded = app.projects.with_toggled_fold(ProjectId(1));
        app.projects = folded;
        select_index(&mut app, 1);
        let before = app.projects.clone();
        with_typed(&mut app, &mut services, "~/code/api");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(selected_index(&app), Some(0));
        assert_eq!(app.projects, before);
        assert!(app.projects.projects[0].folded);
        assert!(sink.saved().is_empty());
        assert_eq!(
            app.notices,
            [Notice {
                kind: NoticeKind::Project,
                lines: vec![
                    "/canonical/api is already registered as \"api\"; selected it".to_string()
                ],
                dismiss: Dismiss::OnNextNonQuitKey,
            }]
        );
    }

    #[test]
    fn a_failing_sink_keeps_the_input_and_its_text_and_shows_the_save_error() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = App::default();
        with_typed(&mut app, &mut services, "~/code/api");

        enter(&mut app, &mut services);

        let prompt = open_prompt(&app);
        assert_eq!(prompt.input.text, "~/code/api");
        assert_eq!(
            prompt.errors,
            save_failed_lines(
                &location(),
                &io::Error::other("No space left on device (os error 28)")
            )
        );
        assert_eq!(app.projects, ProjectList::default());
        assert_eq!(app.selected, None);
        assert!(app.notices.is_empty());
    }

    #[test]
    fn an_unconfirmed_save_adds_the_project_and_raises_the_notice() {
        let sink = MemorySink::failing(true, "Input/output error (os error 5)");
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = App::default();
        with_typed(&mut app, &mut services, "~/code/api");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects.len(), 1);
        assert_eq!(selected_index(&app), Some(0));
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].kind, NoticeKind::StateWrite);
    }

    #[test]
    fn a_key_press_dismisses_dismissible_notices_before_acting_and_a_new_one_survives() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = app_over(&["/canonical/api"]);
        app.notices = vec![
            damaged_notice(),
            Notice::save_failed(&location(), &io::Error::other("x")),
            missing_tools_notice(),
        ];

        // `a` dismisses the two dismissible notices and opens the input.
        app.handle_event(&char_key('a'), &mut services);
        assert_eq!(app.notices, [missing_tools_notice()]);
        assert!(matches!(app.mode, Mode::Input(_)));

        // Confirming a duplicate dismisses (nothing left) and then raises M-DUP.
        type_chars(&mut app, &mut services, "/canonical/api");
        enter(&mut app, &mut services);
        let kinds: Vec<_> = app.notices.iter().map(|notice| notice.kind).collect();
        assert_eq!(kinds, [NoticeKind::MissingTools, NoticeKind::Project]);

        // The next key press removes it.
        app.handle_event(&char_key('x'), &mut services);
        assert_eq!(app.notices, [missing_tools_notice()]);
    }

    #[test]
    fn typing_in_the_input_dismisses_notices_too() {
        let mut app = App::new(vec![damaged_notice()]);
        let mut services = services();
        app.handle_event(&char_key('a'), &mut services);
        app.notices.push(damaged_notice());

        app.handle_event(&char_key('q'), &mut services);

        assert!(app.notices.is_empty());
        assert!(!app.should_quit);
    }

    // ---- navigation and fold ----

    fn selected_after(app: &mut App, services: &mut Services, keys: &[char]) -> Option<usize> {
        for &c in keys {
            app.handle_event(&char_key(c), services);
        }
        selected_index(app)
    }

    #[test]
    fn down_and_up_move_the_selection_and_stop_at_both_ends() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two", "/a/three"]);
        let down = key(KeyCode::Down, KeyModifiers::NONE);
        let up = key(KeyCode::Up, KeyModifiers::NONE);

        for expected in [1, 2, 2, 2] {
            app.handle_event(&down, &mut services);
            assert_eq!(selected_index(&app), Some(expected));
        }
        for expected in [1, 0, 0, 0] {
            app.handle_event(&up, &mut services);
            assert_eq!(selected_index(&app), Some(expected));
        }
    }

    #[test]
    fn j_and_k_are_down_and_up() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two"]);

        assert_eq!(
            selected_after(&mut app, &mut services, &['j', 'j']),
            Some(1)
        );
        assert_eq!(
            selected_after(&mut app, &mut services, &['k', 'k']),
            Some(0)
        );
    }

    #[test]
    fn navigation_with_no_projects_does_nothing() {
        let mut services = services();
        let mut app = App::default();
        let before = app.clone();

        selected_after(&mut app, &mut services, &['j', 'k', 'f']);
        app.handle_event(&key(KeyCode::Down, KeyModifiers::NONE), &mut services);
        app.handle_event(&key(KeyCode::Up, KeyModifiers::NONE), &mut services);

        assert_eq!(app, before);
    }

    #[test]
    fn navigation_writes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one", "/a/two"]);

        selected_after(&mut app, &mut services, &['j', 'k', 'j']);

        assert!(sink.saved().is_empty());
    }

    #[test]
    fn fold_toggles_the_selected_project_with_one_write_per_toggle() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one", "/a/two"]);
        select_index(&mut app, 1);

        app.handle_event(&char_key('f'), &mut services);

        let folded: Vec<bool> = app.projects.projects.iter().map(|p| p.folded).collect();
        assert_eq!(folded, [false, true]);
        assert_eq!(selected_index(&app), Some(1));
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );

        app.handle_event(&char_key('f'), &mut services);

        let folded: Vec<bool> = app.projects.projects.iter().map(|p| p.folded).collect();
        assert_eq!(folded, [false, false]);
        assert_eq!(sink.saved().len(), 2);
    }

    #[test]
    fn a_failing_sink_leaves_the_fold_and_raises_the_save_notice() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        let before = app.projects.clone();

        app.handle_event(&char_key('f'), &mut services);

        assert_eq!(app.projects, before);
        assert_eq!(
            app.notices,
            [Notice::save_failed(
                &location(),
                &io::Error::other("No space left on device (os error 28)")
            )]
        );
    }

    #[test]
    fn an_unconfirmed_fold_save_applies_the_fold_and_raises_the_notice() {
        let sink = MemorySink::failing(true, "sync failed");
        let mut services = services_with(sink);
        let mut app = app_over(&["/a/one"]);

        app.handle_event(&char_key('f'), &mut services);

        assert!(app.projects.projects[0].folded);
        assert_eq!(
            app.notices,
            [Notice::save_unconfirmed(
                &location(),
                &io::Error::other("sync failed")
            )]
        );
    }

    // ---- rename ----

    fn rename_prompt(app: &App) -> &Prompt {
        let prompt = open_prompt(app);
        assert!(matches!(prompt.kind, PromptKind::Rename(_)), "{prompt:?}");
        prompt
    }

    /// Opens the rename input of the selected project and replaces its text with `text`.
    fn rename_with(app: &mut App, services: &mut Services, text: &str) {
        app.handle_event(&char_key('r'), services);
        for _ in 0..open_prompt(app).input.text.chars().count() {
            app.handle_event(&key(KeyCode::Backspace, KeyModifiers::NONE), services);
        }
        app.handle_event(&Event::Paste(text.to_string()), services);
    }

    #[test]
    fn r_opens_the_rename_input_holding_the_current_name() {
        let mut app = app_over(&["/a/one", "/a/two"]);
        select_index(&mut app, 1);

        app.handle_event(&char_key('r'), &mut services());

        let prompt = rename_prompt(&app);
        assert_eq!(prompt.kind, PromptKind::Rename(ProjectId(2)));
        assert_eq!(prompt.input.text, "two");
        assert_eq!(prompt.input.cursor, 3);
        assert!(prompt.errors.is_empty());
        assert_eq!(selected_index(&app), Some(1));
    }

    #[test]
    fn r_with_no_projects_does_nothing() {
        let mut app = App::default();
        app.handle_event(&char_key('r'), &mut services());
        assert_eq!(app, App::default());
    }

    #[test]
    fn the_name_error_texts_are_exact() {
        assert_eq!(
            name_error_lines(NameError::Empty, "api"),
            [
                "The name is empty. The name \"api\" was kept. Type a name and press Enter, or press Esc to cancel."
            ]
        );
        assert_eq!(
            name_error_lines(NameError::ControlCharacters, "api"),
            [
                "The name contains control characters. The name \"api\" was kept. Remove them and press Enter, or press Esc to cancel."
            ]
        );
        assert_eq!(
            name_error_lines(NameError::TooLong { length: 256 }, "api"),
            [
                "The name is longer than 255 characters (256). The name \"api\" was kept. Shorten it and press Enter, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn a_refused_name_shows_the_inline_text_and_keeps_the_input_the_name_and_the_file() {
        let cases = [
            ("", NameError::Empty),
            ("  ", NameError::Empty),
            ("a\nb", NameError::ControlCharacters),
            (&"x".repeat(256), NameError::TooLong { length: 256 }),
        ];
        for (text, error) in cases {
            let sink = MemorySink::default();
            let mut services = services_with(sink.clone());
            let mut app = app_over(&["/a/one"]);
            rename_with(&mut app, &mut services, text);

            enter(&mut app, &mut services);

            let prompt = rename_prompt(&app);
            assert_eq!(
                prompt.errors,
                name_error_lines(error, "one"),
                "for {text:?}"
            );
            assert_eq!(prompt.input.text, text);
            assert_eq!(app.projects.projects[0].name, "one");
            assert!(sink.saved().is_empty());
        }
    }

    #[test]
    fn the_longest_name_is_accepted() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        let name = "é".repeat(255);
        rename_with(&mut app, &mut services, &name);

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects[0].name, name);
        assert_eq!(sink.saved().len(), 1);
    }

    #[test]
    fn a_new_name_is_trimmed_saved_once_and_leaves_the_selection_alone() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one", "/a/two"]);
        select_index(&mut app, 1);
        rename_with(&mut app, &mut services, "  second  ");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects[1].name, "second");
        assert_eq!(app.projects.projects[0].name, "one");
        assert_eq!(selected_index(&app), Some(1));
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );
    }

    #[test]
    fn an_unchanged_name_closes_the_input_without_a_write() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        let before = app.projects.clone();
        rename_with(&mut app, &mut services, " one ");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects, before);
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn a_failing_sink_keeps_the_rename_input_with_the_save_error_and_the_old_name() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        rename_with(&mut app, &mut services, "uno");

        enter(&mut app, &mut services);

        let prompt = rename_prompt(&app);
        assert_eq!(prompt.input.text, "uno");
        assert_eq!(
            prompt.errors,
            save_failed_lines(
                &location(),
                &io::Error::other("No space left on device (os error 28)")
            )
        );
        assert_eq!(app.projects.projects[0].name, "one");
        assert!(app.notices.is_empty());
    }

    #[test]
    fn an_unconfirmed_rename_save_applies_the_name_and_raises_the_notice() {
        let sink = MemorySink::failing(true, "sync failed");
        let mut services = services_with(sink);
        let mut app = app_over(&["/a/one"]);
        rename_with(&mut app, &mut services, "uno");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects[0].name, "uno");
        assert_eq!(
            app.notices,
            [Notice::save_unconfirmed(
                &location(),
                &io::Error::other("sync failed")
            )]
        );
    }

    #[test]
    fn escape_closes_the_rename_input_and_writes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        rename_with(&mut app, &mut services, "uno");

        app.handle_event(&key(KeyCode::Esc, KeyModifiers::NONE), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects[0].name, "one");
        assert!(sink.saved().is_empty());
    }

    // ---- session rows: selection, fold, rename ----

    use super::testing::sessions as seeded;
    use crate::sessions::SessionStatus as Status;

    fn sess(id: u64) -> Option<Selected> {
        Some(Selected::Session(SessionId(id)))
    }

    fn proj(id: u64) -> Option<Selected> {
        Some(Selected::Project(ProjectId(id)))
    }

    /// Projects `one` (1) and `two` (2); `one` holds sessions 1 (Working) and 2 (Exited), `two`
    /// holds session 3 (Working). The first project is selected.
    fn app_with_sessions() -> App {
        let mut app = app_over(&["/a/one", "/a/two"]);
        app.sessions = seeded(&[
            (1, 1, "alpha", Status::Working),
            (2, 1, "beta", Status::Exited),
            (3, 2, "gamma", Status::Working),
        ]);
        app
    }

    fn press_keys(app: &mut App, services: &mut Services, keys: &str) {
        for c in keys.chars() {
            app.handle_event(&char_key(c), services);
        }
    }

    /// Projects `one` (1), `two` (2), and `three` (3) with Waiting sessions at the given `ids`:
    /// sessions 1 and 2 in `one`, 3 and 4 in `two`, 5 in `three`, all Working otherwise.
    fn app_waiting(waiting: &[u64]) -> App {
        let mut app = app_over(&["/a/one", "/a/two", "/a/three"]);
        let rows: Vec<_> = [(1, 1), (2, 1), (3, 2), (4, 2), (5, 3)]
            .into_iter()
            .map(|(id, project)| {
                let status = if waiting.contains(&id) {
                    Status::Waiting
                } else {
                    Status::Working
                };
                (id, project, "s", status)
            })
            .collect();
        app.sessions = seeded(&rows);
        app
    }

    #[test]
    fn list_order_ignores_folding() {
        let mut app = app_waiting(&[]);
        app.projects = app.projects.with_toggled_fold(ProjectId(2));
        let order: Vec<_> = app.list_order().iter().map(|id| id.0).collect();
        assert_eq!(order, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn next_waiting_selects_the_following_waiting_session_and_wraps() {
        let mut services = services();
        let mut app = app_waiting(&[2, 5]);
        app.selected = sess(1);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(2));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(5));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(2));
        assert!(app.notices.is_empty());
    }

    #[test]
    fn next_waiting_from_a_header_starts_before_its_first_session() {
        let mut services = services();
        let mut app = app_waiting(&[3, 5]);
        app.selected = Some(Selected::Project(ProjectId(2)));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(3));
        app.selected = Some(Selected::Project(ProjectId(3)));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(5));
        app.selected = Some(Selected::Project(ProjectId(1)));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(3));
    }

    #[test]
    fn next_waiting_from_a_header_of_a_project_without_sessions_starts_after_the_earlier_ones() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two", "/a/three"]);
        app.sessions = seeded(&[(1, 1, "a", Status::Waiting), (2, 3, "b", Status::Waiting)]);
        app.selected = Some(Selected::Project(ProjectId(2)));
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(2));
    }

    #[test]
    fn next_waiting_with_nothing_selected_starts_at_the_top() {
        let mut services = services();
        let mut app = app_waiting(&[1, 5]);
        app.selected = None;
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(1));
    }

    #[test]
    fn next_waiting_unfolds_and_saves_the_project_it_selects() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_waiting(&[4]);
        app.projects = app.projects.with_toggled_fold(ProjectId(2));
        app.selected = sess(1);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(4));
        assert!(!app.projects.projects[1].folded);
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );
        // A project that is already unfolded is not saved again.
        app.selected = sess(1);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(sink.saved().len(), 1);
    }

    #[test]
    fn next_waiting_with_a_failing_save_stays_put_and_says_so() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink);
        let mut app = app_waiting(&[4]);
        app.projects = app.projects.with_toggled_fold(ProjectId(2));
        app.selected = sess(1);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(1));
        assert!(app.projects.projects[1].folded);
        assert_eq!(app.notices.len(), 1);
    }

    #[test]
    fn next_waiting_none_raises_the_notice_until_the_next_non_quit_key() {
        let mut services = services();
        let mut app = app_waiting(&[]);
        app.selected = sess(2);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(2));
        assert_eq!(app.notices, [Notice::none_waiting()]);
        assert_eq!(app.notices[0].kind, NoticeKind::Session);
        assert_eq!(app.notices[0].lines, ["No session is waiting."]);
        assert_eq!(app.notices[0].dismiss, Dismiss::OnNextNonQuitKey);
        press_keys(&mut app, &mut services, "j");
        assert!(app.notices.is_empty());
    }

    #[test]
    fn next_waiting_only_selected_is_silent() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_waiting(&[3]);
        app.projects = app.projects.with_toggled_fold(ProjectId(2));
        app.selected = sess(3);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.selected, sess(3));
        assert!(app.notices.is_empty());
        assert!(sink.saved().is_empty());
        assert!(app.projects.projects[1].folded);
    }

    #[test]
    fn next_waiting_without_sessions_raises_the_notice() {
        let mut services = services();
        let mut app = app_over(&["/a/one"]);
        press_keys(&mut app, &mut services, "w");
        assert_eq!(app.notices, [Notice::none_waiting()]);
    }

    #[test]
    fn visible_rows_are_each_header_then_its_sessions_when_unfolded() {
        let mut app = app_with_sessions();
        let rows = [
            Selected::Project(ProjectId(1)),
            Selected::Session(SessionId(1)),
            Selected::Session(SessionId(2)),
            Selected::Project(ProjectId(2)),
            Selected::Session(SessionId(3)),
        ];
        assert_eq!(app.visible_rows(), rows);

        app.projects = app.projects.with_toggled_fold(ProjectId(1));
        assert_eq!(
            app.visible_rows(),
            [rows[0].clone(), rows[3].clone(), rows[4].clone()]
        );
    }

    #[test]
    fn down_walks_headers_and_sessions_in_order_and_stops_at_the_last_row() {
        let mut services = services();
        let mut app = app_with_sessions();
        let mut seen = vec![app.selected.clone()];
        for _ in 0..6 {
            press_keys(&mut app, &mut services, "j");
            seen.push(app.selected.clone());
        }
        assert_eq!(
            seen,
            [
                proj(1),
                sess(1),
                sess(2),
                proj(2),
                sess(3),
                sess(3),
                sess(3)
            ]
        );
    }

    fn unassigned(name: &str) -> Option<Selected> {
        Some(Selected::Unassigned(Handle::listed(name)))
    }

    #[test]
    fn selection_moves_from_last_project_row_to_first_unassigned_row() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.unassigned =
            super::testing::unassigned_rows(&[("oxherd-10", 4, true), ("oxherd-2", 3, false)]);
        app.selected = sess(3);

        // The header is drawn between the last session and the first row, but never selected.
        assert_eq!(
            app.display_rows()[4..],
            [
                ListRow::Session(SessionId(3)),
                ListRow::UnassignedHeader,
                ListRow::Unassigned(Handle::listed("oxherd-2")),
                ListRow::Unassigned(Handle::listed("oxherd-10")),
            ]
        );
        assert_eq!(app.visible_rows().len(), 7);

        let mut seen = Vec::new();
        for _ in 0..3 {
            press_keys(&mut app, &mut services, "j");
            seen.push(app.selected.clone());
        }
        assert_eq!(
            seen,
            [
                unassigned("oxherd-2"),
                unassigned("oxherd-10"),
                unassigned("oxherd-10")
            ]
        );
        for expected in [unassigned("oxherd-2"), sess(3)] {
            app.handle_event(&key(KeyCode::Up, KeyModifiers::NONE), &mut services);
            assert_eq!(app.selected, expected);
        }
    }

    #[test]
    fn up_walks_back_and_stops_at_the_first_row() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.selected = sess(3);
        let mut seen = vec![app.selected.clone()];
        for _ in 0..6 {
            app.handle_event(&key(KeyCode::Up, KeyModifiers::NONE), &mut services);
            seen.push(app.selected.clone());
        }
        assert_eq!(
            seen,
            [
                sess(3),
                proj(2),
                sess(2),
                sess(1),
                proj(1),
                proj(1),
                proj(1)
            ]
        );
    }

    #[test]
    fn the_sessions_of_a_folded_project_are_skipped() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.projects = app.projects.with_toggled_fold(ProjectId(1));

        assert_eq!(app.selected, proj(1));
        press_keys(&mut app, &mut services, "j");
        assert_eq!(app.selected, proj(2));
        press_keys(&mut app, &mut services, "k");
        assert_eq!(app.selected, proj(1));
    }

    #[test]
    fn nothing_selected_goes_to_the_first_row_on_the_first_move() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.selected = None;
        press_keys(&mut app, &mut services, "j");
        assert_eq!(app.selected, proj(1));
        // A selection that is no row any more behaves the same.
        app.selected = sess(99);
        press_keys(&mut app, &mut services, "k");
        assert_eq!(app.selected, proj(1));
    }

    #[test]
    fn f_on_a_session_row_folds_its_project_selects_the_header_and_writes_once() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_with_sessions();
        app.selected = sess(2);

        press_keys(&mut app, &mut services, "f");

        assert_eq!(app.selected, proj(1));
        assert!(app.projects.projects[0].folded);
        assert!(!app.projects.projects[1].folded);
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );
        assert_eq!(
            sink.saved()[0].sessions.len(),
            3,
            "the sessions are carried"
        );
        assert!(app.notices.is_empty());
    }

    #[test]
    fn a_failed_save_on_f_from_a_session_row_keeps_the_row_selected() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink);
        let mut app = app_with_sessions();
        app.selected = sess(3);
        let before = app.projects.clone();

        press_keys(&mut app, &mut services, "f");

        assert_eq!(app.selected, sess(3));
        assert_eq!(app.projects, before);
        assert_eq!(
            app.notices,
            [Notice::save_failed(
                &location(),
                &io::Error::other("No space left on device (os error 28)")
            )]
        );
    }

    #[test]
    fn f_on_a_header_keeps_the_header_selected() {
        let mut services = services();
        let mut app = app_with_sessions();
        press_keys(&mut app, &mut services, "jjjf");
        assert_eq!(app.selected, proj(2));
        assert!(app.projects.projects[1].folded);
        press_keys(&mut app, &mut services, "f");
        assert_eq!(app.selected, proj(2));
        assert!(!app.projects.projects[1].folded);
    }

    #[test]
    fn r_on_a_session_row_does_nothing() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_with_sessions();
        app.selected = sess(1);
        let before = app.clone();

        press_keys(&mut app, &mut services, "r");

        assert_eq!(app, before);
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn x_on_a_session_row_does_not_start_a_project_removal() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.selected = sess(1);
        press_keys(&mut app, &mut services, "X");
        assert!(!matches!(app.mode, Mode::ConfirmRemove(_)));
        assert_eq!(
            app.mode,
            Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
        );
    }

    #[test]
    fn the_selection_survives_a_session_inserted_above_it() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.selected = sess(3);

        // A session of the first project appears: every row below it moves down.
        app.sessions =
            app.sessions
                .with_added(crate::ui::testing::session(4, 1, "delta", Status::Working));

        assert_eq!(app.selected, sess(3));
        assert_eq!(app.visible_rows().len(), 6);
        press_keys(&mut app, &mut services, "k");
        assert_eq!(app.selected, proj(2));
    }

    #[test]
    fn the_selection_survives_the_removal_of_another_row() {
        let mut services = services();
        let mut app = app_with_sessions();
        app.selected = sess(3);

        app.sessions = app.sessions.without(SessionId(1));

        assert_eq!(app.selected, sess(3));
        press_keys(&mut app, &mut services, "k");
        press_keys(&mut app, &mut services, "k");
        assert_eq!(app.selected, sess(2));
    }

    #[test]
    fn a_status_change_does_not_move_the_selection() {
        let mut app = app_with_sessions();
        app.selected = sess(1);
        let before = app.visible_rows();
        app.sessions = app
            .sessions
            .with_displayed(&[(SessionId(1), Status::Exited, 0)]);
        assert_eq!(app.visible_rows(), before);
        assert_eq!(app.selected, sess(1));
    }

    #[test]
    fn the_selected_project_is_the_header_or_the_owner_of_the_session() {
        let mut app = app_with_sessions();
        for (selected, expected) in [
            (proj(2), Some("two")),
            (sess(1), Some("one")),
            (sess(3), Some("two")),
            (sess(99), None),
            (None, None),
        ] {
            app.selected = selected.clone();
            assert_eq!(
                app.selected_project().map(|project| project.name.as_str()),
                expected,
                "{selected:?}"
            );
        }
    }

    // ---- timer-driven loop ----

    use super::testing::{FakeTimer, ScriptedEvents, Step, services_full};
    use crate::process::RecordingSignals;
    use crate::session_host::fake::ScriptedHost;
    use crate::sessions::stop::{StopThen, Stopping};

    const SECOND: Duration = Duration::from_secs(1);
    /// The default observation interval (research L-02).
    const POLL: Duration = Duration::from_millis(500);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// An app with one project and one session per status in `statuses`.
    fn app_with_statuses(statuses: &[Status]) -> App {
        let mut app = app_over(&["/a/one"]);
        let rows: Vec<(u64, u64, String, Status)> = statuses
            .iter()
            .enumerate()
            .map(|(n, status)| (n as u64 + 1, 1, format!("s{}", n + 1), *status))
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(id, project, name, status)| (*id, *project, name.as_str(), *status))
            .collect();
        app.sessions = seeded(&rows);
        app
    }

    fn stopping(id: u64, deadline: Duration) -> Stopping {
        let mut stopping = Stopping::requested(
            SessionId(id),
            4242,
            Duration::ZERO,
            &SessionTiming::default(),
            StopThen::MarkExited,
        );
        stopping.deadline = deadline;
        stopping
    }

    #[test]
    fn next_wake_is_none_with_no_sessions() {
        assert_eq!(App::default().next_wake(Duration::ZERO), None);
        // With a project, the availability pass is the only thing due: at once while unscheduled.
        let mut app = app_over(&["/a/one"]);
        assert_eq!(app.next_poll_wake(ms(500)), None);
        assert_eq!(app.next_wake(ms(500)), Some(Duration::ZERO));
        app.next_check = Some(SECOND * 2);
        assert_eq!(app.next_wake(ms(500)), Some(ms(1500)));
    }

    #[test]
    fn next_wake_is_none_when_every_session_has_exited_and_nothing_is_stopping() {
        let app = app_with_statuses(&[Status::Exited, Status::Exited]);
        assert_eq!(app.next_poll_wake(Duration::ZERO), None);
    }

    #[test]
    fn next_wake_is_at_once_for_a_working_session_with_nothing_scheduled() {
        let app = app_with_statuses(&[Status::Working]);
        assert_eq!(app.next_wake(ms(300)), Some(Duration::ZERO));
    }

    #[test]
    fn next_wake_is_the_time_left_until_the_next_poll() {
        let mut app = app_with_statuses(&[Status::Exited, Status::Working]);
        app.next_poll = Some(SECOND);
        assert_eq!(app.next_poll_wake(Duration::ZERO), Some(SECOND));
        assert_eq!(app.next_poll_wake(ms(400)), Some(ms(600)));
        // Overdue: no wait at all.
        assert_eq!(
            app.next_poll_wake(Duration::from_secs(3)),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn a_stop_in_progress_keeps_the_loop_awake_even_when_every_session_has_exited() {
        let mut app = app_with_statuses(&[Status::Exited]);
        app.stopping
            .insert(SessionId(1), stopping(1, Duration::from_secs(5)));
        app.next_poll = Some(SECOND);
        assert_eq!(app.next_poll_wake(Duration::ZERO), Some(SECOND));
    }

    #[test]
    fn the_wake_is_the_earliest_of_the_poll_and_the_stop_deadlines() {
        let mut app = app_with_statuses(&[Status::Working, Status::Working]);
        app.next_poll = Some(SECOND);
        app.stopping
            .insert(SessionId(1), stopping(1, Duration::from_secs(5)));
        app.stopping.insert(SessionId(2), stopping(2, ms(1200)));
        assert_eq!(app.next_poll_wake(ms(1100)), Some(Duration::ZERO));

        // A deadline before the next poll wakes the loop for the deadline.
        app.next_poll = Some(Duration::from_secs(4));
        assert_eq!(app.next_poll_wake(ms(1000)), Some(ms(200)));
    }

    #[test]
    fn tick_schedules_the_first_poll_one_interval_ahead() {
        let mut services = services();
        let mut app = app_with_statuses(&[Status::Working]);
        assert_eq!(app.next_poll, None);

        app.tick(ms(250), &mut services);

        assert_eq!(app.next_poll, Some(ms(750)));
    }

    #[test]
    fn tick_before_the_poll_is_due_changes_nothing() {
        let mut services = services();
        let mut app = app_with_statuses(&[Status::Working]);
        app.next_poll = Some(SECOND);
        let before = app.clone();

        app.tick(ms(999), &mut services);

        assert_eq!(app, before);
    }

    #[test]
    fn tick_moves_a_due_poll_on_by_one_interval() {
        let mut services = services();
        let mut app = app_with_statuses(&[Status::Working]);
        app.next_poll = Some(POLL);

        app.tick(ms(550), &mut services);

        assert_eq!(app.next_poll, Some(ms(1050)));
    }

    #[test]
    fn tick_follows_the_injected_poll_interval() {
        let mut services = services();
        services.timing.poll = ms(10);
        let mut app = app_with_statuses(&[Status::Working]);

        app.tick(Duration::ZERO, &mut services);

        assert_eq!(app.next_poll, Some(ms(10)));
    }

    #[test]
    fn tick_drops_the_schedule_when_nothing_is_live() {
        let mut services = services();
        let mut app = app_with_statuses(&[Status::Exited]);
        app.next_poll = Some(SECOND);

        app.tick(ms(100), &mut services);

        assert_eq!(app.next_poll, None);
    }

    /// Services over a fake timer the test keeps.
    fn timed_services() -> (Services, FakeTimer) {
        let timer = FakeTimer::default();
        let services = services_full(
            MemorySink::default(),
            ScriptedProbe::ok("/canonical"),
            ScriptedHost::new(),
            RecordingSignals::new(),
            timer.clone(),
        );
        (services, timer)
    }

    fn draw_terminal() -> Terminal<TestBackend> {
        Terminal::new(TestBackend::new(110, 6)).unwrap()
    }

    #[test]
    fn the_loop_blocks_for_input_when_nothing_can_change_by_itself() {
        let (mut services, timer) = timed_services();
        // No project, so no availability pass is ever due either.
        let mut app = App::default();
        let mut events = ScriptedEvents::new(&timer, [Step::Event(char_key('q'))]);

        run(&mut app, &mut services, &mut events, &mut draw_terminal()).unwrap();

        assert_eq!(events.timeouts, [None]);
        assert!(app.should_quit);
    }

    #[test]
    fn the_loop_waits_for_the_next_poll_and_ticks_after_each_timeout() {
        let (mut services, timer) = timed_services();
        // The agent runs for the whole test, so the host keeps it Working.
        let host = ScriptedHost::new();
        host.script_liveness([crate::session_host::fake::listing(&[(1, 7, false)])]);
        services.host = Box::new(host);
        let mut app = app_with_statuses(&[Status::Working]);
        let mut events = ScriptedEvents::new(
            &timer,
            [
                Step::Timeout(Duration::ZERO),
                Step::Timeout(POLL),
                Step::Timeout(POLL),
                Step::Event(char_key('q')),
            ],
        );

        run(&mut app, &mut services, &mut events, &mut draw_terminal()).unwrap();

        // First pass: nothing scheduled, wake at once. Then one interval each time.
        assert_eq!(
            events.timeouts,
            [Some(Duration::ZERO), Some(POLL), Some(POLL), Some(POLL)]
        );
        assert_eq!(app.next_poll, Some(ms(1500)));
        assert_eq!(timer.now(), SECOND);
    }

    #[test]
    fn an_event_before_the_poll_is_due_does_not_move_the_schedule() {
        let (mut services, timer) = timed_services();
        let mut app = app_with_statuses(&[Status::Working]);
        app.next_poll = Some(SECOND);
        // The availability pass is not due before the poll.
        app.next_check = Some(Duration::from_secs(60));
        let mut events = ScriptedEvents::new(
            &timer,
            [Step::Event(char_key('j')), Step::Event(char_key('q'))],
        );

        run(&mut app, &mut services, &mut events, &mut draw_terminal()).unwrap();

        assert_eq!(events.timeouts, [Some(SECOND), Some(SECOND)]);
        assert_eq!(app.next_poll, Some(SECOND));
        assert_eq!(selected_index(&app), None);
        assert_eq!(app.selected, sess(1));
    }

    #[test]
    fn quit_ends_the_loop_before_any_tick() {
        let (mut services, timer) = timed_services();
        let mut app = app_with_statuses(&[Status::Working]);
        let mut events = ScriptedEvents::new(&timer, [Step::Event(char_key('q'))]);

        run(&mut app, &mut services, &mut events, &mut draw_terminal()).unwrap();

        // `next_poll` stays unscheduled: no tick ran after the Quit event.
        assert_eq!(app.next_poll, None);
    }

    #[test]
    fn the_loop_draws_before_every_wait() {
        let (mut services, timer) = timed_services();
        let mut app = app_over(&["/a/one"]);
        let mut events = ScriptedEvents::new(
            &timer,
            [
                Step::Event(char_key('a')),
                Step::Event(key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            ],
        );
        let mut terminal = draw_terminal();

        run(&mut app, &mut services, &mut events, &mut terminal).unwrap();

        // `a` opened the input; the draw after it, before the next wait, shows it.
        let buffer = terminal.backend().buffer();
        let text: String = (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .map(|(x, y)| buffer[(x, y)].symbol().to_string())
            .collect();
        assert!(text.contains("Add project path:"), "{text}");
    }

    #[test]
    fn an_event_source_that_fails_ends_the_loop_with_its_error() {
        let (mut services, timer) = timed_services();
        let mut app = app_over(&["/a/one"]);
        let mut events = ScriptedEvents::new(&timer, []);

        let error = run(&mut app, &mut services, &mut events, &mut draw_terminal()).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_plain_event_queue_never_times_out_whatever_the_timeout() {
        let mut events = VecDeque::from([char_key('j')]);
        assert!(matches!(events.next(Some(Duration::ZERO)), Ok(Some(_))));
        assert_eq!(
            events.next(None).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    // ---- remove ----

    use super::testing::sessions;
    use crate::sessions::SessionStatus;

    /// `working` working sessions of project `id`, as saved state would hold them.
    fn with_sessions(app: &mut App, id: u64, working: u64) {
        let rows: Vec<(u64, u64, String)> = (1..=working)
            .map(|n| (n, id, format!("session-{n}")))
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(n, id, name)| (*n, *id, name.as_str(), SessionStatus::Working))
            .collect();
        app.sessions = sessions(&rows);
    }

    fn shift_x() -> Event {
        key(KeyCode::Char('X'), KeyModifiers::SHIFT)
    }

    #[test]
    fn x_with_zero_sessions_asks_for_confirmation_and_writes_nothing() {
        for event in [char_key('X'), shift_x()] {
            let sink = MemorySink::default();
            let mut services = services_with(sink.clone());
            let mut app = app_over(&["/a/one", "/a/two"]);
            select_index(&mut app, 1);

            app.handle_event(&event, &mut services);

            assert_eq!(app.mode, Mode::ConfirmRemove(ProjectId(2)));
            assert!(app.notices.is_empty());
            assert!(sink.saved().is_empty());
        }
    }

    #[test]
    fn lowercase_x_does_nothing() {
        let mut app = app_over(&["/a/one"]);
        let before = app.clone();
        app.handle_event(&char_key('x'), &mut services());
        assert_eq!(app, before);
    }

    #[test]
    fn x_with_no_projects_does_nothing() {
        let mut app = App::default();
        app.handle_event(&char_key('X'), &mut services());
        assert_eq!(app, App::default());
    }

    #[test]
    fn x_with_sessions_is_refused_in_the_plural_and_stays_in_browse() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        with_sessions(&mut app, 1, 3);

        app.handle_event(&char_key('X'), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(
            app.notices,
            [Notice {
                kind: NoticeKind::Project,
                lines: vec![
                    "Cannot remove \"one\": it has 3 sessions. Nothing was changed. Delete its sessions first."
                        .to_string()
                ],
                dismiss: Dismiss::OnNextNonQuitKey,
            }]
        );
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn x_with_one_session_is_refused_in_the_singular() {
        let mut services = services();
        let mut app = app_over(&["/a/one"]);
        with_sessions(&mut app, 1, 1);

        app.handle_event(&char_key('X'), &mut services);

        assert_eq!(
            app.notices[0].lines,
            [
                "Cannot remove \"one\": it has 1 session. Nothing was changed. Delete its sessions first."
            ]
        );
    }

    #[test]
    fn the_confirm_text_is_exact() {
        let list = list_with_api();
        assert_eq!(
            confirm_remove_line(&list.projects[0]),
            "Remove project \"api\" from oxherd? Files in /tmp/x/api are not touched."
        );
    }

    #[test]
    fn y_removes_the_project_saves_the_rest_and_selects_the_next() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one", "/a/two", "/a/three"]);
        select_index(&mut app, 1);
        app.handle_event(&char_key('X'), &mut services);

        app.handle_event(&char_key('y'), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        let names: Vec<&str> = app
            .projects
            .projects
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["one", "three"]);
        assert_eq!(selected_index(&app), Some(1));
        assert_eq!(app.projects.next_id, 4);
        assert_eq!(
            sink.saved(),
            [SavedState::from((
                &app.projects,
                &app.sessions,
                &app.settings
            ))]
        );
    }

    #[test]
    fn removing_the_last_project_selects_the_previous_and_the_only_one_selects_nothing() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two"]);
        select_index(&mut app, 1);
        app.handle_event(&char_key('X'), &mut services);
        app.handle_event(&char_key('y'), &mut services);
        assert_eq!(selected_index(&app), Some(0));

        app.handle_event(&char_key('X'), &mut services);
        app.handle_event(&char_key('y'), &mut services);
        assert_eq!(app.selected, None);
        assert!(app.projects.projects.is_empty());
    }

    #[test]
    fn every_key_but_y_cancels_and_writes_nothing() {
        let cancels = [
            char_key('n'),
            char_key('q'),
            char_key('Y'),
            key(KeyCode::Char('Y'), KeyModifiers::SHIFT),
            key(KeyCode::Char('y'), KeyModifiers::ALT),
            key(KeyCode::Enter, KeyModifiers::NONE),
            key(KeyCode::Esc, KeyModifiers::NONE),
            shift_x(),
        ];
        for event in cancels {
            let sink = MemorySink::default();
            let mut services = services_with(sink.clone());
            let mut app = app_over(&["/a/one"]);
            let before = app.projects.clone();
            app.handle_event(&char_key('X'), &mut services);

            app.handle_event(&event, &mut services);

            assert_eq!(app.mode, Mode::Browse, "after {event:?}");
            assert_eq!(app.projects, before);
            assert!(!app.should_quit);
            assert!(sink.saved().is_empty());
        }
    }

    #[test]
    fn ctrl_c_in_the_confirmation_quits_and_removes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);

        app.handle_event(
            &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &mut services,
        );

        assert!(app.should_quit);
        assert_eq!(app.projects.projects.len(), 1);
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn paste_mouse_focus_and_resize_keep_the_confirmation() {
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
        let mut services = services();
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);
        let before = app.clone();

        app.handle_event(&Event::Paste("y".to_string()), &mut services);
        app.handle_event(&Event::Resize(50, 10), &mut services);
        app.handle_event(&Event::FocusGained, &mut services);
        app.handle_event(
            &Event::Mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            }),
            &mut services,
        );

        assert_eq!(app, before);
        assert_eq!(app.mode, Mode::ConfirmRemove(ProjectId(1)));
    }

    #[test]
    fn y_reads_the_counts_again_and_refuses_when_sessions_appeared() {
        let sink = MemorySink::default();
        let mut services = services_with(sink.clone());
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);

        with_sessions(&mut app, 1, 2);
        app.handle_event(&char_key('y'), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects.len(), 1);
        assert_eq!(
            app.notices[0].lines,
            [
                "Cannot remove \"one\": it has 2 sessions. Nothing was changed. Delete its sessions first."
            ]
        );
        assert!(sink.saved().is_empty());
    }

    #[test]
    fn a_failing_sink_keeps_the_project_and_raises_the_save_notice() {
        let sink = MemorySink::failing(false, "No space left on device (os error 28)");
        let mut services = services_with(sink);
        let mut app = app_over(&["/a/one"]);
        let before = app.projects.clone();
        app.handle_event(&char_key('X'), &mut services);

        app.handle_event(&char_key('y'), &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects, before);
        assert_eq!(selected_index(&app), Some(0));
        assert_eq!(
            app.notices,
            [Notice::save_failed(
                &location(),
                &io::Error::other("No space left on device (os error 28)")
            )]
        );
    }

    #[test]
    fn an_unconfirmed_removal_save_removes_the_project_and_raises_the_notice() {
        let sink = MemorySink::failing(true, "sync failed");
        let mut services = services_with(sink);
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);

        app.handle_event(&char_key('y'), &mut services);

        assert!(app.projects.projects.is_empty());
        assert_eq!(app.selected, None);
        assert_eq!(
            app.notices,
            [Notice::save_unconfirmed(
                &location(),
                &io::Error::other("sync failed")
            )]
        );
    }

    #[test]
    fn the_key_that_answers_the_confirmation_dismisses_notices_first() {
        let mut services = services();
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);
        app.notices.push(damaged_notice());

        app.handle_event(&char_key('n'), &mut services);

        assert!(app.notices.is_empty());
    }

    // ---- new session: the form, the refusals, and the confirm steps (003, US1) ----

    mod new_session {
        use super::*;

        use crate::process::{GroupSignal, RecordingSignals};
        use crate::projects::probe::fake::{Fault, ScriptedProbe};
        use crate::session_host::HostFailure;
        use crate::session_host::fake::{DEFAULT_PID, HostCall, ScriptedHost, listing, unknown};
        use crate::sessions::ToolId;
        use crate::ui::testing::{
            FakeTimer, NOW_SECONDS, services_full, session as seeded, sessions, unassigned_rows,
        };
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        /// An app over one project `/work/api` (unfolded, selected) with every double kept in hand and
        /// a `claude` executable on the tool lookup's `PATH`.
        pub(super) struct Rig {
            pub(super) app: App,
            pub(super) services: Services,
            pub(super) sink: MemorySink,
            pub(super) host: ScriptedHost,
            pub(super) signals: RecordingSignals,
            bin: tempfile::TempDir,
        }

        impl Rig {
            pub(super) fn new() -> Self {
                Self::over(MemorySink::default(), ScriptedProbe::ok("/work/api"))
            }

            pub(super) fn over(sink: MemorySink, probe: ScriptedProbe) -> Self {
                let bin = tempfile::tempdir().unwrap();
                let claude = bin.path().join("claude");
                fs::write(&claude, "#!/bin/sh\n").unwrap();
                fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
                let host = ScriptedHost::new();
                let signals = RecordingSignals::new();
                let mut services = services_full(
                    sink.clone(),
                    probe,
                    host.clone(),
                    signals.clone(),
                    FakeTimer::default(),
                );
                services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
                Self {
                    app: app_over(&["/work/api"]),
                    services,
                    sink,
                    host,
                    signals,
                    bin,
                }
            }

            pub(super) fn press(&mut self, code: KeyCode) {
                self.app
                    .handle_event(&key(code, KeyModifiers::NONE), &mut self.services);
            }

            pub(super) fn type_text(&mut self, text: &str) {
                for c in text.chars() {
                    self.press(KeyCode::Char(c));
                }
            }

            /// `n`, then the form is open.
            pub(super) fn open_form(&mut self) {
                self.press(KeyCode::Char('n'));
                assert!(
                    matches!(self.app.mode, Mode::NewSession(_)),
                    "{:?}",
                    self.app.mode
                );
            }

            pub(super) fn form(&self) -> &SessionForm {
                match &self.app.mode {
                    Mode::NewSession(form) => form,
                    other => panic!("not the form: {other:?}"),
                }
            }

            pub(super) fn claude(&self) -> std::path::PathBuf {
                self.bin.path().join("claude")
            }

            /// An executable named `command` next to `claude`, so the form offers that tool too.
            pub(super) fn install(&self, command: &str) {
                let path = self.bin.path().join(command);
                fs::write(&path, "#!/bin/sh\n").unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }

            /// Replaces the sessions with `rows` (id, project 1, name, status).
            pub(super) fn seed(&mut self, rows: &[(u64, &str, SessionStatus)]) {
                let rows: Vec<_> = rows
                    .iter()
                    .map(|&(id, name, status)| (id, 1, name, status))
                    .collect();
                self.app.sessions = sessions(&rows);
            }

            pub(super) fn notice_text(&self) -> String {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }

        pub(super) fn working(id: u64, name: &str) -> (u64, &str, SessionStatus) {
            (id, name, SessionStatus::Working)
        }

        pub(super) const NO_TOOL_TEXT: &str = "Cannot create a session: no supported agent tool is installed (looked for: claude, agy). Nothing was created. Install Claude Code or Antigravity, then press n again.";

        pub(super) fn limit_text_for(count: usize, limit: usize) -> String {
            format!(
                "Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s)."
            )
        }

        pub(super) fn limit_text(count: usize) -> String {
            limit_text_for(count, 10)
        }

        #[test]
        fn n_on_a_header_opens_the_form_with_the_tool_the_proposal_and_the_name_focused() {
            let mut rig = Rig::new();
            rig.open_form();
            let form = rig.form();
            assert_eq!(form.project, ProjectId(1));
            assert_eq!(form.tools.len(), 1);
            assert_eq!(form.tools[0].id, ToolId::ClaudeCode);
            assert_eq!(form.tools[0].display_name, "Claude Code");
            assert_eq!(form.name.text, "session-1");
            assert!(!form.shared_warning);
            assert!(form.errors.is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn n_on_a_session_row_opens_the_form_for_its_project_proposing_a_free_name_and_warning() {
            let mut rig = Rig::new();
            rig.seed(&[
                working(1, "session-1"),
                (2, "Session-2", SessionStatus::Exited),
            ]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.open_form();
            assert_eq!(rig.form().name.text, "session-3");
            assert!(rig.form().shared_warning);
        }

        #[test]
        fn an_exited_session_does_not_raise_the_shared_files_warning() {
            let mut rig = Rig::new();
            rig.seed(&[(1, "old", SessionStatus::Exited)]);
            rig.open_form();
            assert!(!rig.form().shared_warning);
        }

        #[test]
        fn n_with_no_projects_does_nothing() {
            let mut app = App::default();
            let mut services = services();
            let before = app.clone();
            app.handle_event(&char_key('n'), &mut services);
            assert_eq!(app, before);
        }

        #[test]
        fn n_at_the_limit_shows_the_limit_text_and_opens_no_form() {
            let mut rig = Rig::new();
            let rows: Vec<_> = (1..=10).map(|id| (id, format!("s{id}"))).collect();
            let rows: Vec<_> = rows.iter().map(|(id, name)| working(*id, name)).collect();
            rig.seed(&rows);
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text(10));
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert_eq!(rig.app.notices[0].dismiss, Dismiss::OnNextNonQuitKey);
        }

        #[test]
        fn exited_sessions_do_not_count_toward_the_limit() {
            let mut rig = Rig::new();
            let mut rows: Vec<_> = (1..=9).map(|id| (id, format!("s{id}"))).collect();
            rows.push((10, "gone".to_string()));
            let rows: Vec<_> = rows
                .iter()
                .map(|(id, name)| {
                    let status = if *id == 10 {
                        SessionStatus::Exited
                    } else {
                        SessionStatus::Working
                    };
                    (*id, name.as_str(), status)
                })
                .collect();
            rig.seed(&rows);
            rig.press(KeyCode::Char('n'));
            assert!(matches!(rig.app.mode, Mode::NewSession(_)));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_limit_reached_before_confirm_closes_the_form_and_says_so_without_a_host_call() {
            let mut rig = Rig::new();
            let rows: Vec<_> = (1..=9).map(|id| (id, format!("s{id}"))).collect();
            let rows: Vec<_> = rows.iter().map(|(id, name)| working(*id, name)).collect();
            rig.seed(&rows);
            rig.open_form();
            rig.app.sessions =
                rig.app
                    .sessions
                    .with_added(seeded(10, 1, "late", SessionStatus::Working));

            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text(10));
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn n_without_an_installed_tool_shows_the_no_tool_text_and_opens_no_form() {
            let mut rig = Rig::new();
            fs::remove_file(rig.claude()).unwrap();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), NO_TOOL_TEXT);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
        }

        /// The tools the form offers for the install combination, in order.
        fn offered(claude: bool, antigravity: bool) -> Vec<(ToolId, &'static str)> {
            let mut rig = Rig::new();
            if !claude {
                fs::remove_file(rig.claude()).unwrap();
            }
            if antigravity {
                rig.install("agy");
            }
            rig.press(KeyCode::Char('n'));
            match &rig.app.mode {
                Mode::NewSession(form) => form
                    .tools
                    .iter()
                    .map(|tool| (tool.id, tool.display_name))
                    .collect(),
                _ => Vec::new(),
            }
        }

        #[test]
        fn tool_field_offers_exactly_the_installed_tools() {
            assert_eq!(offered(false, false), []);
            assert_eq!(offered(true, false), [(ToolId::ClaudeCode, "Claude Code")]);
            assert_eq!(offered(false, true), [(ToolId::Antigravity, "Antigravity")]);
            assert_eq!(
                offered(true, true),
                [
                    (ToolId::ClaudeCode, "Claude Code"),
                    (ToolId::Antigravity, "Antigravity")
                ]
            );
        }

        #[test]
        fn antigravity_only_is_selected_at_open() {
            let mut rig = Rig::new();
            fs::remove_file(rig.claude()).unwrap();
            rig.install("agy");
            rig.open_form();
            let form = rig.form();
            assert_eq!(form.tool, 0);
            assert_eq!(
                form.chosen_tool().map(|tool| tool.id),
                Some(ToolId::Antigravity)
            );
        }

        #[test]
        fn the_form_opens_on_the_name_and_the_arrows_wrap_only_with_both_tools() {
            let mut rig = Rig::new();
            rig.open_form();
            assert_eq!(rig.form().focus, FormFocus::Name);
            rig.press(KeyCode::BackTab);
            assert_eq!(rig.form().focus, FormFocus::Tool);
            rig.press(KeyCode::Right);
            rig.press(KeyCode::Left);
            assert_eq!(rig.form().tool, 0);

            rig.press(KeyCode::Esc);
            rig.install("agy");
            rig.open_form();
            assert_eq!(
                rig.form().chosen_tool().map(|tool| tool.id),
                Some(ToolId::ClaudeCode)
            );
            rig.press(KeyCode::BackTab);
            rig.press(KeyCode::Right);
            assert_eq!(
                rig.form().chosen_tool().map(|tool| tool.id),
                Some(ToolId::Antigravity)
            );
            rig.press(KeyCode::Right);
            assert_eq!(
                rig.form().chosen_tool().map(|tool| tool.id),
                Some(ToolId::ClaudeCode)
            );
            rig.press(KeyCode::Left);
            assert_eq!(
                rig.form().chosen_tool().map(|tool| tool.id),
                Some(ToolId::Antigravity)
            );
        }

        #[test]
        fn no_tool_refusal_names_both_tools() {
            let mut rig = Rig::new();
            fs::remove_file(rig.claude()).unwrap();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.notice_text(),
                "Cannot create a session: no supported agent tool is installed (looked for: claude, agy). Nothing was created. Install Claude Code or Antigravity, then press n again."
            );
        }

        #[test]
        fn antigravity_removed_before_confirm_names_it() {
            let mut rig = Rig::new();
            fs::remove_file(rig.claude()).unwrap();
            rig.install("agy");
            rig.open_form();
            fs::remove_file(rig.bin.path().join("agy")).unwrap();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1\": the executable \"agy\" was not found on PATH. Nothing was created and no agent is left running. Install Antigravity, then press Enter again."
                ]
            );
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_tool_removed_before_confirm_says_so_inline_and_makes_no_host_call() {
            let mut rig = Rig::new();
            rig.open_form();
            fs::remove_file(rig.claude()).unwrap();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1\": the executable \"claude\" was not found on PATH. Nothing was created and no agent is left running. Install Claude Code, then press Enter again."
                ]
            );
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_missing_directory_is_the_missing_text_and_keeps_the_form() {
            let mut probe = ScriptedProbe::ok("/work/api");
            probe.metadata_is_dir = Ok(false);
            let mut rig = Rig::over(MemorySink::default(), probe);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                [project_missing_line("api", "/work/api")]
            );
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn a_directory_error_adds_the_os_text_on_its_own_line() {
            let mut probe = ScriptedProbe::ok("/work/api");
            probe.metadata_is_dir = Err(Fault::denied());
            let mut rig = Rig::over(MemorySink::default(), probe);
            rig.open_form();
            rig.press(KeyCode::Enter);
            let errors = &rig.form().errors;
            assert_eq!(errors.len(), 2);
            assert!(errors[0].starts_with("Cannot create a session: /work/api does not exist"));
            assert_eq!(errors[1], "Permission denied (os error 13)");
        }

        #[test]
        fn a_host_that_cannot_be_asked_is_the_query_text_with_the_detail_and_nothing_is_created() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("timed out after 2s")]);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1\": the session host could not be asked which agents are running. Nothing was created and no agent is left running. Press Enter to try again; if this keeps happening, quit and restart oxherd.",
                    "timed out after 2s",
                ]
            );
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_host_that_refuses_to_create_is_the_host_text_and_the_form_keeps_the_typed_name() {
            let mut rig = Rig::new();
            rig.host.push_create(Err(HostFailure {
                what: "start the agent in the session host".to_string(),
                detail: "create failed\nsecond line".to_string(),
            }));
            rig.open_form();
            rig.type_text("-x");
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1-x\": the session host could not start the agent. Nothing was created and no agent is left running. Press Enter to try again, or press Esc to cancel.",
                    "create failed",
                    "second line",
                ]
            );
            assert_eq!(rig.form().name.text, "session-1-x");
            assert!(rig.app.sessions.sessions.is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.signals.calls().is_empty());
        }

        #[test]
        fn a_failed_save_kills_the_new_agent_then_removes_its_host_entry_and_keeps_the_form() {
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(rig.signals.calls(), [(DEFAULT_PID, GroupSignal::Kill)]);
            let calls = rig.host.calls();
            assert_eq!(calls.len(), 3, "{calls:?}");
            assert_eq!(calls[0], HostCall::Liveness);
            assert!(matches!(calls[1], HostCall::Create(_)));
            assert_eq!(calls[2], HostCall::Remove(Handle::of(SessionId(1))));
            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1\": saved state could not be written to /s/oxherd/state.json. Nothing was created and no agent is left running. Free disk space or fix permissions on /s/oxherd, then press Enter again.",
                    "disk full",
                ]
            );
            assert!(rig.app.sessions.sessions.is_empty());
            assert_eq!(rig.app.sessions.next_id, 1);
        }

        #[test]
        fn a_kill_that_fails_after_a_failed_save_is_the_rollback_text_and_removes_nothing() {
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.signals.push_result(Err(io::Error::other(
                "Operation not permitted (os error 1)",
            )));
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(
                rig.form().errors,
                [
                    "Could not create session \"session-1\": saved state could not be written to /s/oxherd/state.json, and the agent that was started could not be ended. Nothing was saved; the agent may still be running in the session host. Quit oxherd and end the process yourself.",
                    "Operation not permitted (os error 1)",
                    "disk full",
                ]
            );
            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Remove(_)))
            );
            assert!(rig.app.sessions.sessions.is_empty());
        }

        #[test]
        fn failed_rollback_removal_rechecks_at_once() {
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.host.push_remove(Err(HostFailure {
                what: "remove the session".to_string(),
                detail: "server exited".to_string(),
            }));
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert!(rig.app.sessions.sessions.is_empty());
            assert!(rig.app.recheck);
            assert_eq!(rig.app.next_poll, Some(rig.services.timer.now()));
            assert_eq!(
                rig.app.next_wake(rig.services.timer.now()),
                Some(Duration::ZERO)
            );
            // The check lists the agent that could not be removed as an Unassigned session.
            rig.host
                .script_liveness([crate::session_host::fake::listing_named(&[(
                    "oxherd-1", 4242, false, None,
                )])]);
            rig.app.tick(rig.services.timer.now(), &mut rig.services);
            assert!(!rig.app.recheck);
            assert!(rig.app.unassigned.holds("oxherd-1"));
        }

        #[test]
        fn host_lost_after_create_before_poll() {
            let mut rig = Rig::new();
            assert!(!rig.app.host_watch.live_at_last_check);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.sessions.sessions.len(), 1);
            // The host just answered with a running session.
            assert!(rig.app.host_watch.live_at_last_check);

            // It is gone before the first poll: the loss is still reported, once.
            rig.host.script_liveness([Liveness::NoServer]);
            rig.app.next_poll = Some(Duration::ZERO);
            rig.app.tick(Duration::ZERO, &mut rig.services);
            let lost = |rig: &Rig| {
                rig.app
                    .notices
                    .iter()
                    .filter(|notice| notice.kind == NoticeKind::HostLost)
                    .count()
            };
            assert_eq!(lost(&rig), 1);
            assert_eq!(rig.app.sessions.sessions[0].status, SessionStatus::Exited);
        }

        #[test]
        fn create_after_host_lost_starts_fresh_host() {
            let mut rig = Rig::new();
            rig.seed(&[working(1, "session-1")]);
            rig.app.host_watch = HostWatch {
                live_at_last_check: true,
            };
            rig.host.script_liveness([Liveness::NoServer]);
            rig.app.next_poll = Some(Duration::ZERO);
            rig.app.tick(Duration::ZERO, &mut rig.services);
            assert!(!rig.app.host_watch.live_at_last_check);
            assert!(
                rig.app
                    .notices
                    .iter()
                    .any(|notice| notice.kind == NoticeKind::HostLost)
            );

            // `n` works as always: the creation chain starts the new host and arms the watch.
            rig.open_form();
            rig.press(KeyCode::Enter);
            let created = rig.host.create_requests();
            assert_eq!(created.len(), 1);
            assert_eq!(created[0].handle, Handle::of(SessionId(2)));
            assert_eq!(rig.app.sessions.sessions.len(), 2);
            assert!(rig.app.host_watch.live_at_last_check);
        }

        #[test]
        fn a_rollback_that_removed_cleanly_schedules_no_check() {
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert!(!rig.app.recheck);
            assert_eq!(rig.app.next_poll, None);
        }

        #[test]
        fn new_session_skips_names_of_unassigned_rows() {
            let mut rig = Rig::new();
            // `oxherd-1` is shown as Exited, so the listing no longer has it; `oxherd-2` runs.
            rig.app.unassigned = unassigned_rows(&[("oxherd-1", 3, true), ("oxherd-2", 4, false)]);
            rig.host
                .script_liveness([crate::session_host::fake::listing_named(&[(
                    "oxherd-2", 4, false, None,
                )])]);
            rig.open_form();
            rig.press(KeyCode::Enter);

            let created = rig.host.create_requests();
            assert_eq!(created.len(), 1);
            assert_eq!(created[0].handle, Handle::of(SessionId(3)));
            assert_eq!(rig.app.sessions.sessions[0].id, SessionId(3));
            // Nothing is ever shown twice: the new record's name is in no Unassigned row.
            assert!(!rig.app.unassigned.holds("oxherd-3"));
        }

        #[test]
        fn new_session_skips_the_names_of_exited_unassigned_rows_with_no_server() {
            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("oxherd-1", 3, true)]);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.host.create_requests()[0].handle,
                Handle::of(SessionId(2))
            );
        }

        #[test]
        fn limit_counts_records_only() {
            let mut rig = Rig::new();
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("1").unwrap();
            rig.app.unassigned = unassigned_rows(&[
                ("scratch", 3, false),
                ("other", 4, false),
                ("third", 5, false),
            ]);
            // Three running Unassigned sessions do not count against a limit of one.
            rig.open_form();
            assert!(rig.app.notices.is_empty());
            rig.press(KeyCode::Esc);
            // One record does.
            rig.seed(&[working(1, "one")]);
            rig.press(KeyCode::Char('n'));
            assert!(matches!(rig.app.mode, Mode::Browse));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.sessions.live_count(), 1);
        }

        #[test]
        fn unassigned_rows_never_reach_saved_state() {
            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("scratch", 3, false), ("gone", 4, true)]);
            rig.open_form();
            rig.press(KeyCode::Enter);

            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            let handles: Vec<_> = saved[0]
                .sessions
                .iter()
                .map(|session| session.handle.as_str())
                .collect();
            assert_eq!(handles, ["oxherd-1"]);
            assert_eq!(saved[0].version, crate::store::CURRENT_VERSION);
            // The rows themselves are still shown.
            assert!(rig.app.unassigned.holds("scratch"));
            assert!(rig.app.unassigned.holds("gone"));
        }

        #[test]
        fn a_committed_but_unconfirmed_save_applies_the_session_and_raises_the_state_write_notice()
        {
            let mut rig = Rig::over(
                MemorySink::failing(true, "sync failed"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.sessions.sessions.len(), 1);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
            assert!(rig.app.notices[0].lines[0].contains("could not be confirmed on disk"));
            assert!(rig.signals.calls().is_empty());
            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Remove(_)))
            );
        }

        #[test]
        fn a_confirm_starts_the_agent_in_the_project_directory_and_saves_the_record() {
            let mut rig = Rig::new();
            rig.services.agent_env_names = vec!["PATH".into(), "SENTINEL".into()];
            rig.app.projects = rig.app.projects.with_toggled_fold(ProjectId(1));
            rig.open_form();

            rig.press(KeyCode::Enter);

            let requests = rig.host.create_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].handle, Handle::of(SessionId(1)));
            assert_eq!(requests[0].program, rig.claude());
            assert_eq!(requests[0].dir, std::path::PathBuf::from("/work/api"));
            assert_eq!(requests[0].size, (80, 24));
            assert_eq!(requests[0].hint, "Ctrl+] Detach  session-1 · api");
            assert_eq!(
                requests[0].env_names,
                [OsString::from("PATH"), OsString::from("SENTINEL")]
            );
            assert_eq!(rig.host.calls()[0], HostCall::Liveness);

            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].next_session_id, 2);
            assert!(!saved[0].projects[0].folded);
            let stored = &saved[0].sessions[0];
            assert_eq!(
                (
                    stored.id,
                    stored.project_id,
                    stored.name.as_str(),
                    stored.tool.as_str()
                ),
                (1, 1, "session-1", "claude")
            );
            assert_eq!(
                (
                    stored.isolated,
                    stored.handle.as_str(),
                    stored.status.as_str(),
                    stored.created_at
                ),
                (false, "oxherd-1", "starting", NOW_SECONDS)
            );

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert!(!rig.app.projects.projects[0].folded);
            assert_eq!(rig.app.sessions.live_count(), 1);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn new_session_starts_starting() {
            let mut rig = Rig::new();
            rig.open_form();

            rig.press(KeyCode::Enter);

            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Starting);
            assert_eq!(session.status_since, Some(NOW_SECONDS));
            let saved = rig.sink.saved();
            assert_eq!(saved[0].sessions[0].status.as_str(), "starting");
            assert_eq!(saved[0].sessions[0].status_since, Some(NOW_SECONDS));
        }

        #[test]
        fn the_typed_case_of_the_name_is_kept_and_the_hint_names_it() {
            let mut rig = Rig::new();
            rig.open_form();
            for _ in 0..9 {
                rig.press(KeyCode::Backspace);
            }
            rig.type_text("  Fix-Login ");
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.sessions.sessions[0].name, "Fix-Login");
            assert_eq!(
                rig.host.create_requests()[0].hint,
                "Ctrl+] Detach  Fix-Login · api"
            );
        }

        #[test]
        fn a_handle_already_present_in_the_host_is_skipped_and_left_alone() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 77, false), (2, 78, false)])]);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.host.create_requests()[0].handle,
                Handle::of(SessionId(3))
            );
            assert_eq!(rig.app.sessions.sessions[0].id, SessionId(3));
            assert_eq!(rig.sink.saved()[0].next_session_id, 4);
            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Remove(_)))
            );
            assert!(rig.signals.calls().is_empty());
        }

        #[test]
        fn a_second_session_gets_the_next_id_and_name() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Enter);
            rig.open_form();
            assert_eq!(rig.form().name.text, "session-2");
            assert!(rig.form().shared_warning);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.sessions.sessions[1].id, SessionId(2));
            assert_eq!(rig.sink.saved()[1].next_session_id, 3);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
        }

        #[test]
        fn escape_closes_the_form_without_a_host_call_or_a_save() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.type_text("zzz");
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.sessions.sessions.is_empty());
        }

        #[test]
        fn ctrl_c_quits_from_the_form_creating_and_writing_nothing() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut rig.services,
            );
            assert!(rig.app.should_quit);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn name_errors_show_inline_with_the_typed_text_intact_and_touch_nothing() {
            let cases = [
                ("!", "Name may contain only letters, digits, and hyphens."),
                ("é", "Name may contain only letters, digits, and hyphens."),
            ];
            for (typed, message) in cases {
                let mut rig = Rig::new();
                rig.open_form();
                rig.type_text(typed);
                rig.press(KeyCode::Enter);
                assert_eq!(rig.form().errors, [message], "{typed}");
                assert_eq!(rig.form().name.text, format!("session-1{typed}"));
                assert!(rig.host.calls().is_empty());
                assert!(rig.sink.saved().is_empty());
            }
        }

        #[test]
        fn an_empty_a_long_and_a_taken_name_are_refused_with_their_texts() {
            let mut rig = Rig::new();
            rig.seed(&[working(1, "Fix-Login")]);
            rig.open_form();
            for _ in 0..9 {
                rig.press(KeyCode::Backspace);
            }
            rig.press(KeyCode::Enter);
            assert_eq!(rig.form().errors, ["Name is required."]);
            rig.type_text(&"a".repeat(41));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.form().errors, ["Name must be at most 40 characters."]);
            for _ in 0..41 {
                rig.press(KeyCode::Backspace);
            }
            rig.type_text("fix-login");
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.form().errors,
                ["\"Fix-Login\" already exists in this project (names ignore letter case)."]
            );
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn a_later_confirm_replaces_the_inline_errors() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.type_text("!");
            rig.press(KeyCode::Enter);
            assert_eq!(rig.form().errors.len(), 1);
            rig.press(KeyCode::Backspace);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.sessions.sessions.len(), 1);
        }

        #[test]
        fn a_notice_of_n_stays_through_that_key_and_goes_on_the_next_one() {
            let mut rig = Rig::new();
            fs::remove_file(rig.claude()).unwrap();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.notices.len(), 1);
            rig.press(KeyCode::Down);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_vanished_project_closes_the_form_on_confirm() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.app.projects = rig.app.projects.without(ProjectId(1));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn every_key_in_every_mode_and_a_huge_paste_do_not_crash() {
            let codes = [
                KeyCode::Char('a'),
                KeyCode::Char('n'),
                KeyCode::Char('X'),
                KeyCode::Char('y'),
                KeyCode::Char('é'),
                KeyCode::Enter,
                KeyCode::Esc,
                KeyCode::Tab,
                KeyCode::BackTab,
                KeyCode::Backspace,
                KeyCode::Delete,
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::Up,
                KeyCode::Down,
                KeyCode::Home,
                KeyCode::End,
                KeyCode::PageUp,
                KeyCode::F(1),
                KeyCode::Null,
            ];
            let modifiers = [
                KeyModifiers::NONE,
                KeyModifiers::SHIFT,
                KeyModifiers::ALT,
                KeyModifiers::CONTROL.difference(KeyModifiers::CONTROL),
            ];
            let modes = [
                Mode::Browse,
                Mode::Input(Prompt::add_path()),
                Mode::ConfirmRemove(ProjectId(1)),
                Mode::NewSession(SessionForm::new(
                    ProjectId(1),
                    vec![form::ToolChoice {
                        id: ToolId::ClaudeCode,
                        display_name: "Claude Code",
                    }],
                    "session-1".to_string(),
                    true,
                )),
                Mode::QuickPrompt(QuickPrompt::new(SessionId(1), "one".to_string())),
            ];
            let mut prompt_form = SessionForm::new(
                ProjectId(1),
                vec![form::ToolChoice {
                    id: ToolId::ClaudeCode,
                    display_name: "Claude Code",
                }],
                "session-1".to_string(),
                true,
            );
            prompt_form.focus = form::FormFocus::Prompt;
            let modes = modes.into_iter().chain([Mode::NewSession(prompt_form)]);
            let big = "é".repeat(1 << 20);
            for mode in modes {
                let mut rig = Rig::new();
                rig.seed(&[working(1, "one"), (2, "two", SessionStatus::Exited)]);
                rig.app.mode = mode.clone();
                for code in codes {
                    for modifier in modifiers {
                        rig.app.mode = mode.clone();
                        rig.app
                            .handle_event(&key(code, modifier), &mut rig.services);
                        rig.app.should_quit = false;
                    }
                }
                rig.app.mode = mode.clone();
                rig.app
                    .handle_event(&Event::Paste(big.clone()), &mut rig.services);
                let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
                terminal
                    .draw(|frame| {
                        let _ = render::render(frame, &mut rig.app, &rig.services);
                    })
                    .unwrap();
            }
        }
    }

    /// The form's initial prompt field and the `p` on a header (007, US2).
    mod spawn_with_prompt {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::HostFailure;
        use crate::session_host::fake::ScriptedHost;
        use crate::ui::form::FormFocus;
        use crate::ui::testing::{FakeTimer, services_full, session as seeded};
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        const TASK: &str = "fix the login bug\nthen add a test";

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
            _bin: tempfile::TempDir,
        }

        impl Rig {
            fn new() -> Self {
                Self::over(MemorySink::default(), ScriptedProbe::ok("/work/api"))
            }

            fn over(sink: MemorySink, probe: ScriptedProbe) -> Self {
                let bin = tempfile::tempdir().unwrap();
                let claude = bin.path().join("claude");
                fs::write(&claude, "#!/bin/sh\n").unwrap();
                fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
                let host = ScriptedHost::new();
                let mut services = services_full(
                    sink.clone(),
                    probe,
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
                Self {
                    app: app_over(&["/work/api"]),
                    services,
                    sink,
                    host,
                    _bin: bin,
                }
            }

            fn press(&mut self, code: KeyCode) {
                self.app
                    .handle_event(&key(code, KeyModifiers::NONE), &mut self.services);
            }

            fn type_text(&mut self, text: &str) {
                type_chars(&mut self.app, &mut self.services, text);
            }

            /// Types `text`, with `Ctrl+J` for every line break.
            fn type_lines(&mut self, text: &str) {
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 {
                        self.app.handle_event(
                            &key(KeyCode::Char('j'), KeyModifiers::CONTROL),
                            &mut self.services,
                        );
                    }
                    self.type_text(line);
                }
            }

            fn form(&self) -> &SessionForm {
                match &self.app.mode {
                    Mode::NewSession(form) => form,
                    other => panic!("not the form: {other:?}"),
                }
            }

            fn held(&self, id: u64) -> Option<String> {
                self.app
                    .sessions
                    .get(SessionId(id))
                    .and_then(|session| session.pending_prompt.as_ref())
                    .map(|prompt| prompt.as_str().to_string())
            }

            fn typed(&self) -> Option<String> {
                self.form()
                    .prompt
                    .submission()
                    .map(|prompt| prompt.as_str().to_string())
            }
        }

        #[test]
        fn p_on_header_opens_form_focused_on_prompt() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('p'));

            let form = rig.form();
            assert_eq!(form.project, ProjectId(1));
            assert_eq!(form.focus, FormFocus::Prompt);
            assert_eq!(form.name.text, "session-1");
            assert!(form.prompt.is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());

            // Typing goes to the prompt, not the name; Ctrl+J breaks a line there.
            rig.type_lines("a\nb");
            assert_eq!(rig.typed().as_deref(), Some("a\nb"));
            assert_eq!(rig.form().name.text, "session-1");
        }

        #[test]
        fn n_keeps_focus_on_name() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.form().focus, FormFocus::Name);
            assert!(rig.form().prompt.is_empty());
        }

        #[test]
        fn create_with_prompt_holds_it_in_creation_save() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('p'));
            rig.type_lines(TASK);
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.held(1).as_deref(), Some(TASK));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Starting);

            // One save adds the session and holds the prompt; nothing is sent.
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].sessions.len(), 1);
            assert_eq!(saved[0].sessions[0].pending_prompt.as_deref(), Some(TASK));
            assert_eq!(saved[0].sessions[0].status, "starting");
            assert!(rig.host.sent().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn create_without_prompt_sends_nothing() {
            for open in ['n', 'p'] {
                let mut rig = Rig::new();
                rig.press(KeyCode::Char(open));
                // Spaces and line breaks alone are no prompt.
                if open == 'p' {
                    rig.type_lines("  \n ");
                }
                rig.press(KeyCode::Enter);

                assert_eq!(rig.held(1), None, "{open}");
                let saved = rig.sink.saved();
                assert_eq!(saved.len(), 1, "{open}");
                assert_eq!(saved[0].sessions[0].pending_prompt, None, "{open}");
                assert!(rig.host.sent().is_empty(), "{open}");
            }
        }

        #[test]
        fn failed_creation_keeps_prompt_and_holds_nothing() {
            // The host cannot start the agent.
            let mut rig = Rig::new();
            rig.host.push_create(Err(HostFailure {
                what: "start the agent in the session host".to_string(),
                detail: "create failed".to_string(),
            }));
            rig.press(KeyCode::Char('p'));
            rig.type_lines(TASK);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.typed().as_deref(), Some(TASK));
            assert_eq!(rig.form().focus, FormFocus::Prompt);
            assert!(rig.app.sessions.sessions.is_empty());
            assert!(rig.sink.saved().is_empty());
            for line in &rig.form().errors {
                assert!(!line.contains("fix the login bug"), "{line}");
            }

            // The same form, confirmed again, now holds it.
            rig.press(KeyCode::Enter);
            assert_eq!(rig.held(1).as_deref(), Some(TASK));

            // A save that fails ends the agent again, and holds nothing.
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.press(KeyCode::Char('p'));
            rig.type_lines(TASK);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.typed().as_deref(), Some(TASK));
            assert!(rig.app.sessions.sessions.is_empty());

            // A name that is refused keeps it too.
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('p'));
            rig.type_lines(TASK);
            rig.press(KeyCode::BackTab);
            for _ in 0..9 {
                rig.press(KeyCode::Backspace);
            }
            rig.press(KeyCode::Enter);
            assert_eq!(rig.form().errors.len(), 1);
            assert_eq!(rig.typed().as_deref(), Some(TASK));
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn p_on_header_refused_at_limit() {
            let mut rig = Rig::new();
            let rows: Vec<_> = (1..=10)
                .map(|id| seeded(id, 1, &format!("s{id}"), SessionStatus::Working))
                .collect();
            rig.app.sessions = rows
                .into_iter()
                .fold(SessionList::default(), |list, row| list.with_added(row));
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Char('p'));

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices.len(), 1);
            assert!(rig.app.notices[0].lines[0].starts_with("Cannot create a session: 10 of 10"));
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn p_on_header_missing_dir_opens_no_form() {
            let mut probe = ScriptedProbe::ok("/work/api");
            probe.metadata_is_dir = Ok(false);
            let mut rig = Rig::over(MemorySink::default(), probe);
            rig.press(KeyCode::Char('p'));

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert_eq!(
                rig.app.notices[0].lines,
                [project_missing_line("api", "/work/api")]
            );
            assert!(rig.app.missing.contains(&ProjectId(1)));
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn p_on_header_without_tool_shows_no_tool_text() {
            let mut rig = Rig::new();
            rig.services.tools = ToolLookup::for_sessions(Some(OsString::from("/nonexistent")));
            rig.press(KeyCode::Char('p'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices.len(), 1);
        }

        #[test]
        fn ctrl_c_in_input_and_form_quits_writing_nothing() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('p'));
            rig.type_lines(TASK);
            rig.app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut rig.services,
            );
            assert!(rig.app.should_quit);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.host.calls().is_empty());
        }
    }

    /// Isolated workspaces in the new-session form, the confirm sequence, and the automatic
    /// removal of an untouched workspace (004, US1).
    mod isolation {
        use super::*;

        use crate::process::{GroupSignal, RecordingSignals};
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{DEFAULT_PID, HostCall, ScriptedHost, listing, unknown};
        use crate::sessions::{Location, ToolId};
        use crate::ui::testing::{FakeTimer, services_full, sessions};
        use crate::workspace::fake::{ScriptedWorkspaces, WorkspaceCall};
        use crate::workspace::{
            CreateStep, Inspection, Ledger, ObjectId, Remaining, RemovalReport, RollbackReport,
            Unavailable,
        };
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        const SECOND: Duration = Duration::from_secs(1);

        fn base() -> ObjectId {
            ObjectId::parse(&"a".repeat(40)).unwrap()
        }

        fn moved() -> ObjectId {
            ObjectId::parse(&"b".repeat(40)).unwrap()
        }

        fn available() -> Availability {
            Availability::Available { base: base() }
        }

        fn plan(name: &str) -> CreatePlan {
            CreatePlan {
                project: PathBuf::from("/work/api"),
                name: name.to_string(),
            }
        }

        /// What `create` answers for `name`: the workspace and its ledger.
        fn made(name: &str) -> (Workspace, Ledger) {
            let mut ledger = Ledger::for_plan(&plan(name));
            ledger.root_created = true;
            ledger.target_existed = false;
            ledger.branch_created = true;
            ledger.worktree_added = true;
            let workspace = Workspace {
                path: PathBuf::from(format!("/work/api-oxherd/{name}")),
                branch: format!("oxherd/{name}"),
                base: base(),
                removed: false,
            };
            (workspace, ledger)
        }

        fn create_error(what: &str, detail: Option<&str>, rollback: RollbackReport) -> CreateError {
            CreateError {
                step: CreateStep::Worktree,
                what: what.to_string(),
                detail: detail.map(str::to_string),
                ledger: Box::new(Ledger::for_plan(&plan("session-1"))),
                rollback,
            }
        }

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
            signals: RecordingSignals,
            workspaces: ScriptedWorkspaces,
            _bin: tempfile::TempDir,
        }

        impl Rig {
            /// Project `/work/api` with isolation available and a workspace to create.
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
                let workspaces = ScriptedWorkspaces::new()
                    .with_availability(vec![available()])
                    .with_create(vec![Ok(made("session-1"))]);
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    signals.clone(),
                    FakeTimer::default(),
                );
                services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
                services.workspaces = Box::new(workspaces.clone());
                Self {
                    app: app_over(&["/work/api"]),
                    services,
                    sink,
                    host,
                    signals,
                    workspaces,
                    _bin: bin,
                }
            }

            fn press(&mut self, code: KeyCode) {
                self.app
                    .handle_event(&key(code, KeyModifiers::NONE), &mut self.services);
            }

            fn open_form(&mut self) {
                self.press(KeyCode::Char('n'));
                assert!(matches!(self.app.mode, Mode::NewSession(_)));
            }

            fn form(&self) -> &SessionForm {
                match &self.app.mode {
                    Mode::NewSession(form) => form,
                    other => panic!("not the form: {other:?}"),
                }
            }

            fn form_mut(&mut self) -> &mut SessionForm {
                match &mut self.app.mode {
                    Mode::NewSession(form) => form,
                    other => panic!("not the form: {other:?}"),
                }
            }

            fn creates(&self) -> usize {
                self.workspaces
                    .calls()
                    .iter()
                    .filter(|call| matches!(call, WorkspaceCall::Create(_)))
                    .count()
            }

            fn rollbacks(&self) -> Vec<Ledger> {
                self.workspaces
                    .calls()
                    .into_iter()
                    .filter_map(|call| match call {
                        WorkspaceCall::Rollback(ledger) => Some(ledger),
                        _ => None,
                    })
                    .collect()
            }
        }

        const REMOVED_AGAIN: &str = " The isolated workspace was removed again.";

        // ---- the form ----

        #[test]
        fn n_runs_the_live_check_once_and_opens_the_form_with_the_switch_on() {
            let mut rig = Rig::new();
            rig.workspaces = rig.workspaces.clone().with_has_uncommitted(vec![Ok(true)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            let form = rig.form();
            assert!(form.isolated);
            assert_eq!(
                form.isolation,
                FormIsolation::Available {
                    base: base(),
                    uncommitted: Some(true)
                }
            );
            assert_eq!(
                rig.workspaces.calls(),
                [
                    WorkspaceCall::Availability(PathBuf::from("/work/api")),
                    WorkspaceCall::HasUncommitted(PathBuf::from("/work/api")),
                ]
            );
        }

        #[test]
        fn an_unavailable_project_opens_the_form_with_the_switch_off_and_no_change_check() {
            let mut rig = Rig::new();
            rig.workspaces = ScriptedWorkspaces::new()
                .with_availability(vec![Availability::Unavailable(Unavailable::NoCommits)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            assert!(!rig.form().isolated);
            assert_eq!(
                rig.form().isolation,
                FormIsolation::Unavailable(Unavailable::NoCommits)
            );
            assert_eq!(
                rig.workspaces.calls(),
                [WorkspaceCall::Availability(PathBuf::from("/work/api"))]
            );
        }

        #[test]
        fn a_failed_change_check_shows_no_note_and_does_not_block_the_form() {
            let mut rig = Rig::new();
            rig.workspaces = rig
                .workspaces
                .clone()
                .with_has_uncommitted(vec![Err("fatal: index file corrupt".to_string())]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            assert!(rig.form().isolated);
            assert_eq!(
                rig.form().isolation,
                FormIsolation::Available {
                    base: base(),
                    uncommitted: None
                }
            );
        }

        // ---- the confirm sequence ----

        #[test]
        fn confirm_with_the_switch_on_creates_the_workspace_once_and_starts_the_agent_in_it() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(rig.creates(), 1);
            assert!(
                rig.workspaces
                    .calls()
                    .contains(&WorkspaceCall::Create(plan("session-1")))
            );
            let requests = rig.host.create_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].dir, PathBuf::from("/work/api-oxherd/session-1"));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert!(rig.app.unobserved.contains(&SessionId(1)));
            assert!(rig.rollbacks().is_empty());
        }

        #[test]
        fn the_record_is_saved_isolated_with_its_workspace_before_the_session_is_shown() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Enter);

            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            let session = &saved[0].sessions[0];
            assert!(session.isolated);
            let stored = session.workspace.as_ref().unwrap();
            let (workspace, _) = made("session-1");
            assert_eq!(stored.path, workspace.path.to_string_lossy());
            assert_eq!(stored.branch, "oxherd/session-1");
            assert_eq!(stored.base, base().as_str());
            assert!(!stored.removed);
            assert_eq!(session.tool, ToolId::ClaudeCode.as_str());
            let shown = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(shown.location(), Location::Branch("oxherd/session-1"));
        }

        #[test]
        fn the_project_directory_is_never_touched_by_the_confirm() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Enter);
            // Only the gateway sees the project: no probe-side change, no host start there.
            assert!(
                rig.host
                    .create_requests()
                    .iter()
                    .all(|request| request.dir != Path::new("/work/api"))
            );
        }

        #[test]
        fn confirm_with_the_switch_off_starts_in_the_project_dir_without_a_gateway_create() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Tab);
            assert_eq!(rig.form().focus, crate::ui::form::FormFocus::Isolated);
            rig.press(KeyCode::Char(' '));
            assert!(!rig.form().isolated);
            rig.press(KeyCode::Enter);

            assert_eq!(rig.creates(), 0);
            assert_eq!(
                rig.host.create_requests()[0].dir,
                PathBuf::from("/work/api")
            );
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert!(!session.isolated);
            assert!(session.workspace.is_none());
            assert!(rig.app.unobserved.is_empty());
        }

        #[test]
        fn a_limit_reached_before_confirm_makes_no_gateway_create() {
            let mut rig = Rig::new();
            let rows: Vec<_> = (1..=9)
                .map(|id| (id, 1, format!("s{id}"), SessionStatus::Working))
                .collect();
            let rows: Vec<_> = rows
                .iter()
                .map(|(id, project, name, status)| (*id, *project, name.as_str(), *status))
                .collect();
            rig.app.sessions = sessions(&rows);
            rig.open_form();
            rig.app.sessions = rig.app.sessions.with_added(crate::ui::testing::session(
                10,
                1,
                "late",
                SessionStatus::Working,
            ));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.creates(), 0);
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn a_name_that_is_refused_makes_no_gateway_create() {
            let mut rig = Rig::new();
            rig.open_form();
            for _ in 0..9 {
                rig.press(KeyCode::Backspace);
            }
            rig.press(KeyCode::Enter);
            assert_eq!(rig.form().errors.len(), 1);
            assert_eq!(rig.creates(), 0);
        }

        fn failing_create(rig: &mut Rig, error: CreateError) {
            rig.workspaces = ScriptedWorkspaces::new()
                .with_availability(vec![available(), available()])
                .with_create(vec![Err(error)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
        }

        fn failure(rig: &Rig) -> &CreateFailure {
            match &rig.app.mode {
                Mode::CreateFailed(failure) => failure,
                other => panic!("not the creation-failure dialog: {other:?}"),
            }
        }

        fn disk_full() -> CreateError {
            create_error(
                "the worktree /work/api-oxherd/session-1 could not be created",
                Some("fatal: could not write: No space left on device"),
                RollbackReport::default(),
            )
        }

        /// `p` on the header, the task typed, and Enter: the workspace creation fails.
        fn fail_with_prompt(rig: &mut Rig) {
            failing_create(rig, disk_full());
            rig.press(KeyCode::Char('p'));
            type_chars(&mut rig.app, &mut rig.services, "fix the login bug");
            rig.press(KeyCode::Enter);
            assert_eq!(
                failure(rig)
                    .form
                    .prompt
                    .submission()
                    .map(|p| p.as_str().to_string())
                    .as_deref(),
                Some("fix the login bug")
            );
        }

        #[test]
        fn recovery_choices_keep_prompt() {
            // `n Different name`: the form again, with the prompt as typed.
            let mut rig = Rig::new();
            fail_with_prompt(&mut rig);
            rig.press(KeyCode::Char('n'));
            assert_eq!(
                rig.form()
                    .prompt
                    .submission()
                    .map(|prompt| prompt.as_str().to_string())
                    .as_deref(),
                Some("fix the login bug")
            );
            assert!(rig.sink.saved().is_empty());

            // `p Run in project directory`: the session is created and holds it.
            let mut rig = Rig::new();
            fail_with_prompt(&mut rig);
            rig.press(KeyCode::Char('p'));
            assert_eq!(rig.app.mode, Mode::Browse);
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(
                session
                    .pending_prompt
                    .as_ref()
                    .map(|prompt| prompt.as_str()),
                Some("fix the login bug")
            );
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert_eq!(
                saved[0].sessions[0].pending_prompt.as_deref(),
                Some("fix the login bug")
            );
        }

        #[test]
        fn a_workspace_that_cannot_be_created_closes_the_form_into_the_dialog() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.open_form();
            rig.press(KeyCode::Enter);

            let failure = failure(&rig);
            assert_eq!(failure.name, "session-1");
            assert_eq!(
                failure.what,
                "the worktree /work/api-oxherd/session-1 could not be created"
            );
            assert_eq!(
                failure.detail.as_deref(),
                Some("fatal: could not write: No space left on device")
            );
            assert!(failure.leftovers.is_clean());
            assert!(failure.form.isolated);
            assert_eq!(
                failure.lines(),
                [
                    "Could not create an isolated workspace for \"session-1\": the worktree /work/api-oxherd/session-1 could not be created. Nothing was created and the repository is unchanged.",
                    "fatal: could not write: No space left on device",
                ]
            );
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.sessions.sessions.is_empty());
        }

        #[test]
        fn a_collision_has_no_os_line() {
            let mut rig = Rig::new();
            failing_create(
                &mut rig,
                create_error(
                    "branch oxherd/Session-1 already exists",
                    None,
                    RollbackReport::default(),
                ),
            );
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(
                failure(&rig).lines(),
                [
                    "Could not create an isolated workspace for \"session-1\": branch oxherd/Session-1 already exists. Nothing was created and the repository is unchanged."
                ]
            );
        }

        #[test]
        fn a_creation_whose_undo_failed_selects_the_rollback_summary() {
            let mut rig = Rig::new();
            let rollback = RollbackReport {
                remaining: vec![
                    Remaining::Folder {
                        path: PathBuf::from("/work/api-oxherd/session-1"),
                        detail: "Permission denied (os error 13)".to_string(),
                    },
                    Remaining::Branch {
                        name: "oxherd/session-1".to_string(),
                        checked_out_at: Some(PathBuf::from("/work/api-oxherd/session-1")),
                        detail: "error: cannot delete branch".to_string(),
                    },
                ],
            };
            failing_create(
                &mut rig,
                create_error(
                    "the worktree /work/api-oxherd/session-1 could not be created",
                    Some("fatal: boom"),
                    rollback.clone(),
                ),
            );
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(failure(&rig).leftovers, rollback);
            assert_eq!(
                failure(&rig).lines(),
                [
                    "Could not create an isolated workspace for \"session-1\": the worktree /work/api-oxherd/session-1 could not be created. Undoing the attempt also failed; these remain: folder /work/api-oxherd/session-1, branch oxherd/session-1 (checked out at /work/api-oxherd/session-1). Remove them yourself, or press n or p to continue without them.",
                    "Permission denied (os error 13)",
                    "error: cannot delete branch",
                ]
            );
        }

        #[test]
        fn reopening_after_a_failure_keeps_the_switch_the_user_set_not_the_default() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.app.settings.default_isolation = false;
            rig.open_form();
            assert!(!rig.form().isolated);
            rig.press(KeyCode::Tab);
            rig.press(KeyCode::Char(' '));
            assert!(rig.form().isolated);
            rig.press(KeyCode::Enter);
            assert!(matches!(rig.app.mode, Mode::CreateFailed(_)));

            rig.press(KeyCode::Char('n'));

            assert!(rig.form().isolated);
            assert!(!rig.app.settings.default_isolation);
        }

        #[test]
        fn n_reopens_the_form_with_the_same_choices_and_runs_the_checks_again() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.workspaces = rig
                .workspaces
                .clone()
                .with_has_uncommitted(vec![Ok(false), Ok(true)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            for _ in 0..2 {
                rig.press(KeyCode::Backspace);
            }
            rig.press(KeyCode::Char('x'));
            rig.press(KeyCode::Enter);
            let tool = failure(&rig).form.tool;
            let name = failure(&rig).form.name.text.clone();
            assert_eq!(name, "sessionx");

            rig.press(KeyCode::Char('n'));

            let form = rig.form();
            assert_eq!(form.name.text, name);
            assert_eq!(form.tool, tool);
            assert!(form.isolated);
            assert_eq!(form.focus, crate::ui::form::FormFocus::Name);
            assert!(form.errors.is_empty());
            assert_eq!(
                form.isolation,
                FormIsolation::Available {
                    base: base(),
                    uncommitted: Some(true)
                }
            );
            let calls = rig.workspaces.calls();
            assert_eq!(
                calls[calls.len() - 2..],
                [
                    WorkspaceCall::Availability(PathBuf::from("/work/api")),
                    WorkspaceCall::HasUncommitted(PathBuf::from("/work/api")),
                ]
            );
            assert_eq!(rig.creates(), 1);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn n_keeps_the_switch_off_when_it_was_turned_off_and_forces_it_off_when_unavailable() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.open_form();
            rig.press(KeyCode::Enter);
            // The project stopped qualifying while the dialog was open.
            rig.workspaces = ScriptedWorkspaces::new()
                .with_availability(vec![Availability::Unavailable(Unavailable::NoCommits)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.press(KeyCode::Char('n'));

            assert!(!rig.form().isolated);
            assert_eq!(
                rig.form().isolation,
                FormIsolation::Unavailable(Unavailable::NoCommits)
            );
            assert_eq!(
                rig.workspaces.calls(),
                [WorkspaceCall::Availability(PathBuf::from("/work/api"))]
            );
        }

        #[test]
        fn p_creates_a_session_in_the_project_directory_with_the_same_name_and_tool() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.open_form();
            rig.press(KeyCode::Enter);
            rig.press(KeyCode::Char('p'));

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.creates(), 1, "no second workspace create");
            let session = &rig.app.sessions.sessions[0];
            assert_eq!(session.name, "session-1");
            assert_eq!(session.tool, ToolId::ClaudeCode);
            assert!(!session.isolated);
            assert_eq!(session.workspace, None);
            assert_eq!(rig.app.selected, Some(Selected::Session(session.id)));
            assert!(rig.app.unobserved.is_empty());
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn a_p_that_fails_reopens_the_form_with_the_switch_off_and_the_003_lines() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.host.push_create(Err(HostFailure {
                what: "start the agent in the session host".to_string(),
                detail: "create failed".to_string(),
            }));
            rig.open_form();
            rig.press(KeyCode::Enter);
            rig.press(KeyCode::Char('p'));

            let form = rig.form();
            assert!(!form.isolated);
            assert_eq!(form.name.text, "session-1");
            assert_eq!(form.errors.len(), 2, "{:?}", form.errors);
            assert!(form.errors[0].starts_with(
                "Could not create session \"session-1\": the session host could not start the agent."
            ));
            assert!(!form.errors[0].contains("isolated workspace"));
            assert_eq!(rig.creates(), 1);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn enter_esc_and_every_other_key_cancel_and_write_nothing() {
            for code in [
                KeyCode::Enter,
                KeyCode::Esc,
                KeyCode::Char('x'),
                KeyCode::Char('N'),
                KeyCode::Char('P'),
                KeyCode::Char('y'),
                KeyCode::Tab,
            ] {
                let mut rig = Rig::new();
                failing_create(&mut rig, disk_full());
                rig.open_form();
                rig.press(KeyCode::Enter);
                rig.press(code);

                assert_eq!(rig.app.mode, Mode::Browse, "{code:?}");
                assert_eq!(rig.creates(), 1, "{code:?}");
                assert!(rig.host.calls().is_empty(), "{code:?}");
                assert!(rig.sink.saved().is_empty(), "{code:?}");
                assert!(rig.app.sessions.sessions.is_empty(), "{code:?}");
            }
        }

        #[test]
        fn a_modified_n_or_p_cancels() {
            for code in ['n', 'p'] {
                let mut rig = Rig::new();
                failing_create(&mut rig, disk_full());
                rig.open_form();
                rig.press(KeyCode::Enter);
                rig.app.handle_event(
                    &key(KeyCode::Char(code), KeyModifiers::CONTROL),
                    &mut rig.services,
                );
                assert_eq!(rig.app.mode, Mode::Browse, "{code}");
                assert!(rig.sink.saved().is_empty());
            }
        }

        #[test]
        fn ctrl_c_quits_from_the_dialog() {
            let mut rig = Rig::new();
            failing_create(&mut rig, disk_full());
            rig.open_form();
            rig.press(KeyCode::Enter);
            rig.app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut rig.services,
            );
            assert!(rig.app.should_quit);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_host_that_refuses_to_create_rolls_the_workspace_back_and_says_so() {
            let mut rig = Rig::new();
            rig.host.push_create(Err(HostFailure {
                what: "start the agent in the session host".to_string(),
                detail: "create failed".to_string(),
            }));
            rig.open_form();
            rig.press(KeyCode::Enter);

            let errors = &rig.form().errors;
            assert_eq!(errors.len(), 2, "{errors:?}");
            assert!(errors[0].starts_with(
                "Could not create session \"session-1\": the session host could not start the agent."
            ));
            assert!(errors[0].ends_with(REMOVED_AGAIN), "{}", errors[0]);
            assert_eq!(errors[1], "create failed");
            assert_eq!(rig.rollbacks(), [made("session-1").1]);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.sessions.sessions.is_empty());
            assert!(rig.app.unobserved.is_empty());
        }

        #[test]
        fn a_host_that_cannot_be_asked_rolls_the_workspace_back() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("timed out after 2s")]);
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert!(rig.form().errors[0].ends_with(REMOVED_AGAIN));
            assert_eq!(rig.rollbacks().len(), 1);
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
        }

        #[test]
        fn a_failed_save_ends_the_agent_then_rolls_the_workspace_back() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert_eq!(rig.signals.calls(), [(DEFAULT_PID, GroupSignal::Kill)]);
            let errors = &rig.form().errors;
            assert_eq!(errors.len(), 2, "{errors:?}");
            assert_eq!(
                errors[0],
                format!(
                    "Could not create session \"session-1\": saved state could not be written to /s/oxherd/state.json. Nothing was created and no agent is left running. Free disk space or fix permissions on /s/oxherd, then press Enter again.{REMOVED_AGAIN}"
                )
            );
            assert_eq!(errors[1], "disk full");
            assert_eq!(rig.rollbacks().len(), 1);
            assert!(rig.app.sessions.sessions.is_empty());
        }

        #[test]
        fn a_rollback_that_leaves_something_says_what_remains() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            rig.workspaces = rig.workspaces.clone().with_rollback(vec![RollbackReport {
                remaining: vec![Remaining::Branch {
                    name: "oxherd/session-1".to_string(),
                    checked_out_at: None,
                    detail: "error: cannot delete".to_string(),
                }],
            }]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            rig.press(KeyCode::Enter);

            let errors = &rig.form().errors;
            assert!(
                errors[0].ends_with(
                    " The isolated workspace could not be removed again; these remain: branch oxherd/session-1. Remove them yourself."
                ),
                "{}",
                errors[0]
            );
            assert_eq!(errors.last().unwrap(), "error: cannot delete");
        }

        #[test]
        fn an_agent_that_could_not_be_ended_keeps_its_workspace() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            rig.signals
                .push_result(Err(io::Error::other("Operation not permitted")));
            rig.open_form();
            rig.press(KeyCode::Enter);

            assert!(rig.rollbacks().is_empty());
            let errors = &rig.form().errors;
            assert!(
                errors[0].ends_with(
                    " Its isolated workspace /work/api-oxherd/session-1 was left in place."
                ),
                "{}",
                errors[0]
            );
        }

        // ---- automatic removal ----

        fn untouched() -> Inspection {
            Inspection::Present {
                changed: 0,
                unmerged: 0,
                branch_tip: Some(base()),
                head: base(),
            }
        }

        /// An app with one isolated Working session `fix` (id 1) that was created in this run and
        /// has not been seen running; the first poll is due at one second.
        fn auto_rig() -> Rig {
            let mut rig = Rig::new();
            let (workspace, _) = made("fix");
            let mut app = app_over(&["/work/api"]);
            app.sessions = sessions(&[(1, 1, "fix", SessionStatus::Working)]);
            app.sessions.sessions[0].isolated = true;
            app.sessions.sessions[0].workspace = Some(workspace);
            app.unobserved.insert(SessionId(1));
            app.next_poll = Some(SECOND);
            rig.app = app;
            rig
        }

        fn poll(rig: &mut Rig, at: Duration) {
            rig.app.tick(at, &mut rig.services);
        }

        fn removed_calls(rig: &Rig) -> Vec<(bool, PathBuf)> {
            rig.workspaces
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    WorkspaceCall::Remove {
                        workspace, force, ..
                    } => Some((force, workspace.path)),
                    _ => None,
                })
                .collect()
        }

        fn inspected(rig: &Rig) -> usize {
            rig.workspaces
                .calls()
                .iter()
                .filter(|call| matches!(call, WorkspaceCall::Inspect { .. }))
                .count()
        }

        #[test]
        fn an_untouched_workspace_is_removed_when_the_agent_ended_before_it_was_seen() {
            let mut rig = auto_rig();
            rig.workspaces = rig.workspaces.clone().with_inspect(vec![untouched()]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.host.script_liveness([listing(&[])]);

            poll(&mut rig, SECOND);

            assert_eq!(
                removed_calls(&rig),
                [(false, PathBuf::from("/work/api-oxherd/fix"))]
            );
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Exited);
            assert_eq!(session.location(), Location::Removed);
            assert!(rig.app.notices.is_empty());
            assert!(rig.app.unobserved.is_empty());
            // One write carries the status and the removed flag.
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            let stored = &saved[0].sessions[0];
            assert_eq!(stored.status, "exited");
            assert!(stored.workspace.as_ref().unwrap().removed);
        }

        #[test]
        fn a_workspace_the_agent_touched_is_kept_whichever_way_it_was_touched() {
            let touched = [
                Inspection::Present {
                    changed: 2,
                    unmerged: 0,
                    branch_tip: Some(base()),
                    head: base(),
                },
                Inspection::Present {
                    changed: 0,
                    unmerged: 1,
                    branch_tip: Some(moved()),
                    head: moved(),
                },
                Inspection::Present {
                    changed: 0,
                    unmerged: 1,
                    branch_tip: Some(base()),
                    head: moved(),
                },
                Inspection::Present {
                    changed: 0,
                    unmerged: 0,
                    branch_tip: None,
                    head: base(),
                },
                Inspection::FolderGone {
                    branch_tip: Some(base()),
                    unmerged: 0,
                    registered: false,
                },
                Inspection::Unverified {
                    detail: "git blew up".to_string(),
                },
            ];
            for inspection in touched {
                let mut rig = auto_rig();
                rig.workspaces = rig
                    .workspaces
                    .clone()
                    .with_inspect(vec![inspection.clone()]);
                rig.services.workspaces = Box::new(rig.workspaces.clone());
                rig.host.script_liveness([listing(&[])]);

                poll(&mut rig, SECOND);

                assert!(removed_calls(&rig).is_empty(), "{inspection:?}");
                let session = rig.app.sessions.get(SessionId(1)).unwrap();
                assert_eq!(session.status, SessionStatus::Exited, "{inspection:?}");
                assert_eq!(
                    session.location(),
                    Location::Branch("oxherd/fix"),
                    "{inspection:?}"
                );
                assert!(rig.app.notices.is_empty(), "{inspection:?}");
            }
        }

        #[test]
        fn a_listing_that_could_not_be_had_postpones_the_decision() {
            let mut rig = auto_rig();
            rig.workspaces = rig.workspaces.clone().with_inspect(vec![untouched()]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.host
                .script_liveness([unknown("timed out"), listing(&[])]);

            poll(&mut rig, SECOND);
            assert_eq!(inspected(&rig), 0);
            assert!(rig.app.unobserved.contains(&SessionId(1)));
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().status,
                SessionStatus::Working
            );

            poll(&mut rig, SECOND * 2);
            assert_eq!(removed_calls(&rig).len(), 1);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().location(),
                Location::Removed
            );
        }

        #[test]
        fn a_session_shown_alive_first_is_never_removed_automatically() {
            let mut rig = auto_rig();
            rig.workspaces = rig.workspaces.clone().with_inspect(vec![untouched()]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.host
                .script_liveness([listing(&[(1, 7, false)]), listing(&[])]);

            poll(&mut rig, SECOND);
            assert!(rig.app.unobserved.is_empty());
            poll(&mut rig, SECOND * 2);

            assert_eq!(inspected(&rig), 0);
            assert!(removed_calls(&rig).is_empty());
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Exited);
            assert_eq!(session.location(), Location::Branch("oxherd/fix"));
        }

        #[test]
        fn a_session_found_ended_after_a_restart_is_never_removed_automatically() {
            let mut rig = auto_rig();
            rig.app.unobserved.clear();
            rig.host.script_liveness([listing(&[])]);

            poll(&mut rig, SECOND);

            assert_eq!(inspected(&rig), 0);
            assert!(removed_calls(&rig).is_empty());
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().location(),
                Location::Branch("oxherd/fix")
            );
        }

        #[test]
        fn a_session_that_is_being_stopped_was_seen_and_keeps_its_workspace() {
            let mut rig = auto_rig();
            rig.app.stopping.insert(
                SessionId(1),
                Stopping::requested(
                    SessionId(1),
                    4242,
                    Duration::ZERO,
                    &rig.services.timing,
                    StopThen::MarkExited,
                ),
            );
            rig.host.script_liveness([listing(&[])]);

            poll(&mut rig, SECOND);

            assert_eq!(inspected(&rig), 0);
            assert!(rig.app.unobserved.is_empty());
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().location(),
                Location::Branch("oxherd/fix")
            );
        }

        #[test]
        fn a_removal_that_fails_keeps_the_branch_on_the_row_and_says_what_remains() {
            let mut rig = auto_rig();
            rig.workspaces = rig
                .workspaces
                .clone()
                .with_inspect(vec![untouched()])
                .with_remove(vec![RemovalReport {
                    remaining: vec![Remaining::Folder {
                        path: PathBuf::from("/work/api-oxherd/fix"),
                        detail: "fatal: cannot remove".to_string(),
                    }],
                    ..RemovalReport::default()
                }]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.host.script_liveness([listing(&[])]);

            poll(&mut rig, SECOND);

            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Exited);
            assert_eq!(session.location(), Location::Branch("oxherd/fix"));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert_eq!(
                rig.app.notices[0].lines,
                [
                    "The agent in \"fix\" ended before it changed anything, but its workspace could not be removed. Still on disk: folder /work/api-oxherd/fix. The session is Exited; press X to delete it.",
                    "fatal: cannot remove",
                ]
            );
            let stored = &rig.sink.saved()[0].sessions[0];
            assert!(!stored.workspace.as_ref().unwrap().removed);
        }

        #[test]
        fn the_unobserved_set_is_never_saved() {
            let mut rig = auto_rig();
            rig.workspaces = rig.workspaces.clone().with_inspect(vec![untouched()]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.host.script_liveness([listing(&[])]);
            poll(&mut rig, SECOND);
            let json = format!("{:?}", rig.sink.saved());
            assert!(!json.contains("unobserved"));
        }

        // ---- choosing isolation, with limits (US3) ----

        const REASONS: [(Unavailable, &str); 4] = [
            (
                Unavailable::GitMissing,
                "Isolation unavailable: git was not found on the search path.",
            ),
            (
                Unavailable::NotTopFolder,
                "Isolation unavailable: /work/api is not the top folder of a git repository.",
            ),
            (
                Unavailable::NoCommits,
                "Isolation unavailable: the repository has no commits yet.",
            ),
            (
                Unavailable::NoParent,
                "Isolation unavailable: /work/api has no parent folder for the workspace folder.",
            ),
        ];

        fn unavailable_rig(reason: Unavailable) -> Rig {
            let mut rig = Rig::new();
            rig.workspaces = ScriptedWorkspaces::new()
                .with_availability(vec![Availability::Unavailable(reason)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig
        }

        /// A live session of project 1 (`/work/api`) that is isolated or shares the directory.
        fn live_session(rig: &mut Rig, isolated: bool) {
            let mut list = sessions(&[(1, 1, "other", SessionStatus::Working)]);
            if isolated {
                list.sessions[0].isolated = true;
                list.sessions[0].workspace = Some(made("other").0);
            }
            rig.app.sessions = list;
        }

        #[test]
        fn each_unavailable_reason_disables_the_switch_and_ignores_space() {
            for (reason, line) in REASONS {
                let mut rig = unavailable_rig(reason);
                rig.open_form();
                let form = rig.form();
                assert!(!form.isolated, "{reason:?}");
                assert!(!form.isolation_enabled(), "{reason:?}");
                assert_eq!(form.isolation, FormIsolation::Unavailable(reason));
                assert_eq!(reason.reason_line(Path::new("/work/api")), line);
                for _ in 0..4 {
                    rig.press(KeyCode::Tab);
                    assert_ne!(rig.form().focus, form::FormFocus::Isolated);
                }
                rig.form_mut().focus = form::FormFocus::Isolated;
                rig.press(KeyCode::Char(' '));
                assert!(!rig.form().isolated);
                assert_eq!(rig.form().name.text, "session-1");
            }
        }

        #[test]
        fn the_uncommitted_note_follows_the_switch_without_a_second_check() {
            let mut rig = Rig::new();
            rig.workspaces = rig.workspaces.clone().with_has_uncommitted(vec![Ok(true)]);
            rig.services.workspaces = Box::new(rig.workspaces.clone());
            rig.open_form();
            let uncommitted = |rig: &Rig| {
                matches!(
                    rig.form().isolation,
                    FormIsolation::Available {
                        uncommitted: Some(true),
                        ..
                    }
                )
            };
            assert!(rig.form().isolated && uncommitted(&rig));
            rig.press(KeyCode::Tab);
            rig.press(KeyCode::Char(' '));
            assert!(!rig.form().isolated);
            rig.press(KeyCode::Char(' '));
            assert!(rig.form().isolated);
            assert!(uncommitted(&rig));
            let checks = rig
                .workspaces
                .calls()
                .iter()
                .filter(|call| matches!(call, WorkspaceCall::HasUncommitted(_)))
                .count();
            assert_eq!(checks, 1);
        }

        #[test]
        fn the_shared_files_warning_needs_a_live_session_in_the_project_directory() {
            // An isolated live session does not share files with a new one.
            let mut rig = Rig::new();
            live_session(&mut rig, true);
            rig.open_form();
            assert!(!rig.form().shared_warning);

            // A live session in the project directory does.
            let mut rig = Rig::new();
            live_session(&mut rig, false);
            rig.open_form();
            assert!(rig.form().shared_warning);
            assert!(rig.form().isolated);
        }

        #[test]
        fn the_warning_is_kept_when_isolation_is_unavailable() {
            let mut rig = unavailable_rig(Unavailable::NoCommits);
            live_session(&mut rig, false);
            rig.open_form();
            assert!(rig.form().shared_warning);
        }

        #[test]
        fn confirm_with_the_switch_off_makes_no_create_call_and_starts_the_003_session() {
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Tab);
            rig.press(KeyCode::Char(' '));
            assert!(!rig.form().isolated);
            rig.press(KeyCode::Enter);

            assert_eq!(rig.creates(), 0);
            assert!(rig.rollbacks().is_empty());
            let requests = rig.host.create_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].dir, PathBuf::from("/work/api"));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert!(!session.isolated);
            assert_eq!(session.location(), Location::ProjectDir);
            assert!(rig.sink.saved()[0].sessions[0].workspace.is_none());
            assert!(!rig.app.unobserved.contains(&SessionId(1)));
        }

        #[test]
        fn confirm_with_the_switch_disabled_makes_no_create_call_and_starts_the_003_session() {
            for (reason, _) in REASONS {
                let mut rig = unavailable_rig(reason);
                rig.open_form();
                rig.press(KeyCode::Enter);

                assert_eq!(rig.creates(), 0, "{reason:?}");
                let requests = rig.host.create_requests();
                assert_eq!(requests.len(), 1);
                assert_eq!(requests[0].dir, PathBuf::from("/work/api"));
                assert_eq!(rig.app.mode, Mode::Browse);
                let session = rig.app.sessions.get(SessionId(1)).unwrap();
                assert_eq!(session.location(), Location::ProjectDir);
            }
        }
    }

    mod attach {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{HostCall, ScriptedHost, listing, unknown};
        use crate::ui::testing::{
            FakeTimer, RecordingScreen, ScriptedEvents, Step, services_full, sessions,
        };
        use ratatui::backend::TestBackend;

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
        }

        impl Rig {
            /// One project `/work/api` with `session-1` Working (selected) and `old` Exited.
            fn new() -> Self {
                Self::over(MemorySink::default())
            }

            fn over(sink: MemorySink) -> Self {
                let host = ScriptedHost::new();
                let services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[
                    (1, 1, "session-1", SessionStatus::Working),
                    (2, 1, "old", SessionStatus::Exited),
                ]);
                app.selected = Some(Selected::Session(SessionId(1)));
                Self {
                    app,
                    services,
                    sink,
                    host,
                }
            }

            fn press(&mut self, code: KeyCode) {
                self.app
                    .handle_event(&key(code, KeyModifiers::NONE), &mut self.services);
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            fn notice_text(&self) -> String {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }

        #[test]
        fn enter_on_a_working_row_asks_for_an_attach_and_touches_nothing_else() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(1))));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.notices.is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn enter_on_an_exited_row_opens_the_view_and_never_calls_attach() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Session(SessionId(2)));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.effect, None);
            assert!(matches!(rig.app.mode, Mode::FinalOutput(_)));
            assert!(rig.app.notices.is_empty());
            assert_eq!(
                rig.host.calls(),
                [HostCall::FinalOutput(Handle::of(SessionId(2)))]
            );
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn enter_on_a_header_or_with_nothing_selected_does_nothing() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Enter);
            rig.app.selected = None;
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.effect, None);
            assert!(rig.app.notices.is_empty());
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn enter_in_an_open_input_is_not_an_attach() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('a'));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.effect, None);
        }

        #[test]
        fn an_ended_agent_becomes_exited_with_one_write_and_the_ended_notice() {
            for ended in [listing(&[]), listing(&[(1, 7, true)]), Liveness::NoServer] {
                let mut rig = Rig::new();
                rig.app
                    .after_attach(SessionId(1), ended, true, &mut rig.services);
                assert_eq!(rig.status(1), SessionStatus::Exited);
                let saved = rig.sink.saved();
                assert_eq!(saved.len(), 1);
                assert_eq!(
                    rig.notice_text(),
                    "The agent in \"session-1\" ended. The session is now Exited; press X to delete it."
                );
                assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
                assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
                assert_eq!(rig.app.sessions, SessionList::from(&saved[0]));
            }
        }

        #[test]
        fn a_running_agent_changes_nothing_and_keeps_the_same_row_selected() {
            let mut rig = Rig::new();
            rig.app.after_attach(
                SessionId(1),
                listing(&[(1, 7, false)]),
                true,
                &mut rig.services,
            );
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.notices.is_empty());
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
        }

        #[test]
        fn an_unknown_answer_raises_the_host_query_notice_and_changes_no_status() {
            let mut rig = Rig::new();
            rig.app.after_attach(
                SessionId(1),
                unknown("no route\nto host"),
                true,
                &mut rig.services,
            );
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
            assert_eq!(rig.app.notices[0].dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(
                rig.app.notices[0].lines,
                [
                    "Could not ask the session host which agents are running. Session statuses were left unchanged. oxherd asks again every half second; if this keeps happening, quit and restart oxherd.",
                    "no route",
                    "to host",
                ]
            );
        }

        #[test]
        fn a_second_unknown_answer_replaces_the_host_query_notice() {
            let mut rig = Rig::new();
            rig.app
                .after_attach(SessionId(1), unknown("first"), true, &mut rig.services);
            rig.app
                .after_attach(SessionId(1), unknown("second"), true, &mut rig.services);
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].lines.last().unwrap(), "second");
        }

        #[test]
        fn a_failed_write_keeps_the_new_status_in_memory_and_says_so() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            rig.app
                .after_attach(SessionId(1), listing(&[]), true, &mut rig.services);
            assert_eq!(rig.status(1), SessionStatus::Exited);
            let kinds: Vec<_> = rig.app.notices.iter().map(|n| n.kind).collect();
            assert_eq!(kinds, [NoticeKind::StateWrite, NoticeKind::Session]);
            assert_eq!(
                rig.app.notices[0].lines,
                [
                    "Could not save session statuses to /s/oxherd/state.json. The new statuses are shown, but saved state was left unchanged; they are saved with the next change. Free disk space or fix permissions on /s/oxherd.",
                    "disk full",
                ]
            );
        }

        #[test]
        fn a_session_that_is_gone_or_already_exited_is_left_alone() {
            let mut rig = Rig::new();
            rig.app
                .after_attach(SessionId(2), listing(&[]), false, &mut rig.services);
            rig.app
                .after_attach(SessionId(99), listing(&[]), false, &mut rig.services);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        fn enter_then_quit() -> Vec<Step> {
            vec![
                Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)),
            ]
        }

        #[test]
        fn the_loop_suspends_attaches_resumes_clears_then_asks_the_host_once_more() {
            let mut rig = Rig::new();
            rig.app.projects = rig.app.projects.with_renamed(ProjectId(1), "api");
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(&FakeTimer::default(), enter_then_quit());
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            // Nothing happens between the suspend and the resume but the attach.
            assert_eq!(
                screen.calls_without_mouse(),
                ["suspend after 0 host calls", "resume after 1 host calls"]
            );
            assert_eq!(
                rig.host.calls(),
                [
                    HostCall::Attach {
                        handle: Handle::of(SessionId(1)),
                        hint: "Ctrl+] Detach  session-1 · api".to_string(),
                        detach: Key::default_detach(),
                    },
                    HostCall::Liveness,
                ]
            );
            assert_eq!(rig.app.effect, None);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            // The list is drawn again after the attach, before the next event is read.
            assert!(events.timeouts.len() >= 2);
        }

        #[test]
        fn the_loop_marks_an_agent_that_ended_while_attached_as_exited() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[])]);
            let mut events = ScriptedEvents::new(&FakeTimer::default(), enter_then_quit());
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &crate::ui::terminal::NoScreen,
            )
            .unwrap();

            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.sink.saved().len(), 1);
            assert!(
                rig.notice_text()
                    .starts_with("The agent in \"session-1\" ended.")
            );
        }

        #[test]
        fn the_loop_resumes_the_screen_when_the_attach_cannot_start() {
            let mut rig = Rig::new();
            rig.host.push_attach(Err(HostFailure {
                what: "attach to the session".to_string(),
                detail: "No such file or directory (os error 2)".to_string(),
            }));
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(&FakeTimer::default(), enter_then_quit());
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            assert_eq!(screen.calls_without_mouse().len(), 2);
            assert_eq!(rig.status(1), SessionStatus::Working);
        }

        #[test]
        fn a_session_removed_before_the_effect_runs_is_not_attached() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Enter);
            rig.app.sessions = rig.app.sessions.without(SessionId(1));
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(
                &FakeTimer::default(),
                [
                    Step::Timeout(Duration::from_millis(1)),
                    Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)),
                ],
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();
            assert!(screen.calls_without_mouse().is_empty());
            assert!(rig.host.calls().is_empty());
            assert_eq!(rig.app.effect, None);
        }

        // ---- the request for mouse reports (contracts/terminal-mouse.md §4) ----

        /// The mouse and suspend steps of `screen`, oldest first, without the host-call counts.
        fn steps(screen: &RecordingScreen) -> Vec<String> {
            screen
                .calls()
                .into_iter()
                .map(|call| call.split(" after ").next().unwrap().to_string())
                .collect()
        }

        fn mouse_steps(screen: &RecordingScreen) -> Vec<String> {
            steps(screen)
                .into_iter()
                .filter(|step| step.starts_with("mouse "))
                .collect()
        }

        fn output_view() -> Mode {
            Mode::FinalOutput(OutputView {
                target: OutputTarget::Session(SessionId(2)),
                name: "old".to_string(),
                content: OutputContent::Empty,
            })
        }

        #[test]
        fn wants_mouse_is_the_setting_and_not_settings_or_the_final_output() {
            let rig = Rig::new();
            let overlays = [
                Mode::Input(Prompt::add_path()),
                Mode::ConfirmRemove(ProjectId(1)),
                Mode::ConfirmStop(SessionId(1)),
                Mode::ConfirmStopUnassigned(Handle::listed("scratch")),
                Mode::ConfirmDeleteUnassigned(Handle::listed("scratch")),
                Mode::Help(HelpView::new()),
            ];
            for enabled in [true, false] {
                let mut app = rig.app.clone();
                app.settings.mouse_enabled = enabled;

                assert_eq!(app.wants_mouse(), enabled, "browse, enabled {enabled}");
                for mode in &overlays {
                    app.mode = mode.clone();
                    assert_eq!(app.wants_mouse(), enabled, "{mode:?}, enabled {enabled}");
                }
                app.mode = Mode::Settings(SettingsView::new(installed_tool_ids(&rig.services)));
                assert!(!app.wants_mouse(), "settings, enabled {enabled}");
                app.mode = output_view();
                assert!(!app.wants_mouse(), "final output, enabled {enabled}");
            }
        }

        /// Settings, back, a final output, back, an input, back, then quit: one draw before each
        /// event, so one mouse request per draw.
        fn through_the_screens() -> Vec<Step> {
            let plain = |code| Step::Event(key(code, KeyModifiers::NONE));
            vec![
                plain(KeyCode::Char('s')),
                plain(KeyCode::Esc),
                plain(KeyCode::Down),
                plain(KeyCode::Enter),
                Step::Event(key(KeyCode::Char(']'), KeyModifiers::CONTROL)),
                plain(KeyCode::Char('a')),
                plain(KeyCode::Esc),
                plain(KeyCode::Char('q')),
            ]
        }

        fn run_through_the_screens(rig: &mut Rig) -> RecordingScreen {
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(&FakeTimer::default(), through_the_screens());
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();
            screen
        }

        #[test]
        fn loop_requests_mouse_only_when_on_and_list_shown() {
            let mut rig = Rig::new();
            assert!(rig.app.settings.mouse_enabled);

            let screen = run_through_the_screens(&mut rig);

            // Draws: the list, Settings, the list, the list (moved down), the final output, the
            // list, the add input (the list stays under it), the list.
            assert_eq!(
                mouse_steps(&screen),
                [
                    "mouse on",
                    "mouse off",
                    "mouse on",
                    "mouse on",
                    "mouse off",
                    "mouse on",
                    "mouse on",
                    "mouse on",
                ]
            );
        }

        #[test]
        fn the_first_request_comes_before_the_first_draw_reads_an_event() {
            let mut rig = Rig::new();
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(
                &FakeTimer::default(),
                [Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE))],
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            assert_eq!(steps(&screen), ["mouse on"]);
        }

        #[test]
        fn mouse_off_never_requests() {
            let mut rig = Rig::new();
            rig.app.settings.mouse_enabled = false;

            let screen = run_through_the_screens(&mut rig);

            let mouse = mouse_steps(&screen);
            assert_eq!(mouse.len(), 8, "one request per draw: {mouse:?}");
            assert!(mouse.iter().all(|step| step == "mouse off"), "{mouse:?}");
        }

        #[test]
        fn attach_releases_mouse_and_rerequests_only_if_on() {
            for enabled in [true, false] {
                let mut rig = Rig::new();
                rig.app.settings.mouse_enabled = enabled;
                rig.host.script_liveness([listing(&[(1, 7, false)])]);
                let screen = RecordingScreen::over(&rig.host);
                let mut events = ScriptedEvents::new(&FakeTimer::default(), enter_then_quit());
                let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

                run_with_screen(
                    &mut rig.app,
                    &mut rig.services,
                    &mut events,
                    &mut terminal,
                    &screen,
                )
                .unwrap();

                // The loop asks before the first draw, never between `suspend` and `resume`
                // (the real screen releases the mouse inside `suspend`), and asks again after
                // `resume` only when the setting is on.
                let request = if enabled { "mouse on" } else { "mouse off" };
                assert_eq!(
                    steps(&screen),
                    [request, "suspend", "resume", request],
                    "enabled {enabled}"
                );
                let mouse = mouse_steps(&screen);
                assert_eq!(
                    mouse.contains(&"mouse on".to_string()),
                    enabled,
                    "enabled {enabled}"
                );
            }
        }
    }

    mod poll {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{HostCall, ScriptedHost, listing, listing_named, unknown};
        use crate::ui::testing::{
            FakeTimer, NOW_SECONDS, put_screen, services_full, services_without_detection, sessions,
        };

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
        }

        impl Rig {
            /// One project with `one` and `two` Working and `old` Exited; the first poll is due
            /// at one second.
            fn new() -> Self {
                Self::over(MemorySink::default())
            }

            fn over(sink: MemorySink) -> Self {
                let host = ScriptedHost::new();
                let services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[
                    (1, 1, "one", SessionStatus::Working),
                    (2, 1, "two", SessionStatus::Working),
                    (3, 1, "old", SessionStatus::Exited),
                ]);
                app.next_poll = Some(SECOND);
                Self {
                    app,
                    services,
                    sink,
                    host,
                }
            }

            fn tick(&mut self, at: Duration) {
                self.app.tick(at, &mut self.services);
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            fn kinds(&self) -> Vec<NoticeKind> {
                self.app.notices.iter().map(|notice| notice.kind).collect()
            }
        }

        #[test]
        fn a_tick_before_the_poll_is_due_asks_nothing() {
            let mut rig = Rig::new();
            rig.tick(ms(999));
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn the_tick_that_schedules_the_first_poll_asks_nothing() {
            let mut rig = Rig::new();
            rig.app.next_poll = None;
            rig.tick(ms(250));
            assert!(rig.host.calls().is_empty());
            assert_eq!(rig.app.next_poll, Some(ms(750)));
        }

        #[test]
        fn a_due_tick_asks_the_host_once_and_schedules_the_next_poll() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.tick(ms(1050));
            assert_eq!(
                rig.host.calls(),
                [
                    HostCall::Liveness,
                    HostCall::Screens(vec![Handle::of(SessionId(1)), Handle::of(SessionId(2))])
                ]
            );
            assert_eq!(rig.app.next_poll, Some(ms(1550)));
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        /// Both agents run, and their screens start with `first` and `second`.
        fn show(rig: &Rig, first: &str, second: &str) {
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            put_screen(&rig.host, 1, first);
            put_screen(&rig.host, 2, second);
        }

        #[test]
        fn observation_screens_decide_the_status_of_each_row() {
            let mut rig = Rig::new();
            show(&rig, "waiting", "idle");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.status(3), SessionStatus::Exited);
        }

        #[test]
        fn observation_time_in_status_starts_at_the_first_sighting() {
            let mut rig = Rig::new();
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status_since, Some(NOW_SECONDS));
        }

        #[test]
        fn change_is_displayed_on_the_second_tick() {
            let mut rig = Rig::new();
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Working);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Working);
        }

        #[test]
        fn a_flapping_screen_is_never_displayed() {
            let mut rig = Rig::new();
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            show(&rig, "working", "working");
            rig.tick(ms(1500));
            show(&rig, "idle", "working");
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn one_write_per_tick_only_on_status_change() {
            let mut rig = Rig::new();
            show(&rig, "idle", "waiting");
            rig.tick(SECOND);
            assert!(rig.sink.saved().is_empty());
            rig.tick(ms(1500));
            assert_eq!(rig.sink.saved().len(), 1);
            rig.tick(ms(2000));
            rig.tick(ms(2500));
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn a_failed_write_of_a_status_raises_the_save_notice_and_keeps_the_status() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.kinds(), [NoticeKind::StateWrite]);
        }

        #[test]
        fn observation_ended_agent_is_exited_at_once_and_forgotten() {
            let mut rig = Rig::new();
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            assert!(rig.app.observations.contains_key(&SessionId(1)));
            rig.host.script_liveness([listing(&[(2, 8, false)])]);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert!(!rig.app.observations.contains_key(&SessionId(1)));
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn observation_without_a_captured_screen_changes_nothing() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn observation_a_failed_capture_changes_no_status() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.host.script_screens([Screens::Failed(HostFailure {
                what: "read the agents' screens".to_string(),
                detail: "boom".to_string(),
            })]);
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
        }

        /// A capture that shows `rows` (session id, first row) and nothing else.
        fn captured(rows: &[(u64, &str)]) -> Screens {
            Screens::Captured(
                rows.iter()
                    .map(|(id, first)| {
                        (
                            Handle::of(SessionId(*id)),
                            crate::status::screen::ScreenText::from_rows(&[*first]),
                        )
                    })
                    .collect(),
            )
        }

        fn failed(detail: &str) -> Screens {
            Screens::Failed(HostFailure {
                what: "read the agents' screens".to_string(),
                detail: detail.to_string(),
            })
        }

        #[test]
        fn failed_capture_changes_nothing_and_raises_notice() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.host.script_screens([failed("no route\nto host")]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.status(2), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            assert_eq!(rig.app.notices[0].dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(
                rig.app.notices[0].lines,
                [
                    "Could not read the agents' screens from the session host. Session statuses were left unchanged. oxherd tries again every half second; if this keeps happening, quit and restart oxherd.",
                    "no route",
                    "to host",
                ]
            );
        }

        #[test]
        fn a_failed_capture_during_a_stop_raises_no_notice_but_restarts_the_hold() {
            let mut rig = Rig::new();
            rig.app
                .stopping
                .insert(SessionId(2), stopping(2, ms(60_000)));
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(SECOND);
            rig.host.script_screens([failed("no server running")]);
            rig.tick(ms(1500));
            assert!(rig.app.notices.is_empty());
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working, "one sighting only");
        }

        #[test]
        fn a_screens_notice_replaces_the_host_query_notice() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("first")]);
            rig.tick(SECOND);
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([failed("second")]);
            rig.tick(ms(1500));
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            assert_eq!(rig.app.notices[0].lines.last().unwrap(), "second");
            assert!(rig.app.notices[0].lines[0].starts_with("Could not read the agents' screens"));
        }

        #[test]
        fn capture_failure_detail_has_no_agent_text() {
            let mut rig = Rig::new();
            show(&rig, "waiting question", "working");
            rig.host.script_screens([failed("exit status 1")]);
            rig.tick(SECOND);
            let text = rig.app.notices[0].lines.join("\n");
            assert!(!text.contains("waiting question"));
            assert_eq!(rig.app.notices[0].lines.last().unwrap(), "exit status 1");
        }

        #[test]
        fn a_failed_capture_restarts_the_hold() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(SECOND);
            rig.host.script_screens([failed("boom")]);
            rig.tick(ms(1500));
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working, "one sighting only");
            rig.tick(ms(2500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
        }

        #[test]
        fn an_unknown_liveness_restarts_the_hold() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(SECOND);
            rig.host.script_liveness([unknown("boom")]);
            rig.tick(ms(1500));
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working, "one sighting only");
            rig.tick(ms(2500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
        }

        #[test]
        fn a_session_missing_from_the_capture_restarts_the_hold() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(SECOND);
            rig.host.script_screens([captured(&[])]);
            rig.tick(ms(1500));
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working);
            rig.tick(ms(2500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
        }

        #[test]
        fn a_long_wall_gap_restarts_the_hold() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(SECOND);
            // The machine slept for an hour between two ticks.
            rig.services.clock = Box::new(crate::clock::FixedClock(
                UNIX_EPOCH + Duration::from_secs(NOW_SECONDS + 3600),
            ));
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working, "one sighting only");
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().status_since,
                Some(NOW_SECONDS + 3600)
            );
        }

        /// A relaunched manager: one session in `status` whose saved start is `since`, and a
        /// listing that shows it alive.
        fn relaunched(status: SessionStatus, since: Option<u64>) -> Rig {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(1, 1, "one", status)]);
            rig.app.sessions.sessions[0].status_since = since;
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig
        }

        #[test]
        fn launch_shows_saved_status_until_verdict_holds() {
            let saved = NOW_SECONDS - 500;
            let mut rig = relaunched(SessionStatus::Waiting, Some(saved));
            put_screen(&rig.host, 1, "idle");
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            rig.tick(SECOND);
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Waiting, "one sighting only");
            assert_eq!(session.status_since, Some(saved));
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
        }

        #[test]
        fn same_status_keeps_saved_since() {
            let saved = NOW_SECONDS - 500;
            let mut rig = relaunched(SessionStatus::Waiting, Some(saved));
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            rig.tick(ms(2000));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Waiting);
            assert_eq!(session.status_since, Some(saved));
            assert!(
                rig.sink.saved().is_empty(),
                "nothing changed, nothing written"
            );
        }

        #[test]
        fn none_since_counts_from_first_observation() {
            let mut rig = relaunched(SessionStatus::Idle, None);
            put_screen(&rig.host, 1, "idle");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Idle);
            let first = rig.app.observations[&SessionId(1)].first_observed;
            assert_eq!(first, Some(NOW_SECONDS));
            assert_eq!(
                crate::status::status_start(
                    session.status,
                    session.status_since,
                    session.created_at - 900,
                    first,
                    NOW_SECONDS + 60,
                ),
                NOW_SECONDS
            );
        }

        #[test]
        fn none_since_of_a_starting_session_counts_from_creation() {
            let mut rig = relaunched(SessionStatus::Starting, None);
            rig.app.sessions.sessions[0].created_at = NOW_SECONDS - 40;
            put_screen(&rig.host, 1, "undecidable");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Starting);
            assert_eq!(
                crate::status::status_start(
                    session.status,
                    session.status_since,
                    session.created_at,
                    rig.app.observations[&SessionId(1)].first_observed,
                    NOW_SECONDS,
                ),
                NOW_SECONDS - 40
            );
        }

        #[test]
        fn different_status_uses_first_seen() {
            let mut rig = relaunched(SessionStatus::Working, Some(NOW_SECONDS - 500));
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            rig.services.clock = Box::new(crate::clock::FixedClock(
                UNIX_EPOCH + Duration::from_secs(NOW_SECONDS + 1),
            ));
            rig.tick(ms(1500));
            let session = rig.app.sessions.get(SessionId(1)).unwrap();
            assert_eq!(session.status, SessionStatus::Waiting);
            assert_eq!(session.status_since, Some(NOW_SECONDS));
            assert_eq!(rig.sink.saved().len(), 1);
        }

        /// The launch of [`relaunched`], this many seconds before the ticks of the test.
        const LAUNCHED_AGO: u64 = 10;

        /// [`relaunched`] as a launch leaves it: session 1 is one of the records found alive, the
        /// launch happened [`LAUNCHED_AGO`] seconds before the ticks, and the listing gives its
        /// pane `activity` as the time of its last output.
        fn relaunched_with_activity(
            status: SessionStatus,
            since: Option<u64>,
            activity: Option<u64>,
        ) -> Rig {
            let mut rig = relaunched(status, since);
            rig.app.launched_at = NOW_SECONDS - LAUNCHED_AGO;
            rig.app.found_at_launch = BTreeSet::from([SessionId(1)]);
            rig.host.script_liveness([listing_named(&[(
                Handle::of(SessionId(1)).as_str(),
                7,
                false,
                activity,
            )])]);
            rig
        }

        /// The wall second session 1 shows its status from.
        fn since_of(rig: &Rig) -> Option<u64> {
            rig.app.sessions.get(SessionId(1)).unwrap().status_since
        }

        #[test]
        fn launch_idle_uses_clamped_activity() {
            let saved = NOW_SECONDS - 500;
            let activity = NOW_SECONDS - 100;
            let mut rig =
                relaunched_with_activity(SessionStatus::Working, Some(saved), Some(activity));
            put_screen(&rig.host, 1, "idle");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(since_of(&rig), Some(activity));
            assert_eq!(
                rig.sink.saved().last().unwrap().sessions[0].status_since,
                Some(activity)
            );
            assert!(rig.app.found_at_launch.is_empty());
        }

        #[test]
        fn launch_waiting_without_activity_uses_launch_time() {
            let mut rig =
                relaunched_with_activity(SessionStatus::Working, Some(NOW_SECONDS - 500), None);
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(since_of(&rig), Some(NOW_SECONDS - LAUNCHED_AGO));
        }

        #[test]
        fn launch_working_change_uses_launch_time() {
            // A working agent keeps redrawing, so its last output says nothing about when it
            // started working.
            let mut rig = relaunched_with_activity(
                SessionStatus::Idle,
                Some(NOW_SECONDS - 500),
                Some(NOW_SECONDS - 100),
            );
            put_screen(&rig.host, 1, "working");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(since_of(&rig), Some(NOW_SECONDS - LAUNCHED_AGO));
        }

        #[test]
        fn activity_clamped_to_saved_start_and_launch() {
            let saved = NOW_SECONDS - 500;
            // Before the saved start: the change cannot be older than the status it replaces.
            let mut early = relaunched_with_activity(
                SessionStatus::Working,
                Some(saved),
                Some(NOW_SECONDS - 5_000),
            );
            put_screen(&early.host, 1, "idle");
            early.tick(SECOND);
            early.tick(ms(1500));
            assert_eq!(since_of(&early), Some(saved));
            // After the launch: the manager was not running, so nothing later than launch counts.
            let mut late =
                relaunched_with_activity(SessionStatus::Working, Some(saved), Some(NOW_SECONDS));
            put_screen(&late.host, 1, "idle");
            late.tick(SECOND);
            late.tick(ms(1500));
            assert_eq!(since_of(&late), Some(NOW_SECONDS - LAUNCHED_AGO));
            // With no saved start, the creation time is the lower bound.
            let mut unsaved =
                relaunched_with_activity(SessionStatus::Working, None, Some(NOW_SECONDS - 5_000));
            unsaved.app.sessions.sessions[0].created_at = NOW_SECONDS - 800;
            put_screen(&unsaved.host, 1, "idle");
            unsaved.tick(SECOND);
            unsaved.tick(ms(1500));
            assert_eq!(since_of(&unsaved), Some(NOW_SECONDS - 800));
        }

        #[test]
        fn launch_equal_status_keeps_saved_start() {
            let saved = NOW_SECONDS - 500;
            let mut rig = relaunched_with_activity(
                SessionStatus::Waiting,
                Some(saved),
                Some(NOW_SECONDS - 100),
            );
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            rig.tick(ms(2000));
            assert_eq!(since_of(&rig), Some(saved));
            assert!(rig.app.found_at_launch.is_empty(), "decided with no change");
            // A later change in the run follows the unchanged rule: first seen of the verdict.
            put_screen(&rig.host, 1, "idle");
            rig.tick(ms(2500));
            rig.tick(ms(3000));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(since_of(&rig), Some(NOW_SECONDS));
        }

        #[test]
        fn v4_state_shows_live_statuses_at_once() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[
                (1, 1, "one", SessionStatus::Waiting),
                (2, 1, "two", SessionStatus::Idle),
                (3, 1, "old", SessionStatus::Exited),
            ]);
            for session in &mut rig.app.sessions.sessions {
                session.status_since = None;
            }
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.status(3), SessionStatus::Exited);
            // The agent of the Idle row ended while the manager was closed: Exited at once.
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(rig.status(2), SessionStatus::Exited);
        }

        #[test]
        fn an_undecidable_screen_is_working_with_a_question_mark_after_two_ticks() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Idle)]);
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.script_screens([captured(&[(1, "undecidable")])]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            rig.host.script_screens([captured(&[(1, "idle")])]);
            rig.tick(ms(2000));
            rig.tick(ms(2500));
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert!(!rig.app.observations[&SessionId(1)].low_confidence);
        }

        #[test]
        fn no_detection_tool_is_working_marked_from_first_tick() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Starting)]);
            rig.services.adapter = services_without_detection().adapter;
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            put_screen(&rig.host, 1, "idle");
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            rig.host.script_liveness([listing(&[])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Exited);
        }

        #[test]
        fn low_confidence_row_attach_stop_delete() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            put_screen(&rig.host, 1, "undecidable");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            let press = |rig: &mut Rig, character: char| {
                rig.app.handle_event(
                    &key(KeyCode::Char(character), KeyModifiers::NONE),
                    &mut rig.services,
                );
            };
            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);
            assert_eq!(rig.app.effect.take(), Some(Effect::Attach(SessionId(1))));
            press(&mut rig, 'S');
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
            rig.app.mode = Mode::Browse;
            press(&mut rig, 'X');
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
            );
        }

        #[test]
        fn preview_follows_displayed_status() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.host.set_screen(
                &Handle::of(SessionId(1)),
                &["waiting question", "1. Yes", "2. No"],
            );
            rig.host
                .set_screen(&Handle::of(SessionId(2)), &["waiting", "1. Yes"]);
            rig.tick(SECOND);
            // Still displayed as Working: the tail, not the question.
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(
                rig.app.preview_lines(SessionId(1)).unwrap(),
                ["waiting question", "1. Yes", "2. No"]
            );
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(
                rig.app.preview_lines(SessionId(1)).unwrap(),
                ["waiting question", "1. Yes", "2. No"]
            );
            // No question row: the tail.
            assert_eq!(
                rig.app.preview_lines(SessionId(2)).unwrap(),
                ["waiting", "1. Yes"]
            );
        }

        #[test]
        fn waiting_preview_starts_at_the_question_row() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.set_screen(
                &Handle::of(SessionId(1)),
                &["waiting question", "a", "b", "c", "d", "e", "f"],
            );
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(
                rig.app.preview_lines(SessionId(1)).unwrap(),
                ["waiting question", "a", "b", "c", "d"]
            );
        }

        #[test]
        fn no_preview_before_an_observation_or_for_an_exited_session() {
            let mut rig = Rig::new();
            assert_eq!(rig.app.preview_lines(SessionId(1)), None);
            assert_eq!(rig.app.preview_lines(SessionId(3)), None);
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            put_screen(&rig.host, 1, "working");
            rig.tick(SECOND);
            assert!(rig.app.preview_lines(SessionId(1)).is_some());
            assert_eq!(rig.app.preview_lines(SessionId(3)), None);
        }

        #[test]
        fn retained_bytes_cover_every_live_session_and_drop_with_the_session() {
            let mut rig = Rig::new();
            assert_eq!(rig.app.retained_bytes(), 0);
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            let both = rig.app.retained_bytes();
            assert_eq!(both, "idle".len() + "working".len());
            rig.host.script_liveness([listing(&[(2, 8, false)])]);
            rig.tick(ms(1500));
            assert_eq!(rig.app.retained_bytes(), "working".len());
        }

        #[test]
        fn a_tool_without_detection_still_ends_with_its_agent() {
            let mut rig = Rig::new();
            rig.services.adapter = services_without_detection().adapter;
            show(&rig, "idle", "working");
            rig.tick(SECOND);
            rig.host.script_liveness([listing(&[(2, 8, false)])]);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Exited);
        }

        #[test]
        fn observation_after_attach_runs_the_next_tick_at_once() {
            let mut rig = Rig::new();
            rig.app.next_poll = Some(Duration::from_secs(60));
            rig.app.after_attach(
                SessionId(1),
                listing(&[(1, 7, false)]),
                true,
                &mut rig.services,
            );
            assert_eq!(rig.app.next_wake(Duration::ZERO), Some(Duration::ZERO));
        }

        #[test]
        fn tick_host_calls_do_not_grow() {
            for count in [1_u64, 10] {
                let host = ScriptedHost::new();
                let mut services = services_full(
                    MemorySink::default(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                let mut app = app_over(&["/work/api"]);
                let rows: Vec<_> = (1..=count)
                    .map(|id| (id, 1, "s", SessionStatus::Working))
                    .collect();
                app.sessions = sessions(&rows);
                app.next_poll = Some(SECOND);
                let panes: Vec<_> = (1..=count).map(|id| (id, 100 + id as u32, false)).collect();
                host.script_liveness([listing(&panes)]);

                app.tick(SECOND, &mut services);

                let handles: Vec<_> = (1..=count).map(|id| Handle::of(SessionId(id))).collect();
                assert_eq!(
                    host.calls(),
                    [HostCall::Liveness, HostCall::Screens(handles)]
                );
            }
        }

        #[test]
        fn no_capture_when_no_agent_runs() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[])]);
            rig.tick(SECOND);
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
        }

        #[test]
        fn an_ended_agent_becomes_exited_with_no_notice() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.sink.saved().len(), 1);
            assert!(rig.app.notices.is_empty());
            assert_eq!(rig.app.sessions, SessionList::from(&rig.sink.saved()[0]));
        }

        #[test]
        fn several_changes_in_one_poll_are_one_write() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(2, 8, true)])]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn no_server_ends_every_working_session() {
            let mut rig = Rig::new();
            rig.host.script_liveness([Liveness::NoServer]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn nothing_to_change_is_no_write() {
            let mut rig = Rig::new();
            rig.host.script_liveness([Liveness::NoServer]);
            rig.tick(SECOND);
            rig.tick(ms(2000));
            // Nothing is Working any more: no second query, no second write.
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(rig.app.next_poll, None);
        }

        #[test]
        fn exited_never_returns_to_working() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(2, 8, false)])]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Exited);
            // The agent of `one` shows up again: the row stays Exited.
            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false), (3, 9, false)])]);
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(3), SessionStatus::Exited);
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn lines_for_unrecorded_handles_are_ignored() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[
                (1, 7, false),
                (2, 8, false),
                (9, 5, true),
                (10, 6, false),
            ])]);
            rig.tick(SECOND);
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.sessions.sessions.len(), 3);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn an_unknown_answer_keeps_every_status_and_raises_one_notice() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("first")]);
            rig.tick(SECOND);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.status(2), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            assert_eq!(rig.app.next_poll, Some(ms(1500)));
        }

        #[test]
        fn a_second_failure_replaces_the_notice_and_a_later_success_keeps_it() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("first")]);
            rig.tick(SECOND);
            rig.host.script_liveness([unknown("second")]);
            rig.tick(ms(2000));
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            assert_eq!(rig.app.notices[0].lines.last().unwrap(), "second");

            rig.host
                .script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
            rig.tick(ms(3000));
            assert_eq!(rig.kinds(), [NoticeKind::HostQuery]);
            // The next key that is not Quit removes it.
            rig.app.handle_event(&char_key('j'), &mut rig.services);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_failed_write_keeps_the_statuses_in_memory_and_says_so() {
            let mut rig = Rig::over(MemorySink::failing(false, "disk full"));
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.tick(SECOND);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.kinds(), [NoticeKind::StateWrite]);
            assert_eq!(rig.app.notices[0].lines.last().unwrap(), "disk full");
            // The statuses are written with the next change: the next poll has nothing new, but
            // the in-memory list is what the next save carries.
            assert_eq!(rig.status(1), SessionStatus::Working);
        }

        #[test]
        fn notices_go_on_the_next_key_that_is_not_quit() {
            let mut rig = Rig::new();
            rig.app
                .notices
                .push(Notice::session_ended("one", &KeyBindings::default()));
            rig.app.notices.push(Notice::host_query(&HostFailure {
                what: "x".to_string(),
                detail: "y".to_string(),
            }));
            rig.app.handle_event(&char_key('j'), &mut rig.services);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn quit_with_sessions_asks_nothing_and_sends_nothing() {
            let mut rig = Rig::new();
            rig.app.handle_event(&char_key('q'), &mut rig.services);
            assert!(rig.app.should_quit);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        #[test]
        fn force_quit_with_sessions_sends_nothing_either() {
            let mut rig = Rig::new();
            rig.app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut rig.services,
            );
            assert!(rig.app.should_quit);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }
    }

    /// Delivery of a held prompt (contracts/delivery.md, guarantees G1 to G7).
    mod delivery {
        use super::stop::Rig as StopRig;
        use super::*;

        use std::cell::RefCell;
        use std::panic::{AssertUnwindSafe, catch_unwind};
        use std::rc::Rc;

        use crate::session_host::fake::{HostCall, ScriptedHost, listing, unknown};
        use crate::session_host::{
            AttachClient, CreateRequest, Created, FinalOutput, HostFailure, Screens, SessionGateway,
        };
        use crate::sessions::prompt::PromptText;
        use crate::sessions::stop::{StopThen, Stopping};
        use crate::ui::testing::{
            FakeTimer, prompt, put_screen, send_failure, services_sending, sessions_holding,
        };

        const PROMPT: &str = "run the tests\nand fix what fails";
        const SENT: &str = "Held prompt sent to \"one\".";
        const FAILED: &str = "Could not send the held prompt to \"one\": no server running. It stays held and will be retried; attach to check the agent.";

        /// A host that tells what the saved state held when each send reached it, and that can
        /// stop the process just before the send (a crash between the save and the send).
        #[derive(Debug)]
        struct CheckedHost {
            inner: ScriptedHost,
            sink: MemorySink,
            /// For each `send_text`: `saved_prompt(1)` at that moment.
            seen: Rc<RefCell<Vec<Option<Option<String>>>>>,
            crash: bool,
        }

        impl SessionGateway for CheckedHost {
            fn liveness(&self) -> Liveness {
                self.inner.liveness()
            }

            fn create(&self, request: &CreateRequest) -> Result<Created, HostFailure> {
                self.inner.create(request)
            }

            fn remove(&self, handle: &Handle) -> Result<(), HostFailure> {
                self.inner.remove(handle)
            }

            fn attach(
                &self,
                handle: &Handle,
                hint: &str,
                detach: Key,
            ) -> Result<Box<dyn AttachClient>, HostFailure> {
                self.inner.attach(handle, hint, detach)
            }

            fn screens(&self, handles: &[Handle]) -> Screens {
                self.inner.screens(handles)
            }

            fn final_output(&self, handle: &Handle) -> FinalOutput {
                self.inner.final_output(handle)
            }

            fn detach(&self, handle: &Handle) -> Result<(), HostFailure> {
                self.inner.detach(handle)
            }

            fn send_text(&self, handle: &Handle, text: &PromptText) -> Result<(), HostFailure> {
                self.seen.borrow_mut().push(self.sink.saved_prompt(1));
                if self.crash {
                    panic!("the process ended between the save and the send");
                }
                self.inner.send_text(handle, text)
            }
        }

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
        }

        impl Rig {
            /// One project `/work/api` with `one` (id 1) in `status`, holding `PROMPT`. The host
            /// lists it alive, and the first poll is due at one second.
            fn holding(status: SessionStatus) -> Self {
                Self::over(MemorySink::default(), status, [])
            }

            fn over(
                sink: MemorySink,
                status: SessionStatus,
                answers: impl IntoIterator<Item = Result<(), HostFailure>>,
            ) -> Self {
                let host = ScriptedHost::new();
                host.script_liveness([listing(&[(1, 7, false)])]);
                let services =
                    services_sending(sink.clone(), host.clone(), FakeTimer::default(), answers);
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions_holding(&[(1, 1, "one", status, Some(PROMPT))]);
                app.next_poll = Some(SECOND);
                Self {
                    app,
                    services,
                    sink,
                    host,
                }
            }

            /// Puts the host behind a [`CheckedHost`]; the returned record is shared with it.
            fn checked(&mut self, crash: bool) -> Rc<RefCell<Vec<Option<Option<String>>>>> {
                let seen = Rc::default();
                self.services.host = Box::new(CheckedHost {
                    inner: self.host.clone(),
                    sink: self.sink.clone(),
                    seen: Rc::clone(&seen),
                    crash,
                });
                seen
            }

            fn show(&self, first_row: &str) {
                put_screen(&self.host, 1, first_row);
            }

            fn tick(&mut self, at: Duration) {
                self.app.tick(at, &mut self.services);
            }

            fn status(&self) -> SessionStatus {
                self.app.sessions.get(SessionId(1)).unwrap().status
            }

            fn held(&self) -> Option<String> {
                held_of(&self.app)
            }

            fn sent(&self) -> Vec<String> {
                self.host.sent().into_iter().map(|(_, text)| text).collect()
            }

            fn send_calls(&self) -> usize {
                self.host
                    .calls()
                    .iter()
                    .filter(|call| matches!(call, HostCall::SendText { .. }))
                    .count()
            }

            fn notice_lines(&self) -> Vec<String> {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect()
            }
        }

        fn held_of(app: &App) -> Option<String> {
            app.sessions
                .get(SessionId(1))
                .unwrap()
                .pending_prompt
                .as_ref()
                .map(|prompt| prompt.as_str().to_string())
        }

        /// G1: with a save that fails, nothing is sent and the prompt stays pending; every
        /// observation tries again, and the send follows the first save that works.
        #[test]
        fn save_failure_sends_nothing_and_retries() {
            let mut rig = Rig::over(
                MemorySink::failing(false, "disk full"),
                SessionStatus::Idle,
                [],
            );
            rig.show("idle");
            let seen = rig.checked(false);

            rig.tick(SECOND);
            rig.tick(ms(1500));

            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
            assert!(rig.sink.saved().is_empty());
            // The failure is shown, once, not on every retry.
            let failed: Vec<_> = rig
                .app
                .notices
                .iter()
                .filter(|notice| notice.kind == NoticeKind::StateWrite)
                .collect();
            assert_eq!(failed.len(), 1, "{:?}", rig.app.notices);

            rig.sink.heal();
            rig.tick(ms(2000));

            assert_eq!(rig.sent(), [PROMPT]);
            assert_eq!(rig.held(), None);
            assert_eq!(rig.sink.saved_prompt(1), Some(None));
            // When the text reached the host, the saved state already held no prompt.
            assert_eq!(*seen.borrow(), [Some(None)]);
            assert_eq!(rig.notice_lines().last().map(String::as_str), Some(SENT));
        }

        /// G2 and G4: the process ends between the save and the send. The saved state holds no
        /// prompt, so a relaunch from it sends nothing: the prompt is lost, never doubled.
        #[test]
        fn crash_between_save_and_send_never_doubles() {
            let sink = MemorySink::default();
            let mut rig = Rig::over(sink.clone(), SessionStatus::Idle, []);
            rig.show("idle");
            let seen = rig.checked(true);

            let result = catch_unwind(AssertUnwindSafe(|| rig.tick(SECOND)));

            assert!(result.is_err(), "the crash hook did not fire");
            assert_eq!(*seen.borrow(), [Some(None)]);
            assert!(rig.sent().is_empty());
            let saved = sink.saved().last().cloned().expect("a state was saved");
            assert_eq!(saved.sessions[0].pending_prompt, None);

            // Relaunch from what was saved.
            let mut again = Rig::holding(SessionStatus::Idle);
            again.app.sessions = SessionList::from(&saved);
            again.show("idle");
            assert_eq!(again.held(), None);
            again.tick(SECOND);
            again.tick(ms(1500));
            assert!(again.sent().is_empty());
            assert_eq!(again.send_calls(), 0);
            // At most one delivery for the held prompt across the crash and the relaunch.
            assert!(rig.sent().len() + again.sent().len() <= 1);
        }

        /// G3: a failed send keeps the prompt, retries at the next observation, and says so once.
        #[test]
        fn held_send_failure_retries_with_one_notice() {
            let sink = MemorySink::default();
            let mut rig = Rig::over(
                sink.clone(),
                SessionStatus::Idle,
                [
                    Err(send_failure("no server running")),
                    Err(send_failure("no server running")),
                ],
            );
            rig.show("idle");

            rig.tick(SECOND);
            assert_eq!(rig.send_calls(), 1);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
            assert_eq!(rig.notice_lines(), [FAILED]);
            // The restored prompt is saved again, so a restart still has it.
            assert_eq!(sink.saved_prompt(1), Some(Some(PROMPT.to_string())));
            assert!(rig.app.held_failures.contains(&SessionId(1)));

            rig.tick(ms(1500));
            assert_eq!(rig.send_calls(), 2);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
            assert_eq!(rig.notice_lines(), [FAILED], "one notice per prompt");

            rig.tick(ms(2000));
            assert_eq!(rig.send_calls(), 3);
            assert_eq!(rig.sent(), [PROMPT]);
            assert_eq!(rig.held(), None);
            assert_eq!(rig.notice_lines(), [FAILED, SENT]);
            assert!(rig.app.held_failures.is_empty());
            assert_eq!(sink.saved_prompt(1), Some(None));

            // Delivered: nothing more is sent.
            rig.tick(ms(2500));
            assert_eq!(rig.send_calls(), 3);
        }

        /// A failed send is a notice once per prompt: after a delivery, a new prompt for the same
        /// session notices again.
        #[test]
        fn a_new_prompt_notices_again_after_a_delivery() {
            let mut rig = Rig::over(
                MemorySink::default(),
                SessionStatus::Idle,
                [
                    Err(send_failure("no server running")),
                    Ok(()),
                    Err(send_failure("no server running")),
                ],
            );
            rig.show("idle");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.notice_lines(), [FAILED, SENT]);

            rig.app.sessions = rig
                .app
                .sessions
                .with_pending(SessionId(1), Some(prompt("again")));
            rig.tick(ms(2000));

            assert_eq!(rig.notice_lines(), [FAILED, SENT, FAILED]);
        }

        /// G5: a session that becomes Exited discards its prompt and is never sent to.
        #[test]
        fn exited_stop_delete_discard_held() {
            // Exited: the host no longer lists the agent.
            let mut rig = Rig::holding(SessionStatus::Idle);
            rig.show("idle");
            rig.host.script_liveness([Liveness::NoServer]);
            rig.tick(SECOND);
            assert_eq!(rig.status(), SessionStatus::Exited);
            assert_eq!(rig.held(), None);
            assert_eq!(rig.sink.saved_prompt(1), Some(None));
            rig.tick(ms(1500));
            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);

            // Stop: `S`, `y`. The agent is still listed, and its screen shows Idle.
            let mut rig = StopRig::new();
            rig.app.sessions = rig
                .app
                .sessions
                .with_pending(SessionId(1), Some(prompt(PROMPT)));
            put_screen(&rig.host, 1, "idle");
            rig.press(KeyCode::Char('S'));
            rig.press(KeyCode::Char('y'));
            assert_eq!(held_of(&rig.app), None);
            assert_eq!(rig.sink.saved_prompt(1), Some(None));
            assert!(rig.app.held_failures.is_empty());
            for at in [SECOND, ms(1500), ms(2000)] {
                rig.tick(at);
            }
            assert!(rig.host.sent().is_empty());

            // Delete: `X`, `y`.
            let mut rig = StopRig::new();
            rig.app.sessions = rig
                .app
                .sessions
                .with_pending(SessionId(1), Some(prompt(PROMPT)));
            put_screen(&rig.host, 1, "idle");
            rig.press(KeyCode::Char('X'));
            rig.press(KeyCode::Char('y'));
            assert_eq!(held_of(&rig.app), None);
            assert_eq!(rig.sink.saved_prompt(1), Some(None));
            for at in [SECOND, ms(1500), ms(2000)] {
                rig.tick(at);
            }
            assert!(rig.host.sent().is_empty());
        }

        /// G6 and SC-003: a prompt held through Waiting (a trust dialog) and Working is sent in
        /// the one tick that first displays Idle, and in no earlier one, with that tick's single
        /// write.
        #[test]
        fn held_through_waiting_and_working_delivered_at_first_idle() {
            let mut rig = Rig::holding(SessionStatus::Starting);
            rig.host.script_liveness([listing(&[(1, 7, false)])]);

            rig.show("waiting");
            rig.tick(SECOND);
            assert_eq!(rig.status(), SessionStatus::Starting);
            rig.tick(ms(1500));
            assert_eq!(rig.status(), SessionStatus::Waiting);
            assert!(rig.sent().is_empty());
            assert_eq!(rig.held().as_deref(), Some(PROMPT));

            rig.show("working");
            rig.tick(ms(2000));
            rig.tick(ms(2500));
            assert_eq!(rig.status(), SessionStatus::Working);
            assert!(rig.sent().is_empty());
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
            assert_eq!(rig.sink.saved().len(), 2);

            rig.show("idle");
            rig.tick(ms(3000));
            assert_eq!(rig.status(), SessionStatus::Working, "first sighting only");
            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);

            rig.tick(ms(3500));
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert_eq!(rig.sent(), [PROMPT]);
            assert_eq!(rig.held(), None);
            // The status change and the cleared prompt share one write.
            assert_eq!(rig.sink.saved().len(), 3);
            let saved = rig.sink.saved().pop().unwrap();
            assert_eq!(saved.sessions[0].status, "idle");
            assert_eq!(saved.sessions[0].pending_prompt, None);
            assert_eq!(rig.notice_lines(), [SENT]);

            rig.tick(ms(4000));
            assert_eq!(rig.send_calls(), 1);
        }

        /// G7: an unknown liveness delivers nothing; the next tick that sees the agent alive
        /// does.
        #[test]
        fn an_unknown_liveness_blocks_delivery() {
            let mut rig = Rig::holding(SessionStatus::Idle);
            rig.show("idle");
            rig.host
                .script_liveness([unknown("no answer"), listing(&[(1, 7, false)])]);

            rig.tick(SECOND);
            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
            assert!(rig.sink.saved().is_empty());

            rig.tick(ms(1500));
            assert_eq!(rig.sent(), [PROMPT]);
            assert_eq!(rig.held(), None);
        }

        /// G7: a session that is being stopped or deleted is never delivered to, even if it
        /// still holds a prompt (the stop clears it first in practice).
        #[test]
        fn a_stopping_or_deleting_session_is_never_delivered_to() {
            let mut rig = Rig::holding(SessionStatus::Idle);
            rig.show("idle");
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
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));

            let mut rig = Rig::holding(SessionStatus::Idle);
            rig.show("idle");
            rig.app.pending_delete.insert(
                SessionId(1),
                DeleteIntent {
                    choice: DeleteChoice::Keep,
                    told_changed: 0,
                    told_unmerged: 0,
                },
            );
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert!(rig.sent().is_empty());
            assert_eq!(rig.send_calls(), 0);
            assert_eq!(rig.held().as_deref(), Some(PROMPT));
        }

        /// A session that is not Idle is not delivered to, whatever else is true.
        #[test]
        fn only_an_idle_session_is_delivered_to() {
            for (status, first_row) in [
                (SessionStatus::Starting, "undecidable"),
                (SessionStatus::Waiting, "waiting"),
                (SessionStatus::Working, "working"),
            ] {
                let mut rig = Rig::holding(status);
                rig.show(first_row);
                for at in [SECOND, ms(1500), ms(2000)] {
                    rig.tick(at);
                }
                assert_eq!(rig.status(), status, "{first_row}");
                assert!(rig.sent().is_empty(), "{status:?}");
                assert_eq!(rig.held().as_deref(), Some(PROMPT), "{status:?}");
            }
        }

        /// FR-020: the text of a held prompt is in no notice, on any path.
        #[test]
        fn held_prompt_notices_never_contain_the_text() {
            let secret = "SENTINEL-prompt-text-7f3a";
            let mut rig = Rig::over(
                MemorySink::default(),
                SessionStatus::Idle,
                [Err(send_failure("host says no")), Ok(())],
            );
            rig.app.sessions = rig
                .app
                .sessions
                .with_pending(SessionId(1), Some(prompt(secret)));
            rig.show("idle");

            rig.tick(SECOND);
            rig.tick(ms(1500));

            assert_eq!(rig.sent(), [secret]);
            assert_eq!(rig.app.notices.len(), 2);
            for line in rig.notice_lines() {
                assert!(!line.contains(secret), "{line}");
            }
            assert!(!format!("{:?}", rig.app).contains(secret));
        }

        /// D1 to D8 of contracts/delivery.md §3: delivery follows the capabilities of the
        /// session's adapter (US3).
        mod by_capability {
            use super::*;

            use crate::ui::testing::{
                adapter_with_readiness, adapter_without_detection, scripted_adapter,
            };
            use crate::ui::tests::bell::{
                antigravity_adapter, antigravity_sample, reduced_antigravity,
            };

            /// A rig over `adapter` with `one` in `status`, holding [`PROMPT`].
            fn rig_with(
                adapter: fn(ToolId) -> &'static dyn AgentTool,
                status: SessionStatus,
            ) -> Rig {
                let mut rig = Rig::holding(status);
                rig.services.adapter = adapter;
                rig
            }

            /// Ticks the screens one per tick from 1 s on, 500 ms apart. Returns the sends made
            /// after each tick, in total so far.
            fn play(rig: &mut Rig, screens: &[&str]) -> Vec<usize> {
                screens
                    .iter()
                    .enumerate()
                    .map(|(index, first_row)| {
                        rig.show(first_row);
                        rig.tick(SECOND + ms(500 * index as u64));
                        rig.send_calls()
                    })
                    .collect()
            }

            #[test]
            fn d1_nothing_is_sent_while_starting() {
                let mut rig = rig_with(adapter_with_readiness, SessionStatus::Starting);
                let sends = play(&mut rig, &["startup"; 5]);
                assert_eq!(sends, [0; 5]);
                assert_eq!(rig.status(), SessionStatus::Starting);
                assert!(rig.sent().is_empty());
                assert_eq!(rig.held().as_deref(), Some(PROMPT));
            }

            #[test]
            fn d2_one_send_at_the_first_working() {
                let mut rig = rig_with(adapter_with_readiness, SessionStatus::Starting);
                let sends = play(&mut rig, &["startup", "ready", "ready", "ready", "other"]);
                assert_eq!(sends, [0, 0, 1, 1, 1]);
                assert_eq!(rig.status(), SessionStatus::Working);
                assert!(rig.app.observations[&SessionId(1)].low_confidence);
                assert_eq!(rig.sent(), [PROMPT]);
                assert_eq!(rig.held(), None);
                assert_eq!(rig.sink.saved_prompt(1), Some(None));
                assert_eq!(rig.notice_lines(), [SENT]);
            }

            #[test]
            fn d3_an_idle_capable_tool_is_delivered_to_only_at_idle() {
                let mut rig = rig_with(scripted_adapter, SessionStatus::Starting);
                let sends = play(
                    &mut rig,
                    &["startup", "working", "working", "idle", "idle", "idle"],
                );
                assert_eq!(sends, [0, 0, 0, 0, 1, 1]);
                assert_eq!(rig.status(), SessionStatus::Idle);
                assert_eq!(rig.sent(), [PROMPT]);
            }

            #[test]
            fn d4_readiness_interrupted_restarts_the_hold() {
                let mut rig = rig_with(adapter_with_readiness, SessionStatus::Starting);
                let sends = play(&mut rig, &["ready", "startup", "ready"]);
                assert_eq!(sends, [0, 0, 0]);
                assert_eq!(rig.status(), SessionStatus::Starting);
                assert!(rig.sent().is_empty());

                let sends = play(&mut rig, &["ready"]);
                assert_eq!(sends, [0]);
                rig.tick(ms(3000));
                assert_eq!(rig.status(), SessionStatus::Working);
                assert_eq!(rig.sent(), [PROMPT]);
            }

            #[test]
            fn d5_a_failed_send_is_restored_and_retried_while_working() {
                let mut rig = Rig::over(
                    MemorySink::default(),
                    SessionStatus::Starting,
                    [Err(send_failure("no server running"))],
                );
                rig.services.adapter = adapter_with_readiness;
                let sends = play(&mut rig, &["ready", "ready", "ready", "ready"]);
                assert_eq!(sends, [0, 1, 2, 2]);
                assert_eq!(rig.sent(), [PROMPT]);
                assert_eq!(rig.held(), None);
                assert_eq!(rig.notice_lines(), [FAILED, SENT]);
                assert!(rig.app.held_failures.is_empty());
            }

            #[test]
            fn d6_a_relaunch_with_saved_working_delivers_at_the_first_tick() {
                let mut rig = rig_with(adapter_with_readiness, SessionStatus::Working);
                let sends = play(&mut rig, &["ready", "ready"]);
                assert_eq!(sends, [1, 1]);
                assert_eq!(rig.sent(), [PROMPT]);
                assert_eq!(rig.held(), None);
            }

            /// SC-003: a crash between the save and the send, and a save that fails, never
            /// make a second copy.
            #[test]
            fn d7_never_twice_across_a_restart_and_a_save_failure() {
                let sink = MemorySink::default();
                let mut rig = Rig::over(sink.clone(), SessionStatus::Working, []);
                rig.services.adapter = adapter_with_readiness;
                rig.show("ready");
                let seen = rig.checked(true);

                let result = catch_unwind(AssertUnwindSafe(|| rig.tick(SECOND)));

                assert!(result.is_err(), "the crash hook did not fire");
                assert_eq!(*seen.borrow(), [Some(None)]);
                let saved = sink.saved().last().cloned().expect("a state was saved");
                assert_eq!(saved.sessions[0].pending_prompt, None);

                let mut again = rig_with(adapter_with_readiness, SessionStatus::Working);
                again.app.sessions = SessionList::from(&saved);
                play(&mut again, &["ready", "ready", "ready"]);
                assert!(rig.sent().len() + again.sent().len() <= 1);

                // A save that fails sends nothing; the send follows the first save that works.
                let mut rig = Rig::over(
                    MemorySink::failing(false, "disk full"),
                    SessionStatus::Working,
                    [],
                );
                rig.services.adapter = adapter_with_readiness;
                let sends = play(&mut rig, &["ready", "ready"]);
                assert_eq!(sends, [0, 0]);
                assert_eq!(rig.held().as_deref(), Some(PROMPT));
                rig.sink.heal();
                let sends = play(&mut rig, &["ready", "ready", "ready"]);
                assert_eq!(sends.last(), Some(&1));
                assert!(rig.sent().len() <= 1);
            }

            /// Shows the Antigravity sample `name` to `one` from now on.
            fn show_sample(rig: &Rig, name: &str) {
                let rows = antigravity_sample(name);
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                rig.host.set_screen(&Handle::of(SessionId(1)), &rows);
            }

            /// Ticks the samples one per tick from `*at` on, 500 ms apart. Returns the status
            /// shown and the sends made, in total so far, after each tick.
            fn play_samples(
                rig: &mut Rig,
                at: &mut u64,
                names: &[&str],
            ) -> Vec<(SessionStatus, usize)> {
                names
                    .iter()
                    .map(|name| {
                        show_sample(rig, name);
                        *at += 500;
                        rig.tick(ms(*at));
                        (rig.status(), rig.send_calls())
                    })
                    .collect()
            }

            #[test]
            fn full_antigravity_held_prompt_delivered_at_idle() {
                let mut rig = rig_with(antigravity_adapter, SessionStatus::Starting);
                let mut at = 500;
                let played = play_samples(
                    &mut rig,
                    &mut at,
                    &[
                        "starting-login",
                        "ready-empty",
                        "ready-empty",
                        "ready-empty",
                        "ready-empty",
                    ],
                );
                assert_eq!(
                    played,
                    [
                        (SessionStatus::Starting, 0),
                        (SessionStatus::Starting, 0),
                        (SessionStatus::Idle, 1),
                        (SessionStatus::Idle, 1),
                        (SessionStatus::Idle, 1),
                    ]
                );
                assert_eq!(rig.sent(), [PROMPT]);
                assert_eq!(rig.held(), None);
                assert_eq!(rig.sink.saved_prompt(1), Some(None));
                assert_eq!(rig.notice_lines(), [SENT]);
            }

            #[test]
            fn full_antigravity_held_prompt_is_never_delivered_at_waiting_or_working() {
                let mut rig = rig_with(antigravity_adapter, SessionStatus::Working);
                let mut at = 500;
                let played = play_samples(
                    &mut rig,
                    &mut at,
                    &[
                        "working-activity",
                        "working-activity",
                        "waiting-permission-command",
                        "waiting-permission-command",
                        "waiting-permission-command",
                        "working-activity",
                        "working-activity",
                    ],
                );
                assert!(played.iter().all(|&(_, sends)| sends == 0), "{played:?}");
                assert_eq!(rig.held().as_deref(), Some(PROMPT));
                // At Idle it goes out, once.
                let played = play_samples(&mut rig, &mut at, &["ready-empty"; 3]);
                assert_eq!(played.last(), Some(&(SessionStatus::Idle, 1)));
                assert_eq!(rig.sent(), [PROMPT]);
            }

            /// SC-008: as D7, with delivery at Idle.
            #[test]
            fn full_antigravity_held_prompt_once_across_restart_and_save_failure() {
                let sink = MemorySink::default();
                let mut rig = Rig::over(sink.clone(), SessionStatus::Working, []);
                rig.services.adapter = antigravity_adapter;
                show_sample(&rig, "ready-empty");
                let seen = rig.checked(true);

                let result = catch_unwind(AssertUnwindSafe(|| {
                    for at in [1000, 1500, 2000] {
                        rig.tick(ms(at));
                    }
                }));

                assert!(result.is_err(), "the crash hook did not fire");
                assert_eq!(*seen.borrow(), [Some(None)]);
                let saved = sink.saved().last().cloned().expect("a state was saved");
                assert_eq!(saved.sessions[0].pending_prompt, None);

                let mut again = rig_with(antigravity_adapter, SessionStatus::Working);
                again.app.sessions = SessionList::from(&saved);
                let mut at = 500;
                play_samples(&mut again, &mut at, &["ready-empty"; 4]);
                assert!(rig.sent().len() + again.sent().len() <= 1);

                // A save that fails sends nothing; the send follows the first save that works.
                let mut rig = Rig::over(
                    MemorySink::failing(false, "disk full"),
                    SessionStatus::Working,
                    [],
                );
                rig.services.adapter = antigravity_adapter;
                let mut at = 500;
                let played = play_samples(&mut rig, &mut at, &["ready-empty"; 4]);
                assert!(played.iter().all(|&(_, sends)| sends == 0), "{played:?}");
                assert_eq!(rig.held().as_deref(), Some(PROMPT));
                rig.sink.heal();
                let played = play_samples(&mut rig, &mut at, &["ready-empty"; 3]);
                assert_eq!(played.last().map(|&(_, sends)| sends), Some(1));
                assert_eq!(rig.sent(), [PROMPT]);
            }

            /// US4: a reduced tool never shows Idle, so the held prompt goes out at the first
            /// Working after readiness, once.
            #[test]
            fn reduced_antigravity_held_prompt_delivered_at_working() {
                let mut rig = rig_with(reduced_antigravity, SessionStatus::Starting);
                let mut at = 500;
                let played = play_samples(
                    &mut rig,
                    &mut at,
                    &[
                        "starting-login",
                        "ready-empty",
                        "ready-empty",
                        "ready-empty",
                        "ready-empty",
                    ],
                );
                assert_eq!(
                    played,
                    [
                        (SessionStatus::Starting, 0),
                        (SessionStatus::Starting, 0),
                        (SessionStatus::Working, 1),
                        (SessionStatus::Working, 1),
                        (SessionStatus::Working, 1),
                    ]
                );
                assert_eq!(rig.sent(), [PROMPT]);
                assert_eq!(rig.held(), None);
                assert_eq!(rig.sink.saved_prompt(1), Some(None));
                assert_eq!(rig.notice_lines(), [SENT]);
            }

            /// SC-008: as D7, with delivery at Working.
            #[test]
            fn reduced_antigravity_held_prompt_once_across_restart_and_save_failure() {
                let sink = MemorySink::default();
                let mut rig = Rig::over(sink.clone(), SessionStatus::Starting, []);
                rig.services.adapter = reduced_antigravity;
                show_sample(&rig, "ready-empty");
                let seen = rig.checked(true);

                let result = catch_unwind(AssertUnwindSafe(|| {
                    for at in [1000, 1500, 2000, 2500] {
                        rig.tick(ms(at));
                    }
                }));

                assert!(result.is_err(), "the crash hook did not fire");
                assert_eq!(*seen.borrow(), [Some(None)]);
                let saved = sink.saved().last().cloned().expect("a state was saved");
                assert_eq!(saved.sessions[0].pending_prompt, None);

                let mut again = rig_with(reduced_antigravity, SessionStatus::Starting);
                again.app.sessions = SessionList::from(&saved);
                let mut at = 500;
                play_samples(&mut again, &mut at, &["ready-empty"; 4]);
                assert!(rig.sent().len() + again.sent().len() <= 1);

                // A save that fails sends nothing; the send follows the first save that works.
                let mut rig = Rig::over(
                    MemorySink::failing(false, "disk full"),
                    SessionStatus::Starting,
                    [],
                );
                rig.services.adapter = reduced_antigravity;
                let mut at = 500;
                let played = play_samples(&mut rig, &mut at, &["ready-empty"; 4]);
                assert!(played.iter().all(|&(_, sends)| sends == 0), "{played:?}");
                assert_eq!(rig.held().as_deref(), Some(PROMPT));
                rig.sink.heal();
                let played = play_samples(&mut rig, &mut at, &["ready-empty"; 3]);
                assert_eq!(played.last().map(|&(_, sends)| sends), Some(1));
                assert_eq!(rig.sent(), [PROMPT]);
            }

            #[test]
            fn d8_exited_stop_and_delete_discard_the_held_prompt() {
                let mut rig = rig_with(adapter_with_readiness, SessionStatus::Working);
                rig.show("ready");
                rig.host.script_liveness([Liveness::NoServer]);
                rig.tick(SECOND);
                assert_eq!(rig.status(), SessionStatus::Exited);
                assert_eq!(rig.held(), None);
                assert_eq!(rig.sink.saved_prompt(1), Some(None));
                rig.tick(ms(1500));
                assert!(rig.sent().is_empty());
                assert_eq!(rig.send_calls(), 0);

                for key in ['S', 'X'] {
                    let mut rig = StopRig::new();
                    rig.services.adapter = adapter_with_readiness;
                    rig.app.sessions = rig
                        .app
                        .sessions
                        .with_pending(SessionId(1), Some(prompt(PROMPT)));
                    put_screen(&rig.host, 1, "ready");
                    rig.press(KeyCode::Char(key));
                    rig.press(KeyCode::Char('y'));
                    assert_eq!(held_of(&rig.app), None);
                    assert_eq!(rig.sink.saved_prompt(1), Some(None));
                    for at in [SECOND, ms(1500), ms(2000)] {
                        rig.tick(at);
                    }
                    assert!(rig.host.sent().is_empty(), "{key}");
                }
            }

            /// A-AG5: a tool with neither capability is Working at once, and is delivered to
            /// there.
            #[test]
            fn a_tool_with_neither_capability_is_delivered_to_at_working() {
                let mut rig = rig_with(adapter_without_detection, SessionStatus::Starting);
                let sends = play(&mut rig, &["anything", "anything"]);
                assert_eq!(sends, [1, 1]);
                assert_eq!(rig.status(), SessionStatus::Working);
                assert_eq!(rig.sent(), [PROMPT]);
            }
        }
    }

    /// The Quick prompt input on a session row (contracts/main-screen.md §1 to §4).
    mod quick_prompt {
        use super::*;

        use crate::session_host::fake::{HostCall, ScriptedHost, listing, unknown};
        use crate::session_host::{Liveness, Screens};
        use crate::sessions::stop::{StopThen, Stopping};
        use crate::ui::testing::{FakeTimer, put_screen, send_failure, services_sending, sessions};

        fn prompt(text: &str) -> PromptText {
            PromptText::parse(text).unwrap()
        }

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
        }

        impl Rig {
            /// One project `/work/api` with `one` (id 1, selected) in `status` and `two` (id 2)
            /// Working. The host lists both alive, and the first poll is due at one second.
            fn over(status: SessionStatus) -> Self {
                Self::over_sink(status, MemorySink::default())
            }

            /// [`Rig::over`] with saved state going to `sink`.
            fn over_sink(status: SessionStatus, sink: MemorySink) -> Self {
                let host = ScriptedHost::new();
                host.script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
                let services =
                    services_sending(sink.clone(), host.clone(), FakeTimer::default(), []);
                let mut app = app_over(&["/work/api"]);
                app.sessions =
                    sessions(&[(1, 1, "one", status), (2, 1, "two", SessionStatus::Working)]);
                app.selected = Some(Selected::Session(SessionId(1)));
                app.next_poll = Some(SECOND);
                Self {
                    app,
                    services,
                    sink,
                    host,
                }
            }

            fn event(&mut self, event: &Event) {
                self.app.handle_event(event, &mut self.services);
            }

            fn press(&mut self, code: KeyCode) {
                self.event(&key(code, KeyModifiers::NONE));
            }

            fn press_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
                self.event(&key(code, modifiers));
            }

            fn type_text(&mut self, text: &str) {
                type_chars(&mut self.app, &mut self.services, text);
            }

            fn paste(&mut self, text: &str) {
                self.event(&Event::Paste(text.to_string()));
            }

            /// `p`, then the text `text`.
            fn open_with(&mut self, text: &str) {
                self.press(KeyCode::Char('p'));
                self.type_text(text);
            }

            fn quick(&self) -> &QuickPrompt {
                match &self.app.mode {
                    Mode::QuickPrompt(quick) => quick,
                    other => panic!("expected the Quick prompt input, found {other:?}"),
                }
            }

            /// What the open input holds, as it would be sent.
            fn typed(&self) -> Option<String> {
                self.quick()
                    .editor
                    .submission()
                    .map(|prompt| prompt.as_str().to_string())
            }

            fn sent(&self) -> Vec<(Handle, String)> {
                self.host.sent()
            }

            fn tick(&mut self, at: Duration) {
                self.app.tick(at, &mut self.services);
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            fn notice_lines(&self) -> Vec<String> {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect()
            }

            /// The screen at `width` x `height`, one trimmed string per row.
            fn rows(&mut self, width: u16, height: u16) -> Vec<String> {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|frame| {
                        let _ = crate::ui::render::render(frame, &mut self.app, &self.services);
                    })
                    .unwrap();
                let buffer = terminal.backend().buffer();
                (0..height)
                    .map(|y| {
                        (0..width)
                            .map(|x| buffer[(x, y)].symbol())
                            .collect::<String>()
                            .trim_end()
                            .to_string()
                    })
                    .collect()
            }
        }

        #[test]
        fn p_on_running_session_opens_input_named_after_it() {
            for status in [
                SessionStatus::Starting,
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
            ] {
                let mut rig = Rig::over(status);
                rig.press(KeyCode::Char('p'));
                let quick = rig.quick();
                assert_eq!(quick.target, SessionId(1), "{status:?}");
                assert_eq!(quick.name, "one", "{status:?}");
                assert!(quick.editor.is_empty(), "{status:?}");
                assert!(quick.errors.is_empty(), "{status:?}");
                // Opening writes nothing and asks nothing of the host.
                assert!(rig.sink.saved().is_empty(), "{status:?}");
                assert!(rig.host.calls().is_empty(), "{status:?}");
            }

            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.press(KeyCode::Char('p'));
            let rows = rig.rows(80, 24);
            assert!(
                rows.iter().any(|row| row.contains("Prompt to \"one\"")),
                "{rows:#?}"
            );
            assert_eq!(
                rows.last().map(String::as_str),
                Some("Enter Send  Ctrl+J New line  Esc Cancel")
            );
        }

        #[test]
        fn esc_discards_and_next_input_is_empty() {
            let mut rig = Rig::over(SessionStatus::Working);
            rig.open_with("half a thought");
            assert_eq!(rig.typed().as_deref(), Some("half a thought"));

            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));

            rig.press(KeyCode::Char('p'));
            assert!(rig.quick().editor.is_empty());
            assert!(rig.sent().is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn empty_confirm_closes_and_sends_nothing() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.press(KeyCode::Char('p'));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.notices.is_empty());

            // Spaces, tabs, and line breaks alone are no prompt either.
            rig.open_with("  \t ");
            rig.press_with(KeyCode::Char('j'), KeyModifiers::CONTROL);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.notices.is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn sent_notice_closes_input_and_keeps_selection() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.open_with("yes, run the tests");
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.notice_lines(), ["Prompt sent to \"one\"."]);
            assert_eq!(
                rig.sent(),
                [(Handle::of(SessionId(1)), "yes, run the tests".to_string())]
            );
            // The row's status is the detection's to change, never the send's.
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            // A send is not a change of saved state.
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn working_low_confidence_waiting_idle_send_at_once() {
            for status in [
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
            ] {
                let mut rig = Rig::over(status);
                if status == SessionStatus::Working {
                    // A screen the adapter cannot decide on: Working with low confidence.
                    put_screen(&rig.host, 1, "undecidable");
                }
                rig.open_with("go on");
                rig.press(KeyCode::Enter);
                assert_eq!(rig.app.mode, Mode::Browse, "{status:?}");
                assert_eq!(
                    rig.sent(),
                    [(Handle::of(SessionId(1)), "go on".to_string())],
                    "{status:?}"
                );
                assert_eq!(rig.status(1), status, "{status:?}");
            }
        }

        #[test]
        fn over_limit_paste_shows_limit_message_text_unchanged() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.open_with("abc");

            rig.paste(&"x".repeat(50_000));
            assert_eq!(rig.quick().errors, [prompt_limit_line()]);
            assert_eq!(rig.typed().as_deref(), Some("abc"));
            assert!(rig.sent().is_empty());

            // The next key that edits clears the message, and the text takes what fits.
            rig.type_text("d");
            assert!(rig.quick().errors.is_empty());
            assert_eq!(rig.typed().as_deref(), Some("abcd"));
            rig.paste(&"y".repeat(49_996));
            assert!(rig.quick().errors.is_empty());
            assert_eq!(rig.typed().map(|text| text.chars().count()), Some(50_000));
            rig.type_text("z");
            assert_eq!(rig.quick().errors, [prompt_limit_line()]);
            assert_eq!(rig.typed().map(|text| text.chars().count()), Some(50_000));
        }

        #[test]
        fn p_with_no_projects_does_nothing() {
            let mut app = App::new(Vec::new());
            let mut services = services();
            app.handle_event(&char_key('p'), &mut services);
            assert_eq!(app.mode, Mode::Browse);
            assert!(app.notices.is_empty());
            assert_eq!(app.selected, None);
        }

        #[test]
        fn two_prompts_are_two_sends_in_order() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.open_with("first");
            rig.press(KeyCode::Enter);
            rig.open_with("second");
            rig.press(KeyCode::Enter);

            let handle = Handle::of(SessionId(1));
            assert_eq!(
                rig.sent(),
                [
                    (handle.clone(), "first".to_string()),
                    (handle, "second".to_string())
                ]
            );
            let sends = rig
                .host
                .calls()
                .iter()
                .filter(|call| matches!(call, HostCall::SendText { .. }))
                .count();
            assert_eq!(sends, 2);
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        #[test]
        fn status_changes_never_close_input_or_touch_text() {
            let mut rig = Rig::over(SessionStatus::Working);
            put_screen(&rig.host, 1, "idle");
            rig.open_with("keep me");
            let before = rig.app.mode.clone();

            for at in [SECOND, ms(1500), ms(2000), ms(2500)] {
                rig.tick(at);
            }

            // The row changed under the input; the input did not notice.
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert!(!rig.sink.saved().is_empty());
            assert_eq!(rig.app.mode, before);
            assert_eq!(rig.typed().as_deref(), Some("keep me"));

            // It still sends, to the row as it is now.
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.sent(),
                [(Handle::of(SessionId(1)), "keep me".to_string())]
            );
        }

        #[test]
        fn starting_session_holds_prompt_and_sends_nothing() {
            let mut rig = Rig::over(SessionStatus::Starting);
            rig.open_with("do it when ready");
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(
                rig.notice_lines(),
                ["Prompt held for \"one\"; it will be sent when the agent is ready."]
            );
            // Held in memory and in one save, and never sent.
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                Some(prompt("do it when ready"))
            );
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(
                rig.sink.saved_prompt(1),
                Some(Some("do it when ready".to_string()))
            );
            assert_eq!(rig.sink.saved_prompt(2), Some(None));
            assert!(rig.sent().is_empty());
            // The row's status is the detection's, not the hold's.
            assert_eq!(rig.status(1), SessionStatus::Starting);
        }

        #[test]
        fn second_hold_refused_text_kept() {
            let mut rig = Rig::over(SessionStatus::Starting);
            rig.open_with("first");
            rig.press(KeyCode::Enter);
            rig.app.notices.clear();

            rig.open_with("second");
            rig.press(KeyCode::Enter);

            assert_eq!(rig.quick().errors, [prompt_already_held_line("one")]);
            assert_eq!(rig.typed().as_deref(), Some("second"));
            // The first prompt is still the held one, and nothing more was saved or sent.
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                Some(prompt("first"))
            );
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(rig.sink.saved_prompt(1), Some(Some("first".to_string())));
            assert!(rig.sent().is_empty());
            assert!(rig.app.notices.is_empty());

            // The next key that edits clears the message.
            rig.type_text("!");
            assert!(rig.quick().errors.is_empty());
            assert_eq!(rig.typed().as_deref(), Some("second!"));
        }

        #[test]
        fn left_starting_with_hold_takes_immediate_prompt() {
            let mut rig = Rig::over(SessionStatus::Starting);
            rig.open_with("held one");
            rig.press(KeyCode::Enter);
            rig.app.notices.clear();

            // The agent moved on to Working: the next prompt goes out at once, and the held
            // one stays held for the first Idle.
            rig.app.sessions =
                rig.app
                    .sessions
                    .with_displayed(&[(SessionId(1), SessionStatus::Working, 5)]);
            rig.open_with("right now");
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_lines(), ["Prompt sent to \"one\"."]);
            assert_eq!(
                rig.sent(),
                [(Handle::of(SessionId(1)), "right now".to_string())]
            );
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                Some(prompt("held one"))
            );
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn hold_whose_save_fails_keeps_input_open_and_holds_nothing() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let mut rig = Rig::over_sink(SessionStatus::Starting, sink.clone());
            rig.open_with("cannot save this");
            rig.press(KeyCode::Enter);

            let expected = save_failed_lines(
                &rig.services.location,
                &io::Error::other("No space left on device (os error 28)"),
            );
            assert_eq!(rig.quick().errors, expected);
            assert_eq!(rig.typed().as_deref(), Some("cannot save this"));
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                None
            );
            assert!(rig.sent().is_empty());
            assert!(rig.app.notices.is_empty());

            // Once the disk has room, Enter holds it.
            sink.heal();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                Some(prompt("cannot save this"))
            );
        }

        #[test]
        fn hold_whose_save_is_unconfirmed_is_held_with_a_warning() {
            let sink = MemorySink::failing(true, "sync failed");
            let mut rig = Rig::over_sink(SessionStatus::Starting, sink.clone());
            rig.open_with("in place");
            rig.press(KeyCode::Enter);

            // The new file is in place, so the prompt is held and the input is closed.
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                Some(prompt("in place"))
            );
            assert_eq!(rig.app.notices.len(), 2);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                rig.app.notices[1].lines,
                ["Prompt held for \"one\"; it will be sent when the agent is ready."]
            );
            assert!(rig.sent().is_empty());
        }

        /// The input half: the form half is with the form tests.
        #[test]
        fn ctrl_c_in_input_and_form_quits_writing_nothing() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.open_with("unsent");
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(rig.app.should_quit);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sent().is_empty());
        }

        /// Whether any call asked the host to send text.
        fn sent_anything(rig: &Rig) -> bool {
            rig.host
                .calls()
                .iter()
                .any(|call| matches!(call, HostCall::SendText { .. }))
        }

        /// Contract rows 3 and 7: the agent ended while the input was open. The text stays, and
        /// nothing is written to the host or to saved state.
        #[test]
        fn exited_after_open_refused_no_host_write() {
            let ended = [
                ("no server", Liveness::NoServer),
                ("pane gone", listing(&[(2, 8, false)])),
                ("pane dead", listing(&[(1, 7, true), (2, 8, false)])),
            ];
            for status in [SessionStatus::Working, SessionStatus::Starting] {
                for (what, liveness) in &ended {
                    let mut rig = Rig::over(status);
                    rig.open_with("still wanted");
                    rig.host.script_liveness([liveness.clone()]);
                    rig.press(KeyCode::Enter);

                    let label = format!("{status:?}, {what}");
                    assert_eq!(rig.quick().errors, [prompt_exited_line("one")], "{label}");
                    assert_eq!(rig.typed().as_deref(), Some("still wanted"), "{label}");
                    assert!(!sent_anything(&rig), "{label}");
                    assert!(rig.sink.saved().is_empty(), "{label}");
                    assert!(rig.app.notices.is_empty(), "{label}");
                    assert_eq!(
                        rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                        None,
                        "{label}"
                    );
                }
            }

            // The row shows Exited by now: the same refusal, even though the host still lists it.
            let mut rig = Rig::over(SessionStatus::Idle);
            rig.open_with("still wanted");
            rig.app.sessions =
                rig.app
                    .sessions
                    .with_displayed(&[(SessionId(1), SessionStatus::Exited, 9)]);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.quick().errors, [prompt_exited_line("one")]);
            assert_eq!(rig.typed().as_deref(), Some("still wanted"));
            assert!(!sent_anything(&rig));

            // The session is gone altogether.
            let mut rig = Rig::over(SessionStatus::Idle);
            rig.open_with("still wanted");
            rig.app.sessions = sessions(&[(2, 1, "two", SessionStatus::Working)]);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.quick().errors, [prompt_exited_line("one")]);
            assert!(!sent_anything(&rig));

            // Esc discards the text, as the message says.
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        /// One `liveness()` call before the send, and none for an empty text.
        #[test]
        fn confirm_asks_the_host_once_before_sending() {
            let mut rig = Rig::over(SessionStatus::Idle);
            rig.open_with("hello");
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.host.calls(),
                [
                    HostCall::Liveness,
                    HostCall::SendText {
                        handle: Handle::of(SessionId(1)),
                        text: "hello".to_string()
                    }
                ]
            );
        }

        #[test]
        fn exited_row_opens_no_input() {
            let mut rig = Rig::over(SessionStatus::Exited);
            rig.press(KeyCode::Char('p'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.notice_lines(),
                ["\"one\" has exited; press Enter to view its last output, or X to delete it."]
            );
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn stopping_row_opens_no_input() {
            for delete in [false, true] {
                let mut rig = Rig::over(SessionStatus::Working);
                if delete {
                    rig.app.pending_delete.insert(
                        SessionId(1),
                        DeleteIntent {
                            choice: DeleteChoice::Keep,
                            told_changed: 0,
                            told_unmerged: 0,
                        },
                    );
                } else {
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
                }
                rig.press(KeyCode::Char('p'));
                assert_eq!(rig.app.mode, Mode::Browse, "delete: {delete}");
                assert_eq!(
                    rig.notice_lines(),
                    ["\"one\" is being stopped; wait until it shows Exited."],
                    "delete: {delete}"
                );
                assert!(rig.host.calls().is_empty(), "delete: {delete}");
            }
        }

        /// Row 2: a stop that started while the input was open refuses the send, with no host
        /// call at all.
        #[test]
        fn stop_started_under_the_input_refuses_the_send() {
            let mut rig = Rig::over(SessionStatus::Working);
            rig.open_with("keep me");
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
            rig.press(KeyCode::Enter);

            assert_eq!(rig.quick().errors, [session_stopping_line("one")]);
            assert_eq!(rig.typed().as_deref(), Some("keep me"));
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        /// A listing that failed is a host failure with the host's own text, never "exited".
        #[test]
        fn unknown_liveness_at_confirm_is_host_failure() {
            let mut rig = Rig::over(SessionStatus::Working);
            rig.open_with("try me");
            rig.host.script_liveness([unknown("tmux went away")]);
            rig.press(KeyCode::Enter);

            assert_eq!(
                rig.quick().errors,
                [prompt_send_failed_line("one", "tmux went away")]
            );
            assert_eq!(rig.typed().as_deref(), Some("try me"));
            assert!(!sent_anything(&rig));
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty());

            // The host answers again: the same text goes out.
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.sent(),
                [(Handle::of(SessionId(1)), "try me".to_string())]
            );
        }

        /// Row 7': the host's error text is shown as it came, the text is kept, and nothing of the
        /// text is in the message.
        #[test]
        fn host_send_failure_keeps_text_and_shows_error_verbatim() {
            let secret = "SENTINEL-text-91c2\nsecond line";
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.host
                .push_send(Err(send_failure("no such pane: =oxherd-1:")));
            rig.open_with("SENTINEL-text-91c2");
            rig.press_with(KeyCode::Char('j'), KeyModifiers::CONTROL);
            rig.type_text("second line");
            rig.press(KeyCode::Enter);

            assert_eq!(
                rig.quick().errors,
                [prompt_send_failed_line("one", "no such pane: =oxherd-1:")]
            );
            assert_eq!(
                rig.quick().errors,
                [
                    "Could not send to \"one\": no such pane: =oxherd-1:. Nothing was sent; your text is still here. Try again, or Esc to discard it."
                ]
            );
            assert!(
                rig.quick()
                    .errors
                    .iter()
                    .all(|line| !line.contains("SENTINEL"))
            );
            assert_eq!(rig.typed().as_deref(), Some(secret));
            assert!(rig.sent().is_empty());
            assert!(rig.app.notices.is_empty());
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.status(1), SessionStatus::Waiting);

            // Try again: the whole text goes out, and the input closes.
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.sent(), [(Handle::of(SessionId(1)), secret.to_string())]);
            assert_eq!(rig.notice_lines(), ["Prompt sent to \"one\"."]);
        }

        /// D9: a session that was Starting and is ready (Working `?`) takes a Quick prompt at once,
        /// with no selection warning, and nothing is held.
        #[test]
        fn quick_prompt_to_working_antigravity_is_sent_at_once_without_warning() {
            let mut rig = Rig::over(SessionStatus::Starting);
            rig.services.adapter = crate::ui::testing::adapter_with_readiness;
            put_screen(&rig.host, 1, "ready");
            rig.tick(SECOND);
            rig.tick(ms(1500));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            assert!(!rig.app.observations[&SessionId(1)].selection);

            rig.open_with("add a test");
            let warned = rig
                .rows(80, 24)
                .iter()
                .any(|row| row.contains("is asking for a selection"));
            assert!(!warned);
            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.sent(),
                [(Handle::of(SessionId(1)), "add a test".to_string())]
            );
            assert_eq!(rig.notice_lines(), ["Prompt sent to \"one\"."]);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().pending_prompt,
                None
            );
        }

        /// FR-013: a Waiting Antigravity session gets the same selection warning as Claude Code.
        #[test]
        fn quick_prompt_to_waiting_antigravity_warns() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            rig.services.adapter = crate::ui::tests::bell::antigravity_adapter;
            let rows = crate::ui::tests::bell::antigravity_sample("waiting-permission-command");
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            rig.host.set_screen(&Handle::of(SessionId(1)), &rows);
            rig.open_with("2");
            rig.tick(SECOND);
            assert!(rig.app.observations[&SessionId(1)].selection);
            let warned = rig
                .rows(80, 24)
                .iter()
                .any(|row| row.contains("\"one\" is asking for a selection"));
            assert!(warned);
            assert_eq!(rig.typed().as_deref(), Some("2"));
        }

        /// The panel shows the warning only while the latest screen is a selection dialog, and
        /// the text is never touched by it.
        #[test]
        fn selection_warning_follows_screen_and_keeps_text() {
            // The line is clipped at the border, so its start is what shows.
            let shown = |rig: &mut Rig| {
                rig.rows(80, 24)
                    .iter()
                    .any(|row| row.contains("\"one\" is asking for a selection"))
            };

            let mut rig = Rig::over(SessionStatus::Waiting);
            put_screen(&rig.host, 1, "waiting");
            rig.open_with("typed so far");
            assert!(!rig.app.observations.contains_key(&SessionId(1)));
            assert!(!shown(&mut rig));

            // The first observation sees the dialog.
            rig.tick(SECOND);
            assert!(rig.app.observations[&SessionId(1)].selection);
            assert!(shown(&mut rig));
            assert_eq!(rig.typed().as_deref(), Some("typed so far"));
            assert!(rig.quick().errors.is_empty());

            // It is gone with the screen, and the input is untouched.
            put_screen(&rig.host, 1, "idle");
            rig.tick(ms(1500));
            assert!(!rig.app.observations[&SessionId(1)].selection);
            assert!(!shown(&mut rig));
            assert_eq!(rig.typed().as_deref(), Some("typed so far"));

            // A dialog again, then no screen at all: no warning.
            put_screen(&rig.host, 1, "waiting question");
            rig.tick(ms(2000));
            assert!(rig.app.observations[&SessionId(1)].selection);
            rig.host
                .script_screens([Screens::Captured(Default::default())]);
            rig.tick(ms(2500));
            assert!(!rig.app.observations[&SessionId(1)].selection);
            assert!(!shown(&mut rig));
            assert_eq!(rig.typed().as_deref(), Some("typed so far"));
        }

        /// A selection that is on screen when the host cannot be asked is not claimed any more.
        #[test]
        fn selection_is_cleared_when_the_session_is_not_alive_this_tick() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            put_screen(&rig.host, 1, "waiting");
            rig.tick(SECOND);
            assert!(rig.app.observations[&SessionId(1)].selection);

            rig.host.script_liveness([unknown("no answer")]);
            rig.tick(ms(1500));
            assert!(!rig.app.observations[&SessionId(1)].selection);
        }

        #[test]
        fn warning_never_blocks_send() {
            let mut rig = Rig::over(SessionStatus::Waiting);
            put_screen(&rig.host, 1, "waiting question");
            rig.open_with("2");
            rig.tick(SECOND);
            assert!(rig.app.observations[&SessionId(1)].selection);

            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.sent(), [(Handle::of(SessionId(1)), "2".to_string())]);
            assert_eq!(rig.notice_lines(), ["Prompt sent to \"one\"."]);
        }
    }

    mod bell {
        use super::*;

        use crate::adapters::antigravity::{Antigravity, StatusMode};
        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_counts::{SessionCounts, StatusCounts};
        use crate::session_host::fake::{ScriptedHost, listing, listing_named};
        use crate::ui::terminal::{BellOutput, RecordingBell};
        use crate::ui::testing::{FakeTimer, put_screen, services_full, session_of, sessions};

        pub(super) struct Rig {
            pub(super) app: App,
            pub(super) services: Services,
            pub(super) host: ScriptedHost,
            pub(super) bell: RecordingBell,
        }

        impl Rig {
            /// One project `/work/api` with `one` Working and `old` Exited; the first poll is
            /// due at 500 ms.
            pub(super) fn new() -> Self {
                Self::starting_as(SessionStatus::Working)
            }

            /// [`Rig::new`] with `one` saved as `status`.
            fn starting_as(status: SessionStatus) -> Self {
                let host = ScriptedHost::new();
                let bell = RecordingBell::default();
                let mut services = services_full(
                    MemorySink::default(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                services.bell = Box::new(bell.clone());
                let mut app = app_over(&["/work/api"]);
                app.sessions =
                    sessions(&[(1, 1, "one", status), (2, 1, "old", SessionStatus::Exited)]);
                app.next_poll = Some(ms(500));
                host.script_liveness([listing(&[(1, 7, false)])]);
                Self {
                    app,
                    services,
                    host,
                    bell,
                }
            }

            /// The screen of `one` starts with `first_row` from now on.
            pub(super) fn show(&self, first_row: &str) {
                put_screen(&self.host, 1, first_row);
            }

            /// The screen of `one` is the Antigravity sample `name` from now on.
            fn show_sample(&self, name: &str) {
                let rows = antigravity_sample(name);
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                self.host.set_screen(&Handle::of(SessionId(1)), &rows);
            }

            /// One observation tick at `at`; returns the rings it made.
            pub(super) fn tick(&mut self, at: u64) -> usize {
                let before = self.bell.rings();
                self.app.tick(ms(at), &mut self.services);
                self.bell.rings() - before
            }

            pub(super) fn status(&self) -> SessionStatus {
                self.app.sessions.get(SessionId(1)).unwrap().status
            }

            /// Two ticks (500 ms and 1.0 s) that agree with what `one` shows, so its baseline is
            /// decided and a later change is a real one.
            pub(super) fn settle(&mut self, screen: &str) {
                self.show(screen);
                assert_eq!(self.tick(500), 0);
                assert_eq!(self.tick(1000), 0);
                assert!(self.app.observations[&SessionId(1)].decided);
            }
        }

        pub(super) fn antigravity_adapter(_: ToolId) -> &'static dyn AgentTool {
            ToolId::Antigravity.adapter()
        }

        static REDUCED: Antigravity = Antigravity::new(StatusMode::Reduced);

        pub(super) fn reduced_antigravity(_: ToolId) -> &'static dyn AgentTool {
            &REDUCED
        }

        /// The header and the rows of the authored sample `name` in `tests/samples/<tool>/`.
        fn sample_parts(tool: &str, name: &str) -> (String, Vec<String>) {
            let path = format!(
                "{}/tests/samples/{tool}/{name}.screen",
                env!("CARGO_MANIFEST_DIR")
            );
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
            let (header, rows) = text
                .split_once("\n---\n")
                .unwrap_or_else(|| panic!("{path}: no header"));
            (
                header.to_string(),
                rows.lines().map(str::to_string).collect(),
            )
        }

        /// The rows of the authored sample `name` in `tests/samples/antigravity/`, after the header.
        pub(super) fn antigravity_sample(name: &str) -> Vec<String> {
            sample_parts("antigravity", name).1
        }

        /// The rows of the sample `name` in `tests/samples/claude_code/`, after the header.
        fn claude_code_sample(name: &str) -> Vec<String> {
            sample_parts("claude_code", name).1
        }

        /// The `question:` header of the Antigravity sample `name`.
        fn antigravity_question(name: &str) -> String {
            sample_parts("antigravity", name)
                .0
                .lines()
                .find_map(|line| line.strip_prefix("question: "))
                .unwrap_or_else(|| panic!("{name}: no question header"))
                .to_string()
        }

        /// The real adapter of each tool, as the shipped lookup answers.
        fn real_adapter(tool: ToolId) -> &'static dyn AgentTool {
            tool.adapter()
        }

        /// Sets the screen of session `id` to `rows`.
        fn show_rows(host: &ScriptedHost, id: u64, rows: &[String]) {
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            host.set_screen(&Handle::of(SessionId(id)), &rows);
        }

        /// A rig over the real Antigravity adapter with `one` Working on `working-activity`, its
        /// baseline decided, and no ring so far.
        fn working_antigravity_rig() -> Rig {
            let mut rig = Rig::new();
            rig.services.adapter = antigravity_adapter;
            rig.show_sample("working-activity");
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.tick(1000), 0);
            assert_eq!(rig.status(), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].decided);
            rig
        }

        #[test]
        fn reduced_antigravity_never_waits_idles_or_rings() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = reduced_antigravity;
            let mut at = 500;
            let mut statuses = Vec::new();
            for name in [
                "starting-blank",
                "starting-login",
                "starting-first-run",
                "starting-trust",
                "starting-loading",
                "unknown-shape",
                "permission-like",
                "ready-empty",
                "ready-extra-lines",
                "ready-typed",
                "permission-like",
                "unknown-shape",
                "starting-blank",
            ] {
                let rows = antigravity_sample(name);
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                rig.host.set_screen(&Handle::of(SessionId(1)), &rows);
                for _ in 0..4 {
                    let rings = rig.tick(at);
                    assert_eq!(rings, 0, "{name} at {at} ms rang the bell");
                    at += 500;
                    statuses.push((name, rig.status()));
                }
            }
            for (name, status) in &statuses {
                assert!(
                    !matches!(status, SessionStatus::Waiting | SessionStatus::Idle),
                    "{name} showed {status:?}"
                );
            }
            let start = statuses
                .iter()
                .position(|(name, _)| *name == "ready-empty")
                .unwrap();
            assert!(
                statuses[..start]
                    .iter()
                    .all(|(_, status)| *status == SessionStatus::Starting),
                "a screen that is not ready leaves Starting: {statuses:?}"
            );
            assert_eq!(rig.status(), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            assert_eq!(rig.bell.rings(), 0);
        }

        /// Plays the samples `names` in order at 500 ms ticks, from `*at`: each sample is shown for
        /// two observations. Returns the status after the first and after the second one, and the
        /// rings made.
        fn play_samples(
            rig: &mut Rig,
            at: &mut u64,
            names: &[&'static str],
        ) -> Vec<(&'static str, SessionStatus, SessionStatus, usize)> {
            names
                .iter()
                .map(|&name| {
                    rig.show_sample(name);
                    *at += 500;
                    let mut rings = rig.tick(*at);
                    let first = rig.status();
                    *at += 500;
                    rings += rig.tick(*at);
                    (name, first, rig.status(), rings)
                })
                .collect()
        }

        #[test]
        fn full_antigravity_login_and_trust_stay_starting() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = antigravity_adapter;
            let mut at = 0;
            for name in [
                "starting-blank",
                "starting-login",
                "starting-first-run",
                "starting-trust",
                "starting-loading",
                "unknown-shape",
                "permission-like",
                "starting-blank",
            ] {
                for (_, first, second, rings) in play_samples(&mut rig, &mut at, &[name]) {
                    assert_eq!(first, SessionStatus::Starting, "{name}");
                    assert_eq!(second, SessionStatus::Starting, "{name}");
                    assert_eq!(rings, 0, "{name}");
                }
            }
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn full_antigravity_ready_idle_leaves_starting_for_idle() {
            for name in ["ready-empty", "ready-extra-lines", "ready-typed"] {
                let mut rig = Rig::starting_as(SessionStatus::Starting);
                rig.services.adapter = antigravity_adapter;
                let mut at = 0;
                let played = play_samples(&mut rig, &mut at, &[name]);
                assert_eq!(
                    played,
                    [(name, SessionStatus::Starting, SessionStatus::Idle, 0)]
                );
                assert!(
                    !rig.app.observations[&SessionId(1)].low_confidence,
                    "{name}"
                );
                assert_eq!(rig.bell.rings(), 0, "{name}: no bell from Starting");
            }
        }

        /// FR-020, SC-013: a screen that is ready but that the adapter cannot decide leaves Starting
        /// as Working `?`, as in 012.
        #[test]
        fn full_antigravity_ready_unknown_is_working_marked() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = antigravity_adapter;
            // An input row among the last 8 rows, and a live dialog that contradicts a spinner.
            rig.host.set_screen(
                &Handle::of(SessionId(1)),
                &[
                    "⠋ Compiling… (esc to interrupt)",
                    "│ >                  │",
                    "Allow it?",
                    "❯ 1. Yes",
                    "  2. No",
                ],
            );
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.status(), SessionStatus::Starting);
            assert_eq!(rig.tick(1000), 0);
            assert_eq!(rig.status(), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            assert!(!rig.app.observations[&SessionId(1)].selection);
            assert_eq!(rig.bell.rings(), 0);
        }

        /// Quickstart scenario A, without the bell and jump checks.
        #[test]
        fn full_antigravity_working_waiting_idle_sequence() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = antigravity_adapter;
            let mut at = 0;
            let played = play_samples(
                &mut rig,
                &mut at,
                &[
                    "ready-empty",
                    "working-activity",
                    "waiting-permission-command",
                    "working-activity",
                    "ready-empty",
                ],
            );
            let shown: Vec<_> = played
                .iter()
                .map(|&(name, before, after, _)| (name, before, after))
                .collect();
            assert_eq!(
                shown,
                [
                    ("ready-empty", SessionStatus::Starting, SessionStatus::Idle),
                    (
                        "working-activity",
                        SessionStatus::Idle,
                        SessionStatus::Working
                    ),
                    (
                        "waiting-permission-command",
                        SessionStatus::Working,
                        SessionStatus::Waiting
                    ),
                    (
                        "working-activity",
                        SessionStatus::Waiting,
                        SessionStatus::Working
                    ),
                    ("ready-empty", SessionStatus::Working, SessionStatus::Idle),
                ]
            );
        }

        /// US2, FR-009: Working to Waiting rings once, on the tick that shows the row.
        #[test]
        fn full_antigravity_waiting_rings_once() {
            let mut rig = working_antigravity_rig();
            rig.show_sample("waiting-permission-command");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            assert_eq!(rig.status(), SessionStatus::Working);
            assert_eq!(rig.tick(2000), 1, "the tick that shows the row");
            assert_eq!(rig.status(), SessionStatus::Waiting);
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.tick(3000), 0);
            assert_eq!(rig.bell.rings(), 1);
        }

        /// US2, FR-009: only Working to Waiting or Idle rings; Starting, Waiting, and Idle as a
        /// starting point stay silent, as for Claude Code.
        #[test]
        fn full_antigravity_idle_bell_follows_006_rule() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = antigravity_adapter;
            let mut at = 0;
            let played = play_samples(
                &mut rig,
                &mut at,
                &[
                    "ready-empty",
                    "working-activity",
                    "waiting-permission-command",
                    "ready-empty",
                    "working-activity",
                    "ready-empty",
                ],
            );
            let shown: Vec<_> = played
                .iter()
                .map(|&(name, _, status, rings)| (name, status, rings))
                .collect();
            assert_eq!(
                shown,
                [
                    ("ready-empty", SessionStatus::Idle, 0),
                    ("working-activity", SessionStatus::Working, 0),
                    ("waiting-permission-command", SessionStatus::Waiting, 1),
                    ("ready-empty", SessionStatus::Idle, 0),
                    ("working-activity", SessionStatus::Working, 0),
                    ("ready-empty", SessionStatus::Idle, 1),
                ]
            );
            assert_eq!(rig.bell.rings(), 2);
        }

        /// US2, FR-009: with the bell off the rows are the same and nothing rings.
        #[test]
        fn full_antigravity_bell_off_is_silent() {
            let run = |bell_enabled: bool| {
                let mut rig = Rig::starting_as(SessionStatus::Starting);
                rig.services.adapter = antigravity_adapter;
                rig.app.settings.bell_enabled = bell_enabled;
                let mut at = 0;
                let played = play_samples(
                    &mut rig,
                    &mut at,
                    &[
                        "ready-empty",
                        "working-activity",
                        "waiting-permission-command",
                        "working-activity",
                        "ready-empty",
                    ],
                );
                (rig, played)
            };
            let (heard, heard_played) = run(true);
            let (silent, silent_played) = run(false);
            assert_eq!(heard.bell.rings(), 2);
            assert_eq!(silent.bell.rings(), 0);
            fn statuses(
                played: &[(&'static str, SessionStatus, SessionStatus, usize)],
            ) -> Vec<(&'static str, SessionStatus, SessionStatus)> {
                played
                    .iter()
                    .map(|&(name, first, second, _)| (name, first, second))
                    .collect()
            }
            assert_eq!(statuses(&heard_played), statuses(&silent_played));
            assert_eq!(heard.app.sessions, silent.app.sessions);
            assert_eq!(
                heard.app.preview_lines(SessionId(1)),
                silent.app.preview_lines(SessionId(1))
            );
            assert_eq!(silent.app.bell.last_rung, None);
        }

        /// SC-006: a screen that shows for one observation only changes no row, rings nothing, and
        /// leaves the preview alone.
        #[test]
        fn full_antigravity_flicker_shows_nothing_and_rings_nothing() {
            for flicker in [
                "waiting-permission-command",
                "waiting-question",
                "waiting-choice",
                "ready-empty",
            ] {
                let mut rig = working_antigravity_rig();
                let before = rig.app.preview_lines(SessionId(1)).map(<[String]>::to_vec);
                rig.show_sample(flicker);
                assert_eq!(rig.tick(1500), 0, "{flicker}");
                assert_eq!(rig.status(), SessionStatus::Working, "{flicker}");
                rig.show_sample("working-activity");
                assert_eq!(rig.tick(2000), 0, "{flicker}");
                assert_eq!(rig.tick(2500), 0, "{flicker}");
                assert_eq!(rig.status(), SessionStatus::Working, "{flicker}");
                assert_eq!(
                    rig.app.preview_lines(SessionId(1)).map(<[String]>::to_vec),
                    before,
                    "{flicker}"
                );
                assert_eq!(rig.bell.rings(), 0, "{flicker}");
            }
        }

        /// FR-011: the preview of a Waiting Antigravity row starts at the question row, for every
        /// kind of dialog; before the row shows Waiting it is the tail.
        #[test]
        fn full_antigravity_preview_starts_at_question_row() {
            for name in [
                "waiting-permission-command",
                "waiting-question",
                "waiting-choice",
            ] {
                let mut rig = working_antigravity_rig();
                rig.show_sample(name);
                rig.tick(1500);
                let tail = rig.app.preview_lines(SessionId(1)).unwrap().to_vec();
                assert_ne!(tail[0].trim(), antigravity_question(name), "{name}");
                rig.tick(2000);
                assert_eq!(rig.status(), SessionStatus::Waiting, "{name}");
                let lines = rig.app.preview_lines(SessionId(1)).unwrap();
                assert_eq!(lines[0].trim(), antigravity_question(name), "{name}");
                assert!(lines.len() > 1 && lines.len() <= 5, "{name}: {lines:?}");
            }
        }

        /// `n` sessions of project 1, odd ids Claude Code and even ids Antigravity, Working on the
        /// working screen of their tool, over the real adapters. The baseline is decided and
        /// nothing rang. The next tick to use is 5.
        fn mixed_fleet(n: u64) -> Fleet {
            let mut fleet = Fleet::new(n, ms(500));
            fleet.services.adapter = real_adapter;
            fleet.app.sessions = (1..=n).fold(SessionList::default(), |list, id| {
                list.with_added(session_of(
                    mixed_tool(id),
                    id,
                    1,
                    "agent",
                    SessionStatus::Working,
                ))
            });
            for id in 1..=n {
                show_mixed(&fleet, id, "working-thinking", "working-activity");
            }
            assert_eq!(fleet.tick(3), 0);
            assert_eq!(fleet.tick(4), 0);
            for id in 1..=n {
                assert!(fleet.app.observations[&SessionId(id)].decided);
                assert_eq!(fleet.status(id), SessionStatus::Working);
            }
            fleet
        }

        fn mixed_tool(id: u64) -> ToolId {
            if id % 2 == 1 {
                ToolId::ClaudeCode
            } else {
                ToolId::Antigravity
            }
        }

        /// Session `id` shows the Claude Code sample `claude` or the Antigravity sample `agy`,
        /// by its tool.
        fn show_mixed(fleet: &Fleet, id: u64, claude: &str, agy: &str) {
            let rows = match mixed_tool(id) {
                ToolId::ClaudeCode => claude_code_sample(claude),
                ToolId::Antigravity => antigravity_sample(agy),
            };
            show_rows(&fleet.host, id, &rows);
        }

        /// SC-007: ten agents of both tools finishing together, waiting or idle, ring one bell.
        #[test]
        fn full_antigravity_mixed_fleet_rings_once() {
            let mut fleet = mixed_fleet(10);
            for id in 1..=10 {
                if id <= 4 {
                    show_mixed(
                        &fleet,
                        id,
                        "waiting-permission-bash",
                        "waiting-permission-command",
                    );
                } else {
                    show_mixed(&fleet, id, "idle-empty", "ready-empty");
                }
            }
            assert_eq!(fleet.tick(5), 0, "first sighting");
            assert_eq!(fleet.tick(6), 1, "all ten shown: one bell");
            for tick in 7..=10 {
                assert_eq!(fleet.tick(tick), 0);
            }
            assert_eq!(fleet.bell.rings(), 1);
            let counts = fleet.counts();
            assert_eq!(counts.waiting, 4);
            assert_eq!(counts.idle, 6);
            assert_eq!(counts.working, 0);
        }

        /// A row never takes the status of the other tool: only the Antigravity rows wait, then
        /// only the Claude Code rows do, and each batch is counted for the right rows.
        #[test]
        fn full_antigravity_mixed_fleet_does_not_cross_status() {
            let mut fleet = mixed_fleet(6);
            for id in (2..=6).step_by(2) {
                show_mixed(&fleet, id, "", "waiting-permission-command");
            }
            fleet.tick(5);
            assert_eq!(fleet.tick(6), 1);
            for id in 1..=6 {
                let expected = if mixed_tool(id) == ToolId::Antigravity {
                    SessionStatus::Waiting
                } else {
                    SessionStatus::Working
                };
                assert_eq!(fleet.status(id), expected, "session {id}");
            }
            assert_eq!(fleet.counts().waiting, 3);
            assert_eq!(fleet.counts().working, 3);

            for id in (1..=5).step_by(2) {
                show_mixed(&fleet, id, "waiting-permission-bash", "");
            }
            fleet.tick(8);
            assert_eq!(fleet.tick(9), 1, "later than the interval: rings again");
            for id in 1..=6 {
                assert_eq!(fleet.status(id), SessionStatus::Waiting, "session {id}");
            }
            assert_eq!(fleet.bell.rings(), 2);
        }

        /// FR-010: `w` visits the Waiting rows of both tools in list order, wraps, and unfolds
        /// the folded project of the row it finds.
        #[test]
        fn full_antigravity_jump_visits_waiting_rows_in_order_and_wraps() {
            let mut fleet = Fleet::new(5, ms(500));
            fleet.services.adapter = real_adapter;
            fleet.app = app_over(&["/work/api", "/work/web"]);
            fleet.app.next_poll = Some(fleet.poll * 3);
            fleet.app.sessions = [
                (1, 1, ToolId::Antigravity),
                (2, 1, ToolId::ClaudeCode),
                (3, 1, ToolId::Antigravity),
                (4, 2, ToolId::ClaudeCode),
                (5, 2, ToolId::Antigravity),
            ]
            .into_iter()
            .fold(SessionList::default(), |list, (id, project, tool)| {
                list.with_added(session_of(
                    tool,
                    id,
                    project,
                    "agent",
                    SessionStatus::Working,
                ))
            });
            fleet.app.projects = fleet.app.projects.with_toggled_fold(ProjectId(2));
            for id in 1..=5 {
                show_rows(&fleet.host, id, &claude_code_sample("working-thinking"));
                if id % 2 == 1 && id != 4 {
                    show_rows(&fleet.host, id, &antigravity_sample("working-activity"));
                }
            }
            fleet.tick(3);
            fleet.tick(4);
            assert_eq!(fleet.bell.rings(), 0);
            // Waiting: 1 (Antigravity, project 1), 2 (Claude Code, project 1), 5 (Antigravity,
            // project 2, folded).
            show_rows(
                &fleet.host,
                1,
                &antigravity_sample("waiting-permission-command"),
            );
            show_rows(
                &fleet.host,
                2,
                &claude_code_sample("waiting-permission-bash"),
            );
            show_rows(&fleet.host, 5, &antigravity_sample("waiting-question"));
            fleet.tick(5);
            fleet.tick(6);
            let waiting: Vec<_> = (1..=5)
                .filter(|id| fleet.status(*id) == SessionStatus::Waiting)
                .collect();
            assert_eq!(waiting, [1, 2, 5]);
            assert!(fleet.app.projects.projects[1].folded);

            fleet.app.selected = None;
            let mut visited = Vec::new();
            for _ in 0..4 {
                fleet.app.handle_event(&char_key('w'), &mut fleet.services);
                visited.push(fleet.app.selected.clone());
            }
            assert_eq!(
                visited,
                [
                    Some(Selected::Session(SessionId(1))),
                    Some(Selected::Session(SessionId(2))),
                    Some(Selected::Session(SessionId(5))),
                    Some(Selected::Session(SessionId(1))),
                ]
            );
            assert!(
                !fleet.app.projects.projects[1].folded,
                "the project of row 5 is unfolded"
            );
        }

        /// Plays `name` on a Working row at 500 ms ticks from 1.5 s, and checks that the row shows
        /// Working with the `?` marker once the screen holds, and never Waiting or Idle, a bell,
        /// or a selection warning.
        fn assert_working_marked_for(name: &str) {
            let mut rig = working_antigravity_rig();
            rig.show_sample(name);
            for (at, marked) in [(1500, false), (2000, true), (2500, true), (3000, true)] {
                assert_eq!(rig.tick(at), 0, "{name} at {at} ms rang the bell");
                assert_eq!(rig.status(), SessionStatus::Working, "{name} at {at} ms");
                let observation = &rig.app.observations[&SessionId(1)];
                assert_eq!(observation.low_confidence, marked, "{name} at {at} ms");
                assert!(!observation.selection, "{name} at {at} ms");
            }
            assert_eq!(rig.bell.rings(), 0, "{name}");
            // Attach stays usable on the row.
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);
            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(1))), "{name}");
        }

        /// US3, SC-003: a screen the adapter cannot read after Starting is Working `?`, never
        /// Waiting or Idle, and never rings.
        #[test]
        fn full_antigravity_unknown_is_working_marked() {
            assert_working_marked_for("unknown-shape");
        }

        /// US3, SC-003: a live dialog next to an activity cue contradicts itself, so the row is
        /// Working `?` and never Waiting.
        #[test]
        fn full_antigravity_conflicting_is_working_marked() {
            assert_working_marked_for("conflicting-permission-and-activity");
        }

        /// US3, SC-004, FR-005: an answered dialog in the history, with a live input row below it,
        /// is Idle and never Waiting.
        #[test]
        fn full_antigravity_old_permission_is_idle_not_waiting() {
            let mut rig = working_antigravity_rig();
            rig.show_sample("idle-transcript-old-permission");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            assert_eq!(rig.status(), SessionStatus::Working);
            assert_eq!(rig.tick(2000), 1, "Working to Idle rings once");
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert!(!rig.app.observations[&SessionId(1)].low_confidence);
            assert!(!rig.app.observations[&SessionId(1)].selection);
            for at in [2500, 3000, 3500] {
                assert_eq!(rig.tick(at), 0);
                assert_eq!(rig.status(), SessionStatus::Idle, "{at} ms");
            }
            assert_eq!(rig.bell.rings(), 1);
        }

        /// US3, FR-020: while Starting, a screen the adapter cannot decide keeps the row Starting;
        /// it does not become Working `?` until the screen is ready.
        #[test]
        fn full_antigravity_starting_undecidable_stays_starting() {
            let mut rig = Rig::starting_as(SessionStatus::Starting);
            rig.services.adapter = antigravity_adapter;
            let mut at = 0;
            for name in ["unknown-shape", "conflicting-permission-and-activity"] {
                for (_, first, second, rings) in play_samples(&mut rig, &mut at, &[name]) {
                    assert_eq!(first, SessionStatus::Starting, "{name}");
                    assert_eq!(second, SessionStatus::Starting, "{name}");
                    assert_eq!(rings, 0, "{name}");
                }
                assert!(
                    !rig.app.observations[&SessionId(1)].low_confidence,
                    "{name}"
                );
            }
            assert_eq!(rig.bell.rings(), 0);
        }

        /// US3, FR-005: a plain-text question above a live input row is Idle, not Waiting.
        #[test]
        fn full_antigravity_plain_question_is_idle() {
            let mut rig = working_antigravity_rig();
            rig.show_sample("idle-plain-question");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert!(!rig.app.observations[&SessionId(1)].selection);
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 1);
        }

        /// A rig over the reduced Antigravity adapter: `one` is an Antigravity session saved as
        /// `status`.
        fn reduced_rig(status: SessionStatus) -> Rig {
            let mut rig = Rig::starting_as(status);
            rig.services.adapter = reduced_antigravity;
            rig.app.sessions = SessionList::default()
                .with_added(session_of(ToolId::Antigravity, 1, 1, "one", status))
                .with_added(session_of(
                    ToolId::ClaudeCode,
                    2,
                    1,
                    "old",
                    SessionStatus::Exited,
                ));
            rig
        }

        /// A reduced rig whose `one` left Starting through `ready-empty` and is Working, its
        /// baseline decided, and no ring so far.
        fn working_reduced_rig() -> Rig {
            let mut rig = reduced_rig(SessionStatus::Starting);
            rig.show_sample("ready-empty");
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.status(), SessionStatus::Starting);
            assert_eq!(rig.tick(1000), 0);
            assert_eq!(rig.status(), SessionStatus::Working);
            rig
        }

        /// The rows of the list that show an Antigravity session, trimmed of trailing blanks.
        fn antigravity_rows(rig: &Rig) -> Vec<String> {
            let mut terminal = Terminal::new(TestBackend::new(110, 12)).unwrap();
            let mut app = rig.app.clone();
            terminal
                .draw(|frame| {
                    let _ = crate::ui::render::render(frame, &mut app, &rig.services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            (0..buffer.area.height)
                .map(|y| {
                    (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .filter(|row| row.contains("Antigravity"))
                .collect()
        }

        /// US4: after readiness every authored sample leaves the row at Working `reduced status`,
        /// never Waiting or Idle, with no bell and no selection warning.
        #[test]
        fn reduced_antigravity_every_sample_is_working_after_readiness() {
            let dir = format!("{}/tests/samples/antigravity", env!("CARGO_MANIFEST_DIR"));
            let names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .filter_map(|entry| {
                    entry
                        .ok()?
                        .file_name()
                        .to_str()?
                        .strip_suffix(".screen")
                        .map(str::to_string)
                })
                .collect();
            assert!(names.len() >= 18, "{names:?}");
            for name in names {
                let mut rig = working_reduced_rig();
                rig.show_sample(&name);
                for at in [1500, 2000, 2500, 3000] {
                    assert_eq!(rig.tick(at), 0, "{name} at {at} ms rang the bell");
                    assert_eq!(rig.status(), SessionStatus::Working, "{name} at {at} ms");
                    assert!(!rig.app.observations[&SessionId(1)].selection, "{name}");
                }
                assert_eq!(rig.bell.rings(), 0, "{name}");
                let row = antigravity_rows(&rig).remove(0);
                assert!(
                    row.contains("● Working reduced status  one  Antigravity"),
                    "{name}: {row}"
                );
            }
        }

        /// FR-008: the row says `Working reduced status` from the first Working, with and
        /// without the low-confidence marker, and before any observation.
        #[test]
        fn reduced_antigravity_row_text() {
            let rig = reduced_rig(SessionStatus::Working);
            let row = antigravity_rows(&rig).remove(0);
            assert!(
                row.contains("● Working reduced status  one  Antigravity"),
                "{row}"
            );

            let mut rig = working_reduced_rig();
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            let row = antigravity_rows(&rig).remove(0);
            assert!(
                row.contains("● Working reduced status  one  Antigravity"),
                "{row}"
            );
            assert!(!row.contains('?'), "{row}");

            // Starting carries no note.
            rig = reduced_rig(SessionStatus::Starting);
            let row = antigravity_rows(&rig).remove(0);
            assert!(row.contains("◌ Starting  one  Antigravity"), "{row}");
        }

        /// US4: no bell, whatever the screens do after Working.
        #[test]
        fn reduced_antigravity_rings_no_bell() {
            let mut rig = working_reduced_rig();
            let mut at = 1000;
            for name in [
                "waiting-permission-command",
                "waiting-question",
                "waiting-choice",
                "ready-empty",
                "idle-plain-question",
                "working-activity",
                "ready-empty",
            ] {
                rig.show_sample(name);
                for _ in 0..3 {
                    at += 500;
                    assert_eq!(rig.tick(at), 0, "{name} at {at} ms rang the bell");
                }
            }
            assert_eq!(rig.bell.rings(), 0);
            assert_eq!(rig.status(), SessionStatus::Working);
        }

        /// US4, FR-010: the jump key finds no Waiting row, so it keeps the selection and says so.
        #[test]
        fn reduced_antigravity_jump_skips_the_row() {
            let mut rig = working_reduced_rig();
            rig.show_sample("waiting-permission-command");
            for at in [1500, 2000, 2500] {
                rig.tick(at);
            }
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            let notices = rig.app.notices.len();
            rig.app.handle_event(&char_key('w'), &mut rig.services);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.app.notices.len(), notices + 1);
            assert_eq!(rig.app.effect, None);
        }

        /// US4: the header counts the row as Working, and as nothing else.
        #[test]
        fn reduced_antigravity_header_counts_working() {
            let mut rig = working_reduced_rig();
            rig.show_sample("waiting-permission-command");
            for at in [1500, 2000, 2500] {
                rig.tick(at);
            }
            let counts = rig.app.sessions.counts(ProjectId(1));
            assert_eq!(counts.working, 1);
            assert_eq!(counts.waiting, 0);
            assert_eq!(counts.idle, 0);
            assert_eq!(counts.starting, 0);
        }

        /// US4: the row becomes Exited when the process ends, and then carries no note.
        #[test]
        fn reduced_antigravity_exits_when_the_process_ends() {
            let mut rig = working_reduced_rig();
            rig.host
                .script_liveness([crate::session_host::Liveness::NoServer]);
            rig.tick(1500);
            rig.tick(2000);
            assert_eq!(rig.status(), SessionStatus::Exited);
            let row = antigravity_rows(&rig).remove(0);
            assert!(row.contains("○ Exited  one  Antigravity"), "{row}");
            assert!(!row.contains("reduced status"), "{row}");
        }

        /// FR-018: Attach, Stop, and Delete work on a reduced row.
        #[test]
        fn reduced_antigravity_row_attach_stop_delete() {
            let mut rig = working_reduced_rig();
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);
            assert_eq!(rig.app.effect.take(), Some(Effect::Attach(SessionId(1))));
            rig.app.handle_event(&char_key('S'), &mut rig.services);
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
            rig.app.mode = Mode::Browse;
            rig.app.handle_event(&char_key('X'), &mut rig.services);
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
            );
        }

        #[test]
        fn bell_rings_on_the_tick_that_displays_idle() {
            for (screen, shown) in [
                ("idle", SessionStatus::Idle),
                ("waiting", SessionStatus::Waiting),
            ] {
                let mut rig = Rig::new();
                rig.settle("working");
                rig.show(screen);
                assert_eq!(rig.tick(1500), 0, "{screen}: first sighting only");
                assert_eq!(rig.status(), SessionStatus::Working);
                assert_eq!(rig.tick(2000), 1, "{screen}: the tick that shows the row");
                assert_eq!(rig.status(), shown);
                assert_eq!(rig.tick(2500), 0, "{screen}: nothing new");
                assert_eq!(rig.tick(3000), 0, "{screen}: nothing new");
                assert_eq!(rig.bell.rings(), 1);
            }
        }

        #[test]
        fn five_launch_differences_ring_no_bell() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[
                (1, 1, "one", SessionStatus::Working),
                (2, 1, "two", SessionStatus::Working),
                (3, 1, "three", SessionStatus::Waiting),
                (4, 1, "four", SessionStatus::Idle),
                (5, 1, "five", SessionStatus::Working),
            ]);
            rig.app.found_at_launch = (1..=5).map(SessionId).collect();
            rig.host.script_liveness([listing(&[
                (1, 11, false),
                (2, 12, false),
                (3, 13, false),
                (4, 14, false),
                (5, 15, false),
            ])]);
            for (id, screen) in [
                (1, "idle"),
                (2, "waiting"),
                (3, "idle"),
                (4, "waiting"),
                (5, "idle"),
            ] {
                put_screen(&rig.host, id, screen);
            }
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.tick(1000), 0, "the ticks that show every difference");
            let shown: Vec<_> = rig.app.sessions.sessions.iter().map(|s| s.status).collect();
            assert_eq!(
                shown,
                [
                    SessionStatus::Idle,
                    SessionStatus::Waiting,
                    SessionStatus::Idle,
                    SessionStatus::Waiting,
                    SessionStatus::Idle,
                ]
            );
            assert_eq!(rig.bell.rings(), 0);
            // The baselines are decided now, so the next change is news again.
            rig.show("working");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 0, "working is never a bell");
            rig.show("idle");
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.tick(3000), 1);
        }

        #[test]
        fn unassigned_discovery_rings_no_bell() {
            let mut rig = Rig::new();
            rig.settle("working");
            let one = Handle::of(SessionId(1));
            rig.host.script_liveness([listing_named(&[
                (one.as_str(), 7, false, None),
                ("scratch", 501, false, None),
            ])]);
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 0);
            assert!(rig.app.unassigned.get(&Handle::listed("scratch")).is_some());
            // It ending is no bell either.
            rig.host
                .script_liveness([listing_named(&[(one.as_str(), 7, false, None)])]);
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn working_waiting_working_idle_rings_twice() {
            let mut rig = Rig::new();
            rig.settle("working");
            let mut rung_at = Vec::new();
            for (screen, ticks) in [
                ("waiting", [1500, 2000]),
                ("working", [2500, 3000]),
                ("idle", [3500, 4000]),
            ] {
                rig.show(screen);
                for at in ticks {
                    if rig.tick(at) > 0 {
                        rung_at.push(at);
                    }
                }
            }
            assert_eq!(rung_at, [2000, 4000]);
            assert_eq!(rig.status(), SessionStatus::Idle);
        }

        #[test]
        fn working_with_the_marker_to_idle_rings() {
            let mut rig = Rig::new();
            rig.show("undecidable");
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.tick(1000), 0, "gaining the marker is not a change");
            assert_eq!(rig.status(), SessionStatus::Working);
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            rig.show("idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(), SessionStatus::Idle);
        }

        #[test]
        fn first_decision_after_launch_is_silent() {
            // Saved Working; while no manager ran the agent finished. The first held verdict is
            // the first look at the session in this run, so it is no news.
            for (screen, shown) in [
                ("idle", SessionStatus::Idle),
                ("waiting", SessionStatus::Waiting),
            ] {
                let mut rig = Rig::new();
                rig.show(screen);
                assert_eq!(rig.tick(500), 0, "{screen}");
                assert_eq!(rig.tick(1000), 0, "{screen}: the first held verdict");
                assert_eq!(rig.status(), shown);
                assert_eq!(
                    rig.app.bell.last_rung, None,
                    "{screen}: no interval started"
                );
                // The baseline is decided now: working again and finishing again is news.
                rig.show("working");
                assert_eq!(rig.tick(1500), 0);
                assert_eq!(rig.tick(2000), 0);
                rig.show(screen);
                assert_eq!(rig.tick(2500), 0);
                assert_eq!(rig.tick(3000), 1, "{screen}: a change after the baseline");
            }
        }

        #[test]
        fn confirmed_saved_working_then_idle_rings() {
            // Saved Working and seen Working for a hold: the baseline is confirmed (B-02).
            let mut rig = Rig::new();
            rig.settle("working");
            rig.show("idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(), SessionStatus::Idle);
        }

        #[test]
        fn no_bell_while_stopping() {
            for then in [StopThen::MarkExited, StopThen::Delete] {
                let mut rig = Rig::new();
                rig.settle("working");
                let mut stop = stopping(1, ms(60_000));
                stop.then = then;
                rig.app.stopping.insert(SessionId(1), stop);
                rig.show("idle");
                assert_eq!(rig.tick(1500), 0, "{then:?}");
                assert_eq!(rig.tick(2000), 0, "{then:?}");
                assert_eq!(rig.status(), SessionStatus::Idle);
                assert_eq!(
                    rig.app.bell.last_rung, None,
                    "{then:?}: no interval touched"
                );
            }
        }

        #[test]
        fn flicker_never_rings() {
            let mut rig = Rig::new();
            rig.settle("working");
            for step in 0..12 {
                rig.show(if step % 2 == 0 { "idle" } else { "working" });
                assert_eq!(rig.tick(1500 + 500 * step), 0);
            }
            assert_eq!(rig.status(), SessionStatus::Working);
        }

        #[test]
        fn failed_capture_rings_nothing_and_restarts_baseline_count() {
            let mut rig = Rig::new();
            rig.show("working");
            assert_eq!(rig.tick(500), 0);
            assert_eq!(rig.app.observations[&SessionId(1)].agreeing, 1);
            // A capture that fails: nothing rings, and the sighting before it no longer counts.
            rig.host.script_screens([Screens::Failed(HostFailure {
                what: "read the screens".to_string(),
                detail: "no server running".to_string(),
            })]);
            assert_eq!(rig.tick(1000), 0);
            assert_eq!(rig.app.observations[&SessionId(1)].agreeing, 0);
            assert!(!rig.app.observations[&SessionId(1)].decided);
            // One agreeing observation is not a baseline: the next held change is still silent.
            rig.show("working");
            assert_eq!(rig.tick(1500), 0);
            rig.show("idle");
            assert_eq!(rig.tick(2000), 0);
            assert_eq!(rig.tick(2500), 0, "shown, but its baseline was not decided");
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn every_other_change_is_silent() {
            use SessionStatus::{Idle, Starting, Waiting, Working};
            // (saved status, screen that settles the baseline, screen that changes the row,
            // status shown after it). Starting stays Starting on an undecidable screen.
            for (from, baseline, next, to) in [
                (Starting, "undecidable", "idle", Idle),
                (Starting, "undecidable", "working", Working),
                (Starting, "undecidable", "waiting", Waiting),
                (Waiting, "waiting", "idle", Idle),
                (Idle, "idle", "waiting", Waiting),
                (Waiting, "waiting", "working", Working),
                (Idle, "idle", "working", Working),
            ] {
                let mut rig = Rig::starting_as(from);
                rig.settle(baseline);
                rig.show(next);
                assert_eq!(rig.tick(1500), 0, "{from:?} to {to:?}");
                assert_eq!(rig.tick(2000), 0, "{from:?} to {to:?}");
                assert_eq!(rig.status(), to, "{from:?} to {to:?}");
                assert_eq!(rig.bell.rings(), 0, "{from:?} to {to:?}");
            }
        }

        #[test]
        fn gaining_or_losing_the_marker_is_silent() {
            let mut rig = Rig::new();
            rig.settle("working");
            rig.show("undecidable");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 0, "the marker appears");
            assert!(rig.app.observations[&SessionId(1)].low_confidence);
            rig.show("working");
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.tick(3000), 0, "the marker goes");
            assert!(!rig.app.observations[&SessionId(1)].low_confidence);
            assert_eq!(rig.status(), SessionStatus::Working);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn exiting_is_silent_from_every_path() {
            // The listing no longer shows the agent: the tick marks it Exited.
            let mut rig = Rig::new();
            rig.settle("working");
            rig.host.script_liveness([listing(&[])]);
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.status(), SessionStatus::Exited);

            // An explicit mark.
            let mut rig = Rig::new();
            rig.settle("working");
            rig.app.mark_exited(&[SessionId(1)], &mut rig.services);
            assert_eq!(rig.status(), SessionStatus::Exited);
            assert_eq!(rig.bell.rings(), 0);

            // Back from an attach whose agent ended.
            let mut rig = Rig::new();
            rig.settle("working");
            rig.app
                .after_attach(SessionId(1), listing(&[]), true, &mut rig.services);
            assert_eq!(rig.status(), SessionStatus::Exited);
            assert_eq!(rig.bell.rings(), 0);
        }

        /// `n` Working sessions (ids 1 to `n`) of one project, all alive, polled every `poll`.
        /// Two ticks with every screen working settle the baseline first, so a later change is a
        /// real one; those ticks end at `2 * poll`.
        struct Fleet {
            app: App,
            services: Services,
            host: ScriptedHost,
            bell: RecordingBell,
            poll: Duration,
        }

        impl Fleet {
            fn new(n: u64, poll: Duration) -> Self {
                let host = ScriptedHost::new();
                let bell = RecordingBell::default();
                let mut services = services_full(
                    MemorySink::default(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                services.bell = Box::new(bell.clone());
                services.timing.poll = poll;
                let rows: Vec<_> = (1..=n)
                    .map(|id| (id, 1, "agent", SessionStatus::Working))
                    .collect();
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&rows);
                app.next_poll = Some(poll);
                let alive: Vec<_> = (1..=n).map(|id| (id, 6 + id as u32, false)).collect();
                host.script_liveness([listing(&alive)]);
                let mut fleet = Self {
                    app,
                    services,
                    host,
                    bell,
                    poll,
                };
                for id in 1..=n {
                    fleet.show(id, "working");
                }
                fleet.tick(1);
                fleet.tick(2);
                assert_eq!(fleet.bell.rings(), 0);
                fleet
            }

            fn show(&self, id: u64, first_row: &str) {
                put_screen(&self.host, id, first_row);
            }

            /// The observation tick number `n` (at `n * poll`); returns the rings it made.
            fn tick(&mut self, n: u32) -> usize {
                let before = self.bell.rings();
                self.app.tick(self.poll * n, &mut self.services);
                self.bell.rings() - before
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            fn counts(&self) -> StatusCounts {
                self.app.sessions.counts(ProjectId(1))
            }
        }

        #[test]
        fn four_sessions_ring_once() {
            let mut fleet = Fleet::new(4, ms(500));
            fleet.show(1, "idle");
            fleet.show(2, "idle");
            assert_eq!(fleet.tick(3), 0, "first sighting of A and B");
            fleet.show(3, "idle");
            fleet.show(4, "idle");
            assert_eq!(fleet.tick(4), 1, "A and B shown: one bell for both");
            assert_eq!(fleet.counts().idle, 2);
            assert_eq!(fleet.tick(5), 0, "C and D shown 500 ms later: absorbed");
            assert_eq!(fleet.counts().idle, 4);
            assert_eq!(fleet.counts().working, 0);
            assert_eq!(fleet.tick(6), 0);
            assert_eq!(fleet.bell.rings(), 1);
        }

        #[test]
        fn coalesced_rows_update_individually() {
            let run = |bell_enabled: bool| {
                let mut fleet = Fleet::new(4, ms(500));
                fleet.app.settings.bell_enabled = bell_enabled;
                fleet.show(1, "idle");
                fleet.show(2, "waiting");
                fleet.tick(3);
                fleet.show(3, "idle");
                fleet.show(4, "waiting");
                fleet.tick(4);
                fleet.tick(5);
                fleet
            };
            let heard = run(true);
            let silent = run(false);

            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(silent.bell.rings(), 0);
            let shown: Vec<_> = (1..=4).map(|id| heard.status(id)).collect();
            assert_eq!(
                shown,
                [
                    SessionStatus::Idle,
                    SessionStatus::Waiting,
                    SessionStatus::Idle,
                    SessionStatus::Waiting
                ]
            );
            // Rows (status and time in status), counts, and previews do not depend on the bell.
            assert_eq!(heard.app.sessions, silent.app.sessions);
            assert_eq!(heard.counts(), silent.counts());
            for id in 1..=4 {
                assert_eq!(
                    heard.app.preview_lines(SessionId(id)),
                    silent.app.preview_lines(SessionId(id)),
                    "preview of {id}"
                );
            }
        }

        #[test]
        fn exactly_one_second_is_absorbed_and_later_rings() {
            // A is shown at 1.0 s after the baseline ticks; B follows 1.0 s or 1.5 s later.
            for (later, rings) in [(2, 1), (3, 2)] {
                let mut fleet = Fleet::new(2, ms(500));
                fleet.show(1, "idle");
                assert_eq!(fleet.tick(3), 0);
                assert_eq!(fleet.tick(4), 1, "A is shown");
                for tick in 5..=(4 + later) {
                    if tick == 3 + later {
                        fleet.show(2, "idle");
                    }
                    fleet.tick(tick);
                }
                assert_eq!(fleet.status(2), SessionStatus::Idle);
                assert_eq!(
                    fleet.bell.rings(),
                    rings,
                    "B shown {} ms after A",
                    later * 500
                );
            }
        }

        #[test]
        fn a_stream_of_changes_every_400ms_rings_at_most_once_a_second() {
            const SESSIONS: u64 = 25;
            let mut fleet = Fleet::new(SESSIONS, ms(400));
            let mut rung_at = Vec::new();
            // One session goes idle on each of the 25 ticks of 10 s; each is shown one tick later.
            for tick in 3..=(3 + SESSIONS as u32) {
                if tick - 3 < SESSIONS as u32 {
                    fleet.show(u64::from(tick - 2), "idle");
                }
                let idle_before = fleet.counts().idle;
                let rings = fleet.tick(tick);
                assert!(rings <= 1, "at most one bell a tick");
                if rings == 1 {
                    assert!(
                        fleet.counts().idle > idle_before,
                        "tick {tick} rang without showing a change"
                    );
                    rung_at.push(fleet.poll * tick);
                }
            }
            assert_eq!(fleet.counts().idle, SESSIONS as u32);
            assert!(rung_at.len() >= 3, "{rung_at:?}");
            for pair in rung_at.windows(2) {
                assert!(pair[1] - pair[0] > ms(1000), "{rung_at:?}");
            }
        }

        /// Everything the screen is built from, to compare two runs.
        fn shown(
            app: &App,
            ids: impl Iterator<Item = u64>,
        ) -> (SessionList, StatusCounts, Vec<Option<Vec<String>>>) {
            (
                app.sessions.clone(),
                app.sessions.counts(ProjectId(1)),
                ids.map(|id| app.preview_lines(SessionId(id)).map(<[String]>::to_vec))
                    .collect(),
            )
        }

        #[test]
        fn bell_off_never_rings() {
            // US1 and US4: Working to Idle and to Waiting, a marker, and back.
            let single = |bell_enabled: bool| {
                let mut rig = Rig::new();
                rig.app.settings.bell_enabled = bell_enabled;
                rig.settle("working");
                for (screen, ticks) in [
                    ("idle", [1500, 2000]),
                    ("working", [2500, 3000]),
                    ("waiting", [3500, 4000]),
                    ("working", [4500, 5000]),
                    ("undecidable", [5500, 6000]),
                    ("idle", [6500, 7000]),
                ] {
                    rig.show(screen);
                    for at in ticks {
                        rig.tick(at);
                    }
                }
                rig
            };
            // US3: four agents finishing together, then a later one.
            let many = |bell_enabled: bool| {
                let mut fleet = Fleet::new(4, ms(500));
                fleet.app.settings.bell_enabled = bell_enabled;
                fleet.show(1, "idle");
                fleet.show(2, "waiting");
                fleet.tick(3);
                fleet.show(3, "idle");
                fleet.show(4, "waiting");
                for n in 4..=8 {
                    fleet.tick(n);
                }
                fleet
            };

            let (heard, silent) = (single(true), single(false));
            assert!(
                heard.bell.rings() >= 2,
                "the scenario rings when the bell is on"
            );
            assert_eq!(silent.bell.rings(), 0);
            assert_eq!(shown(&heard.app, 1..=2), shown(&silent.app, 1..=2));
            assert_eq!(heard.status(), SessionStatus::Idle);

            let (heard, silent) = (many(true), many(false));
            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(silent.bell.rings(), 0);
            assert_eq!(shown(&heard.app, 1..=4), shown(&silent.app, 1..=4));
            assert_eq!(silent.counts().idle, 2);
            assert_eq!(silent.counts().waiting, 2);
            // Nothing else about the interval moves either: a turned-off bell starts none.
            assert_eq!(silent.app.bell.last_rung, None);
        }

        #[test]
        fn discarded_bell_changes_nothing() {
            /// What a terminal that throws the byte away looks like from here: `ring` has no
            /// effect and no way to report one.
            #[derive(Debug)]
            struct Discarded;

            impl BellOutput for Discarded {
                fn ring(&self) {}
            }

            let run = |discard: bool| {
                let mut fleet = Fleet::new(4, ms(500));
                if discard {
                    fleet.services.bell = Box::new(Discarded);
                }
                fleet.show(1, "idle");
                fleet.show(2, "waiting");
                fleet.tick(3);
                fleet.show(3, "idle");
                fleet.show(4, "idle");
                for n in 4..=8 {
                    fleet.tick(n);
                }
                fleet
            };
            let (heard, discarded) = (run(false), run(true));

            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(shown(&heard.app, 1..=4), shown(&discarded.app, 1..=4));
            assert_eq!(heard.app.notices, discarded.app.notices);
            for fleet in [&heard, &discarded] {
                for notice in &fleet.app.notices {
                    for line in &notice.lines {
                        assert!(!line.to_lowercase().contains("bell"), "{line}");
                    }
                }
            }
        }

        /// Four agents finishing in two steps: the same ticks, with the bell on or off.
        fn finished(bell_enabled: bool) -> Fleet {
            let mut fleet = Fleet::new(4, ms(500));
            fleet.app.settings.bell_enabled = bell_enabled;
            fleet.show(1, "idle");
            fleet.show(2, "waiting");
            fleet.tick(3);
            fleet.show(3, "idle");
            fleet.show(4, "waiting");
            for n in 4..=8 {
                fleet.tick(n);
            }
            fleet
        }

        fn screenshot(fleet: &Fleet) -> ratatui::buffer::Buffer {
            let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
            let mut app = fleet.app.clone();
            terminal
                .draw(|frame| {
                    let _ = crate::ui::render::render(frame, &mut app, &fleet.services);
                })
                .unwrap();
            terminal.backend().buffer().clone()
        }

        #[test]
        fn snapshot_identical_with_and_without_bell() {
            let (heard, silent) = (finished(true), finished(false));
            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(silent.bell.rings(), 0);
            assert_eq!(screenshot(&heard), screenshot(&silent));
        }

        #[test]
        fn bell_keeps_open_form_and_selection() {
            let form = Mode::NewSession(SessionForm::new(
                ProjectId(1),
                vec![form::ToolChoice {
                    id: ToolId::ClaudeCode,
                    display_name: "Claude Code",
                }],
                "typed-name".to_string(),
                false,
            ));
            let typing = Mode::Input(Prompt::add_path());
            for mode in [form, typing] {
                let mut fleet = Fleet::new(4, ms(500));
                fleet.app.selected = Some(Selected::Session(SessionId(3)));
                fleet.app.mode = mode.clone();
                fleet.show(1, "idle");
                fleet.show(2, "idle");
                assert_eq!(fleet.tick(3), 0);
                assert_eq!(fleet.tick(4), 1, "the bell rings over the open input");
                assert_eq!(fleet.status(1), SessionStatus::Idle);
                assert_eq!(fleet.app.mode, mode);
                assert_eq!(fleet.app.selected, Some(Selected::Session(SessionId(3))));
            }
        }

        #[test]
        fn status_and_bell_update_while_the_overlay_is_open() {
            let mut fleet = Fleet::new(4, ms(500));
            fleet.app.selected = Some(Selected::Session(SessionId(3)));
            fleet.app.mode = Mode::Help(HelpView::new());
            fleet.show(1, "idle");
            fleet.show(2, "idle");
            assert_eq!(fleet.tick(3), 0);
            assert_eq!(fleet.tick(4), 1, "the bell rings under the overlay");
            assert_eq!(fleet.status(1), SessionStatus::Idle);
            assert_eq!(fleet.status(2), SessionStatus::Idle);
            assert_eq!(fleet.app.mode, Mode::Help(HelpView::new()));
            assert_eq!(fleet.app.selected, Some(Selected::Session(SessionId(3))));
        }

        #[test]
        fn bell_adds_no_host_call() {
            let (heard, silent) = (finished(true), finished(false));
            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(silent.bell.rings(), 0);
            assert_eq!(heard.host.calls(), silent.host.calls());
        }

        #[test]
        fn keys_answer_after_a_ring() {
            let mut fleet = Fleet::new(2, ms(500));
            fleet.app.selected = Some(Selected::Project(ProjectId(1)));
            fleet.show(1, "idle");
            assert_eq!(fleet.tick(3), 0);
            assert_eq!(fleet.tick(4), 1);

            fleet
                .app
                .handle_event(&key(KeyCode::Down, KeyModifiers::NONE), &mut fleet.services);
            assert_eq!(fleet.app.selected, Some(Selected::Session(SessionId(1))));
            fleet.app.handle_event(&char_key('a'), &mut fleet.services);
            assert_eq!(fleet.app.mode, Mode::Input(Prompt::add_path()));
            fleet
                .app
                .handle_event(&key(KeyCode::Esc, KeyModifiers::NONE), &mut fleet.services);
            fleet.app.handle_event(&char_key('q'), &mut fleet.services);
            assert!(fleet.app.should_quit);
            assert_eq!(fleet.bell.rings(), 1, "keys ring nothing");
        }
    }

    mod wake {
        use super::*;

        use std::collections::BTreeSet;

        use crate::process::{GroupSignal, RecordingSignals};
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{
            HostCall, ScriptedClient, ScriptedHost, listing, listing_named,
        };
        use crate::status::bell::Attached;
        use crate::status::wake::WakeSpan;
        use crate::ui::terminal::RecordingBell;
        use crate::ui::testing::{
            FakeTimer, NOW_SECONDS, SharedClock, put_screen, services_full, sessions,
            sessions_holding,
        };

        /// The wall time the machine sleeps through in these tests.
        const SLEPT: Duration = Duration::from_secs(3600);

        struct Rig {
            app: App,
            services: Services,
            host: ScriptedHost,
            bell: RecordingBell,
            clock: SharedClock,
            timer: FakeTimer,
            sink: MemorySink,
            signals: RecordingSignals,
            count: u64,
        }

        impl Rig {
            /// One project `/work/api` with `count` sessions (ids 1 to `count`) in `status`, all
            /// alive; the first poll is due at 500 ms and the wall clock stands still.
            fn new(count: u64, status: SessionStatus) -> Self {
                let host = ScriptedHost::new();
                let bell = RecordingBell::default();
                let timer = FakeTimer::default();
                let sink = MemorySink::default();
                let signals = RecordingSignals::new();
                let clock = SharedClock::new(UNIX_EPOCH + Duration::from_secs(NOW_SECONDS));
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    signals.clone(),
                    timer.clone(),
                );
                services.bell = Box::new(bell.clone());
                services.clock = Box::new(clock.clone());
                let names: Vec<String> = (1..=count).map(|id| format!("s{id}")).collect();
                let rows: Vec<_> = (1..=count)
                    .map(|id| (id, 1, names[id as usize - 1].as_str(), status))
                    .collect();
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&rows);
                app.next_poll = Some(ms(500));
                let alive: Vec<_> = (1..=count).map(|id| (id, 100 + id as u32, false)).collect();
                host.script_liveness([listing(&alive)]);
                Self {
                    app,
                    services,
                    host,
                    bell,
                    clock,
                    timer,
                    sink,
                    signals,
                    count,
                }
            }

            /// The screen of session `id` starts with `first_row` from now on.
            fn show(&self, id: u64, first_row: &str) {
                put_screen(&self.host, id, first_row);
            }

            fn show_all(&self, first_row: &str) {
                for id in 1..=self.count {
                    self.show(id, first_row);
                }
            }

            /// One observation tick at `at`; returns the rings it made.
            fn tick(&mut self, at: u64) -> usize {
                let before = self.bell.rings();
                self.app.tick(ms(at), &mut self.services);
                self.bell.rings() - before
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            fn since(&self, id: u64) -> Option<u64> {
                self.app.sessions.get(SessionId(id)).unwrap().status_since
            }

            /// Two ticks (500 ms and 1.0 s) that agree with `screen`, so every baseline is
            /// decided and a later change is a real one. The timer ends at 1.0 s.
            fn settle(&mut self, screen: &str) {
                self.show_all(screen);
                assert_eq!(self.tick(500), 0);
                assert_eq!(self.tick(1000), 0);
                self.timer.advance(ms(1000));
                for id in 1..=self.count {
                    assert!(self.app.observations[&SessionId(id)].decided, "{id}");
                }
            }

            /// The machine sleeps: the wall clock moves, the poll timer does not.
            fn sleep(&self) {
                self.clock.advance(SLEPT);
            }

            fn host_calls(&self) -> Vec<HostCall> {
                self.host.calls()
            }
        }

        #[test]
        fn lid_close_two_working_both_idle_one_bell() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.show_all("idle");
            // The wake check: every screen is read, no row changes yet, no bell.
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.status(2), SessionStatus::Working);
            // The next tick shows both and rings once.
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.tick(3000), 0);
            assert_eq!(rig.bell.rings(), 1);
        }

        #[test]
        fn wake_with_n_sessions_changing_rings_once() {
            for count in [2, 5, 10] {
                let mut rig = Rig::new(count, SessionStatus::Working);
                rig.settle("working");
                rig.sleep();
                // Session `id` settles on its new screen 0 to 3 ticks after the wake check;
                // Idle and Waiting alternate. The last one shows at W + 2.0 s, the window's end.
                for (step, at) in [1500, 2000, 2500, 3000, 3500, 4000].into_iter().enumerate() {
                    for id in (1..=count).filter(|id| (*id as usize) % 4 == step) {
                        rig.show(id, if id % 2 == 0 { "waiting" } else { "idle" });
                    }
                    rig.tick(at);
                }
                for id in 1..=count {
                    let expected = if id % 2 == 0 {
                        SessionStatus::Waiting
                    } else {
                        SessionStatus::Idle
                    };
                    assert_eq!(rig.status(id), expected, "n = {count}, session {id}");
                }
                assert_eq!(rig.bell.rings(), 1, "n = {count}");
            }
        }

        #[test]
        fn no_change_during_sleep_rings_nothing() {
            for (status, screen) in [
                (SessionStatus::Working, "working"),
                (SessionStatus::Idle, "idle"),
            ] {
                let mut rig = Rig::new(2, status);
                rig.settle(screen);
                rig.sleep();
                for at in [1500, 2000, 2500, 3000] {
                    assert_eq!(rig.tick(at), 0, "{status:?} at {at}");
                }
                for id in 1..=2 {
                    assert_eq!(rig.status(id), status);
                    assert_eq!(rig.since(id), Some(NOW_SECONDS), "not reset by the wake");
                }
                assert!(rig.sink.saved().is_empty(), "{status:?}");
            }
        }

        #[test]
        fn wake_check_observes_every_screen_in_the_same_tick() {
            let mut rig = Rig::new(3, SessionStatus::Working);
            rig.settle("working");
            let before = rig.host_calls().len();
            rig.sleep();
            rig.show_all("idle");
            rig.tick(1500);
            let handles: Vec<_> = (1..=3).map(|id| Handle::of(SessionId(id))).collect();
            assert_eq!(
                rig.host_calls()[before..],
                [HostCall::Liveness, HostCall::Screens(handles)]
            );
            // The sighting counts as the first of the new hold.
            for id in 1..=3 {
                let observation = &rig.app.observations[&SessionId(id)];
                assert!(observation.pending.is_some(), "{id}");
                assert_eq!(observation.agreeing, 0, "{id}");
            }
        }

        #[test]
        fn change_found_at_wake_shows_on_the_next_tick() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.show(1, "idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(
                rig.status(1),
                SessionStatus::Working,
                "never shown at W itself"
            );
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn pre_sleep_sighting_does_not_count_after_wake() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            rig.show(1, "idle");
            // One sighting of Idle before the sleep: not enough to show it.
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.status(1), SessionStatus::Working);
            rig.sleep();
            // Were it kept, this tick would show Idle.
            assert_eq!(rig.tick(2000), 0);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.tick(2500), 1);
            assert_eq!(rig.status(1), SessionStatus::Idle);
        }

        #[test]
        fn wake_rows_update_individually_bell_merged() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.show(1, "idle");
            assert_eq!(rig.tick(1500), 0);
            // Session 2 settles one tick later: its row follows on its own tick, with no bell.
            rig.show(2, "waiting");
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Working);
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.status(2), SessionStatus::Waiting);
            assert_eq!(rig.bell.rings(), 1);
        }

        #[test]
        fn exited_during_sleep_is_silent() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            // The agent of session 2 ended while the machine slept.
            rig.host.script_liveness([listing(&[(1, 101, false)])]);
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.since(2), Some(NOW_SECONDS + SLEPT.as_secs()));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.tick(2000), 0);
            assert_eq!(rig.tick(2500), 0);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn bell_off_wake_rings_nothing() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.app.settings.bell_enabled = false;
            rig.settle("working");
            rig.sleep();
            rig.show_all("idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 0);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn after_window_change_rings_on_its_own() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.show(1, "idle");
            assert_eq!(rig.tick(1500), 0);
            // The wake bell: W + 0.5 s.
            assert_eq!(rig.tick(2000), 1);
            // Session 2 settles late: seen at W + 2.0 s, shown at W + 2.5 s, past the window
            // (closes at W + 2.0 s) and 2.0 s after the wake bell.
            assert_eq!(rig.tick(2500), 0);
            assert_eq!(rig.tick(3000), 0);
            rig.show(2, "idle");
            assert_eq!(rig.tick(3500), 0);
            assert_eq!(rig.tick(4000), 1);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 2);
        }

        #[test]
        fn ring_just_before_sleep_does_not_absorb_wake_bell() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.show(1, "idle");
            assert_eq!(rig.tick(1500), 0);
            // The ordinary bell, 0.5 s before the wake check.
            assert_eq!(rig.tick(2000), 1);
            rig.sleep();
            rig.show(2, "idle");
            assert_eq!(rig.tick(2500), 0);
            // 1.0 s after the ordinary bell, which the ordinary interval would absorb.
            assert_eq!(rig.tick(3000), 1);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 2);
        }

        #[test]
        fn wake_calls_only_liveness_and_screens() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.show_all("idle");
            for at in [1500, 2000, 2500] {
                rig.tick(at);
            }
            assert_eq!(rig.status(1), SessionStatus::Idle);
            let calls = rig.host_calls();
            assert_eq!(
                calls.len(),
                10,
                "one liveness and one screens per tick: {calls:?}"
            );
            assert!(
                calls
                    .iter()
                    .all(|call| matches!(call, HostCall::Liveness | HostCall::Screens(_))),
                "{calls:?}"
            );
            assert!(rig.app.notices.is_empty());
            assert!(rig.signals.calls().is_empty());
        }

        #[test]
        fn held_prompt_sent_at_first_idle_after_wake() {
            const HELD: &str = "run the tests";
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.app.sessions =
                sessions_holding(&[(1, 1, "s1", SessionStatus::Working, Some(HELD))]);
            rig.settle("working");
            rig.sleep();
            rig.show(1, "idle");
            // The wake check sends nothing, whatever it saw.
            rig.tick(1500);
            assert!(rig.host.sent().is_empty());
            assert_eq!(rig.status(1), SessionStatus::Working);
            // The first tick that displays Idle delivers the prompt.
            rig.tick(2000);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            let sent: Vec<_> = rig.host.sent().into_iter().map(|(_, text)| text).collect();
            assert_eq!(sent, [HELD]);
        }

        #[test]
        fn stop_in_progress_does_not_escalate_because_of_sleep() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            // A Stop started at timer 0 whose grace ends at 5.0 s.
            rig.app.stopping.insert(SessionId(1), stopping(1, ms(5000)));
            rig.sleep();
            for at in [1500, 2000, 2500, 3000, 3500, 4000, 4500] {
                rig.tick(at);
                assert!(rig.signals.calls().is_empty(), "no kill at {at} ms");
                assert!(rig.app.stopping.contains_key(&SessionId(1)));
            }
            rig.tick(5000);
            assert_eq!(rig.signals.calls(), [(4242, GroupSignal::Kill)]);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn wake_while_attached_keeps_attached_quiet_and_rings_once() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            // The user attaches to session 1 and the machine sleeps during the attach: the
            // first poll of the attached loop sees the gap.
            rig.app.bell.attach_started(SessionId(1));
            rig.sleep();
            rig.show_all("idle");
            let mut client = ScriptedClient::after(25);
            wait_for_client(
                &mut client,
                &mut rig.app,
                &mut rig.services,
                &Handle::of(SessionId(1)),
            );
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            // One bell, for session 2; the attached session stayed quiet.
            assert_eq!(rig.bell.rings(), 1);
            assert_eq!(rig.app.bell.attached, Attached::Now(SessionId(1)));
        }

        #[test]
        fn wake_saves_no_new_field() {
            fn paths(value: &serde_json::Value, prefix: &str, out: &mut BTreeSet<String>) {
                match value {
                    serde_json::Value::Object(map) => {
                        for (key, inner) in map {
                            let path = format!("{prefix}.{key}");
                            out.insert(path.clone());
                            paths(inner, &path, out);
                        }
                    }
                    serde_json::Value::Array(items) => {
                        for item in items {
                            paths(item, &format!("{prefix}[]"), out);
                        }
                    }
                    _ => {}
                }
            }
            let keys = |rig: &Rig| {
                let state = rig.sink.saved().last().cloned().expect("a state was saved");
                let mut out = BTreeSet::new();
                paths(&serde_json::to_value(&state).unwrap(), "", &mut out);
                out
            };
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.show(1, "idle");
            rig.tick(1500);
            rig.tick(2000);
            let before = keys(&rig);
            rig.sleep();
            rig.show(2, "idle");
            rig.tick(2500);
            rig.tick(3000);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            assert_eq!(rig.sink.saved().len(), 2);
            assert_eq!(keys(&rig), before);
        }

        /// The rendered rows of the list, as the user sees them at the rig's wall time.
        fn rendered_rows(rig: &Rig) -> Vec<String> {
            let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
            let mut app = rig.app.clone();
            terminal
                .draw(|frame| {
                    let _ = crate::ui::render::render(frame, &mut app, &rig.services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..12)
                .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>())
                .collect()
        }

        /// The row of session `name`, without its trailing blanks.
        fn row_of(rig: &Rig, name: &str) -> String {
            let marker = format!("  {name}  ");
            rendered_rows(rig)
                .into_iter()
                .find(|row| row.contains(&marker))
                .unwrap_or_else(|| panic!("no row for {name}"))
                .trim_end()
                .to_string()
        }

        /// Every later listing shows each session alive with the last output time in `activity`
        /// (`None` for no time).
        fn script_activity(rig: &Rig, activity: Option<u64>) {
            let panes: Vec<_> = (1..=rig.count)
                .map(|id| {
                    (
                        Handle::of(SessionId(id)).as_str().to_string(),
                        100 + id as u32,
                        false,
                        activity,
                    )
                })
                .collect();
            let panes: Vec<_> = panes
                .iter()
                .map(|(name, pid, dead, activity)| (name.as_str(), *pid, *dead, *activity))
                .collect();
            rig.host.script_liveness([listing_named(&panes)]);
        }

        #[test]
        fn waiting_forty_minutes_thirty_asleep_shows_40m() {
            let mut rig = Rig::new(1, SessionStatus::Waiting);
            // Ten minutes in Waiting before the sleep, then thirty asleep.
            rig.clock.advance(Duration::from_secs(600));
            rig.settle("waiting");
            assert!(
                row_of(&rig, "s1").ends_with("10m"),
                "{}",
                row_of(&rig, "s1")
            );
            rig.clock.advance(Duration::from_secs(1800));
            rig.show(1, "waiting");
            rig.tick(1500);
            assert_eq!(rig.status(1), SessionStatus::Waiting);
            assert_eq!(rig.since(1), Some(NOW_SECONDS), "not reset by the wake");
            let row = row_of(&rig, "s1");
            assert!(row.contains("Waiting"), "{row}");
            assert!(row.ends_with("40m"), "{row}");
        }

        #[test]
        fn unchanged_status_keeps_start_across_wake() {
            for (status, screen) in [
                (SessionStatus::Working, "working"),
                (SessionStatus::Waiting, "waiting"),
                (SessionStatus::Idle, "idle"),
            ] {
                let mut rig = Rig::new(2, status);
                rig.settle(screen);
                rig.sleep();
                for at in [1500, 2000, 2500, 3000] {
                    rig.tick(at);
                }
                for id in 1..=2 {
                    assert_eq!(rig.status(id), status);
                    assert_eq!(rig.since(id), Some(NOW_SECONDS), "{status:?} {id}");
                }
                assert!(rig.sink.saved().is_empty(), "{status:?}");
            }
        }

        #[test]
        fn changed_during_sleep_starts_at_activity_clamped() {
            let before = NOW_SECONDS;
            let at = NOW_SECONDS + SLEPT.as_secs();
            // (status before the sleep, screen after it, last output time, expected start)
            let cases = [
                (
                    SessionStatus::Working,
                    "idle",
                    Some(before + 1000),
                    before + 1000,
                ),
                (
                    SessionStatus::Working,
                    "waiting",
                    Some(before + 1000),
                    before + 1000,
                ),
                (SessionStatus::Working, "idle", Some(before), before),
                (SessionStatus::Working, "idle", Some(at), at),
                (SessionStatus::Working, "idle", Some(before - 50), before),
                (SessionStatus::Working, "waiting", Some(0), before),
                (SessionStatus::Working, "idle", Some(at + 400), at),
                (SessionStatus::Working, "idle", None, at),
                (SessionStatus::Working, "waiting", None, at),
                (SessionStatus::Idle, "working", Some(before + 1000), at),
                (SessionStatus::Waiting, "working", None, at),
            ];
            for (from, screen, activity, expected) in cases {
                let mut rig = Rig::new(1, from);
                rig.settle(match from {
                    SessionStatus::Idle => "idle",
                    SessionStatus::Waiting => "waiting",
                    _ => "working",
                });
                rig.sleep();
                script_activity(&rig, activity);
                rig.show(1, screen);
                rig.tick(1500);
                rig.tick(2000);
                assert_ne!(rig.status(1), from, "{from:?} to {screen}");
                assert_eq!(
                    rig.since(1),
                    Some(expected),
                    "{from:?} to {screen} with activity {activity:?}"
                );
                assert_eq!(
                    rig.sink.saved().last().unwrap().sessions[0].status_since,
                    Some(expected)
                );
            }
        }

        #[test]
        fn woken_launch_record_uses_wake_rule() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            // A record found alive at launch that has not had a change yet. The launch rule
            // would bound the start by the launch time, ten seconds before the saved start.
            rig.app.launched_at = NOW_SECONDS - 10;
            rig.app.found_at_launch = BTreeSet::from([SessionId(1)]);
            rig.sleep();
            script_activity(&rig, Some(NOW_SECONDS + 1000));
            rig.show(1, "idle");
            rig.tick(1500);
            rig.tick(2000);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.since(1), Some(NOW_SECONDS + 1000));
            assert!(rig.app.found_at_launch.is_empty());
            assert!(rig.app.woken.is_empty());
        }

        #[test]
        fn woken_leaves_after_hold_agreeing_observations() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            rig.tick(1500);
            let both = BTreeSet::from([SessionId(1), SessionId(2)]);
            assert_eq!(rig.app.woken, both);
            assert_eq!(
                rig.app.wake,
                Some(WakeSpan {
                    before: NOW_SECONDS,
                    at: NOW_SECONDS + SLEPT.as_secs(),
                })
            );
            // One agreeing observation is not enough; the second one confirms no change.
            assert_eq!(rig.app.observations[&SessionId(1)].agreeing, 1);
            assert_eq!(rig.app.woken, both);
            rig.tick(2000);
            assert!(rig.app.woken.is_empty());
            assert_eq!(rig.app.wake, None);
            // A later change takes the ordinary start, not the wake rule.
            rig.clock.advance(Duration::from_secs(30));
            rig.show(1, "idle");
            rig.tick(2500);
            rig.tick(3000);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.since(1), Some(NOW_SECONDS + SLEPT.as_secs() + 30));
        }

        #[test]
        fn woken_leaves_when_session_ends() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            // Session 2 flaps, so it does not confirm "unchanged" and stays woken.
            rig.show(2, "idle");
            rig.tick(1500);
            assert_eq!(rig.app.woken.len(), 2);
            // Session 1 ends; the listing shows only session 2.
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.show(2, "working");
            rig.tick(2000);
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.app.woken, BTreeSet::from([SessionId(2)]));
            assert!(rig.app.wake.is_some());
            // The last woken session ends too: nothing uses the wake rule any more.
            rig.host.script_liveness([listing(&[])]);
            rig.tick(2500);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert!(rig.app.woken.is_empty());
            assert_eq!(rig.app.wake, None);
        }

        #[test]
        fn slow_settle_after_window_still_uses_wake_start() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            rig.sleep();
            script_activity(&rig, Some(NOW_SECONDS + 1000));
            // The screen flaps, so no verdict holds twice in a row until W + 2.5 s, which is
            // after the 2 s window and before any `HOLD` agreeing observations.
            for (at, screen) in [
                (1500, "idle"),
                (2000, "working"),
                (2500, "idle"),
                (3000, "working"),
                (3500, "idle"),
            ] {
                rig.show(1, screen);
                rig.tick(at);
                assert_eq!(rig.status(1), SessionStatus::Working, "at {at}");
                assert_eq!(rig.app.woken.len(), 1, "at {at}");
            }
            rig.tick(4000);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.since(1), Some(NOW_SECONDS + 1000));
            assert!(rig.app.woken.is_empty());
        }

        #[test]
        fn backward_clock_is_not_a_wake_and_shows_0s() {
            let mut rig = Rig::new(1, SessionStatus::Working);
            rig.settle("working");
            // The wall clock steps back 100 s: not a wake, and the saved start is now ahead.
            rig.clock
                .set(UNIX_EPOCH + Duration::from_secs(NOW_SECONDS - 100));
            rig.show(1, "working");
            rig.tick(1500);
            rig.tick(2000);
            assert_eq!(rig.app.wake, None);
            assert!(rig.app.woken.is_empty());
            assert_eq!(rig.app.bell.wake, None);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.since(1), Some(NOW_SECONDS));
            let row = row_of(&rig, "s1");
            assert!(row.contains("Working"), "{row}");
            assert!(row.ends_with("0s") && !row.ends_with("10s"), "{row}");
        }

        /// What an agent prints when the network dropped during sleep, under its status line.
        const NETWORK_ERROR: &str = "API Error: Unable to connect to API (ConnectionRefused)";

        /// Session `id` shows `status_row` (a key of the scripted tool) over the network error.
        fn show_network_error(rig: &Rig, id: u64, status_row: &str) {
            rig.host
                .set_screen(&Handle::of(SessionId(id)), &[status_row, NETWORK_ERROR]);
        }

        /// Nothing but `ticks` liveness and screens pairs reached the host since `before`, and no
        /// notice, signal, or sent text came of the error (FR-013).
        fn assert_no_reaction(rig: &Rig, before: usize, ticks: usize) {
            let calls = rig.host_calls();
            assert_eq!(calls.len() - before, 2 * ticks, "{calls:?}");
            assert!(
                calls[before..]
                    .iter()
                    .all(|call| matches!(call, HostCall::Liveness | HostCall::Screens(_))),
                "{calls:?}"
            );
            assert!(rig.host.sent().is_empty());
            assert!(rig.app.notices.is_empty());
            assert!(rig.signals.calls().is_empty());
        }

        #[test]
        fn network_error_screen_after_wake_shows_ordinary_status() {
            let mut rig = Rig::new(2, SessionStatus::Working);
            rig.settle("working");
            let before = rig.host_calls().len();
            rig.sleep();
            // Both agents lost the network: one is back at its prompt, one asks what to do.
            show_network_error(&rig, 1, "idle");
            show_network_error(&rig, 2, "waiting");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.status(1), SessionStatus::Working);
            // The wake bell rules of Story 1: the change shows on the next tick, one ring.
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Waiting);
            assert_eq!(rig.tick(2500), 0);
            assert!(!rig.app.observations[&SessionId(1)].low_confidence);
            assert_no_reaction(&rig, before, 3);
        }

        #[test]
        fn ambiguous_screen_after_wake_shows_working() {
            // A session that was Working stays Working; one that was Idle or Waiting moves to
            // Working, and none of them is shown as Waiting or rings.
            for (status, screen) in [
                (SessionStatus::Working, "working"),
                (SessionStatus::Idle, "idle"),
                (SessionStatus::Waiting, "waiting"),
            ] {
                let mut rig = Rig::new(1, status);
                rig.settle(screen);
                let before = rig.host_calls().len();
                rig.sleep();
                show_network_error(&rig, 1, "undecidable");
                for at in [1500, 2000, 2500, 3000] {
                    assert_eq!(rig.tick(at), 0, "{status:?} at {at}");
                    // The row keeps its status until the ordinary hold passes, then Working.
                    let shown = rig.status(1);
                    assert!(
                        shown == status || shown == SessionStatus::Working,
                        "{status:?} at {at}: {shown:?}"
                    );
                }
                assert_eq!(rig.status(1), SessionStatus::Working, "{status:?}");
                assert!(rig.app.observations[&SessionId(1)].low_confidence);
                assert_no_reaction(&rig, before, 4);
            }
        }
    }

    mod attached {
        use super::*;

        use std::cell::Cell;
        use std::rc::Rc;

        use ratatui::backend::{ClearType, TestBackend, WindowSize};
        use ratatui::buffer::Cell as BufferCell;
        use ratatui::layout::{Position, Size};

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::Screens;
        use crate::session_host::fake::{HostCall, ScriptedClient, ScriptedHost, listing};
        use crate::status::bell::Attached;
        use crate::status::screen::ScreenText;
        use crate::ui::terminal::RecordingBell;
        use crate::ui::testing::{
            FakeTimer, RecordingScreen, ScriptedEvents, Step, services_full, sessions,
        };

        /// A backend that counts the frames drawn on it.
        struct CountingBackend {
            inner: TestBackend,
            draws: Rc<Cell<usize>>,
        }

        impl Backend for CountingBackend {
            type Error = <TestBackend as Backend>::Error;

            fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
            where
                I: Iterator<Item = (u16, u16, &'a BufferCell)>,
            {
                self.draws.set(self.draws.get() + 1);
                self.inner.draw(content)
            }

            fn hide_cursor(&mut self) -> Result<(), Self::Error> {
                self.inner.hide_cursor()
            }

            fn show_cursor(&mut self) -> Result<(), Self::Error> {
                self.inner.show_cursor()
            }

            fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
                self.inner.get_cursor_position()
            }

            fn set_cursor_position<P: Into<Position>>(
                &mut self,
                position: P,
            ) -> Result<(), Self::Error> {
                self.inner.set_cursor_position(position)
            }

            fn clear(&mut self) -> Result<(), Self::Error> {
                self.inner.clear()
            }

            fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
                self.inner.clear_region(clear_type)
            }

            fn size(&self) -> Result<Size, Self::Error> {
                self.inner.size()
            }

            fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
                self.inner.window_size()
            }

            fn flush(&mut self) -> Result<(), Self::Error> {
                self.inner.flush()
            }
        }

        struct Rig {
            app: App,
            services: Services,
            host: ScriptedHost,
            bell: RecordingBell,
            timer: FakeTimer,
            sink: MemorySink,
        }

        impl Rig {
            /// One project `/work/api` with `one` (id 1, selected) and `two` (id 2) Working and
            /// both agents alive; the first poll is due at 500 ms.
            fn new() -> Self {
                let host = ScriptedHost::new();
                let bell = RecordingBell::default();
                let timer = FakeTimer::default();
                let sink = MemorySink::default();
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    timer.clone(),
                );
                services.bell = Box::new(bell.clone());
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[
                    (1, 1, "one", SessionStatus::Working),
                    (2, 1, "two", SessionStatus::Working),
                ]);
                app.selected = Some(Selected::Session(SessionId(1)));
                app.next_poll = Some(ms(500));
                host.script_liveness([listing(&[(1, 7, false), (2, 8, false)])]);
                Self {
                    app,
                    services,
                    host,
                    bell,
                    timer,
                    sink,
                }
            }

            /// The screens of the next observation, one answer per tick that asks.
            fn script(&self, answers: &[(&str, &str)]) {
                self.host.script_screens(answers.iter().map(|(one, two)| {
                    Screens::Captured(
                        [
                            (Handle::of(SessionId(1)), ScreenText::from_rows(&[one])),
                            (Handle::of(SessionId(2)), ScreenText::from_rows(&[two])),
                        ]
                        .into(),
                    )
                }));
            }

            /// Enter on `one`, then `steps`, then quit.
            fn run(&mut self, steps: &[Step]) -> (ScriptedEvents, RecordingScreen, usize) {
                let screen = RecordingScreen::over(&self.host);
                let mut script = vec![Step::Event(key(KeyCode::Enter, KeyModifiers::NONE))];
                script.extend(steps.iter().cloned());
                script.push(Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)));
                let mut events = ScriptedEvents::new(&self.timer, script);
                let draws = Rc::new(Cell::new(0));
                let mut terminal = Terminal::new(CountingBackend {
                    inner: TestBackend::new(60, 8),
                    draws: draws.clone(),
                })
                .unwrap();
                run_with_screen(
                    &mut self.app,
                    &mut self.services,
                    &mut events,
                    &mut terminal,
                    &screen,
                )
                .unwrap();
                (events, screen, draws.get())
            }

            fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }
        }

        fn wait(millis: u64) -> Step {
            Step::Timeout(ms(millis))
        }

        #[test]
        fn attached_session_is_silent_and_detach_adds_none() {
            let mut rig = Rig::new();
            // `one` is first seen idle at 500 ms, the last tick of the attach (11 checks of
            // 50 ms: the client exits at 550 ms); the tick that shows it comes after the list is
            // back, inside the quiet window.
            rig.script(&[("idle", "working")]);
            rig.host.push_attach(Ok(ScriptedClient::after(11)));

            rig.run(&[wait(450)]);

            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn other_session_rings_while_attached() {
            let mut rig = Rig::new();
            // `one` is shown idle at 1.0 s (silent: it is attached); `two` is shown idle at
            // 2.0 s (heard).
            rig.script(&[
                ("idle", "working"),
                ("idle", "working"),
                ("idle", "idle"),
                ("idle", "idle"),
            ]);
            rig.host.push_attach(Ok(ScriptedClient::after(50)));

            rig.run(&[]);

            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.status(2), SessionStatus::Idle);
            // No tick ran after the attach: the ring was made inside the attached loop.
            assert_eq!(rig.bell.rings(), 1);
        }

        #[test]
        fn attached_loop_reads_no_event_and_draws_nothing() {
            let mut rig = Rig::new();
            rig.script(&[
                ("working", "working"),
                ("working", "working"),
                ("working", "idle"),
                ("working", "idle"),
            ]);
            rig.host.push_attach(Ok(ScriptedClient::after(45)));

            let (events, screen, draws) = rig.run(&[]);

            // One read for Enter and one for the quit key: none inside the attach, so no key
            // press is consumed while the agent has the terminal.
            assert_eq!(events.timeouts.len(), 2);
            // The first frame, and the one after the list is back: nothing in between.
            assert_eq!(draws, 2);
            assert_eq!(screen.calls_without_mouse().len(), 2);
            // The list after the detach shows what `two` did meanwhile.
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.status(2), SessionStatus::Idle);
        }

        #[test]
        fn detached_session_rings_after_the_window() {
            // The list is back at 10.0 s: a change shown at 11.0 s is quiet, one shown at 11.5 s
            // is heard.
            for (second_look, rings) in [(500, 0), (1000, 1)] {
                let mut rig = Rig::new();
                // 19 observation ticks fall inside the attach (500 ms to 9.5 s) and show
                // `one` working; the first look after the attach sees it idle.
                let mut answers = vec![("working", "working"); 19];
                answers.push(("idle", "working"));
                rig.script(&answers);
                rig.host.push_attach(Ok(ScriptedClient::after(200)));

                rig.run(&[wait(500), wait(second_look)]);

                assert_eq!(rig.timer.now(), ms(10_500 + second_look));
                assert_eq!(rig.status(1), SessionStatus::Idle, "{second_look}");
                assert_eq!(rig.bell.rings(), rings, "shown at {}", 10_500 + second_look);
            }
        }

        #[test]
        fn attached_change_does_not_touch_the_interval() {
            // Two baseline ticks (to 1.0 s) with both agents working, then `one` (attached) goes
            // idle. `two` follows in the same tick, or one tick later.
            for (script, last_rung) in [
                (
                    [
                        ("working", "working"),
                        ("working", "working"),
                        ("idle", "idle"),
                        ("idle", "idle"),
                    ],
                    ms(2000),
                ),
                (
                    [
                        ("working", "working"),
                        ("working", "working"),
                        ("idle", "working"),
                        ("idle", "idle"),
                    ],
                    ms(2500),
                ),
            ] {
                let mut rig = Rig::new();
                let mut answers = script.to_vec();
                answers.extend([("idle", "idle"); 2]);
                rig.script(&answers);
                rig.host.push_attach(Ok(ScriptedClient::after(60)));

                rig.run(&[]);

                assert_eq!(rig.status(1), SessionStatus::Idle);
                assert_eq!(rig.status(2), SessionStatus::Idle);
                // One bell, for `two`: the attached `one` did not start an interval.
                assert_eq!(rig.bell.rings(), 1, "{script:?}");
                assert_eq!(rig.app.bell.last_rung, Some(last_rung), "{script:?}");
            }
        }

        #[test]
        fn try_wait_error_falls_back_to_wait() {
            let mut rig = Rig::new();
            rig.script(&[("working", "working")]);
            // The 22nd check fails, at 1.05 s: two observation ticks have run before it.
            rig.host.push_attach(Ok(ScriptedClient::failing_after(21)));

            let (_, screen, _) = rig.run(&[]);

            // The terminal is not taken back before the call to `wait` returns.
            assert_eq!(
                screen.calls_without_mouse(),
                ["suspend after 0 host calls", "resume after 5 host calls"]
            );
            // The host is asked during the attach, in order, after the attach itself.
            let calls = rig.host.calls();
            assert!(matches!(calls[0], HostCall::Attach { .. }), "{calls:?}");
            let screens =
                HostCall::Screens(vec![Handle::of(SessionId(1)), Handle::of(SessionId(2))]);
            assert_eq!(
                calls[1..5],
                [
                    HostCall::Liveness,
                    screens.clone(),
                    HostCall::Liveness,
                    screens
                ]
            );
        }

        #[test]
        fn a_failed_attach_start_still_opens_the_quiet_window() {
            let mut rig = Rig::new();
            // `one` is first seen idle at 500 ms and shown at 1.0 s, the end of the window.
            rig.script(&[("idle", "working")]);
            rig.host.push_attach(Err(HostFailure {
                what: "attach to the session".to_string(),
                detail: "No such file or directory (os error 2)".to_string(),
            }));

            rig.run(&[wait(500), wait(500)]);

            assert_eq!(rig.status(1), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 0);
            assert_eq!(
                rig.app.bell.attached,
                Attached::Until(SessionId(1), ms(1000))
            );
        }

        #[test]
        fn bell_off_never_rings_in_the_attached_loop() {
            // The `other_session_rings_while_attached` scenario, once with the bell on and once off.
            let run = |bell_enabled: bool| {
                let mut rig = Rig::new();
                rig.app.settings.bell_enabled = bell_enabled;
                rig.script(&[
                    ("idle", "working"),
                    ("idle", "working"),
                    ("idle", "idle"),
                    ("idle", "idle"),
                ]);
                rig.host.push_attach(Ok(ScriptedClient::after(50)));
                rig.run(&[]);
                rig
            };
            let (heard, silent) = (run(true), run(false));

            assert_eq!(heard.bell.rings(), 1);
            assert_eq!(silent.bell.rings(), 0);
            for id in [1, 2] {
                assert_eq!(silent.status(id), SessionStatus::Idle);
                assert_eq!(heard.status(id), silent.status(id));
            }
            assert_eq!(heard.app.sessions, silent.app.sessions);
        }

        #[test]
        fn the_loaded_bell_setting_is_written_by_session_changes() {
            // A status change writes saved state; the write holds the setting the app loaded.
            for bell_enabled in [true, false] {
                let mut rig = Rig::new();
                rig.app.settings.bell_enabled = bell_enabled;
                let mut answers = vec![("working", "working")];
                answers.extend([("idle", "working"); 4]);
                rig.script(&answers);
                rig.host.push_attach(Ok(ScriptedClient::after(60)));
                rig.run(&[]);
                let saved = rig.sink.saved();
                assert!(!saved.is_empty(), "a status change was saved");
                for state in saved {
                    assert_eq!(state.settings.bell_enabled, bell_enabled);
                }
            }
        }
    }

    mod settings {
        use super::bell::Rig as BellRig;
        use super::*;

        use super::new_session::{Rig as FormRig, limit_text_for, working};
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{HostCall, ScriptedHost};
        use crate::settings::{SessionLimit, ThemeChoice};
        use crate::ui::settings_screen::SettingsItem;
        use crate::ui::testing::{FakeTimer, services_full, services_with_signal};
        use crate::ui::theme::Brightness;
        use crate::workspace::fake::ScriptedWorkspaces;

        const ENTER: KeyCode = KeyCode::Enter;
        const DOWN: KeyCode = KeyCode::Down;

        fn press(app: &mut App, services: &mut Services, codes: &[KeyCode]) {
            for code in codes {
                app.handle_event(&key(*code, KeyModifiers::NONE), services);
            }
        }

        fn selected_item(app: &App) -> SettingsItem {
            let Mode::Settings(view) = &app.mode else {
                panic!("Settings is not open: {:?}", app.mode);
            };
            view.selected
        }

        /// Two projects, the second one folded, the second one selected.
        fn browsing_app() -> App {
            let mut app = app_over(&["/work/api", "/work/web"]);
            let web = app.projects.projects[1].id;
            app.projects = app.projects.with_toggled_fold(web);
            app.selected = Some(Selected::Project(web));
            app
        }

        fn drawn(app: &App, services: &Services, width: u16, height: u16) -> Vec<String> {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut app = app.clone();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut app, services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..height)
                .map(|y| {
                    (0..width)
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .collect()
        }

        #[test]
        fn s_opens_settings_with_theme_selected() {
            let mut app = browsing_app();
            let mut services = services();
            press(&mut app, &mut services, &[KeyCode::Char('s')]);
            assert!(matches!(app.mode, Mode::Settings(_)));
            assert_eq!(selected_item(&app), SettingsItem::Theme);
        }

        #[test]
        fn s_in_another_mode_keeps_its_meaning() {
            let mut app = browsing_app();
            let mut services = services();
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('a'), KeyCode::Char('s')],
            );
            let Mode::Input(prompt) = &app.mode else {
                panic!("the add input is not open");
            };
            assert_eq!(prompt.input.text, "s");
        }

        #[test]
        fn esc_closes_settings_keeping_selection_and_folds() {
            let mut app = browsing_app();
            let mut services = services();
            let (projects, selected, offset) =
                (app.projects.clone(), app.selected.clone(), app.offset);
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, KeyCode::Esc],
            );
            assert_eq!(app.mode, Mode::Browse);
            assert_eq!(app.projects, projects);
            assert_eq!(app.selected, selected);
            assert_eq!(app.offset, offset);
        }

        #[test]
        fn opening_closing_and_moving_write_nothing() {
            let sink = MemorySink::default();
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[
                    KeyCode::Char('s'),
                    DOWN,
                    DOWN,
                    KeyCode::Up,
                    KeyCode::Char('j'),
                    KeyCode::Char('x'),
                    KeyCode::Esc,
                ],
            );
            assert!(sink.saved().is_empty());
            assert_eq!(app.settings, Settings::default());
        }

        #[test]
        fn settings_change_is_saved_and_in_force() {
            let sink = MemorySink::default();
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER],
            );

            assert!(!app.settings.bell_enabled);
            let saved = sink.saved();
            assert_eq!(saved.len(), 1);
            assert!(!saved[0].settings.bell_enabled);
            assert_eq!(saved[0].settings.theme, "system");
            assert_eq!(saved[0].projects.len(), 2);
            assert!(app.notices.is_empty());
            // The screen shows the new value.
            let rows = drawn(&app, &services, 80, 24);
            assert_eq!(rows[4], "> Bell              off");
        }

        #[test]
        fn mouse_toggle_is_saved_and_in_force() {
            let sink = MemorySink::default();
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(&mut app, &mut services, &[KeyCode::Char('s'), DOWN, ENTER]);

            assert_eq!(selected_item(&app), SettingsItem::Mouse);
            assert!(!app.settings.mouse_enabled);
            assert_eq!(
                app.settings,
                Settings {
                    mouse_enabled: false,
                    ..Settings::default()
                }
            );
            let saved = sink.saved();
            assert_eq!(saved.len(), 1);
            assert!(!saved[0].settings.mouse_enabled);
            assert_eq!(saved[0].projects.len(), 2);
            assert!(app.notices.is_empty());
            let rows = drawn(&app, &services, 80, 24);
            assert_eq!(rows[3], "> Mouse             off");

            press(&mut app, &mut services, &[KeyCode::Char(' ')]);
            assert!(app.settings.mouse_enabled);
            assert!(sink.saved()[1].settings.mouse_enabled);
        }

        #[test]
        fn mouse_toggle_save_failure_keeps_old_value() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(&mut app, &mut services, &[KeyCode::Char('s'), DOWN, ENTER]);

            assert!(app.settings.mouse_enabled);
            assert!(!app.wants_mouse(), "Settings is open, so no reports");
            assert!(sink.saved().is_empty());
            assert!(matches!(app.mode, Mode::Settings(_)));
            assert_eq!(app.notices.len(), 1);
            assert_eq!(app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                app.notices[0].lines,
                [
                    "Could not save the mouse setting to /s/oxherd/state.json. Nothing was changed: mouse stays on. Free disk space or fix permissions on /s/oxherd, then try again.",
                    "No space left on device (os error 28)",
                ]
            );
            let rows = drawn(&app, &services, 100, 12);
            assert_eq!(rows[3], "> Mouse             on");
        }

        #[test]
        fn each_change_saves_its_own_item() {
            let sink = MemorySink::default();
            let mut app = App::default();
            let mut services = services_with(sink.clone());
            // Theme, then isolation (Down x4, Space).
            press(&mut app, &mut services, &[KeyCode::Char('s'), ENTER]);
            assert_eq!(app.settings.theme, ThemeChoice::Light);
            press(
                &mut app,
                &mut services,
                &[DOWN, DOWN, DOWN, DOWN, KeyCode::Char(' ')],
            );
            assert!(!app.settings.default_isolation);
            assert_eq!(app.settings.session_limit, SessionLimit::default());
            let saved = sink.saved();
            assert_eq!(saved.len(), 2);
            assert_eq!(saved[1].settings.theme, "light");
            assert!(!saved[1].settings.default_isolation);
        }

        #[test]
        fn settings_save_failure_keeps_old_value_and_says_so() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER],
            );

            assert!(app.settings.bell_enabled);
            assert!(sink.saved().is_empty());
            assert!(matches!(app.mode, Mode::Settings(_)));
            assert_eq!(app.notices.len(), 1);
            assert_eq!(app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                app.notices[0].lines,
                [
                    "Could not save the bell setting to /s/oxherd/state.json. Nothing was changed: bell stays on. Free disk space or fix permissions on /s/oxherd, then try again.",
                    "No space left on device (os error 28)",
                ]
            );
            // The old value is on screen, and the notice and the Settings summary with it.
            let rows = drawn(&app, &services, 100, 12);
            assert_eq!(rows[4], "> Bell              on");
            assert!(
                rows.iter()
                    .any(|row| row.starts_with("Could not save the bell"))
            );
            assert_eq!(rows[11], "↑↓ Select  Enter/Space Change  Esc Back");
        }

        #[test]
        fn settings_save_failure_names_each_item_and_its_old_value() {
            let cases = [
                (vec![ENTER], "theme", "system"),
                (vec![DOWN, ENTER], "mouse", "on"),
                (vec![DOWN, DOWN, ENTER], "bell", "on"),
                (
                    vec![DOWN, DOWN, DOWN, DOWN, ENTER],
                    "default isolation",
                    "on",
                ),
            ];
            for (keys, item, old) in cases {
                let mut app = App::default();
                let mut services = services_with(MemorySink::failing(false, "disk full"));
                press(&mut app, &mut services, &[KeyCode::Char('s')]);
                press(&mut app, &mut services, &keys);
                let line = &app.notices[0].lines[0];
                assert!(
                    line.contains(&format!(
                        "Could not save the {item} setting to /s/oxherd/state.json. Nothing was changed: {item} stays {old}. "
                    )),
                    "{line}"
                );
                assert_eq!(app.settings, Settings::default(), "{item}");
            }
        }

        #[test]
        fn settings_unconfirmed_save_applies_with_notice() {
            let sink = MemorySink::failing(true, "sync failed");
            let mut app = App::default();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER],
            );

            assert!(!app.settings.bell_enabled);
            assert_eq!(sink.saved().len(), 1);
            assert_eq!(app.notices.len(), 1);
            assert_eq!(app.notices[0].kind, NoticeKind::StateWrite);
            assert!(
                app.notices[0].lines[0].contains("the save could not be confirmed on disk"),
                "{:?}",
                app.notices[0].lines
            );
            assert!(matches!(app.mode, Mode::Settings(_)));
        }

        #[test]
        fn a_notice_does_not_hide_settings_or_its_summary() {
            let mut app = App::default();
            let mut services = services_with(MemorySink::failing(false, "disk full"));
            press(&mut app, &mut services, &[KeyCode::Char('s'), ENTER]);
            assert_eq!(app.notices.len(), 1);
            let rows = drawn(&app, &services, 80, 24);
            assert_eq!(rows[0], "Settings");
            assert_eq!(rows[2], "> Theme             system");
            assert_eq!(rows[23], "↑↓ Select  Enter/Space Change  Esc Back");
            assert!(
                rows[19..23]
                    .iter()
                    .any(|row| row.starts_with("Could not save the theme"))
            );
            // The next key dismisses the notice like every other mode's keys do.
            press(&mut app, &mut services, &[DOWN]);
            assert!(app.notices.is_empty());
        }

        #[test]
        fn two_quick_edits_apply_in_order() {
            let sink = MemorySink::default();
            let mut app = App::default();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), ENTER, ENTER, DOWN, DOWN, ENTER, ENTER],
            );
            // Theme system → light → dark; bell off → on.
            assert_eq!(app.settings.theme, ThemeChoice::Dark);
            assert!(app.settings.bell_enabled);
            let saved = sink.saved();
            let themes: Vec<_> = saved.iter().map(|s| s.settings.theme.as_str()).collect();
            let bells: Vec<_> = saved.iter().map(|s| s.settings.bell_enabled).collect();
            assert_eq!(themes, ["light", "dark", "dark", "dark"]);
            assert_eq!(bells, [true, true, false, true]);
            assert_eq!(
                saved
                    .last()
                    .map(|s| (s.settings.theme.as_str(), s.settings.bell_enabled)),
                Some(("dark", true))
            );
        }

        #[test]
        fn ctrl_c_is_inert_in_settings() {
            let mut app = App::default();
            let mut services = services();
            press(&mut app, &mut services, &[KeyCode::Char('s')]);
            app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut services,
            );
            assert!(!app.should_quit);
            assert!(matches!(app.mode, Mode::Settings(_)));
            // Esc, then q quits.
            press(&mut app, &mut services, &[KeyCode::Esc, KeyCode::Char('q')]);
            assert!(app.should_quit);
        }

        #[test]
        fn main_screen_letters_do_nothing_in_settings() {
            let sink = MemorySink::default();
            let mut app = browsing_app();
            let mut services = services_with(sink.clone());
            press(&mut app, &mut services, &[KeyCode::Char('s')]);
            for c in ['n', 'q', 'a', 'w', 'f', 'r', 'p', 'S', 'X'] {
                app.handle_event(&char_key(c), &mut services);
            }
            assert!(matches!(app.mode, Mode::Settings(_)));
            assert!(!app.should_quit);
            assert!(sink.saved().is_empty());
        }

        /// Opens Settings, types `digits` into the Session limit entry, confirms, and closes
        /// Settings.
        fn set_limit(rig: &mut FormRig, digits: &str) {
            for code in [KeyCode::Char('s'), DOWN, DOWN, DOWN, DOWN, DOWN, ENTER] {
                rig.press(code);
            }
            // More than any limit has digits: the entry is empty afterwards.
            for _ in 0..5 {
                rig.press(KeyCode::Backspace);
            }
            rig.type_text(digits);
            rig.press(ENTER);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
            rig.app.notices.clear();
        }

        fn seeded_rig(live: u64) -> FormRig {
            let mut rig = FormRig::new();
            let names: Vec<String> = (1..=live).map(|id| format!("s{id}")).collect();
            let rows: Vec<_> = (1..=live)
                .zip(&names)
                .map(|(id, name)| working(id, name))
                .collect();
            rig.seed(&rows);
            rig
        }

        #[test]
        fn limit_from_settings_blocks_and_unblocks() {
            // Five live sessions, limit 3: refused with `5 of 3`.
            let mut rig = seeded_rig(5);
            set_limit(&mut rig, "3");
            assert_eq!(rig.app.settings.session_limit.get(), 3);
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text_for(5, 3));
            assert!(rig.notice_text().contains("5 of 3"));
            assert!(rig.host.calls().is_empty());

            // Two left (the others deleted): accepted.
            rig.app.notices.clear();
            rig.seed(&[working(1, "s1"), working(2, "s2")]);
            rig.press(KeyCode::Char('n'));
            assert!(
                matches!(rig.app.mode, Mode::NewSession(_)),
                "{:?}",
                rig.app.mode
            );
            rig.press(KeyCode::Esc);

            // At the limit, then raised from 3 to 4: accepted.
            rig.seed(&[working(1, "s1"), working(2, "s2"), working(3, "s3")]);
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text_for(3, 3));
            rig.app.notices.clear();
            set_limit(&mut rig, "4");
            rig.press(KeyCode::Char('n'));
            assert!(
                matches!(rig.app.mode, Mode::NewSession(_)),
                "{:?}",
                rig.app.mode
            );
        }

        #[test]
        fn a_limit_lowered_before_confirm_refuses_the_creation() {
            let mut rig = seeded_rig(2);
            rig.open_form();
            rig.app.settings.session_limit = SessionLimit::parse("2").unwrap();

            rig.press(ENTER);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text_for(2, 2));
            assert!(rig.host.calls().is_empty());
        }

        #[test]
        fn lowering_limit_stops_nothing() {
            let mut rig = seeded_rig(5);
            let before = rig.app.sessions.clone();

            set_limit(&mut rig, "3");

            assert_eq!(rig.app.settings.session_limit.get(), 3);
            assert_eq!(rig.app.sessions, before);
            assert_eq!(rig.app.sessions.live_count(), 5);
            assert!(rig.app.stopping.is_empty());
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].sessions.len(), 5);
            assert_eq!(saved[0].settings.session_limit, 3);
        }

        #[test]
        fn limit_message_points_to_settings() {
            for (count, limit) in [(5, 3), (10, 10), (1, 1)] {
                assert_eq!(
                    Notice::session_limit(count, limit, &KeyBindings::default()).lines,
                    [format!(
                        "Cannot create a session: {count} of {limit} sessions are not Exited (limit {limit}). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s)."
                    )]
                );
            }
            let notice = Notice::session_limit(5, 3, &KeyBindings::default());
            assert_eq!(notice.kind, NoticeKind::Session);
        }

        #[test]
        fn a_failed_save_of_a_limit_entry_keeps_the_old_limit_and_says_so() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let mut app = App::default();
            let mut services = services_with(sink.clone());
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, DOWN, DOWN, DOWN, ENTER],
            );
            press(&mut app, &mut services, &[KeyCode::Backspace; 2]);
            press(&mut app, &mut services, &[KeyCode::Char('3'), ENTER]);

            assert_eq!(app.settings.session_limit, SessionLimit::default());
            assert!(sink.saved().is_empty());
            assert!(matches!(app.mode, Mode::Settings(_)));
            assert_eq!(app.notices.len(), 1);
            assert_eq!(app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                app.notices[0].lines,
                [
                    "Could not save the session limit setting to /s/oxherd/state.json. Nothing was changed: session limit stays 10. Free disk space or fix permissions on /s/oxherd, then try again.",
                    "No space left on device (os error 28)",
                ]
            );
            let rows = drawn(&app, &services, 100, 12);
            assert_eq!(rows[7], "> Session limit     10");
        }

        #[test]
        fn an_invalid_limit_entry_saves_nothing_and_keeps_settings_open() {
            let sink = MemorySink::default();
            let mut app = App::default();
            let mut services = services_with(sink.clone());
            for text in ["0", "10000", "abc", ""] {
                press(
                    &mut app,
                    &mut services,
                    &[KeyCode::Char('s'), DOWN, DOWN, DOWN, DOWN, DOWN, ENTER],
                );
                press(&mut app, &mut services, &[KeyCode::Backspace; 3]);
                for c in text.chars() {
                    press(&mut app, &mut services, &[KeyCode::Char(c)]);
                }
                press(&mut app, &mut services, &[ENTER]);
                assert_eq!(
                    app.settings.session_limit,
                    SessionLimit::default(),
                    "{text:?}"
                );
                let Mode::Settings(view) = &app.mode else {
                    panic!("Settings must stay open on {text:?}");
                };
                assert!(view.error.is_some() && view.entry.is_some(), "{text:?}");
                // The message is drawn under the items.
                let rows = drawn(&app, &services, 80, 24);
                assert!(
                    rows[10].starts_with("Session limit must be a whole number"),
                    "{rows:?}"
                );
                press(&mut app, &mut services, &[KeyCode::Esc, KeyCode::Esc]);
                assert_eq!(app.mode, Mode::Browse);
            }
            assert!(sink.saved().is_empty());
        }

        #[test]
        fn settings_keys_never_call_gateways() {
            let host = ScriptedHost::new();
            let workspaces = ScriptedWorkspaces::new();
            let sink = MemorySink::default();
            let mut services = services_full(
                sink.clone(),
                ScriptedProbe::ok("/work/api"),
                host.clone(),
                RecordingSignals::new(),
                FakeTimer::default(),
            );
            services.workspaces = Box::new(workspaces.clone());
            let mut app = browsing_app();
            app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            let host_before = host.calls();

            press(&mut app, &mut services, &[KeyCode::Char('s')]);
            for code in [
                DOWN,
                ENTER,
                KeyCode::Char(' '),
                DOWN,
                DOWN,
                ENTER,
                DOWN,
                ENTER,
                KeyCode::Up,
                KeyCode::Tab,
                KeyCode::Char('n'),
                KeyCode::Char('S'),
                KeyCode::Char('X'),
                KeyCode::Esc,
            ] {
                press(&mut app, &mut services, &[code]);
            }

            assert_eq!(host.calls(), host_before);
            assert!(!host.calls().iter().any(|call| matches!(
                call,
                HostCall::Create(_) | HostCall::Remove(_) | HostCall::Attach { .. }
            )));
            assert!(workspaces.calls().is_empty());
            assert_eq!(app.sessions.sessions.len(), 1);
            assert_eq!(app.projects.projects.len(), 2);
        }

        #[test]
        fn ticks_continue_while_settings_open() {
            let mut rig = BellRig::new();
            rig.settle("working");
            let mut keys = services();
            press(&mut rig.app, &mut keys, &[KeyCode::Char('s')]);
            assert!(matches!(rig.app.mode, Mode::Settings(_)));

            rig.show("idle");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            assert_eq!(rig.tick(2000), 1, "the status changes and the bell rings");
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
        }

        #[test]
        fn a_committed_default_tool_change_refreshes_the_installed_tools() {
            let mut rig = FormRig::new();
            rig.press(KeyCode::Char('s'));
            rig.install("agy");
            // Theme, Mouse, Bell, then Default tool.
            for code in [DOWN, DOWN, DOWN, ENTER] {
                rig.press(code);
            }
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            assert_eq!(view.installed, [ToolId::ClaudeCode, ToolId::Antigravity]);
            assert_eq!(rig.app.settings.default_tool, Some(ToolId::Antigravity));
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn a_failed_default_tool_save_keeps_the_installed_tools_and_the_old_choice() {
            let mut rig = FormRig::over(
                MemorySink::failing(false, "disk full"),
                ScriptedProbe::ok("/work/api"),
            );
            rig.press(KeyCode::Char('s'));
            rig.install("agy");
            for code in [DOWN, DOWN, DOWN, ENTER] {
                rig.press(code);
            }
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            assert_eq!(view.installed, [ToolId::ClaudeCode]);
            assert_eq!(rig.app.settings.default_tool, None);
        }

        #[test]
        fn bell_off_from_settings_silences_next_transition() {
            let mut rig = BellRig::new();
            rig.settle("working");
            // Turn the bell off through the Settings screen, on the services of the rig.
            press(
                &mut rig.app,
                &mut rig.services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER, KeyCode::Esc],
            );
            assert!(!rig.app.settings.bell_enabled);

            rig.show("idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 0);
            assert_eq!(rig.status(), SessionStatus::Idle);
            assert_eq!(rig.bell.rings(), 0);
        }

        #[test]
        fn bell_on_again_rings_next_transition() {
            let mut rig = BellRig::new();
            rig.settle("working");
            press(
                &mut rig.app,
                &mut rig.services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER, ENTER, KeyCode::Esc],
            );
            assert!(rig.app.settings.bell_enabled);

            rig.show("idle");
            assert_eq!(rig.tick(1500), 0);
            assert_eq!(rig.tick(2000), 1);
            assert_eq!(rig.bell.rings(), 1);
        }

        /// The cell styles of `buffer` that are not a pair of `theme`'s palette.
        fn foreign_styles(buffer: &ratatui::buffer::Buffer, theme: Theme) -> usize {
            let pairs = theme.palette().pairs();
            buffer
                .content()
                .iter()
                .filter(|cell| {
                    !pairs
                        .iter()
                        .any(|pair| (cell.fg, cell.bg) == (pair.fg, pair.bg))
                })
                .count()
        }

        #[test]
        fn theme_change_redraws_in_new_palette_at_once() {
            let (mut services, _signal) = services_with_signal(None);
            let mut app = App::default();
            app.settings.theme = ThemeChoice::Dark;
            let mut terminal = Terminal::new(TestBackend::new(40, 9)).unwrap();
            // The run ends with an error when its queue is dry, after the draw that follows the
            // last event, so each call below leaves that draw in the buffer.
            let mut events = VecDeque::from([char_key('s')]);
            let _ = run(&mut app, &mut services, &mut events, &mut terminal);
            assert_eq!(foreign_styles(terminal.backend().buffer(), Theme::Dark), 0);

            // Enter on Theme: dark to system, then light.
            let mut events = VecDeque::from([key(KeyCode::Enter, KeyModifiers::NONE)]);
            let _ = run(&mut app, &mut services, &mut events, &mut terminal);
            assert_eq!(app.settings.theme, ThemeChoice::System);
            let mut events = VecDeque::from([key(KeyCode::Enter, KeyModifiers::NONE)]);
            let _ = run(&mut app, &mut services, &mut events, &mut terminal);
            assert_eq!(app.settings.theme, ThemeChoice::Light);
            assert_eq!(app.theme, Theme::Light);

            let buffer = terminal.backend().buffer();
            assert_eq!(foreign_styles(buffer, Theme::Light), 0);
            let palette = Theme::Light.palette();
            // Row 0 is the title (base), row 2 the selected Theme item, row 8 the key summary.
            assert_eq!(buffer[(0, 0)].bg, palette.base.bg);
            assert_eq!(buffer[(0, 8)].bg, palette.summary.bg);
            assert_eq!(buffer[(0, 2)].bg, palette.selected.bg);
            let row: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
            assert!(row.starts_with("> Theme"), "{row:?}");
            assert!(row.contains("light"), "{row:?}");
        }

        #[test]
        fn selecting_system_reads_signal_once_and_shows_system() {
            let (mut services, signal) = services_with_signal(Some(Brightness::Light));
            let mut app = App::default();
            app.settings.theme = ThemeChoice::Dark;
            // Dark to system: one read, drawn light, and Settings names the chosen value.
            press(&mut app, &mut services, &[KeyCode::Char('s'), ENTER]);
            assert_eq!(signal.reads.get(), 1);
            assert_eq!(app.theme, Theme::Light);
            let rows = drawn(&app, &services, 80, 24);
            assert_eq!(rows[2], "> Theme             system");
            // Drawing and moving never read it again.
            press(&mut app, &mut services, &[DOWN, KeyCode::Up]);
            assert_eq!(signal.reads.get(), 1);

            // Light and dark are not read.
            press(&mut app, &mut services, &[ENTER, ENTER]);
            assert_eq!(app.settings.theme, ThemeChoice::Dark);
            assert_eq!(app.theme, Theme::Dark);
            assert_eq!(signal.reads.get(), 1);

            // Selecting system again asks again, and the new answer is used.
            signal.answer.set(Some(Brightness::Dark));
            press(&mut app, &mut services, &[ENTER]);
            assert_eq!(app.settings.theme, ThemeChoice::System);
            assert_eq!(signal.reads.get(), 2);
            assert_eq!(app.theme, Theme::Dark);
        }

        #[test]
        fn system_resolves_light_dark_and_absent() {
            for (answer, expected) in [
                (Some(Brightness::Light), Theme::Light),
                (Some(Brightness::Dark), Theme::Dark),
                (None, Theme::Dark),
            ] {
                let (mut services, signal) = services_with_signal(answer);
                let mut app = App::default();
                app.settings.theme = ThemeChoice::Dark;
                press(&mut app, &mut services, &[KeyCode::Char('s'), ENTER]);
                assert_eq!(app.theme, expected, "{answer:?}");
                assert_eq!(signal.reads.get(), 1, "{answer:?}");
            }
        }

        #[test]
        fn failed_theme_save_keeps_the_theme_and_reads_nothing() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let (services, signal) = services_with_signal(Some(Brightness::Light));
            let mut services = Services {
                sink: Box::new(sink),
                ..services
            };
            let mut app = App::default();
            app.settings.theme = ThemeChoice::Dark;
            press(&mut app, &mut services, &[KeyCode::Char('s'), ENTER]);
            assert_eq!(app.settings.theme, ThemeChoice::Dark);
            assert_eq!(app.theme, Theme::Dark);
            assert_eq!(signal.reads.get(), 0);
        }

        #[test]
        fn a_change_of_another_item_keeps_the_resolved_theme_and_reads_nothing() {
            let (mut services, signal) = services_with_signal(Some(Brightness::Light));
            let mut app = App::default();
            app.settings.theme = ThemeChoice::System;
            app.theme = Theme::Dark;
            press(
                &mut app,
                &mut services,
                &[KeyCode::Char('s'), DOWN, DOWN, ENTER],
            );
            assert!(!app.settings.bell_enabled);
            assert_eq!(app.theme, Theme::Dark);
            assert_eq!(signal.reads.get(), 0);
        }

        // ---- the Key bindings section (016, US1) ----

        use super::stop::Rig as StopRig;
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};

        const SAVE_FAILED: &str = "Could not save the key bindings to /s/oxherd/state.json. Nothing was changed: the previous key bindings stay in force. Free disk space or fix permissions on /s/oxherd, then try again.";

        /// Settings, Key bindings, the row of `action`, Enter: a capture is open on it.
        fn start_capture(rig: &mut StopRig, action: Action) {
            rig.press(KeyCode::Char('s'));
            for _ in 0..6 {
                rig.press(DOWN);
            }
            rig.press(ENTER);
            for _ in 0..action.index() {
                rig.press(DOWN);
            }
            rig.press(ENTER);
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            let capture = view.bindings.as_ref().and_then(|section| section.capture);
            assert_eq!(capture.map(|capture| capture.action), Some(action));
        }

        fn last_row(rig: &StopRig, width: u16) -> String {
            drawn(&rig.app, &rig.services, width, 14)
                .pop()
                .unwrap_or_default()
        }

        #[test]
        fn remap_stop_to_x_is_saved_and_in_force() {
            let mut rig = StopRig::new();
            start_capture(&mut rig, Action::Stop);
            rig.press(KeyCode::Char('x'));

            let rows = drawn(&rig.app, &rig.services, 100, 24);
            assert_eq!(rows[11], "> Stop                  x");
            assert_eq!(rig.sink.saved().len(), 1);
            let saved = rig.sink.saved()[0].settings.key_bindings.clone();
            assert_eq!(saved["stop"], ["x"]);
            assert_eq!(saved["delete"], ["X"]);
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);

            let hint = last_row(&rig, 120);
            assert!(hint.contains("x Stop"), "{hint}");
            assert!(!hint.contains("S Stop"), "{hint}");
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::Browse, "the old key does nothing");
            rig.press(KeyCode::Char('x'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
            assert_eq!(rig.sink.saved().len(), 1, "nothing else was saved");
        }

        #[test]
        fn remap_save_failure_keeps_old_binding_and_shows_message() {
            let mut rig = StopRig::over(MemorySink::failing(
                false,
                "No space left on device (os error 28)",
            ));
            start_capture(&mut rig, Action::Stop);
            rig.press(KeyCode::Char('x'));

            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.settings, Settings::default());
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                rig.app.notices[0].lines,
                [SAVE_FAILED, "No space left on device (os error 28)"]
            );
            // The row still shows the old key; the capture has ended.
            let rows = drawn(&rig.app, &rig.services, 100, 24);
            assert_eq!(rows[11], "> Stop                  S");
            // The hint line and the keys in force are the old ones.
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            let hint = last_row(&rig, 120);
            assert!(
                hint.contains("S Stop") && !hint.contains("x Stop"),
                "{hint}"
            );
            rig.press(KeyCode::Char('x'));
            assert_eq!(rig.app.mode, Mode::Browse);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        }

        #[test]
        fn a_committed_but_unconfirmed_remap_is_in_force_with_a_notice() {
            let mut rig = StopRig::over(MemorySink::failing(true, "sync failed"));
            start_capture(&mut rig, Action::Stop);
            rig.press(KeyCode::Char('x'));
            assert_eq!(
                rig.app
                    .settings
                    .key_bindings
                    .first_key(Action::Stop)
                    .describe(),
                "x"
            );
            assert_eq!(rig.app.notices.len(), 1);
        }

        // ---- Reset to defaults (016, US3) ----

        /// A set that differs from the defaults on Stop, Fold, and Detach.
        fn customized_bindings() -> KeyBindings {
            let key = |text: &str| Key::parse(text).unwrap();
            KeyBindings::default()
                .with(Action::Stop, key("x"))
                .with(Action::Fold, key("o"))
                .with(Action::Detach, key("F5"))
        }

        /// Settings, Key bindings, the Reset row, Enter.
        fn press_reset(rig: &mut StopRig) {
            rig.press(KeyCode::Char('s'));
            for _ in 0..6 {
                rig.press(DOWN);
            }
            rig.press(ENTER);
            for _ in 0..Action::ALL.len() {
                rig.press(DOWN);
            }
            rig.press(ENTER);
        }

        #[test]
        fn reset_restores_every_default_and_the_first_run_hint_line() {
            let first_run = StopRig::new();
            let first_run_hint = last_row(&first_run, 120);

            let mut rig = StopRig::new();
            rig.app.settings.key_bindings = customized_bindings();
            let remapped_hint = last_row(&rig, 120);
            assert_ne!(remapped_hint, first_run_hint, "the fixture must differ");
            press_reset(&mut rig);

            assert_eq!(rig.app.settings, Settings::default());
            for action in Action::ALL {
                assert_eq!(
                    rig.app.settings.key_bindings.keys_of(action),
                    first_run.app.settings.key_bindings.keys_of(action),
                    "{action:?}"
                );
            }
            assert!(rig.app.notices.is_empty());
            // The section stays open on the Reset row, with the defaults drawn.
            let rows = drawn(&rig.app, &rig.services, 100, 24);
            assert_eq!(rows[11], "  Stop                  S");
            assert_eq!(rows[17], "> Reset to defaults");
            // One write, holding the defaults.
            assert_eq!(rig.sink.saved().len(), 1);
            let saved = rig.sink.saved()[0].settings.key_bindings.clone();
            assert_eq!(saved["stop"], ["S"]);
            assert_eq!(saved["fold"], ["f"]);
            assert_eq!(saved["detach"], ["Ctrl+]"]);

            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(last_row(&rig, 120), first_run_hint);
            // The old keys do nothing and the default keys act.
            rig.press(KeyCode::Char('x'));
            assert_eq!(rig.app.mode, Mode::Browse);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        }

        #[test]
        fn reset_on_defaults_writes_nothing() {
            let mut rig = StopRig::new();
            press_reset(&mut rig);
            press_reset_again(&mut rig);
            assert!(rig.sink.saved().is_empty(), "{:?}", rig.sink.saved());
            assert!(rig.app.notices.is_empty());
            assert_eq!(rig.app.settings, Settings::default());
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            let section = view.bindings.as_ref().expect("the section stays open");
            assert_eq!((section.capture, section.message.as_deref()), (None, None));
        }

        /// Space on the Reset row of the open section.
        fn press_reset_again(rig: &mut StopRig) {
            rig.press(KeyCode::Char(' '));
        }

        #[test]
        fn reset_save_failure_keeps_bindings() {
            let mut rig = StopRig::over(MemorySink::failing(
                false,
                "No space left on device (os error 28)",
            ));
            let custom = customized_bindings();
            rig.app.settings.key_bindings = custom;
            press_reset(&mut rig);

            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.settings.key_bindings, custom);
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
            assert_eq!(
                rig.app.notices[0].lines,
                [SAVE_FAILED, "No space left on device (os error 28)"]
            );
            // The rows still show the previous keys, and they stay in force.
            let rows = drawn(&rig.app, &rig.services, 100, 24);
            assert_eq!(rows[11], "  Stop                  x");
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            let hint = last_row(&rig, 120);
            assert!(
                hint.contains("x Stop") && !hint.contains("S Stop"),
                "{hint}"
            );
            rig.press(KeyCode::Char('x'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        }

        #[test]
        fn mouse_and_paste_do_nothing_in_key_bindings() {
            let mut rig = StopRig::new();
            rig.press(KeyCode::Char('s'));
            for _ in 0..6 {
                rig.press(DOWN);
            }
            rig.press(ENTER);
            let click = Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
                column: 3,
                row: 4,
                modifiers: KeyModifiers::NONE,
            });
            let events = [
                click,
                Event::Paste("x".to_string()),
                Event::Resize(50, 10),
                Event::FocusGained,
            ];
            // In the section, then again during a capture, which they leave open.
            for capturing in [false, true] {
                if capturing {
                    rig.press(ENTER);
                }
                let before = rig.app.clone();
                for event in &events {
                    rig.app.handle_event(event, &mut rig.services);
                    assert_eq!(rig.app, before, "{event:?} capturing {capturing}");
                }
            }
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn statuses_update_and_bell_rings_during_capture() {
            let mut rig = BellRig::new();
            rig.settle("working");
            let mut keys = services();
            press(
                &mut rig.app,
                &mut keys,
                &[
                    KeyCode::Char('s'),
                    DOWN,
                    DOWN,
                    DOWN,
                    DOWN,
                    DOWN,
                    DOWN,
                    ENTER,
                ],
            );
            press(&mut rig.app, &mut keys, &[DOWN; 9]);
            press(&mut rig.app, &mut keys, &[ENTER]);
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            assert!(view.bindings.as_ref().unwrap().capture.is_some());

            rig.show("idle");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            assert_eq!(rig.tick(2000), 1, "the status changes and the bell rings");
            assert_eq!(rig.status(), SessionStatus::Idle);
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            assert!(
                view.bindings.as_ref().unwrap().capture.is_some(),
                "the capture is still open"
            );
        }

        #[test]
        fn section_never_calls_the_host_or_workspace() {
            let host = ScriptedHost::new();
            let workspaces = ScriptedWorkspaces::new();
            let sink = MemorySink::default();
            let mut services = services_full(
                sink.clone(),
                ScriptedProbe::ok("/work/api"),
                host.clone(),
                RecordingSignals::new(),
                FakeTimer::default(),
            );
            services.workspaces = Box::new(workspaces.clone());
            let mut app = browsing_app();
            app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            let host_before = host.calls();

            press(&mut app, &mut services, &[KeyCode::Char('s')]);
            press(&mut app, &mut services, &[DOWN; 6]);
            press(&mut app, &mut services, &[ENTER]);
            // Every row: a capture that binds a free key, a capture that is cancelled, Reset.
            for code in [
                ENTER,
                KeyCode::Char('u'),
                DOWN,
                ENTER,
                KeyCode::Esc,
                DOWN,
                KeyCode::Char('n'),
                KeyCode::Char('S'),
                KeyCode::Char('X'),
                KeyCode::Backspace,
                KeyCode::Esc,
                KeyCode::Esc,
            ] {
                press(&mut app, &mut services, &[code]);
            }

            assert_eq!(host.calls(), host_before);
            assert!(workspaces.calls().is_empty());
            assert_eq!(app.sessions.sessions.len(), 1);
            assert_eq!(app.projects.projects.len(), 2);
        }

        // ---- refusals and the capture timeout (016, US2) ----

        fn section_message(rig: &StopRig) -> Option<String> {
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            let section = view.bindings.as_ref().expect("the section is open");
            section.message.clone()
        }

        fn capture_open(rig: &StopRig) -> bool {
            let Mode::Settings(view) = &rig.app.mode else {
                panic!("Settings is not open: {:?}", rig.app.mode);
            };
            view.bindings
                .as_ref()
                .is_some_and(|section| section.capture.is_some())
        }

        /// A rig with no live work and the availability pass far off, so that only a capture
        /// can make `next_wake` answer.
        fn quiet_rig() -> StopRig {
            let mut rig = StopRig::new();
            rig.app.sessions = sessions(&[(3, 1, "old", SessionStatus::Exited)]);
            rig.app.next_check = Some(Duration::from_secs(3600));
            rig
        }

        #[test]
        fn conflict_writes_nothing() {
            let mut rig = StopRig::new();
            start_capture(&mut rig, Action::Stop);
            rig.press(KeyCode::Char('X'));

            assert_eq!(
                section_message(&rig).as_deref(),
                Some(
                    "X is used by Delete. Stop keeps S. Choose another key, or give Delete a different key first."
                )
            );
            assert!(!capture_open(&rig));
            assert!(rig.sink.saved().is_empty(), "nothing was written");
            assert_eq!(rig.app.settings, Settings::default());
            // The rows and the hint line still show the old key, and `S` still stops.
            let rows = drawn(&rig.app, &rig.services, 100, 24);
            assert_eq!(rows[11], "> Stop                  S");
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            let hint = last_row(&rig, 120);
            assert!(hint.contains("S Stop"), "{hint}");
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        }

        #[test]
        fn a_refused_key_writes_nothing_even_when_the_sink_would_fail() {
            let mut rig = StopRig::over(MemorySink::failing(false, "No space left on device"));
            start_capture(&mut rig, Action::Stop);
            rig.press(KeyCode::Char('X'));
            assert!(rig.app.notices.is_empty(), "no save was tried");
            assert!(section_message(&rig).is_some());
        }

        #[test]
        fn ctrl_c_in_capture_does_not_quit() {
            let mut rig = StopRig::new();
            start_capture(&mut rig, Action::Stop);
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);

            assert!(!rig.app.should_quit);
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            assert!(!capture_open(&rig));
            assert_eq!(
                section_message(&rig).as_deref(),
                Some(
                    "Ctrl+C is reserved: it always quits the manager from the main screen. Stop keeps S. Press Enter to choose another key."
                )
            );
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn ctrl_c_outside_capture_does_nothing_in_section() {
            let mut rig = StopRig::new();
            rig.press(KeyCode::Char('s'));
            for _ in 0..6 {
                rig.press(DOWN);
            }
            rig.press(ENTER);
            let before = rig.app.clone();
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(!rig.app.should_quit);
            assert_eq!(rig.app, before);
            // Nor in Settings itself, as before.
            rig.press(KeyCode::Esc);
            let before = rig.app.clone();
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(!rig.app.should_quit);
            assert_eq!(rig.app, before);
        }

        #[test]
        fn ctrl_c_still_quits_from_the_main_screen() {
            let mut rig = StopRig::new();
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(rig.app.should_quit);
        }

        #[test]
        fn capture_times_out_at_five_seconds() {
            let mut rig = StopRig::new();
            start_capture(&mut rig, Action::Stop);
            rig.timer.advance(Duration::from_secs(5));
            rig.tick(rig.timer.now());

            assert!(!capture_open(&rig));
            assert_eq!(
                section_message(&rig).as_deref(),
                Some(
                    "No key arrived within 5 seconds. Your terminal may not send that key; some modifier combinations are kept by the macOS terminal or system. Stop keeps S. Press Enter to try again, or choose a different key."
                )
            );
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.settings, Settings::default());
            // A new capture starts normally.
            rig.press(ENTER);
            assert!(capture_open(&rig));
        }

        #[test]
        fn capture_times_out_with_no_live_work() {
            let mut rig = quiet_rig();
            start_capture(&mut rig, Action::Stop);
            rig.timer.advance(Duration::from_secs(5));
            rig.tick(rig.timer.now());
            assert!(!capture_open(&rig));
            assert!(section_message(&rig).is_some());
        }

        #[test]
        fn capture_open_at_4999_ms() {
            for mut rig in [StopRig::new(), quiet_rig()] {
                start_capture(&mut rig, Action::Stop);
                rig.timer.advance(Duration::from_millis(4_999));
                rig.tick(rig.timer.now());
                assert!(capture_open(&rig));
                assert_eq!(section_message(&rig), None);
                // The key that arrives now is still taken.
                rig.press(KeyCode::Char('x'));
                assert_eq!(
                    rig.app
                        .settings
                        .key_bindings
                        .first_key(Action::Stop)
                        .describe(),
                    "x"
                );
            }
        }

        #[test]
        fn ignored_events_do_not_extend_the_deadline() {
            let mut rig = StopRig::new();
            start_capture(&mut rig, Action::Stop);
            let ignored = [
                key(
                    KeyCode::Modifier(ratatui::crossterm::event::ModifierKeyCode::LeftShift),
                    KeyModifiers::SHIFT,
                ),
                key(KeyCode::F(13), KeyModifiers::NONE),
                Event::Paste("x".to_string()),
                Event::Resize(60, 12),
                Event::FocusLost,
                Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Moved,
                    column: 1,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                }),
            ];
            for step in 1..=3 {
                rig.timer.advance(Duration::from_secs(1));
                for event in &ignored {
                    rig.app.handle_event(event, &mut rig.services);
                }
                rig.tick(rig.timer.now());
                assert!(capture_open(&rig), "{step} s");
            }
            rig.timer.advance(Duration::from_secs(2));
            rig.tick(rig.timer.now());
            assert!(
                !capture_open(&rig),
                "5 s after the start, not 5 s after the last event"
            );
        }

        #[test]
        fn next_wake_includes_the_capture_deadline() {
            let mut rig = quiet_rig();
            let hour = Some(Duration::from_secs(3600));
            assert_eq!(rig.app.next_wake(Duration::ZERO), hour);
            start_capture(&mut rig, Action::Stop);
            assert_eq!(
                rig.app.next_wake(Duration::ZERO),
                Some(Duration::from_secs(5))
            );
            assert_eq!(
                rig.app.next_wake(Duration::from_secs(3)),
                Some(Duration::from_secs(2))
            );
            // A passed deadline asks for no wait at all.
            assert_eq!(
                rig.app.next_wake(Duration::from_secs(9)),
                Some(Duration::ZERO)
            );
            // The earlier wake wins: a poll due sooner than the deadline.
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.next_poll = Some(Duration::from_secs(2));
            assert_eq!(
                rig.app.next_wake(Duration::ZERO),
                Some(Duration::from_secs(2))
            );
            // Once the capture has ended only the other wakes are left.
            rig.press(KeyCode::Esc);
            rig.app.sessions = sessions(&[(3, 1, "old", SessionStatus::Exited)]);
            assert_eq!(rig.app.next_wake(Duration::ZERO), hour);
        }
    }

    mod form_defaults {
        use super::new_session::Rig;
        use super::*;

        use crate::settings::Settings;
        use crate::workspace::fake::ScriptedWorkspaces;
        use crate::workspace::{Availability, ObjectId, Unavailable};
        use std::fs;

        fn available() -> Availability {
            Availability::Available {
                base: ObjectId::parse(&"a".repeat(40)).unwrap(),
            }
        }

        /// A rig with `claude` installed, `agy` too when `both`, and isolation available.
        fn rig(both: bool, settings: Settings) -> Rig {
            let mut rig = Rig::new();
            if both {
                rig.install("agy");
            }
            rig.services.workspaces =
                Box::new(ScriptedWorkspaces::new().with_availability(vec![available()]));
            rig.app.settings = settings;
            rig
        }

        fn chosen(rig: &Rig) -> Option<ToolId> {
            rig.form().chosen_tool().map(|tool| tool.id)
        }

        fn with_tool(tool: Option<ToolId>) -> Settings {
            Settings {
                default_tool: tool,
                ..Settings::default()
            }
        }

        #[test]
        fn form_preselects_default_tool() {
            for tool in [ToolId::ClaudeCode, ToolId::Antigravity] {
                let mut rig = rig(true, with_tool(Some(tool)));
                rig.open_form();
                assert_eq!(chosen(&rig), Some(tool));
            }
        }

        #[test]
        fn form_falls_back_when_default_tool_missing() {
            let mut rig = rig(false, with_tool(Some(ToolId::Antigravity)));
            rig.open_form();
            assert_eq!(chosen(&rig), Some(ToolId::ClaudeCode));
            assert_eq!(rig.app.settings.default_tool, Some(ToolId::Antigravity));
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn first_run_preselects_the_first_installed_tool() {
            let mut rig = rig(true, Settings::default());
            rig.open_form();
            assert_eq!(chosen(&rig), Some(ToolId::ClaudeCode));
            rig.press(KeyCode::Esc);

            fs::remove_file(rig.claude()).unwrap();
            rig.open_form();
            assert_eq!(chosen(&rig), Some(ToolId::Antigravity));
        }

        #[test]
        fn form_switch_change_keeps_saved_default() {
            let settings = Settings {
                default_isolation: true,
                ..Settings::default()
            };
            let mut rig = rig(true, settings);
            rig.open_form();
            assert!(rig.form().isolated);
            rig.press(KeyCode::Tab);
            rig.press(KeyCode::Char(' '));
            assert!(!rig.form().isolated);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.settings, settings);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn form_tool_change_keeps_saved_default() {
            let settings = with_tool(Some(ToolId::ClaudeCode));
            let mut rig = rig(true, settings);
            rig.open_form();
            rig.press(KeyCode::BackTab);
            rig.press(KeyCode::Right);
            assert_eq!(chosen(&rig), Some(ToolId::Antigravity));
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.settings, settings);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn default_isolation_sets_the_switch_when_isolation_is_available() {
            for default in [true, false] {
                let mut rig = rig(
                    false,
                    Settings {
                        default_isolation: default,
                        ..Settings::default()
                    },
                );
                rig.open_form();
                assert_eq!(rig.form().isolated, default);
                assert!(rig.form().isolation_enabled());
            }
        }

        #[test]
        fn isolation_unavailable_keeps_the_switch_off_and_disabled_whatever_the_default() {
            for default in [true, false] {
                let mut rig = rig(
                    false,
                    Settings {
                        default_isolation: default,
                        ..Settings::default()
                    },
                );
                rig.services.workspaces =
                    Box::new(ScriptedWorkspaces::new().with_availability(vec![
                        Availability::Unavailable(Unavailable::NoCommits),
                    ]));
                rig.open_form();
                assert!(!rig.form().isolated);
                assert!(!rig.form().isolation_enabled());
            }
        }

        #[test]
        fn a_default_tool_does_not_hide_the_no_tool_refusal() {
            let mut rig = rig(false, with_tool(Some(ToolId::Antigravity)));
            fs::remove_file(rig.claude()).unwrap();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), super::new_session::NO_TOOL_TEXT);
        }
    }

    mod stop {
        use super::*;

        use crate::process::{GroupSignal, RecordingSignals, SignalOutcome};
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{HostCall, ScriptedHost, listing, unknown};
        use crate::sessions::stop::StopPhase;
        use crate::ui::testing::{FakeTimer, services_full, sessions};
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};

        const CONFIRM_ONE: &str = "Stop \"one\"? Its agent will be ended. Files are not touched.";
        const STOPPING: &str = "\"one\" is being stopped; wait until it shows Exited.";
        const KILL_FAILED: &str = "Could not end the agent in \"one\". The session was left running. Try Stop again, or end the process yourself.";

        pub(super) struct Rig {
            pub(super) app: App,
            pub(super) services: Services,
            pub(super) sink: MemorySink,
            pub(super) host: ScriptedHost,
            pub(super) signals: RecordingSignals,
            pub(super) timer: FakeTimer,
        }

        impl Rig {
            /// One project `/work/api`: `one` (id 1, pid 101, selected) and `two` (id 2, pid 102)
            /// Working, `old` (id 3) Exited. The host lists both agents alive.
            pub(super) fn new() -> Self {
                Self::over(MemorySink::default())
            }

            pub(super) fn over(sink: MemorySink) -> Self {
                let host = ScriptedHost::new();
                host.script_liveness([listing(&[(1, 101, false), (2, 102, false)])]);
                let signals = RecordingSignals::new();
                let timer = FakeTimer::default();
                let services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    signals.clone(),
                    timer.clone(),
                );
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[
                    (1, 1, "one", SessionStatus::Working),
                    (2, 1, "two", SessionStatus::Working),
                    (3, 1, "old", SessionStatus::Exited),
                ]);
                app.selected = Some(Selected::Session(SessionId(1)));
                Self {
                    app,
                    services,
                    sink,
                    host,
                    signals,
                    timer,
                }
            }

            pub(super) fn press(&mut self, code: KeyCode) {
                self.press_with(code, KeyModifiers::NONE);
            }

            pub(super) fn press_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
                self.app
                    .handle_event(&key(code, modifiers), &mut self.services);
            }

            pub(super) fn select(&mut self, id: u64) {
                self.app.selected = Some(Selected::Session(SessionId(id)));
            }

            /// `S` then `y` on the selected row, then the tick the run loop makes after every
            /// event: the first one only schedules the first poll.
            fn stop(&mut self) {
                self.press(KeyCode::Char('S'));
                self.press(KeyCode::Char('y'));
                if self.app.next_poll.is_none() {
                    self.tick(self.timer.now());
                }
            }

            pub(super) fn tick(&mut self, at: Duration) {
                self.app.tick(at, &mut self.services);
            }

            pub(super) fn status(&self, id: u64) -> SessionStatus {
                self.app.sessions.get(SessionId(id)).unwrap().status
            }

            pub(super) fn notice_text(&self) -> String {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n")
            }

            fn nothing_happened(&self) {
                assert!(self.host.calls().is_empty(), "{:?}", self.host.calls());
                assert!(self.signals.calls().is_empty());
                assert!(self.sink.saved().is_empty());
                assert!(self.app.stopping.is_empty());
            }
        }

        #[test]
        fn s_with_or_without_shift_asks_for_confirmation_and_touches_nothing() {
            for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
                let mut rig = Rig::new();
                rig.press_with(KeyCode::Char('S'), modifiers);
                assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
                assert!(rig.app.notices.is_empty());
                rig.nothing_happened();
            }
        }

        #[test]
        fn s_on_a_header_or_with_nothing_selected_does_nothing() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Char('S'));
            rig.app.selected = None;
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.notices.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn lower_case_s_is_not_stop() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('s'));
            // Plain `s` opens Settings (feature 014); it stops nothing.
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            rig.nothing_happened();
        }

        #[test]
        fn only_y_confirms_every_other_key_cancels_with_nothing_changed() {
            let others = [
                (KeyCode::Char('n'), KeyModifiers::NONE),
                (KeyCode::Char('Y'), KeyModifiers::NONE),
                (KeyCode::Char('Y'), KeyModifiers::SHIFT),
                (KeyCode::Char('y'), KeyModifiers::CONTROL),
                (KeyCode::Char('y'), KeyModifiers::ALT),
                (KeyCode::Char('S'), KeyModifiers::NONE),
                (KeyCode::Char('q'), KeyModifiers::NONE),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Tab, KeyModifiers::NONE),
                (KeyCode::Up, KeyModifiers::NONE),
            ];
            for (code, modifiers) in others {
                let mut rig = Rig::new();
                rig.press(KeyCode::Char('S'));
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, Mode::Browse, "{code:?} {modifiers:?}");
                assert_eq!(rig.status(1), SessionStatus::Working);
                assert!(!rig.app.should_quit, "{code:?} {modifiers:?}");
                rig.nothing_happened();
            }
        }

        #[test]
        fn paste_mouse_focus_resize_and_releases_keep_the_confirmation() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('S'));
            let events = [
                Event::Paste("y".to_string()),
                Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Moved,
                    column: 0,
                    row: 0,
                    modifiers: KeyModifiers::NONE,
                }),
                Event::FocusGained,
                Event::FocusLost,
                Event::Resize(80, 24),
                key_of_kind(
                    KeyCode::Char('y'),
                    KeyModifiers::NONE,
                    KeyEventKind::Release,
                ),
                key_of_kind(KeyCode::Esc, KeyModifiers::NONE, KeyEventKind::Repeat),
            ];
            for event in events {
                rig.app.handle_event(&event, &mut rig.services);
                assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)), "{event:?}");
            }
            rig.nothing_happened();
        }

        #[test]
        fn force_quit_in_the_confirmation_quits_and_changes_nothing() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('S'));
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(rig.app.should_quit);
            rig.nothing_happened();
        }

        #[test]
        fn stop_on_an_exited_row_says_so_and_opens_no_confirmation() {
            let mut rig = Rig::new();
            rig.select(3);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.notice_text(),
                "\"old\" has exited; press Enter to view its last output, or X to delete it."
            );
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            rig.nothing_happened();
        }

        #[test]
        fn y_on_a_live_agent_hangs_up_its_group_and_marks_the_row_stopping() {
            let mut rig = Rig::new();
            rig.timer.advance(ms(300));
            rig.stop();
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            let stopping = rig.app.stopping[&SessionId(1)];
            assert_eq!(stopping.pid, 101);
            assert_eq!(stopping.phase, StopPhase::Requested);
            assert_eq!(stopping.deadline, ms(5300));
            assert_eq!(stopping.then, StopThen::MarkExited);
            // Nothing is written until the agent has ended; the row stays Working.
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn y_on_an_agent_that_ended_since_s_marks_it_exited_with_one_write_and_a_notice() {
            for ended in [listing(&[]), listing(&[(1, 101, true)]), Liveness::NoServer] {
                let mut rig = Rig::new();
                rig.host.script_liveness([ended]);
                rig.stop();
                assert_eq!(rig.status(1), SessionStatus::Exited);
                assert_eq!(rig.sink.saved().len(), 1);
                assert_eq!(
                    rig.notice_text(),
                    "\"one\" has exited; press Enter to view its last output, or X to delete it."
                );
                assert!(rig.signals.calls().is_empty());
                assert!(rig.app.stopping.is_empty());
            }
        }

        #[test]
        fn y_with_an_unknown_answer_raises_the_host_query_notice_and_sends_no_signal() {
            let mut rig = Rig::new();
            rig.host.script_liveness([unknown("timed out after 2s")]);
            rig.stop();
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.signals.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
            assert!(rig.notice_text().ends_with("timed out after 2s"));
        }

        #[test]
        fn a_failed_hangup_leaves_the_session_running_with_the_kill_failed_notice() {
            let mut rig = Rig::new();
            rig.signals
                .push_result(Err(io::Error::other("Operation not permitted")));
            rig.stop();
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(
                rig.notice_text(),
                format!("{KILL_FAILED}\nOperation not permitted")
            );
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
        }

        #[test]
        fn a_pid_of_one_or_less_is_never_signaled() {
            for pid in [0, 1] {
                let mut rig = Rig::new();
                rig.host.script_liveness([listing(&[(1, pid, false)])]);
                rig.stop();
                assert!(rig.signals.calls().is_empty(), "pid {pid}");
                assert!(rig.app.stopping.is_empty(), "pid {pid}");
                assert_eq!(rig.status(1), SessionStatus::Working);
                assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
                assert!(rig.notice_text().starts_with(KILL_FAILED), "pid {pid}");
            }
        }

        #[test]
        fn an_agent_that_ends_on_the_hangup_becomes_exited_at_the_next_poll() {
            let mut rig = Rig::new();
            rig.stop();
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(2), SessionStatus::Working);
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            // No kill, and no notice: the user is in the list and sees the row change.
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn the_kill_goes_out_when_the_grace_is_over_and_not_before() {
            let mut rig = Rig::new();
            rig.stop();
            rig.tick(ms(1000));
            rig.tick(ms(4999));
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            rig.tick(ms(5000));
            assert_eq!(
                rig.signals.calls(),
                [(101, GroupSignal::Hangup), (101, GroupSignal::Kill)]
            );
            let stopping = rig.app.stopping[&SessionId(1)];
            assert_eq!(stopping.phase, StopPhase::Forced);
            assert_eq!(stopping.deadline, ms(7000));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn the_kill_is_not_sent_twice() {
            let mut rig = Rig::new();
            rig.stop();
            rig.tick(ms(5000));
            rig.tick(ms(6000));
            rig.tick(ms(6999));
            let kills = rig
                .signals
                .calls()
                .into_iter()
                .filter(|(_, signal)| *signal == GroupSignal::Kill)
                .count();
            assert_eq!(kills, 1);
        }

        #[test]
        fn an_agent_that_ends_on_the_kill_becomes_exited() {
            let mut rig = Rig::new();
            rig.stop();
            rig.tick(ms(5000));
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(6000));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn two_seconds_after_the_kill_the_stop_fails_and_the_session_stays_working() {
            let mut rig = Rig::new();
            rig.stop();
            rig.tick(ms(5000));
            rig.tick(ms(6999));
            assert!(rig.app.notices.is_empty());
            rig.tick(ms(7000));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.notice_text(), KILL_FAILED);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert!(rig.sink.saved().is_empty());
            // Nothing more is sent, and Stop can be tried again.
            let sent = rig.signals.calls().len();
            rig.tick(ms(9000));
            assert_eq!(rig.signals.calls().len(), sent);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
        }

        #[test]
        fn a_failed_kill_ends_the_stop_with_the_os_text() {
            let mut rig = Rig::new();
            rig.stop();
            rig.signals
                .push_result(Err(io::Error::other("Operation not permitted")));
            rig.tick(ms(5000));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(
                rig.notice_text(),
                format!("{KILL_FAILED}\nOperation not permitted")
            );
        }

        #[test]
        fn a_group_that_is_already_gone_counts_as_ended_at_the_next_listing() {
            let mut rig = Rig::new();
            rig.signals.push_result(Ok(SignalOutcome::Gone));
            rig.stop();
            assert!(rig.app.stopping.contains_key(&SessionId(1)));
            assert_eq!(rig.status(1), SessionStatus::Working);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.status(1), SessionStatus::Exited);
        }

        #[test]
        fn an_unknown_answer_counts_as_still_running_and_raises_one_host_query_notice() {
            let mut rig = Rig::new();
            rig.stop();
            rig.host.script_liveness([unknown("timed out after 2s")]);
            rig.tick(ms(1000));
            rig.tick(ms(2000));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.stopping.contains_key(&SessionId(1)));
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
            // The deadline still escalates: only a definitive answer ends a stop early.
            rig.tick(ms(5000));
            assert_eq!(
                rig.signals.calls(),
                [(101, GroupSignal::Hangup), (101, GroupSignal::Kill)]
            );
        }

        #[test]
        fn attach_stop_and_delete_on_a_stopping_row_say_so_and_change_nothing() {
            for key_code in [KeyCode::Enter, KeyCode::Char('S'), KeyCode::Char('X')] {
                let mut rig = Rig::new();
                rig.stop();
                let host_calls = rig.host.calls();
                let signal_calls = rig.signals.calls();
                let stopping = rig.app.stopping.clone();
                rig.press(key_code);
                assert_eq!(rig.app.mode, Mode::Browse, "{key_code:?}");
                assert_eq!(rig.app.effect, None, "{key_code:?}");
                assert_eq!(rig.notice_text(), STOPPING, "{key_code:?}");
                assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
                assert_eq!(rig.host.calls(), host_calls);
                assert_eq!(rig.signals.calls(), signal_calls);
                assert_eq!(rig.app.stopping, stopping);
                assert!(rig.sink.saved().is_empty());
                assert_eq!(rig.app.sessions.sessions.len(), 3);
            }
        }

        #[test]
        fn several_sessions_stop_at_once_each_on_its_own_schedule() {
            let mut rig = Rig::new();
            rig.stop();
            rig.timer.advance(ms(2000));
            rig.select(2);
            rig.stop();
            assert_eq!(
                rig.signals.calls(),
                [(101, GroupSignal::Hangup), (102, GroupSignal::Hangup)]
            );
            assert_eq!(rig.app.stopping[&SessionId(1)].deadline, ms(5000));
            assert_eq!(rig.app.stopping[&SessionId(2)].deadline, ms(7000));

            // `one` ends on its own; `two` ignores the hang-up and is killed at its own deadline.
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(3000));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(2), SessionStatus::Working);
            assert_eq!(rig.app.stopping.len(), 1);
            rig.tick(ms(6999));
            assert_eq!(rig.signals.calls().len(), 2);
            rig.tick(ms(7000));
            assert_eq!(rig.signals.calls().last(), Some(&(102, GroupSignal::Kill)));
        }

        #[test]
        fn two_sessions_ending_in_one_poll_are_written_once() {
            let mut rig = Rig::new();
            rig.stop();
            rig.select(2);
            rig.stop();
            rig.host.script_liveness([listing(&[])]);
            rig.tick(ms(1000));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn a_failed_write_after_the_agent_ended_keeps_the_status_and_says_so() {
            let mut rig = Rig::over(MemorySink::failing(false, "No space left on device"));
            rig.stop();
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
        }

        #[test]
        fn selection_keys_work_while_a_session_is_stopping() {
            let mut rig = Rig::new();
            rig.stop();
            rig.press(KeyCode::Char('j'));
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            rig.press(KeyCode::Down);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(3))));
            rig.press(KeyCode::Char('k'));
            rig.press(KeyCode::Up);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            // Another session can be stopped meanwhile, and a new one started.
            rig.select(2);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(2)));
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Char('n'));
            assert!(matches!(rig.app.mode, Mode::Browse | Mode::NewSession(_)));
            assert!(rig.app.stopping.contains_key(&SessionId(1)));
        }

        #[test]
        fn next_wake_is_the_poll_while_a_stop_runs() {
            let mut rig = Rig::new();
            rig.stop();
            rig.tick(ms(0));
            assert_eq!(rig.app.next_poll_wake(ms(0)), Some(ms(500)));
        }

        #[test]
        fn a_stop_does_not_hold_up_the_loop_after_it_ends() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.stop();
            rig.host.script_liveness([listing(&[])]);
            rig.tick(ms(1000));
            assert_eq!(rig.app.next_poll_wake(ms(1000)), None);
        }

        #[test]
        fn quit_during_a_stop_drops_the_map_and_writes_nothing() {
            let mut rig = Rig::new();
            rig.stop();
            let signals = rig.signals.calls();
            rig.press(KeyCode::Char('q'));
            assert!(rig.app.should_quit);
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.signals.calls(), signals);
            assert!(rig.sink.saved().is_empty());

            let mut rig = Rig::new();
            rig.stop();
            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);
            assert!(rig.app.should_quit);
            assert!(rig.app.stopping.is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn every_key_in_the_confirmation_and_a_big_paste_do_not_crash() {
            let big = "x".repeat(1 << 20);
            let codes = [
                KeyCode::Char('y'),
                KeyCode::Char('S'),
                KeyCode::Enter,
                KeyCode::Esc,
                KeyCode::Tab,
                KeyCode::BackTab,
                KeyCode::Backspace,
                KeyCode::Left,
                KeyCode::F(5),
            ];
            let mut rig = Rig::new();
            for code in codes {
                rig.app.mode = Mode::ConfirmStop(SessionId(1));
                rig.press(code);
                rig.app.should_quit = false;
            }
            // A confirmation for a session that is gone cancels quietly.
            rig.app.mode = Mode::ConfirmStop(SessionId(99));
            rig.press(KeyCode::Char('y'));
            assert_eq!(rig.app.mode, Mode::Browse);
            rig.app.mode = Mode::ConfirmStop(SessionId(1));
            rig.app.handle_event(&Event::Paste(big), &mut rig.services);
            let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut rig.app, &rig.services);
                })
                .unwrap();
        }

        #[test]
        fn the_confirmation_names_the_session() {
            assert_eq!(confirm_stop_line("one"), CONFIRM_ONE);
        }
    }

    mod delete {
        use super::stop::Rig;
        use super::*;

        use crate::process::{GroupSignal, SignalOutcome};
        use crate::session_host::fake::{HostCall, listing, unknown};
        use crate::sessions::stop::StopPhase;
        use crate::ui::testing::{location, sessions};

        const CONFIRM_RUNNING: &str = "Delete \"one\"? Its agent is still running and will be ended first. Files are not touched.";
        const CONFIRM_EXITED: &str = "Delete \"old\"? Files are not touched.";
        const KILL_FAILED: &str = "Could not end the agent in \"one\". The session was left running. Try Stop again, or end the process yourself.";

        fn handle(id: u64) -> crate::session_host::Handle {
            crate::session_host::Handle::of(SessionId(id))
        }

        impl Rig {
            /// `X` then `y` on the selected row, then the tick the run loop makes after every
            /// event: the first one only schedules the first poll.
            fn delete(&mut self) {
                self.press(KeyCode::Char('X'));
                self.press(KeyCode::Char('y'));
                if self.app.next_poll.is_none() {
                    self.tick(self.timer.now());
                }
            }

            fn has(&self, id: u64) -> bool {
                self.app.sessions.get(SessionId(id)).is_some()
            }
        }

        #[test]
        fn failed_delete_removal_rechecks_at_once() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(3, 103, true)])]);
            rig.host.push_remove(Err(HostFailure {
                what: "remove the session".to_string(),
                detail: "server exited".to_string(),
            }));
            rig.select(3);
            rig.delete();

            assert!(!rig.has(3));
            assert_eq!(
                rig.host.calls(),
                [HostCall::Liveness, HostCall::Remove(handle(3))]
            );
            // A check is due at once, whatever the poll schedule said.
            assert!(rig.app.recheck);
            assert_eq!(rig.app.next_poll, Some(rig.timer.now()));
            assert_eq!(rig.app.next_wake(rig.timer.now()), Some(Duration::ZERO));
            rig.tick(rig.timer.now());
            assert!(!rig.app.recheck);
            assert_eq!(
                rig.host
                    .calls()
                    .iter()
                    .filter(|call| **call == HostCall::Liveness)
                    .count(),
                2
            );
        }

        #[test]
        fn the_confirmation_texts_name_the_session_and_say_whether_the_agent_runs() {
            assert_eq!(confirm_delete_line("one", true), CONFIRM_RUNNING);
            assert_eq!(confirm_delete_line("old", false), CONFIRM_EXITED);
        }

        #[test]
        fn x_with_or_without_shift_on_a_session_asks_and_touches_nothing() {
            for (id, expected) in [(1, CONFIRM_RUNNING), (3, CONFIRM_EXITED)] {
                for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
                    let mut rig = Rig::new();
                    rig.select(id);
                    rig.press_with(KeyCode::Char('X'), modifiers);
                    assert_eq!(
                        rig.app.mode,
                        Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(id) })
                    );
                    let running = rig.status(id) == SessionStatus::Working;
                    let name = rig.app.sessions.get(SessionId(id)).unwrap().name.clone();
                    assert_eq!(confirm_delete_line(&name, running), expected);
                    assert!(rig.app.notices.is_empty());
                    assert!(rig.host.calls().is_empty());
                    assert!(rig.signals.calls().is_empty());
                    assert!(rig.sink.saved().is_empty());
                }
            }
        }

        #[test]
        fn the_summary_is_y_delete_any_other_key_cancel() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('X'));
            assert_eq!(
                rig.app
                    .settings
                    .key_bindings
                    .summary_for(render::summary_state(&rig.app), false),
                "y Delete  any other key Cancel"
            );
        }

        #[test]
        fn only_y_confirms_every_other_key_cancels_with_nothing_changed() {
            let others = [
                (KeyCode::Char('n'), KeyModifiers::NONE),
                (KeyCode::Char('Y'), KeyModifiers::NONE),
                (KeyCode::Char('y'), KeyModifiers::CONTROL),
                (KeyCode::Char('X'), KeyModifiers::NONE),
                (KeyCode::Char('q'), KeyModifiers::NONE),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
            ];
            for (code, modifiers) in others {
                let mut rig = Rig::new();
                rig.press(KeyCode::Char('X'));
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, Mode::Browse, "{code:?} {modifiers:?}");
                assert!(rig.has(1));
                assert!(!rig.app.should_quit, "{code:?} {modifiers:?}");
                assert!(rig.host.calls().is_empty());
                assert!(rig.signals.calls().is_empty());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.app.stopping.is_empty());
            }
        }

        #[test]
        fn x_on_a_header_keeps_its_project_remove_meaning() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Char('X'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Project);
            assert_eq!(
                rig.notice_text(),
                "Cannot remove \"api\": it has 3 sessions. Nothing was changed. Delete its sessions first."
            );
        }

        #[test]
        fn a_project_is_removable_only_after_its_last_session_including_exited_is_deleted() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(3, 1, "old", SessionStatus::Exited)]);
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Char('X'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.notice_text().contains("it has 1 session."));

            rig.select(3);
            rig.delete();
            assert!(!rig.has(3));
            rig.app.selected = Some(Selected::Project(ProjectId(1)));
            rig.press(KeyCode::Char('X'));
            assert_eq!(rig.app.mode, Mode::ConfirmRemove(ProjectId(1)));
            rig.press(KeyCode::Char('y'));
            assert!(rig.app.projects.projects.is_empty());
        }

        #[test]
        fn exited_with_the_handle_absent_is_removed_without_any_signal() {
            let mut rig = Rig::new();
            rig.select(3);
            rig.delete();
            assert!(!rig.has(3));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert!(rig.signals.calls().is_empty());
            assert!(rig.app.stopping.is_empty());
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert!(saved[0].sessions.iter().all(|stored| stored.id != 3));
            // The counter is kept, so the id is never reused.
            assert_eq!(saved[0].next_session_id, 4);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn exited_with_a_dead_leftover_is_removed_from_the_host_then_the_list() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(3, 103, true)])]);
            rig.select(3);
            rig.delete();
            assert!(!rig.has(3));
            assert_eq!(
                rig.host.calls(),
                [HostCall::Liveness, HostCall::Remove(handle(3))]
            );
            assert!(rig.signals.calls().is_empty());
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn exited_with_a_live_leftover_takes_the_stop_path_then_is_removed() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(3, 103, false)])]);
            rig.select(3);
            rig.delete();
            assert_eq!(rig.signals.calls(), [(103, GroupSignal::Hangup)]);
            let stopping = rig.app.stopping[&SessionId(3)];
            assert_eq!(stopping.then, StopThen::Delete);
            assert_eq!(stopping.phase, StopPhase::Requested);
            // Nothing is written and nothing is removed until the agent has ended.
            assert!(rig.has(3));
            assert!(rig.sink.saved().is_empty());

            rig.host
                .script_liveness([listing(&[(1, 101, false), (2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(!rig.has(3));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.sink.saved().len(), 1);
            // The tick ends with the capture of the agents that still run.
            assert_eq!(
                rig.host.calls().last(),
                Some(&HostCall::Screens(vec![handle(1), handle(2)]))
            );
        }

        #[test]
        fn running_hangs_up_then_removes_the_record_once_the_agent_has_ended() {
            let mut rig = Rig::new();
            rig.delete();
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            let stopping = rig.app.stopping[&SessionId(1)];
            assert_eq!(stopping.then, StopThen::Delete);
            assert_eq!(stopping.deadline, ms(5000));
            assert!(rig.has(1));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.sink.saved().is_empty());

            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(!rig.has(1));
            assert!(rig.has(2));
            assert!(rig.app.stopping.is_empty());
            // The agent is gone from the listing, so there is nothing to remove from the host.
            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Remove(_)))
            );
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(rig.signals.calls().len(), 1);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_dead_pane_left_in_the_host_is_removed_before_the_record() {
            let mut rig = Rig::new();
            rig.delete();
            rig.host
                .script_liveness([listing(&[(1, 101, true), (2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(!rig.has(1));
            let calls = rig.host.calls();
            assert_eq!(
                calls[calls.len() - 2..],
                [
                    HostCall::Remove(handle(1)),
                    HostCall::Screens(vec![handle(2)])
                ]
            );
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn a_running_agent_that_ignores_the_hangup_is_killed_then_removed() {
            let mut rig = Rig::new();
            rig.delete();
            rig.tick(ms(5000));
            assert_eq!(
                rig.signals.calls(),
                [(101, GroupSignal::Hangup), (101, GroupSignal::Kill)]
            );
            assert_eq!(rig.app.stopping[&SessionId(1)].then, StopThen::Delete);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(6000));
            assert!(!rig.has(1));
            assert!(rig.app.stopping.is_empty());
        }

        #[test]
        fn selection_moves_to_the_next_visible_row_else_the_previous() {
            let mut rig = Rig::new();
            rig.select(1);
            rig.delete();
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));

            // The last row: the previous one is selected.
            let mut rig = Rig::new();
            rig.select(3);
            rig.delete();
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));

            // The only session: the project header.
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(3, 1, "old", SessionStatus::Exited)]);
            rig.select(3);
            rig.delete();
            assert_eq!(rig.app.selected, Some(Selected::Project(ProjectId(1))));
        }

        #[test]
        fn a_selection_moved_away_while_the_agent_ends_is_kept() {
            let mut rig = Rig::new();
            rig.delete();
            rig.select(2);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(!rig.has(1));
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
        }

        #[test]
        fn a_kill_that_does_not_end_the_agent_keeps_the_record() {
            let mut rig = Rig::new();
            rig.delete();
            rig.tick(ms(5000));
            rig.tick(ms(7000));
            assert!(rig.has(1));
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.notice_text(), KILL_FAILED);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_failed_hangup_keeps_the_record_with_the_os_text() {
            let mut rig = Rig::new();
            rig.signals
                .push_result(Err(io::Error::other("Operation not permitted")));
            rig.delete();
            assert!(rig.has(1));
            assert!(rig.app.stopping.is_empty());
            assert_eq!(
                rig.notice_text(),
                format!("{KILL_FAILED}\nOperation not permitted")
            );
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_group_that_is_already_gone_counts_as_ended_at_the_next_listing() {
            let mut rig = Rig::new();
            rig.signals.push_result(Ok(SignalOutcome::Gone));
            rig.delete();
            assert!(rig.has(1));
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(!rig.has(1));
        }

        #[test]
        fn a_failed_write_keeps_the_record_and_says_so() {
            let mut rig = Rig::over(MemorySink::failing(false, "No space left on device"));
            rig.select(3);
            rig.delete();
            assert!(rig.has(3));
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::StateWrite);
            let location = location();
            assert_eq!(
                rig.notice_text(),
                format!(
                    "Could not delete \"old\": saved state could not be written to {}. The session was kept and saved state was left unchanged. Free disk space or fix permissions on {}, then press X again.\nNo space left on device",
                    location.state_file.display(),
                    location.dir.display(),
                )
            );
        }

        #[test]
        fn a_failed_write_after_the_agent_ended_shows_it_exited_with_one_notice() {
            let mut rig = Rig::over(MemorySink::failing(false, "No space left on device"));
            rig.delete();
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(rig.has(1));
            assert_eq!(rig.status(1), SessionStatus::Exited);
            assert!(rig.app.stopping.is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert!(rig.notice_text().starts_with("Could not delete \"one\""));
            // Pressing X again takes the Exited path and tries the write again.
            rig.press(KeyCode::Char('X'));
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
            );
        }

        #[test]
        fn an_unknown_answer_keeps_the_record_and_sends_no_signal() {
            for id in [1, 3] {
                let mut rig = Rig::new();
                rig.host.script_liveness([unknown("timed out after 2s")]);
                rig.select(id);
                rig.delete();
                assert!(rig.has(id));
                assert!(rig.signals.calls().is_empty());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.app.stopping.is_empty());
                assert_eq!(rig.app.notices.len(), 1);
                assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
                assert!(rig.notice_text().ends_with("timed out after 2s"));
            }
        }

        #[test]
        fn delete_on_a_stopping_row_says_so_and_a_stale_confirmation_changes_nothing() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('S'));
            rig.press(KeyCode::Char('y'));
            rig.app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) });
            let signals = rig.signals.calls();
            rig.press(KeyCode::Char('y'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.stopping[&SessionId(1)].then, StopThen::MarkExited);
            assert_eq!(rig.signals.calls(), signals);
            assert!(rig.has(1));
            assert!(rig.sink.saved().is_empty());
            assert_eq!(
                rig.notice_text(),
                "\"one\" is being stopped; wait until it shows Exited."
            );
        }

        #[test]
        fn a_confirmation_for_a_session_that_is_gone_cancels_quietly() {
            let mut rig = Rig::new();
            rig.app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(99) });
            rig.press(KeyCode::Char('y'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.notices.is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn quit_during_a_delete_drops_the_stop_and_removes_nothing() {
            let mut rig = Rig::new();
            rig.delete();
            rig.press(KeyCode::Char('q'));
            assert!(rig.app.should_quit);
            assert!(rig.app.stopping.is_empty());
            assert!(rig.has(1));
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn every_key_in_the_confirmation_and_a_big_paste_do_not_crash() {
            let mut rig = Rig::new();
            for code in [
                KeyCode::Char('y'),
                KeyCode::Char('X'),
                KeyCode::Tab,
                KeyCode::BackTab,
                KeyCode::Backspace,
                KeyCode::F(5),
            ] {
                rig.app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(3) });
                rig.press(code);
                rig.app.should_quit = false;
            }
            rig.app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) });
            rig.app
                .handle_event(&Event::Paste("x".repeat(1 << 20)), &mut rig.services);
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut rig.app, &rig.services);
                })
                .unwrap();
        }
    }
    mod isolated_delete {
        use super::stop::Rig;
        use super::*;

        use crate::process::GroupSignal;
        use crate::session_host::fake::listing;
        use crate::workspace::fake::{ScriptedWorkspaces, WorkspaceCall};
        use crate::workspace::{Inspection, ObjectId, RemovalReport};

        const PROJECT: &str = "/work/api";
        const KILL_FAILED: &str = "Could not end the agent in \"one\". The session was left running. Try Stop again, or end the process yourself.";

        fn base() -> ObjectId {
            ObjectId::parse(&"a".repeat(40)).unwrap()
        }

        fn workspace(name: &str, removed: bool) -> Workspace {
            Workspace {
                path: PathBuf::from(format!("/work/api-oxherd/{name}")),
                branch: format!("oxherd/{name}"),
                base: base(),
                removed,
            }
        }

        fn present(changed: u64, unmerged: u64) -> Inspection {
            Inspection::Present {
                changed,
                unmerged,
                branch_tip: Some(base()),
                head: base(),
            }
        }

        fn gone(unmerged: u64) -> Inspection {
            Inspection::FolderGone {
                branch_tip: Some(base()),
                unmerged,
                registered: false,
            }
        }

        fn unverified(detail: &str) -> Inspection {
            Inspection::Unverified {
                detail: detail.to_string(),
            }
        }

        fn clean(id: u64) -> Mode {
            Mode::ConfirmDelete(DeleteDecision::Clean { id: SessionId(id) })
        }

        fn dirty(id: u64, changed: u64, unmerged: u64) -> Mode {
            Mode::ConfirmDelete(DeleteDecision::Dirty {
                id: SessionId(id),
                changed,
                unmerged,
            })
        }

        /// The stop rig with sessions 1 (`one`, Working) and 3 (`old`, Exited) isolated, and a
        /// gateway that answers `inspections` in order.
        fn rig_over(sink: MemorySink, inspections: Vec<Inspection>) -> (Rig, ScriptedWorkspaces) {
            let mut rig = Rig::over(sink);
            let workspaces = ScriptedWorkspaces::new().with_inspect(inspections);
            rig.services.workspaces = Box::new(workspaces.clone());
            for session in &mut rig.app.sessions.sessions {
                if session.id == SessionId(1) || session.id == SessionId(3) {
                    session.isolated = true;
                    session.workspace = Some(workspace(&session.name, false));
                }
            }
            (rig, workspaces)
        }

        fn isolated(inspections: Vec<Inspection>) -> (Rig, ScriptedWorkspaces) {
            rig_over(MemorySink::default(), inspections)
        }

        fn inspect_call(name: &str) -> WorkspaceCall {
            WorkspaceCall::Inspect {
                project: PathBuf::from(PROJECT),
                workspace: workspace(name, false),
            }
        }

        fn remove_call(name: &str, force: bool) -> WorkspaceCall {
            WorkspaceCall::Remove {
                project: PathBuf::from(PROJECT),
                workspace: workspace(name, false),
                force,
            }
        }

        fn removes(workspaces: &ScriptedWorkspaces) -> Vec<WorkspaceCall> {
            workspaces
                .calls()
                .into_iter()
                .filter(|call| matches!(call, WorkspaceCall::Remove { .. }))
                .collect()
        }

        /// The saves so far (the poll writes the Exited status of the ended agent) all still
        /// hold session `id`.
        fn assert_still_recorded(rig: &Rig, id: u64) {
            assert!(
                rig.sink
                    .saved()
                    .iter()
                    .all(|state| state.sessions.iter().any(|stored| stored.id == id))
            );
        }

        /// `X` on the selected row, then `key`, then the tick the run loop makes after every
        /// event.
        fn ask(rig: &mut Rig, keys: &[char]) {
            rig.press(KeyCode::Char('X'));
            for key in keys {
                rig.press(KeyCode::Char(*key));
            }
            if rig.app.next_poll.is_none() {
                rig.tick(rig.timer.now());
            }
        }

        #[test]
        fn the_decision_follows_the_inspection() {
            let cases = [
                (present(0, 0), clean(1)),
                (present(3, 0), dirty(1, 3, 0)),
                (present(0, 2), dirty(1, 0, 2)),
                (present(1, 1), dirty(1, 1, 1)),
                (gone(0), clean(1)),
                (gone(4), dirty(1, 0, 4)),
                (
                    unverified("fatal: not a git repository"),
                    Mode::ConfirmDelete(DeleteDecision::Unverified {
                        id: SessionId(1),
                        detail: "fatal: not a git repository".to_string(),
                    }),
                ),
            ];
            for (inspection, expected) in cases {
                let (mut rig, workspaces) = isolated(vec![inspection.clone()]);
                rig.press(KeyCode::Char('X'));
                assert_eq!(rig.app.mode, expected, "{inspection:?}");
                assert_eq!(workspaces.calls(), [inspect_call("one")]);
                // Asking changes nothing.
                assert!(rig.host.calls().is_empty());
                assert!(rig.signals.calls().is_empty());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.app.notices.is_empty());
            }
        }

        #[test]
        fn a_session_without_a_workspace_or_with_a_removed_one_asks_the_plain_question_with_no_git()
        {
            let (mut rig, workspaces) = isolated(Vec::new());
            rig.select(2);
            rig.press(KeyCode::Char('X'));
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(2) })
            );

            rig.app.mode = Mode::Browse;
            for session in &mut rig.app.sessions.sessions {
                if session.id == SessionId(3) {
                    session.workspace = Some(workspace("old", true));
                }
            }
            rig.select(3);
            rig.press(KeyCode::Char('X'));
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(3) })
            );
            assert!(workspaces.calls().is_empty());
        }

        #[test]
        fn the_texts_are_the_contract_texts() {
            assert_eq!(
                confirm_clean_line("fix-login", false),
                "Delete \"fix-login\"? Its workspace and branch oxherd/fix-login will be removed."
            );
            assert_eq!(
                confirm_clean_line("fix-login", true),
                "Delete \"fix-login\"? Its agent is still running and will be ended first. Its workspace and branch oxherd/fix-login will be removed."
            );
            let cases = [
                (
                    3,
                    0,
                    "\"fix-login\" has 3 changed files that exist nowhere else.",
                ),
                (
                    0,
                    2,
                    "\"fix-login\" has 2 unmerged commits that exist nowhere else.",
                ),
                (
                    1,
                    1,
                    "\"fix-login\" has 1 changed file and 1 unmerged commit that exist nowhere else.",
                ),
                (
                    1,
                    0,
                    "\"fix-login\" has 1 changed file that exist nowhere else.",
                ),
                (
                    0,
                    1,
                    "\"fix-login\" has 1 unmerged commit that exist nowhere else.",
                ),
                (
                    6,
                    3,
                    "\"fix-login\" has 6 changed files and 3 unmerged commits that exist nowhere else.",
                ),
            ];
            for (changed, unmerged, expected) in cases {
                assert_eq!(dirty_line("fix-login", changed, unmerged, false), expected);
                assert_eq!(
                    dirty_line("fix-login", changed, unmerged, true),
                    format!("{expected} Its agent is still running and will be ended first.")
                );
            }
            assert_eq!(
                unverified_lines(
                    "fix-login",
                    &workspace("fix-login", false),
                    "fatal: bad object\nsecond line"
                ),
                [
                    "Could not verify the workspace of \"fix-login\", so it will not be deleted. Its folder /work/api-oxherd/fix-login and branch oxherd/fix-login are left as they are.",
                    "fatal: bad object",
                    "second line",
                ]
            );
        }

        #[test]
        fn the_summary_matches_the_decision() {
            for (inspection, expected) in [
                (present(0, 0), "y Delete  any other key Cancel"),
                (
                    present(1, 0),
                    "k Keep workspace and branch  d Delete everything  any other key Cancel",
                ),
                (
                    unverified("x"),
                    "k Remove session, keep workspace  any other key Cancel",
                ),
            ] {
                let (mut rig, _) = isolated(vec![inspection]);
                rig.press(KeyCode::Char('X'));
                assert_eq!(
                    rig.app
                        .settings
                        .key_bindings
                        .summary_for(render::summary_state(&rig.app), false),
                    expected
                );
            }
        }

        #[test]
        fn only_y_confirms_a_clean_workspace() {
            let others = [
                (KeyCode::Char('k'), KeyModifiers::NONE),
                (KeyCode::Char('d'), KeyModifiers::NONE),
                (KeyCode::Char('Y'), KeyModifiers::NONE),
                (KeyCode::Char('y'), KeyModifiers::CONTROL),
                (KeyCode::Char('x'), KeyModifiers::NONE),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
            ];
            for (code, modifiers) in others {
                let (mut rig, workspaces) = isolated(vec![present(0, 0)]);
                rig.press(KeyCode::Char('X'));
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, Mode::Browse, "{code:?} {modifiers:?}");
                assert!(removes(&workspaces).is_empty());
                assert_eq!(workspaces.calls().len(), 1);
                assert!(rig.app.sessions.get(SessionId(1)).is_some());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.signals.calls().is_empty());
                assert!(rig.app.pending_delete.is_empty());
            }
        }

        #[test]
        fn only_k_and_d_act_on_a_dirty_workspace() {
            let others = [
                (KeyCode::Char('y'), KeyModifiers::NONE),
                (KeyCode::Char('K'), KeyModifiers::NONE),
                (KeyCode::Char('D'), KeyModifiers::NONE),
                (KeyCode::Char('d'), KeyModifiers::CONTROL),
                (KeyCode::Char('k'), KeyModifiers::SHIFT),
                (KeyCode::Char('x'), KeyModifiers::NONE),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
            ];
            for (code, modifiers) in others {
                let (mut rig, workspaces) = isolated(vec![present(2, 1)]);
                rig.press(KeyCode::Char('X'));
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, Mode::Browse, "{code:?} {modifiers:?}");
                assert!(removes(&workspaces).is_empty());
                assert!(rig.app.sessions.get(SessionId(1)).is_some());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.signals.calls().is_empty());
            }
        }

        #[test]
        fn only_k_acts_on_an_unverified_workspace() {
            for key in ['y', 'd', 'x'] {
                let (mut rig, workspaces) = isolated(vec![unverified("boom")]);
                rig.press(KeyCode::Char('X'));
                rig.press(KeyCode::Char(key));
                assert_eq!(rig.app.mode, Mode::Browse);
                assert!(removes(&workspaces).is_empty());
                assert!(rig.app.sessions.get(SessionId(1)).is_some());
            }
            let (mut rig, workspaces) = isolated(vec![unverified("boom")]);
            rig.select(3);
            ask(&mut rig, &['k']);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert_eq!(rig.sink.saved().len(), 1);
            // The unverified workspace is not looked at again and never removed.
            assert!(removes(&workspaces).is_empty());
            assert_eq!(workspaces.calls().len(), 1);
        }

        #[test]
        fn y_on_a_clean_exited_session_saves_without_it_then_removes_without_force() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0), present(0, 0)]);
            rig.select(3);
            ask(&mut rig, &['y']);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert!(saved[0].sessions.iter().all(|stored| stored.id != 3));
            assert_eq!(
                workspaces.calls(),
                [
                    inspect_call("old"),
                    inspect_call("old"),
                    remove_call("old", false)
                ]
            );
            assert!(rig.signals.calls().is_empty());
            assert!(rig.app.pending_delete.is_empty());
        }

        #[test]
        fn d_removes_with_force_and_k_removes_nothing() {
            let (mut rig, workspaces) = isolated(vec![present(2, 1), present(2, 1)]);
            rig.select(3);
            ask(&mut rig, &['d']);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert_eq!(removes(&workspaces), [remove_call("old", true)]);

            let (mut rig, workspaces) = isolated(vec![present(2, 1)]);
            rig.select(3);
            ask(&mut rig, &['k']);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert_eq!(rig.sink.saved().len(), 1);
            // Keep checks nothing again and calls no removal.
            assert_eq!(workspaces.calls(), [inspect_call("old")]);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_failed_write_keeps_the_record_and_removes_nothing() {
            let (mut rig, workspaces) = rig_over(
                MemorySink::failing(false, "No space left on device"),
                vec![present(0, 0), present(0, 0)],
            );
            rig.select(3);
            ask(&mut rig, &['y']);
            assert!(rig.app.sessions.get(SessionId(3)).is_some());
            assert!(rig.sink.saved().is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert!(rig.notice_text().starts_with("Could not delete \"old\""));
            assert!(removes(&workspaces).is_empty());
        }

        #[test]
        fn a_running_agent_is_ended_first_then_the_check_is_repeated_and_equal_counts_proceed() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0), present(0, 0)]);
            ask(&mut rig, &['y']);
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            assert_eq!(rig.app.stopping[&SessionId(1)].then, StopThen::Delete);
            assert!(rig.app.pending_delete.contains_key(&SessionId(1)));
            // Nothing is checked again, written, or removed until the agent has ended.
            assert_eq!(workspaces.calls(), [inspect_call("one")]);
            assert!(rig.sink.saved().is_empty());

            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(rig.app.sessions.get(SessionId(1)).is_none());
            assert!(rig.app.pending_delete.is_empty());
            assert_eq!(
                workspaces.calls(),
                [
                    inspect_call("one"),
                    inspect_call("one"),
                    remove_call("one", false)
                ]
            );
            assert_eq!(rig.sink.saved().len(), 1);
        }

        #[test]
        fn more_to_lose_after_the_agent_ended_reopens_the_decision_with_nothing_removed() {
            for (second, expected) in [
                (present(2, 0), dirty(1, 2, 0)),
                (present(0, 1), dirty(1, 0, 1)),
                (gone(3), dirty(1, 0, 3)),
            ] {
                let (mut rig, workspaces) = isolated(vec![present(0, 0), second.clone()]);
                ask(&mut rig, &['y']);
                rig.host.script_liveness([listing(&[(2, 102, false)])]);
                rig.tick(ms(1000));
                assert_eq!(rig.app.mode, expected, "{second:?}");
                assert!(rig.app.sessions.get(SessionId(1)).is_some());
                assert_still_recorded(&rig, 1);
                assert!(removes(&workspaces).is_empty());
                assert!(rig.app.pending_delete.is_empty());
            }

            // "Delete everything" with more than the counts it was told about.
            let (mut rig, workspaces) = isolated(vec![present(2, 1), present(2, 2)]);
            ask(&mut rig, &['d']);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(rig.app.mode, dirty(1, 2, 2));
            assert!(removes(&workspaces).is_empty());
            assert!(rig.app.sessions.get(SessionId(1)).is_some());

            // The same counts, or fewer, proceed.
            let (mut rig, workspaces) = isolated(vec![present(2, 1), present(1, 1)]);
            ask(&mut rig, &['d']);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(removes(&workspaces), [remove_call("one", true)]);
        }

        #[test]
        fn a_check_that_fails_after_the_agent_ended_reopens_as_unverified() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0), unverified("git went away")]);
            ask(&mut rig, &['y']);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Unverified {
                    id: SessionId(1),
                    detail: "git went away".to_string()
                })
            );
            assert!(removes(&workspaces).is_empty());
            assert!(rig.app.sessions.get(SessionId(1)).is_some());
            assert_still_recorded(&rig, 1);
        }

        #[test]
        fn k_on_a_running_agent_ends_it_then_saves_and_leaves_the_workspace() {
            let (mut rig, workspaces) = isolated(vec![present(1, 0)]);
            ask(&mut rig, &['k']);
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert!(rig.app.sessions.get(SessionId(1)).is_none());
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(workspaces.calls(), [inspect_call("one")]);
        }

        #[test]
        fn an_agent_that_cannot_be_ended_keeps_the_record_and_never_touches_the_workspace() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0)]);
            rig.signals
                .push_result(Err(io::Error::other("Operation not permitted")));
            ask(&mut rig, &['y']);
            assert!(rig.app.sessions.get(SessionId(1)).is_some());
            assert!(rig.app.pending_delete.is_empty());
            assert!(rig.app.stopping.is_empty());

            // A kill that does not end the agent.
            let (mut rig, workspaces2) = isolated(vec![present(0, 0)]);
            ask(&mut rig, &['y']);
            rig.tick(ms(5000));
            rig.tick(ms(7000));
            assert!(rig.app.sessions.get(SessionId(1)).is_some());
            assert!(rig.app.pending_delete.is_empty());
            assert_eq!(rig.notice_text(), KILL_FAILED);
            assert!(rig.sink.saved().is_empty());
            for workspaces in [workspaces, workspaces2] {
                assert_eq!(workspaces.calls(), [inspect_call("one")]);
            }
        }

        #[test]
        fn an_unknown_host_answer_keeps_everything() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0)]);
            rig.host
                .script_liveness([crate::session_host::fake::unknown("timed out after 2s")]);
            ask(&mut rig, &['y']);
            assert!(rig.app.sessions.get(SessionId(1)).is_some());
            assert!(rig.app.pending_delete.is_empty());
            assert_eq!(workspaces.calls(), [inspect_call("one")]);
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn quit_drops_a_pending_choice() {
            let (mut rig, _) = isolated(vec![present(0, 0)]);
            ask(&mut rig, &['y']);
            assert!(!rig.app.pending_delete.is_empty());
            rig.press(KeyCode::Char('q'));
            assert!(rig.app.should_quit);
            assert!(rig.app.pending_delete.is_empty());
        }

        #[test]
        fn a_reopened_decision_never_replaces_a_form_the_user_has_open() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0), present(5, 0)]);
            ask(&mut rig, &['y']);
            rig.app.mode = Mode::ConfirmStop(SessionId(2));
            rig.host.script_liveness([listing(&[(2, 102, false)])]);
            rig.tick(ms(1000));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(2)));
            assert!(rig.app.sessions.get(SessionId(1)).is_some());
            assert!(removes(&workspaces).is_empty());
        }

        #[test]
        fn a_removal_report_never_stops_the_session_leaving_the_list() {
            let (mut rig, workspaces) = isolated(vec![present(0, 0), present(0, 0)]);
            let workspaces = workspaces.with_remove(vec![RemovalReport {
                remaining: vec![crate::workspace::Remaining::Folder {
                    path: PathBuf::from("/work/api-oxherd/old"),
                    detail: "busy".to_string(),
                }],
                ..RemovalReport::default()
            }]);
            rig.services.workspaces = Box::new(workspaces);
            rig.select(3);
            ask(&mut rig, &['y']);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
        }

        // ---- parts of the workspace already gone (US5) ----

        /// Deletes session 3 (`old`) with `y` after a first check of `inspections`, the removal
        /// answering `report`.
        fn delete_old(inspections: Vec<Inspection>, report: RemovalReport) -> Rig {
            let (mut rig, workspaces) = isolated(inspections);
            rig.services.workspaces = Box::new(workspaces.with_remove(vec![report]));
            rig.select(3);
            ask(&mut rig, &['y']);
            rig
        }

        #[test]
        fn a_clean_delete_with_everything_present_shows_no_notice() {
            let rig = delete_old(vec![present(0, 0), present(0, 0)], RemovalReport::default());
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_gone_folder_with_a_leftover_branch_says_so_with_and_without_a_registration() {
            let with = RemovalReport {
                folder_already_gone: true,
                stale_registration_removed: true,
                ..RemovalReport::default()
            };
            let without = RemovalReport {
                folder_already_gone: true,
                ..RemovalReport::default()
            };
            for (report, expected) in [
                (
                    with,
                    "Deleted \"old\". Its workspace folder /work/api-oxherd/old was already gone; removed the stale registration and the leftover branch oxherd/old.",
                ),
                (
                    without,
                    "Deleted \"old\". Its workspace folder /work/api-oxherd/old was already gone; removed the leftover branch oxherd/old.",
                ),
            ] {
                let rig = delete_old(vec![gone(0), gone(0)], report);
                assert!(rig.app.sessions.get(SessionId(3)).is_none());
                assert_eq!(rig.notice_text(), expected);
                assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            }
        }

        #[test]
        fn a_gone_folder_and_branch_says_so_with_and_without_a_registration() {
            let with = RemovalReport {
                folder_already_gone: true,
                branch_already_gone: true,
                stale_registration_removed: true,
                ..RemovalReport::default()
            };
            let without = RemovalReport {
                folder_already_gone: true,
                branch_already_gone: true,
                ..RemovalReport::default()
            };
            for (report, expected) in [
                (
                    with,
                    "Deleted \"old\". Its workspace folder /work/api-oxherd/old and branch oxherd/old were already gone; removed the stale registration.",
                ),
                (
                    without,
                    "Deleted \"old\". Its workspace folder /work/api-oxherd/old and branch oxherd/old were already gone.",
                ),
            ] {
                let inspection = Inspection::FolderGone {
                    branch_tip: None,
                    unmerged: 0,
                    registered: false,
                };
                let rig = delete_old(vec![inspection.clone(), inspection], report);
                assert!(rig.app.sessions.get(SessionId(3)).is_none());
                assert_eq!(rig.notice_text(), expected);
            }
        }

        #[test]
        fn leftovers_are_listed_with_where_the_branch_is_checked_out_and_the_os_text() {
            use crate::workspace::Remaining;
            let report = RemovalReport {
                remaining: vec![
                    Remaining::Folder {
                        path: PathBuf::from("/work/api-oxherd/old"),
                        detail: "fatal: cannot remove a locked working tree\nlocked: by hand"
                            .to_string(),
                    },
                    Remaining::Branch {
                        name: "oxherd/old".to_string(),
                        checked_out_at: Some(PathBuf::from("/work/elsewhere")),
                        detail: "error: cannot delete branch".to_string(),
                    },
                ],
                ..RemovalReport::default()
            };
            let rig = delete_old(vec![present(0, 0), present(0, 0)], report);
            // The session leaves the list in every case.
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(
                rig.app.notices[0].lines,
                [
                    "Deleted \"old\", but part of its workspace could not be removed. Still on disk: folder /work/api-oxherd/old, branch oxherd/old (checked out at /work/elsewhere). Nothing else was changed. Remove them yourself when you no longer need them.",
                    "fatal: cannot remove a locked working tree",
                    "locked: by hand",
                    "error: cannot delete branch",
                ]
            );

            let report = RemovalReport {
                folder_already_gone: true,
                remaining: vec![Remaining::Branch {
                    name: "oxherd/old".to_string(),
                    checked_out_at: None,
                    detail: "error: not fully merged".to_string(),
                }],
                ..RemovalReport::default()
            };
            let rig = delete_old(vec![gone(0), gone(0)], report);
            assert!(rig.app.sessions.get(SessionId(3)).is_none());
            assert_eq!(
                rig.notice_text(),
                "Deleted \"old\", but part of its workspace could not be removed. Still on disk: branch oxherd/old. Nothing else was changed. Remove them yourself when you no longer need them.\nerror: not fully merged"
            );
        }

        #[test]
        fn an_unverified_workspace_offers_only_keep_and_keep_saves_without_removing() {
            for detail in [
                "fatal: not a git repository",
                "git was not found on the search path",
            ] {
                let (mut rig, workspaces) = isolated(vec![unverified(detail)]);
                rig.select(3);
                rig.press(KeyCode::Char('X'));
                assert_eq!(
                    rig.app
                        .settings
                        .key_bindings
                        .summary_for(render::summary_state(&rig.app), false),
                    "k Remove session, keep workspace  any other key Cancel"
                );
                rig.press(KeyCode::Char('k'));
                rig.tick(rig.timer.now());
                assert!(rig.app.sessions.get(SessionId(3)).is_none());
                assert_eq!(rig.sink.saved().len(), 1);
                assert!(removes(&workspaces).is_empty());
                assert!(rig.app.notices.is_empty());
            }
        }

        #[test]
        fn a_gone_folder_with_commits_asks_with_only_the_commit_count() {
            let (mut rig, workspaces) = isolated(vec![gone(2)]);
            rig.select(3);
            rig.press(KeyCode::Char('X'));
            assert_eq!(rig.app.mode, dirty(3, 0, 2));
            assert_eq!(
                dirty_line("old", 0, 2, false),
                "\"old\" has 2 unmerged commits that exist nowhere else."
            );
            assert!(removes(&workspaces).is_empty());
            assert!(rig.sink.saved().is_empty());
        }
    }

    /// The final output of an ended session (feature 011): the detach of a live attach whose
    /// agent ended, and the view that Attach opens on an Exited row.
    mod final_output {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::FinalOutput;
        use crate::session_host::fake::{
            HostCall, ScriptedClient, ScriptedHost, listing, listing_named,
        };
        use crate::ui::testing::{
            FakeTimer, RecordingScreen, ScriptedEvents, Step, services_full, sessions,
            unassigned_rows,
        };

        const ENDED: &str =
            "The agent in \"session-1\" ended. The session is now Exited; press X to delete it.";
        const ENDED_SCRATCH: &str =
            "The agent in \"scratch\" ended. The session is now Exited; press X to delete it.";

        fn session_1() -> Handle {
            Handle::of(SessionId(1))
        }

        fn scratch() -> Handle {
            Handle::listed("scratch")
        }

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
            timer: FakeTimer,
        }

        impl Rig {
            /// One project `/work/api` with `session-1` (id 1) Working, `old` (id 2) Exited, and
            /// the Unassigned rows `scratch` (Working) and `old-run` (Exited). `session-1` is
            /// selected.
            fn new() -> Self {
                let host = ScriptedHost::new();
                let timer = FakeTimer::default();
                let sink = MemorySink::default();
                let services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    timer.clone(),
                );
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[
                    (1, 1, "session-1", SessionStatus::Working),
                    (2, 1, "old", SessionStatus::Exited),
                ]);
                app.unassigned =
                    unassigned_rows(&[("scratch", 501, false), ("old-run", 502, true)]);
                app.selected = Some(Selected::Session(SessionId(1)));
                Self {
                    app,
                    services,
                    sink,
                    host,
                    timer,
                }
            }

            fn press(&mut self, code: KeyCode) {
                self.press_with(code, KeyModifiers::NONE);
            }

            fn press_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
                self.app
                    .handle_event(&key(code, modifiers), &mut self.services);
            }

            /// Selects the Exited record `old` and answers the next read with `rows`.
            fn open_old(&mut self, rows: &[&str]) {
                self.app.selected = Some(Selected::Session(SessionId(2)));
                self.host.push_final_output(held(rows));
                self.press(KeyCode::Enter);
            }

            /// The view the screen is in, when it is in one.
            fn view(&self) -> Option<&OutputView> {
                match &self.app.mode {
                    Mode::FinalOutput(view) => Some(view),
                    _ => None,
                }
            }

            /// Nothing but the one read was asked of the host, and nothing was saved or noticed.
            fn only_the_read_happened(&self, handle: Handle) {
                assert_eq!(
                    self.host.calls(),
                    vec![HostCall::FinalOutput(handle)],
                    "{:?}",
                    self.host.calls()
                );
                assert!(self.sink.saved().is_empty());
                assert!(self.app.notices.is_empty(), "{}", self.notice_text());
            }

            /// Presses Enter on the selected row, then quits, with the attached loop running in
            /// between.
            fn attach_and_quit(&mut self) {
                let screen = RecordingScreen::over(&self.host);
                let mut terminal = Terminal::new(TestBackend::new(80, 8)).unwrap();
                let mut events = ScriptedEvents::new(
                    &self.timer,
                    [
                        Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                        Step::Event(char_key('q')),
                    ],
                );
                run_with_screen(
                    &mut self.app,
                    &mut self.services,
                    &mut events,
                    &mut terminal,
                    &screen,
                )
                .unwrap();
            }

            fn count(&self, wanted: &HostCall) -> usize {
                self.host
                    .calls()
                    .iter()
                    .filter(|call| *call == wanted)
                    .count()
            }

            fn notice_text(&self) -> String {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }

        fn held(rows: &[&str]) -> FinalOutput {
            FinalOutput::Held(rows.iter().map(|row| (*row).to_string()).collect())
        }

        fn old_view(content: OutputContent) -> Mode {
            Mode::FinalOutput(OutputView {
                target: OutputTarget::Session(SessionId(2)),
                name: "old".to_string(),
                content,
            })
        }

        fn detach_failure() -> HostFailure {
            HostFailure {
                what: "detach from the ended session".to_string(),
                detail: "no such flag".to_string(),
            }
        }

        #[test]
        fn ended_while_attached_detaches_and_says_so() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, true)])]);
            rig.host.push_attach(Ok(ScriptedClient::after(40)));

            rig.attach_and_quit();

            assert_eq!(rig.count(&HostCall::Detach(session_1())), 1);
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).unwrap().status,
                SessionStatus::Exited
            );
            assert_eq!(rig.notice_text(), ENDED);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            // Never a kill: the output is what the user comes back to read.
            assert_eq!(rig.count(&HostCall::Remove(session_1())), 0);
        }

        #[test]
        fn ended_while_attached_detaches_an_unassigned_row_and_says_so() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([listing_named(&[("scratch", 501, true, None)])]);
            rig.host.push_attach(Ok(ScriptedClient::after(40)));
            rig.app.selected = Some(Selected::Unassigned(scratch()));

            rig.attach_and_quit();

            assert_eq!(rig.count(&HostCall::Detach(scratch())), 1);
            assert_eq!(
                rig.app.unassigned.get(&scratch()).unwrap().status,
                SessionStatus::Exited
            );
            assert_eq!(rig.notice_text(), ENDED_SCRATCH);
            assert_eq!(rig.app.selected, Some(Selected::Unassigned(scratch())));
        }

        #[test]
        fn a_running_agent_is_never_detached() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, false)])]);
            rig.host.push_attach(Ok(ScriptedClient::after(40)));

            rig.attach_and_quit();

            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Detach(_))),
                "{:?}",
                rig.host.calls()
            );
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn failed_detach_waits_for_the_user() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, true)])]);
            rig.host.push_attach(Ok(ScriptedClient::after(40)));
            rig.host.push_detach(Err(detach_failure()));

            rig.attach_and_quit();

            // One try, no second one, no kill, and no notice about the failure (A-E5): the client
            // ran until the user left it.
            assert_eq!(rig.count(&HostCall::Detach(session_1())), 1);
            assert_eq!(rig.count(&HostCall::Remove(session_1())), 0);
            assert_eq!(rig.notice_text(), ENDED);
            assert!(
                rig.timer.now() >= rig.services.timing.poll * 2,
                "the attached loop kept running after the failed detach"
            );
        }

        #[test]
        fn the_loop_detaches_once_however_long_the_client_stays() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, true)])]);
            let mut client = ScriptedClient::after(80);
            rig.app.next_poll = Some(Duration::ZERO);

            wait_for_client(&mut client, &mut rig.app, &mut rig.services, &session_1());

            assert_eq!(rig.count(&HostCall::Detach(session_1())), 1);
        }

        #[test]
        fn a_target_with_no_record_and_no_row_is_not_detached() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing(&[(1, 7, true)])]);
            let mut client = ScriptedClient::after(30);

            wait_for_client(
                &mut client,
                &mut rig.app,
                &mut rig.services,
                &Handle::listed("nobody"),
            );

            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::Detach(_)))
            );
        }

        #[test]
        fn the_tick_may_mark_the_session_exited_before_the_client_returns() {
            // `live_before`: the record is already Exited when `after_attach` runs, and M-S-ENDED
            // still shows.
            let mut rig = Rig::new();
            rig.app
                .after_attach(SessionId(2), listing(&[]), true, &mut rig.services);
            assert_eq!(
                rig.notice_text(),
                "The agent in \"old\" ended. The session is now Exited; press X to delete it."
            );

            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[(1, 1, "session-1", SessionStatus::Exited)]);
            rig.app.after_attach(
                SessionId(1),
                listing(&[(1, 7, true)]),
                true,
                &mut rig.services,
            );
            assert_eq!(rig.notice_text(), ENDED);
        }

        #[test]
        fn a_session_that_was_not_live_before_the_attach_gets_no_ended_notice() {
            let mut rig = Rig::new();
            rig.app
                .after_attach(SessionId(2), listing(&[]), false, &mut rig.services);
            assert!(rig.app.notices.is_empty());

            rig.app.after_attach_unassigned(
                &Handle::listed("old-run"),
                &listing_named(&[("old-run", 502, true, None)]),
                false,
                &rig.services,
            );
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn enter_on_exited_row_opens_the_read_only_view() {
            let mut rig = Rig::new();
            rig.open_old(&["Error: not logged in", "run login"]);

            assert_eq!(
                rig.app.mode,
                old_view(OutputContent::Lines(vec![
                    "Error: not logged in".to_string(),
                    "run login".to_string(),
                ]))
            );
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            assert!(rig.app.effect.is_none());
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn keys_paste_and_resize_in_the_view_do_nothing_and_reach_no_host() {
            let mut rig = Rig::new();
            rig.open_old(&["Error: not logged in"]);
            let opened = rig.app.mode.clone();

            let mut presses = vec![
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Up, KeyModifiers::NONE),
                (KeyCode::Down, KeyModifiers::NONE),
                (KeyCode::Tab, KeyModifiers::NONE),
                (KeyCode::Char('X'), KeyModifiers::SHIFT),
                (KeyCode::Char('S'), KeyModifiers::SHIFT),
                (KeyCode::Char(']'), KeyModifiers::NONE),
                (KeyCode::Char(']'), KeyModifiers::ALT),
            ];
            for letter in ['a', 'z', 'q', 'X', 'p', 'S', 'n', 'y', 'w', 'f', 'j', 'k'] {
                presses.push((KeyCode::Char(letter), KeyModifiers::NONE));
            }
            for (code, modifiers) in presses {
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, opened, "{code:?} {modifiers:?}");
                assert!(!rig.app.should_quit, "{code:?} {modifiers:?}");
            }
            rig.app
                .handle_event(&Event::Paste("abc".to_string()), &mut rig.services);
            rig.app
                .handle_event(&Event::Resize(80, 24), &mut rig.services);

            assert_eq!(rig.app.mode, opened);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            assert!(rig.app.effect.is_none());
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn detach_key_returns_to_the_same_row() {
            for (code, modifiers) in [
                (KeyCode::Char(']'), KeyModifiers::CONTROL),
                (KeyCode::Char('5'), KeyModifiers::CONTROL),
            ] {
                let mut rig = Rig::new();
                rig.open_old(&["Error: not logged in"]);

                rig.press_with(code, modifiers);

                assert_eq!(rig.app.mode, Mode::Browse, "{code:?}");
                assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
                assert!(!rig.app.should_quit);
                // The detach key is the manager's own: it asks the host for nothing (SC-004).
                rig.only_the_read_happened(Handle::of(SessionId(2)));
            }
        }

        #[test]
        fn final_output_delete_and_detach_follow_bindings() {
            let bindings = KeyBindings::default()
                .with(Action::Remove, Key::parse("D").unwrap())
                .with(Action::Detach, Key::parse("Ctrl+\\").unwrap());

            // The lines view: the new Detach key leaves in both encodings, the old one does not.
            for (code, modifiers) in [
                (KeyCode::Char('\\'), KeyModifiers::CONTROL),
                (KeyCode::Char('4'), KeyModifiers::CONTROL),
            ] {
                let mut rig = Rig::new();
                rig.app.settings.key_bindings = bindings;
                rig.open_old(&["Error: not logged in"]);
                let opened = rig.app.mode.clone();
                rig.press_with(KeyCode::Char(']'), KeyModifiers::CONTROL);
                rig.press_with(KeyCode::Char('5'), KeyModifiers::CONTROL);
                assert_eq!(rig.app.mode, opened, "the former Detach key does nothing");

                rig.press_with(code, modifiers);

                assert_eq!(rig.app.mode, Mode::Browse, "{code:?}");
                assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
                rig.only_the_read_happened(Handle::of(SessionId(2)));
            }

            // The "no longer available" view: the new Delete key opens the question, the old
            // one (`X`) does nothing, Esc and the new Detach key leave.
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            rig.open_old_gone();
            rig.press_with(KeyCode::Char('X'), KeyModifiers::NONE);
            rig.press_with(KeyCode::Char('X'), KeyModifiers::SHIFT);
            assert_eq!(
                rig.app.mode,
                gone_view(),
                "the former Delete key does nothing"
            );
            rig.press_with(KeyCode::Char('D'), KeyModifiers::NONE);
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(2) })
            );

            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            rig.open_old_gone();
            rig.press_with(KeyCode::Char('D'), KeyModifiers::SHIFT);
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(2) }),
                "Shift+d is the key D"
            );

            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            rig.open_old_gone();
            rig.press_with(KeyCode::Char('\\'), KeyModifiers::CONTROL);
            assert_eq!(rig.app.mode, Mode::Browse);
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            rig.open_old_gone();
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        #[test]
        fn shared_delete_and_detach_key_leaves_output_gone() {
            // Delete and Detach may hold the same key; Detach is checked first (KB-13).
            let shared = Key::parse("Ctrl+t").unwrap();
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = KeyBindings::default()
                .with(Action::Remove, shared)
                .with(Action::Detach, shared);
            rig.open_old_gone();

            rig.press_with(KeyCode::Char('t'), KeyModifiers::CONTROL);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn empty_output_says_so_and_is_not_gone() {
            let mut rig = Rig::new();
            rig.open_old(&[]);

            assert_eq!(rig.app.mode, old_view(OutputContent::Empty));
            rig.press_with(KeyCode::Char('X'), KeyModifiers::NONE);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, old_view(OutputContent::Empty));

            rig.press_with(KeyCode::Char(']'), KeyModifiers::CONTROL);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn ctrl_c_quits_from_the_view() {
            let mut rig = Rig::new();
            rig.open_old(&["Error: not logged in"]);

            rig.press_with(KeyCode::Char('c'), KeyModifiers::CONTROL);

            assert!(rig.app.should_quit);
            // Quitting touches no session: the one read is still the only host call.
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn unassigned_exited_row_gets_the_same_view_and_message() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
            rig.host.push_final_output(held(&["orphan output"]));

            rig.press(KeyCode::Enter);

            assert_eq!(
                rig.app.mode,
                Mode::FinalOutput(OutputView {
                    target: OutputTarget::Unassigned(Handle::listed("old-run")),
                    name: "old-run".to_string(),
                    content: OutputContent::Lines(vec!["orphan output".to_string()]),
                })
            );
            rig.only_the_read_happened(Handle::listed("old-run"));

            rig.press_with(KeyCode::Char(']'), KeyModifiers::CONTROL);
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(
                rig.app.selected,
                Some(Selected::Unassigned(Handle::listed("old-run")))
            );

            // The "no output" message is the same view with no rows.
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
            rig.host.push_final_output(held(&[]));
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.view().map(|view| view.content.clone()),
                Some(OutputContent::Empty)
            );
        }

        #[test]
        fn a_stopping_record_is_refused_without_a_host_call() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Session(SessionId(2)));
            rig.app.stopping.insert(
                SessionId(2),
                Stopping::requested(
                    SessionId(2),
                    4242,
                    Duration::ZERO,
                    &rig.services.timing,
                    StopThen::MarkExited,
                ),
            );

            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), session_stopping_line("old"));
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        }

        #[test]
        fn enter_on_a_live_record_still_attaches() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Session(SessionId(1)));

            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(matches!(rig.app.effect, Some(Effect::Attach(SessionId(1)))));
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        }

        #[test]
        fn enter_on_a_working_unassigned_row_still_attaches() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Unassigned(scratch()));

            rig.press(KeyCode::Enter);

            assert!(matches!(rig.app.effect, Some(Effect::AttachUnassigned(_))));
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        }

        #[test]
        fn an_unassigned_exited_row_whose_stop_runs_says_so() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
            rig.app.unassigned_stops.insert(
                Handle::listed("old-run"),
                UnassignedStop::requested(
                    Handle::listed("old-run"),
                    4242,
                    Duration::ZERO,
                    &rig.services.timing,
                    StopThen::MarkExited,
                ),
            );

            rig.press(KeyCode::Enter);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), session_stopping_line("old-run"));
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        }

        #[test]
        fn an_unassigned_row_marked_exited_by_the_tick_still_says_so() {
            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("scratch", 501, true)]);
            rig.app.after_attach_unassigned(
                &scratch(),
                &listing_named(&[("scratch", 501, true, None)]),
                true,
                &rig.services,
            );
            assert_eq!(rig.notice_text(), ENDED_SCRATCH);
        }

        impl Rig {
            /// Selects the Exited record `old` and answers the next read with `Gone`.
            fn open_old_gone(&mut self) {
                self.app.selected = Some(Selected::Session(SessionId(2)));
                self.host.push_final_output(FinalOutput::Gone);
                self.press(KeyCode::Enter);
            }

            /// Gives the Exited record `old` an isolated workspace that inspects as clean.
            fn isolate_old(&mut self) {
                use crate::workspace::fake::ScriptedWorkspaces;
                use crate::workspace::{Inspection, ObjectId};
                let base = ObjectId::parse(&"a".repeat(40)).unwrap();
                let session = self
                    .app
                    .sessions
                    .sessions
                    .iter_mut()
                    .find(|session| session.id == SessionId(2))
                    .unwrap();
                session.isolated = true;
                session.workspace = Some(Workspace {
                    path: PathBuf::from("/work/api-oxherd/old"),
                    branch: "oxherd/old".to_string(),
                    base: base.clone(),
                    removed: false,
                });
                self.services.workspaces =
                    Box::new(
                        ScriptedWorkspaces::new().with_inspect(vec![Inspection::Present {
                            changed: 0,
                            unmerged: 0,
                            branch_tip: Some(base.clone()),
                            head: base,
                        }]),
                    );
            }
        }

        fn gone_view() -> Mode {
            old_view(OutputContent::Gone)
        }

        #[test]
        fn gone_shows_the_message_and_the_delete_key() {
            let mut rig = Rig::new();
            rig.open_old_gone();

            assert_eq!(rig.app.mode, gone_view());
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
            rig.only_the_read_happened(Handle::of(SessionId(2)));

            // A failed host and a live pane under an Exited record answer `Gone` as well (A-E2):
            // the unscripted default is `Gone`, the same answer the view gets from either.
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Session(SessionId(2)));
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.mode, gone_view());

            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
            rig.host.push_final_output(FinalOutput::Gone);
            rig.press(KeyCode::Enter);
            assert_eq!(
                rig.view()
                    .map(|view| (view.name.clone(), view.content.clone())),
                Some(("old-run".to_string(), OutputContent::Gone))
            );
        }

        #[test]
        fn esc_and_detach_leave_the_gone_message_other_keys_do_nothing() {
            for (code, modifiers) in [
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Char(']'), KeyModifiers::CONTROL),
                (KeyCode::Char('5'), KeyModifiers::CONTROL),
            ] {
                let mut rig = Rig::new();
                rig.open_old_gone();

                rig.press_with(code, modifiers);

                assert_eq!(rig.app.mode, Mode::Browse, "{code:?}");
                assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));
                rig.only_the_read_happened(Handle::of(SessionId(2)));
            }

            let mut rig = Rig::new();
            rig.open_old_gone();
            let mut presses = vec![
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Up, KeyModifiers::NONE),
                (KeyCode::Down, KeyModifiers::NONE),
                (KeyCode::Tab, KeyModifiers::NONE),
                (KeyCode::Char('S'), KeyModifiers::SHIFT),
                (KeyCode::Char(']'), KeyModifiers::NONE),
            ];
            for letter in ['a', 'q', 'p', 'S', 'n', 'y', 'w', 'f', 'r'] {
                presses.push((KeyCode::Char(letter), KeyModifiers::NONE));
            }
            for (code, modifiers) in presses {
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, gone_view(), "{code:?} {modifiers:?}");
                assert!(!rig.app.should_quit, "{code:?} {modifiers:?}");
            }
            rig.app
                .handle_event(&Event::Paste("abc".to_string()), &mut rig.services);
            rig.app
                .handle_event(&Event::Resize(80, 24), &mut rig.services);
            assert_eq!(rig.app.mode, gone_view());
            rig.only_the_read_happened(Handle::of(SessionId(2)));
        }

        #[test]
        fn esc_does_nothing_on_the_view_and_on_the_no_output_message() {
            for rows in [&["Error: not logged in"][..], &[][..]] {
                let mut rig = Rig::new();
                rig.open_old(rows);
                let opened = rig.app.mode.clone();

                rig.press(KeyCode::Esc);

                assert_eq!(rig.app.mode, opened);
                rig.only_the_read_happened(Handle::of(SessionId(2)));
            }
        }

        #[test]
        fn delete_from_gone_opens_the_same_question_as_the_list() {
            let delete_keys = [
                (KeyCode::Char('X'), KeyModifiers::NONE),
                (KeyCode::Char('X'), KeyModifiers::SHIFT),
            ];
            let plain = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(2) });
            let clean = Mode::ConfirmDelete(DeleteDecision::Clean { id: SessionId(2) });
            let missing_isolated = Mode::ConfirmDelete(DeleteDecision::ProjectMissing {
                id: SessionId(2),
                path: "/work/api".to_string(),
            });
            let missing_plain = Mode::ConfirmDelete(DeleteDecision::PlainProjectMissing {
                id: SessionId(2),
                path: "/work/api".to_string(),
            });

            for (code, modifiers) in delete_keys {
                // Plain: no workspace.
                let mut rig = Rig::new();
                rig.open_old_gone();
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, plain, "{code:?} {modifiers:?}");
                // A cancel returns to the list, not to the message.
                rig.press(KeyCode::Esc);
                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(2))));

                // Clean: an isolated workspace that holds nothing.
                let mut rig = Rig::new();
                rig.isolate_old();
                rig.open_old_gone();
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, clean, "{code:?} {modifiers:?}");
                rig.press(KeyCode::Char('n'));
                assert_eq!(rig.app.mode, Mode::Browse);

                // ProjectMissing: the project directory is gone, the workspace is not removed.
                let mut rig = Rig::new();
                rig.isolate_old();
                rig.app.missing.insert(ProjectId(1));
                rig.open_old_gone();
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, missing_isolated, "{code:?} {modifiers:?}");

                // PlainProjectMissing: the project directory is gone, no workspace.
                let mut rig = Rig::new();
                rig.app.missing.insert(ProjectId(1));
                rig.open_old_gone();
                rig.press_with(code, modifiers);
                assert_eq!(rig.app.mode, missing_plain, "{code:?} {modifiers:?}");

                // Unassigned: the same question the list opens for the row.
                let mut rig = Rig::new();
                rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
                rig.host.push_final_output(FinalOutput::Gone);
                rig.press(KeyCode::Enter);
                assert!(rig.view().is_some());
                rig.press_with(code, modifiers);
                assert_eq!(
                    rig.app.mode,
                    Mode::ConfirmDeleteUnassigned(Handle::listed("old-run")),
                    "{code:?} {modifiers:?}"
                );
                rig.press(KeyCode::Esc);
                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(
                    rig.app.selected,
                    Some(Selected::Unassigned(Handle::listed("old-run")))
                );
            }
        }

        #[test]
        fn the_delete_question_from_gone_removes_the_record_on_y() {
            let mut rig = Rig::new();
            rig.open_old_gone();
            rig.press(KeyCode::Char('X'));
            rig.host.script_liveness([listing(&[])]);

            rig.press(KeyCode::Char('y'));

            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.app.sessions.get(SessionId(2)).is_none());
        }

        const EXITED: &str = "has exited; press Enter to view its last output, or X to delete it.";

        #[test]
        fn stop_on_exited_row_shows_the_new_text() {
            // A record, and an Unassigned row.
            for (selected, name) in [
                (Selected::Session(SessionId(2)), "old"),
                (Selected::Unassigned(Handle::listed("old-run")), "old-run"),
            ] {
                let mut rig = Rig::new();
                rig.app.selected = Some(selected);
                rig.press(KeyCode::Char('S'));

                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(rig.notice_text(), format!("\"{name}\" {EXITED}"));
                assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
                assert!(rig.sink.saved().is_empty());
            }
        }

        #[test]
        fn quick_prompt_on_exited_row_sends_nothing() {
            let mut rig = Rig::new();
            rig.app.selected = Some(Selected::Session(SessionId(2)));

            rig.press(KeyCode::Char('p'));

            // Refused with the one message; no input opened, so nothing can be typed or sent.
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), format!("\"old\" {EXITED}"));
            assert!(
                !rig.host
                    .calls()
                    .iter()
                    .any(|call| matches!(call, HostCall::SendText { .. })),
                "{:?}",
                rig.host.calls()
            );
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
            assert!(rig.sink.saved().is_empty());
        }

        const SENTINEL: &str = "secret-sentinel-4411";

        #[test]
        fn exited_rows_stay_across_days() {
            let mut rig = Rig::new();
            let week = Duration::from_secs(7 * 24 * 3600);
            rig.services.clock = Box::new(crate::clock::FixedClock(
                UNIX_EPOCH + Duration::from_secs(crate::ui::testing::NOW_SECONDS) + week,
            ));
            rig.timer.advance(week);
            let mut at = rig.timer.now();
            for _ in 0..4 {
                rig.app.tick(at, &mut rig.services);
                rig.app.check_projects(at, &mut rig.services);
                at += rig.services.timing.project_check;
            }

            assert_eq!(
                rig.app.sessions.get(SessionId(2)).unwrap().status,
                SessionStatus::Exited
            );
            assert_eq!(
                rig.app
                    .unassigned
                    .get(&Handle::listed("old-run"))
                    .unwrap()
                    .status,
                SessionStatus::Exited
            );
        }

        #[test]
        fn no_key_creates_or_changes_a_session() {
            let contents = [
                (held(&[SENTINEL]), "Lines"),
                (held(&[]), "Empty"),
                (FinalOutput::Gone, "Gone"),
            ];
            for (answer, label) in contents {
                let mut rig = Rig::new();
                let sessions = rig.app.sessions.clone();
                let unassigned = rig.app.unassigned.clone();
                rig.app.selected = Some(Selected::Session(SessionId(2)));
                rig.host.push_final_output(answer);
                rig.press(KeyCode::Enter);
                assert!(rig.view().is_some(), "{label}");

                let mut presses = vec![
                    (KeyCode::Enter, KeyModifiers::NONE),
                    (KeyCode::Tab, KeyModifiers::NONE),
                    (KeyCode::Char('X'), KeyModifiers::SHIFT),
                ];
                for letter in ['a', 'p', 'S', 'n', 'y', 'q', ' ', 'r', 'c'] {
                    presses.push((KeyCode::Char(letter), KeyModifiers::NONE));
                }
                for (code, modifiers) in presses {
                    // `X` on the Gone message is the one key that leaves: it asks, and a cancel
                    // brings the view's row back. Reopen the view for the keys after it.
                    rig.press_with(code, modifiers);
                    if rig.view().is_none() {
                        rig.press(KeyCode::Esc);
                        rig.host.push_final_output(FinalOutput::Gone);
                        rig.press(KeyCode::Enter);
                    }
                }
                rig.app
                    .handle_event(&Event::Paste("typed text".to_string()), &mut rig.services);

                assert_eq!(rig.app.sessions, sessions, "{label}");
                assert_eq!(rig.app.unassigned, unassigned, "{label}");
                assert!(rig.sink.saved().is_empty(), "{label}");
                assert!(
                    rig.host
                        .calls()
                        .iter()
                        .all(|call| matches!(call, HostCall::FinalOutput(_))),
                    "{label}: {:?}",
                    rig.host.calls()
                );
            }
        }

        #[test]
        fn viewing_writes_nothing_and_keeps_nothing_after_close() {
            let mut rig = Rig::new();
            rig.open_old(&[SENTINEL, "second row"]);
            assert!(rig.view().is_some());

            rig.press_with(KeyCode::Char(']'), KeyModifiers::CONTROL);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.app.notices.is_empty(), "{}", rig.notice_text());
            let kept = format!("{:?} {:?}", rig.app.sessions, rig.app.unassigned);
            assert!(!kept.contains(SENTINEL), "{kept}");
            assert!(!format!("{:?}", rig.app.notices).contains(SENTINEL));
        }

        #[test]
        fn enter_on_exited_row_does_not_touch_the_workspace() {
            use crate::workspace::fake::ScriptedWorkspaces;

            let workspaces = ScriptedWorkspaces::new();
            let mut rig = Rig::new();
            rig.services.workspaces = Box::new(workspaces.clone());

            rig.open_old(&[SENTINEL]);
            rig.press_with(KeyCode::Char(']'), KeyModifiers::CONTROL);
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("old-run")));
            rig.host.push_final_output(FinalOutput::Gone);
            rig.press(KeyCode::Enter);
            rig.press(KeyCode::Esc);

            assert!(workspaces.calls().is_empty(), "{:?}", workspaces.calls());
        }

        #[test]
        fn a_held_dead_pane_does_not_count_against_the_session_limit() {
            let mut rig = Rig::new();
            rig.app.sessions = sessions(&[
                (1, 1, "session-1", SessionStatus::Working),
                (2, 1, "old", SessionStatus::Exited),
                (3, 1, "older", SessionStatus::Exited),
                (4, 1, "oldest", SessionStatus::Exited),
            ]);
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("1").unwrap();
            assert_eq!(rig.app.sessions.live_count(), 1);

            rig.app.selected = Some(Selected::Session(SessionId(2)));
            rig.host.push_final_output(held(&[SENTINEL]));
            rig.press(KeyCode::Enter);

            // Viewing adds nothing to the count, and the limit message is not what the user gets.
            assert_eq!(rig.app.sessions.live_count(), 1);
            assert!(rig.view().is_some());
            assert!(rig.app.notices.is_empty(), "{}", rig.notice_text());
        }
    }

    mod unassigned {
        use super::*;

        use crate::process::{GroupSignal, RecordingSignals};
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{HostCall, ScriptedHost, listing_named, unknown};
        use crate::sessions::stop::StopPhase;
        use crate::ui::testing::{
            FakeTimer, NOW_SECONDS, RecordingScreen, ScriptedEvents, Step, services_full, sessions,
            unassigned_rows,
        };
        use crate::workspace::fake::ScriptedWorkspaces;
        use ratatui::backend::TestBackend;

        const CONFIRM_STOP: &str =
            "Stop \"scratch\"? Its agent will be ended. Files are not touched.";
        const CONFIRM_DELETE_RUNNING: &str = "Delete \"scratch\"? It has no record in oxherd: its running session will be ended and removed from the session host. Files are not touched.";
        const CONFIRM_DELETE_EXITED: &str =
            "Delete \"old-run\"? It is removed from the list. Files are not touched.";
        const SCRATCH: &str = "scratch";

        fn scratch() -> Handle {
            Handle::listed(SCRATCH)
        }

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            host: ScriptedHost,
            signals: RecordingSignals,
            workspaces: ScriptedWorkspaces,
            timer: FakeTimer,
        }

        impl Rig {
            /// One project `/work/api` with `session-1` (id 1, pid 101) Working, and the
            /// Unassigned rows `old-run` (Exited) and `scratch` (pid 501, Working, selected).
            /// The host lists both running sessions.
            fn new() -> Self {
                let host = ScriptedHost::new();
                host.script_liveness([Self::listing(&[("oxherd-1", 101), (SCRATCH, 501)])]);
                let sink = MemorySink::default();
                let signals = RecordingSignals::new();
                let timer = FakeTimer::default();
                let workspaces = ScriptedWorkspaces::new();
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    signals.clone(),
                    timer.clone(),
                );
                services.workspaces = Box::new(workspaces.clone());
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&[(1, 1, "session-1", SessionStatus::Working)]);
                app.unassigned = unassigned_rows(&[("old-run", 502, true), (SCRATCH, 501, false)]);
                app.selected = Some(Selected::Unassigned(scratch()));
                Self {
                    app,
                    services,
                    sink,
                    host,
                    signals,
                    workspaces,
                    timer,
                }
            }

            fn listing(panes: &[(&str, u32)]) -> Liveness {
                let panes: Vec<_> = panes
                    .iter()
                    .map(|&(name, pid)| (name, pid, false, None))
                    .collect();
                listing_named(&panes)
            }

            fn press(&mut self, code: KeyCode) {
                self.press_with(code, KeyModifiers::NONE);
            }

            fn press_with(&mut self, code: KeyCode, modifiers: KeyModifiers) {
                self.app
                    .handle_event(&key(code, modifiers), &mut self.services);
            }

            fn tick(&mut self, at: Duration) {
                self.app.tick(at, &mut self.services);
            }

            fn select(&mut self, name: &str) {
                self.app.selected = Some(Selected::Unassigned(Handle::listed(name)));
            }

            fn status(&self, name: &str) -> Option<SessionStatus> {
                self.app
                    .unassigned
                    .get(&Handle::listed(name))
                    .map(|row| row.status)
            }

            fn notice_text(&self) -> String {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n")
            }

            /// Nothing was asked of the host, signaled, saved, or done to a workspace.
            fn nothing_happened(&self) {
                assert!(self.host.calls().is_empty(), "{:?}", self.host.calls());
                assert!(self.signals.calls().is_empty());
                assert!(self.sink.saved().is_empty());
                assert!(self.workspaces.calls().is_empty());
                assert!(self.app.unassigned_stops.is_empty());
            }

            /// Presses `keys` on the selected row, then makes the tick that schedules the first
            /// poll when none is scheduled yet.
            fn act(&mut self, keys: &[char]) {
                for key in keys {
                    self.press(KeyCode::Char(*key));
                }
                if self.app.next_poll.is_none() {
                    self.tick(self.timer.now());
                }
            }
        }

        #[test]
        fn poll_discovers_new_unassigned_session() {
            let mut rig = Rig::new();
            rig.app.unassigned = UnassignedList::default();
            rig.host
                .script_liveness([Rig::listing(&[("oxherd-1", 101), ("fresh", 9)])]);
            rig.app.next_poll = Some(SECOND);

            rig.tick(SECOND);

            let row = rig.app.unassigned.get(&Handle::listed("fresh")).unwrap();
            assert_eq!(
                (row.status, row.pid, row.since),
                (SessionStatus::Working, 9, NOW_SECONDS)
            );
            // The record claims `oxherd-1`: it is no row.
            assert!(!rig.app.unassigned.holds("oxherd-1"));
            // Discovery changes no screen and writes nothing.
            assert!(rig.app.notices.is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn live_unassigned_keeps_polling() {
            let mut rig = Rig::new();
            rig.app.sessions = SessionList::default();
            assert!(rig.app.next_poll_wake(Duration::ZERO).is_some());
            rig.tick(Duration::ZERO);
            assert_eq!(rig.app.next_poll, Some(POLL));
            rig.tick(POLL);
            assert_eq!(rig.app.next_poll, Some(POLL * 2));
            assert!(rig.host.calls().contains(&HostCall::Liveness));

            // Only an Exited row left: nothing can change by itself.
            rig.app.unassigned = unassigned_rows(&[("old-run", 502, true)]);
            assert_eq!(rig.app.next_poll_wake(POLL * 2), None);
            rig.tick(POLL * 2);
            assert_eq!(rig.app.next_poll, None);
        }

        #[test]
        fn discovery_tick_records_only_liveness() {
            let mut rig = Rig::new();
            rig.app.sessions = SessionList::default();
            rig.host
                .script_liveness([Rig::listing(&[(SCRATCH, 501), ("another", 502)])]);
            rig.app.next_poll = Some(SECOND);

            rig.tick(SECOND);

            // No screen capture, no input, no resize, no attach.
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert!(rig.app.unassigned.holds("another"));
        }

        #[test]
        fn dropping_the_manager_touches_no_session() {
            let mut rig = Rig::new();
            rig.app.next_poll = Some(SECOND);
            rig.tick(SECOND);
            rig.tick(SECOND * 2);

            // The manager goes away mid-run, with no `Quit` and no clean shutdown.
            let Rig {
                app,
                services,
                host,
                sink,
                signals,
                ..
            } = rig;
            let calls = host.calls();
            let saved = sink.saved().len();
            drop(app);
            drop(services);

            // Dropping asks the host for nothing more, and it never ended, wrote to, or attached
            // to a session (FR-016).
            assert_eq!(host.calls(), calls);
            assert!(
                host.calls().iter().all(|call| !matches!(
                    call,
                    HostCall::Remove(_) | HostCall::SendText { .. } | HostCall::Attach { .. }
                )),
                "{:?}",
                host.calls()
            );
            assert!(signals.calls().is_empty());
            assert_eq!(sink.saved().len(), saved);
        }

        #[test]
        fn a_poll_marks_a_vanished_row_exited_and_keeps_it() {
            let mut rig = Rig::new();
            rig.app.next_poll = Some(SECOND);
            rig.host
                .script_liveness([Rig::listing(&[("oxherd-1", 101)])]);

            rig.tick(SECOND);

            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn new_prompt_fold_rename_do_nothing_on_unassigned() {
            for name in [SCRATCH, "old-run"] {
                let mut rig = Rig::new();
                rig.select(name);
                for code in ['n', 'p', 'f', 'r'] {
                    rig.press(KeyCode::Char(code));
                    assert_eq!(rig.app.mode, Mode::Browse, "{name} {code}");
                    assert!(rig.app.notices.is_empty(), "{name} {code}");
                    assert_eq!(rig.app.effect, None);
                }
                assert_eq!(
                    rig.app.selected,
                    Some(Selected::Unassigned(Handle::listed(name)))
                );
                rig.nothing_happened();
            }
        }

        #[test]
        fn enter_on_a_working_row_asks_for_an_attach_with_the_listed_handle() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.app.effect, Some(Effect::AttachUnassigned(scratch())));
            assert!(rig.app.notices.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn attach_unassigned_uses_listed_handle_and_hint() {
            let mut rig = Rig::new();
            let screen = RecordingScreen::over(&rig.host);
            let mut events = ScriptedEvents::new(
                &FakeTimer::default(),
                vec![
                    Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                    Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)),
                ],
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            assert_eq!(
                screen.calls_without_mouse(),
                ["suspend after 0 host calls", "resume after 1 host calls"]
            );
            assert_eq!(
                rig.host.calls(),
                [
                    HostCall::Attach {
                        handle: scratch(),
                        hint: "Ctrl+] Detach  scratch · Unassigned".to_string(),
                        detach: Key::default_detach(),
                    },
                    HostCall::Liveness,
                ]
            );
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn detach_keeps_unassigned_row_selected() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([Rig::listing(&[("oxherd-1", 101)])]);
            let mut events = ScriptedEvents::new(
                &FakeTimer::default(),
                vec![
                    Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                    Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)),
                ],
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &crate::ui::terminal::NoScreen,
            )
            .unwrap();

            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert_eq!(rig.app.selected, Some(Selected::Unassigned(scratch())));
            assert!(
                rig.notice_text()
                    .starts_with("The agent in \"scratch\" ended.")
            );
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_failed_query_after_a_detach_changes_nothing() {
            let mut rig = Rig::new();
            rig.app.after_attach_unassigned(
                &scratch(),
                &unknown("no server socket"),
                true,
                &rig.services,
            );
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
            assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
        }

        #[test]
        fn enter_on_an_exited_row_opens_the_view() {
            let mut rig = Rig::new();
            rig.select("old-run");
            rig.press(KeyCode::Enter);
            assert!(matches!(rig.app.mode, Mode::FinalOutput(_)));
            assert_eq!(rig.app.effect, None);
            assert!(rig.app.notices.is_empty());
            assert_eq!(
                rig.host.calls(),
                [HostCall::FinalOutput(Handle::listed("old-run"))]
            );
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn stop_on_an_exited_row_shows_the_new_text() {
            let mut rig = Rig::new();
            rig.select("old-run");
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.effect, None);
            assert_eq!(
                rig.notice_text(),
                "\"old-run\" has exited; press Enter to view its last output, or X to delete it."
            );
            rig.nothing_happened();
        }

        #[test]
        fn the_confirmation_texts_are_exact() {
            assert_eq!(confirm_stop_line("scratch"), CONFIRM_STOP);
            assert_eq!(
                confirm_delete_unassigned_line("scratch", true),
                CONFIRM_DELETE_RUNNING
            );
            assert_eq!(
                confirm_delete_unassigned_line("old-run", false),
                CONFIRM_DELETE_EXITED
            );
        }

        #[test]
        fn stop_unassigned_defaults_to_cancel() {
            let others = [
                (KeyCode::Char('n'), KeyModifiers::NONE),
                (KeyCode::Char('Y'), KeyModifiers::SHIFT),
                (KeyCode::Char('y'), KeyModifiers::CONTROL),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Char('S'), KeyModifiers::NONE),
            ];
            for opener in ['S', 'X'] {
                for (code, modifiers) in others {
                    let mut rig = Rig::new();
                    rig.press(KeyCode::Char(opener));
                    assert!(
                        matches!(
                            rig.app.mode,
                            Mode::ConfirmStopUnassigned(_) | Mode::ConfirmDeleteUnassigned(_)
                        ),
                        "{opener}"
                    );
                    rig.press_with(code, modifiers);
                    assert_eq!(rig.app.mode, Mode::Browse, "{opener} {code:?}");
                    assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
                    rig.nothing_happened();
                }
            }
        }

        #[test]
        fn stop_unassigned_hangs_up_then_kills_after_grace() {
            let mut rig = Rig::new();
            rig.timer.advance(ms(300));
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStopUnassigned(scratch()));
            rig.act(&['y']);

            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.signals.calls(), [(501, GroupSignal::Hangup)]);
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            let stop = rig.app.unassigned_stops[&scratch()].clone();
            assert_eq!(
                (stop.pid, stop.phase, stop.deadline, stop.then),
                (501, StopPhase::Requested, ms(5300), StopThen::MarkExited)
            );
            // The row stays Working until the agent has ended.
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));

            // Still running when the grace is over: the kill goes out.
            rig.tick(ms(5300));
            assert_eq!(
                rig.signals.calls(),
                [(501, GroupSignal::Hangup), (501, GroupSignal::Kill)]
            );
            let stop = rig.app.unassigned_stops[&scratch()].clone();
            assert_eq!((stop.phase, stop.deadline), (StopPhase::Forced, ms(7300)));

            // The next listing no longer has it: the row is Exited and the stop is done.
            rig.host
                .script_liveness([Rig::listing(&[("oxherd-1", 101)])]);
            rig.tick(ms(5800));
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert!(rig.app.unassigned_stops.is_empty());
            assert!(rig.app.notices.is_empty());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.workspaces.calls().is_empty());
        }

        #[test]
        fn a_stop_that_the_kill_does_not_end_says_so_and_leaves_the_row_working() {
            let mut rig = Rig::new();
            rig.act(&['S', 'y']);
            rig.tick(ms(5000));
            rig.tick(ms(7000));
            assert!(rig.app.unassigned_stops.is_empty());
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
            assert_eq!(
                rig.notice_text(),
                "Could not end the agent in \"scratch\". The session was left running. Try Stop again, or end the process yourself."
            );
        }

        #[test]
        fn stop_unassigned_on_an_agent_that_ended_since_s_marks_the_row_exited() {
            let mut rig = Rig::new();
            rig.host
                .script_liveness([Rig::listing(&[("oxherd-1", 101)])]);
            rig.act(&['S', 'y']);
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert!(rig.signals.calls().is_empty());
            assert!(rig.app.unassigned_stops.is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn a_failed_query_on_confirm_changes_nothing_and_says_so() {
            for opener in ['S', 'X'] {
                let mut rig = Rig::new();
                rig.host.script_liveness([unknown("tmux is gone")]);
                rig.act(&[opener, 'y']);
                assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
                assert!(rig.signals.calls().is_empty());
                assert!(rig.app.unassigned_stops.is_empty());
                assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);
            }
        }

        #[test]
        fn a_failed_hangup_leaves_the_row_working_with_the_kill_failed_notice() {
            let mut rig = Rig::new();
            rig.signals.push_result(Err(io::Error::other(
                "Operation not permitted (os error 1)",
            )));
            rig.act(&['S', 'y']);
            assert!(rig.app.unassigned_stops.is_empty());
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
            assert!(
                rig.notice_text()
                    .starts_with("Could not end the agent in \"scratch\".")
            );
        }

        #[test]
        fn a_row_being_stopped_refuses_attach_stop_and_delete() {
            let mut rig = Rig::new();
            rig.act(&['S', 'y']);
            let saved = rig.host.calls().len();
            for code in [KeyCode::Enter, KeyCode::Char('S'), KeyCode::Char('X')] {
                rig.press(code);
                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(rig.app.effect, None);
                assert_eq!(
                    rig.notice_text(),
                    "\"scratch\" is being stopped; wait until it shows Exited."
                );
            }
            assert_eq!(rig.host.calls().len(), saved);
            assert_eq!(rig.signals.calls().len(), 1);
        }

        #[test]
        fn delete_unassigned_running_ends_then_removes() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('X'));
            assert_eq!(rig.app.mode, Mode::ConfirmDeleteUnassigned(scratch()));
            rig.act(&['y']);

            assert_eq!(rig.signals.calls(), [(501, GroupSignal::Hangup)]);
            assert_eq!(rig.app.unassigned_stops[&scratch()].then, StopThen::Delete);
            assert!(rig.app.unassigned.holds(SCRATCH));

            // The agent ended, and its dead pane is still listed: it is removed, then the row.
            rig.host.script_liveness([listing_named(&[
                ("oxherd-1", 101, false, None),
                (SCRATCH, 501, true, None),
            ])]);
            rig.tick(POLL);
            assert_eq!(
                rig.host.calls(),
                [
                    HostCall::Liveness,
                    HostCall::Liveness,
                    HostCall::Remove(scratch()),
                    // Only the recorded session's screen is read, never the Unassigned one.
                    HostCall::Screens(vec![Handle::of(SessionId(1))]),
                ]
            );
            assert!(!rig.app.unassigned.holds(SCRATCH));
            assert!(rig.app.unassigned_stops.is_empty());
            // The selection moved to the row before it.
            assert_eq!(
                rig.app.selected,
                Some(Selected::Unassigned(Handle::listed("old-run")))
            );
            assert!(!rig.app.recheck);
        }

        #[test]
        fn delete_unassigned_exited_removes_row() {
            let mut rig = Rig::new();
            rig.select("old-run");
            rig.press(KeyCode::Char('X'));
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDeleteUnassigned(Handle::listed("old-run"))
            );
            rig.act(&['y']);

            assert!(!rig.app.unassigned.holds("old-run"));
            // Not listed any more, so no host entry is removed.
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert!(rig.signals.calls().is_empty());
            // The selection moves to the next row.
            assert_eq!(rig.app.selected, Some(Selected::Unassigned(scratch())));
        }

        #[test]
        fn a_failed_removal_of_an_unassigned_entry_rechecks_at_once() {
            let mut rig = Rig::new();
            rig.host.script_liveness([listing_named(&[
                ("oxherd-1", 101, false, None),
                (SCRATCH, 501, true, None),
            ])]);
            rig.host.push_remove(Err(HostFailure {
                what: "remove the session".to_string(),
                detail: "server exited".to_string(),
            }));
            rig.act(&['X', 'y']);

            assert!(!rig.app.unassigned.holds(SCRATCH));
            assert!(rig.app.recheck);
            assert_eq!(rig.app.next_poll, Some(rig.timer.now()));
        }

        #[test]
        fn delete_unassigned_never_calls_workspaces_or_saves() {
            for opener in ['S', 'X'] {
                let mut rig = Rig::new();
                rig.act(&[opener, 'y']);
                rig.tick(ms(5000));
                rig.host
                    .script_liveness([Rig::listing(&[("oxherd-1", 101)])]);
                rig.tick(ms(5500));
                assert!(rig.workspaces.calls().is_empty(), "{opener}");
                assert!(rig.sink.saved().is_empty(), "{opener}");
            }
        }

        #[test]
        fn quit_drops_a_stop_in_progress_and_sends_nothing_more() {
            let mut rig = Rig::new();
            rig.act(&['S', 'y']);
            rig.press(KeyCode::Char('q'));
            assert!(rig.app.should_quit);
            assert!(rig.app.unassigned_stops.is_empty());
            assert_eq!(rig.signals.calls().len(), 1);
        }

        #[test]
        fn attach_stop_delete_unassigned_in_three_keys() {
            // From the project header, one key selects the row; the action and its confirmation
            // are at most two more (SC-003).
            let from_header = |keys: &[KeyCode]| {
                let mut rig = Rig::new();
                rig.app.sessions = SessionList::default();
                rig.app.unassigned = unassigned_rows(&[(SCRATCH, 501, false)]);
                rig.app.selected = Some(Selected::Project(ProjectId(1)));
                for code in keys {
                    rig.press(*code);
                }
                rig
            };

            let attach = from_header(&[KeyCode::Down, KeyCode::Enter]);
            assert_eq!(attach.app.effect, Some(Effect::AttachUnassigned(scratch())));

            let stop = from_header(&[KeyCode::Down, KeyCode::Char('S'), KeyCode::Char('y')]);
            assert_eq!(stop.signals.calls(), [(501, GroupSignal::Hangup)]);
            assert_eq!(
                stop.app.unassigned_stops[&scratch()].then,
                StopThen::MarkExited
            );

            let delete = from_header(&[KeyCode::Down, KeyCode::Char('X'), KeyCode::Char('y')]);
            assert_eq!(delete.signals.calls(), [(501, GroupSignal::Hangup)]);
            assert_eq!(
                delete.app.unassigned_stops[&scratch()].then,
                StopThen::Delete
            );
        }

        const HOST_LOST_TEXT: &str = "The session host (tmux) is gone, and the agents it held have ended: their sessions are lost and now show Exited. oxherd does not recover them automatically. Saved sessions, and the workspaces and branches of isolated sessions, were left on disk. Delete the Exited sessions with X, then create new ones with n.";

        impl Rig {
            /// The host was seen with something live at the last check.
            fn watching(mut self) -> Self {
                self.app.host_watch = HostWatch {
                    live_at_last_check: true,
                };
                self
            }

            fn host_lost_count(&self) -> usize {
                self.app
                    .notices
                    .iter()
                    .filter(|notice| notice.kind == NoticeKind::HostLost)
                    .count()
            }

            /// One observation tick at `at` that gets `liveness`. It runs even when every row is
            /// Exited, where the loop itself would have stopped polling.
            fn poll(&mut self, at: Duration, liveness: Liveness) {
                self.host.script_liveness([liveness]);
                self.app.poll_host(at, &mut self.services);
            }
        }

        #[test]
        fn host_lost_marks_every_row_exited_at_check_time() {
            let mut rig = Rig::new().watching();
            rig.poll(SECOND, Liveness::NoServer);

            assert_eq!(
                rig.app.sessions.get(SessionId(1)).map(|s| s.status),
                Some(SessionStatus::Exited)
            );
            assert_eq!(
                rig.app.sessions.get(SessionId(1)).map(|s| s.status_since),
                Some(Some(NOW_SECONDS))
            );
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert_eq!(
                rig.app.unassigned.get(&scratch()).map(|row| row.since),
                Some(NOW_SECONDS)
            );
            assert_eq!(rig.status("old-run"), Some(SessionStatus::Exited));
            assert_eq!(rig.host_lost_count(), 1);
            // One save of the record changes.
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].sessions.len(), 1);
            assert!(!rig.app.unassigned.any_live());
        }

        #[test]
        fn host_lost_notice_text() {
            let notice = Notice::host_lost();
            assert_eq!(notice.kind, NoticeKind::HostLost);
            assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(notice.lines, [HOST_LOST_TEXT]);

            let mut rig = Rig::new().watching();
            rig.poll(SECOND, Liveness::NoServer);
            assert_eq!(rig.notice_text(), HOST_LOST_TEXT);

            // The next key that is not Quit dismisses it.
            rig.press(KeyCode::Down);
            assert_eq!(rig.host_lost_count(), 0);
        }

        #[test]
        fn last_agent_exit_is_not_host_loss() {
            let mut rig = Rig::new().watching();
            // The host stays up with no session: an empty listing, not `NoServer`.
            rig.poll(SECOND, listing_named(&[]));

            assert_eq!(
                rig.app.sessions.get(SessionId(1)).map(|s| s.status),
                Some(SessionStatus::Exited)
            );
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Exited));
            assert_eq!(rig.host_lost_count(), 0);
            assert!(rig.app.notices.is_empty());
            assert!(!rig.app.host_watch.live_at_last_check);

            // Nothing was live at the last check, so a later `NoServer` is no news either.
            rig.app.unassigned = unassigned_rows(&[(SCRATCH, 501, false)]);
            rig.poll(SECOND * 2, Liveness::NoServer);
            assert_eq!(rig.host_lost_count(), 0);
        }

        #[test]
        fn host_lost_not_repeated() {
            let mut rig = Rig::new().watching();
            rig.poll(SECOND, Liveness::NoServer);
            assert_eq!(rig.host_lost_count(), 1);
            assert!(!rig.app.host_watch.live_at_last_check);

            // Later checks that still find no host add nothing.
            for at in [SECOND * 2, SECOND * 3, SECOND * 4] {
                rig.poll(at, Liveness::NoServer);
            }
            assert_eq!(rig.host_lost_count(), 1);
        }

        #[test]
        fn host_lost_rearms_after_running_listing() {
            let mut rig = Rig::new().watching();
            rig.poll(SECOND, Liveness::NoServer);
            assert_eq!(rig.host_lost_count(), 1);
            rig.app.notices.clear();

            // Every row is Exited, so polling stopped. A new session brings live work back, and
            // a listing that shows it re-arms the watch.
            assert_eq!(rig.app.next_poll_wake(SECOND), None);
            rig.app.sessions = sessions(&[
                (1, 1, "session-1", SessionStatus::Exited),
                (2, 1, "session-2", SessionStatus::Working),
            ]);
            rig.poll(SECOND * 2, Rig::listing(&[("oxherd-2", 9)]));
            assert!(rig.app.host_watch.live_at_last_check);
            assert_eq!(rig.host_lost_count(), 0);

            rig.poll(SECOND * 3, Liveness::NoServer);
            assert_eq!(rig.host_lost_count(), 1);
            assert_eq!(
                rig.app.sessions.get(SessionId(2)).map(|s| s.status),
                Some(SessionStatus::Exited)
            );
        }

        #[test]
        fn host_lost_keeps_records_and_workspaces() {
            let mut rig = Rig::new().watching();
            rig.poll(SECOND, Liveness::NoServer);

            // The record stays, Exited, and nothing was removed, ended, or written to a session.
            assert_eq!(rig.app.sessions.sessions.len(), 1);
            assert!(rig.workspaces.calls().is_empty());
            assert!(rig.signals.calls().is_empty());
            assert_eq!(rig.host.calls(), [HostCall::Liveness]);
            assert!(rig.app.unassigned.holds(SCRATCH));
            assert!(rig.app.unassigned.holds("old-run"));
        }

        #[test]
        fn unknown_answer_keeps_statuses_and_host_watch() {
            let mut rig = Rig::new().watching();
            rig.poll(SECOND, unknown("timed out after 2s"));

            assert_eq!(
                rig.app.sessions.get(SessionId(1)).map(|s| s.status),
                Some(SessionStatus::Working)
            );
            assert_eq!(rig.status(SCRATCH), Some(SessionStatus::Working));
            assert!(rig.app.host_watch.live_at_last_check);
            assert_eq!(rig.host_lost_count(), 0);
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::HostQuery);

            // The watch survived the failed query, so the loss is still reported.
            rig.poll(SECOND * 2, Liveness::NoServer);
            assert_eq!(rig.host_lost_count(), 1);
        }
    }

    mod missing {
        use super::*;

        #[test]
        fn the_missing_notice_says_what_happened_and_names_the_path() {
            let notice = Notice::project_missing("api", "/work/api");

            assert_eq!(notice.kind, NoticeKind::Session);
            assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(notice.lines, [project_missing_line("api", "/work/api")]);
            assert_eq!(
                notice.lines[0],
                "Cannot create a session in \"api\": its directory /work/api no longer exists. Nothing was created. Restore or rename the directory back to /work/api and the \"missing\" mark clears, or, once the project has no sessions, remove it from the list and add it again at its new location."
            );
        }

        #[test]
        fn a_new_app_has_no_missing_project_and_no_check_scheduled() {
            let app = App::with_projects(Vec::new(), ProjectList::default());

            assert!(app.missing.is_empty());
            assert_eq!(app.next_check, None);
        }

        // ---- the availability pass (US1) ----

        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::rc::Rc;

        use crate::process::{GroupSignal, RecordingSignals};
        use crate::projects::probe::fake::{PathProbe, ScriptedProbe};
        use crate::session_host::fake::{HostCall, ScriptedClient, ScriptedHost, listing};
        use crate::ui::testing::{
            FakeTimer, RecordingScreen, ScriptedEvents, Step, location, services_full, sessions,
            unassigned_rows,
        };

        const API: &str = "/work/api";
        const WEB: &str = "/work/web";

        /// An app over `paths` (unfolded, repository flag set, the first selected), every one of
        /// them a directory with a `.git` entry for the `PathProbe` the test keeps in hand, and a
        /// `claude` executable on the tool lookup's `PATH`.
        struct Rig {
            app: App,
            services: Services,
            probe: Rc<PathProbe>,
            sink: MemorySink,
            host: ScriptedHost,
            signals: RecordingSignals,
            timer: FakeTimer,
            _bin: tempfile::TempDir,
        }

        impl Rig {
            fn new(paths: &[&str]) -> Self {
                Self::over(paths, MemorySink::default())
            }

            fn over(paths: &[&str], sink: MemorySink) -> Self {
                let bin = tempfile::tempdir().unwrap();
                let claude = bin.path().join("claude");
                fs::write(&claude, "#!/bin/sh\n").unwrap();
                fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
                let probe = Rc::new(PathProbe::new());
                for path in paths {
                    probe.set_present(*path, true);
                }
                let host = ScriptedHost::new();
                let timer = FakeTimer::default();
                let signals = RecordingSignals::new();
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/unused"),
                    host.clone(),
                    signals.clone(),
                    timer.clone(),
                );
                services.dirs = Box::new(Rc::clone(&probe));
                services.tools = ToolLookup::for_sessions(Some(bin.path().as_os_str().to_owned()));
                Self {
                    app: app_over(paths),
                    services,
                    probe,
                    sink,
                    host,
                    signals,
                    timer,
                    _bin: bin,
                }
            }

            /// The pass the run loop makes at `at`.
            fn pass(&mut self, at: Duration) {
                self.app.check_projects(at, &mut self.services);
            }

            /// Schedules the first pass (a no-op pass) and runs the next at `project_check`.
            fn scheduled_and_due(&mut self) -> Duration {
                self.pass(Duration::ZERO);
                let due = self.services.timing.project_check;
                assert_eq!(self.app.next_check, Some(due));
                due
            }

            fn marked(&self) -> Vec<u64> {
                self.app.missing.iter().map(|id| id.0).collect()
            }

            fn flags(&self) -> Vec<bool> {
                self.app
                    .projects
                    .projects
                    .iter()
                    .map(|project| project.repository)
                    .collect()
            }

            fn press(&mut self, c: char) {
                self.app.handle_event(&char_key(c), &mut self.services);
            }

            fn notice_lines(&self) -> Vec<String> {
                self.app
                    .notices
                    .iter()
                    .flat_map(|notice| notice.lines.iter().cloned())
                    .collect()
            }

            /// No `SessionGateway` call was made (FR-008).
            fn host_untouched(&self) {
                assert_eq!(self.host.calls(), []);
            }

            /// Marks the project of `path` as the pass would, without a pass.
            fn mark(&mut self, id: u64) {
                self.app.missing.insert(ProjectId(id));
            }

            /// Selects the header of project `id`.
            fn select_header(&mut self, id: u64) {
                self.app.selected = Some(Selected::Project(ProjectId(id)));
            }

            /// Nothing was created, sent, signalled, or written.
            fn nothing_happened(&self) {
                self.host_untouched();
                assert_eq!(self.sink.saved(), []);
                assert_eq!(self.signals.calls(), []);
            }
        }

        /// Row 0 of the drawn frame, trimmed.
        fn first_row(terminal: &Terminal<TestBackend>) -> String {
            let buffer = terminal.backend().buffer();
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, 0)].symbol())
                .collect();
            row.trim_end().to_string()
        }

        #[test]
        fn check_runs_every_interval_without_live_sessions() {
            let mut rig = Rig::new(&[API]);
            assert!(!rig.app.has_live_work());

            // The first call only schedules: launch already ran a pass.
            rig.pass(Duration::ZERO);
            assert_eq!(rig.app.next_check, Some(SECOND * 2));
            assert_eq!(rig.probe.metadata_calls.get(), 0);

            rig.pass(ms(1900));
            assert_eq!(rig.probe.metadata_calls.get(), 0);

            rig.pass(SECOND * 2);
            assert_eq!(rig.probe.metadata_calls.get(), 1);
            assert_eq!(rig.probe.git_calls.get(), 1);
            assert_eq!(rig.app.next_check, Some(SECOND * 4));

            // Late by half a second: the next one counts from when it ran.
            rig.pass(ms(4500));
            assert_eq!(rig.probe.metadata_calls.get(), 2);
            assert_eq!(rig.app.next_check, Some(ms(6500)));
            rig.host_untouched();
        }

        #[test]
        fn the_check_follows_the_injected_interval() {
            let mut rig = Rig::new(&[API]);
            rig.services.timing.project_check = ms(300);

            rig.pass(ms(10));
            assert_eq!(rig.app.next_check, Some(ms(310)));
            rig.pass(ms(310));
            assert_eq!(rig.probe.metadata_calls.get(), 1);
            assert_eq!(rig.app.next_check, Some(ms(610)));
        }

        #[test]
        fn one_pass_probes_each_project_once_in_list_order() {
            let mut rig = Rig::new(&[API, WEB]);
            let due = rig.scheduled_and_due();

            rig.pass(due);

            assert_eq!(
                *rig.probe.metadata_paths.borrow(),
                [std::path::PathBuf::from(API), std::path::PathBuf::from(WEB)]
            );
            assert_eq!(rig.probe.git_calls.get(), 2);
        }

        #[test]
        fn no_check_is_scheduled_without_projects() {
            let mut rig = Rig::new(&[]);
            rig.app.next_check = Some(SECOND);

            rig.pass(SECOND * 5);

            assert_eq!(rig.app.next_check, None);
            assert_eq!(rig.probe.metadata_calls.get(), 0);
            assert_eq!(rig.app.next_wake(SECOND * 5), None);
            assert!(rig.app.missing.is_empty());
        }

        #[test]
        fn removed_directory_is_marked_within_two_seconds() {
            let mut rig = Rig::new(&[API]);
            rig.probe.set_missing(API);
            let screen = RecordingScreen::over(&rig.host);
            let mut terminal = draw_terminal();

            // 0 s: the first call schedules. 1.9 s: not due. Then the pass at 2 s marks.
            let mut events = ScriptedEvents::new(
                &rig.timer,
                [
                    Step::Timeout(Duration::ZERO),
                    Step::Timeout(ms(1900)),
                    Step::Event(char_key('q')),
                ],
            );
            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();
            // Nothing probed yet: the loop woke exactly when the pass is due.
            assert_eq!(rig.marked(), Vec::<u64>::new());
            assert_eq!(
                events.timeouts,
                [Some(Duration::ZERO), Some(SECOND * 2), Some(ms(100))]
            );

            let mut events = ScriptedEvents::new(
                &rig.timer,
                [Step::Timeout(ms(100)), Step::Event(char_key('q'))],
            );
            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            assert_eq!(rig.timer.now(), SECOND * 2);
            assert_eq!(rig.marked(), [1]);
            assert_eq!(
                first_row(&terminal),
                "> ▾ api  missing  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session"
            );
            rig.host_untouched();
        }

        #[test]
        fn next_wake_includes_the_project_check() {
            let mut app = app_with_statuses(&[Status::Working]);
            app.next_poll = Some(SECOND);

            // Unscheduled: due at once.
            assert_eq!(app.next_wake(ms(100)), Some(Duration::ZERO));
            // Before the poll: the check wins.
            app.next_check = Some(ms(300));
            assert_eq!(app.next_wake(Duration::ZERO), Some(ms(300)));
            // After the poll: the poll wins.
            app.next_check = Some(SECOND * 5);
            assert_eq!(app.next_wake(Duration::ZERO), Some(SECOND));
            // Nothing live: the check alone sets the wake.
            let mut idle = app_over(&["/a/one"]);
            idle.next_check = Some(SECOND * 2);
            assert_eq!(idle.next_wake(ms(500)), Some(ms(1500)));
            // Overdue: no wait at all.
            assert_eq!(idle.next_wake(SECOND * 3), Some(Duration::ZERO));
        }

        /// The attached loop with a check that is long overdue.
        fn attached_with_an_overdue_check(rig: &mut Rig, polls: usize) {
            rig.app.next_check = Some(Duration::ZERO);
            rig.probe.set_missing(API);
            let mut client = ScriptedClient::after(polls);
            wait_for_client(
                &mut client,
                &mut rig.app,
                &mut rig.services,
                &Handle::of(SessionId(1)),
            );
        }

        #[test]
        fn attached_sleep_ignores_the_project_check() {
            let mut rig = Rig::new(&[API]);

            attached_with_an_overdue_check(&mut rig, 3);

            // Each of the 3 rounds slept the whole attach interval, not the overdue check's 0.
            assert_eq!(rig.timer.now(), rig.services.timing.attach_check * 3);
        }

        #[test]
        fn no_check_runs_while_attached() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.host.script_liveness([listing(&[(1, 101, false)])]);

            attached_with_an_overdue_check(&mut rig, 30);

            assert_eq!(rig.probe.metadata_calls.get(), 0);
            assert!(rig.app.missing.is_empty());
            assert_eq!(rig.app.next_check, Some(Duration::ZERO));
        }

        #[test]
        fn list_after_detach_already_shows_the_mark() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.host.script_liveness([listing(&[(1, 101, false)])]);
            rig.host.push_attach(Ok(ScriptedClient::after(3)));
            // The directory went away while the user was in the agent; no pass is due yet.
            rig.probe.set_missing(API);
            rig.app.next_check = Some(Duration::from_secs(3600));
            let screen = RecordingScreen::over(&rig.host);
            let mut terminal = draw_terminal();
            let mut events = ScriptedEvents::new(
                &rig.timer,
                [
                    Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                    Step::Event(char_key('q')),
                ],
            );

            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &screen,
            )
            .unwrap();

            assert_eq!(rig.marked(), [1]);
            // The frame drawn right after the detach is the one the user sees.
            assert!(first_row(&terminal).contains("api  missing  Starting"));
            assert_eq!(rig.probe.metadata_calls.get(), 1);
            // The only host calls are the attach and its liveness question.
            assert!(
                rig.host
                    .calls()
                    .iter()
                    .all(|call| matches!(call, HostCall::Attach { .. } | HostCall::Liveness)),
                "{:?}",
                rig.host.calls()
            );
        }

        #[test]
        fn flag_change_is_saved_once() {
            let mut rig = Rig::new(&[API, WEB]);
            let due = rig.scheduled_and_due();
            // Both lose their `.git`.
            rig.probe.set_present(API, false);
            rig.probe.set_present(WEB, false);

            rig.pass(due);

            // One write carrying both new flags.
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(
                rig.sink.saved()[0]
                    .projects
                    .iter()
                    .map(|project| project.repository)
                    .collect::<Vec<_>>(),
                [false, false]
            );
            assert_eq!(rig.flags(), [false, false]);
            assert!(rig.notice_lines().is_empty());

            // Nothing changed since: no second write.
            rig.pass(due * 2);
            assert_eq!(rig.sink.saved().len(), 1);

            // A later change writes again.
            rig.probe.set_present(WEB, true);
            rig.pass(due * 3);
            assert_eq!(rig.sink.saved().len(), 2);
            assert_eq!(rig.flags(), [false, true]);
        }

        #[test]
        fn mark_change_alone_never_writes() {
            let mut rig = Rig::new(&[API]);
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);

            rig.pass(due);
            assert_eq!(rig.marked(), [1]);
            rig.probe.set_present(API, true);
            rig.pass(due * 2);

            assert!(rig.app.missing.is_empty());
            assert_eq!(rig.sink.saved(), []);
            assert!(rig.notice_lines().is_empty());
            rig.host_untouched();
        }

        #[test]
        fn failed_flag_save_raises_one_notice() {
            for (committed, expected) in [
                (
                    false,
                    Notice::recheck_save_failed(&location(), &io::Error::other("Disk full")),
                ),
                (
                    true,
                    Notice::save_unconfirmed(&location(), &io::Error::other("Disk full")),
                ),
            ] {
                let mut rig = Rig::over(&[API], MemorySink::failing(committed, "Disk full"));
                let due = rig.scheduled_and_due();
                rig.probe.set_present(API, false);

                rig.pass(due);

                // The new flag is used for this run, and the notice says so.
                assert_eq!(rig.flags(), [false]);
                assert_eq!(rig.app.notices, [expected]);

                // The next passes see no difference: no second write, no second notice.
                let writes = rig.sink.saved().len();
                rig.pass(due * 2);
                rig.pass(due * 3);
                assert_eq!(rig.sink.saved().len(), writes);
                assert_eq!(rig.app.notices.len(), 1);
            }
        }

        #[test]
        fn inconclusive_pass_raises_no_notice() {
            let mut rig = Rig::new(&[API, WEB]);
            let due = rig.scheduled_and_due();
            rig.probe.set_denied(API);
            rig.probe.set_denied(WEB);
            // One of them was marked before: an inconclusive probe keeps that.
            rig.app.missing = [ProjectId(2)].into();

            rig.pass(due);

            assert_eq!(rig.marked(), [2]);
            assert!(rig.app.notices.is_empty());
            assert_eq!(rig.sink.saved(), []);
            assert_eq!(rig.flags(), [true, true]);
        }

        #[test]
        fn unassigned_group_is_never_checked_or_marked() {
            let mut rig = Rig::new(&[API]);
            rig.app.unassigned = unassigned_rows(&[("stray", 3, false)]);
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);

            rig.pass(due);

            assert_eq!(rig.marked(), [1]);
            // Only the project's directory was asked about.
            assert_eq!(
                *rig.probe.metadata_paths.borrow(),
                [std::path::PathBuf::from(API)]
            );
            rig.host_untouched();

            // With no project at all, Unassigned rows schedule no check.
            let mut only = Rig::new(&[]);
            only.app.unassigned = unassigned_rows(&[("stray", 3, false)]);
            only.pass(SECOND * 10);
            assert_eq!(only.app.next_check, None);
            assert_eq!(only.probe.metadata_calls.get(), 0);
            assert!(only.app.missing.is_empty());
        }

        #[test]
        fn session_exit_in_missing_project_shows_exited_and_keeps_mark() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);
            rig.pass(due);
            assert_eq!(rig.marked(), [1]);

            // The next poll finds the server up and the agent gone.
            rig.host.script_liveness([listing(&[])]);
            rig.app.next_poll = Some(due);
            rig.app.tick(due, &mut rig.services);

            let status = rig.app.sessions.get(SessionId(1)).map(|s| s.status);
            assert_eq!(status, Some(SessionStatus::Exited));
            assert_eq!(rig.marked(), [1]);

            // And the next pass leaves the mark as it was.
            rig.pass(due * 2);
            assert_eq!(rig.marked(), [1]);
            assert_eq!(rig.app.sessions.get(SessionId(1)).map(|s| s.status), status);
        }

        #[test]
        fn restored_directory_clears_the_mark_and_opens_the_form() {
            let mut rig = Rig::new(&[API]);
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);
            rig.pass(due);
            assert_eq!(rig.marked(), [1]);

            // Back, but without a `.git` entry this time.
            rig.probe.set_present(API, false);
            rig.pass(due * 2);

            assert!(rig.app.missing.is_empty());
            assert_eq!(rig.flags(), [false]);
            assert_eq!(rig.sink.saved().len(), 1);
            rig.press('n');
            assert!(
                matches!(rig.app.mode, Mode::NewSession(_)),
                "{:?}",
                rig.app.mode
            );
            assert!(rig.app.notices.is_empty());
            rig.host_untouched();
        }

        // ---- refusing new sessions (US2) ----

        fn refusal() -> Vec<String> {
            vec![project_missing_line("api", API)]
        }

        #[test]
        fn new_session_on_missing_project_is_refused() {
            // The header of a project with sessions, one of its session rows, and the header of a
            // project with none.
            for (selected, sessions_of) in [
                (Selected::Project(ProjectId(1)), true),
                (Selected::Session(SessionId(1)), true),
                (Selected::Project(ProjectId(1)), false),
            ] {
                let mut rig = Rig::new(&[API]);
                if sessions_of {
                    rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Exited)]);
                }
                rig.mark(1);
                rig.app.selected = Some(selected);

                rig.press('n');

                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(rig.app.notices.len(), 1);
                assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
                assert_eq!(rig.app.notices[0].lines, refusal());
                rig.nothing_happened();
                // The refusal never probes: the mark is the answer.
                assert_eq!(rig.probe.metadata_calls.get(), 0);
            }
        }

        #[test]
        fn quick_prompt_on_missing_header_is_refused() {
            let mut rig = Rig::new(&[API]);
            rig.mark(1);
            rig.select_header(1);
            // A fresh probe that says Present does not lift a mark: only a pass does.
            rig.press('p');
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices[0].lines, refusal());
            assert_eq!(rig.marked(), [1]);

            // Not marked yet, but gone since the last pass: `p` probes again and marks.
            let mut rig = Rig::new(&[API]);
            rig.probe.set_missing(API);
            rig.select_header(1);
            rig.press('p');
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert_eq!(rig.app.notices[0].lines, refusal());
            assert_eq!(rig.marked(), [1]);
            rig.nothing_happened();
        }

        #[test]
        fn quick_prompt_on_header_with_inconclusive_probe_keeps_the_os_text_and_no_mark() {
            let mut rig = Rig::new(&[API]);
            rig.probe.set_denied(API);
            rig.select_header(1);

            rig.press('p');

            assert_eq!(rig.app.mode, Mode::Browse);
            let err = io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Permission denied (os error 13)",
            );
            assert_eq!(rig.app.notices[0].lines, no_dir_lines(API, Some(&err)));
            assert!(rig.app.missing.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn quick_prompt_on_running_row_of_missing_project_opens() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.mark(1);

            rig.press('p');

            assert!(
                matches!(rig.app.mode, Mode::QuickPrompt(_)),
                "{:?}",
                rig.app.mode
            );
            assert!(rig.app.notices.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn attach_on_running_row_of_missing_project_attaches() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.mark(1);

            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);

            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(1))));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn stop_on_running_row_of_missing_project_stops() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.mark(1);
            rig.host.script_liveness([listing(&[(1, 101, false)])]);

            rig.press('S');
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
            rig.press('y');

            // The same request an available project gets: the hang-up to the agent's group.
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            assert!(rig.app.stopping.contains_key(&SessionId(1)));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn missing_refusal_comes_before_limit_and_no_tool() {
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("1").unwrap();
            rig.services.tools = ToolLookup::for_sessions(Some("/nonexistent".into()));
            rig.mark(1);
            rig.app.selected = Some(Selected::Project(ProjectId(1)));

            rig.press('n');

            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].lines, refusal());

            // The same state in an available project is the limit, then the tool.
            let mut rig = Rig::new(&[API]);
            rig.app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("1").unwrap();
            rig.press('n');
            assert!(rig.app.notices[0].lines[0].starts_with("Cannot create a session: 1 of 1"));
        }

        #[test]
        fn missing_refusal_is_dismissed_by_the_next_key() {
            let mut rig = Rig::new(&[API]);
            rig.mark(1);

            rig.press('n');
            assert_eq!(rig.app.notices.len(), 1);

            rig.press('j');
            assert!(rig.app.notices.is_empty());
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        #[test]
        fn confirm_in_vanished_directory_is_refused_inline() {
            let mut rig = Rig::new(&[API]);
            rig.press('n');
            assert!(matches!(rig.app.mode, Mode::NewSession(_)));
            rig.press('x');
            // The directory goes away while the form is open and no pass has run.
            rig.probe.set_missing(API);
            assert!(rig.app.missing.is_empty());

            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);

            let Mode::NewSession(form) = &rig.app.mode else {
                panic!("form closed: {:?}", rig.app.mode);
            };
            assert_eq!(form.errors, refusal());
            assert_eq!(form.name.text, "session-1x");
            assert_eq!(rig.marked(), [1]);
            assert!(rig.app.sessions.sessions.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn confirm_with_inconclusive_probe_keeps_os_error() {
            let mut rig = Rig::new(&[API]);
            rig.press('n');
            rig.probe.set_denied(API);

            rig.app
                .handle_event(&key(KeyCode::Enter, KeyModifiers::NONE), &mut rig.services);

            let Mode::NewSession(form) = &rig.app.mode else {
                panic!("form closed: {:?}", rig.app.mode);
            };
            let err = io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Permission denied (os error 13)",
            );
            assert_eq!(form.errors, no_dir_lines(API, Some(&err)));
            assert!(rig.app.missing.is_empty());
            rig.nothing_happened();
        }

        #[test]
        fn refusal_notice_stays_after_the_mark_clears() {
            let mut rig = Rig::new(&[API]);
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);
            rig.pass(due);
            assert_eq!(rig.marked(), [1]);
            rig.press('n');
            assert_eq!(rig.app.notices[0].lines, refusal());

            // The directory comes back; the next pass clears the mark, not the notice.
            rig.probe.set_present(API, true);
            rig.pass(due * 2);

            assert!(rig.app.missing.is_empty());
            assert_eq!(rig.app.notices.len(), 1);
            assert_eq!(rig.app.notices[0].lines, refusal());

            // The next key dismisses it, and `n` opens the form again.
            rig.press('n');
            assert!(matches!(rig.app.mode, Mode::NewSession(_)));
            assert!(rig.app.notices.is_empty());
        }

        // ---- deleting a session of a missing project (US3) ----

        use crate::workspace::fake::ScriptedWorkspaces;
        use crate::workspace::{Inspection, ObjectId};

        fn base() -> ObjectId {
            ObjectId::parse(&"a".repeat(40)).unwrap()
        }

        fn workspace(name: &str, removed: bool) -> Workspace {
            Workspace {
                path: PathBuf::from(format!("/work/api-oxherd/{name}")),
                branch: format!("oxherd/{name}"),
                base: base(),
                removed,
            }
        }

        fn clean() -> Inspection {
            Inspection::Present {
                changed: 0,
                unmerged: 0,
                branch_tip: Some(base()),
                head: base(),
            }
        }

        fn missing_isolated(id: u64) -> Mode {
            Mode::ConfirmDelete(DeleteDecision::ProjectMissing {
                id: SessionId(id),
                path: API.to_string(),
            })
        }

        fn missing_plain(id: u64) -> Mode {
            Mode::ConfirmDelete(DeleteDecision::PlainProjectMissing {
                id: SessionId(id),
                path: API.to_string(),
            })
        }

        impl Rig {
            /// One session `fix` (id 1) of project 1 with the given status, selected, isolated
            /// with its workspace recorded as `removed` or not when `workspace` is set, over a
            /// recording workspace fake that has no scripted answer (an `inspect` would panic).
            fn with_session(
                &mut self,
                status: SessionStatus,
                workspace: Option<bool>,
            ) -> ScriptedWorkspaces {
                self.app.sessions = sessions(&[(1, 1, "fix", status)]);
                if let Some(removed) = workspace {
                    self.app.sessions.sessions[0].isolated = true;
                    self.app.sessions.sessions[0].workspace = Some(self::workspace("fix", removed));
                }
                self.app.selected = Some(Selected::Session(SessionId(1)));
                let workspaces = ScriptedWorkspaces::new();
                self.services.workspaces = Box::new(workspaces.clone());
                workspaces
            }

            fn recorded(&self) -> bool {
                self.app.sessions.get(SessionId(1)).is_some()
            }
        }

        const DELETED: &str = "Deleted session \"fix\". Its workspace folder /work/api-oxherd/fix and branch oxherd/fix were not cleaned up because the project directory /work/api is missing; remove them yourself if you no longer need them.";

        #[test]
        fn the_missing_delete_texts_are_the_contract_texts() {
            let workspace = workspace("fix", false);
            let question = "Could not check \"fix\" for uncommitted changes or unmerged commits, because the project directory /work/api is missing. Deleting removes the session from the list and leaves its workspace folder /work/api-oxherd/fix and branch oxherd/fix in place.";
            assert_eq!(
                missing_delete_lines("fix", &workspace, API, false),
                [question]
            );
            assert_eq!(
                missing_delete_lines("fix", &workspace, API, true),
                [format!(
                    "{question} Its agent is still running and will be ended first."
                )]
            );
            assert_eq!(
                missing_plain_line(API),
                "The project directory /work/api is missing; Delete removes no files."
            );
            let notice = Notice::deleted_project_missing("fix", &workspace, API);
            assert_eq!(notice.kind, NoticeKind::Session);
            assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey);
            assert_eq!(notice.lines, [DELETED]);
        }

        #[test]
        fn missing_isolated_delete_needs_k() {
            for status in [SessionStatus::Exited, SessionStatus::Working] {
                let mut rig = Rig::new(&[API]);
                let workspaces = rig.with_session(status, Some(false));
                rig.mark(1);

                rig.press('X');
                // No `inspect` call: the question is built from the mark alone.
                assert_eq!(rig.app.mode, missing_isolated(1));
                assert_eq!(workspaces.calls(), []);
                rig.nothing_happened();

                // Every other key cancels, `y` and `d` included.
                for other in ['y', 'd', 'x'] {
                    rig.app.mode = missing_isolated(1);
                    rig.press(other);
                    assert_eq!(rig.app.mode, Mode::Browse, "{other}");
                    assert!(rig.recorded());
                }
                rig.app.mode = missing_isolated(1);
                rig.app.handle_event(
                    &key(KeyCode::Char('k'), KeyModifiers::CONTROL),
                    &mut rig.services,
                );
                assert_eq!(rig.app.mode, Mode::Browse);
                assert!(rig.recorded());
                assert_eq!(workspaces.calls(), []);
                assert_eq!(rig.sink.saved(), []);
            }
        }

        #[test]
        fn missing_isolated_delete_removes_only_the_record_on_k() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            rig.mark(1);

            rig.press('X');
            rig.press('k');

            assert!(!rig.recorded());
            let saved = rig.sink.saved();
            assert_eq!(saved.len(), 1);
            assert!(saved[0].sessions.is_empty());
            assert_eq!(workspaces.calls(), []);
            assert_eq!(rig.signals.calls(), []);
        }

        #[test]
        fn missing_delete_keeps_workspace_and_says_so() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            rig.mark(1);

            rig.press('X');
            rig.press('k');

            assert_eq!(rig.notice_lines(), [DELETED]);
            assert_eq!(rig.app.notices[0].kind, NoticeKind::Session);
            assert_eq!(workspaces.calls(), []);
            // The notice goes with the next key that is not Quit.
            rig.press('j');
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn a_running_session_of_a_missing_project_is_ended_first_then_only_the_record_goes() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Working, Some(false));
            rig.mark(1);
            rig.host.script_liveness([listing(&[(1, 101, false)])]);

            rig.press('X');
            rig.press('k');

            // The hang-up goes out; the record stays until the agent has ended.
            assert_eq!(rig.signals.calls(), [(101, GroupSignal::Hangup)]);
            assert!(rig.recorded());
            assert!(rig.app.stopping.contains_key(&SessionId(1)));
            assert_eq!(
                rig.app.pending_delete[&SessionId(1)].choice,
                DeleteChoice::KeepUnchecked
            );

            rig.host.script_liveness([listing(&[])]);
            rig.app.tick(SECOND, &mut rig.services);
            rig.app.tick(SECOND * 2, &mut rig.services);

            assert!(!rig.recorded());
            assert_eq!(rig.notice_lines(), [DELETED]);
            assert_eq!(workspaces.calls(), []);
        }

        #[test]
        fn untouched_workspace_of_missing_project_is_kept() {
            // Marked and gone; not marked yet but gone; unreadable.
            for (marked, probe_answer) in [(true, "missing"), (false, "missing"), (false, "denied")]
            {
                let mut rig = Rig::new(&[API]);
                let workspaces = rig.with_session(SessionStatus::Working, Some(false));
                rig.app.unobserved.insert(SessionId(1));
                rig.app.next_poll = Some(SECOND);
                if marked {
                    rig.mark(1);
                }
                match probe_answer {
                    "missing" => rig.probe.set_missing(API),
                    _ => rig.probe.set_denied(API),
                }
                rig.host.script_liveness([listing(&[])]);

                rig.app.tick(SECOND, &mut rig.services);

                let session = rig.app.sessions.get(SessionId(1)).unwrap();
                assert_eq!(session.status, SessionStatus::Exited);
                // The workspace record is kept: nothing was inspected or removed.
                assert!(!session.workspace.as_ref().unwrap().removed);
                assert_eq!(workspaces.calls(), [], "{marked} {probe_answer}");
                assert!(rig.app.notices.is_empty());
                // A fresh Missing marks the project; an unreadable one leaves it alone.
                assert_eq!(
                    rig.marked(),
                    if probe_answer == "missing" {
                        vec![1]
                    } else {
                        Vec::new()
                    }
                );
            }
        }

        #[test]
        fn missing_question_answered_after_directory_returns_touches_nothing() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            let due = rig.scheduled_and_due();
            rig.probe.set_missing(API);
            rig.pass(due);
            assert_eq!(rig.marked(), [1]);
            rig.press('X');
            assert_eq!(rig.app.mode, missing_isolated(1));

            // The directory is back and a pass cleared the mark, but the question stands.
            rig.probe.set_present(API, true);
            rig.pass(due * 2);
            assert!(rig.app.missing.is_empty());
            assert_eq!(rig.app.mode, missing_isolated(1));
            rig.press('k');

            assert!(!rig.recorded());
            assert_eq!(workspaces.calls(), []);
            assert_eq!(rig.notice_lines(), [DELETED]);
        }

        #[test]
        fn removing_choice_reasks_when_project_goes_missing() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            script_clean_inspection(&workspaces);
            rig.press('X');
            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Clean { id: SessionId(1) })
            );
            let asked = workspaces.calls();
            assert_eq!(asked.len(), 1);
            assert!(rig.app.missing.is_empty());

            // The directory goes away after the question opened and before the answer.
            rig.probe.set_missing(API);
            rig.press('y');

            assert_eq!(rig.app.mode, missing_isolated(1));
            assert_eq!(rig.marked(), [1]);
            assert!(rig.recorded());
            assert_eq!(rig.sink.saved(), []);
            // Nothing was inspected again or removed.
            assert_eq!(workspaces.calls(), asked);

            // Answering the new question removes the record and nothing else.
            rig.press('k');
            assert!(!rig.recorded());
            assert_eq!(workspaces.calls(), asked);
            assert_eq!(rig.notice_lines(), [DELETED]);
        }

        /// Gives the workspace fake a clean inspection to answer with (clones share state).
        fn script_clean_inspection(workspaces: &ScriptedWorkspaces) {
            let _ = workspaces.clone().with_inspect(vec![clean()]);
        }

        #[test]
        fn removing_choice_does_not_replace_an_open_form_when_project_goes_missing() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            script_clean_inspection(&workspaces);
            rig.press('X');
            rig.probe.set_missing(API);
            // The agent was live when `y` was pressed; by the time it ended the user had gone on.
            let intent = DeleteIntent {
                choice: DeleteChoice::Delete,
                told_changed: 0,
                told_unmerged: 0,
            };
            rig.app.pending_delete.insert(SessionId(1), intent);
            rig.app.mode = Mode::Input(Prompt::add_path());

            rig.app
                .finish_delete(SessionId(1), &Liveness::NoServer, &mut rig.services);

            assert_eq!(rig.app.mode, Mode::Input(Prompt::add_path()));
            assert!(rig.recorded());
            assert_eq!(rig.marked(), [1]);
        }

        #[test]
        fn last_session_deleted_project_stays_marked_and_removable() {
            let mut rig = Rig::new(&[API]);
            let workspaces = rig.with_session(SessionStatus::Exited, Some(false));
            rig.mark(1);
            rig.press('X');
            rig.press('k');
            assert!(!rig.recorded());

            // The group stays, still marked, and the zero-session rule lets it be removed.
            assert_eq!(rig.marked(), [1]);
            assert_eq!(rig.app.projects.projects.len(), 1);
            rig.press('j');
            rig.select_header(1);
            rig.press('X');
            assert_eq!(rig.app.mode, Mode::ConfirmRemove(ProjectId(1)));
            rig.press('y');
            assert!(rig.app.projects.projects.is_empty());
            assert_eq!(workspaces.calls(), []);
        }

        #[test]
        fn plain_delete_in_missing_project_needs_y_and_touches_no_file() {
            // No workspace at all, and a workspace recorded as removed.
            for workspace in [None, Some(true)] {
                let mut rig = Rig::new(&[API]);
                let workspaces = rig.with_session(SessionStatus::Exited, workspace);
                rig.mark(1);

                rig.press('X');
                assert_eq!(rig.app.mode, missing_plain(1));

                for other in ['k', 'd', 'x'] {
                    rig.app.mode = missing_plain(1);
                    rig.press(other);
                    assert_eq!(rig.app.mode, Mode::Browse, "{other}");
                    assert!(rig.recorded());
                }

                rig.press('X');
                rig.press('y');

                assert!(!rig.recorded());
                assert_eq!(rig.sink.saved().len(), 1);
                // The existing completion: no extra notice.
                assert!(rig.app.notices.is_empty());
                assert_eq!(workspaces.calls(), []);
                assert_eq!(rig.signals.calls(), []);
            }
        }

        #[test]
        fn an_available_project_keeps_the_existing_delete_questions() {
            let mut rig = Rig::new(&[API]);
            rig.with_session(SessionStatus::Exited, None);

            rig.press('X');

            assert_eq!(
                rig.app.mode,
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) })
            );
        }
    }

    // ---- the same results for both session tools (012, US2, SC-004) ----

    mod both_tools {
        use super::new_session::{Rig as FormRig, limit_text, limit_text_for};
        use super::stop::Rig as StopRig;
        use super::*;

        use crate::adapters::AgentTool;
        use crate::process::GroupSignal;
        use crate::session_host::fake::{HostCall, listing};
        use crate::ui::testing::{
            adapter_with_readiness, put_screen, scripted_adapter, session_of,
        };

        /// A session tool as the unit rigs see it: its id, the adapter fake that stands for it, the
        /// screen its fake reads as the end state of a live session, and the status that shows.
        struct UnderTest {
            id: ToolId,
            display: &'static str,
            adapter: fn(ToolId) -> &'static dyn AgentTool,
            screen: &'static str,
            settled: SessionStatus,
        }

        /// Claude Code is scripted to Idle; Antigravity has readiness and no detection, so a live
        /// session shows Working.
        const TOOLS: [UnderTest; 2] = [
            UnderTest {
                id: ToolId::ClaudeCode,
                display: "Claude Code",
                adapter: scripted_adapter,
                screen: "idle",
                settled: SessionStatus::Idle,
            },
            UnderTest {
                id: ToolId::Antigravity,
                display: "Antigravity",
                adapter: adapter_with_readiness,
                screen: "ready",
                settled: SessionStatus::Working,
            },
        ];

        fn sessions_of(tool: &UnderTest, rows: &[(u64, u64, &str, SessionStatus)]) -> SessionList {
            rows.iter().fold(
                SessionList::default(),
                |list, &(id, project, name, status)| {
                    list.with_added(session_of(tool.id, id, project, name, status))
                },
            )
        }

        /// The stop rig of the stop and delete tests (`one` and `two` Working, `old` Exited), with
        /// every session run by `tool`.
        fn stop_rig(tool: &UnderTest) -> StopRig {
            let mut rig = StopRig::new();
            rig.app.sessions = sessions_of(
                tool,
                &[
                    (1, 1, "one", SessionStatus::Working),
                    (2, 1, "two", SessionStatus::Working),
                    (3, 1, "old", SessionStatus::Exited),
                ],
            );
            rig.services.adapter = tool.adapter;
            rig
        }

        /// `S` then `y` on the selected row, then the tick that schedules the first poll.
        fn stop_selected(rig: &mut StopRig) {
            rig.press(KeyCode::Char('S'));
            rig.press(KeyCode::Char('y'));
            if rig.app.next_poll.is_none() {
                rig.tick(rig.timer.now());
            }
        }

        fn handle(id: u64) -> Handle {
            Handle::of(SessionId(id))
        }

        #[test]
        fn stop_hangs_up_the_agent_and_marks_exited_once_it_ends() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                stop_selected(&mut rig);
                assert_eq!(
                    rig.signals.calls(),
                    [(101, GroupSignal::Hangup)],
                    "{}",
                    tool.display
                );
                assert_eq!(rig.status(1), SessionStatus::Working, "{}", tool.display);

                rig.host.script_liveness([listing(&[(2, 102, false)])]);
                rig.tick(ms(1000));

                assert!(rig.app.stopping.is_empty(), "{}", tool.display);
                assert_eq!(rig.status(1), SessionStatus::Exited, "{}", tool.display);
                assert_eq!(rig.status(2), SessionStatus::Working, "{}", tool.display);
                assert_eq!(rig.sink.saved().len(), 1, "{}", tool.display);
                assert!(rig.app.notices.is_empty(), "{}", tool.display);
            }
        }

        #[test]
        fn delete_removes_an_exited_session_and_a_running_one_after_its_agent_ends() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                rig.host.script_liveness([listing(&[(3, 103, true)])]);
                rig.select(3);
                rig.press(KeyCode::Char('X'));
                rig.press(KeyCode::Char('y'));
                if rig.app.next_poll.is_none() {
                    rig.tick(rig.timer.now());
                }
                assert!(
                    rig.app.sessions.get(SessionId(3)).is_none(),
                    "{}",
                    tool.display
                );
                assert_eq!(
                    rig.host.calls(),
                    [HostCall::Liveness, HostCall::Remove(handle(3))],
                    "{}",
                    tool.display
                );

                let mut rig = stop_rig(tool);
                rig.press(KeyCode::Char('X'));
                rig.press(KeyCode::Char('y'));
                if rig.app.next_poll.is_none() {
                    rig.tick(rig.timer.now());
                }
                assert_eq!(
                    rig.signals.calls(),
                    [(101, GroupSignal::Hangup)],
                    "{}",
                    tool.display
                );
                rig.host.script_liveness([listing(&[(2, 102, false)])]);
                rig.tick(ms(1000));
                assert!(
                    rig.app.sessions.get(SessionId(1)).is_none(),
                    "{}",
                    tool.display
                );
                assert!(
                    rig.app.sessions.get(SessionId(2)).is_some(),
                    "{}",
                    tool.display
                );
            }
        }

        #[test]
        fn enter_attaches_a_live_row_and_detaching_changes_nothing() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                rig.press(KeyCode::Enter);
                assert_eq!(
                    rig.app.effect,
                    Some(Effect::Attach(SessionId(1))),
                    "{}",
                    tool.display
                );
                rig.app.effect = None;

                rig.app.after_attach(
                    SessionId(1),
                    listing(&[(1, 101, false)]),
                    true,
                    &mut rig.services,
                );

                assert_eq!(rig.status(1), SessionStatus::Working, "{}", tool.display);
                assert!(rig.app.notices.is_empty(), "{}", tool.display);
                assert!(rig.sink.saved().is_empty(), "{}", tool.display);
                assert_eq!(
                    rig.app.selected,
                    Some(Selected::Session(SessionId(1))),
                    "{}",
                    tool.display
                );
            }
        }

        #[test]
        fn an_agent_that_ended_while_attached_is_exited_with_one_write_and_one_notice() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                rig.app
                    .after_attach(SessionId(1), listing(&[]), true, &mut rig.services);
                assert_eq!(rig.status(1), SessionStatus::Exited, "{}", tool.display);
                assert_eq!(rig.sink.saved().len(), 1, "{}", tool.display);
                assert_eq!(rig.app.notices.len(), 1, "{}", tool.display);
            }
        }

        #[test]
        fn enter_on_an_exited_row_opens_its_output_once() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                rig.select(3);
                rig.press(KeyCode::Enter);
                assert!(
                    matches!(rig.app.mode, Mode::FinalOutput(_)),
                    "{}: {:?}",
                    tool.display,
                    rig.app.mode
                );
                assert_eq!(rig.app.effect, None, "{}", tool.display);
                assert_eq!(
                    rig.host.calls(),
                    [HostCall::FinalOutput(handle(3))],
                    "{}",
                    tool.display
                );
            }
        }

        #[test]
        fn a_live_session_settles_where_its_tool_says() {
            for tool in &TOOLS {
                let mut rig = stop_rig(tool);
                put_screen(&rig.host, 1, tool.screen);
                for step in 1..=6 {
                    rig.host
                        .script_liveness([listing(&[(1, 101, false), (2, 102, false)])]);
                    rig.tick(ms(500 * step));
                }
                assert_eq!(rig.status(1), tool.settled, "{}", tool.display);
                // Nothing Antigravity shows is ever Waiting or Idle.
                if tool.id == ToolId::Antigravity {
                    assert!(rig.app.observations[&SessionId(1)].low_confidence);
                }
            }
        }

        /// A form rig with both tools installed and `rows` seeded.
        fn form_rig(rows: &[UnderTestRow]) -> FormRig {
            let mut rig = FormRig::new();
            rig.install("agy");
            rig.app.sessions =
                rows.iter()
                    .fold(SessionList::default(), |list, &(tool, id, name, status)| {
                        list.with_added(session_of(TOOLS[tool].id, id, 1, name, status))
                    });
            rig
        }

        /// `(index in TOOLS, id, name, status)`.
        type UnderTestRow<'a> = (usize, u64, &'a str, SessionStatus);

        #[test]
        fn both_tools_count_toward_limit() {
            // Two Claude Code sessions and one Antigravity session against a limit of 3.
            let mut rig = form_rig(&[
                (0, 1, "s1", SessionStatus::Working),
                (0, 2, "s2", SessionStatus::Working),
                (1, 3, "s3", SessionStatus::Working),
            ]);
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("3").unwrap();
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text_for(3, 3));

            // Raised to 4 the same sessions leave room.
            rig.app.notices.clear();
            rig.app.settings.session_limit = crate::settings::SessionLimit::parse("4").unwrap();
            rig.press(KeyCode::Char('n'));
            assert!(matches!(rig.app.mode, Mode::NewSession(_)));
        }

        #[test]
        fn the_limit_counts_live_sessions_of_both_tools_together() {
            let mut live: Vec<UnderTestRow> = (1..=10)
                .map(|id| (usize::from(id % 2 == 0), id, "s", SessionStatus::Working))
                .collect();
            let mut rig = form_rig(&live);
            rig.press(KeyCode::Char('n'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.notice_text(), limit_text(10));

            // The tenth is Exited: it does not count, whichever tool ran it.
            for tool in 0..2 {
                live[9] = (tool, 10, "s", SessionStatus::Exited);
                let mut rig = form_rig(&live);
                rig.press(KeyCode::Char('n'));
                assert!(matches!(rig.app.mode, Mode::NewSession(_)), "{tool}");
            }
        }

        #[test]
        fn names_are_unique_across_tools_ignoring_case() {
            for (existing, first) in TOOLS.iter().enumerate() {
                for chosen in &TOOLS {
                    let mut rig = form_rig(&[(existing, 1, "Fix-Login", SessionStatus::Working)]);
                    rig.open_form();
                    for _ in 0..4 {
                        if rig.form().chosen_tool().map(|c| c.id) == Some(chosen.id) {
                            break;
                        }
                        rig.press(KeyCode::BackTab);
                        rig.press(KeyCode::Right);
                        rig.press(KeyCode::Tab);
                    }
                    assert_eq!(rig.form().chosen_tool().map(|c| c.id), Some(chosen.id));
                    for _ in 0..9 {
                        rig.press(KeyCode::Backspace);
                    }
                    rig.type_text("fix-login");
                    rig.press(KeyCode::Enter);
                    assert_eq!(
                        rig.form().errors,
                        [
                            "\"Fix-Login\" already exists in this project (names ignore letter case)."
                        ],
                        "{} after {}",
                        chosen.display,
                        first.display
                    );
                    assert!(rig.host.calls().is_empty());
                }
            }
        }

        #[test]
        fn a_session_of_each_tool_in_one_project_is_independent() {
            let mut rig = StopRig::new();
            rig.app.sessions = SessionList::default()
                .with_added(session_of(
                    ToolId::ClaudeCode,
                    1,
                    1,
                    "one",
                    SessionStatus::Working,
                ))
                .with_added(session_of(
                    ToolId::Antigravity,
                    2,
                    1,
                    "two",
                    SessionStatus::Working,
                ));
            rig.services.adapter = |tool| match tool {
                ToolId::ClaudeCode => scripted_adapter(tool),
                ToolId::Antigravity => adapter_with_readiness(tool),
            };
            rig.select(2);
            stop_selected(&mut rig);
            rig.host.script_liveness([listing(&[(1, 101, false)])]);
            rig.tick(ms(1000));

            assert_eq!(rig.status(2), SessionStatus::Exited);
            assert_eq!(rig.status(1), SessionStatus::Working);
            assert_eq!(rig.signals.calls(), [(102, GroupSignal::Hangup)]);
        }
    }

    /// Mouse presses on the list, matched to what the last draw put on screen.
    mod click {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::{ScriptedHost, listing, listing_named};
        use crate::ui::mouse::DOUBLE_CLICK;
        use crate::ui::testing::{FakeTimer, services_full, sessions, unassigned_rows};
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        const WIDTH: u16 = 80;
        const HEIGHT: u16 = 20;

        struct Rig {
            app: App,
            services: Services,
            sink: MemorySink,
            timer: FakeTimer,
            terminal: Terminal<TestBackend>,
        }

        impl Rig {
            /// Project `/work/api`: `one` and `two` Working, `old` Exited. Frame rows: 0 is the
            /// header, 1 to 3 are the sessions.
            fn new() -> Self {
                Self::over(MemorySink::default(), &["/work/api"])
            }

            fn over(sink: MemorySink, paths: &[&str]) -> Self {
                let timer = FakeTimer::default();
                let services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    ScriptedHost::new(),
                    RecordingSignals::new(),
                    timer.clone(),
                );
                let mut app = app_over(paths);
                app.sessions = sessions(&[
                    (1, 1, "one", SessionStatus::Working),
                    (2, 1, "two", SessionStatus::Working),
                    (3, 1, "old", SessionStatus::Exited),
                ]);
                Self {
                    app,
                    services,
                    sink,
                    timer,
                    terminal: Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap(),
                }
            }

            /// The run loop draws after every event, so the hit geometry is the last frame.
            fn draw(&mut self) {
                let (app, services) = (&mut self.app, &self.services);
                self.terminal
                    .draw(|frame| {
                        let _ = render::render(frame, app, services);
                    })
                    .unwrap();
            }

            fn mouse(&mut self, kind: MouseEventKind, row: u16, modifiers: KeyModifiers) {
                self.draw();
                self.app.handle_event(
                    &Event::Mouse(MouseEvent {
                        kind,
                        column: 3,
                        row,
                        modifiers,
                    }),
                    &mut self.services,
                );
            }

            fn press(&mut self, row: u16) {
                self.mouse(
                    MouseEventKind::Down(MouseButton::Left),
                    row,
                    KeyModifiers::NONE,
                );
            }

            fn key(&mut self, code: KeyCode) {
                self.draw();
                self.app
                    .handle_event(&super::key(code, KeyModifiers::NONE), &mut self.services);
            }

            fn advance(&self, by: Duration) {
                self.timer.advance(by);
            }

            fn selected(&self) -> Option<Selected> {
                self.app.selected.clone()
            }

            fn folded(&self) -> bool {
                self.app.projects.projects[0].folded
            }
        }

        fn session_row(id: u64) -> Option<Selected> {
            Some(Selected::Session(SessionId(id)))
        }

        #[test]
        fn left_press_on_a_session_row_selects_it_and_nothing_else() {
            let mut rig = Rig::new();
            rig.draw();
            let (projects, sessions) = (rig.app.projects.clone(), rig.app.sessions.clone());

            rig.press(2);

            assert_eq!(rig.selected(), session_row(2));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert_eq!(rig.app.projects, projects);
            assert_eq!(rig.app.sessions, sessions);
            assert_eq!(rig.app.offset, 0);
            assert_eq!(rig.app.effect, None);
            assert!(rig.app.notices.is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn modifiers_do_not_change_a_press() {
            for modifiers in [
                KeyModifiers::SHIFT,
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
                KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT,
            ] {
                let mut rig = Rig::new();
                rig.mouse(MouseEventKind::Down(MouseButton::Left), 2, modifiers);
                assert_eq!(rig.selected(), session_row(2), "{modifiers:?}");
                assert_eq!(rig.app.effect, None, "{modifiers:?}");
            }
        }

        #[test]
        fn left_press_on_a_header_selects_and_toggles_fold() {
            let mut rig = Rig::new();
            rig.press(2);

            rig.press(0);
            assert_eq!(rig.selected(), Some(Selected::Project(ProjectId(1))));
            assert!(rig.folded());
            assert_eq!(rig.sink.saved().len(), 1);

            // Past the double-click window, so this is a single click again.
            rig.advance(DOUBLE_CLICK + Duration::from_millis(1));
            rig.press(0);
            assert!(!rig.folded());
            assert_eq!(rig.sink.saved().len(), 2);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn header_press_on_a_missing_project_folds() {
            let mut rig = Rig::new();
            rig.app.missing.insert(ProjectId(1));

            rig.press(0);

            assert!(rig.folded());
            assert_eq!(rig.selected(), Some(Selected::Project(ProjectId(1))));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn header_press_save_failure_keeps_fold_and_raises_notice() {
            let sink = MemorySink::failing(false, "No space left on device (os error 28)");
            let mut rig = Rig::over(sink, &["/work/api"]);

            rig.press(0);

            assert!(!rig.folded());
            assert_eq!(
                rig.app.notices,
                [Notice::save_failed(
                    &location(),
                    &io::Error::other("No space left on device (os error 28)")
                )]
            );
        }

        #[test]
        fn presses_outside_rows_do_nothing() {
            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("host-a", 100, false)]);
            rig.app.notices.push(Notice::project_missing("api", "/p"));
            rig.app.observations.insert(
                SessionId(1),
                crate::status::Observation {
                    hash: Some(1),
                    preview: Preview {
                        tail: vec!["one".to_string(), "two".to_string()],
                        question: None,
                    },
                    ..Default::default()
                },
            );
            rig.app.selected = session_row(1);
            rig.draw();
            let drawn = rig.app.drawn.clone();
            let preview = drawn
                .lines
                .iter()
                .position(|line| *line == mouse::DrawnLine::Preview)
                .map(|index| drawn.top + index as u16)
                .expect("a preview line is drawn");
            let unassigned_header = drawn
                .lines
                .iter()
                .position(|line| *line == mouse::DrawnLine::Row(ListRow::UnassignedHeader))
                .map(|index| drawn.top + index as u16)
                .expect("the Unassigned header is drawn");
            let below_rows = drawn.top + drawn.lines.len() as u16;
            let notice_row = drawn.top + drawn.height;
            let summary_row = HEIGHT - 1;
            assert!(below_rows < drawn.top + drawn.height, "blank space exists");

            let before = rig.app.clone();
            for row in [
                preview,
                unassigned_header,
                below_rows,
                notice_row,
                summary_row,
            ] {
                rig.press(row);
                assert_eq!(rig.app.selected, before.selected, "row {row}");
                assert_eq!(rig.app.notices, before.notices, "row {row}");
                assert_eq!(rig.app.projects, before.projects, "row {row}");
                assert_eq!(rig.app.effect, None, "row {row}");
                assert_eq!(rig.app.click, None, "row {row}");
            }
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn an_acting_press_dismisses_next_key_notices() {
            let mut rig = Rig::new();
            rig.app.notices.push(Notice::project_missing("api", "/p"));
            rig.press(2);
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn pair_within_500_ms_attaches() {
            let mut rig = Rig::new();
            rig.press(2);
            assert_eq!(rig.app.effect, None);
            rig.advance(Duration::from_millis(120));

            rig.press(2);

            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(2))));
            assert_eq!(rig.app.click, None);
        }

        #[test]
        fn pair_at_500_ms_attaches_501_does_not() {
            let mut rig = Rig::new();
            rig.press(2);
            rig.advance(Duration::from_millis(500));
            rig.press(2);
            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(2))));

            let mut rig = Rig::new();
            rig.press(2);
            rig.advance(Duration::from_millis(501));
            rig.press(2);
            assert_eq!(rig.app.effect, None);
            // The late press starts a new pair.
            rig.advance(Duration::from_millis(10));
            rig.press(2);
            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(2))));
        }

        #[test]
        fn press_on_other_row_between_breaks_the_pair() {
            let mut rig = Rig::new();
            rig.press(1);
            rig.press(2);
            rig.press(1);
            assert_eq!(rig.app.effect, None);
            assert_eq!(rig.selected(), session_row(1));
        }

        #[test]
        fn key_between_breaks_the_pair() {
            let mut rig = Rig::new();
            rig.press(2);
            rig.key(KeyCode::Esc);
            rig.press(2);
            assert_eq!(rig.app.effect, None);
        }

        #[test]
        fn resize_between_breaks_the_pair() {
            let mut rig = Rig::new();
            rig.press(2);
            rig.app
                .handle_event(&Event::Resize(WIDTH, HEIGHT), &mut rig.services);
            rig.press(2);
            assert_eq!(rig.app.effect, None);
        }

        #[test]
        fn third_press_is_a_single_click() {
            let mut rig = Rig::new();
            rig.press(2);
            rig.press(2);
            assert_eq!(rig.app.effect.take(), Some(Effect::Attach(SessionId(2))));

            rig.press(2);

            assert_eq!(rig.app.effect, None);
            assert!(rig.app.click.is_some());
        }

        #[test]
        fn pair_on_a_header_toggles_once() {
            let mut rig = Rig::new();
            rig.press(0);
            rig.press(0);
            assert!(rig.folded());
            assert_eq!(rig.sink.saved().len(), 1);
            assert_eq!(rig.app.effect, None);
            assert_eq!(rig.app.click, None);
        }

        #[test]
        fn pair_on_ended_session_opens_final_output() {
            let mut rig = Rig::new();
            rig.press(3);
            rig.press(3);
            assert!(matches!(rig.app.mode, Mode::FinalOutput(_)));
            assert_eq!(rig.app.effect, None);
        }

        #[test]
        fn pair_on_stopping_session_shows_stopping_notice() {
            let mut rig = Rig::new();
            rig.app
                .stopping
                .insert(SessionId(2), stopping(2, Duration::from_secs(60)));
            rig.press(2);
            rig.press(2);
            assert_eq!(rig.app.effect, None);
            assert_eq!(rig.app.notices, [Notice::session_stopping("two")]);
        }

        #[test]
        fn pair_on_unassigned_row_attaches_like_enter() {
            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("host-a", 100, false)]);
            // Rows: header, three sessions, the Unassigned header, its row.
            rig.press(5);
            assert_eq!(
                rig.selected(),
                Some(Selected::Unassigned(Handle::listed("host-a")))
            );
            rig.press(5);
            assert_eq!(
                rig.app.effect,
                Some(Effect::AttachUnassigned(Handle::listed("host-a")))
            );
        }

        #[test]
        fn pair_survives_a_redraw_that_moves_the_row() {
            let mut rig = Rig::over(MemorySink::default(), &["/work/api", "/work/web"]);
            rig.app.sessions = sessions(&[
                (1, 1, "one", SessionStatus::Working),
                (2, 2, "two", SessionStatus::Working),
            ]);
            // Rows: header 1, `one`, header 2, `two`.
            rig.press(3);
            assert_eq!(rig.selected(), session_row(2));
            rig.app.sessions = rig.app.sessions.with_added(crate::ui::testing::session(
                3,
                1,
                "three",
                SessionStatus::Idle,
            ));

            // `two` is now on row 4.
            rig.press(4);

            assert_eq!(rig.app.effect, Some(Effect::Attach(SessionId(2))));
        }

        #[test]
        fn attach_clears_the_pending_click() {
            let mut rig = Rig::new();
            rig.press(2);
            assert!(rig.app.click.is_some());
            rig.app.after_attach(
                SessionId(2),
                listing(&[(2, 7, false)]),
                true,
                &mut rig.services,
            );
            assert_eq!(rig.app.click, None);
            rig.press(2);
            assert_eq!(rig.app.effect, None);

            let mut rig = Rig::new();
            rig.app.unassigned = unassigned_rows(&[("host-a", 100, false)]);
            rig.press(5);
            assert!(rig.app.click.is_some());
            rig.app.after_attach_unassigned(
                &Handle::listed("host-a"),
                &listing_named(&[("host-a", 100, false, None)]),
                true,
                &rig.services,
            );
            assert_eq!(rig.app.click, None);
            rig.press(5);
            assert_eq!(rig.app.effect, None);
        }
    }

    /// Wheel notches on a list longer than the screen, matched to the last draw.
    mod wheel {
        use super::*;

        use crate::ui::testing::{services, sessions};
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};

        const WIDTH: u16 = 80;
        const HEIGHT: u16 = 10;

        struct Rig {
            app: App,
            services: Services,
            terminal: Terminal<TestBackend>,
        }

        impl Rig {
            /// One project `/work/api` with `count` Working sessions: `count + 1` display rows.
            fn with_sessions(count: u64) -> Self {
                let names: Vec<String> = (1..=count).map(|id| format!("s{id}")).collect();
                let rows: Vec<(u64, u64, &str, SessionStatus)> = (1..=count)
                    .zip(&names)
                    .map(|(id, name)| (id, 1, name.as_str(), SessionStatus::Working))
                    .collect();
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&rows);
                let mut rig = Self {
                    app,
                    services: services(),
                    terminal: Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap(),
                };
                rig.draw();
                rig
            }

            fn draw(&mut self) {
                let (app, services) = (&mut self.app, &self.services);
                self.terminal
                    .draw(|frame| {
                        let _ = render::render(frame, app, services);
                    })
                    .unwrap();
            }

            /// One notch, handled without a draw in between; the pointer is on the last row, over
            /// the key summary (A-MS4).
            fn notch_undrawn(&mut self, down: bool) {
                let kind = if down {
                    MouseEventKind::ScrollDown
                } else {
                    MouseEventKind::ScrollUp
                };
                self.app.handle_event(
                    &Event::Mouse(MouseEvent {
                        kind,
                        column: 70,
                        row: HEIGHT - 1,
                        modifiers: KeyModifiers::NONE,
                    }),
                    &mut self.services,
                );
            }

            /// The run loop draws after every event.
            fn notch(&mut self, down: bool) {
                self.notch_undrawn(down);
                self.draw();
            }

            fn key(&mut self, c: char) {
                self.app.handle_event(&char_key(c), &mut self.services);
                self.draw();
            }

            fn window(&self) -> usize {
                usize::from(self.app.drawn.height)
            }

            fn selected_index(&self) -> usize {
                let selected = self.app.selected.as_ref();
                self.app
                    .display_rows()
                    .iter()
                    .position(|row| row.selection().as_ref() == selected)
                    .expect("the selection is a listed row")
            }

            fn assert_selection_in_view(&self, context: &str) {
                let index = self.selected_index();
                let (offset, window) = (self.app.offset, self.window());
                assert!(
                    (offset..offset + window).contains(&index),
                    "{context}: row {index} outside [{offset}, {})",
                    offset + window
                );
            }
        }

        #[test]
        fn wheel_scrolls_three_rows_and_moves_selection_into_view() {
            let mut rig = Rig::with_sessions(25);
            let window = rig.window();
            assert!(window > 3 && window < 26, "a list that does not fit");
            assert_eq!(rig.app.offset, 0);
            assert_eq!(rig.selected_index(), 0);

            rig.notch(true);
            assert_eq!(rig.app.offset, 3);
            assert_eq!(rig.selected_index(), 3, "the first row now in view");
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(3))));

            rig.notch(true);
            assert_eq!(rig.app.offset, 6);
            assert_eq!(rig.selected_index(), 6);

            for _ in 0..10 {
                rig.notch(true);
            }
            assert_eq!(rig.app.offset, 26 - window, "stops at the last row");
            assert_eq!(
                rig.selected_index(),
                26 - window,
                "the selection follows the window to its first row"
            );

            rig.notch(false);
            assert_eq!(rig.app.offset, 26 - window - 3);
            assert_eq!(
                rig.selected_index(),
                26 - window,
                "still in view, so not moved"
            );

            for _ in 0..12 {
                rig.notch(false);
            }
            assert_eq!(rig.app.offset, 0, "stops at the first row");
            assert_eq!(rig.selected_index(), window - 1);
            rig.assert_selection_in_view("after the last notch");
        }

        #[test]
        fn a_selection_that_stays_in_view_is_not_moved() {
            let mut rig = Rig::with_sessions(25);
            rig.app.selected = Some(Selected::Session(SessionId(5)));
            rig.draw();
            rig.notch(true);
            assert_eq!(rig.app.offset, 3);
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(5))));
        }

        #[test]
        fn wheel_on_a_list_that_fits_does_nothing() {
            let mut rig = Rig::with_sessions(3);
            rig.app.notices.push(Notice::project_missing("api", "/p"));
            rig.draw();
            let before = rig.app.clone();

            rig.notch(true);
            rig.notch(false);

            assert_eq!(rig.app, before);
        }

        #[test]
        fn wheel_then_j_moves_one_row() {
            let mut rig = Rig::with_sessions(25);
            rig.notch(true);
            let from = rig.selected_index();

            rig.key('j');

            assert_eq!(rig.selected_index(), from + 1);
            rig.assert_selection_in_view("after j");
        }

        #[test]
        fn a_burst_of_notches_equals_the_same_notches_one_at_a_time() {
            let script = [
                true, true, true, true, false, true, true, true, false, false, true, true, true,
                true, true, true, true, false,
            ];
            let mut burst = Rig::with_sessions(25);
            for down in script {
                burst.notch_undrawn(down);
            }
            burst.draw();

            let mut single = Rig::with_sessions(25);
            for down in script {
                single.notch(down);
            }

            assert_eq!(burst.app.offset, single.app.offset);
            assert_eq!(burst.app.selected, single.app.selected);
            burst.assert_selection_in_view("burst");
        }

        #[test]
        fn a_notch_that_scrolls_dismisses_notices_and_one_that_does_nothing_does_not() {
            let mut rig = Rig::with_sessions(25);
            rig.app.notices.push(Notice::project_missing("api", "/p"));
            rig.notch(false);
            assert_eq!(rig.app.notices.len(), 1, "already at the first row");

            rig.notch(true);
            assert!(rig.app.notices.is_empty(), "the notch scrolled");
        }

        #[test]
        fn a_notch_keeps_the_pending_click() {
            let mut rig = Rig::with_sessions(25);
            let pair = mouse::ClickPair {
                target: Selected::Session(SessionId(1)),
                at: Duration::ZERO,
            };
            rig.app.click = Some(pair.clone());
            rig.notch(true);
            assert_eq!(rig.app.click, Some(pair));
        }
    }

    /// The Mouse item of Settings in force on the list (contracts/settings-screen.md §3).
    mod mouse_setting {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::ScriptedHost;
        use crate::ui::testing::{
            FakeTimer, RecordingScreen, ScriptedEvents, Step, services_full, sessions,
        };
        use ratatui::backend::TestBackend;
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        const WIDTH: u16 = 60;
        const HEIGHT: u16 = 8;

        struct Rig {
            app: App,
            services: Services,
            host: ScriptedHost,
        }

        impl Rig {
            /// Project `/work/api` with 12 Working sessions, the first selected: a list that does
            /// not fit in the 8 rows. Frame row 0 is the header, row 1 the first session.
            fn new() -> Self {
                let host = ScriptedHost::new();
                let services = services_full(
                    MemorySink::default(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    RecordingSignals::new(),
                    FakeTimer::default(),
                );
                let names: Vec<String> = (1..=12).map(|id| format!("s{id}")).collect();
                let rows: Vec<(u64, u64, &str, SessionStatus)> = (1..=12)
                    .zip(&names)
                    .map(|(id, name)| (id, 1, name.as_str(), SessionStatus::Working))
                    .collect();
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&rows);
                app.selected = Some(Selected::Session(SessionId(1)));
                Self {
                    app,
                    services,
                    host,
                }
            }

            /// Runs `steps` and then `q`; returns the screen's log.
            fn run(&mut self, steps: Vec<Step>) -> RecordingScreen {
                let screen = RecordingScreen::over(&self.host);
                let quit = Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE));
                let mut events =
                    ScriptedEvents::new(&FakeTimer::default(), steps.into_iter().chain([quit]));
                let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
                run_with_screen(
                    &mut self.app,
                    &mut self.services,
                    &mut events,
                    &mut terminal,
                    &screen,
                )
                .unwrap();
                screen
            }
        }

        fn plain(code: KeyCode) -> Step {
            Step::Event(key(code, KeyModifiers::NONE))
        }

        fn mouse(kind: MouseEventKind, row: u16) -> Step {
            Step::Event(Event::Mouse(MouseEvent {
                kind,
                column: 3,
                row,
                modifiers: KeyModifiers::NONE,
            }))
        }

        fn click(row: u16) -> Step {
            mouse(MouseEventKind::Down(MouseButton::Left), row)
        }

        fn notch() -> Step {
            mouse(MouseEventKind::ScrollDown, 3)
        }

        fn mouse_steps(screen: &RecordingScreen) -> Vec<String> {
            screen
                .calls()
                .into_iter()
                .map(|call| call.split(" after ").next().unwrap().to_string())
                .filter(|step| step.starts_with("mouse "))
                .collect()
        }

        /// Settings, Down to Mouse, Enter, then `extra`, then Esc.
        fn toggle_then_leave(extra: &[KeyCode]) -> Vec<Step> {
            [KeyCode::Char('s'), KeyCode::Down, KeyCode::Enter]
                .iter()
                .chain(extra)
                .chain([&KeyCode::Esc])
                .map(|code| plain(*code))
                .collect()
        }

        #[test]
        fn mouse_off_in_settings_stops_reports_and_the_mouse_does_nothing() {
            let mut rig = Rig::new();
            let mut steps = toggle_then_leave(&[]);
            steps.extend([click(3), notch()]);

            let screen = rig.run(steps);

            assert!(!rig.app.settings.mouse_enabled);
            // The list asks once; from the toggle on every draw releases (US3-3).
            let mouse = mouse_steps(&screen);
            assert_eq!(mouse.first().map(String::as_str), Some("mouse on"));
            assert!(
                mouse[1..].iter().all(|step| step == "mouse off"),
                "{mouse:?}"
            );
            // The press and the notch changed nothing (US3-4).
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.app.offset, 0);
            assert_eq!(rig.app.click, None);
        }

        #[test]
        fn mouse_on_again_makes_the_mouse_work_from_the_next_draw() {
            let mut rig = Rig::new();
            let mut steps = toggle_then_leave(&[KeyCode::Enter]);
            steps.extend([click(3), notch()]);

            let screen = rig.run(steps);

            assert!(rig.app.settings.mouse_enabled);
            let mouse = mouse_steps(&screen);
            assert_eq!(mouse.last().map(String::as_str), Some("mouse on"));
            assert_eq!(mouse.iter().filter(|s| *s == "mouse off").count(), 4);
            // Row 3 is the third session, and the notch scrolled the list (US3-5).
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(3))));
            assert_eq!(rig.app.offset, 3);
        }

        #[test]
        fn the_off_value_is_honored_at_the_first_draw() {
            let mut rig = Rig::new();
            rig.app.settings.mouse_enabled = false;

            let screen = rig.run(vec![click(3), notch()]);

            let mouse = mouse_steps(&screen);
            assert!(mouse.iter().all(|step| step == "mouse off"), "{mouse:?}");
            assert_eq!(rig.app.selected, Some(Selected::Session(SessionId(1))));
            assert_eq!(rig.app.offset, 0);
        }
    }

    /// The binding set decides every main-list key (FR-002, FR-017, SC-005): a remapped action acts
    /// on its new key and not on its old one. The default rows guard SC-008.
    mod rebinding {
        use super::new_session::Rig;
        use super::*;

        use crate::projects::ProjectId;
        use crate::session_host::fake::{HostCall, listing_named};
        use crate::sessions::SessionStatus;
        use crate::ui::testing::{
            FakeTimer, ScriptedEvents, Step, char_key, key_with, unassigned_rows,
        };
        use ratatui::backend::TestBackend;

        /// The key the remapped action moves to: free in the defaults.
        fn moved_key() -> Key {
            Key::parse("F6").unwrap()
        }

        fn press_key(rig: &mut Rig, key_pressed: Key) {
            let event = Event::Key(key_with(key_pressed.code, key_pressed.modifiers));
            rig.app.handle_event(&event, &mut rig.services);
        }

        /// A rig over `bindings` with three sessions of project 1 (`one`, `two` Working and
        /// `three` Waiting), and the row that makes `action` observable selected.
        fn prepared(action: Action, bindings: KeyBindings) -> Rig {
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            rig.seed(&[
                (1, "one", SessionStatus::Working),
                (2, "two", SessionStatus::Working),
                (3, "three", SessionStatus::Waiting),
            ]);
            rig.app.selected = Some(match action {
                Action::SelectUp => Selected::Session(SessionId(2)),
                Action::Fold | Action::AddProject | Action::Rename => {
                    Selected::Project(ProjectId(1))
                }
                _ => Selected::Session(SessionId(1)),
            });
            rig
        }

        /// Whether the manager did what `action` does.
        fn acted(action: Action, rig: &Rig) -> bool {
            match action {
                Action::SelectUp => rig.app.selected == Some(Selected::Session(SessionId(1))),
                Action::SelectDown => rig.app.selected == Some(Selected::Session(SessionId(2))),
                Action::NextWaiting => rig.app.selected == Some(Selected::Session(SessionId(3))),
                Action::Fold => rig.sink.saved().len() == 1,
                Action::AddProject | Action::Rename => matches!(rig.app.mode, Mode::Input(_)),
                Action::NewSession => matches!(rig.app.mode, Mode::NewSession(_)),
                Action::QuickPrompt => matches!(rig.app.mode, Mode::QuickPrompt(_)),
                Action::Attach => rig.app.effect.is_some(),
                Action::Stop => matches!(rig.app.mode, Mode::ConfirmStop(_)),
                Action::Remove => matches!(rig.app.mode, Mode::ConfirmDelete(_)),
                Action::Settings => matches!(rig.app.mode, Mode::Settings(_)),
                Action::Quit => rig.app.should_quit,
                Action::Help => matches!(rig.app.mode, Mode::Help(_)),
                Action::Detach => false,
            }
        }

        #[test]
        fn every_rebound_action_acts_on_new_key_not_old() {
            let defaults = KeyBindings::default();
            for action in Action::ALL {
                if !action.is_main_list() {
                    continue;
                }
                // The default keys act (SC-008).
                for held in defaults.keys_of(action).iter() {
                    let mut rig = prepared(action, defaults);
                    press_key(&mut rig, held);
                    assert!(acted(action, &rig), "{action:?} on its default {held:?}");
                }
                // After the remap, the new key acts and no old key does.
                let remapped = defaults.with(action, moved_key());
                let mut rig = prepared(action, remapped);
                press_key(&mut rig, moved_key());
                assert!(acted(action, &rig), "{action:?} on its new key");
                for held in defaults.keys_of(action).iter() {
                    let mut rig = prepared(action, remapped);
                    press_key(&mut rig, held);
                    assert!(!acted(action, &rig), "{action:?} on its old key {held:?}");
                }
            }
        }

        #[test]
        fn a_remapped_key_matches_in_every_encoding_the_capture_accepts() {
            // `Shift+x` arrives as `x` with Shift on a kitty terminal and as `X` on another.
            let remapped = KeyBindings::default().with(Action::Stop, Key::parse("Z").unwrap());
            for event in [
                key(KeyCode::Char('Z'), KeyModifiers::NONE),
                key(KeyCode::Char('Z'), KeyModifiers::SHIFT),
                key(KeyCode::Char('z'), KeyModifiers::SHIFT),
            ] {
                let mut rig = prepared(Action::Stop, remapped);
                rig.app.handle_event(&event, &mut rig.services);
                assert!(acted(Action::Stop, &rig), "{event:?}");
            }
            let mut rig = prepared(Action::Stop, remapped);
            rig.app
                .handle_event(&Event::Key(char_key('z')), &mut rig.services);
            assert!(!acted(Action::Stop, &rig));
        }

        /// Enter, then `q`: the loop attaches to the selected row and quits when it is back.
        fn attach_selected(rig: &mut Rig) {
            let mut events = ScriptedEvents::new(
                &FakeTimer::default(),
                vec![
                    Step::Event(key(KeyCode::Enter, KeyModifiers::NONE)),
                    Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE)),
                ],
            );
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
            run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut terminal,
                &crate::ui::terminal::NoScreen,
            )
            .unwrap();
            rig.app.should_quit = false;
        }

        /// The Detach key of every `Attach` call the host recorded, in order.
        fn attached_with(rig: &Rig) -> Vec<Key> {
            rig.host
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    HostCall::Attach { detach, .. } => Some(detach),
                    _ => None,
                })
                .collect()
        }

        #[test]
        fn attach_and_create_pass_the_current_detach_key() {
            let first = Key::parse("Ctrl+\\").unwrap();
            let second = Key::parse("F5").unwrap();
            let mut rig = Rig::new();

            // Defaults: the default Detach key.
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.host.create_requests()[0].detach, Key::default_detach());

            // A remapped Detach key is the one of the next create.
            rig.app.settings.key_bindings = KeyBindings::default().with(Action::Detach, first);
            rig.open_form();
            rig.press(KeyCode::Enter);
            assert_eq!(rig.host.create_requests()[1].detach, first);
            assert!(
                rig.host.create_requests()[1]
                    .hint
                    .starts_with("Ctrl+\\ Detach")
            );

            // The host lists every agent as running, so an attach ends with no notice to dismiss.
            rig.host.script_liveness([listing_named(&[
                ("oxherd-1", 7, false, None),
                ("oxherd-2", 8, false, None),
                ("scratch", 501, false, None),
            ])]);

            // The next attach to a session, an older one included, carries the current key; a
            // later remap is the key of the attach after it.
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            attach_selected(&mut rig);
            rig.app.settings.key_bindings = KeyBindings::default().with(Action::Detach, second);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            attach_selected(&mut rig);

            // An Unassigned row is attached to with the current key too.
            rig.app.unassigned = unassigned_rows(&[("scratch", 501, false)]);
            rig.app.selected = Some(Selected::Unassigned(Handle::listed("scratch")));
            attach_selected(&mut rig);

            assert_eq!(attached_with(&rig), [first, second, second]);
        }

        /// The overlay of `rig` drawn at 120 columns by 40 rows: every line of the content.
        fn overlay_rows(rig: &mut Rig) -> Vec<String> {
            let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut rig.app, &rig.services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..40)
                .map(|y| {
                    (0..120)
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect::<String>()
                })
                .collect()
        }

        /// The keys the overlay shows for `action`: the text before its name column.
        fn keys_shown(rows: &[String], action: Action) -> String {
            let marker = format!("  {}  ", action.row_name());
            rows.iter()
                .find_map(|row| {
                    let row = row.trim_start_matches('│');
                    row.find(&marker).map(|at| row[..at].trim().to_string())
                })
                .unwrap_or_else(|| panic!("no entry for {action:?}: {rows:#?}"))
        }

        #[test]
        fn every_help_entry_key_triggers_its_action() {
            // SC-002: for the defaults and for a remapped set, each key the overlay shows for a
            // main-list action does that action once the overlay is closed.
            let defaults = KeyBindings::default();
            let remapped = defaults
                .with(Action::Stop, Key::parse("x").unwrap())
                .with(Action::Attach, Key::parse("F6").unwrap())
                .with(Action::Fold, Key::parse("F8").unwrap())
                .with(Action::SelectUp, Key::parse("i").unwrap())
                .with(Action::Quit, Key::parse("Q").unwrap())
                .with(Action::Help, Key::parse("H").unwrap())
                .with(Action::Detach, Key::parse("Ctrl+\\").unwrap());
            for bindings in [defaults, remapped] {
                for action in Action::ALL {
                    let mut rig = prepared(action, bindings);
                    press_key(&mut rig, bindings.first_key(Action::Help));
                    assert!(matches!(rig.app.mode, Mode::Help(_)), "{action:?}");
                    let shown = keys_shown(&overlay_rows(&mut rig), action);
                    if !action.is_main_list() {
                        assert_eq!(shown, bindings.detach().describe());
                        continue;
                    }
                    assert_eq!(shown, bindings.keys_of(action).describe(), "{action:?}");
                    if action == Action::Help {
                        continue;
                    }
                    for text in shown.split(" / ") {
                        let held = Key::parse(text).unwrap();
                        let mut rig = prepared(action, bindings);
                        press_key(&mut rig, bindings.first_key(Action::Help));
                        rig.app.handle_event(
                            &Event::Key(key_with(KeyCode::Esc, KeyModifiers::NONE)),
                            &mut rig.services,
                        );
                        assert_eq!(rig.app.mode, Mode::Browse, "{action:?}");
                        press_key(&mut rig, held);
                        assert!(acted(action, &rig), "{action:?} on {text}");
                    }
                }
            }
        }

        #[test]
        fn help_key_opens_the_overlay_on_the_new_key_only() {
            // Help is bindable: the key in force opens the overlay and the press dismisses the
            // notices that go on the next key (KB-18); the old key does nothing.
            let defaults = KeyBindings::default();
            let remapped = defaults.with(Action::Help, Key::parse("H").unwrap());
            for (bindings, pressed, opens) in [
                (defaults, Key::parse("?").unwrap(), true),
                (remapped, Key::parse("H").unwrap(), true),
                (remapped, Key::parse("?").unwrap(), false),
            ] {
                let mut rig = prepared(Action::Help, bindings);
                let selected = rig.app.selected.clone();
                rig.app.notices.push(damaged_notice());

                press_key(&mut rig, pressed);

                assert!(rig.app.notices.is_empty(), "{pressed:?}");
                assert_eq!(matches!(rig.app.mode, Mode::Help(_)), opens, "{pressed:?}");
                assert_eq!(rig.app.selected, selected);
                assert!(!rig.app.should_quit);
                assert!(rig.app.effect.is_none());
                assert!(rig.sink.saved().is_empty());
                assert!(rig.host.calls().is_empty());
            }
        }
    }

    /// Every message and state that names a remappable key names the key in force, and the keys of
    /// forms, text inputs, confirmations, and Settings stay fixed (FR-012, SC-009). With the
    /// default bindings each text is the one of today (SC-008), which the exact-text tests above
    /// guard.
    mod key_texts {
        use super::new_session::Rig;
        use super::*;

        use crate::settings::SessionLimit;
        use crate::ui::keys::SummaryState;
        use crate::ui::testing::key_with;
        use crate::ui::{OutputContent, OutputTarget, OutputView};
        use ratatui::backend::TestBackend;

        fn key_of(text: &str) -> Key {
            Key::parse(text).unwrap()
        }

        /// Settings, New session, Attach, Delete, and Detach moved off their defaults.
        fn remapped() -> KeyBindings {
            KeyBindings::default()
                .with(Action::Settings, key_of("F6"))
                .with(Action::NewSession, key_of("F7"))
                .with(Action::Attach, key_of("F8"))
                .with(Action::Remove, key_of("F9"))
                .with(Action::Detach, key_of("F5"))
        }

        /// The former keys of the five remapped actions, as the texts write them.
        const OLD_KEYS: [&str; 5] = ["s", "n", "Enter", "X", "Ctrl+]"];

        fn location() -> StateLocation {
            StateLocation {
                dir: PathBuf::from("/s/oxherd"),
                state_file: PathBuf::from("/s/oxherd/state.json"),
                temp_file: PathBuf::from("/s/oxherd/state.json.tmp"),
                lock_file: PathBuf::from("/s/oxherd/lock"),
            }
        }

        fn remains() -> RemovalReport {
            RemovalReport {
                remaining: vec![Remaining::Folder {
                    path: PathBuf::from("/work/api-oxherd/fix"),
                    detail: "fatal: cannot remove".to_string(),
                }],
                ..RemovalReport::default()
            }
        }

        /// Whether `text` writes `key` as a word of its own, the way a message names a key.
        fn names_key(text: &str, key: &str) -> bool {
            text.split_whitespace()
                .map(|word| word.trim_matches(|c: char| ".,;:()\"".contains(c)))
                .any(|word| word == key)
        }

        fn drawn_text(app: &App, services: &Services) -> String {
            let mut terminal = Terminal::new(TestBackend::new(120, 12)).unwrap();
            let mut app = app.clone();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut app, services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..12)
                .map(|y| {
                    (0..120)
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        }

        fn press_key(rig: &mut Rig, code: KeyCode, modifiers: KeyModifiers) {
            let event = Event::Key(key_with(code, modifiers));
            rig.app.handle_event(&event, &mut rig.services);
        }

        #[test]
        fn limit_message_names_the_settings_key() {
            let bindings = KeyBindings::default().with(Action::Settings, key_of("F6"));
            assert_eq!(
                Notice::session_limit(5, 3, &bindings).lines,
                [
                    "Cannot create a session: 5 of 3 sessions are not Exited (limit 3). Nothing was created. Stop or delete a session, or raise the limit in Settings (press F6)."
                ]
            );
            assert_eq!(
                Notice::session_limit(5, 3, &KeyBindings::default()).lines,
                [
                    "Cannot create a session: 5 of 3 sessions are not Exited (limit 3). Nothing was created. Stop or delete a session, or raise the limit in Settings (press s)."
                ]
            );

            // The refusal of the New session key reads the set in force.
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = KeyBindings::default()
                .with(Action::Settings, key_of("F6"))
                .with(Action::NewSession, key_of("F7"));
            rig.app.settings.session_limit = SessionLimit::parse("1").unwrap();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            press_key(&mut rig, KeyCode::F(7), KeyModifiers::NONE);
            assert!(
                rig.notice_text().ends_with("Settings (press F6)."),
                "{}",
                rig.notice_text()
            );
        }

        #[test]
        fn no_tool_message_names_the_new_session_key() {
            let bindings = KeyBindings::default().with(Action::NewSession, key_of("F7"));
            assert_eq!(
                Notice::no_tool(
                    &["claude", "agy"],
                    &["Claude Code", "Antigravity"],
                    &bindings
                )
                .lines,
                [
                    "Cannot create a session: no supported agent tool is installed (looked for: claude, agy). Nothing was created. Install Claude Code or Antigravity, then press F7 again."
                ]
            );

            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            std::fs::remove_file(rig.claude()).unwrap();
            press_key(&mut rig, KeyCode::F(7), KeyModifiers::NONE);
            assert!(
                rig.notice_text().ends_with("then press F7 again."),
                "{}",
                rig.notice_text()
            );
        }

        #[test]
        fn ended_and_delete_failed_messages_name_the_delete_key() {
            let bindings = KeyBindings::default().with(Action::Remove, key_of("F9"));
            assert_eq!(
                Notice::session_ended("fix", &bindings).lines,
                ["The agent in \"fix\" ended. The session is now Exited; press F9 to delete it."]
            );
            assert_eq!(
                Notice::session_ended("fix", &KeyBindings::default()).lines,
                ["The agent in \"fix\" ended. The session is now Exited; press X to delete it."]
            );

            let failure = io::Error::other("No space left on device");
            let failed = Notice::delete_failed("old", &location(), &failure, &bindings);
            assert!(
                failed.lines[0].ends_with("/s/oxherd, then press F9 again."),
                "{:?}",
                failed.lines
            );
            let default_failed =
                Notice::delete_failed("old", &location(), &failure, &KeyBindings::default());
            assert!(
                default_failed.lines[0].ends_with("/s/oxherd, then press X again."),
                "{:?}",
                default_failed.lines
            );
        }

        #[test]
        fn workspace_auto_remains_names_the_delete_key() {
            let bindings = KeyBindings::default().with(Action::Remove, key_of("F9"));
            let notice = Notice::workspace_auto_remains("fix", &remains(), &bindings);
            assert_eq!(
                notice.lines,
                [
                    "The agent in \"fix\" ended before it changed anything, but its workspace could not be removed. Still on disk: folder /work/api-oxherd/fix. The session is Exited; press F9 to delete it.",
                    "fatal: cannot remove",
                ]
            );
            let default =
                Notice::workspace_auto_remains("fix", &remains(), &KeyBindings::default());
            assert!(default.lines[0].ends_with("press X to delete it."));
        }

        #[test]
        fn exited_message_names_attach_and_delete_keys() {
            let bindings = KeyBindings::default()
                .with(Action::Attach, key_of("F8"))
                .with(Action::Remove, key_of("F9"));
            assert_eq!(
                Notice::session_exited("fix", &bindings).lines,
                ["\"fix\" has exited; press F8 to view its last output, or F9 to delete it."]
            );
        }

        /// A rig whose app is in the mode opened by `open` under the default keys, then given
        /// `bindings`.
        fn rig_in(select: Selected, open: char, bindings: KeyBindings) -> Rig {
            let mut rig = Rig::new();
            // A project can be removed only while it has no session.
            if !matches!((&select, open), (Selected::Project(_), 'X')) {
                rig.seed(&[(1, "one", SessionStatus::Working)]);
            }
            rig.app.selected = Some(select);
            press_key(&mut rig, KeyCode::Char(open), KeyModifiers::NONE);
            rig.app.settings.key_bindings = bindings;
            rig
        }

        /// What a key press changed, apart from the bindings themselves.
        fn outcome(rig: &Rig) -> String {
            format!(
                "{:?}",
                (
                    &rig.app.mode,
                    // The texts of notices name the keys in force; what must match is that the
                    // same notices arose.
                    rig.app
                        .notices
                        .iter()
                        .map(|notice| (notice.kind, notice.lines.len()))
                        .collect::<Vec<_>>(),
                    &rig.app.sessions,
                    &rig.app.effect,
                    rig.app.should_quit,
                )
            )
        }

        #[test]
        fn remapped_keys_do_nothing_in_forms_inputs_confirmations() {
            // Every fixed key of those screens is bound to some action in `moved`; none of the
            // bindings may reach the screen (FR-012).
            let moved = KeyBindings::default()
                .with(Action::Remove, key_of("y"))
                .with(Action::Stop, key_of("n"))
                .with(Action::QuickPrompt, key_of("p"))
                .with(Action::Fold, key_of("k"))
                .with(Action::Rename, key_of("d"))
                .with(Action::Attach, key_of("Tab"))
                .with(Action::NewSession, key_of("Space"))
                .with(Action::AddProject, key_of("F10"))
                .with(Action::Quit, key_of("F11"))
                .with(Action::Settings, key_of("F6"))
                .with(Action::Detach, key_of("F5"));
            let fixed = [
                (KeyCode::Char('y'), KeyModifiers::NONE),
                (KeyCode::Char('n'), KeyModifiers::NONE),
                (KeyCode::Char('p'), KeyModifiers::NONE),
                (KeyCode::Char('k'), KeyModifiers::NONE),
                (KeyCode::Char('d'), KeyModifiers::NONE),
                (KeyCode::Enter, KeyModifiers::NONE),
                (KeyCode::Tab, KeyModifiers::NONE),
                (KeyCode::Char(' '), KeyModifiers::NONE),
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Char('j'), KeyModifiers::CONTROL),
            ];
            let screens = [
                ("add input", Selected::Project(ProjectId(1)), 'a'),
                ("rename input", Selected::Project(ProjectId(1)), 'r'),
                ("new-session form", Selected::Project(ProjectId(1)), 'n'),
                ("quick prompt", Selected::Session(SessionId(1)), 'p'),
                ("stop confirmation", Selected::Session(SessionId(1)), 'S'),
                ("delete confirmation", Selected::Session(SessionId(1)), 'X'),
                ("remove confirmation", Selected::Project(ProjectId(1)), 'X'),
                ("settings", Selected::Project(ProjectId(1)), 's'),
            ];
            for (screen, select, open) in screens {
                for (code, modifiers) in fixed {
                    let mut defaults = rig_in(select.clone(), open, KeyBindings::default());
                    let mut remapped = rig_in(select.clone(), open, moved);
                    assert_ne!(defaults.app.mode, Mode::Browse, "{screen} is open");
                    assert_eq!(
                        outcome(&defaults),
                        outcome(&remapped),
                        "{screen} opens the same"
                    );
                    press_key(&mut defaults, code, modifiers);
                    press_key(&mut remapped, code, modifiers);
                    assert_eq!(
                        outcome(&defaults),
                        outcome(&remapped),
                        "{screen}: {code:?} {modifiers:?}"
                    );
                }
            }
        }

        #[test]
        fn no_visible_text_names_a_removed_key() {
            let bindings = remapped();
            let mut texts: Vec<(String, String)> = Vec::new();

            // The hint line of every state that names a remappable key (contract §3).
            for state in [
                SummaryState::BrowseEmpty,
                SummaryState::Browse,
                SummaryState::BrowseRunning,
                SummaryState::BrowseExited,
                SummaryState::BrowseUnassigned,
                SummaryState::BrowseUnassignedExited,
                SummaryState::FinalOutput,
                SummaryState::OutputGone,
            ] {
                for waiting in [false, true] {
                    texts.push((
                        format!("summary {state:?} {waiting}"),
                        bindings.summary_for(state, waiting),
                    ));
                }
            }

            // The messages that name a key (contract §4).
            let failure = io::Error::other("No space left on device");
            let notices = [
                Notice::session_limit(5, 3, &bindings),
                Notice::no_tool(&["claude"], &["Claude Code"], &bindings),
                Notice::session_exited("fix", &bindings),
                Notice::session_ended("fix", &bindings),
                Notice::delete_failed("old", &location(), &failure, &bindings),
                Notice::workspace_auto_remains("fix", &remains(), &bindings),
            ];
            for notice in notices {
                texts.push(("notice".to_string(), notice.lines.join("\n")));
            }
            texts.push((
                "host hint".to_string(),
                crate::session_host::config::hint_text("fix", "api", bindings.detach()),
            ));

            // The screens: a project with no sessions (its New session hint), and both
            // final-output messages.
            let mut rig = Rig::new();
            rig.app.settings.key_bindings = bindings;
            texts.push((
                "project row".to_string(),
                drawn_text(&rig.app, &rig.services),
            ));
            for content in [OutputContent::Empty, OutputContent::Gone] {
                let mut app = rig.app.clone();
                app.mode = Mode::FinalOutput(OutputView {
                    target: OutputTarget::Session(SessionId(1)),
                    name: "session-1".to_string(),
                    content: content.clone(),
                });
                texts.push((format!("{content:?}"), drawn_text(&app, &rig.services)));
            }

            for (what, text) in &texts {
                for old in OLD_KEYS {
                    assert!(!names_key(text, old), "{what} names {old}: {text}");
                }
            }
            // The new keys are named where the contract says.
            let all: String = texts
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            for new in ["F6", "F7", "F8", "F9", "F5"] {
                assert!(names_key(&all, new), "{new} is not named: {all}");
            }
        }
    }

    /// The help overlay opens from the main list and from nowhere else (FR-001), leaves the list
    /// state alone (FR-006), and writes nothing (FR-014).
    mod help_overlay {
        use super::new_session::Rig;
        use super::*;

        use super::stop::Rig as StopRig;
        use crate::session_host::Handle;
        use crate::ui::settings_screen::{SettingsView, session_tool_ids};
        use crate::ui::testing::{char_key, unassigned_rows};
        use ratatui::backend::TestBackend;
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        fn help_key() -> Event {
            Event::Key(char_key('?'))
        }

        fn is_help(app: &App) -> bool {
            matches!(app.mode, Mode::Help(_))
        }

        /// Draws `app` once at 60 columns by 8 rows, as the run loop does after every event.
        fn draw(app: &mut App, services: &Services) {
            let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, app, services);
                })
                .unwrap();
        }

        #[test]
        fn help_key_opens_the_overlay_in_every_browse_state() {
            // The empty list.
            let mut services = services();
            let mut app = App::default();
            app.handle_event(&help_key(), &mut services);
            assert_eq!(app.mode, Mode::Help(HelpView::new()));

            let sessions = [
                (1, "one", SessionStatus::Working),
                (2, "two", SessionStatus::Exited),
                (3, "three", SessionStatus::Waiting),
            ];
            let cases = [
                ("header", Some(Selected::Project(ProjectId(1)))),
                ("running", Some(Selected::Session(SessionId(1)))),
                ("exited", Some(Selected::Session(SessionId(2)))),
                ("waiting", Some(Selected::Session(SessionId(3)))),
                (
                    "unassigned",
                    Some(Selected::Unassigned(Handle::listed("scratch"))),
                ),
                (
                    "unassigned exited",
                    Some(Selected::Unassigned(Handle::listed("old"))),
                ),
            ];
            for (name, selected) in cases {
                let mut rig = Rig::new();
                rig.seed(&sessions);
                rig.app.unassigned =
                    unassigned_rows(&[("scratch", 501, false), ("old", 502, true)]);
                rig.app.selected = selected.clone();
                rig.app.handle_event(&help_key(), &mut rig.services);
                assert_eq!(rig.app.mode, Mode::Help(HelpView::new()), "{name}");
                assert_eq!(rig.app.selected, selected, "{name}");
            }
            // With no session Waiting at all.
            let mut rig = Rig::new();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
        }

        #[test]
        fn help_key_keeps_its_old_meaning_outside_the_list() {
            // A text input and the Quick prompt take the character.
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('a'));
            rig.press(KeyCode::Char('?'));
            match &rig.app.mode {
                Mode::Input(prompt) => assert_eq!(prompt.input.text, "?"),
                other => panic!("not the input: {other:?}"),
            }
            let mut rig = Rig::new();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.press(KeyCode::Char('p'));
            assert!(matches!(rig.app.mode, Mode::QuickPrompt(_)));
            rig.press(KeyCode::Char('?'));
            assert!(matches!(rig.app.mode, Mode::QuickPrompt(_)));
            // The New session form takes it too.
            let mut rig = Rig::new();
            rig.open_form();
            rig.press(KeyCode::Char('?'));
            assert!(matches!(rig.app.mode, Mode::NewSession(_)));
            // A confirmation is cancelled by any other key.
            for mode in [
                Mode::ConfirmRemove(ProjectId(1)),
                Mode::ConfirmStop(SessionId(1)),
                Mode::ConfirmStopUnassigned(Handle::listed("scratch")),
                Mode::ConfirmDeleteUnassigned(Handle::listed("scratch")),
            ] {
                let mut rig = Rig::new();
                rig.app.mode = mode;
                rig.press(KeyCode::Char('?'));
                assert_eq!(rig.app.mode, Mode::Browse);
            }
            // Settings, its key section, and the final output do nothing with it.
            let mut rig = Rig::new();
            rig.app.mode = Mode::Settings(SettingsView::new(session_tool_ids()));
            rig.press(KeyCode::Char('?'));
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            let mut view = SettingsView::new(session_tool_ids());
            view.bindings = Some(crate::ui::bindings_screen::BindingsView::new());
            rig.app.mode = Mode::Settings(view);
            rig.press(KeyCode::Char('?'));
            assert!(matches!(rig.app.mode, Mode::Settings(_)));
            rig.app.mode = Mode::FinalOutput(OutputView {
                target: OutputTarget::Session(SessionId(1)),
                name: "session-1".to_string(),
                content: OutputContent::Empty,
            });
            rig.press(KeyCode::Char('?'));
            assert!(matches!(rig.app.mode, Mode::FinalOutput(_)));
        }

        #[test]
        fn closing_keeps_selection_folds_and_list_offset() {
            let mut services = services();
            let mut app = app_over(&["/a/one", "/a/two"]);
            let rows: Vec<(u64, u64, String, SessionStatus)> = (1..=12)
                .map(|id| (id, 1, format!("s{id}"), SessionStatus::Working))
                .collect();
            let rows: Vec<_> = rows
                .iter()
                .map(|(id, project, name, status)| (*id, *project, name.as_str(), *status))
                .collect();
            app.sessions = crate::ui::testing::sessions(&rows);
            app.projects = app.projects.with_toggled_fold(ProjectId(2));
            app.selected = Some(Selected::Session(SessionId(10)));
            draw(&mut app, &services);
            assert!(app.offset > 0, "the list must be scrolled for this test");
            let before = (app.selected.clone(), app.projects.clone(), app.offset);

            app.handle_event(&help_key(), &mut services);
            assert!(is_help(&app));
            // The overlay is drawn at several sizes while open.
            draw(&mut app, &services);
            draw(&mut app, &services);
            app.handle_event(&help_key(), &mut services);

            assert_eq!(app.mode, Mode::Browse);
            assert_eq!(
                (app.selected.clone(), app.projects.clone(), app.offset),
                before
            );
            draw(&mut app, &services);
            assert_eq!((app.selected, app.projects, app.offset), before);
        }

        #[test]
        fn a_selected_session_that_goes_away_is_repaired_under_the_overlay() {
            let run = |overlay: bool| {
                let mut services = services();
                let mut app = app_with_sessions();
                app.selected = Some(Selected::Session(SessionId(3)));
                if overlay {
                    app.handle_event(&help_key(), &mut services);
                }
                let rows = app.visible_rows();
                app.sessions = app.sessions.without(SessionId(3));
                app.reselect_after_removal(&rows, &Selected::Session(SessionId(3)));
                draw(&mut app, &services);
                if overlay {
                    assert!(is_help(&app));
                    app.handle_event(&help_key(), &mut services);
                }
                (app.selected.clone(), app.visible_rows())
            };
            let (with, rows_with) = run(true);
            let (without, rows_without) = run(false);
            assert_eq!(with, without);
            assert_eq!(rows_with, rows_without);
            assert_ne!(with, Some(Selected::Session(SessionId(3))));
        }

        #[test]
        fn the_overlay_writes_nothing() {
            let mut rig = Rig::new();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
            let (app, services) = (&mut rig.app, &rig.services);
            draw(app, services);
            rig.press(KeyCode::Char('?'));
            assert_eq!(rig.app.mode, Mode::Browse);
            assert!(rig.sink.saved().is_empty());
            assert!(rig.host.calls().is_empty());
            assert!(rig.app.notices.is_empty());
        }

        /// A rig with a running session selected and one Unassigned row, the overlay open and
        /// drawn once.
        fn open_over_a_running_session() -> Rig {
            let mut rig = Rig::new();
            rig.seed(&[
                (1, "one", SessionStatus::Working),
                (2, "two", SessionStatus::Exited),
            ]);
            rig.app.unassigned = unassigned_rows(&[("scratch", 501, false)]);
            rig.app.selected = Some(Selected::Session(SessionId(1)));
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
            let (app, services) = (&mut rig.app, &rig.services);
            draw(app, services);
            rig
        }

        /// How many calls reached any gateway so far.
        fn gateway_calls(rig: &Rig) -> usize {
            rig.host.calls().len() + rig.sink.saved().len() + rig.signals.calls().len()
        }

        #[test]
        fn action_keys_do_nothing_while_the_overlay_is_open() {
            let mut rig = open_over_a_running_session();
            let bindings = rig.app.settings.key_bindings;
            let before = rig.app.clone();
            let calls = gateway_calls(&rig);

            let mut presses = Vec::new();
            // The default keys of the 14 actions other than Help. An unmodified `Up` or `Down`
            // scrolls and is covered by `scroll_keys_drive_the_view_after_a_draw`.
            for action in Action::ALL.into_iter().filter(|a| *a != Action::Help) {
                for key in bindings.keys_of(action).iter() {
                    let scrolls =
                        key.modifiers.is_empty() && matches!(key.code, KeyCode::Up | KeyCode::Down);
                    if !scrolls {
                        presses.push((key.code, key.modifiers));
                    }
                }
            }
            assert!(presses.len() >= 13, "{presses:?}");
            presses.extend(
                ['a', 'x', 'y', 'N', 'Z', '1']
                    .into_iter()
                    .map(|c| (KeyCode::Char(c), KeyModifiers::NONE)),
            );
            presses.extend([
                (KeyCode::Tab, KeyModifiers::NONE),
                (KeyCode::BackTab, KeyModifiers::SHIFT),
                (KeyCode::F(5), KeyModifiers::NONE),
                (KeyCode::Up, KeyModifiers::SHIFT),
                (KeyCode::Down, KeyModifiers::CONTROL),
            ]);
            for (code, modifiers) in presses {
                rig.app
                    .handle_event(&key(code, modifiers), &mut rig.services);
                // A draw follows every event, as in the run loop.
                let (app, services) = (&mut rig.app, &rig.services);
                draw(app, services);
                assert_eq!(rig.app, before, "{code:?} {modifiers:?}");
                assert_eq!(gateway_calls(&rig), calls, "{code:?} {modifiers:?}");
                assert!(rig.app.notices.is_empty(), "{code:?} {modifiers:?}");
            }
            assert!(!rig.app.should_quit);
        }

        #[test]
        fn mouse_and_paste_do_nothing_while_the_overlay_is_open() {
            let mouse = |kind: MouseEventKind, row: u16| {
                Event::Mouse(MouseEvent {
                    kind,
                    column: 3,
                    row,
                    modifiers: KeyModifiers::NONE,
                })
            };
            let events = [
                mouse(MouseEventKind::Down(MouseButton::Left), 1),
                // A second press on the same row is a double click on the list.
                mouse(MouseEventKind::Down(MouseButton::Left), 1),
                mouse(MouseEventKind::Down(MouseButton::Right), 2),
                mouse(MouseEventKind::ScrollDown, 2),
                mouse(MouseEventKind::ScrollUp, 2),
                Event::Paste("some pasted text".to_string()),
            ];
            for enabled in [true, false] {
                let mut rig = open_over_a_running_session();
                rig.app.settings.mouse_enabled = enabled;
                let before = rig.app.clone();
                let calls = gateway_calls(&rig);
                for event in &events {
                    rig.app.handle_event(event, &mut rig.services);
                    assert_eq!(rig.app, before, "enabled {enabled}, {event:?}");
                    assert_eq!(gateway_calls(&rig), calls, "enabled {enabled}, {event:?}");
                }
                assert!(rig.app.notices.is_empty());
                // The overlay still closes, with the list as it was.
                rig.press(KeyCode::Esc);
                assert_eq!(rig.app.mode, Mode::Browse);
                assert_eq!(rig.app.selected, before.selected);
            }
        }

        #[test]
        fn ctrl_c_quits_from_the_overlay() {
            let mut rig = open_over_a_running_session();
            rig.app.handle_event(
                &key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &mut rig.services,
            );
            assert!(rig.app.should_quit);
            // Sessions keep running: nothing was stopped or deleted.
            assert!(rig.signals.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn keys_in_the_overlay_dismiss_next_key_notices() {
            let notice = || Notice::project_missing("api", "/work/api");
            assert_eq!(notice().dismiss, Dismiss::OnNextNonQuitKey);
            // A closing key, a scrolling key, and an inert key each remove the notice.
            for code in [
                KeyCode::Esc,
                KeyCode::Char('?'),
                KeyCode::Down,
                KeyCode::Char('x'),
            ] {
                let mut rig = open_over_a_running_session();
                rig.app.notices.push(notice());
                rig.press(code);
                assert!(rig.app.notices.is_empty(), "{code:?}");
            }
            // The overlay adds no notice of its own on an inert key.
            let mut rig = open_over_a_running_session();
            rig.press(KeyCode::Char('S'));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn help_press_that_opens_dismisses_next_key_notices() {
            let mut rig = Rig::new();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            rig.app
                .notices
                .push(Notice::project_missing("api", "/work/api"));
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
            assert!(rig.app.notices.is_empty());
        }

        #[test]
        fn an_action_key_runs_after_the_overlay_closes() {
            let mut rig = open_over_a_running_session();
            // Inert while open.
            rig.press(KeyCode::Char('S'));
            assert!(is_help(&rig.app));
            rig.press(KeyCode::Char('a'));
            assert!(is_help(&rig.app));
            // Closed, the same keys act.
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
            rig.press(KeyCode::Char('S'));
            assert_eq!(rig.app.mode, Mode::ConfirmStop(SessionId(1)));
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Char('a'));
            assert!(matches!(rig.app.mode, Mode::Input(_)), "{:?}", rig.app.mode);
        }

        /// Settings, Key bindings, the row of `action`, Enter, then `pressed`, and back to the
        /// list: the remap is saved and in force.
        fn remap(rig: &mut StopRig, action: Action, pressed: KeyCode) {
            rig.press(KeyCode::Char('s'));
            for _ in 0..6 {
                rig.press(KeyCode::Down);
            }
            rig.press(KeyCode::Enter);
            for _ in 0..action.index() {
                rig.press(KeyCode::Down);
            }
            rig.press(KeyCode::Enter);
            rig.press(pressed);
            rig.press(KeyCode::Esc);
            rig.press(KeyCode::Esc);
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        /// The text of the overlay drawn at 100 columns by 36 rows.
        fn overlay_text(rig: &mut StopRig) -> String {
            let mut terminal = Terminal::new(TestBackend::new(100, 36)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, &mut rig.app, &rig.services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..36)
                .map(|y| {
                    (0..100)
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join("\n")
        }

        #[test]
        fn overlay_shows_bindings_changed_in_settings_without_restart() {
            let mut rig = StopRig::new();
            // Before the change the overlay shows the defaults.
            rig.press(KeyCode::Char('?'));
            let before = overlay_text(&mut rig);
            assert!(before.contains("Enter     Attach"), "{before}");
            assert!(before.contains("Ctrl+]    Detach"), "{before}");
            rig.press(KeyCode::Esc);

            remap(&mut rig, Action::Attach, KeyCode::F(6));
            remap(&mut rig, Action::Detach, KeyCode::F(7));
            // The same app, with no restart: the next open reads the bindings in force.
            rig.press(KeyCode::Char('?'));
            let after = overlay_text(&mut rig);
            assert!(after.contains("F6        Attach"), "{after}");
            assert!(after.contains("F7        Detach"), "{after}");
            assert!(!after.contains("Enter     Attach"), "{after}");
            assert!(!after.contains("Ctrl+]"), "{after}");
            // The summary row follows too.
            assert!(
                after
                    .lines()
                    .last()
                    .unwrap_or_default()
                    .contains("↑↓ Scroll  ?/Esc Close"),
                "{after}"
            );
        }

        #[test]
        fn a_remapped_help_key_opens_and_closes_the_overlay_and_the_old_one_does_nothing() {
            let mut rig = StopRig::new();
            remap(&mut rig, Action::Help, KeyCode::Char('H'));
            // The old key does nothing on the list.
            rig.press(KeyCode::Char('?'));
            assert_eq!(rig.app.mode, Mode::Browse);
            // The new key opens, and the summary row names it.
            rig.press(KeyCode::Char('H'));
            assert!(is_help(&rig.app));
            let text = overlay_text(&mut rig);
            assert!(
                text.lines()
                    .last()
                    .unwrap_or_default()
                    .contains("↑↓ Scroll  H/Esc Close"),
                "{text}"
            );
            assert!(text.contains("H         Help"), "{text}");
            // The old key does nothing in the overlay; the new one closes it.
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
            rig.press(KeyCode::Char('H'));
            assert_eq!(rig.app.mode, Mode::Browse);
        }

        #[test]
        fn key_repeat_does_not_close_the_overlay() {
            let mut rig = Rig::new();
            rig.press(KeyCode::Char('?'));
            assert!(is_help(&rig.app));
            for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
                let event = key_of_kind(KeyCode::Char('?'), KeyModifiers::NONE, kind);
                rig.app.handle_event(&event, &mut rig.services);
                assert!(is_help(&rig.app), "{kind:?}");
            }
        }

        /// One scroll key through `handle_event`, then the draw that follows every event.
        fn scroll(app: &mut App, services: &mut Services, code: KeyCode) {
            app.handle_event(
                &Event::Key(crate::ui::testing::key_with(code, KeyModifiers::NONE)),
                services,
            );
            draw(app, services);
        }

        fn view_of(app: &App) -> HelpView {
            match &app.mode {
                Mode::Help(view) => view.clone(),
                other => panic!("not the help overlay: {other:?}"),
            }
        }

        #[test]
        fn reopening_starts_at_the_top() {
            let mut services = services();
            let mut app = App::default();
            app.handle_event(&help_key(), &mut services);
            draw(&mut app, &services);
            scroll(&mut app, &mut services, KeyCode::End);
            let view = view_of(&app);
            assert!(view.last > 0 && view.top == view.last, "{view:?}");
            // Close, then open again: the view is new and the top is 0.
            app.handle_event(&help_key(), &mut services);
            assert_eq!(app.mode, Mode::Browse);
            app.handle_event(&help_key(), &mut services);
            assert_eq!(app.mode, Mode::Help(HelpView::new()));
            draw(&mut app, &services);
            assert_eq!(view_of(&app).top, 0);
            // Esc closes a scrolled overlay the same way.
            scroll(&mut app, &mut services, KeyCode::PageDown);
            assert!(view_of(&app).top > 0);
            scroll(&mut app, &mut services, KeyCode::Esc);
            assert_eq!(app.mode, Mode::Browse);
            app.handle_event(&help_key(), &mut services);
            assert_eq!(app.mode, Mode::Help(HelpView::new()));
        }

        #[test]
        fn scroll_keys_drive_the_view_after_a_draw() {
            let mut services = services();
            let mut app = App::default();
            app.handle_event(&help_key(), &mut services);
            draw(&mut app, &services);
            let first = view_of(&app);
            assert!(first.page > 0 && first.last > first.page, "{first:?}");

            scroll(&mut app, &mut services, KeyCode::Down);
            assert_eq!(view_of(&app).top, 1);
            scroll(&mut app, &mut services, KeyCode::PageDown);
            assert_eq!(view_of(&app).top, 1 + first.page);
            scroll(&mut app, &mut services, KeyCode::PageUp);
            assert_eq!(view_of(&app).top, 1);
            scroll(&mut app, &mut services, KeyCode::Up);
            assert_eq!(view_of(&app).top, 0);
            scroll(&mut app, &mut services, KeyCode::Up);
            assert_eq!(view_of(&app).top, 0);
            scroll(&mut app, &mut services, KeyCode::End);
            assert_eq!(view_of(&app).top, first.last);
            scroll(&mut app, &mut services, KeyCode::Down);
            scroll(&mut app, &mut services, KeyCode::PageDown);
            assert_eq!(view_of(&app).top, first.last);
            scroll(&mut app, &mut services, KeyCode::Home);
            assert_eq!(view_of(&app).top, 0);
            // Scrolling never leaves the overlay, and the list state stays as it was.
            assert!(is_help(&app));
            assert_eq!(app.selected, None);
        }

        #[test]
        fn scroll_before_the_first_draw_scrolls_nothing() {
            let mut services = services();
            let mut app = App::default();
            app.handle_event(&help_key(), &mut services);
            for code in [KeyCode::End, KeyCode::PageDown, KeyCode::Down] {
                app.handle_event(
                    &Event::Key(crate::ui::testing::key_with(code, KeyModifiers::NONE)),
                    &mut services,
                );
                assert_eq!(app.mode, Mode::Help(HelpView::new()), "{code:?}");
            }
            // The first draw then shows the top.
            draw(&mut app, &services);
            assert_eq!(view_of(&app).top, 0);
        }
    }

    /// Regression guards for the keyboard and for inertness outside the list (FR-006, FR-007,
    /// FR-012). They guard rules the click, wheel, and setting code already keeps, so they pass
    /// on first run; each was proved by breaking its rule locally (plan.md Complexity Tracking).
    mod keyboard_parity {
        use super::*;

        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::ScriptedHost;
        use crate::ui::terminal::TerminalControl;
        use crate::ui::testing::{
            FakeTimer, ScriptedEvents, Step, services_full, sessions, unassigned_rows,
        };
        use crate::workspace::fake::ScriptedWorkspaces;
        use ratatui::backend::TestBackend;
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        use std::sync::atomic::{AtomicUsize, Ordering};

        const WIDTH: u16 = 60;
        const HEIGHT: u16 = 8;

        /// Project `/work/api` with 12 sessions, so the list does not fit in the frame, and one
        /// Unassigned row. Every gateway is a double the test keeps a handle on.
        struct Rig {
            app: App,
            services: Services,
            host: ScriptedHost,
            sink: MemorySink,
            signals: RecordingSignals,
            workspaces: ScriptedWorkspaces,
            terminal: Terminal<TestBackend>,
        }

        impl Rig {
            fn new(mouse_enabled: bool) -> Self {
                let host = ScriptedHost::new();
                let sink = MemorySink::default();
                let signals = RecordingSignals::new();
                let workspaces = ScriptedWorkspaces::new();
                let mut services = services_full(
                    sink.clone(),
                    ScriptedProbe::ok("/work/api"),
                    host.clone(),
                    signals.clone(),
                    FakeTimer::default(),
                );
                services.workspaces = Box::new(workspaces.clone());
                let names: Vec<String> = (1..=12).map(|id| format!("s{id}")).collect();
                let rows: Vec<(u64, u64, &str, SessionStatus)> = (1..=12)
                    .zip(&names)
                    .map(|(id, name)| (id, 1, name.as_str(), SessionStatus::Working))
                    .collect();
                let mut app = app_over(&["/work/api"]);
                app.sessions = sessions(&rows);
                app.unassigned = unassigned_rows(&[("host-a", 100, false)]);
                app.selected = Some(Selected::Session(SessionId(1)));
                app.settings.mouse_enabled = mouse_enabled;
                Self {
                    app,
                    services,
                    host,
                    sink,
                    signals,
                    workspaces,
                    terminal: Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap(),
                }
            }

            /// The run loop draws after every event, so the hit geometry is the last frame.
            fn draw(&mut self) {
                let (app, services) = (&mut self.app, &self.services);
                self.terminal
                    .draw(|frame| {
                        let _ = render::render(frame, app, services);
                    })
                    .unwrap();
            }

            fn send(&mut self, event: &Event) {
                self.draw();
                self.app.handle_event(event, &mut self.services);
            }

            /// How many calls reached any gateway so far.
            fn gateway_calls(&self) -> usize {
                self.host.calls().len()
                    + self.sink.saved().len()
                    + self.signals.calls().len()
                    + self.workspaces.calls().len()
            }

            /// The text of the last frame, one line per row.
            fn text(&self) -> String {
                let buffer = self.terminal.backend().buffer();
                (0..buffer.area.height)
                    .map(|y| {
                        (0..buffer.area.width)
                            .map(|x| buffer[(x, y)].symbol().to_string())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }

        fn mouse_event(kind: MouseEventKind, row: u16, modifiers: KeyModifiers) -> Event {
            Event::Mouse(MouseEvent {
                kind,
                column: 3,
                row,
                modifiers,
            })
        }

        /// What `app` shows apart from the setting under test.
        fn without_setting(app: &App) -> App {
            let mut app = app.clone();
            app.settings.mouse_enabled = true;
            app
        }

        #[test]
        fn keyboard_results_equal_with_mouse_on_and_off() {
            let script = [
                KeyCode::Char('j'),
                KeyCode::Char('S'),
                KeyCode::Char('n'),
                KeyCode::Char('j'),
                KeyCode::Char('k'),
                KeyCode::Down,
                KeyCode::Up,
                KeyCode::Char('f'),
                KeyCode::Char('f'),
                KeyCode::Char('w'),
                KeyCode::Char('n'),
                KeyCode::Esc,
                KeyCode::Char('a'),
                KeyCode::Char('x'),
                KeyCode::Esc,
                KeyCode::Char('r'),
                KeyCode::Esc,
                KeyCode::Char('X'),
                KeyCode::Char('n'),
                KeyCode::Char('S'),
                KeyCode::Char('n'),
                KeyCode::Char('p'),
                KeyCode::Esc,
                KeyCode::Char('s'),
                KeyCode::Down,
                KeyCode::Esc,
            ];
            let mut runs = Vec::new();
            for mouse_enabled in [true, false] {
                let mut rig = Rig::new(mouse_enabled);
                let mut apps = Vec::new();
                for code in script {
                    rig.send(&key(code, KeyModifiers::NONE));
                    apps.push(without_setting(&rig.app));
                }
                runs.push((apps, rig.host.calls().len(), rig.sink.saved().len()));
            }

            let (off, on) = (runs.pop().unwrap(), runs.pop().unwrap());
            assert_eq!(on.0, off.0, "App after some key differs");
            assert_eq!((on.1, on.2), (off.1, off.2));
            // The script reaches the modes it is meant to cover.
            let modes: Vec<&Mode> = on.0.iter().map(|app| &app.mode).collect();
            assert!(modes.iter().any(|m| matches!(m, Mode::Input(_))));
            assert!(modes.iter().any(|m| matches!(m, Mode::ConfirmStop(_))));
            assert!(modes.iter().any(|m| matches!(m, Mode::Settings(_))));
            assert!(on.2 > 0, "the fold key saved");
        }

        /// A terminal that accepts everything except the mouse requests, and counts them.
        #[derive(Default)]
        struct RefusingMouse {
            requests: AtomicUsize,
        }

        impl TerminalControl for RefusingMouse {
            fn enable_raw_mode(&self) -> io::Result<()> {
                Ok(())
            }
            fn enter_alternate_screen(&self) -> io::Result<()> {
                Ok(())
            }
            fn hide_cursor(&self) -> io::Result<()> {
                Ok(())
            }
            fn leave_alternate_screen(&self) -> io::Result<()> {
                Ok(())
            }
            fn disable_raw_mode(&self) -> io::Result<()> {
                Ok(())
            }
            fn show_cursor(&self) -> io::Result<()> {
                Ok(())
            }
            fn enable_bracketed_paste(&self) -> io::Result<()> {
                Ok(())
            }
            fn disable_bracketed_paste(&self) -> io::Result<()> {
                Ok(())
            }
            fn enable_mouse_reports(&self) -> io::Result<()> {
                self.requests.fetch_add(1, Ordering::SeqCst);
                Err(io::Error::other("mouse refused"))
            }
            fn disable_mouse_reports(&self) -> io::Result<()> {
                Err(io::Error::other("mouse refused"))
            }
        }

        #[test]
        fn run_without_mouse_events_shows_no_notice() {
            let mut rig = Rig::new(true);
            let control = Arc::new(RefusingMouse::default());
            let keys = [
                KeyCode::Char('s'),
                KeyCode::Esc,
                KeyCode::Char('j'),
                KeyCode::Char('k'),
            ];
            let quit = Step::Event(key(KeyCode::Char('q'), KeyModifiers::NONE));
            let steps = keys
                .into_iter()
                .map(|code| Step::Event(key(code, KeyModifiers::NONE)))
                .chain([quit]);
            let mut events = ScriptedEvents::new(&FakeTimer::default(), steps);

            // Opening the session replaces the panic hook for the whole process.
            let hook = std::panic::take_hook();
            let session = TerminalSession::open(control.clone()).unwrap();
            let result = run_with_screen(
                &mut rig.app,
                &mut rig.services,
                &mut events,
                &mut rig.terminal,
                &session,
            );
            drop(session);
            std::panic::set_hook(hook);

            result.unwrap();
            assert!(rig.app.should_quit);
            assert!(rig.app.notices.is_empty(), "{:?}", rig.app.notices);
            // One request on entering the list and one on coming back from Settings; the refused
            // request is not repeated at every draw.
            assert_eq!(control.requests.load(Ordering::SeqCst), 2);
            // Settings still shows the saved value.
            assert!(rig.app.settings.mouse_enabled);
            rig.send(&key(KeyCode::Char('s'), KeyModifiers::NONE));
            rig.draw();
            assert!(
                rig.text()
                    .lines()
                    .any(|line| line.trim_end() == "  Mouse             on"),
                "{}",
                rig.text()
            );
        }

        #[test]
        fn mouse_does_nothing_in_every_other_mode() {
            let form = SessionForm::new(
                ProjectId(1),
                vec![ToolChoice {
                    id: ToolId::ClaudeCode,
                    display_name: "Claude Code",
                }],
                "s13".to_string(),
                false,
            );
            let modes = [
                Mode::Input(Prompt::add_path()),
                Mode::NewSession(form.clone()),
                Mode::QuickPrompt(QuickPrompt::new(SessionId(1), "s1".to_string())),
                Mode::ConfirmRemove(ProjectId(1)),
                Mode::ConfirmStop(SessionId(1)),
                Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) }),
                Mode::ConfirmStopUnassigned(Handle::listed("host-a")),
                Mode::ConfirmDeleteUnassigned(Handle::listed("host-a")),
                Mode::CreateFailed(CreateFailure {
                    form,
                    name: "s13".to_string(),
                    what: "create the workspace".to_string(),
                    detail: None,
                    leftovers: RollbackReport::default(),
                }),
                Mode::FinalOutput(OutputView {
                    target: OutputTarget::Session(SessionId(1)),
                    name: "s1".to_string(),
                    content: OutputContent::Empty,
                }),
                Mode::Settings(SettingsView::new(Vec::new())),
            ];
            let events = [
                // A press on the first session row and on the header.
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    3,
                    KeyModifiers::NONE,
                ),
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    0,
                    KeyModifiers::NONE,
                ),
                mouse_event(MouseEventKind::ScrollDown, 3, KeyModifiers::NONE),
                mouse_event(MouseEventKind::ScrollUp, 3, KeyModifiers::CONTROL),
            ];
            for mode in modes {
                let mut rig = Rig::new(true);
                rig.app
                    .notices
                    .push(Notice::project_missing("api", "/work/api"));
                // The list was drawn in Browse, so its rows are on record and would be hit.
                rig.draw();
                assert!(!rig.app.drawn.lines.is_empty());
                rig.app.mode = mode.clone();
                rig.app.click = Some(ClickPair {
                    target: Selected::Session(SessionId(2)),
                    at: Duration::ZERO,
                });
                let mut expected = rig.app.clone();
                expected.click = None;
                let calls = rig.gateway_calls();

                for event in &events {
                    rig.app.handle_event(event, &mut rig.services);
                    assert_eq!(rig.app, expected, "{mode:?} after {event:?}");
                    assert_eq!(rig.gateway_calls(), calls, "{mode:?} after {event:?}");
                }
            }
        }

        #[test]
        fn inert_mouse_events_change_nothing_and_keep_notices() {
            let mut rig = Rig::new(true);
            rig.app
                .notices
                .push(Notice::project_missing("api", "/work/api"));
            assert_eq!(rig.app.notices[0].dismiss, Dismiss::OnNextNonQuitKey);
            rig.draw();
            let before = rig.app.clone();
            let calls = rig.gateway_calls();

            let kinds = [
                MouseEventKind::Up(MouseButton::Left),
                MouseEventKind::Drag(MouseButton::Left),
                MouseEventKind::Moved,
                MouseEventKind::Down(MouseButton::Right),
                MouseEventKind::Down(MouseButton::Middle),
                MouseEventKind::ScrollLeft,
                MouseEventKind::ScrollRight,
            ];
            for kind in kinds {
                for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT | KeyModifiers::ALT] {
                    rig.app
                        .handle_event(&mouse_event(kind, 3, modifiers), &mut rig.services);
                    assert_eq!(rig.app, before, "{kind:?} {modifiers:?}");
                }
            }
            assert_eq!(rig.gateway_calls(), calls);
            assert_eq!(rig.app.notices.len(), 1);
        }
    }

    /// Browse below 30×6 shows the enlarge message and nothing acts but Quit (feature 018, US2).
    mod too_small {
        use super::bell;
        use super::new_session::Rig;
        use super::*;

        use crate::session_host::fake::HostCall;
        use crate::ui::keys::{Action, Key, KeyBindings};
        use crate::ui::testing::{services, sessions};
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

        /// One draw of `app` at `width`×`height` on a fresh terminal; the screen as text rows.
        fn draw_at(app: &mut App, services: &Services, width: u16, height: u16) -> Vec<String> {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render::render(frame, app, services);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            (0..height)
                .map(|y| {
                    (0..width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .collect()
        }

        /// Project `/work/api` with fifteen sessions and the folded project `/work/web`, a
        /// session far down the list selected.
        fn long_list() -> App {
            let mut app = app_over(&["/work/api", "/work/web"]);
            let names: Vec<String> = (1..=15).map(|id| format!("s{id}")).collect();
            let rows: Vec<(u64, u64, &str, SessionStatus)> = (1_u64..)
                .zip(&names)
                .map(|(id, name)| (id, 1, name.as_str(), SessionStatus::Working))
                .collect();
            app.sessions = sessions(&rows);
            let web = app.projects.projects[1].id;
            app.projects = app.projects.with_toggled_fold(web);
            app.selected = Some(Selected::Session(SessionId(12)));
            app
        }

        #[test]
        fn restoring_the_size_keeps_selection_folds_and_offset() {
            let services = services();
            let mut app = long_list();
            let screen = draw_at(&mut app, &services, 80, 10);
            assert!(!app.too_small);
            assert!(screen.concat().contains("> "), "{screen:?}");
            let (selected, projects, offset) =
                (app.selected.clone(), app.projects.clone(), app.offset);
            assert!(offset > 0, "the list is scrolled");

            for (width, height) in [(29, 24), (30, 5), (1, 1)] {
                let screen = draw_at(&mut app, &services, width, height);
                assert!(app.too_small, "{width}x{height}");
                assert!(
                    screen.concat().contains('W'),
                    "{width}x{height}: {screen:?}"
                );
                assert!(!screen.concat().contains("s12"), "{width}x{height}");
                assert_eq!(app.selected, selected, "{width}x{height}");
                assert_eq!(app.projects, projects, "{width}x{height}");
                assert_eq!(
                    app.offset, offset,
                    "{width}x{height}: no scroll on the message"
                );
                assert_eq!(app.drawn, DrawnList::default(), "{width}x{height}");
            }

            let screen = draw_at(&mut app, &services, 80, 10);
            assert!(!app.too_small);
            assert!(
                screen
                    .iter()
                    .any(|row| row.starts_with(">     ") && row.contains("s12")),
                "{screen:?}"
            );
            assert_eq!(app.selected, selected);
            assert_eq!(app.projects, projects);
            assert_eq!(app.offset, offset);
        }

        /// A rig with sessions in `/work/api`, a notice, and the message drawn at 20×5.
        fn small_rig() -> Rig {
            let mut rig = Rig::new();
            rig.seed(&[
                (1, "one", SessionStatus::Working),
                (2, "two", SessionStatus::Waiting),
                (3, "old", SessionStatus::Exited),
            ]);
            rig.app.notices = vec![Notice {
                kind: NoticeKind::Session,
                lines: vec!["A notice".to_string()],
                dismiss: Dismiss::OnNextNonQuitKey,
            }];
            draw_at(&mut rig.app, &rig.services, 20, 5);
            assert!(rig.app.too_small);
            rig
        }

        fn press_key(rig: &mut Rig, key: Key) {
            let event = Event::Key(KeyEvent::new(key.code, key.modifiers));
            rig.app.handle_event(&event, &mut rig.services);
        }

        #[test]
        fn keys_other_than_quit_do_nothing() {
            let mut rig = small_rig();
            let before = rig.app.clone();
            let bindings = KeyBindings::default();
            let mut keys: Vec<Key> = Action::ALL
                .into_iter()
                .filter(|action| *action != Action::Quit)
                .map(|action| Key::parse(&bindings.key_for(action).unwrap()).unwrap())
                .collect();
            keys.extend(
                [
                    KeyCode::Down,
                    KeyCode::Up,
                    KeyCode::Enter,
                    KeyCode::Esc,
                    KeyCode::Tab,
                    KeyCode::Char('z'),
                    KeyCode::Char('y'),
                ]
                .map(|code| Key {
                    code,
                    modifiers: KeyModifiers::NONE,
                }),
            );
            for key in keys {
                press_key(&mut rig, key);
                assert_eq!(rig.app, before, "{key:?}");
                assert!(!rig.app.should_quit, "{key:?}");
            }
            assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
            assert!(rig.sink.saved().is_empty());
            assert!(rig.signals.calls().is_empty());
        }

        #[test]
        fn quit_and_ctrl_c_quit() {
            for event in [
                key(KeyCode::Char('q'), KeyModifiers::NONE),
                key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            ] {
                let mut rig = small_rig();
                rig.app.handle_event(&event, &mut rig.services);
                assert!(rig.app.should_quit, "{event:?}");
                assert!(rig.host.calls().is_empty(), "no stop call");
                assert!(rig.signals.calls().is_empty());
            }
        }

        #[test]
        fn mouse_does_nothing() {
            let mut rig = Rig::new();
            rig.seed(&[
                (1, "one", SessionStatus::Working),
                (2, "two", SessionStatus::Working),
            ]);
            // A frame at a usable size gives rows a press could hit.
            draw_at(&mut rig.app, &rig.services, 80, 20);
            assert!(rig.app.drawn.height > 0);
            draw_at(&mut rig.app, &rig.services, 20, 5);
            let before = rig.app.clone();
            for kind in [
                MouseEventKind::Down(MouseButton::Left),
                MouseEventKind::Down(MouseButton::Left),
                MouseEventKind::Down(MouseButton::Right),
                MouseEventKind::ScrollDown,
                MouseEventKind::ScrollUp,
                MouseEventKind::Drag(MouseButton::Left),
                MouseEventKind::Moved,
            ] {
                for row in [0, 1, 2, 3] {
                    let event = Event::Mouse(MouseEvent {
                        kind,
                        column: 3,
                        row,
                        modifiers: KeyModifiers::NONE,
                    });
                    rig.app.handle_event(&event, &mut rig.services);
                    assert_eq!(rig.app, before, "{kind:?} on row {row}");
                }
            }
            assert_eq!(rig.app.click, None);
            assert!(rig.host.calls().is_empty());
            assert!(rig.sink.saved().is_empty());
        }

        #[test]
        fn ticks_and_the_bell_continue() {
            let mut rig = bell::Rig::new();
            rig.settle("working");
            draw_at(&mut rig.app, &rig.services, 20, 5);
            assert!(rig.app.too_small);
            rig.show("waiting");
            assert_eq!(rig.tick(1500), 0, "first sighting only");
            draw_at(&mut rig.app, &rig.services, 20, 5);
            assert_eq!(rig.tick(2000), 1, "the tick that shows the row");
            assert_eq!(rig.status(), SessionStatus::Waiting);
            assert_eq!(rig.tick(2500), 0);
            assert!(
                draw_at(&mut rig.app, &rig.services, 20, 5)
                    .concat()
                    .contains("Window")
            );
            assert_eq!(rig.bell.rings(), 1);
            let screen = draw_at(&mut rig.app, &rig.services, 80, 24);
            assert!(!rig.app.too_small);
            assert!(
                screen.iter().any(|row| row.contains("◆ Waiting")),
                "{screen:?}"
            );
        }

        #[test]
        fn resizing_to_1x1_and_back_writes_no_state() {
            let mut rig = Rig::new();
            rig.seed(&[(1, "one", SessionStatus::Working)]);
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            for (width, height) in [(80, 24), (1, 1), (80, 24)] {
                terminal.backend_mut().resize(width, height);
                let (app, services) = (&mut rig.app, &rig.services);
                terminal
                    .draw(|frame| {
                        let _ = render::render(frame, app, services);
                    })
                    .unwrap();
                assert_eq!(rig.app.too_small, width == 1);
                rig.app
                    .handle_event(&Event::Resize(width, height), &mut rig.services);
                let now = rig.services.timer.now();
                rig.app.tick(now, &mut rig.services);
            }
            // The run loop over a terminal that is 1×1, with a resize and a stray key.
            let mut small = Terminal::new(TestBackend::new(1, 1)).unwrap();
            let mut events = VecDeque::from([
                Event::Resize(1, 1),
                key(KeyCode::Char('x'), KeyModifiers::NONE),
                key(KeyCode::Char('q'), KeyModifiers::NONE),
            ]);
            run(&mut rig.app, &mut rig.services, &mut events, &mut small).unwrap();
            assert!(rig.sink.saved().is_empty(), "{:?}", rig.sink.saved());
            assert!(
                rig.host
                    .calls()
                    .iter()
                    .all(|call| matches!(call, HostCall::Liveness))
            );
        }
    }
}
