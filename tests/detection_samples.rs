#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Claude Code status detection against the recorded output samples of
//! `tests/samples/claude_code/` (contracts/tool-adapter.md "Recorded samples"): every sample is
//! classified by the real adapter and must come out as its header says.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use oxherd::adapters::claude_code::ClaudeCode;
use oxherd::adapters::{AgentTool, Classification, Confidence, DetectedStatus, Verdict};
use oxherd::status::screen::ScreenText;

const SAMPLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/claude_code");

/// The files of contracts/tool-adapter.md "Required set", with the `expect` of each.
const REQUIRED: [(&str, &str); 19] = [
    ("starting-blank", "undecidable"),
    ("starting-welcome-loading", "undecidable"),
    ("starting-login", "undecidable"),
    ("starting-trust", "waiting"),
    ("working-thinking", "working"),
    ("working-tool", "working"),
    ("working-with-input", "working"),
    ("waiting-permission-bash", "waiting"),
    ("waiting-permission-edit", "waiting"),
    ("waiting-question", "waiting"),
    ("waiting-choice-plan", "waiting"),
    ("idle-empty", "idle"),
    ("idle-placeholder", "idle"),
    ("idle-transcript-old-dialog", "idle"),
    ("idle-network-error", "idle"),
    ("unrecognized-updated-layout", "undecidable"),
    ("conflicting-activity-and-dialog", "undecidable"),
    ("blank-redraw", "undecidable"),
    ("escapes-everywhere", "idle"),
];

/// The samples that have a `.raw` twin (the † rows of the contract's table).
const RAW_TWINS: [&str; 4] = [
    "working-thinking",
    "waiting-permission-bash",
    "idle-empty",
    "escapes-everywhere",
];

/// One sample file: its header fields and the rows after the `---` line.
struct Sample {
    path: PathBuf,
    version: Option<String>,
    expect: Option<String>,
    confidence: Option<String>,
    question: Option<String>,
    /// The `last-reply:` value: the expected `last_reply_line`, `none` for `None`. Outer `None`:
    /// the sample has no such key.
    last_reply: Option<Option<String>>,
    body: String,
}

impl Sample {
    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    /// The body as the host would have captured it: the `.raw` escapes decoded (L-07).
    fn rows(&self) -> Vec<String> {
        let text = if self.path.extension().is_some_and(|ext| ext == "raw") {
            decode_raw(&self.body, &self.name())
        } else {
            self.body.clone()
        };
        text.lines().map(str::to_string).collect()
    }

    fn screen(&self) -> ScreenText {
        ScreenText::from_rows(self.rows())
    }
}

/// `\xHH`, `\r`, `\t`, `\\` decoded; anything else after a backslash fails naming the file.
fn decode_raw(body: &str, file: &str) -> String {
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        match bytes.get(i + 1) {
            Some(b'x') => {
                let hex = body
                    .get(i + 2..i + 4)
                    .unwrap_or_else(|| panic!("{file}: truncated \\x escape"));
                out.push(
                    u8::from_str_radix(hex, 16)
                        .unwrap_or_else(|_| panic!("{file}: bad \\x escape \\x{hex}")),
                );
                i += 4;
            }
            Some(b'r') => {
                out.push(b'\r');
                i += 2;
            }
            Some(b't') => {
                out.push(b'\t');
                i += 2;
            }
            Some(b'\\') => {
                out.push(b'\\');
                i += 2;
            }
            other => panic!("{file}: unknown escape after a backslash: {other:?}"),
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| panic!("{file}: decoded body is not UTF-8"))
}

fn read_sample(path: &Path) -> Sample {
    let text = fs::read_to_string(path).unwrap();
    let mut sample = Sample {
        path: path.to_path_buf(),
        version: None,
        expect: None,
        confidence: None,
        question: None,
        last_reply: None,
        body: String::new(),
    };
    let mut lines = text.split_inclusive('\n');
    for line in lines.by_ref() {
        let line = line.trim_end_matches('\n');
        if line == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match key.trim() {
            "claude-code-version" => sample.version = Some(value),
            "expect" => sample.expect = Some(value),
            "confidence" => sample.confidence = Some(value),
            "question" => sample.question = Some(value),
            "last-reply" => {
                sample.last_reply = Some((value != "none").then_some(value));
            }
            _ => {}
        }
    }
    sample.body = lines.collect();
    sample
}

