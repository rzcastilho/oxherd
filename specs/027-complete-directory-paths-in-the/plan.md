# Implementation Plan: Complete Directory Paths In The Add Project Input

**Branch**: `feature/027-complete-directory-paths-in-the` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/027-complete-directory-paths-in-the/spec.md` (GitHub issue #53)

## Summary

In the Add project input, Tab completes the last path segment from the directories on disk, as a
shell does. One match completes the segment and adds `/`. Several matches complete the common
prefix and list the candidates under the input; Tab/Down and Shift+Tab/Up then go through them and
write the selected one into the text, so Enter keeps its meaning. No match, an unreadable
directory, or a read that does not answer within 2 s leaves the text unchanged and shows an inline
message. Registered projects are marked ` · added`; a click selects a candidate when the Mouse
setting is on.

Technical approach (details in [research.md](./research.md)):

- **Probe listing call (R1)**: `DirProbe` (`src/projects/probe.rs`) gains
  `read_entries(&self, dir, limit) -> io::Result<DirListing>`. It returns raw `OsString` names and
  an `is_dir` flag with links followed; broken links and vanished entries are "not a directory",
  not errors. The 5,000 bound counts raw items. `ScriptedProbe` and `PathProbe` gain the call
  ([contracts/dir-probe.md](./contracts/dir-probe.md)).
- **Off the key path (R2)**: a new `DirReader` trait (`src/projects/reader.rs`) with
  `start`/`poll`/`busy`. Production `ThreadDirReader` runs one `std::thread` per read over
  `Arc<StdDirProbe>` and answers on an `mpsc` channel. It keeps a timed-out read's receiver, so a
  hung mount never gets a second reader (C-12). The test fake `HeldReader` holds its answer until
  the test releases it; it has no thread and no sleep. It is injected as `Services.reader`.
- **Deadline (R3)**: 2 s on the injected `PollTimer`. `App::next_wake` gains a completion term
  (25 ms read poll while pending, capped by the deadline), modelled on `next_capture_wake`.
  `App::tick` polls the reader and shows the timeout message with no key press. Results with a
  stale `id` are dropped.
- **Pure core (R4)**: a new `src/projects/complete.rs` holds parsing (C-8), filtering (UTF-8,
  control characters, hidden names, case-sensitive prefix, `is_dir`), code-point order,
  char-wise common prefix, the `· added` marker via `PathKey`, and the exact C-11 messages. The
  `~`/relative resolution is extracted from `interpret_path` into a shared `expand_path`, so Tab
  and Enter cannot drift (SC-005) ([contracts/completion.md](./contracts/completion.md)).
- **UI (R5–R8)**: `Prompt` gains `completion: Completion`. `handle_input_key` matches Tab,
  BackTab, Up and Down as literal keys for `PromptKind::AddPath` only, so key bindings never reach
  them (C-15). Edits end the list. `render` adds a candidates area between the input and the key
  summary, with the C-3 overflow rule and `truncate_name`. The Add input gets its own key summary;
  the help overlay gets one fixed note. `handle_mouse` gets one exception for candidate rows
  ([contracts/add-input-ui.md](./contracts/add-input-ui.md)).
- No new crate, no `unsafe`, no `cfg(target_os)`, no saved-state change.

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1 How the probe is shared with the reader (C-13 leaves it to the plan)**: the reader owns
  its own `Arc<dyn DirProbe + Send + Sync>` over the same `StdDirProbe` type that `Services.dirs`
  wraps. `Services.dirs` stays `Box<dyn DirProbe>` and the existing `RefCell` fakes keep working.
  - Rejected: making `DirProbe: Send + Sync`. This would rewrite `ScriptedProbe`, `PathProbe`,
    every launch fake and every rig for no behavioural gain.
- **P-A2 Thread per read vs a long-lived worker**: one short thread per read, with at most one
  alive because `busy()` gates `start`.
  - Rejected: a single worker with a queue. A hung read would block every later read, and it is
    more code.
- **P-A3 How the result reaches the loop**: polling at 25 ms only while a read is pending (≤ 2 s),
  through `next_wake`.
  - Rejected: a self-pipe that wakes the crossterm event wait. That is platform code (Constitution
    VII) for a gain below the 100 ms feedback budget.
- **P-A4 Immediate poll after start**: the Tab handler polls the reader once right after `start`.
  An answered fake completes in the same key press; a real read shows `Reading <dir>…` for one
  tick at most.
  - Rejected: always waiting for the next tick. This makes every test drive an extra tick and
    adds a visible flash for fast reads.
- **P-A5 Canonical directory for the marker (C-9)**: computed on the reader thread with
  `canonicalize` before `read_entries`, so a slow mount cannot block keys there either. A failed
  canonicalize marks no candidate, and the list is still shown.
  - Rejected: canonicalizing on the key path.
- **P-A6 Name of the key type**: the spec says `ProjectKey`; the code's type is `PathKey`
  (`src/projects/mod.rs`, `PathKey::of` lower-cases). The plan uses `PathKey`. Behaviour is as
  specified.
- **P-A7 Tab when the text has a control character**: refused with `PathError::ControlCharacters`
  lines before any split (C-11, edge case "control character"), even when the segment is `..`.
  - Rejected: appending `/` to `..` first, which would put a path that Enter refuses into the text.
- **P-A8 First move in a fresh list**: Tab/Down selects index 0, and Shift+Tab/Up selects the last
  candidate (US2-1, US2-3; shell "menu complete").

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only. These are `ratatui` 0.30 (crossterm), `serde` 1,
`serde_json` 1 and `rustix` 1; dev dependencies are `tempfile` and `sha2`. Threads and channels
come from `std` (`std::thread`, `std::sync::mpsc`). No new crate
(`tests/architecture.rs` `dependencies_are_exactly_the_planned_set`).

**Storage**: N/A. Nothing is saved; the state format stays as it is (no version bump).

**Testing**: `cargo test --all-targets`.
- Pure table tests in `src/projects/complete.rs`: parse, filter, order, prefix, marker and messages.
- Real-tempdir tests for `StdDirProbe::read_entries` and `ThreadDirReader`.
- App tests in `src/ui/mod.rs` with `HeldReader`, `ScriptedProbe` and `FakeTimer` (from
  `src/ui/testing.rs`): keys, pending, timeout, late results, Enter parity and mouse.
- Snapshot tests on the in-memory backend at 80×24, 30×6, 30×3 and 30×2.
- Summary and help text equality in `src/ui/keys.rs` and `src/ui/help_screen.rs`.

**Target Platform**: Linux and macOS terminals; macOS is covered by the CI matrix.

**Project Type**: single Rust crate: the library `oxherd` and the binary `oxherd` (TUI and CLI).

**Performance Goals**:
- A Tab press is handled within 100 ms. Key handling never touches the disk; an immediate fake
  answers in the same press.
- A read result appears within one 25 ms poll of its arrival.
- The timeout message appears at 2 s with no key press.
- Idle CPU is unchanged: the completion wake term is `None` when no read is pending.

**Constraints**:
- At most 5,000 raw entries per read and at most one live reader thread.
- No disk write, rename, create or delete, and no command run (FR-017).
- No `unwrap`, `expect` or `panic` in library code.
- Names are written into the text verbatim (no escaping).

**Scale/Scope**: one input, at most 5,000 entries read, at most 8 rows drawn. The work touches about
7 source files plus 2 new modules.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.* Re-checked after Phase 1:
all pass. No deviation is recorded.

- [x] **I. Autonomous-executable**: every acceptance scenario, edge case and SC maps to an
  automated test in [quickstart.md](./quickstart.md) §3. No task needs a person, a TTY or a GUI.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A8 above each record the
  rejected alternative. The spec's C-1 to C-16 settle the rest.
- [x] **I. Toolchain declared**: no new system tool. Rust (mise), tmux and git are already in
  `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: time is the injected `PollTimer` (`FakeTimer`). The read is
  behind `DirReader`, and `HeldReader` releases answers on test command. There is no sleep in any
  assertion. The real-thread test waits with a generous `recv_timeout` ceiling, so its result does
  not depend on timing.
