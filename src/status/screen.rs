//! The sanitized visible screen of one session for one observation (data-model.md "Screen text").

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use super::sanitize::sanitize;

/// The most rows one screen keeps; further rows are dropped.
pub const MAX_ROWS: usize = 500;
/// The most characters one row keeps; the rest is cut.
pub const MAX_COLUMNS: usize = 1000;

/// What an adapter classifies. Transient: never saved, and dropped after each tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenText {
    /// At most [`MAX_ROWS`] rows, each sanitized, cut to [`MAX_COLUMNS`] characters, with trailing
    /// spaces trimmed.
    pub rows: Vec<String>,
    /// Over `rows`: equal rows have equal hashes, so equal hashes mean "unchanged screen".
    pub hash: u64,
}

impl ScreenText {
    /// The screen of `rows` as the host captured them: each row is sanitized (research L-08), cut
    /// to [`MAX_COLUMNS`] characters, and trimmed of trailing spaces; rows past [`MAX_ROWS`] are
    /// dropped.
    pub fn from_rows<I>(rows: I) -> Self
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let rows: Vec<String> = rows
            .into_iter()
            .take(MAX_ROWS)
            .map(|row| clean_row(row.as_ref()))
            .collect();
        let mut hasher = DefaultHasher::new();
        rows.hash(&mut hasher);
        Self {
            hash: hasher.finish(),
            rows,
        }
    }
}

fn clean_row(raw: &str) -> String {
    let clean = sanitize(raw);
    let cut = clean
        .char_indices()
        .nth(MAX_COLUMNS)
        .map_or(clean.len(), |(end, _)| end);
    clean[..cut].trim_end_matches(' ').to_string()
}

/// Whether `row` counts as empty: only spaces and box-drawing characters (U+2500–U+257F), or
/// nothing at all (FR-015).
pub fn is_blank_row(row: &str) -> bool {
    row.chars()
        .all(|c| c == ' ' || ('\u{2500}'..='\u{257f}').contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_sanitized_and_trailing_spaces_trimmed() {
        let screen = ScreenText::from_rows(["  > hello  \t ", "\u{1b}[31mred\u{1b}[0m   ", ""]);
        assert_eq!(screen.rows, ["  > hello", "red", ""]);
    }

    #[test]
    fn rows_past_the_cap_are_dropped() {
        let many: Vec<String> = (0..MAX_ROWS + 20).map(|i| format!("row {i}")).collect();
        let screen = ScreenText::from_rows(&many);
        assert_eq!(screen.rows.len(), MAX_ROWS);
        assert_eq!(screen.rows[0], "row 0");
        assert_eq!(screen.rows[MAX_ROWS - 1], format!("row {}", MAX_ROWS - 1));
        assert_eq!(ScreenText::from_rows(&many[..MAX_ROWS]), screen);
    }

    #[test]
    fn a_row_is_cut_to_the_column_cap_in_characters() {
        let wide = "日".repeat(MAX_COLUMNS + 5);
        let screen = ScreenText::from_rows([wide.as_str(), "x"]);
        assert_eq!(screen.rows[0].chars().count(), MAX_COLUMNS);
        assert_eq!(screen.rows[1], "x");
        let exact = "a".repeat(MAX_COLUMNS);
        assert_eq!(ScreenText::from_rows([exact.as_str()]).rows[0], exact);
    }

    #[test]
    fn a_cut_row_ends_without_trailing_spaces() {
        let text = format!("{}{}tail", "a".repeat(MAX_COLUMNS - 2), "  ");
        let screen = ScreenText::from_rows([text]);
        assert_eq!(screen.rows[0], "a".repeat(MAX_COLUMNS - 2));
    }

    #[test]
    fn equal_rows_have_equal_hashes_and_different_rows_do_not() {
        let one = ScreenText::from_rows(["a", "b"]);
        assert_eq!(one.hash, ScreenText::from_rows(["a", "b"]).hash);
        // Rows that differ only by what the sanitizer or the trim removes are equal rows.
        assert_eq!(one, ScreenText::from_rows(["a\u{1b}[0m  ", "\u{7}b"]));
        for other in [
            vec!["a", "c"],
            vec!["b", "a"],
            vec!["a"],
            vec!["a", "b", ""],
            vec!["ab"],
            vec!["a ", " b"],
        ] {
            let other = ScreenText::from_rows(other);
            assert_ne!(one.rows, other.rows);
            assert_ne!(one.hash, other.hash, "{:?}", other.rows);
        }
    }

    #[test]
    fn the_empty_screen_has_no_rows() {
        let screen = ScreenText::from_rows(Vec::<String>::new());
        assert!(screen.rows.is_empty());
        assert_eq!(screen, ScreenText::from_rows(Vec::<&str>::new()));
    }

    #[test]
    fn blank_rows_hold_only_spaces_and_box_drawing() {
        assert!(is_blank_row(""));
        assert!(is_blank_row("    "));
        assert!(is_blank_row("╭──────────╮"));
        assert!(is_blank_row("│          │"));
        assert!(is_blank_row("╰─ ─────── ╯"));
        assert!(is_blank_row("\u{2500}\u{257f}"));
        assert!(!is_blank_row("│ > │"));
        assert!(!is_blank_row("───x───"));
        assert!(!is_blank_row("\u{24ff}"));
        assert!(!is_blank_row("\u{2580}"));
        assert!(!is_blank_row("."));
    }
}
