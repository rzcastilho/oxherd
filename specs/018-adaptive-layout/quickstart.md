# Quickstart: Adaptive Layout for Small Terminals

**Feature**: `specs/018-adaptive-layout` | **Plan**: [plan.md](./plan.md)

How to prove the feature works, end to end, with exit codes only. Behavior is defined in
[contracts/enlarge-message.md](./contracts/enlarge-message.md) and
[contracts/row-layout.md](./contracts/row-layout.md); types in [data-model.md](./data-model.md).

## 1. Prerequisites and gates

- Toolchain from `mise.toml` (Rust 1.100.1 with rustfmt and clippy), tmux 3.x, git; all declared in
  `.autonomous.toml`. No network, no agent tool, no TTY.
- Gates (all must exit 0):

  ```bash
  cargo fmt --check
  cargo clippy --all-targets --all-features -- -D warnings
  cargo test --all-targets
  cargo build --release
  ```

- Residue check after the suite: `tmux -L` sockets and temporary directories created by tests are
  gone (existing `TmuxTestServer` and `TempEnv` drop guards).

Fast loops while implementing:

```bash
cargo test --lib ui::render::tests::adaptive    # row ladder, message, short windows
cargo test --lib ui::tests::too_small           # input gate, restore, background work
cargo test --test tui_e2e resize                # attach resize and real-terminal message
```

## 2. Requirement → test map

Unit tests live in a new `mod adaptive` inside the `tests` module of `src/ui/render.rs` and a
new `mod too_small` inside the `tests` module of `src/ui/mod.rs`; e2e tests in
`tests/tui_e2e.rs`. Names are the planned names.

