---

description: "Task list for 014-settings-screen: Settings Screen and Themes"
---

# Tasks: Settings Screen and Themes

**Input**: Design documents from `/specs/014-settings-screen/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (`settings-screen.md`, `theme.md`, `state-store.md`, `main-screen.md`), quickstart.md

**Tests**: INCLUDED. Constitution II requires tests written before or with the code, failing first. Each story lists its tests before its implementation. Test names are indicative (quickstart.md §2 maps every FR, SC, and US scenario to a check).

**Organization**: Tasks are grouped by user story. Phase 1 and Phase 2 come first and block every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4 (maps to spec.md user stories)
- Citations `data-model.md` `Entity.field` point to the canonical field definition (type, range, default). The task adds no constraint beyond it unless it says so.

## Path Conventions

Single Rust package at the repository root: library in `src/`, integration tests in `tests/`. No new directory. Inline unit tests (`#[cfg(test)]`) live in the same file as the code under test, so a test task and its implementation task for one file are never `[P]` with each other.

Gates (quickstart.md §1), run after each phase: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`.

---

## Phase 1: Setup

**Purpose**: Confirm the baseline and register the new modules.

- [X] T001 Run the gates of quickstart.md §1 on the unchanged branch and confirm they pass (baseline before any change). Nothing to edit.
- [X] T002 Register the two new modules in `src/ui/mod.rs` (`mod settings_screen;` and `mod theme;`) and create `src/ui/settings_screen.rs` and `src/ui/theme.rs` with only a module doc comment each, so later tasks edit files that already exist. The crate must still build.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The `Settings` domain and saved-state format 9. Every story reads or writes these.

**⚠️ CRITICAL**: No user story starts until this phase is complete.

- [X] T003 [P] Write failing unit tests in `src/settings.rs` for: `Settings::default()` (system, bell on, `None`, isolation on, limit 10; `data-model.md` `Settings.theme`, `Settings.bell_enabled`, `Settings.default_tool`, `Settings.default_isolation`, `Settings.session_limit`); `ThemeChoice` `as_str`, `parse`, and `next` cycle `System → Light → Dark → System`; the `SessionLimit::parse` table (`"1"`, `"9999"`, `"007"` accepted; `""`, `"0"`, `"10000"`, `"abc"`, `"12a"`, `"99999999999999999999"` rejected with `LimitError`); `get()` returns `usize`.
- [X] T004 Implement the domain in `src/settings.rs` per research ST-08: `ThemeChoice`, `SessionLimit(u16)` with `parse`/`get`/`Default`, `LimitError`, and the new `Settings` fields (`data-model.md` `Settings.theme`, `Settings.default_tool` as `Option<ToolId>`, `Settings.default_isolation`, `Settings.session_limit`). Fix every existing `Settings { bell_enabled: .. }` construction site in `src/` and `tests/` so the crate compiles (use `..Settings::default()` where only the bell matters). Depends on T003.
- [X] T005 [P] Write failing unit tests in `src/store/mod.rs` for format 9 per `contracts/state-store.md` §1, §2, §4: byte-stable round trip of non-default values; version 1 to 5 load all five defaults; version 6 to 8 load their `bell_enabled` plus four defaults; no rewrite on load; version-9 damaged cases with the exact messages for an absent field, a wrong JSON type, an unknown theme, a `default_tool` that is not a session tool id, and a `session_limit` of 0 or above 9999 (`data-model.md` `StoredSettings.theme`, `StoredSettings.default_tool`, `StoredSettings.session_limit`, `StoredSettings.default_isolation`).
- [X] T006 Implement format 9 in `src/store/mod.rs` per research ST-09: `CURRENT_VERSION = 9`; `StoredSettings` with all five fields required (`data-model.md` `StoredSettings.theme`, `StoredSettings.bell_enabled`, `StoredSettings.default_tool` via `present_or_null`, `StoredSettings.default_isolation`, `StoredSettings.session_limit`); insert the defaults of the four new fields into the `settings` object for files of version 1 to 8 before deserializing; `validate` with the messages of `contracts/state-store.md` §2; conversion to `Settings` only after validation. Update the changed checks in this file: `DEFAULT_TEXT` and written-version assertions `8` → `9`. Depends on T004, T005.
- [X] T007 [P] Extend `tests/state_store.rs`: version-9 damaged cases (one per row of `contracts/state-store.md` §2), version 6 to 8 file with `bell_enabled: false` loads with four defaults and is not rewritten, and the newer-version fixture `{"version":9}` → `{"version":10}` with `supported: 8` → `9` (changed check). Depends on T006 to pass.
- [X] T008 Update the changed checks in `src/launch.rs` tests: the default state text (version 9 with five settings fields), the written-version assertions `8` → `9`, and the newer-version fixture `{"version":9}` → `{"version":10}` with `supported: 8` → `9`. Depends on T006.

**Checkpoint**: Settings domain and format 9 are in place; `cargo test --all-targets` passes.

---

## Phase 3: User Story 1 - Open Settings and change a value that takes effect at once and lasts (Priority: P1) 🎯 MVP

**Goal**: `s` opens a Settings screen with the five items and their values. Theme, bell, and default isolation change with Enter or Space, are saved at once (only when the save succeeds), and last across restart. The bell reads the setting at ring time.

**Independent Test**: In a `TestBackend` run, open Settings, turn the bell off, close Settings, assert the state file holds bell off; relaunch on the same state file and assert Settings shows bell off. On a failing sink, assert the old value stays on screen and in force with M-SET-SAVE.

**Scope note**: In this story the default-tool and session-limit rows are drawn with their values, but Enter or Space on them does nothing yet (the default-tool cycle is US4, the limit entry is US3). The theme item is saved here; painting it is US2.

### Tests for User Story 1 ⚠️ (write first, see them fail)

- [X] T009 [P] [US1] In `src/ui/keys.rs` tests: plain `s` maps to `Action::Settings` while `S` and Shift+`S` stay Stop; the six browse summaries of `contracts/main-screen.md` §2 (changed checks: every existing browse-summary assertion gains `s Settings` before `q Quit`); the two Settings summaries of `contracts/settings-screen.md` §6.
- [X] T010 [US1] Implement in `src/ui/keys.rs`: `Action::Settings` bound to plain `s` with label `Settings`; `SummaryState::Settings` and `SummaryState::SettingsEntry`; `s Settings` placed just before `q Quit` in each browse summary (A-ST6). Depends on T009.
- [X] T011 [P] [US1] In `src/ui/settings_screen.rs` tests: movement without wrap (Up/`k`, Down/`j`; nothing past the first or last item); `SettingsView.selected` starts on Theme (`data-model.md` `SettingsView.selected`); Enter and Space on Theme cycle `system → light → dark → system`, on Bell and on Default isolation toggle, each returning `SettingsKey::Change(next Settings)`; Esc returns `Close`; every other key, Ctrl+C and main-screen letters (`n`, `q`, `S`, `X`, `w`) included, returns `Nothing`; Enter/Space on Default tool and Session limit return `Nothing` in this story; the values shown per `contracts/settings-screen.md` §2 including `(automatic)`, `(not installed)`, and `unavailable (no supported tool is installed)` (`data-model.md` `SettingsView.installed`; test name `tool_values_automatic_not_installed_unavailable`).
- [X] T012 [US1] Implement `SettingsView`, `SettingsItem`, `SettingsKey` in `src/ui/settings_screen.rs` per research ST-04, ST-05, ST-10 (display part only): `SettingsView::key(&mut self, key, &Settings) -> SettingsKey`, the value-text function, and a constructor taking the installed session tools (`data-model.md` `SettingsView.selected`, `SettingsView.entry`, `SettingsView.error`, `SettingsView.installed`). Tool names come from `SESSION_TOOLS`, `ToolId::parse`, and `ToolId::display_name` only (architecture rule). Depends on T011.
- [X] T013 [P] [US1] In `src/ui/render.rs` tests: `settings_lists_exactly_five_items_snapshot` (title `Settings`, five item lines, label padded to 18 columns, `> ` marker, no mouse or key-binding item); `settings_at_80x24` (items, notices, and key summary all visible); `settings_clips_at_40x10_and_20x6` (lines clipped, selected item stays visible by scrolling); changed checks: every browse-summary row assertion in this file gains `s Settings` before `q Quit`.
- [X] T014 [US1] Implement Settings drawing in `src/ui/render.rs` per `contracts/settings-screen.md` §2 and ST-16: `render_settings` replaces the list area, notices and key summary keep their rows, `summary_state` returns the Settings states. Depends on T012, T013.
- [X] T015 [P] [US1] Update the changed checks in `tests/tui_e2e.rs` and `tests/projects.rs`: every assertion that contains a browse-summary row changes `… q Quit` → `… s Settings  q Quit`.
- [X] T016 [US1] In `src/ui/mod.rs` tests (use `MemorySink`, `MemorySink::failing`, `FakeTimer`, `RecordingBell`, recording host and workspace fakes): `s_opens_settings_with_theme_selected`; `esc_closes_settings_keeping_selection_and_folds`; `settings_change_is_saved_and_in_force` (bell off saved and in force); `settings_save_failure_keeps_old_value_and_says_so` (old value on screen and in force, M-SET-SAVE exact text from `contracts/settings-screen.md` §5, no saved state); `settings_unconfirmed_save_applies_with_notice` (M-SAVE-UNCONFIRMED); `bell_off_from_settings_silences_next_transition` and `bell_on_again_rings_next_transition`; `ticks_continue_while_settings_open`; `settings_keys_never_call_gateways` (K1); Ctrl+C inert in Settings; two quick edits apply in order (K2); opening, closing, and moving write nothing (W2); a notice showing does not hide Settings or its summary.
- [X] T017 [US1] Implement in `src/ui/mod.rs`: `Mode::Settings(SettingsView)`; `Action::Settings` dispatch from `Mode::Browse` only; the Settings key routing with Ctrl+C ignored in this mode (A-ST3); `App::commit_settings(services, next) -> CommitOutcome` as the third copy of the `commit` pattern (ST-06): `Applied`/`AppliedUnconfirmed` set `App.settings`, `NotApplied` shows M-SET-SAVE (`StateWrite` notice with the OS error lines) and keeps Settings open on the old value; tool lookup through `ToolLookup::installed()` once on open (ST-14). Depends on T010, T012, T014, T016.
- [X] T018 [P] [US1] Create `tests/settings.rs` on the launch rig of `tests/common/mod.rs` with scenario A of quickstart.md §3 limited to bell and default isolation (`values_survive_restart`: `s`, Down, Enter, Down×2, Enter, Esc, `q`; `state.json` is version 9 with the changed values; relaunch shows `off`, `off`) and scenario D (`older_file_untouched_and_defaults_shown`: a version-8 file with `bell_enabled: false` stays byte-identical after launch and quit; Settings shows bell `off`, theme `system`, limit `10`).
- [X] T019 [P] [US1] In `tests/budgets.rs` add `settings_keys_within_100_milliseconds_with_10_sessions` (SC-001, SC-009): open Settings, move, and toggle with 10 sessions; each key within the existing 100 ms budget.

**Checkpoint**: US1 works alone: `s`, change, save, restart, M-SET-SAVE on a failing save. Gates pass.

---

## Phase 4: User Story 2 - Choose a light, dark, or system theme (Priority: P1)

**Goal**: The whole manager draws in light or dark, resolved from the chosen theme. "system" follows `COLORFGBG` at launch and on each selection of "system", and falls back to dark. Every cell uses a palette pair of at least 4.5:1; status keeps symbol and label.

**Independent Test**: Draw every screen kind on a `TestBackend` in both themes and assert each cell's `(fg, bg)` is a palette pair; compute the ratio of all 8 pairs; drive "system" with `ScriptedSignal` (light, dark, absent) and assert Light, Dark, Dark and the read count.

**Depends on**: US1 for the Settings screen where the theme is switched; the painting itself is testable without it.

### Tests for User Story 2 ⚠️

- [X] T020 [P] [US2] In `src/ui/theme.rs` tests per `contracts/theme.md` §5: `every_pair_meets_4_5_to_1` (WCAG ratio computed from the indices, not from the contract table); `palette_uses_only_indexed_16_to_255`; no text modifier set by the theme (T3); `colorfgbg_table` (`15;0` Dark, `0;15` Light, `12;default;0` Dark, `0;7` Light, `default`, empty, non-numeric, above 15, non-UTF-8 → `None`); `resolve_table` for the five rows of `contracts/theme.md` §4.
- [X] T021 [US2] Implement `src/ui/theme.rs` per `contracts/theme.md` §1 to §4 and ST-01, ST-03, ST-07: `Theme`, `Brightness`, `Pair`, `Palette` with roles `base`, `selected`, `summary`, `notice` and the exact indices of §1, `PaintPlan { selected_row, notice_rows, summary_row }`, `paint(buffer, area, &plan, palette)`, `contrast`, `trait ThemeSignal`, `ColorFgBg`, `resolve(choice, signal)` (`data-model.md` `Theme`, `Palette`, `PaintPlan`, `ThemeSignal`). Depends on T020.
- [X] T022 [P] [US2] In `src/ui/render.rs` tests: `themed_cells_use_only_palette_pairs` for every screen kind (list, empty hint, header, key summary, session form, every confirmation, Quick prompt, final output, notices, Settings, Settings with entry open if US3 is done) in both themes (P1); `status_symbol_and_label_present_in_both_themes` for Starting, Working, Waiting, Idle, Exited (`◌ Starting`, `● Working`, `◆ Waiting`, `◇ Idle`, `○ Exited`); `selected_row_keeps_marker_when_themed`; existing `render` snapshots stay unchanged (P2).
- [X] T023 [US2] Change `render::render` in `src/ui/render.rs` to return a `PaintPlan` (selected list row or selected Settings item, notice rows, summary row) while still drawing plain text. Depends on T021, T022.
- [X] T024 [P] [US2] In `src/ui/testing.rs` add `ScriptedSignal { answer: Cell<Option<Brightness>>, reads: Cell<usize> }` implementing `ThemeSignal`, and a `theme_signal` in `services()` (harness edit; no expected value changes). Depends on T021.
- [X] T025 [US2] In `src/ui/mod.rs` tests: `theme_change_redraws_in_new_palette_at_once` (through `run_with_screen` and `TestBackend`; US2-1); `selecting_system_reads_signal_once_and_shows_system` (US2-5, US2-7; R1 read count, R2 Settings shows `system`); resolution with `ScriptedSignal` light, dark, absent. Changed checks: the run-loop snapshot `run_leaves_the_screen_drawn_before_the_last_event` compares symbols, plus a separate assertion that every style is a palette pair.
- [X] T026 [US2] Implement in `src/ui/mod.rs`: `Services.theme_signal: Box<dyn ThemeSignal>` and `App.theme: Theme` (`data-model.md` `Services.theme_signal`, `App.theme`); `commit_settings` re-resolves `App.theme` when the committed theme changed, reading the signal only when it is `System` (R1); the run loop draws with `render` then `theme::paint` inside one `terminal.draw` closure (P4). Depends on T017, T023, T024, T025.
- [X] T027 [P] [US2] In `src/launch.rs` tests: `first_run_theme_is_system` (US2-6); `system_theme_follows_colorfgbg_at_launch` with `COLORFGBG` light, dark, and unset injected through `LaunchEnv.agent_env` (SC-006); changed check: the run-loop buffer snapshot compares symbols plus a palette-pair assertion.
- [X] T028 [US2] Implement in `src/launch.rs`: build `ColorFgBg` from the `COLORFGBG` entry of `LaunchEnv.agent_env` (no new `std::env` read, ST-03), set `Services.theme_signal`, and resolve `App.theme` at launch from the saved theme. Never store the signal or the resolved theme (W3). Depends on T026, T027.
- [X] T029 [P] [US2] In `tests/budgets.rs` add `theme_signal` to the `Services` construction (harness edit). Depends on T026.

**Checkpoint**: Both themes draw, "system" resolves per signal, and US1 still passes.

---

## Phase 5: User Story 3 - Set how many agents the machine can bear (Priority: P1)

**Goal**: The session limit is a setting (1 to 9999, default 10) edited by typing digits in Settings. New sessions are refused at or above the limit with the FR-016 text. Lowering the limit stops nothing.

**Independent Test**: With 5 fake live sessions set the limit to 3: all 5 keep running and `n` is refused with `5 of 3`; delete to 2 and a session is accepted. Entries `0`, empty, `10000`, `abc` are rejected with the old limit kept.

### Tests for User Story 3 ⚠️

- [X] T030 [P] [US3] In `src/ui/settings_screen.rs` tests: Enter/Space on Session limit opens `SettingsView.entry` prefilled with the current limit, cursor at the end; printable characters insert, Backspace deletes; Enter with a valid value returns `Change` and closes the entry (`data-model.md` `Settings.session_limit`); Enter with `""`, `0`, `10000`, `abc`, `99999999999999999999` sets `SettingsView.error` to M-SET-LIMIT (exact text, `{old}` filled), keeps the entry open and the limit unchanged; Esc discards the entry; any key clears the shown error first; other keys do nothing (`invalid_limit_entry_shows_message_and_keeps_limit`).
- [X] T031 [US3] Implement the entry in `src/ui/settings_screen.rs` using the existing text input of `src/ui/input.rs`, validating with `SessionLimit::parse` (A-ST5: any printable character accepted, validated on Enter; leading zeros accepted). Depends on T030.
- [X] T032 [P] [US3] In `src/ui/render.rs` tests: with the entry open the Session limit value is the entry text and the terminal cursor sits at the entry cursor; the M-SET-LIMIT line shows under the items, wrapped to the width; `settings_resize_keeps_entry` (K3: selected item, entry text, and cursor survive a resize).
- [X] T033 [US3] Draw the entry, its cursor, and the M-SET-LIMIT line in `src/ui/render.rs` (`contracts/settings-screen.md` §2). Depends on T031, T032.
- [X] T034 [US3] In `src/ui/mod.rs` tests: `limit_from_settings_blocks_and_unblocks` (5 live, limit 3 → refused with `5 of 3`; delete to 2 → accepted; raise 3 → 4 → accepted); `lowering_limit_stops_nothing`; `both_tools_count_toward_limit`; `limit_message_points_to_settings` with the exact FR-016 text (changed check: the old "a later release" text goes); a failed save of a limit entry keeps the old limit and shows M-SET-SAVE. Allowed harness edit: the four `rig.services.limit = 1` lines become `rig.app.settings.session_limit` set to a `SessionLimit` of 1 (no expected value changes).
- [X] T035 [US3] In `src/ui/mod.rs`: remove `Services.limit`; `open_session_form` and `start_session` compare `sessions.live_count()` with `self.settings.session_limit.get()` (`data-model.md` `Settings.session_limit`); `Notice::session_limit` uses the FR-016 text of `contracts/settings-screen.md` §5; no code path stops, changes, or deletes a session on a limit change (FR-015). Depends on T031, T034.
- [X] T036 [P] [US3] In `src/launch.rs` remove `SESSION_LIMIT` and the `limit` field from the `Services` construction. Depends on T035.
- [X] T037 [P] [US3] Remove the `limit: 10` field from `services()` in `src/ui/testing.rs` and from the `Services` construction in `tests/budgets.rs` (harness edits). Depends on T035.
- [X] T038 [P] [US3] In `tests/settings.rs` add scenario B `limit_three_with_five_running` (real tmux, fake agents: five live, limit 3, host still lists five, `n` shows M-S-LIMIT with `5 of 3`, delete three, `n` opens the form) and extend scenario A with the limit steps (Down×3 to Session limit, Enter, Backspace×2, type `7`, Enter; relaunch shows `7`; `state.json` has `session_limit: 7`). Depends on T035.

**Checkpoint**: Limit works end to end; US1 and US2 still pass.

---

## Phase 6: User Story 4 - Start new sessions with the tool and isolation I usually want (Priority: P2)

**Goal**: The default tool can be cycled in Settings; the new-session form preselects it when installed (else the first installed tool) and starts the isolation switch at the default when isolation is available. Form edits never change the saved defaults.

**Independent Test**: Default tool Antigravity (installed) and default isolation off: the form on an isolation-capable project shows Antigravity and switch off. Default tool not installed: the form preselects the first installed tool and the saved choice is unchanged.

### Tests for User Story 4 ⚠️

- [X] T039 [P] [US4] In `src/ui/form.rs` tests: `with_tool(Some(id))` sets the index of `id` when it is in `tools`, keeps 0 otherwise, and `None` keeps 0 (`data-model.md` `Session form.tool`); `isolated_default_applies_only_when_available`: `isolated` is `isolation_enabled() && default` (`data-model.md` `Session form.isolated`); Space in the form still toggles when enabled.
- [X] T040 [US4] Implement `SessionForm::with_tool(Option<ToolId>)` and `SessionForm::with_isolated_default(bool)` in `src/ui/form.rs` per ST-12 and ST-13 (`data-model.md` `Session form.tool`, `Session form.isolated`). Depends on T039.
- [X] T041 [P] [US4] In `src/ui/settings_screen.rs` tests: Enter/Space on Default tool steps in `SESSION_TOOLS` order with wrap; from `None` it stores the tool after the one shown `(automatic)`, or the first session tool when none is installed; once chosen it never returns to `None` (`data-model.md` `Settings.default_tool`); `SettingsView.installed` is refreshed after each tool change.
- [X] T042 [US4] Implement the default-tool step in `src/ui/settings_screen.rs` per ST-10. Depends on T041.
- [X] T043 [US4] In `src/ui/mod.rs` tests: `form_preselects_default_tool` (both tools); `form_falls_back_when_default_tool_missing` (saved choice unchanged); first run preselects the first installed tool (US4-2); `form_switch_change_keeps_saved_default` and `form_tool_change_keeps_saved_default` (`MemorySink` settings unchanged); isolation unavailable → switch off and disabled whatever the default; the reopen path after a creation failure keeps the user's tool and switch; no installed tool keeps M-S-NO-TOOL.
- [X] T044 [US4] In `src/ui/mod.rs`: `open_session_form` applies `with_tool(settings.default_tool)` and `with_isolated_default(settings.default_isolation)` (not on the reopen-after-failure path); a committed default-tool change refreshes `SettingsView.installed` with one `ToolLookup::installed()` call. Depends on T040, T042, T043.
- [X] T045 [P] [US4] In `tests/sessions.rs` extend one existing form scenario with a saved default tool (Antigravity) and default isolation off, and assert the form preselection (`contracts/main-screen.md` §5). Depends on T044.

**Checkpoint**: All four stories work; the full suite passes.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T046 [P] Run `cargo test --test architecture` and confirm: dependency set unchanged, no network code, `cfg(target_os` only in `src/platform.rs`, no tool names in `src/ui/` (FR-019). Fix any new violation in the touched file.
- [X] T047 [P] Search for stale text and leftovers: `grep -rn "later release\|SESSION_LIMIT\|services.limit" src tests` must find nothing; no `unwrap`/`expect`/`panic` or `unsafe` in the new library code (`src/settings.rs`, `src/ui/settings_screen.rs`, `src/ui/theme.rs`, the changed parts of `src/store/mod.rs`).
- [X] T048 Run the full gates of quickstart.md §1 (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`) and the residue check of quickstart.md §1 (no leftover `oxherd-t` tmux servers).
- [X] T049 Walk quickstart.md §2 and confirm every FR-001 to FR-019 and SC-001 to SC-009 row names a test that exists and passes; rename or add a test where a row has none.

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup; blocks all stories.
- **US1 (Phase 3)**: after Foundational. MVP.
- **US2 (Phase 4)**: after Foundational; uses the Settings screen and `commit_settings` of US1 (T017) to switch themes in the UI. Start after US1.
- **US3 (Phase 5)**: after US1 (needs `Mode::Settings`, `commit_settings`, and `SettingsView`).
- **US4 (Phase 6)**: after US1 (Settings screen); independent of US2 and US3 except for shared files, so run it after them to avoid conflicts in `src/ui/mod.rs`.
- **Polish (Phase 7)**: after all stories.

