---

description: "Task list for 025 Release Binaries — prebuilt oxherd archives attached to each GitHub release"
---

# Tasks: Release Binaries — Prebuilt oxherd Archives Attached to Each GitHub Release

**Input**: Design documents from `/specs/025-ci-build-and-attach-per/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: Included. Spec FR-018 and SC-008 require automated checks that fail when their subject is broken, and Constitution II requires tests before or with the change.

**Organization**: Tasks are grouped by user story. `release.yml` grows across stories: US1 creates it (triggers, guard without compare step, gates, build, publish), US3 adds the guard compare step, US4 adds `workflow_dispatch`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1 to US5)
- Constrained items cite `data-model.md` by section and field name

## Path Conventions

Single Rust crate: `src/`, `tests/`, `scripts/release/`, `.github/workflows/` at repository root.

**MVP scope**: US1 + US2 (both P1). A release is useless without archives that run.

---

## Phase 1: Setup (Shared Infrastructure)

- [X] T001 Run the baseline gates (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --no-fail-fast`) from the repository root and confirm green before any change

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: `oxherd --version` and `version.sh` are needed by the build check (US1), the archive check (US2), and the guard (US3).

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [X] T002 [P] Write failing unit tests in `src/control/args.rs`: update `the_usage_text_is_the_contract_text` (new second line, contracts/cli-version.md §2); update `every_other_shape_is_usage` (drop `--version`; add `-V`, `version`, `--version x`, `--version --version`, `x --version`, `ctl --version`); add `only_the_version_flag_alone_is_version` (`data-model.md` `Invocation.Version`)
- [X] T003 [P] Add failing `version_prints_the_package_version_and_touches_nothing` in `tests/launch_cli.rs`: stdout is `oxherd <CARGO_PKG_VERSION>\n`, stderr empty, exit 0, no `HOME` needed, no state file written
- [X] T004 [P] Update `every_invalid_form_prints_usage_and_touches_nothing` in `tests/control_cli.rs`: drop `["--version"]`, add `["--version", "x"]` and `["-V"]`
- [X] T005 Implement `Invocation::Version`, `VERSION_LINE` (`concat!("oxherd ", env!("CARGO_PKG_VERSION"), "\n")`), the new `USAGE` line, and the module doc in `src/control/args.rs` (`data-model.md` `Invocation.Version`; contracts/cli-version.md §1 and §2)
- [X] T006 Handle `Invocation::Version` in `src/main.rs`: write `VERSION_LINE` to stdout and exit 0; a failed write exits 1 with nothing else printed; no disk or environment access (contracts/cli-version.md §1)
- [X] T007 [P] Update `specs/021-control-read-verbs/contracts/cli.md`: §1 row, the "anything else" list, §3 usage text, plus a note that 025 C-17 superseded the `--version` shape
- [X] T008 Create `tests/release_scripts.rs` with failing `version.sh` tests in `TempDir` fixtures: reads the `[package]` version, ignores a dependency `version =`, and an empty, missing, or unreadable value exits 1 with the three-line `error:` / `unchanged:` / `next:` message (`data-model.md` `Package version.version`; contracts/release-scripts.md §1)
- [X] T009 Implement `scripts/release/version.sh [CARGO_TOML]` in POSIX sh with `set -eu` and `awk` (`data-model.md` `Package version.version`; contracts/release-scripts.md §0 and §1; research RB-03)

**Checkpoint**: `--version` works and `version.sh` passes its tests. Stories can start.

---

## Phase 3: User Story 1 - Pushing a version tag publishes a complete release (Priority: P1) 🎯 MVP

**Goal**: A `v*` tag runs the gates and four builds, then creates a release with eight files and generated notes. Publishing is all-or-nothing and a re-run is safe.

**Independent Test**: `cargo test --test release_workflow` (text-based structure check on the workflow, with mutation cases). At run time the workflow calls scripts from US2 (`package.sh`, `check-binary.sh`) and US3 (`version-guard.sh`); the structure test does not need them.

### Tests for User Story 1 ⚠️ (write first, must fail)

