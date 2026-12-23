//! Pure help logic: group table, descriptions, content lines, `HelpView`, `HelpKey`.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::text::Span;

use super::keys::{Action, Key, KeyBindings};
use super::render::wrap;

/// One block of the help content: a heading and the actions listed under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpGroup {
    /// The heading line.
    pub heading: &'static str,
    /// The actions of the group, in the order they are listed.
    pub actions: &'static [Action],
    /// A note under the entries, for what has no key of its own (the mouse), or `None`.
    pub note: Option<&'static str>,
}

/// The line of the "Attached session" group about the mouse, which has no key of its own
/// (research R10, FR-016).
pub const ATTACHED_MOUSE_NOTE: &str = "Click a session in the bottom bar to switch to it (Mouse \
                                       on). With Mouse on, hold your terminal's bypass modifier \
                                       (usually Shift) to select text, and the mouse does nothing \
                                       in a session whose tool does not use it.";

/// The four groups of the help content, in the order they are drawn; together they hold every
/// action once.
pub const HELP_GROUPS: [HelpGroup; 4] = [
    HelpGroup {
        heading: "List",
        actions: &[
            Action::SelectUp,
            Action::SelectDown,
            Action::AddProject,
            Action::NextWaiting,
            Action::Diagnostics,
            Action::Settings,
            Action::Help,
            Action::Quit,
        ],
        note: None,
    },
    HelpGroup {
        heading: "Project header",
        actions: &[
            Action::Fold,
            Action::Rename,
            Action::NewSession,
            Action::QuickPrompt,
        ],
        note: None,
    },
    HelpGroup {
        heading: "Session",
        actions: &[Action::Attach, Action::Stop, Action::Remove],
        note: None,
    },
    HelpGroup {
        heading: "Attached session",
        actions: &[Action::Detach, Action::NextSession, Action::PreviousSession],
        note: Some(ATTACHED_MOUSE_NOTE),
    },
];

/// What `action` does, as the help entry words it.
pub fn description(action: Action) -> &'static str {
    match action {
        Action::SelectUp => "Select the row above",
        Action::SelectDown => "Select the row below",
        Action::AddProject => "Add a project from a directory",
        Action::NextWaiting => "Select the next session that is waiting for you",
        Action::Diagnostics => "Show or hide the diagnostics view",
        Action::Settings => "Open Settings",
        Action::Help => "Show or hide this help",
        Action::Quit => "Quit the manager; sessions keep running",
        Action::Fold => "Fold or unfold the selected project",
        Action::Rename => "Rename the selected project",
        Action::NewSession => {
            "Start a session in the selected project (or its project, from a session row)"
        }
        Action::QuickPrompt => {
            "Start a session with a prompt, or send a prompt to the selected session"
        }
        Action::Attach => "Attach to the selected session",
        Action::Stop => "Stop the selected session (asks first)",
        Action::Remove => "Delete the selected session, or remove an empty project (asks first)",
        Action::Detach => "Leave the attached session and return to the list",
        Action::NextSession => "Go to the next session without detaching",
        Action::PreviousSession => "Go to the previous session without detaching",
    }
}

/// The note about the main session, after the action groups: Main is a row, not an action, so it
/// has no key of its own (`contracts/main-screen.md` §5).
pub const MAIN_NOTE: &str = "Main is the main session, pinned above all projects. Enter or a \
                             double-click attaches to it, and starts it again when it has \
                             exited. Stop and Delete do nothing on it. Main shows Waiting when \
                             the main session ends a reply with a NEED: line to ask for you.";

/// The note about modifier keys on macOS, the same on every platform.
pub const MACOS_NOTE: &str = "On macOS, some modifier keys (for example Option as Alt) need \
                              terminal configuration before they reach oxherd.";

/// The note about Tab completion in the Add project input, after the macOS note. It names fixed
/// keys, so it does not depend on the key bindings.
pub const COMPLETION_NOTE: &str = "In the Add project path input, Tab completes a directory name. \
                                   With candidates shown, Tab or Down selects the next one, and \
                                   Shift+Tab or Up the previous one.";

