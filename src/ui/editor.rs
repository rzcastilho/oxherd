//! The multi-line prompt editor shared by Quick prompt mode and the New session form.

use std::fmt;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::input::window_line;
use crate::sessions::prompt::{PROMPT_LIMIT, PromptText};

/// The text lines of the Quick prompt input.
pub const INPUT_LINES: u16 = 5;

/// The text lines of the form's initial prompt field.
pub const FORM_PROMPT_LINES: u16 = 3;

/// An insertion that would take the text past [`PROMPT_LIMIT`]. The text is left unchanged; the
/// caller shows the limit message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong;

/// What to draw: the visible lines, each windowed to the width, and the cursor's position
/// inside them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    pub lines: Vec<String>,
    /// Row and column of the cursor inside `lines`.
    pub cursor: (u16, u16),
}

/// An in-memory multi-line buffer and a cursor counted in characters (data-model.md §2).
///
/// The text is always normalized: only `\n` line breaks, no control character other than `\n` and
/// `\t`, and at most [`PROMPT_LIMIT`] characters. `Debug` never prints the text.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PromptEditor {
    text: String,
    /// Characters before the cursor: `0` is the start, `text.chars().count()` the end.
    cursor: usize,
}

impl PromptEditor {
    pub fn new() -> Self {
        Self::default()
    }

