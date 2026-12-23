---

description: "Task list for feature 028: activate a session with a mouse click on the bottom bar"
---

# Tasks: Activate A Session With A Mouse Click On The Bottom Bar

**Input**: Design documents from `/specs/027-activate-a-session-with-a/` (feature id 028, GitHub issue #52)

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md), [data-model.md](./data-model.md), [contracts/](./contracts/), [quickstart.md](./quickstart.md)

**Tests**: Requested. The constitution (II) and the spec (C-13, SC-008) require every criterion to be decided by an automated check. Test tasks come before the implementation tasks of the same story and MUST fail first.

**Organization**: Tasks are grouped by user story. Foundational tasks block every story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4, from spec.md
- Citations `data-model.md Entity.field` name the canonical definition of a constrained field. The task does not repeat the constraint.

## Path Conventions

Single Rust crate. Source in `src/`, integration tests in `tests/`, unit tests in `#[cfg(test)]` modules beside the code. The tmux side stays under `src/session_host/` (Constitution III). In-file tasks of the same file are sequential.

## Phase 1: Setup

- [X] T001 Run `tmux -V` and `cargo test --all-targets` on the untouched branch, and note that the container has tmux 3.3a (click checks take the fallback branch, plan R11). Fix nothing; a red baseline stops the work.
- [X] T002 [P] List the existing tests that pin the feature 026 output word for word and must stay unchanged: `host_config_default_equals_the_former_chain` in `src/session_host/config.rs`, the key-table tests in `src/session_host/config.rs`, the snapshot tests in `src/session_host/bar.rs`, and `tests/state_store.rs` (format v17). They are the check for `HostMouse::Off` (FR-005, SC-003, SC-005).

---

## Phase 2: Foundational (blocks all user stories)

**Purpose**: the types, the version gate and the quoting that every story uses. With `HostMouse::Off` everywhere, behaviour stays identical to feature 026.

- [X] T003 [P] Write failing unit tests for `HostVersion::parse` and `has_status_clicks` in `src/session_host/mod.rs`: `tmux 3.3a` is (3,3) and not clickable, `tmux 3.4` and `tmux next-3.6` are clickable, `tmux master`, `tmux openbsd-7.5` and empty output give `None` (R4, C-22). Fields per data-model.md `HostVersion.major` and `HostVersion.minor`.
- [X] T004 Implement `HostVersion` (`parse`, `has_status_clicks`) in `src/session_host/mod.rs`, per data-model.md `HostVersion.major` and `HostVersion.minor` (depends on T003).
- [X] T005 Make `SessionHost::probe` in `src/session_host/mod.rs` keep the stdout of `tmux -V`, and add `version: Option<HostVersion>` to `SessionHostStatus::Available` (depends on T004). Update the match arms in `src/launch.rs` and `src/diagnostics.rs` (no visible change) and the existing probe tests in `src/session_host/mod.rs` (the ScriptedRunner at line ~738). Add a test that probe output `tmux 3.3a` gives `Some` version (3,3). Field per data-model.md `SessionHostStatus::Available.version`.
- [X] T006 [P] Write failing unit tests for `RegionToken` and `RegionTokens` in `src/ui/session_bar.rs`: `RegionToken::new` refuses non-alphanumeric and over-long input; Main gives `m`; `Handle::of(SessionId(n))` gives `s<base36 n>`; an Unassigned handle gets `u<serial>` that is stable, never reused and never holds name text; every produced token, `u64::MAX` included, has at most 14 characters (P-A7). Rules per data-model.md `RegionToken.0`, `RegionTokens.assigned` and `RegionTokens.next`.
- [X] T007 Implement `RegionToken` and `RegionTokens` (`token_for`) in `src/ui/session_bar.rs`, per data-model.md `RegionToken.0`, `RegionTokens.assigned` and `RegionTokens.next` (depends on T006). A `Handle::listed` name that looks like `oxherd-<n>` is classified by the subject kind of the bar list, not by text.
- [X] T008 [P] Write failing unit tests for `config::quote_word` in `src/session_host/config.rs`, using the four rows of the table in `contracts/host-chain.md` §3.
- [X] T009 Implement `pub fn quote_word` in `src/session_host/config.rs`: `"`-wrapped, escaping `\`, `"` and `$` only (depends on T008).
- [X] T010 [P] Add a real-host test in `tests/sessions.rs` on a `HostGuard` server: for the handles `a'b#|], c"d`, `x$HOME`, `back\slash` and one ending in `;`, `if-shell -F 1 'has-session -t <quoted target>'` exits 0, and `#{x}` in a handle is not expanded. If the `;` case fails, fix the order of `escape_arg` and `quote_word` in T009 (contracts/host-chain.md §3).
- [X] T011 Add `HostMouse { Off, On }` and `CreateRequest.mouse` in `src/session_host/mod.rs`, and the new argument `mouse: HostMouse` on `SessionGateway::attach` and its implementation (line ~580). Do not change `host_config` yet; the argument is carried and ignored (depends on T005).
- [X] T012 [P] Make `ScriptedHost` in `src/session_host/fake.rs` record the mouse of every create and attach, and of every `set_bars` through `SessionBar.clickable`, with a `host_mouse()` accessor like `host_keys()` (depends on T011, T013).
- [X] T013 [P] Add `BarEntry.token: Option<RegionToken>`, `BarEntry.target: Option<Handle>` and `SessionBar.clickable: bool` to `src/session_host/bar.rs`, per data-model.md `BarEntry.token`, `BarEntry.target` and `SessionBar.clickable` (`target` is `Some` exactly when `token` is `Some`). Add a helper that returns the click pairs in bar order, empty when `clickable` is false (depends on T007).
- [X] T014 Fix every constructor and caller so the crate builds and every existing test passes with `None`/`false`/`HostMouse::Off`: `session_bar()` and `first_bar()` in `src/ui/session_bar.rs` (line ~313), `attach_and_wait` in `src/ui/mod.rs` (line ~6327), the attach wrapper of the test rig in `src/ui/mod.rs` (line ~13519), and the tests that build `BarEntry` or `SessionBar` values (depends on T011, T013).

