# Implementation Plan: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

**Branch**: `feature/026-show-all-sessions-in-the` | **Date**: 2026-12-19 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/026-show-all-sessions-in-the/spec.md` (GitHub issue #49)

## Summary

While the developer is attached to a session, the tmux status line of the private host shows:

- the hints `<detach> Detach  <previous> Prev  <next> Next`;
- after the hints, one entry `<glyph> <name> <Status>` for every session of the bar list. The bar list is Main, then the project sessions in project order (folding ignored), then the Unassigned sessions.

The entry of the attached session is a pill (`Background` on `Accent`), or `[<entry>]` at the Mono depth. Two new host keys, **Next session** (`Alt+.`) and **Previous session** (`Alt+,`), move the client to the nearest switchable session and wrap at the ends. The main list is never drawn between two sessions.

Technical approach (details in [research.md](./research.md)):

- **Switch by the host (R1)**: every switchable session has its own tmux key table `oxherd-<handle>`, chosen through the session option `key-table`. The table binds:
  - Detach to `detach-client`;
  - Next to `switch-client -t =<next handle>`;
  - Previous to `switch-client -t =<previous handle>`.

  When no other switchable session exists, Next and Previous are bound to the no-op `refresh-client -S`. The key is then taken from the agent and does nothing (FR-011). The switch needs no manager process (C-13). A fast second press already uses the new session's table, so no step is lost or repeated.
- **A bar per session (R2)**: the manager writes the user option `@oxherd_bar` on every session of the switch cycle, plus the attached one. It holds the complete status-left text, with that session highlighted and the window around it. `status-left` becomes `#{@oxherd_bar}` at every depth. The `#{s/…}` pill split of `status_left` is removed. After a switch, the new session's bar is already right before the manager notices the switch.
- **The manager follows the client (R3)**: `wait_for_client` already runs `App::tick`. At each host poll (500 ms) it also asks the host for the client it spawned (`list-clients`, matched by `client_pid`). The answer gives the client's current session and width.
  - When the session changes, `App.attached` moves to the new session. The bell, `main_attached`, the hint and the selection after Detach follow it (FR-012).
  - The bars and tables are rebuilt from the model at each poll. They are written in one tmux call (`set_bars`) **only when the produced text, targets, keys or width changed** (FR-007, FR-008).
- **Pure bar model (R4)**: a new manager-side module `src/ui/session_bar.rs` builds the bar list, the switch cycle (C-16), the entry texts (C-17), the duplicate-name suffix, and the window with `<N ` / ` N>` counts (C-19). Widths come from `ratatui::text::Span::width` (no new crate). The tmux rendering of that neutral model lives in a new module, `src/session_host/bar.rs`. It handles the style sequences per depth and the escaping of `#`→`##` and of a trailing `;`. Only `session_host` names tmux. The per-session key-table and bind lines are built by a new `config::session_key_table(handle, keys, next, previous)` in `src/session_host/config.rs`, because `tmux_key_name` may be written only there (`tests/architecture.rs` `tmux_key_names_are_written_only_in_session_host_config`). `bar.rs` calls it and never names a key.
- **Keys (R6)**:
  - `Action::NextSession` and `Action::PreviousSession` (stored ids `next_session`, `previous_session`) come right after `Detach`.
  - `is_main_list()` is false for the three host keys.
  - `Key::is_detach_capable` becomes `is_host_capable` and applies to all three.
  - `validate()` adds a host-to-host uniqueness rule.
  - The bindings screen refuses with the row name. The help group "Attached session" lists all three.
  - `CreateRequest` and `attach` carry `HostKeys { detach, next, previous }` in place of a single `detach: Key` (FR-014, FR-019).
- **State (R7)**: the format goes from v16 to v17. The migration `insert_switch_keys` gives the two new ids their defaults. A default that is already the saved Detach key takes the next free key of its fallback list: Next `Alt+.` → `Alt+>` → `F12`, Previous `Alt+,` → `Alt+<` → `F11`. Newer files still fail the launch unchanged.
- No new crate, no socket, no `cfg(target_os)`, no `unsafe`.

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1 Switch mechanism (C-7 leaves it to the plan)**: host-side `switch-client` through per-session key tables.
  - Rejected: "detach with a marker, the manager re-attaches". With no manager running, the key would drop the developer to the shell, which goes against C-13. It also needs a terminal round trip per press.
  - Rejected: a single root binding `switch-client -t '#{@oxherd_next}'`. Format expansion of `-t` targets is not a documented guarantee of tmux 3.3a.
  - Rejected: `switch-client -n/-p`. These follow tmux name order and do not skip sessions (C-16).
