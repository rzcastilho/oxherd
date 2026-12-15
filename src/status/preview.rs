//! The lines a selected row shows under it (data-model.md "Preview"): the tail of the screen, and
//! for a Waiting dialog the question with what follows it.

use super::screen::{ScreenText, is_blank_row};

/// How many rows the tail keeps.
const TAIL_ROWS: usize = 3;
/// How many rows the question keeps: the question row and what follows it.
const QUESTION_ROWS: usize = 5;

/// Computed per live session at each observation. Transient: never saved or logged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// The last non-empty rows of the screen, top to bottom.
    pub tail: Vec<String>,
    /// With a Waiting classification: the question row and the following non-empty rows.
    pub question: Option<Vec<String>>,
}

impl Preview {
    /// The preview of `screen`; `question` is the row index of a Waiting dialog's question. An
    /// index outside the screen is ignored.
    pub fn from_screen(screen: &ScreenText, question: Option<usize>) -> Self {
        let mut tail: Vec<String> = screen
            .rows
            .iter()
            .rev()
            .filter(|row| !is_blank_row(row))
            .take(TAIL_ROWS)
            .cloned()
            .collect();
        tail.reverse();
        let question = question
            .and_then(|start| screen.rows.get(start..))
            .map(|rows| {
                rows.iter()
                    .filter(|row| !is_blank_row(row))
                    .take(QUESTION_ROWS)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .filter(|lines| !lines.is_empty());
        Self { tail, question }
    }

    /// The lines a row shows when `waiting` is its displayed status: the question of a Waiting
    /// session that has one, otherwise the tail.
    pub fn lines(&self, waiting: bool) -> &[String] {
        match &self.question {
            Some(question) if waiting => question,
            _ => &self.tail,
        }
    }

    /// The bytes the lines occupy, for the retained memory bound.
    pub fn retained_bytes(&self) -> usize {
        let question = self.question.iter().flatten();
        self.tail.iter().chain(question).map(String::capacity).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(rows: &[&str]) -> ScreenText {
        ScreenText::from_rows(rows)
    }

    #[test]
    fn tail_is_the_last_three_non_empty_rows() {
        let screen = screen(&["one", "two", "", "three", "   ", "four", ""]);
        let preview = Preview::from_screen(&screen, None);
        assert_eq!(preview.tail, ["two", "three", "four"]);
        assert_eq!(preview.question, None);
    }

    #[test]
    fn tail_of_a_short_screen_keeps_what_exists() {
        let preview = Preview::from_screen(&screen(&["only", ""]), None);
        assert_eq!(preview.tail, ["only"]);
    }

    #[test]
    fn question_starts_at_its_row_and_takes_up_to_five() {
        let screen = screen(&[
            "before",
            "Do you want?",
            "",
            "1. a",
            "2. b",
            "3. c",
            "4. d",
            "5. e",
        ]);
        let preview = Preview::from_screen(&screen, Some(1));
        assert_eq!(
            preview.question.as_deref(),
            Some(&["Do you want?", "1. a", "2. b", "3. c", "4. d"].map(String::from)[..])
        );
    }

    #[test]
    fn border_only_rows_are_skipped() {
        let screen = screen(&["╭──────╮", "│ ask? │", "├──────┤", "│ 1. y │", "╰──────╯"]);
        let preview = Preview::from_screen(&screen, Some(1));
        assert_eq!(preview.tail, ["│ ask? │", "│ 1. y │"].map(String::from)[..]);
        assert_eq!(
            preview.question.as_deref(),
            Some(&["│ ask? │", "│ 1. y │"].map(String::from)[..])
        );
    }

    #[test]
    fn a_question_row_out_of_range_is_ignored() {
        let preview = Preview::from_screen(&screen(&["a", "b"]), Some(9));
        assert_eq!(preview.question, None);
        assert_eq!(preview.tail, ["a", "b"]);
    }

    #[test]
    fn lines_follow_the_displayed_status() {
        let preview = Preview::from_screen(&screen(&["x", "ask?", "1. y"]), Some(1));
        assert_eq!(preview.lines(true), ["ask?", "1. y"]);
        assert_eq!(preview.lines(false), ["x", "ask?", "1. y"]);
        let without = Preview::from_screen(&screen(&["x", "y"]), None);
        assert_eq!(without.lines(true), ["x", "y"]);
    }
}
