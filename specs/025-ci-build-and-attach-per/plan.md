# Implementation Plan: Release Binaries — Prebuilt oxherd Archives Attached to Each GitHub Release

**Branch**: `feature/025-ci-build-and-attach-per` | **Date**: 2026-12-19 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/025-ci-build-and-attach-per/spec.md` (GitHub issue #46)

## Summary

Pushing a `v*` tag builds oxherd for four targets (Linux x86_64 and arm64 glibc, macOS Apple
Silicon and Intel), checks each binary with `oxherd --version`, packages each as
`oxherd-<version>-<triple>.tar.gz` with a `.sha256` file, and attaches the eight files to the
GitHub release of the tag. A version guard fails the run first when the tag does not equal the
`Cargo.toml` version. The existing gates must pass on the tagged commit before anything is
published. A manual start is a dry run that keeps the eight files as workflow artifacts. The binary
gains exactly one argument shape, `oxherd --version`. README and QUICKSTART describe the download
install next to `cargo install`.

Technical approach (details in [research.md](./research.md)):

- **Workflow (RB-01, RB-02, RB-07 to RB-09)**: new `.github/workflows/release.yml` with jobs
  `guard` → (`gates`, `build` ×4) → `publish`. `gates` calls `ci.yml` through a new
  `workflow_call:` trigger, so the gates are reused, not copied. `guard` always runs, reads the
  version with no toolchain, and compares it with the tag only on a tag push. `publish` runs only
  on a tag push, is the only job with `contents: write`, and uses the preinstalled `gh` CLI:
  create the release as a draft with generated notes when missing, upload with `--clobber`, then
  publish. Contract: [contracts/release-workflow.md](./contracts/release-workflow.md).
- **Builds (RB-04, RB-05)**: matrix on `ubuntu-latest`, `ubuntu-24.04-arm`, `macos-latest` ×2;
  toolchain from `mise.toml` through `jdx/mise-action@v2`; `rustup target add` for the triple;
  `cargo build --release --locked --target <triple>`; Rosetta installed for the Intel check.
- **Scripts (RB-03, RB-06, RB-14)**: POSIX `sh` in a new `scripts/release/`: `version.sh`,
  `version-guard.sh`, `package.sh`, `checksum.sh`, `check-binary.sh`. The workflow and the tests
  call the same files. Contract: [contracts/release-scripts.md](./contracts/release-scripts.md).
- **`--version` (RB-10)**: `Invocation::Version` for exactly `["--version"]` in
  `src/control/args.rs`; `src/main.rs` prints `oxherd <CARGO_PKG_VERSION>` and exits 0 with no disk
  access. Usage text gains one line. Contract: [contracts/cli-version.md](./contracts/cli-version.md).
- **Checks (RB-11 to RB-13)**: three new integration tests under `cargo test --all-targets`:
  `tests/release_workflow.rs` (text-based structure check with mutation cases),
  `tests/release_scripts.rs` (scripts against `CARGO_BIN_EXE_oxherd` in a `TempDir`),
  `tests/release_docs.rs` (strings of [contracts/install-docs.md](./contracts/install-docs.md)).
- No new crate (runtime or dev), no change to saved state, no telemetry, no `cfg(target_os)`.

Assumptions settled in this plan (conservative option chosen, alternative rejected):

- **P-A1** Gates are reused by making `ci.yml` callable (`workflow_call:`). Rejected: copying the
  gate steps into `release.yml` (two lists drift). A tag push also starts `ci.yml` on its own;
  that duplicate run is accepted (RB-01).
- **P-A2** `guard` always runs and only its compare step is conditional. Rejected: skipping the
  job on manual starts, which forces `always()` plus result checks on every dependent (RB-02).
- **P-A3** Publishing uses the `gh` CLI preinstalled on the runner. Rejected: a third-party
  release action holding write permission (C-10).
- **P-A4** A new release is created as a draft and published after all eight uploads succeed.
  Rejected: creating it published first, which could expose a half release (spec edge case).
- **P-A5** The structure check reads the workflow as text with an indentation-based splitter; no
  YAML dev-dependency. Rejected: `yaml-rust2`/`serde_yaml` (new crate; Constitution VI).
- **P-A6** Scripts live in `scripts/release/` at the repository root. Rejected:
  `.github/scripts/` (hides scripts maintainers and tests run) and an `xtask` crate (needs the
  toolchain for the guard, against C-19).
- **P-A7** The target is added with `rustup target add --toolchain <rustc version>` in CI.
  Rejected: a `targets` key in `mise.toml`, which also changes the container image.
- **P-A8** The packaging test uses a fixed triple string (`x86_64-unknown-linux-gnu`) on every
  host; the scripts never inspect the triple. Rejected: deriving the host triple in the test
  (needs `cfg(target_os)` or a build script for no gain).
- **P-A9** Failure texts of the scripts use the binary's three-line `error:`/`unchanged:`/`next:`
  form. Rejected: a free one-line message (inconsistent with Constitution VII user-facing errors).

## Technical Context

**Language/Version**: Rust stable 1.100.1 (pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`; POSIX `sh` for release scripts; GitHub Actions YAML.