**Checkpoint**: `cargo test --all-targets` is green and the host output is unchanged.

---

## Phase 3: User Story 1 - Click a session in the bar to go to it (P1) 🎯 MVP

**Goal**: with Mouse on and tmux 3.4 or newer, a left click on another switchable entry moves the client to that session with no detach (FR-001, FR-002, FR-008, FR-012).

**Independent Test**: scripted host, three sessions, Mouse on. After the client moves to the third handle (the effect of the bound command), the manager's attached session is the third, no main-list frame was drawn, and Detach selects the third. On real tmux 3.4 or newer, a real click does the same.

### Tests for User Story 1 (write first, they MUST fail)

- [X] T015 [P] [US1] In `src/session_host/bar.rs` tests: `render` with `clickable = true` wraps entries 2 and 3 as `#[range=user|<tok>]…#[norange]` at Rgb, Indexed256 (range outside the style and `#[default]`) and Mono (contracts/status-bar.md §2). Removing every range markup gives the non-clickable render. With `clickable = false` the output equals the feature 026 output byte for byte.
- [X] T016 [P] [US1] In `src/session_host/config.rs` tests: `session_key_table(.., HostMouse::On, clicks)` appends one `MouseDown1Status` binding after Previous, with one `if-shell -F '#{&&:#{==:#{mouse_status_range},<tok>},#{N/s:<format_literal(handle)>}}'` and a `quote_word` target per pair. `format_literal` maps `a#b`, `x,y` and `a}b` to `a##b`, `x#,y` and `a#}b` and leaves `oxherd-3` unchanged, joined by the single word `\;`. Check two and three pairs, and that an empty `clicks` writes nothing (contracts/host-chain.md §2).
- [X] T017 [P] [US1] In `src/ui/session_bar.rs` tests: `bars()` sets `BarEntry.token` and `BarEntry.target` only for cycle members other than the attached session, sets `SessionBar.clickable` from the effective mouse, and gives two sessions with the same name different tokens, each mapped to its own handle (per data-model.md `BarEntry.token`, `BarEntry.target`, `SessionBar.clickable`).
- [X] T018 [US1] In the `mod attached` rig of `src/ui/mod.rs`: with Mouse on and a status-click host, three sessions, attached to the first, scripted switch of the client to the third handle: `App.attached` is the third, no main-list frame was drawn, Detach selects the third, and the bell and status follow. New in this feature, and failing first: the bars that the follow-up `set_bars` writes are clickable, the third session's bar carries tokens for the first and second sessions and none for itself, and its click pairs map each token to the right handle. Repeat at Rgb, Indexed256 and Mono (acceptance scenarios 1 to 5).
- [X] T019 [P] [US1] In `tests/sessions.rs` on a `HostGuard` server: after an attach with `On`, `list-keys -T oxherd-<h>` shows the `MouseDown1Status` binding, and running its commands through `if-shell -F 1` with `has-session` in place of `switch-client` succeeds for each token (R11). Runs on 3.3a too, since the binding is plain text.
- [X] T020 [P] [US1] In `tests/tui_e2e.rs`: attach to the first of three sessions, find the column of the third entry in the captured status row, send `click_bytes(column, row)`, and wait with `wait_until` for the third session as the pill, with no main-list frame in between. Branch on the parsed `tmux -V`: on 3.4 or newer assert the switch; on older tmux assert no switch, `#{mouse}` is `off` and no `MouseDown1Status` (R11). The older-tmux branch is a regression guard and passes before the change; T020a is the test that fails first in the container.
- [X] T020a [US1] In `tests/sessions.rs`, on any tmux version (runs in the container on 3.3a): reuse the outer-tmux real client of the existing attach test. Three sessions, the real client attached to the first, the attach chain written with `HostMouse::On` through the library. Read the `MouseDown1Status` binding back with `list-keys -T oxherd-<h>`, put the third entry's token in place of `#{mouse_status_range}`, and run the command on the host: the client's session becomes the third. With an unmapped token, an empty token (a press outside every range), and a token whose session was removed after the bar was written, the client's session stays the first and `show-messages` holds no error. Afterwards, Next, Previous and Detach still work (R11, acceptance scenarios 1 and 6, SC-002). Only tmux's own range hit test is left to T020 on 3.4 or newer.

