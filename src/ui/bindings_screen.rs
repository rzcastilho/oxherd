//! The Key bindings section of Settings: its rows, the capture of a new key, and the outcome of
//! each capture (research KB-06 to KB-08). Drawing is in `render.rs`; saving is the caller's.

use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

use super::keys::{Action, Key, KeyBindings};
use super::settings_screen::SettingsKey;
use crate::settings::Settings;

/// How long a capture waits for the new key (FR-006).
pub const CAPTURE_LIMIT: Duration = Duration::from_secs(5);

/// A row of the section: one of the eighteen actions, then Reset to defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingsRow {
    Action(Action),
    Reset,
}

impl BindingsRow {
    /// Every row, top to bottom.
    pub const ALL: [Self; 19] = [
        Self::Action(Action::SelectUp),
        Self::Action(Action::SelectDown),
        Self::Action(Action::Fold),
        Self::Action(Action::AddProject),
        Self::Action(Action::Rename),
        Self::Action(Action::NewSession),
        Self::Action(Action::QuickPrompt),
        Self::Action(Action::Attach),
        Self::Action(Action::NextWaiting),
        Self::Action(Action::Stop),
        Self::Action(Action::Remove),
        Self::Action(Action::Diagnostics),
        Self::Action(Action::Settings),
        Self::Action(Action::Help),
        Self::Action(Action::Quit),
        Self::Action(Action::Detach),
        Self::Action(Action::NextSession),
        Self::Action(Action::PreviousSession),
        Self::Reset,
    ];

    /// The position in [`BindingsRow::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|row| *row == self)
            .unwrap_or_default()
    }
}

/// A capture in progress: the action waiting for its new key, and when the wait ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    pub action: Action,
    pub deadline: Duration,
}

/// The open section (data-model.md `BindingsView`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingsView {
    pub selected: BindingsRow,
    pub capture: Option<Capture>,
    /// The last refusal or timeout, until the next key press.
    pub message: Option<String>,
}

impl Default for BindingsView {
    fn default() -> Self {
        Self::new()
    }
}

impl BindingsView {
    /// The section with Move up selected and no capture.
    pub fn new() -> Self {
        Self {
            selected: BindingsRow::Action(Action::SelectUp),
            capture: None,
            message: None,
        }
    }

    /// When the open capture ends, for `App::next_wake`.
    pub fn deadline(&self) -> Option<Duration> {
        self.capture.map(|capture| capture.deadline)
    }

    /// Ends a capture whose deadline has passed with M-KB-TIMEOUT; nothing changes.
    pub fn expire(&mut self, now: Duration, settings: &Settings) {
        let Some(capture) = self.capture.filter(|capture| now >= capture.deadline) else {
            return;
        };
        self.capture = None;
        let action = capture.action;
        self.message = Some(format!(
            "No key arrived within 5 seconds. Your terminal may not send that key; some modifier \
             combinations are kept by the macOS terminal or system. {} keeps {}. Press Enter to \
             try again, or choose a different key.",
            action.row_name(),
            old_keys(settings, action)
        ));
    }

    /// One key event at time `now`. Outside a capture Up and Down move, Enter and Space start a
    /// capture, Esc closes the section (`SettingsKey::Close` here means "leave the section") and
    /// every other key does nothing. During a capture the outcomes follow
    /// contracts/key-bindings-screen.md §4.
    pub fn key(&mut self, event: &KeyEvent, now: Duration, settings: &Settings) -> SettingsKey {
        if event.kind == KeyEventKind::Press {
            // Any press clears a shown message before it acts.
            self.message = None;
        }
        match self.capture {
            Some(capture) => self.captured(capture, event, settings),
            None => self.browse(event, now, settings),
        }
    }