- [X] T010 [US1] Create `tests/release_workflow.rs` helpers: comment-line stripping, splitter for top-level sections, job blocks and steps per contracts/release-workflow.md §6, the rule type `fn(&str) -> Result<(), String>`, and a `mutate(text, from, to)` helper
- [X] T011 [US1] Add rules W-1, W-3 (reads `ci.yml`: `workflow_call` present, jobs unchanged), W-4, W-5, W-6, W-7, W-8 (trigger, jobs, `needs`, `if`, permissions, concurrency, guard output) in `tests/release_workflow.rs`
- [X] T012 [US1] Add rules W-9, W-11, W-12 (guard installs no toolchain; four-entry matrix with `fail-fast: false`; `--locked --target`; check-binary before package before upload-artifact; `mise-action` in build) in `tests/release_workflow.rs`
- [X] T013 [US1] Add rules W-13, W-14, W-15 (publish holds `--generate-notes`, `--draft`, `--verify-tag`, `--prerelease`, `--clobber`, `--draft=false` and not `--notes`; no `git tag` or `git push`; every `uses:` is local or pinned) in `tests/release_workflow.rs`
- [X] T014 [US1] Add mutation cases in `tests/release_workflow.rs`: each rule W-1 to W-15 must pass on the real file and fail on a broken copy (SC-008)

### Implementation for User Story 1

- [X] T015 [P] [US1] Add the `workflow_call:` trigger to `.github/workflows/ci.yml` and change nothing else (W-3)
- [X] T016 [US1] Create `.github/workflows/release.yml` with `on.push.tags: ['v*']`, `permissions: contents: read`, the concurrency block (W-5), and the `guard` job (checkout, `id: version` step using `scripts/release/version.sh`, `outputs.version`; the compare step comes in T027) (`data-model.md` `Run.concurrency group`)
- [X] T017 [US1] Add the `gates` job (`uses: ./.github/workflows/ci.yml`, `needs: guard`) and the `build` job (four-entry matrix, `jdx/mise-action@v2`, `rustup target add --toolchain`, Rosetta step, `cargo build --release --locked --target`, `check-binary.sh`, `package.sh`, `actions/upload-artifact@v4` named `oxherd-<triple>`) in `.github/workflows/release.yml` (`data-model.md` `Target.triple` and `Target.runner`)
- [X] T018 [US1] Add the `publish` job in `.github/workflows/release.yml`: `needs: [guard, gates, build]`, `if` push on `refs/tags/v`, `contents: write`, `download-artifact` with `merge-multiple`, check for eight files and `sha256sum --check`, `gh release view || gh release create --draft --verify-tag --generate-notes --title`, `--prerelease` when `$VERSION` contains `-`, `gh release upload --clobber`, `gh release edit --draft=false` (`data-model.md` `GitHub release.title`)

**Checkpoint**: `cargo test --test release_workflow` passes. The workflow structure is complete for tag runs.

---

## Phase 4: User Story 2 - A user installs oxherd from a download (Priority: P1)

**Goal**: Each archive has the right name and members, its checksum verifies, and the unpacked binary prints `oxherd <version>`.

**Independent Test**: `cargo test --test release_scripts` (package, checksum, and check-binary against the built `oxherd` in a `TempDir`).

### Tests for User Story 2 ⚠️ (write first, must fail)

- [X] T019 [US2] Add failing `checksum.sh` and `package.sh` tests to `tests/release_scripts.rs`: archive name `oxherd-<version>-x86_64-unknown-linux-gnu.tar.gz` (`data-model.md` `Release archive.name`); `tar -tzf` lists exactly `oxherd README.md QUICKSTART.md` in that order with no `./` prefix and no `._*` entry (`data-model.md` `Release archive.members`); `oxherd` mode has `0o111`; checksum file is one line `<64 lowercase hex>␠␠<name>\n` equal to the `sha2` digest of the archive (`data-model.md` `Checksum file.content`); `sha256sum -c` or `shasum -a 256 -c` reports OK; unpacked binary prints `oxherd <version>`; missing input exits 1 and leaves nothing for that archive in OUTDIR; missing arguments exit 2; no residue outside the `TempDir`
- [X] T020 [US2] Add failing `check-binary.sh` tests to `tests/release_scripts.rs`: passes on the real binary; fails with the three-line error on wrong text, extra output, non-zero exit, and a missing binary (contracts/release-scripts.md §5)