- **P-A2 Default keys (C-6)**: the plan read the documented shortcuts on 2026-12-19 (R5).
  - Claude Code lists `Alt+B/D/F/M/O/P/T/V/Y/Up/Down`.
  - The Antigravity CLI lists `Alt+M/J/S/X/V/Enter`, `Alt+Up/Down` and `F2/F4/F5/F6/F7`.
  - Neither uses `Alt+.`, `Alt+,`, `Alt+>`, `Alt+<`, `F11` or `F12`. The defaults `Alt+.` and `Alt+,` are kept.
- **P-A3 Starting glyph**: the bar always uses the static Starting glyph `◌`, never the spinner frame. An animated glyph would change the bar text at every frame and force a host write per tick, which goes against FR-008. Rejected: the spinner.
- **P-A4 Selection after Detach on a folded project**: the selection lands on the last attached session. If its project is folded, the selection lands on that project's header, and the fold (saved state) is not changed. Rejected: unfolding the project, which changes saved state as a side effect of a key the developer pressed in the host.
- **P-A5 A session the host lost (spec edge case, [default])**: the manager drops a session that the host no longer lists from the cycle at the next poll (≤ 500 ms), as the existing liveness path already marks it. A press inside that window gets tmux's own "can't find session" message, and the developer stays where they are. **No extra manager notice is shown after Detach**: the host does not tell the manager that a binding failed. Recorded in Complexity Tracking. Rejected: a shell-out (`run-shell`) to report the failure, which adds a process per press and a shell into the host.
- **P-A6 Who owns the bar width**: the width is the attached client's `client_width`, read in the same poll as the session change. Before the first poll (attach start), the width is the manager's own terminal width, which is the width the client inherits.
- **P-A7 Bars for sessions outside the cycle**: Exited sessions, stopping sessions and Unassigned sessions that are not Working get no `@oxherd_bar` write and no key table. They cannot be the client's session through a switch. A session the developer is attached to always gets both.
- **P-A8 Create chain**: `create` binds the three host keys in the root table (Detach as today, with Next and Previous as no-ops) and sets the new session's initial `@oxherd_bar`. The per-session tables are written at the next attach or poll. Rejected: computing cycle neighbours at create time, which duplicates the poll path.

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only. These are `ratatui` 0.30 (crossterm; `Span::width` is used for cell widths), `serde` 1, `serde_json` 1 and `rustix` 1; dev dependencies are `tempfile` and `sha2`. No new crate (`tests/architecture.rs` `dependencies_are_exactly_the_planned_set`).

**Storage**: saved state `~/.oxherd/state/state.json`, format **v17**. Two new ids in `settings.key_bindings` ([contracts/state-format.md](./contracts/state-format.md)). The host gets per-session user options `@oxherd_bar` and the session option `key-table`; nothing new is written to disk.

**Testing**: `cargo test --all-targets`.
- Pure table tests for `session_bar` (list, cycle, entry text, window, counts) and for `session_host::bar` (style and escape per depth).
- `ScriptedHost` gains `HostCall::SetBars` and `HostCall::AttachedClient`, scripted client views, and `host_keys()` recording (FR-019).
- `mod attached` rigs in `src/ui/mod.rs` drive switches with `FakeTimer` and `ScriptedClient`.
- Real tmux tests run in `tests/sessions.rs` on `HostGuard` private servers (bindings and key tables, read with `list-keys`). `tests/tui_e2e.rs` covers the status row text and presses the switch keys on the nested client: the switch with no main-list frame, ordinary keys, the no-op, and the manager killed while attached.
- `tests/budgets.rs` covers the attached idle CPU with ten sessions.

**Target Platform**: Linux and macOS terminals; macOS through the CI matrix.

**Project Type**: single Rust crate, the library `oxherd` and the binary `oxherd` (TUI and CLI).

**Performance Goals**: a status, create, delete or rename change is visible in the bar within 2 s: it is picked up at the poll (500 ms) and written at once. A switch takes under 500 ms, because tmux switches in-process. Attached idle CPU stays under 2 % of one core: one extra `list-clients` per poll, and zero `set_bars` calls when nothing changed.