### Implementation for User Story 1

- [X] T021 [US1] Make `render` in `src/session_host/bar.rs` write the range markup for entries that carry a token when `SessionBar.clickable` is true (per data-model.md `BarEntry.token`, `SessionBar.clickable`). Hints, counters, gaps and the attached entry stay outside every range (R7).
- [X] T022 [US1] In `src/session_host/config.rs`: add `MOUSE_SLOT` to `CHAIN` as `set-option -g mouse <slot>`, give `host_config` the `mouse` argument (`on`/`off`), and give `session_key_table` the `mouse` and `clicks` parameters, writing the click binding last and only with `On` and a non-empty `clicks`. Define `pub const CLICK_KEY: &str = "MouseDown1Status";` next to `STATUS_LEFT` and write the binding's key through it. Add `format_literal` beside `quote_word` and guard each pair with `#{N/s:<format_literal(handle)>}` (contracts/host-chain.md §2, §3). With `Off` the chain and table equal feature 026 word for word (R2, R5).
- [X] T023 [US1] Make `session_commands` in `src/session_host/bar.rs` pass each bar's click pairs and mouse to `session_key_table`. Update the callers of `host_config` in `src/session_host/mod.rs` so create and attach pass `CreateRequest.mouse` and the `attach` argument (depends on T021, T022).
- [X] T024 [US1] In `src/ui/session_bar.rs` make `bars()` use `RegionTokens` to fill `BarEntry.token`, `BarEntry.target` and `SessionBar.clickable` for cycle members other than the attached session (depends on T007, T013).
- [X] T025 [US1] In `src/ui/mod.rs` add `App.region_tokens` and `App.host_status_clicks`, and compute the effective `HostMouse` (`settings.mouse_enabled && host_status_clicks`). Pass it to create, to `attach`, and to the bars built in `attach_and_wait` and `refresh_bars`. Fields per data-model.md `App.region_tokens` and `App.host_status_clicks` (depends on T023, T024).
- [X] T026 [US1] In `src/launch.rs` read `version` from `SessionHostStatus::Available`, compute `has_status_clicks`, and give it to `App`, per data-model.md `SessionHostStatus::Available.version` and `App.host_status_clicks` (depends on T025).

