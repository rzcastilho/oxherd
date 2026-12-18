//! Agent tool adapters and detection.

pub mod antigravity;
pub mod claude_code;

use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::path::PathBuf;

use crate::search_path::find_executable;
use crate::status::screen::ScreenText;

use self::antigravity::Antigravity;
use self::claude_code::ClaudeCode;

/// What oxherd knows about one agent tool: how it is launched and how its screen is read.
///
/// An implementation of [`AgentTool::classify`] is pure (no I/O, no clock, no state between calls),
/// reads only the sanitized visible screen it is given, never returns Starting or Exited, and never
/// sends input (contracts/tool-adapter.md).
pub trait AgentTool: Debug {
    /// The value stored in saved state for sessions of this tool.
    fn id(&self) -> &'static str;
    /// The name shown to the user.
    fn display_name(&self) -> &'static str;
    /// The executable looked up on `PATH`.
    fn command(&self) -> &'static str;
    /// Classification of one sanitized visible screen. `None`: this tool has no detection.
    fn classify(&self, screen: &ScreenText) -> Option<Classification>;
    /// Whether `screen` asks the user to pick one of several options rather than to type text.
    /// Pure: reads only `screen`, never sends input, never reads files or the environment.
    fn is_selection_dialog(&self, screen: &ScreenText) -> bool;
    /// What this adapter can recognize. Constant for a given adapter.
    fn capabilities(&self) -> Capabilities;
    /// Whether `screen` shows the tool ready for typed input. Pure: reads only `screen`, never
    /// sends input, never reads files, the environment, or the clock. `false` whenever
    /// `capabilities().readiness` is `false`.
    fn is_ready(&self, screen: &ScreenText) -> bool;
    /// The file in the main session's folder that tells this tool which `oxherd ctl` commands it
    /// may run alone and which it asks about, for the program at `oxherd` (feature 023, research
    /// MS-10). Pure: no I/O. `None`: this tool has no such file.
    fn folder_permissions(&self, oxherd: &str) -> Option<FolderFile>;
    /// The last non-empty line of the agent's last reply on `screen`, without reply markers, or
    /// `None` when the tool cannot tell (feature 024, `contracts/escalation-cue.md` §1). Pure: no
    /// I/O, no clock, no state.
    fn last_reply_line<'a>(&self, _screen: &'a ScreenText) -> Option<&'a str> {
        None
    }
}

/// One file an adapter wants in the main session's folder: its path from the folder, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFile {
    pub path: &'static str,
    pub text: String,
}

/// The `ctl` rules of the main session for the program at `oxherd`, as `(allow, ask)`: reading
/// commands are allowed, `spawn` and `stop` are asked about, and `send` is on neither list, so the
/// tool's own default applies (contracts/main-folder.md §5).
fn control_rules(oxherd: &str) -> (Vec<String>, Vec<String>) {
    let rule = |verb: &str| format!("Bash({oxherd} ctl {verb}:*)");
    (
        vec![rule("list"), rule("output")],
        vec![rule("spawn"), rule("stop")],
    )
}

/// What an adapter can recognize. The status and prompt code read only this, never the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// `is_ready` can answer `true`: a Starting session leaves Starting through readiness.
    pub readiness: bool,
    /// `classify` can answer `Detected(Idle)`: a held prompt is delivered at Idle.
    pub idle: bool,
}

/// The status a screen shows (Starting is a lifecycle state and Exited comes from liveness, so an
/// adapter never answers either).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedStatus {
    Working,
    Waiting,
    Idle,
}

/// What the adapter decided about one screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Detected(DetectedStatus),
    /// The screen matches no known state, or matches contradicting ones.
    Undecidable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    Confident,
    Low,
}

/// The adapter's answer for one observation (data-model.md "Classification"). Transient: never
/// saved. Build it with [`Classification::working`], [`Classification::waiting`],
/// [`Classification::idle`], or [`Classification::undecidable`], which keep it valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    pub verdict: Verdict,
    pub confidence: Confidence,
    /// The row index of the question of a Waiting dialog, in the classified screen.
    pub question: Option<usize>,
}

impl Classification {
    pub const fn working() -> Self {
        Self::detected(DetectedStatus::Working, None)
    }

