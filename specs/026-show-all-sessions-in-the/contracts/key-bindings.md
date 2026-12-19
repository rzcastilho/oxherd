# Contract: Key Bindings, Bindings Screen, Help Overlay

## 1. Actions

| Row (screen and help) | Stored id | Default | Group |
|-----------------------|-----------|---------|-------|
| `Detach` | `detach` | `Ctrl+]` | Attached session |
| `Next session` | `next_session` | `Alt+.` | Attached session |
| `Previous session` | `previous_session` | `Alt+,` | Attached session |

In the bindings screen, the rows come in the order `… Detach, Next session, Previous session, Reset`.

## 2. Validation (`KeyBindings::validate`, used on load and on every change)

| Rule | Applies to | Load error text |
|------|-----------|-----------------|
| No key on two main-list actions | main-list actions | unchanged |
| Exactly one key, and `is_host_capable()` | Detach, Next session, Previous session | `settings.key_bindings.<id> "<key>" cannot be <Row>` |
| No key on two host actions | the three host actions | `settings.key_bindings: "<key>" is on both "<Row A>" and "<Row B>"` |
| No reserved key (Ctrl+C, Esc) | all actions | unchanged |

A host key equal to a main-list key is valid (C-22). `holder_of` keeps returning only main-list actions.

`is_host_capable` is today's `is_detach_capable`, renamed. It accepts:
- F1–F12 with any modifiers;
- Ctrl+ a lowercase letter, except `h`, `i` and `m` (and `c` only together with Alt);
- Ctrl+ one of `\ ] ^ _ Space`;
- Alt+ `Space`, or Alt+ any ASCII graphic character except `[` and `O`.

## 3. Bindings screen refusals (`bindings_screen::captured`)

These run after the existing Esc check and Ctrl+C check.

| Case | Message |
|------|---------|
| Host action, key not host-capable | `<key> is a key the agent needs, so it cannot be <Row>. Choose a Ctrl or Alt combination or a function key F1–F12. Nothing changed; <Row> keeps <old>.` |
| Host action, key held by another host action | `<key> is used by <Holder>. Nothing changed; <Row> keeps <old>. Choose another key, or give <Holder> a different key first.` |
| Host action, key held by a main-list action | accepted (C-22) |
| Main-list action, key held by a host action | accepted (unchanged rule) |

- A refusal returns `SettingsKey::Nothing` and leaves the saved state unchanged (FR-016, SC-007).
- An accepted change is saved at once. It takes effect at the next create or attach of any session, and no session restarts (FR-014).

## 4. Help overlay

The "Attached session" group lists, in order:

```text
<detach>    Detach            Leave the attached session and return to the list
<next>      Next session      Go to the next session without detaching
<previous>  Previous session  Go to the previous session without detaching
```

The column widths are unchanged: `Jump to next Waiting` stays the widest name.

## 5. Key dispatch while attached

All three keys are handled by tmux only (see [host-chain.md](./host-chain.md)). In the manager's own screens (main list, final-output view, settings, help), the three host actions do nothing:
- `action_for` never returns a host action;
- the final-output view still leaves only on the Detach key, as today (FR-011).
