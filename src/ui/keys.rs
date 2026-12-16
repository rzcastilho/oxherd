//! Key bindings and key summary.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// What a key press asks the manager to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    AddProject,
    SelectUp,
    SelectDown,
    Fold,
    Rename,
    Remove,
    NewSession,
    Attach,
    Stop,
    NextWaiting,
    QuickPrompt,
    Settings,
}

impl Action {
    /// Word shown next to the key in the key summary.
    fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::AddProject => "Add project",
            Self::SelectUp | Self::SelectDown => "Select",
            Self::Fold => "Fold",
            Self::Rename => "Rename",
            Self::Remove => "Remove",
            Self::NewSession => "New session",
            Self::Attach => "Attach",
            Self::Stop => "Stop",
            Self::NextWaiting => "Next waiting",
            Self::QuickPrompt => "Quick prompt",
            Self::Settings => "Settings",
        }
    }
}

/// Which key summary the bottom row shows (contracts/main-screen.md "Key summary").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryState {
    /// Browsing with no projects registered.
    BrowseEmpty,
    /// Browsing with a project header selected (or nothing selected).
    Browse,
    /// Browsing with a session that is Starting, Working, Waiting, or Idle selected.
    BrowseRunning,
    /// Browsing with an Exited session selected.
    BrowseExited,
    /// Browsing with a running Unassigned session selected.
    BrowseUnassigned,
    /// Browsing with an Exited Unassigned session selected.
    BrowseUnassignedExited,
    /// A text input is open (add or rename).
    Input,
    /// The Quick prompt input is open.
    QuickPrompt,
    /// The new-session form is open and isolation is unavailable.
    NewSession,
    /// The new-session form is open and the isolated-workspace switch can be used.
    NewSessionIsolated,
    /// The new-session form is open with the focus on the initial prompt.
    NewSessionPrompt,
    /// Waiting for the answer to the remove confirmation.
    ConfirmRemove,
    /// Waiting for the answer to the stop confirmation.
    ConfirmStop,
    /// Waiting for the answer to the delete confirmation.
    ConfirmDelete,
    /// Waiting for the answer to a delete whose workspace holds work that exists nowhere else.
    ConfirmDeleteDirty,
    /// Waiting for the answer to a delete whose workspace could not be checked.
    ConfirmDeleteUnverified,
    /// Waiting for the answer to the creation-failure dialog.
    CreateFailed,
    /// The final output view of an ended session, or its "no output" message.
    FinalOutput,
    /// The "final output no longer available" message of an ended session.
    OutputGone,
    /// The Settings screen is open with no entry.
    Settings,
    /// The Settings screen is open with the session-limit entry.
    SettingsEntry,
}

/// A key and the modifiers held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChord {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeyChord {
    fn matches(&self, event: &KeyEvent) -> bool {
        self.code == event.code && self.modifiers == event.modifiers
    }

    /// Text for the key summary: the character itself, or a name for other keys. Enter,
    /// Backspace and Delete get fixed names: crossterm calls them Return, Delete and Fwd Del on
    /// macOS, and the summary is the same on every platform.
    fn describe(&self) -> String {
        match self.code {
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "Enter".to_string(),
            KeyCode::Backspace => "Backspace".to_string(),
            KeyCode::Delete => "Del".to_string(),
            other => other.to_string(),
        }
    }
}

/// Compile-time key bindings, identical on Linux and macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindings {
    entries: Vec<(KeyChord, Action)>,
}

