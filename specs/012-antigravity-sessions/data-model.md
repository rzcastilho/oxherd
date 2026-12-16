# Data Model: Run Antigravity Sessions

**Feature**: `012-antigravity-sessions` | **Research**: [research.md](./research.md)

This feature adds no new entity. It extends five existing ones: the tool, the adapter contract,
the status tracker's observation, the pending-prompt delivery rule, and the saved-state format.
Everything not listed here is unchanged from features 003 to 011.

## 1. Tool (`ToolId`, `src/sessions/mod.rs`)

| Field | Claude Code | Antigravity (NEW) |
|---|---|---|
| variant | `ToolId::ClaudeCode` | `ToolId::Antigravity` |
| stored id (`as_str`) | `"claude"` | `"antigravity"` |
| display name | `Claude Code` | `Antigravity` |
| command (adapter) | `claude` | `antigravity` |
| adapter | `&ClaudeCode` | `&Antigravity` |

Rules:

- `ToolId::parse` accepts exactly `"claude"` and `"antigravity"`. Any other id gives `None`.
- For every session tool, `id() == command()`. The form maps a `ToolPresence` to a `ToolId`
  through the command, and the shared contract suite asserts this rule (research AG-09 item 6).
- A session's tool is fixed at creation and never changes.
- `ToolId` and `src/adapters/` are the only production places that name a tool
  (`tests/architecture.rs::adapters_named_only_where_allowed`).

## 2. Tool lists (`src/adapters/mod.rs`)

| Constant | Before | After |
|---|---|---|
| `SUPPORTED_TOOLS` | `[ClaudeCode, Antigravity]` | unchanged |
| `SESSION_TOOLS` | `[ClaudeCode]` | `SUPPORTED_TOOLS`, that is `[ClaudeCode, Antigravity]` |

`ToolLookup` gains `display_names() -> Vec<&'static str>`, in the same order as `commands()`.

## 3. Adapter contract (`AgentTool`)

New items, with full rules in [contracts/tool-adapter.md](./contracts/tool-adapter.md):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// `is_ready` can answer `true`: a Starting session leaves Starting through readiness.
    pub readiness: bool,
    /// `classify` can answer `Detected(Idle)`: a held prompt is delivered at Idle.
    pub idle: bool,
}

trait AgentTool {
    // … id, display_name, command, classify, is_selection_dialog (unchanged)
    fn capabilities(&self) -> Capabilities;
    fn is_ready(&self, screen: &ScreenText) -> bool;
}
```

| Adapter | `capabilities` | `classify` | `is_ready` | `is_selection_dialog` |
|---|---|---|---|---|
| `ClaudeCode` | `{ readiness: false, idle: true }` | unchanged (005) | always `false` | unchanged (007) |
| `Antigravity` | `{ readiness: true, idle: false }` | always `None` | the ready cue (contracts §3) | always `false` |
| `FakeDetection::new(..)` | `{ readiness: false, idle: true }` | scripted (unchanged) | `false` (its `ready` list is empty) | scripted (unchanged) |
| `FakeDetection::WITHOUT_DETECTION` | `{ false, false }` | `None` | `false` | `false` |
| `FakeDetection::ready_on(rows)` (NEW) | `{ readiness: true, idle: false }` | `None` | `true` iff the first row is in `rows` | `false` |
| `.with_capabilities(c)` (NEW builder) | `c` | unchanged | `c.readiness` and the first row is in its `ready` list | unchanged |

Validation: a tool without `idle` never answers `Detected(Idle)`, and a tool without `readiness`
never answers `is_ready == true`. The shared suite enforces both (`tests/adapter_contract.rs`).

## 4. Status tracker (`src/status/mod.rs`)

### `Observed` (one observation)

| Variant | Produced when (`App::observe`) |
|---|---|
| `Detected(s)` | `classify` = `Some(Detected(s))` (unchanged) |
| `Undecidable` | `classify` = `Some(Undecidable)` (unchanged) |
| `Ready` (NEW) | `classify` = `None`, `capabilities().readiness`, and `is_ready(screen)` |
| `NotReady` (NEW) | `classify` = `None`, `capabilities().readiness`, and `!is_ready(screen)` |
| `NoDetection` | `classify` = `None` and no readiness capability (unchanged) |

### `Observation` (per live session, in memory only)

| Field | Change |
|---|---|
| `ready: bool` | NEW. The `is_ready` answer for the screen with hash `hash`. It is recomputed only when the hash changes and is `false` while there is no screen. It is never saved. |

### Per-observation transition (`target`, `step`)

| Displayed | Observed | Target shown | Held for `HOLD` (2)? | Time in status |
|---|---|---|---|---|
| Exited | any | Exited | — | unchanged |
| Starting | `Ready` | Working, `?` | **yes** | starts at the first `Ready` of the run |
| Starting | `NotReady` | Starting (pending cleared) | — | unchanged |
| Working, Waiting, Idle | `Ready` / `NotReady` | Working, `?` | **no** (at once) | starts at this observation when the status changes; only the marker otherwise |
| any | `NoDetection` | Working, `?` | no (unchanged, 005) | unchanged rule |
| any | `Detected(_)` / `Undecidable` | unchanged (005) | unchanged | unchanged |

State walk for an Antigravity session:

```text
          created
             │
             ▼
        ┌──────────┐  NotReady (any count)            ┌──────────────┐
        │ Starting │◄─────────────────────┐            │  Working  ?  │
        │          │──Ready, Ready (HOLD)─┼───────────►│              │
        └────┬─────┘  Ready, NotReady ────┘ (restart)  └──────┬───────┘
             │                                                │ Ready / NotReady: stays
             │ liveness: Ended                                │ liveness: Ended
             ▼                                                ▼
        ┌──────────────────────────── Exited (terminal) ───────────────┐
        └──────────────────────────────────────────────────────────────┘
