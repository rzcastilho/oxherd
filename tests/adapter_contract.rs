#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The rules every tool adapter keeps (contracts/tool-adapter.md §2, rules C1 to C7), checked by
//! one shared suite against the scripted fakes, Claude Code, and Antigravity. C8 (no input, no
//! files, no environment) is checked at source level by `tests/architecture.rs`.

use std::fs;
use std::path::PathBuf;

use oxherd::adapters::antigravity::{Antigravity, StatusMode};
use oxherd::adapters::claude_code::ClaudeCode;
use oxherd::adapters::{
    AgentTool, Capabilities, Classification, DetectedStatus, FakeDetection, SESSION_TOOLS, Verdict,
};
use oxherd::status::screen::ScreenText;

const SAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples");

/// Scripted answers that never include Idle, for a fake that has no `idle` capability.
static SCRIPT_WITHOUT_IDLE: [(&str, Option<Classification>); 3] = [
    ("working", Some(Classification::working())),
    ("dialog", Some(Classification::waiting(Some(0)))),
    ("unclear", Some(Classification::undecidable())),
];

/// The same script with an Idle answer.
static SCRIPT: [(&str, Option<Classification>); 4] = [
    ("working", Some(Classification::working())),
    ("dialog", Some(Classification::waiting(Some(0)))),
    ("idle", Some(Classification::idle())),
    ("unclear", Some(Classification::undecidable())),
];

static SCRIPTED: FakeDetection = FakeDetection::new(&SCRIPT);
static NO_IDLE: FakeDetection =
    FakeDetection::new(&SCRIPT_WITHOUT_IDLE).with_capabilities(Capabilities {
        readiness: false,
        idle: false,
    });
static WITHOUT_DETECTION: FakeDetection = FakeDetection::WITHOUT_DETECTION;
static READY_ON: FakeDetection = FakeDetection::ready_on(&["ready"]);
static NOT_READY_ANYWAY: FakeDetection =
    FakeDetection::ready_on(&["ready"]).with_capabilities(Capabilities {
        readiness: false,
        idle: false,
    });

/// Screens whose first row is a scripted or unknown answer of the fakes, plus the empty screen.
fn scripted_screens() -> Vec<ScreenText> {
    let rows: [&[&str]; 8] = [
        &[],
        &[""],
        &["working"],
        &["dialog", "1. Yes", "2. No"],
        &["idle"],
        &["unclear"],
        &["ready", "> "],
        &["something else"],
    ];
    rows.iter()
        .map(|rows| ScreenText::from_rows(*rows))
        .collect()
}

/// `\xHH`, `\r`, `\t`, and `\\` decoded, as the host would have captured the output.
fn decode_raw(body: &str) -> String {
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
                let hex = body.get(i + 2..i + 4).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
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
            other => panic!("unknown escape after a backslash: {other:?}"),
        }
    }
    String::from_utf8(out).unwrap()
}

/// The screen of every `.screen` and `.raw` file in `tests/samples/<dir>`, in name order, with
/// the file name for messages.
fn sample_screens(dir: &str) -> Vec<(String, ScreenText)> {
    let dir = PathBuf::from(SAMPLES).join(dir);
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "screen" || ext == "raw")
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no samples in {dir:?}");
    paths
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            let (_, body) = text
                .split_once("\n---\n")
                .unwrap_or_else(|| panic!("{path:?}: no `---` line"));
            let body = if path.extension().is_some_and(|ext| ext == "raw") {
                decode_raw(body)
            } else {
                body.to_string()
            };
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, ScreenText::from_rows(body.lines()))
        })
        .collect()
}

/// Checks rules C1 to C6 of `tool` over every screen of `screens`.
fn check_contract(tool: &dyn AgentTool, screens: &[ScreenText]) {
    let name = tool.id();
    let capabilities = tool.capabilities();
    for (at, screen) in screens.iter().enumerate() {
        let context = format!("{name}, screen {at}: {:?}", screen.rows);

        // C1: pure. The same screen gives the same answers.
        let classification = tool.classify(screen);
        let ready = tool.is_ready(screen);
        let dialog = tool.is_selection_dialog(screen);
        assert_eq!(
            classification,
            tool.classify(screen),
            "C1 classify, {context}"
        );
        assert_eq!(ready, tool.is_ready(screen), "C1 is_ready, {context}");
        assert_eq!(
            dialog,
            tool.is_selection_dialog(screen),
            "C1 is_selection_dialog, {context}"
        );

        if let Some(answer) = classification {
            // C2: the answer keeps the `Classification` rules.
            assert!(answer.is_valid_for(screen), "C2, {context}: {answer:?}");

            // C3: never Starting or Exited. `DetectedStatus` has no such variant, and this
            // `match` stays exhaustive over it.
            if let Verdict::Detected(status) = answer.verdict {
                match status {
                    DetectedStatus::Working | DetectedStatus::Waiting | DetectedStatus::Idle => {}
                }

                // C4: no `idle` capability means never `Detected(Idle)`.
                assert!(
                    capabilities.idle || status != DetectedStatus::Idle,
                    "C4, {context}"
                );
            }
        } else {
            // C6: no classification means no selection dialog.
            assert!(!dialog, "C6, {context}");
        }

        // C5: no `readiness` capability means never ready.
        assert!(capabilities.readiness || !ready, "C5, {context}");
    }
}

#[test]
fn fake_adapters_keep_the_contract() {
    let screens = scripted_screens();
    let fakes: [&dyn AgentTool; 5] = [
        &SCRIPTED,
        &NO_IDLE,
        &WITHOUT_DETECTION,
        &READY_ON,
        &NOT_READY_ANYWAY,
    ];
    for fake in fakes {
        check_contract(fake, &screens);
    }
    // The fakes do answer: the suite is not passing on silence alone.
    assert!(READY_ON.is_ready(&screens[6]));
    assert!(!NOT_READY_ANYWAY.is_ready(&screens[6]));
    assert_eq!(
        SCRIPTED.classify(&screens[4]),
        Some(Classification::idle()),
        "the scripted fake answers Idle"
    );
}

#[test]
fn claude_code_keeps_the_contract() {
    let screens: Vec<ScreenText> = sample_screens("claude_code")
        .into_iter()
        .map(|(_, screen)| screen)
        .collect();
    check_contract(&ClaudeCode, &screens);
}

#[test]
fn antigravity_keeps_the_contract() {
    let screens: Vec<ScreenText> = sample_screens("antigravity")
        .into_iter()
        .chain(sample_screens("claude_code"))
        .map(|(_, screen)| screen)
        .collect();
    for mode in [StatusMode::Full, StatusMode::Reduced] {
        check_contract(&Antigravity::new(mode), &screens);
    }
}

/// C7: every session tool has a stored id the state file accepts, and no two session tools share
/// an id or a command. The id and the command are separate names: Antigravity is stored as
/// `antigravity` but launched as `agy`.
#[test]
fn session_tools_have_known_ids_and_distinct_commands() {
    assert!(!SESSION_TOOLS.is_empty());
    let mut ids = std::collections::HashSet::new();
    let mut commands = std::collections::HashSet::new();
    for tool in SESSION_TOOLS {
        assert!(
            oxherd::sessions::ToolId::parse(tool.id()).is_some(),
            "C7, {}: unknown id {}",
            tool.display_name(),
            tool.id()
        );
        assert!(ids.insert(tool.id()), "C7, duplicate id {}", tool.id());
        assert!(
            commands.insert(tool.command()),
            "C7, duplicate command {}",
            tool.command()
        );
    }
}
