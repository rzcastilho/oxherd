# Implementation Plan: Control Interface — Send Prompts, Start and Stop Sessions

**Branch**: `feature/022-control-acting-verbs` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/022-control-acting-verbs/spec.md`

## Summary

`oxherd ctl send <session> <prompt>`, `oxherd ctl spawn <project> <name> [--tool …]
[--no-isolation] [--prompt …]`, and `oxherd ctl stop <session>` let a script or an agent act on
the running manager's sessions through the file channel of feature 021. The manager stays the
only process that touches saved state, tmux, and git; each verb runs the same rules as the
matching main-screen action (Quick prompt, new-session form, stop key) and answers with one JSON
document, without changing what the user sees or does.

Technical approach (details in [research.md](./research.md)):

- `src/control/args.rs` gains `CtlVerb::{Send, Spawn, Stop}` with a hand-written option loop for
  `spawn`, and the usage text lists five verbs and states that `send` reports acceptance, not
  reading (CA-01, CA-02).
- `src/control/mod.rs`: `RequestVerb` becomes a data-carrying enum; the manager reads at most
  256 KiB + 1 of any request, and `Request::parse` keeps the 64 KiB limit for every verb except
  `send` and `spawn` (CA-03). The client refuses to write a request larger than 256 KiB and, on
  timeout, tells the caller that an action may still have been carried out (CA-04, CA-15).
- `src/control/prompt.rs` (new) normalises line endings, strips trailing line breaks, and
  validates through the existing `PromptText::parse` (CA-05). `src/control/resolve.rs` gains
  `resolve_project`, sharing the 021 project predicate (CA-10).
- **One set of rules (C-2)**: the main-screen actions in `src/ui/mod.rs` are split into UI-free
  cores (`hold_prompt`, `deliver_prompt`, `start_session` with `StartSpec` + `Origin`,
  `begin_stop`, `begin_unassigned_stop`) and thin key-path callers that keep today's notices and
  mode changes (CA-07). A new child module `src/ui/control_actions.rs` serves `send`, `spawn`,
  and `stop` from `serve_control` by calling those cores with `Origin::Control`, so the overlay,
  selection, folding, and notices stay as they were (C-3).
- Checks run in the order of C-21 for `spawn` and resolve → prompt → target for `send` (CA-08,
  CA-09); requests are served one at a time, oldest first, so the session limit and name
  uniqueness hold under any order (CA-18).
- An action whose answer cannot be written is discarded rather than retried, so no action runs
  twice (CA-20).
- The activity log gains the verbs `send`, `spawn`, `stop` and fixed failure codes; the
  main-screen entries of the same action are written as well; no entry holds prompt text (CA-16).
- No new crate, no socket, no network (FR-025).

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1** `send` checks in the order resolve → Unassigned → prompt rules → target state
  (CA-08). Rejected: target state before the prompt (asks the host for a request that would be
  refused).
- **P-A2** The session-name rule failure code is `invalid_name`, not `bad_name` as in a C-16
  example, because 021 already uses `bad_name` for a bad request file name (CA-16). Rejected:
  one code with two meanings.
- **P-A3** Status-save failure notices raised by `mark_exited` and `discard_held_prompt` stay:
  they report saved-state health, not the served action's result (CA-17, C-22). A held prompt
  whose save is committed but unconfirmed answers `held` with no notice. Rejected: silencing
  store-health notices for control requests.
- **P-A4** An action whose answer cannot be written is deleted at once instead of retried
  (CA-20). Rejected: the 021 retry, which would send a prompt twice.
- **P-A5** `isolation` in the `spawn` request defaults to `true`; `--no-isolation` writes
  `false`. Isolation is used only when the form would pre-select it (user default on and
  repository available) (CA-11). Rejected: isolation whenever available, ignoring the default.
- **P-A6** An empty `send` prompt and an empty `--prompt` value pass the argument parser and are
  refused by the manager's prompt rules, so one place owns those rules (C-19, C-20). Rejected:
  usage text for an empty prompt (two places for one rule).

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024, `rust-version = "1.100"`

**Primary Dependencies**: existing only — `ratatui` 0.30 (crossterm), `serde` 1 (derive), `serde_json` 1, `rustix` 1; dev: `tempfile`, `sha2`. No new crate (FR-025; `tests/architecture.rs` `dependencies_are_exactly_the_planned_set`).

**Storage**: control files under `~/.oxherd/control/{requests,responses}/` (021: folders `0700`, files `0600`, atomic writes); saved state `~/.oxherd/state/state.json` written through the existing paths (new session record, pending prompt) — no new field; activity log gains verbs and failure codes of `control_request`.

**Testing**: `cargo test --all-targets`. Unit tests with `ScriptedHost`, the fake workspace gateway (`src/workspace/fake.rs`), `FakeTimer`, `SharedClock`, `MemorySink`, `MemoryLog`, `MemoryInbox` (`src/ui/testing.rs`); binary tests in `tests/control_cli.rs` with `TempEnv`, `FakeAgentDir`, a private tmux server, and temporary git repositories; `tests/budgets.rs` for the 2 s answer and idle CPU.

**Target Platform**: Linux and macOS terminals (FR-026); macOS verified by the CI matrix.

**Project Type**: single Rust crate: library `oxherd` + binary `oxherd` (CLI/TUI).

**Performance Goals**: every action answered within 2 s of the request file being complete, in every manager state including attached (FR-020, SC-002); the action timeout message after 10 s ± 1 s (FR-009); idle CPU unchanged (< 2 % of one core; no new wake).

**Constraints**: read at most 256 KiB + 1 per request file; 64 KiB for `list`/`output`/`stop`; prompt ≤ 50,000 scalars; no socket or listener; no `unwrap`/`expect`/`panic` in library code; deletions only under `src/store/`; `ClaudeCode`/`Antigravity` not named in `src/control/` (use `ToolId::parse`); prompt text never in a log, answer, error, or `Debug` output; serving never changes `App.mode`, `App.selected`, folding, or notices.

**Scale/Scope**: one user, one manager, a handful of concurrent callers; up to the session limit (tens of sessions); prompts up to 50,000 characters.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- [x] **I. Autonomous-executable** — every scenario maps to an automated test in [quickstart.md](./quickstart.md) §3; the product-spec amendment (A-2) and macOS checks are under *Out of autonomous scope*.
- [x] **I. Ambiguity settled by recorded assumptions** — P-A1 to P-A6 above, each with the rejected alternative.
- [x] **II. Test-first, deterministic** — grace period, 2 s budget, 10 s timeout, and order are driven by `FakeTimer`/`SharedClock`; host, git, and tools are fakes in unit tests; wall-clock checks stay in `tests/budgets.rs`.
- [x] **II. tmux/git tests isolated** — end-to-end `spawn`/`send`/`stop` run in `TmuxTestServer` with a temporary `HOME` and temporary git repositories, removed on drop.
- [x] **III. Sessions outlive the manager** — sessions are created and signalled through the existing `SessionGateway` and `send_signal`; no tmux call outside `src/session_host/`; `stop` uses the existing polite-then-forced machine.
- [x] **III. Atomic writes** — request/answer files via `store::atomic::write_atomic`; saved state via the existing `StateSink` paths (`commit_sessions`, `start_agent` save).
- [x] **IV. Isolated workspaces, all-or-nothing** — `spawn` reuses `WorkspaceGateway::create` and the existing rollback; a failure leaves no record, workspace, or branch, or names what remains (FR-014).
- [x] **IV. Never deletes outside its workspaces; no merge/rebase/push** — no delete verb, no workspace removal; `git` only through `src/workspace/` as today.
- [x] **IV. Case-insensitive names** — session and project names matched ignoring ASCII case; project directory paths matched by `PathKey` (letter case ignored) in both resolvers (CA-10); `validate_session_name` uniqueness ignores case.
- [x] **V. Self-contained adapters** — N/A: no adapter change and no new status detection; `ToolId::parse` maps `--tool`, and delivery at first Idle uses the existing `status::delivery_status`.
- [x] **VI. No network, no telemetry** — file transport only; no listener (FR-025).
- [x] **VI. No prompt history stored** — deviation recorded in Complexity Tracking row 1: prompt text rests briefly in the owner-only request file and in the command's arguments (C-18). Never logged, never in an answer or error (FR-024, SC-006).
- [x] **VI. Quick-prompt text verbatim, not interpreted** — `send` uses the same `SessionGateway::send_text` (tmux `load-buffer` from stdin + `paste-buffer`), no shell expansion (FR-012).
- [x] **VI. State readable only by the owner** — unchanged `0700`/`0600` control modes; saved state unchanged.
- [x] **VI. Scope fence / YAGNI** — deviation recorded in Complexity Tracking row 2: agent-to-agent orchestration is listed out of scope in the product spec; the reversal is approved in `specs/autonomous/main-session.md` (spec A-2). Only `send`, `spawn`, `stop` are built; no delete, cleanup, settings, or stdin prompt. No new crate.
- [x] **VII. Portable Rust** — std file APIs and existing gateways; no `cfg(target_os)` outside `src/platform.rs`; no `unsafe`.
- [x] **VII. No panics on expected failures** — every check failure is a typed `ControlFailure` + `ErrorMessage`; malformed requests are answered, never panic.
- [x] **VII. User-facing errors** — every message has `failed` / `unchanged` / `next` ([contracts/cli.md](./contracts/cli.md) §4).
- [x] **Performance budgets** — 2 s answer per verb verified with injected clocks in every manager state and once end to end in `tests/budgets.rs`; no new wake, idle CPU unchanged.
- [x] **Quality gates** — `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1).