/// The cells between the columns of an entry.
const GAP: usize = 2;

/// The fewest cells the description column may have before entries stack.
const MIN_DESCRIPTION: usize = 20;

/// The display width of `text`.
fn cells(text: &str) -> usize {
    Span::raw(text).width()
}

/// `text` followed by blanks up to `width` cells.
fn pad(text: &str, width: usize) -> String {
    format!("{text}{}", " ".repeat(width.saturating_sub(cells(text))))
}

/// The whole scrollable content for an inner width of `width` cells: each group with its heading
/// and entries, then the Main note, the macOS note and the completion note. The keys are the ones in `bindings`, so a remap shows at the
/// next draw. No line is wider than `width` and no word is dropped.
pub fn help_lines(bindings: &KeyBindings, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let keys_width = Action::ALL
        .into_iter()
        .map(|action| cells(&bindings.keys_of(action).describe()))
        .max()
        .unwrap_or(0);
    let name_width = Action::ALL
        .into_iter()
        .map(|action| cells(action.row_name()))
        .max()
        .unwrap_or(0);
    let description_column = keys_width + GAP + name_width + GAP;
    let stacked = width.saturating_sub(description_column) < MIN_DESCRIPTION;

    let mut lines = Vec::new();
    for (index, group) in HELP_GROUPS.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(wrap(group.heading, width));
        for action in group.actions {
            let keys = bindings.keys_of(*action).describe();
            let name = action.row_name();
            let description = description(*action);
            if stacked {
                let head = format!("{keys}{}{name}", " ".repeat(GAP));
                if cells(&head) <= width {
                    lines.push(head);
                } else {
                    lines.extend(wrap(&head, width));
                }
                let indent = if width <= GAP { 0 } else { GAP };
                lines.extend(
                    wrap(description, width - indent)
                        .into_iter()
                        .map(|piece| format!("{}{piece}", " ".repeat(indent))),
                );
            } else {
                let pieces = wrap(description, width - description_column);
                let first = format!(
                    "{}{}{}{}",
                    pad(&keys, keys_width),
                    " ".repeat(GAP),
                    pad(name, name_width),
                    " ".repeat(GAP)
                );
                for (row, piece) in pieces.into_iter().enumerate() {
                    if row == 0 {
                        lines.push(format!("{first}{piece}"));
                    } else {
                        lines.push(format!("{}{piece}", " ".repeat(description_column)));
                    }
                }
            }
        }
        if let Some(note) = group.note {
            lines.extend(wrap(note, width));
        }
    }
    lines.push(String::new());
    lines.extend(wrap(MAIN_NOTE, width));
    lines.push(String::new());
    lines.extend(wrap(MACOS_NOTE, width));
    lines.push(String::new());
    lines.extend(wrap(COMPLETION_NOTE, width));
    lines
}

/// What one key press asks of the manager while the overlay is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpKey {
    /// Close the overlay and return to the list.
    Close,
    /// The press changed nothing, or only moved the view.
    Nothing,
}

/// The state of the open overlay: the scroll position and the size of the last draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpView {
    /// The index of the content line on the first visible row.
    pub top: usize,
    /// The content rows visible at the last draw.
    pub page: usize,
    /// The largest scroll position at the last draw.
    pub last: usize,
}

impl HelpView {
    /// A view at the top, before any draw.
    pub fn new() -> Self {
        Self {
            top: 0,
            page: 0,
            last: 0,
        }
    }

    /// Record the geometry of a draw: `page` visible rows over `lines` content lines. Keeps `top`
    /// within the new range, so a smaller terminal never leaves it past the end.
    pub fn fit(&mut self, page: usize, lines: usize) {
        self.page = page;
        self.last = lines.saturating_sub(page);
        self.top = self.top.min(self.last);
    }

