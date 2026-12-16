# Implementation Plan: Remappable Key Bindings

**Branch**: `feature/016-key-bindings` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/016-key-bindings/spec.md` (breakdown
`specs/autonomous/breakdown/004-personalization/003-key-bindings.md`, id 003)

## Summary

Every main-screen action and Detach become remappable. Settings gains a seventh item,
`Key bindings`, which opens a section listing the 15 actions and a `Reset to defaults` row. The
user selects an action, presses Enter or Space, then presses the new key. The new key:

- is checked against the other main-list actions (Detach only against the Detach set);
- is saved through the existing atomic `commit_settings`, and is in force only once saved;
- shows at once in the hint line and in every message that names the key.

Detach reaches every session at its next attach, because the host configuration chain already
runs on every attach and now binds the current key. A capture ends after 5 seconds without a key,
read through the injected timer. The defaults equal today's keys, so a first run is unchanged.

Some parts already hold today (research, "What already holds today"):

- `HOST_CONFIG` is applied on every create and attach and clears every tmux table before it binds.
- `commit_settings` saves first and applies only on commit.
- `Mode::Settings` already makes mouse and paste inert, and keeps `Ctrl+C` from quitting.
- `next_wake`/`tick` and `FakeTimer` drive time.
- `Notice::session_exited` and the new-session hint already read the bindings.

This feature adds:

1. **Key identity** (`src/ui/keys.rs`, KB-03, KB-04): `Key::from_event` (one normalization for
   capture, conflict check, matching, and Detach), `Key::describe`/`Key::parse` (platform-neutral
   names, strict round trip), the Detach set (KB-11).
2. **Binding set** (`src/ui/keys.rs`, KB-02, KB-05, KB-12): `Action` gains `Help` and `Detach`.
   `KeyBindings { keys: [Keys; 15] }` is `Copy` and lives in `Settings.key_bindings`; `App.bindings`
   is removed. `summary_for` reads every key from the set, including `↑↓ Select` (arrows only
   while both defaults hold) and `<Delete> Delete`.
3. **Section** (`src/ui/bindings_screen.rs` new, `src/ui/settings_screen.rs`, `src/ui/render.rs`,
   KB-06 to KB-08, KB-15 to KB-17):
   - `SettingsItem::KeyBindings`, with `SettingsView.bindings: Option<BindingsView>`;
   - capture with outcome table C1–C7 and five exact messages;
   - reset;
   - scrolling layout.
4. **App wiring** (`src/ui/mod.rs`, KB-07, KB-10, KB-13):
   - the capture deadline in `next_wake`, expiry in `tick`;
   - `Ctrl+C` routed to the view in Settings;
   - final-output views match Detach and Delete through the set;
   - every key-naming notice takes the key in force;
   - M-KB-SAVE on a failed save.
5. **Session host** (`src/session_host/config.rs`, `mod.rs`, `fake.rs`, KB-09):
   - `host_config(detach)` replaces `HOST_CONFIG`;
   - `tmux_key_name`;
   - `hint_text(…, detach)`;
   - `CreateRequest.detach` and `SessionGateway::attach(…, detach)`.
6. **Saved-state format 11** (`src/store/mod.rs`, KB-14): `settings.key_bindings` (15 ids → 1 or
   2 canonical key texts), validated; versions 1 to 10 load with defaults and are not rewritten.

No new crate, no `unsafe`, no `cfg(target_os)`, no new tmux command (only the argument of the
existing `bind-key`s changes).

Assumptions taken in planning. These are conservative options. Rejected alternatives are in
[research.md](./research.md) and Complexity Tracking.

- **A-KB1**: `Ctrl+4`, `Ctrl+6`, and `Ctrl+7` fold to `Ctrl+\`, `Ctrl+^`, and `Ctrl+_`, as the
  spec folds `Ctrl+5` to `Ctrl+]`. Without this, the spec's own example `Ctrl+\` is captured as
  `Ctrl+4` on legacy terminals (KB-03).
- **A-KB2**: the Detach set is Ctrl (± Alt) with a key that has a legacy control byte, Alt with a
  printable ASCII character other than `[` and `O`, and `F1`…`F12` with any modifiers. Named keys
  with modifiers (`Ctrl+Enter`, `Alt+Up`) are refused, because the host runs without extended keys
  and agents use them for editing (KB-11). An integration test against real tmux confirms the set
  (spec A-6).
- **A-KB3**: key presses that have no name in the clarification vocabulary are ignored during a
  capture, the same as a modifier pressed alone. These are `F13`+, media keys, CapsLock, and keys
  with Super/Hyper/Meta. The capture continues and can time out (KB-03 N9).
- **A-KB4**: pressing one of an action's own keys changes nothing, even when the action has two
  keys. `k` on Move up keeps `Up / k`: FR-003's "no change" is read before FR-002's replacement
  rule (KB-08 C5).
- **A-KB5**: the saved key text must be canonical. A hand-edited `"Shift+X"` or `"Ctrl+A"` makes
  the file damaged. It is not silently read as another spelling (KB-04, KB-14).
- **A-KB6**: on-screen messages write keys and action names without the spec's back-quotes
  (`X is used by Delete. …`). The back-quotes in the spec are markdown formatting of
  placeholders, not literal characters.
- **A-KB7**: Backspace or Del on the `Reset to defaults` row does nothing, because it is not an
  action row. Reset on a set that is already the defaults writes nothing (KB-16).
- **A-KB8**: the section's header is `Key bindings`. Up and Down select. `k` and `j` do nothing
  there, as the clarification lists only arrows. Settings' own `k` and `j` are unchanged (KB-17).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates. `tests/architecture.rs` fixes the set.

- Existing crates:
  - `ratatui 0.30` with `crossterm 0.29`, which provides `KeyEvent`, `KeyCode`, `KeyModifiers`,
    and the legacy parser whose aliases KB-03 folds;
  - `serde 1`, `serde_json 1` (`BTreeMap` for the stored map), `rustix 1`;
  - dev `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux command: only the key argument of the
  existing `bind-key` chain changes.

**Storage**: `state.json` format version 10 → **11**. `settings.key_bindings` is added
([contracts/state-store.md](./contracts/state-store.md)). Writes go through the existing atomic,
owner-only `write_atomic`.

**Testing**: `cargo test --all-targets`. The full map is in [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/ui/keys.rs`:
    - the normalization table;
    - the describe/parse round trip over the whole vocabulary;
    - the Detach set table;
    - the defaults;
    - the summaries with remapped keys.
  - `src/ui/bindings_screen.rs` (new):
    - navigation;
    - outcomes C1–C7 and exact messages;
    - the 15×14 conflict table;
    - clear attempts;
    - a seeded random key-sequence property: no action is ever unbound.
  - `src/ui/settings_screen.rs`: seven items, opening and closing the section.
  - `src/ui/render.rs`: section snapshots at 80×24 and smaller, the capture row, and
    final-output texts.
  - `src/ui/mod.rs`:
    - remap, conflict, reset, and save failure with a failing sink;
    - timeout with `FakeTimer`;
    - `Ctrl+C` in a capture;
    - every rebound action acts on the new key and not the old one;
    - visible-text sweep (SC-009);
    - the recording gateway receives the current Detach key.
  - `src/session_host/config.rs`: `host_config`, `tmux_key_name`, `hint_text`.
  - `src/store/mod.rs`: format 11.
- Integration tests:
  - `tests/settings.rs`: a remapped Stop survives a restart.
  - `tests/state_store.rs`: format-11 cases; the newer fixture goes from 11 to 12.
  - `tests/sessions.rs`: every Detach-set key binds on a private host (`list-keys`).
  - `tests/tui_e2e.rs`: scenarios A and B of [quickstart.md](./quickstart.md) §3.
  - `tests/budgets.rs`: a remapped key gives feedback within 100 ms with 10 sessions.
- **Changed checks**: only rules that this feature changes.
  - Settings: the six-item assertions become seven, and the Settings snapshots gain the
    `Key bindings` line.
  - `HOST_CONFIG` tests in `config.rs` and `session_host/mod.rs` call `host_config(default)`;
    the expected argv is unchanged word for word.
  - `attach` call sites in tests gain the Detach argument.
  - Format version 10 → 11:
    - `DEFAULT_TEXT`;
    - the written-version assertions;
    - the newer fixtures (`{"version":11}` → `{"version":12}`, `supported: 10` → `11`);
    - `tui_e2e::the_state_file_exists_with_version_10_before_quitting` is renamed;
    - version-10 fixtures become "older" files.
  - Tests that read `app.bindings` read `app.settings.key_bindings`.
  - The `keys.rs` test `detach_key_is_ctrl_right_bracket_in_both_encodings` is rewritten
    against the binding set, because `is_detach` and `DETACH_LABEL` are removed. The asserted
    keys and text stay the same.
- **Unchanged checks that must stay green**:
  - every exact summary and message text in `keys.rs`, `render.rs`, `mod.rs`,
    `tests/exited_output.rs`, `tests/settings.rs`, and `tests/tui_e2e.rs` (SC-008);
  - `bindings_are_identical_on_both_platforms`;
  - `attach_sends_every_key_but_detach_and_returns`;
  - the existing `Ctrl+C` tests.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux). One key table and one naming, with no platform branch.

**Project Type**: single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Key feedback within 100 ms** (SC-001, SC-010):
  - a capture outcome is one table lookup;
  - a remap is one state write and one redraw, the same cost as any Settings toggle;
  - main-list matching normalizes once and scans 15 entries.

  Measured by `tests/budgets.rs::remapped_key_feedback_within_100_milliseconds_with_10_sessions`.
- **Attach and detach within 500 ms** (SC-010): the configuration chain has the same length, so
  the existing `tui_e2e` attach budgets stay green. Scenario B times the remapped Detach with
  `ATTACH_BUDGET`.
- **Status change visible within 2 s**: ticks are unchanged and run during a capture (FR-016).
- **Idle CPU under 2%**: no capture → `next_wake` unchanged; during a capture the loop wakes once
  at the deadline. `attached_idle_cpu_under_two_percent` stays green.

**Constraints**:

- **Only the session host gateway talks to tmux** (Constitution III). The tmux key name is
  written only in `src/session_host/config.rs`.
- **Nothing touches a session while in Settings** (FR-016). A Detach change only changes the
  argument of the next create or attach chain.
- **Atomic, owner-only saved state** (Constitution III, VI): binding changes go only through
  `commit_settings`.
- **Determinism** (Constitution II): the capture deadline reads `services.timer.now()`. Tests
  drive it with `FakeTimer`, and the random-sequence property uses a fixed seed.
- **Code rules**: no `unsafe`. No `unwrap`, `expect`, or `panic` in library code. Store
  validation returns typed `Damaged` reasons.

**Scale/Scope**:

- One user, 15 actions, at most 2 keys per action.
- Spec: 5 user stories, 18 FRs, 10 SCs, 14 clarifications.
- New code (estimates), plus tests:

  | File | Lines |
  |---|---|
  | `src/ui/keys.rs` | 300 |
  | `src/ui/bindings_screen.rs` | 220 |
  | `src/ui/mod.rs` | 120 |
  | `src/store/mod.rs` | 120 |
  | `src/ui/render.rs` | 70 |
  | `src/session_host/config.rs` | 60 |
  | `src/ui/settings_screen.rs` | 30 |
  | `src/session_host/mod.rs` and `fake.rs` | 20 |
  | `src/settings.rs` | 5 |

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check before Phase 0 passed with no violation. The re-check after research, data
model, contracts, and quickstart also passed with no violation. Plan-level interpretations are in
Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container. cargo, tmux, git, and procps are already
  declared in `.autonomous.toml`, and nothing new is needed.
- [x] Every acceptance criterion maps to an exit-code check. [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-018 and SC-001 to SC-010 to named tests.
- [x] No test needs a real TTY attached to a person, an agent tool, the network, credentials, or
  a GUI. Tests use:
  - `TestBackend`, `FakeTimer`, `MemorySink` or a failing sink, and recording gateways;
  - fake agent scripts;
  - a throwaway outer tmux pane, with keys sent by `send-keys`.

  The "macOS terminal swallows the key" case is the timeout test (spec A-10).
- [x] Toolchain and system dependencies are declared. `.autonomous.toml` does not change.
- [x] Ambiguities are settled by recorded assumptions: A-KB1 to A-KB8 (Summary, research,
  Complexity Tracking).
- [x] Human-only work is kept out of tasks. See "Out of autonomous scope" below (spec A-11).

### II. Test-First, Deterministic Verification

- [x] Tests are written first and fail before the change. Today:
  - Settings has six items;
  - `x` does not stop;
  - format 10 is current;
  - `host_config` does not exist;
  - every message names a fixed key.

  The exceptions are the SC-008 parity guards (the existing exact-text tests, and
  `every_rebound_action_acts_on_new_key_not_old` for the default rows). They pass before and
  after the change by design. Each guard is proved by a mutation check. This deviation is
  recorded in Complexity Tracking.
- [x] Time is injected. The capture deadline reads `services.timer.now()`, and the 5 s edge is
  tested with `FakeTimer`. There are no sleep-based races, and the random-sequence property has a
  fixed seed.
- [x] The TUI is testable without a terminal. Section snapshots come from a `TestBackend` draw.
  Events are fed directly as `Event::Key`, `Event::Mouse`, `Event::Paste`, and `Event::Resize`.
- [x] Status detection verified against recorded samples: N/A. Detection and samples are
  untouched, and key bindings never reach an adapter.
- [x] tmux and git tests use private throwaway servers and temp repositories. The
  `tests/sessions.rs` key-binding check and `tests/tui_e2e.rs` use the existing guards (dedicated
  sockets, `kill-server` on drop).

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged. A remap restarts nothing (FR-011).
- [x] Private namespace; the user's tmux is untouched. The chain still runs only on the private
  socket, with `-f /dev/null`.
- [x] Only the session host gateway talks to tmux. `tmux_key_name` and `host_config` are in
  `src/session_host/config.rs`. `tests/architecture.rs::tmux_is_named_only_under_session_host`
  keeps guarding this.
- [x] Atomic state writes; damaged state preserved; sessions rediscovered. Format-11 writes go
  through `write_atomic`. Invalid bindings make the file `Damaged`, which goes through the
  existing kept-aside path and is never half-applied (FR-014).

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: N/A. The section never creates a session
  (FR-016).
- [x] Creation and deletion stay all-or-nothing: N/A. A remapped Delete runs the same
  `request_delete_or_remove` and the same confirmations (FR-012).
- [x] Never delete outside own workspaces; never merge, rebase, or push: N/A. No workspace code
  changes.
- [x] Names that differ only by case are the same: N/A. No path or name handling changes. Key
  case rules are about keys, not names (FR-017).

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A. No adapter changes. Keys reach the agent through
  tmux.
- [x] A fake adapter is the default in tests: unchanged. The e2e test uses the recording fake
  agent.
- [x] Unknown status resolves to Working: N/A. Classification is unchanged.
- [x] Status from observable output and liveness only: unchanged. The tools' own key
  configuration is not touched. Only the private host's own binding changes.

### VI. Local, Private, and Minimal

- [x] No network and no telemetry: nothing is added, and `no_network_code_in_src` stays green.
- [x] No credentials, prompt history, or agent output are stored or logged. Only 15 short key
  texts are added to saved state.
- [x] Saved state is owner-only: the writer and permissions are unchanged.
- [x] Quick prompt uses literal input: N/A. The Quick prompt input never consults the bindings
  (FR-012).
- [x] Scope is fenced and new crates are justified. There is no new crate. Out of scope per
  FR-018:
  - import or export;
  - per-project bindings;
  - several keys per action from a remap;
  - bindings for forms, confirmations, or Settings;
  - macros;
  - a help overlay.

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS: one default table and one key naming, with no `cfg`. The existing
  `bindings_are_identical_on_both_platforms` test guards `keys.rs`. macOS CI runs the whole suite,
  including `tui_e2e` and the tmux key-name check.
- [x] No `unsafe`: `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures; typed errors; three-part messages:
  - store validation returns `Damaged` reasons;
  - a failed save uses M-KB-SAVE (what failed, nothing changed, what to do);
  - every refusal and the timeout name the key that stays and the next action (M-KB-CONFLICT,
    M-KB-TIMEOUT, M-KB-RESERVED, M-KB-CLEAR, and M-KB-DETACH each say what to press or choose
    next).
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands and the residue check in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task, through the existing `.github/workflows/ci.yml`
  matrix.
- [x] Tests leave no residue. The outer tmux server, the private hosts, and the temporary state
  directories are removed on drop by the existing guards.

## Project Structure

### Documentation (this feature)

```text
specs/016-key-bindings/
├── spec.md                       # Feature specification (specify + clarify)
├── plan.md                       # This file
├── research.md                   # Phase 0: what already holds; decisions KB-01 … KB-20; operator notes
├── data-model.md                 # Phase 1: Key, Action (15), Keys, KeyBindings, Settings, StoredSettings,
│                                 #          SettingsItem, SettingsView, BindingsView, Capture, App and host changes
├── quickstart.md                 # Phase 1: gates, requirement → test map, end-to-end scenarios A–D
├── contracts/
│   ├── key-identity.md           # normalization N1–N10, key-name grammar, reserved keys, Detach set
│   ├── key-bindings-screen.md    # amends 015 settings-screen: 7th item, layout, keys, outcomes C1–C7, messages
│   ├── main-screen-keys.md       # dispatch, final-output views, hint lines, every key-naming text
│   ├── session-host-detach.md    # host_config(detach), tmux key names, interfaces, checks
│   └── state-store.md            # amends 015 state-store: format 11, load classification, validation
├── checklists/
│   └── requirements.md           # Spec quality checklist (from specify)
└── tasks.md                      # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── settings.rs                   # CHANGED: Settings.key_bindings (default KeyBindings::default()); tests
├── store/
│   └── mod.rs                    # CHANGED: CURRENT_VERSION = 11; StoredSettings.key_bindings; version-9 and
│                                 #          new version-10 insertion arms; validation; DEFAULT_TEXT; tests
├── launch.rs                     # CHANGED: written-version and newer-version assertions (changed checks only)
├── session_host/
│   ├── config.rs                 # CHANGED: host_config(detach) replaces HOST_CONFIG; tmux_key_name;
│   │                             #          hint_text(session, project, detach); tests
│   ├── mod.rs                    # CHANGED: CreateRequest.detach; SessionGateway::attach(.., detach); chain built
│   │                             #          from host_config; tests
│   └── fake.rs                   # CHANGED: records the detach key of create and attach
└── ui/
    ├── keys.rs                   # CHANGED: Key (KeyChord renamed) from_event/describe/parse/is_detach_capable;
    │                             #          Action + Help, Detach, ALL, row_name, stored_id; Keys; KeyBindings as
    │                             #          [Keys; 15]; summaries from the set; DETACH_LABEL and is_detach removed
    ├── bindings_screen.rs        # NEW: BindingsRow, BindingsView, Capture, CAPTURE_LIMIT, outcomes, messages
    ├── settings_screen.rs        # CHANGED: SettingsItem::KeyBindings (7th); SettingsView.bindings routing
    ├── render.rs                 # CHANGED: section drawing and scrolling; capture summary state; final-output
    │                             #          texts from the set; snapshots
    ├── mod.rs                    # CHANGED: `pub mod bindings_screen`; App.bindings removed; next_wake/tick capture
    │                             #          deadline; Ctrl+C routing in Settings; FinalOutput matching; notices take
    │                             #          keys; M-KB-SAVE; detach key passed to create/attach; tests
    └── testing.rs                # CHANGED (harness only): helpers for key events with modifiers, if needed

tests/
├── settings.rs                   # CHANGED: remapped Stop survives restart; seven items
├── state_store.rs                # CHANGED: format-11 cases; newer fixture 11 → 12
├── sessions.rs                   # CHANGED: every Detach-set key binds on a private host
├── tui_e2e.rs                    # CHANGED: scenarios A and B; version-11 file assertion
├── budgets.rs                    # CHANGED: remapped key feedback budget
└── common/mod.rs                 # CHANGED (harness only): attach/create call sites with the detach key
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/`,
`src/store/`, `src/session_host/`, `src/ui/`, `tests/`, and `tests/common/`. No new directory is
created.

- The one new file, `src/ui/bindings_screen.rs`, sits next to its peers
  `src/ui/settings_screen.rs` and `src/ui/mouse.rs`. It holds the pure, table-testable section
  logic that `SettingsView` routes to.
- The key model stays in `src/ui/keys.rs`, which already owns the bindings and every summary.
- The tmux side stays in `src/session_host/config.rs`.
- Nothing goes into `src/workspace/`, `src/adapters/`, or `src/status/`.

## Out of autonomous scope

Operator work, not tasks (Constitution I, spec A-11):

- **Real-terminal key delivery**: on a physical macOS terminal (Terminal.app, iTerm2) and on the
  Linux terminals the persona uses, check:
  - which Ctrl, Alt, and function-key combinations the terminal delivers to the manager while
    capturing;
  - which of them detach while attached.

  For example, macOS may keep `Ctrl+←`, and `F1`…`F12` may need the "use F keys as standard
  function keys" setting. The platform-neutral logic and the timeout path are covered by
  automated tests.
- **Capture limit feel**: whether 5 seconds is comfortable (spec A-4).
- **macOS CI**: confirm that the macOS job passes, including the tmux key-name integration check
  and the new `tui_e2e` scenarios.

## Complexity Tracking

One deviation from Constitution II is recorded: the regression guards (last row). The table
also records plan-level interpretations and the simpler alternatives that were rejected
(Governance; Constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Fold `Ctrl+4/6/7` like `Ctrl+5` (A-KB1, KB-03) | On legacy terminals `Ctrl+\`, `Ctrl+^`, and `Ctrl+_` arrive as bytes 0x1C, 0x1E, and 0x1F, which crossterm reports as `Ctrl+4`, `Ctrl+6`, and `Ctrl+7`. Without the fold, the spec's own Detach example would be saved as `Ctrl+4`. | Folding only `Ctrl+5`, as the spec lists, leaves the same key with two identities, against FR-017's one identity rule. |
| Detach set excludes named keys with modifiers (A-KB2, KB-11) | The host runs without `extended-keys`. `Ctrl+Enter` and `Ctrl+Tab` are not distinct bytes, and modified arrows and Alt+Enter are editing keys of agents. The spec allows only keys "that the session host can bind". | Allowing every Ctrl or Alt combination risks a Detach key that tmux never sees, which leaves the user unable to detach. |
| Unnamed keys ignored in capture (A-KB3) | A key with no name cannot be shown, saved, or reliably re-delivered. | Binding them needs a naming scheme that the spec does not define. Refusing them with a message adds a sixth message that the spec does not list. |
| Own key keeps both keys (A-KB4, KB-08 C5) | FR-003 says that pressing the key an action has is a no-op. | Applying FR-002 first changes `Up / k` to `k` on a press that the spec calls "nothing changes". |
| Strict canonical key texts in the file (A-KB5, KB-04) | One text per key keeps the conflict check independent of spelling. | A lenient parser accepts `Shift+X` and `X` as two texts for one key, so a hand-edited file could hide a duplicate. |
| `KeyBindings` as a fixed `[Keys; 15]` inside `Settings`; `App.bindings` removed (KB-05) | `Settings` is `Copy` and copied across the code. A single source of truth makes a committed change visible at once. | A `Vec` drops `Copy` and touches every copy site. A synced `App.bindings` is a second copy that can drift. |
| Section as a sub-view of `SettingsView`, not a new `Mode` (KB-06) | Every Settings rule holds by construction: mouse inert, paste ignored, no quit, ticks and bell. | A new `Mode` needs a second arm in every `Mode::Settings` match, which risks a missed rule. |
| Capture deadline in `next_wake` and `tick` (KB-07) | A terminal that swallows the key sends nothing, so only a timed wake can end the capture. | Checking only on the next key never fires in exactly the case that the timeout exists for. |
| Detach via the existing per-attach chain (KB-09) | The chain already runs on every attach and clears every table. A new key reaches existing sessions with no restart and no host call from Settings. | A separate rebind call at save time touches the host while in Settings (FR-016), and its failure splits host and saved state. |
| `BTreeMap` (alphabetical) for the stored map (KB-14) | Gives a stable order with no new crate. | Row order needs `preserve_order` or `indexmap`, which is a dependency change for cosmetics. |
| Reset with no change writes nothing (A-KB7, KB-16) | FR-008 says "change nothing". It also keeps an older-version file unrewritten. | Always writing rewrites a version-10 file on a no-op. |
| Plain message text without back-quotes (A-KB6) | The terminal shows plain text. The back-quotes in the spec mark placeholders. | Literal back-quotes on screen are noise that the spec does not ask for. |
| Regression guards that pass on first run (Constitution II deviation) | SC-008 requires that the defaults change nothing. These checks are the existing exact summary and message tests, the default rows of `every_rebound_action_acts_on_new_key_not_old`, and the version-10 "older file" checks (load with default bindings, not rewritten) of T011 and T013. They guard behavior that already exists, so they pass before and after. Each guard is proved by a mutation check: break the rule locally, confirm the test fails, then restore it. Every other new test fails first. | Writing them to fail first means asserting changed text, which is the opposite of SC-008. Dropping them leaves SC-008 without a check. |