- [x] **II. Terminal UI testable without a terminal**: candidate rows, label, summary and help are
  checked by snapshot on the in-memory backend. Keys and mouse events are fed to `App` directly.
- [x] **II. Status detection on recorded samples**: N/A. The feature has no status detection.
- [x] **II. tmux/git tests isolated**: N/A. No tmux or git is used. File-system tests use
  `tempfile::tempdir()`, which is removed on drop.
- [x] **III. Sessions outlive the manager**: completion runs only in the manager UI. No session is
  touched, and a hung reader thread cannot affect tmux sessions.
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: N/A. No tmux call is added.
- [x] **III. Atomic state; unreadable state handled**: N/A. Nothing is saved. A project added after
  a completion goes through the existing `confirm_add` → `write_atomic` path unchanged.
- [x] **IV. Each session its own worktree / all-or-nothing creation**: N/A. No workspace is created
  or removed.
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: `read_entries` and
  `canonicalize` are read-only (FR-017). `tests/architecture.rs` deletion and process rules stay
  green.
- [x] **IV. Case-insensitive names**: identity stays case-insensitive. The ` · added` marker and
  the Enter duplicate check both use `PathKey` (lower-cased). Only the prefix filter is
  case-sensitive, and it narrows what is offered without deciding identity (C-10).