### Within Each Story

- Tests first and failing, then implementation of the same file (T003→T004, T005→T006, T009→T010, T011→T012, T020→T021, T030→T031, T039→T040, T041→T042).
- `src/ui/mod.rs` tasks (T016, T017, T025, T026, T034, T035, T043, T044) are strictly sequential: one file, shared test rig.
- `src/ui/render.rs` tasks (T013, T014, T022, T023, T032, T033) are sequential for the same reason.

### Parallel Opportunities

- Phase 2: T003, T005, T007 (three different files, tests only).
- US1: T009, T011, T013, T015 (four files) at the start; T018 and T019 at the end.
- US2: T020, T022, T027 at the start; T024 and T029 beside T026/T028.
- US3: T030 and T032 together; T036, T037, T038 together after T035.
- US4: T039 and T041 together; T045 alone at the end.
- Polish: T046 and T047.

### Parallel Example: User Story 1 (test tasks)

```text
Task: "T009 keys.rs tests (Action::Settings, summaries)"
Task: "T011 settings_screen.rs tests (key table, values shown)"
Task: "T013 render.rs tests (Settings snapshots, changed summary rows)"
Task: "T015 tests/tui_e2e.rs and tests/projects.rs summary strings"
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Phase 1 and Phase 2.
2. Phase 3 (US1).
3. **Stop and validate**: `s`, toggle bell, quit, relaunch; failing sink keeps the old value; gates pass.

### Incremental Delivery

1. Setup + Foundational → format 9 and domain ready.
2. US1 → Settings screen that saves (MVP).
3. US2 → themes and "system".
4. US3 → session limit from Settings with the new message.
5. US4 → form defaults.
6. Polish.

### Parallel Team Strategy

After Phase 2, one developer does US1. Once US1 is merged, US2, US3, and US4 touch the same large files (`src/ui/mod.rs`, `src/ui/render.rs`), so run them one after another, or split by file ownership and rebase often.

---

## Notes

- Out of autonomous scope (plan.md): how the themes look in a real terminal, which real terminals set `COLORFGBG`, and the macOS CI result. No task covers them.
- Every changed check named in plan.md "Technical Context" is assigned: store and launch version and fixture changes (T006, T007, T008), browse summary strings (T009, T013, T015), M-S-LIMIT text (T034), run-loop snapshots (T025, T027).
- Commit after each task or logical group. Stop at any checkpoint to validate the story alone.
