//! Main screen rendering.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::form::{FormFocus, SessionForm};
use super::keys::{Action, KeyBindings, SummaryState};
use super::{
    App, Mode, Notice, NoticeKind, Prompt, Selected, Services, confirm_delete_line,
    confirm_remove_line, confirm_stop_line,
};
use crate::projects::{Project, ProjectId};
use crate::session_counts::{SessionCounts, StatusCounts};
use crate::sessions::{Session, SessionId, SessionStatus};

/// Shown in the middle of the empty list.
const HINT: &str = "Add a project to begin";

/// Draws the main screen: the list area, the notice area, the input area, and the key summary on
/// the last row. No colors or text styles are used in this slice. Everything shown comes from
/// `app`; `_services` stays in the signature so the draw call keeps its shape.
pub fn render(frame: &mut Frame, app: &mut App, _services: &Services) {
    let area = frame.area();
    let notice_lines = wrapped_notice_lines(app, area.width);
    let notice_height = u16::try_from(notice_lines.len()).unwrap_or(u16::MAX);
    // Input modes: error lines above the input row, then the row itself. A removal waiting for
    // `y`: the question only. Nothing while browsing.
    let mut form_cursor = None;
    let input_lines = match &app.mode {
        Mode::Input(prompt) => wrapped_error_lines(prompt, area.width),
        Mode::ConfirmRemove(id) => wrapped_confirm_lines(app, *id, area.width),
        Mode::ConfirmStop(id) => wrapped_stop_lines(app, *id, area.width),
        Mode::ConfirmDelete(id) => wrapped_delete_lines(app, *id, area.width),
        Mode::NewSession(form) => {
            let (lines, cursor) = form_block(app, form, area.width);
            form_cursor = cursor;
            lines
        }
        Mode::Browse => Vec::new(),
    };
    let input_height = match &app.mode {
        Mode::Input(_) => u16::try_from(input_lines.len() + 1).unwrap_or(u16::MAX),
        Mode::ConfirmRemove(_)
        | Mode::ConfirmStop(_)
        | Mode::ConfirmDelete(_)
        | Mode::NewSession(_) => u16::try_from(input_lines.len()).unwrap_or(u16::MAX),
        Mode::Browse => 0,
    };

    let [list, notices, input, summary] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(notice_height),
        Constraint::Length(input_height),
        Constraint::Length(1),
    ])
    .areas(area);

    if app.projects.projects.is_empty() {
        render_hint(frame, list);
    } else {
        scroll_to_selection(app, usize::from(list.height));
        render_rows(frame, list, app);
    }
    frame.render_widget(
        Paragraph::new(notice_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        notices,
    );
    match &app.mode {
        Mode::Input(prompt) => render_input(frame, input, prompt, input_lines),
        Mode::ConfirmRemove(_) | Mode::ConfirmStop(_) | Mode::ConfirmDelete(_) => frame
            .render_widget(
                Paragraph::new(input_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
                input,
            ),
        Mode::NewSession(_) => render_form(frame, input, input_lines, form_cursor),
        Mode::Browse => {}
    }
    frame.render_widget(
        Paragraph::new(app.bindings.summary_for(summary_state(app))),
        summary,
    );
}

/// The inline error lines of `prompt`, wrapped to `width`.
fn wrapped_error_lines(prompt: &Prompt, width: u16) -> Vec<String> {
    prompt
        .errors
        .iter()
        .flat_map(|line| wrap(line, usize::from(width)))
        .collect()
}

/// M-CONFIRM for project `id`, wrapped to `width`; nothing when the project is gone.
fn wrapped_confirm_lines(app: &App, id: ProjectId, width: u16) -> Vec<String> {
    app.projects
        .index_of(id)
        .map(|index| {
            wrap(
                &confirm_remove_line(&app.projects.projects[index]),
                usize::from(width),
            )
        })
        .unwrap_or_default()
}

/// M-S-CONFIRM-STOP for session `id`, wrapped to `width`; nothing when the session is gone.
fn wrapped_stop_lines(app: &App, id: SessionId, width: u16) -> Vec<String> {
    app.sessions
        .get(id)
        .map(|session| wrap(&confirm_stop_line(&session.name), usize::from(width)))
        .unwrap_or_default()
}

/// M-S-CONFIRM-DELETE or -RUNNING for session `id`, wrapped to `width`; nothing when the session
/// is gone.
fn wrapped_delete_lines(app: &App, id: SessionId, width: u16) -> Vec<String> {
    app.sessions
        .get(id)
        .map(|session| {
            let running = session.status == SessionStatus::Working;
            wrap(
                &confirm_delete_line(&session.name, running),
                usize::from(width),
            )
        })
        .unwrap_or_default()
}

/// The error lines, then one row `<prompt><text>` that never wraps: a long text scrolls so the
/// cursor stays visible and the prompt stays put. The terminal cursor goes on the input cursor.
fn render_input(frame: &mut Frame, area: Rect, prompt: &Prompt, errors: Vec<String>) {
    let Some(row) = area.height.checked_sub(1) else {
        return;
    };
    let error_area = Rect::new(area.x, area.y, area.width, row);
    frame.render_widget(
        Paragraph::new(errors.into_iter().map(Line::from).collect::<Vec<_>>()),
        error_area,
    );

    let label = prompt.kind.label();
    let label_width = Span::raw(label).width();
    let room = usize::from(area.width).saturating_sub(label_width);
    let (visible, column) = prompt.input.window(room);
    let input_row = Rect::new(area.x, area.y + row, area.width, 1);
    frame.render_widget(Paragraph::new(format!("{label}{visible}")), input_row);

    let x = u16::try_from(label_width + column).unwrap_or(u16::MAX);
    if x < area.width {
        frame.set_cursor_position(Position::new(area.x + x, input_row.y));
    }
}

/// The rows of the new-session form block (contracts/main-screen.md "New-session form"): the
/// title, the tool, the name, the isolated line, then the shared-files warning and the inline
/// error lines; and where the terminal cursor goes (row and column inside the block) while the
/// name is focused. The name row is the only one that never wraps: it scrolls so the cursor stays
/// visible.
fn form_block(app: &App, form: &SessionForm, width: u16) -> (Vec<String>, Option<(usize, usize)>) {
    let width = usize::from(width);
    let project = app
        .projects
        .index_of(form.project)
        .map(|index| &app.projects.projects[index]);
    let name = project.map_or("", |project| project.name.as_str());
    let mut lines = wrap(&format!("New session in \"{name}\""), width);
    let marker = |focus| if form.focus == focus { "> " } else { "  " };
    let tool = form.chosen_tool().map_or("", |choice| choice.display_name);
    lines.push(format!("{}Tool: {tool}", marker(FormFocus::Tool)));
    let label = format!("{}Name: ", marker(FormFocus::Name));
    let label_width = Span::raw(label.as_str()).width();
    let (visible, column) = form.name.window(width.saturating_sub(label_width));
    let cursor = (form.focus == FormFocus::Name).then_some((lines.len(), label_width + column));
    lines.push(format!("{label}{visible}"));
    lines.push("  Isolated workspace: off (not available in this version)".to_string());
    if form.shared_warning {
        let path = project.map_or("", |project| project.path.as_str());
        lines.extend(wrap(
            &format!("Another agent is running in {path}; both agents will share its files."),
            width,
        ));
    }
    lines.extend(form.errors.iter().flat_map(|line| wrap(line, width)));
    (lines, cursor)
}

/// The form block, with the terminal cursor in the name text while the name is focused.
fn render_form(frame: &mut Frame, area: Rect, lines: Vec<String>, cursor: Option<(usize, usize)>) {
    frame.render_widget(
        Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        area,
    );
    let Some((row, column)) = cursor else {
        return;
    };
    let (Ok(row), Ok(column)) = (u16::try_from(row), u16::try_from(column)) else {
        return;
    };
    if row < area.height && column < area.width {
        frame.set_cursor_position(Position::new(area.x + column, area.y + row));
    }
}

/// Which key summary the bottom row shows.
pub(super) fn summary_state(app: &App) -> SummaryState {
    match &app.mode {
        Mode::Browse if app.projects.projects.is_empty() => SummaryState::BrowseEmpty,
        Mode::Browse => match app.selected {
            Some(Selected::Session(id)) => match app.sessions.get(id).map(|s| s.status) {
                Some(SessionStatus::Working) => SummaryState::BrowseWorking,
                Some(SessionStatus::Exited) => SummaryState::BrowseExited,
                None => SummaryState::Browse,
            },
            _ => SummaryState::Browse,
        },
        Mode::Input(_) => SummaryState::Input,
        Mode::NewSession(_) => SummaryState::NewSession,
        Mode::ConfirmRemove(_) => SummaryState::ConfirmRemove,
        Mode::ConfirmStop(_) => SummaryState::ConfirmStop,
        Mode::ConfirmDelete(_) => SummaryState::ConfirmDelete,
    }
}

/// Moves `app.offset` the least that shows the selected row in a window of `height` rows
/// (research P-13), then keeps the window from starting past `rows - height`. Both count visible
/// rows: headers and the sessions of unfolded projects (S-16).
fn scroll_to_selection(app: &mut App, height: usize) {
    let rows = app.visible_rows();
    let selected = app
        .selected
        .and_then(|selected| rows.iter().position(|row| *row == selected));
    if let Some(selected) = selected {
        if selected < app.offset {
            app.offset = selected;
        } else if height > 0 && selected >= app.offset + height {
            app.offset = selected + 1 - height;
        }
    }
    app.offset = app.offset.min(rows.len().saturating_sub(height));
}

/// One row per visible row from `app.offset`, as many as the list area has rows.
fn render_rows(frame: &mut Frame, list: Rect, app: &App) {
    let rows = app
        .visible_rows()
        .into_iter()
        .skip(app.offset)
        .take(usize::from(list.height));
    for (row, visible) in rows.enumerate() {
        let selected = app.selected == Some(visible);
        let line = match visible {
            Selected::Project(id) => app.projects.index_of(id).map(|index| {
                let project = &app.projects.projects[index];
                header_line(
                    project,
                    selected,
                    app.sessions.counts(project.id),
                    &app.bindings,
                    usize::from(list.width),
                )
            }),
            Selected::Session(id) => app.sessions.get(id).map(|session| {
                let stopping = app.stopping.contains_key(&session.id);
                session_line(session, selected, stopping, usize::from(list.width))
            }),
        };
        let Some(line) = line else {
            continue;
        };
        // `row < list.height`, so the conversion cannot fail.
        let y = list.y + u16::try_from(row).unwrap_or(0);
        // A paragraph without wrapping clips at the right edge of its area.
        frame.render_widget(Paragraph::new(line), Rect::new(list.x, y, list.width, 1));
    }
}

/// The row of a session (contracts/main-screen.md "Session row") for a list area `width` columns
/// wide: marker, four spaces of indent, status symbol and label, name, tool, and `project dir`.
/// A session that is being stopped adds `  stopping…` after `project dir`. A row that is too wide
/// first drops the tool, then cuts the name to a prefix and `…`; what is still too wide is clipped
/// by the paragraph.
fn session_line(session: &Session, selected: bool, stopping: bool, width: usize) -> String {
    let marker = if selected { "> " } else { "  " };
    let (symbol, label) = match session.status {
        SessionStatus::Working => ('●', "Working"),
        SessionStatus::Exited => ('○', "Exited"),
    };
    let head = format!("{marker}    {symbol} {label}  ");
    let tool = format!("  {}", session.tool.display_name());
    let tail = if stopping {
        "  project dir  stopping…"
    } else {
        "  project dir"
    };
    let name = Span::raw(session.name.as_str()).width();
    let with_tool = Span::raw(head.as_str()).width() + name + Span::raw(tool.as_str()).width();
    if with_tool + Span::raw(tail).width() <= width {
        return format!("{head}{}{tool}{tail}", session.name);
    }
    let available =
        width.saturating_sub(Span::raw(head.as_str()).width() + Span::raw(tail).width());
    format!("{head}{}{tail}", truncate_name(&session.name, available))
}

/// The header row of a project (contracts/main-screen.md "Group header row") for a list area
/// `width` columns wide: the name is cut first so the counts stay readable; what is still too
/// wide is clipped by the paragraph.
fn header_line(
    project: &Project,
    selected: bool,
    counts: StatusCounts,
    bindings: &KeyBindings,
    width: usize,
) -> String {
    let marker = if selected { "> " } else { "  " };
    let fold = if project.folded { '▸' } else { '▾' };
    let mut tail = format!(
        "  Starting {}  Working {}  Waiting {}  Idle {}  Exited {}",
        counts.starting, counts.working, counts.waiting, counts.idle, counts.exited,
    );
    if !project.repository {
        tail.push_str("  no isolation");
    }
    if counts.total() == 0 {
        let key = bindings.key_for(Action::NewSession).unwrap_or_default();
        tail.push_str(&format!("  no sessions · {key} New session"));
    }
    // Marker, fold sign, and the space after it take 4 columns.
    let available = width.saturating_sub(4 + Span::raw(&tail).width());
    let name = truncate_name(&project.name, available);
    format!("{marker}{fold} {name}{tail}")
}

/// `name` if it fits in `available` columns; otherwise its longest prefix of at most
/// `available - 1` columns followed by `…`, or just `…` when `available < 2`. A wide character
/// is never split.
fn truncate_name(name: &str, available: usize) -> String {
    if Span::raw(name).width() <= available {
        return name.to_string();
    }
    let room = available.saturating_sub(1);
    let mut cut = String::new();
    let mut used = 0;
    if available >= 2 {
        for ch in name.chars() {
            let ch_width = Span::raw(ch.to_string()).width();
            if used + ch_width > room {
                break;
            }
            used += ch_width;
            cut.push(ch);
        }
    }
    cut.push('…');
    cut
}

/// Places the hint at row `floor((height - 1) / 2)` and column `floor((width - 22) / 2)` of `list`.
fn render_hint(frame: &mut Frame, list: Rect) {
    if list.height == 0 {
        return;
    }
    let hint_width = u16::try_from(Span::raw(HINT).width()).unwrap_or(u16::MAX);
    let row = (list.height - 1) / 2;
    let column = list.width.saturating_sub(hint_width) / 2;
    let area = Rect::new(
        list.x + column,
        list.y + row,
        hint_width.min(list.width - column),
        1,
    );
    frame.render_widget(Paragraph::new(HINT), area);
}

/// Every notice line wrapped to `width`, ordered by kind: `DamagedState`, `StateWrite`,
/// `HostQuery`, `Session`, `Project`, `MissingTools`.
fn wrapped_notice_lines(app: &App, width: u16) -> Vec<String> {
    const ORDER: [NoticeKind; 6] = [
        NoticeKind::DamagedState,
        NoticeKind::StateWrite,
        NoticeKind::HostQuery,
        NoticeKind::Session,
        NoticeKind::Project,
        NoticeKind::MissingTools,
    ];
    ORDER
        .into_iter()
        .flat_map(|kind| app.notices.iter().filter(move |notice| notice.kind == kind))
        .flat_map(|notice: &Notice| notice.lines.iter())
        .flat_map(|line| wrap(line, usize::from(width)))
        .collect()
}

/// Greedy word wrap: a line breaks at the last space that fits. A word wider than `width`
/// is split at the width. An empty line stays one empty line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let word_width = Span::raw(word).width();
        if current_width > 0 && current_width + 1 + word_width <= width {
            current.push(' ');
            current.push_str(word);
            current_width += 1 + word_width;
            continue;
        }
        if current_width > 0 {
            lines.push(std::mem::take(&mut current));
        }
        let mut rest = word;
        while Span::raw(rest).width() > width {
            let split = split_at_width(rest, width);
            lines.push(rest[..split].to_string());
            rest = &rest[split..];
        }
        current = rest.to_string();
        current_width = Span::raw(rest).width();
    }
    if current_width > 0 || lines.is_empty() {
        lines.push(current);
    }
    lines
}

