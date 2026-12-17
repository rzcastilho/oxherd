---

description: "Task list for feature 020 - Modern, Colorful Interface"
---

# Tasks: Modern, Colorful Interface

**Input**: Design documents from `/specs/020-modern-interface/`

**Prerequisites**: plan.md, spec.md, research.md (MI-01 … MI-20), data-model.md, contracts/ (theme-roles, chrome, two-pane, state-store), quickstart.md

**Tests**: Included. The constitution (Principles I and II) requires every acceptance criterion to be an automated, deterministic test, and the contracts list the tests (§Tests of each contract). Write each test task before its implementation tasks and see it fail.

**Organization**: Grouped by user story (US1 color roles, US2 chrome, US3 two panes). Each story is independently testable; US2 builds on US1 roles, US3 builds on US2 chrome.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: different files, no dependency on an incomplete task
- **[Story]**: US1, US2, US3
- Single crate: all paths are from the repository root. `data-model.md` is cited as `data-model.md §n` / `Entity.field`; constraints are not copied here.

## Phase 1: Setup

**Purpose**: Baseline and shared test scaffolding.

- [X] T001 Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all-targets` on the branch and record that the baseline is green (quickstart §1); fix nothing, only confirm (baseline: fmt, clippy and `--lib` green; before any change `tests/budgets.rs` has 2 failures and `tests/tui_e2e.rs` 10, all tmux-session-host timeouts in this sandbox, unchanged by this feature)
- [X] T002 [P] Add `assert_contrast(buffer, area)` (4.5:1 for text cells, 3:1 for box-drawing cells, WCAG relative luminance computed from the cell's fg/bg, resolving `Color::Indexed` through the xterm-256 table) in `src/ui/testing.rs` (research MI-05; theme-roles §4 P1')
- [X] T003 [P] Add a depth- and theme-aware themed draw helper in `src/ui/testing.rs` that builds an `App` with a given `Theme` and `ColorDepth`, draws on a `TestBackend` of a given size and returns the buffer (research MI-15; plan A-MI2)

**Checkpoint**: helpers compile (they may be unused until US1).

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Nothing in this feature is shared across stories before US1 builds the roles; US2 and US3 reuse the US1 types. No tasks here beyond Phase 1.

**Checkpoint**: Setup done - start US1.

---

## Phase 3: User Story 1 - See status at a glance through color (Priority: P1) 🎯 MVP

**Goal**: 13 color roles, color depth chosen once at launch (RGB / 256 / mono), statuses, names, metadata, flags and keycaps painted by span; layout and text unchanged.

**Independent Test**: Draw every existing screen in both themes and all three depths on a `TestBackend`; cell text equals today's text (SC-002); status, name, metadata, flag and keycap cells have the expected roles; every cell meets the contrast rule (SC-001); mono uses only the four gray pairs (SC-004).

### Tests for User Story 1 (write first, must fail)

- [X] T004 [US1] Unit tests in `src/ui/theme.rs`: role table of theme-roles §1 (RGB and computed 256 index), C1–C4 contrast at `Rgb` and `Indexed256` in both themes, `nearest` tie → lower index, C5 (no color outside 16..=255 except RGB at `Rgb`), C6 (modifiers only bold/dim/italic, never at `Mono`), and the `ColorDepth::detect` table of theme-roles §2 (both set → `Mono`, empty `NO_COLOR` ignored, `TrueColor`/`24BIT` case, non-UTF-8)
- [X] T005 [P] [US1] Unit test in `src/launch.rs` that `App.depth` equals `ColorDepth::detect` of the injected `LaunchEnv.agent_env`, and that changing the environment after launch leaves `App.depth` unchanged across a theme change and a redraw; make `ColorDepth::detect` `pub(crate)` and call it only from `src/launch.rs` (theme-roles D1, FR-002)
- [X] T006 [P] [US1] Unit tests in `src/session_host/config.rs` for `status_style(theme, depth)` per depth (theme-roles §5: Mono = 014 §4a H1 values, `Indexed256` = `colour<nearest>`, `Rgb` = `#RRGGBB`) and that H3 (no push when the style string is unchanged) still holds
- [X] T007 [US1] Add `mod roles` tests in `src/ui/render.rs`: US1-1 status roles with Waiting bold and Exited dim, US1-2 256-depth indices equal `nearest(rgb)`, US1-3 / M1 mono pairs and no modifier, US1-4 Light contrast, US1-5 keycap spans, US1-6 selected row surface and `> `, SC-003 five distinct symbol+label pairs, and P1' (`assert_contrast` over every screen kind × 2 themes × 3 depths)
- [X] T008 [P] [US1] Unit test in `src/ui/mod.rs` (through `run_with_screen`) that committing a theme change in Settings rebuilds `App.palette` and the next draw uses it, and that the tmux status style follows (US1-7, SC-007, P4)

