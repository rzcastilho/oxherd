//! Main screen state and event loop.

pub mod input;
pub mod keys;
pub mod render;
pub mod terminal;
#[cfg(test)]
pub(crate) mod testing;

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;

use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::adapters::ToolPresence;
use crate::projects::name::{NameError, validate_name};
pub use crate::projects::path::PathContext;
use crate::projects::path::interpret_path;
use crate::projects::probe::DirProbe;
use crate::projects::{Duplicate, Project, ProjectId, ProjectList};
use crate::session_counts::SessionCounts;
use crate::store::{DamagedCopy, SaveError, SavedState, StateLocation, StateSink};

use self::input::TextInput;
use self::keys::{Action, KeyBindings, is_force_quit};
use self::terminal::{CrosstermControl, TerminalSession};

/// What a notice reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    MissingTools,
    DamagedState,
    /// A save of the project list failed or could not be confirmed.
    StateWrite,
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

    /// The notice for a saved state that could not be read: where the damaged copy was kept,
    /// then the reason, verbatim, one line per line of the error.
    pub fn damaged_state(copy: &DamagedCopy) -> Self {
        let summary = format!(
            "Saved state could not be read; defaults were loaded. Damaged copy kept at {}",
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

fn with_os_lines(summary: String, source: &io::Error) -> Vec<String> {
    let mut lines = vec![summary];
    lines.extend(source.to_string().lines().map(str::to_string));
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
}

/// Main screen state: plain values only, so it stays comparable. Collaborators are in [`Services`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct App {
    pub notices: Vec<Notice>,
    pub bindings: KeyBindings,
    pub should_quit: bool,
    pub projects: ProjectList,
    /// Index into `projects` of the selected header; `None` with no projects. Not persisted.
    pub selected: Option<usize>,
    /// Index of the first visible header (research P-13).
    pub offset: usize,
    pub mode: Mode,
}

/// The collaborators the main screen acts through, injected so tests can fake each of them
/// (research P-12).
#[derive(Debug)]
pub struct Services {
    /// Where every change of the project list is written.
    pub sink: Box<dyn StateSink>,
    /// Session counts for the headers and the remove gate.
    pub counts: Box<dyn SessionCounts>,
    /// Read-only directory checks of the add input.
    pub dirs: Box<dyn DirProbe>,
    pub paths: PathContext,
    /// Names the state file and directory in messages.
    pub location: StateLocation,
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

impl App {
    pub fn new(notices: Vec<Notice>) -> Self {
        Self {
            notices,
            ..Self::default()
        }
    }

    /// The main screen over a loaded project list: the first project is selected, if any.
    pub fn with_projects(notices: Vec<Notice>, projects: ProjectList) -> Self {
        let selected = (!projects.projects.is_empty()).then_some(0);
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
        match services.sink.save(&SavedState::from(&next)) {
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

    /// Applies one terminal event. The caller redraws after every event, so a resize needs no
    /// work here. Only key presses act, and a paste goes into an open input; mouse and focus
    /// events are ignored.
    pub fn handle_event(&mut self, event: &Event, services: &mut Services) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.handle_key(key, services),
            Event::Paste(text) => {
                if let Mode::Input(prompt) = &mut self.mode {
                    prompt.input.insert_str(text);
                }
            }
            _ => {}
        }
    }

    /// One key press. `Ctrl+C` quits from every mode; any other press first removes the notices
    /// that go on the next key, then acts.
    fn handle_key(&mut self, key: &KeyEvent, services: &mut Services) {
        if is_force_quit(key) {
            self.should_quit = true;
            return;
        }
        match &self.mode {
            Mode::Browse => {
                let action = self.bindings.action_for(key);
                if action == Some(Action::Quit) {
                    self.should_quit = true;
                    return;
                }
                self.dismiss_notices();
                match action {
                    Some(Action::AddProject) => self.mode = Mode::Input(Prompt::add_path()),
                    Some(Action::Rename) => self.open_rename(),
                    Some(Action::Remove) => self.request_remove(services),
                    Some(Action::SelectUp) => self.select_previous(),
                    Some(Action::SelectDown) => self.select_next(),
                    Some(Action::Fold) => self.toggle_fold(services),
                    _ => {}
                }
            }
            Mode::Input(_) => {
                self.dismiss_notices();
                self.handle_input_key(key, services);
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
        }
    }

    /// Moves the selection up one header; the first stays selected (no wrap).
    fn select_previous(&mut self) {
        if let Some(index) = self.selected {
            self.selected = Some(index.saturating_sub(1));
        }
    }

    /// Moves the selection down one header; the last stays selected (no wrap).
    fn select_next(&mut self) {
        if let Some(index) = self.selected {
            let last = self.projects.projects.len().saturating_sub(1);
            self.selected = Some((index + 1).min(last));
        }
    }

    /// Folds or unfolds the selected project and saves the list. A failed save leaves the list
    /// as it was and says so in a notice.
    fn toggle_fold(&mut self, services: &mut Services) {
        let Some(project) = self
            .selected
            .and_then(|index| self.projects.projects.get(index))
        else {
            return;
        };
        let next = self.projects.with_toggled_fold(project.id);
        match self.commit(services, next) {
            CommitOutcome::Applied => {}
            CommitOutcome::AppliedUnconfirmed(notice) => self.notices.push(notice),
            CommitOutcome::NotApplied(error) => self
                .notices
                .push(Notice::save_failed(&services.location, &error.source)),
        }
    }

    /// Opens the rename input for the selected project, holding its current name.
    fn open_rename(&mut self) {
        if let Some(project) = self
            .selected
            .and_then(|index| self.projects.projects.get(index))
        {
            self.mode = Mode::Input(Prompt::rename(project.id, &project.name));
        }
    }

    /// `X`: asks for confirmation when the selected project has no sessions, and says why not
    /// otherwise.
    fn request_remove(&mut self, services: &Services) {
        let Some(project) = self
            .selected
            .and_then(|index| self.projects.projects.get(index))
        else {
            return;
        };
        let sessions = services.counts.counts(project.id).total();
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
        let sessions = services.counts.counts(id).total();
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
        let count = self.projects.projects.len();
        self.selected = if index < count {
            Some(index)
        } else {
            count.checked_sub(1)
        };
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
                self.selected = Some(index);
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
        self.selected = self.projects.projects.len().checked_sub(1);
    }

    /// Replaces the inline error lines of the open input.
    fn show_input_errors(&mut self, errors: Vec<String>) {
        if let Mode::Input(prompt) = &mut self.mode {
            prompt.errors = errors;
        }
    }
}

/// Where terminal events come from. The production source blocks until input arrives.
pub trait EventSource {
    fn next(&mut self) -> io::Result<Event>;
}

/// A scripted source for tests: events in order, then an end-of-input error.
impl EventSource for VecDeque<Event> {
    fn next(&mut self) -> io::Result<Event> {
        self.pop_front()
            .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))
    }
}

/// Terminal events from crossterm. `next` blocks until input arrives: no timer, no polling.
#[derive(Debug, Clone, Copy, Default)]
pub struct CrosstermEvents;

impl EventSource for CrosstermEvents {
    fn next(&mut self) -> io::Result<Event> {
        event::read()
    }
}

/// Draws, reads one event, handles it, and repeats until Quit. Quit ends the loop right after
/// its event: nothing is drawn or read after it.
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
    loop {
        terminal
            .draw(|frame| render::render(frame, app, services))
            .map_err(io::Error::other)?;
        let event = events.next()?;
        app.handle_event(&event, services);
        if app.should_quit {
            return Ok(());
        }
    }
}

