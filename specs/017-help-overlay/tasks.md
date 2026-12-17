---

description: "Task list for the Help Overlay (017)"
---

# Tasks: Help Overlay

**Input**: Design documents from `/specs/017-help-overlay/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/help-overlay.md,
contracts/main-screen-keys.md, quickstart.md

**Tests**: Required. Constitution II is test-first and the plan fixes a test map
([quickstart.md](./quickstart.md) §2). In every story, the test tasks come first and MUST fail
(compile error or assertion) before the implementation tasks that follow them. Test names are the
names of quickstart §2.

**Organization**: grouped by user story. Stories US1 and US2 are P1, US3 and US4 are P2. All
tasks run in the `autonomous` container with no person and no real terminal (Constitution I).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4 (user stories of spec.md)
- Every task names its file. Unit tests live in the `#[cfg(test)]` module of the named file.
- Citations `data-model.md` + `Entity.field` point to the canonical definition; the constraint is
  not restated here.

## Path Conventions

Single Rust package: `src/ui/` (UI modules), `src/launch.rs`, `tests/` and `tests/common/`.
No new directory. The one new file is `src/ui/help_screen.rs`.

---

## Phase 1: Setup

**Purpose**: green baseline and the new module file.

- [X] T001 Run `cargo test --all-targets` from the repository root and confirm it passes before any change (baseline for the "changed checks" of plan.md Technical Context). Do not edit files.
- [X] T002 Create `src/ui/help_screen.rs` containing only a module doc comment (pure help logic: group table, descriptions, content lines, `HelpView`, `HelpKey`) and register it with `pub mod help_screen;` after `pub mod form;` in `src/ui/mod.rs`.

---

## Phase 2: Foundational (blocking prerequisites)

**Purpose**: the data and types every story uses, and the `Mode::Help` variant so that every
exhaustive `match` on `Mode` compiles. No behavior is reachable yet.

**⚠️ CRITICAL**: no user story work starts before this phase is complete.

- [X] T003 [P] In `src/ui/help_screen.rs` `#[cfg(test)]`, write the tests `groups_hold_every_action_once_in_order` (the four groups together hold each of `Action::ALL` once, in the FR-002 order: data-model.md `HelpGroup.heading`, `HelpGroup.actions`), `description_table_matches_the_spec` (the fifteen texts of data-model.md `description(action)`), and `help_screen_has_no_platform_branch` (source scan: the file contains no `cfg`; SC-006). Confirm they fail.
- [X] T004 In `src/ui/help_screen.rs`, add `HELP_GROUPS`, `description(action)`, and `MACOS_NOTE` (data-model.md `HelpGroup.heading`, `HelpGroup.actions`, `description(action)`, `MACOS_NOTE`), the `HelpKey` enum (`Close`, `Nothing`; data-model.md `HelpKey`), and `HelpView { top, page, last }` with `new()` and `fit(&mut self, page, lines)` (data-model.md `HelpView.top`, `HelpView.page`, `HelpView.last`; derives `Debug, Clone, PartialEq, Eq`). Add a `fit_stores_geometry_and_clamps_top` test. Doc-comment every public item. T003 passes. (depends on T003)
- [X] T005 [P] In `src/ui/keys.rs`, write the test `help_summary_names_the_current_help_key` (default `↑↓ Scroll  ?/Esc Close`), confirm it fails, then add `SummaryState::Help` ("The help overlay is open.") and its `summary_for` arm `↑↓ Scroll  <first Help key>/Esc Close` (contracts/main-screen-keys.md §2; data-model.md "Changed: `SummaryState`").
- [X] T006 In `src/ui/mod.rs`, add `Mode::Help(HelpView)` with the doc comment "The help overlay is open above the list." (data-model.md "Changed: `Mode`"), import `HelpView`, and add the minimal `Mode::Help(_)` arm needed for `handle_key` and any other exhaustive match in this file to compile (no routing yet). (depends on T004)
- [X] T007 In `src/ui/render.rs`, make `wrap` `pub(super)` and add the `Mode::Help(_)` arm to every exhaustive `match` on `Mode` (`input_lines`, `input_height`, the input-area draw: all empty for this mode) and to `summary_state` (`Mode::Help(_) → SummaryState::Help`; contracts/main-screen-keys.md §3). No drawing yet. (depends on T005, T006)

