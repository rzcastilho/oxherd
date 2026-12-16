# Implementation Plan: Adaptive Layout for Small Terminals

**Branch**: `feature/018-adaptive-layout` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/018-adaptive-layout/spec.md` (breakdown
`specs/autonomous/breakdown/004-personalization/005-adaptive-layout.md`, id 005)

## Summary

Below 30×6 the main list in its browse state is replaced by one centered message,
`Window too small. Enlarge it to at least 30×6 (now <w>×<h>). Press <quit key> to quit.`, and the
list comes back on the first draw at 30×6 or more with the same selection, folds, and scroll
position. While the message shows, only Quit and `Ctrl+C` act; background work goes on. The 005
narrowing rules become a tested contract at every width from 30 to 200, with two new steps
(`  stopping…`, then ` reduced status`, give way after the name is `…`). Short windows keep one
list row and the key summary. Resize while attached is proven end to end.

Technical approach (research AL-01 … AL-16):

1. **Minimum size in one place** (`src/ui/render.rs`): `MIN_WIDTH = 30`, `MIN_HEIGHT = 6`,
   `below_minimum(area)`; the message text formats the same constants (AL-01, FR-016).
2. **Message in `render`** (AL-02, AL-04): when `app.mode == Mode::Browse` and the frame is below
   the minimum, `render` resets `app.drawn`, sets `app.too_small = true`, draws
   `enlarge_message(..)` wrapped with `wrap`, centered, clipped, and returns
   `PaintPlan { selected_row: None, notice_rows: 0..0, summary_row: None }`. Every other draw sets
   `app.too_small = false`. Other modes are untouched (FR-015).
3. **Input gate** (`src/ui/mod.rs`, AL-03): `handle_key`'s Browse arm returns right after the
   Quit check when `too_small` is set (before `dismiss_notices`); `handle_mouse` returns in Browse
   when it is set. `Ctrl+C` is unchanged.
4. **`PaintPlan.summary_row: Option<u16>`** (`src/ui/theme.rs`, AL-05): the message paints `base`
   only.
5. **One width measure** (AL-06): `cells(text)` sums ratatui's `CellWidth::cell_width` over
   grapheme clusters, exactly as `Buffer::set_stringn` draws. `fits`, `truncate_name`,
   `header_line`, `wrap`, `split_at_width` (now cluster-based), `render_hint`, and the message
   centering use it. Fixes halfwidth katakana sound marks, which `Span::width` counts as 0 but the
   buffer draws as 1.
6. **FR-004 steps in `session_line`** (AL-07): after the name is `…`, drop `  stopping…`, then
   ` reduced status`, re-cutting the name each time. Every session row fits at 30 columns.
7. **Row budget in Browse** (AL-09): notice lines are capped at `height - 2` so the list keeps one
   row and the key summary its row (FR-017).
8. **Tests**: a `mod adaptive` of contract and property tests in `render.rs`, a `mod too_small` in
   `mod.rs`, two new e2e tests and one extended e2e test in `tests/tui_e2e.rs`; 40 existing
   render tests that draw Browse below 30×6 are moved to the smallest size that keeps their
   intent (AL-12).

No new crate, no `unsafe`, no `cfg`, no setting, no saved-state change, no log, no tmux call.

Assumptions taken in planning (conservative options; rejected alternatives in
[research.md](./research.md) and Complexity Tracking):

- **A-AL1**: the key gate reads a flag recorded by the last draw (`App.too_small`), not a stored
  terminal size (AL-03). The run loop always draws before reading an event, so the flag matches
  the screen the user saw.
- **A-AL2**: the width measure changes from `Span::width` to the buffer's per-cluster measure for
  list rows, headers, the hint, and `wrap` (AL-06). Output is identical for ASCII, CJK, emoji, and
  combining marks; only strings with halfwidth sound marks (U+FF9E/U+FF9F) change, and they now
  match what the terminal draws. `src/ui/input.rs` keeps its own measure.
- **A-AL3**: the FR-017 notice cap applies in Browse only; other modes keep their layout (AL-09).
- **A-AL4**: a background change from Browse to another mode while the message shows happens as
  today, and that mode's own layout applies (AL-13).
- **A-AL5**: in session rows a branch drops whole before the name is cut, so it is never shown
  partly; FR-006 holds for branches through FR-002 (AL-14).
- **A-AL6**: tests that check narrowing below 30 columns through a draw keep their intent by
  calling `session_line` / `unassigned_line` directly at that width, or move to ≥ 30×6 (AL-12).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: no new or changed crates (`tests/architecture.rs` fixes the set to
`ratatui`, `rustix`, `serde`, `serde_json`). Used: `ratatui 0.30.2` (`Paragraph`, `Rect`,
`TestBackend`, `Span::styled_graphemes`, `buffer::CellWidth` from `ratatui-core 0.1.2`),
`crossterm` events through ratatui. Runtime: `tmux` 3.x and `git`, unchanged.

**Storage**: N/A — in-memory only. `state.json` keeps its format version; `App.too_small` is not
saved (FR-020).

**Testing**: `cargo test --all-targets`; requirement → test map in
[quickstart.md](./quickstart.md) §2.

- Unit tests:
  - `src/ui/render.rs` `mod adaptive` (new): row ladder at every width 30–200 (SC-001, SC-002),
    exact worked example, FR-004 steps, flags kept, headers, Unassigned rows, wide-text corpus,
    `cells` equals buffer columns, cluster-safe cuts and wraps, minimum predicate, message text and
    placement at 29×24, 30×5, 10×2, 1×1, 0×0, Quit key in force, empty-state replacement, paint
    plan, other modes below the minimum, short-window selection, preview, notice budget, summary
    clipping.
  - `src/ui/mod.rs` `mod too_small` (new): restore keeps selection, folds, offset (SC-003); keys
    other than Quit inert, notices kept, no host call (SC-004); Quit and `Ctrl+C` quit; mouse
    inert; ticks and bell continue; run loop with resizes writes no state (SC-007).
  - `src/ui/theme.rs`: `summary_row: None` paints no summary role; existing tests use `Some`.
- Integration tests (`tests/tui_e2e.rs`):
  - `resize_while_attached_reaches_the_agent` (extended): attach at 80×24, resize to 100×30 and
    50×20, sizes `29 100` and `19 50` each within `ATTACH_BUDGET` (500 ms) measured around
    `wait_until`; detach lays out for 50×20 (SC-005).
  - `detach_below_the_minimum_shows_the_enlarge_message` (new): US4-3.
  - `enlarge_message_replaces_and_restores_the_list_in_the_real_terminal` (new): US2 in a real
    tmux pane; `state.json` byte-identical (SC-007).
- **Changed checks** (spec A-2: a Browse draw below 30×6 now shows the message). All in
  `src/ui/render.rs`; nothing outside it breaks (full scan of `src/` and `tests/`):
  - helpers `session_row_at` and `isolated_row_at` draw at height 4 → height 6 (same row index
    asserted). Callers at widths ≥ 30 keep their exact expected rows:
    `a_row_that_fits_with_its_tool_keeps_everything`, `a_row_one_column_short_drops_the_tool_first`,
    `then_the_name_is_cut_to_a_prefix_and_an_ellipsis`,
    `at_30_columns_the_name_takes_all_the_room_after_the_head`,
    `an_exited_row_has_the_hollow_symbol_and_the_same_columns`,
    `a_workspace_row_shows_the_branch_and_a_removed_one_says_so_at_100_columns`,
    `a_stopping_workspace_row_keeps_its_marker_after_the_branch`,
    `the_time_column_is_dropped_first_when_the_row_is_too_wide`, `stopping_marker_with_live_label`.
  - callers below 30 columns (`a_wide_name_is_never_split_by_the_cut` at 24,
    `a_workspace_row_drops_the_tool_then_the_location_then_cuts_the_name` and
    `a_project_dir_row_follows_the_one_narrowing_order_at_40_and_24_columns` at 24): the 24-column
    case calls `session_line` directly with the same expected string (FR-021: steps 1–5 are
    unchanged; none of these rows carries `  stopping…` or ` reduced status`, so steps 6–7 do not
    apply — if one does, the expectation follows contracts/row-layout.md §2); the draw at 24
    columns is covered by the message tests.
  - heights 1–5 at widths ≥ 30 → the same width at height 6, with the asserted rows unchanged
    (row scrolling tests recompute the expected offset for the taller list, keeping the
    "selection stays visible / offset clamps" intent):
    `a_folded_header_still_shows_its_counts` (80×3), `rows_start_at_the_offset` (110×3),
    `a_header_wider_than_the_screen_is_clipped_and_never_wraps` (30×4),
    `a_long_name_is_truncated_with_an_ellipsis_at_110_columns` (110×4),
    `at_80_columns_the_name_is_an_ellipsis_and_the_row_is_clipped` (80×2),
    `a_name_that_fits_exactly_is_not_truncated` (88×2),
    `a_wide_character_is_never_split_by_the_cut` (99×2),
    `scrolling_down_then_up_moves_the_window_one_row_per_step` (110×4),
    `growing_the_window_clamps_the_offset_back` (110×4 → 110×8),
    `shrinking_the_window_keeps_the_selection_visible` (110×8 → 110×3),
    `scrolling_counts_session_rows_and_moves_one_row_per_step` (110×4),
    `folding_shrinks_the_rows_and_clamps_the_offset` (110×4),
    `a_selected_session_row_is_marked_and_its_header_is_not` (110×5),
    `an_exited_session_row_uses_the_hollow_symbol` (110×4),
    `the_sessions_of_a_folded_project_are_not_drawn` (110×4),
    `a_folded_project_header_still_shows_its_counts_after_a_header_click` (110×4, mouse),
    `a_stopping_row_adds_the_marker_after_project_dir` (110×5),
    `a_stopping_row_at_30_columns_keeps_the_marker_and_cuts_the_name` (30×4),
    `counts_of_an_unfolded_and_a_folded_group_come_from_the_session_records` (110×5),
    `no_sessions_shows_only_for_a_project_with_no_session_record` (110×3),
    `the_summary_follows_the_selected_row` (110×5),
    `folded_header_shows_waiting_marker` (100×4),
    `missing_comes_first_after_the_name_and_survives_a_cut_name` (140×3, 115×3),
    `an_available_project_header_has_no_missing_word` (100×4),
    `the_waiting_marker_comes_before_no_isolation_and_costs_the_name_first` (100×4, 90×4),
    `preview_shrinks_before_rows_hide` (60×4 step → 60×6 with one more session row so the preview
    still has to shrink), `preview_lines_are_cut_with_an_ellipsis_to_the_list_width` (16×5 → 30×7,
    expected cut recomputed for 30 columns).
  - `a_list_area_of_height_zero_draws_no_header_and_keeps_the_selection` (110×1): becomes a
    message test (110×1 is below the minimum): the screen is the message, selection kept.
  - `settings_the_final_output_the_hint_and_a_zero_height_list_leave_it_empty` (60×1 case): keeps
    passing because the message path also resets `app.drawn`; its comment is updated to say the
    60×1 draw is now the message.
  - Pass but check nothing at the small size, so moved to height 6 to keep their meaning:
    `unfolded_header_has_no_marker`, `a_folded_header_without_a_waiting_session_has_no_marker`,
    `key_summary_unchanged_for_missing_project` (100×4); `resize_keeps_selection` (20×4 step
    asserts the message, then the selection after restore); `no_control_character_reaches_the_buffer`
    (12×10 → 30×10); `themed::themed_cells_use_only_palette_pairs` (20×6 → 30×6).
  - `PaintPlan` literals in `src/ui/theme.rs` tests and `src/ui/mod.rs` (`summary_row`) and
    `notice_and_summary_rows_take_their_roles` in `render.rs` wrap the row in `Some`.
- **Unchanged checks that must stay green**: every test of a non-Browse mode at small sizes (Help
  `draw_text` sizes down to 0×0, Settings and key-bindings at 20×6 and 80×1–5, FinalOutput at
  50×3–100×4, `tests/exited_output.rs` `screen(100, 4)`); every `src/ui/mod.rs` test (all ≥ 40×7);
  `src/launch.rs` (60×9); all `tests/*.rs` screens (≥ 40×7); `SCREEN_40X7`, `SCREEN_50X7`.

**Target Platform**: Linux (the `autonomous` container) and macOS (CI `macos-latest` runner). No
platform branch: sizes, text, and width measure are the same on both.

**Project Type**: single-binary terminal (TUI) application with an internal library target.

**Performance Goals**:

- **Key feedback within 100 ms**: the message is one wrap of a ~80-character string; a gated key
  returns before any work. Existing budget tests in `tests/budgets.rs` stay green.
- **Attach/detach within 500 ms** (SC-005): measured in the extended e2e test around the bounded
  `wait_until` helper, with the existing `ATTACH_BUDGET`.
- **Status change visible within 2 s**, **idle CPU under 2%**: `tick` and `next_wake` are
  unchanged; the message adds no timed wake.
- `cells` walks grapheme clusters once per measured string; rows are measured at most nine times
  each per draw (seven ladder steps plus cuts), about 1 µs per row at 10 sessions.

**Constraints**:

- Nothing may act on a row the user cannot see (US2-3, FR-013): the gate sits before
  `dismiss_notices` and every Browse action; `app.drawn` is empty while the message shows.
- The list state (`selected`, `offset`, `folded`) must be identical after restore (FR-012): the
  message path does not call `scroll_to_selection`.
- Determinism (Constitution II): no clock read in layout; snapshots use `TestBackend`; e2e waits
  use `wait_until` (no fixed sleep).
- Code rules: no `unsafe`; no `unwrap`/`expect`/`panic` in library code; all size arithmetic
  saturating, down to 0×0.

**Scale/Scope**:

- One user; up to ~10 sessions in budgets; widths 30–200 in property tests.
- Spec: 4 user stories, 21 FRs, 7 SCs, 17 clarifications.
- New code (estimates), plus tests:

  | File | Lines |
  |---|---|
  | `src/ui/render.rs` | 90 (constants, `below_minimum`, `enlarge_message`, `render_enlarge`, `cells`, FR-004 steps, notice cap, measure swaps) |
  | `src/ui/mod.rs` | 15 (`too_small` field and init, two guards) |
  | `src/ui/theme.rs` | 5 (`Option<u16>`) |

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

The initial check before Phase 0 passed with no violation. The re-check after research, data
model, contracts, and quickstart also passed with no violation. Plan-level interpretations are in
Complexity Tracking.

### I. Autonomous-Executable Work

- [x] Every task is agent-completable in the container: Rust code and tests only; cargo, tmux, and
  git are already declared in `.autonomous.toml`.
- [x] Every acceptance criterion maps to an exit-code check: [quickstart.md](./quickstart.md) §2
  maps FR-001 to FR-021 and SC-001 to SC-007 to named tests; SC-006 is covered by the 80×24 and
  30-column renders in `rows_fit_at_every_width_from_30_to_200` and the worked example.
- [x] No test needs a person, a real TTY, an agent tool, the network, credentials, or a GUI:
  `TestBackend`, scripted events, `FakeTimer`, `MemorySink`, `RecordingBell`, scripted host, and a
  throwaway tmux pane with a fake agent script for the e2e tests.
- [x] Toolchain and system dependencies declared: `.autonomous.toml` does not change.
- [x] Ambiguities settled by recorded assumptions: A-AL1 to A-AL6 (Summary, research, Complexity
  Tracking).
- [x] Human-only work kept out of tasks: see "Out of autonomous scope".

### II. Test-First, Deterministic Verification

- [x] Tests are written first and fail before the change: today Browse at 29×6 draws the list
  (message tests fail), keys act below the minimum (gate tests fail), `Working reduced status` at
  30 columns is clipped (FR-004 tests fail), five notices at 80×6 hide the list (budget test
  fails), and `ｶﾞｲﾄﾞ` measures 3 (`cells` test fails). Contract tests of already-built narrowing
  pass before and after by design; they guard FR-021.
- [x] Time is injected: layout reads no clock; the bell test uses `FakeTimer`; the e2e budget check
  measures around `wait_until`, with no fixed sleep.
- [x] The TUI is testable without a terminal: all layout and message checks draw into
  `TestBackend`; events are fed as `Event::Key`, `Event::Mouse`, `Event::Resize`.
- [x] Status detection verified against recorded samples: N/A — detection and samples are
  untouched; this slice only lays out rows.
- [x] tmux and git tests use private throwaway servers and temp repositories: the e2e tests use the
  existing `AttachRun` (`TmuxTestServer`, `HostGuard`, `TempEnv` guards).

### III. Sessions Outlive the Manager

- [x] Sessions run in tmux, never in oxherd: unchanged; Quit from the message leaves every session
  running (`quit_and_ctrl_c_quit` asserts no stop call).
- [x] Private namespace; user's tmux untouched: N/A — the feature adds no tmux call; resizes reach
  the agent through the existing private-socket client.
- [x] Only the session host gateway talks to tmux: no tmux text added outside
  `src/session_host/`; `tests/architecture.rs` keeps guarding.
- [x] Atomic state writes; damaged state preserved; sessions rediscovered: N/A — nothing new is
  written; SC-007 asserts the state file is byte-identical across resizes.

### IV. Isolated and Safe Workspaces

- [x] Each session gets its own worktree and branch: N/A — no session or workspace is created.
- [x] Creation and deletion all-or-nothing: N/A — no workspace operation; Delete and New session
  are inert while the message shows.
- [x] Never delete outside own workspaces; never merge, rebase, or push: N/A — no workspace code
  changes.
- [x] Names differing only by case are the same: N/A — no path or name handling changes.

### V. Self-Contained Tool Adapters

- [x] One adapter per tool behind one trait: N/A — no adapter changes; the row reads
  `reduced_status` from the adapter as today.
- [x] A fake adapter is the default in tests: unchanged; the e2e tests use the fake agent.
- [x] Unknown status resolves to Working: N/A — classification unchanged.
- [x] Status from observable output and liveness only: N/A — no status logic changes.

### VI. Local, Private, and Minimal

- [x] No network and no telemetry: nothing added; `no_network_code_in_src` stays green.
- [x] No credentials, prompt history, or agent output stored or logged: no log line added; preview
  lines stay sanitized and are only cut.
- [x] Saved state is owner-only: unchanged; nothing new is written.
- [x] Quick prompt uses literal input: N/A — Quick prompt input is unchanged and cannot open while
  the message shows.
- [x] Scope is fenced and new crates are justified: no new crate (`CellWidth` comes from ratatui's
  public API). No setting, no column choice or order (FR-020).

### VII. Portable, Disciplined Rust

- [x] Stable Rust with pinned edition and toolchain: unchanged.
- [x] Linux and macOS: no `cfg`; same code path; the macOS CI job runs the whole suite.
- [x] No `unsafe`: `unsafe_code = "forbid"` unchanged.
- [x] No panics on expected failures: saturating arithmetic for every size down to 0×0
  (`message_is_clipped_down_to_zero`); no `unwrap`/`expect` in library code (clippy denies them);
  no new error path or user-facing error.
- [x] Single self-contained binary: runtime dependencies stay tmux, git, and the agent tools.

### Quality gates and workflow

- [x] The mandatory gates are runnable by the agent: the four commands in
  [quickstart.md](./quickstart.md) §1.
- [x] macOS verification runs in CI, not as a task, through the existing CI matrix.
- [x] Tests leave no residue: unit tests create nothing on disk; e2e tests use the existing drop
  guards.

## Project Structure

### Documentation (this feature)

```text
specs/018-adaptive-layout/
├── spec.md                  # Feature specification (specify + clarify)
├── plan.md                  # This file
├── research.md              # Phase 0: what already holds; decisions AL-01 … AL-16; unknowns; operator notes
├── data-model.md            # Phase 1: window size, minimum size, enlarge message, App.too_small, PaintPlan,
│                            #          cells, row parts, row budget
├── quickstart.md            # Phase 1: gates, requirement → test map, e2e scenario
├── contracts/
│   ├── enlarge-message.md   # when the message shows, text, placement, paint, input, restore, short windows,
│   │                        # resize while attached
│   └── row-layout.md        # width measure, session row ladder with FR-004 steps, Unassigned, headers,
│                            # preview, wide text
├── checklists/
│   └── requirements.md      # Spec quality checklist (from specify)
└── tasks.md                 # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
└── ui/
    ├── render.rs            # CHANGED: MIN_WIDTH, MIN_HEIGHT, below_minimum, enlarge_message, render_enlarge,
    │                        #          cells; Browse early return; notice cap; FR-004 steps in session_line;
    │                        #          measure swaps in fits/truncate_name/header_line/wrap/split_at_width/
    │                        #          render_hint; `mod adaptive` tests; 40 moved tests
    ├── mod.rs               # CHANGED: App.too_small (+ init in App constructors); guards in handle_key (Browse)
    │                        #          and handle_mouse; `mod too_small` tests; PaintPlan literal
    └── theme.rs             # CHANGED: PaintPlan.summary_row: Option<u16>; paint skips None; tests

tests/
└── tui_e2e.rs               # CHANGED: resize_while_attached_reaches_the_agent extended;
                             #          detach_below_the_minimum_shows_the_enlarge_message;
                             #          enlarge_message_replaces_and_restores_the_list_in_the_real_terminal
```

**Structure Decision**: keep the single Rust package at the repository root, library in `src/`,
integration tests in `tests/`. Every directory named above exists today: `src/`, `src/ui/`, and
`tests/`. No new file and no new directory is created.

- The size rule, the message, and the width measure go in `src/ui/render.rs`, which already owns
  every main-screen layout rule (`HINT`, `PREVIEW_INDENT`, `PANEL_LIST_ROWS`, `wrap`,
  `truncate_name`).
- The input gate goes in `src/ui/mod.rs`, next to the existing Browse dispatch and mouse guard.
- `PaintPlan` stays in `src/ui/theme.rs`.
- Nothing goes into `src/store/`, `src/session_host/`, `src/workspace/`, `src/adapters/`,
  `src/status/`, or `src/settings.rs`.

## Out of autonomous scope

Operator work, not tasks (Constitution I):

- **Real-terminal resize**: on physical macOS terminals (Terminal.app, iTerm2) and the Linux
  terminals the persona uses, drag-resize across 30×6 and check that the message and the list swap
  cleanly, including inside tmux or editor side panes.
- **Readability**: whether the message reads well at 29×6 and 10×2, and whether rows at 30 columns
  are pleasant to scan (subjective UX review).
- **macOS CI**: confirm the macOS job passes, including the new e2e tests.

## Complexity Tracking

No constitution violation. The table records plan-level interpretations and the simpler
alternatives that were rejected (Governance; Constitution I "record an explicit assumption").

| Decision / assumption | Why needed | Simpler alternative rejected because |
|---|---|---|
| Message decided in `render` for `Mode::Browse` (AL-02) | The size and the mode are both known there on every draw; other modes stay untouched (FR-015). | A `Mode::TooSmall` needs render to change the mode on resize and every Browse-only path to learn a new mode. |
| `App.too_small` recorded by the draw (A-AL1, AL-03) | The key handler has no frame; same pattern as `App.drawn`. | Storing the terminal size from `Event::Resize` misses the start-up size (crossterm sends none) and breaks unit tests that draw without a resize event. |
| `PaintPlan.summary_row: Option<u16>` (AL-05) | The message has no key summary; the type says so. | A row outside the area relies on `row_of` clipping, an implicit rule. |
| `cells` measure equal to the buffer's (A-AL2, AL-06) | `Span::width` counts U+FF9E/U+FF9F as 0 while the buffer draws 1, breaking FR-007/FR-008. | Keeping `Span::width` lets a halfwidth-katakana row exceed the area; adding `unicode-width`/`unicode-segmentation` directly adds crates ratatui already exposes. |
| Two FR-004 steps in `session_line` (AL-07) | The spec's order; makes every session row fit at 30 columns. | Abbreviating `reduced status` changes row contents (FR-021). |
| Notice cap in Browse only (A-AL3, AL-09) | Keeps the selected row on screen at 6 rows. | A cap in every mode changes form and confirmation layouts (FR-015). |
| Background mode changes unchanged (A-AL4, AL-13) | Out of this slice; questions name their target. | Blocking background questions while too small would delay a decision the user may need. |
| Branches dropped whole, never cut (A-AL5, AL-14) | Shipped drop order (FR-002, FR-021). | Cutting the branch first changes the drop order. |
| Below-30 narrowing tests call the row function directly (A-AL6, AL-12) | The ladder below 30 is still code, but Browse draws there show the message (spec A-2). | Deleting those cases loses coverage of `session_line` at narrow widths used by step 5–7 logic. |
