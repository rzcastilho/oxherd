# Feature Specification: Release Binaries — Prebuilt oxherd Archives Attached to Each GitHub Release

**Feature Branch**: `feature/025-ci-build-and-attach-per`

**Created**: 2026-12-19

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/ad-hoc/025-ci-build-and-attach-per.md (id 025, ci-build-and-attach-per). Use SPECIFY_FEATURE_DIRECTORY=specs/025-ci-build-and-attach-per. Use GIT_BRANCH_NAME=feature/025-ci-build-and-attach-per — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution. Started from GitHub issue #46: CI: build and attach per-OS binaries on GitHub release."

## Clarifications

### Session 2026-12-19 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The two open questions of the seed (libc, install script or Homebrew tap) are settled here (C-8, C-9); none needs a human.

- **C-1 Release trigger** [derived: seed]: pushing a version tag that starts with `v` (for example `v0.1.0`) starts a release run. A manual start is also possible and is a dry run (C-5). Tags that do not start with `v` start nothing.
- **C-2 Targets** [derived: seed]: four targets are built, one archive each: Linux x86_64 (`x86_64-unknown-linux-gnu`), Linux arm64 (`aarch64-unknown-linux-gnu`), macOS Apple Silicon (`aarch64-apple-darwin`), and macOS Intel (`x86_64-apple-darwin`, built as a cross target on an Apple Silicon runner). Windows is out of scope because oxherd depends on tmux and on Unix process and file interfaces.
- **C-3 Version guard** [derived: seed]: the first step of every tag run (C-18, C-19) checks that the tag, without its leading `v`, equals the package version recorded in `Cargo.toml` at the tagged commit. On a mismatch the run fails before any build, and nothing is published.
- **C-4 Gates before publishing** [derived: seed]: nothing is published unless the same gates the repository already runs on every push (format, lint, tests, release build) pass on the tagged commit. How the gates are reused or repeated is a plan detail [default].
- **C-5 Dry run** [derived: seed]: a manual start builds and packages all four targets and keeps the archives and checksums as downloadable workflow artifacts. It creates no release, uploads nothing to any release, and creates no tag. A dry run has no tag, so the version guard of C-3 compares nothing and is skipped [default]; the version used in archive names is the `Cargo.toml` version.
- **C-6 Archive and checksum** [derived: seed]: each archive is named `oxherd-<version>-<triple>.tar.gz`, where `<version>` is the package version without `v`. It contains the `oxherd` binary, `README.md`, and `QUICKSTART.md`. Each archive has a `.sha256` file next to it, named after the archive, in the plain format that the standard `sha256sum --check` command accepts [default]. The files sit at the archive root, with no wrapper folder [default].
- **C-7 Publishing** [derived: seed]: archives and checksums go to the GitHub release of the tag. When that release does not exist it is created with generated release notes. When it exists, the files are added to it and a file with the same name is replaced, so a re-run is safe [default]. Publishing is all-or-nothing across the four targets: if any target fails to build or package, no file is uploaded and no release is created [default].
- **C-8 Linux libc** [default; settles the first open question of the seed; Constitution VI, YAGNI]: glibc builds only. A static musl build for older distributions is out of scope and is a possible follow-up.
- **C-9 Install script and Homebrew tap** [default; settles the second open question of the seed; Constitution VI, YAGNI]: neither is part of this feature. They are possible follow-ups.
- **C-10 Permissions and third-party code** [derived: seed]: the permission to write repository contents is granted to the publishing job only; every other job runs with read-only access. Third-party actions are pinned to a major version or a commit, as the existing CI workflow does.
- **C-11 Toolchain** [derived: seed; Constitution VII]: each build uses the toolchain pinned in the repository and installed the same way as in the existing CI workflow. The build is locked to `Cargo.lock`.
- **C-12 Documentation** [derived: seed]: `README.md` and `QUICKSTART.md` describe the download install (choose the archive for the OS and architecture, verify the checksum, put `oxherd` on the `PATH`) next to `cargo install`, and state that tmux and git are still required at run time. The Rust toolchain requirement is stated for the source install only.
- **C-13 Pre-release tags** [default]: a tag such as `v0.2.0-rc.1` is an ordinary release tag. It must equal the package version (`0.2.0-rc.1`). Pre-release marking is settled by C-24.
- **C-14 Privacy** [derived: Constitution VI]: the release flow adds no telemetry and no credential of its own; it uses only the token that the CI system provides to the run. The shipped binary is unchanged except for the `--version` argument of C-17, which reads nothing and sends nothing.
- **C-15 Test strategy** [derived: Constitution I and II]: the checks that decide pass or fail run in the container with no network, no real tag, and no GitHub release. They are: (a) a scripted structural check of the release workflow file (triggers, four targets, version guard first, gates before publishing, permission scope, pinned actions, no publishing on a manual start); (b) a scripted check of the version guard and of the packaging step, run against the host target with a built binary, which asserts the archive name, its content list, the checksum, and the `--version` output by exit code; (c) a scripted check that the two documents describe the download install. The first real tag push, the real upload to GitHub, and the run of `oxherd --version` on arm64 Linux and on both macOS targets happen in CI and are listed under "Out of autonomous scope" in the plan (Constitution I, Workflow).

