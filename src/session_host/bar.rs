//! The bottom session bar's tmux side: writing the bar text to the host.

use std::ffi::OsString;

use super::config::{SEPARATOR, escape_arg, session_key_table, tmux_color};
use super::{Handle, HostMouse};
use crate::sessions::SessionStatus;
use crate::ui::keys::{HostKeys, Key};
use crate::ui::session_bar::RegionToken;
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
    /// The name of the entry inside tmux. `Some` only when the entry's session is in the switch
    /// cycle and is not the attached session (data-model.md `BarEntry.token`).
    pub token: Option<RegionToken>,
    /// The session the token maps to; `Some` exactly when `token` is `Some`.
    pub target: Option<Handle>,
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
    /// Whether the host takes a click on this bar. With `false`, `render` writes no range and no
    /// click binding is written, whatever the entries hold (data-model.md `SessionBar.clickable`).
    pub clickable: bool,
}

impl SessionBar {
    /// The click pairs of the bar in bar order: each token with the session it switches to. Empty
    /// when the bar is not clickable.
    pub fn click_pairs(&self) -> Vec<(RegionToken, Handle)> {
        if !self.clickable {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter_map(|entry| Some((entry.token.clone()?, entry.target.clone()?)))
            .collect()
    }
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
        // The range opens before the style and closes after `#[default]`, so it covers the whole
        // drawn entry (contracts/status-bar.md §2).
        let token = entry.token.as_ref().filter(|_| bar.clickable);
        if let Some(token) = token {
            text.push_str(&format!("#[range=user|{}]", token.as_str()));
        }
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
        if token.is_some() {
            text.push_str("#[norange]");
        }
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
                if bar.clickable {
                    HostMouse::On
                } else {
                    HostMouse::Off
                },
                &bar.click_pairs(),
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
            token: None,
            target: None,
        }],
        right: None,
        next: None,
        previous: None,
        clickable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_host::config;
    use crate::ui::keys::KeyBindings;

    fn entry(text: &str, status: SessionStatus, attached: bool) -> BarEntry {
        BarEntry {
            text: text.to_string(),
            status,
            attached,
            token: None,
            target: None,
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
            clickable: false,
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

    /// `three()` with tokens on the entries 0, 2 and 3 (not on the attached entry or the Exited
    /// one), the way `bars()` marks a bar of the second entry.
    fn clickable_three() -> SessionBar {
        let mut bar = three();
        for (at, token, target) in [
            (0, "s1", "oxherd-1"),
            (2, "s3", "oxherd-3"),
            (3, "u0", "old"),
        ] {
            bar.entries[at].token = RegionToken::new(token);
            bar.entries[at].target = Some(Handle::listed(target));
        }
        bar.clickable = true;
        bar
    }

    /// Every range markup removed.
    fn without_ranges(text: &str) -> String {
        let mut plain = text.to_string();
        for token in ["s1", "s3", "u0"] {
            plain = plain.replace(&format!("#[range=user|{token}]"), "");
        }
        plain.replace("#[norange]", "")
    }

    #[test]
    fn a_clickable_bar_wraps_each_tokened_entry_in_a_range() {
        let palette = crate::ui::theme::ResolvedPalette::new(Theme::Dark, ColorDepth::Rgb);
        let colour = |role| super::super::config::tmux_color(palette.color(role));
        let rgb = render(&clickable_three(), Theme::Dark, ColorDepth::Rgb);
        // The range opens before the style and closes after `#[default]`.
        assert!(rgb.contains(&format!(
            "#[range=user|s1]#[fg={}]◌ a Starting#[default]#[norange]",
            colour(crate::ui::theme::Role::Info)
        )));
        assert!(rgb.contains(&format!(
            "#[range=user|s3]#[fg={},bold]◆ c Waiting#[default]#[norange]",
            colour(crate::ui::theme::Role::Danger)
        )));
        let mono = render(&clickable_three(), Theme::Dark, ColorDepth::Mono);
        assert!(mono.contains("#[range=user|s1]◌ a Starting#[norange]"));
        assert!(
            mono.contains(
                "#[range=user|s3]◆ c Waiting#[norange]  #[range=user|u0]◇ d Idle#[norange]"
            )
        );
        let indexed = render(&clickable_three(), Theme::Light, ColorDepth::Indexed256);
        assert!(indexed.contains("#[range=user|s1]#[fg=colour"));
        for text in [&rgb, &mono, &indexed] {
            assert_eq!(text.matches("#[range=user|").count(), 3, "{text}");
            assert_eq!(text.matches("#[norange]").count(), 3, "{text}");
        }
    }

    #[test]
    fn a_range_never_covers_the_hints_the_attached_entry_or_an_untokened_entry() {
        for depth in [ColorDepth::Rgb, ColorDepth::Indexed256, ColorDepth::Mono] {
            let text = render(&clickable_three(), Theme::Dark, depth);
            let hints = text.find("Detach").unwrap();
            assert!(!text[..hints].contains("range"), "{text}");
            // The gap between two entries and the attached entry lie outside every range.
            assert!(text.contains("#[norange]  "), "{text}");
            let attached = text.find("● b Working").unwrap();
            let before = &text[..attached];
            assert!(before.rfind("#[norange]").unwrap() > before.rfind("#[range=user|").unwrap());
            assert!(!text.contains("range=user|s2"));
            let exited = text.find("○ e Exited").unwrap();
            let before = &text[..exited];
            assert!(before.rfind("#[norange]").unwrap() > before.rfind("#[range=user|").unwrap());
        }
    }

    /// SC-006, FR-011: names that look like tmux formats or styles, and a host name with the
    /// separators of a style (`|`, `]`, `,` and a space), render as text. The only ranges are the
    /// ones the bar opens itself, and each has an alphanumeric token.
    #[test]
    fn odd_names_render_as_text_and_add_no_range_of_their_own() {
        let names = ["a#b", "#{x}", "#[bg=red]", "x;", "host|a]b, c"];
        let mut bar = bar(Vec::new());
        for (at, name) in names.iter().enumerate() {
            let mut item = entry(&format!("◇ {name} Idle"), SessionStatus::Idle, false);
            item.token = RegionToken::new(&format!("s{}", at + 1));
            item.target = Some(Handle::listed(name));
            bar.entries.push(item);
        }
        bar.clickable = true;
        for depth in [ColorDepth::Rgb, ColorDepth::Indexed256, ColorDepth::Mono] {
            let text = render(&bar, Theme::Dark, depth);
            // One `#[range` per entry: no name opened another.
            assert_eq!(text.matches("#[range").count(), names.len(), "{text}");
            assert_eq!(text.matches("#[norange]").count(), names.len(), "{text}");
            // Every `#` of a name is doubled, so the format and the style stay text.
            for escaped in ["a##b", "##{x}", "##[bg=red]", "x;", "host|a]b, c"] {
                assert!(text.contains(escaped), "{escaped} in {text}");
            }
            let single = text.replace("##", "");
            assert!(
                !single.contains("#{x}") && !single.contains("#[bg=red]"),
                "{text}"
            );
        }
        for (token, _) in bar.click_pairs() {
            assert!(
                token.as_str().bytes().all(|b| b.is_ascii_alphanumeric()),
                "{}",
                token.as_str()
            );
        }
    }

    /// Contracts/status-bar.md §1, §4 (FR-003): with counters on both sides, every range holds one
    /// tokened entry and nothing else. The hints, `<N`, `N>`, the gaps, the attached entry and an
    /// entry with no token lie outside every range.
    #[test]
    fn a_range_holds_one_tokened_entry_and_never_a_counter_a_hint_or_a_gap() {
        let mut bar = clickable_three();
        bar.left = Some(2);
        bar.right = Some(11);
        for depth in [ColorDepth::Rgb, ColorDepth::Indexed256, ColorDepth::Mono] {
            let text = render(&bar, Theme::Dark, depth);
            let mut outside = String::new();
            let mut inside = Vec::new();
            let mut rest = text.as_str();
            while let Some(start) = rest.find("#[range=user|") {
                outside.push_str(&rest[..start]);
                let close = rest[start..].find("#[norange]").unwrap() + start;
                inside.push(&rest[start..close]);
                rest = &rest[close + "#[norange]".len()..];
            }
            outside.push_str(rest);

            assert_eq!(inside.len(), bar.click_pairs().len(), "{text}");
            for range in &inside {
                // One entry: no second range opens inside, and no gap, hint or counter is in it.
                assert_eq!(range.matches("range").count(), 1, "{text}");
                assert!(!range.contains("  "), "{text}");
                assert!(!range.contains("Detach"), "{text}");
                assert!(!range.contains("<2 ") && !range.contains(" 11>"), "{text}");
            }
            for kept in [
                "Detach",
                "Prev",
                "Next",
                "<2 ",
                " 11>",
                "b Working",
                "e Exited",
            ] {
                assert!(
                    outside.contains(kept),
                    "{kept} is outside every range: {text}"
                );
            }
            // The two-space gaps stay outside: none is cut by a range on either side.
            assert!(outside.contains("  "), "{text}");
        }
    }

    #[test]
    fn removing_every_range_gives_the_render_that_is_not_clickable() {
        for depth in [ColorDepth::Rgb, ColorDepth::Indexed256, ColorDepth::Mono] {
            let clickable = render(&clickable_three(), Theme::Dark, depth);
            let mut plain = clickable_three();
            plain.clickable = false;
            assert_eq!(
                without_ranges(&clickable),
                render(&plain, Theme::Dark, depth)
            );
            // With `clickable = false` the entries' tokens change nothing: the 026 output.
            assert_eq!(
                render(&plain, Theme::Dark, depth),
                render(&three(), Theme::Dark, depth)
            );
        }
    }

    #[test]
    fn a_clickable_bar_writes_the_click_binding_and_a_plain_one_does_not() {
        let words = |bar: SessionBar| -> Vec<String> {
            session_commands(&[bar], Theme::Dark, ColorDepth::Mono)
                .iter()
                .filter_map(|word| word.to_str().map(str::to_string))
                .collect()
        };
        let clickable = words(clickable_three());
        let at = clickable
            .iter()
            .position(|word| word == config::CLICK_KEY)
            .unwrap();
        assert_eq!(clickable[at + 1], "if-shell");
        assert_eq!(
            clickable.iter().filter(|word| *word == "if-shell").count(),
            3
        );
        let mut plain = clickable_three();
        plain.clickable = false;
        assert!(!words(plain).iter().any(|word| word == config::CLICK_KEY));
    }

    #[test]
    fn click_pairs_follow_bar_order_and_are_empty_unless_clickable() {
        let token = |text: &str| RegionToken::new(text);
        let mut bar = three();
        bar.entries[0].token = token("s1");
        bar.entries[0].target = Some(Handle::listed("oxherd-1"));
        bar.entries[2].token = token("u0");
        bar.entries[2].target = Some(Handle::listed("other"));
        assert!(bar.click_pairs().is_empty());
        bar.clickable = true;
        let pairs = bar.click_pairs();
        let shown: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(token, handle)| (token.as_str(), handle.as_str()))
            .collect();
        assert_eq!(shown, [("s1", "oxherd-1"), ("u0", "other")]);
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