    /// One key press while the overlay is open. A key of the Help action closes it, even one that
    /// would otherwise scroll, and so does a plain `Esc`. An unmodified `Up`, `Down`, `PageUp`,
    /// `PageDown`, `Home`, or `End` moves the view within `0..=last`; every other press does
    /// nothing.
    pub fn key(&mut self, press: &KeyEvent, bindings: &KeyBindings) -> HelpKey {
        let is_help =
            Key::from_event(press).is_some_and(|key| bindings.keys_of(Action::Help).contains(key));
        if is_help || (press.code == KeyCode::Esc && press.modifiers.is_empty()) {
            return HelpKey::Close;
        }
        if !press.modifiers.is_empty() {
            return HelpKey::Nothing;
        }
        let top = match press.code {
            KeyCode::Up => self.top.saturating_sub(1),
            KeyCode::Down => self.top.saturating_add(1),
            KeyCode::PageUp => self.top.saturating_sub(self.page),
            KeyCode::PageDown => self.top.saturating_add(self.page),
            KeyCode::Home => 0,
            KeyCode::End => self.last,
            _ => return HelpKey::Nothing,
        };
        self.top = top.min(self.last);
        HelpKey::Nothing
    }
}

impl Default for HelpView {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::keys::{Key, KeyBindings};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    const CONTRACT_LINES: [&str; 44] = [
        "List",
        "Up / k    Move up               Select the row above",
        "Down / j  Move down             Select the row below",
        "a         Add project           Add a project from a directory",
        "w         Jump to next Waiting  Select the next session that is waiting for",
        "                                you",
        "i         Diagnostics           Show or hide the diagnostics view",
        "s         Settings              Open Settings",
        "?         Help                  Show or hide this help",
        "q         Quit                  Quit the manager; sessions keep running",
        "",
        "Project header",
        "f         Fold                  Fold or unfold the selected project",
        "r         Rename                Rename the selected project",
        "n         New session           Start a session in the selected project (or",
        "                                its project, from a session row)",
        "p         Quick prompt          Start a session with a prompt, or send a",
        "                                prompt to the selected session",
        "",
        "Session",
        "Enter     Attach                Attach to the selected session",
        "S         Stop                  Stop the selected session (asks first)",
        "X         Delete                Delete the selected session, or remove an",
        "                                empty project (asks first)",
        "",
        "Attached session",
        "Ctrl+]    Detach                Leave the attached session and return to the",
        "                                list",
        "Alt+.     Next session          Go to the next session without detaching",
        "Alt+,     Previous session      Go to the previous session without detaching",
        "Click a session in the bottom bar to switch to it (Mouse on). With Mouse on,",
        "hold your terminal's bypass modifier (usually Shift) to select text, and the",
        "mouse does nothing in a session whose tool does not use it.",
        "",
        "Main is the main session, pinned above all projects. Enter or a double-click",
        "attaches to it, and starts it again when it has exited. Stop and Delete do",
        "nothing on it. Main shows Waiting when the main session ends a reply with a",
        "NEED: line to ask for you.",
        "",
        "On macOS, some modifier keys (for example Option as Alt) need terminal",
        "configuration before they reach oxherd.",
        "",
        "In the Add project path input, Tab completes a directory name. With candidates",
        "shown, Tab or Down selects the next one, and Shift+Tab or Up the previous one.",
    ];

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn default_lines_at_width_78_are_the_contract_text() {
        let lines = help_lines(&KeyBindings::default(), 78);
        assert_eq!(lines, CONTRACT_LINES);
    }

    #[test]
    fn two_keys_are_joined_by_slash() {
        let lines = help_lines(&KeyBindings::default(), 78);
        assert!(lines[1].starts_with("Up / k    Move up"), "{}", lines[1]);
        assert!(lines[2].starts_with("Down / j  Move down"), "{}", lines[2]);
    }

    #[test]
    fn the_attached_group_ends_with_the_mouse_line() {
        // FR-016, C-21: the bar click, the Mouse setting, the bypass modifier and the inert mouse.
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = words(&help_lines(&KeyBindings::default(), 78).join(" "));
        for needle in [
            "Click a session in the bottom bar to switch to it (Mouse on)",
            "hold your terminal's bypass modifier (usually Shift) to select text",
            "the mouse does nothing in a session whose tool does not use it",
        ] {
            assert!(text.contains(needle), "{needle}");
        }
        let attached = HELP_GROUPS.last().unwrap();
        assert_eq!(attached.heading, "Attached session");
        assert_eq!(attached.note, Some(ATTACHED_MOUSE_NOTE));
        assert!(HELP_GROUPS[..3].iter().all(|group| group.note.is_none()));
    }

