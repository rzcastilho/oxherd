//! The new-session form (data-model.md "Session form").

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::input::TextInput;
use crate::projects::ProjectId;
use crate::sessions::ToolId;
use crate::workspace::{Availability, ObjectId, Unavailable};

/// One tool the form offers: an installed tool of the session tools, looked up when `n` was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolChoice {
    pub id: ToolId,
    pub display_name: &'static str,
}

/// The field that takes the keys. The isolated-workspace switch takes it only while isolation is
/// available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormFocus {
    Tool,
    Name,
    Isolated,
}

/// What the live check found when the form opened (data-model.md `Session form.isolation`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormIsolation {
    /// A workspace can be made now, from the commit `base`. `uncommitted` is the one open-time
    /// check for changes in the project directory; `None` when that check failed.
    Available {
        base: ObjectId,
        uncommitted: Option<bool>,
    },
    /// The switch is off and disabled, with the reason line under it.
    Unavailable(Unavailable),
}

impl FormIsolation {
    /// The form's view of `availability`, with the result of the uncommitted check (only run when
    /// isolation is available).
    pub fn from_checks(availability: Availability, uncommitted: Option<bool>) -> Self {
        match availability {
            Availability::Available { base } => Self::Available { base, uncommitted },
            Availability::Unavailable(reason) => Self::Unavailable(reason),
        }
    }
}

/// An open new-session form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionForm {
    /// `Session form.project`: the project the session is created in.
    pub project: ProjectId,
    /// `Session form.tools`: never empty while the form is open.
    pub tools: Vec<ToolChoice>,
    /// `Session form.tool`: index into `tools`.
    pub tool: usize,
    /// `Session form.name`: starts with the proposal, cursor at its end.
    pub name: TextInput,
    /// `Session form.focus`: starts on the name.
    pub focus: FormFocus,
    /// `Session form.isolation`: set when the form opens or reopens.
    pub isolation: FormIsolation,
    /// `Session form.isolated`: the switch; on at open when isolation is available, never on when
    /// it is not.
    pub isolated: bool,
    /// `Session form.shared_warning`: the project had a session that is not Exited.
    pub shared_warning: bool,
    /// `Session form.errors`: the inline lines of the last confirm that failed.
    pub errors: Vec<String>,
}

impl SessionForm {
    /// A form for `project` offering `tools` (not empty), with `proposal` as the name and
    /// isolation unavailable; [`SessionForm::with_isolation`] sets what the live check found.
    pub fn new(
        project: ProjectId,
        tools: Vec<ToolChoice>,
        proposal: String,
        shared_warning: bool,
    ) -> Self {
        Self {
            project,
            tools,
            tool: 0,
            name: TextInput::with_text(proposal),
            focus: FormFocus::Name,
            isolation: FormIsolation::Unavailable(Unavailable::GitMissing),
            isolated: false,
            shared_warning,
            errors: Vec::new(),
        }
    }

    /// The form with the result of the live check: the switch is on when isolation is available
    /// and off otherwise.
    pub fn with_isolation(mut self, isolation: FormIsolation) -> Self {
        self.isolated = matches!(isolation, FormIsolation::Available { .. });
        self.isolation = isolation;
        self
    }

    /// Whether the switch can be focused and toggled.
    pub fn isolation_enabled(&self) -> bool {
        matches!(self.isolation, FormIsolation::Available { .. })
    }

    /// The tool the form would start.
    pub fn chosen_tool(&self) -> Option<ToolChoice> {
        self.tools.get(self.tool).copied()
    }

    /// A key press that is neither `Enter` nor `Esc` (the caller handles those). `Tab` and
    /// `Shift+Tab` move the focus through the enabled fields, the arrows cycle the tool while it
    /// is focused, `Space` toggles the switch while it is focused, and text editing applies to
    /// the name while it is focused. Anything else does nothing.
    pub fn handle_key(&mut self, key: &KeyEvent) {
        match key.code {
            KeyCode::Tab => self.move_focus(true),
            KeyCode::BackTab => self.move_focus(false),
            KeyCode::Left if self.focus == FormFocus::Tool => self.cycle_tool(false),
            KeyCode::Right if self.focus == FormFocus::Tool => self.cycle_tool(true),
            KeyCode::Char(' ') if self.focus == FormFocus::Isolated => self.toggle_isolated(),
            _ if self.focus == FormFocus::Name => self.edit_name(key),
            _ => {}
        }
    }

    /// A paste goes into the name; with the tool focused it is ignored.
    pub fn paste(&mut self, text: &str) {
        if self.focus == FormFocus::Name {
            self.name.insert_str(text);
        }
    }

