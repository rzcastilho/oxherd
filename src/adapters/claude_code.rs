//! Claude Code adapter: launch, and the reading of its screen (contracts/tool-adapter.md "Claude
//! Code classification"). Every cue about how Claude Code looks lives in this file.

use super::{
    AgentTool, Capabilities, Classification, Confidence, DetectedStatus, FolderFile, Verdict,
    control_rules,
};
use crate::status::screen::{ScreenText, is_blank_row};

/// Anthropic's Claude Code command-line agent.
#[derive(Debug, Clone, Copy)]
pub struct ClaudeCode;

/// The bottom zone holds this many of the last non-empty rows.
const BOTTOM_ZONE: usize = 14;
/// The ready frame is looked for among this many of the last non-empty rows.
const READY_ROWS: usize = 8;
/// The question of a dialog is among this many non-empty rows above its options.
const QUESTION_ROWS: usize = 4;
/// The fewest box-drawing characters of a frame row.
const FRAME_WIDTH: usize = 10;
/// The glyphs that start a spinner line.
const SPINNERS: [char; 7] = ['·', '✢', '✳', '✶', '✻', '✽', '*'];
const POINTER: char = '❯';
const BORDER: char = '│';
/// The glyph that starts a reply row.
const MARKER: char = '●';

impl AgentTool for ClaudeCode {
    fn id(&self) -> &'static str {
        "claude"
    }

    fn display_name(&self) -> &'static str {
        "Claude Code"
    }

    fn command(&self) -> &'static str {
        "claude"
    }

    fn classify(&self, screen: &ScreenText) -> Option<Classification> {
        let rows = &screen.rows;
        let non_empty: Vec<usize> = (0..rows.len())
            .filter(|&row| !is_blank_row(&rows[row]))
            .collect();
        let zone = &non_empty[non_empty.len().saturating_sub(BOTTOM_ZONE)..];
        let activity = zone.iter().any(|&row| is_activity(&rows[row]));
        let dialog = dialog_question(rows, &non_empty, zone);
        let ready = is_ready_frame(rows, &non_empty);
        Some(match (activity, dialog, ready) {
            (true, None, _) => Classification::working(),
            (false, Some(question), false) => Classification::waiting(Some(question)),
            (false, None, true) => Classification::idle(),
            // No cue at all, or cues that contradict each other.
            _ => Classification::undecidable(),
        })
    }

    /// The numbered-choice cue of `classify` (research Q-05): a confident Waiting verdict.
    fn is_selection_dialog(&self, screen: &ScreenText) -> bool {
        matches!(
            self.classify(screen),
            Some(Classification {
                verdict: Verdict::Detected(DetectedStatus::Waiting),
                confidence: Confidence::Confident,
                ..
            })
        )
    }

    /// Claude Code is classified at Idle; its start is not read through a ready cue.
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            readiness: false,
            idle: true,
        }
    }

    fn is_ready(&self, _screen: &ScreenText) -> bool {
        false
    }

    /// The last non-empty row of the reply above the prompt frame (contracts/escalation-cue.md §1).
    fn last_reply_line<'a>(&self, screen: &'a ScreenText) -> Option<&'a str> {
        let rows = &screen.rows;
        let non_empty: Vec<usize> = (0..rows.len())
            .filter(|&row| !is_blank_row(&rows[row]))
            .collect();
        let prompt = ready_prompt_row(rows, &non_empty)?;
        let mut above = (0..prompt)
            .rev()
            .filter(|&row| !is_blank_row(&rows[row]))
            .peekable();
        // Rows of box-drawing only count as blank; a separator with a title is the one frame row
        // that does not.
        let _ = above.next_if(|&row| is_frame_row(&rows[row]));
        let line = above.find(|&row| !is_turn_summary(inner(&rows[row])))?;
        let row = &rows[line];
        // A titled separator that is not the prompt's own is no reply: the tool cannot tell.
        if is_frame_row(row) {
            return None;
        }
        let text = inner(row);
        Some(text.strip_prefix(MARKER).unwrap_or(text).trim_start())
    }

    /// `.claude/settings.json` with the `ctl` rules under `permissions.allow` and
    /// `permissions.ask` (contracts/main-folder.md §5), pretty, with a trailing newline.
    fn folder_permissions(&self, oxherd: &str) -> Option<FolderFile> {
        let (allow, ask) = control_rules(oxherd);
        let settings = serde_json::json!({ "permissions": { "allow": allow, "ask": ask } });
        let mut text = serde_json::to_string_pretty(&settings).ok()?;
        text.push('\n');
        Some(FolderFile {
            path: ".claude/settings.json",
            text,
        })
    }
}