**Checkpoint**: T015 to T020a pass. The bound command switches a real client on any tmux version (T020a); the real click switches on tmux 3.4 or newer; on 3.3a the fallback branch of T020 passes.

---

## Phase 4: User Story 2 - Mouse off means the bar takes no click (P1)

**Goal**: with Mouse off, or on a host without status clicks, the host behaves as before this feature (FR-005, FR-006, FR-007, FR-014).

**Independent Test**: create and attach with Mouse off and the recorded host has `mouse` off and no click binding. Attach with On, then Off: the binding is gone. A 3.3a or unparsable version gives Off with no error.

### Tests for User Story 2 (write first)

- [X] T027 [P] [US2] In `src/session_host/config.rs` tests: `host_config(.., HostMouse::Off)` equals the feature 026 chain and `session_key_table(.., Off, clicks)` equals the feature 026 table, even with non-empty `clicks`.
- [X] T028 [P] [US2] In the `mod attached` rig of `src/ui/mod.rs`: attach with Mouse on then Mouse off. `host_mouse()` records `[On, Off]` and the last recorded table has no `config::CLICK_KEY` word (FR-007). The test names the key only through `config::CLICK_KEY`, never as a string literal, because the T039 rule also scans `#[cfg(test)]` modules under `src/`. Add the gate case: probe output `tmux 3.3a`, or output that cannot be parsed, with Mouse on gives `HostMouse::Off`, bars with `clickable == false`, and no error shown (FR-014, C-22).
- [X] T029 [P] [US2] In `tests/sessions.rs` on a `HostGuard` server: after an attach with `Off` following one with `On`, `show -gv mouse` prints `off` and `list-keys` has no `MouseDown1Status`.
- [X] T030 [P] [US2] Confirm `tests/state_store.rs` and `tests/settings.rs` pass unchanged: no new setting and no state change (FR-006). If one needs an edit, the design is wrong; stop and fix the code, not the test.

### Implementation for User Story 2

- [X] T031 [US2] Close any gap the tests of this phase show in `src/ui/mod.rs`: the effective mouse is decided again at every create, every attach and every `set_bars` while attached, so a changed Mouse setting applies at the next attach (C-4, FR-007). Add no new setting.

**Checkpoint**: US1 and US2 pass together. Mouse off equals the feature 026 behaviour.

---

## Phase 5: User Story 3 - Clicks that must do nothing (P2)

**Goal**: the attached entry, hints, counters, gaps, unavailable sessions and unmapped tokens do nothing and reach no agent (FR-003, FR-004).

**Independent Test**: a bar with the attached session, an Exited session, a stopping session, hints, a counter and gaps has a range only around the switchable entries. Real clicks on the rest leave the session unchanged.

### Tests for User Story 3 (write first)

