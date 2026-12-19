---

description: "Task list for feature 026: all sessions in the bottom bar, and switching between them without detaching"
---

# Tasks: All Sessions In The Bottom Bar, And Switching Between Them Without Detaching

**Input**: Design documents from `specs/026-show-all-sessions-in-the/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ (host-chain, status-bar, key-bindings, state-format), quickstart.md

**Tests**: Included. Constitution II (test-first, deterministic) and spec C-14 require them. Each story starts with its tests, which MUST fail before the implementation. No task needs a person, a real TTY, or a real agent tool (Constitution I). Real-tmux tests use `HostGuard` private servers.

**Organization**: Tasks are grouped by user story. Field constraints are not copied here. Each implementing task cites the canonical field in `data-model.md` as `data-model.md` `Entity.field`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: US1 to US4, from spec.md
- All paths are relative to the repository root

## Path Conventions

Single Rust crate: `src/`, `tests/`. The two new files are `src/ui/session_bar.rs` (pure model) and `src/session_host/bar.rs` (tmux side).

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: the two new modules exist and the baseline is green

- [X] T001 Create empty modules `src/ui/session_bar.rs` and `src/session_host/bar.rs` and register them in `src/ui/mod.rs` and `src/session_host/mod.rs` so the crate compiles (plan "Structure Decision")
- [X] T002 [P] Run `cargo test --all-targets` and confirm it is green before any change; confirm `tests/architecture.rs` `dependencies_are_exactly_the_planned_set` still passes (no new crate)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: host keys, saved state v17, the `HostKeys` plumbing in the gateway, and the three-binding root chain. Every story needs them.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [X] T003 In `src/ui/keys.rs`, add `Action::NextSession` and `Action::PreviousSession` right after `Action::Detach` (row names, stored ids, defaults per the "Action additions" table of `data-model.md`), add `Action::is_host()` with `is_main_list() == !is_host()`, rename `Key::is_detach_capable` to `is_host_capable`, add the `HostKeys` struct with `KeyBindings::host_keys()`, and add the host-to-host uniqueness rule to `validate()` (`data-model.md` `HostKeys.detach`, `data-model.md` `HostKeys.next`, `data-model.md` `HostKeys.previous`; error texts in `contracts/key-bindings.md` §2). Write the unit tests first in the same file: defaults, `Action::ALL` has 18 entries and holds no jump-to-Nth action (FR-021), `holder_of` never returns a host action (C-22), each validation error
- [X] T004 In `src/store/mod.rs`, bump `CURRENT_VERSION` to 17 and add `insert_switch_keys` (Next falls back `Alt+.`, `Alt+>`, `F12`; Previous falls back `Alt+,`, `Alt+<`, `F11`; only Detach and the other switch key block a candidate, a main-list key does not) wired into the `11..=16` migration arm, as in `contracts/state-format.md` §2 (`data-model.md` `HostKeys.next`, `data-model.md` `HostKeys.previous`). Tests first: update `DEFAULT_TEXT` to v17 and move the "newer" fixtures from 17 to 18 in `src/store/mod.rs` and `tests/state_store.rs` (`contracts/state-format.md` §3), and add the v16 file with Detach on `Alt+.` (Next `Alt+>`, Previous `Alt+,`, everything else kept, file not rewritten at load). Depends on T003
- [X] T005 In `src/session_host/mod.rs`, `src/session_host/fake.rs` and `src/ui/mod.rs`, replace the single `detach: Key` in `CreateRequest` and `SessionGateway::attach` with `HostKeys`; make `ScriptedHost` record them and expose `host_keys()` (FR-019); update every caller and existing test. Test first: a scripted create and a scripted attach each record all three keys. Depends on T003
- [X] T006 In `src/session_host/config.rs`, bind the three host keys in the root chain (Detach to `detach-client`, Next and Previous to `refresh-client -S`), set `status-left` to `#{@oxherd_bar}`, make `tmux_key_name` use `is_host_capable`, and remove `hint_text` and the `#{s/…}` pill split (`contracts/host-chain.md` §1). Update the tests `private_host_has_only_the_detach_binding` and `the_chain_ends_with_the_detach_key_as_its_only_binding` to the three-binding rule, and extend the real-tmux `list-keys` check in `tests/sessions.rs`. Depends on T003

**Checkpoint**: keys, state v17 and the host chain are in place. T004, T005 and T006 can run in parallel after T003.

---

## Phase 3: User Story 1 - See every session, and its status, while attached (Priority: P1) 🎯 MVP

