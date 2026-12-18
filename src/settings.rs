//! Settings kept in saved state (data-model.md `Settings`).

use std::fmt;

use crate::sessions::ToolId;
use crate::ui::keys::KeyBindings;

/// The most sessions the limit can be set to.
const LIMIT_MAX: u16 = 9999;

/// The most minutes the heartbeat can be set to (one day).
const HEARTBEAT_MAX: u16 = 1440;

/// What the user can configure. Read at launch and carried unchanged by every write of saved state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Which theme the manager draws with.
    pub theme: ThemeChoice,
    /// Whether the manager asks the terminal for mouse reports while it shows the list.
    pub mouse_enabled: bool,
    /// Whether the attention bell may ring.
    pub bell_enabled: bool,
    /// Whether a Starting session shows a turning spinner (the spinner is off in monochrome mode
    /// whatever this says).
    pub animation: bool,
    /// The tool the new-session form preselects; `None` while the user has not chosen one.
    pub default_tool: Option<ToolId>,
    /// Whether the new-session form starts with isolation on, where isolation is available.
    pub default_isolation: bool,
    /// The most sessions that may be live at once.
    pub session_limit: SessionLimit,
    /// Whether the manager keeps the main session, the always-on agent that manages the others
    /// (data-model.md `Settings.main_session`). Read once at launch.
    pub main_session: bool,
    /// Whether the main session is told when a project session stops working
    /// (specs/024 data-model.md `Settings.main_events`).
    pub main_events: bool,
    /// The minutes between heartbeats to the main session; 0 is off
    /// (specs/024 data-model.md `Settings.heartbeat_minutes`).
    pub heartbeat_minutes: HeartbeatMinutes,
    /// The keys of the fifteen actions (data-model.md `Settings.key_bindings`).
    pub key_bindings: KeyBindings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            mouse_enabled: true,
            bell_enabled: true,
            animation: true,
            default_tool: None,
            default_isolation: true,
            session_limit: SessionLimit::default(),
            main_session: true,
            main_events: true,
            heartbeat_minutes: HeartbeatMinutes::default(),
            key_bindings: KeyBindings::default(),
        }
    }
}

/// The theme the user chose; `System` follows the terminal (data-model.md `Settings.theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    /// The stored value, and the text Settings shows.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    /// The choice after this one: system, light, dark, and back to system.
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

/// The session limit: a whole number from 1 to 9999 (data-model.md `Settings.session_limit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionLimit(u16);

/// A text that is not a session limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitError;

impl fmt::Display for LimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "is not a whole number from 1 to {LIMIT_MAX}")
    }
}

impl SessionLimit {
    /// The limit for `text`: ASCII digits only, value 1 to 9999, leading zeros allowed.
    pub fn parse(text: &str) -> Result<Self, LimitError> {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(LimitError);
        }
        match text.parse::<u16>() {
            Ok(value) if (1..=LIMIT_MAX).contains(&value) => Ok(Self(value)),
            _ => Err(LimitError),
        }
    }

    /// The number compared with the count of sessions that are not Exited.
    pub fn get(self) -> usize {
        usize::from(self.0)
    }
}

impl Default for SessionLimit {
    fn default() -> Self {
        Self(10)
    }
}

/// The minutes between heartbeats: a whole number from 0 to 1440, where 0 is off
/// (specs/024 data-model.md `Settings.heartbeat_minutes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatMinutes(u16);

/// A text that is not a number of heartbeat minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatError;

impl fmt::Display for HeartbeatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "is not a whole number from 0 to {HEARTBEAT_MAX}")
    }
}

impl HeartbeatMinutes {
    /// The minutes for `text`: ASCII digits only, value 0 to 1440, leading zeros allowed.
    pub fn parse(text: &str) -> Result<Self, HeartbeatError> {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(HeartbeatError);
        }
        match text.parse::<u16>() {
            Ok(value) if value <= HEARTBEAT_MAX => Ok(Self(value)),
            _ => Err(HeartbeatError),
        }
    }

    /// The number of minutes.
    pub fn get(self) -> u16 {
        self.0
    }

    /// Whether heartbeats are off.
    pub fn is_off(self) -> bool {
        self.0 == 0
    }
}

impl Default for HeartbeatMinutes {
    fn default() -> Self {
        Self(15)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::ToolId;

    #[test]
    fn defaults_are_system_mouse_on_bell_on_animation_on_no_tool_isolation_on_limit_10() {
        let settings = Settings::default();
        assert_eq!(settings.theme, ThemeChoice::System);
        assert!(settings.mouse_enabled);
        assert!(settings.bell_enabled);
        assert!(settings.animation);
        assert_eq!(settings.default_tool, None::<ToolId>);
        assert!(settings.default_isolation);
        assert_eq!(settings.session_limit, SessionLimit::default());
        assert_eq!(settings.session_limit.get(), 10);
    }

    #[test]
    fn default_settings_hold_the_default_key_bindings_and_the_other_defaults() {
        let settings = Settings::default();
        assert_eq!(settings.key_bindings, KeyBindings::default());
        assert_eq!(settings.theme, ThemeChoice::System);
        assert!(settings.mouse_enabled);
        assert!(settings.bell_enabled);
        assert_eq!(settings.default_tool, None);
        assert!(settings.default_isolation);
        assert_eq!(settings.session_limit.get(), 10);
    }

    #[test]
    fn main_session_defaults_to_on() {
        assert!(Settings::default().main_session);
    }

    #[test]
    fn settings_stay_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<Settings>();
    }

