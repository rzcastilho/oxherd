# Implementation Plan: Activate A Session With A Mouse Click On The Bottom Bar

**Branch**: `feature/027-activate-a-session-with-a` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/027-activate-a-session-with-a/spec.md` (feature id 028, GitHub issue #52)

## Summary

While the developer is attached to a session and the `Mouse` setting is on, a left click on the entry of another switchable session in the bottom bar moves the client to that session. The result is the same as Next session or Previous session reaching it (feature 026): no detach and no main-list frame in between.

Technical approach (details in [research.md](./research.md)):

- **Clickable regions of tmux (R1)**: each clickable entry of `@oxherd_bar` is wrapped in a tmux user range, `#[range=user|<token>]…#[norange]`. Each session's key table (feature 026 R1) gets one more binding, `MouseDown1Status`. That binding reads `#{mouse_status_range}` and switches to the handle mapped to the token. User ranges and `mouse_status_range` exist from **tmux 3.4**. The tmux 3.3a binary knows only the `left`, `right` and `window` ranges, and `#{mouse_status_range}` expands to nothing there (checked on a throwaway server, R1). The minimum version is therefore 3.4.
- **One flat binding per table (R2)**: the binding is a command list with one `if-shell -F '#{==:#{mouse_status_range},<token>}' 'switch-client -t "=<handle>"'` per clickable entry, separated by the argument `\;`. Only one condition can match. The handle inside the nested command is quoted by a new `config::quote_word`: double quotes, with `\`, `"` and `$` escaped. A throwaway 3.3a server confirmed the round trip through `list-keys` and `has-session` for the handle `a'b#|], c"d`, and that `#{x}` is not expanded inside the quoted word.
- **Region tokens (R3)**: Main is `m`. A session that the manager created (`oxherd-<id>`) is `s<id in base 36>`, at most 14 characters. An Unassigned session is `u<serial in base 36>`, from a `RegionTokens` registry on `App`: the serial is given at first sight and never reused in a run. A token is never derived from name text and never from a position. `RegionToken::new` refuses anything that is not ASCII alphanumeric or is longer than 15 characters. Such an entry gets no region.
- **Version gate (R4)**: the probe keeps the `tmux -V` output. `SessionHostStatus::Available` gains `version: Option<HostVersion>`. The parser reads `tmux X.Y[letter]` and `tmux next-X.Y`; any other output gives `None`. `HostVersion::has_status_clicks()` is true from 3.4. When it is false or `None`, the effective mouse is off: no ranges, no binding, `mouse off`, and no error (FR-014).
- **Effective mouse (R5)**: `HostMouse::On` holds only when `settings.mouse_enabled` is true and the host has status clicks. It is decided at every create and every attach, and at every `set_bars` while attached. It is carried by `CreateRequest.mouse`, a new `mouse` argument of `SessionGateway::attach`, and `SessionBar.clickable`. `CHAIN` writes `set-option -g mouse <MOUSE_SLOT>`. `session_key_table` writes the click binding only when `On`. With `Off`, the chain and the tables equal the ones from before this feature word for word (FR-005, SC-003). The root table gets no click binding: an attached client always uses its session's `key-table`, and tmux does not fall back to `root` when the session's `key-table` is that table (C-17).
- **Pane behaviour (R6)**: no pane, wheel, drag, release or menu mouse key is bound in any table. The `unbind-key -a` of the existing chain already removes the defaults. tmux forwards an unbound mouse key inside the pane only to a pane in a mouse mode, so C-6 and C-20 follow from that. A throwaway 3.3a host confirmed both points (forwarding needs no 3.4 feature). A status-line mouse key is never forwarded to the pane.
- **Hit area (R7)**: the range covers the full drawn text of the entry. The attached entry (pill or `[ ]`), entries outside the switch cycle, the hints, the `<N`/`N>` counters and the gaps carry no range. A click on them produces no key that is bound, so nothing happens (FR-003, FR-004).
- **The manager follows (R8)**: unchanged from feature 026. The `attached_client` poll sees the client's new session and moves `App.attached`. The bar and binding are rebuilt and written only when they changed (SC-007).
- **Architecture (R9)**: a new rule in `tests/architecture.rs` says that the words `MouseDown1Status`, `mouse_status_range` and the host option `"mouse"` appear only in `src/session_host/config.rs`. The rule `mouse_sequences_written_only_in_ui_terminal` stays as it is (FR-015).
- **Documentation (R10)**: the README Settings row for Mouse and one help-overlay line in the "Attached session" group (FR-016).
- **Real-host click test (R11, C-23 option a)**: the existing nested-client harness of `tests/tui_e2e.rs` already writes SGR mouse reports through `click_bytes` with `send-keys -l`. It runs the click on any tmux ≥ 3.4 (CI: ubuntu-latest ships 3.4 and macOS brew ships ≥ 3.5). On the 3.3a of the container, the same test asserts the fallback: no range, no binding, `mouse off`, and the attached session unchanged. No new crate is needed.
- No new crate, no new setting, no saved-state change (format stays v17), no `cfg(target_os)`, and no `unsafe`.

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1 Mechanism (C-7)**: tmux user ranges plus a `MouseDown1Status` binding. Rejected: computing the column from the bar layout in the manager. That needs the manager to receive mouse events while the tmux client owns the terminal, which it does not, and it breaks C-11 (the click must work with no manager). Rejected: session ranges (`range=session|$id`), because the value `$id` is not ASCII alphanumeric (FR-011) and is not mapped through a token.
- **P-A2 Minimum host version (C-7)**: tmux 3.4. On 3.3a (the container), the feature is off by the version gate. That is the spec's fallback, and the keys work as before. The README already says "developed and tested with tmux 3.4".
- **P-A3 Binding shape**: a flat list of `if-shell -F` commands, never nested ones. Rejected: nested `if-shell` else-branches, where the quoting depth grows with every entry. Rejected: a format-expanded `switch-client -t '#{@oxherd_map_…}'` target, because target expansion is not a documented guarantee (feature 026 P-A1).
- **P-A4 Unassigned token**: a per-run serial registry. Rejected: a hash of the host name. The spec forbids a token derived from name text (C-16), and a hash could collide. Rejected: the index in the bar, which is positional (C-7).
- **P-A5 Click on the Detach hint or on a counter**: inert (C-2). No range is written for them.
- **P-A6 Pane passthrough not holding on some version**: if the real-host test shows that a version above 3.4 stops forwarding unbound pane mouse keys, `has_status_clicks` excludes that version, and the feature stays off there (C-6 fallback). No pane binding is ever added to work around it.
- **P-A7 15-byte cap (spec Assumptions)**: the token cap stays at 15 characters. The longest token in use is 14 characters (`s` plus 13 base-36 digits for `u64::MAX`). Upstream tmux documents user ranges of at most 15 bytes. A unit test checks that every produced token is at most 14 characters, which keeps one character of margin.

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024

