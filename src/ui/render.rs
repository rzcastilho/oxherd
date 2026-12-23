//! Main screen rendering.

use ratatui::Frame;
use ratatui::buffer::CellWidth;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use std::ops::Range;
use std::path::Path;

use super::bindings_screen::{BindingsRow, BindingsView};
use super::editor::{FORM_PROMPT_LINES, INPUT_LINES};
use super::form::{FormFocus, FormIsolation, SessionForm};
use super::help_screen::{HelpView, help_lines};
use super::keys::SummarySegment;
use super::keys::{Action, KeyBindings, SummaryState};
use super::mouse::{CardRow, DrawnCandidates, DrawnCards, DrawnLine, DrawnList, DrawnPanes};
use super::settings_screen::{SettingsItem, SettingsView};
use super::theme::{Attrs, ColorDepth, PaintPlan, Role, StyledSpan};
use super::{
    App, Completion, DeleteDecision, DiagnosticsView, ListRow, Mode, Notice, NoticeKind,
    NoticeLevel, OutputContent, OutputView, Prompt, PromptKind, QuickPrompt, QuickTarget, Selected,
    Services, confirm_clean_line, confirm_delete_line, confirm_delete_unassigned_line,
    confirm_remove_line, confirm_stop_line, dirty_line, missing_delete_lines, missing_plain_line,
    prompt_selection_line, unverified_lines, wall_seconds,
};
use crate::main_session::MainSession;
use crate::projects::{Project, ProjectId};
use crate::session_counts::{SessionCounts, StatusCounts};
use crate::session_host::Handle;
use crate::sessions::unassigned::{UnassignedSession, display_host_name};
use crate::sessions::{Location, Session, SessionId, SessionStatus};
use crate::settings::Settings;
use crate::status::elapsed::{format_elapsed, slow_start};
use crate::status::sanitize::sanitize;

/// The list rows kept visible above the Quick prompt panel while the window has room for them.
const PANEL_LIST_ROWS: u16 = 3;

/// Shown in the middle of the empty list.
const HINT: &str = "Add a project to begin";

/// The columns a preview line is indented by.
const PREVIEW_INDENT: usize = 8;

/// The columns the lines of the form's initial prompt are indented by.
const PROMPT_INDENT: usize = 2;

/// The narrowest window the main list is laid out for (FR-009, FR-016); below it, in Browse, the
/// enlarge message is shown instead.
pub(super) const MIN_WIDTH: u16 = 30;

/// The shortest window the main list is laid out for (FR-009, FR-016).
pub(super) const MIN_HEIGHT: u16 = 6;

/// The narrowest window the frame (header, borders, modals) is drawn in (FR-014, FR-018).
const FRAME_WIDTH: u16 = 60;

/// The shortest window the frame is drawn in.
const FRAME_HEIGHT: u16 = 12;

/// The narrowest window the two-pane layout is drawn in (FR-020).
const TWO_PANE_WIDTH: u16 = 100;

/// How much chrome a draw gets, from the size of the window (data-model.md §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tier {
    /// Browse below the minimum size: the enlarge message only.
    TooSmall,
    /// Today's layout; the footer holds the mode pill from 30×6.
    Compact,
    /// Header, pane border, modals and toasts.
    Framed,
    /// `Framed` with the Projects and Sessions panes.
    TwoPane,
}

impl Tier {
    /// The tier of a window of `area` in `mode`.
    pub(super) fn of(area: Rect, mode: &Mode) -> Self {
        if below_minimum(area) {
            if *mode == Mode::Browse {
                Self::TooSmall
            } else {
                Self::Compact
            }
        } else if area.width < FRAME_WIDTH || area.height < FRAME_HEIGHT {
            Self::Compact
        } else if area.width >= TWO_PANE_WIDTH {
            Self::TwoPane
        } else {
            Self::Framed
        }
    }
}

/// Draws the screen for the tier of the window: the plain layout with a footer pill, or the frame
/// around it. The returned [`PaintPlan`] tells [`theme::paint`](super::theme::paint) which rows
/// and spans take which role. Everything shown comes from `app`, except the time in status and the
/// spinner frame, which come from the clock of `services`.
pub fn render(frame: &mut Frame, app: &mut App, services: &Services) -> PaintPlan {
    let area = frame.area();
    app.drawn_panes = None;
    match Tier::of(area, &app.mode) {
        Tier::Framed => render_framed(frame, app, services, false),
        Tier::TwoPane => render_framed(frame, app, services, true),
        Tier::Compact => {
            app.layout_was_two_pane = false;
            render_screen(frame, app, services, !below_minimum(area))
        }
        Tier::TooSmall => {
            app.layout_was_two_pane = false;
            render_screen(frame, app, services, false)
        }
    }
}

/// [`render`] without any chrome: today's layout, text only, no pill and no toast icon. What the
/// text snapshots of the 014 to 019 tests were written against. The Starting spinner stays off, so
/// a Starting row keeps its `◌`.
pub fn render_content(frame: &mut Frame, app: &mut App, services: &Services) -> PaintPlan {
    app.drawn_panes = None;
    app.plain_draw = true;
    let plan = render_screen(frame, app, services, false);
    app.plain_draw = false;
    plan
}

/// Draws the plain layout: the list area, the notice area, the input area, and the key summary on
/// the last row. With `decorated`, the summary starts with the mode pill and each notice with its
/// level icon (the compact tier); without it the text is exactly today's.
fn render_screen(
    frame: &mut Frame,
    app: &mut App,
    services: &Services,
    decorated: bool,
) -> PaintPlan {
    let area = frame.area();
    // Browse in a window below the minimum shows the enlarge message and nothing else; no press
    // can hit a row of a list that is not drawn (contracts/enlarge-message.md §1, §4, §5).
    if app.mode == Mode::Browse && below_minimum(area) {
        app.drawn = DrawnList::default();
        app.too_small = true;
        let quit = app
            .settings
            .key_bindings
            .key_for(Action::Quit)
            .unwrap_or_default();
        render_enlarge(
            frame,
            area,
            &enlarge_message(area.width, area.height, &quit),
        );
        return PaintPlan::default();
    }
    app.too_small = false;
    let mut notice_lines = notice_rows(app, area.width, decorated);
    // Browse keeps one row for the list and one for the key summary; the notices that do not fit
    // are not drawn until there is room (contracts/enlarge-message.md §8). Other modes keep their
    // layout.
    if app.mode == Mode::Browse {
        notice_lines.truncate(usize::from(area.height.saturating_sub(2)));
    }
    let notice_height = u16::try_from(notice_lines.len()).unwrap_or(u16::MAX);
    // Input modes: error lines above the input row, then the row itself. A removal waiting for
    // `y`: the question only. Nothing while browsing.
    let mut form_cursor = None;
    let panel = match &app.mode {
        Mode::QuickPrompt(quick) => {
            let warning = quick_selection_warning(app, quick);
            Some(panel_layout(quick, warning, area, notice_height))
        }
        _ => None,
    };
    let input_lines = match &app.mode {
        Mode::Input(prompt) => wrapped_error_lines(prompt, area.width),
        Mode::ConfirmRemove(id) => wrapped_confirm_lines(app, *id, area.width),
        Mode::ConfirmStop(id) => wrapped_stop_lines(app, *id, area.width),
        Mode::ConfirmDelete(decision) => wrapped_delete_lines(app, decision, area.width),
        Mode::ConfirmStopUnassigned(handle) => {
            wrapped_unassigned_lines(app, handle, Question::Stop, area.width)
        }
        Mode::ConfirmDeleteUnassigned(handle) => {
            wrapped_unassigned_lines(app, handle, Question::Delete, area.width)
        }
        Mode::CreateFailed(failure) => failure
            .lines()
            .iter()
            .flat_map(|line| wrap(line, usize::from(area.width)))
            .collect(),
        Mode::NewSession(form) => {
            let (lines, cursor) = form_block(app, form, area.width);
            form_cursor = cursor;
            lines
        }
        Mode::QuickPrompt(_)
        | Mode::Browse
        | Mode::FinalOutput(_)
        | Mode::Settings(_)
        | Mode::Help(_)
        | Mode::Diagnostics(_) => Vec::new(),
    };
    let input_height = match &app.mode {
        Mode::Input(_) => u16::try_from(input_lines.len() + 1).unwrap_or(u16::MAX),
        Mode::ConfirmRemove(_)
        | Mode::ConfirmStop(_)
        | Mode::ConfirmDelete(_)
        | Mode::ConfirmStopUnassigned(_)
        | Mode::ConfirmDeleteUnassigned(_)
        | Mode::CreateFailed(_)
        | Mode::NewSession(_) => u16::try_from(input_lines.len()).unwrap_or(u16::MAX),
        Mode::QuickPrompt(_) => panel.as_ref().map_or(0, |panel| panel.height),
        Mode::Browse
        | Mode::FinalOutput(_)
        | Mode::Settings(_)
        | Mode::Help(_)
        | Mode::Diagnostics(_) => 0,
    };

    // The candidates of the add input sit between the input row and the key summary, and take
    // their rows from the list (contracts/add-input-ui.md §2).
    let candidate_lines = match &app.mode {
        Mode::Input(prompt) => {
            let taken = usize::from(notice_height) + input_lines.len() + 2;
            candidate_view(
                prompt,
                usize::from(area.width),
                usize::from(area.height).saturating_sub(taken),
            )
        }
        _ => CandidateView {
            lines: Vec::new(),
            indices: Vec::new(),
            label: String::new(),
        },
    };
    let candidate_height = u16::try_from(candidate_lines.lines.len()).unwrap_or(u16::MAX);

    let [list, notices, input, candidates, summary] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(notice_height),
        Constraint::Length(input_height),
        Constraint::Length(candidate_height),
        Constraint::Length(1),
    ])
    .areas(area);

    let mut selected_row = None;
    let mut spans = Vec::new();
    // Only the list shown in this draw is hit by a press (data-model.md `DrawnList`).
    app.drawn = DrawnList::default();
    app.drawn_candidates = None;
    if let Mode::FinalOutput(view) = &app.mode {
        render_final_output(frame, list, view, &app.settings.key_bindings);
    } else if let Mode::Settings(view) = &app.mode {
        selected_row = match &view.bindings {
            Some(section) => render_bindings(frame, list, section, &app.settings),
            None => render_settings(frame, list, view, &app.settings),
        };
    } else if let Mode::Help(view) = &mut app.mode {
        render_help(frame, list, view, &app.settings.key_bindings);
    } else if let Mode::Diagnostics(view) = &mut app.mode {
        render_diagnostics(frame, list, view);
    } else if nothing_listed(app) {
        render_hint(frame, list);
    } else {
        scroll_to_selection(app, usize::from(list.height));
        let (row, lines) = render_rows(
            frame,
            list,
            app,
            services,
            wall_seconds(services),
            &mut spans,
        );
        render_hint_below(frame, list, app, lines.len());
        selected_row = row;
        if list.height > 0 {
            app.drawn = DrawnList {
                top: list.y,
                height: list.height,
                lines,
                ..DrawnList::default()
            };
        }
    }
    record_toasts(&mut spans, &notice_lines, notices);
    frame.render_widget(
        Paragraph::new(
            notice_lines
                .into_iter()
                .map(|(text, _)| Line::from(text))
                .collect::<Vec<_>>(),
        ),
        notices,
    );
    match &app.mode {
        Mode::Input(prompt) => {
            render_input(frame, input, prompt, &candidate_lines.label, input_lines);
            app.drawn_candidates =
                render_candidates(frame, candidates, prompt, candidate_lines, &mut spans);
        }
        Mode::ConfirmRemove(_)
        | Mode::ConfirmStop(_)
        | Mode::ConfirmDelete(_)
        | Mode::ConfirmStopUnassigned(_)
        | Mode::ConfirmDeleteUnassigned(_)
        | Mode::CreateFailed(_) => frame.render_widget(
            Paragraph::new(input_lines.into_iter().map(Line::from).collect::<Vec<_>>()),
            input,
        ),
        Mode::NewSession(_) => render_form(frame, input, input_lines, form_cursor),
        Mode::QuickPrompt(quick) => {
            if let Some(panel) = panel {
                render_quick_prompt(frame, input, quick, panel, false);
            }
        }
        Mode::Browse
        | Mode::FinalOutput(_)
        | Mode::Settings(_)
        | Mode::Help(_)
        | Mode::Diagnostics(_) => {}
    }
    let segments = footer_segments(app);
    let prefix = if decorated {
        footer_prefix(app, summary.y, &mut spans)
    } else {
        String::new()
    };
    let prefix_width = u16::try_from(cells(&prefix)).unwrap_or(u16::MAX);
    frame.render_widget(
        Paragraph::new(format!("{prefix}{}", summary_text(&segments))),
        summary,
    );
    record_summary_spans(
        &mut spans,
        &segments,
        Rect::new(
            summary.x + prefix_width.min(summary.width),
            summary.y,
            summary.width.saturating_sub(prefix_width),
            1,
        ),
    );
    PaintPlan {
        selected_row,
        notice_rows: notices.y..notices.y + notices.height,
        summary_row: Some(summary.y),
        spans,
        selected_area: None,
    }
}

/// The key hints of the footer for the mode and the selection.
fn footer_segments(app: &App) -> Vec<SummarySegment> {
    let any_waiting = app
        .sessions
        .sessions
        .iter()
        .any(|session| session.status == SessionStatus::Waiting);
    app.settings
        .key_bindings
        .summary_segments(summary_state(app), any_waiting)
}

/// The key hints as the footer draws them: segments joined by two spaces.
fn summary_text(segments: &[SummarySegment]) -> String {
    segments
        .iter()
        .map(SummarySegment::text)
        .collect::<Vec<_>>()
        .join("  ")
}

/// The pill at the start of the footer on `row`, ` <MODE> ` then one space, and its span.
fn footer_prefix(app: &App, row: u16, spans: &mut Vec<StyledSpan>) -> String {
    let pill = format!(" {} ", mode_label(&app.mode));
    let width = u16::try_from(cells(&pill)).unwrap_or(u16::MAX);
    spans.push(StyledSpan {
        row,
        cols: 0..width,
        fg: Some(Role::Background),
        bg: Some(Role::Accent),
        attrs: Attrs::BOLD,
    });
    format!("{pill} ")
}

/// The text of the mode pill (data-model.md §6).
fn mode_label(mode: &Mode) -> &'static str {
    match mode {
        Mode::Browse => "BROWSE",
        Mode::Input(_) => "INPUT",
        Mode::NewSession(_) => "NEW SESSION",
        Mode::QuickPrompt(_) => "QUICK PROMPT",
        Mode::ConfirmRemove(_)
        | Mode::ConfirmStop(_)
        | Mode::ConfirmDelete(_)
        | Mode::ConfirmStopUnassigned(_)
        | Mode::ConfirmDeleteUnassigned(_) => "CONFIRM",
        Mode::CreateFailed(_) => "CREATE FAILED",
        Mode::FinalOutput(_) => "OUTPUT",
        Mode::Settings(_) => "SETTINGS",
        Mode::Help(_) => "HELP",
        Mode::Diagnostics(_) => "DIAGNOSTICS",
    }
}

/// The icon and the role of a notice level (data-model.md §9).
fn level_icon(level: NoticeLevel) -> (char, Role) {
    match level {
        NoticeLevel::Error => ('✖', Role::Danger),
        NoticeLevel::Warning => ('⚠', Role::Warning),
        NoticeLevel::Info => ('ℹ', Role::Info),
    }
}

/// The notice kinds in the order their rows are drawn.
const NOTICE_ORDER: [NoticeKind; 8] = [
    NoticeKind::DamagedState,
    NoticeKind::HostLost,
    NoticeKind::StateWrite,
    NoticeKind::HostQuery,
    NoticeKind::MainSession,
    NoticeKind::Session,
    NoticeKind::Project,
    NoticeKind::MissingTools,
];

/// The rows of the notice area, in kind order, and the level whose icon starts a row. Plain: the
/// lines wrapped at `width`, no icon. Decorated (toasts): the first row of a notice starts with its
/// icon and one space, every other row with two spaces, wrapped at `width - 2`.
fn notice_rows(app: &App, width: u16, decorated: bool) -> Vec<(String, Option<NoticeLevel>)> {
    if !decorated {
        return wrapped_notice_lines(app, width)
            .into_iter()
            .map(|line| (line, None))
            .collect();
    }
    let room = usize::from(width.saturating_sub(2));
    let mut rows = Vec::new();
    for kind in NOTICE_ORDER {
        for notice in app.notices.iter().filter(|notice| notice.kind == kind) {
            let mut first = true;
            for line in &notice.lines {
                for piece in wrap(line, room) {
                    if first {
                        let (icon, _) = level_icon(kind.level());
                        rows.push((format!("{icon} {piece}"), Some(kind.level())));
                        first = false;
                    } else {
                        rows.push((format!("  {piece}"), None));
                    }
                }
            }
        }
    }
    rows
}

/// The icon span of each toast row that starts a notice.
fn record_toasts(spans: &mut Vec<StyledSpan>, rows: &[(String, Option<NoticeLevel>)], area: Rect) {
    for ((_, level), y) in rows.iter().zip(area.y..area.y + area.height) {
        if let Some(level) = level {
            spans.push(StyledSpan {
                row: y,
                cols: area.x..area.x + 1,
                fg: Some(level_icon(*level).1),
                bg: None,
                attrs: Attrs::BOLD,
            });
        }
    }
}

/// The role, background and decoration of a run of ink (contracts/theme-roles.md §4).
fn ink_style(ink: Ink) -> (Role, Attrs) {
    match ink {
        Ink::Plain => (Role::Text, Attrs::NONE),
        Ink::Status(status) => match status {
            SessionStatus::Starting => (Role::Info, Attrs::NONE),
            SessionStatus::Working => (Role::Warning, Attrs::NONE),
            SessionStatus::Waiting => (Role::Danger, Attrs::BOLD),
            SessionStatus::Idle => (Role::Success, Attrs::NONE),
            SessionStatus::Exited => (Role::Muted, Attrs::DIM),
        },
        Ink::Name => (Role::Accent, Attrs::BOLD),
        Ink::Meta => (Role::Muted, Attrs::NONE),
        Ink::Flag => (Role::Warning, Attrs::NONE),
        Ink::Edge => (Role::Accent, Attrs::BOLD),
    }
}

/// Records one span for each run of `parts` that is not plain, on `row`, starting at column
/// `left` and clipped at column `right`.
fn record_spans(spans: &mut Vec<StyledSpan>, parts: &[Part], left: u16, row: u16, right: u16) {
    let mut column = usize::from(left);
    for part in parts {
        let start = column;
        column += cells(&part.text);
        if part.ink == Ink::Plain || part.text.is_empty() {
            continue;
        }
        let (role, attrs) = ink_style(part.ink);
        let clip = |value: usize| u16::try_from(value).unwrap_or(u16::MAX).min(right);
        if clip(start) < clip(column) {
            spans.push(StyledSpan {
                row,
                cols: clip(start)..clip(column),
                fg: Some(role),
                bg: None,
                attrs,
            });
        }
    }
}

/// Records the keycap span of each key and the muted span of each label of the key summary,
/// which is drawn at the left of `summary`.
fn record_summary_spans(spans: &mut Vec<StyledSpan>, segments: &[SummarySegment], summary: Rect) {
    let right = summary.x + summary.width;
    let clip = |value: usize| u16::try_from(value).unwrap_or(u16::MAX).min(right);
    let mut column = usize::from(summary.x);
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 {
            column += 2;
        }
        let key_end = column + cells(&segment.key);
        let label_start = if segment.key.is_empty() {
            column
        } else {
            key_end + 1
        };
        let label_end = label_start + cells(&segment.label);
        if clip(column) < clip(key_end) {
            spans.push(StyledSpan {
                row: summary.y,
                cols: clip(column)..clip(key_end),
                fg: Some(Role::Background),
                bg: Some(Role::Accent),
                attrs: Attrs::BOLD,
            });
        }
        if clip(label_start) < clip(label_end) {
            spans.push(StyledSpan {
                row: summary.y,
                cols: clip(label_start)..clip(label_end),
                fg: Some(Role::Muted),
                bg: None,
                attrs: Attrs::NONE,
            });
        }
        column = label_end;
    }
}

/// Whether a window of `area` is too small for the main list.
fn below_minimum(area: Rect) -> bool {
    area.width < MIN_WIDTH || area.height < MIN_HEIGHT
}

/// The text of the enlarge message for a window of `width`×`height`; `quit` is the key that
/// quits, as the key summary writes it.
fn enlarge_message(width: u16, height: u16, quit: &str) -> String {
    format!(
        "Window too small. Enlarge it to at least {MIN_WIDTH}×{MIN_HEIGHT} (now {width}×{height}). Press {quit} to quit."
    )
}

/// Draws `text` wrapped to `area` and centered on both axes. Lines that do not fit in the height
/// start at the top and the rest are cut; every line is clipped to `area`, so any size down to
/// 0×0 is drawn without failing (contracts/enlarge-message.md §3).
fn render_enlarge(frame: &mut Frame, area: Rect, text: &str) {
    let lines = wrap(text, usize::from(area.width));
    let count = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let top = if count <= area.height {
        (area.height - count) / 2
    } else {
        0
    };
    for (row, line) in (top..area.height).zip(&lines) {
        let width = u16::try_from(cells(line)).unwrap_or(u16::MAX);
        let column = area.width.saturating_sub(width) / 2;
        let rect = Rect::new(area.x + column, area.y + row, width, 1).intersection(area);
        frame.render_widget(Paragraph::new(line.as_str()), rect);
    }
}

/// How tall the Quick prompt panel is and what goes in it (contracts/main-screen.md §2).
struct PanelLayout {
    /// The selection warning of the session, shown on the first line inside the border.
    warning: Option<String>,
    /// The in-input messages, wrapped inside the border.
    errors: Vec<String>,
    /// The lines of the text area: [`INPUT_LINES`], fewer when the window has no room, never
    /// below one.
    text_height: u16,
    /// The whole panel, borders included.
    height: u16,
}

/// Whether the agent that the Quick prompt is for shows a selection dialog, which the typed text
/// would answer by accident (research Q-09).
fn quick_selection_warning(app: &App, quick: &QuickPrompt) -> bool {
    match quick.target {
        QuickTarget::Session(id) => app
            .observations
            .get(&id)
            .is_some_and(|observation| observation.selection),
        QuickTarget::Main => app.main_observation.selection,
    }
}

/// The size of the panel for a window `area`, under `notice_height` rows of notices: the borders,
/// the warning line when `warning` is set, the text area, and the error lines. The text area gives
/// way first, so the list keeps [`PANEL_LIST_ROWS`] rows while the window has them to spare
/// (research Q-13).
fn panel_layout(quick: &QuickPrompt, warning: bool, area: Rect, notice_height: u16) -> PanelLayout {
    let inner_width = usize::from(area.width.saturating_sub(2));
    let errors: Vec<String> = quick
        .errors
        .iter()
        .flat_map(|line| wrap(line, inner_width))
        .collect();
    let chrome = 2 + u16::from(warning) + u16::try_from(errors.len()).unwrap_or(u16::MAX);
    let below_list = 1 + notice_height;
    let room = area
        .height
        .saturating_sub(below_list + PANEL_LIST_ROWS + chrome);
    let text_height = room.clamp(1, INPUT_LINES);
    PanelLayout {
        height: chrome
            .saturating_add(text_height)
            .min(area.height.saturating_sub(below_list)),
        warning: warning.then(|| prompt_selection_line(&quick.name)),
        errors,
        text_height,
    }
}

/// The Quick prompt panel: a border titled `Prompt to "<name>"`, the text area under it, and the
/// error lines below that. Nothing wraps; the terminal cursor goes on the editor's cursor.
fn render_quick_prompt(
    frame: &mut Frame,
    area: Rect,
    quick: &QuickPrompt,
    panel: PanelLayout,
    rounded: bool,
) {
    let title = quick_title(quick, area.width);
    let mut block = Block::new().borders(Borders::ALL).title(title);
    if rounded {
        block = block.border_type(BorderType::Rounded);
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    // The warning is one line, clipped at the border (a `Paragraph` does not wrap by default).
    let warning_height = u16::from(panel.warning.is_some()).min(inner.height);
    if let Some(warning) = panel.warning {
        frame.render_widget(
            Paragraph::new(Line::from(warning)),
            Rect::new(inner.x, inner.y, inner.width, warning_height),
        );
    }
    let text_top = inner.y + warning_height;
    let below_warning = inner.height - warning_height;
    let text_height = panel.text_height.min(below_warning);
    let view = quick
        .editor
        .view(usize::from(inner.width), usize::from(text_height));
    frame.render_widget(
        Paragraph::new(view.lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        Rect::new(inner.x, text_top, inner.width, text_height),
    );
    frame.render_widget(
        Paragraph::new(panel.errors.into_iter().map(Line::from).collect::<Vec<_>>()),
        Rect::new(
            inner.x,
            text_top + text_height,
            inner.width,
            below_warning - text_height,
        ),
    );
    let (row, column) = view.cursor;
    if row < text_height && column < inner.width {
        frame.set_cursor_position(Position::new(inner.x + column, text_top + row));
    }
}

/// The title of the Quick prompt border for a panel `width` columns wide: `Prompt to "<name>"`,
/// the name cut to fit between the corners.
fn quick_title(quick: &QuickPrompt, width: u16) -> String {
    let room = usize::from(width.saturating_sub(2));
    let fixed = Span::raw("Prompt to \"\"").width();
    let name = truncate_name(&quick.name, room.saturating_sub(fixed));
    format!("Prompt to \"{name}\"")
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

/// Which question of an Unassigned session is open.
enum Question {
    Stop,
    Delete,
}

/// The question of an Unassigned session, wrapped to `width` (contracts/main-screen.md §5), with
/// the name as shown; nothing when the row is gone. Delete asks differently for a running row
/// and an Exited one.
fn wrapped_unassigned_lines(
    app: &App,
    handle: &Handle,
    question: Question,
    width: u16,
) -> Vec<String> {
    let Some(row) = app.unassigned.get(handle) else {
        return Vec::new();
    };
    let name = display_host_name(handle.as_str());
    let line = match question {
        Question::Stop => confirm_stop_line(&name),
        Question::Delete => {
            confirm_delete_unassigned_line(&name, row.status == SessionStatus::Working)
        }
    };
    wrap(&line, usize::from(width))
}

/// The delete question of `decision`, wrapped to `width`: M-S-CONFIRM-DELETE or -RUNNING,
/// M-W-CONFIRM-CLEAN or -RUNNING, M-W-DIRTY, or M-W-UNVERIFIED; nothing when the session is gone.
fn wrapped_delete_lines(app: &App, decision: &DeleteDecision, width: u16) -> Vec<String> {
    let Some(session) = app.sessions.get(decision.id()) else {
        return Vec::new();
    };
    let running = session.status.is_live();
    let width = usize::from(width);
    let name = session.name.as_str();
    match decision {
        DeleteDecision::Plain { .. } => wrap(&confirm_delete_line(name, running), width),
        DeleteDecision::Clean { .. } => {
            let branch = session
                .workspace
                .as_ref()
                .map_or("", |workspace| workspace.branch.as_str());
            wrap(&confirm_clean_line(name, branch, running), width)
        }
        DeleteDecision::Dirty {
            changed, unmerged, ..
        } => wrap(&dirty_line(name, *changed, *unmerged, running), width),
        DeleteDecision::ProjectMissing { path, .. } => session
            .workspace
            .as_ref()
            .map(|workspace| missing_delete_lines(name, workspace, path, running))
            .unwrap_or_default()
            .iter()
            .flat_map(|line| wrap(line, width))
            .collect(),
        DeleteDecision::PlainProjectMissing { path, .. } => {
            let mut lines = wrap(&confirm_delete_line(name, running), width);
            lines.extend(wrap(&missing_plain_line(path), width));
            lines
        }
        DeleteDecision::Unverified { detail, .. } => session
            .workspace
            .as_ref()
            .map(|workspace| unverified_lines(name, workspace, detail))
            .unwrap_or_default()
            .iter()
            .flat_map(|line| wrap(line, width))
            .collect(),
    }
}

/// The most candidate rows the add input draws.
const MAX_CANDIDATE_ROWS: usize = 8;

/// Which candidate rows fit `R` rows (contracts/add-input-ui.md §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CandidateWindow {
    /// No row at all (`R == 0`): the count goes into the input label.
    Hidden,
    /// One row, `N candidates`.
    Count(usize),
    /// `len` candidate rows from `start`, then `+more more` when some are left out.
    Rows {
        start: usize,
        len: usize,
        more: Option<usize>,
    },
}

/// The rows `n` candidates get with `r` rows free and `selected` the candidate in the text.
/// When some do not fit, the window is the page of `r - 1` candidates that holds `selected`, so
/// it stays put while the selection stays inside it.
fn candidate_window(n: usize, selected: Option<usize>, r: usize) -> CandidateWindow {
    if r == 0 {
        return CandidateWindow::Hidden;
    }
    if n <= r {
        return CandidateWindow::Rows {
            start: 0,
            len: n,
            more: None,
        };
    }
    if r == 1 {
        return CandidateWindow::Count(n);
    }
    let rows = r - 1;
    let start = (selected.unwrap_or(0) / rows * rows).min(n - rows);
    CandidateWindow::Rows {
        start,
        len: rows,
        more: Some(n - rows),
    }
}

/// What the add input draws for its candidates.
struct CandidateView {
    /// The text of each row, cut to the width so none wraps.
    lines: Vec<String>,
    /// The candidate each leading line shows; a trailing `+N more` line has none.
    indices: Vec<usize>,
    /// The text before the input on its row.
    label: String,
}

/// The rows of the candidate list under the add input: `> name/` for the selected one and
/// `  name/` for the others, then ` · added` for a registered directory, each cut to `width` so it
/// never wraps. `free` is the number of rows the screen has left for them. No rows without a
/// list.
fn candidate_view(prompt: &Prompt, width: usize, free: usize) -> CandidateView {
    let mut view = CandidateView {
        lines: Vec::new(),
        indices: Vec::new(),
        label: prompt.kind.label().to_string(),
    };
    let Completion::Listing(list) = &prompt.completion else {
        return view;
    };
    let count = list.candidates.len();
    let window = candidate_window(count, list.selected, free.min(MAX_CANDIDATE_ROWS));
    let (start, len, more) = match window {
        CandidateWindow::Hidden => {
            view.label = format!("Add project path ({count}): ");
            return view;
        }
        CandidateWindow::Count(n) => {
            view.lines
                .push(truncate_name(&format!("{n} candidates"), width));
            return view;
        }
        CandidateWindow::Rows { start, len, more } => (start, len, more),
    };
    for (index, candidate) in list.candidates.iter().enumerate().skip(start).take(len) {
        let marker = if list.selected == Some(index) {
            "> "
        } else {
            "  "
        };
        let suffix = if candidate.added { ADDED_SUFFIX } else { "" };
        let room = width.saturating_sub(marker.len() + cells(suffix));
        let name = truncate_name(&format!("{}/", candidate.name), room);
        view.lines.push(format!("{marker}{name}{suffix}"));
        view.indices.push(index);
    }
    if let Some(more) = more {
        view.lines
            .push(truncate_name(&format!("+{more} more"), width));
    }
    view
}

/// What follows the name of a candidate that is already a project.
const ADDED_SUFFIX: &str = " \u{b7} added";

/// Draws the candidate rows in `area`, gives the selected candidate the selection background, and
/// returns where each was drawn, for the mouse.
fn render_candidates(
    frame: &mut Frame,
    area: Rect,
    prompt: &Prompt,
    view: CandidateView,
    spans: &mut Vec<StyledSpan>,
) -> Option<DrawnCandidates> {
    if let Completion::Listing(list) = &prompt.completion
        && let Some(selected) = list.selected
        && let Some(position) = view.indices.iter().position(|index| *index == selected)
        && let Ok(offset) = u16::try_from(position)
    {
        spans.push(StyledSpan {
            row: area.y + offset,
            cols: area.x..area.x + area.width,
            fg: None,
            bg: Some(Role::Surface),
            attrs: Attrs::NONE,
        });
    }
    let drawn = (!view.indices.is_empty()).then_some(DrawnCandidates {
        top: area.y,
        left: area.x,
        width: area.width,
        lines: view.indices,
    });
    frame.render_widget(
        Paragraph::new(view.lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        area,
    );
    drawn
}

/// The error lines, then one row `<prompt><text>` that never wraps: a long text scrolls so the
/// cursor stays visible and the prompt stays put. The terminal cursor goes on the input cursor.
fn render_input(frame: &mut Frame, area: Rect, prompt: &Prompt, label: &str, errors: Vec<String>) {
    let Some(row) = area.height.checked_sub(1) else {
        return;
    };
    let error_area = Rect::new(area.x, area.y, area.width, row);
    frame.render_widget(
        Paragraph::new(errors.into_iter().map(Line::from).collect::<Vec<_>>()),
        error_area,
    );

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
/// title, the tool, the name, the isolated switch with its reason line or uncommitted-changes
/// note, then the shared-files warning and the inline error lines; and where the terminal cursor goes (row and column inside the block) while the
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
    let mut cursor = (form.focus == FormFocus::Name).then_some((lines.len(), label_width + column));
    lines.push(format!("{label}{visible}"));
    let path = project.map_or("", |project| project.path.as_str());
    let switch = if form.isolated { "on" } else { "off" };
    lines.push(format!(
        "{}Isolated workspace: {switch}",
        marker(FormFocus::Isolated)
    ));
    match &form.isolation {
        FormIsolation::Unavailable(reason) => {
            lines.extend(wrap(&reason.reason_line(Path::new(path)), width));
        }
        FormIsolation::Available {
            uncommitted: Some(true),
            ..
        } if form.isolated => lines.extend(wrap(
            &format!("Uncommitted changes in {path} are not carried into the workspace."),
            width,
        )),
        FormIsolation::Available { .. } => {}
    }
    if form.shared_warning && !form.isolated {
        lines.extend(wrap(
            &format!("Another agent is running in {path}; both agents will share its files."),
            width,
        ));
    }
    lines.push(format!(
        "{}Initial prompt (optional):",
        marker(FormFocus::Prompt)
    ));
    let view = form.prompt.view(
        width.saturating_sub(PROMPT_INDENT),
        usize::from(FORM_PROMPT_LINES),
    );
    if form.focus == FormFocus::Prompt {
        cursor = Some((
            lines.len() + usize::from(view.cursor.0),
            PROMPT_INDENT + usize::from(view.cursor.1),
        ));
    }
    lines.extend(
        view.lines
            .into_iter()
            .map(|line| format!("{}{line}", " ".repeat(PROMPT_INDENT))),
    );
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

// ---- Framed and two-pane screens (feature 020, contracts/chrome.md, contracts/two-pane.md) ----

/// The longest a short modal is, in columns (FR-015).
const SHORT_MODAL_WIDTH: u16 = 72;

/// Draws the framed screen: header, the list (one pane or two), toasts, the footer, and over the
/// dimmed list the modal of any mode that is not Browse (contracts/chrome.md §2).
fn render_framed(
    frame: &mut Frame,
    app: &mut App,
    services: &Services,
    two_pane_tier: bool,
) -> PaintPlan {
    let area = frame.area();
    app.too_small = false;
    app.drawn = DrawnList::default();
    let mut spans = Vec::new();

    let mut toasts = notice_rows(app, area.width, true);
    let between = area.height.saturating_sub(2);
    // The pane keeps one content row, which takes three rows with its border.
    toasts.truncate(usize::from(between.saturating_sub(3)));
    let toast_height = u16::try_from(toasts.len()).unwrap_or(u16::MAX);
    let header = Rect::new(0, 0, area.width, 1);
    let body = Rect::new(0, 1, area.width, between - toast_height);
    let notices = Rect::new(0, 1 + body.height, area.width, toast_height);
    let footer = Rect::new(0, area.height - 1, area.width, 1);

    render_header(frame, app, header, &mut spans);

    let empty = app.projects.projects.is_empty() && app.unassigned.rows().is_empty();
    let modal = app.mode != Mode::Browse;
    let two_pane = two_pane_tier && !empty;
    app.layout_was_two_pane = two_pane;
    let now = wall_seconds(services);
    let mut selected_area = if two_pane {
        draw_two_pane(frame, app, services, body, now, modal, &mut spans)
    } else {
        draw_list_pane(frame, app, services, body, now, modal, &mut spans)
    };
    if modal {
        dim_body(&mut spans, body);
        selected_area = render_modal(frame, app, body, &mut spans);
    }

    record_toasts(&mut spans, &toasts, notices);
    frame.render_widget(
        Paragraph::new(
            toasts
                .into_iter()
                .map(|(text, _)| Line::from(text))
                .collect::<Vec<_>>(),
        ),
        notices,
    );

    let segments = footer_segments(app);
    let prefix = footer_prefix(app, footer.y, &mut spans);
    let prefix_width = u16::try_from(cells(&prefix)).unwrap_or(u16::MAX);
    frame.render_widget(
        Paragraph::new(format!("{prefix}{}", summary_text(&segments))),
        footer,
    );
    record_summary_spans(
        &mut spans,
        &segments,
        Rect::new(
            prefix_width.min(footer.width),
            footer.y,
            footer.width.saturating_sub(prefix_width),
            1,
        ),
    );
    PaintPlan {
        selected_row: selected_area.map(|selected| selected.y),
        notice_rows: notices.y..notices.y + notices.height,
        summary_row: Some(footer.y),
        spans,
        selected_area,
    }
}

/// The status counts the header chips show: every recorded session and every Unassigned one, in
/// the order Starting, Working, Waiting, Idle, Exited.
fn status_totals(app: &App) -> [u32; 5] {
    let mut totals = [0_u32; 5];
    let mut add = |status: SessionStatus| {
        let slot = match status {
            SessionStatus::Starting => 0,
            SessionStatus::Working => 1,
            SessionStatus::Waiting => 2,
            SessionStatus::Idle => 3,
            SessionStatus::Exited => 4,
        };
        totals[slot] += 1;
    };
    for session in &app.sessions.sessions {
        add(session.status);
    }
    for row in app.unassigned.rows() {
        add(row.status);
    }
    totals
}

/// The symbol and lowercase label of a status chip.
fn chip_parts(status: SessionStatus) -> (char, &'static str) {
    match status {
        SessionStatus::Starting => ('◌', "starting"),
        SessionStatus::Working => ('●', "working"),
        SessionStatus::Waiting => ('◆', "waiting"),
        SessionStatus::Idle => ('◇', "idle"),
        SessionStatus::Exited => ('○', "exited"),
    }
}

/// The header row (contracts/chrome.md §3): the wordmark, one chip per status that has a session,
/// and the version at the right. Chips that would come within two columns of the version are
/// dropped, rightmost first.
fn render_header(frame: &mut Frame, app: &App, area: Rect, spans: &mut Vec<StyledSpan>) {
    let row = area.y;
    spans.push(StyledSpan {
        row,
        cols: area.x..area.x + area.width,
        fg: None,
        bg: Some(Role::Surface),
        attrs: Attrs::NONE,
    });
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let width = usize::from(area.width);
    let version_column = width.saturating_sub(cells(&version) + 1);
    let mut text = String::from(" oxherd");
    let mut chips = Vec::new();
    let statuses = [
        SessionStatus::Starting,
        SessionStatus::Working,
        SessionStatus::Waiting,
        SessionStatus::Idle,
        SessionStatus::Exited,
    ];
    for (status, count) in statuses.into_iter().zip(status_totals(app)) {
        if count == 0 {
            continue;
        }
        let (symbol, label) = chip_parts(status);
        let chip = format!("{symbol} {count} {label}");
        let start = cells(&text) + 2;
        let end = start + cells(&chip);
        if end + 2 > version_column {
            break;
        }
        text.push_str("  ");
        text.push_str(&chip);
        chips.push((start, end, status));
    }
    let padding = version_column.saturating_sub(cells(&text));
    text.push_str(&" ".repeat(padding));
    text.push_str(&version);
    frame.render_widget(Paragraph::new(text), area);

    let column = |value: usize| u16::try_from(value).unwrap_or(u16::MAX);
    let mut span = |start: usize, end: usize, role: Role, attrs: Attrs| {
        spans.push(StyledSpan {
            row,
            cols: column(start)..column(end),
            fg: Some(role),
            bg: None,
            attrs,
        });
    };
    // The wordmark is two-colored at full depth, accent elsewhere.
    if app.depth == ColorDepth::Rgb {
        span(1, 3, Role::Accent, Attrs::BOLD);
        span(3, 7, Role::AltAccent, Attrs::BOLD);
    } else {
        span(1, 7, Role::Accent, Attrs::BOLD);
    }
    for (start, end, status) in chips {
        let (role, attrs) = ink_style(Ink::Status(status));
        span(start, end, role, attrs);
    }
    span(
        version_column,
        version_column + cells(&version),
        Role::Muted,
        Attrs::NONE,
    );
}

/// A rounded block with `title`, drawn with `Borders::ALL`.
fn rounded_block(title: &str) -> Block<'_> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(title)
}

/// Gives the edge of the box at `rect` the border `role`, and the `title` in its top edge the text
/// role, bold (a title is text, so it meets the 4.5:1 rule).
fn border_spans(spans: &mut Vec<StyledSpan>, rect: Rect, role: Role, title: &str) {
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let span = |row: u16, cols: Range<u16>, role: Role, attrs: Attrs| StyledSpan {
        row,
        cols,
        fg: Some(role),
        bg: None,
        attrs,
    };
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height - 1;
    let title_width = u16::try_from(cells(title))
        .unwrap_or(u16::MAX)
        .min(rect.width - 2);
    spans.push(span(rect.y, rect.x..rect.x + 1, role, Attrs::NONE));
    spans.push(span(
        rect.y,
        rect.x + 1..rect.x + 1 + title_width,
        Role::Text,
        Attrs::BOLD,
    ));
    spans.push(span(
        rect.y,
        rect.x + 1 + title_width..right,
        role,
        Attrs::NONE,
    ));
    for row in rect.y + 1..bottom {
        spans.push(span(row, rect.x..rect.x + 1, role, Attrs::NONE));
        spans.push(span(row, right - 1..right, role, Attrs::NONE));
    }
    spans.push(span(bottom, rect.x..right, role, Attrs::NONE));
}

/// Draws the list behind the frame in the muted role over the whole body, for a modal that follows.
fn dim_body(spans: &mut Vec<StyledSpan>, body: Rect) {
    for row in body.y..body.y + body.height {
        spans.push(StyledSpan {
            row,
            cols: body.x..body.x + body.width,
            fg: Some(Role::Muted),
            bg: Some(Role::Background),
            attrs: Attrs::NONE,
        });
    }
}

/// The one-pane list in a rounded pane titled `Sessions` (contracts/chrome.md §4). Returns the
/// cells of the selected row. With `modal`, nothing of it can be hit.
fn draw_list_pane(
    frame: &mut Frame,
    app: &mut App,
    services: &Services,
    body: Rect,
    now: u64,
    modal: bool,
    spans: &mut Vec<StyledSpan>,
) -> Option<Rect> {
    const TITLE: &str = " Sessions ";
    let block = rounded_block(TITLE);
    let content = block.inner(body);
    frame.render_widget(block, body);
    border_spans(spans, body, Role::Border, TITLE);
    if content.is_empty() {
        return None;
    }
    if nothing_listed(app) {
        render_hint(frame, content);
        return None;
    }
    scroll_to_selection(app, usize::from(content.height));
    let (row, lines) = render_rows(frame, content, app, services, now, spans);
    render_hint_below(frame, content, app, lines.len());
    if !modal {
        app.drawn = DrawnList {
            top: content.y,
            height: content.height,
            lines,
            left: content.x,
            width: content.width,
        };
    }
    let y = row?;
    // The edge takes the place of `> `; the rest of the row's text is unchanged (FR-016).
    frame.buffer_mut()[(content.x, y)].set_symbol("▌");
    spans.push(StyledSpan {
        row: y,
        cols: content.x..content.x + 1,
        fg: Some(Role::Accent),
        bg: None,
        attrs: Attrs::BOLD,
    });
    Some(Rect::new(content.x, y, content.width, 1))
}

/// The title of the modal of `mode`, in sentence case.
fn modal_title(mode: &Mode) -> &'static str {
    match mode {
        Mode::Browse => "",
        Mode::Input(_) => " Input ",
        Mode::NewSession(_) => " New session ",
        Mode::QuickPrompt(_) => "",
        Mode::ConfirmRemove(_) => " Remove project ",
        Mode::ConfirmStop(_) | Mode::ConfirmStopUnassigned(_) => " Stop session ",
        Mode::ConfirmDelete(_) | Mode::ConfirmDeleteUnassigned(_) => " Delete session ",
        Mode::CreateFailed(_) => " Create failed ",
        Mode::FinalOutput(_) => " Final output ",
        Mode::Settings(view) if view.bindings.is_some() => " Key bindings ",
        Mode::Settings(_) => " Settings ",
        Mode::Help(_) => " Help ",
        Mode::Diagnostics(_) => " Diagnostics ",
    }
}

/// What a short modal holds.
enum ShortBody {
    /// Lines of text.
    Lines(Vec<String>),
    /// The inline errors above the input row, and the candidate rows below it.
    Input(Vec<String>, CandidateView),
    /// The new-session form lines and where the cursor goes.
    Form(Vec<String>, Option<(usize, usize)>),
    /// The Quick prompt panel, which brings its own border.
    Quick(PanelLayout),
}

/// The modal of the current mode, over the body (contracts/chrome.md §5). Returns the cells of the
/// selected Settings row, which a modal draws inside its box.
fn render_modal(
    frame: &mut Frame,
    app: &mut App,
    body: Rect,
    spans: &mut Vec<StyledSpan>,
) -> Option<Rect> {
    let danger = matches!(
        app.mode,
        Mode::ConfirmRemove(_)
            | Mode::ConfirmStop(_)
            | Mode::ConfirmDelete(_)
            | Mode::ConfirmStopUnassigned(_)
            | Mode::ConfirmDeleteUnassigned(_)
    );
    let border = if danger {
        Role::Danger
    } else {
        Role::FocusedBorder
    };
    let title = modal_title(&app.mode);
    let long = matches!(
        app.mode,
        Mode::FinalOutput(_) | Mode::Settings(_) | Mode::Help(_) | Mode::Diagnostics(_)
    );
    if long {
        let rect = Rect::new(
            body.x + 2.min(body.width / 2),
            body.y + 1.min(body.height / 2),
            body.width.saturating_sub(4).max(body.width.min(1)),
            body.height.saturating_sub(2).max(body.height.min(1)),
        )
        .intersection(body);
        let inner = open_modal(frame, rect, title, border, spans);
        if inner.is_empty() {
            return None;
        }
        let mut selected = None;
        if let Mode::FinalOutput(view) = &app.mode {
            render_final_output(frame, inner, view, &app.settings.key_bindings);
        } else if let Mode::Settings(view) = &app.mode {
            selected = match &view.bindings {
                Some(section) => render_bindings(frame, inner, section, &app.settings),
                None => render_settings(frame, inner, view, &app.settings),
            };
        } else if let Mode::Help(view) = &mut app.mode {
            render_help_body(frame, inner, view, &app.settings.key_bindings);
        } else if let Mode::Diagnostics(view) = &mut app.mode {
            render_diagnostics(frame, inner, view);
        }
        let row = selected?;
        spans.push(StyledSpan {
            row,
            cols: inner.x..inner.x + inner.width,
            fg: None,
            bg: Some(Role::Surface),
            attrs: Attrs::NONE,
        });
        return Some(Rect::new(inner.x, row, inner.width, 1));
    }

    let modal_width = body.width.saturating_sub(4).min(SHORT_MODAL_WIDTH);
    let modal_width = if modal_width < 3 {
        body.width
    } else {
        modal_width
    };
    let inner_width = modal_width.saturating_sub(2);
    let short = match &app.mode {
        Mode::Input(prompt) => {
            let errors = wrapped_error_lines(prompt, inner_width);
            // The border, the error lines and the input row come first.
            let free = usize::from(body.height).saturating_sub(errors.len() + 3);
            let rows = candidate_view(prompt, usize::from(inner_width), free);
            ShortBody::Input(errors, rows)
        }
        Mode::ConfirmRemove(id) => ShortBody::Lines(wrapped_confirm_lines(app, *id, inner_width)),
        Mode::ConfirmStop(id) => ShortBody::Lines(wrapped_stop_lines(app, *id, inner_width)),
        Mode::ConfirmDelete(decision) => {
            ShortBody::Lines(wrapped_delete_lines(app, decision, inner_width))
        }
        Mode::ConfirmStopUnassigned(handle) => ShortBody::Lines(wrapped_unassigned_lines(
            app,
            handle,
            Question::Stop,
            inner_width,
        )),
        Mode::ConfirmDeleteUnassigned(handle) => ShortBody::Lines(wrapped_unassigned_lines(
            app,
            handle,
            Question::Delete,
            inner_width,
        )),
        Mode::CreateFailed(failure) => ShortBody::Lines(
            failure
                .lines()
                .iter()
                .flat_map(|line| wrap(line, usize::from(inner_width)))
                .collect(),
        ),
        Mode::NewSession(form) => {
            let (lines, cursor) = form_block(app, form, inner_width);
            ShortBody::Form(lines, cursor)
        }
        Mode::QuickPrompt(quick) => {
            let warning = quick_selection_warning(app, quick);
            let area = Rect::new(0, 0, modal_width, body.height);
            ShortBody::Quick(panel_layout(quick, warning, area, 0))
        }
        Mode::Browse
        | Mode::FinalOutput(_)
        | Mode::Settings(_)
        | Mode::Help(_)
        | Mode::Diagnostics(_) => return None,
    };
    let content_height = match &short {
        ShortBody::Lines(lines) | ShortBody::Form(lines, _) => lines.len(),
        ShortBody::Input(errors, rows) => errors.len() + 1 + rows.lines.len(),
        ShortBody::Quick(panel) => usize::from(panel.height.saturating_sub(2)),
    };
    let height = u16::try_from(content_height + 2)
        .unwrap_or(u16::MAX)
        .min(body.height);
    let rect = Rect::new(
        body.x + (body.width - modal_width) / 2,
        body.y + (body.height - height) / 2,
        modal_width,
        height,
    );
    if let ShortBody::Quick(panel) = short {
        restore_body(spans, rect);
        frame.render_widget(Clear, rect);
        if let Mode::QuickPrompt(quick) = &app.mode {
            let title = quick_title(quick, rect.width);
            border_spans(spans, rect, border, &title);
            render_quick_prompt(frame, rect, quick, panel, true);
        }
        return None;
    }
    let inner = open_modal(frame, rect, title, border, spans);
    if inner.is_empty() {
        return None;
    }
    let mut drawn = None;
    match short {
        ShortBody::Lines(lines) => frame.render_widget(
            Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>()),
            inner,
        ),
        ShortBody::Input(errors, rows) => {
            if let Mode::Input(prompt) = &app.mode {
                let input_height = u16::try_from(errors.len() + 1).unwrap_or(u16::MAX);
                let [input, candidates] = Layout::vertical([
                    Constraint::Length(input_height),
                    Constraint::Length(u16::try_from(rows.lines.len()).unwrap_or(u16::MAX)),
                ])
                .areas(inner);
                render_input(frame, input, prompt, &rows.label, errors);
                drawn = render_candidates(frame, candidates, prompt, rows, spans);
            }
            app.drawn_candidates = drawn;
        }
        ShortBody::Form(lines, cursor) => render_form(frame, inner, lines, cursor),
        ShortBody::Quick(_) => {}
    }
    None
}

/// Gives the cells of `rect` the plain text colors again, over the dimmed list.
fn restore_body(spans: &mut Vec<StyledSpan>, rect: Rect) {
    for row in rect.y..rect.y + rect.height {
        spans.push(StyledSpan {
            row,
            cols: rect.x..rect.x + rect.width,
            fg: Some(Role::Text),
            bg: Some(Role::Background),
            attrs: Attrs::NONE,
        });
    }
}

/// Clears `rect`, draws the rounded border with `title` and gives it the `border` role; returns
/// the inside.
fn open_modal(
    frame: &mut Frame,
    rect: Rect,
    title: &str,
    border: Role,
    spans: &mut Vec<StyledSpan>,
) -> Rect {
    restore_body(spans, rect);
    frame.render_widget(Clear, rect);
    let block = rounded_block(title);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    border_spans(spans, rect, border, title);
    inner
}

// ---- Two panes (contracts/two-pane.md) ----

/// The group of rows the Sessions pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    /// The main session: one card (feature 023).
    Main,
    Project(ProjectId),
    Unassigned,
    Nothing,
}

/// An entry of the Projects pane: the main session, a project, or the Unassigned group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sidebar {
    Main,
    Project(ProjectId),
    Unassigned,
}

/// The group that holds the selection.
fn pane_group(app: &App) -> Group {
    match &app.selected {
        Some(Selected::Project(id)) => Group::Project(*id),
        Some(Selected::Session(id)) => app
            .sessions
            .get(*id)
            .map_or(Group::Nothing, |session| Group::Project(session.project)),
        Some(Selected::Unassigned(_)) => Group::Unassigned,
        Some(Selected::Main) => Group::Main,
        None => Group::Nothing,
    }
}

/// The rows of the Projects pane: `Main` first when the main session exists, each project, then
/// the Unassigned entry when it has sessions.
pub(super) fn sidebar_entries(app: &App) -> Vec<Sidebar> {
    let mut entries = Vec::new();
    if app.main.is_some() {
        entries.push(Sidebar::Main);
    }
    entries.extend(
        app.projects
            .projects
            .iter()
            .map(|project| Sidebar::Project(project.id)),
    );
    if !app.unassigned.rows().is_empty() {
        entries.push(Sidebar::Unassigned);
    }
    entries
}

/// The index in `entries` of the row that holds the selection.
pub(super) fn sidebar_holder(app: &App, entries: &[Sidebar]) -> Option<usize> {
    let group = match pane_group(app) {
        Group::Main => Sidebar::Main,
        Group::Project(id) => Sidebar::Project(id),
        Group::Unassigned => Sidebar::Unassigned,
        Group::Nothing => return None,
    };
    entries.iter().position(|entry| *entry == group)
}

/// The cards of the Sessions pane, as the selections they stand for, in tree order. Empty for a
/// folded project and for a group with no session.
pub(super) fn pane_cards(app: &App) -> Vec<Selected> {
    let group = pane_group(app);
    if group == Group::Main {
        return vec![Selected::Main];
    }
    let mut current = None;
    let mut cards = Vec::new();
    for row in app.display_rows() {
        match row {
            ListRow::Project(id) => current = Some(id),
            ListRow::Main => {}
            ListRow::UnassignedHeader => current = None,
            ListRow::Session(id) if group == Group::Project(current.unwrap_or(ProjectId(0))) => {
                cards.push(Selected::Session(id));
            }
            ListRow::Unassigned(handle) if group == Group::Unassigned => {
                cards.push(Selected::Unassigned(handle));
            }
            ListRow::Session(_) | ListRow::Unassigned(_) => {}
        }
    }
    cards
}

/// The width of the Projects pane of a window `width` columns wide.
fn sidebar_width(width: u16) -> u16 {
    (width * 30 / 100).clamp(24, 40)
}

/// Moves `offset` the least that shows rows `first..last` in a window of `height` rows, then keeps
/// the window inside `len` rows.
fn follow(offset: usize, first: usize, last: usize, height: usize, len: usize) -> usize {
    let mut offset = offset;
    if first < offset {
        offset = first;
    } else if last > offset + height {
        offset = last.saturating_sub(height);
    }
    offset.min(len.saturating_sub(height))
}

/// The row of the Projects pane for `entry`: `<edge><fold> <name>  <counts>  <badges>`, narrowed
/// for `width` columns (contracts/two-pane.md §2).
fn sidebar_parts(app: &App, entry: Sidebar, holder: bool, width: usize) -> Vec<Part> {
    let edge = part(
        if holder { "▌" } else { " " },
        if holder { Ink::Edge } else { Ink::Plain },
    );
    let (fold, name, counts, folded_waiting, missing, no_isolation) = match entry {
        Sidebar::Main => {
            let Some(main) = &app.main else {
                return vec![edge];
            };
            let mut counts = StatusCounts::default();
            match main.status {
                SessionStatus::Starting => counts.starting += 1,
                SessionStatus::Working => counts.working += 1,
                SessionStatus::Waiting => counts.waiting += 1,
                SessionStatus::Idle => counts.idle += 1,
                SessionStatus::Exited => counts.exited += 1,
            }
            (' ', "Main".to_string(), counts, false, false, false)
        }
        Sidebar::Project(id) => {
            let Some(index) = app.projects.index_of(id) else {
                return vec![edge];
            };
            let project = &app.projects.projects[index];
            let counts = app.sessions.counts(id);
            (
                if project.folded { '▸' } else { '▾' },
                project.name.clone(),
                counts,
                project.folded && counts.waiting > 0,
                app.missing.contains(&id),
                !project.repository,
            )
        }
        Sidebar::Unassigned => {
            let mut counts = StatusCounts::default();
            for row in app.unassigned.rows() {
                if row.status == SessionStatus::Exited {
                    counts.exited += 1;
                } else {
                    counts.working += 1;
                }
            }
            (' ', "Unassigned".to_string(), counts, false, false, false)
        }
    };
    let mut counts_parts = Vec::new();
    for (status, count) in [
        (SessionStatus::Starting, counts.starting),
        (SessionStatus::Working, counts.working),
        (SessionStatus::Waiting, counts.waiting),
        (SessionStatus::Idle, counts.idle),
        (SessionStatus::Exited, counts.exited),
    ] {
        let (symbol, _) = chip_parts(status);
        if !counts_parts.is_empty() {
            counts_parts.push(part(" ", Ink::Plain));
        }
        counts_parts.push(part(format!("{symbol}{count}"), Ink::Status(status)));
    }
    let mut badges = Vec::new();
    if missing {
        badges.push("missing");
    }
    if folded_waiting {
        badges.push("! waiting");
    }
    if no_isolation {
        badges.push("no isolation");
    }
    let head = vec![edge, part(format!("{fold} "), Ink::Plain)];
    let head_width = 2 + 1;
    let tail_of = |with_counts: bool, badge_count: usize| {
        let mut tail = Vec::new();
        if with_counts {
            tail.push(part("  ", Ink::Plain));
            tail.extend(counts_parts.clone());
        }
        for badge in badges.iter().take(badge_count) {
            tail.push(part(format!("  {badge}"), Ink::Flag));
        }
        tail
    };
    // Badges drop first, right to left; then the counts, whole; then the name is cut.
    let mut choice = (true, badges.len());
    let tail = loop {
        let tail = tail_of(choice.0, choice.1);
        if head_width + cells(&name) + cells(&text_of(&tail)) <= width {
            break tail;
        }
        if choice.1 > 0 {
            choice.1 -= 1;
        } else if choice.0 {
            choice.0 = false;
        } else {
            break Vec::new();
        }
    };
    let name = truncate_name(
        &name,
        width.saturating_sub(head_width + cells(&text_of(&tail))),
    );
    let mut parts = head;
    parts.push(part(name, Ink::Name));
    parts.extend(tail);
    parts
}

/// The two rows of the card of `target`: `<edge> <symbol> <label><flag>  <name>` and
/// `    <tool>  <location>  <time>` (contracts/two-pane.md §3), for `width` columns.
fn card_parts(
    app: &App,
    services: &Services,
    target: &Selected,
    selected: bool,
    now: u64,
    width: usize,
) -> Option<(Vec<Part>, Vec<Part>)> {
    let edge = part(
        if selected { "▌ " } else { "  " },
        if selected { Ink::Edge } else { Ink::Plain },
    );
    let mut spinner = None;
    let (status, flag, name, stopping, meta): (SessionStatus, &str, String, bool, Vec<String>) =
        match target {
            Selected::Session(id) => {
                let session = app.sessions.get(*id)?;
                let (flags, time) = session_flags(app, services, session, now);
                spinner = flags.spinner;
                let flag = if flags.reduced && session.status == SessionStatus::Working {
                    " reduced status"
                } else if flags.low_confidence && session.status == SessionStatus::Working {
                    " ?"
                } else if flags.slow_start && session.status == SessionStatus::Starting {
                    " slow start"
                } else {
                    ""
                };
                let location = match session.location() {
                    Location::ProjectDir => "project dir".to_string(),
                    Location::Branch(branch) => branch.to_string(),
                    Location::Removed => "workspace removed".to_string(),
                };
                (
                    session.status,
                    flag,
                    session.name.clone(),
                    app.stopping.contains_key(&session.id),
                    vec![session.tool.display_name().to_string(), location, time],
                )
            }
            Selected::Unassigned(handle) => {
                let row = app.unassigned.get(handle)?;
                let status = if row.status == SessionStatus::Exited {
                    SessionStatus::Exited
                } else {
                    SessionStatus::Working
                };
                (
                    status,
                    "",
                    display_host_name(handle.as_str()),
                    app.unassigned_stops.contains_key(handle),
                    vec![format_elapsed(now.saturating_sub(row.since))],
                )
            }
            Selected::Main => {
                let main = app.main.as_ref()?;
                spinner = spinner_frame(app, services);
                let since = main.status_since.unwrap_or(main.created_at);
                (
                    main.status,
                    "",
                    "Main".to_string(),
                    false,
                    vec![
                        main.tool.display_name().to_string(),
                        format_elapsed(now.saturating_sub(since)),
                    ],
                )
            }
            Selected::Project(_) => return None,
        };
    let (mut symbol, label, _) = status_symbol(status);
    if status == SessionStatus::Starting {
        symbol = spinner.unwrap_or(symbol);
    }
    let stop = if stopping { "  stopping…" } else { "" };
    let mut first = vec![edge, part(format!("{symbol} {label}"), Ink::Status(status))];
    if !flag.is_empty() {
        first.push(part(flag, Ink::Flag));
    }
    first.push(part("  ", Ink::Plain));
    let head_width = cells(&text_of(&first));
    let stop_width = cells(stop);
    let (name, stop) = if width > head_width + stop_width {
        (truncate_name(&name, width - head_width - stop_width), stop)
    } else {
        (truncate_name(&name, width.saturating_sub(head_width)), "")
    };
    first.push(part(name, Ink::Plain));
    if !stop.is_empty() {
        first.push(part(stop, Ink::Meta));
    }
    // Row 2: whatever of tool, location and time fits, dropped from the right.
    let mut second = vec![part("    ", Ink::Plain)];
    let mut used = 4;
    for (index, item) in meta.iter().enumerate() {
        let piece = if index == 0 {
            item.clone()
        } else {
            format!("  {item}")
        };
        if used + cells(&piece) > width {
            break;
        }
        used += cells(&piece);
        second.push(part(piece, Ink::Meta));
    }
    Some((first, second))
}

/// The symbol, label and status of a status row.
pub(super) fn status_symbol(status: SessionStatus) -> (char, &'static str, SessionStatus) {
    match status {
        SessionStatus::Starting => ('◌', "Starting", status),
        SessionStatus::Working => ('●', "Working", status),
        SessionStatus::Waiting => ('◆', "Waiting", status),
        SessionStatus::Idle => ('◇', "Idle", status),
        SessionStatus::Exited => ('○', "Exited", status),
    }
}

/// Draws one row made of `parts` at `rect.x`, `y`, clipped to `rect`, with its spans.
fn draw_parts(frame: &mut Frame, spans: &mut Vec<StyledSpan>, rect: Rect, y: u16, parts: &[Part]) {
    record_spans(spans, parts, rect.x, y, rect.x + rect.width);
    frame.render_widget(
        Paragraph::new(text_of(parts)),
        Rect::new(rect.x, y, rect.width, 1),
    );
}

/// The two-pane main list (contracts/two-pane.md): the Projects pane at the left, the Sessions
/// pane with the cards and the preview box at the right. Sets the offsets of both panes so the
/// selected row is on screen, and `App.drawn_panes` unless a modal is open. Returns the cells the
/// selection paints.
fn draw_two_pane(
    frame: &mut Frame,
    app: &mut App,
    services: &Services,
    body: Rect,
    now: u64,
    modal: bool,
    spans: &mut Vec<StyledSpan>,
) -> Option<Rect> {
    let side_width = sidebar_width(frame.area().width).min(body.width);
    let side = Rect::new(body.x, body.y, side_width, body.height);
    let main = Rect::new(
        body.x + side_width,
        body.y,
        body.width - side_width,
        body.height,
    );
    let sessions_focused = matches!(
        app.selected,
        Some(Selected::Session(_) | Selected::Unassigned(_))
    );
    let mut selected_area = None;
    let mut panes = DrawnPanes::default();

    // Projects pane.
    let side_title = " Projects ";
    let side_block = rounded_block(side_title);
    let side_content = side_block.inner(side);
    frame.render_widget(side_block, side);
    border_spans(
        spans,
        side,
        if sessions_focused {
            Role::Border
        } else {
            Role::FocusedBorder
        },
        side_title,
    );
    let entries = sidebar_entries(app);
    let holder = sidebar_holder(app, &entries);
    if !side_content.is_empty() {
        let height = usize::from(side_content.height);
        if let Some(holder) = holder {
            app.sidebar_offset = follow(
                app.sidebar_offset,
                holder,
                holder + 1,
                height,
                entries.len(),
            );
        } else {
            app.sidebar_offset = app.sidebar_offset.min(entries.len().saturating_sub(height));
        }
        let mut lines = Vec::new();
        for (index, entry) in entries
            .iter()
            .enumerate()
            .skip(app.sidebar_offset)
            .take(height)
        {
            let y = side_content.y + u16::try_from(index - app.sidebar_offset).unwrap_or(0);
            let is_holder = holder == Some(index);
            let parts = sidebar_parts(app, *entry, is_holder, usize::from(side_content.width));
            draw_parts(frame, spans, side_content, y, &parts);
            lines.push(DrawnLine::Row(match entry {
                Sidebar::Main => ListRow::Main,
                Sidebar::Project(id) => ListRow::Project(*id),
                Sidebar::Unassigned => ListRow::UnassignedHeader,
            }));
            if is_holder && matches!(app.selected, Some(Selected::Project(_) | Selected::Main)) {
                selected_area = Some(Rect::new(side_content.x, y, side_content.width, 1));
            }
        }
        panes.sidebar = DrawnList {
            top: side_content.y,
            height: side_content.height,
            lines,
            left: side_content.x,
            width: side_content.width,
        };
    }

    // Sessions pane.
    let group = pane_group(app);
    let group_name = match group {
        Group::Project(id) => app
            .projects
            .index_of(id)
            .map(|index| app.projects.projects[index].name.clone()),
        Group::Unassigned => Some("Unassigned".to_string()),
        Group::Main => Some("Main".to_string()),
        Group::Nothing => None,
    };
    let main_title = match group_name {
        Some(name) => format!(
            " Sessions · {} ",
            truncate_name(&name, usize::from(main.width.saturating_sub(16)))
        ),
        None => " Sessions ".to_string(),
    };
    let main_block = rounded_block(&main_title);
    let content = main_block.inner(main);
    frame.render_widget(main_block, main);
    border_spans(
        spans,
        main,
        if sessions_focused {
            Role::FocusedBorder
        } else {
            Role::Border
        },
        &main_title,
    );
    if content.is_empty() {
        return selected_area;
    }
    let cards = pane_cards(app);
    if cards.is_empty() {
        let message = match group {
            Group::Project(id)
                if app
                    .projects
                    .index_of(id)
                    .is_some_and(|index| app.projects.projects[index].folded) =>
            {
                let key = app
                    .settings
                    .key_bindings
                    .key_for(Action::Fold)
                    .unwrap_or_default();
                Some(format!("Folded. Press {key} to unfold."))
            }
            Group::Project(_) | Group::Unassigned => {
                let key = app
                    .settings
                    .key_bindings
                    .key_for(Action::NewSession)
                    .unwrap_or_default();
                Some(format!("no sessions · {key} New session"))
            }
            Group::Main | Group::Nothing => None,
        };
        if let Some(message) = message {
            let line = truncate_name(&message, usize::from(content.width.saturating_sub(1)));
            frame.render_widget(
                Paragraph::new(format!(" {line}")),
                Rect::new(content.x, content.y, content.width, 1),
            );
            spans.push(StyledSpan {
                row: content.y,
                cols: content.x..content.x + content.width,
                fg: Some(Role::Muted),
                bg: None,
                attrs: Attrs::NONE,
            });
        }
        app.card_offset = 0;
        if !modal {
            app.drawn_panes = Some(panes);
        }
        return selected_area;
    }

    // The preview box takes the bottom of the pane, leaving at least one card above it.
    // The card of Main is not marked: its entry in the Projects pane holds the selection.
    let selected_card = app
        .selected
        .as_ref()
        .filter(|selected| **selected != Selected::Main)
        .and_then(|selected| cards.iter().position(|card| card == selected));
    let preview: Vec<String> = match &app.selected {
        Some(Selected::Session(id)) => app
            .preview_lines(*id)
            .unwrap_or_default()
            .iter()
            .map(|line| sanitize(line))
            .collect(),
        _ => Vec::new(),
    };
    let wanted = u16::try_from(preview.len() + 2).unwrap_or(u16::MAX);
    let preview_height = wanted.min(content.height.saturating_sub(2));
    let preview_height = if preview.is_empty() || preview_height < 3 {
        0
    } else {
        preview_height
    };
    let window = content.height - preview_height;
    let total = cards.len() * 2;
    let height = usize::from(window);
    app.card_offset = match selected_card {
        Some(index) => follow(app.card_offset, 2 * index, 2 * index + 2, height, total),
        None => app.card_offset.min(total.saturating_sub(height)),
    };
    let width = usize::from(content.width);
    let mut rows = Vec::new();
    for virtual_row in app.card_offset..(app.card_offset + height).min(total) {
        let index = virtual_row / 2;
        let first = virtual_row % 2 == 0;
        let target = &cards[index];
        let selected = selected_card == Some(index);
        let y = content.y + u16::try_from(virtual_row - app.card_offset).unwrap_or(0);
        if let Some((one, two)) = card_parts(app, services, target, selected, now, width) {
            draw_parts(frame, spans, content, y, if first { &one } else { &two });
        }
        rows.push(CardRow {
            target: target.clone(),
            first,
        });
    }
    if let Some(index) = selected_card {
        let start = (2 * index).max(app.card_offset);
        let end = (2 * index + 2).min(app.card_offset + height);
        if start < end {
            selected_area = Some(Rect::new(
                content.x,
                content.y + u16::try_from(start - app.card_offset).unwrap_or(0),
                content.width,
                u16::try_from(end - start).unwrap_or(0),
            ));
        }
    }
    panes.cards = DrawnCards {
        top: content.y,
        left: content.x,
        width: content.width,
        height: window,
        rows,
    };
    if preview_height > 0 {
        let rect = Rect::new(content.x, content.y + window, content.width, preview_height);
        let title = " Preview ";
        let block = rounded_block(title);
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        for row in rect.y..rect.y + rect.height {
            spans.push(StyledSpan {
                row,
                cols: rect.x..rect.x + rect.width,
                fg: Some(Role::Text),
                bg: Some(Role::AltSurface),
                attrs: Attrs::NONE,
            });
        }
        border_spans(spans, rect, Role::Border, title);
        let available = usize::from(inner.width);
        for (line, y) in preview.iter().zip(inner.y..inner.y + inner.height) {
            frame.render_widget(
                Paragraph::new(truncate_name(line, available)),
                Rect::new(inner.x, y, inner.width, 1),
            );
        }
    }
    if !modal {
        app.drawn_panes = Some(panes);
    }
    selected_area
}

/// Which key summary the bottom row shows.
pub(super) fn summary_state(app: &App) -> SummaryState {
    match &app.mode {
        Mode::Browse if app.projects.projects.is_empty() => SummaryState::BrowseEmpty,
        Mode::Browse => match app.selected {
            Some(Selected::Session(id)) => match app.sessions.get(id).map(|s| s.status) {
                Some(status) if status.is_live() => SummaryState::BrowseRunning,
                Some(_) => SummaryState::BrowseExited,
                None => SummaryState::Browse,
            },
            Some(Selected::Unassigned(ref handle)) => match app.unassigned.get(handle) {
                Some(row) if row.status == SessionStatus::Working => SummaryState::BrowseUnassigned,
                Some(_) => SummaryState::BrowseUnassignedExited,
                None => SummaryState::Browse,
            },
            _ => SummaryState::Browse,
        },
        Mode::Input(prompt) => match (&prompt.kind, &prompt.completion) {
            (PromptKind::AddPath, Completion::Listing(_)) => SummaryState::AddInputListing,
            (PromptKind::AddPath, _) => SummaryState::AddInput,
            (PromptKind::Rename(_), _) => SummaryState::Input,
        },
        Mode::QuickPrompt(_) => SummaryState::QuickPrompt,
        Mode::NewSession(form) if form.focus == FormFocus::Prompt => SummaryState::NewSessionPrompt,
        Mode::NewSession(form) if form.isolation_enabled() => SummaryState::NewSessionIsolated,
        Mode::NewSession(_) => SummaryState::NewSession,
        Mode::ConfirmRemove(_) => SummaryState::ConfirmRemove,
        Mode::ConfirmStop(_) | Mode::ConfirmStopUnassigned(_) => SummaryState::ConfirmStop,
        Mode::ConfirmDelete(DeleteDecision::Dirty { .. }) => SummaryState::ConfirmDeleteDirty,
        Mode::ConfirmDelete(
            DeleteDecision::Unverified { .. } | DeleteDecision::ProjectMissing { .. },
        ) => SummaryState::ConfirmDeleteUnverified,
        Mode::ConfirmDelete(_) | Mode::ConfirmDeleteUnassigned(_) => SummaryState::ConfirmDelete,
        Mode::CreateFailed(_) => SummaryState::CreateFailed,
        Mode::FinalOutput(view) if view.content == OutputContent::Gone => SummaryState::OutputGone,
        Mode::FinalOutput(_) => SummaryState::FinalOutput,
        Mode::Settings(view) if view.entry.is_some() => SummaryState::SettingsEntry,
        Mode::Settings(view) => match &view.bindings {
            Some(section) if section.capture.is_some() => SummaryState::KeyBindingsCapture,
            Some(_) => SummaryState::KeyBindings,
            None => SummaryState::Settings,
        },
        Mode::Help(_) => SummaryState::Help,
        Mode::Diagnostics(_) => SummaryState::Diagnostics,
    }
}

/// The help overlay in place of the list: a bordered box titled `Help` holding the visible slice
/// of the content, built afresh for the inside width on every draw so that a remapped key or a
/// resize shows at once. The view records the geometry here, which is where a resize clamps its
/// scroll position. Nothing is selected and the list state is not touched (contracts/help-overlay.md §4).
///
/// Every size is safe, down to an area with no cells: `Block::inner` saturates, so the inside is
/// empty when the border takes everything, and the slice is bounded by the content.
fn render_help(frame: &mut Frame, area: Rect, view: &mut HelpView, bindings: &KeyBindings) {
    let block = Block::default().borders(Borders::ALL).title("Help");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    render_help_body(frame, inner, view, bindings);
}

/// The slice of the help content that fits `inner`, without a border.
fn render_help_body(frame: &mut Frame, inner: Rect, view: &mut HelpView, bindings: &KeyBindings) {
    let lines = help_lines(bindings, usize::from(inner.width));
    view.fit(usize::from(inner.height), lines.len());
    let shown: Vec<Line> = lines
        .into_iter()
        .skip(view.top)
        .take(view.page)
        .map(Line::from)
        .collect();
    frame.render_widget(Paragraph::new(shown), inner);
}

/// The columns the label of a Settings item is padded to.
const SETTINGS_LABEL_WIDTH: usize = 18;

/// The Settings screen in place of the list: the title, a blank line, and the items, each
/// clipped to the width and never wrapped (contracts/settings-screen.md §2). When the area has
/// fewer rows than the items need, the items scroll so that the selected one stays visible.
/// With a number entry open (session limit or heartbeat) its text replaces the value and the terminal cursor sits in
/// it; a rejection is drawn wrapped under the items. Returns the row of the selected item,
/// absolute in the frame.
fn render_settings(
    frame: &mut Frame,
    area: Rect,
    view: &SettingsView,
    settings: &Settings,
) -> Option<u16> {
    let height = usize::from(area.height);
    let header = if height >= 3 { 2 } else { 0 };
    let room = height - header;
    let first = (view.selected.index() + 1).saturating_sub(room);
    let value_column = 2 + SETTINGS_LABEL_WIDTH;
    let mut cursor_column = None;
    let mut lines: Vec<String> = Vec::new();
    if header > 0 {
        lines.push("Settings".to_string());
        lines.push(String::new());
    }
    for item in SettingsItem::ALL.iter().skip(first).take(room) {
        match &view.entry {
            // The entry belongs to the selected item: session limit or heartbeat.
            Some(entry) if *item == view.selected => {
                let (text, column) =
                    entry.window(usize::from(area.width).saturating_sub(value_column));
                lines.push(format!("{}{text}", settings_label(view, *item)));
                cursor_column = Some(value_column + column);
            }
            _ => lines.push(settings_line(view, *item, settings)),
        }
    }
    if let Some(error) = &view.error {
        lines.push(String::new());
        lines.extend(wrap(error, usize::from(area.width)));
    }
    frame.render_widget(
        Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        area,
    );
    // With no room for an item, `first` passes the selected index and nothing is selected.
    let row = header + view.selected.index().checked_sub(first)?;
    let row = (row < height).then(|| area.y + u16::try_from(row).unwrap_or(u16::MAX))?;
    if let Some(column) = cursor_column.filter(|column| *column < usize::from(area.width)) {
        frame.set_cursor_position(Position::new(
            area.x + u16::try_from(column).unwrap_or(u16::MAX),
            row,
        ));
    }
    Some(row)
}

/// The columns the name of a key-bindings row is padded to (the longest name is 20).
const BINDINGS_NAME_WIDTH: usize = 22;

/// The Key bindings section in place of the list: the header, a blank line, the nineteen rows,
/// and the message under them when there is one (a blank line, then the message wrapped). Each
/// row is clipped to the width and never wrapped (contracts/key-bindings-screen.md §2). The
/// message keeps its place and the rows scroll with the rule of [`render_settings`] in what is
/// left, so that the selected one stays visible; where even the message does not fit, its first
/// lines are drawn without the blank line. Returns the row of the selected row, absolute in the
/// frame.
fn render_bindings(
    frame: &mut Frame,
    area: Rect,
    view: &BindingsView,
    settings: &Settings,
) -> Option<u16> {
    let height = usize::from(area.height);
    let mut message = view
        .message
        .as_deref()
        .map(|text| wrap(text, usize::from(area.width)))
        .unwrap_or_default();
    // At least one row is kept for the rows, so the message gives way to it.
    let separator = usize::from(!message.is_empty() && message.len() < height);
    message.truncate(height.saturating_sub(1 + separator));
    let message_height = separator + message.len();
    let header = if height >= message_height + 3 { 2 } else { 0 };
    let room = height - header - message_height;
    let selected = view.selected.index();
    let first = (selected + 1).saturating_sub(room);
    let mut lines: Vec<String> = Vec::new();
    if header > 0 {
        lines.push("Key bindings".to_string());
        lines.push(String::new());
    }
    for row in BindingsRow::ALL.iter().skip(first).take(room) {
        lines.push(bindings_line(view, *row, settings));
    }
    if separator > 0 {
        lines.push(String::new());
    }
    lines.extend(message);
    frame.render_widget(
        Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        area,
    );
    // With no room for a row, `first` passes the selected index and nothing is selected.
    let row = header + selected.checked_sub(first)?;
    (row < header + room).then(|| area.y + u16::try_from(row).unwrap_or(u16::MAX))
}

/// One row: the marker, the name padded to [`BINDINGS_NAME_WIDTH`], and the keys, or
/// `press a key…` on the selected row during a capture. Reset to defaults has no keys.
fn bindings_line(view: &BindingsView, row: BindingsRow, settings: &Settings) -> String {
    let marker = if row == view.selected { "> " } else { "  " };
    match row {
        BindingsRow::Reset => format!("{marker}Reset to defaults"),
        BindingsRow::Action(action) => {
            let keys = if row == view.selected && view.capture.is_some() {
                "press a key\u{2026}".to_string()
            } else {
                settings.key_bindings.keys_of(action).describe()
            };
            format!("{marker}{:<BINDINGS_NAME_WIDTH$}{keys}", action.row_name())
        }
    }
}

/// The marker and the label padded to [`SETTINGS_LABEL_WIDTH`]: what comes before the value.
fn settings_label(view: &SettingsView, item: SettingsItem) -> String {
    let marker = if item == view.selected { "> " } else { "  " };
    format!("{marker}{:<SETTINGS_LABEL_WIDTH$}", item.label())
}

/// One item: the marker, the label, and the value.
fn settings_line(view: &SettingsView, item: SettingsItem, settings: &Settings) -> String {
    format!(
        "{}{}",
        settings_label(view, item),
        view.value_text(item, settings)
    )
}

/// The final output screen in place of the list: the header and the last rows that fit, each
/// clipped to the width and never wrapped (FR-017), or the message for an output of no rows or
/// of none held, wrapped from row 0 (contracts/main-screen.md §2 to §4). Plain text, no style from the agent
/// (FR-014).
fn render_final_output(frame: &mut Frame, area: Rect, view: &OutputView, bindings: &KeyBindings) {
    let delete = bindings.first_key(Action::Remove).describe();
    let detach = bindings.detach().describe();
    let lines = match &view.content {
        OutputContent::Lines(rows) => {
            let room = usize::from(area.height).saturating_sub(1);
            let shown = &rows[rows.len().saturating_sub(room)..];
            std::iter::once(format!(
                "\"{}\" \u{2014} final output (read-only)",
                view.name
            ))
            .chain(shown.iter().cloned())
            .collect()
        }
        OutputContent::Empty => wrap(
            &format!(
                "\"{}\": the agent ended without any output. Press {detach} to go back.",
                view.name
            ),
            usize::from(area.width),
        ),
        OutputContent::Gone => wrap(
            &format!(
                "\"{}\": final output no longer available. Press {delete} to delete it, or {detach} to go back.",
                view.name
            ),
            usize::from(area.width),
        ),
    };
    frame.render_widget(
        Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>()),
        area,
    );
}

/// The diagnostics view in place of the list: the lines of the report, each wrapped to the width
/// and none cut, from `view.scroll` (contracts/diagnostics-view.md §3). Before drawing, `scroll`
/// is clamped to the last page and `page` is set to the rows of the area, so the page keys move
/// by what the user sees. Plain text, no style.
fn render_diagnostics(frame: &mut Frame, area: Rect, view: &mut DiagnosticsView) {
    let width = usize::from(area.width);
    let height = usize::from(area.height);
    let wrapped: Vec<String> = view
        .report
        .lines()
        .iter()
        .flat_map(|line| wrap_indented(line, width))
        .collect();
    view.scroll = view.scroll.min(wrapped.len().saturating_sub(height));
    view.page = height.max(1);
    frame.render_widget(
        Paragraph::new(
            wrapped
                .into_iter()
                .skip(view.scroll)
                .take(height)
                .map(Line::from)
                .collect::<Vec<_>>(),
        ),
        area,
    );
}

/// [`wrap`] for a line that starts with spaces: the text wraps in what is left of the width, and
/// every piece keeps the indent. A word wider than that is split, never cut off.
fn wrap_indented(line: &str, width: usize) -> Vec<String> {
    let text = line.trim_start_matches(' ');
    let indent = line.len() - text.len();
    if indent == 0 || indent >= width {
        return wrap(line, width);
    }
    let pad = " ".repeat(indent);
    wrap(text, width - indent)
        .into_iter()
        .map(|piece| format!("{pad}{piece}"))
        .collect()
}

/// Moves `app.offset` the least that shows the selected row in a window of `height` rows
/// (research P-13), then keeps the window from starting past `rows - height`. Both count drawn
/// rows: headers, the sessions of unfolded projects (S-16), and the Unassigned group with its
/// header (R-14).
fn scroll_to_selection(app: &mut App, height: usize) {
    let rows = app.display_rows();
    let selected = app.selected.as_ref().and_then(|selected| {
        rows.iter()
            .position(|row| row.selection().as_ref() == Some(selected))
    });
    if let Some(selected) = selected {
        if selected < app.offset {
            app.offset = selected;
        } else if height > 0 && selected >= app.offset + height {
            app.offset = selected + 1 - height;
        }
    }
    app.offset = app.offset.min(rows.len().saturating_sub(height));
}

/// One row per drawn row from `app.offset`, as many as the list area has rows. `now` is the wall
/// second the time in status counts up to, and `services` give the adapter of each session's tool.
/// The preview of the selected session goes right under its row and pushes the rows after it down.
/// Returns the row of the selected row when it is drawn, absolute in the frame, and what was drawn
/// on each line from the top of the list, for `App.drawn`.
fn render_rows(
    frame: &mut Frame,
    list: Rect,
    app: &App,
    services: &Services,
    now: u64,
    spans: &mut Vec<StyledSpan>,
) -> (Option<u16>, Vec<DrawnLine>) {
    let display = app.display_rows();
    let free = usize::from(list.height).saturating_sub(display.len());
    let rows = display.into_iter().skip(app.offset);
    let width = usize::from(list.width);
    let mut y = 0_u16;
    let mut selected_row = None;
    let mut drawn = Vec::new();
    for row in rows {
        if y >= list.height {
            break;
        }
        let selected = row
            .selection()
            .is_some_and(|row| app.selected.as_ref() == Some(&row));
        let line = match &row {
            ListRow::Main => app
                .main
                .as_ref()
                .map(|main| main_parts(main, selected, spinner_frame(app, services), width)),
            ListRow::Project(id) => app.projects.index_of(*id).map(|index| {
                let project = &app.projects.projects[index];
                header_parts(
                    project,
                    selected,
                    app.sessions.counts(project.id),
                    app.missing.contains(&project.id),
                    &app.settings.key_bindings,
                    width,
                )
            }),
            ListRow::Session(id) => app.sessions.get(*id).map(|session| {
                let stopping = app.stopping.contains_key(&session.id);
                let (flags, time) = session_flags(app, services, session, now);
                session_parts(session, selected, stopping, flags, &time, width)
            }),
            ListRow::UnassignedHeader => Some(vec![part(
                unassigned_header_line(app.unassigned.rows().len(), width),
                Ink::Plain,
            )]),
            ListRow::Unassigned(handle) => app.unassigned.get(handle).map(|row| {
                let time = format_elapsed(now.saturating_sub(row.since));
                let stopping = app.unassigned_stops.contains_key(handle);
                unassigned_parts(row, selected, stopping, &time, width)
            }),
        };
        let Some(parts) = line else {
            continue;
        };
        record_spans(spans, &parts, list.x, list.y + y, list.x + list.width);
        // A paragraph without wrapping clips at the right edge of its area.
        frame.render_widget(
            Paragraph::new(text_of(&parts)),
            Rect::new(list.x, list.y + y, list.width, 1),
        );
        if selected {
            selected_row = Some(list.y + y);
        }
        y += 1;
        let preview_id = match &row {
            ListRow::Session(id) if selected => Some(*id),
            _ => None,
        };
        drawn.push(DrawnLine::Row(row));
        if let Some(id) = preview_id {
            for line in preview_lines(app, id, free, width) {
                frame.render_widget(
                    Paragraph::new(line),
                    Rect::new(list.x, list.y + y, list.width, 1),
                );
                drawn.push(DrawnLine::Preview);
                y += 1;
            }
        }
    }
    (selected_row, drawn)
}

/// The flags and the time in status of `session` at the wall second `now`. Before a session has a
/// saved start of its status, its time counts from the first observation of this run (from its
/// creation while Starting).
fn session_flags(app: &App, services: &Services, session: &Session, now: u64) -> (Flags, String) {
    let since = crate::status::status_start(
        session.status,
        session.status_since,
        session.created_at,
        app.observations
            .get(&session.id)
            .and_then(|observation| observation.first_observed),
        now,
    );
    let time = format_elapsed(now.saturating_sub(since));
    let flags = Flags {
        low_confidence: app
            .observations
            .get(&session.id)
            .is_some_and(|observation| observation.low_confidence),
        slow_start: slow_start(session.status, since, now),
        reduced: crate::status::reduced_status((services.adapter)(session.tool)),
        spinner: spinner_frame(app, services),
    };
    (flags, time)
}

/// The preview lines under the selected session `id` (contracts/main-screen.md "Preview"): each
/// indented by [`PREVIEW_INDENT`] and cut with `…` to the list `width`, never wrapped. At most
/// `free` lines (the rows the list does not use), dropped from the bottom; none for an Exited
/// session or one that has not been observed yet.
fn preview_lines(app: &App, id: SessionId, free: usize, width: usize) -> Vec<String> {
    let available = width.saturating_sub(PREVIEW_INDENT);
    app.preview_lines(id)
        .unwrap_or_default()
        .iter()
        .take(free)
        .map(|line| {
            // The tracker already cleans every screen row; cleaning again here keeps the buffer
            // free of control characters whatever reaches the preview (FR-016).
            let line = sanitize(line);
            format!("{:PREVIEW_INDENT$}{}", "", truncate_name(&line, available))
        })
        .collect()
}

/// What a session row flags after its status label.
#[derive(Clone, Copy, Default)]
struct Flags {
    low_confidence: bool,
    slow_start: bool,
    /// The session's adapter cannot recognize Idle, so a Working row says so.
    reduced: bool,
    /// The turning symbol of a Starting session in place of `◌` (FR-025); `None` keeps `◌`.
    spinner: Option<char>,
}

/// The braille frames of the Starting spinner, one per 100 ms.
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// The frame of the spinner at the clock of `services`: only with the animation on and color not
/// monochrome. The frame comes from the clock at draw time, so it adds no wake-up and no draw
/// (contracts/two-pane.md §7).
fn spinner_frame(app: &App, services: &Services) -> Option<char> {
    if app.plain_draw || !app.settings.animation || app.depth == ColorDepth::Mono {
        return None;
    }
    let tick = services.timer.now().as_millis() / 100;
    SPINNER
        .get(usize::try_from(tick % 10).unwrap_or(0))
        .copied()
}

/// The row of a session (contracts/main-screen.md "Session row") for a list area `width` columns
/// wide: marker, four spaces of indent, status symbol and label, name, tool, and the location
/// (`project dir`, the branch of the workspace, or `workspace removed`). A session that is being
/// stopped adds `  stopping…` after the location. A row that is too wide narrows in one order
/// (research L-10, FR-020; contracts/row-layout.md §2): the time, then the tool, then the location
/// (`  stopping…` stays), then the name is cut to a prefix and `…`. When even `…` does not fit,
/// `  stopping…` is dropped (FR-004), and after it ` reduced status`, the name taking all the room
/// left each time. Every row fits at 30 columns, the minimum width. What is still too wide below
/// that is clipped by the paragraph.
///
/// `time` is the time in status, the last column; a row that is too wide drops it first.
/// `flags` put ` reduced status` (the adapter has no Idle, FR-008), ` ?` (low confidence, FR-010),
/// or ` slow start` (FR-011) after the label, the first that applies; they are part of the head,
/// and only ` reduced status` gives way, as the last step.
#[cfg(test)]
fn session_line(
    session: &Session,
    selected: bool,
    stopping: bool,
    flags: Flags,
    time: &str,
    width: usize,
) -> String {
    text_of(&session_parts(
        session, selected, stopping, flags, time, width,
    ))
}

/// What a run of a row's text is, for painting (contracts/theme-roles.md §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    /// The default text.
    Plain,
    /// The status symbol and label.
    Status(SessionStatus),
    /// A project name.
    Name,
    /// Tool, location, time in status, counts.
    Meta,
    /// A flag: `?`, ` slow start`, ` reduced status`, `missing`, `no isolation`, `! waiting`.
    Flag,
    /// The selection edge `▌`.
    Edge,
}

/// A run of a row's text and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    text: String,
    ink: Ink,
}

fn part(text: impl Into<String>, ink: Ink) -> Part {
    Part {
        text: text.into(),
        ink,
    }
}

/// The text of `parts`, joined.
fn text_of(parts: &[Part]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect()
}

/// [`session_line`] with each run of text marked with what it is. The text is the row.
fn session_parts(
    session: &Session,
    selected: bool,
    stopping: bool,
    flags: Flags,
    time: &str,
    width: usize,
) -> Vec<Part> {
    let marker = if selected { "> " } else { "  " };
    let (symbol, label) = match session.status {
        SessionStatus::Starting => (flags.spinner.unwrap_or('◌'), "Starting"),
        SessionStatus::Working => ('●', "Working"),
        SessionStatus::Waiting => ('◆', "Waiting"),
        SessionStatus::Idle => ('◇', "Idle"),
        SessionStatus::Exited => ('○', "Exited"),
    };
    let flag = if flags.reduced && session.status == SessionStatus::Working {
        " reduced status"
    } else if flags.low_confidence && session.status == SessionStatus::Working {
        " ?"
    } else if flags.slow_start && session.status == SessionStatus::Starting {
        " slow start"
    } else {
        ""
    };
    let head = |with_flag: bool| {
        let mut parts = vec![
            part(format!("{marker}    "), Ink::Plain),
            part(format!("{symbol} {label}"), Ink::Status(session.status)),
        ];
        if with_flag && !flag.is_empty() {
            parts.push(part(flag, Ink::Flag));
        }
        parts.push(part("  ", Ink::Plain));
        parts
    };
    let tool = format!("  {}", session.tool.display_name());
    let stop = if stopping { "  stopping…" } else { "" };
    let workspace = match session.location() {
        Location::ProjectDir => None,
        Location::Branch(branch) => Some(branch),
        Location::Removed => Some("workspace removed"),
    };
    let fits = |parts: &[Part]| cells(&text_of(parts)) <= width;
    let location = match workspace {
        None => "  project dir".to_string(),
        Some(location) => format!("  {location}"),
    };
    let name = session.name.as_str();
    let compose = |with_tool: bool, with_location: bool, with_time: bool| {
        let mut parts = head(true);
        parts.push(part(name, Ink::Plain));
        if with_tool {
            parts.push(part(tool.as_str(), Ink::Meta));
        }
        if with_location {
            parts.push(part(location.as_str(), Ink::Meta));
        }
        if !stop.is_empty() {
            parts.push(part(stop, Ink::Meta));
        }
        if with_time {
            parts.push(part(format!("  {time}"), Ink::Meta));
        }
        parts
    };
    for (with_tool, with_location, with_time) in [
        (true, true, true),
        (true, true, false),
        (false, true, false),
        (false, false, false),
    ] {
        let parts = compose(with_tool, with_location, with_time);
        if fits(&parts) {
            return parts;
        }
    }
    let with_name = |mut parts: Vec<Part>, name: String, stop: &str| {
        parts.push(part(name, Ink::Plain));
        if !stop.is_empty() {
            parts.push(part(stop, Ink::Meta));
        }
        parts
    };
    let head_width = cells(&text_of(&head(true)));
    let stop_width = cells(stop);
    // The name takes all the room the head and the stop leave, if `…` fits.
    if width > head_width + stop_width {
        let cut = truncate_name(name, width - head_width - stop_width);
        return with_name(head(true), cut, stop);
    }
    // Not even `…` fits: the stop gives way.
    if !stop.is_empty() && width > head_width {
        let cut = truncate_name(name, width - head_width);
        return with_name(head(true), cut, "");
    }
    // Then the note on the status gives way.
    if flag == " reduced status" {
        let bare = head(false);
        let bare_width = cells(&text_of(&bare));
        if width > bare_width {
            let cut = truncate_name(name, width - bare_width);
            return with_name(bare, cut, "");
        }
    }
    let cut = truncate_name(name, width.saturating_sub(head_width + stop_width));
    with_name(head(true), cut, stop)
}

/// The row of the main session (`contracts/main-screen.md` §1): marker, status symbol and label
/// of a session row, the label `Main`, and the tool name. A row that is too wide drops the tool,
/// then cuts the label with `…`: `Main` is the last part to go.
fn main_parts(
    main: &MainSession,
    selected: bool,
    spinner: Option<char>,
    width: usize,
) -> Vec<Part> {
    let marker = if selected { "> " } else { "  " };
    let (mut symbol, label, _) = status_symbol(main.status);
    if main.status == SessionStatus::Starting {
        symbol = spinner.unwrap_or(symbol);
    }
    let head = vec![
        part(format!("{marker}    "), Ink::Plain),
        part(format!("{symbol} {label}"), Ink::Status(main.status)),
        part("  ", Ink::Plain),
    ];
    let tool = format!("  {}", main.tool.display_name());
    let mut full = head.clone();
    full.push(part("Main", Ink::Plain));
    full.push(part(tool, Ink::Meta));
    if cells(&text_of(&full)) <= width {
        return full;
    }
    let head_width = cells(&text_of(&head));
    let mut bare = head;
    bare.push(part(
        truncate_name("Main", width.saturating_sub(head_width)),
        Ink::Plain,
    ));
    bare
}

/// The columns `text` takes on screen: the sum of `CellWidth::cell_width` over its grapheme
/// clusters, control characters skipped. This is what `Buffer::set_stringn` fills, so a row measured
/// here is laid out as drawn. `Span::width` differs: it counts the halfwidth katakana marks
/// U+FF9E and U+FF9F as zero, while the buffer gives each one column.
fn cells(text: &str) -> usize {
    Span::raw(text)
        .styled_graphemes(Style::default())
        .map(|grapheme| usize::from(grapheme.symbol.cell_width()))
        .sum()
}

/// The header of the Unassigned group (contracts/main-screen.md §1): never selected, so it has no
/// marker. A header that is too wide is cut with `…`.
fn unassigned_header_line(count: usize, width: usize) -> String {
    truncate_name(&format!("    Unassigned  {count}"), width)
}

/// The row of an Unassigned session (contracts/main-screen.md §1) for a list area `width` columns
/// wide: marker, indent, status symbol and label, the host name as shown, and the time in status.
/// There is no tool, location, or flag, because the tool is unknown. A row that is too wide drops
/// the time first, then cuts the name with `…`; it never wraps. A row whose stop is running adds
/// `  stopping…` after the name, and that stays when the name is cut.
#[cfg(test)]
fn unassigned_line(
    row: &UnassignedSession,
    selected: bool,
    stopping: bool,
    time: &str,
    width: usize,
) -> String {
    text_of(&unassigned_parts(row, selected, stopping, time, width))
}

/// [`unassigned_line`] with each run of text marked with what it is.
fn unassigned_parts(
    row: &UnassignedSession,
    selected: bool,
    stopping: bool,
    time: &str,
    width: usize,
) -> Vec<Part> {
    let marker = if selected { "> " } else { "  " };
    let (symbol, label, status) = match row.status {
        SessionStatus::Exited => ('○', "Exited", SessionStatus::Exited),
        _ => ('●', "Working", SessionStatus::Working),
    };
    let head = vec![
        part(format!("{marker}    "), Ink::Plain),
        part(format!("{symbol} {label}"), Ink::Status(status)),
        part("  ", Ink::Plain),
    ];
    let name = display_host_name(row.handle.as_str());
    let stop = if stopping { "  stopping…" } else { "" };
    let compose = |name: &str, with_time: bool| {
        let mut parts = head.clone();
        parts.push(part(name, Ink::Plain));
        if !stop.is_empty() {
            parts.push(part(stop, Ink::Meta));
        }
        if with_time {
            parts.push(part(format!("  {time}"), Ink::Meta));
        }
        parts
    };
    for with_time in [true, false] {
        let parts = compose(&name, with_time);
        if cells(&text_of(&parts)) <= width {
            return parts;
        }
    }
    let available = width.saturating_sub(cells(&text_of(&head)) + cells(stop));
    compose(&truncate_name(&name, available), false)
}

/// The header row of a project (contracts/main-screen.md "Group header row") for a list area
/// `width` columns wide: the name is cut first so the counts stay readable; what is still too
/// wide is clipped by the paragraph. A `missing` project's directory is gone: the word comes
/// first in the tail, so it stays visible when the name is cut (research R-15).
#[cfg(test)]
fn header_line(
    project: &Project,
    selected: bool,
    counts: StatusCounts,
    missing: bool,
    bindings: &KeyBindings,
    width: usize,
) -> String {
    text_of(&header_parts(
        project, selected, counts, missing, bindings, width,
    ))
}

/// [`header_line`] with each run of text marked with what it is.
fn header_parts(
    project: &Project,
    selected: bool,
    counts: StatusCounts,
    missing: bool,
    bindings: &KeyBindings,
    width: usize,
) -> Vec<Part> {
    let marker = if selected { "> " } else { "  " };
    let fold = if project.folded { '▸' } else { '▾' };
    let mut tail = Vec::new();
    if missing {
        tail.push(part("  missing", Ink::Flag));
    }
    tail.push(part(
        format!(
            "  Starting {}  Working {}  Waiting {}  Idle {}  Exited {}",
            counts.starting, counts.working, counts.waiting, counts.idle, counts.exited,
        ),
        Ink::Meta,
    ));
    // A folded group hides its sessions, so it says when one of them waits (FR-017).
    if project.folded && counts.waiting > 0 {
        tail.push(part("  ! waiting", Ink::Flag));
    }
    if !project.repository {
        tail.push(part("  no isolation", Ink::Flag));
    }
    if counts.total() == 0 {
        let key = bindings.key_for(Action::NewSession).unwrap_or_default();
        tail.push(part(
            format!("  no sessions · {key} New session"),
            Ink::Meta,
        ));
    }
    // Marker, fold sign, and the space after it take 4 columns.
    let available = width.saturating_sub(4 + cells(&text_of(&tail)));
    let name = truncate_name(&project.name, available);
    let mut parts = vec![
        part(format!("{marker}{fold} "), Ink::Plain),
        part(name, Ink::Name),
    ];
    parts.extend(tail);
    parts
}

/// `name` if it fits in `available` columns; otherwise its longest prefix of at most
/// `available - 1` columns followed by `…`, or just `…` when `available < 2`. The cut is made on
/// grapheme clusters, so a wide character, a combining sequence, or a ZWJ emoji is never split
/// (research L-09, FR-021).
fn truncate_name(name: &str, available: usize) -> String {
    if cells(name) <= available {
        return name.to_string();
    }
    let room = available.saturating_sub(1);
    let mut cut = String::new();
    let mut used = 0;
    if available >= 2 {
        for grapheme in Span::raw(name).styled_graphemes(Style::default()) {
            let grapheme_width = cells(grapheme.symbol);
            if used + grapheme_width > room {
                break;
            }
            used += grapheme_width;
            cut.push_str(grapheme.symbol);
        }
    }
    cut.push('…');
    cut
}

/// Whether the list has no row at all: no project, no Unassigned session and no main session.
fn nothing_listed(app: &App) -> bool {
    app.projects.projects.is_empty() && app.unassigned.rows().is_empty() && app.main.is_none()
}

/// With no project and no Unassigned session, the Main row stands alone: the hint on how to add a
/// project stays below it (`contracts/main-screen.md` §1). `drawn` is the number of lines drawn.
fn render_hint_below(frame: &mut Frame, list: Rect, app: &App, drawn: usize) {
    if !(app.projects.projects.is_empty() && app.unassigned.rows().is_empty()) {
        return;
    }
    let used = u16::try_from(drawn).unwrap_or(u16::MAX).min(list.height);
    render_hint(
        frame,
        Rect::new(list.x, list.y + used, list.width, list.height - used),
    );
}

/// Places the hint at row `floor((height - 1) / 2)` and column `floor((width - 22) / 2)` of `list`.
fn render_hint(frame: &mut Frame, list: Rect) {
    if list.height == 0 {
        return;
    }
    let hint_width = u16::try_from(cells(HINT)).unwrap_or(u16::MAX);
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

/// Every notice line wrapped to `width`, ordered by kind: `DamagedState`, `HostLost`,
/// `StateWrite`, `HostQuery`, `MainSession`, `Session`, `Project`, `MissingTools`.
fn wrapped_notice_lines(app: &App, width: u16) -> Vec<String> {
    NOTICE_ORDER
        .into_iter()
        .flat_map(|kind| app.notices.iter().filter(move |notice| notice.kind == kind))
        .flat_map(|notice: &Notice| notice.lines.iter())
        .flat_map(|line| wrap(line, usize::from(width)))
        .collect()
}

/// Greedy word wrap: a line breaks at the last space that fits. A word wider than `width`
/// is split at the width. An empty line stays one empty line.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let word_width = cells(word);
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
        while cells(rest) > width {
            let split = split_at_width(rest, width);
            lines.push(rest[..split].to_string());
            rest = &rest[split..];
        }
        current = rest.to_string();
        current_width = cells(rest);
    }
    if current_width > 0 || lines.is_empty() {
        lines.push(current);
    }
    lines
}

/// Byte index after the longest prefix of `text` that is at most `width` columns wide
/// (at least one grapheme cluster, so the caller always makes progress).
fn split_at_width(text: &str, width: usize) -> usize {
    let mut used = 0;
    let mut end = 0;
    for grapheme in Span::raw(text).styled_graphemes(Style::default()) {
        let grapheme_width = cells(grapheme.symbol);
        if used + grapheme_width > width && end > 0 {
            return end;
        }
        used += grapheme_width;
        end += grapheme.symbol.len();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::ToolPresence;
    use crate::projects::name::NameError;
    use crate::projects::{ProjectId, ProjectList};
    use crate::session_host::Handle;
    use crate::sessions::stop::{SessionTiming, StopThen, Stopping, UnassignedStop};
    use crate::sessions::{SessionId, SessionStatus};
    use crate::settings::{SessionLimit, ThemeChoice};
    use crate::store::DamagedCopy;
    use crate::ui::keys::Key;
    use crate::ui::mouse::{DrawnLine, DrawnList};
    use crate::ui::settings_screen::{SettingsItem, SettingsView, session_tool_ids};
    use crate::ui::testing::{
        NOW_SECONDS, key_with, select_index, selected_index, services, services_with_readiness,
        sessions, unassigned_rows,
    };
    use crate::ui::{CreateFailure, DeleteDecision, Selected};
    use crate::ui::{Dismiss, name_error_lines};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};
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
            .draw(|frame| {
                let _ = render_content(frame, &mut app, services);
            })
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
                "? Help  a Add project  i Diagnostics  s",
            ],
        ));
    }

    #[test]
    fn hint_is_recentered_after_a_resize() {
        let mut app = App::default();
        let mut terminal = draw(&app, 40, 7);
        terminal.backend_mut().resize(50, 7);
        terminal
            .draw(|frame| {
                let _ = render_content(frame, &mut app, &services());
            })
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
                "? Help  a Add project  i Diagnostics  s Settings",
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
                "? Help  a Add project  i Diagn",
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
                "? Help  a Add project  i Diagnostics  s",
            ],
        ));
    }

    /// Claude Code then Antigravity; `true` means the tool was found.
    fn app_with_tools(claude: bool, antigravity: bool) -> App {
        let presence = |display_name, command: &'static str, installed: bool| ToolPresence {
            id: if command == "agy" {
                "antigravity"
            } else {
                command
            },
            display_name,
            command,
            found: installed.then(|| std::path::PathBuf::from("/usr/bin").join(command)),
        };
        let tools = [
            presence("Claude Code", "claude", claude),
            presence("Antigravity", "agy", antigravity),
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
                "Antigravity (agy) not found: sessions using Antigravity",
                "cannot be created; install it and restart oxherd",
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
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
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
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
                "Antigravity: agy): no sessions can be created; install",
                "Claude Code or Antigravity and restart oxherd",
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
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
                "? Help  a Add project  i Diagnostics  s",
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

        let terminal = draw(&app, 60, 12);

        // List height 3 → hint row 1; width 60 → hint column 19.
        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "",
                "                   Add a project to begin",
                "",
                "Saved state could not be read, so defaults were loaded and",
                "no projects are listed. The damaged file was kept unchanged",
                "at /s/oxherd/state.json.damaged-20261214T090807Z. Running",
                "agents with no record are listed under Unassigned; add your",
                "projects again with a.",
                "expected value at line 1 column 1",
                "Antigravity (agy) not found: sessions using Antigravity",
                "cannot be created; install it and restart oxherd",
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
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
                "? Help  a Add project  i Diagnostics  s",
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
                    "? Help  a Add project  i Diagnostics  s Settings  q Quit",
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

    /// The Browse summary as the 110-column screens of these tests show it: the full line is 113
    /// cells wide, so it ends at `q Qui`.
    const SUMMARY_BROWSE: &str = "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s";
    const SUMMARY_WORKING: &str = "? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Set";
    const SUMMARY_EXITED: &str = "? Help  n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit";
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
                "      ● Working  a  Claude Code  project dir  0s",
                "      ● Working  b  Claude Code  project dir  0s",
                "      ● Working  c  Claude Code  project dir  0s",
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

        let terminal = draw_with(&app, &services(), 80, 6);

        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "> ▸ web  Starting 0  Working 0  Waiting 0  Idle 0  Exited 2",
                "",
                "",
                "",
                "",
                "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Renam",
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
        // 5 list rows over 7 projects: the window starts at the offset, 1.
        let mut app = app_with_count(7, 5);
        app.offset = 1;

        let terminal = draw(&app, 110, 6);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p2  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "  ▾ p3  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "  ▾ p4  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "  ▾ p5  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "> ▾ p6  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_header_wider_than_the_screen_is_clipped_and_never_wraps() {
        let app = app_with_projects(&[("/a/one", true, false), ("/a/two", true, false)], 0);

        let terminal = draw(&app, 30, 6);

        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 0",
                "  ▾ …  Starting 0  Working 0",
                "",
                "",
                "",
                "? Help  a Add project  n New s",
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
                "Enter Confirm  Tab Complete  Esc Cancel",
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
                "Enter Confirm  Tab Complete  Esc Cancel",
            ],
        ));
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(22, 5));
    }

    fn listing_prompt(text: &str, names: &[&str], selected: Option<usize>) -> Prompt {
        use crate::projects::complete::Candidate;
        use crate::ui::{Completion, CompletionList};
        Prompt {
            completion: Completion::Listing(CompletionList {
                dir_part: String::new(),
                candidates: names
                    .iter()
                    .map(|name| Candidate {
                        name: (*name).to_string(),
                        added: false,
                    })
                    .collect(),
                selected,
                partial: false,
            }),
            ..add_prompt(text, Vec::new())
        }
    }

    fn drawn_rows(terminal: &Terminal<TestBackend>) -> Vec<String> {
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    // ---- overflow of the candidate list (feature 027, US3) ----

    #[test]
    fn candidate_window_follows_the_rows_that_are_free() {
        use super::CandidateWindow::{Count, Hidden, Rows};
        let rows = |start, len, more| Rows { start, len, more };
        // Everything fits.
        assert_eq!(candidate_window(3, None, 8), rows(0, 3, None));
        assert_eq!(candidate_window(8, Some(7), 8), rows(0, 8, None));
        // Too many for R >= 2: R - 1 candidates and the `+N more` row.
        assert_eq!(candidate_window(12, None, 8), rows(0, 7, Some(5)));
        assert_eq!(candidate_window(12, Some(9), 8), rows(5, 7, Some(5)));
        assert_eq!(candidate_window(12, Some(11), 8), rows(5, 7, Some(5)));
        assert_eq!(candidate_window(12, Some(4), 2), rows(4, 1, Some(11)));
        // One row left: only the count. None left: nothing.
        assert_eq!(candidate_window(12, Some(4), 1), Count(12));
        assert_eq!(candidate_window(1, None, 1), rows(0, 1, None));
        assert_eq!(candidate_window(12, Some(4), 0), Hidden);
    }

    #[test]
    fn the_candidate_window_stays_put_while_the_selection_stays_inside_it() {
        let starts: Vec<usize> = (0..12)
            .map(|selected| match candidate_window(12, Some(selected), 5) {
                super::CandidateWindow::Rows { start, .. } => start,
                other => panic!("expected rows, found {other:?}"),
            })
            .collect();
        assert_eq!(starts, [0, 0, 0, 0, 4, 4, 4, 4, 8, 8, 8, 8]);
        // Every selection is inside its own window.
        for (selected, start) in starts.iter().enumerate() {
            assert!((*start..start + 4).contains(&selected));
        }
    }

    fn twelve_names() -> Vec<String> {
        (0..12).map(|n| format!("code-{n:02}")).collect()
    }

    fn overflow_rows(width: u16, height: u16) -> Vec<String> {
        let names = twelve_names();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut prompt = listing_prompt("code-", &names, Some(4));
        prompt.errors = vec!["Only the first 5,000 entries of /x were read.".to_string()];
        drawn_rows(&draw(&with_input(App::default(), prompt), width, height))
    }

    #[test]
    fn twelve_candidates_at_80x24_show_seven_rows_and_the_more_row() {
        let rows = overflow_rows(80, 24);
        assert_eq!(
            rows[13..],
            [
                "Only the first 5,000 entries of /x were read.",
                "Add project path: code-",
                "  code-00/",
                "  code-01/",
                "  code-02/",
                "  code-03/",
                "> code-04/",
                "  code-05/",
                "  code-06/",
                "+5 more",
                "Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel",
            ]
        );
    }

    #[test]
    fn twelve_candidates_at_30x6_keep_the_window_on_the_selection_and_the_messages_first() {
        assert_eq!(
            overflow_rows(30, 6),
            [
                "Only the first 5,000 entries",
                "of /x were read.",
                "Add project path: code-",
                "> code-04/",
                "+11 more",
                "Enter Confirm  Tab Next  Shift",
            ]
        );
    }

    #[test]
    fn twelve_candidates_at_30x3_and_30x2_put_the_count_in_the_label() {
        assert_eq!(
            overflow_rows(30, 3),
            [
                "Only the first 5,000 entries",
                "Add project path (12): code-",
                "Enter Confirm  Tab Next  Shift",
            ]
        );
        assert_eq!(
            overflow_rows(30, 2),
            [
                "Add project path (12): code-",
                "Enter Confirm  Tab Next  Shift",
            ]
        );
    }

    #[test]
    fn one_free_row_says_how_many_candidates_there_are() {
        let names = twelve_names();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let prompt = listing_prompt("code-", &names, None);

        // 30x4: one message, the input row and the summary leave one row.
        let mut with_message = prompt.clone();
        with_message.errors = vec!["Reading /x…".to_string()];
        let rows = drawn_rows(&draw(&with_input(App::default(), with_message), 30, 4));

        assert_eq!(rows[0], "Reading /x…");
        assert_eq!(rows[1], "Add project path: code-");
        assert_eq!(rows[2], "12 candidates");
    }

    #[test]
    fn a_registered_candidate_ends_with_added_and_a_long_name_is_cut_before_it() {
        use crate::projects::complete::Candidate;
        use crate::ui::{Completion, CompletionList};
        let long = "x".repeat(60);
        let prompt = Prompt {
            completion: Completion::Listing(CompletionList {
                dir_part: String::new(),
                candidates: [("code", true), ("other", false), (long.as_str(), true)]
                    .into_iter()
                    .map(|(name, added)| Candidate {
                        name: name.to_string(),
                        added,
                    })
                    .collect(),
                selected: None,
                partial: false,
            }),
            ..add_prompt("", Vec::new())
        };
        let app = with_input(App::default(), prompt);

        let rows = drawn_rows(&draw(&app, 40, 10));

        assert_eq!(rows[6], "  code/ · added");
        assert_eq!(rows[7], "  other/");
        assert_eq!(rows[8], format!("  {}… · added", "x".repeat(29)));
        assert_eq!(cells(&rows[8]), 40);
    }

    #[test]
    fn candidate_rows_sit_between_the_input_row_and_the_key_summary() {
        let prompt = listing_prompt("code-", &["code-a", "code-b", "code-c"], Some(1));
        let app = with_input(App::default(), prompt);

        let rows = drawn_rows(&draw(&app, 80, 24));

        // The marker alone carries the selection (the Mono depth has no other cue, C-2).
        assert_eq!(
            rows[19..],
            [
                "Add project path: code-",
                "  code-a/",
                "> code-b/",
                "  code-c/",
                "Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel",
            ]
        );
    }

    #[test]
    fn candidate_rows_come_after_the_message_lines_and_shrink_the_list() {
        let mut prompt = listing_prompt("co", &["code-a", "code-b"], None);
        prompt.errors = vec!["A message".to_string()];
        let app = with_input(App::default(), prompt);

        let rows = drawn_rows(&draw(&app, 40, 7));

        assert_eq!(
            rows[2..],
            [
                "A message",
                "Add project path: co",
                "  code-a/",
                "  code-b/",
                "Enter Confirm  Tab Next  Shift+Tab Previ",
            ]
        );
    }

    #[test]
    fn the_framed_modal_shows_the_candidates_under_the_input_row() {
        let prompt = listing_prompt("code-", &["code-a", "code-b"], Some(1));
        let mut app = with_input(App::default(), prompt);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let _ = render(frame, &mut app, &services());
            })
            .unwrap();

        let rows = drawn_rows(&terminal);

        let input = rows
            .iter()
            .position(|row| row.contains("Add project path: code-"))
            .expect("the input row is drawn");
        assert!(rows[input + 1].contains("  code-a/"), "{rows:?}");
        assert!(rows[input + 2].contains("> code-b/"), "{rows:?}");
    }

    #[test]
    fn a_long_candidate_name_is_cut_and_never_wraps() {
        let prompt = listing_prompt("a", &["a-very-long-directory-name", "ab"], None);
        let app = with_input(App::default(), prompt);

        let rows = drawn_rows(&draw(&app, 14, 8));

        assert_eq!(rows[5..], ["  a-very-long…", "  ab/", "Enter Confirm"]);
    }

    #[test]
    fn the_selected_candidate_row_takes_the_selection_background() {
        let app = with_input(
            App::default(),
            listing_prompt("code-", &["code-a", "code-b"], Some(0)),
        );
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        let mut app = app;
        let mut plan = None;
        terminal
            .draw(|frame| plan = Some(render_content(frame, &mut app, &services())))
            .unwrap();
        let spans = plan.unwrap().spans;

        let selected: Vec<_> = spans
            .iter()
            .filter(|span| span.bg == Some(Role::Surface))
            .collect();
        assert_eq!(selected.len(), 1, "{spans:?}");
        assert_eq!(selected[0].row, 5);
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
                "Enter Confirm  Tab Complete  Esc Cancel",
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
                "Enter Confirm  Tab Complete  Esc Cancel",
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

        let terminal = draw_with(&app, &services(), 110, 6);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ a-really-long-project-di…  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "> ▾ web  Starting 0  Working 3  Waiting 0  Idle 0  Exited 0",
                "      ● Working  a  Claude Code  project dir  0s",
                "      ● Working  b  Claude Code  project dir  0s",
                "      ● Working  c  Claude Code  project dir  0s",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn at_80_columns_the_name_is_an_ellipsis_and_the_row_is_clipped() {
        let app = app_with_projects(&[(&format!("/home/dev/{LONG_NAME}"), true, false)], 0);

        let terminal = draw(&app, 80, 6);

        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "> ▾ …  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New s",
                "",
                "",
                "",
                "",
                "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Renam",
            ],
        ));
    }

    #[test]
    fn a_name_that_fits_exactly_is_not_truncated() {
        // 4 + 3 + 81 columns.
        let app = app_with_projects(&[("/a/web", true, false)], 0);

        let terminal = draw(&app, 88, 6);

        terminal.backend().assert_buffer_lines(screen(
            88,
            &[
                "> ▾ web  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session",
                "",
                "",
                "",
                "",
                "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Rem",
            ],
        ));
    }

    #[test]
    fn a_wide_character_is_never_split_by_the_cut() {
        // Ten two-column characters at width 99: available = 99 - 4 - 81 = 14, so the prefix may
        // use 13 columns: six wide characters (12), then `…`; the 13th column stays blank.
        let app = app_with_projects(&[("/a/界界界界界界界界界界", true, false)], 0);

        let terminal = draw(&app, 99, 6);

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
            .draw(|frame| {
                let _ = render_content(frame, app, &services());
            })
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
        // 5 list rows over 8 projects.
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_count(8, 0);

        let steps = [
            (0, 0),
            (1, 0),
            (4, 0),
            (5, 1),
            (6, 2),
            (7, 3),
            (6, 3),
            (4, 3),
            (3, 3),
            (2, 2),
            (1, 1),
            (0, 0),
        ];
        for (selected, offset) in steps {
            select_index(&mut app, selected);
            let names: Vec<String> = (offset + 1..=offset + 5).map(|n| format!("p{n}")).collect();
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
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_count(8, 7);
        redraw(&mut terminal, &mut app);
        assert_eq!(app.offset, 3);

        terminal.backend_mut().resize(110, 12);
        let names = redraw(&mut terminal, &mut app);

        assert_eq!(app.offset, 0);
        assert_eq!(names, ["p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8"]);
    }

    #[test]
    fn shrinking_the_window_keeps_the_selection_visible() {
        let mut terminal = Terminal::new(TestBackend::new(110, 12)).unwrap();
        let mut app = app_with_count(8, 7);
        redraw(&mut terminal, &mut app);
        assert_eq!(app.offset, 0);

        terminal.backend_mut().resize(110, 6);
        let names = redraw(&mut terminal, &mut app);

        assert_eq!(names, ["p4", "p5", "p6", "p7", "p8"]);
        assert_eq!(app.offset, 3);
    }

    #[test]
    fn a_list_area_of_height_zero_draws_no_header_and_keeps_the_selection() {
        // One row is below the minimum height: the screen is the enlarge message, and the
        // selection is kept for when the window grows.
        let mut terminal = Terminal::new(TestBackend::new(110, 1)).unwrap();
        let mut app = app_with_count(3, 2);

        let names = redraw(&mut terminal, &mut app);

        assert!(names.is_empty());
        assert_eq!(selected_index(&app), Some(2));
        let message = "Window too small. Enlarge it to at least 30×6 (now 110×1). Press q to quit.";
        let column = (110 - cells(message)) / 2;
        terminal
            .backend()
            .assert_buffer_lines(screen(110, &[&format!("{}{message}", " ".repeat(column))]));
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
            .draw(|frame| {
                let _ = render_content(frame, app, &services());
            })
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

    /// The text of each of the first `count` rows of `terminal`, without trailing blanks.
    fn top_rows(terminal: &Terminal<TestBackend>, count: u16) -> Vec<String> {
        let buffer = terminal.backend().buffer();
        (0..count)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                row.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn unassigned_group_renders_after_projects_80x24() {
        let mut app = app_with_session_rows(1, false);
        app.unassigned = unassigned_rows(&[("oxherd-10", 4, true), ("oxherd-2", 3, false)]);

        let terminal = draw(&app, 80, 24);

        assert_eq!(
            top_rows(&terminal, 6),
            [
                "> ▾ p1  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
                "      ● Working  s1  Claude Code  project dir  0s",
                "    Unassigned  2",
                "      ● Working  oxherd-2  0s",
                "      ○ Exited  oxherd-10  0s",
                "",
            ]
        );
    }

    #[test]
    fn a_selected_unassigned_row_is_marked() {
        let mut app = app_with_session_rows(1, false);
        app.unassigned = unassigned_rows(&[("scratch", 3, false)]);
        app.selected = Some(Selected::Unassigned(Handle::listed("scratch")));

        let terminal = draw(&app, 80, 24);

        assert_eq!(
            top_rows(&terminal, 4),
            [
                "  ▾ p1  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
                "      ● Working  s1  Claude Code  project dir  0s",
                "    Unassigned  1",
                ">     ● Working  scratch  0s",
            ]
        );
    }

    #[test]
    fn no_group_without_rows() {
        let app = app_with_session_rows(1, false);

        let terminal = draw(&app, 80, 24);

        let rows = top_rows(&terminal, 24);
        assert!(
            rows.iter().all(|row| !row.contains("Unassigned")),
            "{rows:?}"
        );
        assert_eq!(rows[2], "");
    }

    #[test]
    fn unassigned_rows_without_any_project_replace_the_hint() {
        let app = App {
            unassigned: unassigned_rows(&[("scratch", 3, false)]),
            ..App::default()
        };

        let terminal = draw(&app, 80, 24);

        let rows = top_rows(&terminal, 24);
        assert_eq!(rows[0], "    Unassigned  1");
        assert_eq!(rows[1], "      ● Working  scratch  0s");
        assert!(
            rows.iter()
                .all(|row| !row.contains("Add a project to begin"))
        );
    }

    #[test]
    fn unassigned_row_with_control_chars_renders_question_marks() {
        let mut app = app_with_session_rows(0, false);
        app.unassigned = unassigned_rows(&[("a\x1b[31mb\tc\u{200b}d", 3, false)]);

        let terminal = draw(&app, 80, 24);

        let rows = top_rows(&terminal, 3);
        assert_eq!(rows[2], "      ● Working  a?[31mb?c?d  0s");
        assert!(
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .all(|cell| !cell.symbol().chars().any(char::is_control))
        );
    }

    #[test]
    fn unassigned_rows_truncate_without_wrapping_40x10() {
        let mut app = app_with_session_rows(0, false);
        app.unassigned = unassigned_rows(&[
            ("fits", 3, false),
            // 37 columns with the head: the time would make 41, so it is dropped.
            ("no-room-for-the-time", 4, false),
            // Too long: the name is cut with `…`.
            ("a-very-long-name-that-cannot-fit-at-all", 5, true),
        ]);

        let terminal = draw(&app, 40, 10);

        assert_eq!(
            top_rows(&terminal, 5)[1..],
            [
                "    Unassigned  3",
                "      ○ Exited  a-very-long-name-that-c…",
                "      ● Working  fits  0s",
                "      ● Working  no-room-for-the-time",
            ]
        );
    }

    fn app_with_unassigned_selected(name: &str) -> App {
        let mut app = app_with_session_rows(0, false);
        app.unassigned = unassigned_rows(&[("old-run", 4, true), ("scratch", 3, false)]);
        app.selected = Some(Selected::Unassigned(Handle::listed(name)));
        app
    }

    #[test]
    fn confirm_delete_unassigned_texts() {
        let cases = [
            (
                Mode::ConfirmStopUnassigned(Handle::listed("scratch")),
                "scratch",
                "Stop \"scratch\"? Its agent will be ended. Files are not touched.",
                "y Stop  any other key Cancel",
            ),
            (
                Mode::ConfirmDeleteUnassigned(Handle::listed("scratch")),
                "scratch",
                "Delete \"scratch\"? It has no record in oxherd: its running session will be ended and removed from the session host. Files are not touched.",
                "y Delete  any other key Cancel",
            ),
            (
                Mode::ConfirmDeleteUnassigned(Handle::listed("old-run")),
                "old-run",
                "Delete \"old-run\"? It is removed from the list. Files are not touched.",
                "y Delete  any other key Cancel",
            ),
        ];
        for (mode, name, question, summary) in cases {
            let mut app = app_with_unassigned_selected(name);
            app.mode = mode;

            let terminal = draw(&app, 200, 8);

            let rows = top_rows(&terminal, 8);
            assert_eq!(rows[6], question);
            assert_eq!(rows[7], summary);
            assert!(!terminal.backend().cursor_visible());
        }
    }

    #[test]
    fn a_confirmation_uses_the_displayed_name_and_draws_nothing_for_a_gone_row() {
        let mut app = app_with_session_rows(0, false);
        app.unassigned = unassigned_rows(&[("a\x1b[31mb", 3, false)]);
        app.mode = Mode::ConfirmStopUnassigned(Handle::listed("a\x1b[31mb"));
        let rows = top_rows(&draw(&app, 200, 8), 8);
        assert_eq!(
            rows[6],
            "Stop \"a?[31mb\"? Its agent will be ended. Files are not touched."
        );

        app.mode = Mode::ConfirmDeleteUnassigned(Handle::listed("vanished"));
        let rows = top_rows(&draw(&app, 200, 8), 8);
        assert_eq!(rows[6], "");
        assert_eq!(rows[7], "y Delete  any other key Cancel");
    }

    #[test]
    fn unassigned_row_shows_the_stopping_suffix() {
        let mut app = app_with_unassigned_selected("scratch");
        let timing = SessionTiming::default();
        app.unassigned_stops.insert(
            Handle::listed("scratch"),
            UnassignedStop::requested(
                Handle::listed("scratch"),
                3,
                Duration::ZERO,
                &timing,
                StopThen::MarkExited,
            ),
        );

        let rows = top_rows(&draw(&app, 80, 8), 4);
        assert_eq!(rows[2], "      ○ Exited  old-run  0s");
        assert_eq!(rows[3], ">     ● Working  scratch  stopping…  0s");

        // The time goes first, then the name is cut; `  stopping…` stays.
        let rows = top_rows(&draw(&app, 30, 8), 4);
        assert_eq!(rows[3], ">     ● Working  s…  stopping…");
        let rows = top_rows(&draw(&app, 38, 8), 4);
        assert_eq!(rows[3], ">     ● Working  scratch  stopping…");
    }

    #[test]
    fn the_summary_of_an_unassigned_row_follows_its_status() {
        for (name, summary) in [
            (
                "scratch",
                "? Help  Enter Attach  S Stop  X Delete  ↑↓ Select  i Diagnostics  s Settings  q",
            ),
            (
                "old-run",
                "? Help  Enter Attach  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit",
            ),
        ] {
            let app = app_with_unassigned_selected(name);
            assert_eq!(top_rows(&draw(&app, 80, 8), 8)[7], summary, "{name}");
        }
        // The jump key leads while a recorded session waits.
        let mut app = app_with_unassigned_selected("old-run");
        app.sessions = sessions(&[(1, 1, "w", SessionStatus::Waiting)]);
        assert_eq!(
            top_rows(&draw(&app, 80, 8), 8)[7],
            "? Help  w Next waiting  Enter Attach  X Delete  ↑↓ Select  i Diagnostics  s Sett"
        );
    }

    #[test]
    fn scrolling_counts_session_rows_and_moves_one_row_per_step() {
        // 5 list rows over p1 + 8 sessions + p2 = 10 rows.
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(8, true);

        let rows = app.visible_rows();
        assert_eq!(rows.len(), 10);
        let steps: [(usize, usize, [&str; 5]); 9] = [
            (0, 0, ["p1", "s1", "s2", "s3", "s4"]),
            (4, 0, ["p1", "s1", "s2", "s3", "s4"]),
            (5, 1, ["s1", "s2", "s3", "s4", "s5"]),
            (8, 4, ["s4", "s5", "s6", "s7", "s8"]),
            (9, 5, ["s5", "s6", "s7", "s8", "p2"]),
            (7, 5, ["s5", "s6", "s7", "s8", "p2"]),
            (5, 5, ["s5", "s6", "s7", "s8", "p2"]),
            (4, 4, ["s4", "s5", "s6", "s7", "s8"]),
            (0, 0, ["p1", "s1", "s2", "s3", "s4"]),
        ];
        for (selected, offset, names) in steps {
            app.selected = Some(rows[selected].clone());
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
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(8, true);
        app.selected = Some(Selected::Project(ProjectId(2)));
        redraw_rows(&mut terminal, &mut app);
        assert_eq!(app.offset, 5);

        app.projects = app.projects.with_toggled_fold(ProjectId(1));
        let names = redraw_rows(&mut terminal, &mut app);

        // Two rows are left; the window starts at 0 and shows both.
        assert_eq!(app.offset, 0);
        assert_eq!(names, ["p1", "p2"]);
    }

    #[test]
    fn a_selected_session_row_is_marked_and_its_header_is_not() {
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(2, false);
        app.selected = Some(Selected::Session(SessionId(2)));

        terminal
            .draw(|frame| {
                let _ = render_content(frame, &mut app, &services());
            })
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                "      ● Working  s1  Claude Code  project dir  0s",
                ">     ● Working  s2  Claude Code  project dir  0s",
                "",
                "",
                SUMMARY_WORKING,
            ],
        ));
    }

    #[test]
    fn an_exited_session_row_uses_the_hollow_symbol() {
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(1, false);
        app.sessions =
            app.sessions
                .with_displayed(&[(SessionId(1), SessionStatus::Exited, NOW_SECONDS)]);

        terminal
            .draw(|frame| {
                let _ = render_content(frame, &mut app, &services());
            })
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
                "      ○ Exited  s1  Claude Code  project dir  0s",
                "",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn the_sessions_of_a_folded_project_are_not_drawn() {
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(2, false);
        app.projects = app.projects.with_toggled_fold(ProjectId(1));

        terminal
            .draw(|frame| {
                let _ = render_content(frame, &mut app, &services());
            })
            .unwrap();

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▸ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                "",
                "",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn a_folded_project_header_still_shows_its_counts_after_a_header_click() {
        use ratatui::crossterm::event::{
            Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        let mut terminal = Terminal::new(TestBackend::new(110, 6)).unwrap();
        let mut app = app_with_session_rows(2, false);
        let mut handler = services();
        let draw = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
            terminal
                .draw(|frame| {
                    let _ = render_content(frame, app, &services());
                })
                .unwrap();
        };
        draw(&mut terminal, &mut app);

        app.handle_event(
            &Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 12,
                row: 0,
                modifiers: KeyModifiers::NONE,
            }),
            &mut handler,
        );
        draw(&mut terminal, &mut app);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▸ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                "",
                "",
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
            format!(
                "{:<110}",
                "? Help  a Add project  i Diagnostics  s Settings  q Quit"
            )
        );
    }

    fn settings_app(selected: SettingsItem) -> App {
        let mut view = SettingsView::new(session_tool_ids());
        view.selected = selected;
        App {
            mode: Mode::Settings(view),
            ..App::default()
        }
    }

    const SETTINGS_SUMMARY: &str = "↑↓ Select  Enter/Space Change  Esc Back";

    #[test]
    fn settings_lists_exactly_eleven_items_snapshot() {
        let terminal = draw(&settings_app(SettingsItem::Theme), 80, 24);

        let mut lines = vec![
            "Settings",
            "",
            "> Theme             system",
            "  Mouse             on",
            "  Bell              on",
            "  Animation         on",
            "  Default tool      Claude Code (automatic)",
            "  Default isolation on",
            "  Session limit     10",
            "  Key bindings",
            "  Main session      on (applies at next launch)",
            "  Main events       on",
            "  Heartbeat         15 min",
        ];
        lines.resize(23, "");
        lines.push(SETTINGS_SUMMARY);
        terminal.backend().assert_buffer_lines(screen(80, &lines));
    }

    #[test]
    fn settings_marks_the_selected_item_and_shows_the_saved_values() {
        let mut app = settings_app(SettingsItem::DefaultIsolation);
        app.settings.theme = ThemeChoice::Dark;
        app.settings.bell_enabled = false;
        app.settings.default_isolation = false;
        app.settings.session_limit = SessionLimit::parse("7").unwrap();
        app.settings.mouse_enabled = false;
        let terminal = draw(&app, 60, 10);

        terminal.backend().assert_buffer_lines(screen(
            60,
            &[
                "Settings",
                "",
                "  Theme             dark",
                "  Mouse             off",
                "  Bell              off",
                "  Animation         on",
                "  Default tool      Claude Code (automatic)",
                "> Default isolation off",
                "  Session limit     7",
                SETTINGS_SUMMARY,
            ],
        ));
    }

    #[test]
    fn settings_lists_eleven_items_with_mouse_second_and_heartbeat_last() {
        let mut app = app_with_projects(&[("/a/api", true, false)], 0);
        app.mode = Mode::Settings(SettingsView::new(session_tool_ids()));
        let terminal = draw(&app, 80, 24);
        let text = buffer_text(&terminal);
        assert!(!text.contains("api"), "{text}");
        let items: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("> ") || line.starts_with("  "))
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert_eq!(items.len(), 11, "{text}");
        assert!(items[1].trim_start_matches(['>', ' ']).starts_with("Mouse"));
        assert!(
            items[7]
                .trim_start_matches(['>', ' '])
                .starts_with("Key bindings")
        );
        assert!(
            items[8]
                .trim_start_matches(['>', ' '])
                .starts_with("Main session")
        );
        assert!(
            items[10]
                .trim_start_matches(['>', ' '])
                .starts_with("Heartbeat")
        );
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn settings_at_80x24() {
        let mut app = settings_app(SettingsItem::Bell);
        app.notices.push(Notice {
            kind: NoticeKind::Session,
            lines: vec!["Cannot create a session: no.".to_string()],
            dismiss: Dismiss::OnNextNonQuitKey,
        });
        let terminal = draw(&app, 80, 24);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().collect();

        assert_eq!(rows[0].trim_end(), "Settings");
        assert_eq!(rows[2].trim_end(), "  Theme             system");
        assert_eq!(rows[3].trim_end(), "  Mouse             on");
        assert_eq!(rows[4].trim_end(), "> Bell              on");
        assert_eq!(rows[5].trim_end(), "  Animation         on");
        assert_eq!(rows[8].trim_end(), "  Session limit     10");
        assert_eq!(rows[9].trim_end(), "  Key bindings");
        assert_eq!(rows[22].trim_end(), "Cannot create a session: no.");
        assert_eq!(rows[23].trim_end(), SETTINGS_SUMMARY);
    }

    fn help_app() -> App {
        App {
            mode: Mode::Help(HelpView::new()),
            ..App::default()
        }
    }

    #[test]
    fn help_overlay_at_80x24_top() {
        let terminal = draw(&help_app(), 80, 24);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(rows.len(), 24);
        assert_eq!(rows[0], format!("┌Help{}┐", "─".repeat(74)));
        let lines = help_lines(&KeyBindings::default(), 78);
        // The first 21 content lines, inside the border.
        for (row, line) in rows[1..22].iter().zip(&lines) {
            assert_eq!(*row, format!("│{line:<78}│"));
        }
        assert_eq!(rows[22], format!("└{}┘", "─".repeat(78)));
        assert_eq!(rows[23].trim_end(), "↑↓ Scroll  ?/Esc Close");
        assert!(rows[1].starts_with("│List "), "{}", rows[1]);
        assert!(rows[2].starts_with("│Up / k    Move up"), "{}", rows[2]);
    }

    /// The text of the screen after drawing `app` in place, so that the overlay records its size.
    fn draw_text(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let _ = render_content(frame, app, &services());
            })
            .unwrap();
        buffer_text(&terminal)
    }

    fn help_view(app: &App) -> &HelpView {
        match &app.mode {
            Mode::Help(view) => view,
            other => panic!("not the help overlay: {other:?}"),
        }
    }

    fn press_in(app: &mut App, code: KeyCode) {
        app.handle_event(
            &Event::Key(key_with(code, KeyModifiers::NONE)),
            &mut services(),
        );
    }

    /// The content of the rows inside the border of an 80-column screen, blanks trimmed.
    fn inner_rows(text: &str, first: usize, last: usize) -> Vec<String> {
        text.lines()
            .skip(first)
            .take(last - first)
            .map(|row| row.chars().skip(1).take(78).collect::<String>())
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    #[test]
    fn help_overlay_80x24_scrolls_to_every_line() {
        let mut app = help_app();
        let all: Vec<String> = help_lines(&KeyBindings::default(), 78)
            .iter()
            .map(|line| line.trim_end().to_string())
            .collect();
        assert_eq!(all.len(), 44);
        let mut seen: Vec<String> = Vec::new();
        for step in 0..=23 {
            let text = draw_text(&mut app, 80, 24);
            let view = help_view(&app);
            assert_eq!((view.page, view.last, view.top), (21, 23, step));
            let rows = inner_rows(&text, 1, 22);
            // Each position shows the next window of the content.
            assert_eq!(rows, all[step..step + 21], "top {step}");
            seen.extend(rows);
            press_in(&mut app, KeyCode::Down);
        }
        // One more press at the end changes nothing.
        draw_text(&mut app, 80, 24);
        assert_eq!(help_view(&app).top, 23);
        for line in &all {
            assert!(seen.contains(line), "never shown: {line:?}");
        }
        // The jumps reach the same ends.
        press_in(&mut app, KeyCode::Home);
        draw_text(&mut app, 80, 24);
        assert_eq!(help_view(&app).top, 0);
        // One page is 21 rows, so the end is two presses away.
        press_in(&mut app, KeyCode::PageDown);
        draw_text(&mut app, 80, 24);
        assert_eq!(help_view(&app).top, 21);
        press_in(&mut app, KeyCode::PageDown);
        draw_text(&mut app, 80, 24);
        assert_eq!(help_view(&app).top, 23);
    }

    #[test]
    fn help_overlay_at_80x24_end() {
        let mut app = help_app();
        draw_text(&mut app, 80, 24);
        press_in(&mut app, KeyCode::End);
        let text = draw_text(&mut app, 80, 24);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(rows.len(), 24);
        assert_eq!(rows[0], format!("┌Help{}┐", "─".repeat(74)));
        let lines = help_lines(&KeyBindings::default(), 78);
        for (row, line) in rows[1..22].iter().zip(&lines[23..]) {
            assert_eq!(*row, format!("│{line:<78}│"));
        }
        assert_eq!(
            rows[20],
            format!(
                "│{:<78}│",
                "In the Add project path input, Tab completes a directory name. With candidates"
            )
        );
        assert_eq!(
            rows[21],
            format!(
                "│{:<78}│",
                "shown, Tab or Down selects the next one, and Shift+Tab or Up the previous one."
            )
        );
        assert_eq!(rows[22], format!("└{}┘", "─".repeat(78)));
        assert_eq!(rows[23].trim_end(), "↑↓ Scroll  ?/Esc Close");
    }

    #[test]
    fn help_overlay_at_120x50_shows_everything_and_scroll_keys_do_nothing() {
        let mut app = help_app();
        let lines = help_lines(&KeyBindings::default(), 118);
        let first = draw_text(&mut app, 120, 50);
        let view = help_view(&app);
        assert_eq!((view.page, view.last), (47, 0));
        let rows: Vec<&str> = first.lines().collect();
        for (row, line) in rows[1..].iter().zip(&lines) {
            assert_eq!(*row, format!("│{line:<118}│"));
        }
        assert!(
            rows[1 + lines.len()..48]
                .iter()
                .all(|row| row.starts_with("│ "))
        );
        for code in [
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
        ] {
            press_in(&mut app, code);
            let again = draw_text(&mut app, 120, 50);
            assert_eq!(help_view(&app).top, 0, "{code:?}");
            assert_eq!(again, first, "{code:?}");
        }
    }

    #[test]
    fn help_overlay_draws_at_small_sizes_without_panic() {
        for (width, height) in [
            (40, 10),
            (20, 5),
            (10, 3),
            (3, 3),
            (2, 2),
            (1, 1),
            (0, 0),
            (5, 0),
            (0, 5),
        ] {
            let mut app = help_app();
            for code in [KeyCode::End, KeyCode::PageUp, KeyCode::Down, KeyCode::Home] {
                draw_text(&mut app, width, height);
                press_in(&mut app, code);
            }
            // Smaller than it was, then bigger again.
            draw_text(&mut app, width, height);
            assert!(matches!(app.mode, Mode::Help(_)), "{width}x{height}");
            let view = help_view(&app);
            assert!(view.top <= view.last, "{width}x{height}");
            press_in(&mut app, KeyCode::Esc);
            assert_eq!(app.mode, Mode::Browse, "{width}x{height}");
        }
        // The text is never cut: a narrow overlay scrolls through the whole content.
        let mut app = help_app();
        let text = draw_text(&mut app, 40, 10);
        let view = help_view(&app);
        assert_eq!((view.page, view.last > 0), (7, true));
        assert!(text.lines().next().unwrap().starts_with("┌Help"));

        // Notices take every row the list would have: the overlay has none, and still closes.
        let mut app = help_app();
        for index in 0..8 {
            app.notices.push(Notice {
                kind: NoticeKind::Session,
                lines: vec![format!("Notice number {index}.")],
                dismiss: Dismiss::OnNextNonQuitKey,
            });
        }
        for height in [1, 2, 3, 4, 6, 8] {
            draw_text(&mut app, 30, height);
            assert!(matches!(app.mode, Mode::Help(_)), "height {height}");
        }
        press_in(&mut app, KeyCode::Char('?'));
        assert_eq!(app.mode, Mode::Browse);
    }

    #[test]
    fn resize_keeps_the_top_line_clamped() {
        let mut app = help_app();
        draw_text(&mut app, 80, 24);
        press_in(&mut app, KeyCode::End);
        draw_text(&mut app, 80, 24);
        assert_eq!(help_view(&app).top, 23);
        // Two more rows: the end moves up by two, and the top with it.
        draw_text(&mut app, 80, 26);
        assert_eq!((help_view(&app).top, help_view(&app).last), (21, 21));
        // Everything fits: the top returns to 0 and is not restored by shrinking again.
        draw_text(&mut app, 80, 50);
        assert_eq!((help_view(&app).top, help_view(&app).last), (0, 0));
        draw_text(&mut app, 80, 24);
        assert_eq!((help_view(&app).top, help_view(&app).last), (0, 23));
        // A narrower terminal wraps more lines; the top stays inside the new range.
        press_in(&mut app, KeyCode::End);
        draw_text(&mut app, 80, 24);
        draw_text(&mut app, 30, 24);
        let view = help_view(&app);
        assert!(view.top <= view.last);
        assert_eq!(view.page, 21);
        assert!(view.last > 9);
    }

    #[test]
    fn help_hint_is_visible_at_80_columns_in_every_browse_state() {
        let mut working = app_with_statuses(&[SessionStatus::Working]);
        working.selected = Some(Selected::Session(SessionId(1)));
        let mut exited = app_with_statuses(&[SessionStatus::Exited]);
        exited.selected = Some(Selected::Session(SessionId(1)));
        let mut waiting = app_with_statuses(&[SessionStatus::Waiting]);
        waiting.selected = Some(Selected::Session(SessionId(1)));
        let apps = [
            ("empty", App::default()),
            ("header", app_with_projects(&[("/a/p1", true, false)], 0)),
            ("running", working),
            ("exited", exited),
            ("waiting", waiting),
            ("unassigned", app_with_unassigned_selected("scratch")),
            ("unassigned exited", app_with_unassigned_selected("old-run")),
        ];
        for (name, app) in apps {
            let terminal = draw(&app, 80, 24);
            let text = buffer_text(&terminal);
            let summary = text.lines().last().unwrap();
            assert!(summary.starts_with("? Help  "), "{name}: {summary:?}");
            assert_eq!(summary.chars().count(), 80, "{name}");
        }
    }

    #[test]
    fn settings_clips_at_40x10_and_20x6() {
        let terminal = draw(&settings_app(SettingsItem::Theme), 40, 10);
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "Settings",
                "",
                "> Theme             system",
                "  Mouse             on",
                "  Bell              on",
                "  Animation         on",
                "  Default tool      Claude Code (automat",
                "  Default isolation on",
                "  Session limit     10",
                "↑↓ Select  Enter/Space Change  Esc Back",
            ],
        ));

        // Five rows for the list: the title, a blank line, and three items. Lines are cut at the
        // width, never wrapped.
        let terminal = draw(&settings_app(SettingsItem::Theme), 20, 6);
        terminal.backend().assert_buffer_lines(screen(
            20,
            &[
                "Settings",
                "",
                "> Theme",
                "  Mouse",
                "  Bell",
                "↑↓ Select  Enter/Spa",
            ],
        ));

        // The selected item stays visible by scrolling the items: three rows hold three items.
        for (selected, expected) in [
            (SettingsItem::Mouse, ["  Theme", "> Mouse", "  Bell"]),
            (SettingsItem::Bell, ["  Theme", "  Mouse", "> Bell"]),
            (
                SettingsItem::Animation,
                ["  Mouse", "  Bell", "> Animation"],
            ),
            (
                SettingsItem::DefaultTool,
                ["  Bell", "  Animation", "> Default tool"],
            ),
            (
                SettingsItem::DefaultIsolation,
                ["  Animation", "  Default tool", "> Default isolation"],
            ),
            (
                SettingsItem::SessionLimit,
                ["  Default tool", "  Default isolation", "> Session limit"],
            ),
            (
                SettingsItem::KeyBindings,
                ["  Default isolation", "  Session limit", "> Key bindings"],
            ),
            (
                SettingsItem::MainSession,
                ["  Session limit", "  Key bindings", "> Main session"],
            ),
        ] {
            let terminal = draw(&settings_app(selected), 20, 6);
            let text = buffer_text(&terminal);
            let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
            assert_eq!(rows[0], "Settings", "{selected:?}");
            assert_eq!(rows[2..5], expected, "{selected:?}");
        }
    }

    /// The Main session value, with its hint, is drawn whole at every width that holds it (the
    /// value column is 20, the text 28 characters), and cut at the width below that.
    #[test]
    fn settings_shows_the_main_session_value_with_its_hint_at_every_width_that_holds_it() {
        for width in [80, 60, 48] {
            let terminal = draw(&settings_app(SettingsItem::MainSession), width, 24);
            let text = buffer_text(&terminal);
            let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
            assert_eq!(
                rows[10], "> Main session      on (applies at next launch)",
                "{width}"
            );
        }
        let mut app = settings_app(SettingsItem::MainSession);
        app.settings.main_session = false;
        let terminal = draw(&app, 48, 24);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[10], "> Main session      off (applies at next launch)");
        let terminal = draw(&settings_app(SettingsItem::MainSession), 40, 24);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[10], "> Main session      on (applies at next");
    }

    const SETTINGS_ENTRY_SUMMARY: &str = "Enter Confirm  Esc Cancel";

    /// Settings on Session limit with the entry open on `text`, the cursor after `cursor`
    /// characters.
    fn entry_app(text: &str, cursor: usize, error: Option<&str>) -> App {
        let mut app = settings_app(SettingsItem::SessionLimit);
        if let Mode::Settings(view) = &mut app.mode {
            let mut entry = TextInput::with_text(text.to_string());
            entry.cursor = cursor;
            view.entry = Some(entry);
            view.error = error.map(str::to_string);
        }
        app
    }

    #[test]
    fn settings_entry_on_heartbeat_replaces_only_the_heartbeat_value() {
        let mut app = settings_app(SettingsItem::Heartbeat);
        if let Mode::Settings(view) = &mut app.mode {
            view.entry = Some(TextInput::with_text("5".to_string()));
        }
        let mut terminal = draw(&app, 80, 24);

        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[8], "  Session limit     10");
        assert_eq!(rows[12], "> Heartbeat         5");
        assert_eq!(rows[23], SETTINGS_ENTRY_SUMMARY);
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(21, 12));
    }

    #[test]
    fn settings_entry_replaces_the_limit_value_and_the_cursor_sits_in_it() {
        let mut terminal = draw(&entry_app("42", 2, None), 80, 24);

        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[7], "  Default isolation on");
        assert_eq!(rows[8], "> Session limit     42");
        assert_eq!(rows[9], "  Key bindings");
        assert_eq!(rows[10], "  Main session      on (applies at next launch)");
        assert_eq!(rows[11], "  Main events       on");
        assert_eq!(rows[12], "  Heartbeat         15 min");
        assert_eq!(rows[13], "");
        assert_eq!(rows[23], SETTINGS_ENTRY_SUMMARY);
        // `> ` and the label take 20 columns; the cursor is after the two characters.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(22, 8));

        let mut terminal = draw(&entry_app("42", 1, None), 80, 24);
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(21, 8));

        // An empty entry shows no value, the cursor at its start.
        let mut terminal = draw(&entry_app("", 0, None), 80, 24);
        let text = buffer_text(&terminal);
        assert_eq!(text.lines().nth(8).unwrap().trim_end(), "> Session limit");
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(20, 8));
    }

    #[test]
    fn settings_without_an_entry_has_no_session_limit_cursor() {
        let mut terminal = draw(&settings_app(SettingsItem::SessionLimit), 80, 24);

        let text = buffer_text(&terminal);
        assert_eq!(
            text.lines().nth(8).unwrap().trim_end(),
            "> Session limit     10"
        );
        // With no entry the cursor stays hidden where the backend left it (the origin).
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(0, 0));
    }

    #[test]
    fn settings_limit_message_shows_under_the_items_wrapped_to_the_width() {
        let message = "Session limit must be a whole number from 1 to 9999. The limit stays 10. \
                       Type a number from 1 to 9999 and press Enter, or press Esc to cancel.";
        for width in [80_u16, 50] {
            let app = entry_app("abc", 3, Some(message));
            let terminal = draw(&app, width, 24);
            let text = buffer_text(&terminal);
            let rows: Vec<&str> = text.lines().map(str::trim_end).collect();

            assert_eq!(rows[8], "> Session limit     abc");
            assert_eq!(rows[9], "  Key bindings");
            assert!(rows[10].starts_with("  Main session"), "{}", rows[10]);
            assert!(rows[11].starts_with("  Main events"), "{}", rows[11]);
            assert!(rows[12].starts_with("  Heartbeat"), "{}", rows[12]);
            assert_eq!(rows[13], "", "a blank line under the items");
            let expected = wrap(message, usize::from(width));
            assert!(expected.len() > 1, "the message wraps at {width}");
            assert_eq!(rows[14..14 + expected.len()], expected[..], "width {width}");
            assert_eq!(rows[14 + expected.len()], "");
            assert_eq!(rows[23], SETTINGS_ENTRY_SUMMARY);
        }
    }

    #[test]
    fn settings_resize_keeps_entry() {
        let mut app = entry_app(
            "123456789012345",
            15,
            Some("Session limit must be a whole number."),
        );
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let draw_now = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
            terminal
                .draw(|frame| {
                    let _ = render_content(frame, app, &services());
                })
                .unwrap();
        };

        draw_now(&mut terminal, &mut app);
        let text = buffer_text(&terminal);
        assert_eq!(
            text.lines().nth(8).unwrap().trim_end(),
            "> Session limit     123456789012345"
        );
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(35, 8));

        // Narrower: the window follows the cursor, which stays on the entry's last character.
        terminal.backend_mut().resize(30, 10);
        terminal
            .resize(ratatui::layout::Rect::new(0, 0, 30, 10))
            .unwrap();
        draw_now(&mut terminal, &mut app);
        let text = buffer_text(&terminal);
        assert_eq!(
            text.lines().nth(8).unwrap().trim_end(),
            "> Session limit     789012345"
        );
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(29, 8));
        assert_eq!(
            text.lines().nth(9).unwrap().trim_end(),
            SETTINGS_ENTRY_SUMMARY
        );

        // Wide again: the whole entry is back.
        terminal.backend_mut().resize(80, 24);
        terminal
            .resize(ratatui::layout::Rect::new(0, 0, 80, 24))
            .unwrap();
        draw_now(&mut terminal, &mut app);
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(35, 8));

        // The state the screen draws from never changed.
        let Mode::Settings(view) = &app.mode else {
            panic!("Settings must stay open");
        };
        assert_eq!(view.selected, SettingsItem::SessionLimit);
        let entry = view.entry.as_ref().unwrap();
        assert_eq!((entry.text.as_str(), entry.cursor), ("123456789012345", 15));
    }

    use crate::ui::bindings_screen::{BindingsRow, BindingsView, Capture};
    use crate::ui::keys::Action;

    const BINDINGS_SUMMARY: &str = "↑↓ Select  Enter/Space Change  Esc Back";
    const CAPTURE_SUMMARY: &str = "Press the new key  Esc Cancel";

    /// Settings with the Key bindings section open on `selected`, a capture open on it when
    /// `capturing`.
    fn bindings_app(selected: BindingsRow, capturing: bool) -> App {
        let mut view = SettingsView::new(session_tool_ids());
        view.selected = SettingsItem::KeyBindings;
        let mut section = BindingsView::new();
        section.selected = selected;
        if let (true, BindingsRow::Action(action)) = (capturing, selected) {
            section.capture = Some(Capture {
                action,
                deadline: Duration::from_secs(5),
            });
        }
        view.bindings = Some(section);
        App {
            mode: Mode::Settings(view),
            ..App::default()
        }
    }

    #[test]
    fn key_bindings_section_snapshot_80x24() {
        let terminal = draw(
            &bindings_app(BindingsRow::Action(Action::SelectUp), false),
            80,
            24,
        );

        let mut lines = vec![
            "Key bindings",
            "",
            "> Move up               Up / k",
            "  Move down             Down / j",
            "  Fold                  f",
            "  Add project           a",
            "  Rename                r",
            "  New session           n",
            "  Quick prompt          p",
            "  Attach                Enter",
            "  Jump to next Waiting  w",
            "  Stop                  S",
            "  Delete                X",
            "  Diagnostics           i",
            "  Settings              s",
            "  Help                  ?",
            "  Quit                  q",
            "  Detach                Ctrl+]",
            "  Next session          Alt+.",
            "  Previous session      Alt+,",
            "  Reset to defaults",
        ];
        lines.resize(23, "");
        lines.push(BINDINGS_SUMMARY);
        terminal.backend().assert_buffer_lines(screen(80, &lines));
    }

    #[test]
    fn key_bindings_rows_show_the_keys_in_force() {
        let mut app = bindings_app(BindingsRow::Reset, false);
        app.settings.key_bindings = app
            .settings
            .key_bindings
            .with(Action::Stop, crate::ui::keys::Key::parse("x").unwrap());
        let text = buffer_text(&draw(&app, 80, 24));
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[11], "  Stop                  x");
        assert_eq!(rows[20], "> Reset to defaults");
    }

    #[test]
    fn capture_shows_press_a_key() {
        let app = bindings_app(BindingsRow::Action(Action::Stop), true);
        let terminal = draw(&app, 80, 24);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[11], "> Stop                  press a key\u{2026}");
        // Only the selected row changes.
        assert_eq!(rows[12], "  Delete                X");
        assert_eq!(rows[10], "  Jump to next Waiting  w");
        assert_eq!(rows[23], CAPTURE_SUMMARY);
    }

    #[test]
    fn key_bindings_scrolls_with_selection_in_view() {
        // 80x10: nine rows for the list, two of them the header, so seven rows hold the rows.
        for (selected, first) in [
            (BindingsRow::Action(Action::SelectUp), 0),
            (BindingsRow::Action(Action::Fold), 0),
            (BindingsRow::Action(Action::Attach), 1),
            (BindingsRow::Action(Action::Stop), 3),
            (BindingsRow::Action(Action::Detach), 9),
            (BindingsRow::Action(Action::PreviousSession), 11),
            (BindingsRow::Reset, 12),
        ] {
            let app = bindings_app(selected, false);
            let text = buffer_text(&draw(&app, 80, 10));
            let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
            assert_eq!(rows[0], "Key bindings", "{selected:?}");
            assert_eq!(rows[1], "", "{selected:?}");
            assert_eq!(rows[9], BINDINGS_SUMMARY, "{selected:?}");
            let expected: Vec<String> = bindings_rows_at_80()
                .into_iter()
                .enumerate()
                .skip(first)
                .take(7)
                .map(|(index, row)| {
                    if BindingsRow::ALL[index] == selected {
                        format!("> {}", &row[2..])
                    } else {
                        row
                    }
                })
                .collect();
            assert_eq!(rows[2..9], expected[..], "{selected:?}");
        }
        // 80x24 holds everything at once.
        let app = bindings_app(BindingsRow::Reset, false);
        let text = buffer_text(&draw(&app, 80, 24));
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[2], "  Move up               Up / k");
        assert_eq!(rows[20], "> Reset to defaults");
    }

    /// The nineteen rows as drawn with the default keys and nothing selected.
    fn bindings_rows_at_80() -> Vec<String> {
        [
            "  Move up               Up / k",
            "  Move down             Down / j",
            "  Fold                  f",
            "  Add project           a",
            "  Rename                r",
            "  New session           n",
            "  Quick prompt          p",
            "  Attach                Enter",
            "  Jump to next Waiting  w",
            "  Stop                  S",
            "  Delete                X",
            "  Diagnostics           i",
            "  Settings              s",
            "  Help                  ?",
            "  Quit                  q",
            "  Detach                Ctrl+]",
            "  Next session          Alt+.",
            "  Previous session      Alt+,",
            "  Reset to defaults",
        ]
        .iter()
        .map(|row| row.to_string())
        .collect()
    }

    #[test]
    fn resize_keeps_selection_and_capture() {
        let mut app = bindings_app(BindingsRow::Action(Action::Stop), true);
        let before = app.mode.clone();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let draw_now = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
            terminal
                .draw(|frame| {
                    let _ = render_content(frame, app, &services());
                })
                .unwrap();
        };
        draw_now(&mut terminal, &mut app);
        assert_eq!(
            buffer_text(&terminal).lines().nth(11).unwrap().trim_end(),
            "> Stop                  press a key\u{2026}"
        );

        terminal.backend_mut().resize(40, 8);
        terminal
            .resize(ratatui::layout::Rect::new(0, 0, 40, 8))
            .unwrap();
        draw_now(&mut terminal, &mut app);
        let text = buffer_text(&terminal);
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert!(
            rows.iter()
                .any(|row| row.starts_with("> Stop") && row.contains("press a key")),
            "{text}"
        );
        assert_eq!(rows[7], "Press the new key  Esc Cancel");

        terminal.backend_mut().resize(80, 24);
        terminal
            .resize(ratatui::layout::Rect::new(0, 0, 80, 24))
            .unwrap();
        draw_now(&mut terminal, &mut app);
        assert_eq!(
            buffer_text(&terminal).lines().nth(11).unwrap().trim_end(),
            "> Stop                  press a key\u{2026}"
        );
        // Drawing never changes the state it draws from.
        assert_eq!(app.mode, before);
    }

    const CONFLICT: &str = "X is used by Delete. Stop keeps S. Choose another key, or give Delete a different key first.";

    /// [`bindings_app`] with a message shown.
    fn bindings_app_with_message(selected: BindingsRow, message: &str) -> App {
        let mut app = bindings_app(selected, false);
        let Mode::Settings(view) = &mut app.mode else {
            panic!("Settings is open");
        };
        view.bindings.as_mut().unwrap().message = Some(message.to_string());
        app
    }

    #[test]
    fn section_message_is_drawn_wrapped_under_the_rows() {
        let app = bindings_app_with_message(BindingsRow::Action(Action::Stop), CONFLICT);
        let text = buffer_text(&draw(&app, 80, 24));
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[0], "Key bindings");
        assert_eq!(rows[11], "> Stop                  S");
        // The message takes three rows, so the nineteen rows scroll: Reset is below the fold.
        assert_eq!(rows[19], "  Previous session      Alt+,");
        // A blank line, then the message wrapped to the width.
        assert_eq!(rows[20], "");
        assert_eq!(
            rows[21],
            "X is used by Delete. Stop keeps S. Choose another key, or give Delete a"
        );
        assert_eq!(rows[22], "different key first.");
        assert_eq!(rows[23], BINDINGS_SUMMARY);

        // Narrower: more lines, all under the rows.
        let text = buffer_text(&draw(&app, 40, 24));
        let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
        assert_eq!(rows[19], "");
        assert_eq!(rows[20], "X is used by Delete. Stop keeps S.");
        assert_eq!(rows[21], "Choose another key, or give Delete a");
        assert_eq!(rows[22], "different key first.");
    }

    #[test]
    fn section_message_at_80x10_keeps_the_selected_row_in_view() {
        for selected in BindingsRow::ALL {
            let app = bindings_app_with_message(selected, CONFLICT);
            let text = buffer_text(&draw(&app, 80, 10));
            let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
            assert_eq!(rows.len(), 10, "{selected:?}");
            assert_eq!(rows[0], "Key bindings", "{selected:?}");
            assert_eq!(rows[1], "", "{selected:?}");
            assert_eq!(rows[6], "", "{selected:?}");
            assert_eq!(
                rows[7], "X is used by Delete. Stop keeps S. Choose another key, or give Delete a",
                "{selected:?}"
            );
            assert_eq!(rows[8], "different key first.", "{selected:?}");
            assert_eq!(rows[9], BINDINGS_SUMMARY, "{selected:?}");
            let marked: Vec<&&str> = rows[2..6]
                .iter()
                .filter(|row| row.starts_with("> "))
                .collect();
            assert_eq!(marked.len(), 1, "{selected:?}: {text}");
        }
    }

    #[test]
    fn section_message_stays_inside_the_area_when_it_is_small() {
        let long = "No key arrived within 5 seconds. Your terminal may not send that key; some modifier combinations are kept by the macOS terminal or system. Move up keeps Up / k. Press Enter to try again, or choose a different key.";
        for (width, height) in [
            (80, 8),
            (80, 5),
            (40, 6),
            (30, 4),
            (80, 3),
            (80, 2),
            (80, 1),
        ] {
            for selected in [
                BindingsRow::Action(Action::SelectUp),
                BindingsRow::Action(Action::Detach),
                BindingsRow::Reset,
            ] {
                let app = bindings_app_with_message(selected, long);
                let text = buffer_text(&draw(&app, width, height));
                let rows: Vec<&str> = text.lines().collect();
                assert_eq!(rows.len(), usize::from(height), "{width}x{height}");
                if height >= 2 {
                    assert_eq!(
                        rows[usize::from(height) - 1].trim_end(),
                        BINDINGS_SUMMARY
                            .chars()
                            .take(usize::from(width))
                            .collect::<String>()
                            .trim_end(),
                        "{width}x{height}"
                    );
                }
                // The selected row is drawn whenever the list has a row at all.
                if height >= 2 {
                    assert!(
                        rows[..usize::from(height) - 1]
                            .iter()
                            .any(|row| row.starts_with("> ")),
                        "{width}x{height} {selected:?}: {text}"
                    );
                }
            }
        }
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
        let terminal = draw(&app, width, 6);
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

    /// The row function of one session at `width` columns, for widths below the 30 that a draw
    /// shows (below it the main screen is the enlarge message): `workspace` is `None` for the
    /// project directory, else whether the workspace is removed.
    fn session_line_at(
        width: usize,
        name: &str,
        status: SessionStatus,
        workspace_removed: Option<bool>,
    ) -> String {
        let mut session = sessions(&[(1, 1, name, status)]).sessions.remove(0);
        if let Some(removed) = workspace_removed {
            session.isolated = true;
            session.workspace = Some(workspace(name, removed));
        }
        session_line(&session, true, false, Flags::default(), "0s", width)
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
                "      ○ Exited  fix-login  Claude Code  project dir  0s",
                ">     ● Working  session-1  Claude Code  project dir  0s",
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

        let terminal = draw(&app, 110, 6);

        // The summary of a stopping row is the one of its status.
        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "  ▾ p1  Starting 0  Working 2  Waiting 0  Idle 0  Exited 0",
                ">     ● Working  one  Claude Code  project dir  stopping…  0s",
                "      ● Working  two  Claude Code  project dir  0s",
                "",
                "",
                SUMMARY_WORKING,
            ],
        ));
    }

    #[test]
    fn a_stopping_row_at_30_columns_keeps_the_marker_and_cuts_the_name() {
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

        let terminal = draw(&app, 30, 6);
        let buffer = terminal.backend().buffer();
        let row: String = (0..30u16).map(|x| buffer[(x, 1)].symbol()).collect();

        assert_eq!(row, ">     ● Working  f…  stopping…");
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
                ">     ● Working  one  Claude Code  project dir  0s",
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
                "      ● Working  one",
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
                "      ● Working  one",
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
        // The location goes before the name is cut: 17 columns of head leave 19 for the name,
        // eighteen characters and `…`.
        let row = session_row_at(36, "fix-login-in-checkout", SessionStatus::Working);
        assert_eq!(row, ">     ● Working  fix-login-in-check…");
    }

    #[test]
    fn at_30_columns_the_name_takes_all_the_room_after_the_head() {
        let row = session_row_at(30, "fix-login-in-checkout", SessionStatus::Working);
        assert_eq!(row, ">     ● Working  fix-login-in…");
        assert_eq!(Span::raw(row.as_str()).width(), 30);
    }

    #[test]
    fn a_wide_name_is_never_split_by_the_cut() {
        // Seven columns are left for the name: three wide characters fit with the ellipsis (7).
        let row = session_line_at(24, "日本語日本語", SessionStatus::Working, None);
        assert_eq!(row, ">     ● Working  日本語…");
    }

    #[test]
    fn an_exited_row_has_the_hollow_symbol_and_the_same_columns() {
        let row = session_row_at(60, "old", SessionStatus::Exited);
        assert_eq!(
            row.trim_end(),
            ">     ○ Exited  old  Claude Code  project dir  0s"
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

        let terminal = draw(&app, 110, 6);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0",
                "      ● Working  a  Claude Code  project dir  0s",
                "  ▸ p2  Starting 0  Working 1  Waiting 0  Idle 0  Exited 1",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn no_sessions_shows_only_for_a_project_with_no_session_record() {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "gone", SessionStatus::Exited)]);

        let terminal = draw(&app, 110, 6);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                "> ▾ p1  Starting 0  Working 0  Waiting 0  Idle 0  Exited 1",
                "      ○ Exited  gone  Claude Code  project dir  0s",
                "",
                "",
                "",
                SUMMARY_BROWSE,
            ],
        ));
    }

    #[test]
    fn form_prompt_field_three_lines() {
        let mut app = form_app(false);
        let form = form_mut(&mut app);
        form.focus = FormFocus::Prompt;
        form.prompt
            .insert_str("one\ntwo\nthree\nfour\nfive")
            .unwrap();

        let mut terminal = draw(&app, 110, 12);

        // The field shows its last three lines, the cursor's line at the bottom, and the key
        // summary is the one for the prompt field.
        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "  Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: git was not found on the search path.",
                "> Initial prompt (optional):",
                "  three",
                "  four",
                "  five",
                "Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel",
            ],
        ));
        // The cursor is at the end of `five`: two columns of indent and four characters.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(6, 10));
    }

    #[test]
    fn the_plain_form_at_110x8() {
        let app = form_app(false);

        let terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: git was not found on the search path.",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM,
            ],
        ));
    }

    #[test]
    fn the_terminal_cursor_is_in_the_name_text() {
        let mut terminal = draw(&form_app(false), 110, 10);

        // Row 4 holds the name; `> Name: ` is 8 columns and `session-1` 9 more.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(17, 4));
    }

    #[test]
    fn the_focus_marker_moves_to_the_tool_and_the_cursor_leaves_the_name() {
        let mut app = form_app(false);
        form_mut(&mut app).focus = FormFocus::Tool;

        let mut terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "> Tool: Claude Code",
                "  Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: git was not found on the search path.",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM,
            ],
        ));
        assert_ne!(
            terminal.get_cursor_position().ok(),
            Some(Position::new(17, 4))
        );
    }

    #[test]
    fn the_shared_files_warning_is_the_line_after_the_isolated_line() {
        let app = form_app(true);

        let terminal = draw(&app, 110, 11);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: git was not found on the search path.",
                "Another agent is running in /home/dev/code/api; both agents will share its files.",
                "  Initial prompt (optional):",
                "",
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

        let terminal = draw(&app, 110, 13);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: git was not found on the search path.",
                "  Initial prompt (optional):",
                "",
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

        let mut terminal = draw(&app, 30, 10);

        // `> Name: ` leaves 22 columns; the window ends at the cursor, which has a column of its own.
        terminal.backend().assert_buffer_lines(screen(
            30,
            &[
                "> ▾ …  Starting 0  Working 0",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: nnnnnnnnnnnnnnnnnnnnn",
                "  Isolated workspace: off",
                "Isolation unavailable: git was",
                "not found on the search path.",
                "  Initial prompt (optional):",
                "",
                "Enter Create  Tab Next field",
            ],
        ));
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(29, 3));
    }

    #[test]
    fn a_session_notice_is_drawn_between_the_state_write_and_the_project_notices() {
        let mut app = api_app();
        app.notices = vec![
            Notice::remove_refused(&app.projects.projects[0], 1),
            Notice::session_limit(10, 10, &KeyBindings::default()),
            Notice::no_tool(&["claude"], &["Claude Code"], &KeyBindings::default()),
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
            let buffer = draw(app, 110, 6).backend().buffer().clone();
            let row: String = (0..110u16).map(|x| buffer[(x, 5)].symbol()).collect();
            row.trim_end().to_string()
        };

        assert_eq!(summary(&app), SUMMARY_BROWSE);
        app.selected = Some(Selected::Session(SessionId(1)));
        assert_eq!(summary(&app), SUMMARY_WORKING);
        app.selected = Some(Selected::Session(SessionId(2)));
        assert_eq!(summary(&app), SUMMARY_EXITED);
    }

    // ---- isolated workspaces: locations and the switch (004, US1) ----

    use crate::ui::form::FormIsolation;
    use crate::workspace::{ObjectId, Remaining, RollbackReport, Unavailable, Workspace};

    const SUMMARY_FORM_ISOLATED: &str =
        "Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel";

    fn base() -> ObjectId {
        ObjectId::parse(&"a".repeat(40)).unwrap()
    }

    fn workspace(name: &str, removed: bool) -> Workspace {
        Workspace {
            path: format!("/home/dev/code/api-oxherd/{name}").into(),
            branch: format!("oxherd/{name}"),
            base: base(),
            removed,
        }
    }

    /// The row of one isolated session at `width` columns.
    fn isolated_row_at(
        width: u16,
        name: &str,
        status: SessionStatus,
        removed: bool,
        stopping: bool,
    ) -> String {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, name, status)]);
        app.sessions.sessions[0].isolated = true;
        app.sessions.sessions[0].workspace = Some(workspace(name, removed));
        app.selected = Some(Selected::Session(SessionId(1)));
        if stopping {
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
        }
        let terminal = draw(&app, width, 6);
        let buffer = terminal.backend().buffer();
        (0..width)
            .map(|x| buffer[(x, 1)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn a_workspace_row_shows_the_branch_and_a_removed_one_says_so_at_100_columns() {
        assert_eq!(
            isolated_row_at(100, "fix-login", SessionStatus::Working, false, false),
            ">     ● Working  fix-login  Claude Code  oxherd/fix-login  0s"
        );
        assert_eq!(
            isolated_row_at(100, "quick", SessionStatus::Exited, true, false),
            ">     ○ Exited  quick  Claude Code  workspace removed  0s"
        );
    }

    #[test]
    fn a_workspace_row_drops_the_tool_then_the_location_then_cuts_the_name() {
        // 40 columns: without the tool the branch still fits only for the removed row.
        assert_eq!(
            isolated_row_at(40, "fix-login", SessionStatus::Working, false, false),
            ">     ● Working  fix-login"
        );
        assert_eq!(
            isolated_row_at(40, "quick", SessionStatus::Exited, true, false),
            ">     ○ Exited  quick  workspace removed"
        );
        // 24 columns: the location is gone too; a long name is cut last.
        assert_eq!(
            session_line_at(24, "quick", SessionStatus::Exited, Some(true)),
            ">     ○ Exited  quick"
        );
        assert_eq!(
            session_line_at(
                24,
                "fix-login-in-checkout",
                SessionStatus::Working,
                Some(false)
            ),
            ">     ● Working  fix-lo…"
        );
    }

    #[test]
    fn a_stopping_workspace_row_keeps_its_marker_after_the_branch() {
        assert_eq!(
            isolated_row_at(100, "fix-login", SessionStatus::Working, false, true),
            ">     ● Working  fix-login  Claude Code  oxherd/fix-login  stopping…  0s"
        );
    }

    #[test]
    fn a_project_dir_row_follows_the_one_narrowing_order_at_40_and_24_columns() {
        assert_eq!(
            session_row_at(40, "fix-login", SessionStatus::Working).trim_end(),
            ">     ● Working  fix-login  project dir"
        );
        assert_eq!(
            session_line_at(24, "fix-login", SessionStatus::Working, None),
            ">     ● Working  fix-lo…"
        );
    }

    fn isolation_form(uncommitted: Option<bool>, isolated: bool, shared: bool) -> App {
        let mut app = form_app(shared);
        let form = form_mut(&mut app);
        form.isolation = FormIsolation::Available {
            base: base(),
            uncommitted,
        };
        form.isolated = isolated;
        app
    }

    #[test]
    fn the_form_with_the_switch_on_has_its_own_key_summary() {
        let app = isolation_form(Some(false), true, false);

        let terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: on",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM_ISOLATED,
            ],
        ));
    }

    #[test]
    fn the_form_with_the_switch_off_shows_it_off_and_no_note() {
        let app = isolation_form(Some(true), false, false);

        let terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM_ISOLATED,
            ],
        ));
    }

    #[test]
    fn the_uncommitted_note_shows_only_with_the_switch_on_and_changes_found() {
        let note = "Uncommitted changes in /home/dev/code/api are not carried into the workspace.";
        let with_note = draw(&isolation_form(Some(true), true, false), 110, 11);
        with_note.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: on",
                note,
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM_ISOLATED,
            ],
        ));
        // No changes, or a check that failed: no note.
        for uncommitted in [Some(false), None] {
            let terminal = draw(&isolation_form(uncommitted, true, false), 110, 11);
            let buffer = terminal.backend().buffer();
            let text: String = (0..11u16)
                .flat_map(|y| (0..110u16).map(move |x| (x, y)))
                .map(|position| buffer[position].symbol())
                .collect();
            assert!(!text.contains("Uncommitted"), "{uncommitted:?}");
        }
    }

    #[test]
    fn the_shared_files_warning_is_hidden_while_the_new_session_would_be_isolated() {
        let isolated = isolation_form(Some(false), true, true);
        let terminal = draw(&isolated, 110, 10);
        let buffer = terminal.backend().buffer();
        let text: String = (0..10u16)
            .flat_map(|y| (0..110u16).map(move |x| (x, y)))
            .map(|position| buffer[position].symbol())
            .collect();
        assert!(!text.contains("Another agent"));

        let shared = isolation_form(Some(false), false, true);
        let terminal = draw(&shared, 110, 11);
        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "Another agent is running in /home/dev/code/api; both agents will share its files.",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM_ISOLATED,
            ],
        ));
    }

    #[test]
    fn the_focus_marker_moves_to_the_switch_and_the_cursor_leaves_the_name() {
        let mut app = isolation_form(Some(false), true, false);
        form_mut(&mut app).focus = FormFocus::Isolated;

        let mut terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "  Name: session-1",
                "> Isolated workspace: on",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM_ISOLATED,
            ],
        ));
        assert_ne!(
            terminal.get_cursor_position().ok(),
            Some(Position::new(17, 5))
        );
    }

    #[test]
    fn the_disabled_switch_shows_its_reason_line_and_the_003_key_summary() {
        let mut app = form_app(false);
        form_mut(&mut app).isolation = FormIsolation::Unavailable(Unavailable::NoCommits);

        let terminal = draw(&app, 110, 10);

        terminal.backend().assert_buffer_lines(screen(
            110,
            &[
                HEADER_API,
                "",
                "New session in \"api\"",
                "  Tool: Claude Code",
                "> Name: session-1",
                "  Isolated workspace: off",
                "Isolation unavailable: the repository has no commits yet.",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM,
            ],
        ));
    }
    /// The form of `api` with isolation unavailable for `reason`.
    fn unavailable_form(reason: Unavailable, shared: bool) -> App {
        let mut app = form_app(shared);
        form_mut(&mut app).isolation = FormIsolation::Unavailable(reason);
        app
    }

    #[test]
    fn each_unavailable_reason_shows_its_line_directly_under_the_switch() {
        let lines = [
            (
                Unavailable::GitMissing,
                "Isolation unavailable: git was not found on the search path.",
            ),
            (
                Unavailable::NotTopFolder,
                "Isolation unavailable: /home/dev/code/api is not the top folder of a git repository.",
            ),
            (
                Unavailable::NoCommits,
                "Isolation unavailable: the repository has no commits yet.",
            ),
        ];
        for (reason, line) in lines {
            let app = unavailable_form(reason, false);
            assert_eq!(
                bottom_rows(&app, 110, 5),
                [
                    "  Isolated workspace: off",
                    line,
                    "  Initial prompt (optional):",
                    "",
                    SUMMARY_FORM
                ],
                "{reason:?}"
            );
        }
    }

    #[test]
    fn the_reason_lines_wrap_at_40_columns() {
        let cases: [(Unavailable, &[&str]); 3] = [
            (
                Unavailable::GitMissing,
                &[
                    "Isolation unavailable: git was not found",
                    "on the search path.",
                ],
            ),
            (
                Unavailable::NotTopFolder,
                &[
                    "Isolation unavailable:",
                    "/home/dev/code/api is not the top folder",
                    "of a git repository.",
                ],
            ),
            (
                Unavailable::NoCommits,
                &[
                    "Isolation unavailable: the repository",
                    "has no commits yet.",
                ],
            ),
        ];
        for (reason, reason_rows) in cases {
            let app = unavailable_form(reason, false);
            let mut expected = vec!["  Isolated workspace: off"];
            expected.extend_from_slice(reason_rows);
            expected.extend(["  Initial prompt (optional):", "", SUMMARY_FORM]);
            assert_eq!(
                bottom_rows(&app, 40, expected.len()),
                expected,
                "{reason:?}"
            );
        }
    }

    #[test]
    fn the_shared_files_warning_follows_the_reason_line_and_the_003_key_summary_stays() {
        let app = unavailable_form(Unavailable::NoCommits, true);
        assert_eq!(
            bottom_rows(&app, 40, 9),
            [
                "  Isolated workspace: off",
                "Isolation unavailable: the repository",
                "has no commits yet.",
                "Another agent is running in",
                "/home/dev/code/api; both agents will",
                "share its files.",
                "  Initial prompt (optional):",
                "",
                SUMMARY_FORM,
            ]
        );
    }

    #[test]
    fn a_disabled_switch_never_shows_the_uncommitted_note() {
        let app = unavailable_form(Unavailable::NotTopFolder, false);
        let rows = bottom_rows(&app, 110, 12).join("\n");
        assert!(!rows.contains("Uncommitted changes"));
    }

    /// An app with one isolated session `fix-login` of the given status (the workspace folder
    /// `/home/dev/code/api-oxherd/fix-login`) and the delete question of `decision` open.
    fn delete_app(status: SessionStatus, decision: DeleteDecision) -> App {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(1, 1, "fix-login", status)]);
        app.sessions.sessions[0].isolated = true;
        app.sessions.sessions[0].workspace = Some(workspace("fix-login", false));
        app.selected = Some(Selected::Session(SessionId(1)));
        app.mode = Mode::ConfirmDelete(decision);
        app
    }

    /// The last `count` rows of the screen drawn at `width` columns, trailing blanks cut.
    fn bottom_rows(app: &App, width: u16, count: usize) -> Vec<String> {
        let terminal = draw(app, width, 12);
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..12u16)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect();
        rows[rows.len() - count..].to_vec()
    }

    const SUMMARY_CLEAN: &str = "y Delete  any other key Cancel";
    const SUMMARY_DIRTY: &str =
        "k Keep workspace and branch  d Delete everything  any other key Cancel";
    const SUMMARY_UNVERIFIED: &str = "k Remove session, keep workspace  any other key Cancel";

    #[test]
    fn the_plain_delete_question_is_the_003_text() {
        let mut app = delete_app(
            SessionStatus::Working,
            DeleteDecision::Plain { id: SessionId(1) },
        );
        assert_eq!(
            bottom_rows(&app, 110, 2),
            [
                "Delete \"fix-login\"? Its agent is still running and will be ended first. Files are not touched.",
                SUMMARY_CLEAN,
            ]
        );
        app.sessions = sessions(&[(1, 1, "fix-login", SessionStatus::Exited)]);
        assert_eq!(
            bottom_rows(&app, 110, 2),
            [
                "Delete \"fix-login\"? Files are not touched.",
                SUMMARY_CLEAN
            ]
        );
    }

    #[test]
    fn the_clean_delete_question_names_the_workspace_and_the_branch() {
        let exited = delete_app(
            SessionStatus::Exited,
            DeleteDecision::Clean { id: SessionId(1) },
        );
        assert_eq!(
            bottom_rows(&exited, 110, 2),
            [
                "Delete \"fix-login\"? Its workspace and branch oxherd/fix-login will be removed.",
                SUMMARY_CLEAN,
            ]
        );
        let running = delete_app(
            SessionStatus::Working,
            DeleteDecision::Clean { id: SessionId(1) },
        );
        assert_eq!(
            bottom_rows(&running, 160, 2),
            [
                "Delete \"fix-login\"? Its agent is still running and will be ended first. Its workspace and branch oxherd/fix-login will be removed.",
                SUMMARY_CLEAN,
            ]
        );
        assert_eq!(
            bottom_rows(&running, 60, 4),
            [
                "Delete \"fix-login\"? Its agent is still running and will be",
                "ended first. Its workspace and branch oxherd/fix-login will",
                "be removed.",
                SUMMARY_CLEAN,
            ]
        );
    }

    #[test]
    fn the_dirty_delete_question_counts_and_offers_keep_or_delete_everything() {
        let dirty = |status, changed, unmerged| {
            delete_app(
                status,
                DeleteDecision::Dirty {
                    id: SessionId(1),
                    changed,
                    unmerged,
                },
            )
        };
        assert_eq!(
            bottom_rows(&dirty(SessionStatus::Exited, 3, 0), 110, 2),
            [
                "\"fix-login\" has 3 changed files that exist nowhere else.",
                SUMMARY_DIRTY
            ]
        );
        assert_eq!(
            bottom_rows(&dirty(SessionStatus::Working, 1, 1), 160, 2),
            [
                "\"fix-login\" has 1 changed file and 1 unmerged commit that exist nowhere else. Its agent is still running and will be ended first.",
                SUMMARY_DIRTY
            ]
        );
        assert_eq!(
            bottom_rows(&dirty(SessionStatus::Exited, 0, 2), 40, 3),
            [
                "\"fix-login\" has 2 unmerged commits that",
                "exist nowhere else.",
                &SUMMARY_DIRTY[..40]
            ]
        );
    }

    #[test]
    fn the_unverified_delete_question_shows_the_text_of_the_failed_check_line_by_line() {
        let app = delete_app(
            SessionStatus::Exited,
            DeleteDecision::Unverified {
                id: SessionId(1),
                detail: "fatal: bad object HEAD\nerror: could not read the index".to_string(),
            },
        );
        assert_eq!(
            bottom_rows(&app, 200, 4),
            [
                "Could not verify the workspace of \"fix-login\", so it will not be deleted. Its folder /home/dev/code/api-oxherd/fix-login and branch oxherd/fix-login are left as they are.",
                "fatal: bad object HEAD",
                "error: could not read the index",
                SUMMARY_UNVERIFIED,
            ]
        );
    }

    #[test]
    fn missing_isolated_delete_question() {
        let question = "Could not check \"fix-login\" for uncommitted changes or unmerged commits, because the project directory /a/p1 is missing. Deleting removes the session from the list and leaves its workspace folder /home/dev/code/api-oxherd/fix-login and branch oxherd/fix-login in place.";
        let decision = || DeleteDecision::ProjectMissing {
            id: SessionId(1),
            path: "/a/p1".to_string(),
        };
        // No counts, whether the agent works or has exited; the summary is the unverified one.
        let exited = delete_app(SessionStatus::Exited, decision());
        assert_eq!(bottom_rows(&exited, 300, 2), [question, SUMMARY_UNVERIFIED]);
        let running = delete_app(SessionStatus::Working, decision());
        assert_eq!(
            bottom_rows(&running, 400, 2),
            [
                format!("{question} Its agent is still running and will be ended first."),
                SUMMARY_UNVERIFIED.to_string()
            ]
        );
    }

    #[test]
    fn missing_plain_delete_question() {
        let decision = || DeleteDecision::PlainProjectMissing {
            id: SessionId(1),
            path: "/a/p1".to_string(),
        };
        let exited = delete_app(SessionStatus::Exited, decision());
        assert_eq!(
            bottom_rows(&exited, 110, 3),
            [
                "Delete \"fix-login\"? Files are not touched.",
                "The project directory /a/p1 is missing; Delete removes no files.",
                SUMMARY_CLEAN,
            ]
        );
        let running = delete_app(SessionStatus::Working, decision());
        assert_eq!(
            bottom_rows(&running, 110, 3),
            [
                "Delete \"fix-login\"? Its agent is still running and will be ended first. Files are not touched.",
                "The project directory /a/p1 is missing; Delete removes no files.",
                SUMMARY_CLEAN,
            ]
        );
    }

    #[test]
    fn a_vanished_session_draws_no_delete_question_but_keeps_the_summary() {
        let mut app = delete_app(
            SessionStatus::Exited,
            DeleteDecision::Dirty {
                id: SessionId(9),
                changed: 1,
                unmerged: 0,
            },
        );
        app.sessions = sessions(&[(1, 1, "fix-login", SessionStatus::Exited)]);
        assert_eq!(bottom_rows(&app, 80, 2), ["", SUMMARY_DIRTY]);
    }

    /// The creation-failure dialog of project `api` for session `fix-login`.
    fn failed_app(detail: Option<&str>, leftovers: RollbackReport) -> App {
        let mut app = api_app();
        let form = SessionForm::new(ProjectId(1), vec![claude()], "fix-login".to_string(), false);
        app.mode = Mode::CreateFailed(CreateFailure {
            form,
            name: "fix-login".to_string(),
            what: "the worktree /home/dev/code/api-oxherd/fix-login could not be created"
                .to_string(),
            detail: detail.map(str::to_string),
            leftovers,
        });
        app
    }

    const SUMMARY_FAILED: &str =
        "n Different name  p Run in project directory  any other key Cancel";
    const FAILED_SUMMARY_LINE: &str = "Could not create an isolated workspace for \"fix-login\": the worktree /home/dev/code/api-oxherd/fix-login could not be created. Nothing was created and the repository is unchanged.";

    #[test]
    fn the_creation_failure_dialog_without_an_os_line_is_one_line_and_the_key_summary() {
        let app = failed_app(None, RollbackReport::default());
        assert_eq!(
            bottom_rows(&app, 220, 2),
            [FAILED_SUMMARY_LINE, SUMMARY_FAILED]
        );
    }

    #[test]
    fn the_creation_failure_dialog_shows_the_os_text_on_its_own_line() {
        let app = failed_app(
            Some("fatal: could not write: No space left on device"),
            RollbackReport::default(),
        );
        assert_eq!(
            bottom_rows(&app, 220, 3),
            [
                FAILED_SUMMARY_LINE,
                "fatal: could not write: No space left on device",
                SUMMARY_FAILED,
            ]
        );
    }

    #[test]
    fn the_creation_failure_dialog_shows_a_multi_line_os_text_line_by_line() {
        let app = failed_app(
            Some("fatal: cannot lock ref\nerror: unable to create file"),
            RollbackReport::default(),
        );
        assert_eq!(
            bottom_rows(&app, 220, 4),
            [
                FAILED_SUMMARY_LINE,
                "fatal: cannot lock ref",
                "error: unable to create file",
                SUMMARY_FAILED,
            ]
        );
    }

    #[test]
    fn the_creation_failure_dialog_wraps_the_summary_to_the_width() {
        let app = failed_app(None, RollbackReport::default());
        assert_eq!(
            bottom_rows(&app, 60, 5),
            [
                "Could not create an isolated workspace for \"fix-login\": the",
                "worktree /home/dev/code/api-oxherd/fix-login could not be",
                "created. Nothing was created and the repository is",
                "unchanged.",
                SUMMARY_FAILED[..60].trim_end(),
            ]
        );
    }

    #[test]
    fn the_rollback_dialog_lists_what_remains_and_the_text_of_each_failed_undo() {
        let app = failed_app(
            Some("fatal: boom"),
            RollbackReport {
                remaining: vec![
                    Remaining::Folder {
                        path: std::path::PathBuf::from("/home/dev/code/api-oxherd/fix-login"),
                        detail: "Permission denied (os error 13)".to_string(),
                    },
                    Remaining::Branch {
                        name: "oxherd/fix-login".to_string(),
                        checked_out_at: None,
                        detail: "error: cannot delete branch".to_string(),
                    },
                ],
            },
        );
        assert_eq!(
            bottom_rows(&app, 400, 4),
            [
                "Could not create an isolated workspace for \"fix-login\": the worktree /home/dev/code/api-oxherd/fix-login could not be created. Undoing the attempt also failed; these remain: folder /home/dev/code/api-oxherd/fix-login, branch oxherd/fix-login. Remove them yourself, or press n or p to continue without them.",
                "Permission denied (os error 13)",
                "error: cannot delete branch",
                SUMMARY_FAILED,
            ]
        );
    }

    // ---- isolated workspaces: Delete notices (004, US5) ----

    /// An app browsing with one Exited session left and the notice of a Delete of `fix-login`
    /// whose removal answered `report`.
    fn deleted_app(report: &crate::workspace::RemovalReport) -> App {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        app.sessions = sessions(&[(2, 1, "other", SessionStatus::Exited)]);
        app.selected = Some(Selected::Session(SessionId(2)));
        app.notices.extend(Notice::workspace_deleted(
            "fix-login",
            &workspace("fix-login", false),
            report,
        ));
        app
    }

    #[test]
    fn the_gone_branch_notice_names_the_folder_and_the_leftover_branch() {
        let app = deleted_app(&crate::workspace::RemovalReport {
            folder_already_gone: true,
            stale_registration_removed: true,
            ..Default::default()
        });
        assert_eq!(
            bottom_rows(&app, 400, 2),
            [
                "Deleted \"fix-login\". Its workspace folder /home/dev/code/api-oxherd/fix-login was already gone; removed the stale registration and the leftover branch oxherd/fix-login.",
                SUMMARY_EXITED,
            ]
        );
        let app = deleted_app(&crate::workspace::RemovalReport {
            folder_already_gone: true,
            ..Default::default()
        });
        assert_eq!(
            bottom_rows(&app, 400, 2)[0],
            "Deleted \"fix-login\". Its workspace folder /home/dev/code/api-oxherd/fix-login was already gone; removed the leftover branch oxherd/fix-login."
        );
    }

    #[test]
    fn the_gone_all_notice_wraps_to_the_width() {
        let app = deleted_app(&crate::workspace::RemovalReport {
            folder_already_gone: true,
            branch_already_gone: true,
            stale_registration_removed: true,
            ..Default::default()
        });
        assert_eq!(
            bottom_rows(&app, 400, 2)[0],
            "Deleted \"fix-login\". Its workspace folder /home/dev/code/api-oxherd/fix-login and branch oxherd/fix-login were already gone; removed the stale registration."
        );
        assert_eq!(
            bottom_rows(&app, 60, 5),
            [
                "Deleted \"fix-login\". Its workspace folder",
                "/home/dev/code/api-oxherd/fix-login and branch",
                "oxherd/fix-login were already gone; removed the stale",
                "registration.",
                // The summary is wider than 60 columns and is cut at the width.
                "? Help  n New session  Enter Attach  X Delete  ↑↓ Select  f",
            ]
        );
    }

    #[test]
    fn the_remains_notice_lists_a_folder_and_a_branch_with_the_text_of_each_step() {
        let app = deleted_app(&crate::workspace::RemovalReport {
            remaining: vec![
                Remaining::Folder {
                    path: std::path::PathBuf::from("/home/dev/code/api-oxherd/fix-login"),
                    detail: "fatal: cannot remove a locked working tree".to_string(),
                },
                Remaining::Branch {
                    name: "oxherd/fix-login".to_string(),
                    checked_out_at: None,
                    detail: "error: cannot delete branch".to_string(),
                },
            ],
            ..Default::default()
        });
        assert_eq!(
            bottom_rows(&app, 400, 4),
            [
                "Deleted \"fix-login\", but part of its workspace could not be removed. Still on disk: folder /home/dev/code/api-oxherd/fix-login, branch oxherd/fix-login. Nothing else was changed. Remove them yourself when you no longer need them.",
                "fatal: cannot remove a locked working tree",
                "error: cannot delete branch",
                SUMMARY_EXITED,
            ]
        );
    }

    #[test]
    fn the_remains_notice_says_where_the_branch_is_checked_out() {
        let app = deleted_app(&crate::workspace::RemovalReport {
            folder_already_gone: true,
            remaining: vec![Remaining::Branch {
                name: "oxherd/fix-login".to_string(),
                checked_out_at: Some(std::path::PathBuf::from("/home/dev/code/second")),
                detail: "error: Cannot delete branch 'oxherd/fix-login' checked out at '/home/dev/code/second'".to_string(),
            }],
            ..Default::default()
        });
        assert_eq!(
            bottom_rows(&app, 400, 3),
            [
                "Deleted \"fix-login\", but part of its workspace could not be removed. Still on disk: branch oxherd/fix-login (checked out at /home/dev/code/second). Nothing else was changed. Remove them yourself when you no longer need them.",
                "error: Cannot delete branch 'oxherd/fix-login' checked out at '/home/dev/code/second'",
                SUMMARY_EXITED,
            ]
        );
    }

    /// The rows of the list that show a session, trimmed of trailing blanks, at 110 columns.
    fn session_rows(app: &App) -> Vec<String> {
        session_rows_with(app, &services())
    }

    /// [`session_rows`] drawn with `services`.
    fn session_rows_with(app: &App, services: &Services) -> Vec<String> {
        let terminal = draw_with(app, services, 110, 12);
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .filter(|row| row.contains("Claude Code"))
            .collect()
    }

    fn app_with_statuses(statuses: &[SessionStatus]) -> App {
        let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
        let rows: Vec<_> = statuses
            .iter()
            .enumerate()
            .map(|(index, status)| (index as u64 + 1, 1, "s", *status))
            .collect();
        app.sessions = sessions(&rows);
        app
    }

    #[test]
    fn five_distinct_symbols_and_labels() {
        let app = app_with_statuses(&[
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ]);
        assert_eq!(
            session_rows(&app),
            [
                "      ◌ Starting  s  Claude Code  project dir  0s",
                "      ● Working  s  Claude Code  project dir  0s",
                "      ◆ Waiting  s  Claude Code  project dir  0s",
                "      ◇ Idle  s  Claude Code  project dir  0s",
                "      ○ Exited  s  Claude Code  project dir  0s",
            ]
        );
    }

    #[test]
    fn low_confidence_flag_after_label() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Working]);
        app.observations.insert(
            SessionId(1),
            crate::status::Observation {
                low_confidence: true,
                ..Default::default()
            },
        );
        assert_eq!(
            session_rows(&app),
            [
                "      ● Working ?  s  Claude Code  project dir  0s",
                "      ● Working  s  Claude Code  project dir  0s",
            ]
        );
    }

    #[test]
    fn low_confidence_flag_survives_narrowing() {
        let app = app_with_statuses(&[SessionStatus::Working]);
        let session = &app.sessions.sessions[0];
        for width in [60, 40, 24, 18, 14] {
            let row = session_line(
                session,
                false,
                false,
                Flags {
                    low_confidence: true,
                    ..Default::default()
                },
                "0s",
                width,
            );
            assert!(row.contains("Working ?"), "{row:?} at {width}");
        }
    }

    #[test]
    fn reduced_status_note_on_working_row_without_idle() {
        // The readiness fake declares `idle: false`.
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Working]);
        app.observations.insert(
            SessionId(1),
            crate::status::Observation {
                low_confidence: true,
                ..Default::default()
            },
        );
        assert_eq!(
            session_rows_with(&app, &services_with_readiness()),
            [
                "      ● Working reduced status  s  Claude Code  project dir  0s",
                "      ● Working reduced status  s  Claude Code  project dir  0s",
            ]
        );
    }

    #[test]
    fn no_reduced_note_with_idle() {
        // The scripted fake declares `idle: true`.
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Working]);
        app.observations.insert(
            SessionId(1),
            crate::status::Observation {
                low_confidence: true,
                ..Default::default()
            },
        );
        assert_eq!(
            session_rows(&app),
            [
                "      ● Working ?  s  Claude Code  project dir  0s",
                "      ● Working  s  Claude Code  project dir  0s",
            ]
        );
    }

    #[test]
    fn reduced_note_only_on_working() {
        for status in [
            SessionStatus::Starting,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ] {
            let app = app_with_statuses(&[status]);
            let rows = session_rows_with(&app, &services_with_readiness());
            assert!(!rows[0].contains("reduced status"), "{status:?}: {rows:?}");
        }
    }

    #[test]
    fn reduced_note_survives_narrowing() {
        let app = app_with_statuses(&[SessionStatus::Working]);
        let session = &app.sessions.sessions[0];
        // The note stays while the name can still be cut to `…` after it (head 32 + `…` = 33
        // columns); below that it gives way as the last step (FR-004, contracts/row-layout.md §2).
        for width in [60, 40, 34, 33] {
            let row = session_line(
                session,
                false,
                false,
                Flags {
                    reduced: true,
                    ..Default::default()
                },
                "0s",
                width,
            );
            assert!(row.contains("Working reduced status"), "{row:?} at {width}");
        }
    }

    #[test]
    fn marker_absent_unless_working() {
        for status in [
            SessionStatus::Starting,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ] {
            let mut app = app_with_statuses(&[status]);
            app.observations.insert(
                SessionId(1),
                crate::status::Observation {
                    low_confidence: true,
                    ..Default::default()
                },
            );
            assert!(!session_rows(&app)[0].contains('?'), "{status:?}");
        }
    }

    #[test]
    fn slow_start_after_30_seconds() {
        let mut app = app_with_statuses(&[SessionStatus::Starting; 3]);
        let ago = [30, 31, 5];
        for (session, ago) in app.sessions.sessions.iter_mut().zip(ago) {
            session.status_since = Some(NOW_SECONDS - ago);
        }
        assert_eq!(
            session_rows(&app),
            [
                "      ◌ Starting  s  Claude Code  project dir  30s",
                "      ◌ Starting slow start  s  Claude Code  project dir  31s",
                "      ◌ Starting  s  Claude Code  project dir  5s",
            ]
        );
    }

    #[test]
    fn slow_start_survives_relaunch() {
        // The start of the status was saved by an earlier run of the manager.
        let mut app = app_with_statuses(&[SessionStatus::Starting]);
        app.sessions.sessions[0].status_since = Some(NOW_SECONDS - 600);
        assert_eq!(
            session_rows(&app),
            ["      ◌ Starting slow start  s  Claude Code  project dir  10m"]
        );
    }

    #[test]
    fn slow_start_cleared_when_ready() {
        for status in [
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ] {
            let mut app = app_with_statuses(&[status]);
            app.sessions.sessions[0].status_since = Some(NOW_SECONDS - 600);
            assert!(!session_rows(&app)[0].contains("slow start"), "{status:?}");
        }
    }

    #[test]
    fn slow_start_survives_narrowing() {
        let app = app_with_statuses(&[SessionStatus::Starting]);
        let session = &app.sessions.sessions[0];
        for width in [60, 40, 24, 18, 14] {
            let row = session_line(
                session,
                false,
                false,
                Flags {
                    slow_start: true,
                    ..Default::default()
                },
                "0s",
                width,
            );
            assert!(row.contains("Starting slow start"), "{row:?} at {width}");
        }
    }

    /// The row of an Antigravity session next to a Claude Code one of the same project, at `width`.
    fn antigravity_row(status: SessionStatus, flags: Flags, width: usize) -> (String, String) {
        let mut app = app_with_statuses(&[status, status]);
        app.sessions.sessions[0].name = "agy".to_string();
        app.sessions.sessions[0].tool = crate::sessions::ToolId::Antigravity;
        let line = |index: usize| {
            session_line(
                &app.sessions.sessions[index],
                false,
                false,
                flags,
                "0s",
                width,
            )
        };
        (line(0), line(1))
    }

    #[test]
    fn antigravity_rows_snapshot() {
        let marked = Flags {
            low_confidence: true,
            ..Default::default()
        };
        let slow = Flags {
            slow_start: true,
            ..Default::default()
        };
        let reduced = Flags {
            reduced: true,
            ..Default::default()
        };
        let none = Flags::default();
        let wide = [
            (
                SessionStatus::Starting,
                none,
                "      ◌ Starting  agy  Antigravity  project dir  0s",
            ),
            (
                SessionStatus::Starting,
                slow,
                "      ◌ Starting slow start  agy  Antigravity  project dir  0s",
            ),
            (
                SessionStatus::Working,
                marked,
                "      ● Working ?  agy  Antigravity  project dir  0s",
            ),
            (
                SessionStatus::Working,
                reduced,
                "      ● Working reduced status  agy  Antigravity  project dir  0s",
            ),
            (
                SessionStatus::Exited,
                none,
                "      ○ Exited  agy  Antigravity  project dir  0s",
            ),
        ];
        for (status, flags, expected) in wide {
            let (agy, claude) = antigravity_row(status, flags, 110);
            assert_eq!(agy, expected);
            assert!(claude.contains("  s  Claude Code  project dir"), "{claude}");
        }
        let narrow = [
            (SessionStatus::Starting, none, "◌ Starting  agy"),
            (SessionStatus::Starting, slow, "◌ Starting slow start  agy"),
            (SessionStatus::Working, marked, "● Working ?  agy"),
            (SessionStatus::Working, reduced, "● Working reduced status"),
            (SessionStatus::Exited, none, "○ Exited  agy"),
        ];
        for (status, flags, expected) in narrow {
            let (agy, claude) = antigravity_row(status, flags, 34);
            assert!(agy.trim_start().starts_with(expected), "{agy:?}");
            assert!(
                !agy.contains("Antigravity"),
                "the tool column goes first: {agy:?}"
            );
            assert!(!claude.contains("Claude Code"), "{claude:?}");
        }
    }

    #[test]
    fn header_counts_all_five() {
        let app = app_with_statuses(&[
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Idle,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ]);
        let unfolded = draw(&app, 110, 12);
        let header = "> ▾ p1  Starting 1  Working 2  Waiting 1  Idle 3  Exited 1";
        assert_eq!(
            unfolded.backend().buffer().content()[..header.chars().count()]
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>(),
            header
        );
        let mut folded = app.clone();
        folded.projects = folded.projects.with_toggled_fold(ProjectId(1));
        let folded = draw(&folded, 110, 12);
        let header = "> ▸ p1  Starting 1  Working 2  Waiting 1  Idle 3  Exited 1";
        assert_eq!(
            folded.backend().buffer().content()[..header.chars().count()]
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>(),
            header
        );
    }

    #[test]
    fn time_column_formats() {
        let mut app = app_with_statuses(&[SessionStatus::Working; 5]);
        let ago = [45, 720, 10_800, 172_800 + 5, 0];
        for (session, ago) in app.sessions.sessions.iter_mut().zip(ago) {
            session.status_since = Some(NOW_SECONDS - ago);
        }
        // A session with no saved start counts from its first observation.
        app.sessions.sessions[4].status_since = None;
        app.observations.insert(
            SessionId(5),
            crate::status::Observation {
                first_observed: Some(NOW_SECONDS - 90),
                ..Default::default()
            },
        );
        let times: Vec<_> = session_rows(&app)
            .iter()
            .map(|row| row.rsplit("  ").next().unwrap().to_string())
            .collect();
        assert_eq!(times, ["45s", "12m", "3h", "2d", "1m"]);
    }

    #[test]
    fn a_clock_behind_the_start_shows_zero_seconds() {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        app.sessions.sessions[0].status_since = Some(NOW_SECONDS + 500);
        assert_eq!(
            session_rows(&app),
            ["      ● Working  s  Claude Code  project dir  0s"]
        );
    }

    #[test]
    fn the_time_column_is_dropped_first_when_the_row_is_too_wide() {
        let app = app_with_statuses(&[SessionStatus::Idle]);
        let wide = "      ◇ Idle  s  Claude Code  project dir  0s"
            .chars()
            .count();
        let rows = |width: u16| {
            let terminal = draw(&app, width, 6);
            let buffer = terminal.backend().buffer();
            (0..width)
                .map(|x| buffer[(x, 1)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        assert_eq!(
            rows(wide as u16),
            "      ◇ Idle  s  Claude Code  project dir  0s"
        );
        assert_eq!(
            rows(wide as u16 - 1),
            "      ◇ Idle  s  Claude Code  project dir"
        );
    }

    /// Every row of the screen at `width` x `height`, trimmed of trailing blanks.
    fn screen_rows(app: &App, width: u16, height: u16) -> Vec<String> {
        let terminal = draw(app, width, height);
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                let mut row = String::new();
                let mut skip = 0;
                for x in 0..width {
                    if skip > 0 {
                        // The cell after a wide character belongs to it.
                        skip -= 1;
                        continue;
                    }
                    let symbol = buffer[(x, y)].symbol();
                    skip = Span::raw(symbol).width().saturating_sub(1);
                    row.push_str(symbol);
                }
                row.trim_end().to_string()
            })
            .collect()
    }

    /// The preview of session `id`: `tail` rows and, when given, the `question` rows.
    fn with_preview(app: &mut App, id: u64, tail: &[&str], question: Option<&[&str]>) {
        let owned = |rows: &[&str]| rows.iter().map(|row| row.to_string()).collect::<Vec<_>>();
        app.observations.insert(
            SessionId(id),
            crate::status::Observation {
                hash: Some(1),
                preview: crate::status::Preview {
                    tail: owned(tail),
                    question: question.map(owned),
                },
                ..Default::default()
            },
        );
    }

    fn select_session(app: &mut App, id: u64) {
        app.selected = Some(Selected::Session(SessionId(id)));
    }

    #[test]
    fn preview_under_selected_row() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);
        with_preview(&mut app, 1, &["one", "two", "three"], None);
        select_session(&mut app, 1);
        let rows = screen_rows(&app, 60, 10);
        assert_eq!(
            rows[1..6],
            [
                ">     ● Working  s  Claude Code  project dir  0s",
                "        one",
                "        two",
                "        three",
                "      ◇ Idle  s  Claude Code  project dir  0s",
            ]
        );
    }

    #[test]
    fn waiting_preview_starts_at_question() {
        let mut app = app_with_statuses(&[SessionStatus::Waiting]);
        with_preview(
            &mut app,
            1,
            &["tail"],
            Some(&["Do you want to proceed?", "1. Yes", "2. No"]),
        );
        select_session(&mut app, 1);
        let rows = screen_rows(&app, 60, 10);
        assert_eq!(
            rows[2..5],
            [
                "        Do you want to proceed?",
                "        1. Yes",
                "        2. No"
            ]
        );
    }

    #[test]
    fn preview_shrinks_before_rows_hide() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);
        with_preview(&mut app, 1, &["one", "two", "three"], None);
        select_session(&mut app, 1);
        // Height 6: the list has 5 rows, 3 are used, so 2 are free.
        let rows = screen_rows(&app, 60, 6);
        assert!(rows[2].ends_with("one") && rows[3].ends_with("two"));
        assert!(rows[4].contains("◇ Idle"));
        // No free row (a header and four sessions fill the five): no preview, and no row is
        // pushed out.
        let mut full = app_with_statuses(&[
            SessionStatus::Working,
            SessionStatus::Idle,
            SessionStatus::Idle,
            SessionStatus::Idle,
        ]);
        with_preview(&mut full, 1, &["one", "two", "three"], None);
        select_session(&mut full, 1);
        let rows = screen_rows(&full, 60, 6);
        assert!(rows[1].contains("● Working") && rows[2].contains("◇ Idle"));
        assert!(rows[4].contains("◇ Idle"));
        assert!(rows.iter().all(|row| !row.contains("one")));
    }

    #[test]
    fn no_preview_for_exited_or_header() {
        let mut app = app_with_statuses(&[SessionStatus::Exited, SessionStatus::Idle]);
        with_preview(&mut app, 1, &["gone"], None);
        with_preview(&mut app, 2, &["here"], None);
        select_session(&mut app, 1);
        assert!(
            screen_rows(&app, 60, 10)
                .iter()
                .all(|row| !row.contains("gone"))
        );
        app.selected = Some(Selected::Project(ProjectId(1)));
        assert!(
            screen_rows(&app, 60, 10)
                .iter()
                .all(|row| !row.contains("here"))
        );
        app.selected = None;
        assert!(
            screen_rows(&app, 60, 10)
                .iter()
                .all(|row| !row.contains("here"))
        );
    }

    #[test]
    fn no_preview_before_the_first_observation() {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        select_session(&mut app, 1);
        let rows = screen_rows(&app, 60, 6);
        assert_eq!(rows[2], "");
    }

    #[test]
    fn preview_lines_are_cut_with_an_ellipsis_to_the_list_width() {
        let mut app = app_with_statuses(&[SessionStatus::Idle]);
        with_preview(&mut app, 1, &["abcdefghijklmnopqrstuvwxyz0123"], None);
        select_session(&mut app, 1);
        let rows = screen_rows(&app, 30, 7);
        assert_eq!(rows[2], "        abcdefghijklmnopqrstu…");
    }

    #[test]
    fn folded_header_shows_waiting_marker() {
        let mut app = app_with_statuses(&[SessionStatus::Waiting, SessionStatus::Idle]);
        app.projects = app.projects.with_toggled_fold(ProjectId(1));
        let header = screen_rows(&app, 100, 6)[0].clone();
        assert_eq!(
            header,
            "> ▸ p1  Starting 0  Working 0  Waiting 1  Idle 1  Exited 0  ! waiting"
        );
    }

    #[test]
    fn missing_header_unfolded_and_folded() {
        let mut app = app_with_projects(&[("/a/api", true, false), ("/a/web", false, true)], 0);
        app.sessions = sessions(&[
            (1, 1, "build-fix", SessionStatus::Working),
            (2, 2, "review", SessionStatus::Waiting),
        ]);
        app.missing = [ProjectId(1), ProjectId(2)].into();

        let rows = screen_rows(&app, 100, 6);

        assert_eq!(
            rows[0],
            "> ▾ api  missing  Starting 0  Working 1  Waiting 0  Idle 0  Exited 0"
        );
        assert!(rows[1].contains("Working  build-fix"), "{}", rows[1]);
        assert_eq!(
            rows[2],
            "  ▸ web  missing  Starting 0  Working 0  Waiting 1  Idle 0  Exited 0  ! waiting  no isolation"
        );
    }

    #[test]
    fn missing_comes_first_after_the_name_and_survives_a_cut_name() {
        let mut app = app_with_projects(&[("/a/a-long-project-name", false, false)], 0);
        app.missing = [ProjectId(1)].into();

        let rows = screen_rows(&app, 140, 6);
        assert!(
            rows[0].ends_with("Exited 0  no isolation  no sessions · n New session"),
            "{}",
            rows[0]
        );
        assert!(
            rows[0].starts_with("> ▾ a-long-project-name  missing  Starting 0"),
            "{}",
            rows[0]
        );

        let narrow = screen_rows(&app, 115, 6)[0].clone();
        assert!(narrow.contains('…'), "{narrow}");
        assert!(narrow.contains("  missing  Starting 0"), "{narrow}");
    }

    #[test]
    fn an_available_project_header_has_no_missing_word() {
        let mut app = app_with_projects(&[("/a/api", true, false), ("/a/web", true, false)], 0);
        app.missing = [ProjectId(2)].into();

        let rows = screen_rows(&app, 100, 6);

        assert!(!rows[0].contains("missing"), "{}", rows[0]);
        assert!(rows[1].contains("web  missing"), "{}", rows[1]);
    }

    #[test]
    fn the_unassigned_header_never_shows_the_missing_word() {
        let mut app = app_with_projects(&[("/a/api", true, false)], 0);
        app.unassigned = unassigned_rows(&[("stray", 3, false)]);
        // A set that wrongly held an id for the group must not reach its header.
        app.missing = [ProjectId(0), ProjectId(1)].into();

        let rows = screen_rows(&app, 100, 6);

        let header = rows
            .iter()
            .find(|row| row.contains("Unassigned"))
            .unwrap_or_else(|| panic!("no Unassigned header in {rows:?}"));
        assert!(!header.contains("missing"), "{header}");
    }

    #[test]
    fn key_summary_unchanged_for_missing_project() {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        let last = |app: &App| screen_rows(app, 100, 6).last().cloned();
        let header_before = last(&app);
        select_session(&mut app, 1);
        let session_before = last(&app);
        select_index(&mut app, 0);

        app.missing = [ProjectId(1)].into();

        assert_eq!(last(&app), header_before);
        select_session(&mut app, 1);
        assert_eq!(last(&app), session_before);
    }

    #[test]
    fn the_waiting_marker_comes_before_no_isolation_and_costs_the_name_first() {
        let mut app = app_with_projects(&[("/a/a-long-project-name", false, true)], 0);
        app.sessions = sessions(&[(1, 1, "s", SessionStatus::Waiting)]);
        let header = screen_rows(&app, 100, 6)[0].clone();
        assert!(
            header.ends_with("Exited 0  ! waiting  no isolation"),
            "{header}"
        );
        let narrow = screen_rows(&app, 90, 6)[0].clone();
        assert!(narrow.ends_with("! waiting  no isolation"), "{narrow}");
        assert!(narrow.contains('…'), "{narrow}");
    }

    #[test]
    fn unfolded_header_has_no_marker() {
        let app = app_with_statuses(&[SessionStatus::Waiting]);
        assert!(!screen_rows(&app, 100, 6)[0].contains("! waiting"));
    }

    #[test]
    fn a_folded_header_without_a_waiting_session_has_no_marker() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);
        app.projects = app.projects.with_toggled_fold(ProjectId(1));
        assert!(!screen_rows(&app, 100, 6)[0].contains("! waiting"));
    }

    #[test]
    fn wide_and_combining_never_split() {
        // CJK: two columns each; `…` takes one.
        assert_eq!(truncate_name("日本語日本語", 12), "日本語日本語");
        assert_eq!(truncate_name("日本語日本語", 11), "日本語日本…");
        assert_eq!(truncate_name("日本語日本語", 8), "日本語…");
        // The cut never ends in the middle of a wide character: 7 columns leave 6 for the prefix.
        assert_eq!(truncate_name("日本語日本語", 6), "日本…");
        // Combining marks stay with their base: `e` + U+0301 is one grapheme of one column.
        let combining = "e\u{301}e\u{301}e\u{301}e\u{301}";
        assert_eq!(truncate_name(combining, 4), combining);
        assert_eq!(truncate_name(combining, 3), "e\u{301}e\u{301}…");
        assert_eq!(truncate_name(combining, 2), "e\u{301}…");
        // A ZWJ family emoji is one grapheme and is kept or dropped whole.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let name = format!("{family}{family}x");
        let family_width = Span::raw(family).width();
        let cut = truncate_name(&name, family_width + 1);
        assert_eq!(cut, format!("{family}…"));
        assert_eq!(truncate_name(&name, family_width), "…");
        // An exact fit is not cut; width 0 and 1 leave only the ellipsis.
        assert_eq!(truncate_name("abc", 3), "abc");
        assert_eq!(truncate_name("abcd", 3), "ab…");
        assert_eq!(truncate_name("abc", 1), "…");
        assert_eq!(truncate_name("abc", 0), "…");
        assert_eq!(truncate_name("", 0), "");
    }

    /// The session row for a one-session project, the session low-confidence and stopping as given.
    fn narrowing_row(
        width: usize,
        name: &str,
        low_confidence: bool,
        stopping: bool,
        location: Option<&str>,
    ) -> String {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        app.sessions.sessions[0].name = name.to_string();
        if let Some(branch) = location {
            app.sessions.sessions[0].isolated = true;
            app.sessions.sessions[0].workspace = Some(workspace(branch, false));
        }
        session_line(
            &app.sessions.sessions[0],
            true,
            stopping,
            Flags {
                low_confidence,
                ..Default::default()
            },
            "12m",
            width,
        )
    }

    #[test]
    fn narrowing_order_drops_time_then_tool_then_location_then_cuts_the_name() {
        let name = "a-very-long-session-name";
        let widths_and_rows = [
            (
                200,
                ">     ● Working  a-very-long-session-name  Claude Code  project dir  12m",
            ),
            (
                71,
                ">     ● Working  a-very-long-session-name  Claude Code  project dir",
            ),
            (60, ">     ● Working  a-very-long-session-name  project dir"),
            (50, ">     ● Working  a-very-long-session-name"),
            (30, ">     ● Working  a-very-long-…"),
        ];
        for (width, expected) in widths_and_rows {
            assert_eq!(
                narrowing_row(width, name, false, false, None),
                expected,
                "width {width}"
            );
        }
    }

    #[test]
    fn narrowing_order_is_the_same_for_a_workspace_row() {
        let name = "fix-login";
        let widths_and_rows = [
            (
                100,
                ">     ● Working  fix-login  Claude Code  oxherd/fix-login  12m",
            ),
            (
                60,
                ">     ● Working  fix-login  Claude Code  oxherd/fix-login",
            ),
            (50, ">     ● Working  fix-login  oxherd/fix-login"),
            (30, ">     ● Working  fix-login"),
            (22, ">     ● Working  fix-…"),
        ];
        for (width, expected) in widths_and_rows {
            assert_eq!(
                narrowing_row(width, name, false, false, Some(name)),
                expected,
                "width {width}"
            );
        }
    }

    #[test]
    fn narrowing_order_30_columns_with_low_confidence_flag() {
        assert_eq!(
            narrowing_row(30, "a-very-long-session-name", true, false, None),
            ">     ● Working ?  a-very-lon…"
        );
    }

    #[test]
    fn narrowing_order_keeps_the_head_and_an_ellipsis_at_any_width() {
        for width in 0..40 {
            let row = narrowing_row(width, "a-very-long-session-name", true, false, None);
            let head = ">     ● Working ?  ";
            assert!(
                row.starts_with(head) || head.starts_with(&row) || Span::raw(&row).width() <= width,
                "{row:?} at {width}"
            );
            assert!(
                row.contains("Working ?") || width < 17,
                "{row:?} at {width}"
            );
        }
        assert_eq!(
            narrowing_row(18, "a-very-long-session-name", true, false, None),
            ">     ● Working ?  …"
        );
    }

    #[test]
    fn stopping_marker_with_live_label() {
        let mut app = app_with_statuses(&[SessionStatus::Waiting]);
        app.sessions.sessions[0].name = "fix-login-in-checkout".to_string();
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
        select_session(&mut app, 1);
        // The label follows the screen while the stop is in progress.
        assert_eq!(
            screen_rows(&app, 100, 6)[1],
            ">     ◆ Waiting  fix-login-in-checkout  Claude Code  project dir  stopping…  0s"
        );
        // Narrow: the marker stays after the cut name; time, tool, and location are gone.
        assert_eq!(
            screen_rows(&app, 38, 6)[1],
            ">     ◆ Waiting  fix-login…  stopping…"
        );
        app.sessions.sessions[0].status = SessionStatus::Working;
        assert_eq!(
            screen_rows(&app, 38, 6)[1],
            ">     ● Working  fix-login…  stopping…"
        );
    }

    /// Ten sessions of one project: long names, wide characters, the third one Waiting.
    fn ten_sessions() -> App {
        let mut app = app_with_projects(&[("/home/dev/code/api", true, false)], 0);
        let statuses = [
            SessionStatus::Working,
            SessionStatus::Idle,
            SessionStatus::Waiting,
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Idle,
            SessionStatus::Exited,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
        ];
        let names = [
            "fix-login",
            "a-really-long-session-name-for-the-checkout-flow",
            "add-tests",
            "日本語のセッション名前",
            "cafe\u{301}-cafe\u{301}",
            "docs",
            "old",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}-family",
            "review",
            "tail",
        ];
        let rows: Vec<_> = statuses
            .iter()
            .zip(names)
            .enumerate()
            .map(|(index, (status, name))| (index as u64 + 1, 1, name, *status))
            .collect();
        app.sessions = sessions(&rows);
        with_preview(
            &mut app,
            3,
            &["tail"],
            Some(&[
                "Do you want to proceed?",
                "❯ 1. Yes",
                "  2. Yes, and don't ask again for cargo test commands in /work/api/with/a/very/long/path/that/never/ends",
                "  3. No, and tell Claude what to do differently (esc)",
            ]),
        );
        select_session(&mut app, 3);
        app
    }

    #[test]
    fn snapshot_80x24_ten_sessions() {
        let app = ten_sessions();
        let rows = screen_rows(&app, 80, 24);
        assert_eq!(
            rows,
            [
                "  ▾ api  Starting 1  Working 3  Waiting 2  Idle 3  Exited 1",
                "      ● Working  fix-login  Claude Code  project dir  0s",
                "      ◇ Idle  a-really-long-session-name-for-the-checkout-flow  project dir",
                ">     ◆ Waiting  add-tests  Claude Code  project dir  0s",
                "        Do you want to proceed?",
                "        ❯ 1. Yes",
                "          2. Yes, and don't ask again for cargo test commands in /work/api/with…",
                "          3. No, and tell Claude what to do differently (esc)",
                "      ◌ Starting  日本語のセッション名前  Claude Code  project dir  0s",
                "      ● Working  cafe\u{301}-cafe\u{301}  Claude Code  project dir  0s",
                "      ◇ Idle  docs  Claude Code  project dir  0s",
                "      ○ Exited  old  Claude Code  project dir  0s",
                "      ● Working  \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}-family  Claude Code  project dir  0s",
                "      ◆ Waiting  review  Claude Code  project dir  0s",
                "      ◇ Idle  tail  Claude Code  project dir  0s",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "? Help  w Next waiting  n New session  p Quick prompt  Enter Attach  S Stop  X D",
            ]
        );
        // The paragraph clips the long row at the edge: no row is wider than the screen.
        for row in &rows {
            assert!(Span::raw(row.as_str()).width() <= 80, "{row:?}");
        }
    }

    #[test]
    fn resize_keeps_selection() {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut app = ten_sessions();
        select_session(&mut app, 9);
        for (width, height) in [(80, 24), (30, 6), (20, 4), (120, 40), (80, 24)] {
            terminal.backend_mut().resize(width, height);
            terminal
                .draw(|frame| {
                    let _ = render_content(frame, &mut app, &services());
                })
                .unwrap();
            assert_eq!(
                app.selected,
                Some(Selected::Session(SessionId(9))),
                "{width}x{height}"
            );
            let buffer = terminal.backend().buffer();
            let rows: Vec<String> = (0..height)
                .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
                .collect();
            // Below the minimum size the screen is the enlarge message; the selection is kept.
            assert_eq!(
                app.too_small,
                width < MIN_WIDTH || height < MIN_HEIGHT,
                "{width}x{height}"
            );
            if app.too_small {
                assert!(rows.concat().contains("Window"), "{width}x{height}");
            }
            // The selected row is drawn whenever the list has a row for it.
            if height >= 24 {
                let drawn = (0..height).any(|y| buffer[(0, y)].symbol() == ">");
                assert!(drawn, "{width}x{height}");
            }
        }
    }

    #[test]
    fn no_control_character_reaches_the_buffer() {
        let mut app = app_with_statuses(&[SessionStatus::Waiting]);
        with_preview(
            &mut app,
            1,
            &[
                "ok\u{1b}[31m red \u{1b}[0m\u{1b}[2J done",
                "title\u{1b}]0;pwned\u{7}after",
                "bell\u{7}del\u{7f}end",
                "csi\u{9b}31mc1\u{9d}x\u{9c}",
            ],
            Some(&["ask\u{1b}[?25l?", "\u{1b}]52;c;AAAA\u{7}1. yes"]),
        );
        select_session(&mut app, 1);
        for width in [80, 40, 30] {
            let terminal = draw(&app, width, 10);
            let buffer = terminal.backend().buffer();
            for y in 0..10 {
                for x in 0..width {
                    let symbol = buffer[(x, y)].symbol();
                    assert!(
                        !symbol.chars().any(char::is_control),
                        "control character at {x},{y} of {width}: {symbol:?}"
                    );
                }
            }
        }
        let rows = screen_rows(&app, 80, 10);
        assert_eq!(rows[2], "        ask?");
        assert_eq!(rows[3], "        1. yes");
    }

    /// An app over `/home/dev/code/api` with `fix-login` (id 1, `status`) selected, and the Quick
    /// prompt input open on it holding `text`, the cursor at its end.
    fn quick_prompt_app(status: SessionStatus, text: &str) -> App {
        let mut app = api_app();
        app.sessions = sessions(&[(1, 1, "fix-login", status)]);
        app.selected = Some(Selected::Session(SessionId(1)));
        let mut quick = QuickPrompt::new(SessionId(1), "fix-login".to_string());
        quick.editor.insert_str(text).unwrap();
        app.mode = Mode::QuickPrompt(quick);
        app
    }

    /// `text` as a row of the 80-column panel: between the side borders.
    fn panel_row(text: &str) -> String {
        format!("│{text:<78}│")
    }

    #[test]
    fn quick_prompt_panel_80x24_snapshot() {
        let app = quick_prompt_app(
            SessionStatus::Waiting,
            "first line of the prompt\nsecond line",
        );

        let terminal = draw(&app, 80, 24);

        let mut lines = vec![
            "  ▾ api  Starting 0  Working 0  Waiting 1  Idle 0  Exited 0".to_string(),
            ">     ◆ Waiting  fix-login  Claude Code  project dir  0s".to_string(),
        ];
        lines.resize(16, String::new());
        lines.extend([
            format!("┌Prompt to \"fix-login\"{}┐", "─".repeat(57)),
            panel_row("first line of the prompt"),
            panel_row("second line"),
            panel_row(""),
            panel_row(""),
            panel_row(""),
            format!("└{}┘", "─".repeat(78)),
            "Enter Send  Ctrl+J New line  Esc Cancel".to_string(),
        ]);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        terminal.backend().assert_buffer_lines(screen(80, &lines));
        // The cursor is after the last character typed: row 2 of the text area.
        assert!(terminal.backend().cursor_visible());
        terminal
            .backend()
            .clone()
            .assert_cursor_position(Position::new(12, 18));
    }

    #[test]
    fn quick_prompt_panel_with_a_two_line_error_still_fits_at_80x24() {
        let mut app = quick_prompt_app(SessionStatus::Working, "text");
        if let Mode::QuickPrompt(quick) = &mut app.mode {
            quick.errors = vec![
                "Could not send to \"fix-login\": can't find pane: oxherd-1. Nothing was sent; your text is still here. Try again, or Esc to discard it."
                    .to_string(),
            ];
        }

        let terminal = draw(&app, 80, 24);

        let rows: Vec<String> = (0..24)
            .map(|y| {
                (0..80)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect();
        // Borders, five text lines, two error lines, and the summary: ten rows from the bottom.
        assert!(
            rows[14].starts_with("┌Prompt to \"fix-login\""),
            "{rows:#?}"
        );
        assert!(rows[15].starts_with("│text"));
        assert_eq!(
            rows[20],
            panel_row(
                "Could not send to \"fix-login\": can't find pane: oxherd-1. Nothing was sent;"
            )
        );
        assert_eq!(
            rows[21],
            panel_row("your text is still here. Try again, or Esc to discard it.")
        );
        assert!(rows[22].starts_with('└'));
        assert_eq!(
            rows[23].trim_end(),
            "Enter Send  Ctrl+J New line  Esc Cancel"
        );
        // The list above keeps its header and its session row.
        assert!(rows[0].starts_with("  ▾ api"));
        assert!(rows[1].contains("Working  fix-login"));
    }

    /// `app` with the latest screen of session 1 a selection dialog (or not).
    fn with_selection(mut app: App, selection: bool) -> App {
        app.observations.insert(
            SessionId(1),
            crate::status::Observation {
                selection,
                ..Default::default()
            },
        );
        app
    }

    /// The text of row `y` of `terminal`, `width` columns wide.
    fn row_text(terminal: &Terminal<TestBackend>, width: u16, y: u16) -> String {
        (0..width)
            .map(|x| terminal.backend().buffer()[(x, y)].symbol())
            .collect()
    }

    #[test]
    fn quick_prompt_panel_with_a_selection_warning_80x24_snapshot() {
        let app = with_selection(
            quick_prompt_app(
                SessionStatus::Waiting,
                "first line of the prompt\nsecond line",
            ),
            true,
        );

        let terminal = draw(&app, 80, 24);

        // The warning is one line at the top of the panel, clipped at the right border.
        let warning: String = prompt_selection_line("fix-login")
            .chars()
            .take(78)
            .collect();
        assert!(warning.ends_with("Esc, then"), "{warning}");
        let mut lines = vec![
            "  ▾ api  Starting 0  Working 0  Waiting 1  Idle 0  Exited 0".to_string(),
            ">     ◆ Waiting  fix-login  Claude Code  project dir  0s".to_string(),
        ];
        lines.resize(15, String::new());
        lines.extend([
            format!("┌Prompt to \"fix-login\"{}┐", "─".repeat(57)),
            panel_row(&warning),
            panel_row("first line of the prompt"),
            panel_row("second line"),
            panel_row(""),
            panel_row(""),
            panel_row(""),
            format!("└{}┘", "─".repeat(78)),
            "Enter Send  Ctrl+J New line  Esc Cancel".to_string(),
        ]);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        terminal.backend().assert_buffer_lines(screen(80, &lines));
        // The cursor still follows the text, one row lower than without the warning.
        terminal
            .backend()
            .clone()
            .assert_cursor_position(Position::new(12, 18));
    }

    #[test]
    fn selection_warning_shows_only_while_the_selection_is_observed() {
        let observed = with_selection(quick_prompt_app(SessionStatus::Waiting, "text"), true);
        let gone = with_selection(quick_prompt_app(SessionStatus::Waiting, "text"), false);
        let never = quick_prompt_app(SessionStatus::Waiting, "text");

        let shown = |app: &App| {
            let terminal = draw(app, 80, 24);
            (0..24).any(|y| row_text(&terminal, 80, y).contains("is asking for a selection"))
        };

        assert!(shown(&observed));
        assert!(!shown(&gone));
        assert!(!shown(&never));
        // Another session's selection is not this input's warning.
        let mut other = quick_prompt_app(SessionStatus::Waiting, "text");
        other.observations.insert(
            SessionId(2),
            crate::status::Observation {
                selection: true,
                ..Default::default()
            },
        );
        assert!(!shown(&other));
        // The text is the same with and without the warning.
        let terminal = draw(&observed, 80, 24);
        assert!((0..24).any(|y| row_text(&terminal, 80, y) == panel_row("text")));
    }

    #[test]
    fn selection_warning_with_a_two_line_error_still_fits_at_80x24() {
        let mut app = with_selection(quick_prompt_app(SessionStatus::Waiting, "text"), true);
        if let Mode::QuickPrompt(quick) = &mut app.mode {
            quick.errors = vec![
                "Could not send to \"fix-login\": can't find pane: oxherd-1. Nothing was sent; your text is still here. Try again, or Esc to discard it."
                    .to_string(),
            ];
        }

        let terminal = draw(&app, 80, 24);

        let rows: Vec<String> = (0..24).map(|y| row_text(&terminal, 80, y)).collect();
        // Borders, the warning, five text lines, two error lines, and the summary.
        assert!(rows[13].starts_with("┌Prompt to"), "{rows:#?}");
        assert!(rows[14].contains("is asking for a selection"), "{rows:#?}");
        assert!(rows[15].starts_with("│text"), "{rows:#?}");
        assert!(rows[20].contains("Could not send to"), "{rows:#?}");
        assert!(rows[21].contains("your text is still here"), "{rows:#?}");
        assert!(rows[22].starts_with('└'), "{rows:#?}");
        assert_eq!(
            rows[23].trim_end(),
            "Enter Send  Ctrl+J New line  Esc Cancel"
        );
        // The list above keeps its header and its session row.
        assert!(rows[0].starts_with("  ▾ api"));
        assert!(rows[1].contains("Waiting  fix-login"));
    }

    #[test]
    fn selection_warning_in_a_narrow_or_short_window_is_clipped_not_wrapped() {
        let app = with_selection(quick_prompt_app(SessionStatus::Waiting, "x"), true);

        let terminal = draw(&app, 40, 24);
        let warning: String = prompt_selection_line("fix-login")
            .chars()
            .take(38)
            .collect();
        assert!(
            (0..24).any(|y| row_text(&terminal, 40, y) == format!("│{warning}│")),
            "clipped at the border"
        );

        // A window with almost no room still draws the panel, the warning, and the summary.
        let terminal = draw(&app, 40, 7);
        let rows: Vec<String> = (0..7).map(|y| row_text(&terminal, 40, y)).collect();
        assert!(rows[6].starts_with("Enter Send"), "{rows:#?}");
        assert!(
            rows.iter().any(|row| row.contains("is asking for a")),
            "{rows:#?}"
        );
    }

    #[test]
    fn panel_scrolls_vertically_and_horizontally() {
        // Eight lines: the view keeps the cursor's line (the last) visible as the bottom one.
        let text = (1..=8)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let app = quick_prompt_app(SessionStatus::Idle, &text);
        let terminal = draw(&app, 80, 24);
        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..80).map(|x| buffer[(x, y)].symbol()).collect() };
        for (y, n) in (17..=21).zip(4..=8) {
            assert_eq!(row(y), panel_row(&format!("line {n}")), "row {y}");
        }
        terminal
            .backend()
            .clone()
            .assert_cursor_position(Position::new(7, 21));

        // A line wider than the panel is windowed, not wrapped: the cursor at its end stays on a
        // column of its own, 38 columns inside the 40-column panel.
        let line = "0123456789".repeat(5);
        let app = quick_prompt_app(SessionStatus::Idle, &line);
        let terminal = draw(&app, 40, 24);
        let buffer = terminal.backend().buffer();
        let row: String = (0..40).map(|x| buffer[(x, 17)].symbol()).collect();
        assert_eq!(row, format!("│{:<38}│", &line[13..]));
        terminal
            .backend()
            .clone()
            .assert_cursor_position(Position::new(38, 17));
    }

    #[test]
    fn quick_prompt_panel_title_cuts_a_long_name_and_the_panel_fits_a_small_window() {
        let mut app = quick_prompt_app(SessionStatus::Idle, "x");
        if let Mode::QuickPrompt(quick) = &mut app.mode {
            quick.name = "n".repeat(60);
        }
        let terminal = draw(&app, 40, 24);
        let buffer = terminal.backend().buffer();
        let top: String = (0..40).map(|x| buffer[(x, 16)].symbol()).collect();
        // The title takes the 38 columns between the corners: `Prompt to "` and `"` around the
        // name, cut to the 26 columns left.
        assert_eq!(top, format!("┌Prompt to \"{}…\"┐", "n".repeat(25)));

        // A window too small for the list rows still draws the panel and the summary.
        let terminal = draw(&app, 40, 7);
        let buffer = terminal.backend().buffer();
        let last: String = (0..40).map(|x| buffer[(x, 6)].symbol()).collect();
        assert!(last.starts_with("Enter Send"), "{last}");
        let first_panel: String = (0..40).map(|x| buffer[(x, 3)].symbol()).collect();
        assert!(first_panel.starts_with("┌Prompt to"), "{first_panel}");
    }

    use crate::ui::{OutputContent, OutputTarget, OutputView};

    /// An app showing `content` for the session named `session-1`.
    fn output_app(content: OutputContent) -> App {
        let mut app = app_with_projects(&[("/work/api", true, false)], 0);
        app.mode = Mode::FinalOutput(OutputView {
            target: OutputTarget::Session(SessionId(1)),
            name: "session-1".to_string(),
            content,
        });
        app
    }

    fn rows(rows: &[&str]) -> OutputContent {
        OutputContent::Lines(rows.iter().map(|row| (*row).to_string()).collect())
    }

    #[test]
    fn view_shows_the_end_of_a_long_output() {
        let long: Vec<String> = (1..=9).map(|n| format!("line {n}")).collect();
        let long: Vec<&str> = long.iter().map(String::as_str).collect();
        let terminal = draw(&output_app(rows(&long)), 40, 6);
        // List height 5: the header, then the last 4 rows, the last one just above the summary.
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "\"session-1\" — final output (read-only)",
                "line 6",
                "line 7",
                "line 8",
                "line 9",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn a_short_output_starts_at_row_one() {
        let terminal = draw(&output_app(rows(&["one", "", "three"])), 40, 7);
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "\"session-1\" — final output (read-only)",
                "one",
                "",
                "three",
                "",
                "",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn narrow_view_clips_rows_and_keeps_the_summary() {
        let terminal = draw(
            &output_app(rows(&["first row of the output that runs long", "short"])),
            20,
            6,
        );
        // Clipped at the width, never wrapped (FR-017); the summary still fits.
        terminal.backend().assert_buffer_lines(screen(
            20,
            &[
                "\"session-1\" — final",
                "first row of the out",
                "short",
                "",
                "",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn the_view_header_names_the_session() {
        let mut app = output_app(rows(&["x"]));
        if let Mode::FinalOutput(view) = &mut app.mode {
            view.name = "fix-login".to_string();
        }
        let terminal = draw(&app, 50, 3);
        terminal.backend().assert_buffer_lines(screen(
            50,
            &[
                "\"fix-login\" — final output (read-only)",
                "x",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn the_no_output_message_is_wrapped_from_row_zero() {
        let app = output_app(OutputContent::Empty);
        let terminal = draw(&app, 80, 4);
        terminal.backend().assert_buffer_lines(screen(
            80,
            &[
                "\"session-1\": the agent ended without any output. Press Ctrl+] to go back.",
                "",
                "",
                "Ctrl+] Back",
            ],
        ));
        let terminal = draw(&app, 20, 6);
        terminal.backend().assert_buffer_lines(screen(
            20,
            &[
                "\"session-1\": the",
                "agent ended without",
                "any output. Press",
                "Ctrl+] to go back.",
                "",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn a_notice_is_drawn_above_the_summary_and_the_view_gives_way() {
        let notice = Notice {
            kind: NoticeKind::MissingTools,
            lines: vec!["Something is missing".to_string()],
            dismiss: Dismiss::Never,
        };
        let mut app = output_app(rows(&["a", "b", "c", "d", "e", "f"]));
        app.notices.push(notice);
        let terminal = draw(&app, 40, 7);
        // List height 5: the header and the last 4 rows, then the notice, then the summary.
        terminal.backend().assert_buffer_lines(screen(
            40,
            &[
                "\"session-1\" — final output (read-only)",
                "c",
                "d",
                "e",
                "f",
                "Something is missing",
                "Ctrl+] Back",
            ],
        ));
    }

    #[test]
    fn rows_that_were_sanitized_are_drawn_as_the_plain_text_they_hold() {
        // The host strips escapes before the view is built (FR-014); the view draws what it has,
        // with no style of the agent's.
        let terminal = draw(&output_app(rows(&["red text", "tab here"])), 40, 4);
        let buffer = terminal.backend().buffer();
        assert!(
            buffer
                .content()
                .iter()
                .all(|cell| cell.style() == ratatui::buffer::Cell::default().style()),
            "the view carries a style"
        );
        let second: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
        assert!(second.starts_with("tab"), "{second:?}");
    }

    const GONE: &str = "\"session-1\": final output no longer available. Press X to delete it, or Ctrl+] to go back.";

    #[test]
    fn the_gone_message_is_wrapped_from_row_zero_above_the_delete_summary() {
        let app = output_app(OutputContent::Gone);
        let terminal = draw(&app, 100, 4);
        terminal.backend().assert_buffer_lines(screen(
            100,
            &[GONE, "", "", "X Delete  Ctrl+] Back  Esc Back"],
        ));
    }

    #[test]
    fn final_output_texts_name_current_delete_and_detach() {
        let bindings = KeyBindings::default()
            .with(Action::Remove, Key::parse("D").unwrap())
            .with(Action::Detach, Key::parse("Ctrl+\\").unwrap());
        // The default texts are the ones above; a remapped set names the keys in force.
        let mut empty = output_app(OutputContent::Empty);
        empty.settings.key_bindings = bindings;
        draw(&empty, 100, 4).backend().assert_buffer_lines(screen(
            100,
            &[
                "\"session-1\": the agent ended without any output. Press Ctrl+\\ to go back.",
                "",
                "",
                "Ctrl+\\ Back",
            ],
        ));
        let mut gone = output_app(OutputContent::Gone);
        gone.settings.key_bindings = bindings;
        draw(&gone, 100, 4).backend().assert_buffer_lines(screen(
            100,
            &[
                "\"session-1\": final output no longer available. Press D to delete it, or Ctrl+\\ to go back.",
                "",
                "",
                "D Delete  Ctrl+\\ Back  Esc Back",
            ],
        ));
    }

    #[test]
    fn narrow_messages_wrap_above_the_summary() {
        let app = output_app(OutputContent::Gone);
        let terminal = draw(&app, 20, 8);
        terminal.backend().assert_buffer_lines(screen(
            20,
            &[
                "\"session-1\": final",
                "output no longer",
                "available. Press X",
                "to delete it, or",
                "Ctrl+] to go back.",
                "",
                "",
                "X Delete  Ctrl+] Bac",
            ],
        ));
    }

    #[test]
    fn a_notice_is_drawn_above_the_summary_under_the_gone_message() {
        let notice = Notice {
            kind: NoticeKind::MissingTools,
            lines: vec!["Something is missing".to_string()],
            dismiss: Dismiss::Never,
        };
        let mut app = output_app(OutputContent::Gone);
        app.notices.push(notice);
        let terminal = draw(&app, 100, 4);
        terminal.backend().assert_buffer_lines(screen(
            100,
            &[
                GONE,
                "",
                "Something is missing",
                "X Delete  Ctrl+] Back  Esc Back",
            ],
        ));
    }

    #[test]
    fn the_gone_message_has_the_delete_summary() {
        assert_eq!(
            summary_state(&output_app(OutputContent::Gone)),
            SummaryState::OutputGone
        );
    }

    #[test]
    fn the_view_and_the_no_output_message_have_the_back_summary() {
        for content in [rows(&["x"]), OutputContent::Empty] {
            assert_eq!(
                summary_state(&output_app(content)),
                SummaryState::FinalOutput
            );
        }
    }

    // ---- the hit geometry `render` records in `App.drawn` (data-model.md `DrawnList`) ----

    /// Draws `app` itself (not a copy), so `app.drawn` is what the draw recorded.
    fn draw_in_place(app: &mut App, width: u16, height: u16) {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let _ = render_content(frame, app, &services());
            })
            .unwrap();
    }

    fn row_line(row: ListRow) -> DrawnLine {
        DrawnLine::Row(row)
    }

    #[test]
    fn render_records_the_top_the_height_and_one_line_per_drawn_row() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);

        draw_in_place(&mut app, 60, 10);

        assert_eq!(
            app.drawn,
            DrawnList {
                top: 0,
                // The key summary takes the last row.
                height: 9,
                lines: vec![
                    row_line(ListRow::Project(ProjectId(1))),
                    row_line(ListRow::Session(SessionId(1))),
                    row_line(ListRow::Session(SessionId(2))),
                ],
                ..DrawnList::default()
            }
        );
    }

    #[test]
    fn render_records_the_preview_lines_under_the_selected_session() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);
        with_preview(&mut app, 1, &["one", "two", "three"], None);
        select_session(&mut app, 1);

        draw_in_place(&mut app, 60, 10);

        assert_eq!(
            app.drawn.lines,
            [
                row_line(ListRow::Project(ProjectId(1))),
                row_line(ListRow::Session(SessionId(1))),
                DrawnLine::Preview,
                DrawnLine::Preview,
                DrawnLine::Preview,
                row_line(ListRow::Session(SessionId(2))),
            ]
        );
    }

    #[test]
    fn a_line_is_recorded_where_it_is_drawn() {
        let mut app = app_with_statuses(&[SessionStatus::Working, SessionStatus::Idle]);
        with_preview(&mut app, 1, &["one", "two"], None);
        select_session(&mut app, 1);

        draw_in_place(&mut app, 60, 10);

        let rows = screen_rows(&app, 60, 10);
        for (index, line) in app.drawn.lines.iter().enumerate() {
            let text = &rows[usize::from(app.drawn.top) + index];
            match line {
                DrawnLine::Preview => assert!(text.starts_with("        "), "{text:?}"),
                DrawnLine::Row(ListRow::Session(_)) => assert!(text.contains("Claude Code")),
                DrawnLine::Row(_) => assert!(text.contains("p1"), "{text:?}"),
            }
        }
    }

    #[test]
    fn the_unassigned_header_and_rows_are_recorded() {
        let mut app = app_with_unassigned_selected("scratch");

        draw_in_place(&mut app, 60, 10);

        assert!(
            app.drawn
                .lines
                .contains(&row_line(ListRow::UnassignedHeader))
        );
        assert!(
            app.drawn
                .lines
                .contains(&row_line(ListRow::Unassigned(Handle::listed("scratch"))))
        );
    }

    #[test]
    fn a_list_taller_than_the_area_records_at_most_the_height() {
        let mut app = app_with_session_rows(25, false);

        draw_in_place(&mut app, 60, 8);

        assert_eq!(app.drawn.top, 0);
        assert_eq!(app.drawn.height, 7);
        assert_eq!(app.drawn.lines.len(), 7);
        assert_eq!(app.drawn.lines[0], row_line(ListRow::Project(ProjectId(1))));
    }

    #[test]
    fn the_record_follows_the_offset() {
        let mut app = app_with_session_rows(25, false);
        app.selected = Some(Selected::Session(SessionId(25)));

        draw_in_place(&mut app, 60, 8);

        assert!(app.offset > 0);
        assert_eq!(
            app.drawn.lines.last(),
            Some(&row_line(ListRow::Session(SessionId(25))))
        );
        assert!(
            !app.drawn
                .lines
                .contains(&row_line(ListRow::Project(ProjectId(1))))
        );
    }

    #[test]
    fn every_draw_replaces_the_record() {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        app.drawn = DrawnList {
            top: 9,
            height: 9,
            lines: vec![DrawnLine::Preview; 9],
            ..DrawnList::default()
        };

        draw_in_place(&mut app, 60, 10);

        assert_eq!(app.drawn.top, 0);
        assert_eq!(app.drawn.lines.len(), 2);
    }

    #[test]
    fn settings_the_final_output_the_hint_and_a_zero_height_list_leave_it_empty() {
        let stale = DrawnList {
            top: 1,
            height: 3,
            lines: vec![DrawnLine::Preview],
            ..DrawnList::default()
        };
        let settings = {
            let mut app = app_with_statuses(&[SessionStatus::Working]);
            app.mode = Mode::Settings(SettingsView::new(session_tool_ids()));
            app
        };
        let output = output_app(rows(&["line"]));
        let hint = App::default();
        let zero_height = app_with_statuses(&[SessionStatus::Working]);
        for (label, mut app, height) in [
            ("settings", settings, 24),
            ("final output", output, 24),
            ("hint", hint, 24),
            // The 60×1 draw is the enlarge message, so no list is drawn and none is recorded.
            ("zero height", zero_height, 1),
        ] {
            app.drawn = stale.clone();

            draw_in_place(&mut app, 60, height);

            assert_eq!(app.drawn, DrawnList::default(), "{label}");
        }
    }

    #[test]
    fn a_missing_row_is_not_recorded_because_it_is_not_drawn() {
        let mut app = app_with_statuses(&[SessionStatus::Working]);
        // The row stays in the display order but its session is gone from the list.
        app.sessions.sessions.clear();
        app.selected = Some(Selected::Project(ProjectId(1)));

        draw_in_place(&mut app, 60, 10);

        assert!(
            !app.drawn
                .lines
                .iter()
                .any(|line| matches!(line, DrawnLine::Row(ListRow::Session(_))))
        );
    }

    /// Drawing with a theme: `render`, then `paint` (contracts/theme.md §2).
    mod themed {
        use super::*;
        use crate::ui::theme::{ColorDepth, PaintPlan, Palette, ResolvedPalette, Theme, paint};
        use ratatui::buffer::Buffer;

        const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

        fn draw_themed(app: &App, theme: Theme, width: u16, height: u16) -> (Buffer, PaintPlan) {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut app = app.clone();
            let mut plan = None;
            terminal
                .draw(|frame| {
                    let drawn = render_content(frame, &mut app, &services());
                    let area = frame.area();
                    paint(
                        frame.buffer_mut(),
                        area,
                        &drawn,
                        &ResolvedPalette::new(theme, ColorDepth::Mono),
                    );
                    plan = Some(drawn);
                })
                .unwrap();
            (terminal.backend().buffer().clone(), plan.unwrap())
        }

        fn row_text(buffer: &Buffer, y: u16) -> String {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        }

        fn row_has(buffer: &Buffer, y: u16, pair: crate::ui::theme::Pair) -> bool {
            (0..buffer.area.width)
                .all(|x| (buffer[(x, y)].fg, buffer[(x, y)].bg) == (pair.fg, pair.bg))
        }

        fn in_palette(buffer: &Buffer, palette: Palette) -> Option<(u16, u16)> {
            let pairs = palette.pairs();
            (0..buffer.area.height)
                .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
                .find(|&(x, y)| {
                    let cell = &buffer[(x, y)];
                    !pairs
                        .iter()
                        .any(|pair| (cell.fg, cell.bg) == (pair.fg, pair.bg))
                })
        }

        /// One app of every screen kind of P1.
        pub(super) fn every_screen() -> Vec<(&'static str, App)> {
            let mut list = app_with_statuses(&[
                SessionStatus::Starting,
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
                SessionStatus::Exited,
            ]);
            list.selected = Some(Selected::Session(SessionId(2)));
            let mut unassigned = app_with_unassigned_selected("scratch");
            unassigned.notices = vec![Notice {
                kind: NoticeKind::MissingTools,
                lines: vec!["Something is missing".to_string()],
                dismiss: Dismiss::Never,
            }];
            let mut stop = app_with_projects(&[("/a/p1", true, false)], 0);
            stop.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            stop.selected = Some(Selected::Session(SessionId(1)));
            stop.mode = Mode::ConfirmStop(SessionId(1));
            let mut remove = api_app();
            remove.mode = Mode::ConfirmRemove(ProjectId(1));
            let mut rename = api_app();
            rename.mode = Mode::Input(rename_prompt("new", vec!["A message".to_string()]));
            let mut stop_unassigned = app_with_unassigned_selected("scratch");
            stop_unassigned.mode = Mode::ConfirmStopUnassigned(Handle::listed("scratch"));
            let mut entry = settings_app(SettingsItem::SessionLimit);
            if let Mode::Settings(view) = &mut entry.mode {
                view.error = Some("A message".to_string());
            }
            vec![
                ("empty hint", App::default()),
                ("list", list),
                ("unassigned", unassigned),
                (
                    "notice",
                    App::new(vec![Notice {
                        kind: NoticeKind::MissingTools,
                        lines: vec!["Something is missing".to_string()],
                        dismiss: Dismiss::Never,
                    }]),
                ),
                ("form", form_app(true)),
                ("form with switch", isolation_form(Some(true), true, true)),
                ("rename input", rename),
                ("confirm remove", remove),
                ("confirm stop", stop),
                ("confirm stop unassigned", stop_unassigned),
                (
                    "confirm delete",
                    delete_app(
                        SessionStatus::Working,
                        DeleteDecision::Dirty {
                            id: SessionId(1),
                            changed: 2,
                            unmerged: 1,
                        },
                    ),
                ),
                (
                    "creation failed",
                    failed_app(Some("detail"), RollbackReport::default()),
                ),
                (
                    "quick prompt",
                    quick_prompt_app(SessionStatus::Waiting, "go on"),
                ),
                ("final output", output_app(rows(&["one", "two"]))),
                ("settings", settings_app(SettingsItem::Bell)),
                ("settings with error", entry),
            ]
        }

        #[test]
        fn themed_cells_use_only_palette_pairs() {
            for theme in THEMES {
                for (name, app) in every_screen() {
                    for (width, height) in [(80, 24), (40, 10), (30, 6)] {
                        let (buffer, _) = draw_themed(&app, theme, width, height);
                        assert_eq!(
                            in_palette(&buffer, theme.palette()),
                            None,
                            "{name} in {theme:?} at {width}x{height}"
                        );
                    }
                }
            }
        }

        #[test]
        fn status_symbol_and_label_present_in_both_themes() {
            let app = app_with_statuses(&[
                SessionStatus::Starting,
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
                SessionStatus::Exited,
            ]);
            let words = ["◌ Starting", "● Working", "◆ Waiting", "◇ Idle", "○ Exited"];
            for theme in THEMES {
                let (buffer, _) = draw_themed(&app, theme, 80, 24);
                // The header row comes first, then one row per session.
                for (word, y) in words.iter().zip(1_u16..) {
                    let row = row_text(&buffer, y);
                    assert!(row.contains(word), "{theme:?} row {y}: {row:?}");
                }
            }
        }

        #[test]
        fn selected_row_keeps_marker_when_themed() {
            let app = app_with_projects(&[("/a/p1", true, false), ("/a/p2", true, false)], 1);
            for theme in THEMES {
                let palette = theme.palette();
                let (buffer, plan) = draw_themed(&app, theme, 80, 24);
                let selected: Vec<u16> = (0..buffer.area.height)
                    .filter(|&y| row_has(&buffer, y, palette.selected))
                    .collect();
                assert_eq!(selected.len(), 1, "{theme:?}");
                assert_eq!(plan.selected_row, selected.first().copied());
                assert!(row_text(&buffer, selected[0]).starts_with("> "));
            }
        }

        #[test]
        fn selected_settings_item_is_painted_and_keeps_marker() {
            for theme in THEMES {
                let palette = theme.palette();
                let (buffer, plan) =
                    draw_themed(&settings_app(SettingsItem::DefaultTool), theme, 80, 24);
                // Title, blank line, then Theme, Mouse, Bell, Animation, Default tool.
                assert_eq!(plan.selected_row, Some(6));
                assert!(row_has(&buffer, 6, palette.selected));
                assert!(row_text(&buffer, 6).starts_with("> Default tool"));
                assert!(!row_has(&buffer, 5, palette.selected));
            }
        }

        #[test]
        fn notice_and_summary_rows_take_their_roles() {
            let app = App::new(vec![Notice {
                kind: NoticeKind::MissingTools,
                lines: vec!["Something is missing".to_string()],
                dismiss: Dismiss::Never,
            }]);
            for theme in THEMES {
                let palette = theme.palette();
                let (buffer, plan) = draw_themed(&app, theme, 40, 7);
                assert_eq!(plan.notice_rows, 5..6);
                assert_eq!(plan.summary_row, Some(6));
                assert_eq!(plan.selected_row, None);
                assert!(row_has(&buffer, 5, palette.notice));
                assert!(row_has(&buffer, 6, palette.summary));
                assert!(row_has(&buffer, 2, palette.base));
            }
        }

        #[test]
        fn painting_changes_no_symbol() {
            for (name, app) in every_screen() {
                let (plain, _) = {
                    let terminal = draw(&app, 80, 24);
                    (terminal.backend().buffer().clone(), ())
                };
                let (themed, _) = draw_themed(&app, Theme::Dark, 80, 24);
                for y in 0..24 {
                    assert_eq!(row_text(&plain, y), row_text(&themed, y), "{name} row {y}");
                }
            }
        }
    }

    /// Story 1 of feature 020: the color roles painted by span (contracts/theme-roles.md §4).
    mod roles {
        use super::themed::every_screen;
        use super::*;
        use crate::ui::testing::{assert_contrast, draw_painted_content as draw_painted};
        use crate::ui::theme::{ColorDepth, ResolvedPalette, Role, Theme, nearest};
        use ratatui::buffer::Buffer;
        use ratatui::style::{Color, Modifier};

        const THEMES: [Theme; 2] = [Theme::Dark, Theme::Light];
        const DEPTHS: [ColorDepth; 3] = [ColorDepth::Rgb, ColorDepth::Indexed256, ColorDepth::Mono];
        const STATUSES: [SessionStatus; 5] = [
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ];

        fn all_statuses() -> App {
            app_with_statuses(&STATUSES)
        }

        fn paint_of(app: &App, theme: Theme, depth: ColorDepth) -> Buffer {
            draw_painted(app, &services(), theme, depth, 80, 24).0
        }

        fn color_of(theme: Theme, depth: ColorDepth, role: Role) -> Color {
            ResolvedPalette::new(theme, depth).color(role)
        }

        fn row_text(buffer: &Buffer, y: u16) -> String {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        }

        /// The status role and decoration of each status (data-model.md §2).
        fn status_role(status: SessionStatus) -> (Role, Modifier) {
            match status {
                SessionStatus::Starting => (Role::Info, Modifier::empty()),
                SessionStatus::Working => (Role::Warning, Modifier::empty()),
                SessionStatus::Waiting => (Role::Danger, Modifier::BOLD),
                SessionStatus::Idle => (Role::Success, Modifier::empty()),
                SessionStatus::Exited => (Role::Muted, Modifier::DIM),
            }
        }

        #[test]
        fn us1_1_each_status_takes_its_role_and_waiting_is_bold_exited_dim() {
            let app = all_statuses();
            for theme in THEMES {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    let buffer = paint_of(&app, theme, depth);
                    for (status, y) in STATUSES.into_iter().zip(1_u16..) {
                        let (role, modifier) = status_role(status);
                        // Marker and indent take six columns; the symbol and label follow.
                        let label_len = row_text(&buffer, y)[6..]
                            .split("  ")
                            .next()
                            .map_or(0, |text| text.chars().count());
                        for x in 6..6 + u16::try_from(label_len).unwrap() {
                            let cell = &buffer[(x, y)];
                            assert_eq!(cell.fg, color_of(theme, depth, role), "{status:?} x{x}");
                            assert!(cell.modifier.contains(modifier), "{status:?} x{x}");
                            if modifier.is_empty() {
                                assert!(cell.modifier.is_empty(), "{status:?} x{x}");
                            }
                        }
                    }
                }
            }
        }

        #[test]
        fn us1_2_at_256_every_color_is_the_nearest_index() {
            let app = all_statuses();
            for theme in THEMES {
                let buffer = paint_of(&app, theme, ColorDepth::Indexed256);
                let expected = |role: Role| {
                    let at = Role::ALL.iter().position(|r| *r == role).unwrap();
                    Color::Indexed(nearest(theme.roles().rgb[at]))
                };
                for (status, y) in STATUSES.into_iter().zip(1_u16..) {
                    assert_eq!(buffer[(6, y)].fg, expected(status_role(status).0));
                }
                for cell in buffer.content() {
                    for color in [cell.fg, cell.bg] {
                        assert!(matches!(color, Color::Indexed(16..=255)), "{color:?}");
                    }
                }
            }
        }

        #[test]
        fn us1_3_and_m1_mono_uses_the_four_pairs_and_no_modifier() {
            for theme in THEMES {
                for (name, app) in every_screen() {
                    let buffer = paint_of(&app, theme, ColorDepth::Mono);
                    let pairs = theme.palette().pairs();
                    for (index, cell) in buffer.content().iter().enumerate() {
                        assert!(cell.modifier.is_empty(), "{name} {theme:?} cell {index}");
                        assert!(
                            pairs.iter().any(|p| (cell.fg, cell.bg) == (p.fg, p.bg)),
                            "{name} {theme:?} cell {index}"
                        );
                    }
                }
            }
        }

        #[test]
        fn us1_4_light_theme_meets_contrast_at_both_color_depths() {
            for (name, app) in every_screen() {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    let (buffer, _) = draw_painted(&app, &services(), Theme::Light, depth, 80, 24);
                    let area = buffer.area;
                    let failures = crate::ui::testing::contrast_failures(&buffer, area);
                    assert!(failures.is_empty(), "{name} {depth:?}: {failures:?}");
                }
            }
        }

        #[test]
        fn us1_5_keycaps_are_background_on_accent_bold_and_labels_muted() {
            let app = all_statuses();
            for theme in THEMES {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    let buffer = paint_of(&app, theme, depth);
                    let y = 23;
                    let text = row_text(&buffer, y);
                    assert!(text.starts_with("? Help"), "{text:?}");
                    let key = &buffer[(0, y)];
                    assert_eq!(key.fg, color_of(theme, depth, Role::Background));
                    assert_eq!(key.bg, color_of(theme, depth, Role::Accent));
                    assert!(key.modifier.contains(Modifier::BOLD));
                    // The space between the key and its label is not part of either span.
                    let label = &buffer[(2, y)];
                    assert_eq!(label.fg, color_of(theme, depth, Role::Muted));
                    assert_ne!(label.bg, color_of(theme, depth, Role::Accent));
                    assert_eq!(buffer[(1, y)].bg, color_of(theme, depth, Role::Surface));
                }
            }
        }

        #[test]
        fn project_name_is_accent_bold_and_counts_are_muted() {
            let app = all_statuses();
            for theme in THEMES {
                let depth = ColorDepth::Rgb;
                let buffer = paint_of(&app, theme, depth);
                let header = row_text(&buffer, 0);
                assert!(header.starts_with("> ▾ p1"), "{header:?}");
                let name = &buffer[(4, 0)];
                assert_eq!(name.fg, color_of(theme, depth, Role::Accent));
                assert!(name.modifier.contains(Modifier::BOLD));
                let counts = header.find("Starting").unwrap();
                assert_eq!(
                    buffer[(counts as u16, 0)].fg,
                    color_of(theme, depth, Role::Muted)
                );
            }
        }

        #[test]
        fn us1_6_selected_row_takes_surface_and_keeps_its_marker() {
            let mut app = all_statuses();
            app.selected = Some(Selected::Session(SessionId(2)));
            for theme in THEMES {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    let (buffer, plan) = draw_painted(&app, &services(), theme, depth, 80, 24);
                    let y = plan.selected_row.expect("a selected row");
                    assert!(row_text(&buffer, y).starts_with("> "));
                    for x in 0..80 {
                        assert_eq!(buffer[(x, y)].bg, color_of(theme, depth, Role::Surface));
                    }
                    let other = if y == 1 { 2 } else { 1 };
                    assert_eq!(
                        buffer[(0, other)].bg,
                        color_of(theme, depth, Role::Background)
                    );
                }
            }
        }

        #[test]
        fn sc_003_five_statuses_have_distinct_symbol_and_label_at_every_depth() {
            let app = all_statuses();
            for depth in DEPTHS {
                let buffer = paint_of(&app, Theme::Dark, depth);
                let words: Vec<String> = (1_u16..=5)
                    .map(|y| {
                        row_text(&buffer, y)[6..]
                            .split("  ")
                            .next()
                            .unwrap()
                            .to_string()
                    })
                    .collect();
                assert_eq!(
                    words,
                    ["◌ Starting", "● Working", "◆ Waiting", "◇ Idle", "○ Exited"]
                );
            }
        }

        #[test]
        fn flags_are_warning() {
            let mut app = app_with_projects(&[("/a/p1", false, true)], 0);
            app.sessions = sessions(&[(1, 1, "one", SessionStatus::Waiting)]);
            let (buffer, _) =
                draw_painted(&app, &services(), Theme::Dark, ColorDepth::Rgb, 100, 10);
            let header = row_text(&buffer, 0);
            for word in ["! waiting", "no isolation"] {
                let at = header
                    .find(word)
                    .unwrap_or_else(|| panic!("{word} in {header:?}"));
                let at = header[..at].chars().count() as u16;
                assert_eq!(
                    buffer[(at, 0)].fg,
                    color_of(Theme::Dark, ColorDepth::Rgb, Role::Warning),
                    "{word}"
                );
            }
        }

        #[test]
        fn p1_every_screen_meets_contrast_in_every_theme_and_depth() {
            for (name, app) in every_screen() {
                for theme in THEMES {
                    for depth in DEPTHS {
                        for (width, height) in [(80, 24), (40, 10), (30, 6)] {
                            let (buffer, _) =
                                draw_painted(&app, &services(), theme, depth, width, height);
                            let area = buffer.area;
                            let failures = crate::ui::testing::contrast_failures(&buffer, area);
                            assert!(
                                failures.is_empty(),
                                "{name} {theme:?} {depth:?} {width}x{height}: {:?}",
                                &failures[..failures.len().min(3)]
                            );
                        }
                    }
                }
            }
            // `assert_contrast` is the panicking form of the same check.
            let (buffer, _) = draw_painted(
                &all_statuses(),
                &services(),
                Theme::Dark,
                ColorDepth::Rgb,
                80,
                24,
            );
            assert_contrast(&buffer, buffer.area);
        }

        #[test]
        fn painting_changes_no_symbol_at_any_depth() {
            for (name, app) in every_screen() {
                let plain = draw(&app, 80, 24).backend().buffer().clone();
                for depth in DEPTHS {
                    let buffer = paint_of(&app, Theme::Light, depth);
                    for y in 0..24 {
                        assert_eq!(
                            row_text(&plain, y),
                            row_text(&buffer, y),
                            "{name} {depth:?} row {y}"
                        );
                    }
                }
            }
        }
    }

    mod adaptive {
        use super::*;
        use ratatui::buffer::Buffer;

        /// Contracts/row-layout.md §6: ASCII, CJK, Hangul, emoji with VS16, a ZWJ family emoji,
        /// a combining mark, and halfwidth katakana with dakuten. `cells` is compared with the buffer, not
        /// with a fixed number: with the pinned ratatui `ｶﾞｲﾄﾞ` fills 7 columns, not the 5 of the contract.
        const CORPUS: [&str; 7] = [
            "design-rev12",
            "設計レビュー",
            "한글이름",
            "heart\u{2764}\u{fe0f}",
            "family\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}",
            "cafe\u{301}",
            "\u{ff76}\u{ff9e}\u{ff72}\u{ff84}\u{ff9e}",
        ];

        /// The byte offsets where a grapheme cluster of `text` ends.
        fn cluster_ends(text: &str) -> Vec<usize> {
            let mut end = 0;
            Span::raw(text)
                .styled_graphemes(Style::default())
                .map(|grapheme| {
                    end += grapheme.symbol.len();
                    end
                })
                .collect()
        }

        fn on_a_cluster_boundary(text: &str, prefix: &str) -> bool {
            text.starts_with(prefix)
                && (prefix.is_empty() || cluster_ends(text).contains(&prefix.len()))
        }

        #[test]
        fn cells_matches_what_the_buffer_draws() {
            for text in CORPUS {
                let mut buffer = Buffer::empty(Rect::new(0, 0, 200, 1));
                let (end, _) = buffer.set_stringn(0, 0, text, usize::MAX, Style::default());
                assert_eq!(cells(text), usize::from(end), "{text:?}");
            }
            assert_eq!(cells(""), 0);
            assert_eq!(cells("abc"), 3);
            assert_eq!(cells("設計レビュー"), 12);
            assert_eq!(cells("cafe\u{301}"), 4);
            assert_eq!(cells("a\u{7}b"), 2, "control characters are skipped");
        }

        #[test]
        fn cuts_never_split_a_cluster() {
            for text in CORPUS {
                for available in 0..=cells(text) + 1 {
                    let cut = truncate_name(text, available);
                    let prefix = cut.strip_suffix('…').unwrap_or(&cut);
                    assert!(
                        on_a_cluster_boundary(text, prefix),
                        "{text:?} at {available}: {cut:?}"
                    );
                    assert!(
                        cells(&cut) <= available.max(1),
                        "{text:?} at {available}: {cut:?}"
                    );
                }
                for width in 1..=cells(text) + 1 {
                    let lines = wrap(text, width);
                    assert_eq!(lines.concat(), text, "{text:?} at {width}");
                    let mut start = 0;
                    for line in &lines {
                        assert!(!line.is_empty(), "{text:?} at {width}");
                        assert!(
                            on_a_cluster_boundary(&text[start..], line),
                            "{text:?} at {width}: {line:?}"
                        );
                        start += line.len();
                    }
                }
                for width in 0..=cells(text) + 1 {
                    let split = split_at_width(text, width);
                    let first = cluster_ends(text)[0];
                    assert!(split >= first, "{text:?} at {width}: at least one cluster");
                    assert!(
                        on_a_cluster_boundary(text, &text[..split]),
                        "{text:?} at {width}"
                    );
                }
            }
        }

        /// Where a test session runs.
        #[derive(Clone, Copy)]
        enum Place {
            ProjectDir,
            Branch,
            Removed,
        }

        const STATUSES: [SessionStatus; 5] = [
            SessionStatus::Starting,
            SessionStatus::Working,
            SessionStatus::Waiting,
            SessionStatus::Idle,
            SessionStatus::Exited,
        ];

        const PLACES: [Place; 3] = [Place::ProjectDir, Place::Branch, Place::Removed];

        /// Names that are cut at 30 columns: ASCII, CJK, emoji, a combining mark, halfwidth katakana.
        const LONG_NAMES: [&str; 5] = [
            "a-very-long-session-name-here-and-then-some-more-text-to-cut",
            "設計レビュー設計レビュー設計レビュー設計レビュー設計レビュー",
            "rocket\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}\u{1f680}",
            "cafe\u{301}-cafe\u{301}-cafe\u{301}-cafe\u{301}-cafe\u{301}-cafe\u{301}-cafe\u{301}",
            "\u{ff76}\u{ff9e}\u{ff72}\u{ff84}\u{ff9e}\u{ff76}\u{ff9e}\u{ff72}\u{ff84}\u{ff9e}\u{ff76}\u{ff9e}\u{ff72}\u{ff84}\u{ff9e}\u{ff76}\u{ff9e}\u{ff72}\u{ff84}\u{ff9e}",
        ];

        fn flag_sets() -> [Flags; 4] {
            [
                Flags::default(),
                Flags {
                    low_confidence: true,
                    ..Flags::default()
                },
                Flags {
                    slow_start: true,
                    ..Flags::default()
                },
                Flags {
                    reduced: true,
                    ..Flags::default()
                },
            ]
        }

        /// A session of project 1 named `name`, run by `tool` at `place`. A workspace is named
        /// `payments`, so its branch is `oxherd/payments`.
        fn session_of(
            name: &str,
            status: SessionStatus,
            tool: crate::sessions::ToolId,
            place: Place,
        ) -> Session {
            let mut session = sessions(&[(1, 1, name, status)]).sessions.remove(0);
            session.tool = tool;
            match place {
                Place::ProjectDir => {}
                Place::Branch | Place::Removed => {
                    session.isolated = true;
                    session.workspace =
                        Some(workspace("payments", matches!(place, Place::Removed)));
                }
            }
            session
        }

        /// A one-project app with `session` selected, drawn without any flag.
        fn app_with_session(session: &Session, stopping: bool) -> App {
            let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
            app.sessions = crate::sessions::SessionList::default().with_added(session.clone());
            app.selected = Some(Selected::Session(session.id));
            if stopping {
                app.stopping.insert(
                    session.id,
                    Stopping::requested(
                        session.id,
                        4242,
                        Duration::ZERO,
                        &SessionTiming::default(),
                        StopThen::MarkExited,
                    ),
                );
            }
            app
        }

        /// Row `y` of the buffer as text: a wide character once, its second cell skipped.
        fn buffer_row(terminal: &Terminal<TestBackend>, y: u16, width: u16) -> String {
            let buffer = terminal.backend().buffer();
            let mut row = String::new();
            let mut skip = 0;
            for x in 0..width {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let symbol = buffer[(x, y)].symbol();
                skip = cells(symbol).saturating_sub(1);
                row.push_str(symbol);
            }
            row
        }

        const FLAG_TEXTS: [&str; 3] = [" ?", " slow start", " reduced status"];

        /// The name as a session `row` shows it: what follows the label, the flag, and two spaces,
        /// up to the next two spaces (no test name has two spaces in it).
        fn shown_name<'a>(row: &'a str, label: &str) -> &'a str {
            let after = &row[row.find(label).expect("the label is shown") + label.len()..];
            let after = FLAG_TEXTS
                .iter()
                .find_map(|flag| after.strip_prefix(flag))
                .unwrap_or(after);
            let after = after
                .strip_prefix("  ")
                .expect("two spaces before the name");
            after.split("  ").next().unwrap_or(after)
        }

        fn symbol_and_label(status: SessionStatus) -> &'static str {
            match status {
                SessionStatus::Starting => "◌ Starting",
                SessionStatus::Working => "● Working",
                SessionStatus::Waiting => "◆ Waiting",
                SessionStatus::Idle => "◇ Idle",
                SessionStatus::Exited => "○ Exited",
            }
        }

        /// The invariants of contracts/row-layout.md §2 "Guaranteed at every W >= 30".
        fn assert_row_is_readable(row: &str, status: SessionStatus, name: &str, width: usize) {
            let context = format!("{row:?} at {width}");
            assert!(cells(row) <= width, "too wide: {context}");
            assert!(!row.contains('\n'), "{context}");
            assert!(row.contains(symbol_and_label(status)), "{context}");
            let label = symbol_and_label(status);
            let label = label.split_once(' ').map_or(label, |(_, label)| label);
            let shown = shown_name(row, label);
            assert!(
                shown == name
                    || shown
                        .strip_suffix('…')
                        .is_some_and(|prefix| on_a_cluster_boundary(name, prefix)),
                "name is not a prefix or `…`: {context}"
            );
        }

        #[test]
        fn rows_fit_at_every_width_from_30_to_200() {
            use crate::sessions::ToolId;
            let tools = [ToolId::ClaudeCode, ToolId::Antigravity];
            let mut names = vec!["s", "設計"];
            names.extend(LONG_NAMES);
            for width in 30..=200 {
                for status in STATUSES {
                    for tool in tools {
                        for place in PLACES {
                            for name in &names {
                                let session = session_of(name, status, tool, place);
                                for flags in flag_sets() {
                                    for stopping in [false, true] {
                                        let row = session_line(
                                            &session, true, stopping, flags, "12m", width,
                                        );
                                        assert_row_is_readable(&row, status, name, width);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // The same rows as the screen draws them, at height 6.
            let names = ["s", LONG_NAMES[0], LONG_NAMES[1]];
            for width in 30..=200_u16 {
                for status in STATUSES {
                    for place in PLACES {
                        for name in names {
                            let session = session_of(
                                name,
                                status,
                                crate::sessions::ToolId::ClaudeCode,
                                place,
                            );
                            for stopping in [false, true] {
                                let app = app_with_session(&session, stopping);
                                let terminal = draw(&app, width, 6);
                                let row = buffer_row(&terminal, 1, width);
                                let line = session_line(
                                    &session,
                                    true,
                                    stopping,
                                    Flags::default(),
                                    "0s",
                                    usize::from(width),
                                );
                                assert_eq!(row.trim_end(), line.trim_end(), "at {width}");
                                assert_row_is_readable(
                                    row.trim_end(),
                                    status,
                                    name,
                                    usize::from(width),
                                );
                            }
                        }
                    }
                }
            }
        }

        /// What a row of the narrowing test shows after its head.
        #[derive(Debug)]
        struct Parts {
            time: bool,
            tool: bool,
            location: bool,
            name_cut: bool,
        }

        fn parts_of(row: &str, name: &str, location: &str) -> Parts {
            Parts {
                time: row.ends_with("  12m"),
                tool: row.contains("  Claude Code"),
                location: row.contains(location),
                name_cut: shown_name(row, "Working") != name,
            }
        }

        #[test]
        fn columns_drop_in_order_and_never_return() {
            let names = [
                "api",
                "payments-service-gateway-v2",
                "payments-service-gateway-with-a-really-long-name-here",
            ];
            for (place, location) in [
                (Place::ProjectDir, "  project dir"),
                (Place::Branch, "  oxherd/payments"),
                (Place::Removed, "  workspace removed"),
            ] {
                for stopping in [false, true] {
                    let mut first_without_time = Vec::new();
                    for name in names {
                        let session = session_of(
                            name,
                            SessionStatus::Working,
                            crate::sessions::ToolId::ClaudeCode,
                            place,
                        );
                        let mut previous: Option<Parts> = None;
                        let mut gone = None;
                        for width in (30..=200).rev() {
                            let row = session_line(
                                &session,
                                false,
                                stopping,
                                Flags::default(),
                                "12m",
                                width,
                            );
                            let parts = parts_of(&row, name, location);
                            let context = format!("{row:?} at {width}: {parts:?}");
                            // The order of dropping holds inside one row.
                            assert!(!parts.time || parts.tool, "{context}");
                            assert!(!parts.tool || parts.location, "{context}");
                            assert!(!parts.location || !parts.name_cut, "{context}");
                            // A part that is gone never returns at a smaller width.
                            if let Some(previous) = &previous {
                                assert!(!parts.time || previous.time, "{context}");
                                assert!(!parts.tool || previous.tool, "{context}");
                                assert!(!parts.location || previous.location, "{context}");
                                assert!(!previous.name_cut || parts.name_cut, "{context}");
                            }
                            if gone.is_none() && !parts.time {
                                gone = Some(width);
                            }
                            previous = Some(parts);
                        }
                        first_without_time.push(gone.expect("the time drops before 30 columns"));
                    }
                    assert!(
                        first_without_time.windows(2).all(|pair| pair[0] < pair[1]),
                        "rows with longer names drop the time at wider widths: {first_without_time:?}"
                    );
                }
            }
        }

        #[test]
        fn the_worked_example_narrows_as_the_contract_says() {
            let session = session_of(
                "payments-api",
                SessionStatus::Working,
                crate::sessions::ToolId::ClaudeCode,
                Place::Branch,
            );
            let row = |width| session_line(&session, true, false, Flags::default(), "12m", width);
            assert_eq!(
                row(80),
                ">     ● Working  payments-api  Claude Code  oxherd/payments  12m"
            );
            assert_eq!(
                row(60),
                ">     ● Working  payments-api  Claude Code  oxherd/payments"
            );
            for width in [58, 46] {
                assert_eq!(
                    row(width),
                    ">     ● Working  payments-api  oxherd/payments",
                    "at {width}"
                );
            }
            for width in [45, 30] {
                assert_eq!(row(width), ">     ● Working  payments-api", "at {width}");
            }
        }

        #[test]
        fn a_long_name_is_cut_with_an_ellipsis_and_never_wraps() {
            let session = session_of(
                "a-very-long-session-name-here",
                SessionStatus::Working,
                crate::sessions::ToolId::ClaudeCode,
                Place::ProjectDir,
            );
            assert_eq!(
                session_line(&session, true, false, Flags::default(), "0s", 30),
                ">     ● Working  a-very-long-…"
            );
            let app = app_with_session(&session, false);

            let terminal = draw(&app, 30, 6);

            assert_eq!(
                buffer_row(&terminal, 1, 30),
                ">     ● Working  a-very-long-…"
            );
            for y in 2..5 {
                assert_eq!(buffer_row(&terminal, y, 30).trim_end(), "", "row {y}");
            }
        }

        #[test]
        fn every_session_status_is_readable_at_80_and_30() {
            for (width, height) in [(80, 24), (30, 6)] {
                for status in STATUSES {
                    let session = session_of(
                        "payments-api",
                        status,
                        crate::sessions::ToolId::ClaudeCode,
                        Place::Branch,
                    );
                    let app = app_with_session(&session, false);

                    let terminal = draw(&app, width, height);

                    let row = buffer_row(&terminal, 1, width);
                    assert!(
                        row.contains(symbol_and_label(status)),
                        "{status:?} at {width}×{height}: {row:?}"
                    );
                }
            }
        }

        const STOP: &str = "  stopping…";

        /// `name` cut to `columns` the way the contract defines `cut`: an ASCII name, so a byte is
        /// a column.
        fn cut(name: &str, columns: usize) -> String {
            if name.len() <= columns {
                name.to_string()
            } else if columns < 2 {
                "…".to_string()
            } else {
                format!("{}…", &name[..columns - 1])
            }
        }

        const LONG_ASCII: &str = "a-very-long-session-name-here";

        #[test]
        fn stopping_then_reduced_status_give_way_after_the_name() {
            use crate::sessions::ToolId;
            // (status, flags, head, head without the flag, columns of each).
            let reduced = Flags {
                reduced: true,
                ..Flags::default()
            };
            let slow = Flags {
                slow_start: true,
                ..Flags::default()
            };
            let cases = [
                (
                    SessionStatus::Working,
                    reduced,
                    ">     ● Working reduced status  ",
                    Some(">     ● Working  "),
                    32,
                    17,
                ),
                (
                    SessionStatus::Starting,
                    slow,
                    ">     ◌ Starting slow start  ",
                    None,
                    29,
                    0,
                ),
            ];
            for (status, flags, head, plain, head_width, plain_width) in cases {
                let session = session_of(LONG_ASCII, status, ToolId::ClaudeCode, Place::ProjectDir);
                for stopping in [false, true] {
                    let stop = if stopping { STOP } else { "" };
                    let stop_width = stop.chars().count();
                    for width in 30..=44 {
                        let row = session_line(&session, true, stopping, flags, "0s", width);
                        let expected = if width > head_width + stop_width {
                            // Step 5: the name takes the room the head and the stop leave.
                            format!(
                                "{head}{}{stop}",
                                cut(LONG_ASCII, width - head_width - stop_width)
                            )
                        } else if stopping && width > head_width {
                            // Step 6: the stop gives way.
                            format!("{head}{}", cut(LONG_ASCII, width - head_width))
                        } else if let Some(plain) = plain {
                            // Step 7: the flag gives way.
                            format!("{plain}{}", cut(LONG_ASCII, width - plain_width))
                        } else {
                            unreachable!(
                                "a row with no flag to drop fits at 30: {status:?} {width}"
                            )
                        };
                        assert_eq!(row, expected, "{status:?} stopping={stopping} at {width}");
                        assert!(cells(&row) <= width, "{row:?} at {width}");
                    }
                }
            }
        }

        #[test]
        fn the_contract_consequences_at_the_minimum_width_hold() {
            use crate::sessions::ToolId;
            let line = |status, flags, stopping| {
                let session = session_of(LONG_ASCII, status, ToolId::ClaudeCode, Place::ProjectDir);
                session_line(&session, true, stopping, flags, "0s", 30)
            };
            let reduced = Flags {
                reduced: true,
                ..Flags::default()
            };
            // Working reduced status: step 7, the name gets 13 columns, with or without the stop.
            for stopping in [false, true] {
                assert_eq!(
                    line(SessionStatus::Working, reduced, stopping),
                    ">     ● Working  a-very-long-…"
                );
            }
            // Starting slow start with the stop: step 6, the head and `…`.
            let slow = Flags {
                slow_start: true,
                ..Flags::default()
            };
            assert_eq!(
                line(SessionStatus::Starting, slow, true),
                ">     ◌ Starting slow start  …"
            );
            // Working ? with the stop: step 5 is out of reach (19 + 11 = 30), so step 6.
            let unsure = Flags {
                low_confidence: true,
                ..Flags::default()
            };
            assert_eq!(
                line(SessionStatus::Working, unsure, true),
                ">     ● Working ?  a-very-lon…"
            );
            // Without the stop the name is cut at step 5 with the same room (30 - 19) and the flag
            // stays.
            assert_eq!(
                line(SessionStatus::Working, unsure, false),
                ">     ● Working ?  a-very-lon…"
            );
        }

        #[test]
        fn question_mark_and_slow_start_never_drop() {
            use crate::sessions::ToolId;
            let unsure = Flags {
                low_confidence: true,
                ..Flags::default()
            };
            let slow = Flags {
                slow_start: true,
                ..Flags::default()
            };
            for name in [LONG_ASCII, LONG_NAMES[1], "s"] {
                for stopping in [false, true] {
                    for width in 30..=200 {
                        let working = session_of(
                            name,
                            SessionStatus::Working,
                            ToolId::ClaudeCode,
                            Place::Branch,
                        );
                        let row = session_line(&working, false, stopping, unsure, "0s", width);
                        assert!(row.contains("Working ?  "), "{row:?} at {width}");
                        let starting = session_of(
                            name,
                            SessionStatus::Starting,
                            ToolId::Antigravity,
                            Place::Removed,
                        );
                        let row = session_line(&starting, false, stopping, slow, "0s", width);
                        assert!(row.contains("Starting slow start  "), "{row:?} at {width}");
                    }
                }
            }
        }

        /// The first `width` columns of `text`, cut between clusters.
        fn clipped(text: &str, width: usize) -> String {
            let mut used = 0;
            let mut clip = String::new();
            for grapheme in Span::raw(text).styled_graphemes(Style::default()) {
                used += cells(grapheme.symbol);
                if used > width {
                    break;
                }
                clip.push_str(grapheme.symbol);
            }
            clip
        }

        #[test]
        fn header_cuts_the_name_then_clips_the_counts() {
            const TAIL: &str =
                "  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0  no sessions · n New session";
            let name = "payments-service-gateway";
            let app = app_with_projects(&[("/a/payments-service-gateway", true, false)], 0);
            let project = &app.projects.projects[0];
            let mut previous_name_width = usize::MAX;
            for width in (30..=200_u16).rev() {
                let line = header_line(
                    project,
                    true,
                    app.sessions.counts(project.id),
                    false,
                    &app.settings.key_bindings,
                    usize::from(width),
                );
                let context = format!("{line:?} at {width}");
                // The tail keeps its content and its order; only the name changes.
                let shown = line
                    .strip_prefix("> ▾ ")
                    .and_then(|rest| rest.strip_suffix(TAIL))
                    .unwrap_or_else(|| panic!("marker, name, tail: {context}"));
                assert!(
                    shown == name
                        || shown
                            .strip_suffix('…')
                            .is_some_and(|prefix| on_a_cluster_boundary(name, prefix)),
                    "{context}"
                );
                // The name gives way first: it only shrinks as the width shrinks, to `…`.
                assert!(cells(shown) <= previous_name_width, "{context}");
                previous_name_width = cells(shown);
                // The name is `…` before the tail loses a column: while the tail fits, the name
                // takes all the room.
                if usize::from(width) >= 4 + cells(TAIL) + 2 {
                    assert!(cells(&line) <= usize::from(width), "{context}");
                } else {
                    assert_eq!(shown, "…", "{context}");
                }
                // One screen row, clipped at the right edge, and nothing under it.
                let terminal = draw(&app, width, 6);
                assert_eq!(
                    buffer_row(&terminal, 0, width).trim_end(),
                    clipped(&line, usize::from(width)).trim_end(),
                    "{context}"
                );
                for y in 1..5 {
                    assert_eq!(buffer_row(&terminal, y, width).trim_end(), "", "{context}");
                }
            }
        }

        #[test]
        fn unassigned_rows_and_header_fit_at_30() {
            let mut app = app_with_projects(&[], 0);
            app.unassigned = unassigned_rows(&[(LONG_ASCII, 3, false), (LONG_NAMES[1], 4, true)]);
            for row in app.unassigned.rows() {
                for stopping in [false, true] {
                    for width in 30..=200 {
                        let line = unassigned_line(row, true, stopping, "12m", width);
                        assert!(cells(&line) <= width, "{line:?} at {width}");
                        assert!(
                            line.contains(if row.status == SessionStatus::Exited {
                                "○ Exited"
                            } else {
                                "● Working"
                            }),
                            "{line:?} at {width}"
                        );
                        assert_eq!(
                            stopping,
                            line.contains("  stopping…"),
                            "{line:?} at {width}"
                        );
                    }
                }
            }
            // The last step is the widest: head 17, `…`, `  stopping…`.
            let working = &app.unassigned.rows()[0];
            let last = unassigned_line(working, false, true, "12m", 29);
            assert_eq!(last, "      ● Working  …  stopping…");
            assert_eq!(cells(&last), 29);
            // The header is cut with `…` when it does not fit.
            let header = unassigned_header_line(1_000_000_000_000_000, 30);
            assert_eq!(cells(&header), 30);
            assert!(
                header.starts_with("    Unassigned  1000") && header.ends_with('…'),
                "{header:?}"
            );
            assert_eq!(unassigned_header_line(3, 30), "    Unassigned  3");
        }

        #[test]
        fn wide_names_lay_out_at_80_60_45_30() {
            use crate::sessions::ToolId;
            let head = ">     ● Working  ";
            let name = "設計レビュー";
            let session = session_of(
                name,
                SessionStatus::Working,
                ToolId::ClaudeCode,
                Place::Branch,
            );
            let mut app = app_with_session(&session, false);
            app.projects = ProjectList::default()
                .with_added("/a/日本語プロジェクト", true)
                .unwrap();
            for width in [80_u16, 60, 45, 30] {
                let terminal = draw(&app, width, 6);
                let header = buffer_row(&terminal, 0, width);
                let row = buffer_row(&terminal, 1, width);
                let context = format!("{row:?} at {width}");
                let w = usize::from(width);
                assert!(cells(&row) <= w, "{context}");
                assert_eq!(
                    row.trim_end(),
                    session_line(&session, true, false, Flags::default(), "0s", w),
                    "{context}"
                );
                // No wide character is split: the project name is whole or a prefix and `…`.
                let shown = header
                    .strip_prefix("  ▾ ")
                    .or_else(|| header.strip_prefix("> ▾ "))
                    .and_then(|rest| rest.split("  ").next())
                    .unwrap_or_else(|| panic!("a header: {header:?}"));
                assert!(
                    shown == "日本語プロジェクト"
                        || shown
                            .strip_suffix('…')
                            .is_some_and(|prefix| on_a_cluster_boundary(
                                "日本語プロジェクト",
                                prefix
                            )),
                    "{header:?} at {width}"
                );
                // The columns after the name start where the head and the name end.
                if row
                    .strip_prefix(&format!("{head}{name}"))
                    .is_some_and(|rest| rest.starts_with("  Claude Code"))
                {
                    let tool_column = cells(head) + cells(name) + 2;
                    let buffer = terminal.backend().buffer();
                    assert_eq!(
                        buffer[(u16::try_from(tool_column).unwrap(), 1)].symbol(),
                        "C",
                        "{context}"
                    );
                }
            }
            // At 80 columns every part is there; the tool starts at 17 + 12 + 2.
            let row = session_line(&session, true, false, Flags::default(), "0s", 80);
            assert_eq!(
                row,
                ">     ● Working  設計レビュー  Claude Code  oxherd/payments  0s"
            );
            assert_eq!(cells(&row[..row.find("Claude").unwrap()]), 17 + 12 + 2);
        }

        #[test]
        fn rows_of_equal_display_width_lay_out_identically() {
            use crate::sessions::ToolId;
            let wide = "設計レビュー";
            let narrow = "design-rev12";
            assert_eq!(cells(wide), cells(narrow));
            for place in PLACES {
                for stopping in [false, true] {
                    for width in 30..=200 {
                        let line = |name| {
                            let session =
                                session_of(name, SessionStatus::Working, ToolId::ClaudeCode, place);
                            session_line(&session, false, stopping, Flags::default(), "12m", width)
                        };
                        let (wide_row, narrow_row) = (line(wide), line(narrow));
                        if wide_row.contains(wide) {
                            // The same parts at the same columns: swapping the names gives one row.
                            assert_eq!(cells(&wide_row), cells(&narrow_row), "at {width}");
                            assert_eq!(
                                wide_row.replacen(wide, narrow, 1),
                                narrow_row,
                                "at {width}"
                            );
                        } else {
                            // Both names are cut in the same step; a wide character that does not
                            // fit leaves at most one column blank.
                            assert!(!narrow_row.contains(narrow), "at {width}");
                            assert!(cells(&narrow_row) - cells(&wide_row) <= 1, "at {width}");
                            assert_eq!(
                                wide_row.ends_with("  stopping…"),
                                narrow_row.ends_with("  stopping…"),
                                "at {width}"
                            );
                        }
                    }
                }
            }
        }

        /// Every row of the screen as text, a wide character once, trailing blanks cut.
        fn rows_of(terminal: &Terminal<TestBackend>) -> Vec<String> {
            let area = terminal.backend().buffer().area;
            (0..area.height)
                .map(|y| buffer_row(terminal, y, area.width).trim_end().to_string())
                .collect()
        }

        /// A screen of `height` rows, all blank but the `(row, column, text)` of `placed`.
        fn blank_but(height: usize, placed: &[(usize, usize, &str)]) -> Vec<String> {
            let mut rows = vec![String::new(); height];
            for &(row, column, text) in placed {
                rows[row] = format!("{}{text}", " ".repeat(column));
            }
            rows
        }

        fn enlarge_text(rows: &[String]) -> String {
            rows.join("\n")
        }

        #[test]
        fn minimum_is_30_by_6() {
            assert_eq!((MIN_WIDTH, MIN_HEIGHT), (30, 6));
            assert!(!below_minimum(Rect::new(0, 0, 30, 6)));
            assert!(below_minimum(Rect::new(0, 0, 29, 6)));
            assert!(below_minimum(Rect::new(0, 0, 30, 5)));
            assert!(below_minimum(Rect::new(0, 0, 0, 0)));
            assert!(!below_minimum(Rect::new(0, 0, 200, 60)));
        }

        #[test]
        fn message_at_29_by_24_and_30_by_5() {
            let mut app = app_with_session(
                &session_of(
                    "design-rev12",
                    SessionStatus::Working,
                    crate::sessions::ToolId::ClaudeCode,
                    Place::ProjectDir,
                ),
                false,
            );
            app.notices = vec![Notice {
                kind: NoticeKind::MissingTools,
                lines: vec!["Something is missing".to_string()],
                dismiss: Dismiss::Never,
            }];
            let terminal = draw(&app, 29, 24);
            assert_eq!(
                rows_of(&terminal),
                blank_but(
                    24,
                    &[
                        (10, 0, "Window too small. Enlarge it"),
                        (11, 0, "to at least 30×6 (now 29×24)."),
                        (12, 6, "Press q to quit."),
                    ]
                )
            );
            let terminal = draw(&app, 30, 5);
            assert_eq!(
                rows_of(&terminal),
                blank_but(
                    5,
                    &[
                        (1, 1, "Window too small. Enlarge it"),
                        (2, 1, "to at least 30×6 (now 30×5)."),
                        (3, 7, "Press q to quit."),
                    ]
                )
            );
            for (width, height) in [(29, 24), (30, 5)] {
                let text = enlarge_text(&rows_of(&draw(&app, width, height)));
                for shown in ["design-rev12", "Working", "missing", "Help", "Quit"] {
                    assert!(!text.contains(shown), "{shown} at {width}x{height}");
                }
            }
        }

        #[test]
        fn message_names_the_quit_key_in_force() {
            let x = Key::parse("x").unwrap();
            let f10 = Key::parse("F10").unwrap();
            for (key, named) in [(None, "q"), (Some(x), "x"), (Some(f10), "F10")] {
                let mut app = App::default();
                if let Some(key) = key {
                    app.settings.key_bindings = app.settings.key_bindings.with(Action::Quit, key);
                }
                let text = enlarge_text(&rows_of(&draw(&app, 80, 3)));
                assert_eq!(
                    text.trim(),
                    format!(
                        "Window too small. Enlarge it to at least 30×6 (now 80×3). Press {named} to quit."
                    ),
                    "{named}"
                );
            }
        }

        #[test]
        fn message_replaces_the_empty_state_hint() {
            let text = enlarge_text(&rows_of(&draw(&App::default(), 20, 10)));
            assert!(text.contains("Window too"), "{text}");
            assert!(!text.contains("Add a project to begin"), "{text}");
            assert!(!text.contains("Add"), "{text}");
        }

        #[test]
        fn message_is_clipped_down_to_zero() {
            let app = App::default();
            assert_eq!(
                rows_of(&draw(&app, 10, 2)),
                blank_but(2, &[(0, 0, "Window too"), (1, 2, "small.")])
            );
            assert_eq!(rows_of(&draw(&app, 1, 1)), ["W"]);
            for (width, height) in [(1, 0), (0, 1), (0, 0), (10, 0), (0, 10)] {
                let terminal = draw(&app, width, height);
                assert_eq!(
                    terminal.backend().buffer().area,
                    Rect::new(0, 0, width, height)
                );
            }
        }

        #[test]
        fn message_paints_base_only() {
            use crate::ui::theme::{ColorDepth, ResolvedPalette, Theme, paint};
            let mut app = app_with_session(
                &session_of(
                    "one",
                    SessionStatus::Working,
                    crate::sessions::ToolId::ClaudeCode,
                    Place::ProjectDir,
                ),
                false,
            );
            let palette = Theme::Dark.palette();
            let mut terminal = Terminal::new(TestBackend::new(29, 6)).unwrap();
            let mut plan = None;
            terminal
                .draw(|frame| {
                    let drawn = render_content(frame, &mut app, &services());
                    let area = frame.area();
                    paint(
                        frame.buffer_mut(),
                        area,
                        &drawn,
                        &ResolvedPalette::new(Theme::Dark, ColorDepth::Mono),
                    );
                    plan = Some(drawn);
                })
                .unwrap();
            let plan = plan.unwrap();
            assert_eq!(plan.selected_row, None);
            assert_eq!(plan.notice_rows, 0..0);
            assert_eq!(plan.summary_row, None);
            let buffer = terminal.backend().buffer();
            for y in 0..6 {
                for x in 0..29 {
                    let cell = &buffer[(x, y)];
                    assert_eq!(
                        (cell.fg, cell.bg),
                        (palette.base.fg, palette.base.bg),
                        "({x}, {y})"
                    );
                }
            }
        }

        #[test]
        fn other_modes_keep_their_layout_below_the_minimum() {
            let mut stop = app_with_projects(&[("/a/p1", true, false)], 0);
            stop.sessions = sessions(&[(1, 1, "one", SessionStatus::Working)]);
            stop.selected = Some(Selected::Session(SessionId(1)));
            stop.mode = Mode::ConfirmStop(SessionId(1));
            let modes = [
                (
                    "input",
                    with_input(api_app(), add_prompt("/work", Vec::new())),
                ),
                ("new session", form_app(false)),
                (
                    "quick prompt",
                    quick_prompt_app(SessionStatus::Waiting, "go on"),
                ),
                ("confirm stop", stop),
                (
                    "confirm delete",
                    delete_app(
                        SessionStatus::Working,
                        DeleteDecision::Dirty {
                            id: SessionId(1),
                            changed: 2,
                            unmerged: 1,
                        },
                    ),
                ),
                ("settings", settings_app(SettingsItem::Bell)),
                (
                    "key bindings",
                    bindings_app(BindingsRow::Action(Action::Quit), false),
                ),
                ("help", help_app()),
                ("final output", output_app(rows(&["one", "two"]))),
            ];
            for (name, app) in modes {
                let text = enlarge_text(&rows_of(&draw(&app, 20, 5)));
                assert!(!text.contains("Window too"), "{name}: {text}");
                assert!(!text.contains("Enlarge"), "{name}: {text}");
                assert!(!text.trim().is_empty(), "{name} draws its own content");
            }
        }

        /// One project with `count` sessions named `n01`, `n02`, ... all `Working`, session
        /// `selected` selected.
        fn app_with_many_sessions(count: u64, selected: u64) -> App {
            let mut app = app_with_projects(&[("/a/p1", true, false)], 0);
            let names: Vec<String> = (1..=count).map(|id| format!("n{id:02}")).collect();
            let rows: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(index, name)| (index as u64 + 1, 1, name.as_str(), SessionStatus::Working))
                .collect();
            app.sessions = sessions(&rows);
            select_session(&mut app, selected);
            app
        }

        fn notice_of(lines: &[&str]) -> Notice {
            Notice {
                kind: NoticeKind::MissingTools,
                lines: lines.iter().map(|line| (*line).to_string()).collect(),
                dismiss: Dismiss::Never,
            }
        }

        #[test]
        fn selected_row_stays_on_screen_at_heights_24_12_8_6() {
            for height in [24, 12, 8, 6] {
                for selected in [1, 6, 12] {
                    let app = app_with_many_sessions(12, selected);
                    let rows = rows_of(&draw(&app, 80, height));
                    let name = format!("n{selected:02}");
                    let list = &rows[..usize::from(height) - 1];
                    let marked: Vec<_> = list.iter().filter(|row| row.starts_with("> ")).collect();
                    assert_eq!(marked.len(), 1, "{name} at {height}: {rows:#?}");
                    assert!(marked[0].contains(&name), "{name} at {height}: {rows:#?}");
                    assert!(
                        !rows[usize::from(height) - 1].is_empty(),
                        "the key summary is on the last row at {height}"
                    );
                }
            }
        }

        #[test]
        fn preview_is_cut_before_rows_are_hidden() {
            // A header and three sessions use 4 rows of the list; the preview takes what is left.
            let mut app = app_with_many_sessions(3, 1);
            with_preview(&mut app, 1, &["l1", "l2", "l3", "l4"], None);
            for (height, shown) in [(10_u16, 4_usize), (8, 3), (7, 2), (6, 1)] {
                let rows = rows_of(&draw(&app, 80, height));
                for name in ["n01", "n02", "n03"] {
                    assert!(
                        rows.iter().any(|row| row.contains(name)),
                        "{name} at {height}: {rows:#?}"
                    );
                }
                let previews: Vec<_> = rows
                    .iter()
                    .filter(|row| row.trim_start().starts_with('l'))
                    .map(|row| row.trim())
                    .collect();
                assert_eq!(
                    previews,
                    ["l1", "l2", "l3", "l4"][..shown],
                    "preview lines at {height}: {rows:#?}"
                );
            }
        }

        #[test]
        fn notices_leave_one_list_row_and_the_summary_at_6_rows() {
            let mut app = app_with_many_sessions(12, 7);
            app.notices.push(notice_of(&[
                "note 1", "note 2", "note 3", "note 4", "note 5",
            ]));
            let rows = rows_of(&draw(&app, 80, 6));
            assert!(
                rows[0].starts_with("> ") && rows[0].contains("n07"),
                "{rows:#?}"
            );
            assert_eq!(rows[1..5], ["note 1", "note 2", "note 3", "note 4"]);
            let summary = rows_of(&draw(&app_with_many_sessions(12, 7), 80, 24))
                .pop()
                .unwrap();
            assert_eq!(rows[5], summary);
            // The notices are kept: with room they all show.
            let rows = rows_of(&draw(&app, 80, 24));
            assert!(rows.iter().any(|row| row == "note 5"), "{rows:#?}");
        }

        #[test]
        fn key_summary_is_clipped_not_wrapped() {
            let app = app_with_many_sessions(12, 1);
            let wide = rows_of(&draw(&app, 80, 6)).pop().unwrap();
            assert!(cells(&wide) > 30, "the summary needs more than 30 columns");
            let rows = rows_of(&draw(&app, 30, 6));
            assert!(
                rows[5].starts_with(wide.get(..29).unwrap_or(&wide)),
                "{rows:#?}"
            );
            assert!(cells(&rows[5]) <= 30);
            assert!(
                rows[..5]
                    .iter()
                    .all(|row| !row.contains(&wide[wide.len() - 6..])),
                "the rest of the summary is not wrapped to another row: {rows:#?}"
            );
        }
    }

    // ---- diagnostics view (spec 015) ----

    use crate::diagnostics::{
        DetectionMode, DiagnosticsReport, FileLocations, HostAvailability, HostEntry,
        MouseReporting, SessionCount, ThemeSignal, ToolEntry, ToolState, shipped_terminal_facts,
    };
    use ratatui::crossterm::event::KeyEvent;
    use std::path::PathBuf;

    const DIAGNOSTICS_SUMMARY: &str = "↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back";

    fn report_with(state_dir: &str) -> DiagnosticsReport {
        DiagnosticsReport {
            tools: vec![
                ToolEntry {
                    display_name: "Claude Code",
                    presence: ToolState::Installed(PathBuf::from("/home/dev/.local/bin/claude")),
                    detection: DetectionMode::Full,
                },
                ToolEntry {
                    display_name: "Antigravity",
                    presence: ToolState::Missing { command: "agy" },
                    detection: DetectionMode::Full,
                },
            ],
            host: HostEntry {
                availability: HostAvailability::Available(PathBuf::from("/usr/bin/tmux")),
                count: SessionCount::Sessions(2),
            },
            terminal: shipped_terminal_facts(MouseReporting::Off, ThemeSignal::None),
            files: FileLocations {
                state: PathBuf::from(format!("{state_dir}/state.json")),
                activity_log: PathBuf::from(format!("{state_dir}/activity.log")),
                worktrees: PathBuf::from(state_dir).with_file_name("worktrees"),
            },
        }
    }

    fn diagnostics_app(report: DiagnosticsReport) -> App {
        let mut app =
            app_with_projects(&[("/work/api", true, false), ("/work/web", true, true)], 1);
        app.mode = Mode::Diagnostics(DiagnosticsView {
            report,
            scroll: 0,
            page: 1,
        });
        app
    }

    fn view_of(app: &App) -> &DiagnosticsView {
        match &app.mode {
            Mode::Diagnostics(view) => view,
            other => panic!("not in the diagnostics view: {other:?}"),
        }
    }

    /// Draws `app` in place, so the clamped scroll and the page stay in it, and returns the rows
    /// without trailing spaces.
    fn shown(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                render_content(frame, app, &services());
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

    fn press(app: &mut App, code: KeyCode) {
        app.handle_event(
            &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
            &mut services(),
        );
    }

    const STATE_DIR: &str = "/home/dev/.oxherd/state";

    #[test]
    fn diagnostics_snapshot_80x24() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        assert_eq!(
            shown(&mut app, 80, 24),
            [
                "Diagnostics",
                "",
                "Agent tools",
                "  Claude Code: installed at /home/dev/.local/bin/claude",
                "    status detection: full",
                "  Antigravity: missing (agy not found on PATH)",
                "    status detection: full",
                "",
                "Session host",
                "  availability: available at /usr/bin/tmux",
                "  sessions: 2",
                "",
                "Terminal",
                "  color: not checked (oxherd draws with 256 colors)",
                "  mouse reporting: off (keyboard only)",
                "  theme signal: none (using dark)",
                "",
                "Files",
                "  saved state: /home/dev/.oxherd/state/state.json",
                "  activity log: /home/dev/.oxherd/state/activity.log",
                "  worktrees: /home/dev/.oxherd/worktrees",
                "",
                "",
                DIAGNOSTICS_SUMMARY,
            ]
        );
    }

    /// The 27 wrapped lines of the report at 40 columns.
    const WRAPPED_40: [&str; 27] = [
        "Diagnostics",
        "",
        "Agent tools",
        "  Claude Code: installed at",
        "  /home/dev/.local/bin/claude",
        "    status detection: full",
        "  Antigravity: missing (agy not found on",
        "  PATH)",
        "    status detection: full",
        "",
        "Session host",
        "  availability: available at",
        "  /usr/bin/tmux",
        "  sessions: 2",
        "",
        "Terminal",
        "  color: not checked (oxherd draws with",
        "  256 colors)",
        "  mouse reporting: off (keyboard only)",
        "  theme signal: none (using dark)",
        "",
        "Files",
        "  saved state:",
        "  /home/dev/.oxherd/state/state.json",
        "  activity log:",
        "  /home/dev/.oxherd/state/activity.log",
        "  worktrees: /home/dev/.oxherd/worktrees",
    ];

    fn summary_40() -> &'static str {
        // The summary is cut at the width.
        "↑↓ Scroll  PgUp PgDn Page  i Back  Esc B"
    }

    #[test]
    fn diagnostics_snapshot_40x10_first_page() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        let rows = shown(&mut app, 40, 10);
        assert_eq!(rows[..9], WRAPPED_40[..9]);
        assert_eq!(rows[9], summary_40());
        assert_eq!(view_of(&app).page, 9);
    }

    #[test]
    fn diagnostics_snapshot_40x10_after_pgdn() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        shown(&mut app, 40, 10);
        press(&mut app, KeyCode::PageDown);
        let rows = shown(&mut app, 40, 10);
        assert_eq!(view_of(&app).scroll, 9);
        assert_eq!(rows[..9], WRAPPED_40[9..18]);
        assert_eq!(rows[9], summary_40());
    }

    #[test]
    fn diagnostics_snapshot_40x10_clamped_last_page() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        for _ in 0..6 {
            shown(&mut app, 40, 10);
            press(&mut app, KeyCode::PageDown);
        }
        let rows = shown(&mut app, 40, 10);
        // Every line is reachable: the last page ends on the last line.
        assert_eq!(view_of(&app).scroll, 18);
        assert_eq!(rows[..9], WRAPPED_40[18..]);
        // Esc closes the view at this size, with the list back.
        press(&mut app, KeyCode::Esc);
        assert!(matches!(app.mode, Mode::Browse));
        // The list is back, with the same project selected.
        assert!(shown(&mut app, 40, 10)[1].starts_with("> "));
    }

    #[test]
    fn diagnostics_scroll_clamps() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        if let Mode::Diagnostics(view) = &mut app.mode {
            view.scroll = 1000;
        }
        shown(&mut app, 40, 10);
        assert_eq!(view_of(&app).scroll, 18);
        // A report that fits has nothing to scroll.
        if let Mode::Diagnostics(view) = &mut app.mode {
            view.scroll = 1000;
        }
        shown(&mut app, 80, 24);
        assert_eq!(view_of(&app).scroll, 0);
        // The window can be as small as one row.
        shown(&mut app, 40, 2);
        assert_eq!(view_of(&app).page, 1);
    }

    #[test]
    fn diagnostics_resize_rewraps() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        let selected = app.selected.clone();
        shown(&mut app, 40, 10);
        if let Mode::Diagnostics(view) = &mut app.mode {
            view.scroll = 2;
        }
        // Wider: the lines wrap again, and the same index is kept while it is valid.
        let rows = shown(&mut app, 60, 10);
        assert_eq!(view_of(&app).scroll, 2);
        assert_eq!(rows[0], "Agent tools");
        // Wide enough for the whole report: the index no longer exists.
        shown(&mut app, 80, 24);
        assert_eq!(view_of(&app).scroll, 0);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.selected, selected);
    }

    #[test]
    fn a_long_path_wraps_and_is_never_cut() {
        let dir = format!("/home/dev/{}", "deep".repeat(20));
        let mut app = diagnostics_app(report_with(&dir));
        let width = 30;
        // Read the wrapped lines one row at a time, from the top.
        let mut seen = String::new();
        for scroll in 0..60 {
            if let Mode::Diagnostics(view) = &mut app.mode {
                view.scroll = scroll;
            }
            let rows = shown(&mut app, width, 2);
            assert!(rows[0].chars().count() <= usize::from(width), "{}", rows[0]);
            if scroll == view_of(&app).scroll || scroll == 0 {
                seen.push_str(rows[0].trim());
            }
        }
        assert!(seen.contains(&format!("{dir}/state.json")), "{seen}");
        assert!(seen.contains(&format!("{dir}/activity.log")), "{seen}");
        assert!(seen.contains("/worktrees"), "{seen}");
    }

    #[test]
    fn diagnostics_summary_row() {
        let mut app = diagnostics_app(report_with(STATE_DIR));
        assert_eq!(shown(&mut app, 80, 24)[23], DIAGNOSTICS_SUMMARY);
        assert_eq!(shown(&mut app, 80, 12)[11], DIAGNOSTICS_SUMMARY);
        // Not the browse summary, whatever waits.
        assert!(!shown(&mut app, 80, 24)[23].contains("Quit"));
    }

    mod chrome {
        use super::themed::every_screen;
        use super::*;
        use crate::ui::testing::{assert_contrast, draw_painted};
        use crate::ui::theme::{ColorDepth, ResolvedPalette, Role, Theme};
        use ratatui::buffer::Buffer;

        const THEMES: [Theme; 2] = [Theme::Dark, Theme::Light];

        fn text_rows(buffer: &Buffer) -> Vec<String> {
            (0..buffer.area.height)
                .map(|y| {
                    (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect()
                })
                .collect()
        }

        fn painted(app: &App, depth: ColorDepth, width: u16, height: u16) -> Buffer {
            draw_painted(app, &services(), Theme::Dark, depth, width, height).0
        }

        fn framed(app: &App, width: u16, height: u16) -> Vec<String> {
            text_rows(&painted(app, ColorDepth::Rgb, width, height))
        }

        fn color(role: Role) -> ratatui::style::Color {
            ResolvedPalette::new(Theme::Dark, ColorDepth::Rgb).color(role)
        }

        fn working_and_waiting() -> App {
            app_with_statuses(&[
                SessionStatus::Working,
                SessionStatus::Working,
                SessionStatus::Working,
                SessionStatus::Waiting,
            ])
        }

        /// The box of the modal: the corner `╭` below the pane's top edge, and its extent.
        fn modal_rect(rows: &[String]) -> Rect {
            let chars = |row: &String| row.chars().collect::<Vec<_>>();
            let (top, left) = rows
                .iter()
                .enumerate()
                .skip(2)
                .find_map(|(y, row)| chars(row).iter().position(|c| *c == '╭').map(|x| (y, x)))
                .expect("a modal corner");
            let top_row = chars(&rows[top]);
            let right = top_row[left..]
                .iter()
                .position(|c| *c == '╮')
                .map(|x| left + x)
                .expect("the right corner");
            let bottom = (top + 1..rows.len())
                .find(|y| chars(&rows[*y]).get(left) == Some(&'╰'))
                .expect("the bottom corner");
            let to = |value: usize| u16::try_from(value).unwrap();
            Rect::new(
                to(left),
                to(top),
                to(right - left + 1),
                to(bottom - top + 1),
            )
        }

        fn inner_lines(rows: &[String], rect: Rect) -> Vec<String> {
            (rect.y + 1..rect.y + rect.height - 1)
                .map(|y| {
                    rows[usize::from(y)]
                        .chars()
                        .skip(usize::from(rect.x) + 1)
                        .take(usize::from(rect.width) - 2)
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .collect()
        }

        #[test]
        fn us2_1_header_has_the_wordmark_chips_and_version_and_no_pill() {
            let rows = framed(&working_and_waiting(), 80, 24);
            assert!(
                rows[0].starts_with(" oxherd  ● 3 working  ◆ 1 waiting"),
                "{:?}",
                rows[0]
            );
            assert!(
                rows[0]
                    .trim_end()
                    .ends_with(concat!("v", env!("CARGO_PKG_VERSION")))
            );
            for absent in ["starting", "idle", "exited", "BROWSE"] {
                assert!(!rows[0].contains(absent), "{absent} in {:?}", rows[0]);
            }
        }

        #[test]
        fn h2_wordmark_and_version_stay_at_60_columns_and_chips_give_way() {
            let app = app_with_statuses(&[
                SessionStatus::Starting,
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
                SessionStatus::Exited,
            ]);
            let rows = framed(&app, 60, 12);
            assert!(rows[0].starts_with(" oxherd"));
            assert!(
                rows[0]
                    .trim_end()
                    .ends_with(concat!("v", env!("CARGO_PKG_VERSION")))
            );
            // No chip is cut: a chip is whole or absent.
            for chip in [
                "◌ 1 starting",
                "● 1 working",
                "◆ 1 waiting",
                "◇ 1 idle",
                "○ 1 exited",
            ] {
                let word = chip.split(' ').nth(2).unwrap();
                assert_eq!(rows[0].contains(word), rows[0].contains(chip), "{chip}");
            }
        }

        #[test]
        fn us2_2_the_list_sits_in_a_rounded_border_and_the_footer_starts_with_the_pill() {
            let rows = framed(&working_and_waiting(), 80, 24);
            assert!(rows[1].starts_with("╭ Sessions "));
            assert!(rows[1].ends_with('╮'));
            assert!(rows[22].starts_with('╰') && rows[22].ends_with('╯'));
            assert!(rows[2].starts_with("│▌"), "{:?}", rows[2]);
            assert!(rows[23].starts_with(" BROWSE  ? Help"));
        }

        #[test]
        fn the_pill_is_background_on_accent_bold() {
            let buffer = painted(&working_and_waiting(), ColorDepth::Rgb, 80, 24);
            for x in 0..8 {
                let cell = &buffer[(x, 23)];
                assert_eq!(cell.fg, color(Role::Background), "{x}");
                assert_eq!(cell.bg, color(Role::Accent), "{x}");
            }
        }

        #[test]
        fn the_edge_and_the_selected_row_surface() {
            let buffer = painted(&working_and_waiting(), ColorDepth::Rgb, 80, 24);
            assert_eq!(buffer[(1, 2)].symbol(), "▌");
            assert_eq!(buffer[(1, 2)].fg, color(Role::Accent));
            assert_eq!(buffer[(5, 2)].bg, color(Role::Surface));
            assert_eq!(buffer[(5, 3)].bg, color(Role::Background));
            // The border keeps the background.
            assert_eq!(buffer[(0, 2)].bg, color(Role::Background));
        }

        #[test]
        fn us2_3_the_delete_confirmation_is_centered_with_a_danger_border_over_a_muted_list() {
            let mut app = working_and_waiting();
            app.mode = Mode::ConfirmDelete(DeleteDecision::Plain { id: SessionId(1) });
            let buffer = painted(&app, ColorDepth::Rgb, 80, 24);
            let rows = text_rows(&buffer);
            let rect = modal_rect(&rows);
            assert_eq!(rect.x, 4);
            assert_eq!(rect.width, 72);
            assert_eq!(rect.x * 2 + rect.width, 80);
            assert_eq!(buffer[(rect.x, rect.y)].fg, color(Role::Danger));
            assert_eq!(
                buffer[(rect.x, rect.y + rect.height - 1)].fg,
                color(Role::Danger)
            );
            let expected =
                wrapped_delete_lines(&app, &DeleteDecision::Plain { id: SessionId(1) }, 70);
            assert_eq!(inner_lines(&rows, rect)[..expected.len()], expected[..]);
            // The list behind is muted: the sessions' status cells are not in their roles.
            assert_eq!(buffer[(8, 3)].fg, color(Role::Muted));
            assert_eq!(buffer[(8, 3)].bg, color(Role::Background));
        }

        /// The lines a short modal holds, from the builders the compact layout draws.
        fn expected_short(app: &App, width: u16) -> Option<Vec<String>> {
            Some(match &app.mode {
                Mode::ConfirmRemove(id) => wrapped_confirm_lines(app, *id, width),
                Mode::ConfirmStop(id) => wrapped_stop_lines(app, *id, width),
                Mode::ConfirmDelete(decision) => wrapped_delete_lines(app, decision, width),
                Mode::ConfirmStopUnassigned(handle) => {
                    wrapped_unassigned_lines(app, handle, Question::Stop, width)
                }
                Mode::CreateFailed(failure) => failure
                    .lines()
                    .iter()
                    .flat_map(|line| wrap(line, usize::from(width)))
                    .collect(),
                Mode::NewSession(form) => form_block(app, form, width).0,
                Mode::Input(prompt) => wrapped_error_lines(prompt, width),
                _ => return None,
            })
        }

        #[test]
        fn us2_4_every_modal_is_a_centered_rounded_box_with_todays_lines() {
            let mut seen = 0;
            for (name, app) in every_screen() {
                if app.mode == Mode::Browse {
                    continue;
                }
                let rows = framed(&app, 80, 24);
                let rect = modal_rect(&rows);
                assert!(rect.x >= 2 && rect.x + rect.width <= 78, "{name}: {rect:?}");
                assert!(
                    rect.y >= 2 && rect.y + rect.height <= 23,
                    "{name}: {rect:?}"
                );
                if let Some(expected) = expected_short(&app, rect.width - 2) {
                    let inner = inner_lines(&rows, rect);
                    let trimmed: Vec<String> = expected
                        .iter()
                        .map(|line| line.trim_end().to_string())
                        .collect();
                    assert_eq!(inner[..trimmed.len()], trimmed[..], "{name}");
                    assert_eq!(rect.x * 2 + rect.width, 80, "{name}: centered");
                    assert!(rect.width <= 72, "{name}");
                }
                seen += 1;
            }
            assert!(seen >= 10, "{seen} modals checked");
        }

        #[test]
        fn long_modals_fill_the_body_minus_a_margin() {
            let diagnostics = super::diagnostics_app(super::report_with("/s"));
            for (name, app, title) in [
                ("help", help_app(), "╭ Help "),
                ("settings", settings_app(SettingsItem::Bell), "╭ Settings "),
                ("diagnostics", diagnostics, "╭ Diagnostics "),
                ("output", output_app(rows(&["one"])), "╭ Final output "),
            ] {
                let rows = framed(&app, 80, 24);
                let rect = modal_rect(&rows);
                // The body is rows 1..23; the modal keeps 2 columns and 1 row of margin.
                assert_eq!(rect, Rect::new(2, 2, 76, 20), "{name}");
                assert!(rows[2].contains(title), "{name}: {:?}", rows[2]);
            }
        }

        #[test]
        fn confirmations_of_stop_and_delete_use_the_danger_border_and_others_the_focused_one() {
            for (name, app) in every_screen() {
                let danger = matches!(
                    app.mode,
                    Mode::ConfirmRemove(_)
                        | Mode::ConfirmStop(_)
                        | Mode::ConfirmDelete(_)
                        | Mode::ConfirmStopUnassigned(_)
                        | Mode::ConfirmDeleteUnassigned(_)
                );
                if app.mode == Mode::Browse || matches!(app.mode, Mode::QuickPrompt(_)) {
                    continue;
                }
                let buffer = painted(&app, ColorDepth::Rgb, 80, 24);
                let rect = modal_rect(&text_rows(&buffer));
                let expected = if danger {
                    color(Role::Danger)
                } else {
                    color(Role::FocusedBorder)
                };
                assert_eq!(
                    buffer[(rect.x, rect.y + rect.height - 1)].fg,
                    expected,
                    "{name}"
                );
            }
        }

        #[test]
        fn us2_5_toasts_have_level_icons_in_their_roles() {
            let mut app = working_and_waiting();
            app.notices = vec![
                Notice {
                    kind: NoticeKind::Session,
                    lines: vec!["Gone".to_string()],
                    dismiss: Dismiss::OnNextNonQuitKey,
                },
                Notice {
                    kind: NoticeKind::HostLost,
                    lines: vec![
                        "The session host is gone, so no agent can be reached from here"
                            .to_string(),
                        "detail".to_string(),
                    ],
                    dismiss: Dismiss::Never,
                },
                Notice {
                    kind: NoticeKind::MissingTools,
                    lines: vec!["A tool is missing".to_string()],
                    dismiss: Dismiss::Never,
                },
            ];
            let buffer = painted(&app, ColorDepth::Rgb, 40, 24);
            let rows = text_rows(&buffer);
            // Kind order: HostLost, Session, MissingTools; the footer is last.
            let toast = &rows[18..23];
            assert!(
                toast[0].starts_with("✖ The session host is gone, so no agent"),
                "{toast:?}"
            );
            assert!(
                toast[1].starts_with("  can be reached from here"),
                "{toast:?}"
            );
            assert!(toast[2].starts_with("  detail"));
            assert!(toast[3].starts_with("ℹ Gone"));
            assert!(toast[4].starts_with("⚠ A tool is missing"));
            assert_eq!(buffer[(0, 18)].fg, color(Role::Danger));
            assert_eq!(buffer[(0, 21)].fg, color(Role::Info));
            assert_eq!(buffer[(0, 22)].fg, color(Role::Warning));
            assert_eq!(buffer[(5, 18)].bg, color(Role::Surface));
        }

        #[test]
        fn toasts_never_take_the_last_content_row_of_the_pane() {
            let mut app = working_and_waiting();
            app.notices = vec![Notice {
                kind: NoticeKind::Session,
                lines: (0..30).map(|n| format!("line {n}")).collect(),
                dismiss: Dismiss::Never,
            }];
            let rows = framed(&app, 60, 12);
            // 12 rows: header, pane of 3 rows (border, one content row, border), 7 toasts, footer.
            assert!(rows[1].starts_with('╭'));
            assert!(rows[2].starts_with("│▌"), "{:?}", rows[2]);
            assert!(rows[3].starts_with('╰'));
            assert!(rows[4].starts_with("ℹ line 0"));
            assert!(rows[11].starts_with(" BROWSE "));
        }

        #[test]
        fn us2_6_below_60x12_there_is_no_header_border_or_edge_but_the_pill_stays() {
            for (width, height) in [(59, 20), (80, 11), (30, 6), (59, 11)] {
                let rows = framed(&working_and_waiting(), width, height);
                assert!(
                    !rows
                        .iter()
                        .any(|row| row.contains('╭') || row.contains("oxherd")),
                    "{width}x{height}"
                );
                assert!(
                    rows[0].starts_with("> ▾"),
                    "{width}x{height}: {:?}",
                    rows[0]
                );
                assert!(
                    rows[usize::from(height) - 1].starts_with(" BROWSE "),
                    "{width}x{height}: {:?}",
                    rows[usize::from(height) - 1]
                );
            }
        }

        #[test]
        fn us2_7_below_30x6_in_browse_only_the_enlarge_message_shows() {
            for (width, height) in [(29, 10), (40, 5)] {
                let rows = framed(&working_and_waiting(), width, height);
                assert!(
                    rows.iter()
                        .any(|row| row.contains("Window too small") || row.contains("too")),
                    "{rows:?}"
                );
                assert!(
                    !rows
                        .iter()
                        .any(|row| row.contains("BROWSE") || row.contains('╭'))
                );
            }
        }

        #[test]
        fn quick_prompt_is_a_rounded_modal_with_its_own_title() {
            let app = quick_prompt_app(SessionStatus::Waiting, "go on");
            let rows = framed(&app, 80, 24);
            let rect = modal_rect(&rows);
            assert!(rows[usize::from(rect.y)].contains("Prompt to \"fix-login\""));
            assert!(
                inner_lines(&rows, rect)
                    .iter()
                    .any(|line| line.contains("go on"))
            );
        }

        #[test]
        fn the_empty_list_shows_its_hint_inside_the_pane() {
            let rows = framed(&App::default(), 80, 24);
            assert!(rows[1].starts_with("╭ Sessions"));
            assert!(
                rows.iter()
                    .any(|row| row.contains("Add a project to begin"))
            );
        }

        #[test]
        fn rows_in_the_pane_are_todays_rows_at_the_inner_width() {
            let app = working_and_waiting();
            for (width, height) in [(60, 12), (80, 24), (99, 30)] {
                let rows = framed(&app, width, height);
                let expected = {
                    let terminal = draw_content(&app, width - 2, 8);
                    text_rows(terminal.backend().buffer())
                };
                for (y, want) in expected.iter().take(5).enumerate() {
                    let got: String = rows[y + 2]
                        .chars()
                        .skip(1)
                        .take(usize::from(width) - 2)
                        .collect();
                    // Only the marker column differs: `>` becomes the edge.
                    assert_eq!(
                        got.chars().skip(1).collect::<String>(),
                        want.chars().skip(1).collect::<String>(),
                        "{width}x{height} row {y}"
                    );
                }
            }
        }

        fn draw_content(app: &App, width: u16, height: u16) -> Terminal<TestBackend> {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut app = app.clone();
            terminal
                .draw(|frame| {
                    let _ = render_content(frame, &mut app, &services());
                })
                .unwrap();
            terminal
        }

        #[test]
        fn every_painted_cell_meets_contrast_in_both_themes_and_depths() {
            for theme in THEMES {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    for (name, app) in every_screen() {
                        for (width, height) in
                            [(60, 12), (61, 13), (80, 24), (99, 30), (100, 12), (200, 60)]
                        {
                            let (buffer, _) =
                                draw_painted(&app, &services(), theme, depth, width, height);
                            let area = Rect::new(0, 0, width, height);
                            let failures = crate::ui::testing::contrast_failures(&buffer, area);
                            assert!(
                                failures.is_empty(),
                                "{name} {theme:?} {depth:?} {width}x{height}: {:?}",
                                &failures[..failures.len().min(3)]
                            );
                            let _ = assert_contrast;
                        }
                    }
                }
            }
        }

        #[test]
        fn the_text_of_a_framed_draw_has_no_cell_outside_the_buffer_for_any_size() {
            for (name, app) in every_screen() {
                for width in (30..=140).step_by(7) {
                    for height in (6..=40).step_by(5) {
                        let _ = draw_painted(
                            &app,
                            &services(),
                            Theme::Dark,
                            ColorDepth::Rgb,
                            width,
                            height,
                        );
                        let _ = name;
                    }
                }
            }
        }

        #[test]
        fn mono_draws_only_the_four_gray_pairs_and_no_modifier() {
            for theme in THEMES {
                let pairs = theme.palette().pairs();
                for (name, app) in every_screen() {
                    for (width, height) in [(80, 24), (120, 30)] {
                        let (buffer, _) =
                            draw_painted(&app, &services(), theme, ColorDepth::Mono, width, height);
                        for cell in buffer.content() {
                            assert!(
                                pairs
                                    .iter()
                                    .any(|pair| (cell.fg, cell.bg) == (pair.fg, pair.bg)),
                                "{name} {theme:?}"
                            );
                            assert!(cell.modifier.is_empty(), "{name}");
                        }
                    }
                }
            }
        }
    }

    /// The two-pane tier (020 contracts/two-pane.md §8).
    mod two_pane {
        use super::*;
        use crate::process::RecordingSignals;
        use crate::projects::probe::fake::ScriptedProbe;
        use crate::session_host::fake::ScriptedHost;
        use crate::ui::testing::{
            FakeTimer, MemorySink, assert_contrast, draw_painted, services_full,
        };
        use crate::ui::theme::{ColorDepth, Theme};
        use ratatui::buffer::Buffer;

        fn rows_of(buffer: &Buffer) -> Vec<String> {
            (0..buffer.area.height)
                .map(|y| {
                    (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect()
                })
                .collect()
        }

        fn timed(timer: &FakeTimer) -> Services {
            services_full(
                MemorySink::default(),
                ScriptedProbe::ok("/work/api"),
                ScriptedHost::new(),
                RecordingSignals::new(),
                timer.clone(),
            )
        }

        fn rows(app: &App, services: &Services, depth: ColorDepth, w: u16, h: u16) -> Vec<String> {
            let mut app = app.clone();
            app.depth = depth;
            rows_of(&draw_painted(&app, services, Theme::Dark, depth, w, h).0)
        }

        fn three_cards() -> App {
            let mut app = app_with_statuses(&[
                SessionStatus::Working,
                SessionStatus::Waiting,
                SessionStatus::Idle,
            ]);
            app.selected = Some(Selected::Session(SessionId(1)));
            app
        }

        #[test]
        fn us3_1_two_panes_with_three_cards_of_two_rows_at_120x30() {
            let app = three_cards();
            let text = rows(&app, &services(), ColorDepth::Rgb, 120, 30);
            assert!(text[1].starts_with("╭ Projects "), "{text:#?}");
            assert!(text[1].contains("╭ Sessions · p1 "), "{text:#?}");
            let cards: Vec<_> = text
                .iter()
                .filter(|row| {
                    ["● Working", "◆ Waiting", "○ Idle", "◇ Idle"]
                        .iter()
                        .any(|label| row.contains(label))
                })
                .collect();
            assert_eq!(cards.len(), 3, "{text:#?}");
            // Row 2 of each card names the tool.
            let tools = text
                .iter()
                .filter(|row| row.contains("Claude Code"))
                .count();
            assert_eq!(tools, 3, "{text:#?}");
            // The sidebar holds the project row with the selection edge.
            assert!(text[2].starts_with("│▌"), "{text:#?}");
        }

        #[test]
        fn us3_2_one_pane_at_99_columns() {
            let app = three_cards();
            let text = rows(&app, &services(), ColorDepth::Rgb, 99, 30);
            assert!(
                text.iter().all(|row| !row.contains("╭ Projects")),
                "{text:#?}"
            );
            let wide = rows(&app, &services(), ColorDepth::Rgb, 100, 30);
            assert!(wide[1].contains("╭ Projects"), "{wide:#?}");
        }

        fn starting() -> App {
            let mut app = app_with_statuses(&[SessionStatus::Starting]);
            app.selected = Some(Selected::Session(SessionId(1)));
            app
        }

        fn spinner_glyph(text: &[String]) -> char {
            let row = text
                .iter()
                .find(|row| row.contains("Starting  s"))
                .unwrap_or_else(|| panic!("no Starting card in {text:#?}"));
            let at = row.find(" Starting").unwrap();
            row[..at].chars().last().unwrap()
        }

        #[test]
        fn us3_5_and_sc_006_the_spinner_follows_the_clock_every_100_ms() {
            let timer = FakeTimer::default();
            let services = timed(&timer);
            let mut seen = Vec::new();
            for step in 0..10_u64 {
                let text = rows(&starting(), &services, ColorDepth::Rgb, 120, 30);
                let glyph = spinner_glyph(&text);
                assert_eq!(glyph, SPINNER[step as usize], "step {step}");
                seen.push(glyph);
                timer.advance(Duration::from_millis(100));
            }
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), 10);
            // After ten frames it wraps.
            let text = rows(&starting(), &services, ColorDepth::Rgb, 120, 30);
            assert_eq!(spinner_glyph(&text), SPINNER[0]);
            // A frame with an earlier clock draws an earlier frame and does not fail.
            let earlier = timed(&FakeTimer::default());
            let text = rows(&starting(), &earlier, ColorDepth::Rgb, 120, 30);
            assert_eq!(spinner_glyph(&text), SPINNER[0]);
        }

        #[test]
        fn us3_6_animation_off_and_mono_show_the_dot() {
            let timer = FakeTimer::default();
            timer.advance(Duration::from_millis(300));
            let services = timed(&timer);
            let mut off = starting();
            off.settings.animation = false;
            assert_eq!(
                spinner_glyph(&rows(&off, &services, ColorDepth::Rgb, 120, 30)),
                '◌'
            );
            assert_eq!(
                spinner_glyph(&rows(&starting(), &services, ColorDepth::Mono, 120, 30)),
                '◌'
            );
            assert_eq!(
                spinner_glyph(&rows(&starting(), &services, ColorDepth::Rgb, 120, 30)),
                SPINNER[3]
            );
            // The header chip and the Projects counts keep `◌` whatever the frame.
            let text = rows(&starting(), &services, ColorDepth::Rgb, 120, 30);
            assert!(text[0].contains("◌ 1 starting"), "{text:#?}");
            assert!(text[2].contains("◌1"), "{text:#?}");
        }

        #[test]
        fn us3_7_a_folded_project_says_so_and_names_the_fold_key() {
            let mut app = app_with_projects(&[("/a/p1", true, true)], 0);
            app.sessions = sessions(&[(1, 1, "s", SessionStatus::Working)]);
            let text = rows(&app, &services(), ColorDepth::Rgb, 120, 30);
            assert!(
                text.iter()
                    .any(|row| row.contains("Folded. Press f to unfold.")),
                "{text:#?}"
            );
            assert!(
                text.iter().all(|row| !row.contains("● Working")),
                "{text:#?}"
            );
        }

        #[test]
        fn a_project_with_no_sessions_shows_the_hint() {
            let app = app_with_projects(&[("/a/p1", true, false)], 0);
            let text = rows(&app, &services(), ColorDepth::Rgb, 120, 30);
            assert!(
                text.iter()
                    .any(|row| row.contains("no sessions · n New session")),
                "{text:#?}"
            );
        }

        #[test]
        fn crossing_100_columns_keeps_the_selection_visible() {
            let mut statuses = vec![SessionStatus::Idle; 30];
            statuses[24] = SessionStatus::Working;
            let mut app = app_with_statuses(&statuses);
            app.selected = Some(Selected::Session(SessionId(25)));
            for width in [99_u16, 100, 140, 99] {
                let text = rows(&app, &services(), ColorDepth::Rgb, width, 14);
                assert!(
                    text.iter()
                        .any(|row| row.contains("● Working") || row.contains("Working  s")),
                    "width {width}: {text:#?}"
                );
            }
        }

        #[test]
        fn the_sidebar_narrows_and_every_row_fits_for_any_width() {
            let app = three_cards();
            for width in 100..=200_u16 {
                let text = rows(&app, &services(), ColorDepth::Rgb, width, 20);
                for row in &text {
                    assert_eq!(row.chars().count(), usize::from(width), "{width}");
                }
                // The sidebar is 24 to 40 columns: the first border closes there.
                let first = text[1].chars().position(|c| c == '╮').unwrap();
                assert!((23..=39).contains(&first), "width {width}: {first}");
            }
        }

        #[test]
        fn contrast_holds_over_the_two_pane_tier() {
            for theme in [Theme::Dark, Theme::Light] {
                for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                    for app in [three_cards(), starting()] {
                        let (buffer, _) = draw_painted(&app, &services(), theme, depth, 140, 30);
                        assert_contrast(&buffer, buffer.area);
                    }
                }
            }
        }
    }

    // ---- the Main row in Compact and Framed (feature 023, contracts/main-screen.md §1) ----

    mod main_row {
        use super::*;
        use crate::main_session::MainSession;
        use crate::sessions::ToolId;

        fn main_app(status: SessionStatus, projects: &[(&str, bool, bool)]) -> App {
            let mut app = if projects.is_empty() {
                App::default()
            } else {
                app_with_projects(projects, 0)
            };
            app.main = Some(MainSession {
                tool: ToolId::ClaudeCode,
                status,
                status_since: Some(NOW_SECONDS),
                created_at: NOW_SECONDS,
            });
            app
        }

        fn rows(terminal: &Terminal<TestBackend>, width: u16, height: u16) -> Vec<String> {
            (0..height)
                .map(|y| row_text(terminal, width, y).trim_end().to_string())
                .collect()
        }

        /// The framed screen (`render`), which is the one with two panes from 100 columns.
        fn framed(app: &App, width: u16, height: u16) -> Vec<String> {
            let mut app = app.clone();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render(frame, &mut app, &services());
                })
                .unwrap();
            rows(&terminal, width, height)
        }

        #[test]
        fn compact_row_shows_every_status_on_one_line() {
            for (status, symbol, label) in [
                (SessionStatus::Starting, '◌', "Starting"),
                (SessionStatus::Working, '●', "Working"),
                (SessionStatus::Waiting, '◆', "Waiting"),
                (SessionStatus::Idle, '◇', "Idle"),
                (SessionStatus::Exited, '○', "Exited"),
            ] {
                let mut app = main_app(status, &[]);
                app.selected = Some(Selected::Main);
                let selected = rows(&draw(&app, 50, 8), 50, 8);
                assert_eq!(
                    selected[0],
                    format!(">     {symbol} {label}  Main  Claude Code")
                );
                app.selected = None;
                let plain = rows(&draw(&app, 50, 8), 50, 8);
                assert_eq!(
                    plain[0],
                    format!("      {symbol} {label}  Main  Claude Code")
                );
            }
        }

        #[test]
        fn compact_row_is_first_with_projects_folded_or_not() {
            for folded in [false, true] {
                let app = main_app(
                    SessionStatus::Working,
                    &[("/work/api", true, folded), ("/work/web", true, folded)],
                );
                let screen = rows(&draw(&app, 80, 8), 80, 8);
                assert_eq!(screen[0], "      ● Working  Main  Claude Code", "{folded}");
                // The two project headers follow, folded or not.
                for line in &screen[1..3] {
                    assert!(line.contains("Starting 0"), "{screen:?}");
                }
                assert_eq!(screen[1].contains('▸'), folded, "{screen:?}");
            }
        }

        #[test]
        fn with_no_project_the_row_stands_alone_and_the_add_hint_stays_below_it() {
            let app = main_app(SessionStatus::Idle, &[]);
            let screen = rows(&draw(&app, 50, 8), 50, 8);
            assert_eq!(screen[0], "      ◇ Idle  Main  Claude Code");
            assert!(
                screen[1..]
                    .iter()
                    .any(|line| line.contains("Add a project to begin")),
                "{screen:?}"
            );
        }

        #[test]
        fn the_row_loses_the_tool_before_the_label_at_narrow_widths() {
            let app = main_app(SessionStatus::Working, &[]);
            // The whole row is 34 columns: one column less drops the tool, never the label.
            assert_eq!(
                rows(&draw(&app, 34, 8), 34, 8)[0],
                "      ● Working  Main  Claude Code"
            );
            assert_eq!(rows(&draw(&app, 33, 8), 33, 8)[0], "      ● Working  Main");
            assert_eq!(rows(&draw(&app, 30, 8), 30, 8)[0], "      ● Working  Main");
            // Where the label does not fit either, it is cut with `…` and is the last part to go.
            let main = app.main.unwrap();
            assert_eq!(
                text_of(&main_parts(&main, false, None, 20)),
                "      ● Working  Ma…"
            );
            assert_eq!(
                text_of(&main_parts(&main, false, None, 15)),
                "      ● Working  …"
            );
        }

        #[test]
        fn framed_row_is_the_first_row_of_the_list() {
            let mut app = main_app(SessionStatus::Working, &[("/work/api", true, false)]);
            app.selected = Some(Selected::Main);
            let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
            terminal
                .draw(|frame| {
                    let _ = render(frame, &mut app, &services());
                })
                .unwrap();
            let screen = rows(&terminal, 80, 20);
            let main = screen
                .iter()
                .position(|line| line.contains("● Working  Main  Claude Code"))
                .unwrap_or_else(|| panic!("no Main row: {screen:?}"));
            let project = screen
                .iter()
                .position(|line| line.contains("Starting 0"))
                .unwrap_or_else(|| panic!("no project row: {screen:?}"));
            assert!(main < project, "{screen:?}");
            // The edge takes the place of the marker on the selected row.
            assert!(screen[main].contains("▌"), "{:?}", screen[main]);
        }

        #[test]
        fn two_pane_lists_main_first_and_titles_the_pane_with_one_card() {
            let mut app = main_app(
                SessionStatus::Working,
                &[("/work/api", true, false), ("/work/web", true, false)],
            );
            app.selected = Some(Selected::Main);
            let text = framed(&app, 120, 20);

            assert!(text[1].starts_with("╭ Projects "), "{text:#?}");
            assert!(text[1].contains("╭ Sessions · Main "), "{text:#?}");
            // Main is the first entry of the Projects pane and holds the selection edge.
            assert!(text[2].starts_with("│▌  Main"), "{text:#?}");
            assert!(text[3].starts_with("│ ▾ "), "{text:#?}");
            // One card of two rows in the Sessions pane: the status and name, then tool and time.
            let cards: Vec<_> = text
                .iter()
                .filter(|row| row.contains("● Working  Main"))
                .collect();
            assert_eq!(cards.len(), 1, "{text:#?}");
            assert!(text[3].contains("││    Claude Code"), "{text:#?}");
        }

        #[test]
        fn two_pane_pane_title_follows_the_selection_away_from_main() {
            let mut app = main_app(SessionStatus::Idle, &[("/work/api", true, false)]);
            app.selected = Some(Selected::Project(app.projects.projects[0].id));
            let text = framed(&app, 120, 20);
            assert!(text[1].contains("╭ Sessions · api "), "{text:#?}");
            // Main is still the first entry, without the selection edge.
            assert!(text[2].starts_with("│   Main"), "{text:#?}");
            assert!(text[3].starts_with("│▌▾ api"), "{text:#?}");
        }

        #[test]
        fn two_pane_with_folded_projects_still_lists_main_first() {
            let mut app = main_app(
                SessionStatus::Waiting,
                &[("/work/api", true, true), ("/work/web", true, true)],
            );
            app.selected = Some(Selected::Main);
            let text = framed(&app, 120, 20);
            assert!(text[2].starts_with("│▌  Main"), "{text:#?}");
            assert!(text[3].contains('▸'), "{text:#?}");
            assert!(text[4].contains('▸'), "{text:#?}");
            assert!(text[1].contains("╭ Sessions · Main "), "{text:#?}");
        }

        #[test]
        fn wide_with_no_project_shows_the_row_alone_with_the_add_hint() {
            let app = main_app(SessionStatus::Working, &[]);
            let text = framed(&app, 120, 12);
            assert!(
                text.iter()
                    .any(|row| row.contains("● Working  Main  Claude Code")),
                "{text:#?}"
            );
            assert!(
                text.iter()
                    .any(|row| row.contains("Add a project to begin")),
                "{text:#?}"
            );
        }

        #[test]
        fn main_is_the_last_part_to_go_at_every_narrow_width() {
            let app = main_app(SessionStatus::Working, &[("/work/api", true, true)]);
            for width in 30..=99u16 {
                let text = rows(&draw(&app, width, 8), width, 8);
                assert!(text[0].contains("Main"), "width {width}: {:?}", text[0]);
                assert!(
                    text[0].contains("● Working"),
                    "width {width}: {:?}",
                    text[0]
                );
            }
        }

        #[test]
        fn a_main_session_notice_is_drawn() {
            let mut app = main_app(SessionStatus::Exited, &[]);
            app.notices
                .push(Notice::main_restart_failed("x", &Default::default()));
            let text = rows(&draw(&app, 120, 12), 120, 12).join("\n");
            assert!(
                text.contains("The main session could not be started again: x."),
                "{text}"
            );
        }

        #[test]
        fn without_a_main_session_no_row_is_drawn() {
            let app = app_with_projects(&[("/work/api", true, false)], 0);
            let screen = rows(&draw(&app, 50, 8), 50, 8);
            assert!(
                screen.iter().all(|line| !line.contains("Main")),
                "{screen:?}"
            );
        }
    }
}