### Implementation for User Story 1

- [X] T009 [US1] In `src/ui/theme.rs` add `Role` (13 variants, `Role::ALL`), `Attrs`, and `RolePalette` with the RGB constants of theme-roles §1 for Dark and Light (data-model.md §2, §3 `RolePalette.rgb`); depends on T004
- [X] T010 [US1] In `src/ui/theme.rs` add `ColorDepth` with `detect(&agent_env)`, `nearest(rgb)` over 16..=255 (squared distance, tie → lower index) and `ResolvedPalette::new(theme, depth)` with `color(role)` and the 014 `mono` palette (data-model.md §1, §3 `ResolvedPalette.colors`; MI-02, MI-03, MI-06); depends on T009
- [X] T011 [US1] In `src/ui/theme.rs` add `StyledSpan` and `PaintPlan.spans`, and extend `paint` per theme-roles §3–§4 (Mono ignores spans and keeps the 014 four-pair algorithm; other depths fill `Text` on `Background`, `Surface` rows, then apply spans in order) (data-model.md §4; MI-01); depends on T010
- [X] T012 [US1] Wire depth and palette: `ColorDepth::detect` from `LaunchEnv.agent_env` in `src/launch.rs`, add the `App.depth` and `App.palette` fields in `src/ui/mod.rs` (data-model.md §8 `App.depth`, `App.palette`), rebuild the palette on launch and on committed theme change, and make the test constructor use `ColorDepth::Mono` (plan A-MI2); depends on T011
- [X] T013 [P] [US1] In `src/ui/keys.rs` add `SummarySegment { key, label }` and `summary_segments(state, any_waiting)`; make `summary_for` join them so its output text is byte-identical (data-model.md §7; MI-10)
- [X] T014 [US1] In `src/ui/render.rs` record `StyledSpan`s per theme-roles §4: status symbol+label (Waiting bold, Exited dim), project name (`Accent`, bold), tool/location/time/header counts (`Muted`), flags (`Warning`), keycap (`Background` on `Accent`, bold; plan A-MI1) and summary label (`Muted`); keep `render` text unchanged and pass `PaintPlan` and `ResolvedPalette` to `paint`; depends on T011, T012, T013
- [X] T015 [P] [US1] In `src/session_host/config.rs` change the status-line style to `status_style(theme, depth)` per theme-roles §5 and pass the depth from its callers in `src/ui/mod.rs`; depends on T012
- [X] T016 [US1] Run `cargo test --lib ui::theme ui::render launch session_host::config` and the full `cargo test --all-targets`; confirm no pre-existing expected-text literal changed (SC-002)

**Checkpoint**: US1 complete and demonstrable at today's layout (MVP).

---

## Phase 4: User Story 2 - A framed, modern screen (Priority: P2)

**Goal**: From 60×12: header bar with status chips and version, rounded list pane with `▌` edge, centered rounded modals over a dimmed list, toast notices with level icons, footer mode pill from 30×6; mouse hits follow the new geometry.