/// Every `.screen` and `.raw` file, in name order.
fn samples() -> Vec<Sample> {
    let mut paths: Vec<_> = fs::read_dir(SAMPLE_DIR)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "screen" || ext == "raw")
        })
        .collect();
    paths.sort();
    paths.iter().map(|path| read_sample(path)).collect()
}

fn classify(sample: &Sample) -> (ScreenText, Classification) {
    let screen = sample.screen();
    let classification = ClaudeCode
        .classify(&screen)
        .unwrap_or_else(|| panic!("{}: Claude Code has detection", sample.name()));
    (screen, classification)
}

#[test]
fn samples_have_required_fields() {
    let all = samples();
    assert!(!all.is_empty(), "no samples in {SAMPLE_DIR}");
    for sample in &all {
        let name = sample.name();
        for (field, value) in [
            ("claude-code-version", &sample.version),
            ("expect", &sample.expect),
            ("confidence", &sample.confidence),
        ] {
            let value = value
                .as_deref()
                .unwrap_or_else(|| panic!("{name}: missing field `{field}`"));
            assert!(!value.is_empty(), "{name}: empty field `{field}`");
        }
        let expect = sample.expect.as_deref().unwrap();
        assert!(
            ["working", "waiting", "idle", "undecidable"].contains(&expect),
            "{name}: `expect` is {expect:?}"
        );
        let confidence = sample.confidence.as_deref().unwrap();
        assert!(
            ["confident", "low"].contains(&confidence),
            "{name}: `confidence` is {confidence:?}"
        );
        assert_eq!(
            confidence == "low",
            expect == "undecidable",
            "{name}: `low` goes with `undecidable` and nothing else"
        );
        match (expect, &sample.question) {
            ("waiting", None) => panic!("{name}: missing field `question` (required with waiting)"),
            ("waiting", Some(question)) => {
                assert!(!question.is_empty(), "{name}: empty field `question`")
            }
            (_, Some(_)) => panic!("{name}: `question` is only for `expect: waiting`"),
            (_, None) => {}
        }
        assert!(
            !sample.body.trim().is_empty() || expect == "undecidable",
            "{name}: empty body"
        );
    }
}

#[test]
fn every_sample_classifies_as_recorded() {
    for sample in samples() {
        let name = sample.name();
        let (screen, classification) = classify(&sample);
        assert!(
            classification.is_valid_for(&screen),
            "{name}: invalid classification {classification:?}"
        );
        let expect = sample.expect.as_deref().unwrap();
        let verdict = match classification.verdict {
            Verdict::Detected(DetectedStatus::Working) => "working",
            Verdict::Detected(DetectedStatus::Waiting) => "waiting",
            Verdict::Detected(DetectedStatus::Idle) => "idle",
            Verdict::Undecidable => "undecidable",
        };
        assert_eq!(verdict, expect, "{name}: verdict");
        let confidence = match classification.confidence {
            Confidence::Confident => "confident",
            Confidence::Low => "low",
        };
        assert_eq!(
            confidence,
            sample.confidence.as_deref().unwrap(),
            "{name}: confidence"
        );
        match (&sample.question, classification.question) {
            (Some(expected), Some(row)) => {
                assert_eq!(screen.rows[row].trim(), expected, "{name}: question row")
            }
            (Some(_), None) => panic!("{name}: Waiting without a question row"),
            (None, Some(row)) => panic!("{name}: unexpected question row {row}"),
            (None, None) => {}
        }
    }
}

