---

description: "Task list for Adaptive Layout for Small Terminals (018)"
---

# Tasks: Adaptive Layout for Small Terminals

**Input**: Design documents from `/specs/018-adaptive-layout/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/enlarge-message.md,
contracts/row-layout.md, quickstart.md

**Tests**: Required. Constitution II is test-first and the plan fixes a test map
([quickstart.md](./quickstart.md) §2). In every story, the test tasks come first and MUST fail
(compile error or assertion) before the implementation tasks that follow them. Test names are the
names of quickstart §2. Exception: contract tests of behavior that is already built (the 005
narrowing rules) pass before and after by design; they guard FR-021 (plan.md, Constitution Check II).

**Organization**: grouped by user story. US1 and US2 are P1, US3 and US4 are P2. All tasks run in
the `autonomous` container with no person and no real terminal (Constitution I).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4 (user stories of spec.md)
- Every task names its file. Unit tests live in the `#[cfg(test)] mod tests` of the named file;
  the new `mod adaptive` is inside `mod tests` of `src/ui/render.rs`, the new `mod too_small` is
  inside `mod tests` of `src/ui/mod.rs`.
- Citations `data-model.md` + `Entity.field` point to the canonical definition; the constraint is
  not restated here.

## Path Conventions

Single Rust package: `src/ui/` (UI modules) and `tests/`. No new file and no new directory.
Most of the work is in `src/ui/render.rs`, so tasks on that file are sequential (no `[P]`).

---

## Phase 1: Setup

**Purpose**: a green baseline before any change.

- [X] T001 Run `cargo test --all-targets` from the repository root and confirm it passes before any change (baseline for the "changed checks" in plan.md Technical Context). Do not edit files.

---

## Phase 2: Foundational (blocking prerequisites)

**Purpose**: the two shared pieces every story uses: `PaintPlan.summary_row` as an `Option` (the
message paints no summary) and the one width measure `cells`. No behavior visible to the user
changes yet.

**⚠️ CRITICAL**: no user story work starts before this phase is complete.

- [X] T002 In `src/ui/theme.rs`, write the test `no_summary_row_paints_no_summary_role` (a `PaintPlan` with `summary_row: None` leaves every cell in the base role and no cell takes the summary role), confirm it fails to compile, then change `PaintPlan.summary_row` to `Option<u16>` (data-model.md `PaintPlan.summary_row`; `None` only for the enlarge message), make `paint` skip the summary role when it is `None`, and wrap the `summary_row` of every existing `PaintPlan` literal in this file's tests in `Some(..)`. Doc-comment the field. The crate does not build until T003 and T004 are done.
- [X] T003 [P] In `src/ui/render.rs`, make `render` return `summary_row: Some(summary.y)` for every existing path and wrap the `summary_row` of the `PaintPlan` literal in `notice_and_summary_rows_take_their_roles` in `Some(..)`. Behavior is unchanged. (depends on T002)
- [X] T004 [P] In `src/ui/mod.rs`, wrap the `summary_row` of every `PaintPlan` literal in `Some(..)` (data-model.md `PaintPlan.summary_row`). Behavior is unchanged. (depends on T002)
- [X] T005 In `src/ui/render.rs`, create `mod adaptive` inside `mod tests` and write the tests `cells_matches_what_the_buffer_draws` (corpus of contracts/row-layout.md §6: ASCII, CJK, Hangul, emoji with VS16, ZWJ family emoji, `e` + U+0301, `ｶﾞｲﾄﾞ` is 5; for each string `cells(s)` equals the columns a `TestBackend` buffer fills when it is drawn in a wide enough area) and `cuts_never_split_a_cluster` (`truncate_name` and `wrap` on the same corpus never cut inside a cluster; `wrap` and `split_at_width` take at least one cluster per step). Confirm they fail. (depends on T003)
- [X] T006 In `src/ui/render.rs`, add `fn cells(text: &str) -> usize` (sum of `ratatui::buffer::CellWidth::cell_width` over `Span::raw(text).styled_graphemes(..)`, control characters skipped; data-model.md §6 Width measure) and use it in `fits`, `truncate_name`, `header_line`, `wrap`, `split_at_width` (now steps by grapheme cluster, still at least one cluster per call), and `render_hint` in place of `Span::width`. Do not touch `src/ui/input.rs`. T005 passes and the rest of `cargo test --lib ui::render` stays green. Doc-comment `cells` with the reason it differs from `Span::width` (U+FF9E/U+FF9F). (depends on T005)