/// `row` without one leading and one trailing `│` and the spaces next to them.
fn inner(row: &str) -> &str {
    let row = row.trim();
    let row = row.strip_prefix(BORDER).unwrap_or(row);
    let row = row.strip_suffix(BORDER).unwrap_or(row);
    row.trim()
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257f}').contains(&c)
}

/// The Activity cue of one row: the interrupt hint, or a spinner line.
fn is_activity(row: &str) -> bool {
    row.to_ascii_lowercase().contains("esc to interrupt") || is_spinner_line(inner(row))
}

/// A spinner glyph, one space, then a run of non-space characters that ends with `…`.
fn is_spinner_line(inner: &str) -> bool {
    let mut chars = inner.chars();
    let Some(glyph) = chars.next() else {
        return false;
    };
    let Some(rest) = SPINNERS
        .contains(&glyph)
        .then(|| chars.as_str().strip_prefix(' '))
        .flatten()
    else {
        return false;
    };
    let word = rest.split(' ').next().unwrap_or_default();
    word.strip_suffix('…')
        .is_some_and(|before| !before.is_empty())
}

/// `(n, pointer)` of an option row `[❯ ]?<n>. <text>`: its number and whether it starts with the
/// pointer.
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

/// The Dialog cue: the row index of the question of a numbered choice in the bottom zone `zone`
/// (row indexes in order), if there is one. A choice is a run of at least two consecutive option
/// rows numbered 1, 2, 3, … with exactly one pointer; its question is the nearest row ending with
/// `?` among the non-empty rows directly above it.
fn dialog_question(rows: &[String], non_empty: &[usize], zone: &[usize]) -> Option<usize> {
    for &start in zone {
        if option(inner(&rows[start])) != Some((1, true))
            && option(inner(&rows[start])) != Some((1, false))
        {
            continue;
        }
        let mut pointers = 0;
        let mut last = start;
        let mut number = 0;
        while zone.contains(&last) {
            match option(inner(&rows[last])) {
                Some((n, pointer)) if n == number + 1 => {
                    number = n;
                    pointers += usize::from(pointer);
                }
                _ => break,
            }
            last += 1;
        }
        if number < 2 || pointers != 1 {
            continue;
        }
        let above = non_empty.iter().rev().filter(|&&row| row < start);
        if let Some(&question) = above
            .take(QUESTION_ROWS)
            .find(|&&row| inner(&rows[row]).ends_with('?'))
        {
            return Some(question);
        }
    }
    None
}

/// Whether `row` is the input line of the prompt: `>` or `❯`, alone, before a `Try "…"`
/// placeholder, or before a draft the user has typed. Claude Code separates the pointer from the
/// text with a no-break space (U+00A0), so any whitespace counts as the separator. A numbered
/// option row (`❯ 1. Yes`) belongs to a dialog, not to the prompt.
fn is_prompt(inner: &str) -> bool {
    match inner
        .strip_prefix('>')
        .or_else(|| inner.strip_prefix(POINTER))
    {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix(char::is_whitespace)
            .is_some_and(|text| option(&format!("{POINTER} {}", text.trim_start())).is_none()),
        None => false,
    }
}

