//! The private host configuration and the text that reaches tmux arguments (research S-06, S-08,
//! S-14).

use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use ratatui::style::Color;

use crate::ui::keys::Key;
use crate::ui::theme::{ColorDepth, Pair, ResolvedPalette, Role, Theme};

/// The word of [`CHAIN`] that stands for the tmux name of the Detach key.
const DETACH_SLOT: &str = "<detach>";

/// The word of [`CHAIN`] that stands for the status-line style of the theme.
const STYLE_SLOT: &str = "<style>";
/// The word of [`CHAIN`] that stands for the `status-left` value of the theme and depth.
const LEFT_SLOT: &str = "<left>";

/// The configuration applied on every create and attach, as argv entries: each element is its own
/// argument and the commands are separated by the argument `;`. The chain has no trailing
/// separator; the caller adds one before the next command. [`host_config`] fills the Detach slot.
///
/// Each table is given a binding before it is cleared: a table that was emptied no longer exists,
/// and `unbind-key -a -T <table>` on a missing table is an error (`-q` makes it stop the whole
/// chain without an error), so the same chain would fail on a host that already had it (the second
/// create, every attach).
///
/// After it, the only key binding is the Detach key (no prefix, no other root key), the status line
/// shows the per-session hint in the colors of the manager's key summary row, and `Esc` is not
/// delayed.
#[rustfmt::skip]
const CHAIN: &[&str] = &[
    "set-option", "-g", "prefix", "None", ";",
    "set-option", "-g", "prefix2", "None", ";",
    "bind-key", "-T", "prefix", DETACH_SLOT, "detach-client", ";",
    "unbind-key", "-a", "-T", "prefix", ";",
    "bind-key", "-T", "root", DETACH_SLOT, "detach-client", ";",
    "unbind-key", "-a", "-T", "root", ";",
    "bind-key", "-T", "copy-mode", DETACH_SLOT, "detach-client", ";",
    "unbind-key", "-a", "-T", "copy-mode", ";",
    "bind-key", "-T", "copy-mode-vi", DETACH_SLOT, "detach-client", ";",
    "unbind-key", "-a", "-T", "copy-mode-vi", ";",
    // tmux 3.8 has a default `move` table (floating panes); older tmux gets it empty here.
    "bind-key", "-T", "move", DETACH_SLOT, "detach-client", ";",
    "unbind-key", "-a", "-T", "move", ";",
    "bind-key", "-T", "root", DETACH_SLOT, "detach-client", ";",
    "set-option", "-g", "mouse", "off", ";",
    "set-option", "-g", "remain-on-exit", "on", ";",
    "set-option", "-s", "exit-empty", "off", ";",
    "set-option", "-g", "status", "on", ";",
    "set-option", "-g", "status-position", "bottom", ";",
    "set-option", "-g", "status-style", STYLE_SLOT, ";",
    "set-option", "-g", "status-left-length", "1000", ";",
    "set-option", "-g", "status-left", LEFT_SLOT, ";",
    "set-option", "-g", "status-right", "", ";",
    "set-option", "-g", "window-status-format", "", ";",
    "set-option", "-g", "window-status-current-format", "", ";",
    "set-option", "-g", "escape-time", "10",
];

/// The chain of every create and attach, with `detach` as the key that leaves a session and the
/// status line in the colors of `theme`. A key outside the Detach set has no tmux name and never
/// reaches here from a valid set of bindings; it gets the default key, so the host always has a
/// way out.
pub fn host_config(detach: Key, theme: Theme, depth: ColorDepth) -> Vec<String> {
    let name = tmux_key_name(detach)
        .or_else(|| tmux_key_name(Key::default_detach()))
        .unwrap_or_default();
    let name = escape_arg(&name);
    let style = status_style(theme, depth);
    let left = status_left(theme, depth);
    CHAIN
        .iter()
        .map(|word| match *word {
            DETACH_SLOT => name.clone(),
            STYLE_SLOT => style.clone(),
            LEFT_SLOT => left.clone(),
            word => word.to_string(),
        })
        .collect()
}

/// The `status-style` value of `theme` at `depth` (contracts/theme-roles.md §5): at `Mono`, the
/// pair of the manager's key summary row; otherwise `Text` on `Surface`.
pub fn status_style(theme: Theme, depth: ColorDepth) -> String {
    let palette = ResolvedPalette::new(theme, depth);
    match depth {
        ColorDepth::Mono => {
            let Pair { fg, bg } = palette.mono.summary;
            format!("fg={},bg={}", tmux_color(fg), tmux_color(bg))
        }
        ColorDepth::Indexed256 | ColorDepth::Rgb => format!(
            "fg={},bg={}",
            tmux_color(palette.color(Role::Text)),
            tmux_color(palette.color(Role::Surface))
        ),
    }
}