**Primary Dependencies**: existing crates only: `ratatui` 0.30, `serde` 1, `serde_json` 1,
`rustix` 1; dev `tempfile` 3, `sha2` 0.10 (reused for the checksum test). CI-only:
`actions/checkout@v4`, `jdx/mise-action@v2`, `actions/upload-artifact@v4`,
`actions/download-artifact@v4`, the runner's `gh` CLI. No new crate
(`tests/architecture.rs` `dependencies_are_exactly_the_planned_set` stays as is).

**Storage**: N/A for oxherd state (unchanged). Release outputs: archives and `.sha256` files in a
`dist/` folder of the runner, workflow artifacts, and the GitHub release.

**Testing**: `cargo test --all-targets` (Linux container and the Linux + macOS CI matrix).
- Unit: `src/control/args.rs` (`--version` shape, usage text).
- Integration: `tests/launch_cli.rs` (binary `--version`), `tests/control_cli.rs` (usage shapes),
  `tests/release_scripts.rs`, `tests/release_workflow.rs`, `tests/release_docs.rs`.
- The real tag run is exercised in CI only (Out of autonomous scope).

**Target Platform**: release artifacts for `x86_64-unknown-linux-gnu`,
`aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`; development and tests
on Linux and macOS.

**Project Type**: single Rust crate (library `oxherd` + binary `oxherd`) plus CI workflow and
shell scripts.

**Performance Goals**: guard fails a wrong tag before any toolchain install (seconds). Runtime
budgets of oxherd unchanged; `--version` returns without disk, terminal, or tmux access.

**Constraints**:
- No `unwrap`/`expect`/`panic` in library code; `args.rs` change is a pure match arm.
- Process arguments read only in `src/main.rs`; no `Command::new` added under `src/`.
- Scripts are POSIX, work with GNU and BSD `tar` and hash tools, use no network.
- Only `publish` holds `contents: write`; all actions pinned to a major or a commit.
- Tests write only into `TempDir`s; no residue.

**Scale/Scope**: 4 targets, 8 release files per tag, 5 scripts, 1 new workflow, 1 workflow
trigger added, 1 new argument shape, 2 documents edited.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- [x] **I. Autonomous-executable**: every acceptance scenario maps to an automated test
  ([quickstart.md](./quickstart.md) §4); real tag push, upload, and non-host targets are listed
  under *Out of autonomous scope*, not as tasks.
- [x] **I. Ambiguity settled by recorded assumptions**: P-A1 to P-A9 above, each with the rejected
  alternative; the spec's open questions were settled in C-8 and C-9.