/// A row of box-drawing characters at least [`FRAME_WIDTH`] wide, a row that opens with such a
/// run and carries a title (Claude Code writes the session title into the separator above its
/// prompt: `──── title ─`), or the top or bottom border of a box.
fn is_frame_row(row: &str) -> bool {
    let row = row.trim();
    let drawing = row.chars().filter(|&c| is_box_drawing(c)).count();
    let only_drawing = row.chars().all(|c| c == ' ' || is_box_drawing(c));
    let leading = row.chars().take_while(|&c| is_box_drawing(c)).count();
    (only_drawing && drawing >= FRAME_WIDTH)
        || leading >= FRAME_WIDTH
        || (row.starts_with('╭') && row.ends_with('╮'))
        || (row.starts_with('╰') && row.ends_with('╯'))
}

/// The Ready frame cue: an empty prompt among the last [`READY_ROWS`] non-empty rows, closed by a
/// frame row above and below it.
fn is_ready_frame(rows: &[String], non_empty: &[usize]) -> bool {
    ready_prompt_row(rows, non_empty).is_some()
}

/// The row index of the last prompt row of the Ready frame cue, if there is one.
fn ready_prompt_row(rows: &[String], non_empty: &[usize]) -> Option<usize> {
    let tail = &non_empty[non_empty.len().saturating_sub(READY_ROWS)..];
    tail.iter().rev().copied().find(|&prompt| {
        if !is_prompt(inner(&rows[prompt])) {
            return false;
        }
        let present = |&row: &usize| !rows[row].trim().is_empty();
        let above = (0..prompt).rev().find(present);
        let below = (prompt + 1..rows.len()).find(present);
        [above, below]
            .iter()
            .all(|neighbor| neighbor.is_some_and(|row| is_frame_row(&rows[row])))
    })
}