#[test]
fn required_sample_set_present() {
    let all = samples();
    let present: BTreeSet<String> = all
        .iter()
        .map(|sample| {
            sample
                .path
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    for (file, expect) in REQUIRED {
        let screen = all
            .iter()
            .find(|sample| sample.name() == format!("{file}.screen"))
            .unwrap_or_else(|| panic!("required sample {file}.screen is missing"));
        assert_eq!(
            screen.expect.as_deref(),
            Some(expect),
            "{file}: required `expect`"
        );
        assert!(present.contains(file));
    }
    // Every `expect` value is covered.
    let expects: BTreeSet<_> = all
        .iter()
        .filter_map(|sample| sample.expect.as_deref())
        .collect();
    assert_eq!(
        expects,
        BTreeSet::from(["idle", "undecidable", "waiting", "working"])
    );
    // A sample that is undecidable is never classified Waiting or Idle (SC-002, SC-004).
    for sample in all
        .iter()
        .filter(|sample| sample.expect.as_deref() == Some("undecidable"))
    {
        let (_, classification) = classify(sample);
        assert!(
            !matches!(
                classification.verdict,
                Verdict::Detected(DetectedStatus::Waiting | DetectedStatus::Idle)
            ),
            "{}: classified {classification:?}",
            sample.name()
        );
    }
    // The `.raw` twins named by the contract exist next to their `.screen`.
    for twin in RAW_TWINS {
        assert!(
            Path::new(SAMPLE_DIR).join(format!("{twin}.raw")).exists(),
            "{twin}.raw is missing"
        );
    }
}

#[test]
fn raw_samples_sanitize_to_their_screen() {
    let all = samples();
    let raws: Vec<_> = all
        .iter()
        .filter(|sample| sample.path.extension().is_some_and(|ext| ext == "raw"))
        .collect();
    assert!(
        raws.len() >= 4,
        "expected the .raw twins, found {}",
        raws.len()
    );
    for raw in raws {
        let twin = all
            .iter()
            .find(|sample| sample.path == raw.path.with_extension("screen"))
            .unwrap_or_else(|| panic!("{}: no .screen twin", raw.name()));
        // The raw bytes really carry escape sequences, so the comparison proves the sanitizer.
        let decoded = decode_raw(&raw.body, &raw.name());
        assert!(
            decoded.contains('\u{1b}'),
            "{}: no escape sequence in the raw body",
            raw.name()
        );
        assert_eq!(
            raw.screen().rows,
            twin.screen().rows,
            "{}: sanitized rows differ from {}",
            raw.name(),
            twin.name()
        );
        assert_eq!(raw.screen().hash, twin.screen().hash, "{}", raw.name());
    }
}

#[test]
fn selection_dialog_matches_waiting_samples() {
    let all = samples();
    for sample in &all {
        assert_eq!(
            ClaudeCode.is_selection_dialog(&sample.screen()),
            sample.expect.as_deref() == Some("waiting"),
            "{}: is_selection_dialog",
            sample.name()
        );
    }
    // The contract names these answers (contracts/tool-adapter.md §3), so a renamed sample cannot
    // make the loop above vacuous.
    for name in [
        "waiting-permission-bash.screen",
        "waiting-permission-bash.raw",
        "waiting-permission-edit.screen",
        "waiting-question.screen",
        "waiting-choice-plan.screen",
        "starting-trust.screen",
    ] {
        let sample = all
            .iter()
            .find(|sample| sample.name() == name)
            .unwrap_or_else(|| panic!("{name} is missing"));
        assert!(ClaudeCode.is_selection_dialog(&sample.screen()), "{name}");
    }
}

#[test]
fn last_reply_line_matches_recorded_samples() {
    let all = samples();
    let mut checked = 0;
    for sample in &all {
        let Some(expected) = &sample.last_reply else {
            continue;
        };
        let screen = sample.screen();
        assert_eq!(
            ClaudeCode.last_reply_line(&screen),
            expected.as_deref(),
            "{}: last_reply_line",
            sample.name()
        );
        checked += 1;
    }
    // Every idle sample carries the key (contracts/escalation-cue.md §4), so a dropped header
    // cannot make the loop above vacuous.
    for sample in all
        .iter()
        .filter(|sample| sample.expect.as_deref() == Some("idle"))
    {
        assert!(
            sample.last_reply.is_some(),
            "{}: idle sample without `last-reply:`",
            sample.name()
        );
    }
    for name in [
        "idle-need-cue.screen",
        "idle-need-not-last.screen",
        "idle-need-indented.screen",
        "idle-need-with-summary.screen",
    ] {
        assert!(
            all.iter().any(|sample| sample.name() == name),
            "{name} is missing"
        );
    }
    assert!(checked >= 11, "only {checked} samples have `last-reply:`");
}
