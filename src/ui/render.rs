//! Main screen rendering.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::{App, Notice, NoticeKind};

/// Shown in the middle of the empty list.
const HINT: &str = "Add a project to begin";

/// Draws the main screen: the list area, the notice area, and the key summary on the last row.
/// No colors or text styles are used in this slice.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let notice_lines = wrapped_notice_lines(app, area.width);
    let notice_height = u16::try_from(notice_lines.len()).unwrap_or(u16::MAX);

    let [list, notices, summary] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(notice_height),
        Constraint::Length(1),
    ])
    .areas(area);

    render_hint(frame, list);
    frame.render_widget(
        Paragraph::new(notice_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        notices,
    );
    frame.render_widget(Paragraph::new(app.bindings.summary()), summary);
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

/// Every notice line wrapped to `width`: `DamagedState` notices first, then `MissingTools`.
fn wrapped_notice_lines(app: &App, width: u16) -> Vec<String> {
    let ordered = |kind: NoticeKind| app.notices.iter().filter(move |notice| notice.kind == kind);
    ordered(NoticeKind::DamagedState)
        .chain(ordered(NoticeKind::MissingTools))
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
    use crate::store::DamagedCopy;
    use crate::ui::Dismiss;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// Pads each expected line with blanks to the screen width, as the buffer holds them.
    fn screen(width: usize, lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| format!("{line:<width$}")).collect()
    }

    fn draw(app: &App, width: u16, height: u16) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, app)).unwrap();
        terminal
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
                "q Quit",
            ],
        ));
    }

    #[test]
    fn hint_is_recentered_after_a_resize() {
        let app = App::default();
        let mut terminal = draw(&app, 40, 7);
        terminal.backend_mut().resize(50, 7);
        terminal.draw(|frame| render(frame, &app)).unwrap();
        terminal.backend().assert_buffer_lines(screen(
            50,
            &[
                "",
                "",
                "              Add a project to begin",
                "",
                "",
                "",
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
                "q Quit",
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
        app.handle_event(&Event::Key(KeyEvent::new(
            KeyCode::Char('x'),
            KeyModifiers::NONE,
        )));

        draw(&app, 40, 7).backend().assert_buffer_lines(screen(
            40,
            &[
                "",
                "",
                "         Add a project to begin",
                "",
                "",
                "",
                "q Quit",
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
}
