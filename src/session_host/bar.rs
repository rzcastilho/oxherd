//! The bottom session bar's tmux side: writing the bar text to the host.

use std::ffi::OsString;

use super::Handle;
use super::config::{SEPARATOR, escape_arg, session_key_table, tmux_color};
use crate::sessions::SessionStatus;
use crate::ui::keys::{HostKeys, Key};
use crate::ui::theme::{ColorDepth, ResolvedPalette, Role, Theme};

/// One session's entry of the bar (data-model.md `BarEntry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarEntry {
    /// `<glyph> <name> <Status>`, plus ` · <project>` for a name that is shared.
    pub text: String,
    /// Selects the theme role of the entry.
    pub status: SessionStatus,
    /// The session the bar is written for: a pill at Rgb and Indexed256, `[text]` at Mono.
    pub attached: bool,
}

/// What the manager asks the host to hold for one session (data-model.md `SessionBar`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionBar {
    pub handle: Handle,
    pub keys: HostKeys,
    /// The number of entries hidden on the left, never `Some(0)`.
    pub left: Option<usize>,
    pub entries: Vec<BarEntry>,
    /// The number of entries hidden on the right, never `Some(0)`.
    pub right: Option<usize>,
    /// The session the Next session key goes to; `None` makes the key do nothing.
    pub next: Option<Handle>,
    /// The session the Previous session key goes to; `None` makes the key do nothing.
    pub previous: Option<Handle>,
}

/// The `@oxherd_bar` value of `bar`: the hints, then the entries (contracts/status-bar.md §1, §3).
/// Every name is escaped here (`#` is written `##`) and the style sequences are written only here,
/// so a name cannot start a format or a style (FR-009). The trailing `;` is not escaped: that is
/// done when the value becomes an argument ([`session_commands`]).
pub fn render(bar: &SessionBar, theme: Theme, depth: ColorDepth) -> String {
    let palette = ResolvedPalette::new(theme, depth);
    let styled = depth != ColorDepth::Mono;
    let colour = |role| tmux_color(palette.color(role));
    let pill = format!(
        "#[fg={},bg={},bold]",
        colour(Role::Background),
        colour(Role::Accent)
    );
    // A key text may hold `#` (`Alt+#`): it is escaped like a name.
    let key = |key: Key| key.describe().replace('#', "##");
    let mut text = String::new();
    if styled {
        text.push_str(&format!("{pill} {} #[default]", key(bar.keys.detach)));
    } else {
        text.push_str(&key(bar.keys.detach));
        text.push(' ');
    }
    text.push_str(&format!(
        "Detach  {} Prev  {} Next  ",
        key(bar.keys.previous),
        key(bar.keys.next)
    ));
    if let Some(hidden) = bar.left {
        text.push_str(&format!("<{hidden} "));
    }
    for (index, entry) in bar.entries.iter().enumerate() {
        if index > 0 {
            text.push_str("  ");
        }
        let name = entry.text.replace('#', "##");
        text.push_str(&match (styled, entry.attached) {
            (false, true) => format!("[{name}]"),
            (false, false) => name,
            (true, true) => format!("{pill} {name} #[default]"),
            (true, false) => {
                let style = match entry.status {
                    SessionStatus::Starting => format!("fg={}", colour(Role::Info)),
                    SessionStatus::Working => format!("fg={}", colour(Role::Warning)),
                    SessionStatus::Waiting => format!("fg={},bold", colour(Role::Danger)),
                    SessionStatus::Idle => format!("fg={}", colour(Role::Success)),
                    SessionStatus::Exited => format!("fg={},dim", colour(Role::Muted)),
                };
                format!("#[{style}]{name}#[default]")
            }
        });
    }
    if let Some(hidden) = bar.right {
        text.push_str(&format!(" {hidden}>"));
    }
    text
}

