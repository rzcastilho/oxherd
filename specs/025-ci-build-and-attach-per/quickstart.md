# Quickstart: Validating Release Binaries (025)

Run guide for the implementation of [plan.md](./plan.md). Interfaces are in
[contracts/](./contracts/); entities in [data-model.md](./data-model.md). Every check below is
decided by an exit code and runs in the `autonomous` container with no network, no tag, and no
GitHub release.

## 0. Prerequisites

- Container tools from `.autonomous.toml`: mise + the Rust toolchain of `mise.toml`, tmux, git.
- Already in the base image: `sh`, `awk`, GNU `tar`, `gzip`, `sha256sum`, `shasum`.
- No new crate, no new system tool.

## 1. Mandatory gates

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --no-fail-fast
cargo build --release
```

All four exit 0. The new tests below run as part of `cargo test --all-targets`, so they also run
on the Linux and macOS jobs of `ci.yml` (C-23).

## 2. Focused runs

```bash
cargo test --lib control::args               # --version parse and usage text (C-17)
cargo test --test launch_cli version         # the binary: --version output, no file touched
cargo test --test control_cli every_invalid  # -V, --version x stay usage
cargo test --test release_scripts            # guard, package, checksum, check-binary (C-15b)
cargo test --test release_workflow           # workflow structure (C-15a)
cargo test --test release_docs               # README / QUICKSTART strings (C-15c)
```

## 3. Manual dry run of the scripts on the host (same as the tests do)

```bash
sh scripts/release/version.sh                       # prints 0.1.0 (the Cargo.toml version)
sh scripts/release/version-guard.sh "v$(sh scripts/release/version.sh)"   # exit 0
sh scripts/release/version-guard.sh v9.9.9; echo $?  # 1, message names v9.9.9 and the version
cargo build --release --locked
V=$(sh scripts/release/version.sh)
sh scripts/release/check-binary.sh target/release/oxherd "$V"           # exit 0
out=$(mktemp -d)
sh scripts/release/package.sh target/release/oxherd "$V" x86_64-unknown-linux-gnu "$out"
(cd "$out" && sha256sum --check "oxherd-$V-x86_64-unknown-linux-gnu.tar.gz.sha256")  # OK
tar -tzf "$out/oxherd-$V-x86_64-unknown-linux-gnu.tar.gz"   # oxherd README.md QUICKSTART.md
rm -rf "$out"
```

If `CARGO_TARGET_DIR` is set (the container sets `/opt/cargo-target`), use
`"$CARGO_TARGET_DIR/release/oxherd"` instead of `target/release/oxherd`.

## 4. Scenario → automated check

| Spec item | Check |
|---|---|
| US1-1, FR-001, FR-009, SC-001 | `release_workflow`: `v*` trigger; publish needs gates + build; create with `--generate-notes`; upload `dist/*`; publish asserts 8 files |
| US1-2, FR-004 | `release_workflow`: `gates` uses `ci.yml`; publish `needs` holds `gates` |
| US1-3, FR-010, SC-006 | `release_workflow`: publish `needs` holds `build`; check-binary before package before upload-artifact; `fail-fast: false` does not weaken `needs` |
| US1-4, FR-011 | `release_workflow`: `gh release view ||` create; `--clobber`; no `--notes` |
| US2-1, FR-008, SC-002 | `release_scripts`: checksum line format, sha2 hash equals, `sha256sum -c`/`shasum -a 256 -c` OK |
| US2-2, FR-015, FR-019, SC-003 | `launch_cli` `--version` test; `release_scripts` unpacked binary + `check-binary.sh` pass and fail cases |
| US2-3, FR-007 | `release_scripts`: `tar -tzf` lists exactly `oxherd`, `README.md`, `QUICKSTART.md`; mode has `0o111` |
| US2-4 | `control_cli` + `args` unit tests: `-V`, `--help`, `--version x` are usage |
| US3-1/2/4, FR-003, SC-004 | `release_scripts`: guard match, mismatch message, `v0.1`, `vv0.1.0`, `v`, unreadable Cargo.toml; `release_workflow`: build and gates need guard, guard has no toolchain |
| US3-3 | `release_workflow`: trigger glob is exactly `v*` |
| US4-1..4, FR-002, FR-013, SC-005 | `release_workflow`: `workflow_dispatch`; publish `if` needs `push` + `refs/tags/v`; upload-artifact in build; guard compare step `if: push` |
| US5-1/2, FR-016, SC-007 | `release_docs`: D-1 … D-14 in both files |
| FR-005, FR-006 | `release_workflow`: four triples/runners; `--locked --target`; `mise-action` in build |
| FR-012 | `release_workflow`: top `contents: read`; only publish has `permissions`, with `contents: write` |
| FR-014 | `release_workflow`: every `uses:` pinned or local |
| C-24 | `release_workflow`: `--prerelease` guarded by a `-` test on `$VERSION` |
| C-25 | `release_workflow`: concurrency group and `cancel-in-progress: false` |
| FR-017 | `tests/architecture.rs` dependency set unchanged; no change outside `args.rs`/`main.rs` in `src/` |
| SC-008 (fails when broken) | `release_workflow` runs each rule on mutated copies; `release_scripts` runs guard and check-binary negative cases; `release_docs` runs its matcher on a text with one string removed |

## 5. Residue check

After `cargo test --all-targets`, no `oxherd-*.tar.gz` or `.sha256` file exists in the repository
(`git status --porcelain` is empty except for intended changes): every test writes into a
`TempDir`.