    fn browse(&mut self, event: &KeyEvent, now: Duration, settings: &Settings) -> SettingsKey {
        if event.kind != KeyEventKind::Press || !event.modifiers.is_empty() {
            return SettingsKey::Nothing;
        }
        match event.code {
            KeyCode::Up => self.move_by(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::Enter | KeyCode::Char(' ') => match self.selected {
                BindingsRow::Action(action) => {
                    self.capture = Some(Capture {
                        action,
                        deadline: now + CAPTURE_LIMIT,
                    });
                }
                BindingsRow::Reset => return reset(settings),
            },
            KeyCode::Backspace | KeyCode::Delete => {
                // A clear attempt: no action is ever without a key (FR-007). The Reset row is
                // not an action row, so nothing happens there.
                if let BindingsRow::Action(action) = self.selected {
                    self.message = Some(format!(
                        "{} must always have a key. It keeps {}; press Enter on it and then \
                         another key to replace it.",
                        action.row_name(),
                        old_keys(settings, action)
                    ));
                }
            }
            KeyCode::Esc => return SettingsKey::Close,
            _ => {}
        }
        SettingsKey::Nothing
    }

    fn move_by(&mut self, step: isize) {
        let target = self.selected.index().checked_add_signed(step);
        if let Some(row) = target.and_then(|index| BindingsRow::ALL.get(index)) {
            self.selected = *row;
        }
    }

    /// The press that answers a capture. The first matching row of the contract wins; the
    /// capture ends with every outcome but an ignored event (C1).
    fn captured(&mut self, capture: Capture, event: &KeyEvent, settings: &Settings) -> SettingsKey {
        let Some(key) = Key::from_event(event) else {
            return SettingsKey::Nothing;
        };
        self.capture = None;
        let action = capture.action;
        let bindings = &settings.key_bindings;
        if key == Key::ESC {
            return SettingsKey::Nothing;
        }
        let old = old_keys(settings, action);
        if key == Key::CTRL_C {
            self.message = Some(format!(
                "Ctrl+C is reserved: it always quits the manager from the main screen. {} keeps \
                 {old}. Press Enter to choose another key.",
                action.row_name()
            ));
            return SettingsKey::Nothing;
        }
        // A host action is checked against the keys the agent needs and against the other host
        // actions, never against the main list (C-22).
        if action.is_host() && !key.is_host_capable() {
            self.message = Some(format!(
                "{} is a key the agent needs, so it cannot be {}. Choose a Ctrl or Alt \
                 combination or a function key F1\u{2013}F12. Nothing changed; {} keeps {old}.",
                key.describe(),
                action.row_name(),
                action.row_name()
            ));
            return SettingsKey::Nothing;
        }
        if bindings.keys_of(action).contains(key) {
            return SettingsKey::Nothing;
        }
        if let Some(holder) = host_holder_of(bindings, key, action) {
            self.message = Some(format!(
                "{} is used by {}. Nothing changed; {} keeps {old}. Choose another key, or give \
                 {} a different key first.",
                key.describe(),
                holder.row_name(),
                action.row_name(),
                holder.row_name()
            ));
            return SettingsKey::Nothing;
        }
        let holder = bindings.holder_of(key).filter(|_| action.is_main_list());
        if let Some(holder) = holder {
            self.message = Some(format!(
                "{} is used by {}. {} keeps {old}. Choose another key, or give {} a different key \
                 first.",
                key.describe(),
                holder.row_name(),
                action.row_name(),
                holder.row_name()
            ));
            return SettingsKey::Nothing;
        }
        SettingsKey::Change(Settings {
            key_bindings: bindings.with(action, key),
            ..*settings
        })
    }
}

/// The other host action that holds `key`, when `action` is a host action itself. A main-list
/// action never conflicts with a host key, and `holder_of` never returns one (C-22).
fn host_holder_of(bindings: &KeyBindings, key: Key, action: Action) -> Option<Action> {
    if !action.is_host() {
        return None;
    }
    Action::ALL
        .into_iter()
        .filter(|other| other.is_host() && *other != action)
        .find(|other| bindings.keys_of(*other).contains(key))
}

/// Reset to defaults: no confirmation and no message. Nothing changes, and so nothing is
/// written, when the set already is the defaults (FR-008, KB-16).
fn reset(settings: &Settings) -> SettingsKey {
    let defaults = KeyBindings::default();
    if settings.key_bindings == defaults {
        return SettingsKey::Nothing;
    }
    SettingsKey::Change(Settings {
        key_bindings: defaults,
        ..*settings
    })
}

/// The keys `action` holds now, as the messages write them (for example `Up / k`).
fn old_keys(settings: &Settings, action: Action) -> String {
    settings.key_bindings.keys_of(action).describe()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    use super::super::keys::{Action, Key, KeyBindings, Keys};
    use super::super::settings_screen::SettingsKey;
    use super::*;
    use crate::settings::Settings;

    const START: Duration = Duration::from_secs(100);

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ch(c: char) -> KeyEvent {
        press(KeyCode::Char(c))
    }

    /// A view with `action` selected.
    fn on(action: Action) -> BindingsView {
        let mut view = BindingsView::new();
        view.selected = BindingsRow::Action(action);
        view
    }

    /// A view with a capture open on `action`, started at `START`.
    fn capturing(action: Action, settings: &Settings) -> BindingsView {
        let mut view = on(action);
        assert_eq!(
            view.key(&press(KeyCode::Enter), START, settings),
            SettingsKey::Nothing
        );
        assert!(view.capture.is_some());
        view
    }

    fn remapped(action: Action, key: Key) -> Settings {
        let defaults = Settings::default();
        Settings {
            key_bindings: defaults.key_bindings.with(action, key),
            ..defaults
        }
    }

    fn plain(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn rows_are_the_eighteen_actions_then_reset() {
        assert_eq!(BindingsRow::ALL.len(), 19);
        for (row, action) in BindingsRow::ALL.iter().zip(Action::ALL) {
            assert_eq!(*row, BindingsRow::Action(action));
        }
        // Detach, Next session, Previous session, Reset (contracts/key-bindings.md §1).
        assert_eq!(BindingsRow::ALL[15], BindingsRow::Action(Action::Detach));
        assert_eq!(
            BindingsRow::ALL[16],
            BindingsRow::Action(Action::NextSession)
        );
        assert_eq!(
            BindingsRow::ALL[17],
            BindingsRow::Action(Action::PreviousSession)
        );
        assert_eq!(BindingsRow::ALL[18], BindingsRow::Reset);
        for (index, row) in BindingsRow::ALL.iter().enumerate() {
            assert_eq!(row.index(), index);
        }
        let view = BindingsView::new();
        assert_eq!(view.selected, BindingsRow::Action(Action::SelectUp));
        assert_eq!((view.capture, view.message), (None, None));
    }

    #[test]
    fn selection_starts_on_move_up_and_stops_at_ends() {
        let settings = Settings::default();
        let mut view = BindingsView::new();
        assert_eq!(view.selected, BindingsRow::Action(Action::SelectUp));
        assert_eq!(
            view.key(&press(KeyCode::Up), START, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.selected, BindingsRow::Action(Action::SelectUp));
        for row in BindingsRow::ALL.iter().skip(1) {
            assert_eq!(
                view.key(&press(KeyCode::Down), START, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.selected, *row);
        }
        view.key(&press(KeyCode::Down), START, &settings);
        assert_eq!(view.selected, BindingsRow::Reset);
        view.key(&press(KeyCode::Up), START, &settings);
        assert_eq!(view.selected, BindingsRow::Action(Action::PreviousSession));
    }

    #[test]
    fn esc_outside_a_capture_closes_the_section() {
        let mut view = BindingsView::new();
        assert_eq!(
            view.key(&press(KeyCode::Esc), START, &Settings::default()),
            SettingsKey::Close
        );
        view.selected = BindingsRow::Reset;
        assert_eq!(
            view.key(&press(KeyCode::Esc), START, &Settings::default()),
            SettingsKey::Close
        );
    }

    #[test]
    fn other_keys_do_nothing_outside_a_capture() {
        let settings = Settings::default();
        let mut view = on(Action::Fold);
        let before = view.clone();
        let mut events = vec![
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::ALT),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT),
            press(KeyCode::Tab),
            press(KeyCode::Left),
            press(KeyCode::F(5)),
        ];
        // `k` and `j` are not movement here, and neither is any main-list key.
        for c in ['k', 'j', 'q', 'S', 'X', 's', 'n', 'x', '?'] {
            events.push(ch(c));
            events.push(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT));
        }
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            events.push(KeyEvent::new_with_kind(
                KeyCode::Enter,
                KeyModifiers::NONE,
                kind,
            ));
            events.push(KeyEvent::new_with_kind(
                KeyCode::Down,
                KeyModifiers::NONE,
                kind,
            ));
        }
        for event in events {
            assert_eq!(
                view.key(&event, START, &settings),
                SettingsKey::Nothing,
                "{event:?}"
            );
            assert_eq!(view, before, "{event:?}");
        }
    }