/// The command that sets `@oxherd_bar` of the session of `bar`. `=<handle>:` is the exact-match
/// form for option commands (S-07); the value goes through [`escape_arg`], so a trailing `;` is not
/// read as a separator (S-08).
pub fn option_command(bar: &SessionBar, theme: Theme, depth: ColorDepth) -> Vec<OsString> {
    vec![
        OsString::from("set-option"),
        OsString::from("-t"),
        OsString::from(format!("={}:", bar.handle.as_str())),
        OsString::from("@oxherd_bar"),
        OsString::from(escape_arg(&render(bar, theme, depth))),
    ]
}

/// The commands that set `@oxherd_bar` and the key table of every session of `bars`, one command
/// after the other, separated by the argument `;`. The table comes from
/// [`session_key_table`], so no key name is written here (contracts/host-chain.md §2).
pub fn session_commands(bars: &[SessionBar], theme: Theme, depth: ColorDepth) -> Vec<OsString> {
    let mut words: Vec<OsString> = Vec::new();
    for bar in bars {
        if !words.is_empty() {
            words.push(OsString::from(SEPARATOR));
        }
        words.extend(option_command(bar, theme, depth));
        words.push(OsString::from(SEPARATOR));
        words.extend(
            session_key_table(
                &bar.handle,
                bar.keys,
                bar.next.as_ref(),
                bar.previous.as_ref(),
            )
            .into_iter()
            .map(OsString::from),
        );
    }
    words
}

