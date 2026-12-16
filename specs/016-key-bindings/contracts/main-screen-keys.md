# Contract: Main-screen keys and the texts that name them

**Feature**: 016 key bindings | **Modules**: `src/ui/keys.rs`, `src/ui/mod.rs`, `src/ui/render.rs`
| **Amends**: 014/015 `contracts/main-screen.md` "Key summary" | **Decisions**: KB-10, KB-12,
KB-13, KB-18

## 1. Dispatch on the main list (`Mode::Browse`)

- `action_for(press)` normalizes the press (key-identity §1) and returns the main-list action that
  holds the key, or `None`. Detach is never returned on the main list.
- Each action runs the same function as before: `SelectUp → select_previous`, `SelectDown →
  select_next`, `Fold → toggle_fold`, `AddProject → add-path input`, `Rename → open_rename`,
  `NewSession → open_new_session`, `QuickPrompt → open_quick_prompt`, `Attach → request_attach`,
  `NextWaiting → select_next_waiting`, `Stop → request_stop`, `Remove → request_delete_or_remove`,
  `Settings → open_settings`, `Quit → quit`, `Help → nothing`.
- A key that holds no action does nothing except dismiss the notices that go on the next key (as
  today).
- `Ctrl+C` force-quits before any lookup (unchanged).
- Forms, text inputs, confirmations, the Quick prompt, Settings, and the attached state never
  consult the bindings (FR-012). `y`, `n`, `p`, `k`, `d`, Enter, Tab, Space, Esc, `Ctrl+J` keep
  their fixed meanings there.

## 2. Final-output views (`Mode::FinalOutput`)

| Press | Lines / Empty view | "No longer available" view |
|---|---|---|
| the Detach key | back to the list | back to the list |
| plain Esc | nothing | back to the list |
| a Delete key (not the Detach key) | nothing | start the delete, as today |
| anything else | nothing | nothing |

Detach is checked first, so when Delete and Detach share a key that key leaves the view.

## 3. Hint line (`summary_for`)

`P(a)` = `<first key of a> <label of a>`; `SEL` = `↑↓ Select` while Move up is exactly `Up / k`
and Move down exactly `Down / j`, otherwise `<first of Move up>/<first of Move down> Select`;
`DEL` = `<first key of Delete> Delete`; `D` = the Detach key text.

| State | Summary |
|---|---|
| BrowseEmpty | `P(AddProject)  P(Settings)  P(Quit)` |
| Browse | `P(AddProject)  P(NewSession)  P(QuickPrompt)  SEL  P(Fold)  P(Rename)  P(Remove)  P(Settings)  P(Quit)` |
| BrowseRunning | `P(NewSession)  P(QuickPrompt)  P(Attach)  P(Stop)  DEL  SEL  P(Fold)  P(Settings)  P(Quit)` |
| BrowseExited | `P(NewSession)  P(Attach)  DEL  SEL  P(Fold)  P(Settings)  P(Quit)` |
| BrowseUnassigned | `P(Attach)  P(Stop)  DEL  SEL  P(Settings)  P(Quit)` |
| BrowseUnassignedExited | `P(Attach)  DEL  SEL  P(Settings)  P(Quit)` |
| the five browse states above, while any session is Waiting | `P(NextWaiting)  ` + the summary |
| FinalOutput | `D Back` |
| OutputGone | `DEL  D Back  Esc Back` |
| Settings (top level) | `↑↓ Select  Enter/Space Change  Esc Back` |
| Settings key-bindings section | `↑↓ Select  Enter/Space Change  Esc Back` |
| Settings key-bindings capture | `Press the new key  Esc Cancel` |
| every other state | unchanged fixed text |

`P(Remove)` keeps the label `Remove` on project rows. Help is never in a summary. With the default
bindings every summary is byte-identical to today's (the existing exact-text tests stay green,
SC-008).

New `SummaryState` variants: `KeyBindings` and `KeyBindingsCapture`.

## 4. Other texts that name a remappable key

Each text takes the key in force (`Key::describe` of the first key) instead of a literal:

| Id | Text (key placeholders in angle brackets) | Key |
|---|---|---|
| M-S-LIMIT | `… or raise the limit in Settings (press <Settings>).` | Settings |
| M-S-NO-TOOL | `… Install <names>, then press <New session> again.` | New session |
| M-S-EXITED | `"<name>" has exited; press <Attach> to view its last output, or <Delete> to delete it.` (already parameterized) | Attach, Delete |
| M-S-ENDED | `The agent in "<name>" ended. The session is now Exited; press <Delete> to delete it.` | Delete |
| M-S-SAVE-DELETE | `… then press <Delete> again.` | Delete |
| M-W-AUTO-REMAINS | `… The session is Exited; press <Delete> to delete it.` | Delete |
| Final output, empty | `"<name>": the agent ended without any output. Press <Detach> to go back.` | Detach |
| Final output, gone | `"<name>": final output no longer available. Press <Delete> to delete it, or <Detach> to go back.` | Delete, Detach |
| New-session hint in `render.rs` | already reads `key_for(NewSession)` | New session |
| Host status line | `<Detach> Detach  <session> · <project>` ([session-host-detach.md](./session-host-detach.md)) | Detach |

With the defaults every text is byte-identical to today's.

## 5. Guarantees

- G1: With default bindings, no behavior and no text of the main screen differs from before this
  feature (SC-008).
- G2: After any remap, no visible text names a key that no longer holds that action (SC-009).
- G3: A remapped action runs the same code path, with the same confirmations and messages, as the
  default key did (SC-005).