    #[test]
    fn a_remapped_main_list_key_does_nothing_outside_a_capture() {
        let settings = remapped(Action::Stop, plain('x'));
        let mut view = on(Action::Fold);
        let before = view.clone();
        for event in [ch('x'), ch('S')] {
            assert_eq!(view.key(&event, START, &settings), SettingsKey::Nothing);
            assert_eq!(view, before);
        }
    }

    #[test]
    fn enter_and_space_start_a_capture_with_a_five_second_deadline() {
        assert_eq!(CAPTURE_LIMIT, Duration::from_secs(5));
        let settings = Settings::default();
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = on(Action::Stop);
            assert_eq!(view.deadline(), None);
            assert_eq!(
                view.key(&press(code), START, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(
                view.capture,
                Some(Capture {
                    action: Action::Stop,
                    deadline: START + CAPTURE_LIMIT,
                })
            );
            assert_eq!(view.deadline(), Some(START + CAPTURE_LIMIT));
            assert_eq!(view.selected, BindingsRow::Action(Action::Stop));
        }
    }

    #[test]
    fn enter_on_the_reset_row_starts_no_capture() {
        let settings = Settings::default();
        let mut view = BindingsView::new();
        view.selected = BindingsRow::Reset;
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            assert_eq!(
                view.key(&press(code), START, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.capture, None);
        }
    }

    #[test]
    fn ignored_keys_keep_the_capture_and_deadline() {
        let settings = Settings::default();
        let mut view = capturing(Action::Stop, &settings);
        let before = view.clone();
        let later = START + Duration::from_secs(3);
        let ignored = [
            // A modifier alone, a key outside the vocabulary, a release and a repeat.
            KeyEvent::new(
                KeyCode::Modifier(ratatui::crossterm::event::ModifierKeyCode::LeftShift),
                KeyModifiers::SHIFT,
            ),
            press(KeyCode::F(13)),
            press(KeyCode::CapsLock),
            KeyEvent::new_with_kind(
                KeyCode::Char('x'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ),
            KeyEvent::new_with_kind(KeyCode::Char('x'), KeyModifiers::NONE, KeyEventKind::Repeat),
        ];
        for event in ignored {
            assert_eq!(
                view.key(&event, later, &settings),
                SettingsKey::Nothing,
                "{event:?}"
            );
            assert_eq!(view, before, "{event:?}");
        }
        assert_eq!(view.deadline(), Some(START + CAPTURE_LIMIT));
    }

    #[test]
    fn esc_and_ctrl_bracket_cancel_silently() {
        let settings = Settings::default();
        for event in [
            press(KeyCode::Esc),
            KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL),
        ] {
            let mut view = capturing(Action::Stop, &settings);
            assert_eq!(view.key(&event, START, &settings), SettingsKey::Nothing);
            assert_eq!((view.capture, view.message.clone()), (None, None));
            assert_eq!(view.selected, BindingsRow::Action(Action::Stop));
            // The section stays open: the next Esc closes it.
            assert_eq!(
                view.key(&press(KeyCode::Esc), START, &settings),
                SettingsKey::Close
            );
        }
    }

    #[test]
    fn own_key_is_accepted_without_change() {
        let settings = Settings::default();
        // Stop holds `S`; Shift+s is the same key.
        let mut view = capturing(Action::Stop, &settings);
        assert_eq!(view.key(&ch('S'), START, &settings), SettingsKey::Nothing);
        assert_eq!((view.capture, view.message), (None, None));
        // Move up holds `Up` and `k`: pressing `k` keeps both.
        let mut view = capturing(Action::SelectUp, &settings);
        assert_eq!(view.key(&ch('k'), START, &settings), SettingsKey::Nothing);
        assert_eq!((view.capture, view.message), (None, None));
        assert_eq!(
            settings.key_bindings.keys_of(Action::SelectUp).describe(),
            "Up / k"
        );
    }

    #[test]
    fn a_free_key_replaces_the_keys_of_the_action_with_exactly_that_one() {
        let settings = Settings::default();
        let mut view = capturing(Action::Stop, &settings);
        let outcome = view.key(&ch('x'), START, &settings);
        let SettingsKey::Change(next) = outcome else {
            panic!("a free key must change the binding, got {outcome:?}");
        };
        assert_eq!(
            next.key_bindings.keys_of(Action::Stop),
            Keys::one(plain('x'))
        );
        // Nothing else changed.
        assert_eq!(next, remapped(Action::Stop, plain('x')));
        assert_eq!(view.capture, None);
        assert_eq!(view.message, None);
        assert_eq!(next.key_bindings.validate(), Ok(()));
    }

    #[test]
    fn remap_replaces_both_default_keys_of_move_up() {
        let settings = Settings::default();
        let mut view = capturing(Action::SelectUp, &settings);
        let SettingsKey::Change(next) = view.key(&ch('u'), START, &settings) else {
            panic!("a free key must change the binding");
        };
        assert_eq!(
            next.key_bindings.keys_of(Action::SelectUp),
            Keys::one(plain('u'))
        );
        assert_eq!(next.key_bindings.keys_of(Action::SelectUp).second, None);
        assert_eq!(
            next.key_bindings.keys_of(Action::SelectDown),
            KeyBindings::default().keys_of(Action::SelectDown)
        );
    }

    #[test]
    fn backspace_and_del_are_ordinary_keys_during_a_capture() {
        let settings = Settings::default();
        for code in [KeyCode::Backspace, KeyCode::Delete] {
            let mut view = capturing(Action::Fold, &settings);
            let SettingsKey::Change(next) = view.key(&press(code), START, &settings) else {
                panic!("{code:?} must be bindable during a capture");
            };
            assert_eq!(next.key_bindings.first_key(Action::Fold).code, code);
        }
    }

    #[test]
    fn a_key_held_by_another_action_never_changes_the_set() {
        // The refusal messages arrive with the refusals; until then the capture still ends with
        // nothing changed, so no sequence of keys can put one key on two actions.
        let settings = Settings::default();
        let mut view = capturing(Action::Stop, &settings);
        assert_eq!(view.key(&ch('X'), START, &settings), SettingsKey::Nothing);
        assert_eq!(view.capture, None);
        let mut view = capturing(Action::Stop, &settings);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(view.key(&ctrl_c, START, &settings), SettingsKey::Nothing);
        assert_eq!(view.capture, None);
    }

    #[test]
    fn every_press_clears_a_shown_message() {
        let settings = Settings::default();
        for event in [
            press(KeyCode::Down),
            press(KeyCode::Enter),
            press(KeyCode::Tab),
            ch('x'),
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let mut view = on(Action::Fold);
            view.message = Some("shown".to_string());
            view.key(&event, START, &settings);
            assert_eq!(view.message, None, "{event:?}");
        }
        // A clear attempt replaces the shown message with its own.
        let mut view = on(Action::Fold);
        view.message = Some("shown".to_string());
        view.key(&press(KeyCode::Backspace), START, &settings);
        assert!(
            view.message
                .as_deref()
                .is_some_and(|text| text.starts_with("Fold must always have a key.")),
            "{:?}",
            view.message
        );
        // A press during a capture clears it too, and an ignored release does not.
        let mut view = capturing(Action::Fold, &settings);
        view.message = Some("shown".to_string());
        view.key(
            &KeyEvent::new_with_kind(
                KeyCode::Char('x'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ),
            START,
            &settings,
        );
        assert_eq!(view.message, Some("shown".to_string()));
        view.key(&ch('x'), START, &settings);
        assert_eq!(view.message, None);
    }

    /// The plain text of a conflict message (contracts/key-bindings-screen.md §5).
    fn conflict_text(key: &str, holder: &str, selected: &str, old: &str) -> String {
        format!(
            "{key} is used by {holder}. {selected} keeps {old}. Choose another key, or give \
             {holder} a different key first."
        )
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn alt(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
    }

    /// Presses `event` during a capture of `action` and returns the view after it.
    fn refused_by(action: Action, event: KeyEvent, settings: &Settings) -> BindingsView {
        let mut view = capturing(action, settings);
        assert_eq!(
            view.key(&event, START, settings),
            SettingsKey::Nothing,
            "{action:?} {event:?}"
        );
        assert_eq!(view.capture, None, "{action:?} {event:?}");
        view
    }

    #[test]
    fn conflict_names_the_holder_and_changes_nothing() {
        let settings = Settings::default();
        let view = refused_by(Action::Stop, ch('X'), &settings);
        assert_eq!(
            view.message.as_deref(),
            Some(
                "X is used by Delete. Stop keeps S. Choose another key, or give Delete a different key first."
            )
        );
        assert_eq!(view.selected, BindingsRow::Action(Action::Stop));
        // The old key of a two-key action is written in full.
        let view = refused_by(Action::SelectUp, ch('X'), &settings);
        assert_eq!(
            view.message.as_deref(),
            Some(
                "X is used by Delete. Move up keeps Up / k. Choose another key, or give Delete a different key first."
            )
        );
    }

    #[test]
    fn every_pair_of_main_list_actions_conflicts() {
        let settings = Settings::default();
        let bindings = settings.key_bindings;
        let main_list: Vec<Action> = Action::ALL
            .into_iter()
            .filter(|action| action.is_main_list())
            .collect();
        let mut pairs = 0;
        for action in &main_list {
            for holder in main_list.iter().filter(|holder| *holder != action) {
                // Every key the holder has, so both keys of Move up and Move down are covered.
                for key in bindings.keys_of(*holder).iter() {
                    let event = KeyEvent::new(key.code, key.modifiers);
                    let view = refused_by(*action, event, &settings);
                    let expected = conflict_text(
                        &key.describe(),
                        holder.row_name(),
                        action.row_name(),
                        &bindings.keys_of(*action).describe(),
                    );
                    assert_eq!(view.message, Some(expected), "{action:?} on {holder:?}");
                }
                pairs += 1;
            }
        }
        assert_eq!(pairs, 15 * 14);
    }

    #[test]
    fn a_conflict_uses_the_keys_in_force() {
        // Stop moved to `x`: `S` is free for Delete, and `x` now conflicts with Stop.
        let settings = remapped(Action::Stop, plain('x'));
        let mut view = capturing(Action::Remove, &settings);
        let SettingsKey::Change(next) = view.key(&ch('S'), START, &settings) else {
            panic!("S is free once Stop moved to x");
        };
        assert_eq!(next.key_bindings.first_key(Action::Remove), plain('S'));
        let view = refused_by(Action::Remove, ch('x'), &settings);
        assert_eq!(
            view.message,
            Some(conflict_text("x", "Stop", "Delete", "X"))
        );
    }

    #[test]
    fn ctrl_c_in_capture_is_reserved() {
        let settings = Settings::default();
        for action in Action::ALL {
            let view = refused_by(action, ctrl('c'), &settings);
            assert_eq!(
                view.message,
                Some(format!(
                    "Ctrl+C is reserved: it always quits the manager from the main screen. {} keeps {}. Press Enter to choose another key.",
                    action.row_name(),
                    settings.key_bindings.keys_of(action).describe()
                )),
                "{action:?}"
            );
        }
    }

    #[test]
    fn detach_refuses_agent_keys_with_message() {
        let settings = Settings::default();
        let named = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let refused: Vec<(KeyEvent, &str)> = vec![
            (ch('x'), "x"),
            (ch('X'), "X"),
            (ch(' '), "Space"),
            (named(KeyCode::Enter), "Enter"),
            (named(KeyCode::Tab), "Tab"),
            (named(KeyCode::Backspace), "Backspace"),
            (named(KeyCode::Delete), "Del"),
            (named(KeyCode::Up), "Up"),
            (named(KeyCode::Home), "Home"),
            (named(KeyCode::PageDown), "PageDown"),
            (named(KeyCode::Insert), "Insert"),
            (
                KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
                "Ctrl+Enter",
            ),
            (KeyEvent::new(KeyCode::Up, KeyModifiers::ALT), "Alt+Up"),
            (
                KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT),
                "Alt+Backspace",
            ),
            (ctrl('1'), "Ctrl+1"),
            (ctrl(';'), "Ctrl+;"),
            (alt('['), "Alt+["),
            (alt('O'), "Alt+O"),
            (alt('é'), "Alt+é"),
        ];
        for (event, text) in refused {
            let view = refused_by(Action::Detach, event, &settings);
            assert_eq!(
                view.message,
                Some(format!(
                    "{text} is a key the agent needs, so it cannot be Detach. Choose a Ctrl or Alt combination or a function key F1–F12. Nothing changed; Detach keeps Ctrl+]."
                )),
                "{event:?}"
            );
        }
    }

    #[test]
    fn detach_may_share_a_main_list_key() {
        // Stop holds Alt+d; Detach may take it too, and Stop keeps it.
        let settings = remapped(
            Action::Stop,
            Key {
                code: KeyCode::Char('d'),
                modifiers: KeyModifiers::ALT,
            },
        );
        let mut view = capturing(Action::Detach, &settings);
        let SettingsKey::Change(next) = view.key(&alt('d'), START, &settings) else {
            panic!("Detach is checked only against the Detach set");
        };
        assert_eq!(
            next.key_bindings.detach(),
            settings.key_bindings.first_key(Action::Stop)
        );
        assert_eq!(
            next.key_bindings.first_key(Action::Stop),
            settings.key_bindings.first_key(Action::Stop)
        );
        assert_eq!(next.key_bindings.validate(), Ok(()));
        // The other way round: a main-list action may take the Detach key.
        let mut view = capturing(Action::Stop, &Settings::default());
        let SettingsKey::Change(next) = view.key(&ctrl(']'), START, &Settings::default()) else {
            panic!("a main-list action is not checked against Detach");
        };
        assert_eq!(
            next.key_bindings.first_key(Action::Stop),
            next.key_bindings.detach()
        );
    }

    #[test]
    fn detach_accepts_ctrl_backslash_alt_d_f5() {
        let settings = Settings::default();
        for event in [
            ctrl('\\'),
            alt('d'),
            KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE),
        ] {
            let mut view = capturing(Action::Detach, &settings);
            let SettingsKey::Change(next) = view.key(&event, START, &settings) else {
                panic!("{event:?} can be Detach");
            };
            assert_eq!(
                next.key_bindings.detach(),
                Key::from_event(&event).expect("a named key")
            );
            assert_eq!(view.message, None);
        }
    }

    const HOST_ACTIONS: [Action; 3] =
        [Action::Detach, Action::NextSession, Action::PreviousSession];

    #[test]
    fn switch_keys_refuse_agent_keys_with_message() {
        let settings = Settings::default();
        let named = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let refused: Vec<(KeyEvent, &str)> = vec![
            (ch('x'), "x"),
            (ch(' '), "Space"),
            (named(KeyCode::Enter), "Enter"),
            (named(KeyCode::Up), "Up"),
            (ctrl('1'), "Ctrl+1"),
            (alt('['), "Alt+["),
            (alt('O'), "Alt+O"),
            (alt('é'), "Alt+é"),
        ];
        for action in [Action::NextSession, Action::PreviousSession] {
            for (event, text) in &refused {
                let view = refused_by(action, *event, &settings);
                assert_eq!(
                    view.message,
                    Some(format!(
                        "{text} is a key the agent needs, so it cannot be {row}. Choose a Ctrl or Alt combination or a function key F1–F12. Nothing changed; {row} keeps {old}.",
                        row = action.row_name(),
                        old = settings.key_bindings.keys_of(action).describe()
                    )),
                    "{action:?} {event:?}"
                );
            }
        }
    }

    #[test]
    fn a_host_key_held_by_another_host_action_is_refused_and_nothing_changes() {
        let settings = Settings::default();
        let bindings = settings.key_bindings;
        let mut pairs = 0;
        for action in HOST_ACTIONS {
            for holder in HOST_ACTIONS.into_iter().filter(|holder| *holder != action) {
                let key = bindings.first_key(holder);
                let event = KeyEvent::new(key.code, key.modifiers);
                let view = refused_by(action, event, &settings);
                assert_eq!(
                    view.message,
                    Some(format!(
                        "{key} is used by {holder_row}. Nothing changed; {row} keeps {old}. Choose another key, or give {holder_row} a different key first.",
                        key = key.describe(),
                        holder_row = holder.row_name(),
                        row = action.row_name(),
                        old = bindings.keys_of(action).describe()
                    )),
                    "{action:?} on {holder:?}"
                );
                pairs += 1;
            }
        }
        // `refused_by` asserts `SettingsKey::Nothing` for each: no change is saved (FR-016).
        assert_eq!(pairs, 6);
    }

    #[test]
    fn a_switch_key_may_share_a_main_list_key() {
        // C-22: `n` is host-capable only with a modifier, so share `Alt+n`: New session takes it
        // and Next session takes it too, and each keeps it.
        let settings = remapped(Action::NewSession, Key::parse("Alt+n").unwrap());
        let mut view = capturing(Action::NextSession, &settings);
        let SettingsKey::Change(next) = view.key(&alt('n'), START, &settings) else {
            panic!("Next session is checked only against the host actions");
        };
        assert_eq!(
            next.key_bindings.first_key(Action::NextSession),
            Key::parse("Alt+n").unwrap()
        );
        assert_eq!(
            next.key_bindings.first_key(Action::NewSession),
            Key::parse("Alt+n").unwrap()
        );
        assert_eq!(next.key_bindings.validate(), Ok(()));
        // The main list keeps acting on it, and `holder_of` never names a host action.
        assert_eq!(
            next.key_bindings.holder_of(Key::parse("Alt+n").unwrap()),
            Some(Action::NewSession)
        );
        // The other way round: a main-list action may take a switch key.
        let defaults = Settings::default();
        let mut view = capturing(Action::Stop, &defaults);
        let SettingsKey::Change(next) = view.key(&alt('.'), START, &defaults) else {
            panic!("a main-list action is not checked against the host actions");
        };
        assert_eq!(
            next.key_bindings.first_key(Action::Stop),
            next.key_bindings.first_key(Action::NextSession)
        );
        assert_eq!(next.key_bindings.validate(), Ok(()));
    }

    #[test]
    fn a_plain_n_is_refused_for_next_session_and_the_main_list_keeps_it() {
        // Plain `n` is a key the agent needs, so Next session refuses it while New session keeps `n`.
        let settings = Settings::default();
        let view = refused_by(Action::NextSession, ch('n'), &settings);
        assert!(
            view.message
                .as_deref()
                .is_some_and(|text| text.starts_with("n is a key the agent needs"))
        );
        assert_eq!(
            settings.key_bindings.holder_of(plain('n')),
            Some(Action::NewSession)
        );
    }

    #[test]
    fn switch_keys_accept_a_free_host_key() {
        let settings = Settings::default();
        for (action, event) in [
            (
                Action::NextSession,
                KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE),
            ),
            (Action::NextSession, ctrl('\\')),
            (Action::PreviousSession, alt('d')),
            (
                Action::PreviousSession,
                KeyEvent::new(KeyCode::F(11), KeyModifiers::NONE),
            ),
        ] {
            let mut view = capturing(action, &settings);
            let SettingsKey::Change(next) = view.key(&event, START, &settings) else {
                panic!("{event:?} can be {action:?}");
            };
            assert_eq!(
                next.key_bindings.first_key(action),
                Key::from_event(&event).expect("a named key")
            );
            assert_eq!(next.key_bindings.validate(), Ok(()));
            assert_eq!(view.message, None);
        }
    }