/// The `status-left` value at `depth`: at `Mono` the plain hint (the status line carries no color);
/// otherwise the Detach key as a pill (`Background` on `Accent`, bold, as the manager's mode pill)
/// followed by the rest of the hint. The hint is `<key> Detach  <session> · <project>`; a key has
/// no space, so the first space ends it.
pub fn status_left(theme: Theme, depth: ColorDepth) -> String {
    if depth == ColorDepth::Mono {
        return "#{@oxherd_hint}".to_string();
    }
    let palette = ResolvedPalette::new(theme, depth);
    format!(
        "#[fg={},bg={},bold] #{{s/ .*//:@oxherd_hint}} #[default] #{{s/^[^ ]+ //:@oxherd_hint}}",
        tmux_color(palette.color(Role::Background)),
        tmux_color(palette.color(Role::Accent)),
    )
}

/// The tmux name of a palette color: `colour<n>` for an index, `#RRGGBB` for a true color.
fn tmux_color(color: Color) -> String {
    match color {
        Color::Indexed(index) => format!("colour{index}"),
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        _ => "default".to_string(),
    }
}

/// The name tmux gives `key` in `bind-key` (contracts/session-host-detach.md §2), or `None` when
/// the key is not in the Detach set. The only place that writes a tmux key name.
pub fn tmux_key_name(key: Key) -> Option<String> {
    if !key.is_detach_capable() {
        return None;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let mut name = String::new();
    if ctrl {
        name.push_str("C-");
    }
    if alt {
        name.push_str("M-");
    }
    match key.code {
        KeyCode::F(number) => {
            if shift {
                name.push_str("S-");
            }
            name.push_str(&format!("F{number}"));
        }
        KeyCode::Char(' ') => name.push_str("Space"),
        KeyCode::Char(c) => name.push(c),
        _ => return None,
    }
    Some(name)
}

/// The argument separator between two commands of a chain.
pub const SEPARATOR: &str = ";";

/// tmux reads an argument that ends in `;` as a command separator and drops it; a trailing `;`
/// that belongs to the value is written `\;` (S-08).
pub fn escape_arg(value: &str) -> String {
    match value.strip_suffix(';') {
        Some(head) => format!("{head}\\;"),
        None => value.to_string(),
    }
}

/// The hint as a status-line value: `#` is written `##` so a name cannot start a tmux format or
/// style sequence (S-14), then the trailing `;` is escaped (S-08).
pub fn escape_hint(hint: &str) -> String {
    escape_arg(&hint.replace('#', "##"))
}

/// What the status line says while attached: how to leave, and where the user is.
pub fn hint_text(session: &str, project: &str, detach: Key) -> String {
    format!("{} Detach  {session} · {project}", detach.describe())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    /// The chain as it was before the Detach key could change (one fixed key, `Ctrl+]`), with the
    /// status line in the Dark theme's summary colors.
    #[rustfmt::skip]
    const FORMER_CHAIN: &[&str] = &[
        "set-option", "-g", "prefix", "None", ";",
        "set-option", "-g", "prefix2", "None", ";",
        "bind-key", "-T", "prefix", "C-]", "detach-client", ";",
        "unbind-key", "-a", "-T", "prefix", ";",
        "bind-key", "-T", "root", "C-]", "detach-client", ";",
        "unbind-key", "-a", "-T", "root", ";",
        "bind-key", "-T", "copy-mode", "C-]", "detach-client", ";",
        "unbind-key", "-a", "-T", "copy-mode", ";",
        "bind-key", "-T", "copy-mode-vi", "C-]", "detach-client", ";",
        "unbind-key", "-a", "-T", "copy-mode-vi", ";",
        "bind-key", "-T", "move", "C-]", "detach-client", ";",
        "unbind-key", "-a", "-T", "move", ";",
        "bind-key", "-T", "root", "C-]", "detach-client", ";",
        "set-option", "-g", "mouse", "off", ";",
        "set-option", "-g", "remain-on-exit", "on", ";",
        "set-option", "-s", "exit-empty", "off", ";",
        "set-option", "-g", "status", "on", ";",
        "set-option", "-g", "status-position", "bottom", ";",
        "set-option", "-g", "status-style", "fg=colour234,bg=colour250", ";",
        "set-option", "-g", "status-left-length", "1000", ";",
        "set-option", "-g", "status-left", "#{@oxherd_hint}", ";",
        "set-option", "-g", "status-right", "", ";",
        "set-option", "-g", "window-status-format", "", ";",
        "set-option", "-g", "window-status-current-format", "", ";",
        "set-option", "-g", "escape-time", "10",
    ];

    /// The commands of the chain for `detach`, each as its words.
    fn commands_for(detach: Key) -> Vec<Vec<String>> {
        host_config(detach, Theme::Dark, ColorDepth::Mono)
            .split(|word| word == SEPARATOR)
            .map(<[String]>::to_vec)
            .collect()
    }

    /// The commands of the chain for the default Detach key.
    fn commands() -> Vec<Vec<String>> {
        commands_for(Key::default_detach())
    }

    /// The words of one command, as the chain holds them.
    fn words(command: &[&str]) -> Vec<String> {
        command.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_chain_ends_with_the_detach_key_as_its_only_binding() {
        let commands = commands();
        let binds: Vec<usize> = (0..commands.len())
            .filter(|&at| commands[at][0] == "bind-key")
            .collect();
        let last = *binds.last().unwrap();
        assert_eq!(
            commands[last],
            ["bind-key", "-T", "root", "C-]", "detach-client"]
        );
        // Every other binding only makes the table exist, and the next command clears it.
        for &at in &binds[..binds.len() - 1] {
            let table = commands[at][2].as_str();
            assert_eq!(commands[at + 1], ["unbind-key", "-a", "-T", table], "{at}");
            assert!(at + 1 < last);
        }
    }

    #[test]
    fn the_chain_clears_every_table_before_the_final_bind() {
        let commands = commands();
        let last_bind = commands
            .iter()
            .rposition(|command| command[0] == "bind-key")
            .unwrap();
        for table in ["prefix", "root", "copy-mode", "copy-mode-vi", "move"] {
            let unbind = commands
                .iter()
                .position(|command| {
                    command[0] == "unbind-key" && command.iter().any(|w| w == table)
                })
                .unwrap();
            assert!(unbind < last_bind, "{table}");
        }
    }

    #[test]
    fn every_table_exists_when_it_is_cleared_so_the_chain_runs_on_a_host_that_already_has_it() {
        let commands = commands();
        for (at, command) in commands.iter().enumerate() {
            if command[0] != "unbind-key" {
                continue;
            }
            let table = command[3].as_str();
            assert_eq!(
                commands[at - 1],
                ["bind-key", "-T", table, "C-]", "detach-client"],
                "{table}"
            );
        }
    }

    #[test]
    fn the_chain_removes_the_prefix_and_makes_escape_immediate() {
        let commands = commands();
        assert!(commands.contains(&words(&["set-option", "-g", "prefix", "None"])));
        assert!(commands.contains(&words(&["set-option", "-g", "prefix2", "None"])));
        assert!(commands.contains(&words(&["set-option", "-g", "escape-time", "10"])));
        assert!(commands.contains(&words(&["set-option", "-g", "mouse", "off"])));
        assert!(commands.contains(&words(&["set-option", "-g", "remain-on-exit", "on"])));
    }

    #[test]
    fn host_config_keeps_empty_server() {
        let commands = commands();
        let remain = commands
            .iter()
            .position(|command| *command == ["set-option", "-g", "remain-on-exit", "on"])
            .unwrap();
        assert_eq!(
            commands[remain + 1],
            ["set-option", "-s", "exit-empty", "off"]
        );
    }

    #[test]
    fn the_status_line_shows_the_per_session_hint_and_nothing_else() {
        let commands = commands();
        assert!(commands.contains(&words(&[
            "set-option",
            "-g",
            "status-left",
            "#{@oxherd_hint}"
        ])));
        assert!(commands.contains(&words(&["set-option", "-g", "status-right", ""])));
        assert!(commands.contains(&words(&["set-option", "-g", "window-status-format", ""])));
        assert!(commands.contains(&words(&[
            "set-option",
            "-g",
            "window-status-current-format",
            ""
        ])));
    }

    #[test]
    fn the_status_line_takes_the_summary_colors_of_the_theme() {
        for (theme, style) in [
            (Theme::Dark, "fg=colour234,bg=colour250"),
            (Theme::Light, "fg=colour255,bg=colour238"),
        ] {
            assert_eq!(status_style(theme, ColorDepth::Mono), style);
            let commands: Vec<Vec<String>> =
                host_config(Key::default_detach(), theme, ColorDepth::Mono)
                    .split(|word| word == SEPARATOR)
                    .map(<[String]>::to_vec)
                    .collect();
            assert!(commands.contains(&words(&["set-option", "-g", "status-style", style])));
            assert!(!commands.contains(&words(&["set-option", "-g", "status-style", "default"])));
        }
        // Only the style differs between the themes.
        let dark = host_config(Key::default_detach(), Theme::Dark, ColorDepth::Mono);
        let light = host_config(Key::default_detach(), Theme::Light, ColorDepth::Mono);
        let differ: Vec<usize> = (0..dark.len())
            .filter(|&at| dark[at] != light[at])
            .collect();
        assert_eq!(differ.len(), 1);
        assert_eq!(dark[differ[0] - 1], "status-style");
    }

    #[test]
    fn the_status_style_follows_the_depth() {
        // contracts/theme-roles.md §5: Mono is the 014 summary pair; Indexed256 is `Text` on
        // `Surface` by nearest index; Rgb is the same pair as #RRGGBB.
        for (theme, depth, style) in [
            (Theme::Dark, ColorDepth::Mono, "fg=colour234,bg=colour250"),
            (Theme::Light, ColorDepth::Mono, "fg=colour255,bg=colour238"),
            (
                Theme::Dark,
                ColorDepth::Indexed256,
                "fg=colour255,bg=colour236",
            ),
            (
                Theme::Light,
                ColorDepth::Indexed256,
                "fg=colour235,bg=colour255",
            ),
            (Theme::Dark, ColorDepth::Rgb, "fg=#E4E7F2,bg=#262A3D"),
            (Theme::Light, ColorDepth::Rgb, "fg=#1E2130,bg=#E6E8F2"),
        ] {
            assert_eq!(status_style(theme, depth), style, "{theme:?} {depth:?}");
            let chain = host_config(Key::default_detach(), theme, depth);
            let at = chain
                .iter()
                .position(|word| word == "status-style")
                .unwrap();
            assert_eq!(chain[at + 1], style, "{theme:?} {depth:?}");
        }
    }

    #[test]
    fn the_style_string_is_the_only_thing_the_depth_changes() {
        // H3 compares the style string: an unchanged string sends no push. Two themes at one
        // depth differ; one theme at one depth is stable across calls.
        for depth in [ColorDepth::Mono, ColorDepth::Indexed256, ColorDepth::Rgb] {
            assert_ne!(
                status_style(Theme::Dark, depth),
                status_style(Theme::Light, depth)
            );
            assert_eq!(
                status_style(Theme::Dark, depth),
                status_style(Theme::Dark, depth)
            );
        }
        let mono = host_config(Key::default_detach(), Theme::Dark, ColorDepth::Mono);
        let rgb = host_config(Key::default_detach(), Theme::Dark, ColorDepth::Rgb);
        let differ = (0..mono.len()).filter(|&at| mono[at] != rgb[at]).count();
        // The style and the status-left value.
        assert_eq!(differ, 2);
    }

    #[test]
    fn the_attached_status_line_shows_the_detach_key_as_a_pill_unless_mono() {
        assert_eq!(
            status_left(Theme::Dark, ColorDepth::Mono),
            "#{@oxherd_hint}"
        );
        let rgb = status_left(Theme::Dark, ColorDepth::Rgb);
        assert!(rgb.starts_with("#[fg=#"), "{rgb}");
        assert!(rgb.contains(",bg=#") && rgb.contains(",bold]"), "{rgb}");
        assert!(rgb.contains("#{s/ .*//:@oxherd_hint}"), "{rgb}");
        assert!(
            rgb.contains("#[default] #{s/^[^ ]+ //:@oxherd_hint}"),
            "{rgb}"
        );
        let indexed = status_left(Theme::Light, ColorDepth::Indexed256);
        assert!(indexed.starts_with("#[fg=colour"), "{indexed}");
        assert_ne!(rgb, status_left(Theme::Light, ColorDepth::Rgb));
    }

    #[test]
    fn the_chain_has_no_trailing_or_doubled_separator() {
        assert_ne!(
            host_config(Key::default_detach(), Theme::Dark, ColorDepth::Mono)
                .last()
                .map(String::as_str),
            Some(SEPARATOR)
        );
        assert!(commands().iter().all(|command| !command.is_empty()));
    }

    #[test]
    fn a_trailing_semicolon_is_escaped_and_nothing_else_changes() {
        assert_eq!(escape_arg("/tmp/a;"), "/tmp/a\\;");
        assert_eq!(escape_arg(";"), "\\;");
        assert_eq!(escape_arg("/tmp/a;b"), "/tmp/a;b");
        assert_eq!(escape_arg("/tmp/a"), "/tmp/a");
        assert_eq!(escape_arg("/tmp/a\\;"), "/tmp/a\\\\;");
        assert_eq!(escape_arg(""), "");
    }

    #[test]
    fn the_hint_escapes_hash_signs_and_a_trailing_semicolon() {
        assert_eq!(escape_hint("a #{x} #[bold] b"), "a ##{x} ##[bold] b");
        assert_eq!(escape_hint("Detach  s · proj;"), "Detach  s · proj\\;");
        assert_eq!(escape_hint("plain"), "plain");
        assert_eq!(escape_hint("end#;"), "end##\\;");
    }

    #[test]
    fn remain_on_exit_is_on() {
        let commands = commands();
        assert!(commands.contains(&words(&["set-option", "-g", "remain-on-exit", "on"])));
        assert!(!commands.contains(&words(&["set-option", "-g", "remain-on-exit", "off"])));
    }

    #[test]
    fn hint_text_names_the_detach_key() {
        // The default output is the former text.
        assert_eq!(
            hint_text("fix-login", "api", key("Ctrl+]")),
            "Ctrl+] Detach  fix-login · api"
        );
        // A remapped key is named as the screen names it.
        assert_eq!(
            hint_text("fix-login", "api", key("Ctrl+\\")),
            "Ctrl+\\ Detach  fix-login · api"
        );
        assert_eq!(hint_text("s", "p", key("F5")), "F5 Detach  s · p");
        // `#` in a key text reaches tmux as `##`, like one in a name.
        let hint = hint_text("s", "p", key("Alt+#"));
        assert_eq!(hint, "Alt+# Detach  s · p");
        assert_eq!(escape_hint(&hint), "Alt+## Detach  s · p");
    }

    // ---- the Detach key in the chain (016, contracts/session-host-detach.md §1, §2) ----

    /// One key of each class of the Detach set (contracts/key-identity.md §4) with its tmux name.
    const SAMPLE: [(&str, &str); 12] = [
        ("Ctrl+]", "C-]"),
        ("Ctrl+a", "C-a"),
        ("Ctrl+Space", "C-Space"),
        ("Ctrl+\\", "C-\\"),
        ("Ctrl+^", "C-^"),
        ("Ctrl+Alt+a", "C-M-a"),
        ("Ctrl+Alt+c", "C-M-c"),
        ("Alt+d", "M-d"),
        ("Alt+Space", "M-Space"),
        ("F5", "F5"),
        ("Ctrl+Alt+Shift+F12", "C-M-S-F12"),
        ("Shift+F1", "S-F1"),
    ];

    #[test]
    fn host_config_default_equals_the_former_chain() {
        assert_eq!(
            host_config(Key::default_detach(), Theme::Dark, ColorDepth::Mono),
            FORMER_CHAIN
        );
        assert_eq!(Key::default_detach(), key("Ctrl+]"));
    }

    #[test]
    fn host_config_binds_only_the_given_key() {
        for (text, name) in SAMPLE {
            let commands = commands_for(key(text));
            // Every table is still bound before it is cleared, and the last bind is the mapped key.
            for (at, command) in commands.iter().enumerate() {
                if command[0] == "unbind-key" {
                    let table = command[3].as_str();
                    assert_eq!(
                        commands[at - 1],
                        ["bind-key", "-T", table, name, "detach-client"],
                        "{text} {table}"
                    );
                }
            }
            let last = commands
                .iter()
                .rposition(|command| command[0] == "bind-key")
                .unwrap();
            assert_eq!(
                commands[last],
                ["bind-key", "-T", "root", name, "detach-client"],
                "{text}"
            );
            // The former key is nowhere in the chain, unless it is the new one.
            let former = host_config(key(text), Theme::Dark, ColorDepth::Mono)
                .iter()
                .any(|word| word == "C-]");
            assert_eq!(former, name == "C-]", "{text}");
            // Everything else is the former chain.
            let rest = |chain: &[String]| -> Vec<String> {
                chain
                    .iter()
                    .filter(|word| *word != name && *word != "C-]")
                    .cloned()
                    .collect()
            };
            assert_eq!(
                rest(&host_config(key(text), Theme::Dark, ColorDepth::Mono)),
                rest(&host_config(
                    Key::default_detach(),
                    Theme::Dark,
                    ColorDepth::Mono
                )),
                "{text}"
            );
        }
    }

    #[test]
    fn tmux_key_name_names_each_class() {
        for (text, name) in SAMPLE {
            assert_eq!(tmux_key_name(key(text)).as_deref(), Some(name), "{text}");
        }
        // `Ctrl+h`, `Ctrl+i`, and `Ctrl+m` are Backspace, Tab, and Enter: no such key exists.
        for letter in ('a'..='z').filter(|letter| !matches!(letter, 'h' | 'i' | 'm')) {
            let expected = match letter {
                'c' => None,
                other => Some(format!("C-{other}")),
            };
            assert_eq!(
                tmux_key_name(key(&format!("Ctrl+{letter}"))),
                expected,
                "{letter}"
            );
        }
        for number in 1..=12 {
            assert_eq!(
                tmux_key_name(key(&format!("F{number}"))),
                Some(format!("F{number}"))
            );
            assert_eq!(
                tmux_key_name(key(&format!("Ctrl+Alt+Shift+F{number}"))),
                Some(format!("C-M-S-F{number}"))
            );
        }
    }

    #[test]
    fn tmux_key_name_is_some_exactly_for_the_detach_set() {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let mut codes: Vec<KeyCode> = (0x20u8..0x7f)
            .map(|byte| KeyCode::Char(char::from(byte)))
            .collect();
        codes.extend((1..=13).map(KeyCode::F));
        codes.extend([
            KeyCode::Char('é'),
            KeyCode::Char('€'),
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Esc,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
        ]);
        let mut in_set = 0;
        for code in codes {
            for bits in 0..8u8 {
                let mut modifiers = KeyModifiers::NONE;
                for (bit, flag) in [
                    KeyModifiers::CONTROL,
                    KeyModifiers::ALT,
                    KeyModifiers::SHIFT,
                ]
                .into_iter()
                .enumerate()
                {
                    if bits & (1 << bit) != 0 {
                        modifiers |= flag;
                    }
                }
                let candidate = Key { code, modifiers };
                let named = tmux_key_name(candidate);
                assert_eq!(
                    named.is_some(),
                    candidate.is_detach_capable(),
                    "{candidate:?}"
                );
                in_set += usize::from(named.is_some());
            }
        }
        // 22 Ctrl letters + 5 Ctrl control bytes, each with and without Alt (Ctrl+Alt+c adds one),
        // 94 + 1 Alt keys less `[` and `O`, and 12 function keys with 8 modifier sets.
        assert_eq!(in_set, (22 + 5) * 2 + 1 + (94 - 2 + 1) + 12 * 8);
    }

    #[test]
    fn the_refused_classes_have_no_tmux_name() {
        for text in [
            "Ctrl+c",
            "x",
            "X",
            "Space",
            "Enter",
            "Tab",
            "Backspace",
            "Esc",
            "Up",
            "Shift+Up",
            "Ctrl+Up",
            "Alt+Enter",
            "Del",
            "Home",
            "PageDown",
            "Insert",
            "Ctrl+1",
            "Ctrl+;",
            "Ctrl+,",
            "Alt+[",
            "Alt+O",
            "Alt+é",
        ] {
            // Only a key the parser reads can be asked about; `Ctrl+1` etc. are real keys.
            let key = key(text);
            assert_eq!(tmux_key_name(key), None, "{text}");
        }
    }

    #[test]
    fn tmux_key_name_escapes_a_trailing_semicolon() {
        // The name itself is `M-;`; the argument that reaches tmux is `M-\;`.
        assert_eq!(tmux_key_name(key("Alt+;")).as_deref(), Some("M-;"));
        let chain = host_config(key("Alt+;"), Theme::Dark, ColorDepth::Mono);
        assert!(chain.iter().any(|word| word == "M-\\;"));
        assert!(!chain.iter().any(|word| word == "M-;"));
        // No word of the chain but the separators is a bare `;`.
        assert_eq!(
            chain.iter().filter(|word| *word == ";").count(),
            FORMER_CHAIN.iter().filter(|word| **word == ";").count()
        );
    }

    #[test]
    fn a_key_outside_the_set_falls_back_to_the_default_binding() {
        assert_eq!(
            host_config(key("x"), Theme::Dark, ColorDepth::Mono),
            FORMER_CHAIN
        );
    }
}
