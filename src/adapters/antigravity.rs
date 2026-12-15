//! Antigravity adapter.

use super::{AgentTool, Capabilities, Classification};
use crate::status::screen::{ScreenText, is_blank_row};

/// How many of the last non-blank rows the ready cue looks at.
const READY_ROWS: usize = 8;

/// The Antigravity command-line agent.
#[derive(Debug, Clone, Copy)]
pub struct Antigravity;

impl AgentTool for Antigravity {
    fn id(&self) -> &'static str {
        "antigravity"
    }

    fn display_name(&self) -> &'static str {
        "Antigravity"
    }

    fn command(&self) -> &'static str {
        "antigravity"
    }

    /// No detection in this slice (research L-15).
    fn classify(&self, _screen: &ScreenText) -> Option<Classification> {
        None
    }

    /// No detection, so no selection dialog is ever recognized.
    fn is_selection_dialog(&self, _screen: &ScreenText) -> bool {
        false
    }

    /// Readiness only: Antigravity is never classified, so it has no Idle (research AG-02).
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            readiness: true,
            idle: false,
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
}

/// Whether `row`, without one border character at each end, is `>` or starts with `> `.
fn is_input_row(row: &str) -> bool {
    let row = row.trim();
    let row = row.strip_prefix(['│', '┃']).unwrap_or(row);
    let row = row.strip_suffix(['│', '┃']).unwrap_or(row).trim();
    row == ">" || row.starts_with("> ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_are_readiness_without_idle() {
        assert_eq!(
            Antigravity.capabilities(),
            Capabilities {
                readiness: true,
                idle: false
            }
        );
    }

    #[test]
    fn it_has_no_detection_and_no_selection_dialog() {
        for rows in [
            &[][..],
            &["> "][..],
            &["Do you want to proceed?", "❯ 1. Yes"][..],
        ] {
            let screen = ScreenText::from_rows(rows);
            assert_eq!(Antigravity.classify(&screen), None, "{rows:?}");
            assert!(!Antigravity.is_selection_dialog(&screen), "{rows:?}");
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
            assert_eq!(Antigravity.is_ready(&screen), ready, "{rows:?}");
        }
    }

    #[test]
    fn ready_cue_reads_only_the_last_eight_non_blank_rows() {
        let mut rows = vec!["│ > │", "", "╰────╯"];
        rows.extend(std::iter::repeat_n("footer", 7));
        assert!(Antigravity.is_ready(&ScreenText::from_rows(&rows)));
        rows.push("one more");
        assert!(!Antigravity.is_ready(&ScreenText::from_rows(&rows)));
    }

    #[test]
    fn ready_cue_accepts_heavy_borders_and_skips_blank_rows() {
        assert!(Antigravity.is_ready(&ScreenText::from_rows(["┃ > hi ┃", "", "   "])));
    }
}
