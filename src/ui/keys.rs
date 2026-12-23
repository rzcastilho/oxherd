//! Key bindings and key summary.

use std::collections::BTreeMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// What a key press asks the manager to do: the eighteen actions the user can bind (data-model.md
/// `Action`), in the row order of the Key bindings section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    SelectUp,
    SelectDown,
    Fold,
    AddProject,
    Rename,
    NewSession,
    QuickPrompt,
    Attach,
    NextWaiting,
    Stop,
    Remove,
    Diagnostics,
    Settings,
    Help,
    Quit,
    Detach,
    NextSession,
    PreviousSession,
}

impl Action {
    /// Every action, in row order.
    pub const ALL: [Action; 18] = [
        Self::SelectUp,
        Self::SelectDown,
        Self::Fold,
        Self::AddProject,
        Self::Rename,
        Self::NewSession,
        Self::QuickPrompt,
        Self::Attach,
        Self::NextWaiting,
        Self::Stop,
        Self::Remove,
        Self::Diagnostics,
        Self::Settings,
        Self::Help,
        Self::Quit,
        Self::Detach,
        Self::NextSession,
        Self::PreviousSession,
    ];

    /// The position in [`Action::ALL`].
    pub fn index(self) -> usize {
        match self {
            Self::SelectUp => 0,
            Self::SelectDown => 1,
            Self::Fold => 2,
            Self::AddProject => 3,
            Self::Rename => 4,
            Self::NewSession => 5,
            Self::QuickPrompt => 6,
            Self::Attach => 7,
            Self::NextWaiting => 8,
            Self::Stop => 9,
            Self::Remove => 10,
            Self::Diagnostics => 11,
            Self::Settings => 12,
            Self::Help => 13,
            Self::Quit => 14,
            Self::Detach => 15,
            Self::NextSession => 16,
            Self::PreviousSession => 17,
        }
    }

    /// The name of the action's row in the Key bindings section.
    pub fn row_name(self) -> &'static str {
        match self {
            Self::SelectUp => "Move up",
            Self::SelectDown => "Move down",
            Self::Fold => "Fold",
            Self::AddProject => "Add project",
            Self::Rename => "Rename",
            Self::NewSession => "New session",
            Self::QuickPrompt => "Quick prompt",
            Self::Attach => "Attach",
            Self::NextWaiting => "Jump to next Waiting",
            Self::Stop => "Stop",
            Self::Remove => "Delete",
            Self::Diagnostics => "Diagnostics",
            Self::Settings => "Settings",
            Self::Help => "Help",
            Self::Quit => "Quit",
            Self::Detach => "Detach",
            Self::NextSession => "Next session",
            Self::PreviousSession => "Previous session",
        }
    }

    /// The name of the action in the saved file.
    pub fn stored_id(self) -> &'static str {
        match self {
            Self::SelectUp => "move_up",
            Self::SelectDown => "move_down",
            Self::Fold => "fold",
            Self::AddProject => "add_project",
            Self::Rename => "rename",
            Self::NewSession => "new_session",
            Self::QuickPrompt => "quick_prompt",
            Self::Attach => "attach",
            Self::NextWaiting => "next_waiting",
            Self::Stop => "stop",
            Self::Remove => "delete",
            Self::Diagnostics => "diagnostics",
            Self::Settings => "settings",
            Self::Help => "help",
            Self::Quit => "quit",
            Self::Detach => "detach",
            Self::NextSession => "next_session",
            Self::PreviousSession => "previous_session",
        }
    }

    /// Whether the session host binds the action while a session is attached: Detach, Next
    /// session and Previous session.
    pub fn is_host(self) -> bool {
        matches!(
            self,
            Self::Detach | Self::NextSession | Self::PreviousSession
        )
    }

    /// Whether the main list dispatches the action; the host actions act in the session host
    /// (Detach also in the final-output views).
    pub fn is_main_list(self) -> bool {
        !self.is_host()
    }

    /// Word shown next to the key in the key summary.
    fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::AddProject => "Add project",
            Self::SelectUp | Self::SelectDown => "Select",
            Self::Fold => "Fold",
            Self::Rename => "Rename",
            Self::Remove => "Remove",
            Self::NewSession => "New session",
            Self::Attach => "Attach",
            Self::Stop => "Stop",
            Self::NextWaiting => "Next waiting",
            Self::QuickPrompt => "Quick prompt",
            Self::Diagnostics => "Diagnostics",
            Self::Settings => "Settings",
            Self::Help => "Help",
            Self::Detach => "Detach",
            Self::NextSession => "Next session",
            Self::PreviousSession => "Previous session",
        }
    }
}

/// Which key summary the bottom row shows (contracts/main-screen.md "Key summary").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryState {
    /// Browsing with no projects registered.
    BrowseEmpty,
    /// Browsing with a project header selected (or nothing selected).
    Browse,
    /// Browsing with a session that is Starting, Working, Waiting, or Idle selected.
    BrowseRunning,
    /// Browsing with an Exited session selected.
    BrowseExited,
    /// Browsing with a running Unassigned session selected.
    BrowseUnassigned,
    /// Browsing with an Exited Unassigned session selected.
    BrowseUnassignedExited,
    /// The rename input is open.
    Input,
    /// The add project input is open and no candidate list is in use.
    AddInput,
    /// The add project input is open with a candidate list in use.
    AddInputListing,
    /// The Quick prompt input is open.
    QuickPrompt,
    /// The new-session form is open and isolation is unavailable.
    NewSession,
    /// The new-session form is open and the isolated-workspace switch can be used.
    NewSessionIsolated,
    /// The new-session form is open with the focus on the initial prompt.
    NewSessionPrompt,
    /// Waiting for the answer to the remove confirmation.
    ConfirmRemove,
    /// Waiting for the answer to the stop confirmation.
    ConfirmStop,
    /// Waiting for the answer to the delete confirmation.
    ConfirmDelete,
    /// Waiting for the answer to a delete whose workspace holds work that exists nowhere else.
    ConfirmDeleteDirty,
    /// Waiting for the answer to a delete whose workspace could not be checked.
    ConfirmDeleteUnverified,
    /// Waiting for the answer to the creation-failure dialog.
    CreateFailed,
    /// The final output view of an ended session, or its "no output" message.
    FinalOutput,
    /// The "final output no longer available" message of an ended session.
    OutputGone,
    /// The Settings screen is open with no entry.
    Settings,
    /// The Settings screen is open with the session-limit entry.
    SettingsEntry,
    /// The Key bindings section of Settings is open.
    KeyBindings,
    /// The Key bindings section is waiting for the new key of an action.
    KeyBindingsCapture,
    /// The help overlay is open.
    Help,
    /// The diagnostics view is open.
    Diagnostics,
}

/// One key as the user would name it, after normalization (research KB-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl Key {
    /// The key that leaves a session until the user binds another: `Ctrl+]`.
    pub fn default_detach() -> Key {
        Key {
            code: KeyCode::Char(']'),
            modifiers: KeyModifiers::CONTROL,
        }
    }

    /// `Ctrl+c` can never be bound: outside Settings it force-quits.
    pub const CTRL_C: Key = Key {
        code: KeyCode::Char('c'),
        modifiers: KeyModifiers::CONTROL,
    };
    /// `Esc` can never be bound: it cancels the capture.
    pub const ESC: Key = Key {
        code: KeyCode::Esc,
        modifiers: KeyModifiers::NONE,
    };

    /// The key a press stands for (contracts/key-identity.md §1); `None` for a press that is not a
    /// key of the vocabulary: a release, a repeat, a modifier alone, or a key without a name.
    pub fn from_event(event: &KeyEvent) -> Option<Key> {
        if event.kind != KeyEventKind::Press {
            return None;
        }
        let mut modifiers = event.modifiers;
        if modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) {
            return None;
        }
        let mut code = event.code;
        match code {
            KeyCode::F(n) if !(1..=12).contains(&n) => return None,
            KeyCode::Char(c) if c != ' ' && (c.is_control() || c.is_whitespace()) => return None,
            KeyCode::Modifier(_)
            | KeyCode::CapsLock
            | KeyCode::ScrollLock
            | KeyCode::NumLock
            | KeyCode::PrintScreen
            | KeyCode::Pause
            | KeyCode::Menu
            | KeyCode::KeypadBegin
            | KeyCode::Media(_)
            | KeyCode::Null => return None,
            _ => {}
        }
        if code == KeyCode::BackTab {
            code = KeyCode::Tab;
            modifiers |= KeyModifiers::SHIFT;
        }
        if let KeyCode::Char(c) = code {
            if modifiers.contains(KeyModifiers::CONTROL) {
                // The legacy control forms of named keys and the digits that arrive as control
                // bytes.
                let named = match c.to_ascii_lowercase() {
                    'm' => Some(KeyCode::Enter),
                    'i' => Some(KeyCode::Tab),
                    'h' => Some(KeyCode::Backspace),
                    _ if c == '[' => Some(KeyCode::Esc),
                    _ => None,
                };
                if let Some(named) = named {
                    return Some(Key {
                        code: named,
                        modifiers: modifiers - KeyModifiers::CONTROL,
                    });
                }
                code = KeyCode::Char(match c {
                    '4' => '\\',
                    '5' => ']',
                    '6' => '^',
                    '7' => '_',
                    other => other.to_ascii_lowercase(),
                });
            } else if modifiers.contains(KeyModifiers::SHIFT) && c.is_ascii_lowercase() {
                code = KeyCode::Char(c.to_ascii_uppercase());
            }
            modifiers -= KeyModifiers::SHIFT;
        }
        Some(Key { code, modifiers })
    }

    /// The text on screen and in the saved file (contracts/key-identity.md §2): the same on every
    /// platform, unlike crossterm's own `Display`.
    pub fn describe(&self) -> String {
        let mut text = String::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            text.push_str("Ctrl+");
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            text.push_str("Alt+");
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) && !matches!(self.code, KeyCode::Char(_)) {
            text.push_str("Shift+");
        }
        match self.code {
            KeyCode::Char(' ') => text.push_str("Space"),
            KeyCode::Char(c) => text.push(c),
            KeyCode::F(n) => text.push_str(&format!("F{n}")),
            other => text.push_str(named_text(other).unwrap_or_default()),
        }
        text
    }

    /// The inverse of [`Key::describe`]: only the texts it produces for a normalized key.
    pub fn parse(text: &str) -> Option<Key> {
        let mut rest = text;
        let mut modifiers = KeyModifiers::NONE;
        for (prefix, flag) in [
            ("Ctrl+", KeyModifiers::CONTROL),
            ("Alt+", KeyModifiers::ALT),
        ] {
            if let Some(tail) = rest.strip_prefix(prefix) {
                rest = tail;
                modifiers |= flag;
            }
        }
        let code = if let Some(code) = code_named(rest) {
            code
        } else if let Some(tail) = rest.strip_prefix("Shift+") {
            modifiers |= KeyModifiers::SHIFT;
            code_named(tail).filter(|code| *code != KeyCode::Char(' '))?
        } else {
            let mut chars = rest.chars();
            let c = chars.next()?;
            if chars.next().is_some() || c.is_control() || c.is_whitespace() {
                return None;
            }
            KeyCode::Char(c)
        };
        let key = Key { code, modifiers };
        key.is_canonical().then_some(key)
    }

    /// Whether `from_event` can produce this key.
    fn is_canonical(&self) -> bool {
        let ctrl = self.modifiers.contains(KeyModifiers::CONTROL);
        match self.code {
            KeyCode::Char(c) => {
                !self.modifiers.contains(KeyModifiers::SHIFT)
                    && !(ctrl
                        && (c.is_ascii_uppercase()
                            || matches!(c, 'm' | 'i' | 'h' | '[' | '4' | '5' | '6' | '7')))
            }
            KeyCode::F(n) => (1..=12).contains(&n),
            KeyCode::BackTab => false,
            _ => true,
        }
    }

    /// Whether the session host can bind this key as a host key: Detach, Next session or Previous
    /// session (contracts/key-identity.md §4, contracts/key-bindings.md §2).
    pub fn is_host_capable(&self) -> bool {
        let ctrl = self.modifiers.contains(KeyModifiers::CONTROL);
        let alt = self.modifiers.contains(KeyModifiers::ALT);
        let shift = self.modifiers.contains(KeyModifiers::SHIFT);
        match self.code {
            KeyCode::F(n) => (1..=12).contains(&n),
            KeyCode::Char(c) if !shift && ctrl => {
                let letter = c.is_ascii_lowercase() && !matches!(c, 'h' | 'i' | 'm');
                let control_byte = matches!(c, '\\' | ']' | '^' | '_' | ' ');
                // Plain Ctrl+c is the force-quit key and never Detach; with Alt it is a free key.
                (letter && (c != 'c' || alt)) || control_byte
            }
            KeyCode::Char(c) if !shift && alt => {
                c == ' ' || (c.is_ascii_graphic() && !matches!(c, '[' | 'O'))
            }
            _ => false,
        }
    }
}