impl Default for KeyBindings {
    fn default() -> Self {
        let plain = |code| KeyChord {
            code,
            modifiers: KeyModifiers::NONE,
        };
        // Terminals differ in whether an upper-case letter arrives with Shift, so `X` and `S` have
        // both.
        let shifted = |c| KeyChord {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::SHIFT,
        };
        Self {
            entries: vec![
                (plain(KeyCode::Char('a')), Action::AddProject),
                (plain(KeyCode::Up), Action::SelectUp),
                (plain(KeyCode::Char('k')), Action::SelectUp),
                (plain(KeyCode::Down), Action::SelectDown),
                (plain(KeyCode::Char('j')), Action::SelectDown),
                (plain(KeyCode::Char('f')), Action::Fold),
                (plain(KeyCode::Char('r')), Action::Rename),
                (plain(KeyCode::Char('X')), Action::Remove),
                (shifted('X'), Action::Remove),
                (plain(KeyCode::Char('n')), Action::NewSession),
                (plain(KeyCode::Char('p')), Action::QuickPrompt),
                (plain(KeyCode::Char('s')), Action::Settings),
                (plain(KeyCode::Enter), Action::Attach),
                (plain(KeyCode::Char('w')), Action::NextWaiting),
                (plain(KeyCode::Char('S')), Action::Stop),
                (shifted('S'), Action::Stop),
                (plain(KeyCode::Char('q')), Action::Quit),
            ],
        }
    }
}