**Primary Dependencies**: existing only. These are `ratatui` 0.30 (crossterm), `serde`, `serde_json` and `rustix`; dev dependencies are `tempfile` and `sha2`. No new crate (`tests/architecture.rs` `dependencies_are_exactly_the_planned_set`).

**Storage**: saved state `~/.oxherd/state/state.json` is unchanged (v17). `settings.mouse_enabled` already exists. On the host side, `@oxherd_bar` gains range markup and each per-session key table gains one binding. Nothing new is written to disk.

**Testing**: `cargo test --all-targets`.
- Pure unit tests: `RegionToken` and `RegionTokens` (form, length, no reuse); `HostVersion::parse` (`tmux 3.3a`, `tmux 3.4`, `tmux next-3.6`, `tmux master`, `tmux openbsd-7.5`, empty); `bar::render` with `clickable` at the three depths; `config::session_key_table` with `HostMouse::On`/`Off`; `config::quote_word`.
- `ScriptedHost` records `mouse` for every create, attach and `set_bars` (`host_mouse()`), as it records `host_keys()` today.
- `mod attached` rigs in `src/ui/mod.rs` drive a click as a scripted client switch.
- Real tmux runs in `tests/sessions.rs` on `HostGuard` private servers. They check the bindings with `list-keys` and run the bound command through `if-shell -F 1` for the tokens. `tests/tui_e2e.rs` sends a real click on ≥ 3.4 and asserts the fallback on < 3.4.

**Target Platform**: Linux and macOS terminals; macOS through the CI matrix.

**Project Type**: single Rust crate, the library `oxherd` and the binary `oxherd` (TUI and CLI).

