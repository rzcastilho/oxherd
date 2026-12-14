//! Main screen rendering.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::keys::{Action, KeyBindings, SummaryState};
use super::{App, Mode, Notice, NoticeKind, Prompt, Services, confirm_remove_line};
use crate::projects::{Project, ProjectId};
use crate::session_counts::StatusCounts;

/// Shown in the middle of the empty list.
const HINT: &str = "Add a project to begin";

/// Draws the main screen: the list area, the notice area, the input area, and the key summary on
/// the last row. No colors or text styles are used in this slice.
pub fn render(frame: &mut Frame, app: &mut App, services: &Services) {
    let area = frame.area();
    let notice_lines = wrapped_notice_lines(app, area.width);
    let notice_height = u16::try_from(notice_lines.len()).unwrap_or(u16::MAX);
    // Input modes: error lines above the input row, then the row itself. A removal waiting for
    // `y`: the question only. Nothing while browsing.
    let input_lines = match &app.mode {
        Mode::Input(prompt) => wrapped_error_lines(prompt, area.width),
        Mode::ConfirmRemove(id) => wrapped_confirm_lines(app, *id, area.width),
        Mode::Browse => Vec::new(),
    };
    let input_height = match &app.mode {
        Mode::Input(_) => u16::try_from(input_lines.len() + 1).unwrap_or(u16::MAX),
        Mode::ConfirmRemove(_) => u16::try_from(input_lines.len()).unwrap_or(u16::MAX),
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
        render_headers(frame, list, app, services);
    }
    frame.render_widget(
        Paragraph::new(notice_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        notices,
    );
    match &app.mode {
        Mode::Input(prompt) => render_input(frame, input, prompt, input_lines),
        Mode::ConfirmRemove(_) => frame.render_widget(
            Paragraph::new(input_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
            input,
        ),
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

/// Which key summary the bottom row shows.
fn summary_state(app: &App) -> SummaryState {
    match app.mode {
        Mode::Browse if app.projects.projects.is_empty() => SummaryState::BrowseEmpty,
        Mode::Browse => SummaryState::Browse,
        Mode::Input(_) => SummaryState::Input,
        Mode::ConfirmRemove(_) => SummaryState::ConfirmRemove,
    }
}

/// Moves `app.offset` the least that shows the selected header in a window of `height` rows
/// (research P-13), then keeps the window from starting past `projects - height`.
fn scroll_to_selection(app: &mut App, height: usize) {
    if let Some(selected) = app.selected {
        if selected < app.offset {
            app.offset = selected;
        } else if height > 0 && selected >= app.offset + height {
            app.offset = selected + 1 - height;
        }
    }
    app.offset = app
        .offset
        .min(app.projects.projects.len().saturating_sub(height));
}

/// One header row per project from `app.offset`, as many as the list area has rows.
fn render_headers(frame: &mut Frame, list: Rect, app: &App, services: &Services) {
    let rows = app
        .projects
        .projects
        .iter()
        .enumerate()
        .skip(app.offset)
        .take(usize::from(list.height));
    for (row, (index, project)) in rows.enumerate() {
        let counts = services.counts.counts(project.id);
        let line = header_line(
            project,
            app.selected == Some(index),
            counts,
            &app.bindings,
            usize::from(list.width),
        );
        // `row < list.height`, so the conversion cannot fail.
        let y = list.y + u16::try_from(row).unwrap_or(0);
        // A paragraph without wrapping clips at the right edge of its area.
        frame.render_widget(Paragraph::new(line), Rect::new(list.x, y, list.width, 1));
    }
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
/// `Project`, `MissingTools`.
fn wrapped_notice_lines(app: &App, width: u16) -> Vec<String> {
    const ORDER: [NoticeKind; 4] = [
        NoticeKind::DamagedState,
        NoticeKind::StateWrite,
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
    use crate::session_counts::StatusCounts;
    use crate::store::DamagedCopy;
    use crate::ui::testing::{FakeCounts, services, services_with_counts};
    use crate::ui::{Dismiss, name_error_lines};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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
        app.selected = Some(selected);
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

    const SUMMARY_BROWSE: &str = "a Add project  ↑↓ Select  f Fold  r Rename  X Remove  q Quit";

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
        let working = StatusCounts {
            working: 3,
            waiting: 1,
            ..StatusCounts::default()
        };
        let counts = FakeCounts([(ProjectId(1), working)].into_iter().collect());

        let terminal = draw_with(&app, &services_with_counts(counts), 110, 8);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ web  Starting 0  Working 3  Waiting 1  Idle 0  Exited 0",
                "",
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
    fn a_folded_header_still_shows_its_counts() {
        let app = app_with_projects(&[("/home/dev/web", true, true)], 0);
        let working = StatusCounts {
            idle: 2,
            ..StatusCounts::default()
        };
        let counts = FakeCounts([(ProjectId(1), working)].into_iter().collect());

        let terminal = draw_with(&app, &services_with_counts(counts), 80, 3);

        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "> ▸ web  Starting 0  Working 0  Waiting 0  Idle 2  Exited 0",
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
                "a Add project  ↑↓ Select  f Fo",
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
        let working = StatusCounts {
            working: 3,
            waiting: 1,
            ..StatusCounts::default()
        };
        let counts = FakeCounts([(ProjectId(2), working)].into_iter().collect());

        let terminal = draw_with(&app, &services_with_counts(counts), 110, 4);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ a-really-long-project-di…  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "> ▾ web  Starting 0  Working 3  Waiting 1  Idle 0  Exited 0",
                "",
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
            app.selected = Some(selected);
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
        assert_eq!(app.selected, Some(2));
        terminal
            .backend()
            .assert_buffer_lines(screen(110, &[SUMMARY_BROWSE]));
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
}
