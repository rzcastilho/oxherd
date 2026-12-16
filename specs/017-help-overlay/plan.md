# Implementation Plan: Help Overlay

**Branch**: `feature/017-help-overlay` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/017-help-overlay/spec.md` (breakdown
`specs/autonomous/breakdown/004-personalization/004-help-overlay.md`, id 004)

## Summary

The Help key (default `?`), bindable since 016 but inert, now opens a help overlay from the main
list in every browse state. The overlay:

- lists all fifteen actions once, in four groups (List, Project header, Session, Attached
  session), each with its current key or keys, its name, and a one-line description;
- ends with a macOS modifier-key note, shown on every platform;
- covers the list area with a bordered box titled `Help`, scrolls at 80×24 with fixed keys
  (`Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`), and closes with the Help key or `Esc`;
- is inert: every other key, the mouse, and paste do nothing; `Ctrl+C` still quits.

Every browse hint line gains `<Help key> Help` as its first pair. Nothing is saved.

Technical approach (research HO-01 … HO-14):

1. **`Mode::Help(HelpView)`** (`src/ui/mod.rs`): the Browse arm maps `Action::Help` to the new
   mode; a new arm routes presses to the view and closes on `HelpKey::Close`. Because the
   overlay is "not Browse", the existing guards make the mouse inert, keep background questions
   from replacing it, and keep `Ctrl+C` quitting — no new condition in those paths.
2. **`src/ui/help_screen.rs`** (new, pure): `HELP_GROUPS`, `description(action)`, `MACOS_NOTE`,
   `help_lines(bindings, width)` (three aligned columns with wrapping to the description column,
   narrow stacked fallback), `HelpView { top, page, last }` with `fit` and `key`, `HelpKey`.
3. **`src/ui/render.rs`**: `render_help` draws the block into the `list` slot, calls
   `view.fit`, and draws the visible slice; `summary_state` maps `Mode::Help` to
   `SummaryState::Help`; the exhaustive `Mode` matches gain the arm; `wrap` becomes
   `pub(super)`. No `scroll_to_selection`, no `selected_row` in this mode.
4. **`src/ui/keys.rs`**: `SummaryState::Help` → `↑↓ Scroll  <Help>/Esc Close`; the six browse
   summaries start with `P(Help)` before the Waiting jump pair.
5. **Tests**: unit tests per module, `render` snapshots at 80×24, 120×50, and small sizes, one
   e2e scenario in `tests/tui_e2e.rs`, one budget test in `tests/budgets.rs`; exact browse-summary
   assertions are updated (contracts/main-screen-keys.md §4).

No new crate, no `unsafe`, no `cfg`, no saved-state change, no tmux call.

Assumptions taken in planning (conservative options; rejected alternatives in
[research.md](./research.md) and Complexity Tracking):

- **A-HO1**: when the description column has fewer than 20 cells (inner width under 52 at the
  default keys, or a very long custom key text), entries switch to a stacked layout (key and name
  on one line, description indented under it) so that no text is cut (HO-05). The spec defines
  only the three-column layout.
- **A-HO2**: scroll geometry (`page`, `last`) is recorded by the draw and used by the next key
  (HO-06). A key pressed before the first draw of the overlay scrolls nothing; the run loop always
  draws first, so a user cannot hit this.
- **A-HO3**: on resize the content line index at the top is kept and clamped (HO-07); when the
  width changes, wrapping can move which text is on that line ("as near as the new size allows").
- **A-HO4**: key repeat is handled by the existing `Press`-only filter (HO-12). On terminals that
  send a held key as repeated presses, each press counts; no debounce is added.
- **A-HO5**: mouse reports stay as the setting says while the overlay is open (HO-10, the 015
  "drawn over the list" rule); events are dropped because the mode is not Browse.
- **A-HO6**: the overlay is painted with the `base` role only; no row takes the `selected` role
  (HO-11).
- **A-HO7**: a background delete re-ask that would open a question does not replace the overlay,
  the same as for an open form (HO-13).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (`tests/architecture.rs` fixes the set).
Existing: `ratatui 0.30` with `crossterm 0.29` (`Block`, `Borders`, `Paragraph`, `TestBackend`,
`KeyEvent`), `serde 1`, `serde_json 1`, `rustix 1`; dev `tempfile 3`. Runtime: `tmux` 3.x and
`git`, unchanged and not called by this feature.

**Storage**: N/A — in-memory only. `state.json` stays at format version 11; no field added
(FR-014, spec A-7).

**Testing**: `cargo test --all-targets`; full map in [quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/ui/help_screen.rs` (new): group table holds each action once; exact default lines at
    width 78; remapped and two-key texts; no-loss and no-overflow properties over widths 1–120;
    note last; key table (close, scroll, inert); Help key that is a scroll key; scroll bounds;
    `fit` clamping; no `cfg` in the file.
  - `src/ui/keys.rs`: `SummaryState::Help` text; every browse summary starts with `P(Help)`,
    with defaults and a remapped Help.
  - `src/ui/render.rs`: snapshots at 80×24 (top and end), 120×50, small sizes without panic;
    union-of-rows reachability; resize clamp; Help hint visible at 80 columns in every browse
    state.
  - `src/ui/mod.rs`: opens from every browse state and from no other mode; inert keys, mouse,
    paste; `Ctrl+C` quits; notice rule; selection, folds, and offset preserved; reopen at top;
    background ticks and bell while open; nothing written; bindings changed in Settings show
    without restart; every shown key triggers its action (SC-002); `Repeat` does not close.