- [x] **I. Toolchain declared**: no new system tool; `sh`, `awk`, `tar`, `sha256sum`, `shasum`
  are in the base image; mise, tmux, git already in `.autonomous.toml`.
- [x] **II. Test-first, deterministic**: tests use fixtures in `TempDir`s and the built binary; no
  clock, no sleep, no network. Each structure rule is also run on a mutated copy (SC-008).
- [x] **II. Terminal UI testable without a terminal**: N/A — the feature changes no screen;
  `--version` is checked by piped stdout.
- [x] **II. Status detection on recorded samples**: N/A — no status detection is touched.
- [x] **II. tmux/git tests isolated**: N/A — the new tests start no tmux server and create no git
  repository.
- [x] **III. Sessions outlive the manager**: N/A — `--version` never opens the manager; the
  release flow runs only in CI.
- [x] **III. Private tmux namespace; only the gateway talks to tmux**: N/A — no tmux call added.
- [x] **III. Atomic state; unreadable state handled**: N/A — saved state is not read or written
  (FR-017).
- [x] **IV. Own worktree per session / all-or-nothing creation**: N/A for workspaces — no session
  or workspace is created. The release mirrors the rule: publishing is all-or-nothing across
  targets (FR-010) and a new release stays a draft until all uploads succeed (P-A4).
- [x] **IV. Never delete outside own workspaces; no merge/rebase/push**: the binary change deletes
  nothing; the workflow creates no tag and pushes nothing (W-14).
- [x] **IV. Case-insensitive names**: N/A — no names are resolved.
- [x] **V. Self-contained tool adapters**: N/A — no agent tool is involved.
- [x] **VI. No network, no telemetry**: the binary gains no network code (`no_network_code_in_src`
  stays green); CI uses only the run's own token (C-14).
- [x] **VI. No credentials, prompt history, or agent output stored**: nothing stored; `GH_TOKEN`
  is the run-scoped `github.token`, used only by `publish`.
- [x] **VI. Quick prompt verbatim**: N/A — prompts are not touched.
- [x] **VI. State readable only by the owner**: N/A — no state file is written.
- [x] **VI. Scope fence / YAGNI; dependencies justified**: musl, install script, Homebrew tap,
  signing, Windows all out (C-8, C-9); no new crate (P-A5).
- [x] **VII. Stable Rust, pinned toolchain**: CI builds use `mise.toml` via `mise-action`, locked
  to `Cargo.lock` (`--locked`).
- [x] **VII. Linux and macOS; `cfg` isolated**: scripts work with GNU and BSD tools; tests run on
  both CI runners; no `cfg(target_os)` added.
- [x] **VII. No `unsafe`; no panics on expected failures**: none added; a failed stdout write in
  `--version` returns exit 1.
- [x] **VII. Single self-contained binary**: the release ships exactly that binary plus two docs;
  runtime dependencies stay tmux, git, and the agent tools.
- [x] **Performance budgets**: unchanged; `--version` does no I/O but one stdout write.
- [x] **Quality gates**: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D
  warnings`, `cargo test --all-targets`, `cargo build --release` ([quickstart.md](./quickstart.md) §1),
  and the release run itself re-runs them through `ci.yml` before publishing.
- [x] **macOS verification in CI, never as a task**: macOS builds and `--version` checks run on
  `macos-latest` in `release.yml`; the macOS `cargo test` run is the existing `ci.yml` matrix.

**Post-design re-check (after Phase 1)**: all gates still pass. The design adds no crate and no
runtime behaviour beyond `--version`. One deviation is recorded below: superseding spec 021 C-15
for one argument shape.

## Project Structure

### Documentation (this feature)

```text
specs/025-ci-build-and-attach-per/
├── plan.md              # This file
├── research.md          # Phase 0: decisions RB-01 … RB-14
├── data-model.md        # Phase 1: invocation, version, tag, target, archive, checksum, run, release
├── quickstart.md        # Phase 1: gates, focused runs, script dry run, scenario → test map
├── contracts/
│   ├── release-workflow.md  # triggers, jobs, needs, permissions, steps, pinning, layout rules W-1…W-15
│   ├── release-scripts.md   # CLI of the five scripts, outputs, exit codes, messages
│   ├── cli-version.md       # `oxherd --version` and the usage-text delta to spec 021
│   └── install-docs.md      # README / QUICKSTART content and required strings D-1…D-14
├── checklists/requirements.md
└── tasks.md             # Phase 2 output (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
.github/workflows/
├── ci.yml                   # CHANGED: adds `workflow_call:` trigger only
└── release.yml              # NEW: guard → gates (ci.yml) + build ×4 → publish