- [X] T032 [P] [US3] In `src/session_host/bar.rs` and `src/ui/session_bar.rs` tests: no range or token for the attached entry (pill and `[ ]`), Exited, stop-running and non-Working Unassigned entries, the hints, the `<N`/`N>` counters and the two-space gaps (contracts/status-bar.md §1, §4).
- [X] T033 [US3] In `tests/sessions.rs`: running the bound command for a token that is not in the current bar, or for a token whose session was removed after the bar was written, leaves the client's session unchanged, runs no `switch-client`, and leaves no `can't find session` or other error in `show-messages` (acceptance scenario 6, FR-011).
- [X] T034 [P] [US3] In `tests/tui_e2e.rs` (3.4 or newer): clicks on the hints, a gap, the attached entry, a right button, a release, and Ctrl and Alt presses leave the attached session unchanged and send nothing to the agent. Next, Previous and Detach still work afterwards (C-5, SC-002). On older tmux, the container covers the same outcomes in `tests/sessions.rs` through T020a: the attached entry has no token, an empty token (a press on a hint, gap or counter, which carry no range) runs nothing, and T020a ends by checking that Next, Previous and Detach still work.

### Implementation for User Story 3

- [X] T035 [US3] Close any gap the tests of this phase show in `src/ui/session_bar.rs` and `src/session_host/bar.rs` (a missing exclusion of a non-cycle entry, or a range that leaks over a gap). No new behaviour for the Detach hint or counters (C-2, C-14).

**Checkpoint**: US1 to US3 pass.

---

## Phase 6: User Story 4 - The pane keeps its behavior, names stay text (P2)

**Goal**: the host binds no pane mouse key, names stay text, the architecture rule and the docs are in place (FR-009, FR-010, FR-011, FR-015, FR-016).

**Independent Test**: from `list-keys` on a private host, `MouseDown1Status` in the `oxherd-*` tables is the only mouse key bound. Odd names render as text and click to the right session.

### Tests for User Story 4 (write first)

- [X] T036 [P] [US4] In `tests/sessions.rs`: after an attach with `On`, the only mouse key in any table of `list-keys` is `MouseDown1Status`, only in `oxherd-*` tables. No `MouseDown1Pane`, `MouseDrag1*`, `WheelUp*`, `MouseDown3*`, `DoubleClick*`, `C-MouseDown1Status` or `M-MouseDown1Status` is bound, and the root table holds exactly the three host keys (SC-004).
- [X] T037 [P] [US4] In `src/session_host/bar.rs` and `tests/sessions.rs`: sessions named `a#b`, `#{x}`, `#[bg=red]` and `x;`, and an Unassigned host name with `|`, `]`, `,` and a space, render as text, add no `#[range` of their own, get alphanumeric tokens, and `has-session` through the quoted bound target succeeds for each. The `#{N/s:<format_literal(handle)>}` guard of each pair expands to `1` for each of these names and to `0` once the session is removed (SC-006, FR-011).
- [X] T038 [P] [US4] In `tests/tui_e2e.rs`: a fake agent that writes `\e[?1000h\e[?1006h` and records its input receives a scripted press, release and wheel inside the pane, and the pane is not in a mode; a fake agent without mouse mode receives nothing (C-6, C-20). On 3.4 or newer, Mouse on sets the host mouse. On older tmux, the test sets `mouse on` on the private host directly (the version gate keeps the feature off) and asserts the same passthrough (research.md R6). If a version forwards differently, exclude it in `HostVersion::has_status_clicks` (P-A6).
- [X] T039 [P] [US4] In `tests/architecture.rs` add `mouse_option_and_click_binding_written_only_in_session_host_config` with `assert_only_in` for `"MouseDown1Status"`, `mouse_status_range` and `"-g", "mouse"`, all allowed only in `src/session_host/config.rs`, and an assertion that the file still contains each needle. `assert_only_in` scans `#[cfg(test)]` modules too, so tests elsewhere in `src/` use `config::CLICK_KEY` (T022, T028). Leave `mouse_sequences_written_only_in_ui_terminal` unchanged (contracts/architecture-rules.md).
- [X] T040 [P] [US4] In `src/ui/help_screen.rs` tests: the "Attached session" group has the new line of research R10, which states that a click on the bottom bar switches to the session and needs Mouse on, that selecting text needs the terminal's bypass modifier while Mouse is on, and that the mouse does nothing in a session whose tool does not use it (FR-016, C-21). In `tests/release_docs.rs` (or a README check) the Mouse row mentions the bar click, tmux 3.4, the bypass modifier and the inert mouse in a pane without mouse mode.

### Implementation for User Story 4