**Goal**: while attached, the bottom bar shows the hints and one entry per session in main-list order, the attached entry highlighted, refreshed within 2 s and written only on change.

**Independent Test**: with the scripted host and three sessions attached on the second, the bar text holds the hints and the three entries in main-list order; a status change shows within 2 s of fake time; ten idle polls give 0 writes.

### Tests for User Story 1

> Write these FIRST and confirm they FAIL before the implementation

- [X] T007 [P] [US1] Tests in `src/ui/session_bar.rs`: bar list order (Main, then project sessions with folding ignored, then Unassigned; Exited kept), entry text `<glyph> <name> <Status>` with the static `◌` for Starting, the ` · <project>` suffix for shared names (`oxherd` for Main, `Unassigned` for an Unassigned session), the hints `Ctrl+] Detach  Alt+, Prev  Alt+. Next  `
- [X] T008 [P] [US1] Tests in `src/session_host/bar.rs`: render at Rgb, Indexed256 and Mono against `contracts/status-bar.md` §3 (pill on the attached entry, role colours per status, no `#[` at all at Mono, `[entry]` at Mono)

### Implementation for User Story 1

- [X] T009 [US1] In `src/ui/session_bar.rs`, implement `BarSubject`, `bar_list(app)`, `entry_text`, `with_suffixes` and the hints text of C-20 from `data-model.md` `SessionBar.keys`, reusing `render::status_symbol` and the status word helpers from `src/ui/render.rs` (`data-model.md` `BarEntry.text`). Until US4, the bar built from it holds every entry and no counts
- [X] T010 [US1] In `src/session_host/bar.rs`, implement the neutral `SessionBar` and `BarEntry` types, `render(bar, theme, depth)` with the `#` to `##` escaping of names, and `session_commands` writing the `@oxherd_bar` option (`data-model.md` `SessionBar.left`, `data-model.md` `SessionBar.right`, `data-model.md` `SessionBar.entries`, `data-model.md` `BarEntry.status`: the theme role colour per status (FR-004), `data-model.md` `BarEntry.attached`: the attached entry is drawn as a pill at Rgb and Indexed256 and as `[text]` at Mono). Depends on T001
- [X] T011 [US1] Add `SessionGateway::set_bars` and `attached_client` to `src/session_host/mod.rs` (TmuxGateway), the `ClientView` parser to `src/session_host/listing.rs` (`data-model.md` `ClientView.session`, `data-model.md` `ClientView.width`), and `HostCall::SetBars`, `HostCall::AttachedClient` and `push_client` to `src/session_host/fake.rs`; make the attach chain carry the first bars (`contracts/host-chain.md` §4 to §6). Unit tests for the parser and the chain first. Depends on T005 and T010
- [X] T012 [US1] In `src/ui/mod.rs` `wait_for_client`, at each host poll call `attached_client` for the width, rebuild the bars, keep the `BarFingerprint` memo, call `set_bars` only when it changed, and reset the memo at attach start (research R3 and R9). Tests first in `mod attached` with `FakeTimer`: a status change, a create, a delete and a rename each give one `SetBars` within 2 s of fake time; ten idle polls give 0 `SetBars`. Depends on T009 and T011
- [X] T013 [P] [US1] In `tests/sessions.rs` (real tmux on `HostGuard`), check that `@oxherd_bar` is set on the sessions and drawn through `status-left`; in `tests/tui_e2e.rs`, check that the status row shows the hints and the entries. Depends on T012
- [X] T014 [P] [US1] In `tests/budgets.rs`, check that attached idle CPU stays under 2 % of one core with ten sessions and the live bar (SC-009). Depends on T012

**Checkpoint**: US1 works alone. The switch keys exist only as the root no-op bindings.

---

## Phase 4: User Story 2 - Switch to the next or previous session without detaching (Priority: P1)

**Goal**: Next session and Previous session move the client to the nearest switchable session, wrapping at the ends, with no main-list frame, and the manager follows the switch.

**Independent Test**: with the scripted host and three sessions, attach to the first, switch Next, and assert the second is the manager's attached session and no list frame was drawn; wrap in both directions; after Detach the selection is on the last attached session.

### Tests for User Story 2

- [X] T015 [P] [US2] Tests in `src/ui/session_bar.rs`: `switch_cycle` passes over Exited sessions (Main included), sessions being stopped, and Unassigned sessions that are not Working; `next` and `previous` wrap; both give `None` when no other member exists (US2 scenarios 5, 8, 9, 10)

### Implementation for User Story 2

