#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Antigravity status against the recorded screens of `tests/samples/antigravity/`
//! (contracts/tool-adapter.md §4): every sample is read by both modes of the adapter and must come
//! out as its header says.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use oxherd::adapters::antigravity::{Antigravity, StatusMode};
use oxherd::adapters::{AgentTool, Confidence, DetectedStatus, Verdict};
use oxherd::status::screen::ScreenText;

const SAMPLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/antigravity");

/// The files of contracts/tool-adapter.md §4 "required set" (assertion 6 is the test below).
const REQUIRED: [&str; 18] = [
    "starting-blank",
    "starting-login",
    "starting-first-run",
    "starting-trust",
    "starting-loading",
    "ready-empty",
    "ready-extra-lines",
    "ready-typed",
    "unknown-shape",
    "permission-like",
    "working-activity",
    "working-with-input",
    "waiting-permission-command",
    "waiting-question",
    "waiting-choice",
    "idle-plain-question",
    "idle-transcript-old-permission",
    "conflicting-permission-and-activity",
];

/// One sample file: its header fields and the rows after the `---` line.
struct Sample {
    name: String,
    version: Option<String>,
    ready: Option<String>,
    expect: Option<String>,
    confidence: Option<String>,
    question: Option<String>,
    screen: ScreenText,
}

/// Every file of the directory, in name order.
fn samples() -> Vec<Sample> {
    let mut paths: Vec<PathBuf> = fs::read_dir(SAMPLE_DIR)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = fs::read_to_string(path).unwrap();
            let mut version = None;
            let mut ready = None;
            let mut expect = None;
            let mut confidence = None;
            let mut question = None;
            let mut lines = text.split_inclusive('\n');
            for line in lines.by_ref() {
                let line = line.trim_end_matches('\n');
                if line == "---" {
                    break;
                }
                match line.split_once(':') {
                    Some(("antigravity-version", value)) => {
                        version = Some(value.trim().to_string())
                    }
                    Some(("ready", value)) => ready = Some(value.trim().to_string()),
                    Some(("expect", value)) => expect = Some(value.trim().to_string()),
                    Some(("confidence", value)) => confidence = Some(value.trim().to_string()),
                    Some(("question", value)) => question = Some(value.trim().to_string()),
                    _ => {}
                }
            }
            let body: String = lines.collect();
            Sample {
                name,
                version,
                ready,
                expect,
                confidence,
                question,
                screen: ScreenText::from_rows(body.lines()),
            }
        })
        .collect()
}

/// The header field `key` of `sample`, which must be present.
fn field<'a>(sample: &Sample, key: &str, value: &'a Option<String>) -> &'a str {
    value
        .as_deref()
        .unwrap_or_else(|| panic!("{}: missing field `{key}`", sample.name))
}

#[test]
fn every_sample_matches_its_header() {
    let full = Antigravity::new(StatusMode::Full);
    let reduced = Antigravity::new(StatusMode::Reduced);
    let all = samples();
    assert!(!all.is_empty(), "no samples in {SAMPLE_DIR}");
    for sample in &all {
        let name = &sample.name;
        let version = field(sample, "antigravity-version", &sample.version);
        assert!(
            !version.is_empty(),
            "{name}: empty field `antigravity-version`"
        );
        let ready = field(sample, "ready", &sample.ready);
        assert!(
            ["yes", "no"].contains(&ready),
            "{name}: `ready` is {ready:?}"
        );
        let expect = field(sample, "expect", &sample.expect);
        assert!(
            ["working", "waiting", "idle", "undecidable"].contains(&expect),
            "{name}: `expect` is {expect:?}"
        );
        let confidence = field(sample, "confidence", &sample.confidence);
        assert!(
            ["confident", "low"].contains(&confidence),
            "{name}: `confidence` is {confidence:?}"
        );
        assert_eq!(
            confidence == "low",
            expect == "undecidable",
            "{name}: `confidence` is low iff `expect` is undecidable"
        );
        assert!(
            sample.question.is_none() || expect == "waiting",
            "{name}: `question` only goes with `expect: waiting`"
        );

        // 1. Readiness is the 012 cue in both modes.
        for adapter in [&full, &reduced] {
            assert_eq!(
                adapter.is_ready(&sample.screen),
                ready == "yes",
                "{name}: is_ready does not match the header in {:?}",
                adapter.mode()
            );
        }

        // 2. Full: the answer of the header.
        let classification = full
            .classify(&sample.screen)
            .unwrap_or_else(|| panic!("{name}: full mode classifies every screen"));
        assert!(
            classification.is_valid_for(&sample.screen),
            "{name}: {classification:?} is not valid"
        );
        let verdict = match classification.verdict {
            Verdict::Detected(DetectedStatus::Working) => "working",
            Verdict::Detected(DetectedStatus::Waiting) => "waiting",
            Verdict::Detected(DetectedStatus::Idle) => "idle",
            Verdict::Undecidable => "undecidable",
        };
        assert_eq!(verdict, expect, "{name}: verdict");
        let level = match classification.confidence {
            Confidence::Confident => "confident",
            Confidence::Low => "low",
        };
        assert_eq!(level, confidence, "{name}: confidence");
        let question = classification
            .question
            .map(|row| sample.screen.rows[row].trim());
        assert_eq!(question, sample.question.as_deref(), "{name}: question");

        // 3. Full: a selection dialog exactly when Waiting.
        assert_eq!(
            full.is_selection_dialog(&sample.screen),
            expect == "waiting",
            "{name}: is_selection_dialog"
        );

        // 4. Reduced: no detection.
        assert_eq!(
            reduced.classify(&sample.screen),
            None,
            "{name}: reduced mode never classifies"
        );
        assert!(
            !reduced.is_selection_dialog(&sample.screen),
            "{name}: reduced mode has no selection dialog"
        );

        // 5. An unreadable screen is never Waiting or Idle.
        if expect == "undecidable" {
            assert!(
                !matches!(
                    classification.verdict,
                    Verdict::Detected(DetectedStatus::Waiting | DetectedStatus::Idle)
                ),
                "{name}: undecidable screen read as Waiting or Idle"
            );
        }
    }
}

#[test]
fn required_samples_are_present() {
    let found: BTreeSet<String> = samples().into_iter().map(|sample| sample.name).collect();
    let required: BTreeSet<String> = REQUIRED
        .iter()
        .map(|name| format!("{name}.screen"))
        .collect();
    let missing: Vec<_> = required.difference(&found).collect();
    assert!(missing.is_empty(), "missing samples: {missing:?}");
    let unknown: Vec<_> = found.difference(&required).collect();
    assert!(
        unknown.is_empty(),
        "unknown files in {SAMPLE_DIR}: {unknown:?}"
    );
}