    #[test]
    fn clear_attempts_are_refused_for_every_action() {
        let settings = Settings::default();
        for code in [KeyCode::Backspace, KeyCode::Delete] {
            for action in Action::ALL {
                let mut view = on(action);
                assert_eq!(
                    view.key(&press(code), START, &settings),
                    SettingsKey::Nothing
                );
                assert_eq!(
                    view.message,
                    Some(format!(
                        "{} must always have a key. It keeps {}; press Enter on it and then another key to replace it.",
                        action.row_name(),
                        settings.key_bindings.keys_of(action).describe()
                    )),
                    "{code:?} {action:?}"
                );
                // No capture starts, and the row stays selected.
                assert_eq!(view.capture, None);
                assert_eq!(view.selected, BindingsRow::Action(action));
            }
            // Nothing on the Reset row.
            let mut view = BindingsView::new();
            view.selected = BindingsRow::Reset;
            assert_eq!(
                view.key(&press(code), START, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.message, None);
        }
    }

    #[test]
    fn a_clear_attempt_with_a_modifier_does_nothing() {
        let mut view = on(Action::Fold);
        view.key(
            &KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT),
            START,
            &Settings::default(),
        );
        assert_eq!(view.message, None);
    }

    #[test]
    fn backspace_and_del_can_be_bound_during_capture() {
        let settings = Settings::default();
        for code in [KeyCode::Backspace, KeyCode::Delete] {
            let mut view = capturing(Action::Fold, &settings);
            let SettingsKey::Change(next) = view.key(&press(code), START, &settings) else {
                panic!("{code:?} must be bindable during a capture");
            };
            assert_eq!(next.key_bindings.first_key(Action::Fold).code, code);
            assert_eq!(view.message, None);
        }
    }

