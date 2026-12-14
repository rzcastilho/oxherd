//! Session names: validation and the proposal (research S-15).

use std::fmt;

/// The longest session name, in characters.
pub const MAX_NAME_CHARS: usize = 40;

/// Why a session name is refused. `Display` is the text of the matching `M-S-NAME-*` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionNameError {
    Required,
    TooLong,
    BadCharacters,
    BadFirstCharacter,
    /// Carries the spelling of the name that already exists.
    Taken(String),
}

impl fmt::Display for SessionNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Required => f.write_str("Name is required."),
            Self::TooLong => write!(f, "Name must be at most {MAX_NAME_CHARS} characters."),
            Self::BadCharacters => {
                f.write_str("Name may contain only letters, digits, and hyphens.")
            }
            Self::BadFirstCharacter => f.write_str("Name must start with a letter or a digit."),
            Self::Taken(existing) => write!(
                f,
                "\"{existing}\" already exists in this project (names ignore letter case)."
            ),
        }
    }
}

/// The trimmed name when it follows the rules, checked in this order, first failure wins:
/// required, length, characters, first character, taken (data-model.md `Session.name`).
/// `existing_in_project` holds every name of the project, Exited sessions included; the
/// comparison ignores ASCII case, the stored name keeps the typed case.
pub fn validate_session_name<'a>(
    raw: &str,
    existing_in_project: impl IntoIterator<Item = &'a str>,
) -> Result<String, SessionNameError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(SessionNameError::Required);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(SessionNameError::TooLong);
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(SessionNameError::BadCharacters);
    }
    if name.starts_with('-') {
        return Err(SessionNameError::BadFirstCharacter);
    }
    if let Some(existing) = existing_in_project
        .into_iter()
        .find(|existing| existing.eq_ignore_ascii_case(name))
    {
        return Err(SessionNameError::Taken(existing.to_string()));
    }
    Ok(name.to_string())
}

/// `session-<N>` for the smallest `N >= 1` not taken in the project, ignoring ASCII case.
pub fn propose_name<'a>(existing_in_project: impl IntoIterator<Item = &'a str>) -> String {
    let taken: Vec<String> = existing_in_project
        .into_iter()
        .map(str::to_ascii_lowercase)
        .collect();
    (1u64..)
        .map(|n| format!("session-{n}"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| "session-1".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(raw: &str, existing: &[&str]) -> Result<String, String> {
        validate_session_name(raw, existing.iter().copied()).map_err(|error| error.to_string())
    }

    #[test]
    fn valid_names() {
        for name in ["a", "fix-login", "A1-b2", "9", "x-"] {
            assert_eq!(check(name, &[]), Ok(name.to_string()), "{name}");
        }
        let longest = "a".repeat(40);
        assert_eq!(check(&longest, &[]), Ok(longest));
    }

    #[test]
    fn empty_and_whitespace_only_are_required() {
        for raw in ["", "   ", "\t\n", "\u{a0}"] {
            assert_eq!(
                check(raw, &[]),
                Err("Name is required.".to_string()),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn input_is_trimmed() {
        assert_eq!(check("  fix-login \t", &[]), Ok("fix-login".to_string()));
    }

    #[test]
    fn forty_one_characters_is_too_long() {
        assert_eq!(
            check(&"a".repeat(41), &[]),
            Err("Name must be at most 40 characters.".to_string())
        );
    }

    #[test]
    fn a_non_ascii_name_of_41_characters_reports_the_length_rule() {
        assert_eq!(
            check(&"é".repeat(41), &[]),
            Err("Name must be at most 40 characters.".to_string())
        );
    }

    #[test]
    fn a_non_ascii_name_within_the_length_reports_the_characters_rule() {
        let message = "Name may contain only letters, digits, and hyphens.".to_string();
        assert_eq!(check("café", &[]), Err(message.clone()));
        assert_eq!(check(&"é".repeat(40), &[]), Err(message));
    }

    #[test]
    fn disallowed_characters() {
        let message = "Name may contain only letters, digits, and hyphens.".to_string();
        for raw in ["a b", "a_b", "a.b", "a/b", "a;b"] {
            assert_eq!(check(raw, &[]), Err(message.clone()), "{raw}");
        }
    }

    #[test]
    fn a_leading_hyphen_is_refused() {
        let message = "Name must start with a letter or a digit.".to_string();
        assert_eq!(check("-a", &[]), Err(message.clone()));
        assert_eq!(check("-", &[]), Err(message));
    }

    #[test]
    fn a_leading_underscore_fails_the_characters_rule_first() {
        assert_eq!(
            check("_a", &[]),
            Err("Name may contain only letters, digits, and hyphens.".to_string())
        );
    }

    #[test]
    fn a_taken_name_names_the_existing_spelling_and_the_stored_name_keeps_the_typed_case() {
        assert_eq!(
            check("Fix-Login", &["fix-login"]),
            Err(
                "\"fix-login\" already exists in this project (names ignore letter case)."
                    .to_string()
            )
        );
        assert_eq!(check("Fix-Login", &["other"]), Ok("Fix-Login".to_string()));
    }

    #[test]
    fn the_check_order_is_required_length_characters_first_taken() {
        // Long and with a bad character: length wins.
        assert_eq!(
            check(&format!("{}!", "a".repeat(40)), &[]),
            Err("Name must be at most 40 characters.".to_string())
        );
        // Bad character and a leading hyphen: characters win.
        assert_eq!(
            check("-a b", &[]),
            Err("Name may contain only letters, digits, and hyphens.".to_string())
        );
        // Leading hyphen and taken: first character wins.
        assert_eq!(
            check("-a", &["-a"]),
            Err("Name must start with a letter or a digit.".to_string())
        );
    }

    #[test]
    fn the_proposal_is_session_one_for_an_empty_project() {
        assert_eq!(propose_name([]), "session-1");
    }

    #[test]
    fn the_proposal_skips_taken_names_ignoring_case() {
        assert_eq!(propose_name(["session-1", "Session-2"]), "session-3");
        assert_eq!(propose_name(["SESSION-1", "other"]), "session-2");
        assert_eq!(propose_name(["session-2"]), "session-1");
    }
}
