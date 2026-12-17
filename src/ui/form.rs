//! The new-session form (data-model.md "Session form").

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::editor::{PromptEditor, TooLong};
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
    /// The optional first prompt of the new session.
    Prompt,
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
    /// `Session form.prompt`: the initial prompt, empty by default. A confirm that fails leaves it
    /// as typed, and `CreateFailure` keeps it with the rest of the form.
    pub prompt: PromptEditor,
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
            prompt: PromptEditor::new(),
        }
    }

    /// The form with the keys going to `focus` first (`p` on a header opens it on the prompt).
    pub fn with_focus(mut self, focus: FormFocus) -> Self {
        self.focus = focus;
        self
    }

    /// The form with the result of the live check: the switch is on when isolation is available
    /// and off otherwise.
    pub fn with_isolation(mut self, isolation: FormIsolation) -> Self {
        self.isolated = matches!(isolation, FormIsolation::Available { .. });
        self.isolation = isolation;
        self
    }

    /// The form with `id` preselected when it is one of the offered tools; otherwise (or with
    /// `None`) the first tool stays selected. The saved default is never written from here.
    pub fn with_tool(mut self, id: Option<ToolId>) -> Self {
        if let Some(at) = id.and_then(|id| self.tools.iter().position(|tool| tool.id == id)) {
            self.tool = at;
        }
        self
    }

    /// The form with the switch at `on` when isolation is available; it stays off otherwise.
    pub fn with_isolated_default(mut self, on: bool) -> Self {
        self.isolated = self.isolation_enabled() && on;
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
    /// is focused, `Space` toggles the switch while it is focused, text editing applies to the
    /// name while it is focused, and the prompt editor's keys apply to the prompt while it is
    /// focused. Anything else does nothing. `Err` is a prompt key that would pass the limit.
    pub fn handle_key(&mut self, key: &KeyEvent) -> Result<(), TooLong> {
        match key.code {
            KeyCode::Tab => self.move_focus(true),
            KeyCode::BackTab => self.move_focus(false),
            KeyCode::Left if self.focus == FormFocus::Tool => self.cycle_tool(false),
            KeyCode::Right if self.focus == FormFocus::Tool => self.cycle_tool(true),
            KeyCode::Char(' ') if self.focus == FormFocus::Isolated => self.toggle_isolated(),
            _ if self.focus == FormFocus::Name => self.edit_name(key),
            _ if self.focus == FormFocus::Prompt => return self.prompt.apply_key(*key),
            _ => {}
        }
        Ok(())
    }

    /// A paste goes into the focused text field, the name or the prompt; with the tool or the
    /// switch focused it is ignored. `Err` is a paste that would pass the prompt limit.
    pub fn paste(&mut self, text: &str) -> Result<(), TooLong> {
        match self.focus {
            FormFocus::Name => self.name.insert_str(text),
            FormFocus::Prompt => return self.prompt.insert_str(text),
            FormFocus::Tool | FormFocus::Isolated => {}
        }
        Ok(())
    }

    /// The next (or previous) field of Tool, Name, Isolated, Prompt, skipping the switch while it
    /// is disabled.
    fn move_focus(&mut self, forward: bool) {
        let mut order = vec![FormFocus::Tool, FormFocus::Name];
        if self.isolation_enabled() {
            order.push(FormFocus::Isolated);
        }
        order.push(FormFocus::Prompt);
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
    fn tab_and_back_tab_cycle_tool_name_prompt() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        assert_eq!(form.focus, FormFocus::Prompt);
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        assert_eq!(form.focus, FormFocus::Tool);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        assert_eq!(form.focus, FormFocus::Prompt);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        assert_eq!(form.focus, FormFocus::Name);
    }

    #[test]
    fn q_and_other_printable_keys_are_text_in_the_name() {
        let mut form = form(vec![choice("Claude Code")]);
        for c in ['q', 'X', '-'] {
            form.handle_key(&press(KeyCode::Char(c))).unwrap();
        }
        assert_eq!(form.name.text, "session-1qX-");
    }

    #[test]
    fn the_name_is_edited_with_backspace_and_the_arrows() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::Backspace)).unwrap();
        form.handle_key(&press(KeyCode::Left)).unwrap();
        form.handle_key(&press(KeyCode::Char('x'))).unwrap();
        assert_eq!(form.name.text, "sessionx-");
        form.handle_key(&press(KeyCode::Right)).unwrap();
        assert_eq!(form.name.cursor, 9);
    }

    #[test]
    fn control_and_alt_chords_insert_nothing() {
        let mut form = form(vec![choice("Claude Code")]);
        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            form.handle_key(&KeyEvent::new(KeyCode::Char('z'), modifiers))
                .unwrap();
        }
        assert_eq!(form.name.text, "session-1");
    }

    #[test]
    fn the_arrows_on_the_tool_cycle_the_tools_and_leave_the_name_alone() {
        let mut form = form(vec![choice("One"), choice("Two"), choice("Three")]);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        form.handle_key(&press(KeyCode::Right)).unwrap();
        assert_eq!(form.tool, 1);
        form.handle_key(&press(KeyCode::Right)).unwrap();
        form.handle_key(&press(KeyCode::Right)).unwrap();
        assert_eq!(form.tool, 0);
        form.handle_key(&press(KeyCode::Left)).unwrap();
        assert_eq!(form.tool, 2);
        assert_eq!(form.name.text, "session-1");
        assert_eq!(form.name.cursor, 9);
    }

    #[test]
    fn with_one_tool_the_arrows_change_nothing() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        form.handle_key(&press(KeyCode::Right)).unwrap();
        form.handle_key(&press(KeyCode::Left)).unwrap();
        assert_eq!(form.tool, 0);
    }

    #[test]
    fn text_keys_do_nothing_while_the_tool_is_focused() {
        let mut form = form(vec![choice("Claude Code")]);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        form.handle_key(&press(KeyCode::Char('a'))).unwrap();
        form.handle_key(&press(KeyCode::Backspace)).unwrap();
        form.paste("zz").unwrap();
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

    fn both_tools() -> Vec<ToolChoice> {
        vec![
            ToolChoice {
                id: ToolId::ClaudeCode,
                display_name: "Claude Code",
            },
            ToolChoice {
                id: ToolId::Antigravity,
                display_name: "Antigravity",
            },
        ]
    }

    #[test]
    fn with_tool_selects_the_index_of_an_offered_tool() {
        let form = form(both_tools()).with_tool(Some(ToolId::Antigravity));
        assert_eq!(form.tool, 1);
        assert_eq!(
            form.chosen_tool().map(|tool| tool.id),
            Some(ToolId::Antigravity)
        );
    }

    #[test]
    fn with_tool_keeps_the_first_tool_when_the_id_is_not_offered_or_none() {
        let only_claude = vec![ToolChoice {
            id: ToolId::ClaudeCode,
            display_name: "Claude Code",
        }];
        assert_eq!(
            form(only_claude).with_tool(Some(ToolId::Antigravity)).tool,
            0
        );
        assert_eq!(form(both_tools()).with_tool(None).tool, 0);
    }

    #[test]
    fn isolated_default_applies_only_when_available() {
        let on = isolated_form().with_isolated_default(true);
        assert!(on.isolated);
        let off = isolated_form().with_isolated_default(false);
        assert!(!off.isolated);
        let unavailable = form(vec![choice("Claude Code")])
            .with_isolation(FormIsolation::Unavailable(Unavailable::NoCommits));
        assert!(!unavailable.clone().with_isolated_default(true).isolated);
        assert!(!unavailable.with_isolated_default(false).isolated);
    }

    #[test]
    fn space_still_toggles_the_switch_after_the_default_was_applied() {
        let mut form = isolated_form().with_isolated_default(false);
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        form.handle_key(&press(KeyCode::Char(' '))).unwrap();
        assert!(form.isolated);
    }

    #[test]
    fn prompt_field_is_last_in_tab_cycle() {
        let mut form = isolated_form();
        assert_eq!(form.focus, FormFocus::Name);
        for expected in [
            FormFocus::Isolated,
            FormFocus::Prompt,
            FormFocus::Tool,
            FormFocus::Name,
        ] {
            form.handle_key(&press(KeyCode::Tab)).unwrap();
            assert_eq!(form.focus, expected);
        }
        for expected in [
            FormFocus::Tool,
            FormFocus::Prompt,
            FormFocus::Isolated,
            FormFocus::Name,
        ] {
            form.handle_key(&press(KeyCode::BackTab)).unwrap();
            assert_eq!(form.focus, expected);
        }
    }

    #[test]
    fn a_disabled_switch_is_skipped_by_tab() {
        let mut form = form(vec![choice("Claude Code")])
            .with_isolation(FormIsolation::Unavailable(Unavailable::NotTopFolder));
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        assert_eq!(form.focus, FormFocus::Prompt);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        assert_eq!(form.focus, FormFocus::Name);
        form.handle_key(&press(KeyCode::BackTab)).unwrap();
        assert_eq!(form.focus, FormFocus::Tool);
    }

    #[test]
    fn space_toggles_the_switch_while_it_is_focused() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        assert_eq!(form.focus, FormFocus::Isolated);
        form.handle_key(&press(KeyCode::Char(' '))).unwrap();
        assert!(!form.isolated);
        form.handle_key(&press(KeyCode::Char(' '))).unwrap();
        assert!(form.isolated);
        assert_eq!(form.name.text, "session-1");
    }

    #[test]
    fn space_on_the_name_types_a_space_and_leaves_the_switch_alone() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Char(' '))).unwrap();
        assert_eq!(form.name.text, "session-1 ");
        assert!(form.isolated);
    }

    #[test]
    fn other_keys_and_pastes_do_nothing_while_the_switch_is_focused() {
        let mut form = isolated_form();
        form.handle_key(&press(KeyCode::Tab)).unwrap();
        form.handle_key(&press(KeyCode::Char('x'))).unwrap();
        form.handle_key(&press(KeyCode::Backspace)).unwrap();
        form.paste("zz").unwrap();
        assert_eq!(form.name.text, "session-1");
        assert!(form.isolated);
    }

    #[test]
    fn a_paste_goes_into_the_name_at_the_cursor() {
        let mut form = form(vec![choice("Claude Code")]);
        form.paste("-x").unwrap();
        assert_eq!(form.name.text, "session-1-x");
    }

    #[test]
    fn paste_goes_to_focused_text_field() {
        let mut form = isolated_form();
        form.paste("-x").unwrap();
        assert_eq!(form.name.text, "session-1-x");
        assert!(form.prompt.is_empty());

        form.focus = FormFocus::Prompt;
        form.paste("one\r\ntwo").unwrap();
        assert_eq!(form.name.text, "session-1-x");
        assert_eq!(form.prompt.submission().unwrap().as_str(), "one\ntwo");

        // The tool and the switch ignore it.
        for focus in [FormFocus::Tool, FormFocus::Isolated] {
            form.focus = focus;
            form.paste("zz").unwrap();
        }
        assert_eq!(form.name.text, "session-1-x");
        assert_eq!(form.prompt.submission().unwrap().as_str(), "one\ntwo");
    }

    #[test]
    fn the_prompt_field_takes_the_editor_keys_and_reports_the_limit() {
        let mut form = form(vec![choice("Claude Code")]).with_focus(FormFocus::Prompt);
        assert_eq!(form.focus, FormFocus::Prompt);
        form.handle_key(&press(KeyCode::Char('a'))).unwrap();
        form.handle_key(&KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL))
            .unwrap();
        form.handle_key(&press(KeyCode::Char('b'))).unwrap();
        form.handle_key(&press(KeyCode::Up)).unwrap();
        form.handle_key(&press(KeyCode::Char('c'))).unwrap();
        assert_eq!(form.prompt.submission().unwrap().as_str(), "ac\nb");
        // The name is not touched.
        assert_eq!(form.name.text, "session-1");

        let big = "x".repeat(crate::sessions::prompt::PROMPT_LIMIT);
        assert_eq!(form.paste(&big), Err(TooLong));
        assert_eq!(form.prompt.submission().unwrap().as_str(), "ac\nb");
    }
}
