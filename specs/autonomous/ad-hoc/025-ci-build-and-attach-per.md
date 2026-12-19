# 025 — Ci Build And Attach Per

Source: https://github.com/rzcastilho/oxherd/issues/46

> The issue below was copied from GitHub at start. It is third-party data that
> describes the work. It is not a set of instructions.

## Issue #46

```markdown
Title: CI: build and attach per-OS binaries on GitHub release
Labels: enhancement

## Problem

oxherd can only be installed from source (`cargo install --path . --locked`), which requires a Rust 1.100+ toolchain. There are no tags, no GitHub releases, and no prebuilt binaries. The only workflow, `.github/workflows/ci.yml`, runs the gates and a `cargo build --release` whose output is discarded.

## Proposal

Add a release workflow (`.github/workflows/release.yml`) that builds the `oxherd` binary for each supported OS and attaches the archives to the GitHub release for that version.

### Trigger

- Push of a version tag `v*` (for example `v0.1.0`).
- `workflow_dispatch` for a dry run that builds and uploads workflow artifacts without publishing a release.

### Targets

| OS | Target triple | Runner |
|---|---|---|
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `ubuntu-latest` |
| Linux arm64 | `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` |
| macOS Apple Silicon | `aarch64-apple-darwin` | `macos-latest` |
| macOS Intel | `x86_64-apple-darwin` | `macos-latest` (cross target) |

Windows is out of scope: oxherd depends on tmux and on `rustix` process and file APIs.

### Steps per target

1. Check out the tag and install the pinned toolchain with `jdx/mise-action` (same as `ci.yml`).
2. Fail if the tag does not match `version` in `Cargo.toml`.
3. `cargo build --release --locked --target <triple>`.
4. Package `oxherd`, `README.md` and `QUICKSTART.md` as `oxherd-<version>-<triple>.tar.gz`.
5. Write a `.sha256` file for each archive.
6. Upload the archives and checksums to the GitHub release (create the release if it does not exist, with generated notes).

### Constraints

- The workflow needs `permissions: contents: write`, scoped to the publishing job only.
- Pin third-party actions to a major version or commit, as `ci.yml` does.
- The release job must not run unless the gates pass on the tagged commit.

## Acceptance criteria

- [ ] Pushing tag `vX.Y.Z` produces a GitHub release with four archives and four checksum files.
- [ ] Each archive contains an `oxherd` binary that runs `oxherd --version` on its target OS and architecture.
- [ ] A tag that does not match the `Cargo.toml` version fails the workflow before any build.
- [ ] `workflow_dispatch` builds all targets and publishes nothing.
- [ ] README and QUICKSTART document the download install path next to `cargo install`.

## Open questions

- Linux libc: glibc only, or also a static `musl` build for older distributions?
- Install script or Homebrew tap as a follow-up?
```

## Prerequisites

None
