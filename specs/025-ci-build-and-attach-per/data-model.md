# Data Model: Release Binaries (025)

Phase 1 of [plan.md](./plan.md). This feature stores nothing in oxherd's saved state. Its
"data" is the release tag, the package version, the four targets, the files a run produces, and
the one new argument shape of the binary. Decisions are in [research.md](./research.md).

## 1. Invocation (Rust, `src/control/args.rs`)

| Variant | Arguments | Result |
|---|---|---|
| `Manager` | none | unchanged |
| `Ctl(CtlVerb)` | `ctl …` valid shapes | unchanged |
| `Version` | **new**: exactly `["--version"]` | `VERSION_LINE` on stdout, exit 0 |
| `Usage` | everything else, `-V`, `-h`, `--help`, `version`, `--version x`, `ctl --version` included | `USAGE` on stderr, exit 1 |

- `VERSION_LINE: &str = concat!("oxherd ", env!("CARGO_PKG_VERSION"), "\n")`.
- `Version` performs no disk access, reads no environment variable, needs no terminal or tmux.
- `USAGE` gains one line (exact text in [contracts/cli-version.md](./contracts/cli-version.md) §2).

## 2. Package version

- Source: the `version` key of the `[package]` table of `Cargo.toml` at the run's commit.
- Read by `scripts/release/version.sh` as text (no toolchain).
- Validation: non-empty, taken verbatim between the double quotes. No semver parsing.
- Pre-release: the version contains `-` (for example `0.2.0-rc.1`) → the GitHub release is
  marked pre-release (C-24).

## 3. Release tag

- A git tag whose name matches the trigger glob `v*`.
- Valid for publishing when `name` starts with `v` and `name` minus exactly one leading `v`
  equals the package version (exact string equality, C-19).

| Tag | Package version | Guard |
|---|---|---|
| `v0.1.0` | `0.1.0` | pass |
| `v0.2.0` | `0.1.0` | fail (names both) |
| `v0.1` | `0.1.0` | fail |
| `vv0.1.0` | `0.1.0` | fail |
| `v` | `0.1.0` | fail |
| `v0.2.0-rc.1` | `0.2.0-rc.1` | pass, pre-release |
| `0.1.0`, `release-1` | any | no run starts |

## 4. Target

| Triple | Runner | Build kind | `--version` check |
|---|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | native | native |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | native | native |
| `aarch64-apple-darwin` | `macos-latest` | native | native |
| `x86_64-apple-darwin` | `macos-latest` | cross (`rustup target add`) | under Rosetta |

Each target maps to exactly one binary `target/<triple>/release/oxherd`, one archive, one
checksum file, and one workflow artifact named `oxherd-<triple>`.

## 5. Release archive

- Name: `oxherd-<version>-<triple>.tar.gz` (`<version>` without `v`).
- Members, in this order, at the archive root with no directory part and no `./` prefix:
  `oxherd` (mode 0755), `README.md`, `QUICKSTART.md`. No other member (no `._*` entries).
- Compression: gzip.

## 6. Checksum file

- Name: `<archive name>.sha256`, in the same directory as the archive.
- Content: exactly one line `<64 lowercase hex>␠␠<archive name>\n`. The name has no directory part.
- Accepted by `sha256sum --check` and `shasum -a 256 --check` run in that directory.
- Covers only its own archive.

## 7. Run

| Field | Tag run | Dry run |
|---|---|---|
| trigger | `push` of a `v*` tag | `workflow_dispatch` on any ref |
| guard compare step | runs | skipped |
| version used | package version (equals tag minus `v`) | package version |
| gates | run | run |
| builds + `--version` checks | four | four |
| workflow artifacts | four (`oxherd-<triple>`, two files each) | four, kept as downloads |
| publish job | runs when all `needs` succeed | skipped |
| concurrency group | `release-refs/tags/<tag>` | `release-<run id>` |

### Job state transitions (tag run)

```text
guard ──fail──▶ run fails; gates, build, publish never start (SC-004)
  │ pass
  ├──▶ gates (ci.yml, Linux + macOS) ─┐
  └──▶ build ×4 (build, check, pack) ─┴─ all pass ──▶ publish ──▶ release has 8 files
                any fail ──▶ publish skipped, zero files published (SC-006)
```

### Publish state transitions

```text
no release ──create --draft --generate-notes──▶ draft (no files)
draft / published ──upload --clobber (8 files)──▶ same release, 8 files
draft ──edit --draft=false──▶ published
upload fails ──▶ run red; release stays draft (new) or keeps its old files (re-run)
```

## 8. GitHub release

- One per tag. Created only by the first successful `publish` job, with generated notes and
  title equal to the tag. Never created on a dry run.
- On a re-run: notes and title are kept; files are added or replaced by name (FR-011).
- After a successful run it holds exactly the eight files of §5 and §6 (SC-001).
