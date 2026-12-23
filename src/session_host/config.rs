//! The private host configuration and the text that reaches tmux arguments (research S-06, S-08,
//! S-14).

use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use ratatui::style::Color;

use super::{Handle, HostMouse};
use crate::ui::keys::{HostKeys, Key, KeyBindings};
use crate::ui::session_bar::RegionToken;
use crate::ui::theme::{ColorDepth, Pair, ResolvedPalette, Role, Theme};

/// The word of [`CHAIN`] that stands for the tmux name of the Detach key.
const DETACH_SLOT: &str = "<detach>";
/// The word of [`CHAIN`] that stands for the tmux name of the Next session key.
const NEXT_SLOT: &str = "<next>";
/// The word of [`CHAIN`] that stands for the tmux name of the Previous session key.
const PREVIOUS_SLOT: &str = "<previous>";

/// The word of [`CHAIN`] that stands for the status-line style of the theme.
const STYLE_SLOT: &str = "<style>";

/// The word of [`CHAIN`] that stands for the host's `mouse` value (`on` or `off`).
const MOUSE_SLOT: &str = "<mouse>";

/// The tmux name of a left click on the status line: the only mouse key the host binds, and only in
/// the per-session tables (contracts/host-chain.md §2).
pub const CLICK_KEY: &str = "MouseDown1Status";

/// The `status-left` value at every depth: the text of the session's own `@oxherd_bar` option,
/// which carries its own styles (contracts/host-chain.md §1).
pub const STATUS_LEFT: &str = "#{@oxherd_bar}";

/// The configuration applied on every create and attach, as argv entries: each element is its own
/// argument and the commands are separated by the argument `;`. The chain has no trailing
/// separator; the caller adds one before the next command. [`host_config`] fills the slots of the
/// three host keys and of the status-line style.
///
/// Each table is given a binding before it is cleared: a table that was emptied no longer exists,
/// and `unbind-key -a -T <table>` on a missing table is an error (`-q` makes it stop the whole
/// chain without an error), so the same chain would fail on a host that already had it (the second
/// create, every attach).
///
/// After it, the only key bindings are the three host keys in the root table (no prefix, no other
/// root key): Detach leaves, and Next session and Previous session are the no-op `refresh-client
/// -S`, so the key never reaches the agent until a per-session table takes over. The status line
/// shows the session's `@oxherd_bar`, and `Esc` is not delayed.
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
    "bind-key", "-T", "root", NEXT_SLOT, "refresh-client", "-S", ";",
    "bind-key", "-T", "root", PREVIOUS_SLOT, "refresh-client", "-S", ";",
    "set-option", "-g", "mouse", MOUSE_SLOT, ";",
    "set-option", "-g", "remain-on-exit", "on", ";",
    "set-option", "-s", "exit-empty", "off", ";",
    "set-option", "-g", "status", "on", ";",
    "set-option", "-g", "status-position", "bottom", ";",
    "set-option", "-g", "status-style", STYLE_SLOT, ";",
    "set-option", "-g", "status-left-length", "1000", ";",
    "set-option", "-g", "status-left", STATUS_LEFT, ";",
    "set-option", "-g", "status-right", "", ";",
    "set-option", "-g", "window-status-format", "", ";",
    "set-option", "-g", "window-status-current-format", "", ";",
    "set-option", "-g", "escape-time", "10",
];

/// The chain of every create and attach, with `keys` as the host keys, the status line in the
/// colors of `theme` and the host's `mouse` on or off. A key outside the host set has no tmux name and never reaches here from a
/// valid set of bindings; it gets the default key of its action, so the host always has a way out.
pub fn host_config(
    keys: HostKeys,
    theme: Theme,
    depth: ColorDepth,
    mouse: HostMouse,
) -> Vec<String> {
    let (detach, next, previous) = key_names(keys);
    let style = status_style(theme, depth);
    CHAIN
        .iter()
        .map(|word| match *word {
            DETACH_SLOT => detach.clone(),
            NEXT_SLOT => next.clone(),
            PREVIOUS_SLOT => previous.clone(),
            STYLE_SLOT => style.clone(),
            MOUSE_SLOT => match mouse {
                HostMouse::On => "on".to_string(),
                HostMouse::Off => "off".to_string(),
            },
            word => word.to_string(),
        })
        .collect()
}