**Post-design re-check (after Phase 1)**: all gates still pass. The design keeps the two
recorded deviations (Complexity Tracking rows 1 and 2) and adds one structural cost (row 3,
extraction inside `src/ui/mod.rs`), all justified.

## Project Structure

### Documentation (this feature)

```text
specs/022-control-acting-verbs/
├── plan.md              # This file
├── research.md          # Phase 0: decisions CA-01 … CA-21
├── data-model.md        # Phase 1: verbs, requests, decision tables, documents, log values
├── quickstart.md        # Phase 1: gates, focused runs, scenario → test map
├── contracts/
│   ├── cli.md               # argument forms, usage text, error messages, exit codes
│   ├── documents.md         # send/spawn/stop requests and answer documents
│   ├── control-channel.md   # read bound, action timeout, at-most-once serving
│   └── activity-log.md      # new verbs and the full failure-code list
├── checklists/requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src/
├── main.rs                  # unchanged dispatch (Ctl(verb) already routed to run_ctl)
├── control/
│   ├── mod.rs               # CHANGED: RequestVerb data enum, MAX_ACTION_REQUEST_BYTES, per-verb size rule, new ErrorMessage builders
│   ├── args.rs              # CHANGED: CtlVerb::{Send, Spawn, Stop}, acts(), option loop, USAGE
│   ├── prompt.rs            # NEW: accept() — line-ending normalisation + PromptText::parse
│   ├── resolve.rs           # CHANGED: resolve_project + shared project predicate
│   ├── documents.rs         # CHANGED: SendDocument, SpawnDocument, StopDocument
│   └── client.rs            # CHANGED: request-size check, action timeout message
├── store/
│   └── control.rs           # CHANGED: read bound 256 KiB + 1; ControlInbox::discard
├── activity/
│   ├── mod.rs               # CHANGED: ControlVerb::{Send, Spawn, Stop}; new ControlFailure codes
│   └── encode.rs            # CHANGED: encodings and tests
└── ui/
    ├── mod.rs               # CHANGED: extracted cores (hold_prompt, deliver_prompt, StartSpec/Origin, begin_stop, begin_unassigned_stop); serve_control dispatch + discard
    ├── control_actions.rs   # NEW: impl App { send_answer, spawn_answer, stop_answer } + serving tests
    └── testing.rs           # CHANGED: MemoryInbox bound and discard; helpers for workspace/tool fakes

tests/
├── control_cli.rs           # CHANGED: new valid/invalid forms, action timeout, end-to-end send/spawn/stop
├── architecture.rs          # CHANGED only if a rule's allow-list must name src/ui/control_actions.rs
├── budgets.rs               # CHANGED: end-to-end 2 s for send and spawn
└── common/mod.rs            # CHANGED: helpers to register a git project and run actions against a TempEnv
```

