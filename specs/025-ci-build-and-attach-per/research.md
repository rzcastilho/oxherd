# Research: Release Binaries (025)

Phase 0 of [plan.md](./plan.md). Each decision names what was chosen, why, and what was rejected.
The spec's clarifications (C-1 to C-27) are binding; this file settles what they leave to the plan.
Every item of the Technical Context is resolved; no open question remains.

Sources read: `spec.md`, constitution 1.0.1, `.github/workflows/ci.yml`, `Cargo.toml`, `mise.toml`,
`.autonomous.toml`, `src/main.rs`, `src/control/args.rs`, `tests/architecture.rs`,
`tests/control_cli.rs`, `tests/launch_cli.rs`, `README.md`, `QUICKSTART.md`,
`specs/021-control-read-verbs/contracts/cli.md`.

## RB-01 Reusing the gates on the tagged commit (C-4, FR-004)

- **Decision**: `ci.yml` gains a `workflow_call:` trigger and nothing else. The release workflow
  calls it as a job (`gates: uses: ./.github/workflows/ci.yml`, `needs: guard`). The same
  `ubuntu-latest` + `macos-latest` matrix runs `cargo fmt --check`, clippy with `-D warnings`,
  `cargo test --all-targets --no-fail-fast`, and `cargo build --release` on the tagged commit.
- **Rationale**: one source of truth for the gates. A change to the gates applies to pushes and to
  releases at once. A local reusable workflow needs no pin (it is the same commit).
- **Alternatives considered**: copying the gate steps into `release.yml` (two lists drift apart);
  relying on the `ci.yml` run that the tag push also starts (a workflow cannot `needs:` a job of
  another workflow, so publishing could not wait for it).
- **Note**: a tag push still starts `ci.yml` on its own as well (its `push:` trigger has no filter).
  This duplicates the gates once per release. It is accepted: it changes nothing in behaviour and
  filtering tags out of `ci.yml` would change its behaviour for no gain.

## RB-02 Job graph and dry-run handling (C-18, C-20)

- **Decision**: four jobs. `guard` always runs. Its version-compare step has
  `if: github.event_name == 'push'`. `gates` and `build` have `needs: guard`. `publish` has
  `needs: [guard, gates, build]` and
  `if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')`.
- **Rationale**: because `guard` always succeeds or fails (never "skipped"), downstream `needs:` work
  with the default success condition. A skipped job would propagate "skipped" to every dependent job
  unless each one used `always()` plus result checks, which is easy to get wrong.
  The guard job also exposes the package version as an output, so `build` uses one value for both
  run kinds (C-5).
- **Alternatives considered**: skipping the whole `guard` job on manual starts and adding
  `if: always() && (needs.guard.result == 'success' || needs.guard.result == 'skipped')` to the
  dependents (more conditions, and a failed gate could be masked by a wrong expression).

## RB-03 Version source and guard (C-3, C-19, FR-003)

- **Decision**: `scripts/release/version.sh [CARGO_TOML]` reads `version` from the `[package]` table
  with POSIX `awk`: the first line `version = "<text>"` between the `[package]` header and the next
  `[` header. `version-guard.sh TAG [CARGO_TOML]` removes exactly one leading `v`
  (`${TAG#v}` only when `TAG` starts with `v`) and compares strings exactly. The default
  `CARGO_TOML` is `Cargo.toml` of the current directory.
- **Rationale**: runs before any toolchain install (C-19), so a wrong tag fails in seconds.
  `cargo metadata` would need the toolchain and a network fetch of the index on a cold runner.
- **Alternatives considered**: `cargo pkgid` / `cargo metadata` (toolchain needed); `grep -m1`
  (would match a `version =` of a dependency table if the layout changed).

## RB-04 Targets, runners, and the Intel macOS cross build (C-2, C-11, C-26, FR-005, FR-006)

