//! A validated prompt text: the value type behind Quick prompt and pending prompts.

use std::fmt;

/// The most Unicode scalar values a prompt holds.
pub const PROMPT_LIMIT: usize = 50_000;

/// Why a text is not a prompt. `Display` is the reason of a `sessions[<i>]: "pending_prompt" …`
/// damaged message (contracts/state-store.md §2) and never quotes the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptTextError {
    Empty,
    TooLong { chars: usize },
    ControlCharacter,
    TrailingLineBreak,
}

impl fmt::Display for PromptTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("is empty"),
            Self::TooLong { .. } => write!(f, "is longer than {PROMPT_LIMIT} characters"),
            Self::ControlCharacter => f.write_str("contains a control character"),
            Self::TrailingLineBreak => f.write_str("ends with a line break"),
        }
    }
}

/// The only form in which prompt text leaves the editor (research Q-07).
///
/// Invariants, checked by every constructor (data-model.md §1):
/// - P1: at least one character that is not a space, `\t`, or `\n`;
/// - P2: at most [`PROMPT_LIMIT`] scalar values;
/// - P3: no control character other than `\n` and `\t`;
/// - P4: no `\n` after the last character that is not whitespace.
///
/// `Debug` never prints the text; there is no `Display` and no `Serialize`.
#[derive(Clone, PartialEq, Eq)]
pub struct PromptText(String);

impl PromptText {
    /// The prompt for `text`, when it holds every invariant. The checks run in this order:
    /// empty, too long, control character, trailing line break.
    pub fn parse(text: &str) -> Result<Self, PromptTextError> {
        if !text.chars().any(|c| !matches!(c, ' ' | '\t' | '\n')) {
            return Err(PromptTextError::Empty);
        }
        let chars = text.chars().count();
        if chars > PROMPT_LIMIT {
            return Err(PromptTextError::TooLong { chars });
        }
        if text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(PromptTextError::ControlCharacter);
        }
        let visible_end = text.trim_end_matches([' ', '\t']);
        if visible_end.ends_with('\n') {
            return Err(PromptTextError::TrailingLineBreak);
        }
        Ok(Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for PromptText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PromptText({} chars)", self.0.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_text_byte_for_byte() {
        let text = "line one\n\tindented \u{e9}\u{65e5}\n  last  ";
        let prompt = PromptText::parse(text).expect("valid");
        assert_eq!(prompt.as_str(), text);
        assert_eq!(prompt.as_bytes(), text.as_bytes());
    }

    #[test]
    fn empty_and_whitespace_only_are_refused() {
        for text in ["", " ", "\t", "\n", " \n\t \n"] {
            assert_eq!(
                PromptText::parse(text),
                Err(PromptTextError::Empty),
                "{text:?}"
            );
        }
    }

    #[test]
    fn the_limit_counts_scalar_values_not_bytes() {
        let at_limit = "\u{e9}".repeat(PROMPT_LIMIT);
        assert!(PromptText::parse(&at_limit).is_ok());
        let over = "\u{e9}".repeat(PROMPT_LIMIT + 1);
        assert_eq!(
            PromptText::parse(&over),
            Err(PromptTextError::TooLong {
                chars: PROMPT_LIMIT + 1
            })
        );
    }

    #[test]
    fn control_characters_other_than_newline_and_tab_are_refused() {
        for bad in ['\r', '\u{1b}', '\0', '\u{7f}', '\u{85}'] {
            let text = format!("a{bad}b");
            assert_eq!(
                PromptText::parse(&text),
                Err(PromptTextError::ControlCharacter),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_line_break_after_the_last_visible_character_is_refused() {
        for text in ["a\n", "a\n\n", "a\n  ", "a \n\t"] {
            assert_eq!(
                PromptText::parse(text),
                Err(PromptTextError::TrailingLineBreak),
                "{text:?}"
            );
        }
    }

    #[test]
    fn trailing_spaces_and_tabs_are_kept() {
        assert!(PromptText::parse("a  \t").is_ok());
    }

    #[test]
    fn error_text_is_the_state_store_reason_and_never_quotes_the_value() {
        assert_eq!(PromptTextError::Empty.to_string(), "is empty");
        assert_eq!(
            PromptTextError::TooLong { chars: 50_001 }.to_string(),
            "is longer than 50000 characters"
        );
        assert_eq!(
            PromptTextError::ControlCharacter.to_string(),
            "contains a control character"
        );
        assert_eq!(
            PromptTextError::TrailingLineBreak.to_string(),
            "ends with a line break"
        );
    }

    #[test]
    fn debug_is_redacted() {
        let prompt = PromptText::parse("secret-sentinel-text").expect("valid");
        let shown = format!("{prompt:?}");
        assert_eq!(shown, "PromptText(20 chars)");
        assert!(!shown.contains("secret"));
        let wrapped = format!("{:?}", Some(prompt));
        assert!(!wrapped.contains("sentinel"));
    }
}