**Structure Decision**: single crate, existing layout. Protocol, argument, prompt, resolution,
document, and client changes go in the existing `src/control/` module (pure code). File I/O stays
in `src/store/control.rs` because deletions are allowed only under `src/store/`. Manager-side
serving goes in a new child module `src/ui/control_actions.rs` (an `impl App` block), because
`App` owns the in-memory state and records activity, and `src/ui/mod.rs` is already 29,416 lines;
the shared cores are extracted in place in `src/ui/mod.rs` so the key path and the control path
call the same code. Existing directories touched: `src/control/`, `src/store/`, `src/activity/`,
`src/ui/`, `tests/`, `tests/common/`.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Constitution VI "stores and transmits no prompt history": `send` and `spawn --prompt` put prompt text in the request file and in the command's arguments (spec C-18, A-4) | The `ctl` command is a separate process and the only allowed channel is a file in the manager's folder (no socket, FR-025) | A pipe or socket needs a listener (forbidden). Reading the prompt from stdin still writes it to the request file and is out of scope. Mitigation: folder `0700`, file `0600`, deleted when answered, withdrawn on timeout, expired after 60 s, never logged, never in an answer or error, `PromptText` `Debug` redacted. |
| Constitution VI scope fence: the product spec lists "Agent-to-agent orchestration" as out of scope | Spec A-2: the reversal is approved in `specs/autonomous/main-session.md` (§ Delivery, step 4); this feature is its next step | Leaving the verbs out blocks the main session (007). The product-spec text is amended outside this run (see *Out of autonomous scope*). |
| Extracting cores inside the 29,416-line `src/ui/mod.rs` (`hold_prompt`, `deliver_prompt`, `start_session` with `StartSpec`/`Origin`, `begin_stop`, `begin_unassigned_stop`) | C-2 requires one set of rules; C-3 forbids the UI side effects inside today's methods | Saving and restoring UI state around the key-path methods is fragile (a missed field leaks; a restored notice list drops background notices); duplicating the checks in `src/control/` makes two sets of rules. Existing key-path tests guard behavior. |

## Out of autonomous scope

- Amending the product spec (`specs/autonomous/oxherd/`) to move "Agent-to-agent orchestration"
  and "Scripting interface" out of the out-of-scope list (spec A-2; release dependency, not a task).
- Running the feature on physical macOS hardware: covered by the CI macOS runner, not by a task.