**Performance Goals**: a click switch runs inside tmux with no process spawn, well within the 500 ms attach budget (SC-001). With nothing changed, the poll writes nothing (SC-007). The ranges change only the produced text, so the existing change detection covers them.

**Constraints**:
- No `unwrap`, `expect` or `panic` in library code.
- tmux is named only under `src/session_host/`. Key names, the `mouse` option and the click binding are written only in `src/session_host/config.rs`.
- Names are escaped as text before they reach any format, as before. Tokens are alphanumeric, and handles in bindings go through `escape_arg` and `quote_word`.
- The user's own tmux config is never read (`-f /dev/null` stays).

**Scale/Scope**: one developer and one attached client. Tens of sessions; one `if-shell` per visible clickable entry (the bar window keeps that number small).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.* Re-checked after Phase 1: still all pass. No violation needs a Complexity Tracking entry. The two recorded deviations are design choices, not violations.

- [x] **I. Autonomous-executable**: every acceptance scenario and SC maps to an automated test ([quickstart.md](./quickstart.md) §3). The real click runs in CI on tmux ≥ 3.4, and the container asserts the version fallback.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A7 above, each with the rejected alternative. The checks that the spec asked for (version, quoting, range support, and the C-6 pane passthrough with no host pane action) were run on a throwaway host (R1, R2, R6).
- [x] **I. Toolchain declared**: no new system tool. tmux, git and mise are already in `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: tokens, version parse, render and chain are pure functions. The host and the client are injected (`ScriptedHost`, `ScriptedClient`, `FakeTimer`). The e2e tests wait on host state with `wait_until`, not with sleeps.
- [x] **II. Terminal UI testable without a terminal**: the help line is checked on the in-memory backend. The bar is checked as produced text.
- [x] **II. Status detection on recorded samples**: N/A. No status detection changes; the bar reads statuses that the adapters already produce.
- [x] **II. tmux/git tests isolated**: the new real-tmux tests use `HostGuard` and `TmuxTestServer` (a private socket, removed on drop). No git is used.
- [x] **III. Sessions outlive the manager**: the click is resolved entirely by tmux bindings, so it works with no manager (C-11). A manager crash leaves the last bars and tables in place.
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: every change is in `src/session_host/` on the private `-L oxherd` server; `src/ui/` builds neutral data only.
- [x] **III. Atomic state; unreadable state handled**: N/A. No state change (format stays v17, FR-006).
- [x] **IV. Each session its own worktree**: N/A. No workspace is created or removed.
- [x] **IV. All-or-nothing creation**: N/A for workspaces. A failed `set_bars` changes no session and is retried at the next change, as in feature 026.
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: N/A. No file or git operation.
- [x] **IV. Case-insensitive names**: N/A. Clicks resolve by token and handle, never by name.
- [x] **V. Self-contained adapters; fake adapter default**: N/A. No adapter changes; the tests keep the fake adapter.
- [x] **V. Unknown status resolves to Working**: unchanged.
- [x] **V. No private tool APIs; tools' config untouched**: the agent's own mouse mode is left to the agent; no tool configuration is read or written.
- [x] **VI. No network, no telemetry**: no listener. The tmux version check reads local `tmux -V` output.
- [x] **VI. No credentials, prompt history or agent output stored; logs bounded**: tokens and handles only. No agent output is read.
- [x] **VI. Quick prompt verbatim**: N/A. Quick prompt is unchanged.
- [x] **VI. State readable only by the owner**: unchanged `0600` state file.
- [x] **VI. Scope fence / YAGNI**: the Detach hint, the counters, other buttons, drag and wheel stay inert (C-14). No new setting and no new crate.
- [x] **VII. Portable Rust**: tmux CLI features only (user ranges, `mouse_status_range`, `if-shell -F`, `key-table`), the same on Linux and macOS. They are gated by version, not by OS. No `cfg(target_os)`.
- [x] **VII. No panics on expected failures; typed errors**: an unparsable version gives `None` (feature off, no error). An invalid token gives no region. Host failures stay `HostFailure` as today.
- [x] **VII. No `unsafe`; single binary**: no `unsafe`; the runtime dependencies are still tmux, git and the agent tools.
- [x] **Mandatory gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets` and `cargo build --release` are listed in [quickstart.md](./quickstart.md) §1.
- [x] **Performance budgets**: the attached idle CPU (< 2 %) stays covered by `tests/budgets.rs` with Mouse on. The no-write-when-unchanged rule gets a `FakeTimer` test with clickable bars. A click switch in `tests/tui_e2e.rs` uses the existing < 500 ms wait bound.