```

Starting shows `slow start` after 30 s (`status::elapsed`, unchanged). Nothing returns to
Starting.

## 5. Pending prompt delivery (`App::due_prompts`)

`delivery_status(c: Capabilities) -> SessionStatus` (NEW, `src/status/mod.rs`) returns `Idle` if
`c.idle`, otherwise `Working`.

A session is due in a tick only when **all** of these hold. Only the second condition changes from
007 `contracts/delivery.md` §1:

1. `pending_prompt` is `Some`.
2. The displayed status (after this tick's changes) `== delivery_status(adapter(tool).capabilities())`.
3. Liveness of this tick is `Alive` for its handle.
4. It is not being stopped and not pending delete.

| Tool | Delivered at |
|---|---|
| Claude Code (`idle`) | the first observation that displays Idle (unchanged) |
| Antigravity (no `idle`) | the first observation that displays Working, that is, after readiness held |
| `WITHOUT_DETECTION` fake | the first observation (Working `?` at once) |

Holding (a Quick prompt to a Starting session, or the form's initial prompt), the single-prompt
rule, discarding on Exited, Stop, or Delete, and the save → send → restore order are unchanged.
See [contracts/delivery.md](./contracts/delivery.md).

## 6. Saved state (`state.json`, `src/store/mod.rs`)

| Item | Before | After |
|---|---|---|
| `CURRENT_VERSION` | 7 | **8** |
| Valid `sessions[i].tool` in a version 1 to 7 file | `claude` | `claude` (unchanged) |
| Valid `sessions[i].tool` in a version-8 file | — | `claude`, `antigravity` |
| Any other tool id | damaged: `sessions[i]: "tool" "<id>" is not a supported tool` | unchanged |
| File version > 8 | — | `Newer`: left untouched, launch fails (existing rule) |
| Written version | 7 | 8 |

No other field changes. A version 1 to 7 file loads with no loss and is not rewritten until the
first change. Saved state never holds credentials, environment values, or agent output. Prompt
text appears only in `pending_prompt` until delivery (unchanged). Details:
[contracts/state-store.md](./contracts/state-store.md).

## 7. Session form (`src/ui/form.rs`)

No structural change.

- `tools` lists the installed session tools in the order Claude Code, then Antigravity.
- `tool = 0` at open, so the first offered tool is selected.
- Left and Right cycle the tools while the tool field has focus. With one tool they change
  nothing.
- With no installed tool, `n` is refused with M-S-NO-TOOL and the form never opens. On confirm,
  the lookup runs again. See [contracts/main-screen.md](./contracts/main-screen.md).