/// A bar for `handle` with one entry, for tests of the code that carries bars to the host.
#[cfg(test)]
pub fn sample(handle: &Handle) -> SessionBar {
    SessionBar {
        handle: handle.clone(),
        keys: crate::ui::keys::KeyBindings::default().host_keys(),
        left: None,
        entries: vec![BarEntry {
            text: "● s Working".to_string(),
            status: SessionStatus::Working,
            attached: true,
        }],
        right: None,
        next: None,
        previous: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::keys::KeyBindings;

    fn entry(text: &str, status: SessionStatus, attached: bool) -> BarEntry {
        BarEntry {
            text: text.to_string(),
            status,
            attached,
        }
    }

    fn bar(entries: Vec<BarEntry>) -> SessionBar {
        SessionBar {
            handle: Handle::listed("oxherd-2"),
            keys: KeyBindings::default().host_keys(),
            left: None,
            entries,
            right: None,
            next: None,
            previous: None,
        }
    }

    fn three() -> SessionBar {
        bar(vec![
            entry("◌ a Starting", SessionStatus::Starting, false),
            entry("● b Working", SessionStatus::Working, true),
            entry("◆ c Waiting", SessionStatus::Waiting, false),
            entry("◇ d Idle", SessionStatus::Idle, false),
            entry("○ e Exited", SessionStatus::Exited, false),
        ])
    }

    #[test]
    fn mono_has_no_style_sequence_and_brackets_the_attached_entry() {
        let text = render(&three(), Theme::Dark, ColorDepth::Mono);
        assert_eq!(
            text,
            "Ctrl+] Detach  Alt+, Prev  Alt+. Next  ◌ a Starting  [● b Working]  \
             ◆ c Waiting  ◇ d Idle  ○ e Exited"
        );
        assert!(!text.contains("#["));
    }

    #[test]
    fn rgb_draws_the_pill_and_the_role_colours() {
        let text = render(&three(), Theme::Dark, ColorDepth::Rgb);
        let palette = crate::ui::theme::ResolvedPalette::new(Theme::Dark, ColorDepth::Rgb);
        let colour = |role| super::super::config::tmux_color(palette.color(role));
        use crate::ui::theme::Role;
        let pill = format!(
            "#[fg={},bg={},bold]",
            colour(Role::Background),
            colour(Role::Accent)
        );
        assert!(text.starts_with(&format!("{pill} Ctrl+] #[default]Detach  ")));
        assert!(text.contains("Alt+, Prev  Alt+. Next  "));
        assert!(text.contains(&format!(
            "#[fg={}]◌ a Starting#[default]",
            colour(Role::Info)
        )));
        assert!(text.contains(&format!("{pill} ● b Working #[default]")));
        assert!(text.contains(&format!(
            "#[fg={},bold]◆ c Waiting#[default]",
            colour(Role::Danger)
        )));
        assert!(text.contains(&format!(
            "#[fg={}]◇ d Idle#[default]",
            colour(Role::Success)
        )));
        assert!(text.contains(&format!(
            "#[fg={},dim]○ e Exited#[default]",
            colour(Role::Muted)
        )));
        assert!(!text.contains("[● b Working]"));
    }

    #[test]
    fn working_uses_the_warning_colour() {
        let text = render(
            &bar(vec![entry("● a Working", SessionStatus::Working, false)]),
            Theme::Dark,
            ColorDepth::Rgb,
        );
        let palette = crate::ui::theme::ResolvedPalette::new(Theme::Dark, ColorDepth::Rgb);
        let warning =
            super::super::config::tmux_color(palette.color(crate::ui::theme::Role::Warning));
        assert!(text.contains(&format!("#[fg={warning}]● a Working#[default]")));
    }

    #[test]
    fn indexed256_uses_colour_names() {
        let text = render(&three(), Theme::Light, ColorDepth::Indexed256);
        assert!(text.contains("#[fg=colour"));
        assert!(!text.contains("#[fg=#"));
        assert!(text.contains(",bg=colour"));
    }

    #[test]
    fn a_name_cannot_start_a_style_or_a_format() {
        let hostile = bar(vec![entry(
            "● #[bold]#{x} # Working",
            SessionStatus::Working,
            false,
        )]);
        let text = render(&hostile, Theme::Dark, ColorDepth::Mono);
        assert!(text.ends_with("● ##[bold]##{x} ## Working"));
        // Once each `##` is read as one `#`, no `#[` is left.
        assert!(!text.replace("##", "").contains("#["));
        let styled = render(&hostile, Theme::Dark, ColorDepth::Rgb);
        assert!(styled.contains("● ##[bold]##{x} ## Working#[default]"));
    }

    #[test]
    fn names_that_look_like_code_are_drawn_as_typed() {
        for name in ["a #{x} #[bold] b", "#", "#{session_name}", "x#", "##[bold]"] {
            let text = format!("● {name} Working");
            for depth in [ColorDepth::Mono, ColorDepth::Rgb, ColorDepth::Indexed256] {
                for attached in [false, true] {
                    let bar = bar(vec![entry(&text, SessionStatus::Working, attached)]);
                    let value = render(&bar, Theme::Dark, depth);
                    // Every `#` of the name is doubled, so tmux reads it back as typed.
                    assert!(value.contains(&text.replace('#', "##")), "{value}");
                    // Once each `##` is read as one `#`, only the renderer's own styles are left:
                    // the Detach pill and the entry, each opened and reset.
                    let styles = value.replace("##", "").matches("#[").count();
                    let written = if depth == ColorDepth::Mono { 0 } else { 4 };
                    assert_eq!(styles, written, "{value}");
                    assert!(!value.replace("##", "").contains("#{"), "{value}");
                }
            }
        }
    }

    #[test]
    fn a_project_suffix_with_hash_signs_is_drawn_as_typed() {
        let bar = bar(vec![entry(
            "◇ a #{x} Idle · #[bold]",
            SessionStatus::Idle,
            false,
        )]);
        let value = render(&bar, Theme::Dark, ColorDepth::Mono);
        assert!(value.ends_with("◇ a ##{x} Idle · ##[bold]"), "{value}");
    }

    #[test]
    fn a_name_ending_in_a_semicolon_reaches_tmux_as_text() {
        for name in ["a;", ";", "a;b;"] {
            let bar = bar(vec![entry(
                &format!("● {name}"),
                SessionStatus::Working,
                false,
            )]);
            let commands = option_command(&bar, Theme::Dark, ColorDepth::Mono);
            let value = commands.last().and_then(|word| word.to_str()).unwrap();
            // Only a `;` at the very end of the argument would end a command: it is sent as `\;`.
            let typed = name.strip_suffix(';').unwrap();
            assert!(value.ends_with(&format!("{typed}\\;")), "{value}");
            assert!(!value.ends_with("\\\\;"), "{value}");
        }
    }

    #[test]
    fn hints_use_the_keys_of_the_bar() {
        let mut custom = three();
        custom.keys = HostKeys {
            detach: crate::ui::keys::Key::parse("F10").unwrap(),
            next: crate::ui::keys::Key::parse("F12").unwrap(),
            previous: crate::ui::keys::Key::parse("F11").unwrap(),
        };
        let text = render(&custom, Theme::Dark, ColorDepth::Mono);
        assert!(text.starts_with("F10 Detach  F11 Prev  F12 Next  "));
    }

    #[test]
    fn a_key_text_with_a_hash_sign_is_escaped() {
        let mut custom = three();
        custom.keys.detach = crate::ui::keys::Key::parse("Alt+#").unwrap();
        let text = render(&custom, Theme::Dark, ColorDepth::Mono);
        assert!(text.starts_with("Alt+## Detach  "));
    }

    #[test]
    fn session_commands_set_the_bar_option_and_the_key_table_of_each_session() {
        let mut second = three();
        second.handle = Handle::listed("oxherd-3");
        second.next = Some(Handle::listed("oxherd-2"));
        let commands = session_commands(&[three(), second], Theme::Dark, ColorDepth::Mono);
        let words: Vec<&str> = commands.iter().filter_map(|word| word.to_str()).collect();
        let first = option_command(&three(), Theme::Dark, ColorDepth::Mono);
        assert_eq!(first.len(), 5);
        assert_eq!(
            &words[..4],
            ["set-option", "-t", "=oxherd-2:", "@oxherd_bar"]
        );
        assert_eq!(words[4], render(&three(), Theme::Dark, ColorDepth::Mono));
        // The option, then the table of the same session, then the next session's commands.
        assert_eq!(
            &words[5..11],
            [
                ";",
                "set-option",
                "-t",
                "=oxherd-2:",
                "key-table",
                "oxherd-oxherd-2"
            ]
        );
        let second_at = words.iter().position(|word| *word == "=oxherd-3:").unwrap();
        assert_eq!(words[second_at - 3], ";");
        assert!(
            words
                .windows(3)
                .any(|w| w == ["switch-client", "-t", "=oxherd-2"])
        );
        assert!(
            !words
                .iter()
                .any(|word| word.contains("detach-client") && *word != "detach-client")
        );
    }

    #[test]
    fn a_trailing_semicolon_is_escaped_in_the_argument() {
        let bar = bar(vec![entry("● a; Working;", SessionStatus::Working, false)]);
        let commands = option_command(&bar, Theme::Dark, ColorDepth::Mono);
        let value = commands.last().and_then(|word| word.to_str()).unwrap_or("");
        assert!(value.ends_with("Working\\;"));
        let all = session_commands(&[bar], Theme::Dark, ColorDepth::Mono);
        assert!(
            all.iter()
                .any(|word| word.to_str().is_some_and(|w| w.ends_with("Working\\;")))
        );
    }

    #[test]
    fn hidden_counts_are_drawn_around_the_entries() {
        let mut windowed = bar(vec![entry("● b Working", SessionStatus::Working, true)]);
        windowed.left = Some(2);
        windowed.right = Some(5);
        let text = render(&windowed, Theme::Dark, ColorDepth::Mono);
        assert!(text.ends_with("Next  <2 [● b Working] 5>"));
    }

    #[test]
    fn no_bar_is_no_command() {
        assert!(session_commands(&[], Theme::Dark, ColorDepth::Mono).is_empty());
    }
}