/// Byte index after the longest prefix of `text` that is at most `width` columns wide
/// (at least one character, so the caller always makes progress).
fn split_at_width(text: &str, width: usize) -> usize {
    let mut used = 0;
    for (index, ch) in text.char_indices() {
        let ch_width = Span::raw(ch.to_string()).width();
        if used + ch_width > width && index > 0 {
            return index;
        }
        used += ch_width;
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::ToolPresence;
    use crate::projects::name::NameError;
    use crate::projects::{ProjectId, ProjectList};
    use crate::sessions::stop::{SessionTiming, StopThen, Stopping};
    use crate::sessions::{SessionId, SessionStatus};
    use crate::store::DamagedCopy;
    use crate::ui::Selected;
    use crate::ui::testing::{select_index, selected_index, services, sessions};
    use crate::ui::{Dismiss, name_error_lines};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::Duration;

    /// Pads each expected line with blanks to the screen width, as the buffer holds them.
    fn screen(width: usize, lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| format!("{line:<width$}")).collect()
    }

    fn draw(app: &App, width: u16, height: u16) -> Terminal<TestBackend> {
        draw_with(app, &services(), width, height)
    }

    fn draw_with(app: &App, services: &Services, width: u16, height: u16) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut app = app.clone();
        terminal
            .draw(|frame| render(frame, &mut app, services))
            .unwrap();
        terminal
    }

    /// An app listing `(path, repository, folded)` in order, the project at `selected` selected.
    fn app_with_projects(projects: &[(&str, bool, bool)], selected: usize) -> App {
        let mut list = ProjectList::default();
        for &(path, repository, folded) in projects {
            list = list.with_added(path, repository).unwrap();
            if folded {
                let id = ProjectId(list.next_id - 1);
                list = list.with_toggled_fold(id);
            }
        }
        let mut app = App::with_projects(Vec::new(), list);
        select_index(&mut app, selected);
        app
    }

    #[test]
    fn empty_main_screen_at_40x7() {
        let terminal = draw(&App::default(), 40, 7);
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn hint_is_recentered_after_a_resize() {
        let mut app = App::default();
        let mut terminal = draw(&app, 40, 7);
        terminal.backend_mut().resize(50, 7);
        terminal
            .draw(|frame| render(frame, &mut app, &services()))
            .unwrap();
        terminal.backend().assert_buffer_lines(screen(
            50,
            &[
                "",
                "",
                "              Add a project to begin",
                "",
                "",
                "",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn key_summary_stays_on_the_last_row_when_the_height_changes() {
        let terminal = draw(&App::default(), 30, 10);
        // List height 9 → hint row 4; width 30 → hint column 4.
        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "",
                "",
                "",
                "",
                "    Add a project to begin",
                "",
                "",
                "",
                "",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn notices_take_rows_above_the_key_summary() {
        let notice = Notice {
            kind: NoticeKind::MissingTools,
            lines: vec!["Something is missing".to_string()],
            dismiss: Dismiss::Never,
        };
        let terminal = draw(&App::new(vec![notice]), 40, 7);
        // List height 5 → hint row 2.
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "Something is missing",
                "a Add project  q Quit",
            ],
        ));
    }

    /// Claude Code then Antigravity; `true` means the tool was found.
    fn app_with_tools(claude: bool, antigravity: bool) -> App {
        let presence = |display_name, command, installed: bool| ToolPresence {
            display_name,
            command,
            found: installed.then(|| std::path::PathBuf::from("/usr/bin").join(command)),
        };
        let tools = [
            presence("Claude Code", "claude", claude),
            presence("Antigravity", "antigravity", antigravity),
        ];
        App::new(Notice::missing_tools(&tools).into_iter().collect())
    }

    #[test]
    fn antigravity_missing_at_60x8() {
        let terminal = draw(&app_with_tools(true, false), 60, 8);
        // List height 5 → hint row 2; width 60 → hint column 19.
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "",
                "                   Add a project to begin",
                "",
                "",
                "Antigravity (antigravity) not found: sessions using",
                "Antigravity cannot be created; install it and restart oxherd",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn claude_code_missing_at_60x8() {
        let terminal = draw(&app_with_tools(false, true), 60, 8);
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "",
                "                   Add a project to begin",
                "",
                "",
                "Claude Code (claude) not found: sessions using Claude Code",
                "cannot be created; install it and restart oxherd",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn neither_tool_found_wraps_at_60_columns() {
        let terminal = draw(&app_with_tools(false, false), 60, 9);
        // List height 5 → hint row 2.
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "",
                "                   Add a project to begin",
                "",
                "",
                "No supported agent tool found (Claude Code: claude,",
                "Antigravity: antigravity): no sessions can be created;",
                "install Claude Code or Antigravity and restart oxherd",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn both_tools_found_adds_no_rows() {
        let terminal = draw(&app_with_tools(true, true), 40, 7);
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn damaged_and_missing_tool_notices_wrap_at_60x9_with_damaged_first() {
        let copy = DamagedCopy {
            path: std::path::PathBuf::from("/s/oxherd/state.json.damaged-20261214T090807Z"),
            error: "expected value at line 1 column 1".to_string(),
        };
        // The missing-tools notice is queued first on purpose: the contract orders by kind.
        let mut app = app_with_tools(true, false);
        app.notices.push(Notice::damaged_state(&copy));

        let terminal = draw(&app, 60, 9);

        // List height 3 → hint row 1; width 60 → hint column 19.
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "                   Add a project to begin",
                "",
                "Saved state could not be read; defaults were loaded. Damaged",
                "copy kept at /s/oxherd/state.json.damaged-20261214T090807Z",
                "expected value at line 1 column 1",
                "Antigravity (antigravity) not found: sessions using",
                "Antigravity cannot be created; install it and restart oxherd",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn a_dismissed_damaged_notice_gives_its_rows_back() {
        use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let copy = DamagedCopy {
            path: std::path::PathBuf::from("/s/state.json.damaged-x"),
            error: "bad".to_string(),
        };
        let mut app = App::new(vec![Notice::damaged_state(&copy)]);
        app.handle_event(
            &Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
            &mut services(),
        );

        draw(&app, 40, 7).backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "",
                "a Add project  q Quit",
            ],
        ));
    }

    #[test]
    fn damaged_state_notice_is_drawn_above_missing_tools() {
        let notice = |kind, text: &str| Notice {
            kind,
            lines: vec![text.to_string()],
            dismiss: Dismiss::Never,
        };
        let app = App::new(vec![
            notice(NoticeKind::MissingTools, "tools"),
            notice(NoticeKind::DamagedState, "damaged"),
        ]);
        assert_eq!(wrapped_notice_lines(&app, 40), ["damaged", "tools"]);
    }

    /// All orderings of `items`.
    fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut all = Vec::new();
        for i in 0..items.len() {
            let mut rest = items.to_vec();
            let first = rest.remove(i);
            for mut tail in permutations(&rest) {
                tail.insert(0, first.clone());
                all.push(tail);
            }
        }
        all
    }

    #[test]
    fn every_queue_order_of_the_four_notice_kinds_draws_in_contract_order() {
        let notice = |kind, text: &str| Notice {
            kind,
            lines: vec![text.to_string()],
            dismiss: Dismiss::OnNextNonQuitKey,
        };
        let queued = [
            notice(NoticeKind::DamagedState, "damaged"),
            notice(NoticeKind::StateWrite, "write"),
            notice(NoticeKind::Project, "project"),
            notice(NoticeKind::MissingTools, "tools"),
        ];
        let orders = permutations(&queued);
        assert_eq!(orders.len(), 24);
        for order in orders {
            let terminal = draw(&App::new(order.clone()), 60, 9);
            // List height 4 → hint row 1; width 60 → hint column 19.
            terminal.backend().assert_buffer_lines(screen(
                60,
                &[
                    "",
                    "                   Add a project to begin",
                    "",
                    "",
                    "damaged",
                    "write",
                    "project",
                    "tools",
                    "a Add project  q Quit",
                ],
            ));
        }
    }

    #[test]
    fn wrap_breaks_at_word_boundaries() {
        assert_eq!(
            wrap(
                "Antigravity (antigravity) not found: sessions using Antigravity cannot",
                60
            ),
            [
                "Antigravity (antigravity) not found: sessions using",
                "Antigravity cannot"
            ]
        );
    }

    #[test]
    fn wrap_keeps_a_line_that_fits_exactly() {
        let text = "x".repeat(10);
        assert_eq!(wrap(&text, 10), [text]);
    }

    #[test]
    fn wrap_splits_a_word_wider_than_the_width() {
        assert_eq!(wrap("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
    }

    #[test]
    fn wrap_keeps_an_empty_line() {
        assert_eq!(wrap("", 10), [""]);
    }

    // ---- group headers ----

    const SUMMARY_BROWSE: &str =
        "a Add project  n New session  ↑↓ Select  f Fold  r Rename  X Remove  q Quit";
    const SUMMARY_WORKING: &str =
        "n New session  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  q Quit";
    const SUMMARY_EXITED: &str = "n New session  X Delete  ↑↓ Select  f Fold  q Quit";
    const SUMMARY_FORM: &str = "Enter Create  Tab Next field  Esc Cancel";

    #[test]
    fn two_projects_at_110x8_as_in_the_contract() {
        // `api` is a selected repository; `notes` is a folded non-repository.
        let app = app_with_projects(
            &[
                ("/home/dev/code/api", true, false),
                ("/home/dev/notes", false, true),
            ],
            0,
        );

        draw(&app, 110, 8).backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "  ▸ notes  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session",
                "",
                "",
                "",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_project_with_sessions_shows_its_counts_and_no_empty_marker() {
        let app = app_with_projects(&[("/home/dev/web", true, false)], 0);
        let app = App {
            sessions: sessions(&[
                (1, 1, "a", SessionStatus::Working),
                (2, 1, "b", SessionStatus::Working),
                (3, 1, "c", SessionStatus::Working),
            ]),
            ..app
        };

        let terminal = draw_with(&app, &services(), 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ web  Starting 0  Working 3  Waiting 0  Idle 0  Exited 0",
                "      ● Working  a  Claude Code  project dir",
                "      ● Working  b  Claude Code  project dir",
                "      ● Working  c  Claude Code  project dir",
                "",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_folded_header_still_shows_its_counts() {
        let app = app_with_projects(&[("/home/dev/web", true, true)], 0);
        let app = App {
            sessions: sessions(&[
                (1, 1, "a", SessionStatus::Exited),
                (2, 1, "b", SessionStatus::Exited),
            ]),
            ..app
        };

        let terminal = draw_with(&app, &services(), 80, 3);

        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "> ▸ web  Starting 0  Working 0  Waiting 0  Idle 0  Exited 2",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn the_hint_is_drawn_only_when_the_list_is_empty() {
        let app = app_with_projects(&[("/home/dev/web", true, false)], 0);
        let rows = draw(&app, 110, 8);
        let text: String = rows
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(!text.contains("Add a project to begin"), "{text}");
    }

    #[test]
    fn rows_start_at_the_offset() {
        let mut app = app_with_projects(
            &[
                ("/a/one", true, false),
                ("/a/two", true, false),
                ("/a/three", true, false),
            ],
            2,
        );
        app.offset = 1;

        let terminal = draw(&app, 110, 3);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ two  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "> ▾ three  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_header_wider_than_the_screen_is_clipped_and_never_wraps() {
        let app = app_with_projects(&[("/a/one", true, false), ("/a/two", true, false)], 0);

        let terminal = draw(&app, 30, 4);

        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 0",
                "  ▾ …  Starting 0  Working 0",
                "",
                "a Add project  n New session",
            ],
        ));
    }

    // ---- input area ----

    use crate::projects::path::PathError;
    use crate::ui::Prompt;
    use crate::ui::input::TextInput;

    fn add_prompt(text: &str, errors: Vec<String>) -> Prompt {
        Prompt {
            input: TextInput::with_text(text.to_string()),
            errors,
            ..Prompt::add_path()
        }
    }

    fn with_input(mut app: App, prompt: Prompt) -> App {
        app.mode = Mode::Input(prompt);
        app
    }

    #[test]
    fn add_input_open_after_a_failed_confirm_at_110x8() {
        let errors = PathError::Unresolvable {
            attempted: std::path::PathBuf::from("/home/dev/code/nope"),
            os: "No such file or directory (os error 2)".to_string(),
        }
        .lines();
        let app = with_input(
            app_with_projects(&[("/home/dev/code/api", true, false)], 0),
            add_prompt("~/code/nope", errors),
        );

        let mut terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "",
                "",
                "",
                "Cannot open /home/dev/code/nope. No project was added. Check the path and press Enter, or press Esc to cancel.",
                "No such file or directory (os error 2)",
                "Add project path: ~/code/nope",
                "Enter Confirm  Esc Cancel",
            ],
        ));
        assert!(terminal.backend().cursor_visible());
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(29, 6));
    }

    #[test]
    fn an_open_input_with_no_error_is_one_row_above_the_summary() {
        let app = with_input(App::default(), add_prompt("~/co", Vec::new()));

        let mut terminal = draw(&app, 40, 7);

        // List height 5 → hint row 2.
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "Add project path: ~/co",
                "Enter Confirm  Esc Cancel",
            ],
        ));
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(22, 5));
    }

    #[test]
    fn an_input_wider_than_the_screen_scrolls_with_the_cursor_visible() {
        let app = with_input(
            App::default(),
            add_prompt("/very/long/path/to/some/where/deep", Vec::new()),
        );

        let mut terminal = draw(&app, 40, 7);

        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "Add project path: th/to/some/where/deep",
                "Enter Confirm  Esc Cancel",
            ],
        ));
        // The prompt stays; the cursor is on the last column.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(39, 5));
    }

    #[test]
    fn the_cursor_follows_an_edit_in_the_middle_of_the_text() {
        let mut prompt = add_prompt("~/code/api", Vec::new());
        prompt.input.cursor = 2;
        let app = with_input(App::default(), prompt);

        let mut terminal = draw(&app, 40, 7);

        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(20, 5));
    }

    #[test]
    fn long_inline_errors_wrap_above_the_input_row_and_below_the_notices() {
        let notice = Notice {
            kind: NoticeKind::MissingTools,
            lines: vec!["Something is missing".to_string()],
            dismiss: Dismiss::Never,
        };
        let app = with_input(
            App::new(vec![notice]),
            add_prompt("", PathError::Empty.lines()),
        );

        let terminal = draw(&app, 60, 9);

        // List height 9 − 1 notice − 3 input rows − 1 summary = 4 → hint row 1.
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "                   Add a project to begin",
                "",
                "",
                "Something is missing",
                "No path entered. No project was added. Type a directory path",
                "and press Enter, or press Esc to cancel.",
                "Add project path:",
                "Enter Confirm  Esc Cancel",
            ],
        ));
    }

    #[test]
    fn no_cursor_is_shown_while_browsing() {
        let app = app_with_projects(&[("/home/dev/code/api", true, false)], 0);

        let terminal = draw(&app, 110, 8);

        assert!(!terminal.backend().cursor_visible());
    }

    // ---- truncation and scrolling ----

    const LONG_NAME: &str = "a-really-long-project-directory-name-for-tests";

    #[test]
    fn a_long_name_is_truncated_with_an_ellipsis_at_110_columns() {
        let app = app_with_projects(
            &[
                (&format!("/home/dev/{LONG_NAME}"), true, false),
                ("/home/dev/web", true, false),
            ],
            1,
        );
        let app = App {
            sessions: sessions(&[
                (1, 2, "a", SessionStatus::Working),
                (2, 2, "b", SessionStatus::Working),
                (3, 2, "c", SessionStatus::Working),
            ]),
            ..app
        };

        let terminal = draw_with(&app, &services(), 110, 4);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ a-really-long-project-di…  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "> ▾ web  Starting 0  Working 3  Waiting 0  Idle 0  Exited 0",
                "      ● Working  a  Claude Code  project dir",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn at_80_columns_the_name_is_an_ellipsis_and_the_row_is_clipped() {
        let app = app_with_projects(&[(&format!("/home/dev/{LONG_NAME}"), true, false)], 0);

        let terminal = draw(&app, 80, 2);

        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "> ▾ …  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New s",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_name_that_fits_exactly_is_not_truncated() {
        // 4 + 3 + 81 columns.
        let app = app_with_projects(&[("/a/web", true, false)], 0);

        let terminal = draw(&app, 88, 2);

        terminal.backend().assert_buffer_lines(screen(
            88,
            &[
                "> ▾ web  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_wide_character_is_never_split_by_the_cut() {
        // Ten two-column characters at width 99: available = 99 - 4 - 81 = 14, so the prefix may
        // use 13 columns: six wide characters (12), then `…`; the 13th column stays blank.
        let app = app_with_projects(&[("/a/界界界界界界界界界界", true, false)], 0);

        let terminal = draw(&app, 99, 2);

        let buffer = terminal.backend().buffer();
        let mut row = String::new();
        let mut skip = 0;
        for x in 0..99 {
            if skip > 0 {
                // The cell after a wide character belongs to it.
                skip -= 1;
                continue;
            }
            let symbol = buffer[(x, 0)].symbol();
            skip = Span::raw(symbol).width().saturating_sub(1);
            row.push_str(symbol);
        }
        assert!(row.starts_with("> ▾ 界界界界界界…  Starting 0"), "{row}");
    }

    /// An app listing `count` projects `p1`, `p2`, …, the one at `selected` selected.
    fn app_with_count(count: usize, selected: usize) -> App {
        let projects: Vec<(String, bool, bool)> = (1..=count)
            .map(|n| (format!("/a/p{n}"), true, false))
            .collect();
        let refs: Vec<(&str, bool, bool)> = projects
            .iter()
            .map(|(path, repository, folded)| (path.as_str(), *repository, *folded))
            .collect();
        app_with_projects(&refs, selected)
    }

    /// Draws `app` into `terminal` (kept between calls, as the run loop does) and returns the
    /// names of the header rows, in order.
    fn redraw(terminal: &mut Terminal<TestBackend>, app: &mut App) -> Vec<String> {
        terminal
            .draw(|frame| render(frame, app, &services()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        (0..area.height)
            .filter_map(|y| {
                let row: String = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
                let after_fold: String = row.chars().skip(4).collect();
                after_fold.split_whitespace().next().map(str::to_string)
            })
            .filter(|name| name.starts_with('p'))
            .collect()
    }

    #[test]
    fn scrolling_down_then_up_moves_the_window_one_row_per_step() {
        // 3 list rows over 5 projects.
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_count(5, 0);

        let steps = [
            (0, 0, ["p1", "p2", "p3"]),
            (1, 0, ["p1", "p2", "p3"]),
            (2, 0, ["p1", "p2", "p3"]),
            (3, 1, ["p2", "p3", "p4"]),
            (4, 2, ["p3", "p4", "p5"]),
            (3, 2, ["p3", "p4", "p5"]),
            (2, 2, ["p3", "p4", "p5"]),
            (1, 1, ["p2", "p3", "p4"]),
            (0, 0, ["p1", "p2", "p3"]),
        ];
        for (selected, offset, names) in steps {
            select_index(&mut app, selected);
            assert_eq!(
                redraw(&mut terminal, &mut app),
                names,
                "selected {selected}"
            );
            assert_eq!(app.offset, offset, "selected {selected}");
        }
    }

    #[test]
    fn growing_the_window_clamps_the_offset_back() {
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_count(5, 4);
        redraw(&mut terminal, &mut app);
        assert_eq!(app.offset, 2);

        terminal.backend_mut().resize(110, 8);
        let names = redraw(&mut terminal, &mut app);

        assert_eq!(app.offset, 0);
        assert_eq!(names, ["p1", "p2", "p3", "p4", "p5"]);
    }

    #[test]
    fn shrinking_the_window_keeps_the_selection_visible() {
        let mut terminal = Terminal::new(TestBackend::new(110, 8)).unwrap();
        let mut app = app_with_count(5, 4);
        redraw(&mut terminal, &mut app);
        assert_eq!(app.offset, 0);

        terminal.backend_mut().resize(110, 3);
        let names = redraw(&mut terminal, &mut app);

        assert_eq!(names, ["p4", "p5"]);
        assert_eq!(app.offset, 3);
    }

    #[test]
    fn a_list_area_of_height_zero_draws_no_header_and_keeps_the_selection() {
        let mut terminal = Terminal::new(TestBackend::new(110, 1)).unwrap();
        let mut app = app_with_count(3, 2);

        let names = redraw(&mut terminal, &mut app);

        assert!(names.is_empty());
        assert_eq!(selected_index(&app), Some(2));
        terminal
            .backend()
            .assert_buffer_lines(screen(110, &[SUMMARY_BROWSE]));
    }

    /// One project `p1` with `sessions` sessions `s1`, `s2`, … and, optionally, a second project
    /// `p2` after them; the rows are drawn by `redraw_rows`.
    fn app_with_session_rows(sessions_of_p1: u64, second_project: bool) -> App {
        let mut projects = vec![("/a/p1", true, false)];
        if second_project {
            projects.push(("/a/p2", true, false));
        }
        let mut app = app_with_projects(&projects, 0);
        let rows: Vec<(u64, u64, String)> = (1..=sessions_of_p1)
            .map(|n| (n, 1, format!("s{n}")))
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(id, project, name)| (*id, *project, name.as_str(), SessionStatus::Working))
            .collect();
        app.sessions = sessions(&rows);
        app
    }

    /// Draws `app` and returns the first word after the marker, indent and symbol of each
    /// non-empty list row.
    fn redraw_rows(terminal: &mut Terminal<TestBackend>, app: &mut App) -> Vec<String> {
        terminal
            .draw(|frame| render(frame, app, &services()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        (0..area.height.saturating_sub(1))
            .filter_map(|y| {
                let row: String = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
                let words: Vec<&str> = row.split_whitespace().collect();
                match words.as_slice() {
                    [] => None,
                    // `> ▾ p1 Starting …` or `▾ p1 …`
                    [
                        ..,
                        "Starting",
                        _,
                        "Working",
                        _,
                        "Waiting",
                        _,
                        "Idle",
                        _,
                        "Exited",
                        _,
                    ]
                    | [.., "sessions", "·", "n", "New", "session"] => words
                        .iter()
                        .find(|word| word.starts_with('p'))
                        .map(|word| (*word).to_string()),
                    // `> ● Working s3 Claude Code project dir`
                    _ => words
                        .iter()
                        .find(|word| word.starts_with('s') && word.len() <= 3)
                        .map(|word| (*word).to_string()),
                }
            })
            .collect()
    }

    #[test]
    fn scrolling_counts_session_rows_and_moves_one_row_per_step() {
        // 3 list rows over p1 + 5 sessions + p2 = 7 rows.
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_session_rows(5, true);

        let rows = app.visible_rows();
        assert_eq!(rows.len(), 7);
        let steps: [(usize, usize, [&str; 3]); 8] = [
            (0, 0, ["p1", "s1", "s2"]),
            (2, 0, ["p1", "s1", "s2"]),
            (3, 1, ["s1", "s2", "s3"]),
            (5, 3, ["s3", "s4", "s5"]),
            (6, 4, ["s4", "s5", "p2"]),
            (4, 4, ["s4", "s5", "p2"]),
            (3, 3, ["s3", "s4", "s5"]),
            (0, 0, ["p1", "s1", "s2"]),
        ];
        for (selected, offset, names) in steps {
            app.selected = Some(rows[selected]);
            assert_eq!(
                redraw_rows(&mut terminal, &mut app),
                names,
                "selected row {selected}"
            );
            assert_eq!(app.offset, offset, "selected row {selected}");
        }
    }

    #[test]
    fn folding_shrinks_the_rows_and_clamps_the_offset() {
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_session_rows(5, true);
        app.selected = Some(Selected::Project(ProjectId(2)));
        redraw_rows(&mut terminal, &mut app);
        assert_eq!(app.offset, 4);

        app.projects = app.projects.with_toggled_fold(ProjectId(1));
        let names = redraw_rows(&mut terminal, &mut app);

        // Two rows are left; the window starts at 0 and shows both.
        assert_eq!(app.offset, 0);
        assert_eq!(names, ["p1", "p2"]);
    }

    #[test]
    fn a_selected_session_row_is_marked_and_its_header_is_not() {
        let mut terminal = Terminal::new(TestBackend::new(110, 5)).unwrap();
        let mut app = app_with_session_rows(2, false);
        app.selected = Some(Selected::Session(SessionId(2)));

        terminal
            .draw(|frame| render(frame, &mut app, &services()))
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                "      ● Working  s1  Claude Code  project dir",
                ">     ● Working  s2  Claude Code  project dir",
                "",
                SUMMARY_WORKING,
            ],
        ));
    }

    #[test]
    fn an_exited_session_row_uses_the_hollow_symbol() {
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_session_rows(1, false);
        app.sessions = app
            .sessions
            .with_status(&[(SessionId(1), SessionStatus::Exited)]);

        terminal
            .draw(|frame| render(frame, &mut app, &services()))
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
                "      ○ Exited  s1  Claude Code  project dir",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn the_sessions_of_a_folded_project_are_not_drawn() {
        let mut terminal = Terminal::new(TestBackend::new(110, 4)).unwrap();
        let mut app = app_with_session_rows(2, false);
        app.projects = app.projects.with_toggled_fold(ProjectId(1));

        terminal
            .draw(|frame| render(frame, &mut app, &services()))
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▸ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    // ---- rename and removal ----

    const HEADER_API: &str =
        "> ▾ api  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session";
    const SUMMARY_INPUT: &str = "Enter Confirm  Esc Cancel";
    const SUMMARY_CONFIRM: &str = "y Remove  any other key Cancel";

    fn api_app() -> App {
        app_with_projects(&[("/home/dev/code/api", true, false)], 0)
    }

    fn rename_prompt(text: &str, errors: Vec<String>) -> Prompt {
        Prompt {
            input: TextInput::with_text(text.to_string()),
            errors,
            ..Prompt::rename(ProjectId(1), "api")
        }
    }

    #[test]
    fn rename_input_open_pre_filled_at_110x8() {
        let mut app = api_app();
        app.mode = Mode::Input(Prompt::rename(ProjectId(1), "api"));

        let mut terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "",
                "",
                "",
                "Rename project: api",
                SUMMARY_INPUT,
            ],
        ));
        assert!(terminal.backend().cursor_visible());
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(19, 6));
    }

    #[test]
    fn a_rename_error_sits_above_the_input_row_at_110_columns() {
        let cases: [(NameError, Vec<&str>); 3] = [
            (
                NameError::Empty,
                vec![
                    "The name is empty. The name \"api\" was kept. Type a name and press Enter, or press Esc to cancel.",
                ],
            ),
            (
                NameError::ControlCharacters,
                vec![
                    "The name contains control characters. The name \"api\" was kept. Remove them and press Enter, or press Esc to",
                    "cancel.",
                ],
            ),
            (
                NameError::TooLong { length: 256 },
                vec![
                    "The name is longer than 255 characters (256). The name \"api\" was kept. Shorten it and press Enter, or press",
                    "Esc to cancel.",
                ],
            ),
        ];
        for (error, expected_errors) in cases {
            let mut app = api_app();
            app.mode = Mode::Input(rename_prompt("new", name_error_lines(error, "api")));

            let terminal = draw(&app, 110, 8);

            // Header, blanks to fill the list, the error lines, the input row, the summary.
            let blanks = 8 - 1 - expected_errors.len() - 2;
            let mut expected = vec![HEADER_API];
            expected.extend(std::iter::repeat_n("", blanks));
            expected.extend(expected_errors);
            expected.push("Rename project: new");
            expected.push(SUMMARY_INPUT);
            terminal
                .backend()
                .assert_buffer_lines(screen(110, &expected));
        }
    }

    #[test]
    fn the_confirmation_wraps_at_60_columns_with_no_input_row_and_no_cursor() {
        let mut app = app_with_projects(
            &[(
                "/home/dev/workspaces/customer-portal/backend/services/api",
                true,
                false,
            )],
            0,
        );
        app.mode = Mode::ConfirmRemove(ProjectId(1));

        let terminal = draw(&app, 60, 9);

        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                // At 60 columns the name is reduced to `…` and the row is clipped.
                "> ▾ …  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  n",
                "",
                "",
                "",
                "",
                "Remove project \"api\" from oxherd? Files in",
                "/home/dev/workspaces/customer-portal/backend/services/api",
                "are not touched.",
                SUMMARY_CONFIRM,
            ],
        ));
        assert!(!terminal.backend().cursor_visible());
    }

    #[test]
    fn the_confirmation_of_a_vanished_project_draws_no_rows() {
        let mut app = api_app();
        app.mode = Mode::ConfirmRemove(ProjectId(9));

        let terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[HEADER_API, "", "", "", "", "", "", SUMMARY_CONFIRM],
        ));
    }

    #[test]
    fn each_mode_shows_its_key_summary_and_browse_comes_back() {
        let mut app = api_app();
        let last_row = |app: &App| draw(app, 110, 8).backend().buffer().clone();
        let summary = |app: &App| {
            let buffer = last_row(app);
            (0..110u16)
                .map(|x| buffer[(x, 7)].symbol().to_string())
                .collect::<String>()
        };

        assert_eq!(summary(&app), format!("{SUMMARY_BROWSE:<110}"));
        app.mode = Mode::Input(Prompt::rename(ProjectId(1), "api"));
        assert_eq!(summary(&app), format!("{SUMMARY_INPUT:<110}"));
        app.mode = Mode::ConfirmRemove(ProjectId(1));
        assert_eq!(summary(&app), format!("{SUMMARY_CONFIRM:<110}"));
        app.mode = Mode::Browse;
        assert_eq!(summary(&app), format!("{SUMMARY_BROWSE:<110}"));
        assert_eq!(
            summary(&App::default()),
            format!("{:<110}", "a Add project  q Quit")
        );
    }

    #[test]
    fn the_refusal_notice_is_drawn_above_the_key_summary() {
        let mut app = api_app();
        let notice = Notice::remove_refused(&app.projects.projects[0], 3);
        app.notices.push(notice);

        let terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "",
                "",
                "",
                "Cannot remove \"api\": it has 3 sessions. Nothing was changed. Delete its sessions first.",
                SUMMARY_BROWSE,
            ],
        ));
    }

    // ---- session rows, counts and the new-session form (003, US1) ----

    use crate::sessions::ToolId;
    use crate::ui::form::{FormFocus, SessionForm, ToolChoice};
    use ratatui::layout::Position;

    fn claude() -> ToolChoice {
        ToolChoice {
            id: ToolId::ClaudeCode,
            display_name: "Claude Code",
        }
    }

    fn form_app(shared_warning: bool) -> App {
        let mut app = api_app();
        app.mode = Mode::NewSession(SessionForm::new(
            ProjectId(1),
            vec![claude()],
            "session-1".to_string(),
            shared_warning,
        ));
        app
    }

    fn form_mut(app: &mut App) -> &mut SessionForm {
        match &mut app.mode {
            Mode::NewSession(form) => form,
            other => panic!("not the form: {other:?}"),
        }
    }

    /// A project of one session row at `width` columns: `row` is the whole session row.
    fn session_row_at(width: u16, name: &str, status: SessionStatus) -> String {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, name, status)]);
        app.selected = Some(Selected::Session(SessionId(1)));
        let terminal = draw(&app, width, 4);
        let buffer = terminal.backend().buffer();
        let mut row = String::new();
        let mut skip = 0;
        for x in 0..width {
            if skip > 0 {
                // The cell after a wide character belongs to it.
                skip -= 1;
                continue;
            }
            let symbol = buffer[(x, 1)].symbol();
            skip = Span::raw(symbol).width().saturating_sub(1);
            row.push_str(symbol);
        }
        row
    }

    #[test]
    fn one_project_with_a_running_and_an_exited_session_at_110x12_as_in_the_contract() {
        let mut app = app_with_projects(
            &[
                ("/home/dev/code/api", true, false),
                ("/home/dev/notes", false, true),
            ],
            0,
        );
        app.sessions = sessions(&[
            (1, 1, "fix-login", SessionStatus::Exited),
            (2, 1, "session-1", SessionStatus::Working),
        ]);
        app.selected = Some(Selected::Session(SessionId(2)));

        let terminal = draw(&app, 110, 12);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ api  Starting 0  Working 1  Waiting 0  Idle 0  Exited 1",
                "      ○ Exited  fix-login  Claude Code  project dir",
                ">     ● Working  session-1  Claude Code  project dir",
                "  ▸ notes  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no isolation  no sessions · n New session",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                SUMMARY_WORKING,
            ],
        ));
    }

    #[test]
    fn a_stopping_row_adds_the_marker_after_project_dir() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[
            (1, 1, "one", SessionStatus::Working),
            (2, 1, "two", SessionStatus::Working),
        ]);
        app.selected = Some(Selected::Session(SessionId(1)));
        app.stopping.insert(
            SessionId(1),
            Stopping::requested(
                SessionId(1),
                4242,
                Duration::ZERO,
                &SessionTiming::default(),
                StopThen::MarkExited,
            ),
        );

        let terminal = draw(&app, 110, 5);

        // The summary of a stopping row is the one of its status.
        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                ">     ● Working  one  Claude Code  project dir  stopping…",
                "      ● Working  two  Claude Code  project dir",
                "",
                SUMMARY_WORKING,
            ],
        ));
    }

    #[test]
    fn a_stopping_row_at_30_columns_loses_the_tool_then_the_name_as_in_the_contract() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "fix-login-in-checkout", SessionStatus::Working)]);
        app.selected = Some(Selected::Session(SessionId(1)));
        app.stopping.insert(
            SessionId(1),
            Stopping::requested(
                SessionId(1),
                4242,
                Duration::ZERO,
                &SessionTiming::default(),
                StopThen::MarkExited,
            ),
        );

        let terminal = draw(&app, 30, 4);
        let buffer = terminal.backend().buffer();
        let row: String = (0..30u16).map(|x| buffer[(x, 1)].symbol()).collect();

        assert_eq!(row, ">     ● Working  …  project di");
    }

    #[test]
    fn the_stop_confirmation_names_the_session_and_has_its_own_summary() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
        app.selected = Some(Selected::Session(SessionId(1)));
        app.mode = Mode::ConfirmStop(SessionId(1));

        let terminal = draw(&app, 110, 6);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p1  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
                ">     ● Working  one  Claude Code  project dir",
                "",
                "",
                "Stop \"one\"? Its agent will be ended. Files are not touched.",
                "y Stop  any other key Cancel",
            ],
        ));
        assert!(!terminal.backend().cursor_visible());
    }

    #[test]
    fn the_stop_confirmation_wraps_and_a_vanished_session_draws_no_question() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
        app.mode = Mode::ConfirmStop(SessionId(1));

        let terminal = draw(&app, 30, 6);
        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 1",
                "      ● Working  …  project di",
                "",
                "Stop \"one\"? Its agent will be",
                "ended. Files are not touched.",
                "y Stop  any other key Cancel",
            ],
        ));

        app.mode = Mode::ConfirmStop(SessionId(9));
        let terminal = draw(&app, 30, 6);
        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 1",
                "      ● Working  …  project di",
                "",
                "",
                "",
                "y Stop  any other key Cancel",
            ],
        ));
    }

    #[test]
    fn a_row_that_fits_with_its_tool_keeps_everything() {
        // 6 indent + 9 status + 2 + 1 name + 2 + 11 tool + 13 tail.
        let row = session_row_at(44, "a", SessionStatus::Working);
        assert_eq!(row, ">     ● Working  a  Claude Code  project dir");
    }

    #[test]
    fn a_row_one_column_short_drops_the_tool_first() {
        let row = session_row_at(43, "a", SessionStatus::Working);
        assert_eq!(row.trim_end(), ">     ● Working  a  project dir");
    }

    #[test]
    fn then_the_name_is_cut_to_a_prefix_and_an_ellipsis() {
        // 17 columns of head and 13 of tail leave 6 for the name: five characters and `…`.
        let row = session_row_at(36, "fix-login-in-checkout", SessionStatus::Working);
        assert_eq!(row.trim_end(), ">     ● Working  fix-l…  project dir");
    }

    #[test]
    fn at_30_columns_the_tool_is_dropped_the_name_is_an_ellipsis_and_the_row_is_clipped() {
        let row = session_row_at(30, "fix-login-in-checkout", SessionStatus::Working);
        assert_eq!(row, ">     ● Working  …  project di");
        assert_eq!(Span::raw(row.as_str()).width(), 30);
    }

    #[test]
    fn a_wide_name_is_never_split_by_the_cut() {
        // Six columns are left for the name: two wide characters fit with the ellipsis (5).
        let row = session_row_at(36, "日本語日本語", SessionStatus::Working);
        assert_eq!(row.trim_end(), ">     ● Working  日本…  project dir");
    }

    #[test]
    fn an_exited_row_has_the_hollow_symbol_and_the_same_columns() {
        let row = session_row_at(60, "old", SessionStatus::Exited);
        assert_eq!(
            row.trim_end(),
            ">     ○ Exited  old  Claude Code  project dir"
        );
    }

    #[test]
    fn counts_of_an_unfolded_and_a_folded_group_come_from_the_session_records() {
        let mut app = app_with_projects(&[("/a/p1", true, false), ("/a/p2", true, true)], 0);
        app.sessions = sessions(&[
            (1, 1, "a", SessionStatus::Working),
            (2, 2, "b", SessionStatus::Working),
            (3, 2, "c", SessionStatus::Exited),
        ]);

        let terminal = draw(&app, 110, 5);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
                "      ● Working  a  Claude Code  project dir",
                "  ▸ p2  Starting 0  Working 1  Waiting 0  Idle 0  Exited 1",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn no_sessions_shows_only_for_a_project_with_no_session_record() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "gone", SessionStatus::Exited)]);

        let terminal = draw(&app, 110, 3);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
                "      ○ Exited  gone  Claude Code  project dir",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn the_plain_form_at_110x8() {
        let app = form_app(false);

        let terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off (not available in this version)",
                SUMMARY_FORM,
            ],
        ));
    }

    #[test]
    fn the_terminal_cursor_is_in_the_name_text() {
        let mut terminal = draw(&form_app(false), 110, 8);

        // Row 5 holds the name; `> Name: ` is 8 columns and `session-1` 9 more.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(17, 5));
    }

    #[test]
    fn the_focus_marker_moves_to_the_tool_and_the_cursor_leaves_the_name() {
        let mut app = form_app(false);
        form_mut(&mut app).focus = FormFocus::Tool;

        let mut terminal = draw(&app, 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "> Tool: Claude Code",
                "  Name: session-1",
                "  Isolated workspace: off (not available in this version)",
                SUMMARY_FORM,
            ],
        ));
        assert_ne!(
            terminal.get_cursor_position().ok(),
            Some(Position::new(17, 5))
        );
    }

    #[test]
    fn the_shared_files_warning_is_the_line_after_the_isolated_line() {
        let app = form_app(true);

        let terminal = draw(&app, 110, 9);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off (not available in this version)",
                "Another agent is running in /home/dev/code/api; both agents will share its files.",
                SUMMARY_FORM,
            ],
        ));
    }

    #[test]
    fn inline_error_lines_follow_the_form_and_wrap_to_the_width() {
        let mut app = form_app(false);
        let long = "long ".repeat(30);
        form_mut(&mut app).errors = vec!["Name is required.".to_string(), long.trim().to_string()];
        let first = "long ".repeat(22);
        let second = "long ".repeat(8);

        let terminal = draw(&app, 110, 11);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off (not available in this version)",
                "Name is required.",
                first.trim_end(),
                second.trim_end(),
                SUMMARY_FORM,
            ],
        ));
    }

    #[test]
    fn a_long_name_scrolls_so_the_cursor_stays_in_view() {
        let mut app = form_app(false);
        form_mut(&mut app).name = TextInput::with_text("n".repeat(60));

        let mut terminal = draw(&app, 30, 8);

        // `> Name: ` leaves 22 columns; the window ends at the cursor, which has a column of its own.
        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 0",
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: nnnnnnnnnnnnnnnnnnnnn",
                "  Isolated workspace: off (not",
                "Enter Create  Tab Next field",
            ],
        ));
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(29, 5));
    }

    #[test]
    fn a_session_notice_is_drawn_between_the_state_write_and_the_project_notices() {
        let mut app = api_app();
        app.notices = vec![
            Notice::remove_refused(&app.projects.projects[0], 1),
            Notice::session_limit(10, 10),
            Notice::no_tool(&["claude"]),
        ];
        app.notices.push(Notice {
            kind: NoticeKind::StateWrite,
            lines: vec!["write".to_string()],
            dismiss: Dismiss::Never,
        });

        let terminal = draw(&app, 400, 8);

        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..400u16).map(|x| buffer[(x, y)].symbol()).collect() };
        assert!(row(3).starts_with("write"), "{}", row(3));
        assert!(
            row(4).starts_with("Cannot create a session: 10 of 10"),
            "{}",
            row(4)
        );
        assert!(
            row(5).starts_with("Cannot create a session: no supported"),
            "{}",
            row(5)
        );
        assert!(row(6).starts_with("Cannot remove"), "{}", row(6));
    }

    #[test]
    fn the_summary_follows_the_selected_row() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[
            (1, 1, "run", SessionStatus::Working),
            (2, 1, "end", SessionStatus::Exited),
        ]);
        let summary = |app: &App| -> String {
            let buffer = draw(app, 110, 5).backend().buffer().clone();
            let row: String = (0..110u16).map(|x| buffer[(x, 4)].symbol()).collect();
            row.trim_end().to_string()
        };

        assert_eq!(summary(&app), SUMMARY_BROWSE);
        app.selected = Some(Selected::Session(SessionId(1)));
        assert_eq!(summary(&app), SUMMARY_WORKING);
        app.selected = Some(Selected::Session(SessionId(2)));
        assert_eq!(summary(&app), SUMMARY_EXITED);
    }
}