    /// The text as typed, normalized. For tests and the renderer's size checks only: it is
    /// prompt text, so it never reaches a message.
    #[cfg(test)]
    fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Inserts `text` before the cursor, the cursor ending after it. `\r\n` and a lone `\r` become
    /// `\n`, and every other control character except `\t` is dropped. When the result would not
    /// fit in [`PROMPT_LIMIT`] characters, none of it is inserted.
    pub fn insert_str(&mut self, text: &str) -> Result<(), TooLong> {
        let mut clean = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    clean.push('\n');
                }
                '\n' | '\t' => clean.push(c),
                c if c.is_control() => {}
                c => clean.push(c),
            }
        }
        let added = clean.chars().count();
        if self.text.chars().count() + added > PROMPT_LIMIT {
            return Err(TooLong);
        }
        let at = self.byte_index(self.cursor);
        self.text.insert_str(at, &clean);
        self.cursor += added;
        Ok(())
    }

    /// Inserts one character. A control character other than `\n` and `\t` does nothing.
    pub fn insert_char(&mut self, c: char) -> Result<(), TooLong> {
        if c.is_control() && c != '\n' && c != '\t' {
            return Ok(());
        }
        self.insert_str(c.encode_utf8(&mut [0; 4]))
    }

    pub fn newline(&mut self) -> Result<(), TooLong> {
        self.insert_char('\n')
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

    /// Deletes the character at the cursor; nothing at the end.
    pub fn delete(&mut self) {
        if self.cursor >= self.text.chars().count() {
            return;
        }
        let at = self.byte_index(self.cursor);
        self.text.remove(at);
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    /// To the same character column of the previous line, clamped to its length; nothing on the
    /// first line.
    pub fn up(&mut self) {
        let lines = self.line_lengths();
        let (line, column) = self.position(&lines);
        if line == 0 {
            return;
        }
        let start: usize = lines[..line - 1].iter().map(|len| len + 1).sum();
        self.cursor = start + column.min(lines[line - 1]);
    }

    /// To the same character column of the next line, clamped to its length; nothing on the last
    /// line.
    pub fn down(&mut self) {
        let lines = self.line_lengths();
        let (line, column) = self.position(&lines);
        if line + 1 >= lines.len() {
            return;
        }
        let start: usize = lines[..=line].iter().map(|len| len + 1).sum();
        self.cursor = start + column.min(lines[line + 1]);
    }

    /// To the start of the current line.
    pub fn home(&mut self) {
        let lines = self.line_lengths();
        let (_, column) = self.position(&lines);
        self.cursor -= column;
    }

    /// To the end of the current line.
    pub fn end(&mut self) {
        let lines = self.line_lengths();
        let (line, column) = self.position(&lines);
        self.cursor += lines[line] - column;
    }

    /// The `height` lines to draw in `width` columns, and where the cursor is in them.
    ///
    /// Stateless: the top line is the highest one that keeps the cursor's line visible. Each line
    /// is windowed on its own with the shared 002 rule, so nothing wraps and a wide character is
    /// never split.
    pub fn view(&self, width: usize, height: usize) -> EditorView {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let (cursor_line, cursor_column) = self.position(&self.line_lengths());
        let top = cursor_line.saturating_sub(height.saturating_sub(1));
        let mut shown = Vec::new();
        let mut cursor = (0, 0);
        for (line, text) in lines.iter().enumerate().skip(top).take(height) {
            let on_cursor = line == cursor_line;
            let (visible, column) =
                window_line(text, if on_cursor { cursor_column } else { 0 }, width);
            if on_cursor {
                cursor = (
                    u16::try_from(line - top).unwrap_or(u16::MAX),
                    u16::try_from(column).unwrap_or(u16::MAX),
                );
            }
            shown.push(visible);
        }
        EditorView {
            lines: shown,
            cursor,
        }
    }

    /// The prompt typed: `None` when the text has nothing but spaces, tabs, and line breaks. A
    /// line break after the last visible character is not part of the prompt; spaces and tabs are
    /// kept (FR-005).
    pub fn submission(&self) -> Option<PromptText> {
        let visible_end = self.text.trim_end_matches([' ', '\t', '\n']).len();
        if visible_end == 0 {
            return None;
        }
        let (visible, tail) = self.text.split_at(visible_end);
        let mut text = visible.to_string();
        text.extend(tail.chars().filter(|c| *c != '\n'));
        PromptText::parse(&text).ok()
    }

    /// Applies one key press of the editor: every row of the key table (research Q-11) except
    /// `Enter`, `Esc`, `Tab`, and `BackTab`, which the caller owns. `Ctrl+J` breaks a line, a
    /// plain or Shift character is typed, and any other Ctrl or Alt chord does nothing.
    pub fn apply_key(&mut self, key: KeyEvent) -> Result<(), TooLong> {
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('j') {
            return self.newline();
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Ok(());
        }
        match key.code {
            KeyCode::Char(c) => return self.insert_char(c),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Up => self.up(),
            KeyCode::Down => self.down(),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            _ => {}
        }
        Ok(())
    }

    /// The characters of every line, without the line break.
    fn line_lengths(&self) -> Vec<usize> {
        self.text
            .split('\n')
            .map(|line| line.chars().count())
            .collect()
    }

    /// The cursor's line and its character column in that line.
    fn position(&self, lines: &[usize]) -> (usize, usize) {
        let mut left = self.cursor;
        for (line, len) in lines.iter().enumerate() {
            if left <= *len {
                return (line, left);
            }
            left -= len + 1;
        }
        let last = lines.len().saturating_sub(1);
        (last, lines.get(last).copied().unwrap_or(0))
    }

    /// Byte offset of the character at index `chars` (the end of the text when past it).
    fn byte_index(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(index, _)| index)
    }
}

