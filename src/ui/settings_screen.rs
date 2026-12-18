//! The Settings screen: which item is selected and what each key does there (research ST-04,
//! ST-05). Drawing is in `render.rs`; saving is the caller's, through the intent `key` returns.

use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::bindings_screen::BindingsView;
use super::input::TextInput;
use crate::adapters::SESSION_TOOLS;
use crate::sessions::ToolId;
use crate::settings::{HeartbeatError, HeartbeatMinutes, LimitError, SessionLimit, Settings};

/// The items of Settings, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsItem {
    Theme,
    Mouse,
    Bell,
    Animation,
    DefaultTool,
    DefaultIsolation,
    SessionLimit,
    KeyBindings,
    MainSession,
    MainEvents,
    Heartbeat,
}

impl SettingsItem {
    /// Every item, top to bottom.
    pub const ALL: [Self; 11] = [
        Self::Theme,
        Self::Mouse,
        Self::Bell,
        Self::Animation,
        Self::DefaultTool,
        Self::DefaultIsolation,
        Self::SessionLimit,
        Self::KeyBindings,
        Self::MainSession,
        Self::MainEvents,
        Self::Heartbeat,
    ];

    /// The text drawn before the value.
    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Mouse => "Mouse",
            Self::Bell => "Bell",
            Self::Animation => "Animation",
            Self::DefaultTool => "Default tool",
            Self::DefaultIsolation => "Default isolation",
            Self::SessionLimit => "Session limit",
            Self::KeyBindings => "Key bindings",
            Self::MainSession => "Main session",
            Self::MainEvents => "Main events",
            Self::Heartbeat => "Heartbeat",
        }
    }

    /// The name of the item in the messages that say a save failed.
    pub fn saved_name(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Mouse => "mouse",
            Self::Bell => "bell",
            Self::Animation => "animation",
            Self::DefaultTool => "default tool",
            Self::DefaultIsolation => "default isolation",
            Self::SessionLimit => "session limit",
            Self::KeyBindings => "key bindings",
            Self::MainSession => "main_session",
            Self::MainEvents => "main_events",
            Self::Heartbeat => "heartbeat_minutes",
        }
    }

    /// The position in [`SettingsItem::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|item| *item == self)
            .unwrap_or_default()
    }
}

/// What a key asks of the caller. A value returned by one key press and acted on at once, so the
/// size of `Settings` (it holds the fifteen key bindings) costs nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum SettingsKey {
    /// Nothing for the caller to do.
    Nothing,
    /// Leave Settings.
    Close,
    /// Save these settings and, once saved, use them.
    Change(Settings),
}

/// The open Settings screen (data-model.md `SettingsView`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsView {
    pub selected: SettingsItem,
    /// The number entry (session limit or heartbeat) while it is open.
    pub entry: Option<TextInput>,
    /// The message of a rejected entry, until the next key.
    pub error: Option<String>,
    /// The session tools that are installed, in `SESSION_TOOLS` order.
    pub installed: Vec<ToolId>,
    /// The Key bindings section while it is open; every key goes to it then.
    pub bindings: Option<BindingsView>,
}

impl SettingsView {
    /// Settings with Theme selected, for the session tools found installed.
    pub fn new(installed: Vec<ToolId>) -> Self {
        Self {
            selected: SettingsItem::Theme,
            entry: None,
            error: None,
            installed,
            bindings: None,
        }
    }

    /// One key press. Movement stops at the first and last item; Enter and Space change the
    /// selected item; Esc leaves. Every other key, `Ctrl+C` included, does nothing. While the
    /// number entry is open the keys edit it instead; while the Key bindings section is
    /// open it takes every key, at time `now`.
    pub fn key(&mut self, key: &KeyEvent, now: Duration, settings: &Settings) -> SettingsKey {
        if let Some(section) = &mut self.bindings {
            return match section.key(key, now, settings) {
                SettingsKey::Close => {
                    self.bindings = None;
                    SettingsKey::Nothing
                }
                other => other,
            };
        }
        if key.kind != KeyEventKind::Press {
            return SettingsKey::Nothing;
        }
        // Any key clears a shown rejection before it acts.
        self.error = None;
        if self.entry.is_some() {
            return self.entry_key(key, settings);
        }
        if !key.modifiers.is_empty() {
            return SettingsKey::Nothing;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_by(-1);
                SettingsKey::Nothing
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_by(1);
                SettingsKey::Nothing
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.change(settings),
            KeyCode::Esc => SettingsKey::Close,
            _ => SettingsKey::Nothing,
        }
    }

    fn move_by(&mut self, step: isize) {
        let target = self.selected.index().checked_add_signed(step);
        if let Some(item) = target.and_then(|index| SettingsItem::ALL.get(index)) {
            self.selected = *item;
        }
    }

