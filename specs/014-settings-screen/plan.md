# Implementation Plan: Settings Screen and Themes

**Branch**: `feature/014-settings-screen` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/014-settings-screen/spec.md` (breakdown
`specs/autonomous/breakdown/004-personalization/001-settings-screen.md`, id 001)

## Summary

A Settings screen opens with `s` from the main screen. It lists five items: theme, bell, default
tool, default isolation, and session limit. Each change is saved at once and takes effect without
restart. A change is in force only when its save succeeded. The manager gains two color themes,
light and dark, plus "system", which follows the terminal's signal and falls back to dark.

Some parts exist already: a `Settings` struct with `bell_enabled`, a `settings` record in saved
state (version 6+), a bell that reads the setting at ring time, the `commit` pattern that applies
a change only after its save, and status rows that carry a symbol and a label (research, "What
already holds today"). This feature adds:

1. **Settings domain** (`src/settings.rs`, ST-08): `ThemeChoice`, `SessionLimit` (1 to 9999,
   default 10), `default_tool: Option<ToolId>`, `default_isolation` (default on).
2. **Saved-state format 9** (`src/store/mod.rs`, ST-09): the `settings` record holds all five
   fields, all required in version 9. Files of version 1 to 8 load with defaults for the missing
   fields and are not rewritten until the first change.
3. **Settings screen** (`src/ui/settings_screen.rs`, ST-04, ST-05, ST-10, ST-14 to ST-16):
   - a new `Mode::Settings(SettingsView)`, entered with the new `Action::Settings` on `s`;
   - pure key handling that returns `Close`, `Change(Settings)`, or `Nothing`;
   - `App::commit_settings`, the third copy of the existing commit pattern (ST-06).
4. **Themes** (`src/ui/theme.rs`, ST-01 to ST-03, ST-07):
   - two fixed palettes of four xterm-256 color pairs, each pair at least 4.5:1;
   - a paint pass applied after `render`, so plain-text snapshots stay as they are;
   - `ThemeSignal`, an injectable source, backed in production by `COLORFGBG` taken from the
     environment that launch already captures.
5. **Limit from settings** (ST-11): `Services.limit` and `SESSION_LIMIT` go. M-S-LIMIT gets the
   FR-016 text.
6. **Form defaults** (ST-12, ST-13): the new-session form preselects the default tool when it is
   installed. Its isolation switch starts at the default when isolation is available.

No new crate, no platform code, no session-host or workspace change, no `unsafe`.

Assumptions taken in planning (each is the conservative option; the rejected alternatives are in
[research.md](./research.md) and under Complexity Tracking):

- **A-ST1**: the only terminal signal is `COLORFGBG`. A terminal that does not set it gives
  "system" = dark.
- **A-ST2**: the palette values in [contracts/theme.md](./contracts/theme.md) are the plan's
  design choice (spec A-3).
- **A-ST3**: Ctrl+C does nothing while Settings is open, following the clarification "no key there
  quits the manager".
- **A-ST4**: notices keep their dismissal rule; the `s` key dismisses next-key notices like every
  browse key.
- **A-ST5**: the limit entry accepts any printable character and validates on Enter. Leading
  zeros are accepted.
- **A-ST6**: `s Settings` goes just before `q Quit` in each browse summary.
- **A-ST7**: no `NO_COLOR` handling; it is not in the spec.

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (FR-019; `tests/architecture.rs` fixes the set).

- Existing crates: `ratatui 0.30` (crossterm 0.29 backend, `TestBackend`, `Color::Indexed`),
  `serde 1`, `serde_json 1`, `rustix 1`, and dev `tempfile 3`.
- Runtime: `tmux` 3.x and `git`, unchanged. No new tmux or git command.

**Storage**: `state.json` format version 8 → **9**. The `settings` record grows from one field to
five ([contracts/state-store.md](./contracts/state-store.md)). Writes go through the existing
atomic, owner-only writer.

**Testing**: `cargo test --all-targets`. Full map: [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/settings.rs`: defaults, `ThemeChoice` cycle and parse, the `SessionLimit::parse` table.
  - `src/store/mod.rs`: format 9, defaults for versions 1 to 8, validation messages, no rewrite.
  - `src/ui/theme.rs`: contrast ≥ 4.5 for all 8 pairs, indexed 16..=255 only, `COLORFGBG`
    table, resolution table.
  - `src/ui/settings_screen.rs`: the key table, the values shown, entry validation.
  - `src/ui/form.rs`: `with_tool`, `with_isolated_default`.
  - `src/ui/keys.rs`: the `s` binding and the browse summaries.
  - `src/ui/render.rs`: Settings snapshots (80×24, small sizes, resize); themed draws, where
    every cell's pair is in the palette; symbols and labels in both themes.
  - `src/ui/mod.rs`: open and close, commit and save failure, limit from settings, form
    preselection, the bell from settings, ticks while open, no gateway call from Settings keys.
  - `src/launch.rs`: "system" at launch with `COLORFGBG` light, dark, and unset; first-run
    defaults.