- **Decision**: build matrix entries (`include:`), `fail-fast: false`:

  | target | runs-on | how |
  |---|---|---|
  | `x86_64-unknown-linux-gnu` | `ubuntu-latest` | native |
  | `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | native |
  | `aarch64-apple-darwin` | `macos-latest` | native |
  | `x86_64-apple-darwin` | `macos-latest` | cross: `rustup target add x86_64-apple-darwin` |

  The toolchain is installed by `jdx/mise-action@v2` from `mise.toml`, as in `ci.yml`. The step
  `rustup target add --toolchain "$(rustc --version | cut -d' ' -f2)" "$TARGET"` runs for every
  entry (a no-op for native targets), so the added target always belongs to the pinned toolchain.
  Build: `cargo build --release --locked --target "$TARGET"`; binary at
  `target/$TARGET/release/oxherd`. For the Intel entry a step runs
  `arch -x86_64 /usr/bin/true || softwareupdate --install-rosetta --agree-to-license`.
- **Rationale**: native runners avoid cross linkers for Linux arm64. `mise.toml` is not changed
  (adding `targets` there would also change the container image of `.autonomous.toml`).
  An x86_64-only Mach-O runs under Rosetta without `arch`, once Rosetta is installed.
- **Alternatives considered**: `cross` or `cargo-zigbuild` (extra tool, YAGNI); a `targets` key in
  `mise.toml` (touches the build container for a CI-only need); the `macos-13` Intel runner
  (scheduled for retirement; the seed names Apple Silicon).

## RB-05 The `--version` check per target (FR-015)

- **Decision**: `scripts/release/check-binary.sh BINARY VERSION` runs `"$BINARY" --version`, and
  passes only when the exit code is 0 and standard output is exactly `oxherd VERSION` followed by
  one newline. The build job runs it before packaging, so a failed check means no artifact and,
  through `needs:`, no publishing (FR-010).
- **Rationale**: the same script is called by the workflow and by the tests (FR-018 spirit).
  Exactness: the script compares the captured output with `printf 'oxherd %s' "$VERSION"` (command
  substitution strips the one trailing newline) and separately checks that the byte count equals
  the expected line plus one.
- **Alternatives considered**: an inline step `test "$(oxherd --version)" = ...` (not testable in
  the container).

## RB-06 Packaging and checksum (C-6, C-21, C-22, FR-007, FR-008)

- **Decision**: `package.sh BINARY VERSION TRIPLE OUTDIR` stages the three files in a temporary
  directory, sets `oxherd` to mode 0755, and runs
  `COPYFILE_DISABLE=1 tar -czf "$OUTDIR/oxherd-$VERSION-$TRIPLE.tar.gz" -C "$STAGE" oxherd README.md QUICKSTART.md`.
  `README.md` and `QUICKSTART.md` are read from the repository root (the directory that holds the
  script's `../..`). Then it calls `checksum.sh` on the archive and prints both paths.
  `checksum.sh ARCHIVE` changes into the archive's directory and runs `sha256sum NAME`, or
  `shasum -a 256 NAME` when `sha256sum` is missing, into `NAME.sha256`.
- **Rationale**: `-C` and explicit member names work in GNU tar and bsdtar and give no `./` prefix
  and no wrapper folder. `COPYFILE_DISABLE=1` stops macOS bsdtar from adding `._` AppleDouble
  entries. Hashing by base name inside the directory gives the plain `<hex>  <name>` line that
  `sha256sum --check` and `shasum -a 256 --check` accept, with no directory part.
- **Alternatives considered**: `tar ... .` (adds a `./` entry and prefixes); `zip` (C-6 says
  `.tar.gz`); one combined `SHA256SUMS` file (C-6 asks for one file per archive).

## RB-07 Publishing (C-7, C-24, C-25, FR-009 to FR-012)

- **Decision**: the `publish` job (ubuntu-latest, `permissions: contents: write`) downloads every
  build artifact with `actions/download-artifact@v4` (`pattern: oxherd-*`, `merge-multiple: true`)
  into `dist/`, checks that it holds exactly eight files and that `sha256sum --check *.sha256`
  passes, then uses the preinstalled `gh` CLI with `GH_TOKEN: ${{ github.token }}` and
  `GH_REPO: ${{ github.repository }}`:
  1. `gh release view "$TAG"` succeeds: keep it (notes untouched).
     Otherwise `gh release create "$TAG" --draft --verify-tag --generate-notes --title "$TAG"`,
     plus `--prerelease` when the version contains `-`.
  2. `gh release upload "$TAG" dist/* --clobber`.
  3. `gh release edit "$TAG" --draft=false`.
- **Rationale**: no third-party release action and no extra credential (C-10, C-14). Creating as a
  draft and publishing only after all eight uploads means a failed upload never leaves a public
  half release (spec edge case). `--clobber` replaces files of the same name on a re-run (FR-011).
  `gh release edit --draft=false` changes no notes.
- **Alternatives considered**: `softprops/action-gh-release` (third-party code with write
  permission); creating a published release before the upload (a user could download from a half
  release).
- **Risk (CI only)**: the re-run path depends on `gh release view` finding a draft left by a failed
  run. If it does not, `gh release create` would make a second draft. This is checked by the first
  real re-run and is listed under "Out of autonomous scope".

## RB-08 Concurrency (C-25)

- **Decision**: workflow-level
  `concurrency: { group: "release-${{ github.event_name == 'push' && github.ref || github.run_id }}", cancel-in-progress: false }`.
- **Rationale**: tag runs of one tag share a group and queue; manual starts get a unique group and
  never wait for or block a tag run.
- **Alternatives considered**: a group on the `publish` job only (two runs would still build in
  parallel and race at publish time on draft creation).

## RB-09 Permissions and pinning (C-10, FR-012, FR-014)

- **Decision**: workflow-level `permissions: contents: read`; only `publish` sets
  `contents: write`. The called `ci.yml` inherits the read-only token. Every `uses:` is either a
  local path `./…` or `owner/name@vN` / `@<40 hex>`: `actions/checkout@v4`, `jdx/mise-action@v2`,
  `actions/upload-artifact@v4`, `actions/download-artifact@v4`.
- **Rationale**: least privilege; same pin style as `ci.yml`.

## RB-10 `oxherd --version` (C-17, FR-019)

- **Decision**: `parse` returns a new `Invocation::Version` for exactly `["--version"]`.
  `src/control/args.rs` holds `pub const VERSION_LINE: &str = concat!("oxherd ", env!("CARGO_PKG_VERSION"), "\n");`.
  `main` writes it to standard output and returns success; a failed write returns failure with
  nothing else. The usage text gets the line
  `       oxherd --version                        print the version` as its second line.
- **Rationale**: the arguments are already read once in `main` and parsed in `args.rs`
  (`tests/architecture.rs` `process_arguments_are_read_only_in_main`). `env!` needs no file and no
  `HOME`. Placing the line second keeps the top-level forms together.
- **Alternatives considered**: a `clap`-style parser (new dependency; spec 021 bans other shapes);
  accepting `-V` too (C-17 keeps `-V` as usage).

## RB-11 Structure check of the workflow without a YAML dependency (C-15a, C-23)

- **Decision**: `tests/release_workflow.rs` reads `.github/workflows/release.yml` as text. A small
  helper splits it into top-level sections and job blocks by indentation (a job is a line
  `^  <name>:$` under `jobs:`; a step is a line starting `      - `). Assertions are substring and
  line checks inside those blocks. Each check is a function `fn(&str) -> Result<(), String>`; the
  test runs it on the real file (must pass) and on mutated copies (must fail), so SC-008 holds.
  The layout that the helper relies on is fixed in
  [contracts/release-workflow.md](./contracts/release-workflow.md) §6.
- **Rationale**: no new dev-dependency (Constitution VI). The file is authored by this feature with
  a fixed layout, so a line-based reader is enough.
- **Alternatives considered**: `yaml-rust2` / `saphyr` / `serde_yaml` as a dev-dependency (a new
  crate to justify, `serde_yaml` is unmaintained, and a parsed tree still needs the same assertions).

## RB-12 Script tests in the container (C-15b, C-23, FR-018)

- **Decision**: `tests/release_scripts.rs` runs each script with `sh` through
  `std::process::Command` in a `tempfile::TempDir`. The packaging test uses
  `env!("CARGO_BIN_EXE_oxherd")`, `env!("CARGO_PKG_VERSION")`, and the fixed triple
  `x86_64-unknown-linux-gnu` (the scripts do not inspect the triple). It lists the archive with
  `tar -tzf`, unpacks it with `tar -xzf`, checks the mode, verifies the checksum with `sha256sum -c`
  or `shasum -a 256 -c` (whichever exists), recomputes the hash with the existing `sha2`
  dev-dependency, and runs the unpacked binary with `--version` and through `check-binary.sh`.
  Guard tests use temporary `Cargo.toml` fixtures, plus one run against the real `Cargo.toml` with
  `v` + `CARGO_PKG_VERSION`.
- **Rationale**: same scripts as CI, deterministic, no network, no tag, no release. Spawning
  processes in `tests/` is allowed (`processes_are_spawned_only_in_process_rs` checks `src/` only).
- **Alternatives considered**: reimplementing packaging in Rust (CI would then test something
  else); a shell test harness such as `bats` (new system tool for the container).

## RB-13 Document check (C-15c, C-27, FR-016)

- **Decision**: `tests/release_docs.rs` reads `README.md` and `QUICKSTART.md` and asserts each holds:
  `https://github.com/rzcastilho/oxherd/releases`, `oxherd-<version>-<triple>.tar.gz`, the four
  triples, `sha256sum --check`, `shasum -a 256 --check`, `glibc`, `cargo install`, `Windows is not
  supported`, `tmux`, `git`, `PATH`, and `cargo install --path . --locked`. Exact sentences are in
  [contracts/install-docs.md](./contracts/install-docs.md).
- **Rationale**: string presence decided by exit code (Constitution I).

## RB-14 Script location and shell (C-22)

- **Decision**: `scripts/release/` at the repository root (new directory). Scripts start with
  `#!/bin/sh` and `set -eu`, use only POSIX features, and are always invoked as `sh <path>`, so the
  executable bit is not required.
- **Alternatives considered**: `.github/scripts/` (hides scripts that the tests and maintainers run
  locally); `xtask` crate (Rust toolchain needed for the guard; C-19 forbids that).