scripts/release/             # NEW directory
├── version.sh               # package version from Cargo.toml [package]
├── version-guard.sh         # tag vs version, exact
├── package.sh               # archive oxherd + README.md + QUICKSTART.md, then checksum
├── checksum.sh              # <archive>.sha256 via sha256sum or shasum -a 256
└── check-binary.sh          # `<binary> --version` == `oxherd <version>`

src/
├── main.rs                  # CHANGED: Invocation::Version => print VERSION_LINE, exit 0
└── control/
    └── args.rs              # CHANGED: Invocation::Version, VERSION_LINE, USAGE line, doc, unit tests

tests/
├── launch_cli.rs            # CHANGED: --version prints the version and touches nothing
├── control_cli.rs           # CHANGED: --version no longer in the usage list; -V, --version x added
├── release_scripts.rs       # NEW: C-15(b)
├── release_workflow.rs      # NEW: C-15(a)
└── release_docs.rs          # NEW: C-15(c)

README.md                    # CHANGED: ## Install gains the download path
QUICKSTART.md                # CHANGED: step 2 gains the download path; Rust row "source install only"
specs/021-control-read-verbs/contracts/cli.md   # CHANGED: --version row, usage text (superseded by 025 C-17)
```

**Structure Decision**: single crate with the existing layout. Existing directories used:
`.github/workflows/`, `src/`, `src/control/`, `tests/`, `specs/021-control-read-verbs/contracts/`,
and the repository root (`README.md`, `QUICKSTART.md`, `Cargo.toml`). One new directory,
`scripts/release/`, holds the shell scripts that both CI and `cargo test` run. The binary change
stays where arguments are already parsed (`src/control/args.rs`, `src/main.rs`), keeping the
architecture rules (`process_arguments_are_read_only_in_main`, `processes_are_spawned_only_in_process_rs`)
green. The new tests are top-level integration test files like the existing ones, with no shared
helper added to `tests/common/`.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Supersedes spec 021 C-15/FR-009 for the shape `oxherd --version` (an earlier contract changes) | The seed's acceptance criterion "each archive contains an `oxherd` binary that runs `oxherd --version`" cannot pass otherwise (spec C-17). | Checking the binary with a usage run (exit 1) would not prove the right version was shipped; adding `-V`/`--help` too would widen the change beyond the seed. |
| A shell-script layer (`scripts/release/`) in a Rust-only repository | The guard must run without a toolchain (C-19), and the same steps must run on four runners and in the container (C-22, FR-018). | Inline workflow steps are not testable in the container; an `xtask` needs the toolchain before the guard. |

## Out of autonomous scope

- The first real tag push and the real upload to a GitHub release. Operator action after merge.
- Running the `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, and `x86_64-apple-darwin`
  binaries: done by the `check-binary.sh` step on the CI runners, not in the container.
- Confirming that a re-run finds a draft release left by a failed run (`gh release view` on a
  draft) instead of creating a second draft (research RB-07 risk).
- Confirming that `ubuntu-24.04-arm` and `macos-latest` stay available to this repository and that
  Rosetta installs on the macOS runner (spec Assumptions).
- Release signing, provenance attestation, a musl build, an install script, and a Homebrew tap:
  possible follow-ups that need a human decision (C-8, C-9, spec Assumptions).