**Checkpoint**: `cargo build --all-targets` and `cargo test --lib` pass; `Mode::Help` exists but is unreachable.

---

## Phase 3: User Story 1 - See every action and its key in one place (Priority: P1) 🎯 MVP

**Goal**: the Help key opens a bordered `Help` overlay listing all fifteen actions in four groups
with keys and descriptions plus the macOS note; the Help key or `Esc` closes it; the list state is
untouched; every browse hint line starts with `<Help key> Help`.

**Independent Test**: with default bindings and a session selected, feed the Help key into a
`TestBackend` app, assert the overlay text equals contracts/help-overlay.md §3.1 and the summary
row is `↑↓ Scroll  ?/Esc Close`; feed the Help key again and assert the list, selection, folds, and
offset are as before.

### Tests for User Story 1 (write first, confirm they fail) ⚠️

- [X] T008 [P] [US1] In `src/ui/help_screen.rs` tests, add `default_lines_at_width_78_are_the_contract_text` (the exact 30 lines of contracts/help-overlay.md §3.1), `two_keys_are_joined_by_slash` (`Up / k`, `Down / j`), `the_macos_note_ends_the_content` (last lines are `MACOS_NOTE` wrapped; FR-005), and `help_key_and_esc_close` (`HelpView::key` returns `Close` for `?` and plain `Esc`, `Nothing` for `x`; contracts/help-overlay.md §2 rows 2–3).
- [X] T009 [P] [US1] In `src/ui/keys.rs` tests, add `every_browse_summary_starts_with_the_help_pair` for the six browse states and the Waiting variant with default bindings (contracts/main-screen-keys.md §2.1 exact texts; FR-012).
- [X] T010 [P] [US1] In `src/ui/render.rs` tests, add the `help_overlay_at_80x24_top` snapshot (top border `Help`, first 21 content rows, last row `↑↓ Scroll  ?/Esc Close`; contracts/help-overlay.md §4–§5) and `help_hint_is_visible_at_80_columns_in_every_browse_state` (SC-008, FR-012).
- [X] T011 [P] [US1] In `src/ui/mod.rs` tests, add `help_key_opens_the_overlay_in_every_browse_state` (empty list, header, running, exited, Unassigned, Unassigned exited, a Waiting session), `help_key_keeps_its_old_meaning_outside_the_list` (Input and Quick prompt type `?`, confirmations cancel, NewSession form, Settings, key section, FinalOutput: mode is never `Help`; FR-001), `closing_keeps_selection_folds_and_list_offset` (long scrolled list, a folded project; FR-006, SC-003), `status_and_bell_update_while_the_overlay_is_open`, `a_selected_session_that_goes_away_is_repaired_under_the_overlay` (FR-011), `the_overlay_writes_nothing` (`MemorySink::saved()` empty across open and close; FR-014), and `key_repeat_does_not_close_the_overlay` (`Repeat` of the Help key; HO-12).

### Implementation for User Story 1