**Independent Test**: Draw each screen at 80×24 and 60×12; assert header text, corners, footer pill, modal position and border role, dimmed body; press every drawn row and assert the selection.

### Tests for User Story 2 (write first, must fail)

- [X] T017 [US2] Add `mod chrome` tests in `src/ui/render.rs` per chrome §9: US2-1 header chips and no pill in header, US2-2 corners and footer pill at 80×24, US2-3 delete confirmation centered with `Danger` border and muted body, US2-4 one test per modal mode (centered rounded box, lines equal `render_content` re-wrapped at the inner width, sizes of FR-015), US2-5 toast icons and roles, US2-6 59×20 and 80×11 without header/border/edge but with footer pill, and the 60–200 × 12–60 property test (`assert_contrast` in both themes at `Rgb` and `Indexed256`, mono pairs at `Mono`, and row text equal `render_content`); one contrast test per modal mode at `Rgb` and `Indexed256`
- [X] T018 [P] [US2] Unit tests in `src/ui/mod.rs`: `NoticeKind::level()` mapping of data-model.md §9, US2-8 and SC-005 presses and double-click on every drawn row at 80×24 and 60×12 through `handle_mouse` after a draw, M-1 modal swallows every mouse event and ends a pending double-click
- [X] T019 [P] [US2] Add the framed-screen and click end-to-end test through a private tmux server in `tests/tui_e2e.rs` (chrome §9 last row)

### Implementation for User Story 2

- [X] T020 [US2] In `src/ui/render.rs` add `Tier` with `Tier::of(area, mode)` (data-model.md §5), split today's drawing into `render_content(area)` and keep `render` as tier chrome around it; move the existing text-snapshot helpers to `render_content` (plan A-MI3; MI-07)
- [X] T021 [US2] Add `NoticeKind::level()` and `NoticeLevel` in `src/ui/mod.rs` (data-model.md §9); `Notice` and `Dismiss` unchanged
- [X] T022 [US2] In `src/ui/render.rs` add the footer mode pill drawn at every tier from 30×6: `ModeLabel` table of data-model.md §6 (plan A-MI4), pill spans, segments from `summary_segments`; depends on T020
- [X] T023 [US2] In `src/ui/render.rs` add the header (chrome §3: wordmark gradient at `Rgb`, status chips, version, chip dropping, H-1, H-2) and the rounded list pane with ` Sessions ` title, `▌` edge in place of `>` and the framed empty-list hint (chrome §4); depends on T020
- [X] T024 [US2] In `src/ui/render.rs` add toast drawing with icons, first-line icon and 2-column wrap indent, Browse cap of `body rows − 1`, in `Framed` and `Compact` (chrome §6; FR-017); depends on T021, T023
- [X] T025 [US2] In `src/ui/render.rs` add modal drawing (chrome §5): short and long sizes, `Danger` border for the five `Confirm*` modes else `FocusedBorder`, sentence-case title, dimmed body over `Clear`, today's line builders at the inner width, cursor placement inside the modal, body-overflow rule; empty `App.drawn` while a modal is open; depends on T023
- [X] T026 [US2] In `src/ui/mouse.rs` make hits column- and row-aware on the drawn content rect (`DrawnList.left` / `width` per data-model.md §8 `drawn`), border/header/toast/footer hit nothing and end a pending double-click, `Compact` keeps today's geometry (chrome §8); route in `src/ui/mod.rs`; depends on T023
- [X] T027 [US2] Migrate pre-existing tests that assert screen rows through full `render` or mouse rows through `run_with_screen` to the framed geometry, or size them below 60×12 where chrome is not their subject (plan A-MI3; MI-15) in `src/ui/render.rs`, `src/ui/mod.rs` and `src/ui/mouse.rs`; depends on T025, T026
- [X] T028 [US2] Run `cargo test --lib ui`, `cargo test --test tui_e2e` and the full gates; confirm US2 scenarios 1–8