impl KeyBindings {
    /// The key summary of a state: `<key> <label>` pairs separated by two spaces. While a session
    /// is Waiting (`any_waiting`), the three browse summaries start with the pair of the jump key.
    pub fn summary_for(&self, state: SummaryState, any_waiting: bool) -> String {
        let jump = match state {
            SummaryState::Browse
            | SummaryState::BrowseRunning
            | SummaryState::BrowseExited
            | SummaryState::BrowseUnassigned
            | SummaryState::BrowseUnassignedExited
                if any_waiting =>
            {
                format!("{}  ", self.pair(Action::NextWaiting))
            }
            _ => String::new(),
        };
        let summary = match state {
            SummaryState::BrowseEmpty => {
                format!(
                    "{}  {}  {}",
                    self.pair(Action::AddProject),
                    self.pair(Action::Settings),
                    self.pair(Action::Quit)
                )
            }
            SummaryState::Browse => format!(
                "{}  {}  {}  ↑↓ {}  {}  {}  {}  {}  {}",
                self.pair(Action::AddProject),
                self.pair(Action::NewSession),
                self.pair(Action::QuickPrompt),
                Action::SelectUp.label(),
                self.pair(Action::Fold),
                self.pair(Action::Rename),
                self.pair(Action::Remove),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseRunning => format!(
                "{}  {}  {}  {}  X Delete  ↑↓ {}  {}  {}  {}",
                self.pair(Action::NewSession),
                self.pair(Action::QuickPrompt),
                self.pair(Action::Attach),
                self.pair(Action::Stop),
                Action::SelectUp.label(),
                self.pair(Action::Fold),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseExited => format!(
                "{}  {}  X Delete  ↑↓ {}  {}  {}  {}",
                self.pair(Action::NewSession),
                self.pair(Action::Attach),
                Action::SelectUp.label(),
                self.pair(Action::Fold),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseUnassigned => format!(
                "{}  {}  X Delete  ↑↓ {}  {}  {}",
                self.pair(Action::Attach),
                self.pair(Action::Stop),
                Action::SelectUp.label(),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseUnassignedExited => format!(
                "{}  X Delete  ↑↓ {}  {}  {}",
                self.pair(Action::Attach),
                Action::SelectUp.label(),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::Input => "Enter Confirm  Esc Cancel".to_string(),
            SummaryState::QuickPrompt => "Enter Send  Ctrl+J New line  Esc Cancel".to_string(),
            SummaryState::NewSession => "Enter Create  Tab Next field  Esc Cancel".to_string(),
            SummaryState::NewSessionIsolated => {
                "Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel".to_string()
            }
            SummaryState::NewSessionPrompt => {
                "Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel".to_string()
            }
            SummaryState::ConfirmRemove => "y Remove  any other key Cancel".to_string(),
            SummaryState::ConfirmStop => "y Stop  any other key Cancel".to_string(),
            SummaryState::ConfirmDelete => "y Delete  any other key Cancel".to_string(),
            SummaryState::ConfirmDeleteDirty => {
                "k Keep workspace and branch  d Delete everything  any other key Cancel".to_string()
            }
            SummaryState::ConfirmDeleteUnverified => {
                "k Remove session, keep workspace  any other key Cancel".to_string()
            }
            SummaryState::CreateFailed => {
                "n Different name  p Run in project directory  any other key Cancel".to_string()
            }
            SummaryState::FinalOutput => format!("{DETACH_LABEL} Back"),
            SummaryState::OutputGone => format!("X Delete  {DETACH_LABEL} Back  Esc Back"),
            SummaryState::Settings => "↑↓ Select  Enter/Space Change  Esc Back".to_string(),
            SummaryState::SettingsEntry => "Enter Confirm  Esc Cancel".to_string(),
        };
        format!("{jump}{summary}")
    }

    /// The key bound to `action`, as the key summary writes it (the first binding when there are
    /// several).
    pub fn key_for(&self, action: Action) -> Option<String> {
        self.entries
            .iter()
            .find(|(_, bound)| *bound == action)
            .map(|(chord, _)| chord.describe())
    }

    /// `<key> <label>` of one action; the key is empty when nothing is bound to it.
    fn pair(&self, action: Action) -> String {
        format!(
            "{} {}",
            self.key_for(action).unwrap_or_default(),
            action.label()
        )
    }

    /// The action bound to a key press; releases and repeats of a key do nothing.
    pub fn action_for(&self, event: &KeyEvent) -> Option<Action> {
        if event.kind != KeyEventKind::Press {
            return None;
        }
        self.entries
            .iter()
            .find(|(chord, _)| chord.matches(event))
            .map(|(_, action)| *action)
    }
}

/// `Ctrl+C` always quits. It is not in the bindings and not in the key summary.
pub fn is_force_quit(event: &KeyEvent) -> bool {
    event.kind == KeyEventKind::Press
        && event.code == KeyCode::Char('c')
        && event.modifiers == KeyModifiers::CONTROL
}

/// What the host's status line and the manager's messages call the key that leaves a session.
pub const DETACH_LABEL: &str = "Ctrl+]";

/// Whether `event` is the detach key: a press of Ctrl+]. A legacy terminal sends it as byte 0x1D,
/// which crossterm reports as Ctrl+5; a terminal with the kitty keyboard protocol reports Ctrl+]
/// itself. It is not in the bindings: it acts only in the final output view.
pub fn is_detach(event: &KeyEvent) -> bool {
    event.kind == KeyEventKind::Press
        && matches!(event.code, KeyCode::Char(']' | '5'))
        && event.modifiers == KeyModifiers::CONTROL
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn action(code: KeyCode, modifiers: KeyModifiers) -> Option<Action> {
        KeyBindings::default().action_for(&press(code, modifiers))
    }

    #[test]
    fn detach_key_is_ctrl_right_bracket_in_both_encodings() {
        // A kitty-protocol terminal reports Ctrl+] as `]`; a legacy one sends 0x1D, which
        // crossterm reports as `5` (E-10).
        assert!(is_detach(&press(KeyCode::Char(']'), KeyModifiers::CONTROL)));
        assert!(is_detach(&press(KeyCode::Char('5'), KeyModifiers::CONTROL)));
        assert_eq!(DETACH_LABEL, "Ctrl+]");
    }

    #[test]
    fn detach_key_needs_a_press_and_exactly_control() {
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for c in [']', '5'] {
                let mut event = press(KeyCode::Char(c), KeyModifiers::CONTROL);
                event.kind = kind;
                assert!(!is_detach(&event), "{kind:?} {c}");
            }
        }
        for modifiers in [
            KeyModifiers::NONE,
            KeyModifiers::SHIFT,
            KeyModifiers::ALT,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ] {
            assert!(
                !is_detach(&press(KeyCode::Char(']'), modifiers)),
                "{modifiers:?}"
            );
            assert!(
                !is_detach(&press(KeyCode::Char('5'), modifiers)),
                "{modifiers:?}"
            );
        }
        for code in [
            KeyCode::Char('c'),
            KeyCode::Char('['),
            KeyCode::Enter,
            KeyCode::Esc,
        ] {
            assert!(!is_detach(&press(code, KeyModifiers::CONTROL)), "{code:?}");
        }
    }

    #[test]
    fn browse_keys_map_to_their_actions() {
        let none = KeyModifiers::NONE;
        let cases = [
            (KeyCode::Char('a'), Action::AddProject),
            (KeyCode::Up, Action::SelectUp),
            (KeyCode::Char('k'), Action::SelectUp),
            (KeyCode::Down, Action::SelectDown),
            (KeyCode::Char('j'), Action::SelectDown),
            (KeyCode::Char('f'), Action::Fold),
            (KeyCode::Char('r'), Action::Rename),
            (KeyCode::Char('n'), Action::NewSession),
            (KeyCode::Char('p'), Action::QuickPrompt),
            (KeyCode::Enter, Action::Attach),
            (KeyCode::Char('q'), Action::Quit),
        ];
        for (code, expected) in cases {
            assert_eq!(action(code, none), Some(expected), "{code:?}");
        }
    }

    #[test]
    fn upper_case_x_removes_with_or_without_shift() {
        assert_eq!(
            action(KeyCode::Char('X'), KeyModifiers::NONE),
            Some(Action::Remove)
        );
        assert_eq!(
            action(KeyCode::Char('X'), KeyModifiers::SHIFT),
            Some(Action::Remove)
        );
        assert_eq!(action(KeyCode::Char('X'), KeyModifiers::CONTROL), None);
    }

    #[test]
    fn upper_case_s_stops_with_or_without_shift() {
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::NONE),
            Some(Action::Stop)
        );
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::SHIFT),
            Some(Action::Stop)
        );
        assert_eq!(action(KeyCode::Char('S'), KeyModifiers::CONTROL), None);
        assert_eq!(
            action(KeyCode::Char('s'), KeyModifiers::NONE),
            Some(Action::Settings)
        );
    }