/// The text of a named key without modifiers.
fn named_text(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::Enter => "Enter",
        KeyCode::Tab => "Tab",
        KeyCode::Char(' ') => "Space",
        KeyCode::Backspace => "Backspace",
        KeyCode::Delete => "Del",
        KeyCode::Esc => "Esc",
        KeyCode::Up => "Up",
        KeyCode::Down => "Down",
        KeyCode::Left => "Left",
        KeyCode::Right => "Right",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        KeyCode::Insert => "Insert",
        _ => return None,
    })
}

/// The named key a text stands for: the names of [`named_text`] and `F1` to `F12`.
fn code_named(text: &str) -> Option<KeyCode> {
    if let Some(number) = text.strip_prefix('F') {
        // No named key starts with `F` but the function keys; `F` alone is the character.
        return number
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=12).contains(n) && number == n.to_string())
            .map(KeyCode::F);
    }
    [
        KeyCode::Enter,
        KeyCode::Tab,
        KeyCode::Char(' '),
        KeyCode::Backspace,
        KeyCode::Delete,
        KeyCode::Esc,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::Insert,
    ]
    .into_iter()
    .find(|code| named_text(*code) == Some(text))
}

/// The keys of one action (data-model.md `Keys`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    /// Always present: no action is ever unbound. The hint line and the messages write it.
    pub first: Key,
    /// Held only by the defaults of Move up and Move down, or by a saved file that lists two;
    /// a remap never sets it.
    pub second: Option<Key>,
}

impl Keys {
    /// An action that holds exactly one key.
    pub fn one(key: Key) -> Self {
        Self {
            first: key,
            second: None,
        }
    }

    fn two(first: Key, second: Key) -> Self {
        Self {
            first,
            second: Some(second),
        }
    }

    /// Whether `key` is one of the keys.
    pub fn contains(&self, key: Key) -> bool {
        self.first == key || self.second == Some(key)
    }

    /// The keys, first one first.
    pub fn iter(&self) -> impl Iterator<Item = Key> {
        std::iter::once(self.first).chain(self.second)
    }

    /// The texts joined with ` / `, for example `Up / k`.
    pub fn describe(&self) -> String {
        self.iter()
            .map(|key| key.describe())
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

/// The three keys the session host takes from the agent while a session is attached
/// (data-model.md `HostKeys`). Pairwise different; each may equal a main-list key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostKeys {
    pub detach: Key,
    pub next: Key,
    pub previous: Key,
}

/// The binding set: the keys of the eighteen actions, indexed by [`Action::index`]. Identical on
/// Linux and macOS by default; held in `Settings` and saved with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBindings {
    pub keys: [Keys; 18],
}

impl Default for KeyBindings {
    fn default() -> Self {
        let plain = |code| Key {
            code,
            modifiers: KeyModifiers::NONE,
        };
        let ch = |c| plain(KeyCode::Char(c));
        let mut keys = [Keys::one(ch('?')); 18];
        let mut set = |action: Action, held: Keys| keys[action.index()] = held;
        set(Action::SelectUp, Keys::two(plain(KeyCode::Up), ch('k')));
        set(Action::SelectDown, Keys::two(plain(KeyCode::Down), ch('j')));
        set(Action::Fold, Keys::one(ch('f')));
        set(Action::AddProject, Keys::one(ch('a')));
        set(Action::Rename, Keys::one(ch('r')));
        set(Action::NewSession, Keys::one(ch('n')));
        set(Action::QuickPrompt, Keys::one(ch('p')));
        set(Action::Attach, Keys::one(plain(KeyCode::Enter)));
        set(Action::NextWaiting, Keys::one(ch('w')));
        set(Action::Stop, Keys::one(ch('S')));
        set(Action::Remove, Keys::one(ch('X')));
        set(Action::Diagnostics, Keys::one(ch('i')));
        set(Action::Settings, Keys::one(ch('s')));
        set(Action::Help, Keys::one(ch('?')));
        set(Action::Quit, Keys::one(ch('q')));
        set(Action::Detach, Keys::one(Key::default_detach()));
        let alt = |c| Key {
            code: KeyCode::Char(c),
            modifiers: KeyModifiers::ALT,
        };
        set(Action::NextSession, Keys::one(alt('.')));
        set(Action::PreviousSession, Keys::one(alt(',')));
        Self { keys }
    }
}

impl KeyBindings {
    /// The keys of `action`.
    pub fn keys_of(&self, action: Action) -> Keys {
        self.keys[action.index()]
    }

    /// The first key of `action`: the one the hint line and the messages write.
    pub fn first_key(&self, action: Action) -> Key {
        self.keys_of(action).first
    }

    /// The key that leaves a session.
    pub fn detach(&self) -> Key {
        self.first_key(Action::Detach)
    }

    /// The three keys the session host binds.
    pub fn host_keys(&self) -> HostKeys {
        HostKeys {
            detach: self.first_key(Action::Detach),
            next: self.first_key(Action::NextSession),
            previous: self.first_key(Action::PreviousSession),
        }
    }

    /// The main-list action that holds `key`; a host action is never returned.
    pub fn holder_of(&self, key: Key) -> Option<Action> {
        Action::ALL
            .into_iter()
            .filter(|action| action.is_main_list())
            .find(|action| self.keys_of(*action).contains(key))
    }

    /// A copy where `action` holds exactly `key`.
    pub fn with(&self, action: Action, key: Key) -> Self {
        let mut next = *self;
        next.keys[action.index()] = Keys::one(key);
        next
    }

    /// The main-list action a key press asks for; releases, repeats, and presses that are not a
    /// key do nothing.
    pub fn action_for(&self, event: &KeyEvent) -> Option<Action> {
        self.holder_of(Key::from_event(event)?)
    }

    /// The first key of `action`, as the key summary writes it.
    pub fn key_for(&self, action: Action) -> Option<String> {
        Some(self.first_key(action).describe())
    }

    /// The arrows while both select actions hold their defaults; otherwise the first keys of Move
    /// up and Move down.
    pub fn select_label(&self) -> String {
        let defaults = Self::default();
        if self.keys_of(Action::SelectUp) == defaults.keys_of(Action::SelectUp)
            && self.keys_of(Action::SelectDown) == defaults.keys_of(Action::SelectDown)
        {
            "↑↓".to_string()
        } else {
            format!(
                "{}/{}",
                self.first_key(Action::SelectUp).describe(),
                self.first_key(Action::SelectDown).describe()
            )
        }
    }

    /// Checks the rules of the set (data-model.md `KeyBindings`); the error is the reason a saved
    /// file holding this set is damaged (contracts/state-store.md §3, rules 7 to 9).
    pub fn validate(&self) -> Result<(), String> {
        let main_list = Action::ALL
            .into_iter()
            .filter(|action| action.is_main_list());
        for (at, action) in main_list.clone().enumerate() {
            for key in self.keys_of(action).iter() {
                if let Some(other) = main_list
                    .clone()
                    .skip(at + 1)
                    .find(|other| self.keys_of(*other).contains(key))
                {
                    return Err(format!(
                        "settings.key_bindings: \"{}\" is on both \"{}\" and \"{}\"",
                        key.describe(),
                        action.stored_id(),
                        other.stored_id()
                    ));
                }
            }
        }
        let host = Action::ALL.into_iter().filter(|action| action.is_host());
        for action in host.clone() {
            let held = self.keys_of(action);
            if held.second.is_some() || !held.first.is_host_capable() {
                return Err(format!(
                    "settings.key_bindings.{} \"{}\" cannot be {}",
                    action.stored_id(),
                    held.describe(),
                    action.row_name()
                ));
            }
        }
        for (at, action) in host.clone().enumerate() {
            let key = self.first_key(action);
            if let Some(other) = host
                .clone()
                .skip(at + 1)
                .find(|other| self.first_key(*other) == key)
            {
                return Err(format!(
                    "settings.key_bindings: \"{}\" is on both \"{}\" and \"{}\"",
                    key.describe(),
                    action.row_name(),
                    other.row_name()
                ));
            }
        }
        for action in Action::ALL {
            if let Some(key) = self
                .keys_of(action)
                .iter()
                .find(|key| *key == Key::CTRL_C || *key == Key::ESC)
            {
                return Err(format!(
                    "settings.key_bindings.\"{}\" uses the reserved key \"{}\"",
                    action.stored_id(),
                    key.describe()
                ));
            }
        }
        Ok(())
    }

    /// The saved form: stored action id to key texts (contracts/state-store.md §1).
    pub fn to_stored(&self) -> BTreeMap<String, Vec<String>> {
        Action::ALL
            .into_iter()
            .map(|action| {
                let keys = self.keys_of(action);
                let texts = keys.iter().map(|key| key.describe()).collect();
                (action.stored_id().to_string(), texts)
            })
            .collect()
    }

