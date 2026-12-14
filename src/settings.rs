//! Settings kept in saved state (data-model.md `Settings`).

/// What the user can configure. Read at launch and carried unchanged by every write of saved state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Whether the attention bell may ring.
    pub bell_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { bell_enabled: true }
    }
}