- Integration tests:
  - `tests/tui_e2e.rs`: `help_overlay_opens_and_closes_in_the_real_terminal` (quickstart §3).
  - `tests/budgets.rs`: `help_keys_within_100_milliseconds_with_10_sessions`.
- **Changed checks** (only the rule this feature changes — browse hint lines start with
  `P(Help)`): exact browse-summary and screen assertions in `src/ui/keys.rs`, `src/ui/render.rs`,
  `src/ui/mod.rs`, `src/launch.rs`, `tests/projects.rs`, `tests/tui_e2e.rs`, and
  `tests/common/mod.rs` (`SCREEN_40X7`, `SCREEN_50X7`). The 016 exact-text test of `Help → nothing`
  (`every_rebound_action_acts_on_new_key_not_old` skips Help; `acted(Help)` is `false`) gains a
  Help case that checks the overlay opens on the new key and not on the old one.
- **Unchanged checks that must stay green**: every non-browse summary text; Settings and key
  section snapshots; `wants_mouse_is_the_setting_and_not_settings_or_the_final_output` (plus a
  Help case returning the setting); existing `Ctrl+C` tests; `bindings_are_identical_on_both_platforms`.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner).
One content table and one key naming, no platform branch; the macOS note is plain text shown on
both.

**Project Type**: single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- **Key feedback within 100 ms** (FR-013, SC-001, SC-007): opening builds ~30 short lines and
  draws one block; a scroll key is integer arithmetic plus one draw. Measured by
  `tests/budgets.rs::help_keys_within_100_milliseconds_with_10_sessions`.
- **Status change visible within 2 s** and **attach/detach within 500 ms**: ticks run unchanged
  while the overlay is open; attach cannot start from the overlay. Existing budget tests stay green.
- **Idle CPU under 2%**: `next_wake` is unchanged; the overlay adds no timed wake.

**Constraints**:

- The overlay must never let an action through (US4, FR-007): enforced by the separate mode, not
  by filtering inside Browse.
- The list state (`selected`, `folded`, `offset`) must be identical after close (FR-006): the
  overlay draw does not call `scroll_to_selection`.
- Determinism (Constitution II): no timer read, no randomness; snapshot tests use `TestBackend`.
- Code rules: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; all index arithmetic is
  saturating or clamped (sizes down to 0×0).

**Scale/Scope**:

- One user; 15 entries; 4 groups; 1 note; 30 content lines at 80×24 with defaults.
- Spec: 4 user stories, 14 FRs, 8 SCs, 10 clarifications.
- New code (estimates), plus tests:

  | File | Lines |
  |---|---|
  | `src/ui/help_screen.rs` (new) | 200 |
  | `src/ui/render.rs` | 50 |
  | `src/ui/mod.rs` | 25 |
  | `src/ui/keys.rs` | 20 |

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check before Phase 0 passed with no violation. The re-check after research, data
model, contracts, and quickstart also passed with no violation. Plan-level interpretations are in
Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: Rust code and tests only; cargo, tmux,
  git, and procps are already declared in `.autonomous.toml`.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-014 and SC-001 to SC-008 to named tests.
- [x] No test needs a person, a real TTY, an agent tool, the network, credentials, or a GUI:
  `TestBackend`, scripted events, `FakeTimer`, `MemorySink`, scripted host, fake agent, and a
  throwaway tmux pane for the e2e scenario.
- [x] Toolchain and system dependencies declared: `.autonomous.toml` does not change.
- [x] Ambiguities settled by recorded assumptions: A-HO1 to A-HO7 (Summary, research,
  Complexity Tracking).
- [x] Human-only work kept out of tasks: see "Out of autonomous scope" (spec A-9).

### II. Test-First, Deterministic Verification