    /// The settings after Enter or Space on the selected item. Session limit and Heartbeat open
    /// the entry.
    fn change(&mut self, settings: &Settings) -> SettingsKey {
        let mut next = *settings;
        match self.selected {
            SettingsItem::Theme => next.theme = settings.theme.next(),
            SettingsItem::Mouse => next.mouse_enabled = !settings.mouse_enabled,
            SettingsItem::Bell => next.bell_enabled = !settings.bell_enabled,
            SettingsItem::Animation => next.animation = !settings.animation,
            SettingsItem::MainSession => next.main_session = !settings.main_session,
            SettingsItem::MainEvents => next.main_events = !settings.main_events,
            SettingsItem::DefaultIsolation => next.default_isolation = !settings.default_isolation,
            SettingsItem::DefaultTool => match self.next_tool(settings.default_tool) {
                Some(tool) => next.default_tool = Some(tool),
                None => return SettingsKey::Nothing,
            },
            SettingsItem::SessionLimit => {
                self.entry = Some(TextInput::with_text(
                    settings.session_limit.get().to_string(),
                ));
                return SettingsKey::Nothing;
            }
            SettingsItem::Heartbeat => {
                self.entry = Some(TextInput::with_text(
                    settings.heartbeat_minutes.get().to_string(),
                ));
                return SettingsKey::Nothing;
            }
            SettingsItem::KeyBindings => {
                self.bindings = Some(BindingsView::new());
                return SettingsKey::Nothing;
            }
        }
        SettingsKey::Change(next)
    }

    /// The tool a step on Default tool stores (research ST-10): the one after the tool shown, in
    /// `SESSION_TOOLS` order with wrap. From `None` the tool shown is the first installed one;
    /// with none installed the first session tool is stored. `None` only when there is no
    /// session tool at all.
    fn next_tool(&self, chosen: Option<ToolId>) -> Option<ToolId> {
        let order = session_tool_ids();
        let shown = chosen.or_else(|| self.installed.first().copied());
        let at = shown.and_then(|tool| order.iter().position(|id| *id == tool));
        match at {
            Some(at) => order.get((at + 1) % order.len()).copied(),
            None => order.first().copied(),
        }
    }

    /// Replace the installed session tools after a lookup (research ST-14).
    pub fn set_installed(&mut self, installed: Vec<ToolId>) {
        self.installed = installed;
    }

    /// One key with the session-limit or heartbeat entry open. Any printable character is typed
    /// and checked on Enter (A-ST5); a rejected entry stays open under the message.
    fn entry_key(&mut self, key: &KeyEvent, settings: &Settings) -> SettingsKey {
        let Some(entry) = self.entry.as_mut() else {
            return SettingsKey::Nothing;
        };
        let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
        match key.code {
            KeyCode::Char(c) if plain => entry.insert_char(c),
            KeyCode::Backspace if key.modifiers.is_empty() => entry.backspace(),
            KeyCode::Esc if key.modifiers.is_empty() => self.entry = None,
            KeyCode::Enter if key.modifiers.is_empty() => {
                let saved = match self.selected {
                    SettingsItem::Heartbeat => match HeartbeatMinutes::parse(&entry.text) {
                        Ok(minutes) => Ok(Settings {
                            heartbeat_minutes: minutes,
                            ..*settings
                        }),
                        Err(HeartbeatError) => Err(heartbeat_message(settings.heartbeat_minutes)),
                    },
                    _ => match SessionLimit::parse(&entry.text) {
                        Ok(limit) => Ok(Settings {
                            session_limit: limit,
                            ..*settings
                        }),
                        Err(LimitError) => Err(limit_message(settings.session_limit)),
                    },
                };
                return match saved {
                    Ok(next) => {
                        self.entry = None;
                        SettingsKey::Change(next)
                    }
                    Err(message) => {
                        self.error = Some(message);
                        SettingsKey::Nothing
                    }
                };
            }
            _ => {}
        }
        SettingsKey::Nothing
    }

    /// The value drawn for `item` (contracts/settings-screen.md §2).
    pub fn value_text(&self, item: SettingsItem, settings: &Settings) -> String {
        match item {
            SettingsItem::Theme => settings.theme.as_str().to_string(),
            SettingsItem::Mouse => on_off(settings.mouse_enabled).to_string(),
            SettingsItem::Bell => on_off(settings.bell_enabled).to_string(),
            SettingsItem::Animation => on_off(settings.animation).to_string(),
            SettingsItem::DefaultTool => self.tool_text(settings.default_tool),
            SettingsItem::DefaultIsolation => on_off(settings.default_isolation).to_string(),
            SettingsItem::SessionLimit => settings.session_limit.get().to_string(),
            SettingsItem::KeyBindings => String::new(),
            SettingsItem::MainSession => {
                format!("{} (applies at next launch)", on_off(settings.main_session))
            }
            SettingsItem::MainEvents => on_off(settings.main_events).to_string(),
            SettingsItem::Heartbeat if settings.heartbeat_minutes.is_off() => "0 (off)".to_string(),
            SettingsItem::Heartbeat => format!("{} min", settings.heartbeat_minutes.get()),
        }
    }

    fn tool_text(&self, chosen: Option<ToolId>) -> String {
        match chosen {
            None => match self.installed.first() {
                Some(tool) => format!("{} (automatic)", tool.display_name()),
                None => "unavailable (no supported tool is installed)".to_string(),
            },
            Some(tool) if self.installed.contains(&tool) => tool.display_name().to_string(),
            Some(tool) => format!("{} (not installed)", tool.display_name()),
        }
    }
}