    #[test]
    fn timeout_message_names_the_action_and_old_key() {
        let settings = Settings::default();
        let mut view = capturing(Action::SelectUp, &settings);
        view.expire(START + CAPTURE_LIMIT, &settings);
        assert_eq!(view.capture, None);
        assert_eq!(
            view.message.as_deref(),
            Some(
                "No key arrived within 5 seconds. Your terminal may not send that key; some modifier combinations are kept by the macOS terminal or system. Move up keeps Up / k. Press Enter to try again, or choose a different key."
            )
        );
        assert_eq!(view.selected, BindingsRow::Action(Action::SelectUp));
        // The next key press clears it.
        view.key(&press(KeyCode::Down), START, &settings);
        assert_eq!(view.message, None);
    }

    #[test]
    fn a_capture_is_open_until_its_deadline() {
        let settings = Settings::default();
        let mut view = capturing(Action::Stop, &settings);
        let before = view.clone();
        view.expire(START + Duration::from_millis(4_999), &settings);
        assert_eq!(view, before);
        view.expire(START, &settings);
        assert_eq!(view, before);
        view.expire(START + Duration::from_millis(5_000), &settings);
        assert_eq!(view.capture, None);
        assert!(view.message.is_some());
        // Without a capture, expiring does nothing, and keeps a shown message.
        let after = view.clone();
        view.expire(START + Duration::from_secs(60), &settings);
        assert_eq!(view, after);
    }