    #[test]
    fn plain_s_opens_settings_and_upper_case_s_stays_stop() {
        let bindings = KeyBindings::default();
        assert_eq!(
            action(KeyCode::Char('s'), KeyModifiers::NONE),
            Some(Action::Settings)
        );
        assert_eq!(bindings.key_for(Action::Settings).as_deref(), Some("s"));
        assert_eq!(Action::Settings.label(), "Settings");
        assert_eq!(action(KeyCode::Char('s'), KeyModifiers::SHIFT), None);
        assert_eq!(action(KeyCode::Char('s'), KeyModifiers::CONTROL), None);
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::NONE),
            Some(Action::Stop)
        );
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::SHIFT),
            Some(Action::Stop)
        );
    }

    #[test]
    fn the_settings_summaries_are_exact() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::Settings, false),
            "↑↓ Select  Enter/Space Change  Esc Back"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::SettingsEntry, false),
            "Enter Confirm  Esc Cancel"
        );
        // The jump prefix belongs to the browse states only.
        assert_eq!(
            bindings.summary_for(SummaryState::Settings, true),
            bindings.summary_for(SummaryState::Settings, false)
        );
    }

    #[test]
    fn the_six_browse_summaries_list_settings_before_quit() {
        let bindings = KeyBindings::default();
        let expected = [
            (
                SummaryState::BrowseEmpty,
                "a Add project  s Settings  q Quit",
            ),
            (
                SummaryState::Browse,
                "a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseRunning,
                "n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseExited,
                "n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassigned,
                "Enter Attach  S Stop  X Delete  ↑↓ Select  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassignedExited,
                "Enter Attach  X Delete  ↑↓ Select  s Settings  q Quit",
            ),
        ];
        for (state, summary) in expected {
            assert_eq!(bindings.summary_for(state, false), summary, "{state:?}");
        }
    }

    #[test]
    fn other_keys_map_to_nothing() {
        for code in [
            KeyCode::Char('x'),
            KeyCode::Char('A'),
            KeyCode::Char('F'),
            KeyCode::Char('R'),
            KeyCode::Char('Q'),
            KeyCode::Char('y'),
            KeyCode::Esc,
            KeyCode::Tab,
        ] {
            assert_eq!(action(code, KeyModifiers::NONE), None, "{code:?}");
        }
    }

    #[test]
    fn a_modified_binding_is_not_the_action() {
        for code in ['a', 'f', 'r', 'n', 'p', 'j', 'k'] {
            assert_eq!(action(KeyCode::Char(code), KeyModifiers::CONTROL), None);
            assert_eq!(action(KeyCode::Char(code), KeyModifiers::ALT), None);
        }
        assert_eq!(action(KeyCode::Up, KeyModifiers::SHIFT), None);
    }

    #[test]
    fn the_summaries_are_exact() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseEmpty, false),
            "a Add project  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::Browse, false),
            "a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseRunning, false),
            "n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseExited, false),
            "n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSession, false),
            "Enter Create  Tab Next field  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSessionIsolated, false),
            "Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSessionPrompt, false),
            "Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::Input, false),
            "Enter Confirm  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::QuickPrompt, false),
            "Enter Send  Ctrl+J New line  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::ConfirmRemove, false),
            "y Remove  any other key Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::ConfirmStop, false),
            "y Stop  any other key Cancel"
        );
    }

    #[test]
    fn unassigned_summaries() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseUnassigned, false),
            "Enter Attach  S Stop  X Delete  ↑↓ Select  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseUnassignedExited, false),
            "Enter Attach  X Delete  ↑↓ Select  s Settings  q Quit"
        );
        for state in [
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
        ] {
            let plain = bindings.summary_for(state, false);
            assert_eq!(
                bindings.summary_for(state, true),
                format!("w Next waiting  {plain}"),
                "{state:?}"
            );
        }
    }

    #[test]
    fn the_final_output_summary_is_the_detach_key() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::FinalOutput, false),
            "Ctrl+] Back"
        );
        // The jump prefix belongs to the browse states only (E-14).
        assert_eq!(
            bindings.summary_for(SummaryState::FinalOutput, true),
            "Ctrl+] Back"
        );
    }

    #[test]
    fn the_output_gone_summary_lists_the_keys_that_act() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::OutputGone, false),
            "X Delete  Ctrl+] Back  Esc Back"
        );
        // The jump prefix belongs to the browse states only (E-14).
        assert_eq!(
            bindings.summary_for(SummaryState::OutputGone, true),
            "X Delete  Ctrl+] Back  Esc Back"
        );
    }

    #[test]
    fn w_is_free_and_bound() {
        let bindings = KeyBindings::default();
        assert_eq!(
            action(KeyCode::Char('w'), KeyModifiers::NONE),
            Some(Action::NextWaiting)
        );
        assert_eq!(bindings.key_for(Action::NextWaiting).as_deref(), Some("w"));
        assert_eq!(Action::NextWaiting.label(), "Next waiting");
        assert_eq!(action(KeyCode::Char('w'), KeyModifiers::CONTROL), None);
        assert_eq!(action(KeyCode::Char('W'), KeyModifiers::NONE), None);
        // No other key takes `w`: every key of the 003/004 set keeps its action.
        let others = [
            ('a', Action::AddProject),
            ('k', Action::SelectUp),
            ('j', Action::SelectDown),
            ('f', Action::Fold),
            ('r', Action::Rename),
            ('X', Action::Remove),
            ('n', Action::NewSession),
            ('S', Action::Stop),
            ('q', Action::Quit),
        ];
        for (key, expected) in others {
            assert_eq!(
                action(KeyCode::Char(key), KeyModifiers::NONE),
                Some(expected)
            );
        }
        assert_eq!(
            action(KeyCode::Up, KeyModifiers::NONE),
            Some(Action::SelectUp)
        );
        assert_eq!(
            action(KeyCode::Down, KeyModifiers::NONE),
            Some(Action::SelectDown)
        );
        assert_eq!(
            action(KeyCode::Enter, KeyModifiers::NONE),
            Some(Action::Attach)
        );
    }

    #[test]
    fn summaries_start_with_next_waiting_only_while_waiting() {
        let bindings = KeyBindings::default();
        for state in [
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
        ] {
            let plain = bindings.summary_for(state, false);
            assert!(!plain.contains("Next waiting"), "{state:?}");
            assert_eq!(
                bindings.summary_for(state, true),
                format!("w Next waiting  {plain}"),
                "{state:?}"
            );
        }
        assert_eq!(
            bindings.summary_for(SummaryState::Browse, true),
            "w Next waiting  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  s Settings  q Quit"
        );
        // Every other state is the same whatever waits.
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Input,
            SummaryState::QuickPrompt,
            SummaryState::NewSession,
            SummaryState::NewSessionPrompt,
            SummaryState::ConfirmStop,
            SummaryState::CreateFailed,
        ] {
            assert_eq!(
                bindings.summary_for(state, true),
                bindings.summary_for(state, false),
                "{state:?}"
            );
        }
    }

    #[test]
    fn the_key_of_new_session_is_n() {
        assert_eq!(
            KeyBindings::default()
                .key_for(Action::NewSession)
                .as_deref(),
            Some("n")
        );
    }

    #[test]
    fn the_key_of_attach_is_enter_and_a_modified_enter_is_not_attach() {
        let bindings = KeyBindings::default();
        assert_eq!(bindings.key_for(Action::Attach).as_deref(), Some("Enter"));
        for modifiers in [
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
        ] {
            assert_eq!(action(KeyCode::Enter, modifiers), None, "{modifiers:?}");
        }
    }

    #[test]
    fn q_without_modifiers_is_quit() {
        let bindings = KeyBindings::default();
        let event = press(KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(bindings.action_for(&event), Some(Action::Quit));
    }

    #[test]
    fn shift_q_is_not_quit() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.action_for(&press(KeyCode::Char('Q'), KeyModifiers::SHIFT)),
            None
        );
        assert_eq!(
            bindings.action_for(&press(KeyCode::Char('Q'), KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn ctrl_c_is_force_quit_and_not_a_binding() {
        let event = press(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(is_force_quit(&event));
        assert_eq!(KeyBindings::default().action_for(&event), None);
        let bindings = KeyBindings::default();
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
            SummaryState::Input,
            SummaryState::QuickPrompt,
            SummaryState::NewSession,
            SummaryState::NewSessionIsolated,
            SummaryState::NewSessionPrompt,
            SummaryState::ConfirmRemove,
            SummaryState::ConfirmStop,
            SummaryState::ConfirmDelete,
            SummaryState::ConfirmDeleteDirty,
            SummaryState::ConfirmDeleteUnverified,
            SummaryState::CreateFailed,
        ] {
            assert!(
                !bindings.summary_for(state, true).contains("Ctrl+C"),
                "{state:?}"
            );
        }
    }

    #[test]
    fn plain_c_is_not_force_quit() {
        assert!(!is_force_quit(&press(
            KeyCode::Char('c'),
            KeyModifiers::NONE
        )));
    }

    #[test]
    fn non_press_kinds_do_nothing() {
        let bindings = KeyBindings::default();
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for code in [KeyCode::Char('a'), KeyCode::Char('X'), KeyCode::Up] {
                let event = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
                assert_eq!(bindings.action_for(&event), None, "{code:?} {kind:?}");
            }
            let q = KeyEvent::new_with_kind(KeyCode::Char('q'), KeyModifiers::NONE, kind);
            let ctrl_c = KeyEvent::new_with_kind(KeyCode::Char('c'), KeyModifiers::CONTROL, kind);
            assert_eq!(bindings.action_for(&q), None, "{kind:?}");
            assert!(!is_force_quit(&ctrl_c), "{kind:?}");
        }
    }

    #[test]
    fn bindings_are_identical_on_both_platforms() {
        // Everything above the test module, which itself needs a `cfg` attribute.
        let source = include_str!("keys.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(
            !production.contains("cfg("),
            "keys.rs must not branch on the platform"
        );
    }
}