**Checkpoint**: US1 and US2 both work; the app looks framed at 60×12 and up.

---

## Phase 5: User Story 3 - Projects and session cards side by side (Priority: P3)

**Goal**: At ≥100×12 a Projects sidebar and a Sessions pane of two-row cards with a preview box; braille spinner for Starting; `animation` setting saved in state v14.

**Independent Test**: Draw at 120×30 and 80×24 with `FakeTimer`; assert pane layout, card rows, spinner frames, selection after presses on sidebar and card rows; toggle animation, restart, and see it persisted.

### Tests for User Story 3 (write first, must fail)

- [X] T029 [US3] Add `mod two_pane` tests in `src/ui/render.rs` per two-pane §8: US3-1 two panes with 3 cards × 2 rows at 120×30, US3-2 one pane at 99×30, US3-5 and SC-006 ten clock values 100 ms apart with `FakeTimer`, plus one value earlier than the previous draw (clock backwards: earlier frame, no failure), US3-6 animation off and `Mono` give `◌`, US3-7 folded message, edge cases (no sessions, Unassigned, 100-column crossing keeps selection visible), sidebar narrowing at 24–40 columns and card row 2 drop order as property tests, and `assert_contrast` over the two-pane tier (sidebar, cards, preview box in `AltSurface`) in both themes at `Rgb` and `Indexed256` (SC-001)
- [X] T030 [P] [US3] Unit tests in `src/ui/mod.rs`: US3-3 move down across projects, US3-4 and SC-005 press each sidebar row and card row at 120×30 and double-click attaches, US3-9 per-pane wheel and nearest-visible selection rule, US3-8 animation toggle saved with `FileSink` in a temp dir and reloaded as off, and SC-008 spinner adds no wake-up: with a Starting session, `App::next_wake` returns the same value with animation on and off at several `FakeTimer` values
- [X] T031 [P] [US3] Unit tests in `src/store/mod.rs` for the load table of state-store §2 (v1–13 load with `animation = true` and no rewrite; v14 absent or non-boolean `StoredSettings.animation` is damaged; v>14 untouched) and S1/S2 (data-model.md §10)
- [X] T032 [P] [US3] Integration tests in `tests/state_store.rs` (v13 → v14 on first change) and `tests/settings.rs` (animation persisted and reloaded off)
- [X] T033 [P] [US3] Add the two-pane draw budget at 200×60 with 10 sessions in `tests/budgets.rs` (SC-008)
- [X] T034 [P] [US3] Unit test in `src/ui/settings_screen.rs` for `SettingsItem::Animation` order (between `Bell` and `DefaultTool`), `SettingsItem::ALL` length 8, and `on`/`off` row text

### Implementation for User Story 3