- [X] T041 [P] [US4] Update the Mouse row of the Settings table in `README.md` (line ~180) with the text of research R10 (FR-016, C-21).
- [X] T042 [P] [US4] Add the one help-overlay line of research R10 to the "Attached session" group in `src/ui/help_screen.rs` (line ~48) and update its snapshot test (FR-016).
- [X] T043 [US4] Close any gap the tests of this phase show: pane or menu mouse keys, name escaping, or token form, in `src/session_host/config.rs`, `src/session_host/bar.rs` and `src/ui/session_bar.rs`. Never add a pane binding (R6).

**Checkpoint**: all four stories pass.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T044 [P] Add to `tests/budgets.rs`: attached idle CPU under 2% with Mouse on (SC-007), and a `FakeTimer` test in the `mod attached` rig of `src/ui/mod.rs` that an unchanged poll with clickable bars writes nothing.
- [X] T045 Run the mandatory gates from quickstart.md §1: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`. Fix findings. Report test failures with their output.
- [X] T046 Run the residue check from quickstart.md §4: `pgrep -af 'tmux -L' || echo "no private tmux servers left"`.
- [X] T047 Walk the scenario map of quickstart.md §3 and confirm each line has a passing test. On tmux 3.3a the real-click tests run their fallback branch; record that the real click ran only where tmux is 3.4 or newer (plan: Out of autonomous scope).

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (1)**: none.
- **Foundational (2)**: after Setup. Blocks all stories.
- **US1 (3)**: after Foundational. MVP.
- **US2 (4)**: after US1 (its tests use the click binding and the effective mouse).
- **US3 (5)** and **US4 (6)**: after US1. They are independent of each other and of US2.
- **Polish (7)**: after the stories wanted.

### Inside Phase 2

T003→T004→T005→T011. T006→T007→T013. T008→T009. T012 needs T011 and T013. T014 needs T011 and T013.

### Inside Phase 3

Tests T015 to T020a first. T021 and T022 can run in parallel (different files). T023 needs both. T024 needs T007 and T013. T025 needs T023 and T024. T026 needs T025.

### Within each story

Tests are written and seen to fail first. Same-file tasks run in order: `src/ui/mod.rs` (T014, T018, T025, T028, T031), `src/session_host/config.rs` (T008, T009, T016, T022, T027), `src/session_host/bar.rs` (T013, T015, T021, T023, T032, T037), `tests/sessions.rs` (T010, T019, T020a, T029, T033, T036, T037), `tests/tui_e2e.rs` (T020, T034, T038). [P] marks are only between tasks of different files.

## Parallel Example

```text
# Foundational, after Setup:
T003 (src/session_host/mod.rs)   T006 (src/ui/session_bar.rs)   T008 (src/session_host/config.rs)   T010 (tests/sessions.rs)

# User Story 1 tests, after Foundational:
T015 (bar.rs)   T016 (config.rs)   T017 (ui/session_bar.rs)   T019 (tests/sessions.rs)   T020 (tests/tui_e2e.rs)

# User Story 4, after US1:
T039 (tests/architecture.rs)   T041 (README.md)   T042 (src/ui/help_screen.rs)
```

## Implementation Strategy

### MVP first (Phases 1 to 3)

1. Setup, then Foundational, with the crate green and Off equal to feature 026.
2. US1: range markup, binding, tokens, effective mouse.
3. Stop and validate US1 with T015 to T020a (the bound command on a real client everywhere; the e2e click on 3.4 or newer; the fallback in the container).

### Incremental delivery

1. Add US2, which locks the Mouse off and version-gate behaviour (also P1; ship it with US1).
2. Add US3, the inert clicks.
3. Add US4, the pane, names, architecture rule and docs.
4. Polish and run the gates.

## Notes

- With `HostMouse::Off` every argv equals the feature 026 argv. A failing old test means a regression, not a test to edit.
- No new crate, no new setting, no state change (format stays v17), no `cfg(target_os)`, no `unsafe`, no `unwrap` or `expect` in library code.
- tmux, `MouseDown1Status`, `mouse_status_range` and the `mouse` option are written only under `src/session_host/`, and the last three only in `config.rs`.
- Commit after each task or logical group.
