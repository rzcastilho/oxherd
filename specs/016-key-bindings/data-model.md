# Data Model: Remappable Key Bindings

**Feature**: `specs/016-key-bindings/spec.md` | **Date**: 2026-12-16

Decision ids (`KB-xx`) refer to [research.md](./research.md). Exact texts and tables are in
[contracts/](./contracts/).

## Key (`src/ui/keys.rs`, the existing `KeyChord` renamed in place)

One key as the user would name it, after normalization (KB-03).

| Field | Type | Rules |
|---|---|---|
| `code` | `KeyCode` | One of: `Char(c)` (any printable character other than space), `Enter`, `Tab`, `Char(' ')` written `Space`, `Backspace`, `Delete` written `Del`, `Esc`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown`, `Insert`, `F(1..=12)`. |
| `modifiers` | `KeyModifiers` | Subset of `CONTROL \| ALT \| SHIFT`. `SHIFT` never with a `Char` (Space included). With `CONTROL` and a letter, the letter is lower-case. |

Operations:

- `Key::from_event(&KeyEvent) -> Option<Key>`: the normalization of KB-03; `None` for releases,
  repeats, modifier keys alone, keys outside the vocabulary, and Super/Hyper/Meta.
- `Key::describe(&self) -> String`: the on-screen and saved text (KB-04;
  [contracts/key-identity.md](./contracts/key-identity.md) §2).
- `Key::parse(&str) -> Option<Key>`: the inverse; only canonical texts.
- `Key::is_detach_capable(&self) -> bool`: membership in the Detach set (KB-11).
- `Key::CTRL_C`, `Key::ESC`: the two reserved keys of the capture.

Invariant: `Key::parse(&k.describe()) == Some(k)` for every normalized `k`, and
`Key::from_event` of a press built from `k` returns `Some(k)`.

## Action (`src/ui/keys.rs`, extended)

The fifteen bindable actions, in row order (FR-001):

| # | Variant | `row_name()` | `stored_id()` | `label()` (hint line) | Main list | Default keys (FR-009) |
|---|---|---|---|---|---|---|
| 0 | `SelectUp` | Move up | `move_up` | Select | yes | `Up`, `k` |
| 1 | `SelectDown` | Move down | `move_down` | Select | yes | `Down`, `j` |
| 2 | `Fold` | Fold | `fold` | Fold | yes | `f` |
| 3 | `AddProject` | Add project | `add_project` | Add project | yes | `a` |
| 4 | `Rename` | Rename | `rename` | Rename | yes | `r` |
| 5 | `NewSession` | New session | `new_session` | New session | yes | `n` |
| 6 | `QuickPrompt` | Quick prompt | `quick_prompt` | Quick prompt | yes | `p` |
| 7 | `Attach` | Attach | `attach` | Attach | yes | `Enter` |
| 8 | `NextWaiting` | Jump to next Waiting | `next_waiting` | Next waiting | yes | `w` |
| 9 | `Stop` | Stop | `stop` | Stop | yes | `S` |
| 10 | `Remove` | Delete | `delete` | Remove (project rows) / Delete (session rows) | yes | `X` |
| 11 | `Settings` | Settings | `settings` | Settings | yes | `s` |
| 12 | `Help` *(new)* | Help | `help` | — (never shown, A-5) | yes | `?` |
| 13 | `Quit` | Quit | `quit` | Quit | yes | `q` |
| 14 | `Detach` *(new)* | Detach | `detach` | Detach (host status line), Back (final output) | no | `Ctrl+]` |

`Action::ALL: [Action; 15]` holds this order; `Action::index()` is the position.

## Keys (`src/ui/keys.rs`, new)

The keys of one action.

| Field | Type | Rules |
|---|---|---|
| `first` | `Key` | Always present (FR-007: no action is ever unbound). Written first; used by the hint line and messages. |
| `second` | `Option<Key>` | `Some` only in the defaults of Move up and Move down, or in a saved file that holds two; never set by a remap (FR-002). Never equal to `first`. |

`Keys::describe()` joins the texts with ` / ` (for example `Up / k`).

## KeyBindings — the binding set (`src/ui/keys.rs`, replaced)

| Field | Type | Rules |
|---|---|---|
| `keys` | `[Keys; 15]` | Indexed by `Action::index()`. `Copy`. |

Invariants (checked by `KeyBindings::validate`, used by the store and by tests):

1. No key appears twice among the keys of the 14 main-list actions (FR-003).
2. The Detach key (`keys[14].first`, no `second`) is in the Detach set (FR-004, KB-11).
3. No key is `Ctrl+c` or `Esc` (FR-005).
4. Every action has a `first` key (FR-007) — guaranteed by the type.

Operations:

- `Default`: the FR-009 table above; identical on Linux and macOS (no `cfg`).
- `keys_of(Action) -> Keys`, `first_key(Action) -> Key`, `detach() -> Key`.
- `action_for(&KeyEvent) -> Option<Action>`: normalizes, then finds the main-list action holding
  that key; Detach is never returned (KB-03).
- `holder_of(Key) -> Option<Action>`: the main-list action holding a key (conflict check).
- `with(Action, Key) -> KeyBindings`: a copy where the action holds exactly that key.
- `summary_for(SummaryState, any_waiting) -> String`: the hint line (KB-12; [contracts/main-screen-keys.md](./contracts/main-screen-keys.md)).
- `select_label() -> String`: `↑↓` or `<up>/<down>` (KB-12).
- `to_stored() -> BTreeMap<String, Vec<String>>` and `from_stored(&BTreeMap<…>) -> Result<Self,
  String>` (the error is the `Damaged` reason; KB-14).

## Settings (`src/settings.rs`, changed)

Gains one field; stays `Copy`, `PartialEq`, `Eq`.

| Field | Type | Default |
|---|---|---|
| `key_bindings` *(new)* | `KeyBindings` | `KeyBindings::default()` |

## StoredSettings (`src/store/mod.rs`, changed)

| Field | Type | Rules |
|---|---|---|
| `key_bindings` *(new)* | `BTreeMap<String, Vec<String>>` | Required in version 11. Keys are `stored_id`s; values are 1 or 2 canonical key texts. Validation in `SavedState::validate` (KB-14; [contracts/state-store.md](./contracts/state-store.md)). |

`CURRENT_VERSION`: 10 → 11.

## SettingsItem (`src/ui/settings_screen.rs`, changed)

`SettingsItem::KeyBindings` is added last: `ALL` has 7 items. `label()` = `Key bindings`;
`saved_name()` = `key bindings`; `value_text` = empty string.

## SettingsView (`src/ui/settings_screen.rs`, changed)

| Field | Type | Rules |
|---|---|---|
| `bindings` *(new)* | `Option<BindingsView>` | `Some` while the section is open; then every key goes to it. Opening it requires `selected == KeyBindings`; closing keeps that selection. |

`SettingsKey` gains no variant: a binding change is `SettingsKey::Change(next_settings)` like
every other item; the caller tells key-binding saves apart by `view.selected == KeyBindings`.

## BindingsView (`src/ui/bindings_screen.rs`, new)

| Field | Type | Rules |
|---|---|---|
| `selected` | `BindingsRow` | Starts at `Action(SelectUp)`; moves with Up/Down, stopping at the first and last row. |
| `capture` | `Option<Capture>` | `Some` only on an action row. |
| `message` | `Option<String>` | The last refusal or timeout; cleared by the next key press (any key, before it acts). |

`BindingsRow`: `Action(Action)` for the 15 action rows, then `Reset`. `BindingsRow::ALL` has 16
entries.

Operations (pure; the caller supplies `now` and the current `Settings`):

- `key(&mut self, &KeyEvent, now: Duration, &Settings) -> SettingsKey`: one press
  ([contracts/key-bindings-screen.md](./contracts/key-bindings-screen.md) §3–§4).
- `expire(&mut self, now: Duration, &Settings)`: ends a capture whose deadline has passed with
  M-KB-TIMEOUT.
- `deadline() -> Option<Duration>`: for `App::next_wake`.

## Capture (`src/ui/bindings_screen.rs`, new; memory only)

| Field | Type | Rules |
|---|---|---|
| `action` | `Action` | The row the capture was started on. |
| `deadline` | `Duration` | `timer.now()` at start + `CAPTURE_LIMIT` (5 s). Unchanged by ignored events. |

State transitions:

```text
             Enter/Space on action row
   Idle ─────────────────────────────────► Capturing(action, deadline)
    ▲                                            │
    │  Esc (no message)                          │
    │  Ctrl+C          → M-KB-RESERVED           │
    │  Detach-refused  → M-KB-DETACH             │
    │  own key         (no change, no message)   │
    │  conflict        → M-KB-CONFLICT           │
    │  free key        → Change(settings)        │
    │  now ≥ deadline  → M-KB-TIMEOUT            │
    └────────────────────────────────────────────┘
   ignored (stays Capturing): unnamed key, modifier alone, release, repeat, mouse, paste, resize
```

## App (`src/ui/mod.rs`, changed)

- `bindings` field removed; readers use `settings.key_bindings` (KB-05).
- `next_wake(now)`: also the time left to an open capture's deadline (KB-07).
- `tick(now, …)`: expires a capture first (KB-07).
- `handle_key`: `Ctrl+C` in `Mode::Settings` goes to the view (it is reserved only during a
  capture, KB-08); `Mode::FinalOutput` matches Detach and Delete through the binding set (KB-13).
- `handle_settings_key`: a failed save with `selected == KeyBindings` pushes M-KB-SAVE.

## Session host (`src/session_host/`, changed)

- `CreateRequest.detach: Key` *(new)*.
- `SessionGateway::attach(&self, handle, hint, detach: Key)`.
- `config::host_config(detach: Key) -> Vec<String>` replaces `HOST_CONFIG`;
  `config::tmux_key_name(Key) -> Option<String>`; `config::hint_text(session, project, detach:
  Key)`. See [contracts/session-host-detach.md](./contracts/session-host-detach.md).