- [X] T012 [US1] In `src/ui/help_screen.rs`, add `help_lines(bindings: &KeyBindings, width: usize) -> Vec<String>` with the wide layout of contracts/help-overlay.md §3 (groups with one empty line between, entry columns `K`/`N`/`D`, wrapping through `render::wrap`, then an empty line and the note wrapped at `width`; keys from `bindings.keys_of(action).describe()`, names from `action.row_name()`; data-model.md "`HelpEntry` (derived, not stored)"). Add `HelpView::key(&mut self, press, bindings) -> HelpKey`: `Close` for any key of the Help action (`keys_of(Help).contains(Key::from_event(press))`, checked first; HO-08) or plain `Esc`, else `Nothing`. Pass T008. (depends on T004, T007)
- [X] T013 [US1] In `src/ui/mod.rs`, make the `Mode::Browse` arm map `Some(Action::Help)` to `self.mode = Mode::Help(HelpView::new())` (after the existing `dismiss_notices()`), and give `Mode::Help` its `handle_key` arm: `dismiss_notices()`, then `view.key(...)`; `HelpKey::Close` sets `Mode::Browse`; `HelpKey::Nothing` does nothing. The arm never falls through to Browse dispatch (HO-01; contracts/help-overlay.md §1–§2). (depends on T012)
- [X] T014 [US1] In `src/ui/render.rs`, add `render_help` drawing into the `list` slot: `Block` with `Borders::ALL` and the title `Help`; `page` = inner height and `W` = inner width (saturating); build `help_lines(&app.settings.key_bindings, W)` on every draw (never cached); call `view.fit(page, lines.len())`; draw `lines[top .. top + page]`; return `selected_row: None`; do not call `scroll_to_selection`; leave `app.drawn` empty (contracts/help-overlay.md §4; HO-11). Route `Mode::Help` to it from `render`. (depends on T012, T013)
- [X] T015 [US1] In `src/ui/keys.rs` `summary_for`, prefix every browse state (`BrowseEmpty`, `Browse`, `BrowseRunning`, `BrowseExited`, `BrowseUnassigned`, `BrowseUnassignedExited`) with `P(Help)` and two spaces, before the Waiting jump pair; replace the 016 sentence "Help is never in a summary" in the doc comment (contracts/main-screen-keys.md §2; HO-09). Pass T009. (depends on T009)
- [X] T016 [US1] Update the exact browse-summary assertions in `src/ui/keys.rs` (about 20 lines, e.g. `a Add project  s Settings  q Quit` → `? Help  a Add project  s Settings  q Quit`; include the Waiting variant at line ~1167) to the new text of contracts/main-screen-keys.md §2.1. Change only the rule this feature changes; leave every non-browse summary assertion as is. (depends on T015)
- [X] T017 [P] [US1] Update the exact browse-summary assertions in `src/ui/render.rs` tests (`SUMMARY_BROWSE`, `SUMMARY_WORKING`, the literal empty-list lines, and the clipped variants at 80/40 columns, about 26 places) to the new text, recomputing clip points with the 8 extra cells (contracts/main-screen-keys.md §4). Pass T010. (depends on T014, T015)
- [X] T018 [P] [US1] Update the one exact browse-summary assertion in `src/ui/mod.rs` tests to the new text. (depends on T015, T013)
- [X] T019 [P] [US1] Update the empty-screen summary row assertion `row("a Add project  s Settings  q Quit")` in `src/launch.rs` (test only, line ~1314). (depends on T015)
- [X] T020 [P] [US1] Update `SUMMARY_BROWSE` and `SUMMARY_EMPTY` in `tests/projects.rs` to the new text. (depends on T015)
- [X] T021 [P] [US1] Update `SUMMARY_BROWSE`, `SUMMARY_WORKING`, and the empty-screen literals in `tests/tui_e2e.rs` (about 5 places) to the new text. Do not add the new e2e scenario here (T036). (depends on T015)
- [X] T022 [P] [US1] Update the goldens `SCREEN_40X7` and `SCREEN_50X7` in `tests/common/mod.rs` (the 41-cell empty-list line ends `q Qui` at 40 columns and is whole at 50; contracts/main-screen-keys.md §4). (depends on T015)

**Checkpoint**: `cargo test --lib` and `cargo test --test projects --test tui_e2e` pass. US1 is
deliverable alone: the overlay opens, shows all content (the first page at 80×24), and closes;
scrolling is not yet available, so the note is reachable only at taller sizes.

---

## Phase 4: User Story 2 - The overlay shows the keys the user actually has (Priority: P1)

**Goal**: every entry, the key summary, and the Help close key follow the bindings in force,
including a remapped Help and Detach, with no restart.

**Independent Test**: remap Attach, Detach, Help, and Move up; open the overlay; assert each entry
shows the new key and never the old one; assert the new Help key opens and closes it and the old
one does nothing on the list.

The overlay already reads the live binding set on every draw (T012, T014), so US2 adds tests and
one changed 016 check; it adds no new production code unless a test below fails, in which case the
fix goes in `src/ui/help_screen.rs` or `src/ui/render.rs`.

### Tests for User Story 2 (write first; expected to guard FR-004, fix production code if red) ⚠️

