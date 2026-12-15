#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Antigravity readiness against the recorded screens of `tests/samples/antigravity/`
//! (contracts/tool-adapter.md §4): every sample is read by the real adapter and must come out as
//! its header says.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use oxherd::adapters::AgentTool;
use oxherd::adapters::antigravity::Antigravity;
use oxherd::status::screen::ScreenText;

const SAMPLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/antigravity");

/// The files of contracts/tool-adapter.md §4 "required set".
const REQUIRED: [&str; 10] = [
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
];

/// One sample file: its header fields and the rows after the `---` line.
struct Sample {
    name: String,
    version: Option<String>,
    ready: Option<String>,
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
                    _ => {}
                }
            }
            let body: String = lines.collect();
            Sample {
                name,
                version,
                ready,
                screen: ScreenText::from_rows(body.lines()),
            }
        })
        .collect()
}

#[test]
fn every_sample_matches_its_header() {
    let all = samples();
    assert!(!all.is_empty(), "no samples in {SAMPLE_DIR}");
    for sample in &all {
        let name = &sample.name;
        let version = sample
            .version
            .as_deref()
            .unwrap_or_else(|| panic!("{name}: missing field `antigravity-version`"));
        assert!(
            !version.is_empty(),
            "{name}: empty field `antigravity-version`"
        );
        let ready = sample
            .ready
            .as_deref()
            .unwrap_or_else(|| panic!("{name}: missing field `ready`"));
        assert!(
            ["yes", "no"].contains(&ready),
            "{name}: `ready` is {ready:?}"
        );

        assert_eq!(
            Antigravity.is_ready(&sample.screen),
            ready == "yes",
            "{name}: is_ready does not match the header"
        );
        assert_eq!(
            Antigravity.classify(&sample.screen),
            None,
            "{name}: Antigravity is never classified"
        );
        assert!(
            !Antigravity.is_selection_dialog(&sample.screen),
            "{name}: Antigravity has no selection dialog"
        );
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