**Constraints**:
- No `unwrap`, `expect` or `panic` in library code.
- tmux is named only under `src/session_host/`. Key names are written only in `src/session_host/config.rs`.
- Names are escaped before they reach any format (FR-009).
- The user's own tmux config is never read (`-f /dev/null` stays).

**Scale/Scope**: one developer and one attached client. Tens of sessions; the window keeps the bar to one line at any width.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.* Re-checked after Phase 1: still all pass. The one deviation from a spec default is recorded below.

- [x] **I. Autonomous-executable**: every acceptance scenario and SC maps to an automated test ([quickstart.md](./quickstart.md) §3). Colour checks run on produced format text; macOS runs in CI.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A8 above, each with the rejected alternative. The C-6 key check was performed (R5), not skipped.
- [x] **I. Toolchain declared**: no new system tool. tmux, git and mise are already in `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: the bar, cycle and window are pure functions. Host, timer and client are injected (`ScriptedHost`, `FakeTimer`, `ScriptedClient`). The e2e tests wait on host state with the existing `wait_until` helpers, not with sleeps.
- [x] **II. Terminal UI testable without a terminal**: the bindings rows and help lines are verified on the in-memory backend and with direct key events. The bar is verified as produced text.
- [x] **II. Status detection on recorded samples**: N/A. No detection change; the bar reads statuses that the existing adapters produce.
- [x] **II. tmux/git tests isolated**: the new real-tmux tests use `HostGuard` (a private socket, removed on drop). No git is used.
- [x] **III. Sessions outlive the manager**: switching is pure tmux (P-A1). A dead manager leaves the bars and tables as they were last written, and every session keeps running (FR-020, C-13).
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: `set_bars` and `attached_client` are new `SessionGateway` methods on `-L oxherd`. Tables are named `oxherd-<handle>` on the private server only.
- [x] **III. Atomic state; unreadable state handled**: v17 is written through the existing `write_atomic` sink. A v16 file is migrated in memory, a newer file fails the launch unchanged, and a damaged file is still kept aside.
- [x] **IV. Each session its own worktree**: N/A. This feature creates and removes no workspace.
- [x] **IV. All-or-nothing creation**: N/A for workspaces. A failed `set_bars` changes no session and is retried at the next change.
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: N/A. No file or git operation.
- [x] **IV. Case-insensitive names**: N/A. No new name resolution. Duplicate-name detection in the bar compares names exactly as displayed (two names that differ only by case are already the same name for sessions, so they cannot coexist in one project).
- [x] **V. Self-contained adapters; fake adapter default**: N/A. No adapter change; tests keep the fake adapter.
- [x] **V. Unknown status resolves to Working**: unchanged. The bar shows the status the model holds.
- [x] **V. No private tool APIs; tools' config untouched**: the keys check read public docs only; no tool configuration is read or written.
- [x] **VI. No network, no telemetry**: no listener. The doc check was a planning-time read, not product behaviour.
- [x] **VI. No credentials, prompt history or agent output stored; logs bounded**: the bar holds names and status words only.
- [x] **VI. Quick prompt verbatim**: N/A. Quick prompt is unchanged.
- [x] **VI. State readable only by the owner**: unchanged `0600` state file.
- [x] **VI. Scope fence / YAGNI**: the jump to the Nth session is not built (FR-021). No mouse on the bar, no footer change. No new crate.
- [x] **VII. Portable Rust**: only tmux CLI features present on 3.3a (`key-table`, `switch-client -t`, `list-clients -F`, `client_pid`, `client_width`), the same on Linux and macOS. No `cfg(target_os)`.
- [x] **VII. No panics on expected failures; typed errors**: `set_bars` and `attached_client` return `HostFailure` or `None`; a failure leaves the attach running. The refusal texts in the bindings screen say what is wrong and that nothing changed.
- [x] **VII. No `unsafe`; single binary**: no `unsafe`; the runtime dependencies are still tmux, git and the agent tools.
- [x] **Mandatory gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets` and `cargo build --release` are listed in [quickstart.md](./quickstart.md) §1.
- [x] **Performance budgets**: the 2 s visibility and the < 2 % idle CPU are checked automatically (`tests/budgets.rs`, and a `FakeTimer` test of the write-on-change rule). The < 500 ms switch is checked in `tests/tui_e2e.rs`.