/// The session tools in the order Settings and the form cycle through them.
pub fn session_tool_ids() -> Vec<ToolId> {
    SESSION_TOOLS
        .iter()
        .filter_map(|tool| ToolId::parse(tool.id()))
        .collect()
}

/// M-SET-LIMIT: the entry is not a limit, and what the limit stays.
fn limit_message(old: SessionLimit) -> String {
    format!(
        "Session limit must be a whole number from 1 to 9999. The limit stays {}. \
         Type a number from 1 to 9999 and press Enter, or press Esc to cancel.",
        old.get()
    )
}

/// M-SET-HEARTBEAT: the entry is not a number of minutes, and what the heartbeat stays.
fn heartbeat_message(old: HeartbeatMinutes) -> String {
    format!(
        "Heartbeat must be a whole number of minutes from 0 to 1440. It stays {}. \
         Type a number from 0 to 1440 and press Enter, or press Esc to cancel.",
        old.get()
    )
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::settings::ThemeChoice;
    use crate::ui::bindings_screen::BindingsRow;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn both_installed() -> SettingsView {
        SettingsView::new(session_tool_ids())
    }

    fn select(view: &mut SettingsView, item: SettingsItem) {
        view.selected = item;
    }

    #[test]
    fn selection_starts_on_theme() {
        assert_eq!(both_installed().selected, SettingsItem::Theme);
    }

    #[test]
    fn movement_stops_at_the_first_and_last_item() {
        let settings = Settings::default();
        let mut view = both_installed();
        for key in [KeyCode::Up, KeyCode::Char('k')] {
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.selected, SettingsItem::Theme);
        }
        let down = [KeyCode::Down, KeyCode::Char('j')];
        for (step, item) in SettingsItem::ALL.iter().enumerate().skip(1) {
            assert_eq!(
                view.key(&press(down[step % 2]), Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.selected, *item);
        }
        for key in down {
            view.key(&press(key), Duration::ZERO, &settings);
            assert_eq!(view.selected, SettingsItem::Heartbeat);
        }
        view.key(&press(KeyCode::Up), Duration::ZERO, &settings);
        assert_eq!(view.selected, SettingsItem::MainEvents);
        view.key(&press(KeyCode::Char('k')), Duration::ZERO, &settings);
        assert_eq!(view.selected, SettingsItem::MainSession);
    }

    #[test]
    fn all_has_eleven_items_with_animation_after_bell_and_the_event_items_last() {
        assert_eq!(SettingsItem::ALL.len(), 11);
        assert_eq!(
            SettingsItem::Animation.index(),
            SettingsItem::Bell.index() + 1
        );
        assert_eq!(SettingsItem::Animation.label(), "Animation");
        assert_eq!(SettingsItem::Animation.saved_name(), "animation");
        let off = Settings {
            animation: false,
            ..Settings::default()
        };
        assert_eq!(
            both_installed().value_text(SettingsItem::Animation, &Settings::default()),
            "on"
        );
        assert_eq!(
            both_installed().value_text(SettingsItem::Animation, &off),
            "off"
        );
        assert_eq!(
            SettingsItem::ALL,
            [
                SettingsItem::Theme,
                SettingsItem::Mouse,
                SettingsItem::Bell,
                SettingsItem::Animation,
                SettingsItem::DefaultTool,
                SettingsItem::DefaultIsolation,
                SettingsItem::SessionLimit,
                SettingsItem::KeyBindings,
                SettingsItem::MainSession,
                SettingsItem::MainEvents,
                SettingsItem::Heartbeat,
            ]
        );
        assert_eq!(SettingsItem::MainSession.index(), 8);
        assert_eq!(SettingsItem::MainEvents.index(), 9);
        assert_eq!(SettingsItem::Heartbeat.index(), 10);
        assert_eq!(SettingsItem::KeyBindings.index(), 7);
        assert_eq!(SettingsItem::KeyBindings.label(), "Key bindings");
        assert_eq!(SettingsItem::KeyBindings.saved_name(), "key bindings");
        assert_eq!(
            both_installed().value_text(SettingsItem::KeyBindings, &Settings::default()),
            ""
        );
        assert_eq!(SettingsItem::Mouse.index(), 1);
        let settings = Settings::default();
        let mut view = both_installed();
        view.key(&press(KeyCode::Down), Duration::ZERO, &settings);
        assert_eq!(view.selected, SettingsItem::Mouse);
        view.key(&press(KeyCode::Down), Duration::ZERO, &settings);
        assert_eq!(view.selected, SettingsItem::Bell);
    }

    #[test]
    fn mouse_label_saved_name_and_value_text() {
        assert_eq!(SettingsItem::Mouse.label(), "Mouse");
        assert_eq!(SettingsItem::Mouse.saved_name(), "mouse");
        let view = both_installed();
        let on = Settings::default();
        let off = Settings {
            mouse_enabled: false,
            ..on
        };
        assert_eq!(view.value_text(SettingsItem::Mouse, &on), "on");
        assert_eq!(view.value_text(SettingsItem::Mouse, &off), "off");
    }

    #[test]
    fn enter_and_space_toggle_mouse() {
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            let settings = Settings::default();
            select(&mut view, SettingsItem::Mouse);
            let off = Settings {
                mouse_enabled: false,
                ..settings
            };
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Change(off)
            );
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &off),
                SettingsKey::Change(settings)
            );
            assert_eq!(view.selected, SettingsItem::Mouse);
        }
    }

    #[test]
    fn enter_and_space_cycle_the_theme() {
        let mut view = both_installed();
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut settings = Settings::default();
            for expected in [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System] {
                let SettingsKey::Change(next) = view.key(&press(key), Duration::ZERO, &settings)
                else {
                    panic!("{key:?} on Theme must change it");
                };
                assert_eq!(next.theme, expected);
                assert_eq!(
                    Settings {
                        theme: expected,
                        ..settings
                    },
                    next
                );
                settings = next;
            }
        }
    }

    #[test]
    fn enter_and_space_toggle_bell_and_default_isolation() {
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            let settings = Settings::default();
            select(&mut view, SettingsItem::Bell);
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Change(Settings {
                    bell_enabled: false,
                    ..settings
                })
            );
            let off = Settings {
                bell_enabled: false,
                ..settings
            };
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &off),
                SettingsKey::Change(settings)
            );
            select(&mut view, SettingsItem::DefaultIsolation);
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Change(Settings {
                    default_isolation: false,
                    ..settings
                })
            );
        }
    }

    #[test]
    fn esc_closes() {
        let mut view = both_installed();
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &Settings::default()),
            SettingsKey::Close
        );
    }

    #[test]
    fn every_other_key_does_nothing() {
        let settings = Settings::default();
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        let mut view = both_installed();
        assert_eq!(
            view.key(&ctrl_c, Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        for c in ['n', 'q', 'S', 'X', 'w', 's', 'a', 'x'] {
            for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
                let event = KeyEvent::new(KeyCode::Char(c), modifiers);
                assert_eq!(
                    view.key(&event, Duration::ZERO, &settings),
                    SettingsKey::Nothing,
                    "{c}"
                );
            }
        }
        for code in [
            KeyCode::Tab,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Backspace,
        ] {
            assert_eq!(
                view.key(&press(code), Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
        }
        // A modified Enter, Space or Esc is not the plain key.
        for code in [KeyCode::Enter, KeyCode::Char(' '), KeyCode::Esc] {
            let event = KeyEvent::new(code, KeyModifiers::CONTROL);
            assert_eq!(
                view.key(&event, Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
        }
        // Releases and repeats of a key do nothing.
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = KeyEvent::new_with_kind(KeyCode::Esc, KeyModifiers::NONE, kind);
            assert_eq!(
                view.key(&event, Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
        }
        assert_eq!(view.selected, SettingsItem::Theme);
    }

    fn tool_after(view: &mut SettingsView, settings: &Settings, key: KeyCode) -> Option<ToolId> {
        match view.key(&press(key), Duration::ZERO, settings) {
            SettingsKey::Change(next) => next.default_tool,
            other => panic!("expected a change, got {other:?}"),
        }
    }

    #[test]
    fn default_tool_steps_in_session_tool_order_with_wrap() {
        let mut view = both_installed();
        select(&mut view, SettingsItem::DefaultTool);
        let mut settings = Settings {
            default_tool: Some(ToolId::ClaudeCode),
            ..Settings::default()
        };
        for (key, expected) in [
            (KeyCode::Enter, ToolId::Antigravity),
            (KeyCode::Char(' '), ToolId::ClaudeCode),
            (KeyCode::Enter, ToolId::Antigravity),
        ] {
            let tool = tool_after(&mut view, &settings, key);
            assert_eq!(tool, Some(expected));
            settings.default_tool = tool;
        }
        assert_eq!(view.selected, SettingsItem::DefaultTool);
        assert_eq!(view.entry, None);
    }

    #[test]
    fn from_none_it_stores_the_tool_after_the_one_shown_automatic() {
        let mut view = both_installed();
        select(&mut view, SettingsItem::DefaultTool);
        let settings = Settings::default();
        // "(automatic)" shows Claude Code, so the first step stores Antigravity.
        assert_eq!(
            tool_after(&mut view, &settings, KeyCode::Enter),
            Some(ToolId::Antigravity)
        );
        let mut only_antigravity = SettingsView::new(vec![ToolId::Antigravity]);
        select(&mut only_antigravity, SettingsItem::DefaultTool);
        assert_eq!(
            tool_after(&mut only_antigravity, &settings, KeyCode::Enter),
            Some(ToolId::ClaudeCode)
        );
    }

    #[test]
    fn from_none_with_no_tool_installed_it_stores_the_first_session_tool() {
        let mut view = SettingsView::new(Vec::new());
        select(&mut view, SettingsItem::DefaultTool);
        assert_eq!(
            tool_after(&mut view, &Settings::default(), KeyCode::Enter),
            Some(session_tool_ids()[0])
        );
    }

    #[test]
    fn a_chosen_default_tool_never_goes_back_to_none() {
        for installed in [session_tool_ids(), Vec::new()] {
            let mut view = SettingsView::new(installed);
            select(&mut view, SettingsItem::DefaultTool);
            let mut settings = Settings::default();
            for _ in 0..5 {
                let tool = tool_after(&mut view, &settings, KeyCode::Enter);
                assert!(tool.is_some());
                settings.default_tool = tool;
            }
        }
    }

    #[test]
    fn the_installed_tools_can_be_replaced_after_a_tool_change() {
        let mut view = SettingsView::new(Vec::new());
        let settings = Settings::default();
        assert_eq!(
            view.value_text(SettingsItem::DefaultTool, &settings),
            "unavailable (no supported tool is installed)"
        );
        view.set_installed(session_tool_ids());
        assert_eq!(
            view.value_text(SettingsItem::DefaultTool, &settings),
            "Claude Code (automatic)"
        );
    }

    fn limit_settings(limit: &str) -> Settings {
        Settings {
            session_limit: SessionLimit::parse(limit).unwrap(),
            ..Settings::default()
        }
    }

    fn open_entry(settings: &Settings) -> SettingsView {
        let mut view = both_installed();
        select(&mut view, SettingsItem::SessionLimit);
        assert_eq!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, settings),
            SettingsKey::Nothing
        );
        view
    }

    fn type_text(view: &mut SettingsView, settings: &Settings, text: &str) {
        for c in text.chars() {
            assert_eq!(
                view.key(&press(KeyCode::Char(c)), Duration::ZERO, settings),
                SettingsKey::Nothing
            );
        }
    }

    fn message(old: usize) -> String {
        format!(
            "Session limit must be a whole number from 1 to 9999. The limit stays {old}. \
             Type a number from 1 to 9999 and press Enter, or press Esc to cancel."
        )
    }

    #[test]
    fn enter_and_space_open_the_entry_with_the_current_limit() {
        let settings = limit_settings("42");
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            select(&mut view, SettingsItem::SessionLimit);
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.entry, Some(TextInput::with_text("42".to_string())));
            assert_eq!(view.entry.as_ref().map(|entry| entry.cursor), Some(2));
            assert_eq!(view.error, None);
            assert_eq!(view.selected, SettingsItem::SessionLimit);
        }
    }

    #[test]
    fn entry_edits_insert_at_the_cursor_and_backspace_deletes() {
        let settings = limit_settings("10");
        let mut view = open_entry(&settings);
        view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
        view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
        view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
        type_text(&mut view, &settings, "7a");
        let shifted = KeyEvent::new(KeyCode::Char('B'), KeyModifiers::SHIFT);
        assert_eq!(
            view.key(&shifted, Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        let entry = view.entry.as_ref().unwrap();
        assert_eq!((entry.text.as_str(), entry.cursor), ("7aB", 3));
        // Space is text in the entry, not a confirm.
        type_text(&mut view, &settings, " ");
        assert_eq!(view.entry.as_ref().unwrap().text, "7aB ");
        assert_eq!(view.selected, SettingsItem::SessionLimit);
    }

    #[test]
    fn a_valid_entry_is_saved_and_closes() {
        for (text, value) in [("7", "7"), ("9999", "9999"), ("007", "7"), ("1", "1")] {
            let settings = limit_settings("10");
            let mut view = open_entry(&settings);
            for _ in 0..2 {
                view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
            }
            type_text(&mut view, &settings, text);
            assert_eq!(
                view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
                SettingsKey::Change(limit_settings(value)),
                "{text}"
            );
            assert_eq!(view.entry, None);
            assert_eq!(view.error, None);
        }
    }

    #[test]
    fn an_unchanged_entry_is_saved_as_the_same_limit() {
        let settings = limit_settings("42");
        let mut view = open_entry(&settings);
        assert_eq!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
            SettingsKey::Change(settings)
        );
        assert_eq!(view.entry, None);
    }

    #[test]
    fn invalid_limit_entry_shows_message_and_keeps_limit() {
        let settings = limit_settings("10");
        for text in ["", "0", "10000", "abc", "99999999999999999999"] {
            let mut view = open_entry(&settings);
            for _ in 0..2 {
                view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
            }
            type_text(&mut view, &settings, text);
            assert_eq!(
                view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
                SettingsKey::Nothing,
                "{text:?}"
            );
            assert_eq!(view.error, Some(message(10)), "{text:?}");
            // The entry stays open with its text; the limit is the caller's and unchanged.
            let entry = view.entry.as_ref().unwrap();
            assert_eq!(entry.text, text);
            assert_eq!(entry.cursor, text.chars().count());
            assert_eq!(view.value_text(SettingsItem::SessionLimit, &settings), "10");
        }
    }

    #[test]
    fn the_rejection_names_the_old_limit() {
        let settings = limit_settings("3");
        let mut view = open_entry(&settings);
        type_text(&mut view, &settings, "x");
        view.key(&press(KeyCode::Enter), Duration::ZERO, &settings);
        assert_eq!(view.error, Some(message(3)));
    }

    #[test]
    fn any_key_clears_the_error_before_it_acts() {
        let settings = limit_settings("10");
        let rejected = || {
            let mut view = open_entry(&settings);
            type_text(&mut view, &settings, "x");
            view.key(&press(KeyCode::Enter), Duration::ZERO, &settings);
            assert!(view.error.is_some());
            view
        };
        // A typing key clears it and then types.
        let mut view = rejected();
        view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
        assert_eq!(view.error, None);
        assert_eq!(view.entry.as_ref().unwrap().text, "10");
        // A key that does nothing clears it too.
        let mut view = rejected();
        view.key(&press(KeyCode::Tab), Duration::ZERO, &settings);
        assert_eq!(view.error, None);
        assert_eq!(view.entry.as_ref().unwrap().text, "10x");
        // Enter clears it and validates again: still invalid, so the message is back.
        let mut view = rejected();
        assert_eq!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.error, Some(message(10)));
        // Esc clears it and cancels.
        let mut view = rejected();
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!((view.entry.is_none(), view.error), (true, None));
    }

    #[test]
    fn esc_discards_the_entry_and_keeps_settings_open() {
        let settings = limit_settings("10");
        let mut view = open_entry(&settings);
        type_text(&mut view, &settings, "5");
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.entry, None);
        assert_eq!(view.selected, SettingsItem::SessionLimit);
        assert_eq!(view.value_text(SettingsItem::SessionLimit, &settings), "10");
        // The next Esc leaves Settings.
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Close
        );
    }

    #[test]
    fn other_keys_do_nothing_with_the_entry_open() {
        let settings = limit_settings("10");
        let mut view = open_entry(&settings);
        let before = view.clone();
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        let alt = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT);
        for event in [
            press(KeyCode::Up),
            press(KeyCode::Down),
            press(KeyCode::Left),
            press(KeyCode::Right),
            press(KeyCode::Tab),
            ctrl('c'),
            ctrl('u'),
            alt,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
            KeyEvent::new_with_kind(
                KeyCode::Char('5'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ),
            KeyEvent::new_with_kind(KeyCode::Esc, KeyModifiers::NONE, KeyEventKind::Repeat),
        ] {
            assert_eq!(
                view.key(&event, Duration::ZERO, &settings),
                SettingsKey::Nothing,
                "{event:?}"
            );
            assert_eq!(view, before, "{event:?}");
        }
        // `j` and `k` are text here, not movement.
        type_text(&mut view, &settings, "jk");
        assert_eq!(view.selected, SettingsItem::SessionLimit);
        assert_eq!(view.entry.as_ref().unwrap().text, "10jk");
    }

    #[test]
    fn plain_values_are_shown_per_item() {
        let view = both_installed();
        let settings = Settings {
            theme: ThemeChoice::Dark,
            mouse_enabled: false,
            bell_enabled: false,
            default_isolation: false,
            session_limit: SessionLimit::parse("42").unwrap(),
            ..Settings::default()
        };
        let shown: Vec<_> = SettingsItem::ALL
            .iter()
            .map(|item| view.value_text(*item, &settings))
            .collect();
        assert_eq!(
            shown,
            [
                "dark",
                "off",
                "off",
                "on",
                "Claude Code (automatic)",
                "off",
                "42",
                "",
                "on (applies at next launch)",
                "on",
                "15 min"
            ]
        );
        let defaults: Vec<_> = SettingsItem::ALL
            .iter()
            .map(|item| view.value_text(*item, &Settings::default()))
            .collect();
        assert_eq!(
            defaults,
            [
                "system",
                "on",
                "on",
                "on",
                "Claude Code (automatic)",
                "on",
                "10",
                "",
                "on (applies at next launch)",
                "on",
                "15 min"
            ]
        );
    }

    #[test]
    fn tool_values_automatic_not_installed_unavailable() {
        let tools = session_tool_ids();
        let (first, second) = (tools[0], tools[1]);
        let text = |installed: Vec<ToolId>, chosen: Option<ToolId>| {
            SettingsView::new(installed).value_text(
                SettingsItem::DefaultTool,
                &Settings {
                    default_tool: chosen,
                    ..Settings::default()
                },
            )
        };
        // Not chosen: the first installed tool is the automatic one.
        assert_eq!(
            text(vec![first, second], None),
            format!("{} (automatic)", first.display_name())
        );
        assert_eq!(
            text(vec![second], None),
            format!("{} (automatic)", second.display_name())
        );
        assert_eq!(
            text(vec![], None),
            "unavailable (no supported tool is installed)"
        );
        // Chosen and installed: the name alone.
        assert_eq!(
            text(vec![first, second], Some(second)),
            second.display_name()
        );
        // Chosen and missing: the name and the note.
        assert_eq!(
            text(vec![first], Some(second)),
            format!("{} (not installed)", second.display_name())
        );
        assert_eq!(
            text(vec![], Some(first)),
            format!("{} (not installed)", first.display_name())
        );
    }

    #[test]
    fn labels_are_the_eleven_items_in_order() {
        let labels: Vec<_> = SettingsItem::ALL.iter().map(|item| item.label()).collect();
        assert_eq!(
            labels,
            [
                "Theme",
                "Mouse",
                "Bell",
                "Animation",
                "Default tool",
                "Default isolation",
                "Session limit",
                "Key bindings",
                "Main session",
                "Main events",
                "Heartbeat"
            ]
        );
    }

    #[test]
    fn main_session_is_item_nine_with_its_saved_name_and_value_text() {
        assert_eq!(SettingsItem::ALL[8], SettingsItem::MainSession);
        assert_eq!(SettingsItem::MainSession.label(), "Main session");
        assert_eq!(SettingsItem::MainSession.saved_name(), "main_session");
        let view = both_installed();
        let on = Settings::default();
        let off = Settings {
            main_session: false,
            ..on
        };
        assert_eq!(
            view.value_text(SettingsItem::MainSession, &on),
            "on (applies at next launch)"
        );
        assert_eq!(
            view.value_text(SettingsItem::MainSession, &off),
            "off (applies at next launch)"
        );
    }

    #[test]
    fn enter_and_space_toggle_main_session_and_change_nothing_else() {
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            let settings = Settings::default();
            select(&mut view, SettingsItem::MainSession);
            let off = Settings {
                main_session: false,
                ..settings
            };
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Change(off)
            );
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &off),
                SettingsKey::Change(settings)
            );
            assert_eq!(view.selected, SettingsItem::MainSession);
            assert!(view.entry.is_none());
            assert!(view.bindings.is_none());
        }
    }

    fn heartbeat_settings(minutes: &str) -> Settings {
        Settings {
            heartbeat_minutes: HeartbeatMinutes::parse(minutes).unwrap(),
            ..Settings::default()
        }
    }

    fn open_heartbeat_entry(settings: &Settings) -> SettingsView {
        let mut view = both_installed();
        select(&mut view, SettingsItem::Heartbeat);
        assert_eq!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, settings),
            SettingsKey::Nothing
        );
        view
    }

    fn heartbeat_refusal(old: u16) -> String {
        format!(
            "Heartbeat must be a whole number of minutes from 0 to 1440. It stays {old}. \
             Type a number from 0 to 1440 and press Enter, or press Esc to cancel."
        )
    }

    #[test]
    fn main_events_is_item_ten_with_its_saved_name_and_value_text() {
        assert_eq!(SettingsItem::ALL[9], SettingsItem::MainEvents);
        assert_eq!(SettingsItem::MainEvents.label(), "Main events");
        assert_eq!(SettingsItem::MainEvents.saved_name(), "main_events");
        let view = both_installed();
        let on = Settings::default();
        let off = Settings {
            main_events: false,
            ..on
        };
        assert_eq!(view.value_text(SettingsItem::MainEvents, &on), "on");
        assert_eq!(view.value_text(SettingsItem::MainEvents, &off), "off");
    }

    #[test]
    fn enter_and_space_toggle_main_events_and_change_nothing_else() {
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            let settings = Settings::default();
            select(&mut view, SettingsItem::MainEvents);
            let off = Settings {
                main_events: false,
                ..settings
            };
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Change(off)
            );
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &off),
                SettingsKey::Change(settings)
            );
            assert_eq!(view.selected, SettingsItem::MainEvents);
            assert!(view.entry.is_none());
        }
    }

    #[test]
    fn heartbeat_is_item_eleven_with_its_saved_name_and_value_text() {
        assert_eq!(SettingsItem::ALL[10], SettingsItem::Heartbeat);
        assert_eq!(SettingsItem::Heartbeat.label(), "Heartbeat");
        assert_eq!(SettingsItem::Heartbeat.saved_name(), "heartbeat_minutes");
        let view = both_installed();
        for (minutes, text) in [
            ("15", "15 min"),
            ("1", "1 min"),
            ("1440", "1440 min"),
            ("0", "0 (off)"),
        ] {
            assert_eq!(
                view.value_text(SettingsItem::Heartbeat, &heartbeat_settings(minutes)),
                text
            );
        }
    }

    #[test]
    fn neither_event_item_says_it_applies_at_next_launch() {
        let view = both_installed();
        for item in [SettingsItem::MainEvents, SettingsItem::Heartbeat] {
            for settings in [Settings::default(), heartbeat_settings("0")] {
                assert!(!view.value_text(item, &settings).contains("next launch"));
            }
        }
    }

    #[test]
    fn enter_and_space_open_the_heartbeat_entry_with_the_current_number() {
        let settings = heartbeat_settings("5");
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            select(&mut view, SettingsItem::Heartbeat);
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &settings),
                SettingsKey::Nothing
            );
            assert_eq!(view.entry, Some(TextInput::with_text("5".to_string())));
            assert_eq!(view.error, None);
            assert_eq!(view.selected, SettingsItem::Heartbeat);
        }
    }

    #[test]
    fn a_valid_heartbeat_entry_is_saved_and_closes() {
        for (text, value) in [("5", "5"), ("0", "0"), ("1440", "1440"), ("007", "7")] {
            let settings = heartbeat_settings("15");
            let mut view = open_heartbeat_entry(&settings);
            for _ in 0..2 {
                view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
            }
            type_text(&mut view, &settings, text);
            assert_eq!(
                view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
                SettingsKey::Change(heartbeat_settings(value)),
                "{text}"
            );
            assert_eq!(view.entry, None);
            assert_eq!(view.error, None);
        }
    }

    #[test]
    fn invalid_heartbeat_entry_keeps_value() {
        let settings = heartbeat_settings("15");
        for text in ["", "1441", "-1", "1.5", "abc", "+5", "99999999999999999999"] {
            let mut view = open_heartbeat_entry(&settings);
            for _ in 0..2 {
                view.key(&press(KeyCode::Backspace), Duration::ZERO, &settings);
            }
            type_text(&mut view, &settings, text);
            assert_eq!(
                view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
                SettingsKey::Nothing,
                "{text:?}"
            );
            assert_eq!(view.error, Some(heartbeat_refusal(15)), "{text:?}");
            // The entry stays open with its text; the value is the caller's and unchanged.
            assert_eq!(view.entry.as_ref().unwrap().text, text);
            assert_eq!(
                view.value_text(SettingsItem::Heartbeat, &settings),
                "15 min"
            );
            // Any next key clears the message before it acts.
            view.key(&press(KeyCode::Tab), Duration::ZERO, &settings);
            assert_eq!(view.error, None, "{text:?}");
        }
    }

    #[test]
    fn the_heartbeat_refusal_names_the_old_number() {
        let settings = heartbeat_settings("0");
        let mut view = open_heartbeat_entry(&settings);
        type_text(&mut view, &settings, "x");
        view.key(&press(KeyCode::Enter), Duration::ZERO, &settings);
        assert_eq!(view.error, Some(heartbeat_refusal(0)));
    }

    #[test]
    fn esc_cancels_the_heartbeat_entry_and_keeps_settings_open() {
        let settings = heartbeat_settings("15");
        let mut view = open_heartbeat_entry(&settings);
        type_text(&mut view, &settings, "5");
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.entry, None);
        assert_eq!(view.selected, SettingsItem::Heartbeat);
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Close
        );
    }

    fn open_bindings() -> SettingsView {
        let mut view = both_installed();
        select(&mut view, SettingsItem::KeyBindings);
        assert_eq!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, &Settings::default()),
            SettingsKey::Nothing
        );
        view
    }

    #[test]
    fn enter_and_space_open_key_bindings() {
        for key in [KeyCode::Enter, KeyCode::Char(' ')] {
            let mut view = both_installed();
            select(&mut view, SettingsItem::KeyBindings);
            assert_eq!(view.bindings, None);
            assert_eq!(
                view.key(&press(key), Duration::ZERO, &Settings::default()),
                SettingsKey::Nothing
            );
            assert_eq!(view.bindings, Some(BindingsView::new()));
            assert_eq!(view.selected, SettingsItem::KeyBindings);
        }
    }

    #[test]
    fn while_open_every_key_goes_to_the_section() {
        let settings = Settings::default();
        let mut view = open_bindings();
        // `Down` moves the section's row, not Settings' item.
        view.key(&press(KeyCode::Down), Duration::ZERO, &settings);
        assert_eq!(view.selected, SettingsItem::KeyBindings);
        let section = view.bindings.as_ref().unwrap();
        assert_eq!(
            section.selected,
            BindingsRow::Action(crate::ui::keys::Action::SelectDown)
        );
        // `k` is not movement in the section.
        view.key(&press(KeyCode::Char('k')), Duration::ZERO, &settings);
        assert_eq!(
            view.bindings.as_ref().unwrap().selected,
            BindingsRow::Action(crate::ui::keys::Action::SelectDown)
        );
    }

    #[test]
    fn esc_in_key_bindings_returns_with_it_selected() {
        let settings = Settings::default();
        let mut view = open_bindings();
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.bindings, None);
        assert_eq!(view.selected, SettingsItem::KeyBindings);
        // The next Esc leaves Settings.
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Close
        );
    }

    #[test]
    fn esc_during_a_capture_cancels_it_and_keeps_the_section_open() {
        let settings = Settings::default();
        let mut view = open_bindings();
        view.key(&press(KeyCode::Enter), Duration::ZERO, &settings);
        assert!(view.bindings.as_ref().unwrap().capture.is_some());
        assert_eq!(
            view.key(&press(KeyCode::Esc), Duration::ZERO, &settings),
            SettingsKey::Nothing
        );
        assert_eq!(view.bindings.as_ref().unwrap().capture, None);
        assert!(view.bindings.is_some());
    }

    #[test]
    fn a_remap_in_the_section_is_a_settings_change() {
        let settings = Settings::default();
        let mut view = open_bindings();
        view.key(&press(KeyCode::Enter), Duration::ZERO, &settings);
        let SettingsKey::Change(next) =
            view.key(&press(KeyCode::Char('u')), Duration::ZERO, &settings)
        else {
            panic!("a free key must change the settings");
        };
        assert_eq!(
            next.key_bindings
                .first_key(crate::ui::keys::Action::SelectUp),
            crate::ui::keys::Key::parse("u").unwrap()
        );
        assert_eq!(view.selected, SettingsItem::KeyBindings);
    }

    #[test]
    fn the_other_items_keep_their_keys() {
        // Theme still cycles on Enter and no section opens.
        let settings = Settings::default();
        let mut view = both_installed();
        assert!(matches!(
            view.key(&press(KeyCode::Enter), Duration::ZERO, &settings),
            SettingsKey::Change(_)
        ));
        assert_eq!(view.bindings, None);
    }
}