### Implementation for User Story 2

- [X] T021 [P] [US2] Implement `scripts/release/checksum.sh ARCHIVE`: `sha256sum`, or `shasum -a 256` when missing, run in the archive directory on the base name, writing `ARCHIVE.sha256` (`data-model.md` `Checksum file.name` and `Checksum file.content`; contracts/release-scripts.md §3)
- [X] T022 [US2] Implement `scripts/release/package.sh BINARY VERSION TRIPLE OUTDIR`: `mktemp -d` stage with a cleanup trap, `chmod 0755`, `COPYFILE_DISABLE=1 tar -czf … -C <stage> oxherd README.md QUICKSTART.md`, then `checksum.sh`, printing both paths (`data-model.md` `Release archive.name` and `Release archive.members`; contracts/release-scripts.md §4; depends on T021)
- [X] T023 [P] [US2] Implement `scripts/release/check-binary.sh BINARY VERSION`: run `"$BINARY" --version` with stdin from `/dev/null`; pass only on exit 0 and stdout exactly `oxherd <VERSION>` plus one LF (contracts/release-scripts.md §5)

**Checkpoint**: `cargo test --test release_scripts` passes for version, checksum, package, and check-binary.

---

## Phase 5: User Story 3 - A wrong tag fails fast (Priority: P2)

**Goal**: A tag that differs from the package version fails the run at its first step, before any build.

**Independent Test**: guard cases in `cargo test --test release_scripts` and guard rules in `cargo test --test release_workflow`.

### Tests for User Story 3 ⚠️ (write first, must fail)

- [X] T024 [US3] Add failing `version-guard.sh` tests to `tests/release_scripts.rs`: `v<version>` passes (fixture and the real `Cargo.toml`); `v0.2.0`, `v0.1`, `vv0.1.0`, `v`, and `0.1.0` fail; stderr names the tag and the package version; an unreadable `Cargo.toml` fails (`data-model.md` `Release tag.name`; contracts/release-scripts.md §2)
- [X] T025 [US3] Add rule W-10 and a rule that the tag trigger glob is exactly `v*`, with mutation cases, in `tests/release_workflow.rs`

### Implementation for User Story 3

- [X] T026 [US3] Implement `scripts/release/version-guard.sh TAG [CARGO_TOML]`: remove exactly one leading `v`, compare by exact string equality, messages per contract (`data-model.md` `Release tag.name`; contracts/release-scripts.md §2)
- [X] T027 [US3] Add the guard compare step with `if: github.event_name == 'push'` running `sh scripts/release/version-guard.sh "$GITHUB_REF_NAME"` to the `guard` job in `.github/workflows/release.yml` (depends on T016)

**Checkpoint**: A wrong tag fails the guard in tests; the workflow runs the guard first on tag pushes only.

---

## Phase 6: User Story 4 - A dry run shows what a release would contain (Priority: P2)

**Goal**: A manual start builds and packages all four targets and keeps the eight files as workflow artifacts. It publishes nothing and creates no tag.

**Independent Test**: dry-run rules in `cargo test --test release_workflow`.

- [X] T028 [US4] Add rules and mutation cases to `tests/release_workflow.rs`: W-2 (`workflow_dispatch` present with no inputs); `publish` `if` excludes non-push events; `gh release` appears only in `publish`; `build` uploads artifacts with `if-no-files-found: error`; the concurrency group falls back to `github.run_id`
- [X] T029 [US4] Add the `workflow_dispatch:` trigger to `.github/workflows/release.yml` (depends on T016)

**Checkpoint**: Structure rules show a manual start runs gates and builds, keeps artifacts, and skips publishing.

---