## Project Structure

### Documentation (this feature)

```text
specs/026-show-all-sessions-in-the/
├── plan.md              # This file
├── research.md          # Phase 0: R1–R10
├── data-model.md        # Phase 1: entities and state v17
├── quickstart.md        # Phase 1: validation guide
├── contracts/
│   ├── host-chain.md    # tmux argv of create, attach, set_bars, attached_client
│   ├── status-bar.md    # bar text grammar, styles per depth, window and counts
│   ├── key-bindings.md  # actions, rows, ids, validation and messages, help group
│   └── state-format.md  # v16 → v17 migration
├── checklists/          # from specify/clarify
└── tasks.md             # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── session_host/
│   ├── mod.rs        # SessionGateway: + set_bars, + attached_client; CreateRequest/attach take HostKeys;
│   │                 #   AttachClient + pid(); TmuxGateway implementations
│   ├── config.rs     # CHAIN binds 3 host keys in root; status-left = #{@oxherd_bar}; hint_text → removed
│   │                 #   in favour of bar; tmux_key_name uses is_host_capable;
│   │                 #   + session_key_table (per-session key-table bindings)
│   ├── bar.rs        # NEW: render a neutral SessionBar into tmux format (styles per depth, escaping),
│   │                 #   and the per-session set_bars chain (options; key-table and bindings
│   │                 #   from config::session_key_table)
│   ├── listing.rs    # + list-clients format parse (ClientView)
│   └── fake.rs       # ScriptedHost: HostCall::SetBars / AttachedClient, push_client, host_keys()
├── ui/
│   ├── session_bar.rs  # NEW: bar list, switch cycle, entry text, duplicate suffix, window + counts
│   ├── mod.rs          # App.attached: Option<Attachment>; wait_for_client follows the client and
│   │                   #   writes bars on change; perform* unified on Attachment; selection after Detach
│   ├── keys.rs         # Action::NextSession / PreviousSession, HostKeys, is_host_capable, validate rule
│   ├── bindings_screen.rs  # two rows after Detach; host-key refusals by row name
│   ├── help_screen.rs  # "Attached session" group lists three actions
│   └── render.rs       # status glyph/word helpers shared with session_bar (no visual change)
├── status/bell.rs      # unchanged API; attach_started called on switch
└── store/mod.rs        # CURRENT_VERSION 17; insert_switch_keys migration

tests/
├── sessions.rs       # private host: three host keys bound; per-session tables checked with list-keys
├── tui_e2e.rs        # status row text with hints + entries; Next/Prev switch with no list frame
├── state_store.rs    # DEFAULT_TEXT v17; v16 migration with Detach on Alt+.
├── budgets.rs        # attached idle CPU with ten sessions and the live bar
└── architecture.rs   # unchanged rules still hold (tmux only under session_host, tmux key names
                      #   only in session_host/config.rs, no new crate)
```

**Structure Decision**: single Rust crate, as for all earlier features. Changes stay in the existing directories `src/session_host/`, `src/ui/`, `src/store/` and `tests/`. Two new files are added: `src/session_host/bar.rs` (the tmux side) and `src/ui/session_bar.rs` (the pure model). This keeps the architecture rule "only the session host names tmux".

## Complexity Tracking

| Violation / deviation | Why Needed | Simpler Alternative Rejected Because |
|-----------------------|------------|--------------------------------------|
| Spec edge case "switch to a session the host lost fails with one notice after Detach" [default] is met as "tmux shows its own refusal; no manager notice" (P-A5) | With a host-side switch (needed for C-13), the manager is not told that a key binding failed. The window in which it can happen is at most one poll (≤ 500 ms), because the lost session leaves the cycle at the next poll | Detach-and-reattach through the manager would allow the notice, but breaks C-13 (no manager means the key drops the developer to the shell). A `run-shell` reporter adds a shell process per press inside the host |
| Per-session tmux key tables (one table per switchable session) instead of one global binding | The switch target depends on the client's current session, and the manager may not be running (C-13). A table per session is the documented tmux way to vary bindings per session | A format-expanded `-t` target is not a documented guarantee on tmux 3.3a. `switch-client -n/-p` follows name order and cannot skip sessions |

## Out of autonomous scope

- A visual check of the bar colours on a real terminal and on physical macOS hardware. The colours are verified on produced format text, and macOS runs in CI.