/// The tmux names of the Detach, Next session and Previous session keys, ready as arguments. A key
/// outside the host set gets the name of its action's default.
fn key_names(keys: HostKeys) -> (String, String, String) {
    let defaults = KeyBindings::default().host_keys();
    let name_of = |key: Key, default: Key| {
        escape_arg(
            &tmux_key_name(key)
                .or_else(|| tmux_key_name(default))
                .unwrap_or_default(),
        )
    };
    (
        name_of(keys.detach, defaults.detach),
        name_of(keys.next, defaults.next),
        name_of(keys.previous, defaults.previous),
    )
}

/// The per-session key table of `handle` (contracts/host-chain.md §2), one command after the other
/// and with no trailing separator: the session's `key-table` option, then the table with the three
/// host keys and nothing else. Next session and Previous session go to their target, or do nothing
/// (`refresh-client -S`) when it is `None`; a key that the table does not hold reaches the agent.
///
/// With `HostMouse::On` and a non-empty `clicks`, the last command is the click binding: for each
/// pair, an `if-shell -F` that switches to the pair's session when the clicked range is its token
/// and a session of exactly that name still exists, the pairs joined by the word `\;`. With
/// `Off`, or with no pair, nothing is bound and the table equals the one before mouse support.
///
/// The table is given Detach before it is cleared, because `unbind-key -a` on a table that does not
/// exist is an error, and cleared before the three bindings, so a key that was bound before a key
/// change does not stay.
pub fn session_key_table(
    handle: &Handle,
    keys: HostKeys,
    next: Option<&Handle>,
    previous: Option<&Handle>,
    mouse: HostMouse,
    clicks: &[(RegionToken, Handle)],
) -> Vec<String> {
    let (detach, next_key, previous_key) = key_names(keys);
    let table = escape_arg(&format!("oxherd-{}", handle.as_str()));
    let switch = |target: Option<&Handle>| match target {
        Some(target) => vec![
            "switch-client".to_string(),
            "-t".to_string(),
            escape_arg(&format!("={}", target.as_str())),
        ],
        None => vec!["refresh-client".to_string(), "-S".to_string()],
    };
    let mut words: Vec<String> = Vec::new();
    let mut command = |parts: Vec<String>| {
        if !words.is_empty() {
            words.push(SEPARATOR.to_string());
        }
        words.extend(parts);
    };
    let owned = |parts: &[&str]| {
        parts
            .iter()
            .map(|part| part.to_string())
            .collect::<Vec<_>>()
    };
    command(owned(&[
        "set-option",
        "-t",
        &format!("={}:", handle.as_str()),
        "key-table",
        &table,
    ]));
    command(owned(&["bind-key", "-T", &table, &detach, "detach-client"]));
    command(owned(&["unbind-key", "-a", "-T", &table]));
    command(owned(&["bind-key", "-T", &table, &detach, "detach-client"]));
    let mut bind = |key: &str, target: Option<&Handle>| {
        let mut parts = owned(&["bind-key", "-T", &table, key]);
        parts.extend(switch(target));
        command(parts);
    };
    bind(&next_key, next);
    bind(&previous_key, previous);
    if mouse == HostMouse::On && !clicks.is_empty() {
        let mut parts = owned(&["bind-key", "-T", &table, CLICK_KEY]);
        for (index, (token, target)) in clicks.iter().enumerate() {
            if index > 0 {
                parts.push(CLICK_SEPARATOR.to_string());
            }
            parts.extend(owned(&["if-shell", "-F"]));
            parts.push(format!(
                "#{{&&:#{{==:#{{mouse_status_range}},{}}},#{{N/s:{}}}}}",
                token.as_str(),
                format_literal(target.as_str())
            ));
            parts.push(format!(
                "switch-client -t {}",
                quote_word(&format!("={}", target.as_str()))
            ));
        }
        command(parts);
    }
    words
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

/// The tmux name of a palette color: `colour<n>` for an index, `#RRGGBB` for a true color.
pub(super) fn tmux_color(color: Color) -> String {
    match color {
        Color::Indexed(index) => format!("colour{index}"),
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        _ => "default".to_string(),
    }
}

/// The name tmux gives `key` in `bind-key` (contracts/session-host-detach.md §2), or `None` when
/// the key is not in the Detach set. The only place that writes a tmux key name.
pub fn tmux_key_name(key: Key) -> Option<String> {
    if !key.is_host_capable() {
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

/// The word that joins the commands of one binding: `\;`, so tmux keeps them in the same key.
const CLICK_SEPARATOR: &str = "\\;";

/// tmux reads an argument that ends in `;` as a command separator and drops it; a trailing `;`
/// that belongs to the value is written `\;` (S-08).
pub fn escape_arg(value: &str) -> String {
    match value.strip_suffix(';') {
        Some(head) => format!("{head}\\;"),
        None => value.to_string(),
    }
}

/// Makes `handle` literal inside a tmux format: `#` becomes `##`, `,` becomes `#,` and `}` becomes
/// `#}` (contracts/host-chain.md §3). A run of `#` before a `[` is the exception: tmux copies it
/// as it stands, so `#[bg=red]` and `##[bg=red]` are two different names, each written as typed.
pub fn format_literal(handle: &str) -> String {
    let mut text = String::with_capacity(handle.len());
    let mut chars = handle.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' {
            let mut run = 1;
            while chars.next_if_eq(&'#').is_some() {
                run += 1;
            }
            let style = chars.peek() == Some(&'[');
            text.extend(std::iter::repeat_n('#', if style { run } else { run * 2 }));
            continue;
        }
        if matches!(c, ',' | '}') {
            text.push('#');
        }
        text.push(c);
    }
    text
}

/// Wraps `value` in `"` for a command that tmux parses from one argument (the click binding's
/// `switch-client -t`). Only `\`, `"` and `$` are escaped: `#`, `|`, `]`, `,`, `'`, spaces and `;`
/// stay literal inside the quotes (contracts/host-chain.md §3).
pub fn quote_word(value: &str) -> String {
    let mut word = String::with_capacity(value.len() + 2);
    word.push('"');
    for c in value.chars() {
        if matches!(c, '\\' | '"' | '$') {
            word.push('\\');
        }
        word.push(c);
    }
    word.push('"');
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    /// The chain for the default host keys (`Ctrl+]`, `Alt+.`, `Alt+,`), with the status line in the
    /// Dark theme's summary colors.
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
        "bind-key", "-T", "root", "M-.", "refresh-client", "-S", ";",
        "bind-key", "-T", "root", "M-,", "refresh-client", "-S", ";",
        "set-option", "-g", "mouse", "off", ";",
        "set-option", "-g", "remain-on-exit", "on", ";",
        "set-option", "-s", "exit-empty", "off", ";",
        "set-option", "-g", "status", "on", ";",
        "set-option", "-g", "status-position", "bottom", ";",
        "set-option", "-g", "status-style", "fg=colour234,bg=colour250", ";",
        "set-option", "-g", "status-left-length", "1000", ";",
        "set-option", "-g", "status-left", "#{@oxherd_bar}", ";",
        "set-option", "-g", "status-right", "", ";",
        "set-option", "-g", "window-status-format", "", ";",
        "set-option", "-g", "window-status-current-format", "", ";",
        "set-option", "-g", "escape-time", "10",
    ];

    /// The default host keys with `detach` as the key that leaves.
    fn keys_with(detach: Key) -> HostKeys {
        HostKeys {
            detach,
            ..KeyBindings::default().host_keys()
        }
    }

    /// The commands of the chain for `detach`, each as its words.
    fn commands_for(detach: Key) -> Vec<Vec<String>> {
        host_config(
            keys_with(detach),
            Theme::Dark,
            ColorDepth::Mono,
            HostMouse::Off,
        )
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
    fn the_chain_ends_with_the_three_host_keys_as_its_only_bindings() {
        let commands = commands();
        let binds: Vec<usize> = (0..commands.len())
            .filter(|&at| commands[at][0] == "bind-key")
            .collect();
        // The last three bindings are the host keys, in the root table: Detach leaves, and Next
        // session and Previous session do nothing until a per-session table takes over.
        let [.., detach, next, previous] = binds[..] else {
            panic!("fewer than three bindings: {binds:?}");
        };
        assert_eq!(
            commands[detach],
            ["bind-key", "-T", "root", "C-]", "detach-client"]
        );
        assert_eq!(
            commands[next],
            ["bind-key", "-T", "root", "M-.", "refresh-client", "-S"]
        );
        assert_eq!(
            commands[previous],
            ["bind-key", "-T", "root", "M-,", "refresh-client", "-S"]
        );
        // Every other binding only makes the table exist, and the next command clears it.
        for &at in &binds[..binds.len() - 3] {
            let table = commands[at][2].as_str();
            assert_eq!(commands[at + 1], ["unbind-key", "-a", "-T", table], "{at}");
            assert!(at + 1 < detach);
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
    fn the_status_line_shows_the_per_session_bar_and_nothing_else() {
        let commands = commands();
        assert!(commands.contains(&words(&[
            "set-option",
            "-g",
            "status-left",
            "#{@oxherd_bar}"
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
            let commands: Vec<Vec<String>> = host_config(
                KeyBindings::default().host_keys(),
                theme,
                ColorDepth::Mono,
                HostMouse::Off,
            )
            .split(|word| word == SEPARATOR)
            .map(<[String]>::to_vec)
            .collect();
            assert!(commands.contains(&words(&["set-option", "-g", "status-style", style])));
            assert!(!commands.contains(&words(&["set-option", "-g", "status-style", "default"])));
        }
        // Only the style differs between the themes.
        let dark = host_config(
            KeyBindings::default().host_keys(),
            Theme::Dark,
            ColorDepth::Mono,
            HostMouse::Off,
        );
        let light = host_config(
            KeyBindings::default().host_keys(),
            Theme::Light,
            ColorDepth::Mono,
            HostMouse::Off,
        );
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
            let chain = host_config(
                KeyBindings::default().host_keys(),
                theme,
                depth,
                HostMouse::Off,
            );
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
        let mono = host_config(
            KeyBindings::default().host_keys(),
            Theme::Dark,
            ColorDepth::Mono,
            HostMouse::Off,
        );
        let rgb = host_config(
            KeyBindings::default().host_keys(),
            Theme::Dark,
            ColorDepth::Rgb,
            HostMouse::Off,
        );
        let differ = (0..mono.len()).filter(|&at| mono[at] != rgb[at]).count();
        // Only the style: `status-left` reads the session's bar at every depth.
        assert_eq!(differ, 1);
    }

    #[test]
    fn status_left_is_the_session_bar_at_every_depth() {
        assert_eq!(STATUS_LEFT, "#{@oxherd_bar}");
        for theme in [Theme::Dark, Theme::Light] {
            for depth in [ColorDepth::Mono, ColorDepth::Indexed256, ColorDepth::Rgb] {
                let chain = host_config(
                    KeyBindings::default().host_keys(),
                    theme,
                    depth,
                    HostMouse::Off,
                );
                let at = chain.iter().position(|word| word == "status-left").unwrap();
                assert_eq!(chain[at + 1], STATUS_LEFT, "{theme:?} {depth:?}");
                // No format of the old hint and its pill split is left.
                assert!(!chain.iter().any(|word| word.contains("@oxherd_hint")));
            }
        }
    }

    #[test]
    fn the_chain_has_no_trailing_or_doubled_separator() {
        assert_ne!(
            host_config(
                KeyBindings::default().host_keys(),
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off
            )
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
    fn quote_word_wraps_in_double_quotes_and_escapes_three_characters() {
        for (input, expected) in [
            ("=oxherd-3", r#""=oxherd-3""#),
            (r#"=a'b#|], c"d"#, r#""=a'b#|], c\"d""#),
            ("=x$HOME", r#""=x\$HOME""#),
            (r"=back\slash", r#""=back\\slash""#),
        ] {
            assert_eq!(quote_word(input), expected, "{input}");
        }
    }

    #[test]
    fn quote_word_leaves_format_and_style_text_literal() {
        assert_eq!(quote_word("=#{x}#[bg=red]"), r#""=#{x}#[bg=red]""#);
        assert_eq!(quote_word("=a b;c"), r#""=a b;c""#);
    }

    #[test]
    fn remain_on_exit_is_on() {
        let commands = commands();
        assert!(commands.contains(&words(&["set-option", "-g", "remain-on-exit", "on"])));
        assert!(!commands.contains(&words(&["set-option", "-g", "remain-on-exit", "off"])));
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

    fn pair(token: &str, handle: &str) -> (RegionToken, Handle) {
        (RegionToken::new(token).unwrap(), Handle::listed(handle))
    }

    /// The words of the click binding of a table, or `None` when it has none.
    fn click_binding(words: &[String]) -> Option<Vec<String>> {
        let at = words.iter().position(|word| word == CLICK_KEY)?;
        // The binding is the last command of the table.
        Some(words[at - 4..].to_vec())
    }

    #[test]
    fn the_click_binding_has_one_guarded_switch_per_pair_after_previous() {
        let handle = Handle::listed("oxherd-2");
        let keys = KeyBindings::default().host_keys();
        let clicks = [pair("s1", "oxherd-1"), pair("u0", "a#b"), pair("u1", "x;")];
        let words = session_key_table(&handle, keys, None, None, HostMouse::On, &clicks);
        let binding = click_binding(&words).unwrap();
        assert_eq!(
            binding,
            [
                ";",
                "bind-key",
                "-T",
                "oxherd-oxherd-2",
                CLICK_KEY,
                "if-shell",
                "-F",
                "#{&&:#{==:#{mouse_status_range},s1},#{N/s:oxherd-1}}",
                "switch-client -t \"=oxherd-1\"",
                "\\;",
                "if-shell",
                "-F",
                "#{&&:#{==:#{mouse_status_range},u0},#{N/s:a##b}}",
                "switch-client -t \"=a#b\"",
                "\\;",
                "if-shell",
                "-F",
                "#{&&:#{==:#{mouse_status_range},u1},#{N/s:x;}}",
                // Inside the quotes a `;` is text: no `\;` of the argument rule (S-08) belongs here.
                "switch-client -t \"=x;\"",
            ]
        );
        // The Next and Previous bindings come first, the table before them is unchanged.
        let plain = session_key_table(&handle, keys, None, None, HostMouse::Off, &clicks);
        assert_eq!(words[..plain.len()], plain[..]);
        assert_eq!(words[plain.len()], ";");
    }

    #[test]
    fn three_pairs_make_three_guards_in_bar_order() {
        let handle = Handle::listed("oxherd-9");
        let clicks = [
            pair("m", "main"),
            pair("s2", "oxherd-2"),
            pair("s3", "oxherd-3"),
        ];
        let words = session_key_table(
            &handle,
            KeyBindings::default().host_keys(),
            None,
            None,
            HostMouse::On,
            &clicks,
        );
        let guards: Vec<&String> = words
            .iter()
            .filter(|word| word.starts_with("#{&&:"))
            .collect();
        assert_eq!(guards.len(), 3);
        assert!(guards[0].contains(",m}"));
        assert!(guards[1].contains(",s2}"));
        assert!(guards[2].contains(",s3}"));
        assert_eq!(words.iter().filter(|word| *word == "\\;").count(), 2);
    }

    #[test]
    fn no_click_binding_without_mouse_or_without_pairs() {
        let handle = Handle::listed("oxherd-2");
        let keys = KeyBindings::default().host_keys();
        let clicks = [pair("s1", "oxherd-1")];
        let former = session_key_table(&handle, keys, None, None, HostMouse::Off, &[]);
        assert_eq!(
            session_key_table(&handle, keys, None, None, HostMouse::Off, &clicks),
            former
        );
        assert_eq!(
            session_key_table(&handle, keys, None, None, HostMouse::On, &[]),
            former
        );
        assert!(click_binding(&former).is_none());
    }

    #[test]
    fn format_literal_escapes_hash_comma_and_closing_brace_but_not_a_style_opener() {
        for (handle, literal) in [
            ("oxherd-3", "oxherd-3"),
            ("a#b", "a##b"),
            ("x,y", "x#,y"),
            ("a}b", "a#}b"),
            ("a'b#|], c\"d", "a'b##|]#, c\"d"),
            // A run of `#` before `[` stands as it is: tmux copies it, and halves no other.
            ("#[bg=red]", "#[bg=red]"),
            ("##[bg=red]", "##[bg=red]"),
            ("q#[a]#b", "q#[a]##b"),
            ("#[fg=a,b}]", "#[fg=a#,b#}]"),
        ] {
            assert_eq!(format_literal(handle), literal);
        }
    }

    #[test]
    fn the_chain_sets_the_host_mouse_from_the_slot_only() {
        let keys = KeyBindings::default().host_keys();
        let chain = |mouse| host_config(keys, Theme::Dark, ColorDepth::Mono, mouse);
        let value = |chain: &[String]| {
            let at = chain
                .windows(3)
                .position(|w| w[0] == "set-option" && w[1] == "-g" && w[2] == "mouse")
                .unwrap();
            chain[at + 3].clone()
        };
        assert_eq!(value(&chain(HostMouse::Off)), "off");
        assert_eq!(value(&chain(HostMouse::On)), "on");
        // Nothing else of the chain depends on the mouse, and no mouse key is bound in it.
        let mut on = chain(HostMouse::On);
        let at = on.iter().position(|word| word == "on").unwrap();
        on[at] = "off".to_string();
        assert_eq!(on, chain(HostMouse::Off));
        assert!(
            !chain(HostMouse::On)
                .iter()
                .any(|word| word.contains("Mouse"))
        );
    }

    #[test]
    fn host_config_default_equals_the_former_chain() {
        assert_eq!(
            host_config(
                KeyBindings::default().host_keys(),
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off
            ),
            FORMER_CHAIN
        );
        assert_eq!(Key::default_detach(), key("Ctrl+]"));
    }

    #[test]
    fn mouse_off_gives_the_feature_026_chain_and_table_even_with_clicks() {
        let handle = Handle::listed("oxherd-2");
        let keys = KeyBindings::default().host_keys();
        // The chain: the former one word for word, with `mouse off` as the only mouse word.
        let chain = host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off);
        assert_eq!(chain, FORMER_CHAIN);
        assert!(!chain.iter().any(|word| word.contains("Mouse")));
        // The table: pairs given to an Off host change nothing, for one pair and for several.
        let former = session_key_table(&handle, keys, None, None, HostMouse::Off, &[]);
        for clicks in [
            vec![pair("s1", "oxherd-1")],
            vec![pair("m", "main"), pair("s1", "oxherd-1"), pair("u0", "a#b")],
        ] {
            let words = session_key_table(&handle, keys, None, None, HostMouse::Off, &clicks);
            assert_eq!(words, former);
            assert!(!words.iter().any(|word| word == CLICK_KEY));
        }
    }

    #[test]
    fn host_config_binds_only_the_given_key() {
        for (text, name) in SAMPLE {
            let commands = commands_for(key(text));
            // Every table is still bound before it is cleared, and the root table ends with the mapped key.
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
            // The root table ends with Detach, then the two no-op switch keys.
            assert_eq!(
                commands[last - 2],
                ["bind-key", "-T", "root", name, "detach-client"],
                "{text}"
            );
            // The former key is nowhere in the chain, unless it is the new one.
            let former = host_config(
                HostKeys {
                    detach: key(text),
                    ..KeyBindings::default().host_keys()
                },
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off,
            )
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
                rest(&host_config(
                    HostKeys {
                        detach: key(text),
                        ..KeyBindings::default().host_keys()
                    },
                    Theme::Dark,
                    ColorDepth::Mono,
                    HostMouse::Off,
                )),
                rest(&host_config(
                    KeyBindings::default().host_keys(),
                    Theme::Dark,
                    ColorDepth::Mono,
                    HostMouse::Off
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
                    candidate.is_host_capable(),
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
        let chain = host_config(
            keys_with(key("Alt+;")),
            Theme::Dark,
            ColorDepth::Mono,
            HostMouse::Off,
        );
        assert!(chain.iter().any(|word| word == "M-\\;"));
        assert!(!chain.iter().any(|word| word == "M-;"));
        // No word of the chain but the separators is a bare `;`.
        assert_eq!(
            chain.iter().filter(|word| *word == ";").count(),
            FORMER_CHAIN.iter().filter(|word| **word == ";").count()
        );
    }

    #[test]
    fn host_config_binds_the_given_switch_keys_as_no_ops() {
        let keys = HostKeys {
            detach: key("Ctrl+\\"),
            next: key("F12"),
            previous: key("Alt+<"),
        };
        let commands: Vec<Vec<String>> =
            host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off)
                .split(|word| word == SEPARATOR)
                .map(<[String]>::to_vec)
                .collect();
        for key in ["F12", "M-<"] {
            assert!(commands.contains(&words(&[
                "bind-key",
                "-T",
                "root",
                key,
                "refresh-client",
                "-S"
            ])));
        }
        // The default switch keys are not bound any more.
        assert!(
            !commands
                .iter()
                .any(|c| c.iter().any(|w| w == "M-." || w == "M-,"))
        );
    }

    #[test]
    fn a_switch_key_outside_the_set_falls_back_to_its_default() {
        let keys = HostKeys {
            next: key("x"),
            previous: key("Enter"),
            ..KeyBindings::default().host_keys()
        };
        assert_eq!(
            host_config(keys, Theme::Dark, ColorDepth::Mono, HostMouse::Off),
            FORMER_CHAIN
        );
    }

    #[test]
    fn a_key_outside_the_set_falls_back_to_the_default_binding() {
        assert_eq!(
            host_config(
                keys_with(key("x")),
                Theme::Dark,
                ColorDepth::Mono,
                HostMouse::Off
            ),
            FORMER_CHAIN
        );
    }
    fn argv(words: &[String]) -> Vec<&str> {
        words.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_session_table_binds_the_three_host_keys_after_clearing_the_table() {
        let handle = Handle::of(crate::sessions::SessionId(2));
        let next = Handle::of(crate::sessions::SessionId(3));
        let previous = Handle::main();
        let words = session_key_table(
            &handle,
            KeyBindings::default().host_keys(),
            Some(&next),
            Some(&previous),
            HostMouse::Off,
            &[],
        );
        assert_eq!(
            argv(&words),
            [
                "set-option",
                "-t",
                "=oxherd-2:",
                "key-table",
                "oxherd-oxherd-2",
                ";",
                "bind-key",
                "-T",
                "oxherd-oxherd-2",
                "C-]",
                "detach-client",
                ";",
                "unbind-key",
                "-a",
                "-T",
                "oxherd-oxherd-2",
                ";",
                "bind-key",
                "-T",
                "oxherd-oxherd-2",
                "C-]",
                "detach-client",
                ";",
                "bind-key",
                "-T",
                "oxherd-oxherd-2",
                "M-.",
                "switch-client",
                "-t",
                "=oxherd-3",
                ";",
                "bind-key",
                "-T",
                "oxherd-oxherd-2",
                "M-,",
                "switch-client",
                "-t",
                "=oxherd-main",
            ]
        );
    }

    #[test]
    fn a_missing_target_is_the_no_op() {
        let handle = Handle::of(crate::sessions::SessionId(2));
        let words = session_key_table(
            &handle,
            KeyBindings::default().host_keys(),
            None,
            None,
            HostMouse::Off,
            &[],
        );
        let words = argv(&words);
        assert!(words.ends_with(&[
            "bind-key",
            "-T",
            "oxherd-oxherd-2",
            "M-.",
            "refresh-client",
            "-S",
            ";",
            "bind-key",
            "-T",
            "oxherd-oxherd-2",
            "M-,",
            "refresh-client",
            "-S",
        ]));
        assert!(!words.contains(&"switch-client"));
    }

    #[test]
    fn a_session_table_follows_the_saved_keys() {
        let keys = HostKeys {
            detach: key("F10"),
            next: key("F12"),
            previous: key("F11"),
        };
        let handle = Handle::listed("work");
        let words = session_key_table(&handle, keys, Some(&handle), None, HostMouse::Off, &[]);
        let words = argv(&words);
        assert!(
            words
                .windows(4)
                .any(|w| w == ["-T", "oxherd-work", "F12", "switch-client"])
        );
        assert!(
            words
                .windows(4)
                .any(|w| w == ["-T", "oxherd-work", "F11", "refresh-client"])
        );
        assert!(
            words
                .windows(4)
                .any(|w| w == ["-T", "oxherd-work", "F10", "detach-client"])
        );
        assert!(!words.contains(&"C-]"));
    }

    #[test]
    fn a_target_ending_in_a_semicolon_is_escaped() {
        let handle = Handle::listed("a;");
        let words = session_key_table(
            &handle,
            KeyBindings::default().host_keys(),
            Some(&handle),
            None,
            HostMouse::Off,
            &[],
        );
        let words = argv(&words);
        assert!(words.contains(&"oxherd-a\\;"));
        assert!(words.contains(&"=a\\;"));
    }
}