    #[test]
    fn a_new_capture_starts_after_any_outcome() {
        let settings = Settings::default();
        // `None` is the timeout; every other outcome is one press: cancel, reserved, conflict,
        // own key, a free key.
        let outcomes = [
            Some(press(KeyCode::Esc)),
            Some(ctrl('c')),
            Some(ch('X')),
            Some(ch('S')),
            Some(ch('x')),
            None,
        ];
        for outcome in outcomes {
            let mut view = capturing(Action::Stop, &settings);
            match outcome {
                Some(event) => {
                    view.key(&event, START, &settings);
                }
                None => view.expire(START + CAPTURE_LIMIT, &settings),
            }
            assert_eq!(view.capture, None);
            let later = START + Duration::from_secs(20);
            view.key(&press(KeyCode::Enter), later, &settings);
            assert_eq!(
                view.capture,
                Some(Capture {
                    action: Action::Stop,
                    deadline: later + CAPTURE_LIMIT,
                })
            );
            assert_eq!(view.message, None);
        }
        // A Detach refusal too.
        let mut view = capturing(Action::Detach, &settings);
        view.key(&ch('x'), START, &settings);
        view.key(&press(KeyCode::Enter), START, &settings);
        assert!(view.capture.is_some());
    }

    /// A small deterministic generator, so a failing sequence replays.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, below: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(self.0 >> 33).unwrap_or_default() % below
        }
    }

    #[test]
    fn no_key_sequence_unbinds_an_action() {
        // The keys of the section: the defaults, a few free keys, the reserved keys, the keys
        // the agent needs, and the keys that clear.
        let pool: Vec<KeyEvent> = vec![
            press(KeyCode::Up),
            press(KeyCode::Down),
            press(KeyCode::Enter),
            press(KeyCode::Char(' ')),
            press(KeyCode::Backspace),
            press(KeyCode::Delete),
            press(KeyCode::Esc),
            press(KeyCode::Tab),
            press(KeyCode::F(5)),
            ch('k'),
            ch('j'),
            ch('f'),
            ch('a'),
            ch('r'),
            ch('n'),
            ch('p'),
            ch('w'),
            ch('S'),
            ch('X'),
            ch('s'),
            ch('?'),
            ch('q'),
            ch('x'),
            ch('z'),
            ctrl('c'),
            ctrl(']'),
            ctrl('\\'),
            ctrl('d'),
            alt('d'),
            alt('x'),
        ];
        for seed in [1_u64, 7, 42, 2026, 90_210] {
            let mut rng = Lcg(seed);
            let mut settings = Settings::default();
            let mut view = BindingsView::new();
            let mut now = START;
            for step in 0..600 {
                if rng.next(12) == 0 {
                    // The terminal went quiet.
                    now += CAPTURE_LIMIT;
                    view.expire(now, &settings);
                } else {
                    let event = pool[rng.next(pool.len())];
                    match view.key(&event, now, &settings) {
                        SettingsKey::Change(next) => settings = next,
                        SettingsKey::Close => view = BindingsView::new(),
                        SettingsKey::Nothing => {}
                    }
                }
                let bindings = settings.key_bindings;
                assert_eq!(bindings.validate(), Ok(()), "seed {seed} step {step}");
                for action in [
                    Action::Quit,
                    Action::Detach,
                    Action::NextSession,
                    Action::PreviousSession,
                ] {
                    assert!(
                        !bindings.keys_of(action).describe().is_empty(),
                        "seed {seed} step {step}"
                    );
                }
            }
        }
    }

    /// A set that differs from the defaults on three actions, Detach among them.
    fn customized() -> Settings {
        let mut settings = remapped(Action::Stop, plain('x'));
        settings.key_bindings = settings.key_bindings.with(Action::Fold, plain('o'));
        settings.key_bindings = settings
            .key_bindings
            .with(Action::Detach, Key::parse("F5").unwrap());
        settings
    }

    fn on_reset() -> BindingsView {
        let mut view = BindingsView::new();
        view.selected = BindingsRow::Reset;
        view
    }

    #[test]
    fn reset_row_changes_to_defaults_with_no_message() {
        let settings = customized();
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = on_reset();
            let SettingsKey::Change(next) = view.key(&press(code), START, &settings) else {
                panic!("{code:?} on Reset must change the bindings");
            };
            assert_eq!(next, Settings::default());
            assert_eq!(next.key_bindings, KeyBindings::default());
            assert_eq!(view.capture, None, "Reset opens no capture");
            assert_eq!(view.message, None);
            assert_eq!(view.selected, BindingsRow::Reset);
        }
    }

    #[test]
    fn reset_keeps_the_other_settings() {
        let mut settings = customized();
        settings.bell_enabled = !settings.bell_enabled;
        let mut view = on_reset();
        let SettingsKey::Change(next) = view.key(&press(KeyCode::Enter), START, &settings) else {
            panic!("Reset must change the bindings");
        };
        assert_eq!(next.key_bindings, KeyBindings::default());
        assert_eq!(next.bell_enabled, settings.bell_enabled);
    }

    #[test]
    fn reset_on_defaults_changes_nothing() {
        let settings = Settings::default();
        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = on_reset();
            assert_eq!(
                view.key(&press(code), START, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view, on_reset());
        }
    }

    #[test]
    fn backspace_and_del_on_reset_do_nothing() {
        for settings in [Settings::default(), customized()] {
            for code in [KeyCode::Backspace, KeyCode::Delete] {
                let mut view = on_reset();
                assert_eq!(
                    view.key(&press(code), START, &settings),
                    SettingsKey::Nothing
                );
                assert_eq!(view, on_reset(), "{code:?}");
            }
        }
    }

    #[test]
    fn first_run_shows_every_default_key() {
        // The FR-009 table, as the rows write it.
        let table = [
            (Action::SelectUp, "Up / k"),
            (Action::SelectDown, "Down / j"),
            (Action::Fold, "f"),
            (Action::AddProject, "a"),
            (Action::Rename, "r"),
            (Action::NewSession, "n"),
            (Action::QuickPrompt, "p"),
            (Action::Attach, "Enter"),
            (Action::NextWaiting, "w"),
            (Action::Stop, "S"),
            (Action::Remove, "X"),
            (Action::Diagnostics, "i"),
            (Action::Settings, "s"),
            (Action::Help, "?"),
            (Action::Quit, "q"),
            (Action::Detach, "Ctrl+]"),
            (Action::NextSession, "Alt+."),
            (Action::PreviousSession, "Alt+,"),
        ];
        let settings = Settings::default();
        assert_eq!(table.len(), Action::ALL.len());
        for (action, text) in table {
            assert_eq!(
                settings.key_bindings.keys_of(action).describe(),
                text,
                "{action:?}"
            );
        }
        // Reset from any set lands on the same table.
        let mut view = on_reset();
        let SettingsKey::Change(next) = view.key(&press(KeyCode::Enter), START, &customized())
        else {
            panic!("Reset must change the bindings");
        };
        for (action, text) in table {
            assert_eq!(next.key_bindings.keys_of(action).describe(), text);
        }
    }
}