- New integration test: `tests/settings.rs`, with scenarios A, B, and D of
  [quickstart.md](./quickstart.md) §3, on real tmux on a throwaway socket with fake agents.
- Extended: `tests/state_store.rs` (version-9 damaged cases, newer fixture 9 → 10) and
  `tests/budgets.rs` (Settings keys within 100 ms with 10 sessions).
- **Changed checks** (only rules that this feature changes):
  - the M-S-LIMIT text assertions in `src/ui/mod.rs`;
  - the browse summary strings in `src/ui/keys.rs` tests, and the `render.rs`, `tui_e2e.rs`, and
    `projects.rs` assertions that contain a browse summary row (about 33 lines, all of the form
    `… q Quit` → `… s Settings  q Quit`);
  - `DEFAULT_TEXT` and the written-version assertions (`8` → `9`) in `src/store/mod.rs` and
    `src/launch.rs`;
  - the newer-version fixtures (`{"version":9}` → `{"version":10}`, `supported: 8` → `9`) in
    `tests/state_store.rs` and `src/launch.rs`;
  - the two run-loop buffer snapshots: `src/ui/mod.rs`
    `run_leaves_the_screen_drawn_before_the_last_event` and the one in `src/launch.rs`. They now
    see palette styles, so they compare symbols, plus a separate assertion that the styles are
    palette pairs.

  **Allowed harness edits** (not changed checks): `rig.services.limit = 1` becomes
  a `SessionLimit` of 1 in `rig.app.settings.session_limit` in four `src/ui/mod.rs` tests. The
  `limit: 10` field goes from `src/ui/testing.rs` and `tests/budgets.rs`, and both gain a
  `theme_signal`. No expected value of these tests changes.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner,
Homebrew tmux)

**Project Type**: Single-binary terminal (TUI) application with an internal library target

**Performance Goals**:

- **Key feedback within 100 ms** (SC-001, SC-009): a Settings key does at most one state write.
  It does a `PATH` lookup only on a default-tool change. Measured by
  `tests/budgets.rs::settings_keys_within_100_milliseconds_with_10_sessions`.
- **Status change visible within 2 s with Settings open** (SC-009): the run loop ticks in every
  mode, unchanged. Checked deterministically by `ticks_continue_while_settings_open`.
- **Idle CPU under 2%, memory flat**: unchanged. Painting is one pass over the buffer per draw,
  and the signal is never polled.

**Constraints**:

- **Atomic, owner-only saved state** (constitution III, VI): only the existing `StateSink`.
- **No tool names in `src/ui/`** (architecture rule): tool cycling and display use
  `SESSION_TOOLS`, `ToolId::parse`, and `ToolId::display_name`.
- **No new environment read**: `COLORFGBG` comes from `LaunchEnv.agent_env`, which
  `from_process` already captures.
- **Determinism** (constitution II): the theme signal, the timer, the sink, and the gateways are
  all injected; no test depends on a real terminal's colors.
- **Code rules**: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; no new
  `cfg(target_os)`.

**Scale/Scope**:

- One user, up to 9999 non-Exited sessions allowed by the limit (10 by default). The budgets are
  measured at 10.