    /// The set a saved form holds; the error is the reason the file is damaged
    /// (contracts/state-store.md §3, rules 2 to 9).
    pub fn from_stored(stored: &BTreeMap<String, Vec<String>>) -> Result<Self, String> {
        let by_id = |id: &str| {
            Action::ALL
                .into_iter()
                .find(|action| action.stored_id() == id)
        };
        if let Some(id) = stored.keys().find(|id| by_id(id).is_none()) {
            return Err(format!(
                "settings.key_bindings has an unknown action \"{id}\""
            ));
        }
        let mut set = Self::default();
        for action in Action::ALL {
            let id = action.stored_id();
            let Some(texts) = stored.get(id) else {
                return Err(format!("settings.key_bindings has no keys for \"{id}\""));
            };
            if texts.is_empty() || texts.len() > 2 {
                return Err(format!(
                    "settings.key_bindings.\"{id}\" must hold 1 or 2 keys"
                ));
            }
            let mut parsed = Vec::with_capacity(2);
            for text in texts {
                let Some(key) = Key::parse(text) else {
                    return Err(format!(
                        "settings.key_bindings.\"{id}\" has an unknown key \"{text}\""
                    ));
                };
                if parsed.contains(&key) {
                    return Err(format!(
                        "settings.key_bindings.\"{id}\" lists \"{text}\" twice"
                    ));
                }
                parsed.push(key);
            }
            set.keys[action.index()] = Keys {
                first: parsed[0],
                second: parsed.get(1).copied(),
            };
        }
        set.validate()?;
        Ok(set)
    }

    /// The key summary of a state: `<key> <label>` pairs separated by two spaces. The six browse
    /// summaries start with the pair of the Help key; while a session is Waiting (`any_waiting`),
    /// the five non-empty ones follow it with the pair of the jump key.
    pub fn summary_for(&self, state: SummaryState, any_waiting: bool) -> String {
        self.summary_segments(state, any_waiting)
            .iter()
            .map(SummarySegment::text)
            .collect::<Vec<_>>()
            .join(SEGMENT_GAP)
    }

    /// The segments of [`KeyBindings::summary_for`]: each `<key> <label>` pair, in order. A
    /// keycap span covers `key`; a muted span covers `label` (data-model.md §7).
    pub fn summary_segments(&self, state: SummaryState, any_waiting: bool) -> Vec<SummarySegment> {
        self.summary_text(state, any_waiting)
            .split(SEGMENT_GAP)
            .filter(|segment| !segment.is_empty())
            .map(SummarySegment::parse)
            .collect()
    }