/// Runs the main screen on the real terminal. The terminal is restored before this returns,
/// also when the loop fails, so the caller can print the error on a normal screen.
pub fn run_main_screen(app: &mut App, services: &mut Services) -> io::Result<()> {
    let session = TerminalSession::open(Arc::new(CrosstermControl))?;
    let result = Terminal::new(CrosstermBackend::new(io::stdout()))
        .and_then(|mut terminal| run(app, services, &mut CrosstermEvents, &mut terminal));
    drop(session);
    result
}

#[cfg(test)]
mod tests {
    use super::testing::{MemorySink, location, services, services_with};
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
            display_name,
            command,
            found: installed.then(|| std::path::PathBuf::from("/usr/bin").join(command)),
        }
    }

    /// Claude Code then Antigravity, as `SUPPORTED_TOOLS` orders them.
    fn both_tools(claude: bool, antigravity: bool) -> Vec<ToolPresence> {
        vec![
            presence("Claude Code", "claude", claude),
            presence("Antigravity", "antigravity", antigravity),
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
            "Antigravity (antigravity) not found: sessions using Antigravity cannot be created; install it and restart oxherd"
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
            "No supported agent tool found (Claude Code: claude, Antigravity: antigravity): no sessions can be created; install Claude Code or Antigravity and restart oxherd"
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
                "Saved state could not be read; defaults were loaded. Damaged copy kept at /s/oxherd/state.json.damaged-20261214T090807Z",
                "expected value at line 1 column 1",
            ]
        );
    }

    #[test]
    fn a_multi_line_error_keeps_each_line() {
        let notice = Notice::damaged_state(&damaged_copy("first\nsecond\n"));
        assert_eq!(&notice.lines[1..], ["first", "second"]);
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
            lines: vec!["Antigravity (antigravity) not found".to_string()],
            dismiss: Dismiss::Never,
        }
    }

    /// Reads and handles events until Quit, as the run loop does, and returns the app.
    fn drain(mut app: App, events: &mut VecDeque<Event>) -> App {
        while !app.should_quit {
            let event = events.next().unwrap();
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
        let error = events.next().unwrap_err();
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
        terminal.backend().assert_buffer_lines([
            " ".repeat(40),
            " ".repeat(40),
            format!("{:<40}", "         Add a project to begin"),
            " ".repeat(40),
            " ".repeat(40),
            " ".repeat(40),
            format!("{:<40}", "a Add project  q Quit"),
        ]);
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
        assert_eq!(sink.saved(), [SavedState::from(&list_with_api())]);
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
        app.selected = Some(0);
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
        assert_eq!(app.selected, Some(2));
        assert_eq!(sink.saved(), [SavedState::from(&app.projects)]);
    }

    #[test]
    fn the_first_project_of_an_empty_list_is_selected() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/canonical/api");
        let mut app = App::default();
        with_typed(&mut app, &mut services, "/canonical/api");

        enter(&mut app, &mut services);

        assert_eq!(app.selected, Some(0));
    }

    #[test]
    fn a_duplicate_selects_the_existing_project_keeps_its_fold_and_writes_nothing() {
        let sink = MemorySink::default();
        let mut services = services_for(&sink, "/Canonical/API");
        let mut app = app_over(&["/canonical/api", "/a/two"]);
        let folded = app.projects.with_toggled_fold(ProjectId(1));
        app.projects = folded;
        app.selected = Some(1);
        let before = app.projects.clone();
        with_typed(&mut app, &mut services, "~/code/api");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.selected, Some(0));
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
        assert_eq!(app.selected, Some(0));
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

    #[test]
    fn new_session_does_nothing_in_this_slice() {
        let mut app = app_over(&["/a/one"]);
        let before = app.clone();
        app.handle_event(&char_key('n'), &mut services());
        assert_eq!(app, before);
    }

    // ---- navigation and fold ----

    fn selected_after(app: &mut App, services: &mut Services, keys: &[char]) -> Option<usize> {
        for &c in keys {
            app.handle_event(&char_key(c), services);
        }
        app.selected
    }

    #[test]
    fn down_and_up_move_the_selection_and_stop_at_both_ends() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two", "/a/three"]);
        let down = key(KeyCode::Down, KeyModifiers::NONE);
        let up = key(KeyCode::Up, KeyModifiers::NONE);

        for expected in [1, 2, 2, 2] {
            app.handle_event(&down, &mut services);
            assert_eq!(app.selected, Some(expected));
        }
        for expected in [1, 0, 0, 0] {
            app.handle_event(&up, &mut services);
            assert_eq!(app.selected, Some(expected));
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
        app.selected = Some(1);

        app.handle_event(&char_key('f'), &mut services);

        let folded: Vec<bool> = app.projects.projects.iter().map(|p| p.folded).collect();
        assert_eq!(folded, [false, true]);
        assert_eq!(app.selected, Some(1));
        assert_eq!(sink.saved(), [SavedState::from(&app.projects)]);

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
        app.selected = Some(1);

        app.handle_event(&char_key('r'), &mut services());

        let prompt = rename_prompt(&app);
        assert_eq!(prompt.kind, PromptKind::Rename(ProjectId(2)));
        assert_eq!(prompt.input.text, "two");
        assert_eq!(prompt.input.cursor, 3);
        assert!(prompt.errors.is_empty());
        assert_eq!(app.selected, Some(1));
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
        app.selected = Some(1);
        rename_with(&mut app, &mut services, "  second  ");

        enter(&mut app, &mut services);

        assert_eq!(app.mode, Mode::Browse);
        assert_eq!(app.projects.projects[1].name, "second");
        assert_eq!(app.projects.projects[0].name, "one");
        assert_eq!(app.selected, Some(1));
        assert_eq!(sink.saved(), [SavedState::from(&app.projects)]);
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

    // ---- remove ----

    use super::testing::FakeCounts;
    use crate::session_counts::StatusCounts;
    use std::collections::HashMap;

    /// Services over `sink` where project `id` has `working` working sessions.
    fn services_with_sessions(sink: &MemorySink, id: u64, working: u32) -> Services {
        let counts = StatusCounts {
            working,
            ..StatusCounts::default()
        };
        Services {
            counts: Box::new(FakeCounts(HashMap::from([(ProjectId(id), counts)]))),
            ..services_with(sink.clone())
        }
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
            app.selected = Some(1);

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
        let mut services = services_with_sessions(&sink, 1, 3);
        let mut app = app_over(&["/a/one"]);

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
        let sink = MemorySink::default();
        let mut services = services_with_sessions(&sink, 1, 1);
        let mut app = app_over(&["/a/one"]);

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
        app.selected = Some(1);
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
        assert_eq!(app.selected, Some(1));
        assert_eq!(app.projects.next_id, 4);
        assert_eq!(sink.saved(), [SavedState::from(&app.projects)]);
    }

    #[test]
    fn removing_the_last_project_selects_the_previous_and_the_only_one_selects_nothing() {
        let mut services = services();
        let mut app = app_over(&["/a/one", "/a/two"]);
        app.selected = Some(1);
        app.handle_event(&char_key('X'), &mut services);
        app.handle_event(&char_key('y'), &mut services);
        assert_eq!(app.selected, Some(0));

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

        services.counts = services_with_sessions(&sink, 1, 2).counts;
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
        assert_eq!(app.selected, Some(0));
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
        let sink = MemorySink::default();
        let mut services = services_with_sessions(&sink, 1, 0);
        let mut app = app_over(&["/a/one"]);
        app.handle_event(&char_key('X'), &mut services);
        app.notices.push(damaged_notice());

        app.handle_event(&char_key('n'), &mut services);

        assert!(app.notices.is_empty());
    }
}
