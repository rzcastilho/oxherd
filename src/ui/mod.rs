//! Main screen state and event loop.

pub mod keys;
pub mod render;
pub mod terminal;

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;

use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::adapters::ToolPresence;
use crate::store::DamagedCopy;

use self::keys::{Action, KeyBindings, is_force_quit};
use self::terminal::{CrosstermControl, TerminalSession};

/// What a notice reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    MissingTools,
    DamagedState,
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
}

/// Main screen state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct App {
    pub notices: Vec<Notice>,
    pub bindings: KeyBindings,
    pub should_quit: bool,
}

impl App {
    pub fn new(notices: Vec<Notice>) -> Self {
        Self {
            notices,
            ..Self::default()
        }
    }

    /// Applies one terminal event. The caller redraws after every event, so a resize needs no
    /// work here. Only key presses act; mouse, focus and paste events are ignored.
    pub fn handle_event(&mut self, event: &Event) {
        let Event::Key(key) = event else {
            return;
        };
        if key.kind != KeyEventKind::Press {
            return;
        }
        if is_force_quit(key) || self.bindings.action_for(key) == Some(Action::Quit) {
            self.should_quit = true;
        } else {
            self.notices
                .retain(|notice| notice.dismiss != Dismiss::OnNextNonQuitKey);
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
pub fn run<B, E>(app: &mut App, events: &mut E, terminal: &mut Terminal<B>) -> io::Result<()>
where
    B: Backend,
    B::Error: Send + Sync + 'static,
    E: EventSource + ?Sized,
{
    loop {
        terminal
            .draw(|frame| render::render(frame, app))
            .map_err(io::Error::other)?;
        let event = events.next()?;
        app.handle_event(&event);
        if app.should_quit {
            return Ok(());
        }
    }
}

/// Runs the main screen on the real terminal. The terminal is restored before this returns,
/// also when the loop fails, so the caller can print the error on a normal screen.
pub fn run_main_screen(app: &mut App) -> io::Result<()> {
    let session = TerminalSession::open(Arc::new(CrosstermControl))?;
    let result = Terminal::new(CrosstermBackend::new(io::stdout()))
        .and_then(|mut terminal| run(app, &mut CrosstermEvents, &mut terminal));
    drop(session);
    result
}

#[cfg(test)]
mod tests {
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
        app.handle_event(&key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(app.notices, [missing_tools_notice()]);
        assert!(!app.should_quit);
    }

    #[test]
    fn a_non_character_key_dismisses_too() {
        let mut app = App::new(vec![damaged_notice()]);
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.notices.is_empty());
    }

    #[test]
    fn release_repeat_resize_mouse_focus_and_paste_do_not_dismiss() {
        let mut app = App::new(vec![damaged_notice()]);
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            app.handle_event(&key_of_kind(KeyCode::Char('x'), KeyModifiers::NONE, kind));
        }
        app.handle_event(&Event::Resize(50, 10));
        app.handle_event(&Event::FocusGained);
        app.handle_event(&Event::Paste("x".to_string()));
        assert_eq!(app.notices, [damaged_notice()]);
    }

    #[test]
    fn quit_keys_exit_without_dismissing() {
        for event in [
            key(KeyCode::Char('q'), KeyModifiers::NONE),
            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let mut app = App::new(vec![damaged_notice()]);
            app.handle_event(&event);
            assert!(app.should_quit);
            assert_eq!(app.notices, [damaged_notice()]);
        }
    }

    #[test]
    fn missing_tools_survives_every_key() {
        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(&key(KeyCode::Char('x'), KeyModifiers::NONE));
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE));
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
            app.handle_event(&event);
        }
        app
    }

    #[test]
    fn q_quits() {
        let mut app = App::default();
        app.handle_event(&key(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = App::default();
        app.handle_event(&key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.should_quit);
    }

    #[test]
    fn shift_q_does_not_quit() {
        let mut app = App::default();
        app.handle_event(&key(KeyCode::Char('Q'), KeyModifiers::SHIFT));
        assert!(!app.should_quit);
    }

    #[test]
    fn other_keys_do_not_quit() {
        let mut app = App::default();
        app.handle_event(&key(KeyCode::Char('x'), KeyModifiers::NONE));
        app.handle_event(&key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.should_quit);
    }

    #[test]
    fn key_releases_and_repeats_do_not_quit() {
        let mut app = App::default();
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            app.handle_event(&key_of_kind(KeyCode::Char('q'), KeyModifiers::NONE, kind));
            app.handle_event(&key_of_kind(
                KeyCode::Char('c'),
                KeyModifiers::CONTROL,
                kind,
            ));
        }
        assert!(!app.should_quit);
    }

    #[test]
    fn resize_changes_nothing() {
        let mut app = App::new(vec![missing_tools_notice()]);
        let before = app.clone();
        app.handle_event(&Event::Resize(50, 10));
        assert_eq!(app, before);
    }

    #[test]
    fn mouse_focus_and_paste_are_ignored() {
        use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
        let mut app = App::default();
        app.handle_event(&Event::FocusGained);
        app.handle_event(&Event::FocusLost);
        app.handle_event(&Event::Paste("q".to_string()));
        app.handle_event(&Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(!app.should_quit);
    }

    #[test]
    fn quit_works_while_a_notice_is_shown() {
        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(&key(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);

        let mut app = App::new(vec![missing_tools_notice()]);
        app.handle_event(&key(KeyCode::Char('c'), KeyModifiers::CONTROL));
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
        run(&mut App::default(), &mut events, &mut terminal).unwrap();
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
        run(&mut app, &mut events, &mut terminal).unwrap();
        assert!(app.should_quit);
        assert_eq!(terminal.get_frame().count(), 1);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn run_leaves_the_screen_drawn_before_the_last_event() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events = VecDeque::from([key(KeyCode::Char('q'), KeyModifiers::NONE)]);
        run(&mut App::default(), &mut events, &mut terminal).unwrap();
        terminal.backend().assert_buffer_lines([
            " ".repeat(40),
            " ".repeat(40),
            format!("{:<40}", "         Add a project to begin"),
            " ".repeat(40),
            " ".repeat(40),
            " ".repeat(40),
            format!("{:<40}", "q Quit"),
        ]);
    }

    #[test]
    fn run_returns_an_event_source_error() {
        let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();
        let mut events: VecDeque<Event> = VecDeque::new();
        let error = run(&mut App::default(), &mut events, &mut terminal).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }
}
