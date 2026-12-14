//! Claude Code adapter.

use super::AgentTool;

/// Anthropic's Claude Code command-line agent.
#[derive(Debug, Clone, Copy)]
pub struct ClaudeCode;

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
}