impl fmt::Debug for PromptEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "PromptEditor({} chars, cursor {})",
            self.text.chars().count(),
            self.cursor
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn press(code: KeyCode) -> KeyEvent {
        key(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        key(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    /// An editor holding `text`, the cursor at the end.
    fn typed(text: &str) -> PromptEditor {
        let mut editor = PromptEditor::new();
        editor.insert_str(text).unwrap();
        editor
    }

    #[test]
    fn enter_confirms_ctrl_j_breaks_line() {
        let mut editor = typed("ab");
        // Enter is the caller's: the editor leaves it alone.
        editor.apply_key(press(KeyCode::Enter)).unwrap();
        assert_eq!(editor.text(), "ab");
        editor.apply_key(ctrl('j')).unwrap();
        editor.apply_key(press(KeyCode::Char('c'))).unwrap();
        assert_eq!(editor.text(), "ab\nc");
        assert_eq!(editor.cursor, 4);
    }

    #[test]
    fn crlf_and_cr_become_lf() {
        let editor = typed("a\r\nb\rc\n\rd");
        assert_eq!(editor.text(), "a\nb\nc\n\nd");
        assert_eq!(editor.cursor, 8);
    }

    #[test]
    fn tab_typed_does_nothing_tab_pasted_kept() {
        let mut editor = typed("a");
        editor.apply_key(press(KeyCode::Tab)).unwrap();
        editor.apply_key(press(KeyCode::BackTab)).unwrap();
        assert_eq!(editor.text(), "a");
        editor.insert_str("\tb").unwrap();
        assert_eq!(editor.text(), "a\tb");
    }

    #[test]
    fn ctrl_and_alt_chords_do_nothing() {
        let mut editor = typed("ab\ncd");
        let before = editor.clone();
        for modifiers in [
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ] {
            for code in [
                KeyCode::Char('x'),
                KeyCode::Char('j'),
                KeyCode::Backspace,
                KeyCode::Delete,
                KeyCode::Left,
                KeyCode::Up,
                KeyCode::Home,
            ] {
                if modifiers == KeyModifiers::CONTROL && code == KeyCode::Char('j') {
                    continue;
                }
                editor.apply_key(key(code, modifiers)).unwrap();
                assert_eq!(editor, before, "{code:?} with {modifiers:?}");
            }
        }
        // Shift alone types.
        editor
            .apply_key(key(KeyCode::Char('X'), KeyModifiers::SHIFT))
            .unwrap();
        assert_eq!(editor.text(), "ab\ncdX");
    }

    #[test]
    fn up_down_keep_char_column_clamped() {
        let mut editor = typed("abcdef\nxy\n\u{65e5}\u{672c}\u{8a9e}z");
        // End of the last line: column 4.
        editor.up();
        assert_eq!(editor.cursor, "abcdef\nxy".chars().count()); // clamped to the end of "xy"
        editor.up();
        assert_eq!(editor.cursor, 2); // column 2 of the first line
        editor.up();
        assert_eq!(editor.cursor, 2); // first line: nothing
        editor.right();
        editor.right();
        editor.down();
        assert_eq!(editor.cursor, "abcdef\nxy".chars().count()); // column 4 clamped to 2
        editor.left();
        editor.down();
        assert_eq!(editor.cursor, "abcdef\nxy\n".chars().count() + 1); // column 1 of the last line
        editor.down();
        assert_eq!(editor.cursor, "abcdef\nxy\n".chars().count() + 1); // last line: nothing
    }

    #[test]
    fn home_end_current_line() {
        let mut editor = typed("abc\ndef");
        editor.left();
        editor.home();
        assert_eq!(editor.cursor, 4);
        editor.end();
        assert_eq!(editor.cursor, 7);
        editor.up();
        editor.end();
        assert_eq!(editor.cursor, 3);
        editor.home();
        assert_eq!(editor.cursor, 0);
        // An empty line.
        let mut editor = typed("a\n\nb");
        editor.up();
        editor.home();
        assert_eq!(editor.cursor, 2);
        editor.end();
        assert_eq!(editor.cursor, 2);
    }

    #[test]
    fn left_right_cross_line_breaks() {
        let mut editor = typed("a\nb");
        editor.left();
        editor.left();
        assert_eq!(editor.cursor, 1);
        editor.left();
        assert_eq!(editor.cursor, 0);
        editor.left();
        assert_eq!(editor.cursor, 0);
        editor.right();
        editor.right();
        assert_eq!(editor.cursor, 2); // after the line break, on the second line
        editor.right();
        editor.right();
        assert_eq!(editor.cursor, 3);
    }

    #[test]
    fn delete_and_backspace() {
        let mut editor = typed("a\nb");
        editor.left();
        editor.backspace(); // removes the line break
        assert_eq!(editor.text(), "ab");
        assert_eq!(editor.cursor, 1);
        editor.delete();
        assert_eq!(editor.text(), "a");
        editor.delete(); // at the end: nothing
        assert_eq!(editor.text(), "a");
        editor.home();
        editor.backspace(); // at the start: nothing
        assert_eq!(editor.text(), "a");
        editor.apply_key(press(KeyCode::Delete)).unwrap();
        assert_eq!(editor.text(), "");
        assert!(editor.is_empty());
    }

    #[test]
    fn whitespace_only_is_no_submission() {
        for text in ["", " ", "\t", "\n", " \n\t\n "] {
            assert_eq!(typed(text).submission(), None, "{text:?}");
        }
        assert!(typed(".").submission().is_some());
    }

    #[test]
    fn trailing_line_breaks_dropped_spaces_kept() {
        let submitted = |text: &str| typed(text).submission().map(|p| p.as_str().to_string());
        assert_eq!(submitted("fix it\n\n\n").as_deref(), Some("fix it"));
        assert_eq!(submitted("fix it  \t").as_deref(), Some("fix it  \t"));
        assert_eq!(submitted("fix it \n \n").as_deref(), Some("fix it  "));
        assert_eq!(submitted("a\n\nb\n").as_deref(), Some("a\n\nb"));
        assert_eq!(submitted("\n\n  a").as_deref(), Some("\n\n  a"));
    }

    #[test]
    fn control_chars_dropped_on_type_and_paste() {
        let mut editor = PromptEditor::new();
        editor.insert_str("a\u{1b}[31m\0b\u{7f}\u{85}c").unwrap();
        assert_eq!(editor.text(), "a[31mbc");
        editor.insert_char('\u{1b}').unwrap();
        editor.insert_char('\r').unwrap();
        editor.insert_char('\0').unwrap();
        assert_eq!(editor.text(), "a[31mbc");
        assert_eq!(editor.cursor, 7);
    }

    #[test]
    fn limit_counts_scalars_after_normalization() {
        let mut editor = PromptEditor::new();
        // A multi-byte character is one scalar value.
        editor
            .insert_str(&"\u{e9}".repeat(PROMPT_LIMIT - 2))
            .unwrap();
        // "\r\n" is one character after normalization, and the dropped escape counts for nothing.
        editor.insert_str("\r\n\u{1b}").unwrap();
        assert_eq!(editor.text().chars().count(), PROMPT_LIMIT - 1);
        editor.insert_char('z').unwrap();
        assert_eq!(editor.text().chars().count(), PROMPT_LIMIT);
        assert_eq!(editor.insert_char('y'), Err(TooLong));
        assert_eq!(editor.newline(), Err(TooLong));
    }

    #[test]
    fn over_limit_refused_whole() {
        let mut editor = typed(&"a".repeat(PROMPT_LIMIT - 3));
        let before = editor.clone();
        assert_eq!(editor.insert_str("bcde"), Err(TooLong));
        assert_eq!(editor, before);
        editor.insert_str("bcd").unwrap();
        assert_eq!(editor.text().chars().count(), PROMPT_LIMIT);
    }

    #[test]
    fn view_is_stateless_and_follows_the_cursor_line() {
        let editor = typed("l0\nl1\nl2\nl3\nl4\nl5");
        let view = editor.view(10, 3);
        assert_eq!(view.lines, ["l3", "l4", "l5"]);
        assert_eq!(view.cursor, (2, 2));
        let mut editor = editor;
        for _ in 0..5 {
            editor.up();
        }
        let view = editor.view(10, 3);
        assert_eq!(view.lines, ["l0", "l1", "l2"]);
        assert_eq!(view.cursor, (0, 2));
        // A short text shows fewer lines than the height.
        assert_eq!(typed("a").view(10, 5).lines, ["a"]);
        assert_eq!(PromptEditor::new().view(10, 5).lines, [""]);
    }

    #[test]
    fn view_windows_each_line_and_never_splits_a_wide_character() {
        let editor = typed("0123456789\n\u{65e5}\u{672c}\u{8a9e}");
        let view = editor.view(5, 5);
        // The cursor is at the end of the wide line: the window drops the first character.
        assert_eq!(view.lines, ["01234", "\u{672c}\u{8a9e}"]);
        assert_eq!(view.cursor, (1, 4));
    }

    #[test]
    fn debug_is_redacted() {
        let editor = typed("secret-sentinel");
        assert_eq!(format!("{editor:?}"), "PromptEditor(15 chars, cursor 15)");
    }
}