    #[test]
    fn the_completion_note_ends_the_content_after_the_macos_note() {
        for width in [20, 40, 78, 120] {
            let lines = help_lines(&KeyBindings::default(), width);
            let completion = crate::ui::render::wrap(COMPLETION_NOTE, width);
            let macos = crate::ui::render::wrap(MACOS_NOTE, width);
            let end = lines.len() - completion.len();
            assert_eq!(&lines[end..], completion.as_slice(), "width {width}");
            assert_eq!(lines[end - 1], "", "width {width}");
            assert_eq!(
                &lines[end - 1 - macos.len()..end - 1],
                macos.as_slice(),
                "width {width}"
            );
        }
    }

    #[test]
    fn the_completion_note_text_is_fixed() {
        assert_eq!(
            COMPLETION_NOTE,
            "In the Add project path input, Tab completes a directory name. With candidates \
             shown, Tab or Down selects the next one, and Shift+Tab or Up the previous one."
        );
    }

    #[test]
    fn the_completion_note_does_not_depend_on_the_bindings() {
        let default = help_lines(&KeyBindings::default(), 78);
        let custom = help_lines(&custom_bindings(), 78);
        let note = crate::ui::render::wrap(COMPLETION_NOTE, 78);
        assert_eq!(&default[default.len() - note.len()..], note.as_slice());
        assert_eq!(&custom[custom.len() - note.len()..], note.as_slice());
    }

    #[test]
    fn main_note_mentions_need_cue() {
        // The sentence of contracts/escalation-cue.md §3, however the note is wrapped.
        let note: Vec<&str> = MAIN_NOTE.split_whitespace().collect();
        let sentence: Vec<&str> =
            "Main shows Waiting when the main session ends a reply with a NEED: line to ask for you."
                .split_whitespace()
                .collect();
        assert!(
            note.windows(sentence.len()).any(|words| words == sentence),
            "{MAIN_NOTE}"
        );
    }

    #[test]
    fn the_main_note_follows_the_groups_and_comes_before_the_macos_note() {
        for width in [20, 40, 78, 120] {
            let lines = help_lines(&KeyBindings::default(), width);
            let main = crate::ui::render::wrap(MAIN_NOTE, width);
            let macos = crate::ui::render::wrap(MACOS_NOTE, width);
            let completion = crate::ui::render::wrap(COMPLETION_NOTE, width);
            let end = lines.len() - completion.len() - 1 - macos.len() - 1;
            assert_eq!(lines[end], "", "width {width}");
            assert_eq!(
                &lines[end - main.len()..end],
                main.as_slice(),
                "width {width}"
            );
            assert_eq!(lines[end - main.len() - 1], "", "width {width}");
        }
    }

    #[test]
    fn help_key_and_esc_close() {
        let bindings = KeyBindings::default();
        let mut view = HelpView::new();
        assert_eq!(
            view.key(&press(KeyCode::Char('?')), &bindings),
            HelpKey::Close
        );
        assert_eq!(view.key(&press(KeyCode::Esc), &bindings), HelpKey::Close);
        assert_eq!(
            view.key(&press(KeyCode::Char('x')), &bindings),
            HelpKey::Nothing
        );
        // A remapped Help key closes, and the old one does not.
        let remapped = bindings.with(Action::Help, Key::parse("H").unwrap());
        assert_eq!(
            view.key(&press(KeyCode::Char('H')), &remapped),
            HelpKey::Close
        );
        assert_eq!(
            view.key(&press(KeyCode::Char('?')), &remapped),
            HelpKey::Nothing
        );
    }

    /// The key text of the entry named `name`: what stands before its name column.
    fn keys_shown_for(lines: &[String], name: &str) -> String {
        let marker = format!("  {name}  ");
        lines
            .iter()
            .find_map(|line| line.find(&marker).map(|at| line[..at].trim().to_string()))
            .unwrap_or_else(|| panic!("no entry named {name}: {lines:?}"))
    }