    fn summary_text(&self, state: SummaryState, any_waiting: bool) -> String {
        let help = match state {
            SummaryState::BrowseEmpty
            | SummaryState::Browse
            | SummaryState::BrowseRunning
            | SummaryState::BrowseExited
            | SummaryState::BrowseUnassigned
            | SummaryState::BrowseUnassignedExited => format!("{}  ", self.pair(Action::Help)),
            _ => String::new(),
        };
        let jump = match state {
            SummaryState::Browse
            | SummaryState::BrowseRunning
            | SummaryState::BrowseExited
            | SummaryState::BrowseUnassigned
            | SummaryState::BrowseUnassignedExited
                if any_waiting =>
            {
                format!("{}  ", self.pair(Action::NextWaiting))
            }
            _ => String::new(),
        };
        let select = format!("{} Select", self.select_label());
        let delete = format!("{} Delete", self.first_key(Action::Remove).describe());
        let detach = self.detach().describe();
        let summary = match state {
            SummaryState::BrowseEmpty => {
                format!(
                    "{}  {}  {}  {}",
                    self.pair(Action::AddProject),
                    self.pair(Action::Diagnostics),
                    self.pair(Action::Settings),
                    self.pair(Action::Quit)
                )
            }
            SummaryState::Browse => format!(
                "{}  {}  {}  {select}  {}  {}  {}  {}  {}  {}",
                self.pair(Action::AddProject),
                self.pair(Action::NewSession),
                self.pair(Action::QuickPrompt),
                self.pair(Action::Fold),
                self.pair(Action::Rename),
                self.pair(Action::Remove),
                self.pair(Action::Diagnostics),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseRunning => format!(
                "{}  {}  {}  {}  {delete}  {select}  {}  {}  {}  {}",
                self.pair(Action::NewSession),
                self.pair(Action::QuickPrompt),
                self.pair(Action::Attach),
                self.pair(Action::Stop),
                self.pair(Action::Fold),
                self.pair(Action::Diagnostics),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseExited => format!(
                "{}  {}  {delete}  {select}  {}  {}  {}  {}",
                self.pair(Action::NewSession),
                self.pair(Action::Attach),
                self.pair(Action::Fold),
                self.pair(Action::Diagnostics),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseUnassigned => format!(
                "{}  {}  {delete}  {select}  {}  {}  {}",
                self.pair(Action::Attach),
                self.pair(Action::Stop),
                self.pair(Action::Diagnostics),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::BrowseUnassignedExited => format!(
                "{}  {delete}  {select}  {}  {}  {}",
                self.pair(Action::Attach),
                self.pair(Action::Diagnostics),
                self.pair(Action::Settings),
                self.pair(Action::Quit),
            ),
            SummaryState::Input => "Enter Confirm  Esc Cancel".to_string(),
            SummaryState::AddInput => "Enter Confirm  Tab Complete  Esc Cancel".to_string(),
            SummaryState::AddInputListing => {
                "Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel".to_string()
            }
            SummaryState::QuickPrompt => "Enter Send  Ctrl+J New line  Esc Cancel".to_string(),
            SummaryState::NewSession => "Enter Create  Tab Next field  Esc Cancel".to_string(),
            SummaryState::NewSessionIsolated => {
                "Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel".to_string()
            }
            SummaryState::NewSessionPrompt => {
                "Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel".to_string()
            }
            SummaryState::ConfirmRemove => "y Remove  any other key Cancel".to_string(),
            SummaryState::ConfirmStop => "y Stop  any other key Cancel".to_string(),
            SummaryState::ConfirmDelete => "y Delete  any other key Cancel".to_string(),
            SummaryState::ConfirmDeleteDirty => {
                "k Keep workspace and branch  d Delete everything  any other key Cancel".to_string()
            }
            SummaryState::ConfirmDeleteUnverified => {
                "k Remove session, keep workspace  any other key Cancel".to_string()
            }
            SummaryState::CreateFailed => {
                "n Different name  p Run in project directory  any other key Cancel".to_string()
            }
            SummaryState::FinalOutput => format!("{detach} Back"),
            SummaryState::OutputGone => format!("{delete}  {detach} Back  Esc Back"),
            SummaryState::Settings | SummaryState::KeyBindings => {
                "↑↓ Select  Enter/Space Change  Esc Back".to_string()
            }
            SummaryState::SettingsEntry => "Enter Confirm  Esc Cancel".to_string(),
            SummaryState::KeyBindingsCapture => "Press the new key  Esc Cancel".to_string(),
            SummaryState::Help => format!(
                "↑↓ Scroll  {}/Esc Close",
                self.first_key(Action::Help).describe()
            ),
            SummaryState::Diagnostics => format!(
                "↑↓ Scroll  PgUp PgDn Page  {} Back  Esc Back",
                self.first_key(Action::Diagnostics).describe()
            ),
        };
        format!("{help}{jump}{summary}")
    }

    /// `<key> <label>` of one action.
    fn pair(&self, action: Action) -> String {
        format!("{} {}", self.first_key(action).describe(), action.label())
    }
}

/// The text between two segments of a key summary.
const SEGMENT_GAP: &str = "  ";

/// Phrases that are one key of a summary but hold spaces.
const SPACED_KEYS: [&str; 3] = ["any other key", "PgUp PgDn", "Press the new key"];

/// One `<key> <label>` pair of a key summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummarySegment {
    /// The key text; empty when the segment is only a label.
    pub key: String,
    /// What the key does.
    pub label: String,
}

impl SummarySegment {
    /// Splits `text` at its key: the first word, or one of the keys that hold spaces. A phrase
    /// that is only a prompt (`Press the new key`) has no key.
    fn parse(text: &str) -> Self {
        if text == "Press the new key" {
            return Self {
                key: String::new(),
                label: text.to_string(),
            };
        }
        let key = SPACED_KEYS
            .iter()
            .find(|phrase| {
                text.strip_prefix(**phrase)
                    .is_some_and(|rest| rest.starts_with(' '))
            })
            .map_or_else(
                || text.split(' ').next().unwrap_or_default(),
                |phrase| *phrase,
            );
        Self {
            key: key.to_string(),
            label: text[key.len()..].trim_start().to_string(),
        }
    }

    /// The segment as the summary writes it.
    pub fn text(&self) -> String {
        match (self.key.is_empty(), self.label.is_empty()) {
            (true, _) => self.label.clone(),
            (false, true) => self.key.clone(),
            (false, false) => format!("{} {}", self.key, self.label),
        }
    }
}

/// `Ctrl+C` always quits. It is not in the bindings and not in the key summary.
pub fn is_force_quit(event: &KeyEvent) -> bool {
    event.kind == KeyEventKind::Press
        && event.code == KeyCode::Char('c')
        && event.modifiers == KeyModifiers::CONTROL
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn action(code: KeyCode, modifiers: KeyModifiers) -> Option<Action> {
        KeyBindings::default().action_for(&press(code, modifiers))
    }

    #[test]
    fn detach_key_is_ctrl_right_bracket_in_both_encodings() {
        // A kitty-protocol terminal reports Ctrl+] as `]`; a legacy one sends 0x1D, which
        // crossterm reports as `5` (E-10). Both are the one key of the default set.
        let detach = KeyBindings::default().detach();
        assert_eq!(detach, key(KeyCode::Char(']'), KeyModifiers::CONTROL));
        for c in [']', '5'] {
            assert_eq!(
                Key::from_event(&press(KeyCode::Char(c), KeyModifiers::CONTROL)),
                Some(detach),
                "{c}"
            );
        }
        assert_eq!(detach.describe(), "Ctrl+]");
    }

    #[test]
    fn detach_key_needs_a_press_and_exactly_control() {
        let detach = KeyBindings::default().detach();
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for c in [']', '5'] {
                let mut event = press(KeyCode::Char(c), KeyModifiers::CONTROL);
                event.kind = kind;
                assert_eq!(Key::from_event(&event), None, "{kind:?} {c}");
            }
        }
        for modifiers in [
            KeyModifiers::NONE,
            KeyModifiers::SHIFT,
            KeyModifiers::ALT,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ] {
            for c in [']', '5'] {
                assert_ne!(
                    Key::from_event(&press(KeyCode::Char(c), modifiers)),
                    Some(detach),
                    "{c} {modifiers:?}"
                );
            }
        }
        // Shift is no part of a character key (KB-03): a terminal that reports it still sends
        // the key Ctrl+].
        assert_eq!(
            Key::from_event(&press(
                KeyCode::Char(']'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )),
            Some(detach)
        );
        for code in [
            KeyCode::Char('c'),
            KeyCode::Char('['),
            KeyCode::Enter,
            KeyCode::Esc,
        ] {
            assert_ne!(
                Key::from_event(&press(code, KeyModifiers::CONTROL)),
                Some(detach),
                "{code:?}"
            );
        }
    }

    #[test]
    fn browse_keys_map_to_their_actions() {
        let none = KeyModifiers::NONE;
        let cases = [
            (KeyCode::Char('a'), Action::AddProject),
            (KeyCode::Up, Action::SelectUp),
            (KeyCode::Char('k'), Action::SelectUp),
            (KeyCode::Down, Action::SelectDown),
            (KeyCode::Char('j'), Action::SelectDown),
            (KeyCode::Char('f'), Action::Fold),
            (KeyCode::Char('r'), Action::Rename),
            (KeyCode::Char('n'), Action::NewSession),
            (KeyCode::Char('p'), Action::QuickPrompt),
            (KeyCode::Enter, Action::Attach),
            (KeyCode::Char('q'), Action::Quit),
        ];
        for (code, expected) in cases {
            assert_eq!(action(code, none), Some(expected), "{code:?}");
        }
    }

    #[test]
    fn upper_case_x_removes_with_or_without_shift() {
        assert_eq!(
            action(KeyCode::Char('X'), KeyModifiers::NONE),
            Some(Action::Remove)
        );
        assert_eq!(
            action(KeyCode::Char('X'), KeyModifiers::SHIFT),
            Some(Action::Remove)
        );
        assert_eq!(action(KeyCode::Char('X'), KeyModifiers::CONTROL), None);
    }

    #[test]
    fn upper_case_s_stops_with_or_without_shift() {
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::NONE),
            Some(Action::Stop)
        );
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::SHIFT),
            Some(Action::Stop)
        );
        assert_eq!(action(KeyCode::Char('S'), KeyModifiers::CONTROL), None);
        assert_eq!(
            action(KeyCode::Char('s'), KeyModifiers::NONE),
            Some(Action::Settings)
        );
    }

    #[test]
    fn plain_s_opens_settings_and_upper_case_s_stays_stop() {
        let bindings = KeyBindings::default();
        assert_eq!(
            action(KeyCode::Char('s'), KeyModifiers::NONE),
            Some(Action::Settings)
        );
        assert_eq!(bindings.key_for(Action::Settings).as_deref(), Some("s"));
        assert_eq!(Action::Settings.label(), "Settings");
        // A kitty-protocol terminal reports Shift+s as `s` with Shift: the key `S` (KB-03).
        assert_eq!(
            action(KeyCode::Char('s'), KeyModifiers::SHIFT),
            Some(Action::Stop)
        );
        assert_eq!(action(KeyCode::Char('s'), KeyModifiers::CONTROL), None);
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::NONE),
            Some(Action::Stop)
        );
        assert_eq!(
            action(KeyCode::Char('S'), KeyModifiers::SHIFT),
            Some(Action::Stop)
        );
    }

    #[test]
    fn the_settings_summaries_are_exact() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::Settings, false),
            "↑↓ Select  Enter/Space Change  Esc Back"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::SettingsEntry, false),
            "Enter Confirm  Esc Cancel"
        );
        // The jump prefix belongs to the browse states only.
        assert_eq!(
            bindings.summary_for(SummaryState::Settings, true),
            bindings.summary_for(SummaryState::Settings, false)
        );
    }

    #[test]
    fn help_summary_names_the_current_help_key() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::Help, false),
            "↑↓ Scroll  ?/Esc Close"
        );
        // The jump prefix belongs to the browse states only.
        assert_eq!(
            bindings.summary_for(SummaryState::Help, true),
            bindings.summary_for(SummaryState::Help, false)
        );
        // A remapped Help key is the one the summary names.
        let remapped = bindings.with(Action::Help, Key::parse("H").unwrap());
        assert_eq!(
            remapped.summary_for(SummaryState::Help, false),
            "↑↓ Scroll  H/Esc Close"
        );
    }

    #[test]
    fn every_browse_summary_starts_with_the_help_pair() {
        let bindings = KeyBindings::default();
        let expected = [
            (
                SummaryState::BrowseEmpty,
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::Browse,
                "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseRunning,
                "? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseExited,
                "? Help  n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassigned,
                "? Help  Enter Attach  S Stop  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassignedExited,
                "? Help  Enter Attach  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit",
            ),
        ];
        for (state, summary) in expected {
            assert_eq!(bindings.summary_for(state, false), summary, "{state:?}");
        }
        // The Waiting variant: the Help pair comes before the jump pair.
        assert_eq!(
            bindings.summary_for(SummaryState::Browse, true),
            "? Help  w Next waiting  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings  q Quit"
        );
        // The empty list has no session to wait on, so it never shows the jump pair.
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseEmpty, true),
            bindings.summary_for(SummaryState::BrowseEmpty, false)
        );
        // With Help on `H`, every browse summary starts with that key.
        let remapped = bindings.with(Action::Help, Key::parse("H").unwrap());
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
        ] {
            for waiting in [false, true] {
                let summary = remapped.summary_for(state, waiting);
                assert!(summary.starts_with("H Help  "), "{state:?}: {summary}");
                assert!(!summary.contains("? Help"), "{state:?}: {summary}");
            }
        }
    }

    #[test]
    fn the_six_browse_summaries_list_settings_before_quit() {
        let bindings = KeyBindings::default();
        let expected = [
            (
                SummaryState::BrowseEmpty,
                "? Help  a Add project  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::Browse,
                "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseRunning,
                "? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseExited,
                "? Help  n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassigned,
                "? Help  Enter Attach  S Stop  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit",
            ),
            (
                SummaryState::BrowseUnassignedExited,
                "? Help  Enter Attach  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit",
            ),
        ];
        for (state, summary) in expected {
            assert_eq!(bindings.summary_for(state, false), summary, "{state:?}");
        }
    }

    #[test]
    fn other_keys_map_to_nothing() {
        for code in [
            KeyCode::Char('x'),
            KeyCode::Char('A'),
            KeyCode::Char('F'),
            KeyCode::Char('R'),
            KeyCode::Char('Q'),
            KeyCode::Char('y'),
            KeyCode::Esc,
            KeyCode::Tab,
        ] {
            assert_eq!(action(code, KeyModifiers::NONE), None, "{code:?}");
        }
    }

    #[test]
    fn a_modified_binding_is_not_the_action() {
        for code in ['a', 'f', 'r', 'n', 'p', 'j', 'k'] {
            assert_eq!(action(KeyCode::Char(code), KeyModifiers::CONTROL), None);
            assert_eq!(action(KeyCode::Char(code), KeyModifiers::ALT), None);
        }
        assert_eq!(action(KeyCode::Up, KeyModifiers::SHIFT), None);
    }

    #[test]
    fn the_summaries_are_exact() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseEmpty, false),
            "? Help  a Add project  i Diagnostics  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::Browse, false),
            "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseRunning, false),
            "? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseExited, false),
            "? Help  n New session  Enter Attach  X Delete  ↑↓ Select  f Fold  i Diagnostics  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSession, false),
            "Enter Create  Tab Next field  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSessionIsolated, false),
            "Enter Create  Tab Next field  Space Toggle isolation  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::NewSessionPrompt, false),
            "Enter Create  Ctrl+J New line  Tab Next field  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::Input, false),
            "Enter Confirm  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::AddInput, false),
            "Enter Confirm  Tab Complete  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::AddInputListing, false),
            "Enter Confirm  Tab Next  Shift+Tab Previous  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::QuickPrompt, false),
            "Enter Send  Ctrl+J New line  Esc Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::ConfirmRemove, false),
            "y Remove  any other key Cancel"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::ConfirmStop, false),
            "y Stop  any other key Cancel"
        );
    }

    #[test]
    fn unassigned_summaries() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseUnassigned, false),
            "? Help  Enter Attach  S Stop  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseUnassignedExited, false),
            "? Help  Enter Attach  X Delete  ↑↓ Select  i Diagnostics  s Settings  q Quit"
        );
        for state in [
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
        ] {
            let plain = bindings.summary_for(state, false);
            assert_eq!(
                bindings.summary_for(state, true),
                plain.replacen("? Help  ", "? Help  w Next waiting  ", 1),
                "{state:?}"
            );
        }
    }

    #[test]
    fn the_final_output_summary_is_the_detach_key() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::FinalOutput, false),
            "Ctrl+] Back"
        );
        // The jump prefix belongs to the browse states only (E-14).
        assert_eq!(
            bindings.summary_for(SummaryState::FinalOutput, true),
            "Ctrl+] Back"
        );
    }

    #[test]
    fn the_output_gone_summary_lists_the_keys_that_act() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::OutputGone, false),
            "X Delete  Ctrl+] Back  Esc Back"
        );
        // The jump prefix belongs to the browse states only (E-14).
        assert_eq!(
            bindings.summary_for(SummaryState::OutputGone, true),
            "X Delete  Ctrl+] Back  Esc Back"
        );
    }

    #[test]
    fn w_is_free_and_bound() {
        let bindings = KeyBindings::default();
        assert_eq!(
            action(KeyCode::Char('w'), KeyModifiers::NONE),
            Some(Action::NextWaiting)
        );
        assert_eq!(bindings.key_for(Action::NextWaiting).as_deref(), Some("w"));
        assert_eq!(Action::NextWaiting.label(), "Next waiting");
        assert_eq!(action(KeyCode::Char('w'), KeyModifiers::CONTROL), None);
        assert_eq!(action(KeyCode::Char('W'), KeyModifiers::NONE), None);
        // No other key takes `w`: every key of the 003/004 set keeps its action.
        let others = [
            ('a', Action::AddProject),
            ('k', Action::SelectUp),
            ('j', Action::SelectDown),
            ('f', Action::Fold),
            ('r', Action::Rename),
            ('X', Action::Remove),
            ('n', Action::NewSession),
            ('S', Action::Stop),
            ('q', Action::Quit),
        ];
        for (key, expected) in others {
            assert_eq!(
                action(KeyCode::Char(key), KeyModifiers::NONE),
                Some(expected)
            );
        }
        assert_eq!(
            action(KeyCode::Up, KeyModifiers::NONE),
            Some(Action::SelectUp)
        );
        assert_eq!(
            action(KeyCode::Down, KeyModifiers::NONE),
            Some(Action::SelectDown)
        );
        assert_eq!(
            action(KeyCode::Enter, KeyModifiers::NONE),
            Some(Action::Attach)
        );
    }

    #[test]
    fn summaries_start_with_next_waiting_only_while_waiting() {
        let bindings = KeyBindings::default();
        for state in [
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
        ] {
            let plain = bindings.summary_for(state, false);
            assert!(!plain.contains("Next waiting"), "{state:?}");
            assert_eq!(
                bindings.summary_for(state, true),
                plain.replacen("? Help  ", "? Help  w Next waiting  ", 1),
                "{state:?}"
            );
        }
        assert_eq!(
            bindings.summary_for(SummaryState::Browse, true),
            "? Help  w Next waiting  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings  q Quit"
        );
        // Every other state is the same whatever waits.
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Input,
            SummaryState::AddInput,
            SummaryState::AddInputListing,
            SummaryState::QuickPrompt,
            SummaryState::NewSession,
            SummaryState::NewSessionPrompt,
            SummaryState::ConfirmStop,
            SummaryState::CreateFailed,
        ] {
            assert_eq!(
                bindings.summary_for(state, true),
                bindings.summary_for(state, false),
                "{state:?}"
            );
        }
    }

    #[test]
    fn the_key_of_new_session_is_n() {
        assert_eq!(
            KeyBindings::default()
                .key_for(Action::NewSession)
                .as_deref(),
            Some("n")
        );
    }

    #[test]
    fn the_key_of_attach_is_enter_and_a_modified_enter_is_not_attach() {
        let bindings = KeyBindings::default();
        assert_eq!(bindings.key_for(Action::Attach).as_deref(), Some("Enter"));
        for modifiers in [
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
        ] {
            assert_eq!(action(KeyCode::Enter, modifiers), None, "{modifiers:?}");
        }
    }

    #[test]
    fn q_without_modifiers_is_quit() {
        let bindings = KeyBindings::default();
        let event = press(KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(bindings.action_for(&event), Some(Action::Quit));
    }

    #[test]
    fn shift_q_is_not_quit() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.action_for(&press(KeyCode::Char('Q'), KeyModifiers::SHIFT)),
            None
        );
        assert_eq!(
            bindings.action_for(&press(KeyCode::Char('Q'), KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn ctrl_c_is_force_quit_and_not_a_binding() {
        let event = press(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(is_force_quit(&event));
        assert_eq!(KeyBindings::default().action_for(&event), None);
        let bindings = KeyBindings::default();
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
            SummaryState::Input,
            SummaryState::AddInput,
            SummaryState::AddInputListing,
            SummaryState::QuickPrompt,
            SummaryState::NewSession,
            SummaryState::NewSessionIsolated,
            SummaryState::NewSessionPrompt,
            SummaryState::ConfirmRemove,
            SummaryState::ConfirmStop,
            SummaryState::ConfirmDelete,
            SummaryState::ConfirmDeleteDirty,
            SummaryState::ConfirmDeleteUnverified,
            SummaryState::CreateFailed,
        ] {
            assert!(
                !bindings.summary_for(state, true).contains("Ctrl+C"),
                "{state:?}"
            );
        }
    }

    #[test]
    fn plain_c_is_not_force_quit() {
        assert!(!is_force_quit(&press(
            KeyCode::Char('c'),
            KeyModifiers::NONE
        )));
    }

    #[test]
    fn non_press_kinds_do_nothing() {
        let bindings = KeyBindings::default();
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for code in [KeyCode::Char('a'), KeyCode::Char('X'), KeyCode::Up] {
                let event = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
                assert_eq!(bindings.action_for(&event), None, "{code:?} {kind:?}");
            }
            let q = KeyEvent::new_with_kind(KeyCode::Char('q'), KeyModifiers::NONE, kind);
            let ctrl_c = KeyEvent::new_with_kind(KeyCode::Char('c'), KeyModifiers::CONTROL, kind);
            assert_eq!(bindings.action_for(&q), None, "{kind:?}");
            assert!(!is_force_quit(&ctrl_c), "{kind:?}");
        }
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Key {
        Key { code, modifiers }
    }

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

    /// Every subset of Ctrl, Alt, and Shift.
    fn modifier_subsets() -> Vec<KeyModifiers> {
        (0..8u8)
            .map(|bits| {
                let mut modifiers = NONE;
                if bits & 1 != 0 {
                    modifiers |= CTRL;
                }
                if bits & 2 != 0 {
                    modifiers |= ALT;
                }
                if bits & 4 != 0 {
                    modifiers |= SHIFT;
                }
                modifiers
            })
            .collect()
    }

    /// Every named (non-character) key of the vocabulary.
    fn named_codes() -> Vec<KeyCode> {
        let mut codes = vec![
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Char(' '),
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Esc,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
        ];
        codes.extend((1..=12).map(KeyCode::F));
        codes
    }

    #[test]
    fn normalization_table() {
        use ratatui::crossterm::event::{MediaKeyCode, ModifierKeyCode};
        let cases: Vec<(KeyEvent, Option<Key>)> = vec![
            // Upper-case letters, with or without Shift, and the lower-case letter with Shift.
            (
                press(KeyCode::Char('X'), NONE),
                Some(key(KeyCode::Char('X'), NONE)),
            ),
            (
                press(KeyCode::Char('X'), SHIFT),
                Some(key(KeyCode::Char('X'), NONE)),
            ),
            (
                press(KeyCode::Char('x'), SHIFT),
                Some(key(KeyCode::Char('X'), NONE)),
            ),
            (
                press(KeyCode::Char('x'), NONE),
                Some(key(KeyCode::Char('x'), NONE)),
            ),
            (
                press(KeyCode::Char('?'), NONE),
                Some(key(KeyCode::Char('?'), NONE)),
            ),
            (
                press(KeyCode::Char('?'), SHIFT),
                Some(key(KeyCode::Char('?'), NONE)),
            ),
            // Ctrl+] and Ctrl+\ in both encodings.
            (
                press(KeyCode::Char(']'), CTRL),
                Some(key(KeyCode::Char(']'), CTRL)),
            ),
            (
                press(KeyCode::Char('5'), CTRL),
                Some(key(KeyCode::Char(']'), CTRL)),
            ),
            (
                press(KeyCode::Char('\\'), CTRL),
                Some(key(KeyCode::Char('\\'), CTRL)),
            ),
            (
                press(KeyCode::Char('4'), CTRL),
                Some(key(KeyCode::Char('\\'), CTRL)),
            ),
            (
                press(KeyCode::Char('6'), CTRL),
                Some(key(KeyCode::Char('^'), CTRL)),
            ),
            (
                press(KeyCode::Char('7'), CTRL),
                Some(key(KeyCode::Char('_'), CTRL)),
            ),
            // Ctrl+letter is lower case and drops Shift.
            (
                press(KeyCode::Char('a'), CTRL),
                Some(key(KeyCode::Char('a'), CTRL)),
            ),
            (
                press(KeyCode::Char('A'), CTRL),
                Some(key(KeyCode::Char('a'), CTRL)),
            ),
            (
                press(KeyCode::Char('a'), CTRL | SHIFT),
                Some(key(KeyCode::Char('a'), CTRL)),
            ),
            (
                press(KeyCode::Char('a'), CTRL | ALT),
                Some(key(KeyCode::Char('a'), CTRL | ALT)),
            ),
            // The legacy control forms of named keys.
            (
                press(KeyCode::Char('m'), CTRL),
                Some(key(KeyCode::Enter, NONE)),
            ),
            (
                press(KeyCode::Char('M'), CTRL),
                Some(key(KeyCode::Enter, NONE)),
            ),
            (press(KeyCode::Enter, NONE), Some(key(KeyCode::Enter, NONE))),
            (
                press(KeyCode::Char('i'), CTRL),
                Some(key(KeyCode::Tab, NONE)),
            ),
            (press(KeyCode::Tab, NONE), Some(key(KeyCode::Tab, NONE))),
            (
                press(KeyCode::Char('h'), CTRL),
                Some(key(KeyCode::Backspace, NONE)),
            ),
            (
                press(KeyCode::Backspace, NONE),
                Some(key(KeyCode::Backspace, NONE)),
            ),
            (
                press(KeyCode::Char('['), CTRL),
                Some(key(KeyCode::Esc, NONE)),
            ),
            (press(KeyCode::Esc, NONE), Some(key(KeyCode::Esc, NONE))),
            (
                press(KeyCode::Char('m'), CTRL | ALT),
                Some(key(KeyCode::Enter, ALT)),
            ),
            // Back-tab is Shift+Tab.
            (
                press(KeyCode::BackTab, SHIFT),
                Some(key(KeyCode::Tab, SHIFT)),
            ),
            (
                press(KeyCode::BackTab, NONE),
                Some(key(KeyCode::Tab, SHIFT)),
            ),
            (press(KeyCode::Tab, SHIFT), Some(key(KeyCode::Tab, SHIFT))),
            // Space: Ctrl+Space is byte 0x00; Shift is dropped.
            (
                press(KeyCode::Char(' '), CTRL),
                Some(key(KeyCode::Char(' '), CTRL)),
            ),
            (
                press(KeyCode::Char(' '), SHIFT),
                Some(key(KeyCode::Char(' '), NONE)),
            ),
            // Shift stays on a named key.
            (press(KeyCode::Up, SHIFT), Some(key(KeyCode::Up, SHIFT))),
            (press(KeyCode::Up, NONE), Some(key(KeyCode::Up, NONE))),
            (press(KeyCode::Enter, CTRL), Some(key(KeyCode::Enter, CTRL))),
            (press(KeyCode::F(5), NONE), Some(key(KeyCode::F(5), NONE))),
            (press(KeyCode::F(12), CTRL), Some(key(KeyCode::F(12), CTRL))),
            // Not keys of the vocabulary.
            (press(KeyCode::F(13), NONE), None),
            (press(KeyCode::CapsLock, NONE), None),
            (press(KeyCode::ScrollLock, NONE), None),
            (press(KeyCode::NumLock, NONE), None),
            (press(KeyCode::PrintScreen, NONE), None),
            (press(KeyCode::Pause, NONE), None),
            (press(KeyCode::Menu, NONE), None),
            (press(KeyCode::KeypadBegin, NONE), None),
            (press(KeyCode::Null, NONE), None),
            (
                press(KeyCode::Modifier(ModifierKeyCode::LeftShift), NONE),
                None,
            ),
            (press(KeyCode::Media(MediaKeyCode::Play), NONE), None),
            // Super, Hyper, and Meta are not Ctrl, Alt, or Shift.
            (press(KeyCode::Char('a'), KeyModifiers::SUPER), None),
            (press(KeyCode::Char('a'), KeyModifiers::HYPER), None),
            (press(KeyCode::Char('a'), KeyModifiers::META), None),
            (press(KeyCode::Char('a'), CTRL | KeyModifiers::SUPER), None),
        ];
        for (event, expected) in cases {
            assert_eq!(Key::from_event(&event), expected, "{event:?}");
        }
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for (code, modifiers) in [
                (KeyCode::Char('a'), NONE),
                (KeyCode::Char('x'), CTRL),
                (KeyCode::Enter, NONE),
                (KeyCode::Up, NONE),
            ] {
                let event = KeyEvent::new_with_kind(code, modifiers, kind);
                assert_eq!(Key::from_event(&event), None, "{event:?}");
            }
        }
    }

    #[test]
    fn describe_texts_are_the_documented_names() {
        let cases = [
            (key(KeyCode::Char('a'), NONE), "a"),
            (key(KeyCode::Char('X'), NONE), "X"),
            (key(KeyCode::Char('?'), NONE), "?"),
            (key(KeyCode::Char(']'), CTRL), "Ctrl+]"),
            (key(KeyCode::Char('x'), ALT), "Alt+x"),
            (key(KeyCode::Char('a'), CTRL | ALT), "Ctrl+Alt+a"),
            (key(KeyCode::Char(' '), NONE), "Space"),
            (key(KeyCode::Char(' '), CTRL), "Ctrl+Space"),
            (key(KeyCode::Enter, NONE), "Enter"),
            (key(KeyCode::Tab, SHIFT), "Shift+Tab"),
            (key(KeyCode::Backspace, NONE), "Backspace"),
            (key(KeyCode::Delete, NONE), "Del"),
            (key(KeyCode::Esc, NONE), "Esc"),
            (key(KeyCode::Up, NONE), "Up"),
            (key(KeyCode::Up, CTRL | ALT | SHIFT), "Ctrl+Alt+Shift+Up"),
            (key(KeyCode::PageUp, NONE), "PageUp"),
            (key(KeyCode::PageDown, NONE), "PageDown"),
            (key(KeyCode::Insert, NONE), "Insert"),
            (key(KeyCode::F(5), NONE), "F5"),
            (key(KeyCode::F(12), CTRL), "Ctrl+F12"),
        ];
        for (k, text) in cases {
            assert_eq!(k.describe(), text);
            assert_eq!(Key::parse(text), Some(k), "{text}");
        }
    }

    #[test]
    fn describe_parse_round_trip_over_the_vocabulary() {
        // Every named key with every modifier subset.
        for code in named_codes() {
            for modifiers in modifier_subsets() {
                let event = press(code, modifiers);
                let Some(k) = Key::from_event(&event) else {
                    panic!("{event:?} is a key of the vocabulary");
                };
                assert_eq!(Key::parse(&k.describe()), Some(k), "{event:?}");
                assert_eq!(Key::from_event(&press(k.code, k.modifiers)), Some(k));
            }
        }
        // Every printable ASCII character with none, Ctrl, Alt, and Ctrl+Alt.
        let mut seen = 0;
        for c in '!'..='~' {
            for modifiers in [NONE, CTRL, ALT, CTRL | ALT] {
                let event = press(KeyCode::Char(c), modifiers);
                let Some(k) = Key::from_event(&event) else {
                    continue;
                };
                seen += 1;
                assert_eq!(Key::parse(&k.describe()), Some(k), "{event:?}");
                assert_eq!(Key::from_event(&press(k.code, k.modifiers)), Some(k));
            }
        }
        assert!(seen >= 94 * 4, "every character press is a key: {seen}");
    }

    #[test]
    fn parse_rejects_non_canonical_texts() {
        for text in [
            "Shift+X",
            "Ctrl+A",
            "Ctrl+5",
            "Ctrl+m",
            "Ctrl+i",
            "Ctrl+h",
            "Ctrl+[",
            "Page Up",
            "Return",
            "Delete",
            "Alt+Ctrl+a",
            "Shift+Ctrl+Up",
            "Shift+Space",
            "Shift+a",
            "ctrl+a",
            "Ctrl+",
            "Ctrl+Ctrl+a",
            "F0",
            "F13",
            "Enter ",
            " ",
            "ab",
            "",
        ] {
            assert_eq!(Key::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_reserved_keys_are_ctrl_c_and_esc() {
        assert_eq!(Key::CTRL_C, key(KeyCode::Char('c'), CTRL));
        assert_eq!(Key::ESC, key(KeyCode::Esc, NONE));
        assert_eq!(
            Key::from_event(&press(KeyCode::Char('c'), CTRL)),
            Some(Key::CTRL_C)
        );
        assert_eq!(
            Key::from_event(&press(KeyCode::Char('['), CTRL)),
            Some(Key::ESC)
        );
        assert_eq!(Key::CTRL_C.describe(), "Ctrl+c");
        assert_eq!(Key::ESC.describe(), "Esc");
    }

    #[test]
    fn detach_set_table() {
        let mut accepted: Vec<Key> = Vec::new();
        // D1: Ctrl+letter (not c, h, i, m), Ctrl+Space, Ctrl+\ ] ^ _, with or without Alt.
        let mut d1: Vec<char> = ('a'..='z')
            .filter(|c| !matches!(c, 'c' | 'h' | 'i' | 'm'))
            .collect();
        d1.extend(['\\', ']', '^', '_', ' ']);
        for &c in &d1 {
            accepted.push(key(KeyCode::Char(c), CTRL));
            accepted.push(key(KeyCode::Char(c), CTRL | ALT));
        }
        // D1': Ctrl+Alt+c.
        accepted.push(key(KeyCode::Char('c'), CTRL | ALT));
        // D2: Alt+printable ASCII except `[` and `O`, and Alt+Space.
        for c in '!'..='~' {
            if !matches!(c, '[' | 'O') {
                accepted.push(key(KeyCode::Char(c), ALT));
            }
        }
        accepted.push(key(KeyCode::Char(' '), ALT));
        // D3: F1..F12 with any subset of Ctrl, Alt, Shift.
        for n in 1..=12 {
            for modifiers in modifier_subsets() {
                accepted.push(key(KeyCode::F(n), modifiers));
            }
        }
        for k in &accepted {
            assert!(k.is_host_capable(), "{} must be accepted", k.describe());
        }
        assert!(Key::parse("Ctrl+]").unwrap().is_host_capable());
        assert!(Key::parse("Ctrl+\\").unwrap().is_host_capable());
        assert!(Key::parse("Alt+d").unwrap().is_host_capable());
        assert!(Key::parse("F5").unwrap().is_host_capable());

        let mut refused: Vec<Key> = vec![
            // Reserved: refused earlier by the capture, never in the set.
            Key::CTRL_C,
            Key::ESC,
            // Characters, with or without Shift (Shift is dropped for characters).
            key(KeyCode::Char('a'), NONE),
            key(KeyCode::Char('A'), NONE),
            key(KeyCode::Char('?'), NONE),
            key(KeyCode::Char(' '), NONE),
            // Ctrl with a character that has no control byte.
            key(KeyCode::Char('1'), CTRL),
            key(KeyCode::Char(';'), CTRL),
            key(KeyCode::Char(','), CTRL),
            key(KeyCode::Char('é'), CTRL),
            // Alt[ and AltO start escape sequences; non-ASCII with Alt.
            key(KeyCode::Char('['), ALT),
            key(KeyCode::Char('O'), ALT),
            key(KeyCode::Char('é'), ALT),
            key(KeyCode::Char('ç'), ALT),
            // The letters folded to named keys.
            key(KeyCode::Char('h'), CTRL),
            key(KeyCode::Char('i'), CTRL),
            key(KeyCode::Char('m'), CTRL),
            // Alt with Shift on a character is not a character key of the set.
            key(KeyCode::Char('a'), ALT | SHIFT),
        ];
        // Named keys with any modifiers.
        for code in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Esc,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
        ] {
            for modifiers in modifier_subsets() {
                refused.push(key(code, modifiers));
            }
        }
        for k in &refused {
            assert!(!k.is_host_capable(), "{} must be refused", k.describe());
        }
    }

    const ROWS: [(Action, &str, &str, &[&str]); 18] = [
        (Action::SelectUp, "Move up", "move_up", &["Up", "k"]),
        (Action::SelectDown, "Move down", "move_down", &["Down", "j"]),
        (Action::Fold, "Fold", "fold", &["f"]),
        (Action::AddProject, "Add project", "add_project", &["a"]),
        (Action::Rename, "Rename", "rename", &["r"]),
        (Action::NewSession, "New session", "new_session", &["n"]),
        (Action::QuickPrompt, "Quick prompt", "quick_prompt", &["p"]),
        (Action::Attach, "Attach", "attach", &["Enter"]),
        (
            Action::NextWaiting,
            "Jump to next Waiting",
            "next_waiting",
            &["w"],
        ),
        (Action::Stop, "Stop", "stop", &["S"]),
        (Action::Remove, "Delete", "delete", &["X"]),
        (Action::Diagnostics, "Diagnostics", "diagnostics", &["i"]),
        (Action::Settings, "Settings", "settings", &["s"]),
        (Action::Help, "Help", "help", &["?"]),
        (Action::Quit, "Quit", "quit", &["q"]),
        (Action::Detach, "Detach", "detach", &["Ctrl+]"]),
        (
            Action::NextSession,
            "Next session",
            "next_session",
            &["Alt+."],
        ),
        (
            Action::PreviousSession,
            "Previous session",
            "previous_session",
            &["Alt+,"],
        ),
    ];

    #[test]
    fn the_eighteen_actions_are_in_row_order() {
        assert_eq!(Action::ALL.len(), 18);
        for (at, (action, row_name, stored_id, _)) in ROWS.iter().enumerate() {
            assert_eq!(Action::ALL[at], *action, "{at}");
            assert_eq!(action.index(), at);
            assert_eq!(action.row_name(), *row_name);
            assert_eq!(action.stored_id(), *stored_id);
            let host = matches!(
                action,
                Action::Detach | Action::NextSession | Action::PreviousSession
            );
            assert_eq!(action.is_host(), host, "{at}");
            assert_eq!(action.is_main_list(), !host, "{at}");
        }
    }

    #[test]
    fn no_action_jumps_to_the_nth_session() {
        // FR-021: the only session moves are Next and Previous.
        let ids: Vec<&str> = Action::ALL
            .iter()
            .map(|action| action.stored_id())
            .collect();
        assert!(
            ids.iter()
                .all(|id| !id.contains("jump") && !id.contains("nth"))
        );
        assert_eq!(
            ids.iter().filter(|id| id.ends_with("_session")).count(),
            3, // new_session, next_session, previous_session
            "{ids:?}"
        );
    }

    #[test]
    fn host_keys_hold_the_three_host_actions() {
        let key = |text: &str| Key::parse(text).unwrap();
        let defaults = KeyBindings::default().host_keys();
        assert_eq!(defaults.detach, key("Ctrl+]"));
        assert_eq!(defaults.next, key("Alt+."));
        assert_eq!(defaults.previous, key("Alt+,"));
        let moved = KeyBindings::default()
            .with(Action::NextSession, key("F12"))
            .with(Action::PreviousSession, key("F11"))
            .with(Action::Detach, key("Ctrl+\\"))
            .host_keys();
        assert_eq!(moved.detach, key("Ctrl+\\"));
        assert_eq!(moved.next, key("F12"));
        assert_eq!(moved.previous, key("F11"));
    }

    #[test]
    fn holder_of_never_returns_a_host_action() {
        // C-22: a host key may equal a main-list key, and the main list keeps acting on it.
        let key = |text: &str| Key::parse(text).unwrap();
        let bindings = KeyBindings::default();
        for text in ["Ctrl+]", "Alt+.", "Alt+,"] {
            assert_eq!(bindings.holder_of(key(text)), None, "{text}");
        }
        let shared = bindings
            .with(Action::NextSession, key("Alt+n"))
            .with(Action::NewSession, key("Alt+n"));
        assert_eq!(shared.validate(), Ok(()));
        assert_eq!(shared.holder_of(key("Alt+n")), Some(Action::NewSession));
        assert_eq!(
            shared.action_for(&press(KeyCode::Char('n'), ALT)),
            Some(Action::NewSession)
        );
    }

    #[test]
    fn validate_refuses_a_bad_or_shared_switch_key() {
        let key = |text: &str| Key::parse(text).unwrap();
        let bindings = KeyBindings::default();
        for (action, id, row) in [
            (Action::NextSession, "next_session", "Next session"),
            (
                Action::PreviousSession,
                "previous_session",
                "Previous session",
            ),
        ] {
            for bad in ["a", "Enter", "Up", "Ctrl+1", "Alt+["] {
                let set = bindings.with(action, key(bad));
                assert_eq!(
                    set.validate().unwrap_err(),
                    format!("settings.key_bindings.{id} \"{bad}\" cannot be {row}"),
                    "{bad}"
                );
            }
            let mut two = bindings;
            two.keys[action.index()] = Keys {
                first: key("F12"),
                second: Some(key("F11")),
            };
            assert!(two.validate().unwrap_err().contains("cannot be"));
        }
        // Two host actions on one key, in every pairing.
        let clash = bindings.with(Action::NextSession, key("Ctrl+]"));
        assert_eq!(
            clash.validate().unwrap_err(),
            "settings.key_bindings: \"Ctrl+]\" is on both \"Detach\" and \"Next session\""
        );
        let clash = bindings.with(Action::PreviousSession, key("Alt+."));
        assert_eq!(
            clash.validate().unwrap_err(),
            "settings.key_bindings: \"Alt+.\" is on both \"Next session\" and \"Previous session\""
        );
        let clash = bindings.with(Action::PreviousSession, key("Ctrl+]"));
        assert_eq!(
            clash.validate().unwrap_err(),
            "settings.key_bindings: \"Ctrl+]\" is on both \"Detach\" and \"Previous session\""
        );
    }

    #[test]
    fn defaults_are_the_fr009_table() {
        let bindings = KeyBindings::default();
        for (action, _, _, texts) in ROWS {
            let keys = bindings.keys_of(action);
            let mut found = vec![keys.first.describe()];
            found.extend(keys.second.map(|key| key.describe()));
            assert_eq!(found, texts, "{action:?}");
            assert_eq!(bindings.first_key(action), keys.first);
        }
        // Only the two select actions hold two keys.
        for action in Action::ALL {
            let two = matches!(action, Action::SelectUp | Action::SelectDown);
            assert_eq!(bindings.keys_of(action).second.is_some(), two, "{action:?}");
        }
        assert_eq!(bindings.validate(), Ok(()));
    }

    #[test]
    fn keys_describe_joins_with_a_slash() {
        let bindings = KeyBindings::default();
        assert_eq!(bindings.keys_of(Action::SelectUp).describe(), "Up / k");
        assert_eq!(bindings.keys_of(Action::SelectDown).describe(), "Down / j");
        assert_eq!(bindings.keys_of(Action::Quit).describe(), "q");
    }

    #[test]
    fn validate_refuses_the_four_kinds_of_bad_sets() {
        let key = |text: &str| Key::parse(text).unwrap();
        let bindings = KeyBindings::default();
        // A key on two main-list actions.
        let mut clash = bindings;
        clash.keys[Action::Quit.index()] = Keys::one(key("f"));
        let reason = clash.validate().unwrap_err();
        assert_eq!(
            reason,
            "settings.key_bindings: \"f\" is on both \"fold\" and \"quit\""
        );
        // A Detach key in the set, other than the default, is valid.
        let mut moved = bindings;
        moved.keys[Action::Detach.index()] = Keys::one(key("Ctrl+x"));
        assert_eq!(moved.validate(), Ok(()));
        // A Detach key outside the Detach set, and a second Detach key.
        for bad in ["a", "Enter", "Up", "Space", "Ctrl+1", "Alt+["] {
            let mut set = bindings;
            set.keys[Action::Detach.index()] = Keys::one(key(bad));
            assert_eq!(
                set.validate().unwrap_err(),
                format!("settings.key_bindings.detach \"{bad}\" cannot be Detach"),
                "{bad}"
            );
        }
        let mut two = bindings;
        two.keys[Action::Detach.index()] = Keys {
            first: key("Ctrl+]"),
            second: Some(key("F5")),
        };
        assert!(two.validate().unwrap_err().contains("cannot be Detach"));
        // The reserved keys.
        for reserved in [Key::CTRL_C, Key::ESC] {
            let mut set = bindings;
            set.keys[Action::Fold.index()] = Keys::one(reserved);
            assert_eq!(
                set.validate().unwrap_err(),
                format!(
                    "settings.key_bindings.\"fold\" uses the reserved key \"{}\"",
                    reserved.describe()
                )
            );
        }
    }

    #[test]
    fn action_for_never_returns_a_host_action() {
        let bindings = KeyBindings::default();
        for action in Action::ALL.into_iter().filter(|action| action.is_host()) {
            let key = bindings.first_key(action);
            assert_eq!(
                bindings.action_for(&press(key.code, key.modifiers)),
                None,
                "{action:?} {}",
                key.describe()
            );
        }
        // The switch keys by their defaults: Alt+. and Alt+, (FR-011).
        for c in ['.', ','] {
            assert_eq!(
                bindings.action_for(&press(KeyCode::Char(c), KeyModifiers::ALT)),
                None,
                "{c}"
            );
        }
    }

    #[test]
    fn a_main_list_action_on_a_switch_key_acts_and_the_switch_does_not() {
        // A host key may equal a main-list key (C-22); in the manager's screens only the
        // main-list action acts.
        let bindings = KeyBindings::default();
        let next = bindings.first_key(Action::NextSession);
        let moved = bindings.with(Action::Quit, next);
        assert_eq!(
            moved.action_for(&press(next.code, next.modifiers)),
            Some(Action::Quit)
        );
    }

    #[test]
    fn action_for_never_returns_detach_and_matches_through_from_event() {
        let bindings = KeyBindings::default();
        for c in [']', '5'] {
            assert_eq!(
                bindings.action_for(&press(KeyCode::Char(c), KeyModifiers::CONTROL)),
                None,
                "{c}"
            );
        }
        // Another action may hold the Detach key's text only through `with`; it then acts.
        let moved = bindings.with(Action::Quit, bindings.detach());
        assert_eq!(moved.keys_of(Action::Quit).first, bindings.detach());
        assert_eq!(
            moved.action_for(&press(KeyCode::Char('5'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(moved.action_for(&press(KeyCode::Char('q'), NONE)), None);
    }

    #[test]
    fn matching_uses_the_same_rule_as_capture() {
        // The key a capture would store is the key a later press matches, for every encoding.
        let bindings = KeyBindings::default();
        let presses = [
            press(KeyCode::Char('x'), SHIFT),
            press(KeyCode::Char('X'), SHIFT),
            press(KeyCode::Char('X'), NONE),
            press(KeyCode::Char('a'), CTRL),
            press(KeyCode::Char('A'), CTRL),
            press(KeyCode::Char('m'), CTRL),
            press(KeyCode::Char('5'), CTRL),
            press(KeyCode::BackTab, SHIFT),
            press(KeyCode::Up, SHIFT),
            press(KeyCode::F(5), NONE),
            press(KeyCode::Char('d'), ALT),
        ];
        for event in presses {
            let key = Key::from_event(&event).unwrap();
            let set = bindings.with(Action::Fold, key);
            if set.validate().is_err() {
                continue;
            }
            assert_eq!(set.action_for(&event), Some(Action::Fold), "{event:?}");
            assert_eq!(set.holder_of(key), Some(Action::Fold));
            // The old key of the action no longer acts.
            assert_eq!(set.action_for(&press(KeyCode::Char('f'), NONE)), None);
        }
    }

    #[test]
    fn holder_of_with_and_detach() {
        let bindings = KeyBindings::default();
        let key = |text: &str| Key::parse(text).unwrap();
        assert_eq!(bindings.holder_of(key("k")), Some(Action::SelectUp));
        assert_eq!(bindings.holder_of(key("Down")), Some(Action::SelectDown));
        assert_eq!(bindings.holder_of(key("X")), Some(Action::Remove));
        assert_eq!(bindings.holder_of(key("?")), Some(Action::Help));
        assert_eq!(bindings.holder_of(key("z")), None);
        // Detach is not a main-list action.
        assert_eq!(bindings.holder_of(key("Ctrl+]")), None);
        // `with` leaves the action holding exactly one key and changes nothing else.
        let next = bindings.with(Action::SelectUp, key("u"));
        assert_eq!(next.keys_of(Action::SelectUp), Keys::one(key("u")));
        assert_eq!(next.holder_of(key("Up")), None);
        for action in Action::ALL {
            if action != Action::SelectUp {
                assert_eq!(next.keys_of(action), bindings.keys_of(action), "{action:?}");
            }
        }
        let detach = bindings.with(Action::Detach, key("Ctrl+\\"));
        assert_eq!(detach.detach(), key("Ctrl+\\"));
        assert_eq!(bindings.detach(), key("Ctrl+]"));
    }

    #[test]
    fn select_pair_is_arrows_only_with_both_defaults() {
        let key = |text: &str| Key::parse(text).unwrap();
        let bindings = KeyBindings::default();
        assert_eq!(bindings.select_label(), "↑↓");
        let up = bindings.with(Action::SelectUp, key("u"));
        assert_eq!(up.select_label(), "u/Down");
        let down = bindings.with(Action::SelectDown, key("d"));
        assert_eq!(down.select_label(), "Up/d");
        // `Up` alone is no longer exactly `Up / k`.
        let both = up.with(Action::SelectDown, key("d"));
        assert_eq!(both.select_label(), "u/d");
        let only_arrow = bindings.with(Action::SelectUp, key("Up"));
        assert_eq!(only_arrow.select_label(), "Up/Down");
    }

    #[test]
    fn summaries_follow_remapped_keys() {
        let key = |text: &str| Key::parse(text).unwrap();
        let bindings = KeyBindings::default()
            .with(Action::AddProject, key("A"))
            .with(Action::NewSession, key("Ctrl+n"))
            .with(Action::QuickPrompt, key("F2"))
            .with(Action::SelectUp, key("u"))
            .with(Action::SelectDown, key("d"))
            .with(Action::Fold, key("Tab"))
            .with(Action::Rename, key("R"))
            .with(Action::Remove, key("D"))
            .with(Action::Attach, key("Space"))
            .with(Action::Stop, key("Z"))
            .with(Action::NextWaiting, key("W"))
            .with(Action::Settings, key("Alt+s"))
            .with(Action::Quit, key("Q"))
            .with(Action::Detach, key("Ctrl+\\"));
        let expected = [
            (
                SummaryState::BrowseEmpty,
                "? Help  A Add project  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (
                SummaryState::Browse,
                "? Help  A Add project  Ctrl+n New session  F2 Quick prompt  u/d Select  Tab Fold  R Rename  D Remove  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (
                SummaryState::BrowseRunning,
                "? Help  Ctrl+n New session  F2 Quick prompt  Space Attach  Z Stop  D Delete  u/d Select  Tab Fold  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (
                SummaryState::BrowseExited,
                "? Help  Ctrl+n New session  Space Attach  D Delete  u/d Select  Tab Fold  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (
                SummaryState::BrowseUnassigned,
                "? Help  Space Attach  Z Stop  D Delete  u/d Select  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (
                SummaryState::BrowseUnassignedExited,
                "? Help  Space Attach  D Delete  u/d Select  i Diagnostics  Alt+s Settings  Q Quit",
            ),
            (SummaryState::FinalOutput, "Ctrl+\\ Back"),
            (SummaryState::OutputGone, "D Delete  Ctrl+\\ Back  Esc Back"),
        ];
        for (state, summary) in expected {
            assert_eq!(bindings.summary_for(state, false), summary, "{state:?}");
        }
        assert_eq!(
            bindings.summary_for(SummaryState::BrowseExited, true),
            "? Help  W Next waiting  Ctrl+n New session  Space Attach  D Delete  u/d Select  Tab Fold  i Diagnostics  Alt+s Settings  Q Quit"
        );
        // Help is the first pair of every browse summary, with the key it holds.
        let help = bindings.with(Action::Help, key("H"));
        for state in [SummaryState::Browse, SummaryState::BrowseRunning] {
            assert_eq!(
                help.summary_for(state, false),
                bindings
                    .summary_for(state, false)
                    .replacen("? Help", "H Help", 1)
            );
        }
        assert_eq!(bindings.key_for(Action::Remove).as_deref(), Some("D"));
    }

    #[test]
    fn key_bindings_summaries_are_exact() {
        let bindings = KeyBindings::default();
        assert_eq!(
            bindings.summary_for(SummaryState::KeyBindings, false),
            "↑↓ Select  Enter/Space Change  Esc Back"
        );
        assert_eq!(
            bindings.summary_for(SummaryState::KeyBindingsCapture, false),
            "Press the new key  Esc Cancel"
        );
        // The jump prefix belongs to the browse states only.
        assert_eq!(
            bindings.summary_for(SummaryState::KeyBindings, true),
            bindings.summary_for(SummaryState::KeyBindings, false)
        );
        assert_eq!(
            bindings.summary_for(SummaryState::KeyBindingsCapture, true),
            bindings.summary_for(SummaryState::KeyBindingsCapture, false)
        );
    }

    #[test]
    fn to_stored_and_from_stored_round_trip() {
        let key = |text: &str| Key::parse(text).unwrap();
        let defaults = KeyBindings::default();
        let stored = defaults.to_stored();
        assert_eq!(stored.len(), 18);
        assert_eq!(stored["move_up"], ["Up", "k"]);
        assert_eq!(stored["detach"], ["Ctrl+]"]);
        assert_eq!(stored["delete"], ["X"]);
        assert_eq!(KeyBindings::from_stored(&stored), Ok(defaults));
        let remapped = defaults
            .with(Action::Stop, key("Z"))
            .with(Action::Detach, key("Alt+d"))
            .with(Action::SelectUp, key("u"));
        assert_eq!(
            KeyBindings::from_stored(&remapped.to_stored()),
            Ok(remapped)
        );
        assert_eq!(remapped.to_stored()["stop"], ["Z"]);
    }

    #[test]
    fn from_stored_names_each_damage() {
        let defaults = KeyBindings::default().to_stored();
        type Edit<'a> = &'a dyn Fn(&mut BTreeMap<String, Vec<String>>);
        let damaged = |edit: Edit| {
            let mut stored = defaults.clone();
            edit(&mut stored);
            KeyBindings::from_stored(&stored).unwrap_err()
        };
        let one = |text: &str| vec![text.to_string()];
        assert_eq!(
            damaged(&|s| {
                s.insert("jump".into(), one("j"));
            }),
            "settings.key_bindings has an unknown action \"jump\""
        );
        assert_eq!(
            damaged(&|s| {
                s.remove("fold");
            }),
            "settings.key_bindings has no keys for \"fold\""
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), vec![]);
            }),
            "settings.key_bindings.\"fold\" must hold 1 or 2 keys"
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), vec!["a".into(), "b".into(), "c".into()]);
            }),
            "settings.key_bindings.\"fold\" must hold 1 or 2 keys"
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), one("Ctrl+A"));
            }),
            "settings.key_bindings.\"fold\" has an unknown key \"Ctrl+A\""
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), vec!["x".into(), "x".into()]);
            }),
            "settings.key_bindings.\"fold\" lists \"x\" twice"
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), one("q"));
            }),
            "settings.key_bindings: \"q\" is on both \"fold\" and \"quit\""
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("detach".into(), one("a"));
            }),
            "settings.key_bindings.detach \"a\" cannot be Detach"
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("detach".into(), vec!["Ctrl+]".into(), "F5".into()]);
            }),
            "settings.key_bindings.detach \"Ctrl+] / F5\" cannot be Detach"
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), one("Esc"));
            }),
            "settings.key_bindings.\"fold\" uses the reserved key \"Esc\""
        );
        assert_eq!(
            damaged(&|s| {
                s.insert("fold".into(), one("Ctrl+c"));
            }),
            "settings.key_bindings.\"fold\" uses the reserved key \"Ctrl+c\""
        );
    }

    #[test]
    fn bindings_are_identical_on_both_platforms() {
        // Everything above the test module, which itself needs a `cfg` attribute.
        let source = include_str!("keys.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(
            !production.contains("cfg("),
            "keys.rs must not branch on the platform"
        );
    }

    #[test]
    fn i_is_bound_to_diagnostics() {
        let bindings = KeyBindings::default();
        assert_eq!(
            action(KeyCode::Char('i'), KeyModifiers::NONE),
            Some(Action::Diagnostics)
        );
        assert_eq!(bindings.key_for(Action::Diagnostics).as_deref(), Some("i"));
        assert_eq!(Action::Diagnostics.label(), "Diagnostics");
        for modifiers in [
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
        ] {
            assert_eq!(action(KeyCode::Char('i'), modifiers), None, "{modifiers:?}");
        }
        assert_eq!(action(KeyCode::Char('I'), KeyModifiers::NONE), None);
    }

    #[test]
    fn browse_summaries_show_diagnostics_before_settings() {
        let bindings = KeyBindings::default();
        for state in [
            SummaryState::BrowseEmpty,
            SummaryState::Browse,
            SummaryState::BrowseRunning,
            SummaryState::BrowseExited,
            SummaryState::BrowseUnassigned,
            SummaryState::BrowseUnassignedExited,
        ] {
            let summary = bindings.summary_for(state, false);
            assert!(
                summary.ends_with("  i Diagnostics  s Settings  q Quit"),
                "{state:?}: {summary}"
            );
            if state != SummaryState::BrowseEmpty {
                assert_eq!(
                    bindings.summary_for(state, true),
                    summary.replacen("? Help  ", "? Help  w Next waiting  ", 1),
                    "{state:?}"
                );
            }
        }
    }

    #[test]
    fn diagnostics_summary_text() {
        assert_eq!(
            KeyBindings::default().summary_for(SummaryState::Diagnostics, false),
            "↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back"
        );
        assert_eq!(
            KeyBindings::default().summary_for(SummaryState::Diagnostics, true),
            "↑↓ Scroll  PgUp PgDn Page  i Back  Esc Back"
        );
    }

    const ALL_STATES: [SummaryState; 27] = [
        SummaryState::BrowseEmpty,
        SummaryState::Browse,
        SummaryState::BrowseRunning,
        SummaryState::BrowseExited,
        SummaryState::BrowseUnassigned,
        SummaryState::BrowseUnassignedExited,
        SummaryState::Input,
        SummaryState::AddInput,
        SummaryState::AddInputListing,
        SummaryState::QuickPrompt,
        SummaryState::NewSession,
        SummaryState::NewSessionIsolated,
        SummaryState::NewSessionPrompt,
        SummaryState::ConfirmRemove,
        SummaryState::ConfirmStop,
        SummaryState::ConfirmDelete,
        SummaryState::ConfirmDeleteDirty,
        SummaryState::ConfirmDeleteUnverified,
        SummaryState::CreateFailed,
        SummaryState::FinalOutput,
        SummaryState::OutputGone,
        SummaryState::Settings,
        SummaryState::SettingsEntry,
        SummaryState::KeyBindings,
        SummaryState::KeyBindingsCapture,
        SummaryState::Help,
        SummaryState::Diagnostics,
    ];

    #[test]
    fn summary_for_is_the_segments_joined_for_every_state() {
        let bindings = KeyBindings::default();
        for state in ALL_STATES {
            for waiting in [false, true] {
                let text = bindings.summary_text(state, waiting);
                let segments = bindings.summary_segments(state, waiting);
                assert!(!segments.is_empty(), "{state:?}");
                assert_eq!(bindings.summary_for(state, waiting), text, "{state:?}");
                let joined: Vec<String> = segments.iter().map(SummarySegment::text).collect();
                assert_eq!(joined.join("  "), text, "{state:?} {waiting}");
                for segment in &segments {
                    assert!(!segment.label.is_empty(), "{state:?}: {segment:?}");
                    assert!(!segment.label.starts_with(' '), "{state:?}: {segment:?}");
                }
            }
        }
    }

    #[test]
    fn segments_split_key_from_label() {
        let bindings = KeyBindings::default();
        let first = |state, waiting| bindings.summary_segments(state, waiting);
        let browse = first(SummaryState::Browse, true);
        assert_eq!(
            (browse[0].key.as_str(), browse[0].label.as_str()),
            ("?", "Help")
        );
        assert_eq!(browse[1].key, "w");
        let confirm = first(SummaryState::ConfirmStop, false);
        assert_eq!(confirm[1].key, "any other key");
        assert_eq!(confirm[1].label, "Cancel");
        let capture = first(SummaryState::KeyBindingsCapture, false);
        assert_eq!(capture[0].key, "");
        assert_eq!(capture[0].label, "Press the new key");
        let diagnostics = first(SummaryState::Diagnostics, false);
        assert_eq!(diagnostics[1].key, "PgUp PgDn");
        assert_eq!(diagnostics[1].label, "Page");
    }
}