- [x] Tests are written first and fail before the change: today the Help key does nothing,
  `help_screen.rs` does not exist, and browse summaries do not start with `? Help`. The only
  guards that pass before and after are the unchanged-text checks listed under Testing; they are
  existing tests, not new ones.
- [x] Time is injected: the overlay reads no clock; the budget test follows the existing
  `tests/budgets.rs` pattern.
- [x] The TUI is testable without a terminal: overlay snapshots come from `TestBackend` draws;
  events are fed directly as `Event::Key`, `Event::Mouse`, `Event::Paste`, `Event::Resize`.
- [x] Status detection verified against recorded samples: N/A — detection and samples are
  untouched; the overlay only reads statuses through the existing list.
- [x] tmux and git tests use private throwaway servers and temp repositories: the one e2e test
  uses the existing `TmuxTestServer` and `TempEnv` guards.

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged; the overlay starts, stops, or attaches
  nothing (FR-011).
- [x] Private namespace; user's tmux untouched: N/A — the feature makes no tmux call.
- [x] Only the session host gateway talks to tmux: no tmux text is added outside
  `src/session_host/`; `tests/architecture.rs::tmux_is_named_only_under_session_host` keeps
  guarding.
- [x] Atomic state writes; damaged state preserved; sessions rediscovered: N/A — the overlay
  writes no state (`the_overlay_writes_nothing`); with damaged state it shows the defaults in
  force.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: N/A — the overlay never creates a session.
- [x] Creation and deletion all-or-nothing: N/A — no workspace operation can start from the
  overlay (Delete is inert there).
- [x] Never delete outside own workspaces; never merge, rebase, or push: N/A — no workspace code
  changes.
- [x] Names differing only by case are the same: N/A — no path or name handling changes.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A — no adapter changes.
- [x] A fake adapter is the default in tests: unchanged; the e2e scenario uses the fake agent.
- [x] Unknown status resolves to Working: N/A — classification unchanged.
- [x] Status from observable output and liveness only: N/A — no status logic changes.

### VI. Local, Private, and Minimal

- [x] No network and no telemetry: nothing added; opening, scrolling, and closing are not
  recorded (spec A-7); `no_network_code_in_src` stays green.
- [x] No credentials, prompt history, or agent output stored or logged: the overlay shows only
  fixed text and key names.
- [x] Saved state is owner-only: unchanged; nothing is written.
- [x] Quick prompt uses literal input: N/A — Quick prompt cannot open from the overlay and its
  input is unchanged.
- [x] Scope is fenced and new crates are justified: no new crate. Out of scope per FR-014:
  search, tutorial, filtering, external documentation links, binding editing from the overlay,
  mouse wheel scrolling (spec A-3).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS: one table, no `cfg`; the macOS note is shown on both; the macOS CI job runs
  the whole suite.
- [x] No `unsafe`: `unsafe_code = "forbid"` unchanged.
- [x] No panics on expected failures: saturating and clamped arithmetic for every size down to
  0×0 (`help_overlay_draws_at_small_sizes_without_panic`); no `unwrap`/`expect` in library code
  (clippy lints deny them). The overlay has no error path and no user-facing error message.
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands and the residue check in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task, through the existing CI matrix.
- [x] Tests leave no residue: unit tests create nothing on disk; the e2e test uses the existing
  drop guards.

## Project Structure

### Documentation (this feature)

```text
specs/017-help-overlay/
├── spec.md                  # Feature specification (specify + clarify)
├── plan.md                  # This file
├── research.md              # Phase 0: what already holds; decisions HO-01 … HO-14; operator notes
├── data-model.md            # Phase 1: HelpGroup, HelpEntry, content lines, HelpView, HelpKey, Mode, SummaryState
├── quickstart.md            # Phase 1: gates, requirement → test map, e2e scenario
├── contracts/
│   ├── help-overlay.md      # opening, key table, exact content at 80×24, drawing, key summary
│   └── main-screen-keys.md  # amends 016: Help dispatch, hint lines with the Help pair first
├── checklists/
│   └── requirements.md      # Spec quality checklist (from specify)
└── tasks.md                 # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
└── ui/
    ├── help_screen.rs       # NEW: HELP_GROUPS, description, MACOS_NOTE, help_lines, HelpView (top/page/last,
    │                        #      new/fit/key), HelpKey; unit tests
    ├── keys.rs              # CHANGED: SummaryState::Help; P(Help) first in the six browse summaries; tests
    ├── render.rs            # CHANGED: render_help into the list slot; Mode::Help arms; summary_state; wrap made
    │                        #          pub(super); snapshots; updated browse-summary assertions
    ├── mod.rs               # CHANGED: `pub mod help_screen`; Mode::Help(HelpView); Browse arm opens it; Help arm
    │                        #          routes keys; tests; updated browse-summary assertion
    └── testing.rs           # CHANGED (harness only, if needed): helpers for PageUp/PageDown/Home/End presses
src/launch.rs                # CHANGED (test only): empty-screen summary row assertion

tests/
├── tui_e2e.rs               # CHANGED: help_overlay_opens_and_closes_in_the_real_terminal; SUMMARY_* constants
├── budgets.rs               # CHANGED: help_keys_within_100_milliseconds_with_10_sessions
├── projects.rs              # CHANGED (assertions only): SUMMARY_BROWSE, SUMMARY_EMPTY
└── common/mod.rs            # CHANGED (goldens only): SCREEN_40X7, SCREEN_50X7
```