    #[test]
    fn remapped_keys_show_and_old_keys_do_not() {
        let bindings = KeyBindings::default()
            .with(Action::Attach, Key::parse("a").unwrap())
            .with(Action::AddProject, Key::parse("A").unwrap())
            .with(Action::Detach, Key::parse("Ctrl+\\").unwrap())
            .with(Action::Help, Key::parse("H").unwrap())
            .with(Action::SelectUp, Key::parse("i").unwrap());
        let lines = help_lines(&bindings, 78);
        for (name, keys) in [
            ("Attach", "a"),
            ("Add project", "A"),
            ("Detach", "Ctrl+\\"),
            ("Help", "H"),
            ("Move up", "i"),
        ] {
            assert_eq!(keys_shown_for(&lines, name), keys, "{name}");
        }
        // The keys that were not remapped stay as they were.
        assert_eq!(keys_shown_for(&lines, "Move down"), "Down / j");
        assert_eq!(keys_shown_for(&lines, "Quit"), "q");
        // The fixed Main note names Enter whatever the bindings are; the action groups end before it.
        let notes = lines
            .iter()
            .position(|line| line.starts_with("Main is the main session"))
            .unwrap();
        let text = lines[..notes].join("\n");
        for old in ["Enter", "?", "Ctrl+]", "Up / k"] {
            assert!(!text.contains(old), "{old} is still shown:\n{text}");
        }
    }

    #[test]
    fn remapped_switch_keys_show_and_the_old_ones_do_not() {
        let bindings = KeyBindings::default()
            .with(Action::NextSession, Key::parse("F12").unwrap())
            .with(Action::PreviousSession, Key::parse("F11").unwrap());
        let lines = help_lines(&bindings, 78);
        assert_eq!(keys_shown_for(&lines, "Next session"), "F12");
        assert_eq!(keys_shown_for(&lines, "Previous session"), "F11");
        assert_eq!(keys_shown_for(&lines, "Detach"), "Ctrl+]");
        let text = lines.join("\n");
        for old in ["Alt+.", "Alt+,"] {
            assert!(!text.contains(old), "{old} is still shown:\n{text}");
        }
    }

    #[test]
    fn shared_detach_key_shows_on_both_entries() {
        let shared = Key::parse("F5").unwrap();
        let bindings = KeyBindings::default()
            .with(Action::Stop, shared)
            .with(Action::Detach, shared);
        let lines = help_lines(&bindings, 78);
        assert_eq!(keys_shown_for(&lines, "Stop"), "F5");
        assert_eq!(keys_shown_for(&lines, "Detach"), "F5");
    }

    #[test]
    fn fit_stores_geometry_and_clamps_top() {
        let mut view = HelpView::new();
        assert_eq!(
            view,
            HelpView {
                top: 0,
                page: 0,
                last: 0
            }
        );
        view.fit(21, 30);
        assert_eq!((view.top, view.page, view.last), (0, 21, 9));
        view.top = 9;
        view.fit(21, 30);
        assert_eq!(view.top, 9);
        // A taller terminal leaves nothing to scroll: the top returns to 0.
        view.fit(40, 30);
        assert_eq!((view.top, view.page, view.last), (0, 40, 0));
        // A shorter one moves the end out, and the top stays where it was when it still fits.
        view.top = 3;
        view.fit(10, 30);
        assert_eq!((view.top, view.last), (3, 20));
        view.top = 20;
        view.fit(25, 30);
        assert_eq!((view.top, view.last), (5, 5));
    }

