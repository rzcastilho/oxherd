//! Text input state for the main screen (research P-16).

use ratatui::text::Span;

/// One line of editable text and a cursor counted in characters (not bytes, not columns).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextInput {
    pub text: String,
    /// Characters before the cursor: `0` is the start, `text.chars().count()` the end.
    pub cursor: usize,
}

impl TextInput {
    /// An input holding `text` with the cursor at the end.
    pub fn with_text(text: String) -> Self {
        let cursor = text.chars().count();
        Self { text, cursor }
    }

    /// Inserts `c` before the cursor.
    pub fn insert_char(&mut self, c: char) {
        let at = self.byte_index(self.cursor);
        self.text.insert(at, c);
        self.cursor += 1;
    }

    /// Inserts `text` before the cursor, the cursor ending after it.
    pub fn insert_str(&mut self, text: &str) {
        let at = self.byte_index(self.cursor);
        self.text.insert_str(at, text);
        self.cursor += text.chars().count();
    }

    /// Deletes the character before the cursor; nothing at the start.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let at = self.byte_index(self.cursor - 1);
        self.text.remove(at);
        self.cursor -= 1;
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    /// The part of the text to draw in `width` columns, and the cursor's column inside it.
    ///
    /// See [`window_line`].
    pub fn window(&self, width: usize) -> (String, usize) {
        window_line(&self.text, self.cursor, width)
    }

    /// Byte offset of the character at index `chars` (the end of the text when past it).
    fn byte_index(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(index, _)| index)
    }
}

/// The part of one line of `text` to draw in `width` columns, and the cursor's column inside it.
/// `cursor` counts characters before the cursor.
///
/// The window starts as far left as it can while the cursor stays on a column of its own
/// (`column < width`), so the cursor is always visible. A character that is wider than the
/// room left is not split: the slice ends before it.
pub fn window_line(text: &str, cursor: usize, width: usize) -> (String, usize) {
    if width == 0 {
        return (String::new(), 0);
    }
    let chars: Vec<(char, usize)> = text
        .chars()
        .map(|c| (c, Span::raw(c.to_string()).width()))
        .collect();
    let cursor = cursor.min(chars.len());

    let mut start = 0;
    let mut column: usize = chars[..cursor].iter().map(|(_, w)| w).sum();
    while column >= width && start < cursor {
        column -= chars[start].1;
        start += 1;
    }

    let mut visible = String::new();
    let mut used = 0;
    for &(c, w) in &chars[start..] {
        if used + w > width {
            break;
        }
        visible.push(c);
        used += w;
    }
    (visible, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> TextInput {
        let mut input = TextInput::default();
        for c in text.chars() {
            input.insert_char(c);
        }
        input
    }

    #[test]
    fn typing_appends_and_moves_the_cursor() {
        let input = typed("abc");
        assert_eq!(input.text, "abc");
        assert_eq!(input.cursor, 3);
    }

    #[test]
    fn with_text_puts_the_cursor_at_the_end() {
        let input = TextInput::with_text("日本語".to_string());
        assert_eq!(input.cursor, 3);
    }

    #[test]
    fn insert_in_the_middle_goes_before_the_cursor() {
        let mut input = typed("ac");
        input.left();
        input.insert_char('b');
        assert_eq!(input.text, "abc");
        assert_eq!(input.cursor, 2);
    }

    #[test]
    fn insert_str_goes_before_the_cursor_and_the_cursor_follows_it() {
        let mut input = typed("ad");
        input.left();
        input.insert_str("bc\u{e9}");
        assert_eq!(input.text, "abc\u{e9}d");
        assert_eq!(input.cursor, 4);
    }

    #[test]
    fn a_paste_keeps_control_characters_for_the_confirm_to_refuse() {
        let mut input = TextInput::default();
        input.insert_str("a\nb");
        assert_eq!(input.text, "a\nb");
        assert_eq!(input.cursor, 3);
    }

    #[test]
    fn backspace_deletes_before_the_cursor() {
        let mut input = typed("abc");
        input.left();
        input.backspace();
        assert_eq!(input.text, "ac");
        assert_eq!(input.cursor, 1);
    }

    #[test]
    fn backspace_at_the_start_does_nothing() {
        let mut input = typed("abc");
        input.cursor = 0;
        input.backspace();
        assert_eq!(input.text, "abc");
        assert_eq!(input.cursor, 0);
        let mut empty = TextInput::default();
        empty.backspace();
        assert_eq!(empty, TextInput::default());
    }

    #[test]
    fn the_cursor_stays_between_the_start_and_the_end() {
        let mut input = typed("ab");
        input.right();
        input.right();
        assert_eq!(input.cursor, 2);
        for _ in 0..5 {
            input.left();
        }
        assert_eq!(input.cursor, 0);
        input.right();
        assert_eq!(input.cursor, 1);
    }

    #[test]
    fn multi_byte_and_wide_characters_count_as_one_character() {
        let mut input = typed("é漢a");
        assert_eq!(input.cursor, 3);
        input.left();
        input.left();
        input.insert_char('ß');
        assert_eq!(input.text, "éß漢a");
        input.backspace();
        input.backspace();
        assert_eq!(input.text, "漢a");
        assert_eq!(input.cursor, 0);
    }

    #[test]
    fn text_shorter_than_the_width_is_shown_whole() {
        assert_eq!(typed("abc").window(10), ("abc".to_string(), 3));
        assert_eq!(TextInput::default().window(10), (String::new(), 0));
    }

    #[test]
    fn text_one_short_of_the_width_keeps_the_cursor_on_the_last_column() {
        assert_eq!(typed("abcdefghi").window(10), ("abcdefghi".to_string(), 9));
    }

    #[test]
    fn text_as_wide_as_the_window_scrolls_one_column_to_keep_the_cursor() {
        assert_eq!(typed("abcdefghij").window(10), ("bcdefghij".to_string(), 9));
    }

    #[test]
    fn text_longer_than_the_width_shows_its_end_while_the_cursor_is_there() {
        assert_eq!(
            typed("abcdefghijkl").window(10),
            ("defghijkl".to_string(), 9)
        );
    }

    #[test]
    fn the_cursor_at_the_start_of_long_text_shows_the_start() {
        let mut input = typed("abcdefghijkl");
        input.cursor = 0;
        assert_eq!(input.window(10), ("abcdefghij".to_string(), 0));
    }

    #[test]
    fn the_window_follows_the_cursor_to_the_left() {
        let mut input = typed("abcdefghijkl");
        input.cursor = 5;
        assert_eq!(input.window(10), ("abcdefghij".to_string(), 5));
        input.cursor = 11;
        assert_eq!(input.window(10), ("cdefghijkl".to_string(), 9));
    }

    #[test]
    fn wide_characters_are_measured_in_columns_and_never_split() {
        // Each of these takes two columns; four columns hold the cursor and two characters.
        let input = typed("漢字漢");
        assert_eq!(input.window(5), ("字漢".to_string(), 4));
        // The cursor needs a column of its own, so the window starts after `a` and `漢`.
        assert_eq!(typed("a漢字").window(4), ("字".to_string(), 2));
        // A character that does not fit in the room left is not split: the slice ends before it.
        let mut input = typed("ab漢");
        input.cursor = 0;
        assert_eq!(input.window(3), ("ab".to_string(), 0));
    }

    #[test]
    fn a_zero_width_window_shows_nothing() {
        assert_eq!(typed("abc").window(0), (String::new(), 0));
    }
}
