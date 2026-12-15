# Contract: Session Host (tmux) Changes

**Feature**: 008 | **Module**: `src/session_host/` only (constitution III: no other module names
tmux) | **Research**: R-01 to R-04

## 1. Host configuration: keep an empty host alive

`HOST_CONFIG` (`src/session_host/config.rs`) gains one server option. It goes after the
`remain-on-exit` line, and the chain's other entries keep their order:

```text
"set-option", "-s", "exit-empty", "off", ";",
```

- It is applied wherever `HOST_CONFIG` is applied today: the creation chain and the attach chain.
- Effect: the private server stays up after its last session ends or is removed. It disappears
  only when it is ended from outside.
- Tests:
  - the config unit test asserts the entry;
  - the exact-argv create test (`src/session_host/mod.rs`) includes it;
  - real tmux: after the last session's process exits, `tmux -L <socket> list-sessions` still
    succeeds.

## 2. Listing format and parsing

```text
LIST_FORMAT = "#{session_name}\t#{pane_pid}\t#{pane_dead}\t#{window_activity}"
argv        = tmux -L <socket> list-panes -a -F <LIST_FORMAT>     (unchanged otherwise)
```

`parse_panes` reads each non-empty line from the right:
`rsplitn(4, '\t')` gives activity, dead, pid, name.

| Field | Rule | On violation |
|---|---|---|
| name | non-empty; may contain any character, including a tab | whole listing `Unknown` (as today) |
| pid | `u32` | whole listing `Unknown` (as today) |
| dead | `0` or `1` | whole listing `Unknown` (as today) |
| activity | `u64` epoch seconds | `activity = None`; listing still valid |

A line with fewer than 4 fields makes the whole listing `Unknown`, with stdout copied verbatim, as
today.

## 3. Interpreting the answer

`interpret(result, timeout) -> Liveness`, in order:

| tmux result | Liveness |
|---|---|
| spawn error / timeout | `Unknown(HostFailure { what: "list the running agents", .. })` (unchanged) |
| non-zero exit, stderr starts with `no server running on ` or `error connecting to ` | `NoServer` (unchanged) |
| **non-zero exit, stderr starts with `no current target`** | **`Listing(empty)`** (new, R-02: server up, no session) |
| any other non-zero exit | `Unknown` with stderr, else stdout, else exit status (unchanged) |
| exit 0 | `Listing(parsed)` (unchanged) |

## 4. Handles for listed names

```rust
impl Handle {
    pub fn of(id: SessionId) -> Self;      // unchanged: "oxherd-<id>"
    pub fn listed(name: &str) -> Self;     // new: the exact name the host listed
}
```

- `remove`, `attach`, and `Liveness::state_of` work unchanged on a listed handle. They target
  `=<name>` for sessions and `=<name>:` for panes and options, as today.
- `attach` applies the same `HOST_CONFIG` chain and sets `@oxherd_hint` on the target session. That
  is the only option written to an Unassigned session, and only when the user attaches.
- No new `SessionGateway` method. `ScriptedHost` needs no new call kind.
  `fake::listing(&[(id, pid, dead)])` keeps its shape. A new
  `fake::listing_named(&[(&str, u32, bool, Option<u64>)])` scripts arbitrary names and activity
  times.

## 5. What discovery never does (FR-011)

Discovering or showing an Unassigned session issues **no** host call beyond the per-tick
`list-panes -a` that already runs. In particular:

- no `capture-pane`: Unassigned handles are never passed to `screens()`;
- no `send-keys` or `paste-buffer`;
- no `resize-window`;
- no `set-option` on that session.

Unit test: a tick with one running Unassigned session and no live record records exactly
`[HostCall::Liveness]`.

## 6. Architecture rule

`tests/architecture.rs` is unchanged: tmux is named only under `src/session_host/`, and process
spawning only in `src/process.rs`. `src/sessions/unassigned.rs` uses `Liveness`, `PaneInfo`, and
`Handle` values. It runs nothing.