    #[test]
    fn groups_hold_every_action_once_in_order() {
        let headings: Vec<&str> = HELP_GROUPS.iter().map(|group| group.heading).collect();
        assert_eq!(
            headings,
            ["List", "Project header", "Session", "Attached session"]
        );
        let listed: Vec<Action> = HELP_GROUPS
            .iter()
            .flat_map(|group| group.actions.iter().copied())
            .collect();
        assert_eq!(
            listed,
            [
                Action::SelectUp,
                Action::SelectDown,
                Action::AddProject,
                Action::NextWaiting,
                Action::Diagnostics,
                Action::Settings,
                Action::Help,
                Action::Quit,
                Action::Fold,
                Action::Rename,
                Action::NewSession,
                Action::QuickPrompt,
                Action::Attach,
                Action::Stop,
                Action::Remove,
                Action::Detach,
                Action::NextSession,
                Action::PreviousSession,
            ]
        );
        for action in Action::ALL {
            assert_eq!(
                listed.iter().filter(|held| **held == action).count(),
                1,
                "{action:?}"
            );
        }
    }

    #[test]
    fn description_table_matches_the_spec() {
        let expected = [
            (Action::SelectUp, "Select the row above"),
            (Action::SelectDown, "Select the row below"),
            (Action::AddProject, "Add a project from a directory"),
            (
                Action::NextWaiting,
                "Select the next session that is waiting for you",
            ),
            (Action::Diagnostics, "Show or hide the diagnostics view"),
            (Action::Settings, "Open Settings"),
            (Action::Help, "Show or hide this help"),
            (Action::Quit, "Quit the manager; sessions keep running"),
            (Action::Fold, "Fold or unfold the selected project"),
            (Action::Rename, "Rename the selected project"),
            (
                Action::NewSession,
                "Start a session in the selected project (or its project, from a session row)",
            ),
            (
                Action::QuickPrompt,
                "Start a session with a prompt, or send a prompt to the selected session",
            ),
            (Action::Attach, "Attach to the selected session"),
            (Action::Stop, "Stop the selected session (asks first)"),
            (
                Action::Remove,
                "Delete the selected session, or remove an empty project (asks first)",
            ),
            (
                Action::Detach,
                "Leave the attached session and return to the list",
            ),
            (
                Action::NextSession,
                "Go to the next session without detaching",
            ),
            (
                Action::PreviousSession,
                "Go to the previous session without detaching",
            ),
        ];
        assert_eq!(expected.len(), Action::ALL.len());
        for (action, text) in expected {
            assert_eq!(description(action), text, "{action:?}");
        }
        assert_eq!(
            MACOS_NOTE,
            "On macOS, some modifier keys (for example Option as Alt) need terminal \
             configuration before they reach oxherd."
        );
    }

    /// A view that has been drawn over `lines` content lines in `page` rows.
    fn drawn(page: usize, lines: usize) -> HelpView {
        let mut view = HelpView::new();
        view.fit(page, lines);
        view
    }

    #[test]
    fn scroll_keys_move_and_stop_at_both_ends() {
        let bindings = KeyBindings::default();
        let mut view = drawn(21, 30);
        assert_eq!(view.last, 9);
        // At the top, the keys that go up change nothing.
        for code in [KeyCode::Up, KeyCode::PageUp, KeyCode::Home] {
            assert_eq!(view.key(&press(code), &bindings), HelpKey::Nothing);
            assert_eq!(view.top, 0, "{code:?}");
        }
        view.key(&press(KeyCode::Down), &bindings);
        assert_eq!(view.top, 1);
        view.key(&press(KeyCode::Down), &bindings);
        assert_eq!(view.top, 2);
        view.key(&press(KeyCode::Up), &bindings);
        assert_eq!(view.top, 1);
        // A page is `page` lines, held to the largest position.
        view.key(&press(KeyCode::PageDown), &bindings);
        assert_eq!(view.top, 9);
        view.key(&press(KeyCode::PageUp), &bindings);
        assert_eq!(view.top, 0);
        view.key(&press(KeyCode::End), &bindings);
        assert_eq!(view.top, 9);
        // At the end, the keys that go down change nothing.
        for code in [KeyCode::Down, KeyCode::PageDown, KeyCode::End] {
            assert_eq!(view.key(&press(code), &bindings), HelpKey::Nothing);
            assert_eq!(view.top, 9, "{code:?}");
        }
        view.key(&press(KeyCode::Home), &bindings);
        assert_eq!(view.top, 0);

        // A page smaller than the range moves by exactly a page.
        let mut view = drawn(4, 30);
        view.key(&press(KeyCode::PageDown), &bindings);
        assert_eq!(view.top, 4);
        view.key(&press(KeyCode::PageDown), &bindings);
        assert_eq!(view.top, 8);
        view.key(&press(KeyCode::PageUp), &bindings);
        assert_eq!(view.top, 4);

        // Nothing moves when the content fits.
        let mut view = drawn(40, 30);
        for code in [
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
        ] {
            assert_eq!(view.key(&press(code), &bindings), HelpKey::Nothing);
            assert_eq!(view.top, 0, "{code:?}");
        }
        // Nor does anything move before the first draw.
        let mut view = HelpView::new();
        view.key(&press(KeyCode::End), &bindings);
        view.key(&press(KeyCode::PageDown), &bindings);
        assert_eq!(view, HelpView::new());
    }