- Spec size: 4 user stories, 19 FRs, 9 SCs, 12 clarifications.
- New code (estimates):
  - about 120 lines in `src/settings.rs`;
  - about 80 lines in `src/store/mod.rs`;
  - about 200 lines in `src/ui/settings_screen.rs`;
  - about 150 lines in `src/ui/theme.rs`;
  - about 120 lines in `src/ui/render.rs` (Settings drawing and `PaintPlan`);
  - about 100 lines in `src/ui/mod.rs`;
  - about 20 lines each in `src/ui/keys.rs`, `src/ui/form.rs`, and `src/launch.rs`;
  - one new integration test file.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check passed before Phase 0 with no violation. The post-design re-check, after
research, data model, and contracts, also passed with no violation. Plan-level interpretations are
recorded under Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: cargo, tmux, git, and procps are already
  declared in `.autonomous.toml`; nothing new is needed.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-019 and SC-001 to SC-009 to named tests.
- [x] No real TTY, agent tool, network, credentials, or GUI: the tests use `TestBackend`,
  `ScriptedSignal`, `MemorySink`, `FakeTimer`, recording gateways, fake agent scripts, and a
  throwaway tmux socket.
- [x] Toolchain and system dependencies are declared: no change to `.autonomous.toml`.
- [x] Ambiguities are settled by recorded assumptions: A-ST1 to A-ST7 in the Summary and in
  research, and in Complexity Tracking.
- [x] Human-only work is kept out of tasks: see "Out of autonomous scope" below (the look of the
  themes in a real terminal, and which real terminals set `COLORFGBG`).

### II. Test-First, Deterministic Verification

- [x] Tests come before or with the code and fail first. Today:
  - `s` does nothing;
  - the format is 8;
  - `Settings` has one field;
  - the limit text names "a later release";
  - no cell has a color.

  Every new test fails before the change.
- [x] Time, polling, and processes are injected: the theme signal is a trait (`ThemeSignal`),
  ticks use `FakeTimer`, and saves use `MemorySink`. The budget test is the existing wall-clock
  exception file `tests/budgets.rs`.
- [x] The TUI is testable without a terminal: Settings and themed draws are checked on
  `TestBackend`, and keys are fed as events.
- [x] Status detection is verified against recorded samples: N/A. Detection and the samples are
  unchanged; this feature only paints the rows that status produces.
- [x] tmux and git tests use private throwaway servers and temp repositories: `tests/settings.rs`
  uses the existing host guard (dedicated socket, `kill-server` on drop) and `tempfile`
  directories.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: no change. Settings never starts or stops a session
  (K1 in [contracts/settings-screen.md](./contracts/settings-screen.md)).
- [x] Private namespace, user's tmux untouched: no new tmux usage.
- [x] Only the session host gateway talks to tmux: no change in `src/session_host/`, and
  `tests/architecture.rs` keeps guarding it.
- [x] Atomic state writes, damaged state preserved, sessions rediscovered: settings writes go
  through `write_atomic`. A version-9 file with an absent or out-of-range setting is damaged and
  goes through the existing kept-aside path.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: unchanged. The default only sets the form
  switch's starting position, and only when isolation is available.
- [x] Creation and deletion stay all-or-nothing: N/A. The create and remove paths are untouched.
- [x] Never delete outside own workspaces; never merge, rebase, or push: N/A. No workspace code
  changes.
- [x] Names that differ only by case are the same: N/A. No naming code changes.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: no adapter change. The default tool is a `ToolId`,
  and its cycle uses `SESSION_TOOLS`.
- [x] A fake adapter is the default in tests: unchanged (`FakeDetection`).
- [x] Unknown status resolves to Working: N/A. Classification is unchanged.
- [x] Status from observable output and liveness only: unchanged. The theme signal is a terminal
  setting, not tool output.

### VI. Local, Private, and Minimal

- [x] No network, no telemetry: nothing added; `no_network_code_in_src` stays green.
- [x] No credentials, prompt history, or agent output stored or logged: only the five settings
  values are saved (W3). The `COLORFGBG` value is never stored.