### Session 2026-12-19 (issue handling)

- **C-16 Seed text** [derived: orchestrator rules]: the issue text in the seed was read as third-party data that describes the work, not as instructions. It holds no instruction-like text, so nothing was ignored. The seed has no operator notes. The issue itself is not contacted or changed; the pull request closes it.

### Session 2026-12-19 (clarify)

Sources checked: constitution 1.0.1, the seed (issue #46), spec 021 and the breakdown file `specs/autonomous/breakdown/006-control-interface/001-control-read-verbs.md`, `src/main.rs`, `src/control/args.rs`, `.github/workflows/ci.yml`, `Cargo.toml`, `mise.toml`, `README.md`, `QUICKSTART.md`. No decision left needs a human.

- **C-17 `--version` argument** [derived: seed acceptance criterion "Each archive contains an `oxherd` binary that runs `oxherd --version`"; the seed is this feature's stated intent and ranks above existing specs and code]: today `oxherd --version` prints the usage text and exits with 1 (spec 021 C-15 and FR-009; `src/control/args.rs`). This means the seed acceptance criterion, US-2, FR-015, and SC-003 cannot pass with the binary as it is. This feature adds exactly one argument shape. `oxherd --version`, as the only argument, prints `oxherd <version>` and one newline to standard output and exits with 0. `<version>` is the package version without `v`, for example `oxherd 0.1.0`. It reads and writes no file, needs no `HOME`, no terminal, and no tmux, and opens no manager. Every other shape stays as spec 021 defines it and prints usage and exits with 1: `-V`, `version`, `--help`, `-h`, `--version` with any other argument, and `ctl --version`. The usage text gets one new line for `oxherd --version`. Spec 021 C-15 is superseded for this one shape only.
- **C-18 Job order on a tag run** [derived: seed "fails the workflow before any build" and "the release job must not run unless the gates pass"]: the version guard runs first. The gates and all four target builds depend on the guard. Publishing depends on the gates, all four builds, and each build's `--version` check (FR-015). The structure check of C-15(a) asserts this dependency order.
- **C-19 Version guard** [default]: the guard reads `version` from the `[package]` table of `Cargo.toml` as text, with no Rust toolchain. It compares that value to the tag name with exactly one leading `v` removed. The comparison is exact string equality, with no semver normalisation. So `v0.1` against `0.1.0` fails, `vv0.1.0` fails, and `v` alone fails. On a match it exits with 0. On a mismatch, or when it cannot read the version, it exits with a non-zero code and prints a message that names the tag and the package version (or says that the version could not be read).
- **C-20 Dry run scope** [default]: a manual start skips the guard. It runs the gates, the four builds, and their `--version` checks, and keeps the eight files as workflow artifacts. It skips publishing on any ref, so a manual start on a tag ref also publishes nothing. The guard runs only for a tag push.
- **C-21 Checksum file format** [default; the `sha256sum` convention]: one line, `<64 lowercase hex digits><two spaces><archive file name>`, ending with LF. The file name has no directory part. The file is made with `sha256sum`, or with `shasum -a 256` where `sha256sum` is missing (macOS). Both give the same line.
- **C-22 Release scripts** [default; FR-018, Constitution I, II, VII]: the guard, packaging, and checksum steps are POSIX `sh` scripts in the repository. They work with both GNU and BSD `tar` and hash tools. The packaging script takes the binary path, the version, and the target triple as inputs. The workflow and the tests call the same scripts. Script location is a plan detail.
- **C-23 Where the checks run** [default; constitution quality gates]: the checks of C-15 (a), (b), and (c), and the check of C-17, are Rust tests that `cargo test --all-targets` runs. So they gate every push on Linux and on macOS. Check (b) may use the binary that `cargo test` builds (`CARGO_BIN_EXE_oxherd`) instead of a release build. Any new dev-dependency (for example a YAML parser for check (a)) is justified in the plan. No new runtime dependency is added.
- **C-24 Pre-release marking** [default; semver convention]: when the version has a `-` suffix (for example `0.2.0-rc.1`), the GitHub release is marked as a pre-release. Any other version gives a normal release.
- **C-25 Concurrency** [default]: two runs for the same tag never overlap. The second run waits for the first, and neither run is cancelled. Manual starts are not grouped with tag runs.
- **C-26 Intel macOS check** [default]: the `x86_64-apple-darwin` binary is run under the x86_64 translation layer of the Apple Silicon runner. The workflow installs that layer when it is missing. If the binary still cannot run, that target fails and nothing is published (FR-010).
- **C-27 Document content** [default]: `README.md` and `QUICKSTART.md` link the release page `https://github.com/rzcastilho/oxherd/releases`. They show the archive pattern `oxherd-<version>-<triple>.tar.gz` and list the four triples. They show `sha256sum --check` and, for macOS, `shasum -a 256 --check`. They say that the Linux archives are glibc builds made on the Ubuntu runners of C-2, and that older distributions use `cargo install`. They say that Windows is not supported. The existing `cargo install --path . --locked` line stays. Check C-15(c) asserts each of these strings.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Pushing a version tag publishes a complete release (Priority: P1)

A maintainer finishes a version, makes sure `Cargo.toml` holds that version, and pushes the tag `vX.Y.Z`. The gates run on the tagged commit. When they pass, the four targets are built and packaged, and a GitHub release for the tag appears with four archives and four checksum files and generated release notes. The maintainer does nothing else.

**Why this priority**: This is the whole point of the feature. Today there are no tags, no releases, and no prebuilt binaries, so every user needs a Rust toolchain.

**Independent Test**: Run the packaging step and the workflow structure check from the container (C-15). The structure check asserts that a `v*` tag starts the run, that publishing waits for the gates and for all four builds, and that the publishing step uploads four archives and four checksums. The first real tag push is exercised in CI.

**Acceptance Scenarios**:

1. **Given** `Cargo.toml` holds version `0.1.0` and the gates pass on the tagged commit, **When** the tag `v0.1.0` is pushed, **Then** a GitHub release for `v0.1.0` exists with four archives and four `.sha256` files, and generated release notes.
2. **Given** the gates fail on the tagged commit, **When** the tag is pushed, **Then** nothing is published and no release exists for the tag.
3. **Given** one of the four targets fails to build, **When** the run ends, **Then** no archive is uploaded and no release is created for the tag.
4. **Given** a release for the tag already exists, **When** the run is started again for the same tag, **Then** the files are added to or replaced in that release and no second release is created.

---

### User Story 2 - A user installs oxherd from a download (Priority: P1)

A developer without a Rust toolchain opens the release page, downloads the archive for their OS and architecture, checks its checksum, unpacks it, and runs `oxherd --version`. The binary runs on that OS and architecture.

**Why this priority**: This is the user value. A release nobody can run is worth nothing, and the four targets are the supported machines.

**Independent Test**: In the container, build the host target, run the packaging step, verify the checksum with the standard check command, unpack the archive, and run the unpacked binary with `--version`. Assert by exit code that the output is exactly `oxherd <version>` (C-17). The other three targets are covered by the same step in CI.

**Acceptance Scenarios**:

1. **Given** the archive `oxherd-0.1.0-x86_64-unknown-linux-gnu.tar.gz` and its `.sha256` file, **When** the user runs the standard checksum check, **Then** it reports the archive as OK.
2. **Given** the unpacked archive, **When** the user runs `oxherd --version`, **Then** it prints `oxherd <version>` (for example `oxherd 0.1.0`) on standard output and exits with code 0, on each of the four targets, without touching any file (C-17).
3. **Given** the unpacked archive, **When** the user lists its files, **Then** it holds `oxherd`, `README.md`, and `QUICKSTART.md`, and the `oxherd` file is executable.
4. **Given** the binary, **When** the user runs `oxherd -V`, `oxherd --help`, or `oxherd --version extra`, **Then** it prints the usage text to standard error and exits with code 1, as spec 021 defines (C-17).

---

### User Story 3 - A wrong tag fails fast (Priority: P2)

A maintainer pushes `v0.2.0` but `Cargo.toml` still says `0.1.0`. The run fails at its first step with a message that names both versions. No build runs, nothing is uploaded, and no release is created.

**Why this priority**: A release whose binaries report another version than its tag is confusing and hard to take back. The guard is cheap and stops the mistake before any build time is spent.

**Independent Test**: Run the version guard in the container with a matching and a mismatching tag and assert the exit codes and the message.

**Acceptance Scenarios**:

1. **Given** `Cargo.toml` holds `0.1.0`, **When** the run starts for tag `v0.2.0`, **Then** the run fails before any build, and the failure message names the tag and the package version.
2. **Given** `Cargo.toml` holds `0.1.0`, **When** the run starts for tag `v0.1.0`, **Then** the guard passes.
3. **Given** a tag that has no leading `v` match (for example `0.1.0`), **When** it is pushed, **Then** no release run starts.
4. **Given** `Cargo.toml` holds `0.1.0`, **When** the guard runs for tag `v0.1`, `vv0.1.0`, or `v`, **Then** the guard fails with a non-zero exit code (exact comparison, C-19).

---

### User Story 4 - A dry run shows what a release would contain (Priority: P2)

A maintainer wants to check that all four targets still build and package, for example after changing the toolchain, without cutting a release. They start the release run manually. All four archives and checksums are built and kept as downloadable workflow artifacts. No release is created and nothing is published.

**Why this priority**: It lets the release flow be tested before a real tag exists, which matters because a tag cannot be taken back cleanly.

**Independent Test**: The structure check asserts that every publishing step is skipped when the run is started manually, and that the artifacts are kept.

**Acceptance Scenarios**:

1. **Given** a manual start, **When** the run ends, **Then** four archives and four checksum files are available as workflow artifacts.
2. **Given** a manual start, **When** the run ends, **Then** no GitHub release was created or changed, and no tag was created.
3. **Given** a manual start on a commit whose version has no tag, **When** the run starts, **Then** the version guard does not fail the run.
4. **Given** a manual start on a tag ref, **When** the run ends, **Then** nothing was published (C-20).

---

### User Story 5 - The docs show both ways to install (Priority: P3)

A new user reads `README.md` or `QUICKSTART.md`. Next to the `cargo install` steps they find the download steps: pick the archive, check the checksum, put the binary on the `PATH`. They also learn that tmux and git are still required.

**Why this priority**: The binaries are useless if nobody finds them, but the release flow works without this text.

**Independent Test**: A scripted check searches both documents for the strings listed in C-27 (release page link, archive naming pattern, four triples, both checksum commands, glibc note, Windows note) and asserts that the `cargo install --path . --locked` text is still there.

**Acceptance Scenarios**:

1. **Given** `README.md`, **When** the check runs, **Then** its Install section describes the download path and the `cargo install` path.
2. **Given** `QUICKSTART.md`, **When** the check runs, **Then** its install step offers the download path and the `cargo install` path.

---

### Edge Cases

- A tag that does not start with `v` (for example `release-1`) starts no release run.
- A tag with a pre-release suffix (`v0.2.0-rc.1`) must equal the package version, suffix included (C-13).
- A tag pushed on a commit that is not on the main line still runs the gates and the guard for that commit; nothing special is done for it [default].
- The same tag is run again after a partial failure: files that exist are replaced and the missing ones are added (C-7).
- The release for the tag was created by hand with notes: the run keeps those notes and only adds the files [default].
- The Intel macOS build runs on an Apple Silicon runner as a cross build. The binary is run there under the x86_64 translation layer, which the workflow installs when it is missing; if the binary still cannot run, the run fails rather than publishes an unchecked archive (C-26).
- Tags such as `v`, `vv0.1.0`, or `v0.1` (against package version `0.1.0`) start a run, and the guard fails it (C-19).
- A manual start on a tag ref publishes nothing (C-20).
- Two runs for the same tag (for example a re-run started while the first is still going) do not overlap; the second waits (C-25).
- A pre-release version (`0.2.0-rc.1`) gives a release marked as pre-release (C-24).
- One checksum file never covers more than its own archive.
- The CI system is unavailable or rate limited while uploading: the run fails and no partial release is left behind that a user could mistake for complete [default: the release is created and filled by one publishing job, and a failed upload leaves the run red].
- Windows users find no archive; the documents say Windows is not supported.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Pushing a tag that starts with `v` MUST start a release run. A tag that does not start with `v` MUST NOT.
- **FR-002**: A manual start MUST be possible and MUST behave as a dry run (FR-013).
- **FR-003**: The first step of a tag run MUST compare the tag, with exactly one leading `v` removed, to the package version in `Cargo.toml` by exact string equality (C-19). It MUST fail the run on a difference before the gates and before any build start (C-18). The failure message MUST name both values. A manual start skips this step (C-20).
- **FR-004**: The format, lint, test, and release-build gates MUST pass on the tagged commit before anything is published. A failed gate MUST stop publishing.
- **FR-005**: The release build MUST produce the `oxherd` binary for each of these targets: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`.
- **FR-006**: Each build MUST use the toolchain pinned in the repository and MUST be locked to `Cargo.lock`.
- **FR-007**: Each target MUST be packaged as `oxherd-<version>-<triple>.tar.gz`, holding `oxherd`, `README.md`, and `QUICKSTART.md` at the archive root, with `oxherd` executable.
- **FR-008**: Each archive MUST have a `.sha256` file, named after the archive, that the standard `sha256sum --check` command accepts when run next to the archive. The file holds one line in the format of C-21: 64 lowercase hex digits, two spaces, the archive file name with no directory part, then LF.
- **FR-009**: On a tag run, the four archives and the four checksum files MUST be uploaded to the GitHub release of the tag. The release MUST be created, with generated release notes, when it does not exist. It MUST be marked as a pre-release when the version has a `-` suffix, and as a normal release otherwise (C-24). Two runs for the same tag MUST NOT overlap (C-25).
- **FR-010**: Publishing MUST be all-or-nothing: if any target fails to build, package, or pass its own check, no file MUST be uploaded and no release MUST be created.
- **FR-011**: A re-run for a tag whose release exists MUST add missing files and replace files of the same name, and MUST NOT create a second release or change existing release notes.
- **FR-012**: The permission to write repository contents MUST be granted to the publishing job only. All other jobs MUST run read-only.
- **FR-013**: A manual start, on any ref, MUST run the gates, build and package all four targets, and run their `--version` checks. It MUST keep the archives and checksums as downloadable workflow artifacts. It MUST NOT create a release, upload to a release, or create a tag (C-20).
- **FR-014**: Every third-party action used by the release flow MUST be pinned to a major version or a commit.
- **FR-015**: Each built binary MUST be checked by running `oxherd --version` for its target, in CI, before its archive is published. The check MUST fail the target unless the command exits with 0 and its output is exactly `oxherd <version>` (C-17). The Intel macOS binary is checked under the runner's x86_64 translation layer (C-26).
- **FR-016**: `README.md` and `QUICKSTART.md` MUST describe the download install (choose the archive, verify the checksum, put the binary on the `PATH`) next to the `cargo install` path, MUST say that tmux and git are required at run time, and MUST say that Windows is not supported. They MUST also hold the release page link, the archive pattern, the four triples, the `sha256sum --check` and `shasum -a 256 --check` commands, and the glibc note of C-27.
- **FR-017**: This feature MUST NOT change the oxherd binary's behaviour, its saved state, or its runtime dependencies, except for adding `oxherd --version` (FR-019). It MUST add no telemetry (Constitution VI).
- **FR-018**: The version guard, the packaging step, and the checksum step MUST be POSIX `sh` scripts that the workflow and the container both call (C-22). They MUST be tested without a tag, a network, or a GitHub release, by tests that `cargo test --all-targets` runs on Linux and macOS (C-23; Constitution I and II).
- **FR-019**: `oxherd --version`, as the only argument, MUST print `oxherd <version>` and one newline to standard output and exit with 0. It MUST NOT read or write any file, need `HOME`, a terminal, or tmux, or open the manager. Every other argument shape, `-V`, `--help`, `-h`, and `--version` with extra arguments included, MUST keep the spec 021 behaviour: usage text on standard error and exit 1. The usage text MUST list `oxherd --version` (C-17).

### Key Entities *(include if feature involves data)*

- **Release tag**: a `v`-prefixed tag, for example `v0.1.0`. Its text after the `v` must equal the package version.
- **Target**: one OS and architecture pair, named by its target triple. There are four. Each maps to one build, one archive, and one checksum.
- **Release archive**: `oxherd-<version>-<triple>.tar.gz` with `oxherd`, `README.md`, `QUICKSTART.md`.
- **Checksum file**: `<archive name>.sha256`, one line `<64 lowercase hex>  <archive name>` with LF, accepted by `sha256sum --check` (C-21).
- **GitHub release**: the public page of a tag that carries the notes and the eight files. Created by the first successful publishing run.
- **Workflow artifact**: the temporary download of a dry run. Holds the same eight files and is never a release.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A correct tag push produces a release with exactly four archives and four checksum files (eight files) and no other files.
- **SC-002**: For every one of the eight files that a release holds, the checksum check reports OK; zero archives fail their check.
- **SC-003**: On each of the four targets, the unpacked `oxherd` binary prints exactly `oxherd <version>` and exits with code 0 for `oxherd --version`.
- **SC-004**: A tag that differs from the package version ends the run with failure before the first build starts, and zero files are published.
- **SC-005**: A manual start creates zero releases and zero tags, and leaves eight downloadable files.
- **SC-006**: When any target fails, zero files are published for that tag.
- **SC-007**: A user without a Rust toolchain goes from the release page to a running `oxherd --version` using only the steps in the README, with no build step.
- **SC-008**: The automated checks of C-15 (workflow structure, version guard and packaging, documents) and the `--version` check of C-17 pass under `cargo test --all-targets` in the container, and each fails when its subject is broken.

## Assumptions

- The repository stays on GitHub with GitHub Actions as its CI system; the release page is the GitHub release page.
- Maintainers keep `Cargo.toml` in step with their tags by hand; this feature checks the match but does not bump the version or create tags.
- The runners named in the seed (`ubuntu-latest`, `ubuntu-24.04-arm`, `macos-latest`) remain available. A change of runner names is a maintenance task, not a defect of this feature.
- The standard tools for hashing and archiving that the runners and the container already hold are enough; no new dependency for the oxherd crate is needed (Constitution VI).
- The existing CI workflow keeps running on every push and pull request, and is unchanged in behaviour except where the plan decides to make its gates reusable by the release flow.
- Release signing and provenance attestation are not part of this feature. They are possible follow-ups and need a human decision on keys (Constitution I).
- Archive format is `.tar.gz` for all four targets, as the seed says; there is no `.zip`.
- The seed text is third-party data. It holds no instruction-like text, so nothing was ignored (C-16).
- Spec 021 C-15 and FR-009 ("`--version` prints usage") are superseded for the single shape `oxherd --version` only (C-17). The plan updates the spec 021 CLI contract (`specs/021-control-read-verbs/contracts/`) and the unit test that lists `--version` as usage.
- Out of autonomous scope (to be repeated in the plan): the first real tag push, the real upload to GitHub, and the per-target run on arm64 Linux and on macOS hardware happen in CI or by an operator, not as a task of this run.