- [X] T016 [US2] In `src/ui/session_bar.rs`, implement `switch_cycle` and the `next` / `previous` neighbours (`data-model.md` `SessionBar.next`, `data-model.md` `SessionBar.previous`). Depends on T009 and T015
- [X] T017 [US2] In `src/session_host/config.rs`, add `session_key_table(handle, keys, next, previous)` returning the per-session `key-table oxherd-<handle>`, the `unbind-key -a` followed by the three `bind-key`, and `switch-client -t =<target>` or `refresh-client -S` for a `None` target. In `src/session_host/bar.rs`, extend `session_commands` to call it, only for a session that is a cycle member or the attached session (`data-model.md` `SessionBar.handle`, `contracts/host-chain.md` §2). Key names stay in `config.rs` (`tests/architecture.rs` `tmux_key_names_are_written_only_in_session_host_config`). Add the initial bar on create (plan P-A8). Unit tests on the argv first, in `config.rs`. Depends on T010 and T016
- [X] T018 [US2] In `src/ui/mod.rs`, add `Attachment` and `App.attached` (data-model "Attachment" section) and unify `perform`, `perform_unassigned` and `perform_main` into one loop (research R8). The existing attach tests MUST stay green. Depends on T005
- [X] T019 [US2] In `src/ui/mod.rs` `wait_for_client`, follow the client's session: on a switch call `bell.attach_started`, set `main_attached`, and rebuild the bars; on exit run the `after_attach*` path and `bell.detached`, and move the selection to the last attachment, or to its project header when the project is folded (plan P-A4). Add `ScriptedClient::switching_to` to `src/session_host/fake.rs`. Tests first in `mod attached`: bell, status, hint and selection after Detach refer to the new session, and only one attach window counts (SC-004). Depends on T012, T016, T017 and T018
- [X] T020 [US2] In `tests/sessions.rs` (real tmux on `HostGuard`, no attached client), check with `show-options key-table` and `list-keys -T oxherd-<handle>` that each cycle member has its table with `switch-client -t =<target>`, and `refresh-client -S` in the no-op case. In `tests/tui_e2e.rs` (nested tmux: keys sent to the outer pane reach the inner client's key table, as `detach_to` does for `C-]`), check that `M-.` and `M-,` move the client along the cycle and wrap, that an ordinary key reaches the pane, that the no-op case sends nothing to the pane, and that with the manager process killed while a client is attached the switch and Detach still work and every session stays alive (FR-020, C-13). Depends on T017 and T021 (same file as T021)
- [X] T021 [P] [US2] In `tests/tui_e2e.rs`, check that Next and Previous draw no main-list frame and finish in under 500 ms (SC-003), and that an agent ending while attached still detaches with the existing "now Exited" notice and no automatic switch (FR-023). Depends on T019
- [X] T022 [P] [US2] In `src/ui/keys.rs` and `src/ui/mod.rs`, add tests that the three host actions do nothing in the main list and in the final-output view (FR-011)

**Checkpoint**: US1 and US2 both work.

---

## Phase 5: User Story 3 - Choose the switch keys (Priority: P2)

**Goal**: both switch keys are editable and listed, refusals say what is wrong and that nothing changed, and a changed key applies at the next attach with no session restarted. Migration of old state (scenario 6) is covered by T004.

**Independent Test**: set Next in the bindings screen with fed key events, and assert the saved bindings, the next attach record, the help text and the bar hint; feed a refused key and assert the message and no change.

### Tests for User Story 3

- [X] T023 [P] [US3] Tests in `src/ui/bindings_screen.rs` and `src/ui/help_screen.rs`: rows `Next session` and `Previous session` right after Detach; refusals of a key that is not host-capable and of a key held by another host action, with the messages of `contracts/key-bindings.md` §3 and nothing changed; `n` accepted for Next while `n` keeps its main-list action (C-22); the help group "Attached session" with the three exact lines

### Implementation for User Story 3

- [X] T024 [US3] In `src/ui/bindings_screen.rs` (`captured` refuses by `row_name`; new `host_holder_of`) and `src/ui/help_screen.rs` (group "Attached session" lists the three actions), implement the rules of `contracts/key-bindings.md` §3 and §4 (`data-model.md` `HostKeys.detach`, `data-model.md` `HostKeys.next`, `data-model.md` `HostKeys.previous`). Depends on T003 and T023
- [X] T025 [US3] In `src/ui/mod.rs`, add a test that a changed switch key reaches the next create and the next attach through `ScriptedHost::host_keys()` with no session restarted, and that the bar hint shows the new keys (FR-014). Depends on T005, T012 and T024

**Checkpoint**: US3 works with US1 and US2.

---

## Phase 6: User Story 4 - A crowded bar, and names that look like code (Priority: P2)

**Goal**: the bar keeps the attached entry in sight at any width, counts the hidden sessions, stays one line, and shows every name as text.

**Independent Test**: build the bar for twenty sessions at several widths and assert the attached entry is present and the counts add up; build it for names with `#`, `#{x}`, `#[bold]` and a trailing `;` and assert each shows as text.

### Tests for User Story 4

- [X] T026 [P] [US4] Tests in `src/ui/session_bar.rs`: the window and counts for twenty sessions at widths 40 to 200 with the attached session first, last and in the middle, one-sided counts at the ends, a single cut entry ending in `…`, and `left` + visible + `right` equal to the list length (SC-001)
- [X] T027 [P] [US4] Tests in `src/session_host/bar.rs` for `a #{x} #[bold] b`, a lone `#` and a trailing `;` (sent as `\;`), and a real-tmux capture of the status row in `tests/sessions.rs` showing them as typed (SC-006)

### Implementation for User Story 4

- [X] T028 [US4] In `src/ui/session_bar.rs`, implement `window()` with `ratatui::text::Span::width`: the run around the attached entry, the `<N ` and ` N>` counts, the cut with `…`, the hints never cut (`data-model.md` `SessionBar.left`, `data-model.md` `SessionBar.right`, `data-model.md` `SessionBar.entries`; algorithm in `contracts/status-bar.md` §2). Depends on T009 and T026
- [X] T029 [US4] In `src/ui/mod.rs`, feed the polled client width into `window()` and add a test that a width change while attached rebuilds the window and writes once (US4 scenario 5). Depends on T012 and T028

**Checkpoint**: all four stories work.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T030 [P] Update the docs that describe Detach as the only host key (search `README.md`, `docs/` and `CLAUDE.md`) so they describe the bar and the two switch keys
- [X] T031 Run the mandatory gates: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release`; all must exit 0
- [X] T032 Check each row of the scenario map in `quickstart.md` §3 against a passing automated test and fix any row that has none

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup. T003 first; then T004, T005 and T006 in parallel
- **US1 (Phase 3)**: after Foundational
- **US2 (Phase 4)**: after Foundational; reuses T009, T010, T011 and T012 from US1
- **US3 (Phase 5)**: after T003 and T005; T025 also needs T012 for the bar hint
- **US4 (Phase 6)**: after T009, T010 and T012 from US1
- **Polish (Phase 7)**: after all stories

### User Story Dependencies

- **US1 (P1)**: independent after Foundational. This is the MVP
- **US2 (P1)**: builds on the US1 bar and gateway methods
- **US3 (P2)**: independent of US2; one test (T025) uses the US1 bar
- **US4 (P2)**: refines the US1 bar; independent of US2 and US3

### Within Each Story

- Tests first, and they must fail before the implementation
- Pure model before the tmux rendering, rendering before the gateway, gateway before the `src/ui/mod.rs` wiring, wiring before the real-tmux and e2e tests

### Parallel Opportunities

- Foundational: T004, T005, T006 after T003
- US1: T007 and T008 together; T013 and T014 together
- US2: T021 and T022 together once their dependencies are done; T020 after T021 (same file)
- US3 and US4 can run in parallel with US2 (different files, except `src/ui/mod.rs` tasks T019, T025, T029, which go in order)

## Parallel Example: User Story 1

```bash
# Launch the US1 tests together:
Task: "Tests in src/ui/session_bar.rs for bar list, entry text, suffixes, hints"
Task: "Tests in src/session_host/bar.rs for render at Rgb, Indexed256 and Mono"

# After T012, launch the host-level checks together:
Task: "tests/sessions.rs and tests/tui_e2e.rs bar checks"
Task: "tests/budgets.rs attached idle CPU with ten sessions"
```

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 Setup, then Phase 2 Foundational
2. Phase 3 US1
3. **STOP and VALIDATE**: `cargo test --lib session_bar`, `cargo test --test sessions`, `cargo test --test tui_e2e`, `cargo test --test budgets`

### Incremental Delivery

1. Setup and Foundational, then US1 (the bar)
2. US2 (the switch), then US3 (the keys are editable), then US4 (crowded bars and hostile names)
3. Polish and the mandatory gates

## Notes

- Out of autonomous scope (plan): a visual colour check on a real terminal and on physical macOS hardware. macOS runs in CI.
- No new crate, no `unsafe`, no `cfg(target_os)`. tmux is named only under `src/session_host/`; key names are written only in `src/session_host/config.rs`.
- Commit after each task or logical group.
