//! Antigravity adapter.

use super::AgentTool;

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
}