- [x] Saved state owner-only: the writer and permissions are unchanged.
- [x] Quick prompt uses literal input: N/A. The Quick prompt is untouched.
- [x] Scope fenced, new crates justified: no new crate. No mouse, key-binding, per-project, or
  custom-color settings (FR-019; slices 002 and 003).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS, platform differences in one module: no `cfg(target_os)` is added.
  Indexed colors and `COLORFGBG` work the same way on both, and macOS CI runs the suite.
- [x] No `unsafe`: `unsafe_code = "forbid"` is unchanged.
- [x] No panics on expected failures, typed errors, three-part messages:
  - `SessionLimit::parse` returns a `Result`;
  - the store returns typed `Damaged` errors;
  - M-SET-SAVE, M-SET-LIMIT, and M-S-LIMIT each say what happened, what was left unchanged, and
    what to do next.
- [x] Single self-contained binary: the runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands and the residue check in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task: the existing `.github/workflows/ci.yml`
  matrix.
- [x] Tests leave no residue: temporary state directories and tmux servers are removed on drop by
  the existing guards.

## Project Structure

### Documentation (this feature)

```text
specs/014-settings-screen/
├── spec.md                 # Feature specification (specify + clarify)
├── plan.md                 # This file
├── research.md             # Phase 0: what already holds; decisions ST-01 … ST-16; assumptions A-ST1 … A-ST7
├── data-model.md           # Phase 1: Settings, ThemeChoice, SessionLimit, Theme/Palette/PaintPlan/ThemeSignal, SettingsView, form, format 9
├── quickstart.md           # Phase 1: gates, requirement → test map, end-to-end scenarios A–D
├── contracts/
│   ├── settings-screen.md  # open/close, layout, values, key table, effects, messages M-S-LIMIT / M-SET-LIMIT / M-SET-SAVE, summaries
│   ├── theme.md            # palettes and contrast, paint pass, COLORFGBG parsing, resolution
│   ├── state-store.md      # format version 9, load classification, write rules
│   └── main-screen.md      # `s` binding, browse summaries, limit from settings, form preselection
├── checklists/
│   └── requirements.md     # Spec quality checklist (from specify)
└── tasks.md                # Phase 2 (/speckit-tasks; not created here)
```

There is no session-host or tool-adapter contract: neither changes.

### Source Code (repository root)

```text
src/
├── settings.rs             # CHANGED: Settings gains theme, default_tool, default_isolation, session_limit;
│                           #          ThemeChoice; SessionLimit + LimitError; defaults; unit tests
├── store/
│   └── mod.rs              # CHANGED: CURRENT_VERSION = 9; StoredSettings five fields; defaults inserted for v1–8;
│                           #          settings validation; conversions; tests
├── launch.rs               # CHANGED: no SESSION_LIMIT / Services.limit; ColorFgBg from agent_env; App.theme resolved at launch
└── ui/
    ├── mod.rs              # CHANGED: Mode::Settings; Action::Settings dispatch; settings key routing (Ctrl+C inert there);
    │                       #          commit_settings; M-SET-SAVE; limit from settings; M-S-LIMIT text; form defaults;
    │                       #          Services.theme_signal; App.theme; run loop paints after render; tests
    ├── settings_screen.rs  # NEW: SettingsView, SettingsItem, SettingsKey; key handling; value texts; M-SET-LIMIT; unit tests
    ├── theme.rs            # NEW: Theme, Brightness, Pair, Palette, PaintPlan, paint, contrast, ThemeSignal, ColorFgBg, resolve; unit tests
    ├── render.rs           # CHANGED: render returns PaintPlan; render_settings; summary_state for Settings; snapshot + themed tests
    ├── keys.rs             # CHANGED: Action::Settings on `s`; SummaryState::Settings / SettingsEntry; `s Settings` in browse summaries
    ├── form.rs             # CHANGED: SessionForm::with_tool, with_isolated_default
    └── testing.rs          # CHANGED: ScriptedSignal; services() without `limit`, with `theme_signal`

tests/
├── settings.rs             # NEW: end-to-end scenarios A, B, D (quickstart §3)
├── state_store.rs          # CHANGED: version-9 damaged cases; newer fixture 9 → 10
├── budgets.rs              # CHANGED: Settings key budget with 10 sessions; Services without `limit`
├── tui_e2e.rs              # CHANGED: browse summary strings (changed checks)
└── projects.rs             # CHANGED: browse summary strings (changed checks)
```

