//! Display names of projects (research P-09).

use std::path::Path;

/// The longest display name, in Unicode scalar values.
pub const MAX_NAME_CHARS: usize = 255;

/// Why a display name was refused. The user-facing texts (M-NAME-*) are built by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// Nothing is left after trimming.
    Empty,
    /// The name holds a Unicode Cc character (a pasted newline, NUL, …).
    ControlCharacters,
    /// More than [`MAX_NAME_CHARS`] scalar values after trimming; `length` is the count.
    TooLong { length: usize },
}

/// The name as it is stored: trimmed, non-empty, without control characters, at most 255
/// Unicode scalar values.
pub fn validate_name(text: &str) -> Result<String, NameError> {
    let name = text.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.chars().any(char::is_control) {
        return Err(NameError::ControlCharacters);
    }
    let length = name.chars().count();
    if length > MAX_NAME_CHARS {
        return Err(NameError::TooLong { length });
    }
    Ok(name.to_string())
}

/// The name a project gets when it is added: the final component of its canonical path, or `/`
/// for the root.
pub fn default_name(path: &str) -> String {
    match Path::new(path).file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => "/".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_result_is_trimmed() {
        assert_eq!(validate_name("  api \t").unwrap(), "api");
        assert_eq!(validate_name("my project").unwrap(), "my project");
    }

    #[test]
    fn an_empty_or_blank_name_is_empty() {
        assert_eq!(validate_name(""), Err(NameError::Empty));
        assert_eq!(validate_name("   \t "), Err(NameError::Empty));
        // Unicode whitespace trims too.
        assert_eq!(validate_name("\u{3000}\u{a0}"), Err(NameError::Empty));
    }

    #[test]
    fn a_control_character_inside_the_name_is_refused() {
        for text in [
            "a\u{0}b",
            "a\nb",
            "a\tb",
            "a\u{7f}b",
            "a\u{85}b",
            "a\u{1b}[0m",
        ] {
            assert_eq!(
                validate_name(text),
                Err(NameError::ControlCharacters),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_trailing_newline_is_trimmed_not_refused() {
        assert_eq!(validate_name("api\n").unwrap(), "api");
    }

    #[test]
    fn the_limit_is_255_scalar_values_after_trimming() {
        let ok = "x".repeat(255);
        assert_eq!(validate_name(&ok).unwrap(), ok);
        assert_eq!(validate_name(&format!("  {ok}  ")).unwrap(), ok);
        assert_eq!(
            validate_name(&"x".repeat(256)),
            Err(NameError::TooLong { length: 256 })
        );
    }

    #[test]
    fn wide_characters_count_as_one_scalar_value() {
        let wide = "日".repeat(255);
        assert_eq!(validate_name(&wide).unwrap(), wide);
        assert_eq!(
            validate_name(&"日".repeat(256)),
            Err(NameError::TooLong { length: 256 })
        );
    }

    #[test]
    fn the_default_name_is_the_last_component() {
        assert_eq!(default_name("/home/u/api"), "api");
        assert_eq!(default_name("/"), "/");
        assert_eq!(default_name("/tmp/my project"), "my project");
        assert_eq!(default_name("/tmp/ação-日本"), "ação-日本");
    }
}
