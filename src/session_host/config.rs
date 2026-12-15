//! The private host configuration and the text that reaches tmux arguments (research S-06, S-08,
//! S-14).

use crate::ui::keys;

/// The configuration applied on every create and attach, as argv entries: each element is its own
/// argument and the commands are separated by the argument `;`. The chain has no trailing
/// separator; the caller adds one before the next command.
///
/// Each table is given a binding before it is cleared: a table that was emptied no longer exists,
/// and `unbind-key -a -T <table>` on a missing table is an error (`-q` makes it stop the whole
/// chain without an error), so the same chain would fail on a host that already had it (the second
/// create, every attach).
///
/// After it, the only key binding is `C-]` detach (no prefix, no other root key), the status line
/// shows the per-session hint, and `Esc` is not delayed.
#[rustfmt::skip]
pub const HOST_CONFIG: &[&str] = &[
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
    // tmux 3.8 has a default `move` table (floating panes); older tmux gets it empty here.
    "bind-key", "-T", "move", "C-]", "detach-client", ";",
    "unbind-key", "-a", "-T", "move", ";",
    "bind-key", "-T", "root", "C-]", "detach-client", ";",
    "set-option", "-g", "mouse", "off", ";",
    "set-option", "-g", "remain-on-exit", "on", ";",
    "set-option", "-s", "exit-empty", "off", ";",
    "set-option", "-g", "status", "on", ";",
    "set-option", "-g", "status-position", "bottom", ";",
    "set-option", "-g", "status-style", "default", ";",
    "set-option", "-g", "status-left-length", "1000", ";",
    "set-option", "-g", "status-left", "#{@oxherd_hint}", ";",
    "set-option", "-g", "status-right", "", ";",
    "set-option", "-g", "window-status-format", "", ";",
    "set-option", "-g", "window-status-current-format", "", ";",
    "set-option", "-g", "escape-time", "10",
];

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
pub fn hint_text(session: &str, project: &str) -> String {
    format!("{} Detach  {session} · {project}", keys::DETACH_LABEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands of the chain, each as its words.
    fn commands() -> Vec<Vec<&'static str>> {
        HOST_CONFIG
            .split(|word| *word == SEPARATOR)
            .map(<[&str]>::to_vec)
            .collect()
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
            let table = commands[at][2];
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
                .position(|command| command[0] == "unbind-key" && command.contains(&table))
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
            let table = command[3];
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
        assert!(commands.contains(&vec!["set-option", "-g", "prefix", "None"]));
        assert!(commands.contains(&vec!["set-option", "-g", "prefix2", "None"]));
        assert!(commands.contains(&vec!["set-option", "-g", "escape-time", "10"]));
        assert!(commands.contains(&vec!["set-option", "-g", "mouse", "off"]));
        assert!(commands.contains(&vec!["set-option", "-g", "remain-on-exit", "on"]));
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
        assert!(commands.contains(&vec!["set-option", "-g", "status-left", "#{@oxherd_hint}"]));
        assert!(commands.contains(&vec!["set-option", "-g", "status-right", ""]));
        assert!(commands.contains(&vec!["set-option", "-g", "window-status-format", ""]));
        assert!(commands.contains(&vec![
            "set-option",
            "-g",
            "window-status-current-format",
            ""
        ]));
    }

    #[test]
    fn the_chain_has_no_trailing_or_doubled_separator() {
        assert_ne!(HOST_CONFIG.last(), Some(&SEPARATOR));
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
        assert!(commands.contains(&vec!["set-option", "-g", "remain-on-exit", "on"]));
        assert!(!commands.contains(&vec!["set-option", "-g", "remain-on-exit", "off"]));
    }

    #[test]
    fn the_hint_names_the_key_the_session_and_the_project() {
        assert_eq!(
            hint_text("fix-login", "api"),
            "Ctrl+] Detach  fix-login · api"
        );
    }

    #[test]
    fn the_hint_label_is_the_detach_key_label() {
        assert!(hint_text("s", "p").starts_with(&format!("{} Detach  ", keys::DETACH_LABEL)));
    }
}
