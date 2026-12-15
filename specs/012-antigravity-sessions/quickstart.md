# Quickstart: Validate Run Antigravity Sessions

**Feature**: `012-antigravity-sessions` | **Plan**: [plan.md](./plan.md)

Every check below is headless and decided by an exit code. No real Antigravity or Claude Code,
no login, no network, and no person is needed (constitution I).

## 1. Prerequisites and gates

- The container toolchain from `.autonomous.toml`: mise with the Rust version pinned in
  `mise.toml`, tmux, git, and procps.
- Run from the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Residue check after the test run (the same as in the 008 to 011 quickstarts):

```sh
pgrep -f '[t]mux -L oxherd-t' && exit 1
for pid in $(pgrep -f '[t]mux -L oxherd( |$)'); do
  tr '\0' '\n' < "/proc/$pid/environ" | grep -q '^TMUX_TMPDIR=/tmp/oxherd-' && exit 1
done
true
```

All of these must succeed. While iterating, run only this feature's new tests:
`cargo test --test adapter_contract --test antigravity_samples --test antigravity_sessions`.

## 2. Requirement → check map

| Requirement | Check (file :: test, NEW unless marked) |
|---|---|
| FR-001, SC-001 | `src/ui/mod.rs` :: `tool_field_offers_exactly_the_installed_tools` (four install combinations, on a temp `PATH`); `tests/sessions.rs` :: `form_offers_installed_tools_for_each_combination` |
| FR-002 | `src/ui/form.rs` :: existing cycle tests; `src/ui/mod.rs` :: `antigravity_only_is_selected_at_open`, `no_tool_refusal_names_both_tools` (changed `NO_TOOL_TEXT`) |
| FR-003, US1-2 | `src/ui/render.rs` :: `antigravity_rows_snapshot` (wide and narrow) |
| FR-004, FR-005, US1-3 | `tests/antigravity_sessions.rs` :: `antigravity_runs_with_no_arguments_in_the_workspace` (the fake records `$#`, `pwd`, and a marker variable's presence) |
| FR-006, SC-007 | `src/store/mod.rs` unit tests (version 8); `tests/state_store.rs` :: `v8_antigravity_round_trips`, `v8_unknown_tool_is_damaged`; `tests/antigravity_sessions.rs` :: `no_secret_or_output_in_state` |
| FR-007, SC-004 | §3 scenario B (each existing scenario run once per tool) |
| FR-008, US5 | `tests/architecture.rs` :: `adapters_named_only_where_allowed` (existing, unchanged), plus a NEW rule `capabilities_read_only_by_observe_and_delivery` (`capabilities(` and `is_ready(` appear in production code only under `src/adapters/`, in `src/status/mod.rs`, and in `src/ui/mod.rs`) |
| FR-009, FR-020 | `tests/antigravity_samples.rs` :: `every_sample_matches_its_header`, `required_samples_are_present`; `src/adapters/antigravity.rs` unit tests (the table of contracts/tool-adapter.md §3) |
| FR-010 | `src/status/mod.rs` :: `starting_ready_once_stays_starting`, `starting_ready_twice_is_working_marked`, `starting_ready_startup_ready_stays_starting`, `starting_not_ready_forever_stays_starting`; `src/ui/render.rs` existing `slow start` tests also run with an Antigravity row |
| FR-011, FR-012, SC-005 | `src/status/mod.rs` :: `after_starting_readiness_observations_are_working_marked_at_once`; `src/ui/mod.rs` :: `antigravity_never_waits_idles_or_rings` (replays every `tests/samples/antigravity/` screen, `permission-like` included, through `observe`, and counts zero Waiting, zero Idle, and zero bell writes) |
| FR-013, FR-014, SC-003 | `src/ui/mod.rs` D1 to D9 of [contracts/delivery.md](./contracts/delivery.md) §3; `tests/antigravity_sessions.rs` :: `held_prompt_is_delivered_once_after_ready` (D10) |
| FR-015 | `src/ui/mod.rs` :: `quick_prompt_to_working_antigravity_is_sent_at_once_without_warning` (D9) |
| FR-016, SC-006 | `tests/budgets.rs` :: `antigravity_status_change_within_2_s` (ready to Working `?`, and agent end to Exited) |
| FR-017, US4-4/6 | `tests/antigravity_sessions.rs` :: `uninstalled_antigravity_ended_records_show_exited`, `running_agent_stays_live_after_executable_removed` |
| FR-018, US4-5 | `src/ui/mod.rs` :: `antigravity_removed_before_confirm_names_it` (exact M-S-START-TOOL text) and the existing Claude Code text test (unchanged) |
| FR-019 | `tests/antigravity_sessions.rs` :: `antigravity_failing_at_launch_is_exited_with_output` |
| FR-021 | `src/adapters/mod.rs` :: `session_tools_are_claude_code_then_antigravity` (replaces `session_tools_are_claude_code_only`) |
| SC-002 | `tests/budgets.rs` :: `antigravity_row_within_1_s_of_confirm` |
| SC-008 | `tests/adapter_contract.rs` :: `fake_adapters_keep_the_contract`, `claude_code_keeps_the_contract`, `antigravity_keeps_the_contract` |
| SC-009 | the full `cargo test --all-targets` run. Only the tests listed under "Changed checks" in the plan may change |

## 3. Scenarios

All scenarios use `tests/common` helpers: a throwaway tmux socket per test, temporary git
repositories, and fake executables on a temporary `PATH`. Each test removes its own residue.

### A. Readiness and held prompt, end to end (US1, US3)

1. Install a fake `antigravity` that:
   - prints a `Loading workspace…` screen;
   - waits until `$TMP/ready` exists;
   - prints a bordered box with `│ > │`;
   - copies its stdin to `$TMP/input`.
2. Launch oxherd on the test socket. Create a session with tool Antigravity and an initial prompt.
3. Expect the row to show `Starting` with tool `Antigravity`, and `$TMP/input` to be empty, after
   at least 4 polls.
4. Create `$TMP/ready`. Within 2 s, expect the row to show `Working ?`, `$TMP/input` to hold the
   prompt exactly once, and `state.json` to have `pending_prompt: null` and `version: 8`.
5. Restart oxherd. Expect no second copy in `$TMP/input`.

### B. Same outcomes for both tools (US2, SC-004)

Use the existing scenarios: isolated workspace (create, roll back, delete), attach and detach,
Stop, Delete, Quick prompt (held and immediate), the Exited output view, the session limit across
tools, and name uniqueness across tools. Run each one parameterized by tool. The unit rigs in
`src/ui/mod.rs` take `ToolId` and an adapter fake. The integration helpers take the tool's
command. Assert identical outcomes, except the expected status path (Claude Code fake: the
existing scripted Idle; Antigravity fake: Working `?`).

### C. Install combinations and uninstall (US4)

1. For each of {none, claude, antigravity, both} on the temp `PATH`, press `n` and assert the
   offered tools or the M-S-NO-TOOL text.
2. Saved state of version 8 with two Antigravity records whose handles are not on the host, and
   no `antigravity` on `PATH`: launch. Expect both rows `Exited`, the launch notice
   `Antigravity (antigravity) not found…`, and `n` offering only Claude Code.
3. Start an Antigravity session, then delete the fake executable. Expect the row still live and
   Attach working.

### D. Contract and samples (US5)

`cargo test --test adapter_contract --test antigravity_samples`. Both pass, and
`tests/detection_samples.rs` passes unchanged.

## 4. Expected outcome

All of §1 is green. No test needs a real tool, credentials, or the network. The operator-only
checks are listed in the plan's "Out of autonomous scope".