**Structure Decision**: keep the single Rust package at the repository root, library in `src/`,
integration tests in `tests/`. Every directory named above exists today: `src/`, `src/ui/`,
`tests/`, and `tests/common/`. No new directory is created.

- The one new file, `src/ui/help_screen.rs`, sits beside its peers `src/ui/settings_screen.rs` and
  `src/ui/bindings_screen.rs`, which hold the pure, table-testable logic of the other full-area
  views.
- The key summary stays in `src/ui/keys.rs`, which owns every summary text.
- Drawing stays in `src/ui/render.rs`; dispatch stays in `src/ui/mod.rs`.
- Nothing goes into `src/store/`, `src/session_host/`, `src/workspace/`, `src/adapters/`, or
  `src/status/`.

## Out of autonomous scope

Operator work, not tasks (Constitution I, spec A-9):

- **Real-terminal key delivery**: on a physical macOS terminal (Terminal.app, iTerm2) and on the
  Linux terminals the persona uses, check that `?`, `Esc`, `PageUp`, `PageDown`, `Home`, and `End`
  reach the manager while the overlay is open, and whether the macOS note's advice (Option as Alt)
  is needed for the `Alt+x` keys the overlay may name.
- **Readability**: whether the layout and descriptions read well (subjective UX review).
- **macOS CI**: confirm the macOS job passes, including the new e2e scenario.

## Complexity Tracking

No constitution violation. The table records plan-level interpretations and the simpler
alternatives that were rejected (Governance; Constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| New `Mode::Help` variant (HO-01) | Every "not Browse" rule (mouse, background questions, dispatch) then covers the overlay with no new condition. | A flag beside `Mode::Browse` needs a second check in each Browse-only path; one miss lets Stop or Delete through the overlay. |
| Pure logic in `src/ui/help_screen.rs` (HO-02) | Table-testable without a frame, as `settings_screen.rs` and `bindings_screen.rs`. | Everything in `render.rs` leaves the key and scroll tables testable only through snapshots. |
| Narrow stacked layout below a 20-cell description column (A-HO1, HO-05) | FR-003 forbids cutting an entry; at 40 columns or with long custom keys the three columns leave the description no room. | Clipping or shrinking the name column cuts text; the no-loss property test would fail. |
| Draw records `page` and `last`; keys use them (A-HO2, HO-06) | The key handler has no frame; PageDown and End need the visible height and content length. | Recomputing the layout in the key handler duplicates the layout code and needs a stored terminal size. |
| Resize keeps the top line index, clamped (A-HO3, HO-07) | The spec's rule; exact for height changes. | Anchoring to an entry and wrapped piece adds state for a case the spec allows to be approximate. |
| Mouse reports unchanged in the overlay (A-HO5, HO-10) | Keeps the wheel inert (with reports off, terminals turn it into arrow keys that would scroll) and follows the 015 "drawn over the list" rule. | Turning reports off like Settings makes the wheel scroll the overlay, against US4. |
| `base` role only (A-HO6, HO-11) | Spec allows only existing roles; painting is per row. | Painting headings `selected` reads as a selection the overlay does not have. |
| Overlay not replaced by a background question (A-HO7, HO-13) | Keeps the overlay open until the user closes it; same rule as open forms. | Replacing it makes the user's next key answer a question they never saw. |
| No debounce for held keys (A-HO4, HO-12) | Release and Repeat are already dropped; legacy repeats are indistinguishable from presses. | A time-based debounce reads the clock on every key and can swallow a deliberate second press. |
| Help pair first in browse hint lines (spec A-6, HO-09) | Only position visible at 80 columns in every browse state; changes the exact-text tests listed in contracts/main-screen-keys.md §4. | Before Quit (014 pattern) is off screen on three browse rows at 80 columns. |