## Project Structure

### Documentation (this feature)

```text
specs/027-activate-a-session-with-a/
├── plan.md              # This file
├── research.md          # Phase 0: R1–R11
├── data-model.md        # Phase 1: RegionToken, RegionTokens, HostVersion, HostMouse, BarEntry/SessionBar changes
├── quickstart.md        # Phase 1: validation guide
├── contracts/
│   ├── host-chain.md    # tmux argv: mouse option, click binding in the per-session table, quote_word
│   ├── status-bar.md    # range markup of @oxherd_bar, hit areas, tokens
│   └── architecture-rules.md  # the new architecture-test rule and the unchanged terminal-mode rule
├── checklists/          # from specify/clarify
└── tasks.md             # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── session_host/
│   ├── mod.rs        # HostVersion (parse, has_status_clicks); probe keeps -V output;
│   │                 #   Available { program, version }; HostMouse; CreateRequest.mouse; attach(.., mouse)
│   ├── config.rs     # MOUSE_SLOT in CHAIN; host_config(keys, theme, depth, mouse);
│   │                 #   session_key_table(.., mouse, clicks); quote_word
│   ├── bar.rs        # BarEntry.token; SessionBar.clickable; render wraps clickable entries in user ranges;
│   │                 #   session_commands passes the token→handle pairs to session_key_table
│   └── fake.rs       # ScriptedHost records mouse per create/attach/set_bars (host_mouse())
├── ui/
│   ├── session_bar.rs  # RegionToken, RegionTokens; tokens only for cycle members ≠ attached
│   ├── mod.rs          # App.region_tokens; effective HostMouse from settings + host version
│   └── help_screen.rs  # one line in the "Attached session" group
├── launch.rs         # reads `version` from SessionHostStatus::Available, passes status-click capability to App
└── diagnostics.rs    # match arm follows the new Available field (no visible change)

tests/
├── sessions.rs       # private host: mouse option, click binding via list-keys, token→handle via if-shell -F 1
├── tui_e2e.rs        # real click on ≥ 3.4; fallback asserted on < 3.4; pane passthrough
├── architecture.rs   # + mouse_option_and_click_binding_written_only_in_session_host_config
└── budgets.rs        # attached idle CPU with Mouse on
README.md             # Settings table, Mouse row
```

**Structure Decision**: single Rust crate, as for all earlier features. Changes stay in the existing directories `src/session_host/`, `src/ui/` and `tests/`, plus `src/launch.rs`, `src/diagnostics.rs` and `README.md`. No new file in `src/`. The tmux side stays in `src/session_host/` (Constitution III), and the pure token model lives beside the bar model in `src/ui/session_bar.rs`.

## Complexity Tracking

No constitution violation. Two recorded deviations from what the spec expected:

| Violation / deviation | Why Needed | Simpler Alternative Rejected Because |
|-----------------------|------------|--------------------------------------|
| The feature is off on tmux < 3.4, which includes the container's tmux 3.3a (P-A2) | tmux 3.3a has no user ranges and no `mouse_status_range` (checked, R1). The spec gives this fallback (C-7, FR-014) | A column computed by the manager cannot see clicks while the tmux client owns the terminal, and it breaks C-11 (works with no manager) |
| The real click test runs only where tmux ≥ 3.4 (CI); the container runs the fallback branch of the same test (R11) | The container's tmux is 3.3a, and installing another tmux by hand is forbidden (Constitution I) | Raising the container's tmux needs a `.autonomous.toml` image change outside this feature. The `list-keys` and `if-shell -F 1` checks of the binding still run on 3.3a, and T020a runs the real bound command against a real attached client on 3.3a (research R11), so the click path except tmux's range hit test fails first in the container. The pane passthrough (C-6, C-20) needs no 3.4 feature: it was checked on a throwaway 3.3a host (R6), and T038 runs it in the container too |

## Out of autonomous scope

- A look at the click on a real terminal and on physical macOS hardware. The click is verified through the nested client, and macOS runs in CI.
- Raising the container image's tmux to ≥ 3.4, so that the real click also runs in the container. That is an operator change to `.autonomous.toml`.