- [X] T035 [P] [US3] Add `Settings.animation` (default per data-model.md §10 `Settings.animation`) in `src/settings.rs`
- [X] T036 [US3] Bump `CURRENT_VERSION` to 14, add `StoredSettings.animation` (required at v14, `None` → `true` below; data-model.md §10 `StoredSettings.animation`) and the load classification in `src/store/mod.rs` (state-store §1–§2); depends on T035
- [X] T037 [US3] Add `SettingsItem::Animation` and toggle on Enter/Space committing like Mouse and Bell in `src/ui/settings_screen.rs`, and handle it in `src/ui/mod.rs`; depends on T035
- [X] T038 [US3] Add `App.sidebar_offset`, `App.card_offset`, `App.layout_was_two_pane`, `App.drawn_panes`, `DrawnPanes`, `DrawnCards`, `CardRow` (data-model.md §8 `App.sidebar_offset`, `App.card_offset`, `App.layout_was_two_pane`, `App.drawn_panes`) in `src/ui/mod.rs` and `src/ui/mouse.rs`
- [X] T039 [US3] In `src/ui/render.rs` draw the two-pane tier: geometry (two-pane §1), Projects rows with edge, fold, counts, badges and narrowing (§2), pane border role by selection, scroll offsets that keep the selection visible and re-derive on tier change (§5); depends on T038, T023
- [X] T040 [US3] In `src/ui/render.rs` draw Sessions pane cards (§3: row 1 and row 2, drop order, `stopping…`, Unassigned, no-sessions hint, folded message naming the fold key) and the preview box in `AltSurface` (§4); depends on T039
- [X] T041 [US3] In `src/ui/render.rs` add the spinner from the injected `PollTimer` (`SPINNER[(ms / 100) % 10]` when animation on and depth not `Mono`, else `◌`; header chip and Projects counts keep `◌`) in rows and cards (§7; plan A-MI8); depends on T035, T040
- [X] T042 [US3] In `src/ui/mouse.rs` and `src/ui/mod.rs` add two-pane hits (project row, either row of a card, nothing elsewhere) and per-pane wheel with the nearest-visible selection rule (§6); depends on T038, T040
- [X] T043 [US3] Run `cargo test --lib`, `cargo test --test state_store --test settings --test budgets` and the full gates; confirm US3 scenarios 1–9

**Checkpoint**: all stories independently functional.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T044 [P] Update the amended contracts (014 `theme.md` §1, §2, T2, T3, P1–P3; 015 `main-screen-mouse.md` geometry; 018 `row-layout.md` chrome and two-pane rules) under `specs/` to point at the 020 contracts
- [X] T045 [P] Update `README.md` / user docs for the `animation` setting, `NO_COLOR`, `COLORTERM` and the layout widths, if the README lists settings or layout
- [X] T046 Run the full quickstart (`specs/020-modern-interface/quickstart.md` §1–§4 and the residue check `pgrep -f '[t]mux -L oxherd-t'`); fix any failure

---

## Dependencies & Execution Order

### Phase Dependencies

- Setup (T001–T003) → US1 → US2 → US3 → Polish. US2 needs US1 roles, spans and `summary_segments`; US3 needs US2 tiers, panes and mouse geometry. Settings/store work in US3 (T035–T037, T031, T032, T034) depends only on Setup and may start earlier in parallel.

### Within Each Story

- Tests first and failing, then types, then render, then mouse, then migration/checkpoint run.
- `src/ui/render.rs` tasks are sequential (same file); `[P]` is used only across different files.

### Parallel Opportunities

- T002 ‖ T003 (same file but independent functions; merge carefully) — otherwise run sequentially if conflicts arise.
- US1 tests: T005, T006, T008 in parallel after T004; impl T013 ‖ T015 once T012 done.
- US2: T018 ‖ T019 beside T017/T020; T021 after T018 (same file `src/ui/mod.rs`).
- US3: T030–T034 in parallel; T035 ‖ T038; T036 ‖ T037 after T035.

### Parallel Example: User Story 3 tests

```text
Task: "Unit tests in src/ui/mod.rs (T030)"
Task: "Unit tests in src/store/mod.rs (T031)"
Task: "Integration tests in tests/state_store.rs and tests/settings.rs (T032)"
Task: "Draw budget in tests/budgets.rs (T033)"
Task: "Settings item test in src/ui/settings_screen.rs (T034)"
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. T001–T003, then T004–T016. Stop and validate: text snapshots unchanged, colors correct, contrast passes in all depths.
2. Ship: this alone gives the color gain with no layout risk.

### Incremental Delivery

1. US1 → test → ship (colors).
2. US2 → test → ship (frame, modals, toasts, footer pill).
3. US3 → test → ship (two panes, spinner, `animation`, state v14).

### Notes

- Out of autonomous scope: a person's visual review in real truecolor and 256-color terminals (quickstart §5); no task waits on it.
- Commit after each task or logical group; run `cargo fmt` and clippy before each commit.