    #[test]
    fn main_session_is_independent_of_the_other_settings() {
        let base = Settings::default();
        let off = Settings {
            main_session: false,
            ..base
        };
        assert!(!off.main_session);
        assert_eq!(off.theme, base.theme);
        assert_eq!(off.mouse_enabled, base.mouse_enabled);
        assert_eq!(off.bell_enabled, base.bell_enabled);
        assert_eq!(off.animation, base.animation);
        assert_eq!(off.default_tool, base.default_tool);
        assert_eq!(off.default_isolation, base.default_isolation);
        assert_eq!(off.session_limit, base.session_limit);
        assert_eq!(off.key_bindings, base.key_bindings);
        let dark = Settings {
            theme: ThemeChoice::Dark,
            ..base
        };
        assert!(dark.main_session);
    }

    #[test]
    fn theme_choice_text_round_trips() {
        for (choice, text) in [
            (ThemeChoice::System, "system"),
            (ThemeChoice::Light, "light"),
            (ThemeChoice::Dark, "dark"),
        ] {
            assert_eq!(choice.as_str(), text);
            assert_eq!(ThemeChoice::parse(text), Some(choice));
        }
    }

    #[test]
    fn theme_choice_parse_rejects_everything_else() {
        for text in ["", "System", "LIGHT", "auto", " dark", "dark "] {
            assert_eq!(ThemeChoice::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn theme_choice_next_cycles_system_light_dark() {
        assert_eq!(ThemeChoice::System.next(), ThemeChoice::Light);
        assert_eq!(ThemeChoice::Light.next(), ThemeChoice::Dark);
        assert_eq!(ThemeChoice::Dark.next(), ThemeChoice::System);
    }

    #[test]
    fn session_limit_parse_accepts_one_to_9999_with_leading_zeros() {
        for (text, value) in [("1", 1), ("10", 10), ("9999", 9999), ("007", 7)] {
            let limit = SessionLimit::parse(text).unwrap();
            assert_eq!(limit.get(), value, "{text:?}");
        }
    }

    #[test]
    fn session_limit_parse_rejects_out_of_range_and_non_digits() {
        for text in [
            "",
            "0",
            "10000",
            "abc",
            "12a",
            "99999999999999999999",
            "-1",
            "+5",
            " 5",
            "5 ",
            "1_0",
        ] {
            assert_eq!(SessionLimit::parse(text), Err(LimitError), "{text:?}");
        }
    }

    #[test]
    fn session_limit_get_is_a_usize() {
        let limit = SessionLimit::parse("42").unwrap();
        let value: usize = limit.get();
        assert_eq!(value, 42);
    }

    #[test]
    fn main_events_defaults_to_on_and_heartbeat_to_15_minutes() {
        let settings = Settings::default();
        assert!(settings.main_events);
        assert_eq!(settings.heartbeat_minutes, HeartbeatMinutes::default());
        assert_eq!(settings.heartbeat_minutes.get(), 15);
        assert!(!settings.heartbeat_minutes.is_off());
    }

    #[test]
    fn heartbeat_minutes_parse_accepts_0_to_1440_with_leading_zeros() {
        for (text, value) in [("0", 0), ("15", 15), ("1440", 1440), ("007", 7), ("000", 0)] {
            let minutes = HeartbeatMinutes::parse(text).unwrap();
            assert_eq!(minutes.get(), value, "{text:?}");
        }
    }

    #[test]
    fn heartbeat_minutes_parse_rejects_out_of_range_and_non_digits() {
        for text in [
            "",
            "1441",
            "99999999999999999999",
            "-1",
            "+5",
            "1.5",
            " 5",
            "5 ",
            "abc",
            "1_0",
            "٣",
            "５",
        ] {
            assert_eq!(
                HeartbeatMinutes::parse(text),
                Err(HeartbeatError),
                "{text:?}"
            );
        }
    }

    #[test]
    fn heartbeat_minutes_zero_is_off() {
        assert!(HeartbeatMinutes::parse("0").unwrap().is_off());
        assert!(!HeartbeatMinutes::parse("1").unwrap().is_off());
    }

    #[test]
    fn heartbeat_error_says_what_is_wrong() {
        assert_eq!(
            HeartbeatError.to_string(),
            "is not a whole number from 0 to 1440"
        );
    }

    #[test]
    fn heartbeat_minutes_get_is_a_u16() {
        let minutes = HeartbeatMinutes::parse("42").unwrap();
        let value: u16 = minutes.get();
        assert_eq!(value, 42);
    }

    #[test]
    fn the_event_settings_are_independent_of_the_other_settings() {
        let base = Settings::default();
        let changed = Settings {
            main_events: false,
            heartbeat_minutes: HeartbeatMinutes::parse("0").unwrap(),
            ..base
        };
        assert!(!changed.main_events);
        assert!(changed.heartbeat_minutes.is_off());
        assert_eq!(changed.theme, base.theme);
        assert_eq!(changed.mouse_enabled, base.mouse_enabled);
        assert_eq!(changed.bell_enabled, base.bell_enabled);
        assert_eq!(changed.animation, base.animation);
        assert_eq!(changed.default_tool, base.default_tool);
        assert_eq!(changed.default_isolation, base.default_isolation);
        assert_eq!(changed.session_limit, base.session_limit);
        assert_eq!(changed.main_session, base.main_session);
        assert_eq!(changed.key_bindings, base.key_bindings);
        let dark = Settings {
            theme: ThemeChoice::Dark,
            ..base
        };
        assert!(dark.main_events);
        assert_eq!(dark.heartbeat_minutes.get(), 15);
    }
}