## Phase 7: User Story 5 - The docs show both ways to install (Priority: P3)

**Goal**: `README.md` and `QUICKSTART.md` describe the download install next to `cargo install`.

**Independent Test**: `cargo test --test release_docs`.

- [X] T030 [US5] Create `tests/release_docs.rs`: assert strings D-1 to D-14 (contracts/install-docs.md §2) in both `README.md` and `QUICKSTART.md`, and assert the matcher fails on a text with one string removed
- [X] T031 [P] [US5] Edit `README.md` section `## Install`: add the download path (release link, archive pattern, table of four triples, both checksum commands, `tar -xzf`, `install -m 0755 oxherd ~/.local/bin/`, glibc note, `Windows is not supported`), keep `cargo install --path . --locked`
- [X] T032 [P] [US5] Edit `QUICKSTART.md` step 2 (rename to `## 2. Install`): same download content, Rust row says "source install only", tmux and git stay listed as required

**Checkpoint**: `cargo test --test release_docs` passes.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [X] T033 Confirm `tests/architecture.rs` stays green: `Cargo.toml` and `Cargo.lock` unchanged, no `Command::new` and no `cfg(target_os)` added under `src/`
- [X] T034 Run the host dry run of quickstart.md §3 (`version.sh`, guard match and mismatch, `check-binary.sh`, `package.sh`, `sha256sum --check`, `tar -tzf`) and remove its temporary directory
- [X] T035 Run all gates (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --no-fail-fast`, `cargo build --release`) and the residue check: `git status --porcelain` shows no `*.tar.gz` or `*.sha256` files

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (1)** → **Foundational (2)** → **User Stories (3 to 7)** → **Polish (8)**.
- US1 tests (T010 to T014) come before T015 to T018.
- Scripts of US2 (T021 to T023) and US3 (T026) must exist before a real run of `release.yml`, but not for its structure tests.
- T027 and T029 depend on T016 (the file exists).
- Shared files, so sequential within each file:
  - `tests/release_scripts.rs`: T008, T019, T020, T024.
  - `tests/release_workflow.rs`: T010 to T014, T025, T028.
  - `.github/workflows/release.yml`: T016, T017, T018, T027, T029.

### User Story Dependencies

- **US1 (P1)**: after Foundational.
- **US2 (P1)**: after Foundational; independent of US1.
- **US3 (P2)**: after Foundational; T027 needs T016 from US1.
- **US4 (P2)**: needs T016 from US1.
- **US5 (P3)**: after Foundational; independent.

### Parallel Opportunities

- Foundational: T002, T003, T004 together (different files); T007 with T008.
- US1: T015 (`ci.yml`) with T010 to T014 (tests).
- US2: T021 with T023.
- US5: T031 with T032.
- After Foundational, US2, US3 script work, and US5 can proceed alongside US1 (distinct files).

### Parallel Example: Foundational

```text
Task: "Write failing unit tests in src/control/args.rs"            (T002)
Task: "Add failing version test in tests/launch_cli.rs"            (T003)
Task: "Update invalid-form test in tests/control_cli.rs"           (T004)
```

---

## Implementation Strategy

### MVP First (US1 + US2)

1. Phase 1 and Phase 2.
2. Phase 3 (US1) and Phase 4 (US2).
3. **Stop and validate**: `cargo test --test release_workflow --test release_scripts`.

### Incremental Delivery

1. Add US3 (guard), validate with its tests.
2. Add US4 (dry run), validate with its structure rules.
3. Add US5 (docs), validate with `release_docs`.
4. Polish and run all gates.

---

## Out of autonomous scope (not tasks)

First real tag push and real upload to a GitHub release; running the arm64 Linux and both macOS binaries (done by `check-binary.sh` on CI runners); confirming a re-run finds a draft release; runner availability and Rosetta install; release signing, musl build, install script, Homebrew tap.

## Notes

- Tests write only into `TempDir`s and leave no files in the repository.
- No new crate; `tests/architecture.rs` dependency list stays as is.
- Commit after each task or logical group.
