//! Agent tool adapters and detection.

pub mod antigravity;
pub mod claude_code;

use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::path::PathBuf;

use crate::search_path::find_executable;

use self::antigravity::Antigravity;
use self::claude_code::ClaudeCode;

/// What oxherd knows about one agent tool. Later slices add launch, readiness and status.
pub trait AgentTool: Debug {
    /// The value stored in saved state for sessions of this tool.
    fn id(&self) -> &'static str;
    /// The name shown to the user.
    fn display_name(&self) -> &'static str;
    /// The executable looked up on `PATH`.
    fn command(&self) -> &'static str;
}

/// Every tool oxherd supports, in the order notices name them.
pub const SUPPORTED_TOOLS: &[&dyn AgentTool] = &[&ClaudeCode, &Antigravity];

/// The tools a session can be started with in this version.
pub const SESSION_TOOLS: &[&dyn AgentTool] = &[&ClaudeCode];

/// Whether one tool is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPresence {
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
}

#[cfg(test)]
mod tests {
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
        command: "antigravity",
    };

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
        install(tmp.path(), "antigravity", 0o755);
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
        install(tmp.path(), "antigravity", 0o755);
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
        install(tmp.path(), "antigravity", 0o755);
        assert_eq!(found_in(tmp.path()), [false, true]);
    }

    #[test]
    fn a_symlink_to_an_executable_is_installed() {
        let tmp = tempfile::tempdir().unwrap();
        install(tmp.path(), "real-claude", 0o755);
        symlink(tmp.path().join("real-claude"), tmp.path().join("claude")).unwrap();
        install(tmp.path(), "antigravity", 0o755);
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
                    display_name: "Claude Code",
                    command: "claude",
                    found: Some(tmp.path().join("claude")),
                },
                ToolPresence {
                    display_name: "Antigravity",
                    command: "antigravity",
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
        assert_eq!(Antigravity.id(), "antigravity");
    }

    #[test]
    fn session_tools_are_claude_code_only() {
        let ids: Vec<_> = SESSION_TOOLS.iter().map(|tool| tool.id()).collect();
        assert_eq!(ids, ["claude"]);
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

    #[test]
    fn supported_tools_are_claude_code_then_antigravity() {
        let names: Vec<_> = SUPPORTED_TOOLS
            .iter()
            .map(|tool| (tool.display_name(), tool.command()))
            .collect();
        assert_eq!(
            names,
            [("Claude Code", "claude"), ("Antigravity", "antigravity")]
        );
    }
}