**Checkpoint**: `cargo build --all-targets` and `cargo test --lib` pass; the screen is unchanged.

---

## Phase 3: User Story 1 - Read every session in a narrow pane (Priority: P1) 🎯 MVP

**Goal**: every session row stays readable at every width from 30 to 200: symbol, label, and name
always shown, no row wider than the area, columns dropped per row in the fixed order, wide text
laid out by display width, and the two new FR-004 steps so that every row fits at 30 columns.

**Independent Test**: `cargo test --lib ui::render::tests::adaptive` draws the list at widths
30–200 with sessions of several tools, locations, name lengths, and scripts, and asserts the
invariants and the exact rows of contracts/row-layout.md §2.

### Tests for User Story 1 (write first)

- [X] T007 [US1] In `src/ui/render.rs` `mod adaptive`, write `rows_fit_at_every_width_from_30_to_200` (every W in 30..=200 × corpus of all five statuses, both tools, the three locations, flags `?`, `slow start`, `reduced status`, `stopping…`, and ASCII/CJK/emoji/combining/halfwidth names: symbol, label, and name prefix or `…` present; `cells(row) <= W`; one line; checked on the `session_line` string and on the `TestBackend` row at height 6), `columns_drop_in_order_and_never_return` (W from 200 down to 30: shown parts only shrink, in the order time, tool, location, then name cut; rows with different name lengths drop at different W), `the_worked_example_narrows_as_the_contract_says` (exact rows of contracts/row-layout.md §2 at 80, 60, 58, 46, 45, 30), `a_long_name_is_cut_with_an_ellipsis_and_never_wraps` (`>     ● Working  a-very-long-…` at 30; the next screen row is not a continuation), and `every_session_status_is_readable_at_80_and_30` (SC-006: a render at 80×24 and 30×6 shows each session's symbol and label). Confirm `rows_fit_at_every_width_from_30_to_200` fails (the `Working reduced status` row is clipped at 30) before T011.
- [X] T008 [US1] In `src/ui/render.rs` `mod adaptive`, write `stopping_then_reduced_status_give_way_after_the_name` (`Working reduced status` with and without stop, and `Starting slow start` with stop, at every W in 30..=44: exact step per contracts/row-layout.md §2 steps 5–7 and its "Consequences at the minimum width") and `question_mark_and_slow_start_never_drop` (` ?` and ` slow start` present at every W ≥ 30). Confirm the first fails. (depends on T007)
- [X] T009 [US1] In `src/ui/render.rs` `mod adaptive`, write `header_cuts_the_name_then_clips_the_counts` (FR-005: name is `…` first, then the tail is clipped at W, tail order unchanged, no second line) and `unassigned_rows_and_header_fit_at_30` (Unassigned row with `  stopping…` is 29 columns at its last step; the header is cut with `…`; contracts/row-layout.md §3, §4). These pass already and guard FR-021. (depends on T008)
- [X] T010 [US1] In `src/ui/render.rs` `mod adaptive`, write `wide_names_lay_out_at_80_60_45_30` (project `日本語プロジェクト` and session `設計レビュー`: no row wider than W, no wide character split, columns after the name start at `cells(head) + cells(name)`) and `rows_of_equal_display_width_lay_out_identically` (`設計レビュー` vs `design-rev12`: same `cells`, same step, same column positions at every W). (depends on T009)

### Implementation for User Story 1

- [X] T011 [US1] In `src/ui/render.rs::session_line`, add the FR-004 steps 6 and 7 of contracts/row-layout.md §2 after the existing ladder: when the name cut to `…` still does not fit, drop `  stopping…` and cut the name again; when that still does not fit and the flag is ` reduced status`, drop the flag and cut the name again; ` ?` and ` slow start` are never dropped; after each step the name takes all room left. Leave `unassigned_line` and the header functions as they are (no extra step needed). T007 to T010 pass. (depends on T006, T010)

**Checkpoint**: at every width 30–200 every session row fits, the order of dropping is a tested
contract, and nothing the user sees at 80×24 has changed.

---

## Phase 4: User Story 2 - Be told to enlarge a window that is too small, and get the list back (Priority: P1)

**Goal**: below 30×6 the main list in its browse state is replaced by the one centered message;
only Quit and `Ctrl+C` act; background work continues; the first draw at 30×6 or more shows the
list with the same selection, folds, and scroll position.

**Independent Test**: draw at 80×24, then 29×24, 30×5, 1×1, and back to 80×24 with a selected
session, a folded project, and a scrolled list; assert the message and its position at each small
size, the same selection after restoring, and that keys other than Quit change nothing.

### Tests for User Story 2 (write first)

- [X] T012 [P] [US2] In `tests/tui_e2e.rs`, write `enlarge_message_replaces_and_restores_the_list_in_the_real_terminal` using the existing `AttachRun` helpers (quickstart.md §3 step 6): unattached at 80×24 with `session-1`, read `state.json` bytes, resize to 25×10 → the screen shows `Window too small` and no key summary; send `j` and `Enter` → screen text identical and the fake agent's attach count unchanged; resize to 120×12 → list with `> ` on `session-1`; `state.json` bytes equal the copy read before the first resize (SC-007). Wait with the existing `wait_until`, no fixed sleep. Confirm it fails.
- [X] T013 [US2] In `src/ui/render.rs` `mod adaptive`, write `minimum_is_30_by_6` (`below_minimum` for 30×6, 29×6, 30×5, 0×0, 200×60; the values of `MIN_WIDTH` and `MIN_HEIGHT`; data-model.md `MIN_WIDTH`, `MIN_HEIGHT`), `message_at_29_by_24_and_30_by_5` (exact rows and columns of contracts/enlarge-message.md §3; no list, notice, or summary text anywhere), `message_names_the_quit_key_in_force` (default `q`; Quit rebound to `x` and `F10` → `Press x to quit.`; data-model.md `Enlarge message.quit`), `message_replaces_the_empty_state_hint` (no projects, 20×10 → message, no `Add a project to begin`), `message_is_clipped_down_to_zero` (10×2 is `Window too` / `small.`; 1×1 is `W`; 1×0, 0×1, 0×0 draw without panic), `message_paints_base_only` (returned plan has `selected_row: None`, `notice_rows: 0..0`, `summary_row: None`; every cell has the base style; data-model.md `PaintPlan.selected_row`, `PaintPlan.notice_rows`, `PaintPlan.summary_row`), and `other_modes_keep_their_layout_below_the_minimum` (`Input`, `NewSession`, `QuickPrompt`, `ConfirmStop`, `ConfirmDelete`, `Settings`, key-bindings section, `Help`, `FinalOutput` at 20×5: no message text; their own content shown). Confirm they fail. (depends on T011)
- [X] T014 [P] [US2] In `src/ui/mod.rs`, create `mod too_small` inside `mod tests` and write `restoring_the_size_keeps_selection_folds_and_offset` (draws 80×24 → 29×24 → 30×5 → 1×1 → 80×24 with a selected session, a folded project, and a scrolled list: message on each small draw, list on the first ≥ 30×6 draw, same `selected`, `folded`, `offset`; the message path does not call `scroll_to_selection`), `keys_other_than_quit_do_nothing` (after a 20×5 draw, every bound action key and an unbound key leave `mode`, `selected`, `offset`, and notices unchanged; the scripted host records no call), `quit_and_ctrl_c_quit` (Quit key and `Ctrl+C` set `should_quit`; no stop call), `mouse_does_nothing` (left press at a row's earlier frame position, double press, wheel: no selection, fold, attach, or offset change; `click` stays `None`), `ticks_and_the_bell_continue` (with the message drawn, a scripted status change to Waiting rings the `RecordingBell` once and the row shows Waiting after the list returns), and `resizing_to_1x1_and_back_writes_no_state` (run loop with scripted `Event::Resize` 80×24 → 1×1 → 80×24 and `MemorySink`: no write recorded). Use `App.too_small` (data-model.md `App.too_small`). Confirm they fail to compile.

### Implementation for User Story 2

- [X] T015 [US2] In `src/ui/mod.rs`, add `App.too_small: bool` (data-model.md `App.too_small`: default `false`, not saved, doc-commented) and initialize it in every `App` constructor; in `handle_key`'s Browse arm return right after the Quit check when `too_small` is set (before `dismiss_notices`); in `handle_mouse` return at once in Browse when it is set. `Ctrl+C` handling stays as it is. (depends on T014, T004)
- [X] T016 [US2] In `src/ui/render.rs`, add `pub(super) const MIN_WIDTH: u16 = 30`, `pub(super) const MIN_HEIGHT: u16 = 6` (data-model.md `MIN_WIDTH`, `MIN_HEIGHT`), `fn below_minimum(area: Rect) -> bool`, `fn enlarge_message(width, height, quit) -> String` (text formats the two constants; `quit` is `bindings.key_for(Action::Quit).unwrap_or_default()`, same idiom as `header_line`; data-model.md `Enlarge message.text`, `Enlarge message.quit`), and `fn render_enlarge(frame, area, text)` (wrap with `wrap`, column `(width - cells(line)) / 2`, `top = (height - lines) / 2` when the lines fit else `0`, one-row `Rect` per line intersected with the area, saturating arithmetic down to 0×0; data-model.md `Enlarge message.lines`, `Enlarge message.top`, `Enlarge message.column`). In `render`, when `app.mode == Mode::Browse` and `below_minimum(frame.area())`: reset `app.drawn`, set `app.too_small = true`, draw the message, and return `PaintPlan { selected_row: None, notice_rows: 0..0, summary_row: None }` (data-model.md `PaintPlan.selected_row`, `PaintPlan.notice_rows`, `PaintPlan.summary_row`); every other draw sets `app.too_small = false`. Other modes are untouched. T013, T014, and T012 pass. (depends on T013, T015)

### Changed existing tests for User Story 2 (spec A-2; plan.md "Changed checks")

> These tests pass before T016 and must pass after it. After T016 they are the ones that break,
> so fix them in this order, all in `src/ui/render.rs` `mod tests`. Keep each test's intent and its
> asserted row content; change only the size (or call the row function directly, A-AL6).

- [X] T017 [US2] In `src/ui/render.rs` `mod tests`, change the helpers `session_row_at` and `isolated_row_at` to draw at height 6 (same row index asserted) and keep the exact expected rows of their callers at widths ≥ 30: `a_row_that_fits_with_its_tool_keeps_everything`, `a_row_one_column_short_drops_the_tool_first`, `then_the_name_is_cut_to_a_prefix_and_an_ellipsis`, `at_30_columns_the_name_takes_all_the_room_after_the_head`, `an_exited_row_has_the_hollow_symbol_and_the_same_columns`, `a_workspace_row_shows_the_branch_and_a_removed_one_says_so_at_100_columns`, `a_stopping_workspace_row_keeps_its_marker_after_the_branch`, `the_time_column_is_dropped_first_when_the_row_is_too_wide`, `stopping_marker_with_live_label`. For the callers below 30 columns (`a_wide_name_is_never_split_by_the_cut` at 24, `a_workspace_row_drops_the_tool_then_the_location_then_cuts_the_name` and `a_project_dir_row_follows_the_one_narrowing_order_at_40_and_24_columns` at 24) keep the 24-column case by calling `session_line` directly with the same expected string (none carries `  stopping…` or ` reduced status`; if one does, the expectation follows contracts/row-layout.md §2). (depends on T016)
- [X] T018 [US2] In `src/ui/render.rs` `mod tests`, move the content tests that draw heights 1–5 at widths ≥ 30 to height 6 with the asserted rows unchanged: `a_folded_header_still_shows_its_counts` (80×3), `a_header_wider_than_the_screen_is_clipped_and_never_wraps` (30×4), `a_long_name_is_truncated_with_an_ellipsis_at_110_columns` (110×4), `at_80_columns_the_name_is_an_ellipsis_and_the_row_is_clipped` (80×2), `a_name_that_fits_exactly_is_not_truncated` (88×2), `a_wide_character_is_never_split_by_the_cut` (99×2), `a_selected_session_row_is_marked_and_its_header_is_not` (110×5), `an_exited_session_row_uses_the_hollow_symbol` (110×4), `a_stopping_row_adds_the_marker_after_project_dir` (110×5), `a_stopping_row_at_30_columns_keeps_the_marker_and_cuts_the_name` (30×4), `counts_of_an_unfolded_and_a_folded_group_come_from_the_session_records` (110×5), `no_sessions_shows_only_for_a_project_with_no_session_record` (110×3), `folded_header_shows_waiting_marker` (100×4), `missing_comes_first_after_the_name_and_survives_a_cut_name` (140×3, 115×3), `an_available_project_header_has_no_missing_word` (100×4), `the_waiting_marker_comes_before_no_isolation_and_costs_the_name_first` (100×4, 90×4), `the_summary_follows_the_selected_row` (110×5), plus the tests that pass but check nothing at the small size and are moved to height 6 to keep their meaning: `unfolded_header_has_no_marker`, `a_folded_header_without_a_waiting_session_has_no_marker`, `key_summary_unchanged_for_missing_project` (100×4). (depends on T017)
- [X] T019 [US2] In `src/ui/render.rs` `mod tests`, move the scrolling and preview tests to a list tall enough for their intent, recomputing the expected offset for the taller list (keep "selection stays visible" and "offset clamps"): `rows_start_at_the_offset` (110×3), `scrolling_down_then_up_moves_the_window_one_row_per_step` (110×4), `growing_the_window_clamps_the_offset_back` (110×4 → 110×8), `shrinking_the_window_keeps_the_selection_visible` (110×8 → 110×3), `scrolling_counts_session_rows_and_moves_one_row_per_step` (110×4), `folding_shrinks_the_rows_and_clamps_the_offset` (110×4), `the_sessions_of_a_folded_project_are_not_drawn` (110×4), `a_folded_project_header_still_shows_its_counts_after_a_header_click` (110×4, mouse), `preview_shrinks_before_rows_hide` (60×4 → 60×6 with one more session row so the preview still has to shrink), `preview_lines_are_cut_with_an_ellipsis_to_the_list_width` (16×5 → 30×7, expected cut recomputed for 30 columns). (depends on T018)
- [X] T020 [US2] In `src/ui/render.rs` `mod tests`: turn `a_list_area_of_height_zero_draws_no_header_and_keeps_the_selection` (110×1) into a message test (the screen is the message, `selected` kept); keep `settings_the_final_output_the_hint_and_a_zero_height_list_leave_it_empty` passing and update its comment to say the 60×1 draw is now the message; change `resize_keeps_selection` so the 20×4 step asserts the message and the selection after the restore; move `no_control_character_reaches_the_buffer` from 12×10 to 30×10 and `themed::themed_cells_use_only_palette_pairs` from 20×6 to 30×6. Then run `cargo test --lib` and `cargo test --all-targets`; if another test fails because it draws Browse below 30×6, fix it by the same rule (smallest size that keeps its intent, or expect the message). Tests of other modes at small sizes stay as they are. (depends on T019)

**Checkpoint**: below 30×6 Browse shows only the message and the list returns on the first draw at
30×6; `cargo test --all-targets` is green.

---

## Phase 5: User Story 3 - Keep the selected session visible in a short window (Priority: P2)

**Goal**: at heights from 6 up, the selected row and the key summary stay on screen; preview lines
give way before rows; notices never take the list's last row.

**Independent Test**: 12 sessions at heights 24, 12, 8, and 6 with the selection on the first,
middle, and last row; five notice lines at 80×6.

### Tests for User Story 3 (write first)

- [X] T021 [US3] In `src/ui/render.rs` `mod adaptive`, write `selected_row_stays_on_screen_at_heights_24_12_8_6` (12 sessions; selection first, middle, last; the selected row is inside the list area; contracts/enlarge-message.md §8), `preview_is_cut_before_rows_are_hidden` (preview lines drop from the bottom; every row that fit before still shows), `notices_leave_one_list_row_and_the_summary_at_6_rows` (five notice lines at 80×6: row 0 is the selected row, rows 1–4 the first four notice lines in the existing kind order, row 5 the key summary), and `key_summary_is_clipped_not_wrapped` (at 30×6 the summary is one row, cut at column 30). Confirm `notices_leave_one_list_row_and_the_summary_at_6_rows` fails; the others pass already and guard FR-017. (depends on T020)

### Implementation for User Story 3

- [X] T022 [US3] In `src/ui/render.rs::render`, in `Mode::Browse` at or above the minimum, truncate the wrapped notice lines to `area.height - 2` (saturating) before the layout is built, so the list keeps one row and the key summary its row (research.md AL-09; contracts/enlarge-message.md §8). Keep the notices themselves unchanged so they show in full when the window grows; other modes keep their layout (FR-015). T021 passes and `cargo test --lib ui::render` stays green. (depends on T021)

**Checkpoint**: at 6 rows with any number of notices the selected row and the key summary are
shown.

---

## Phase 6: User Story 4 - Resize while attached and get a correct list on detach (Priority: P2)

**Goal**: every resize while attached reaches the agent within the attach budget; on detach the
list (or the message) is laid out for the size at that moment. No new mechanism (research.md
AL-11): these tasks prove the existing path.

**Independent Test**: `cargo test --test tui_e2e resize` and
`cargo test --test tui_e2e detach_below` with the fake agent that records the size it is given.

### Tests for User Story 4

- [X] T023 [US4] In `tests/tui_e2e.rs`, extend `resize_while_attached_reaches_the_agent` (quickstart.md §3 steps 1–4): attach at 80×24; `tmux resize-window` to 100×30 and wait with `wait_until` until the agent file says `29 100`; then to 50×20 and `19 50`; take `Instant::now()` before each resize and assert the elapsed time around `wait_until` is at most `ATTACH_BUDGET` (500 ms); detach and assert the screen has 20 rows and its last row is the key summary cut to 50 columns. No fixed sleep (SC-005, FR-018, FR-019).
- [X] T024 [US4] In `tests/tui_e2e.rs`, write `detach_below_the_minimum_shows_the_enlarge_message` (quickstart.md §3 step 5): attach at 80×24; resize to 25×10 and wait for `9 25` (no `Window too small` while attached); detach → `Window too small` on screen and no key summary; resize to 80×24 → the list with `> ` on `session-1`. (depends on T023, T016)

**Checkpoint**: `cargo test --test tui_e2e` exits 0.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: the gates of quickstart.md §1 and the closing checks.

- [X] T025 Check FR-016 and FR-020: in `src/`, the numbers 30 and 6 appear as the minimum size only in `MIN_WIDTH`/`MIN_HEIGHT` (the message text formats them) — run `grep -rn "Window too small" src/` and confirm the one text site uses the constants; confirm `git diff f1b7889 -- Cargo.toml Cargo.lock src/store src/session_host src/workspace src/adapters src/status src/settings.rs` is empty (`f1b7889` is this slice's base commit, the tasks checkpoint; no crate, setting, saved-state, or tmux change).
- [X] T026 Run the four gates of quickstart.md §1 from the repository root, all must exit 0, and fix what they report: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`. Confirm no `unwrap`, `expect`, `panic!`, or `unsafe` was added to library code. (depends on T025)
- [X] T027 Run the residue check of quickstart.md §1 after the suite: `git status --porcelain` shows only `src/ui/render.rs`, `src/ui/mod.rs`, `src/ui/theme.rs`, `tests/tui_e2e.rs`, and `specs/018-adaptive-layout/`, and no test tmux server or temporary directory is left behind (existing drop guards). (depends on T026)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup. Blocks every story.
- **US1 (Phase 3)** and **US2 (Phase 4)**: both after Foundational. They share `src/ui/render.rs`,
  so their `render.rs` tasks run one after the other; US1 first (priority order), and T013 and
  T016 build on T011.
- **US3 (Phase 5)**: after US2 (it edits the same `render` function and the moved tests).
- **US4 (Phase 6)**: after US2 (T024 needs the message); T023 needs only Foundational and can run
  earlier.
- **Polish (Phase 7)**: after every story.

### Task Dependencies Inside Phases

```text
T001 → T002 → T003 ┬→ T005 → T006
              T004 ┘                 (T003 ∥ T004)
T006, T007 → T008 → T009 → T010 → T011                       (US1)
T011 → T013 ─┐
T004 → T014 → T015 ┴→ T016 → T017 → T018 → T019 → T020      (US2; T012 ∥ T013, T014)
T020 → T021 → T022                                           (US3)
T023 → T024                                                  (US4)
T020, T022, T024 → T025 → T026 → T027
```

### User Story Dependencies

- **US1 (P1)**: independent of the other stories after Foundational.
- **US2 (P1)**: independent of US1 in behavior; build order follows US1 only because both edit `render.rs`.
- **US3 (P2)**: uses the Browse layout of US2 (notice cap and the minimum-height rule).
- **US4 (P2)**: T024 uses the message of US2; no code change of its own.

### Parallel Opportunities

- T003 ∥ T004 (different files, both after T002).
- T012 (`tests/tui_e2e.rs`) ∥ T013 (`src/ui/render.rs`) ∥ T014 (`src/ui/mod.rs`): three files.
- T023 (`tests/tui_e2e.rs`) can run in parallel with any `src/` task after Foundational; T012 and
  T023/T024 touch the same file, so they are sequential among themselves.

---

## Parallel Example: User Story 2 test tasks

```text
# Write the failing tests of User Story 2 together (three different files):
Task: "T012 real-terminal e2e test in tests/tui_e2e.rs"
Task: "T013 message tests in src/ui/render.rs mod adaptive"
Task: "T014 mod too_small tests in src/ui/mod.rs"
```

---

## Implementation Strategy

### MVP First (US1 + US2, both P1)

1. Phase 1 and Phase 2 (PaintPlan option, `cells`).
2. Phase 3 (US1): every row fits at 30; stop and run `cargo test --lib ui::render::tests::adaptive`.
3. Phase 4 (US2): the message and its input gate; stop and run `cargo test --all-targets`.
   US2 is the only new visible behavior and carries the changed existing tests, so it is the
   largest step.

### Incremental Delivery

1. Foundation → US1 (narrowing is a tested contract) → US2 (message and restore) → US3 (short
   windows) → US4 (resize while attached proven end to end) → Polish.
2. Each story ends at a green `cargo test --all-targets`; a story never leaves the suite red.

### Out of autonomous scope (not tasks)

- Drag-resize on physical macOS and Linux terminals, readability of the message at 29×6 and 10×2,
  and the macOS CI job (plan.md "Out of autonomous scope").

---

## Notes

- [P] tasks = different files, no dependency on an unfinished task.
- [Story] label maps a task to its user story; Setup, Foundational, and Polish have none.
- Test names are the names in quickstart.md §2; do not rename them.
- Commit after each task or logical group.
- Avoid: new crates, `cfg`, settings, saved-state changes, log lines, and tmux calls (FR-020).