    /// A dialog is shown; `question` is the row of its question line, when known.
    pub const fn waiting(question: Option<usize>) -> Self {
        Self::detected(DetectedStatus::Waiting, question)
    }

    pub const fn idle() -> Self {
        Self::detected(DetectedStatus::Idle, None)
    }

    pub const fn undecidable() -> Self {
        Self {
            verdict: Verdict::Undecidable,
            confidence: Confidence::Low,
            question: None,
        }
    }

    const fn detected(status: DetectedStatus, question: Option<usize>) -> Self {
        Self {
            verdict: Verdict::Detected(status),
            confidence: Confidence::Confident,
            question,
        }
    }

    /// Whether this answer keeps the rules of `data-model.md` `Classification.verdict`,
    /// `Classification.confidence`, and `Classification.question` for `screen`: `Undecidable` goes
    /// with `Low` and a `Detected` verdict with `Confident`; a question is only with
    /// `Detected(Waiting)` and indexes a row of `screen`.
    pub fn is_valid_for(&self, screen: &ScreenText) -> bool {
        let confidence = match self.verdict {
            Verdict::Undecidable => Confidence::Low,
            Verdict::Detected(_) => Confidence::Confident,
        };
        let question = match (self.verdict, self.question) {
            (_, None) => true,
            (Verdict::Detected(DetectedStatus::Waiting), Some(row)) => row < screen.rows.len(),
            _ => false,
        };
        self.confidence == confidence && question
    }
}

/// Every tool oxherd supports, in the order notices name them.
pub const SUPPORTED_TOOLS: &[&dyn AgentTool] = &[&ClaudeCode, &Antigravity::SHIPPED];

/// The tools a session can be started with.
pub const SESSION_TOOLS: &[&dyn AgentTool] = SUPPORTED_TOOLS;

/// Whether one tool is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPresence {
    /// The tool's stored id ([`AgentTool::id`]), which need not match its command.
    pub id: &'static str,
    pub display_name: &'static str,
    pub command: &'static str,
    /// The executable that was found; `None` means the tool is missing.
    pub found: Option<PathBuf>,
}

/// Looks each tool up on `path`, without running it. The result follows the order of `tools`.
pub fn detect(tools: &[&dyn AgentTool], path: Option<&OsStr>) -> Vec<ToolPresence> {
    tools
        .iter()
        .map(|tool| ToolPresence {
            id: tool.id(),
            display_name: tool.display_name(),
            command: tool.command(),
            found: find_executable(tool.command(), path),
        })
        .collect()
}

/// Looks the session tools up on `PATH`. Nothing is cached: every call searches again, so a tool
/// installed or removed while oxherd runs is seen at once (FR-002).
#[derive(Debug, Clone)]
pub struct ToolLookup {
    tools: &'static [&'static dyn AgentTool],
    path: Option<OsString>,
}

impl ToolLookup {
    pub fn new(tools: &'static [&'static dyn AgentTool], path: Option<OsString>) -> Self {
        Self { tools, path }
    }

    /// The session tools with the `PATH` value of the process.
    pub fn for_sessions(path: Option<OsString>) -> Self {
        Self::new(SESSION_TOOLS, path)
    }

    /// The tools this lookup searches for, in the same order as [`ToolLookup::lookup`].
    pub fn tools(&self) -> &'static [&'static dyn AgentTool] {
        self.tools
    }

    /// Every tool, in order, with the executable found now (or `None`).
    pub fn lookup(&self) -> Vec<ToolPresence> {
        detect(self.tools, self.path.as_deref())
    }

    /// Only the installed tools, in order.
    pub fn installed(&self) -> Vec<ToolPresence> {
        self.lookup()
            .into_iter()
            .filter(|presence| presence.found.is_some())
            .collect()
    }

    /// The command names of every tool, for messages that say what was looked for.
    pub fn commands(&self) -> Vec<&'static str> {
        self.tools.iter().map(|tool| tool.command()).collect()
    }

    /// The stored id of every tool, in the same order as [`ToolLookup::commands`].
    pub fn ids(&self) -> Vec<&'static str> {
        self.tools.iter().map(|tool| tool.id()).collect()
    }

    /// The display name of every tool, in the same order as [`ToolLookup::commands`].
    pub fn display_names(&self) -> Vec<&'static str> {
        self.tools.iter().map(|tool| tool.display_name()).collect()
    }
}

