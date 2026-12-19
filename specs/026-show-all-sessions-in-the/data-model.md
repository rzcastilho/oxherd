# Data Model: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

Phase 1 of [plan.md](./plan.md). Only the saved key bindings are persisted. All other entities are derived at runtime.

## HostKeys (`src/ui/keys.rs`)

The three keys that the session host takes from the agent while the developer is attached.

| Field | Type | Rule |
|-------|------|------|
| `detach` | `Key` | `is_host_capable()`; default `Ctrl+]` |
| `next` | `Key` | `is_host_capable()`; default `Alt+.` |
| `previous` | `Key` | `is_host_capable()`; default `Alt+,` |

- The three keys are pairwise different (FR-016).
- Each key may equal a main-list key (C-22).
- Built by `KeyBindings::host_keys()`.
- Carried by `CreateRequest` and `SessionGateway::attach` in place of `detach: Key`.
- Recorded by `ScriptedHost` for every create and every attach (FR-019).

## Action additions (`src/ui/keys.rs`)

| Variant | `row_name()` | `stored_id()` | Default | `is_host()` |
|---------|--------------|---------------|---------|-------------|
| `Detach` (unchanged) | `Detach` | `detach` | `Ctrl+]` | true |
| `NextSession` (new, index 16) | `Next session` | `next_session` | `Alt+.` | true |
| `PreviousSession` (new, index 17) | `Previous session` | `previous_session` | `Alt+,` | true |

- `Action::ALL` grows from 16 to 18.
- `is_main_list() == !is_host()`.
- Rows appear right after Detach in the bindings screen and in the help group "Attached session".

## Attachment (`src/ui/mod.rs`)

```text
enum Attachment { Session(SessionId), Main, Unassigned(Handle) }
```

- `App.attached: Option<Attachment>` is `Some` from the start of an attach until the client exits, and `None` otherwise.
- `handle()` resolves to the host handle (`Handle::main()` for Main).
- State transitions:
  - `None` → `Some(a)` on `perform` start (Enter or double-click in the main list).
  - `Some(a)` → `Some(b)` when `attached_client` reports a different session `b` (a switch). On this transition:
    - `bell.attach_started(b)` is called;
    - `main_attached` is set to `b == Main`;
    - the bars are refreshed.
  - `Some(b)` → `None` on client exit. On this transition:
    - `after_attach*` runs for `b`;
    - `bell.detached(b, now + detach_quiet)` is called;
    - the selection moves to `b` (or to its project header if folded, P-A4).
- A handle that the manager does not know (a new host session not yet listed) leaves `attached` unchanged until the next poll lists it as Unassigned.

## BarList (derived, `src/ui/session_bar.rs`)

The ordered list of bar subjects. It is not stored.

| Field | Type |
|-------|------|
| `items` | `Vec<BarSubject>` |

`BarSubject { attachment: Attachment, name: String, project: String, status: SessionStatus }`:
- **Main**: name `Main`, project `oxherd`, status from `App.main`.
- **Session**: name from `Session.name`, project from the owning project name.
- **Unassigned**: name from `display_host_name(handle)`, project `Unassigned`.

Order: Main (if `App.main` is `Some`), then `App::list_order()` (project order, folding ignored), then `unassigned.rows()` (FR-002).

## SwitchCycle (derived)

The subset of `BarList` that a switch may land on (C-16, FR-010). A subject is in the cycle when all of these hold:
- its status is not Exited (Main included);
- it is not in `App.stopping` or `App.unassigned_stops`;
- if it is Unassigned, its status is Working.

Neighbours:
- `next(attached)`: the first cycle member after the attached subject's position in `BarList`, wrapping to the start.
- `previous(attached)`: the same search before it, wrapping to the end.

If no member other than the attached subject exists, both are `None`. The key is then bound to the no-op.

## BarEntry (derived)

| Field | Type | Rule |
|-------|------|------|
| `text` | `String` | `<glyph> <name> <Status>`; plus ` · <project>` when the name appears more than once in `BarList` (FR-003) |
| `status` | `SessionStatus` | selects the theme role |
| `attached` | `bool` | pill at Rgb and Indexed256, `[text]` at Mono |

Glyphs: `◌` Starting (static, P-A3), `●` Working, `◆` Waiting, `◇` Idle, `○` Exited.

## SessionBar (derived, passed to the gateway)

What the manager asks the host to hold for one session.

| Field | Type | Rule |
|-------|------|------|
| `handle` | `Handle` | a cycle member, or the attached session |
| `keys` | `HostKeys` | for the hint text |
| `left` | `Option<usize>` | hidden count on the left, `None` for 0 |
| `entries` | `Vec<BarEntry>` | the visible run, holding the attached entry |
| `right` | `Option<usize>` | hidden count on the right, `None` for 0 |
| `next` | `Option<Handle>` | switch target, `None` gives the no-op |
| `previous` | `Option<Handle>` | switch target, `None` gives the no-op |

- A `left` or `right` count is never `Some(0)`.
- The sum of `left`, `entries.len()` and `right` is the length of `BarList` (SC-001).
- An entry may be cut and end in `…` only when it is the single visible entry.

## ClientView (`src/session_host/mod.rs`)

| Field | Type | Source |
|-------|------|--------|
| `session` | `Handle` | `#{client_session}` |
| `width` | `u16` | `#{client_width}` |

Returned by `attached_client(pid)`, for the client whose `#{client_pid}` equals the spawned foreground client's pid.

## BarFingerprint (manager memo)

`(Vec<SessionBar>, HostKeys, width, Theme, ColorDepth)`, as last written. `set_bars` is called only when the new value differs (FR-008). It is reset at every attach start, because the attach chain writes a fresh set.

## Saved state v17 (`src/store/mod.rs`)

`settings.key_bindings` gains two entries:

```json
"next_session": ["Alt+."],
"previous_session": ["Alt+,"]
```

- `CURRENT_VERSION` is 17.
- A v16 or older file is migrated in memory by `insert_switch_keys` ([contracts/state-format.md](./contracts/state-format.md)).
- A v18 or newer file fails the launch and is left unchanged.
