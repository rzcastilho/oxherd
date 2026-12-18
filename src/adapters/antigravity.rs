//! Antigravity adapter: launch, and the reading of its screen (contracts/tool-adapter.md §3). Every
//! cue about how Antigravity looks lives in this file. The cues are authored, not recorded from the
//! real tool (assumption A-1).

use super::{
    AgentTool, Capabilities, Classification, Confidence, DetectedStatus, FolderFile, Verdict,
};
use crate::status::screen::{ScreenText, is_blank_row};

/// How many of the last non-blank rows the ready cue looks at.
const READY_ROWS: usize = 8;
/// The bottom zone holds this many of the last non-blank rows.
const BOTTOM_ZONE: usize = 14;
/// The question of a dialog is among this many non-blank rows above its first option.
const QUESTION_ROWS: usize = 4;
const POINTER: char = '❯';
const BORDERS: [char; 2] = ['│', '┃'];

/// How the Antigravity adapter reports status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMode {
    /// Working, Waiting, and Idle from the screen.
    Full,
    /// Readiness and liveness only: no Waiting, no Idle (feature 012).
    Reduced,
}

/// The mode of the registered instance. Switching the shipped mode is a change to this line only.
pub const SHIPPED_MODE: StatusMode = StatusMode::Full;

/// The Antigravity command-line agent.
#[derive(Debug, Clone, Copy)]
pub struct Antigravity {
    mode: StatusMode,
}

impl Antigravity {
    /// The instance the registry holds.
    pub const SHIPPED: Antigravity = Antigravity::new(SHIPPED_MODE);

    pub const fn new(mode: StatusMode) -> Self {
        Self { mode }
    }

    pub const fn mode(&self) -> StatusMode {
        self.mode
    }
}

impl AgentTool for Antigravity {
    fn id(&self) -> &'static str {
        "antigravity"
    }

    fn display_name(&self) -> &'static str {
        "Antigravity"
    }

    fn command(&self) -> &'static str {
        "agy"
    }

    /// Full: an answer for every screen (research R-02). Reduced: no detection (research L-15).
    fn classify(&self, screen: &ScreenText) -> Option<Classification> {
        match self.mode {
            StatusMode::Full => Some(classify_full(screen)),
            StatusMode::Reduced => None,
        }
    }

    /// Full: a confident Waiting verdict. Reduced: no detection, so no selection dialog is ever
    /// recognized.
    fn is_selection_dialog(&self, screen: &ScreenText) -> bool {
        match self.mode {
            StatusMode::Full => matches!(
                self.classify(screen),
                Some(Classification {
                    verdict: Verdict::Detected(DetectedStatus::Waiting),
                    confidence: Confidence::Confident,
                    ..
                })
            ),
            StatusMode::Reduced => false,
        }
    }

    /// Full: readiness and Idle. Reduced: readiness only, so no Idle (research AG-02).
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            readiness: true,
            idle: self.mode == StatusMode::Full,
        }
    }

    /// Ready when an input row (`>` alone, or `> ` and text), with or without its box border, is
    /// among the last non-blank rows. The real tool's layout is unverified (assumption A-AG1).
    fn is_ready(&self, screen: &ScreenText) -> bool {
        screen
            .rows
            .iter()
            .rev()
            .filter(|row| !is_blank_row(row))
            .take(READY_ROWS)
            .any(|row| is_input_row(row))
    }

    /// Antigravity has no permission file for the main folder (C-14).
    fn folder_permissions(&self, _oxherd: &str) -> Option<FolderFile> {
        None
    }
}

/// The full-mode answer for `screen`: the Activity, Live dialog, and Input cues, combined.
fn classify_full(screen: &ScreenText) -> Classification {
    let rows = &screen.rows;
    let non_blank: Vec<usize> = (0..rows.len())
        .filter(|&row| !is_blank_row(&rows[row]))
        .collect();
    let zone = &non_blank[non_blank.len().saturating_sub(BOTTOM_ZONE)..];
    let ready_rows = &non_blank[non_blank.len().saturating_sub(READY_ROWS)..];
    let input = ready_rows.iter().any(|&row| is_input_row(&rows[row]));
    let activity = zone.iter().any(|&row| is_activity(&rows[row]));
    let dialog = live_dialog(rows, &non_blank, zone);
    match (activity, dialog, input) {
        (true, None, _) => Classification::working(),
        (false, Some(question), false) => Classification::waiting(question),
        (false, None, true) => Classification::idle(),
        // No cue at all, or cues that contradict each other.
        _ => Classification::undecidable(),
    }
}