    #[test]
    fn a_help_key_that_is_a_scroll_key_closes_and_does_not_scroll() {
        // Move down is freed first, so that the keys below are free to hold Help.
        let freed = KeyBindings::default().with(Action::SelectDown, Key::parse("x").unwrap());
        for name in ["Down", "Up", "PageDown", "PageUp", "Home", "End"] {
            let bindings = freed.with(Action::Help, Key::parse(name).unwrap());
            let code = match name {
                "Down" => KeyCode::Down,
                "Up" => KeyCode::Up,
                "PageDown" => KeyCode::PageDown,
                "PageUp" => KeyCode::PageUp,
                "Home" => KeyCode::Home,
                _ => KeyCode::End,
            };
            let mut view = drawn(21, 30);
            view.top = 4;
            let before = view.clone();
            assert_eq!(view.key(&press(code), &bindings), HelpKey::Close, "{name}");
            assert_eq!(view, before, "{name} must not scroll");
        }
    }

    /// Every word of the content, in order, with the blanks taken out: what must be on the lines
    /// at any width, however they are broken.
    fn expected_text(bindings: &KeyBindings) -> String {
        let mut text = String::new();
        for group in HELP_GROUPS {
            text.push_str(group.heading);
            for action in group.actions {
                text.push_str(&bindings.keys_of(*action).describe());
                text.push_str(action.row_name());
                text.push_str(description(*action));
            }
            text.push_str(group.note.unwrap_or_default());
        }
        text.push_str(MAIN_NOTE);
        text.push_str(MACOS_NOTE);
        text.push_str(COMPLETION_NOTE);
        text.split_whitespace().collect()
    }

    fn custom_bindings() -> KeyBindings {
        KeyBindings::default()
            .with(Action::Attach, Key::parse("Ctrl+Alt+F12").unwrap())
            .with(Action::Detach, Key::parse("Ctrl+Alt+PageDown").unwrap())
    }

    #[test]
    fn no_text_is_lost_at_any_width_1_to_120() {
        for bindings in [KeyBindings::default(), custom_bindings()] {
            let expected = expected_text(&bindings);
            for width in 1..=120 {
                let lines = help_lines(&bindings, width);
                let found: String = lines.join("").split_whitespace().collect();
                assert_eq!(found, expected, "width {width}");
            }
        }
    }

    #[test]
    fn no_line_is_wider_than_the_width() {
        for bindings in [KeyBindings::default(), custom_bindings()] {
            for width in 1..=120 {
                for line in help_lines(&bindings, width) {
                    assert!(cells(&line) <= width, "width {width}: {line:?}");
                }
            }
        }
    }

