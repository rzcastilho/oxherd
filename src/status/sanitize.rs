//! Removes terminal control sequences from agent text (research L-08, FR-016).
//!
//! The preview is the only place agent text reaches the manager's terminal, so every captured row
//! is cleaned before it is hashed, classified, or shown, whatever `tmux` already stripped.

/// Where the scanner is in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    /// After `ESC`.
    Escape,
    /// After `ESC` and one or more intermediate bytes (`ESC ( B`).
    EscapeIntermediate,
    /// In a control sequence (`ESC [` or U+009B), up to its final byte.
    Csi,
    /// In an operating system command (`ESC ]` or U+009D), up to BEL or a string terminator.
    Osc,
    /// In a DCS, SOS, PM, or APC string, up to a string terminator.
    Control,
    /// After `ESC` inside [`State::Osc`] or [`State::Control`]: `\` ends the string.
    StringEscape,
}

/// `text` without escape sequences, C1 and C0 controls, or DEL. TAB becomes one space; every
/// other character, wide and combining ones included, is kept. A sequence that is not finished at
/// the end of `text` is dropped.
pub fn sanitize(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut state = State::Text;
    for c in text.chars() {
        state = advance(state, c, &mut clean);
    }
    clean
}

fn advance(state: State, c: char, clean: &mut String) -> State {
    match state {
        State::Text => text(c, clean),
        State::Escape => match c {
            '[' => State::Csi,
            ']' => State::Osc,
            'P' | 'X' | '^' | '_' => State::Control,
            '\u{1b}' => State::Escape,
            ' '..='/' => State::EscapeIntermediate,
            // A two-byte escape, `ESC \` (the string terminator) included.
            '0'..='~' => State::Text,
            _ => text(c, clean),
        },
        State::EscapeIntermediate => match c {
            ' '..='/' => State::EscapeIntermediate,
            '0'..='~' => State::Text,
            _ => text(c, clean),
        },
        State::Csi => match c {
            ' '..='?' => State::Csi,
            '@'..='~' => State::Text,
            _ => text(c, clean),
        },
        State::Osc => match c {
            '\u{07}' | '\u{9c}' => State::Text,
            '\u{1b}' => State::StringEscape,
            _ => State::Osc,
        },
        State::Control => match c {
            '\u{9c}' => State::Text,
            '\u{1b}' => State::StringEscape,
            _ => State::Control,
        },
        State::StringEscape => match c {
            '\\' => State::Text,
            _ => advance(State::Escape, c, clean),
        },
    }
}

