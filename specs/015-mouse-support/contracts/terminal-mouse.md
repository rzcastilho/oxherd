# Contract: Terminal Mouse Reporting

**Feature**: `015-mouse-support`. Covers FR-010, FR-011, FR-012, SC-003, SC-005, US3-9, US5.
Research: MS-01 to MS-04, MS-11.

## 1. Bytes

| Step | Bytes written to standard output, then flushed |
|---|---|
| `enable_mouse_reports` | `\x1b[?1000h\x1b[?1006h` |
| `disable_mouse_reports` | `\x1b[?1006l\x1b[?1000l` |

No other mouse mode is ever set (`?1002`, `?1003`, `?1005`, `?1015` are never written). These
byte strings appear only in `src/ui/terminal.rs`. The new rule
`tests/architecture.rs::mouse_sequences_written_only_in_ui_terminal` enforces this.

## 2. Interfaces

```rust
pub trait TerminalControl: Send + Sync {
    // … eight existing steps …
    fn enable_mouse_reports(&self) -> io::Result<()>;
    fn disable_mouse_reports(&self) -> io::Result<()>;
}

pub trait Screen {
    fn suspend(&self) -> io::Result<()>;
    fn resume(&self) -> io::Result<()>;
    /// Asks the terminal for mouse reports, or stops asking. Writes only on a change; never fails.
    fn set_mouse_reports(&self, on: bool);
}
```

- `NoScreen::set_mouse_reports` does nothing.
- `RecordingScreen` (`src/ui/testing.rs`) records `"mouse on"` and `"mouse off"` in its existing
  call log, next to `"suspend"` and `"resume"`. It records every call, including no-change calls,
  so tests can count draws.

## 3. `TerminalSession` rules

| Call | Mouse flag before | Effect |
|---|---|---|
| `open` | — | flag = off; nothing written for the mouse |
| `set_mouse_reports(true)` | off, active, not suspended | `enable_mouse_reports` (error ignored); flag = on |
| `set_mouse_reports(false)` | on, active, not suspended | `disable_mouse_reports` (error ignored); flag = off |
| `set_mouse_reports(x)` | already `x`, or suspended, or restored | nothing |
| `suspend` | on | `disable_mouse_reports` first (error ignored), flag = off, then the existing steps |
| `suspend` | off | the existing steps only |
| `resume` | off | the existing steps only; never asks for mouse reports |
| `restore` (drop, panic hook) | on | `disable_mouse_reports` first (error ignored), then the existing steps |

Recorded orders (recorder labels):

- `suspend` with mouse on: `mouse off`, `paste off`, `alt off`, `cursor show`.
- `restore` with mouse on: `mouse off`, `paste off`, `alt off`, `raw off`, `cursor show`.
- `restore` after `suspend`: `raw off` only (unchanged).

## 4. Run loop rules (`run_with_screen`)

- Before every `terminal.draw`, call `screen.set_mouse_reports(app.wants_mouse())`.
- `App::wants_mouse()` = `settings.mouse_enabled && !matches!(mode, Mode::Settings(_) | Mode::FinalOutput(_))`.
- `perform` and `perform_unassigned` are unchanged. `screen.suspend()` already releases the
  mouse. While `wait_for_client` runs, no draw happens, so no request is made and no event is
  read (FR-010).
- After `resume`, the next loop iteration asks again only if `wants_mouse()` is true (FR-011).
- Quit returns from the loop. `run_main_screen` drops the `TerminalSession`, which restores and
  releases the mouse (FR-011, US5-3).

## 5. Guarantees

- T1 (SC-003): with `mouse_enabled = false`, no `"mouse on"` with `on = true` is recorded during
  the run, and `enable_mouse_reports` is never called.
- T2 (SC-003): in either setting, every `"suspend"` is preceded by mouse-off state. Either the
  flag was already off, or `suspend` wrote `disable_mouse_reports` first.
- T3 (FR-011): turning the setting on in Settings and closing Settings asks for reports at the
  next draw, without restart. Turning it off releases them at the next draw, which happens right
  after the key that changed it.
- T4 (FR-012, SC-005): a `TerminalControl` whose mouse steps fail changes nothing visible. No
  notice, no error from the loop, and Settings shows the saved value.
- T5 (FR-010): the session host's tmux configuration keeps `mouse off`. The existing assertion in
  `src/session_host/config.rs` stays unchanged.

## 6. Tests

| Test | Where |
|---|---|
| Recorder: on/off writes once per change; no-op when unchanged; no-op while suspended or restored | `src/ui/terminal.rs` unit |
| Recorder: `suspend` with mouse on releases first; `resume` does not re-request; `restore` with mouse on releases first; failing mouse steps still restore everything else | `src/ui/terminal.rs` unit |
| `CrosstermControl` bytes: the writer helper emits exactly the §1 bytes (tested on a `Vec<u8>` writer, like `ring_on`) | `src/ui/terminal.rs` unit |
| Loop with `RecordingScreen`: mouse on → `mouse on` before first draw; Settings open → `mouse off`; FinalOutput → `mouse off`; back to Browse → `mouse on` | `src/ui/mod.rs` unit |
| Loop: attach with mouse on and with mouse off → log shows mouse off at `suspend`, and after `resume` `mouse on` only when the setting is on (US3-9, US5-2) | `src/ui/mod.rs` unit with scripted host |
| Loop: mouse off for a whole run → never `mouse on` with true (T1) | `src/ui/mod.rs` unit |
| E2E, outer pane flags: list with mouse on → `#{mouse_standard_flag}` = 1, `#{mouse_sgr_flag}` = 1, `#{mouse_any_flag}` = 0; mouse off → all 0; after `q` → all 0 (US3-3, US5-3) | `tests/tui_e2e.rs` (real binary in a throwaway outer tmux pane, MS-15) |
| E2E click: SGR press bytes sent with `send-keys -l` select the row under them; a pair attaches; wheel bytes scroll (US1, US2) | `tests/tui_e2e.rs` |
| E2E attached: a fake agent that asks for `?1000h ?1006h` and logs its input. The outer pane's mouse flags follow the agent. Sent SGR press bytes reach the agent's log. After detach, the manager's selection is unchanged (US5-1, US5-2) | `tests/tui_e2e.rs` |
| Architecture rule for the byte strings | `tests/architecture.rs` |