/// `row` without one leading and one trailing border character and the spaces next to them.
fn inner(row: &str) -> &str {
    let row = row.trim();
    let row = row.strip_prefix(BORDERS).unwrap_or(row);
    let row = row.strip_suffix(BORDERS).unwrap_or(row);
    row.trim()
}

/// Whether `row`, without its border, is `>` or starts with `> `.
fn is_input_row(row: &str) -> bool {
    let row = inner(row);
    row == ">" || row.starts_with("> ")
}

/// The Activity cue of one row: a spinner line (a braille glyph, one space, then text), or the
/// interrupt hint.
fn is_activity(row: &str) -> bool {
    let spinner = inner(row)
        .strip_prefix(|glyph| ('\u{2801}'..='\u{28ff}').contains(&glyph))
        .and_then(|rest| rest.strip_prefix(' '))
        .is_some_and(|text| !text.trim().is_empty());
    spinner || row.to_ascii_lowercase().contains("esc to interrupt")
}

/// `(n, pointer)` of an option row `[❯ ]?<n>. <text>`: its number and whether it starts with the
/// pointer. A leading `>` is never a pointer.
fn option(inner: &str) -> Option<(u32, bool)> {
    let (pointer, rest) = match inner.strip_prefix(POINTER) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, inner),
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let number = rest[..digits].parse().ok()?;
    let text = rest[digits..].strip_prefix(". ")?;
    (!text.trim().is_empty()).then_some((number, pointer))
}