- [X] T023 [P] [US2] In `src/ui/help_screen.rs` tests, add `remapped_keys_show_and_old_keys_do_not` (the remapped example of contracts/help-overlay.md §3.2: Attach `a`, Add project `A`, Detach `Ctrl+\`, Help `H`, Move up `i` with no `/`; no `Enter`, `?`, or `Ctrl+]` left) and `shared_detach_key_shows_on_both_entries` (a Detach key equal to a main-list key; spec edge case).
- [X] T024 [P] [US2] In `src/ui/keys.rs` tests, extend `help_summary_names_the_current_help_key` and `every_browse_summary_starts_with_the_help_pair` with Help on `H` (`↑↓ Scroll  H/Esc Close`; every browse summary starts `H Help`).
- [X] T025 [P] [US2] In `src/ui/mod.rs` tests, add `overlay_shows_bindings_changed_in_settings_without_restart` (change bindings in the Settings key section, return to the list, open the overlay), `every_help_entry_key_triggers_its_action` (SC-002; for defaults and a remapped set, the key shown for each main-list action pressed after closing does that action; Detach's key equals `bindings.detach()`), and a Help-remap case: the new Help key opens the overlay and closes it, the old Help key does nothing on the list. Update the 016 check `every_rebound_action_acts_on_new_key_not_old` (`acted(Action::Help)` is `false` and Help is skipped, around lines 22731–22884) so the Help case asserts the overlay opens on the new key and not on the old one (plan.md "Changed checks").

### Validation for User Story 2

- [X] T026 [US2] Run `cargo test --lib help_screen keys ui::tests` and confirm T023 to T025 pass; if any is red, fix the cause in `src/ui/help_screen.rs` or `src/ui/render.rs` (bindings must be read per draw, not stored in `HelpView`). (depends on T023, T024, T025)

**Checkpoint**: US1 and US2 both work; the overlay is correct for default and remapped bindings.

---

## Phase 5: User Story 3 - Read it on a small terminal (Priority: P2)

**Goal**: at 80×24 the overlay scrolls with `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`,
reaches every heading, entry, and the note, stops at both ends, survives resize, and draws and
closes at sizes below 80×24 without panic and without cutting any text.

**Independent Test**: render at 80×24, scroll from top to end, and assert the union of the rows
seen holds every line of contracts/help-overlay.md §3.1; assert scroll bounds, a 120×50 render
where scroll keys do nothing, and tiny sizes.

### Tests for User Story 3 (write first, confirm they fail) ⚠️

- [X] T027 [P] [US3] In `src/ui/help_screen.rs` tests, add `scroll_keys_move_and_stop_at_both_ends` (`Up`/`Down` ±1, `PageUp`/`PageDown` ±`page`, `Home` → 0, `End` → `last`; all within `0..=last`: data-model.md `HelpView.top`, `HelpView.page`, `HelpView.last`; no movement when content fits), `a_help_key_that_is_a_scroll_key_closes_and_does_not_scroll` (Help on `Down`, `End`, and others after freeing Move down; FR-007), `no_text_is_lost_at_any_width_1_to_120` and `no_line_is_wider_than_the_width` (the invariants of data-model.md "content lines (derived)"), `narrow_layout_stacks_entries_below_20_description_cells` (A-HO1, HO-05, including a very long custom key and `W ≤ 2`), and `zero_width_gives_no_content`.
- [X] T028 [P] [US3] In `src/ui/render.rs` tests, add `help_overlay_80x24_scrolls_to_every_line` (page 21, last 9; the union of rows seen equals all 30 lines; SC-004), `help_overlay_at_80x24_end` snapshot, `help_overlay_at_120x50_shows_everything_and_scroll_keys_do_nothing`, `help_overlay_draws_at_small_sizes_without_panic` (40×10, 20×5, 10×3, 1×1, a 0-height list with many notices; closing still works), and `resize_keeps_the_top_line_clamped` (FR-010).
- [X] T029 [P] [US3] In `src/ui/mod.rs` tests, add `reopening_starts_at_the_top` (scroll, close, reopen; FR-010), `scroll_keys_drive_the_view_after_a_draw` (events through `handle_event` plus a draw per step, built with `key_with(KeyCode::PageDown, …)` from `src/ui/testing.rs`), and `scroll_before_the_first_draw_scrolls_nothing` (A-HO2).

### Implementation for User Story 3

- [X] T030 [US3] In `src/ui/help_screen.rs`, extend `HelpView::key` with the scroll rows 4–6 of contracts/help-overlay.md §2 (unmodified `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End`; saturating, clamped to `0..=last`; the Help-key check stays first), and add the narrow stacked layout to `help_lines` (when `W − D < 20`: `keys  name` wrapped at `W`, description wrapped at `W − 2` with a two-space indent, none when `W ≤ 2`; empty at `W = 0`; contracts/help-overlay.md §3). No `unwrap`, `expect`, or unchecked index. Pass T027. (depends on T027, T012)
- [X] T031 [US3] In `src/ui/render.rs` `render_help`, make every size down to 0×0 safe (saturating `page = height − 2`, `W = width − 2`; the block draws what fits; the slice is bounded by `lines.len()`), and confirm `fit` runs before slicing so a resize clamps `top` (HO-07). Pass T028 and T029. (depends on T028, T029, T030)

**Checkpoint**: US1 to US3 work; the whole content is reachable at 80×24 and nothing panics at tiny sizes.

---

## Phase 6: User Story 4 - The overlay is inert (Priority: P2)

**Goal**: while the overlay is open only the closing keys, the scrolling keys, and `Ctrl+C` do
anything; every other key, the mouse, and paste change nothing and show no message.

**Independent Test**: with the overlay open over a running session, feed every other action key,
plain characters, `Tab`, mouse, and paste; assert mode, selection, sessions, saved state, gateway
calls, and notices are unchanged, and that `Ctrl+C` quits.

The inertness comes from `Mode::Help` being a separate mode (HO-01, T013), so US4 adds tests only;
if one is red, the fix goes in the `Mode::Help` arm of `src/ui/mod.rs`.

### Tests for User Story 4 (write first; expected to guard FR-007, fix production code if red) ⚠️

- [X] T032 [P] [US4] In `src/ui/help_screen.rs` tests, add `every_other_key_does_nothing` (table: the 14 other action defaults, `Tab`, plain characters, modified arrows, `F5`, a modifier alone all give `HelpKey::Nothing` and leave `HelpView` unchanged; contracts/help-overlay.md §2 row 7).
- [X] T033 [P] [US4] In `src/ui/mod.rs` tests, add `action_keys_do_nothing_while_the_overlay_is_open` (mode, selection, sessions, sink writes, gateway calls, and notices unchanged; SC-005), `mouse_and_paste_do_nothing_while_the_overlay_is_open` (mouse setting on and off; click, double click, wheel), `ctrl_c_quits_from_the_overlay`, `keys_in_the_overlay_dismiss_next_key_notices`, `help_press_that_opens_dismisses_next_key_notices`, and `an_action_key_runs_after_the_overlay_closes`. Extend `wants_mouse_is_the_setting_and_not_settings_or_the_final_output` with a `Mode::Help` case that returns the setting (HO-10).

### Validation for User Story 4

- [X] T034 [US4] Run `cargo test --lib help_screen ui::tests` and confirm T032 and T033 pass; if any is red, fix the cause in the `Mode::Help` arm, `handle_mouse` guard, or `wants_mouse` in `src/ui/mod.rs` (the arm must not fall through to Browse dispatch). (depends on T032, T033)

**Checkpoint**: all four stories work independently and together.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: budgets, the end-to-end scenario, and the mandatory gates.

- [X] T035 [P] In `tests/budgets.rs`, add `help_keys_within_100_milliseconds_with_10_sessions` (open, `PageDown`, `End`, `Home`, close, each handled and drawn under 100 ms with ten sessions whose screens change), modeled on `settings_keys_within_100_milliseconds_with_10_sessions` (FR-013, SC-001, SC-007; HO-14).
- [X] T036 [P] In `tests/tui_e2e.rs`, add `help_overlay_opens_and_closes_in_the_real_terminal` with the seven steps of quickstart.md §3 (80×24, one registered project, fake agent, `TmuxTestServer` and `TempEnv` guards, `assert_terminal_restored` at the end).
- [X] T037 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, and `cargo build --release` from the repository root; all must exit 0. Fix any failure at its cause (quickstart.md §1). (depends on T035, T036)
- [X] T038 Run the residue check of quickstart.md §1 (`pgrep -f '[t]mux -L oxherd-t'` finds nothing, and no `oxherd` tmux server has `TMUX_TMPDIR=/tmp/oxherd-` in its environment); it must exit 0. (depends on T037)
- [X] T039 Confirm traceability: `grep -rn` each test name of the quickstart.md §2 table and the edge-case list in `src/` and `tests/`; every name must exist, and every FR-001 to FR-014 and SC-001 to SC-008 row must have at least one test. Add any missing test in its file. (depends on T037)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T002 needs T001 only to keep the baseline honest.
- **Foundational (Phase 2)**: depends on Phase 1; blocks every story.
- **US1 (Phase 3)**: depends on Phase 2. MVP.
- **US2 (Phase 4)**: depends on US1 (it checks the live-bindings behavior of T012 and T014).
- **US3 (Phase 5)**: depends on US1 (extends `HelpView::key`, `help_lines`, `render_help`). Independent of US2.
- **US4 (Phase 6)**: depends on US1 (needs `Mode::Help` routing). Independent of US2 and US3, except that T033 can use scroll keys once US3 exists.
- **Polish (Phase 7)**: T035 needs US1 and US3; T036 needs US1 to US3; T037 onward need everything.

### Task-level notes

- Foundational: T003 → T004 → T006 → T007; T005 is parallel with T003/T004 and must precede T007.
- US1: T008 to T011 parallel (four files) → T012 → T013 → T014; T015 after T009; T016 after T015; T017 to T022 parallel after T015 (T017 also after T014, T018 also after T013).
- `src/ui/mod.rs`, `src/ui/render.rs`, `src/ui/keys.rs`, and `src/ui/help_screen.rs` are each edited by several tasks. Tasks marked [P] are parallel only with tasks on other files; same-file tasks run in ID order.

### Parallel Opportunities

- T003 and T005 (Phase 2).
- T008, T009, T010, T011 (US1 tests); T017 to T022 (US1 assertion updates).
- T023, T024, T025 (US2 tests); T027, T028, T029 (US3 tests); T032, T033 (US4 tests).
- After US1, US2, US3, and US4 can proceed in parallel by different developers (US3 touches `help_screen.rs` and `render.rs`, so serialize its production tasks against US2 fixes in those files).
- T035 and T036.

---

## Parallel Example: User Story 1

```bash
# Tests for US1, one file each:
Task: "T008 help_screen.rs tests: contract text at width 78, two keys, note last, close keys"
Task: "T009 keys.rs test: every_browse_summary_starts_with_the_help_pair"
Task: "T010 render.rs tests: help_overlay_at_80x24_top, help_hint_is_visible_at_80_columns_in_every_browse_state"
Task: "T011 mod.rs tests: opens in every browse state, closing keeps list state, nothing written"