/// A tool with caller-chosen names, for tests.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct FakeTool {
    display_name: &'static str,
    command: &'static str,
}

#[cfg(test)]
impl FakeTool {
    pub fn new(display_name: &'static str, command: &'static str) -> Self {
        Self {
            display_name,
            command,
        }
    }
}

#[cfg(test)]
impl AgentTool for FakeTool {
    fn id(&self) -> &'static str {
        self.command
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn command(&self) -> &'static str {
        self.command
    }

    fn classify(&self, _screen: &ScreenText) -> Option<Classification> {
        None
    }

    fn is_selection_dialog(&self, _screen: &ScreenText) -> bool {
        false
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            readiness: false,
            idle: false,
        }
    }

    fn is_ready(&self, _screen: &ScreenText) -> bool {
        false
    }

    fn folder_permissions(&self, _oxherd: &str) -> Option<FolderFile> {
        None
    }
}

/// A tool whose answers are scripted by the first row of the screen, for tests: the answer of the
/// first entry of `answers` whose text equals the first row; an unknown first row (or an empty
/// screen) gets `unknown`. It is ready when its capabilities say so and the first row is in `ready`.
/// A `static` of this type is handed out as `&'static dyn AgentTool`.
#[derive(Debug)]
pub struct FakeDetection {
    answers: &'static [(&'static str, Option<Classification>)],
    unknown: Option<Classification>,
    selections: &'static [&'static str],
    ready: &'static [&'static str],
    capabilities: Capabilities,
    reply: Option<&'static str>,
}

impl FakeDetection {
    /// Answers from `answers`; unknown screens are `Undecidable`.
    pub const fn new(answers: &'static [(&'static str, Option<Classification>)]) -> Self {
        Self {
            answers,
            unknown: Some(Classification::undecidable()),
            selections: &[],
            ready: &[],
            capabilities: Capabilities {
                readiness: false,
                idle: true,
            },
            reply: None,
        }
    }

    /// A tool with readiness and no detection: ready when the first row of the screen is in `rows`.
    pub const fn ready_on(rows: &'static [&'static str]) -> Self {
        Self {
            answers: &[],
            unknown: None,
            selections: &[],
            ready: rows,
            capabilities: Capabilities {
                readiness: true,
                idle: false,
            },
            reply: None,
        }
    }

    /// The same tool with other capabilities.
    pub const fn with_capabilities(self, capabilities: Capabilities) -> Self {
        Self {
            capabilities,
            ..self
        }
    }

    /// The first rows whose screens are selection dialogs.
    pub const fn with_selections(self, selections: &'static [&'static str]) -> Self {
        Self { selections, ..self }
    }

    /// The same tool with `row` as the last reply line of every screen.
    pub const fn with_reply(self, row: &'static str) -> Self {
        Self {
            reply: Some(row),
            ..self
        }
    }

    /// A tool without detection: answers `None` for every screen.
    pub const WITHOUT_DETECTION: Self = Self {
        answers: &[],
        unknown: None,
        selections: &[],
        ready: &[],
        capabilities: Capabilities {
            readiness: false,
            idle: false,
        },
        reply: None,
    };
}

impl AgentTool for FakeDetection {
    fn id(&self) -> &'static str {
        "scripted"
    }

    fn display_name(&self) -> &'static str {
        "Scripted"
    }

    fn command(&self) -> &'static str {
        "scripted"
    }

    fn classify(&self, screen: &ScreenText) -> Option<Classification> {
        let first = screen.rows.first().map(String::as_str);
        first
            .and_then(|row| self.answers.iter().find(|(text, _)| *text == row))
            .map_or(self.unknown, |(_, answer)| *answer)
    }

    fn is_selection_dialog(&self, screen: &ScreenText) -> bool {
        screen
            .rows
            .first()
            .is_some_and(|row| self.selections.contains(&row.as_str()))
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn is_ready(&self, screen: &ScreenText) -> bool {
        self.capabilities.readiness
            && screen
                .rows
                .first()
                .is_some_and(|row| self.ready.contains(&row.as_str()))
    }

    fn last_reply_line<'a>(&self, _screen: &'a ScreenText) -> Option<&'a str> {
        self.reply
    }

    /// `.fake/permissions.json` with the four rules as plain lines, so a test can tell a written
    /// permission file from none without naming a real tool.
    fn folder_permissions(&self, oxherd: &str) -> Option<FolderFile> {
        let (allow, ask) = control_rules(oxherd);
        let text: String = allow
            .iter()
            .chain(&ask)
            .map(|rule| format!("{rule}\n"))
            .collect();
        Some(FolderFile {
            path: ".fake/permissions.json",
            text,
        })
    }
}