/// A turn-summary row: a spinner glyph, one space, then text with ` · ` in it
/// (`✻ Worked for 2m · done`).
fn is_turn_summary(inner: &str) -> bool {
    let mut chars = inner.chars();
    chars.next().is_some_and(|glyph| SPINNERS.contains(&glyph))
        && chars
            .as_str()
            .strip_prefix(' ')
            .is_some_and(|text| text.contains(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{DetectedStatus, Verdict};

    fn classify(rows: &[&str]) -> Classification {
        let screen = ScreenText::from_rows(rows);
        let classification = ClaudeCode.classify(&screen).unwrap();
        assert!(classification.is_valid_for(&screen), "{classification:?}");
        classification
    }

    fn verdict(rows: &[&str]) -> Verdict {
        classify(rows).verdict
    }

    const WORKING: Verdict = Verdict::Detected(DetectedStatus::Working);
    const WAITING: Verdict = Verdict::Detected(DetectedStatus::Waiting);
    const IDLE: Verdict = Verdict::Detected(DetectedStatus::Idle);

    const FRAME: &str = "────────────────────────────────────────";

    // ---- folder_permissions (feature 023, research MS-10) ----

    fn permissions_of(oxherd: &str) -> serde_json::Value {
        let file = ClaudeCode.folder_permissions(oxherd).unwrap();
        assert_eq!(file.path, ".claude/settings.json");
        assert!(file.text.ends_with("}\n"), "{:?}", file.text);
        assert!(!file.text.ends_with("\n\n"), "{:?}", file.text);
        serde_json::from_str(&file.text).unwrap()
    }

    #[test]
    fn the_permission_file_allows_list_and_output_and_asks_for_spawn_and_stop() {
        let value = permissions_of("/opt/bin/oxherd");

        assert_eq!(
            value,
            serde_json::json!({
                "permissions": {
                    "allow": [
                        "Bash(/opt/bin/oxherd ctl list:*)",
                        "Bash(/opt/bin/oxherd ctl output:*)"
                    ],
                    "ask": [
                        "Bash(/opt/bin/oxherd ctl spawn:*)",
                        "Bash(/opt/bin/oxherd ctl stop:*)"
                    ]
                }
            })
        );
    }

    #[test]
    fn no_permission_rule_names_send() {
        let file = ClaudeCode.folder_permissions("/opt/bin/oxherd").unwrap();
        assert!(!file.text.contains("send"), "{}", file.text);
    }

    #[test]
    fn the_permission_file_is_pretty_with_a_trailing_newline() {
        let file = ClaudeCode.folder_permissions("/opt/bin/oxherd").unwrap();
        assert_eq!(
            file.text,
            "{\n  \"permissions\": {\n    \"allow\": [\n      \"Bash(/opt/bin/oxherd ctl list:*)\",\n      \"Bash(/opt/bin/oxherd ctl output:*)\"\n    ],\n    \"ask\": [\n      \"Bash(/opt/bin/oxherd ctl spawn:*)\",\n      \"Bash(/opt/bin/oxherd ctl stop:*)\"\n    ]\n  }\n}\n"
        );
    }

    #[test]
    fn a_path_with_quotes_a_space_and_an_accent_stays_valid_json_and_reads_back_identically() {
        let oxherd = "/home/jos\u{e9} \"x\"/it's/oxherd";

        let value = permissions_of(oxherd);

        for (list, verb) in [
            ("allow", "list"),
            ("allow", "output"),
            ("ask", "spawn"),
            ("ask", "stop"),
        ] {
            let rule = format!("Bash({oxherd} ctl {verb}:*)");
            let rules = value["permissions"][list].as_array().unwrap();
            assert!(rules.iter().any(|found| found == &rule), "{rule}");
        }
    }

    #[test]
    fn identity_is_unchanged() {
        assert_eq!(ClaudeCode.id(), "claude");
        assert_eq!(ClaudeCode.display_name(), "Claude Code");
        assert_eq!(ClaudeCode.command(), "claude");
    }

    #[test]
    fn an_empty_or_blank_screen_is_undecidable() {
        assert_eq!(classify(&[]), Classification::undecidable());
        assert_eq!(
            classify(&["", "   ", "╭──────────╮", "╰──────────╯"]),
            Classification::undecidable()
        );
    }

    // ---- Activity ----

    #[test]
    fn the_interrupt_hint_is_activity_in_any_letter_case() {
        for hint in [
            "(12s · esc to interrupt)",
            "ESC TO INTERRUPT",
            "Esc To Interrupt",
        ] {
            assert_eq!(verdict(&["some output", hint]), WORKING, "{hint}");
        }
    }

    #[test]
    fn a_spinner_line_is_activity_for_every_spinner_glyph() {
        for glyph in ['·', '✢', '✳', '✶', '✻', '✽', '*'] {
            let line = format!("{glyph} Pondering… (3s)");
            assert_eq!(verdict(&["output", &line]), WORKING, "{glyph}");
        }
        // Inside a box, with its border.
        assert_eq!(verdict(&["│ ✻ Thinking…      │"]), WORKING);
    }

    #[test]
    fn spinner_lines_need_the_exact_shape() {
        for line in [
            "✻Thinking…",           // no space after the glyph
            "✻  Thinking…",         // two spaces
            "✻ Thinking (12s)",     // no ellipsis ending the word
            "✻ …",                  // nothing before the ellipsis
            "- Thinking…",          // not a spinner glyph
            "Thinking… ✻",          // glyph not first
            "● Bash(cargo test) …", // a bullet is not a spinner
        ] {
            assert_eq!(verdict(&["output", line]), Verdict::Undecidable, "{line}");
        }
    }

    #[test]
    fn activity_above_the_bottom_zone_does_not_count() {
        let mut rows = vec!["✻ Thinking… (esc to interrupt)"];
        let filler: Vec<String> = (0..14).map(|i| format!("line {i}")).collect();
        rows.extend(filler.iter().map(String::as_str));
        assert_eq!(verdict(&rows), Verdict::Undecidable);
        // One row less and it is the 14th non-empty row from the bottom.
        assert_eq!(verdict(&rows[..14]), WORKING);
    }

    // ---- Dialog ----

    fn choice(question: &str, options: &[&str]) -> Vec<String> {
        let mut rows = vec![
            " Run the thing".to_string(),
            String::new(),
            question.to_string(),
        ];
        rows.extend(options.iter().map(|option| option.to_string()));
        rows
    }

    fn classify_owned(rows: &[String]) -> Classification {
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        classify(&rows)
    }

    #[test]
    fn a_numbered_choice_with_one_pointer_and_a_question_is_waiting() {
        let rows = choice(" Do you want to proceed?", &[" ❯ 1. Yes", "   2. No"]);
        assert_eq!(classify_owned(&rows), Classification::waiting(Some(2)));
        // The pointer may be on any option, and the options may be in a box.
        let rows = choice(
            "│ Do you want to proceed? │",
            &["│   1. Yes │", "│ ❯ 2. No  │", "│   3. Maybe │"],
        );
        assert_eq!(classify_owned(&rows), Classification::waiting(Some(2)));
    }

    #[test]
    fn without_the_pointer_or_with_two_there_is_no_dialog() {
        let none = choice(" Do you want to proceed?", &["   1. Yes", "   2. No"]);
        assert_eq!(classify_owned(&none).verdict, Verdict::Undecidable);
        let two = choice(" Do you want to proceed?", &[" ❯ 1. Yes", " ❯ 2. No"]);
        assert_eq!(classify_owned(&two).verdict, Verdict::Undecidable);
    }

    #[test]
    fn options_must_be_numbered_from_one_without_a_gap() {
        let gap = choice(" Do you want to proceed?", &[" ❯ 1. Yes", "   3. No"]);
        assert_eq!(classify_owned(&gap).verdict, Verdict::Undecidable);
        let late = choice(" Do you want to proceed?", &[" ❯ 2. Yes", "   3. No"]);
        assert_eq!(classify_owned(&late).verdict, Verdict::Undecidable);
        let single = choice(" Do you want to proceed?", &[" ❯ 1. Yes"]);
        assert_eq!(classify_owned(&single).verdict, Verdict::Undecidable);
        // A gap after two options leaves a run of two.
        let tail_gap = choice(
            " Do you want to proceed?",
            &[" ❯ 1. Yes", "   2. No", "   4. Later"],
        );
        assert_eq!(classify_owned(&tail_gap), Classification::waiting(Some(2)));
        // A blank row ends the run.
        let split = choice(" Do you want to proceed?", &[" ❯ 1. Yes", "", "   2. No"]);
        assert_eq!(classify_owned(&split).verdict, Verdict::Undecidable);
    }

    #[test]
    fn option_rows_need_a_dot_a_space_and_text() {
        for option in ["   2.No", "   2) No", "   2. ", "   two. No"] {
            let rows = choice(" Do you want to proceed?", &[" ❯ 1. Yes", option]);
            assert_eq!(
                classify_owned(&rows).verdict,
                Verdict::Undecidable,
                "{option}"
            );
        }
    }

    #[test]
    fn a_picker_whose_prompt_ends_with_a_colon_is_not_a_dialog() {
        let rows = choice(
            " Select login method:",
            &[" ❯ 1. Claude account", "   2. Anthropic Console"],
        );
        assert_eq!(classify_owned(&rows), Classification::undecidable());
    }

    #[test]
    fn the_question_is_among_the_four_non_empty_rows_above_the_options() {
        let options = [" ❯ 1. Yes", "   2. No"];
        let mut four = vec![" Really?".to_string()];
        four.extend((0..3).map(|i| format!(" detail {i}")));
        four.extend(options.iter().map(|option| option.to_string()));
        assert_eq!(classify_owned(&four), Classification::waiting(Some(0)));
        // Blank rows do not use up the window.
        let mut spaced = vec![
            " Really?".to_string(),
            String::new(),
            "─────────────".into(),
        ];
        spaced.extend((0..3).map(|i| format!(" detail {i}")));
        spaced.extend(options.iter().map(|option| option.to_string()));
        assert_eq!(classify_owned(&spaced), Classification::waiting(Some(0)));
        // A fifth row away is out of the window.
        let mut five = vec![" Really?".to_string()];
        five.extend((0..4).map(|i| format!(" detail {i}")));
        five.extend(options.iter().map(|option| option.to_string()));
        assert_eq!(classify_owned(&five).verdict, Verdict::Undecidable);
    }

    #[test]
    fn the_nearest_question_row_is_the_question() {
        let rows = vec![
            " Is this the file?".to_string(),
            " Do you want to proceed?".to_string(),
            " ❯ 1. Yes".to_string(),
            "   2. No".to_string(),
        ];
        assert_eq!(classify_owned(&rows), Classification::waiting(Some(1)));
    }

    #[test]
    fn a_dialog_above_the_bottom_zone_is_old_output() {
        let mut rows = vec![
            " Do you want to proceed?".to_string(),
            " ❯ 1. Yes".to_string(),
            "   2. No".to_string(),
        ];
        rows.extend((0..13).map(|i| format!("step {i}")));
        // 16 non-empty rows: the first option is the 15th from the bottom, outside the zone.
        assert_eq!(classify_owned(&rows).verdict, Verdict::Undecidable);
        // One row less: the options are inside the zone; only the question is above it.
        rows.pop();
        assert_eq!(classify_owned(&rows), Classification::waiting(Some(0)));
    }

    // ---- Ready frame ----

    #[test]
    fn an_empty_prompt_between_frame_rows_is_ready() {
        for prompt in [">", "> ", "❯", "│ >                │", "│ ❯ │"] {
            let rows = [" Done.", FRAME, prompt, FRAME, "  ? for shortcuts"];
            assert_eq!(classify(&rows), Classification::idle(), "{prompt:?}");
        }
    }

    #[test]
    fn a_placeholder_prompt_is_ready() {
        let rows = [FRAME, "> Try \"fix the failing test\"", FRAME];
        assert_eq!(verdict(&rows), IDLE);
        let rows = ["╭────╮", "│ ❯ Try \"fix it\" │", "╰────╯"];
        assert_eq!(verdict(&rows), IDLE);
    }

    #[test]
    fn a_titled_separator_above_the_prompt_is_a_frame_row() {
        let rows = [
            "✻ Sautéed for 1m 1s · done 22:00",
            "────────────────────────────────── Constitution compliance against repo ─",
            "❯ ",
            FRAME,
            "  ~/project on main",
            "  ⏵⏵ auto mode on (shift+tab to cycle) · ← 2 agents",
        ];
        assert_eq!(verdict(&rows), IDLE);
        // A short run before text is not a frame.
        let rows = ["── note ─", "❯", FRAME];
        assert_eq!(verdict(&rows), Verdict::Undecidable);
    }

    #[test]
    fn a_placeholder_after_a_no_break_space_is_ready() {
        // Claude Code draws its pointer and placeholder as `❯\u{a0}Try "…"`.
        let rows = [
            FRAME,
            "❯\u{a0}Try \"how does mod.rs work?\"",
            FRAME,
            "  ~/project on main",
        ];
        assert_eq!(verdict(&rows), IDLE);
        let rows = [FRAME, "❯\u{a0}fix the login", FRAME];
        assert_eq!(verdict(&rows), IDLE);
    }

    #[test]
    fn a_prompt_with_a_typed_draft_is_ready() {
        // A draft in the input box does not make the agent busy: with no activity cue, Idle.
        for prompt in [
            "> fix the login",
            "> Tr",
            "> Try fix",
            "❯\u{a0}fix the login",
        ] {
            let rows = [FRAME, prompt, FRAME];
            assert_eq!(verdict(&rows), IDLE, "{prompt}");
        }
        // A suggested prompt (Tab fills it in) is drawn in the input box like a draft.
        let rows = [
            "● Done.",
            FRAME,
            "❯\u{a0}run the tests and fix any failure",
            FRAME,
            "  ? for shortcuts                    Tab to accept",
        ];
        assert_eq!(verdict(&rows), IDLE);
        // No separator after the pointer: not a prompt.
        assert_eq!(verdict(&[FRAME, ">x", FRAME]), Verdict::Undecidable);
        // A draft never hides activity, and an option row is not a prompt.
        assert_eq!(
            verdict(&["✻ Thinking… (esc to interrupt)", FRAME, "> fix", FRAME]),
            WORKING
        );
        assert_eq!(verdict(&[FRAME, "❯ 1. Yes", FRAME]), Verdict::Undecidable);
    }

    #[test]
    fn the_prompt_needs_a_frame_row_above_and_below() {
        assert_eq!(verdict(&["output", ">", FRAME]), Verdict::Undecidable);
        assert_eq!(verdict(&[FRAME, ">", "output"]), Verdict::Undecidable);
        assert_eq!(verdict(&[FRAME, ">"]), Verdict::Undecidable);
        assert_eq!(verdict(&[">", FRAME]), Verdict::Undecidable);
        // A short run of drawing characters is not a frame row.
        assert_eq!(verdict(&["─────", ">", "─────"]), Verdict::Undecidable);
        // Blank rows between the prompt and its frame are skipped.
        assert_eq!(verdict(&[FRAME, "", ">", "  ", FRAME]), IDLE);
    }

    #[test]
    fn short_box_borders_count_as_frame_rows() {
        assert_eq!(verdict(&["╭─╮", "│ > │", "╰─╯"]), IDLE);
        assert_eq!(verdict(&["╭─╮", "│ > │", "─────"]), Verdict::Undecidable);
    }

    #[test]
    fn the_prompt_is_looked_for_in_the_last_eight_non_empty_rows_only() {
        let mut rows = vec![FRAME.to_string(), ">".to_string(), FRAME.to_string()];
        rows.extend((0..7).map(|i| format!("footer {i}")));
        let borrowed: Vec<&str> = rows.iter().map(String::as_str).collect();
        // The prompt is the 7th... non-empty row from the bottom: seen.
        assert_eq!(verdict(&borrowed), IDLE);
        rows.push("one more".to_string());
        rows.push("and another".to_string());
        let borrowed: Vec<&str> = rows.iter().map(String::as_str).collect();
        assert_eq!(verdict(&borrowed), Verdict::Undecidable);
    }

    // ---- The verdict table ----

    #[test]
    fn activity_with_a_ready_frame_is_working() {
        let rows = ["✻ Compiling…", FRAME, ">", FRAME];
        assert_eq!(classify(&rows), Classification::working());
    }

    #[test]
    fn activity_and_a_dialog_together_are_undecidable() {
        let mut rows = choice(" Do you want to proceed?", &[" ❯ 1. Yes", "   2. No"]);
        rows.push("(esc to interrupt)".to_string());
        assert_eq!(classify_owned(&rows), Classification::undecidable());
    }

    #[test]
    fn a_dialog_and_a_ready_frame_together_are_undecidable() {
        let mut rows = choice(" Do you want to proceed?", &[" ❯ 1. Yes", "   2. No"]);
        rows.extend([FRAME.to_string(), ">".to_string(), FRAME.to_string()]);
        assert_eq!(classify_owned(&rows), Classification::undecidable());
    }

    #[test]
    fn a_screen_with_no_cue_is_undecidable() {
        assert_eq!(
            classify(&["Loading workspace…", "just some text"]),
            Classification::undecidable()
        );
        assert_eq!(verdict(&["> typed", "output"]), Verdict::Undecidable);
        assert_eq!(WAITING, Verdict::Detected(DetectedStatus::Waiting));
    }

    #[test]
    fn the_adapter_never_answers_none() {
        assert!(ClaudeCode.classify(&ScreenText::from_rows(["x"])).is_some());
    }

    #[test]
    fn capabilities_are_idle_without_readiness() {
        assert_eq!(
            ClaudeCode.capabilities(),
            Capabilities {
                readiness: false,
                idle: true
            }
        );
        for rows in [&["> "][..], &["│ >  │"][..], &[][..]] {
            assert!(
                !ClaudeCode.is_ready(&ScreenText::from_rows(rows)),
                "{rows:?}"
            );
        }
    }

    // ---- last_reply_line (feature 024, contracts/escalation-cue.md §1) ----

    const BOX_TOP: &str = "╭────────────────────────────────────────────────────╮";
    const BOX_BOTTOM: &str = "╰────────────────────────────────────────────────────╯";

    fn last_reply(rows: &[&str]) -> Option<String> {
        let screen = ScreenText::from_rows(rows);
        ClaudeCode.last_reply_line(&screen).map(str::to_string)
    }

    #[test]
    fn the_reply_row_above_the_prompt_frame_is_the_last_reply_line() {
        let rows = ["> task", "", "● Done.", "", BOX_TOP, "│ >   │", BOX_BOTTOM];
        assert_eq!(last_reply(&rows).as_deref(), Some("Done."));
        let rows = ["● Done.", FRAME, ">", FRAME, "  ? for shortcuts"];
        assert_eq!(last_reply(&rows).as_deref(), Some("Done."));
    }

    #[test]
    fn blank_rows_between_the_reply_and_the_frame_are_skipped() {
        let rows = ["● Done.", "", "   ", "", FRAME, ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("Done."));
    }

    #[test]
    fn a_turn_summary_row_is_skipped() {
        let rows = [
            "● NEED: confirm the deploy?",
            "",
            "✻ Worked for 2m · done",
            "",
            BOX_TOP,
            "│ >   │",
            BOX_BOTTOM,
        ];
        assert_eq!(
            last_reply(&rows).as_deref(),
            Some("NEED: confirm the deploy?")
        );
    }

    #[test]
    fn a_spinner_glyph_row_without_a_summary_separator_is_the_line() {
        let rows = ["✻ Not a summary", FRAME, ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("✻ Not a summary"));
    }

    #[test]
    fn one_leading_marker_and_one_border_are_stripped_and_blanks_trimmed() {
        let rows = ["●   NEED: a", FRAME, ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("NEED: a"));
        let rows = ["  NEED: indented under the marker", FRAME, ">", FRAME];
        assert_eq!(
            last_reply(&rows).as_deref(),
            Some("NEED: indented under the marker")
        );
        let rows = ["│ ● text │", FRAME, ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("text"));
        let rows = ["● ● twice", FRAME, ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("● twice"));
    }

    #[test]
    fn no_prompt_frame_gives_no_line() {
        assert_eq!(last_reply(&["● Done.", "more output"]), None);
        assert_eq!(last_reply(&[]), None);
    }

    #[test]
    fn a_titled_separator_above_the_prompt_is_the_frame_row_not_the_reply() {
        let rows = ["● Done.", "────────────── sample-app ─", ">", FRAME];
        assert_eq!(last_reply(&rows).as_deref(), Some("Done."));
        // Nothing but frames above the prompt: the tool cannot tell.
        assert_eq!(last_reply(&[FRAME, ">", FRAME]), None);
        assert_eq!(
            last_reply(&["────────────── sample-app ─", ">", FRAME]),
            None
        );
    }
}