# Exact-text updates after T015 lands:
Task: "T019 src/launch.rs"   Task: "T020 tests/projects.rs"
Task: "T021 tests/tui_e2e.rs"   Task: "T022 tests/common/mod.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Phase 1 and Phase 2.
2. Phase 3 (US1): tests first, then T012 to T022.
3. **STOP and VALIDATE**: `cargo test --lib`, `cargo test --test projects --test tui_e2e`. The overlay opens, lists everything, closes, and every browse hint line advertises it.

### Incremental Delivery

1. Setup + Foundational → `Mode::Help` compiles.
2. US1 → overlay and hint line (MVP).
3. US2 → remapped keys proven (tests, one changed 016 check).
4. US3 → scrolling and small sizes (note reachable at 80×24).
5. US4 → inertness proven.
6. Polish → budget test, e2e scenario, gates.

## Notes

- Out of autonomous scope (plan.md; Constitution I): checks on physical macOS and Linux terminals, readability review, macOS CI confirmation. They are not tasks.
- No new crate, no `unsafe`, no `cfg`, no saved-state change, no tmux call (plan.md). Library code uses no `unwrap`/`expect`/`panic`; index arithmetic is saturating or clamped.
- Never edit an assertion except where contracts/main-screen-keys.md §4 or plan.md "Changed checks" names it.
- Commit after each task or logical group; verify each test fails before its implementation.