/// The scripted tool of the unit tests.
#[cfg(test)]
pub type ScriptedTool = FakeDetection;

#[cfg(test)]
mod tests {
    use super::antigravity::StatusMode;
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    const CLAUDE: FakeTool = FakeTool {
        display_name: "Claude Code",
        command: "claude",
    };
    const ANTIGRAVITY: FakeTool = FakeTool {
        display_name: "Antigravity",
        command: "agy",
    };

    #[test]
    fn last_reply_line_defaults_to_none() {
        let screen = ScreenText::from_rows(["● NEED: x", "────────────", ">"]);
        assert_eq!(CLAUDE.last_reply_line(&screen), None);
        assert_eq!(ANTIGRAVITY.last_reply_line(&screen), None);
        assert_eq!(
            ScriptedTool::WITHOUT_DETECTION.last_reply_line(&screen),
            None
        );
    }

    #[test]
    fn the_fake_detection_returns_the_row_set_with_reply_for_any_screen() {
        static TOOL: FakeDetection = FakeDetection::new(&[]).with_reply("NEED: approve?");
        for rows in [&["a"][..], &[][..], &["NEED: other", "b"][..]] {
            assert_eq!(
                TOOL.last_reply_line(&ScreenText::from_rows(rows)),
                Some("NEED: approve?"),
                "{rows:?}"
            );
        }
        // The other answers of the tool are untouched.
        assert_eq!(TOOL.capabilities(), FakeDetection::new(&[]).capabilities());
    }

    #[test]
    fn the_fake_adapter_returns_the_four_rules_as_plain_lines() {
        let file = ScriptedTool::WITHOUT_DETECTION
            .folder_permissions("/opt/bin/oxherd")
            .unwrap();

        assert_eq!(file.path, ".fake/permissions.json");
        assert_eq!(
            file.text,
            "Bash(/opt/bin/oxherd ctl list:*)\nBash(/opt/bin/oxherd ctl output:*)\nBash(/opt/bin/oxherd ctl spawn:*)\nBash(/opt/bin/oxherd ctl stop:*)\n"
        );
    }

    #[test]
    fn the_rules_of_every_adapter_that_has_a_file_are_the_same_four() {
        let claude = ClaudeCode.folder_permissions("/p/oxherd").unwrap();
        let fake = ScriptedTool::WITHOUT_DETECTION
            .folder_permissions("/p/oxherd")
            .unwrap();
        for line in fake.text.lines() {
            assert!(claude.text.contains(line), "{line}");
        }
        assert_eq!(fake.text.lines().count(), 4);
    }

    #[test]
    fn a_tool_with_no_permission_file_answers_none() {
        assert_eq!(CLAUDE.folder_permissions("/p/oxherd"), None);
        assert_eq!(
            Antigravity::new(StatusMode::Full).folder_permissions("/p/oxherd"),
            None
        );
    }

