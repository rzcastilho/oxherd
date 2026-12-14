# Contract: Session host — screen capture

Covers: FR-007, FR-009 (failed observation), FR-023 (bounded calls), edge cases "Status
observation fails", "Agent prints a very large amount of output". Research: L-01, L-02.

Delta over [003 session-host contract](../../003-sessions/contracts/session-host.md). `liveness`,
`create`, `remove`, `attach` are unchanged. Only `src/session_host/` names tmux (architecture
test unchanged).

## New gateway method

```rust
pub trait SessionGateway: Debug {
    // … 003 methods unchanged …
    /// The visible screen of each handle, in one host call. Never fails: failures are
    /// `Screens::Failed`. An empty `handles` returns `Captured(empty)` without running tmux.
    fn screens(&self, handles: &[Handle]) -> Screens;
}
```

## Production argv (`TmuxGateway`)

`tmux -L oxherd` followed by, for each handle `h` in order, joined with the argument `;`:

```text
display-message -p -t =<h>: #{session_name} #{pane_height}
;
capture-pane -p -t =<h>:
```

Example for handles `oxherd-1`, `oxherd-3`:

```text
tmux -L oxherd display-message -p -t =oxherd-1: '#{session_name} #{pane_height}' ; capture-pane -p -t =oxherd-1: ; display-message -p -t =oxherd-3: '#{session_name} #{pane_height}' ; capture-pane -p -t =oxherd-3:
```

Same injected environment and timeout as `liveness` (003). No `-e`, `-S`, `-E`, `-J`, `-N`.

## Answer parsing

Exit 0: read frames in request order. Each frame is one header line `<name> <height>` where
`<name>` equals the requested handle and `<height>` is an unsigned integer, followed by exactly
`<height>` lines. Each row is sanitized and capped (`MAX_ROWS = 500` rows kept, extra rows
consumed and dropped; `MAX_COLUMNS = 1000` characters per row kept). Output after the last frame
⇒ `Failed`.

| Outcome | `Screens` |
|---|---|
| Exit 0 and every frame well formed | `Captured(map handle → ScreenText)` |
| Exit non-zero (e.g. `can't find session` when a pane ended between listing and capture) | `Failed { what: "read the agents' screens", detail: stderr (sanitized), else the exit status }` — **never stdout**, which can already hold captured agent screens (verified: tmux prints the frames before the failing command) |
| Spawn error | `Failed` with the OS error text |
| Timeout | `Failed` with `timed out after <n>s` |
| Malformed frame (wrong name, bad height, too few lines, trailing output) | `Failed` with detail `the session host answered in an unexpected format` |

`Failed` never carries agent text: the detail is tmux's own stderr or a fixed text. A failed capture
raises the `HostQuery` notice M-L-SCREENS ([main-screen.md](./main-screen.md) "Messages"), which
replaces any other `HostQuery` notice (003: at most one exists) and goes on the next non-Quit key
press, as 003's M-S-HOST-QUERY does.

## Fake (`src/session_host/fake.rs`)

`ScriptedHost` gains:

- `script_screens(answers: impl IntoIterator<Item = Screens>)` — answered in order, last repeated;
  default `Captured(empty)`;
- `set_screen(handle, rows: &[&str])` — convenience: replaces the repeated answer's entry;
- `HostCall::Screens(Vec<Handle>)` recorded per call.

Test of the bound (FR-023): with 1 and with 10 live sessions, one due tick records exactly
`[Liveness, Screens(..)]` — two calls in both cases.
