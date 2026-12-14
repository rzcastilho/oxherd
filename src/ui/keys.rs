//! Key bindings and key summary.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// What a key press asks the manager to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
}

impl Action {
    /// Word shown next to the key in the key summary.
    fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
        }
    }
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

    /// Text for the key summary: the character itself, or a name for other keys.
    fn describe(&self) -> String {
        match self.code {
            KeyCode::Char(c) => c.to_string(),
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
        Self {
            entries: vec![(
                KeyChord {
                    code: KeyCode::Char('q'),
                    modifiers: KeyModifiers::NONE,
                },
                Action::Quit,
            )],
        }
    }
}

impl KeyBindings {
    /// `<key> <label>` pairs separated by two spaces, e.g. `q Quit`.
    pub fn summary(&self) -> String {
        self.entries
            .iter()
            .map(|(chord, action)| format!("{} {}", chord.describe(), action.label()))
            .collect::<Vec<_>>()
            .join("  ")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn summary_is_exactly_q_quit() {
        assert_eq!(KeyBindings::default().summary(), "q Quit");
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
        assert!(!KeyBindings::default().summary().contains('c'));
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