| Requirement | Test | Checks |
|---|---|---|
| FR-001, SC-001 | `render::adaptive::rows_fit_at_every_width_from_30_to_200` | Every W in 30..=200 × corpus (all five statuses, both tools, all three locations, flags, stopping, ASCII/CJK/emoji/combining/halfwidth names): symbol, label, and name prefix or `…` present; `cells(row) <= W`; one line. Checked on the `session_line` string and on the `TestBackend` row. |
| FR-002, FR-003, SC-002 | `render::adaptive::columns_drop_in_order_and_never_return` | For W from 200 down to 30, the set of shown parts only shrinks, in the order time, tool, location, then name cut; two rows with different name lengths drop at different W. |
| US1-1, US1-2 | `render::adaptive::the_worked_example_narrows_as_the_contract_says` | Exact rows of contracts/row-layout.md §2 at 80, 60, 58, 46, 45, 30. |
| US1-3, FR-006 | `render::adaptive::a_long_name_is_cut_with_an_ellipsis_and_never_wraps` | `a-very-long-…` at 30; the next screen row is not a continuation. |
| FR-004 | `render::adaptive::stopping_then_reduced_status_give_way_after_the_name` | `Working reduced status` (with and without stop) and `Starting slow start` + stop at 30..=44: exact step per contract §2. |
| FR-004 | `render::adaptive::question_mark_and_slow_start_never_drop` | ` ?` and ` slow start` present at every W ≥ 30. |
| FR-005 | `render::adaptive::header_cuts_the_name_then_clips_the_counts` | Name `…` first, then tail clipped at W; tail order unchanged; no second line. |
| FR-005 | `render::adaptive::unassigned_rows_and_header_fit_at_30` | Unassigned row with stop at 30 is 29 columns; header cut with `…`. |
| US1-4, FR-007, FR-008 | `render::adaptive::wide_names_lay_out_at_80_60_45_30` | `日本語プロジェクト` / `設計レビュー`: no row wider than W, no split wide character, tool column starts at `cells(head)+cells(name)`. |
| US1-6, FR-008 | `render::adaptive::rows_of_equal_display_width_lay_out_identically` | `設計レビュー` vs `design-rev12`: same `cells`, same step, same column positions at every W. |
| FR-007 | `render::adaptive::cells_matches_what_the_buffer_draws` | For each corpus string, `cells(s)` equals the columns the buffer fills; `ｶﾞｲﾄﾞ` is 5. |
| FR-007 | `render::adaptive::cuts_never_split_a_cluster` | `truncate_name` and `wrap` on ZWJ emoji, combining accents, CJK, halfwidth marks never cut inside a cluster. |
| US1-5, FR-006 | existing `preview_lines_are_cut_with_an_ellipsis_to_the_list_width` (moved to 30×7) | Preview cut with `…`, one line. |
| FR-009, US2-6 | `render::adaptive::minimum_is_30_by_6` | `below_minimum` for 30×6, 29×6, 30×5, 0×0, 200×60; `MIN_WIDTH`/`MIN_HEIGHT` values. |
| FR-010, US2-1 | `render::adaptive::message_at_29_by_24_and_30_by_5` | Exact rows and columns of contracts/enlarge-message.md §3; no list, notice, or summary text anywhere. |
| FR-010 | `render::adaptive::message_names_the_quit_key_in_force` | Default `q`; Quit rebound to `x` and `F10` → `Press x to quit.` |
| FR-010 | `render::adaptive::message_replaces_the_empty_state_hint` | No projects, 20×10 → message, no `Add a project to begin`. |
| FR-011, US2-7 | `render::adaptive::message_is_clipped_down_to_zero` | 10×2 (`Window too` / `small.`), 1×1 (`W`), 1×0, 0×1, 0×0 draw without panic. |
| FR-010 (paint) | `render::adaptive::message_paints_base_only` | `PaintPlan { selected_row: None, notice_rows: 0..0, summary_row: None }`; every cell has the base style. |
| FR-015, A-3 | `render::adaptive::other_modes_keep_their_layout_below_the_minimum` | `Input`, `NewSession`, `QuickPrompt`, `ConfirmStop`, `ConfirmDelete`, `Settings`, key-bindings section, `Help`, `FinalOutput` at 20×5: no message text; their own content shown. |
| FR-017, US3-1 | `render::adaptive::selected_row_stays_on_screen_at_heights_24_12_8_6` | 12 sessions; selection first, middle, last; selected row inside the list area. |
| FR-017, US3-2 | `render::adaptive::preview_is_cut_before_rows_are_hidden` | Preview lines drop from the bottom; every row that fit before still shows. |
| FR-017, US3-3 | `render::adaptive::notices_leave_one_list_row_and_the_summary_at_6_rows` | Five notice lines at 80×6: row 0 selected row, rows 1–4 first notice lines in kind order, row 5 summary. |
| FR-017 | `render::adaptive::key_summary_is_clipped_not_wrapped` | At 30×6 the summary is one row, cut at column 30. |
| FR-012, SC-003, US2-2 | `ui::too_small::restoring_the_size_keeps_selection_folds_and_offset` | Draws 80×24 → 29×24 → 30×5 → 1×1 → 80×24 with a selected session, a folded project, and a scrolled list: message on each small draw, list on the first ≥ 30×6 draw, same `selected`, `folded`, `offset`. |
| FR-013, SC-004, US2-3 | `ui::too_small::keys_other_than_quit_do_nothing` | After a 20×5 draw, every bound action key and an unbound key: `mode`, `selected`, `offset`, notices unchanged; scripted host records no call. |
| FR-013, US2-4 | `ui::too_small::quit_and_ctrl_c_quit` | Quit key and `Ctrl+C` set `should_quit`; scripted host records no stop. |
| FR-013 | `ui::too_small::mouse_does_nothing` | Left press on a row's frame position, double press, and wheel: no selection, fold, attach, or offset change; `click` stays `None`. |
| FR-014, SC-004, US2-5 | `ui::too_small::ticks_and_the_bell_continue` | With the message drawn, a scripted status change to Waiting rings the `RecordingBell` once; the row shows Waiting after the list returns. |
| FR-020, SC-007 | `ui::too_small::resizing_to_1x1_and_back_writes_no_state` | Run loop with scripted `Event::Resize` 80×24 → 1×1 → 80×24 and `MemorySink`: no write recorded. |
| FR-018, FR-019, SC-005, US4-1, US4-2 | `tui_e2e::resize_while_attached_reaches_the_agent` (extended) | Attach at 80×24; resize to 100×30, then 50×20; the fake agent records `29 100` then `19 50`, each within `ATTACH_BUDGET` measured around `wait_until`; detach; the key summary is on row 20 of 20 and clipped to 50 columns. |
| FR-018, FR-019, US4-3 | `tui_e2e::detach_below_the_minimum_shows_the_enlarge_message` | Attach at 80×24; resize to 25×10 (agent records `9 25`, no message while attached); detach → `Window too small` on screen; resize to 80×24 → list with the same selected row. |
| US2 (real terminal), SC-007 | `tui_e2e::enlarge_message_replaces_and_restores_the_list_in_the_real_terminal` | Unattached, resize to 25×10 → message; send `j` and `Enter` → screen unchanged, no attach; resize to 120×12 → list with the same selection; `state.json` bytes equal before and after. |
| FR-016 | `render::adaptive::minimum_is_30_by_6` + review | The numbers appear in code only as `MIN_WIDTH`/`MIN_HEIGHT`; the message text formats them. |
| FR-020 | `tests/architecture.rs` (unchanged) | Crate set unchanged; no network code. |
| FR-021, A-2 | updated existing tests (plan.md, Testing) | Exact rows at widths where they already fit are unchanged. |

## 3. End-to-end scenario (what the e2e tests do)

1. Start the manager in a throwaway tmux server at 80×24 with one project and a fake agent that
   writes `stty size` to a file on `SIGWINCH` (`AttachRun::new`, `write_agent`, `start`).
2. Create `session-1`, attach (`run.attach("Ctrl+] Detach  session-1 · api")`).
3. `tmux resize-window -t <session> -x 100 -y 30`; wait until the file says `29 100`; assert the
   wait took at most 500 ms. Repeat with `-x 50 -y 20` → `19 50`.
4. Detach (`C-]`); the screen has 20 rows and its last row is the key summary cut to 50 columns.
5. Second test: attach, resize to 25×10 (`9 25`), detach; the screen shows
   `Window too small` (wrapped, centered) and no key summary; resize to 80×24; the list returns
   with `> ` on `session-1`.
6. Third test (not attached): resize to 25×10 → message; send `j` and `Enter` → screen text
   identical, the agent's attach count unchanged; resize to 120×12 → list; `state.json` bytes
   identical to the copy read before the first resize.

Expected outcome: `cargo test --test tui_e2e` exits 0; a failure names the step through the
`wait_until` liveness message.