    fn install(dir: &Path, name: &str, mode: u32) {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Detects `claude` and `antigravity` in `dir` and returns which were found.
    fn found_in(dir: &Path) -> [bool; 2] {
        let tools: [&dyn AgentTool; 2] = [&CLAUDE, &ANTIGRAVITY];
        let presence = detect(&tools, Some(dir.as_os_str()));
        [presence[0].found.is_some(), presence[1].found.is_some()]
    }

    #[test]
    fn both_executable() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o755);
        install(tmp.path(), "agy", 0o755);
        assert_eq!(found_in(tmp.path()), [true, true]);
    }

    #[test]
    fn antigravity_missing() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o755);
        assert_eq!(found_in(tmp.path()), [true, false]);
    }

    #[test]
    fn claude_missing() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "agy", 0o755);
        assert_eq!(found_in(tmp.path()), [false, true]);
    }

    #[test]
    fn both_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(found_in(tmp.path()), [false, false]);
    }

    #[test]
    fn a_file_that_is_not_executable_is_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o644);
        install(tmp.path(), "agy", 0o755);
        assert_eq!(found_in(tmp.path()), [false, true]);
    }

    #[test]
    fn a_symlink_to_an_executable_is_installed() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "real-claude", 0o755);
        symlink(tmp.path().join("real-claude"), tmp.path().join("claude")).unwrap();
        install(tmp.path(), "agy", 0o755);
        assert_eq!(found_in(tmp.path()), [true, true]);
    }

    #[test]
    fn presence_carries_the_names_and_the_resolved_path() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o755);
        let tools: [&dyn AgentTool; 2] = [&CLAUDE, &ANTIGRAVITY];
        let presence = detect(&tools, Some(tmp.path().as_os_str()));
        assert_eq!(
            presence,
            [
                ToolPresence {
                    id: "claude",
                    display_name: "Claude Code",
                    command: "claude",
                    found: Some(tmp.path().join("claude")),
                },
                ToolPresence {
                    id: "agy",
                    display_name: "Antigravity",
                    command: "agy",
                    found: None,
                },
            ]
        );
    }

    #[test]
    fn an_unset_path_finds_nothing() {
        let tools: [&dyn AgentTool; 1] = [&CLAUDE];
        assert_eq!(detect(&tools, None)[0].found, None);
    }

    const FAKE_SESSION_TOOLS: &[&dyn AgentTool] = &[&CLAUDE];

    fn lookup_in(dir: &Path) -> ToolLookup {
        ToolLookup::new(FAKE_SESSION_TOOLS, Some(dir.as_os_str().to_owned()))
    }

    #[test]
    fn ids_are_the_stored_tool_values() {
        assert_eq!(ClaudeCode.id(), "claude");
        assert_eq!(Antigravity::SHIPPED.id(), "antigravity");
    }

    #[test]
    fn session_tools_are_claude_code_then_antigravity() {
        let ids: Vec<_> = SESSION_TOOLS.iter().map(|tool| tool.id()).collect();
        assert_eq!(ids, ["claude", "antigravity"]);
    }

    #[test]
    fn a_lookup_finds_an_installed_tool() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o755);
        let installed = lookup_in(tmp.path()).installed();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].found, Some(tmp.path().join("claude")));
    }

    #[test]
    fn a_lookup_searches_again_on_every_call() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "claude", 0o755);
        let lookup = lookup_in(tmp.path());
        assert_eq!(lookup.installed().len(), 1);
        fs::remove_file(tmp.path().join("claude")).unwrap();
        assert!(lookup.installed().is_empty());
        install(tmp.path(), "claude", 0o755);
        assert_eq!(lookup.installed().len(), 1);
    }

    #[test]
    fn a_lookup_with_no_installed_tool_is_empty_but_still_lists_what_it_looked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let lookup = lookup_in(tmp.path());
        assert!(lookup.installed().is_empty());
        assert_eq!(lookup.lookup().len(), 1);
        assert_eq!(lookup.commands(), ["claude"]);
        assert!(ToolLookup::for_sessions(None).installed().is_empty());
    }

    fn screen(rows: &[&str]) -> ScreenText {
        ScreenText::from_rows(rows)
    }

    static SCRIPT: ScriptedTool = ScriptedTool::new(&[
        ("working", Some(Classification::working())),
        ("asking", Some(Classification::waiting(Some(1)))),
        ("ready", Some(Classification::idle())),
        ("unsure", Some(Classification::undecidable())),
        ("no detection here", None),
    ]);

    #[test]
    fn scripted_tool_answers_from_its_map() {
        let tool: &'static dyn AgentTool = &SCRIPT;
        assert_eq!(
            tool.classify(&screen(&["working", "other rows are ignored"])),
            Some(Classification::working())
        );
        assert_eq!(
            tool.classify(&screen(&["asking", "Do you want to proceed?"])),
            Some(Classification::waiting(Some(1)))
        );
        assert_eq!(
            tool.classify(&screen(&["ready"])),
            Some(Classification::idle())
        );
        assert_eq!(
            tool.classify(&screen(&["unsure"])),
            Some(Classification::undecidable())
        );
        // A scripted `None` is no detection for that one screen.
        assert_eq!(tool.classify(&screen(&["no detection here"])), None);
        // Unknown first row, a first row that is not the key, and an empty screen: Undecidable.
        for rows in [&["something else"][..], &["x", "working"][..], &[][..]] {
            assert_eq!(
                tool.classify(&screen(rows)),
                Some(Classification::undecidable()),
                "{rows:?}"
            );
        }
    }

    static SELECTING: ScriptedTool = ScriptedTool::new(&[
        ("asking", Some(Classification::waiting(Some(1)))),
        ("ready", Some(Classification::idle())),
    ])
    .with_selections(&["asking"]);

    #[test]
    fn fake_detection_scripts_selection() {
        let tool: &'static dyn AgentTool = &SELECTING;
        assert!(tool.is_selection_dialog(&screen(&["asking", "1. Yes"])));
        // Only the first row counts, and only a listed one.
        assert!(!tool.is_selection_dialog(&screen(&["ready"])));
        assert!(!tool.is_selection_dialog(&screen(&["x", "asking"])));
        assert!(!tool.is_selection_dialog(&screen(&[])));
        // No list, no selection; a tool without detection never selects.
        let tool: &'static dyn AgentTool = &SCRIPT;
        assert!(!tool.is_selection_dialog(&screen(&["asking"])));
        static NONE: ScriptedTool = ScriptedTool::WITHOUT_DETECTION;
        let tool: &'static dyn AgentTool = &NONE;
        assert!(!tool.is_selection_dialog(&screen(&["asking"])));
        assert!(!Antigravity::SHIPPED.is_selection_dialog(&screen(&["asking"])));
    }

    #[test]
    fn scripted_tool_without_detection_answers_none() {
        static NONE: ScriptedTool = ScriptedTool::WITHOUT_DETECTION;
        let tool: &'static dyn AgentTool = &NONE;
        for rows in [&["working"][..], &[][..], &["", ""][..]] {
            assert_eq!(tool.classify(&screen(rows)), None, "{rows:?}");
        }
    }

    #[test]
    fn classifications_keep_the_validation_rules() {
        let two_rows = screen(&["a", "b"]);
        assert!(Classification::working().is_valid_for(&two_rows));
        assert!(Classification::idle().is_valid_for(&two_rows));
        assert!(Classification::undecidable().is_valid_for(&two_rows));
        assert!(Classification::waiting(None).is_valid_for(&two_rows));
        assert!(Classification::waiting(Some(1)).is_valid_for(&two_rows));
        // The question must index a row of the screen.
        assert!(!Classification::waiting(Some(2)).is_valid_for(&two_rows));
        // A question only goes with Waiting.
        for question in [
            Classification {
                question: Some(0),
                ..Classification::working()
            },
            Classification {
                question: Some(0),
                ..Classification::idle()
            },
            Classification {
                question: Some(0),
                ..Classification::undecidable()
            },
        ] {
            assert!(!question.is_valid_for(&two_rows), "{question:?}");
        }
        // Undecidable is Low and Detected is Confident, never the other way round.
        let confident_undecidable = Classification {
            confidence: Confidence::Confident,
            ..Classification::undecidable()
        };
        let low_detected = Classification {
            confidence: Confidence::Low,
            ..Classification::working()
        };
        assert!(!confident_undecidable.is_valid_for(&two_rows));
        assert!(!low_detected.is_valid_for(&two_rows));
    }

    #[test]
    fn tool_id_maps_to_its_adapter() {
        use crate::sessions::ToolId;
        let tool = ToolId::ClaudeCode;
        let adapter = tool.adapter();
        assert_eq!(adapter.id(), tool.as_str());
        assert_eq!(adapter.display_name(), tool.display_name());
        assert_eq!(ToolId::parse(adapter.id()), Some(tool));
        assert_eq!(ToolId::ClaudeCode.adapter().command(), "claude");
    }

    #[test]
    fn antigravity_has_no_detection() {
        let reduced = Antigravity::new(StatusMode::Reduced);
        assert_eq!(reduced.classify(&screen(&["anything"])), None);
        assert_eq!(reduced.classify(&screen(&[])), None);
        assert!(!reduced.is_selection_dialog(&screen(&["❯ 1. Yes"])));
        assert!(reduced.capabilities().readiness);
        assert!(!reduced.capabilities().idle);
        assert!(reduced.is_ready(&screen(&["│ > │"])));
        assert!(!reduced.is_ready(&screen(&["anything"])));
    }

    #[test]
    fn antigravity_full_mode_classifies_every_screen() {
        let full = Antigravity::SHIPPED;
        assert_eq!(full.mode(), StatusMode::Full);
        assert_eq!(
            full.classify(&screen(&["anything"])),
            Some(Classification::undecidable())
        );
        assert_eq!(
            full.classify(&screen(&["│ > │"])),
            Some(Classification::idle())
        );
        assert!(full.is_selection_dialog(&screen(&["Allow?", "❯ 1. Yes", "  2. No"])));
        assert!(full.capabilities().readiness);
        assert!(full.capabilities().idle);
        assert!(full.is_ready(&screen(&["│ > │"])));
        assert!(!full.is_ready(&screen(&["anything"])));
    }

    #[test]
    fn fake_detection_answers_per_constructor() {
        static NEW: ScriptedTool = ScriptedTool::new(&[("ready", Some(Classification::idle()))]);
        static NONE: ScriptedTool = ScriptedTool::WITHOUT_DETECTION;
        static READY: ScriptedTool = ScriptedTool::ready_on(&["ready"]);
        static CUSTOM: ScriptedTool =
            ScriptedTool::ready_on(&["ready"]).with_capabilities(Capabilities {
                readiness: false,
                idle: true,
            });
        static CUSTOM_READY: ScriptedTool =
            ScriptedTool::new(&[]).with_capabilities(Capabilities {
                readiness: true,
                idle: true,
            });

        let tool: &'static dyn AgentTool = &NEW;
        assert_eq!(
            tool.capabilities(),
            Capabilities {
                readiness: false,
                idle: true
            }
        );
        assert!(!tool.is_ready(&screen(&["ready"])));

        let tool: &'static dyn AgentTool = &NONE;
        assert_eq!(
            tool.capabilities(),
            Capabilities {
                readiness: false,
                idle: false
            }
        );
        assert!(!tool.is_ready(&screen(&["ready"])));

        let tool: &'static dyn AgentTool = &READY;
        assert_eq!(
            tool.capabilities(),
            Capabilities {
                readiness: true,
                idle: false
            }
        );
        assert_eq!(tool.classify(&screen(&["ready"])), None);
        assert!(!tool.is_selection_dialog(&screen(&["ready"])));
        assert!(tool.is_ready(&screen(&["ready", "more"])));
        // Only the first row counts, and only a listed one.
        assert!(!tool.is_ready(&screen(&["x", "ready"])));
        assert!(!tool.is_ready(&screen(&["other"])));
        assert!(!tool.is_ready(&screen(&[])));

        // The builder replaces the capabilities; readiness is still needed to be ready.
        let tool: &'static dyn AgentTool = &CUSTOM;
        assert!(tool.capabilities().idle && !tool.capabilities().readiness);
        assert!(!tool.is_ready(&screen(&["ready"])));
        let tool: &'static dyn AgentTool = &CUSTOM_READY;
        assert!(tool.capabilities().readiness && tool.capabilities().idle);
        assert!(!tool.is_ready(&screen(&["ready"])));
    }

    #[test]
    fn tools_are_the_tools_lookup_reports_in_the_same_order() {
        const BOTH: &[&dyn AgentTool] = &[&CLAUDE, &ANTIGRAVITY];
        let lookup = ToolLookup::new(BOTH, None);
        let ids: Vec<_> = lookup.tools().iter().map(|tool| tool.id()).collect();
        let reported: Vec<_> = lookup.lookup().iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids, reported);
    }

    #[test]
    fn display_names_follow_the_order_of_commands() {
        const BOTH: &[&dyn AgentTool] = &[&CLAUDE, &ANTIGRAVITY];
        let lookup = ToolLookup::new(BOTH, None);
        assert_eq!(lookup.commands(), ["claude", "agy"]);
        assert_eq!(lookup.display_names(), ["Claude Code", "Antigravity"]);
        assert_eq!(
            lookup_in(Path::new("/nonexistent")).display_names(),
            ["Claude Code"]
        );
    }

    #[test]
    fn supported_tools_are_claude_code_then_antigravity() {
        let names: Vec<_> = SUPPORTED_TOOLS
            .iter()
            .map(|tool| (tool.display_name(), tool.command()))
            .collect();
        assert_eq!(names, [("Claude Code", "claude"), ("Antigravity", "agy")]);
    }
}
