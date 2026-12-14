# oxherd Constitution

## Core Principles

### I. Autonomous-Executable Work (NON-NEGOTIABLE)

oxherd is built by the `autonomous` pipeline (Spec Kit loop driven through the Claude Code CLI in a
container, one feature per git worktree). No human is present during a run. Therefore:

- Every task in `tasks.md` MUST be completable and verifiable by an agent inside the container,
  with no human action. Forbidden task shapes: "manually verify", "ask the user", "confirm visually",
  "log in to", "run interactively and check", "test on a real macOS machine".
- Every acceptance criterion MUST map to an automated check (unit, integration, snapshot, or
  scripted end-to-end test) whose pass/fail is decided by an exit code.
- Tests and builds MUST NOT require: a real TTY attached to a person, a real authenticated agent
  tool (Claude Code, Antigravity), network access beyond dependency fetches, credentials, or a GUI.
  Real agent tools are replaced by fake executables or recorded output fixtures.
- Missing toolchain or system dependencies MUST be declared in `.autonomous.toml`; sessions MUST NOT
  install tools by hand.
- Ambiguity that the spec does not resolve MUST be settled by recording an explicit assumption in
  the spec or plan and proceeding with the conservative option; open questions MUST NOT block a task.
- Work that genuinely needs a human (e.g., subjective UX review, release signing, physical macOS
  hardware checks) MUST NOT appear as a task; it is listed under an "Out of autonomous scope" note
  in the plan so an operator can pick it up outside the run.

Rationale: a task that waits for a person stalls or escalates the pipeline; a check that a person
must judge cannot gate a stacked pull request.

### II. Test-First, Deterministic Verification

- Tests are written before or with the implementation and MUST fail before the change and pass
  after it.
- Tests MUST be deterministic: no reliance on wall-clock timing, sleep-based races, or host state.
  Time, polling intervals, and process spawning are injected behind traits so tests control them.
- The terminal interface MUST be testable without a terminal: rendering is verified against an
  in-memory backend with snapshot assertions; key handling is verified by feeding events directly.
- Status detection for each agent tool MUST be verified against recorded output samples stored in
  the repository.
- tmux and git integration tests MUST run against a private, throwaway tmux server (dedicated socket
  per test) and temporary git repositories, created and destroyed by the test itself.

Rationale: the pipeline's only reviewer of correctness is the test suite; flaky or
human-judged tests make automated gates meaningless.

### III. Sessions Outlive the Manager

- Agent sessions run inside tmux, never inside the oxherd process. A manager crash, exit, or
  panic MUST NOT stop, corrupt, or detach any session.
- oxherd MUST use its own private tmux namespace (dedicated socket/server) and MUST NOT touch the
  user's other tmux sessions.
- Only the session host gateway module talks to tmux. No other module spawns tmux commands.
- Saved state MUST be written atomically (write to temp file, fsync, rename) so an interrupted
  write leaves the previous valid state readable. Unreadable state is preserved aside, defaults are
  loaded, and running sessions are rediscovered from tmux.

Rationale: persistence and crash safety are the product's core promise; tmux is the source of truth
for what is running.

### IV. Isolated and Safe Workspaces

- Each session gets its own git worktree and branch. Agents never share a working directory.
- Workspace creation and deletion MUST be all-or-nothing: partial work is rolled back on failure.
- oxherd MUST NEVER delete files outside the workspaces it created, and MUST NEVER run integration
  operations (merge, rebase, push) on the user's behalf.
- Path handling MUST treat names that differ only by letter case as the same name.

Rationale: colliding changes are one of the three problems oxherd exists to solve; destroying user
work is the worst failure it can have.

### V. Self-Contained Tool Adapters

- Support for each agent tool (the agent harness integration) lives in one adapter behind a single
  shared Rust trait: launch command, readiness, and classification of Working, Waiting, Idle, and
  Exited. A change in one tool's behavior is fixed in one adapter.
- A fake adapter backed by scripted output MUST exist and is the default in tests.
- Unknown or ambiguous status resolves to Working, never to Waiting.
- Status is inferred from observable terminal output and liveness only; oxherd MUST NOT depend on
  private tool APIs or modify the tools' own configuration.

