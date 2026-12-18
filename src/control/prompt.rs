//! Normalising and validating the prompt text of a `send` or `spawn` request.

use std::fmt;

use crate::sessions::prompt::{PromptText, PromptTextError};

/// Why a request's prompt is refused. `Display` is the rule that failed ("is empty", "is longer
/// than 50000 characters", "contains a control character") and, like `Debug`, never holds the
/// text (data-model.md §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptRefusal(PromptTextError);

impl PromptRefusal {
    /// The rule of `PromptText` that the text broke.
    pub fn rule(&self) -> &PromptTextError {
        &self.0
    }
}

impl fmt::Display for PromptRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// `raw` as a prompt (research CA-05): line endings become `\n`, every `\n` after the last
/// character that is not a space, `\t`, or `\n` is removed (spaces and tabs stay), then the rules
/// of [`PromptText::parse`] apply.
pub fn accept(raw: &str) -> Result<PromptText, PromptRefusal> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let visible_end = text
        .char_indices()
        .rev()
        .find(|(_, character)| !matches!(character, ' ' | '\t' | '\n'))
        .map(|(index, character)| index + character.len_utf8());
    let text = match visible_end {
        Some(end) => format!("{}{}", &text[..end], text[end..].replace('\n', "")),
        // Nothing but whitespace: `PromptText::parse` refuses it as empty.
        None => text,
    };
    PromptText::parse(&text).map_err(PromptRefusal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::prompt::PROMPT_LIMIT;

    fn accepted(raw: &str) -> String {
        accept(raw).expect("accepted").as_str().to_string()
    }

    fn refused(raw: &str) -> PromptTextError {
        accept(raw).expect_err("refused").rule().clone()
    }

    #[test]
    fn crlf_and_trailing_line_breaks_are_normalised() {
        assert_eq!(accepted("a\r\nb\n\n"), "a\nb");
    }

    #[test]
    fn a_lone_carriage_return_becomes_a_line_break() {
        assert_eq!(accepted("a\rb"), "a\nb");
        assert_eq!(accepted("a\r\rb"), "a\n\nb");
        assert_eq!(accepted("a\r"), "a");
    }

    #[test]
    fn trailing_spaces_and_tabs_are_kept() {
        assert_eq!(accepted("a  \t"), "a  \t");
        assert_eq!(accepted("a \n"), "a ");
        assert_eq!(accepted("a\n \n\t\n"), "a \t");
    }

    #[test]
    fn inner_and_leading_line_breaks_are_kept() {
        assert_eq!(accepted("\n\na\n\nb"), "\n\na\n\nb");
    }

    #[test]
    fn an_empty_or_whitespace_only_text_is_refused() {
        for raw in ["", " ", "\t", "\n", " \r\n\t \n", "\r"] {
            assert_eq!(refused(raw), PromptTextError::Empty, "{raw:?}");
        }
    }

    #[test]
    fn fifty_thousand_characters_are_accepted_and_one_more_is_refused() {
        assert_eq!(
            accepted(&"a".repeat(PROMPT_LIMIT)).chars().count(),
            PROMPT_LIMIT
        );
        assert_eq!(
            refused(&"a".repeat(PROMPT_LIMIT + 1)),
            PromptTextError::TooLong {
                chars: PROMPT_LIMIT + 1
            }
        );
        // Characters, not bytes.
        assert!(accept(&"é".repeat(PROMPT_LIMIT)).is_ok());
    }

    #[test]
    fn control_characters_other_than_line_break_and_tab_are_refused() {
        for raw in ["a\u{1b}[31mb", "a\u{0}b", "a\u{7f}b", "a\u{85}b", "a\u{8}"] {
            assert_eq!(refused(raw), PromptTextError::ControlCharacter, "{raw:?}");
        }
        assert_eq!(accepted("a\tb\nc"), "a\tb\nc");
    }

    #[test]
    fn text_that_a_shell_would_read_specially_passes_unchanged() {
        for raw in [
            "héllo wörld 日本語 🚀",
            "say \"hi\" and 'bye'",
            "run $(whoami) and `id`",
            "--help",
            "a; rm -rf / # \\n",
        ] {
            assert_eq!(accepted(raw), raw);
        }
    }

    #[test]
    fn the_refusal_never_holds_the_text() {
        let secret = "hunter2-\u{1b}-secret";
        let refusal = accept(secret).expect_err("refused");
        assert!(!format!("{refusal}").contains("hunter2"), "{refusal}");
        assert!(!format!("{refusal:?}").contains("hunter2"), "{refusal:?}");
        let long = format!("hunter2{}", "a".repeat(PROMPT_LIMIT));
        let refusal = accept(&long).expect_err("refused");
        assert!(!format!("{refusal}").contains("hunter2"));
        assert!(!format!("{refusal:?}").contains("hunter2"));
    }

    #[test]
    fn the_refusal_displays_the_rule() {
        let shown = |raw: &str| accept(raw).expect_err("refused").to_string();
        assert_eq!(shown(" "), "is empty");
        assert_eq!(
            shown(&"a".repeat(PROMPT_LIMIT + 1)),
            "is longer than 50000 characters"
        );
        assert_eq!(shown("a\u{1b}"), "contains a control character");
    }
}