    #[test]
    fn narrow_layout_stacks_entries_below_20_description_cells() {
        let bindings = KeyBindings::default();
        // Default keys: K = 8, N = 20, D = 32. The wide layout needs W - D >= 20.
        let wide = help_lines(&bindings, 52);
        assert_eq!(
            wide[1],
            format!("{:<8}  {:<20}  Select the row above", "Up / k", "Move up")
        );
        let narrow = help_lines(&bindings, 51);
        assert_eq!(narrow[1], "Up / k  Move up");
        assert_eq!(narrow[2], "  Select the row above");

        let lines = help_lines(&bindings, 40);
        assert_eq!(
            lines[..9],
            [
                "List",
                "Up / k  Move up",
                "  Select the row above",
                "Down / j  Move down",
                "  Select the row below",
                "a  Add project",
                "  Add a project from a directory",
                "w  Jump to next Waiting",
                "  Select the next session that is",
            ]
        );
        assert_eq!(lines[9], "  waiting for you");

        // A very long custom key is wrapped at the width, and so is the name after it.
        let long = KeyBindings::default().with(Action::Attach, Key::parse("Ctrl+Alt+F12").unwrap());
        let lines = help_lines(&long, 10);
        let entry = lines
            .iter()
            .position(|line| line == "Ctrl+Alt+F")
            .unwrap_or_else(|| panic!("{lines:?}"));
        assert_eq!(lines[entry + 1], "12 Attach");
        assert_eq!(lines[entry + 2], "  Attach");
        assert_eq!(lines[entry + 3], "  to the");

        // With 2 cells or fewer there is no room for the indent.
        for width in [1, 2] {
            let lines = help_lines(&bindings, width);
            assert!(!lines.is_empty(), "width {width}");
            for line in lines.iter().filter(|line| !line.is_empty()) {
                assert!(!line.starts_with(' '), "width {width}: {line:?}");
            }
        }
    }

    #[test]
    fn zero_width_gives_no_content() {
        assert!(help_lines(&KeyBindings::default(), 0).is_empty());
    }

    #[test]
    fn every_other_key_does_nothing() {
        let bindings = KeyBindings::default();
        let mut presses = Vec::new();
        // The default keys of the 14 actions other than Help. An unmodified `Up` or `Down` is a
        // scroll key and is covered by the scroll test.
        for action in Action::ALL.into_iter().filter(|a| *a != Action::Help) {
            for key in bindings.keys_of(action).iter() {
                let scrolls =
                    key.modifiers.is_empty() && matches!(key.code, KeyCode::Up | KeyCode::Down);
                if !scrolls {
                    presses.push(KeyEvent::new(key.code, key.modifiers));
                }
            }
        }
        assert!(presses.len() >= 13, "{presses:?}");
        presses.extend(
            ['a', 'x', 'z', 'A', 'Z', '1', ' ', '/', ':']
                .into_iter()
                .map(|c| press(KeyCode::Char(c))),
        );
        presses.extend([
            press(KeyCode::Tab),
            press(KeyCode::BackTab),
            press(KeyCode::Enter),
            press(KeyCode::Backspace),
            press(KeyCode::Delete),
            press(KeyCode::Left),
            press(KeyCode::Right),
            press(KeyCode::F(5)),
            press(KeyCode::Insert),
        ]);
        // Arrows and page keys with a modifier scroll nothing.
        for code in [
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
        ] {
            for modifiers in [
                KeyModifiers::SHIFT,
                KeyModifiers::CONTROL,
                KeyModifiers::ALT,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ] {
                presses.push(KeyEvent::new(code, modifiers));
            }
        }
        presses.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::SHIFT));
        presses.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::ALT));
        // A modifier alone.
        for modifier in [
            ratatui::crossterm::event::ModifierKeyCode::LeftShift,
            ratatui::crossterm::event::ModifierKeyCode::RightControl,
            ratatui::crossterm::event::ModifierKeyCode::LeftAlt,
        ] {
            presses.push(press(KeyCode::Modifier(modifier)));
        }

        let mut view = drawn(9, 30);
        view.top = 5;
        let before = view.clone();
        for event in &presses {
            assert_eq!(view.key(event, &bindings), HelpKey::Nothing, "{event:?}");
            assert_eq!(view, before, "{event:?} changed the view");
        }
    }

    #[test]
    fn help_screen_has_no_platform_branch() {
        // Everything above the test module, which itself needs a `cfg` attribute.
        let source = include_str!("help_screen.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(
            !production.contains("cfg"),
            "help_screen.rs must not branch on the platform"
        );
    }
}