Rationale: agent tools change often; isolation keeps that churn contained and testable.

### VI. Local, Private, and Minimal

- oxherd opens no network listener, sends no data off the machine, and has no telemetry.
- oxherd stores and transmits no credentials, no prompt history, and no agent output. Logs are
  size-bounded and MUST NOT contain prompt text or agent output.
- Saved state is readable only by the owning user.
- Text sent through Quick prompt reaches the agent verbatim and is never interpreted as a command
  (no shell expansion; send through tmux literal input).
- Scope is fenced by the macro-spec's out-of-scope list. Features not in a spec are not built
  (YAGNI). Each new crate dependency MUST be justified in the plan.

Rationale: a small personal tool stays trustworthy and maintainable only if it stays small.

### VII. Portable, Disciplined Rust

- Stable Rust only, edition pinned in `Cargo.toml`, toolchain pinned in `mise.toml` and installed by mise.
- Every functional requirement holds on Linux and macOS; platform differences are isolated behind
  `cfg` boundaries in a single module, with per-user paths resolved through the platform's
  conventional directories.
- `unsafe` is forbidden unless a plan documents why no safe alternative exists.
- Library code MUST NOT panic on expected failures: no `unwrap`/`expect` outside tests and
  provably infallible cases; errors are typed and user-facing errors say what happened, what was
  left unchanged, and what to do next.
- Delivery is a single self-contained binary whose only runtime dependencies are tmux, git, and the
  agent tools.

Rationale: a crash-safe manager must not crash on ordinary errors, and portability is a stated
requirement, not an afterthought.

## Technology Stack and Constraints

- Language: Rust (stable), toolchain managed by mise (`mise.toml`). Build and test with `cargo`.
- Session host: tmux, driven through its CLI on a private socket.
- Version control: git worktrees via the git CLI.
- Agent harness: external agent tools (Claude Code first, Antigravity later) launched inside tmux
  through tool adapters.
- Terminal UI: a Rust TUI library that offers an in-memory test backend (e.g., ratatui), so
  Principle II holds.
- Performance budgets from the macro-spec are binding: interactive within 1 s with 10 sessions,
  status change visible within 2 s, key feedback within 100 ms, attach/detach within 500 ms,
  idle CPU under 2% of one core, flat memory over days. Budgets that can be measured in the
  container MUST have an automated check; the rest are documented in the plan.
- Build environment: the `autonomous` container (Linux). Its tools (mise and the Rust toolchain, tmux, git)
  are declared in `.autonomous.toml`.

## Autonomous Development Workflow and Quality Gates

- Each feature follows the Spec Kit loop (`specify → clarify → plan → tasks → analyze → implement
  → converge`) inside its own git worktree and ends as one stacked pull request.
- The `analyze` gate MUST fail a feature whose tasks violate Principle I (human-dependent steps,
  unverifiable criteria) or any other MUST in this constitution.
- Mandatory gates before a feature is done, all run by the agent:
  `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-targets`, and `cargo build --release`.
- macOS verification runs in CI (a macOS runner in the repository's CI matrix), never as a task
  in a run. Code that cannot be exercised on Linux MUST still compile under `cfg` checks on Linux
  where possible and be covered by unit tests of its platform-neutral logic.
- Tests MUST leave no residue: temporary directories, tmux servers, and worktrees created by a
  test are removed by that test, even on failure.
- A run that cannot proceed without a human escalates through the pipeline's escalation mechanism
  with a clear reason; it never waits silently.

## Governance

- This constitution supersedes other practices for oxherd. Specs, plans, and tasks MUST comply;
  the `analyze` gate and pull request review check compliance.
- Any deviation MUST be recorded in the plan's Complexity Tracking table with a justification and
  the simpler alternative that was rejected.
- Amendments are made through `/speckit-constitution`, recorded with a Sync Impact Report, and
  merged by pull request.
- Versioning follows semantic versioning: MAJOR for removed or redefined principles, MINOR for new
  principles or materially expanded guidance, PATCH for clarifications and wording.
- Runtime development guidance for agents lives in `CLAUDE.md`; it MUST NOT contradict this
  document.

**Version**: 1.0.1 | **Ratified**: 2026-12-14 | **Last Amended**: 2026-12-14
