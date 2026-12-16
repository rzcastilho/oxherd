# Quickstart: Validate Live Status for Antigravity Sessions

Every step runs in the `autonomous` container with no person, no real Antigravity, no login, and
no network. The fake `antigravity` executables and the authored screens stand in for the tool
(constitution I and II).

## 1. Prerequisites and gates

- The toolchain comes from `mise.toml` (Rust 1.100.1, rustfmt, clippy). `tmux` 3.x and `git` come
  from `.autonomous.toml`.
- Run the mandatory gates from the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Expected result: all four exit with code 0.

## 2. Requirement → check map

| Requirement | Check (file::test) |
|---|---|
| FR-001 to FR-005, SC-003 | `tests/antigravity_samples.rs::every_sample_matches_its_header`, `::required_samples_are_present`; `src/adapters/antigravity.rs` cue tables (activity, live dialog, old dialog below the input, mixed, unknown) |
| FR-002 (pure; question row) | `tests/adapter_contract.rs::antigravity_keeps_the_contract` (both modes); sample `question:` headers |
| FR-006 (mode constant) | `src/adapters/antigravity.rs::registered_instance_is_full_mode`; `tests/architecture.rs::status_mode_named_only_in_adapters` |
| FR-007 (reduced = 012) | `src/adapters/antigravity.rs::reduced_mode_is_the_012_adapter`; samples assertion 4 |
| FR-008 (row note) | `src/ui/render.rs::reduced_status_note_on_working_row_without_idle`, `::no_reduced_note_with_idle`, `::reduced_note_only_on_working`, `::reduced_note_survives_narrowing` |
| FR-009, FR-010, FR-011 (bell, jump, preview), SC-001, SC-002, SC-006, SC-007 | `src/ui/mod.rs` tests `full_antigravity_*` (sample replay through the rig); `tests/live_status.rs::antigravity_waiting_rings_and_w_jumps` |
| FR-012 (delivery by capability), SC-008 | `src/ui/mod.rs::full_antigravity_held_prompt_delivered_at_idle`, `::reduced_antigravity_held_prompt_delivered_at_working`, `::full_antigravity_held_prompt_once_across_restart_and_save_failure`, `::reduced_antigravity_held_prompt_once_across_restart_and_save_failure`; `tests/antigravity_sessions.rs::held_prompt_is_delivered_once_after_ready` |
| FR-013 (selection warning) | `src/ui/mod.rs::quick_prompt_to_waiting_antigravity_warns`; samples assertion 3 |
| FR-014, SC-009 | `tests/adapter_contract.rs::antigravity_keeps_the_contract` |
| FR-016, SC-010 | `tests/detection_samples.rs` (unchanged, green); `git diff main -- src/adapters/claude_code.rs` is empty |
| FR-017, SC-011, SC-012 | `tests/antigravity_sessions.rs::relaunch_shows_waiting_without_bell`, `::no_secret_or_output_in_state` |
| FR-018 | the existing tool-parameterized cases in `tests/sessions.rs`, `tests/quick_prompt.rs`, `tests/workspaces.rs`, and `tests/exited_output.rs` stay green |
| FR-019 | `tests/architecture.rs::dependencies_are_exactly_the_planned_set` (unchanged); state version 8 assertions (unchanged) |
| FR-020, SC-013 | `src/status/mod.rs` `observe_*` table tests (P1 to P6); `src/ui/mod.rs::full_antigravity_login_and_trust_stay_starting`, `::full_antigravity_ready_idle_leaves_starting_for_idle`, `::full_antigravity_ready_unknown_is_working_marked` |
| 2 s budget | `tests/budgets.rs::antigravity_waiting_within_2_s`, `::antigravity_status_change_within_2_s` |

## 3. Scenarios

### A. Full mode: Working, then Waiting, then Idle (US1, US2)

Run `cargo test --lib full_antigravity`.

The rig uses the real `Antigravity::SHIPPED` adapter. It replays these samples at 500 ms ticks:

1. `ready-empty`;
2. `working-activity`;
3. `waiting-permission-command`;
4. `working-activity`;
5. `ready-empty`.

Expected:

- The statuses are Starting, then Idle (no bell), then Working, then Waiting (1 bell), then
  Working, then Idle (bell per the 006 rule).
- Each change happens on the second observation.
- The jump key lands on the Waiting row, and its preview starts at the question line.

### B. Never misled (US3)

Run `cargo test --lib full_antigravity_unknown` and `cargo test --test antigravity_samples`.

Expected:

- The samples `unknown-shape` and `conflicting-permission-and-activity` show Working ` ?`, with
  0 Waiting, 0 Idle, and 0 bells.
- `idle-transcript-old-permission` shows Idle, never Waiting.
- `starting-login` and `starting-trust` keep the session Starting.

### C. Reduced mode (US4)

Run `cargo test --lib reduced_antigravity`.

The rig uses `Antigravity::new(StatusMode::Reduced)` through `services.adapter` and replays every
sample.

Expected:

- After readiness, the row is `● Working reduced status`.
- There are 0 Waiting, 0 Idle, and 0 bells, and the jump key skips the row.
- A held prompt is sent once at the first Working.

### D. Contract, samples, and architecture (US5)

Run:

```bash
cargo test --test adapter_contract --test antigravity_samples --test detection_samples --test architecture
```

Expected: all pass, and the Claude Code samples are unchanged.

### E. Real tmux, fake executable (US1, US2, SC-001)

Run:

```bash
cargo test --test live_status antigravity
cargo test --test budgets antigravity
cargo test --test antigravity_sessions
```

A fake `antigravity` script prints the ready screen. On a trigger file it prints the permission
sample.

Expected:

- The row shows Waiting within 2 s.
- One bell is written to the terminal sink.
- `w` selects the row.
- Each test removes its throwaway tmux socket and temporary directories.

## 4. Expected outcome

- All gates are green.
- `git diff main --stat` touches only `src/adapters/antigravity.rs`, `src/adapters/mod.rs`
  (references and tests), `src/sessions/mod.rs` (`&Antigravity::SHIPPED`), `src/status/mod.rs`,
  `src/ui/mod.rs`, `src/ui/render.rs`, the `tests/` files named above, and
  `tests/samples/antigravity/`.