- [x] **V. Self-contained adapters; fake adapter default**: N/A. No adapter change.
- [x] **V. Unknown status resolves to Working**: N/A. No status change.
- [x] **V. No private tool APIs; tools' config untouched**: N/A. No agent tool is involved.
- [x] **VI. No network, no telemetry**: only local `read_dir` and `canonicalize`. No listener is
  added.
- [x] **VI. No credentials, prompt history or agent output stored; logs bounded**: directory names
  live in memory only. Nothing new reaches the activity log.
- [x] **VI. Quick prompt verbatim**: N/A. Quick prompt is unchanged (FR-016).
- [x] **VI. State readable only by the owner**: unchanged. No new file is written.
- [x] **VI. Scope fence / YAGNI; each new crate justified**: the spec's out-of-scope list is
  respected: no Rename completion, no files, no fuzzy matching, no history and no editable bounds.
  No new crate is added.
- [x] **VII. Stable Rust, pinned toolchain**: Rust 1.100.1 via `mise.toml`, edition 2024.
- [x] **VII. Linux and macOS; `cfg` isolated**: only portable `std::fs` calls are used, with no
  `cfg(target_os)`. Non-UTF-8 handling is tested on scripted entries, not on disk.
- [x] **VII. No `unsafe`; no panics on expected failures; typed errors**: there is no `unsafe`
  (`unsafe_code = "forbid"`). Read errors become the C-11 lines, which say what failed, that the
  text was not changed, and what to do next. A failed send from the reader thread is ignored.
- [x] **VII. Single self-contained binary**: the runtime dependencies are still tmux, git and the
  agent tools.
- [x] **Mandatory gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D
  warnings`, `cargo test --all-targets` and `cargo build --release` are listed in
  [quickstart.md](./quickstart.md) §1.
- [x] **Performance budgets**: these are checked automatically.
  - 100 ms key feedback: the Tab handler does no I/O, and the fake reader answers in the same press
    under `FakeTimer`. `tests/budgets.rs` measures the wall-clock time of the Tab press and of the
    frame that shows the listing over a real temp dir with 5,000 subdirectories, using
    `ThreadDirReader` (T037).
  - The 2 s timeout is checked with `FakeTimer`.
  - Idle CPU: a unit test asserts that `next_wake` has no completion term when no read is pending,
    so the existing `tests/budgets.rs` idle check still covers the idle case.

**Out of autonomous scope**: none. Every item is verified in the container.

## Project Structure

### Documentation (this feature)

```text
specs/027-complete-directory-paths-in-the/
├── plan.md              # This file
├── research.md          # Phase 0: R1–R9
├── data-model.md        # Phase 1: probe, reader, completion and UI types; state machine
├── quickstart.md        # Phase 1: gates and scenario → test map
├── contracts/
│   ├── dir-probe.md     # DirProbe::read_entries, DirReader, ThreadDirReader, HeldReader
│   ├── completion.md    # parsing, filter, order, prefix, marker, exact messages
│   └── add-input-ui.md  # keys, candidate rows, summary, help note, mouse
├── checklists/          # from specify/clarify
└── tasks.md             # Phase 2 (/speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src/
├── projects/
│   ├── mod.rs           # declare `complete` and `reader`; PathKey set helper for the marker
│   ├── path.rs          # extract `expand_path` from `interpret_path` (shared with Tab)
│   ├── probe.rs         # DirProbe::read_entries, DirListing, RawEntry; fakes + forwarders
│   ├── complete.rs      # NEW: pure completion core and C-11 messages
│   └── reader.rs        # NEW: DirReader, ThreadDirReader, HeldReader (cfg(test))
├── launch.rs            # LaunchDeps.reader; Services.reader wiring
└── ui/
    ├── mod.rs           # Prompt.completion, Completion, handle_input_key, paste, tick/next_wake,
    │                    # handle_mouse exception, App fields (completion_seq, timed_out_dir, drawn_candidates)
    ├── render.rs        # candidates area in the layout, candidate_window, label with (N)
    ├── keys.rs          # Add-input summary state (with / without list)
    ├── help_screen.rs   # COMPLETION_NOTE after MACOS_NOTE; CONTRACT_LINES fixture
    ├── mouse.rs         # hit geometry for candidate rows (reuses DrawnList style)
    └── testing.rs       # Services rigs get a HeldReader; handle-returning variant

tests/
└── architecture.rs      # unchanged; must stay green
```

**Structure Decision**: single Rust crate, the existing layout. The pure logic and the probe/reader
live under `src/projects/`, next to `path.rs` and `probe.rs` that Enter already uses. Everything
UI-specific stays under `src/ui/`. No new top-level directory is added.

## Complexity Tracking

No Constitution violation; the table is empty by design.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| None | — | — |

Notes on the design choices that add code (not violations):

- The thread-based reader (R2) is the only new concurrency in `src/`. It is needed because FR-011
  and FR-012 require the read to run off the key path with a bound. A synchronous bounded read was
  rejected: a hung mount would freeze keys.