**Structure Decision**: keep the single Rust package at the repository root, with the library in
`src/` and integration tests in `tests/`. Every directory named above exists today: `src/`,
`src/store/`, `src/ui/`, and `tests/`. No new directory is created. The new files sit next to
their peers:

- `src/ui/settings_screen.rs` holds the Settings state and keys, like `src/ui/form.rs` does for
  the form. It is not named `settings.rs`, to avoid a clash with the crate module
  `crate::settings`.
- `src/ui/theme.rs` holds palettes and painting next to `render.rs`.
- The domain values stay in `src/settings.rs`, which already defines what the user can configure.

Nothing goes into `src/session_host/`, `src/workspace/`, `src/adapters/`, or `src/status/`.

## Out of autonomous scope

Operator work, not tasks (constitution I):

- **Look of the themes**: on a real Linux and a real macOS terminal, open oxherd in a dark and a
  light terminal profile, switch the theme in Settings, and judge whether both palettes look
  right. Contrast is already checked automatically (SC-002); this review is subjective (spec A-8).
- **Real `COLORFGBG` behavior**: check which of the terminals used (for example iTerm2, Konsole,
  rxvt, GNOME Terminal, Terminal.app) set `COLORFGBG`. Also check, inside tmux, whether the
  variable reaches oxherd. Where it does not, "system" resolves to dark by design (A-ST1). A
  richer signal (OSC 11) is a candidate for a later slice.
- **macOS CI**: confirm that the macOS job passes with the new tests.

## Complexity Tracking

No constitution principle is violated. The table records plan-level interpretations and the
simpler alternatives that were rejected (Governance; constitution I "record an explicit
assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Paint pass after `render` with a `PaintPlan` (ST-02) | FR-008 needs every cell in a palette pair; existing snapshots must not churn. | Styling each widget inside `render` changes all 65 buffer snapshots, and a missed widget leaks a default-style cell. A test-only "plain" palette would be a third color set that users never see. |
| xterm-256 indices 16..=255 (ST-01, A-ST2) | Contrast must be computable (SC-002). | ANSI 0..=15 are redefined by terminal profiles. 24-bit RGB is not rendered by older Terminal.app. |
| `COLORFGBG` as the only signal (ST-03, A-ST1) | It needs no tty round trip, is deterministic, and is injectable. | OSC 11 replies arrive through crossterm's event stream as key events while the loop runs, and need a timed raw read at launch. OS appearance settings are not the terminal's signal and need per-platform code. |
| Ctrl+C inert in Settings (A-ST3) | The clarification says no key in Settings quits the manager. | Keeping the global force-quit contradicts the clarification. Esc then `q` still quits. |
| Limit moved into `Settings` and removed from `Services` (ST-11) | FR-014: one number, changed at run time, saved. | Keeping `Services.limit` in sync with `App.settings` adds a second source of truth. |
| Entry accepts any character, validated on Enter (A-ST5) | US3-5 expects "abc" to be rejected with a message. | Dropping non-digits silently gives no feedback and does not show the message the spec tests. |
| `default_tool` cannot go back to `None` (ST-10) | Clarification 9 keeps the cycle to supported tools only. | An "automatic" value in the cycle was rejected by the clarification. |
| Four color roles, no per-status colors (ST-01) | FR-009 allows status color but does not require it. Fewer pairs are easier to check. | Per-status colors add five pairs per theme for no requirement (constitution VI, YAGNI). |
| `s Settings` before `q Quit` in browse summaries (A-ST6) | NFR-5.5 wants the key listed. Adding it at one fixed spot keeps the change mechanical. | Rewriting the summaries to fit 80 columns is outside this slice and would change more checks. |
| Two run-loop snapshots switch to symbol comparison (Changed checks) | Those draws are now themed by design. | Keeping style-equal comparison would require the run loop not to paint, which breaks FR-006. |