/// The Live dialog cue: `Some(question)` for the lowest numbered choice in the bottom zone `zone`
/// (row indexes in order) that is still open, `None` when there is none. A choice is a run of at
/// least two consecutive option rows numbered 1, 2, 3, … with exactly one pointer. It is open when
/// no input row is below its last option. Its question is the nearest row ending with `?` among
/// the `QUESTION_ROWS` non-blank rows directly above option 1, or `None` when there is no such row.
fn live_dialog(rows: &[String], non_blank: &[usize], zone: &[usize]) -> Option<Option<usize>> {
    zone.iter().rev().find_map(|&start| {
        if !matches!(option(inner(&rows[start])), Some((1, _))) {
            return None;
        }
        let mut pointers = 0;
        let mut next = start;
        let mut number = 0;
        while zone.contains(&next) {
            match option(inner(&rows[next])) {
                Some((n, pointer)) if n == number + 1 => {
                    number = n;
                    pointers += usize::from(pointer);
                }
                _ => break,
            }
            next += 1;
        }
        let answered = rows[next..].iter().any(|row| is_input_row(row));
        if number < 2 || pointers != 1 || answered {
            return None;
        }
        let question = non_blank
            .iter()
            .rev()
            .filter(|&&row| row < start)
            .take(QUESTION_ROWS)
            .find(|&&row| inner(&rows[row]).ends_with('?'))
            .copied();
        Some(question)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{DetectedStatus, Verdict};

    const FULL: Antigravity = Antigravity::new(StatusMode::Full);
    const REDUCED: Antigravity = Antigravity::new(StatusMode::Reduced);

    #[test]
    fn antigravity_has_no_permission_file_in_either_mode() {
        for tool in [FULL, REDUCED] {
            assert_eq!(tool.folder_permissions("/opt/bin/oxherd"), None);
        }
    }

    const WORKING: Verdict = Verdict::Detected(DetectedStatus::Working);
    const WAITING: Verdict = Verdict::Detected(DetectedStatus::Waiting);
    const IDLE: Verdict = Verdict::Detected(DetectedStatus::Idle);

    fn classify(rows: &[&str]) -> Classification {
        let screen = ScreenText::from_rows(rows);
        let classification = FULL.classify(&screen).unwrap();
        assert!(classification.is_valid_for(&screen), "{classification:?}");
        classification
    }

    fn verdict(rows: &[&str]) -> Verdict {
        classify(rows).verdict
    }

    #[test]
    fn registered_instance_is_full_mode() {
        assert_eq!(Antigravity::SHIPPED.mode(), StatusMode::Full);
    }

    #[test]
    fn reduced_mode_is_the_012_adapter() {
        assert_eq!(
            REDUCED.capabilities(),
            Capabilities {
                readiness: true,
                idle: false
            }
        );
        for rows in [
            &[][..],
            &["> "][..],
            &["Do you want to proceed?", "❯ 1. Yes"][..],
            &["⠋ Working… (esc to interrupt)"][..],
        ] {
            let screen = ScreenText::from_rows(rows);
            assert_eq!(REDUCED.classify(&screen), None, "{rows:?}");
            assert!(!REDUCED.is_selection_dialog(&screen), "{rows:?}");
        }
    }

    #[test]
    fn identity_and_ready_cue_equal_in_both_modes() {
        assert_eq!(FULL.id(), REDUCED.id());
        assert_eq!(FULL.display_name(), REDUCED.display_name());
        assert_eq!(FULL.command(), REDUCED.command());
        for rows in [
            &[][..],
            &["│ > │"][..],
            &["> fix it"][..],
            &["Sign in", "❯ 1. Sign in with Google"][..],
        ] {
            let screen = ScreenText::from_rows(rows);
            assert_eq!(
                FULL.is_ready(&screen),
                REDUCED.is_ready(&screen),
                "{rows:?}"
            );
        }
    }

    #[test]
    fn full_mode_declares_readiness_and_idle() {
        assert_eq!(
            FULL.capabilities(),
            Capabilities {
                readiness: true,
                idle: true
            }
        );
    }

    #[test]
    fn activity_is_a_spinner_line_or_the_interrupt_hint() {
        for rows in [
            &["⠋ Thinking…"][..],
            &["│ ⠹ Compiling the crate │"][..],
            &["Working (Esc to Interrupt)"][..],
            &["⠋ Thinking…", "│ > │"][..],
            &["working on it, esc to interrupt", "│ > typed │"][..],
        ] {
            assert_eq!(verdict(rows), WORKING, "{rows:?}");
        }
        // A bare glyph, or a glyph without text, is not a spinner line.
        for rows in [&["⠋"][..], &["⠋ "][..], &["⠋x loading"][..]] {
            assert_eq!(verdict(rows), Verdict::Undecidable, "{rows:?}");
        }
    }

    #[test]
    fn live_dialog_is_waiting_with_its_question_row() {
        let rows = [
            "● Running the tests",
            "",
            " Do you want to allow this?",
            " ❯ 1. Yes",
            "   2. No",
        ];
        let answer = classify(&rows);
        assert_eq!(answer.verdict, WAITING);
        assert_eq!(answer.question, Some(2));
        assert!(FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn live_dialog_without_a_question_row_is_waiting_without_question() {
        let answer = classify(&["Pick one", " ❯ 1. Plan A", "   2. Plan B"]);
        assert_eq!(answer.verdict, WAITING);
        assert_eq!(answer.question, None);
    }

    #[test]
    fn dialog_with_an_input_row_below_is_not_live() {
        let rows = [
            "Allow it?",
            "❯ 1. Yes",
            "  2. No",
            "● done",
            "│ >                │",
        ];
        assert_eq!(verdict(&rows), IDLE);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn typed_input_is_idle() {
        assert_eq!(verdict(&["● done", "│ > fix the test │"]), IDLE);
    }

    #[test]
    fn plain_text_question_is_idle() {
        assert_eq!(verdict(&["● Should I split the module?", "│ > │"]), IDLE);
    }

    #[test]
    fn activity_with_a_live_dialog_is_undecidable() {
        let rows = [
            "⠋ Compiling… (esc to interrupt)",
            "Allow?",
            "❯ 1. Yes",
            "  2. No",
        ];
        assert_eq!(verdict(&rows), Verdict::Undecidable);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn unknown_screens_are_undecidable() {
        for rows in [
            &[][..],
            &["", "   "][..],
            &["Antigravity 0.9 build 2210", "usage: antigravity [options]"][..],
        ] {
            assert_eq!(verdict(rows), Verdict::Undecidable, "{rows:?}");
        }
    }

    #[test]
    fn a_leading_angle_bracket_is_not_an_option_pointer() {
        assert_eq!(verdict(&["Pick", "> 1. Yes", "  2. No"]), IDLE);
    }

    #[test]
    fn a_numbered_list_without_a_pointer_is_not_a_dialog() {
        let rows = ["Pick one?", "  1. Plan A", "  2. Plan B"];
        assert_eq!(verdict(&rows), Verdict::Undecidable);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn two_pointers_are_not_a_dialog() {
        let rows = ["Pick one?", "❯ 1. Plan A", "❯ 2. Plan B"];
        assert_eq!(verdict(&rows), Verdict::Undecidable);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn a_list_of_fewer_than_two_options_is_not_a_dialog() {
        assert_eq!(
            verdict(&["Proceed?", "❯ 1. Yes"]),
            Verdict::Undecidable,
            "one option"
        );
    }

    #[test]
    fn a_list_not_numbered_from_one_in_order_is_not_a_dialog() {
        for rows in [
            &["Pick one?", "❯ 2. Plan A", "  3. Plan B"][..],
            &["Pick one?", "❯ 1. Plan A", "  3. Plan C"][..],
            &["Pick one?", "  1. Plan A", "❯ 3. Plan C", "  2. Plan B"][..],
        ] {
            assert_eq!(verdict(rows), Verdict::Undecidable, "{rows:?}");
        }
    }

    #[test]
    fn an_option_run_broken_by_another_row_is_not_a_dialog() {
        let rows = [
            "Pick one?",
            "❯ 1. Plan A",
            "a note in between",
            "  2. Plan B",
        ];
        assert_eq!(verdict(&rows), Verdict::Undecidable);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn a_question_row_too_far_above_is_dropped_but_the_dialog_still_waits() {
        // With four non-blank rows between, the question is the fifth row above option 1.
        let far = [
            "Allow it?",
            "one",
            "",
            "two",
            "three",
            "four",
            "❯ 1. Yes",
            "  2. No",
        ];
        let answer = classify(&far);
        assert_eq!(answer.verdict, WAITING);
        assert_eq!(answer.question, None);
        // With three rows between, it is the fourth, which is within reach.
        let near = [
            "Allow it?",
            "one",
            "",
            "two",
            "three",
            "❯ 1. Yes",
            "  2. No",
        ];
        let answer = classify(&near);
        assert_eq!(answer.verdict, WAITING);
        assert_eq!(answer.question, Some(0));
    }

    #[test]
    fn text_typed_in_the_input_row_below_a_dialog_is_still_idle() {
        let rows = ["Allow it?", "❯ 1. Yes", "  2. No", "│ > some typed text │"];
        assert_eq!(verdict(&rows), IDLE);
        assert!(!FULL.is_selection_dialog(&ScreenText::from_rows(rows)));
    }

    #[test]
    fn is_selection_dialog_is_true_iff_waiting() {
        for rows in [
            &["Allow?", "❯ 1. Yes", "  2. No"][..],
            &["│ > │"][..],
            &["⠋ Working…"][..],
            &["nothing to see"][..],
        ] {
            let screen = ScreenText::from_rows(rows);
            assert_eq!(
                FULL.is_selection_dialog(&screen),
                classify(rows).verdict == WAITING,
                "{rows:?}"
            );
        }
    }

    #[test]
    fn ready_cue_table() {
        let long_tail: Vec<&str> = std::iter::once("> ")
            .chain(std::iter::repeat_n("line", 8))
            .collect();
        let cases: [(&[&str], bool); 13] = [
            (&[], false),
            (&["", "   ", "╭────╮"], false),
            (&["Sign in to continue", "❯ 1. Sign in with Google"], false),
            (&["Loading workspace…"], false),
            (
                &["Do you trust the files in this folder?", "❯ 1. Yes"],
                false,
            ),
            (&["│ >                                    │"], true),
            (&["│ > fix the failing test               │"], true),
            (&[">"], true),
            (&["a > b"], false),
            (&[">>"], false),
            (&[">foo"], false),
            (&["-> next"], false),
            (&long_tail, false),
        ];
        for (rows, ready) in cases {
            let screen = ScreenText::from_rows(rows);
            assert_eq!(Antigravity::SHIPPED.is_ready(&screen), ready, "{rows:?}");
        }
    }

    #[test]
    fn ready_cue_reads_only_the_last_eight_non_blank_rows() {
        let mut rows = vec!["│ > │", "", "╰────╯"];
        rows.extend(std::iter::repeat_n("footer", 7));
        assert!(Antigravity::SHIPPED.is_ready(&ScreenText::from_rows(&rows)));
        rows.push("one more");
        assert!(!Antigravity::SHIPPED.is_ready(&ScreenText::from_rows(&rows)));
    }

    #[test]
    fn ready_cue_accepts_heavy_borders_and_skips_blank_rows() {
        assert!(Antigravity::SHIPPED.is_ready(&ScreenText::from_rows(["┃ > hi ┃", "", "   "])));
    }

    #[test]
    fn last_reply_line_is_always_none() {
        for rows in [
            &["● NEED: approve the migration?", "────────────", "> "][..],
            &["NEED: x"][..],
            &[][..],
        ] {
            assert_eq!(
                Antigravity::SHIPPED.last_reply_line(&ScreenText::from_rows(rows)),
                None,
                "{rows:?}"
            );
        }
    }
}