    /// The next (or previous) field of Tool, Name, Isolated, skipping the switch while it is
    /// disabled.
    fn move_focus(&mut self, forward: bool) {
        let mut order = vec![FormFocus::Tool, FormFocus::Name];
        if self.isolation_enabled() {
            order.push(FormFocus::Isolated);
        }
        let at = order
            .iter()
            .position(|field| *field == self.focus)
            .unwrap_or(0);
        let count = order.len();
        self.focus = order[if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        }];
    }

    fn toggle_isolated(&mut self) {
        if self.isolation_enabled() {
            self.isolated = !self.isolated;
        }
    }

    fn cycle_tool(&mut self, forward: bool) {
        let count = self.tools.len();
        if count < 2 {
            return;
        }
        self.tool = if forward {
            (self.tool + 1) % count
        } else {
            (self.tool + count - 1) % count
        };
    }

    fn edit_name(&mut self, key: &KeyEvent) {
        match key.code {
            KeyCode::Backspace => self.name.backspace(),
            KeyCode::Left => self.name.left(),
            KeyCode::Right => self.name.right(),
            // Printable text only: Ctrl and Alt chords do nothing.
            KeyCode::Char(c) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                self.name.insert_char(c);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn choice(display_name: &'static str) -> ToolChoice {
        ToolChoice {
            id: ToolId::ClaudeCode,
            display_name,
        }
    }

    fn form(tools: Vec<ToolChoice>) -> SessionForm {
        SessionForm::new(ProjectId(1), tools, "session-1".to_string(), false)
    }

    #[test]
    fn a_new_form_holds_the_proposal_with_the_cursor_at_its_end_and_the_name_focused() {
        let form = form(vec![choice("Claude Code")]);
        assert_eq!(form.name.text, "session-1");
        assert_eq!(form.name.cursor, 9);
        assert_eq!(form.focus, FormFocus::Name);
        assert_eq!(form.tool, 0);
        assert!(form.errors.is_empty());
        assert_eq!(form.chosen_tool(), Some(choice("Claude Code")));
    }

    #[test]
    fn tab_and_back_tab_toggle_the_focus() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Name);
    }

    #[test]
    fn q_and_other_printable_keys_are_text_in_the_name() {
        let mut form = form(vec![choice("Claude Code")]);
        for c in ['q', 'X', '-'] {
            form.handle_key(&press(KeyCode::Char(c)));
        }
        assert_eq!(form.name.text, "session-1qX-");
    }

    #[test]
    fn the_name_is_edited_with_backspace_and_the_arrows() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Backspace));
        form.handle_key(&press(KeyCode::Left));
        form.handle_key(&press(KeyCode::Char('x')));
        assert_eq!(form.name.text, "sessionx-");
        form.handle_key(&press(KeyCode::Right));
        assert_eq!(form.name.cursor, 9);
    }

    #[test]
    fn control_and_alt_chords_insert_nothing() {
        let mut form = form(vec![choice("Claude Code")]);
        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            form.handle_key(&KeyEvent::new(KeyCode::Char('z'), modifiers));
        }
        assert_eq!(form.name.text, "session-1");
    }

    #[test]
    fn the_arrows_on_the_tool_cycle_the_tools_and_leave_the_name_alone() {
        let mut form = form(vec![choice("One"), choice("Two"), choice("Three")]);
        form.handle_key(&press(KeyCode::Tab));
        form.handle_key(&press(KeyCode::Right));
        assert_eq!(form.tool, 1);
        form.handle_key(&press(KeyCode::Right));
        form.handle_key(&press(KeyCode::Right));
        assert_eq!(form.tool, 0);
        form.handle_key(&press(KeyCode::Left));
        assert_eq!(form.tool, 2);
        assert_eq!(form.name.text, "session-1");
        assert_eq!(form.name.cursor, 9);
    }

    #[test]
    fn with_one_tool_the_arrows_change_nothing() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Tab));
        form.handle_key(&press(KeyCode::Right));
        form.handle_key(&press(KeyCode::Left));
        assert_eq!(form.tool, 0);
    }

    #[test]
    fn text_keys_do_nothing_while_the_tool_is_focused() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Tab));
        form.handle_key(&press(KeyCode::Char('a')));
        form.handle_key(&press(KeyCode::Backspace));
        form.paste("zz");
        assert_eq!(form.name.text, "session-1");
    }

    fn available() -> FormIsolation {
        FormIsolation::Available {
            base: ObjectId::parse(&"a".repeat(40)).unwrap(),
            uncommitted: Some(false),
        }
    }

    fn isolated_form() -> SessionForm {
        form(vec![choice("Claude Code")]).with_isolation(available())
    }

    #[test]
    fn the_switch_is_on_when_isolation_is_available_and_off_when_it_is_not() {
        assert!(isolated_form().isolated);
        let disabled = form(vec![choice("Claude Code")])
            .with_isolation(FormIsolation::Unavailable(Unavailable::NoCommits));
        assert!(!disabled.isolated);
        assert!(!disabled.isolation_enabled());
    }

    #[test]
    fn tab_and_back_tab_cycle_tool_name_isolated() {
        let mut form = isolated_form();
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Isolated);
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Isolated);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Name);
    }

    #[test]
    fn a_disabled_switch_is_skipped_by_tab() {
        let mut form = form(vec![choice("Claude Code")])
            .with_isolation(FormIsolation::Unavailable(Unavailable::NotTopFolder));
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::BackTab));
        assert_eq!(form.focus, FormFocus::Tool);
    }

    #[test]
    fn space_toggles_the_switch_while_it_is_focused() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Tab));
        assert_eq!(form.focus, FormFocus::Isolated);
        form.handle_key(&press(KeyCode::Char(' ')));
        assert!(!form.isolated);
        form.handle_key(&press(KeyCode::Char(' ')));
        assert!(form.isolated);
        assert_eq!(form.name.text, "session-1");
    }

    #[test]
    fn space_on_the_name_types_a_space_and_leaves_the_switch_alone() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Char(' ')));
        assert_eq!(form.name.text, "session-1 ");
        assert!(form.isolated);
    }

    #[test]
    fn other_keys_and_pastes_do_nothing_while_the_switch_is_focused() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Tab));
        form.handle_key(&press(KeyCode::Char('x')));
        form.handle_key(&press(KeyCode::Backspace));
        form.paste("zz");
        assert_eq!(form.name.text, "session-1");
        assert!(form.isolated);
    }

    #[test]
    fn a_paste_goes_into_the_name_at_the_cursor() {
        let mut form = form(vec![choice("Claude Code")]);
        form.paste("-x");
        assert_eq!(form.name.text, "session-1-x");
    }
}