/// `c` seen outside any sequence.
fn text(c: char, clean: &mut String) -> State {
    match c {
        '\u{1b}' => State::Escape,
        '\u{9b}' => State::Csi,
        '\u{9d}' => State::Osc,
        '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => State::Control,
        '\t' => {
            clean.push(' ');
            State::Text
        }
        c if c.is_control() => State::Text,
        c => {
            clean.push(c);
            State::Text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_unchanged() {
        assert_eq!(
            sanitize("Do you want to proceed?"),
            "Do you want to proceed?"
        );
        assert_eq!(sanitize(""), "");
    }

    #[test]
    fn csi_sequences_are_removed() {
        assert_eq!(sanitize("\u{1b}[31mred\u{1b}[0m"), "red");
        assert_eq!(sanitize("a\u{1b}[1;1Hb\u{1b}[2Jc\u{1b}[K"), "abc");
        assert_eq!(sanitize("\u{1b}[?25l\u{1b}[38;5;208mx"), "x");
        assert_eq!(sanitize("\u{1b}[ qx"), "x");
    }

    #[test]
    fn osc_ended_by_bel_is_removed_with_its_body() {
        assert_eq!(sanitize("a\u{1b}]0;claude — title\u{07}b"), "ab");
    }

    #[test]
    fn osc_ended_by_st_is_removed_with_its_body() {
        assert_eq!(
            sanitize("a\u{1b}]8;;https://example.test/x\u{1b}\\link\u{1b}]8;;\u{1b}\\b"),
            "alinkb"
        );
        assert_eq!(sanitize("a\u{1b}]0;title\u{9c}b"), "ab");
    }

    #[test]
    fn dcs_sos_pm_and_apc_strings_are_removed_with_their_bodies() {
        for introducer in ['P', 'X', '^', '_'] {
            let text = format!("a\u{1b}{introducer}body\u{07}still body\u{1b}\\b");
            assert_eq!(sanitize(&text), "ab", "ESC {introducer}");
        }
        assert_eq!(sanitize("a\u{90}body\u{9c}b"), "ab");
        assert_eq!(sanitize("a\u{98}body\u{9c}b"), "ab");
        assert_eq!(sanitize("a\u{9e}body\u{9c}b"), "ab");
        assert_eq!(sanitize("a\u{9f}body\u{9c}b"), "ab");
    }

    #[test]
    fn two_byte_and_intermediate_escapes_are_removed() {
        assert_eq!(sanitize("a\u{1b}7b\u{1b}8c\u{1b}=d\u{1b}>e"), "abcde");
        assert_eq!(sanitize("a\u{1b}(Bb\u{1b}#8c"), "abc");
    }

    #[test]
    fn c1_controls_are_removed_including_8_bit_csi_and_osc_with_bodies() {
        assert_eq!(sanitize("a\u{80}b\u{85}c\u{9a}d"), "abcd");
        assert_eq!(sanitize("a\u{9b}31mb\u{9b}0mc"), "abc");
        assert_eq!(sanitize("a\u{9d}0;title\u{07}b"), "ab");
        assert_eq!(sanitize("a\u{9d}0;title\u{9c}b"), "ab");
    }

    #[test]
    fn c0_controls_bel_and_del_are_removed() {
        assert_eq!(sanitize("a\u{07}b\u{08}c\r\nd\u{0}e\u{1f}f"), "abcdef");
        assert_eq!(sanitize("a\u{7f}b"), "ab");
    }

    #[test]
    fn tab_becomes_one_space() {
        assert_eq!(sanitize("a\tb\t\tc"), "a b  c");
    }

    #[test]
    fn an_unterminated_sequence_at_the_end_of_the_row_is_dropped() {
        assert_eq!(sanitize("abc\u{1b}"), "abc");
        assert_eq!(sanitize("abc\u{1b}[31"), "abc");
        assert_eq!(sanitize("abc\u{1b}]0;title"), "abc");
        assert_eq!(sanitize("abc\u{1b}Pbody"), "abc");
        assert_eq!(sanitize("abc\u{1b}(\u{1b}"), "abc");
        assert_eq!(sanitize("abc\u{9b}31"), "abc");
        assert_eq!(sanitize("abc\u{1b}]0;title\u{1b}"), "abc");
    }

    #[test]
    fn a_broken_sequence_never_swallows_text_that_follows_it() {
        // An escape inside a control sequence starts a new one.
        assert_eq!(sanitize("a\u{1b}[3\u{1b}[0mb"), "ab");
        // A character that cannot be part of a control sequence ends it and is kept.
        assert_eq!(sanitize("a\u{1b}[3é"), "aé");
        // An escape inside an OSC that is not a terminator starts a new sequence.
        assert_eq!(sanitize("a\u{1b}]0;t\u{1b}[31mb"), "ab");
        // ESC ESC \ is one escape and a lone ST.
        assert_eq!(sanitize("a\u{1b}\u{1b}\\b"), "ab");
    }

    #[test]
    fn printable_unicode_passes_through() {
        let text = "日本語 😀 e\u{301} \u{1f468}\u{200d}\u{1f469} ❯ 1. Yes │";
        assert_eq!(sanitize(text), text);
    }

    #[test]
    fn the_output_never_holds_a_control_character() {
        let nasty = "\u{1b}[31m\u{9b}1m\u{1b}]0;x\u{07}\u{0}\u{7f}\u{85}\t\u{1b}Pq\u{1b}\\\u{1b}";
        assert!(sanitize(nasty).chars().all(|c| !c.is_control()));
    }
}
