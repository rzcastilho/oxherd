//! Antigravity adapter.

use super::{AgentTool, Classification};
use crate::status::screen::ScreenText;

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
}
