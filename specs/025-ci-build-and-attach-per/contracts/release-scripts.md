# Contract: Release Scripts

The command-line interface of the scripts in `scripts/release/`. The workflow and
`tests/release_scripts.rs` call the same scripts (C-22, FR-018). Rationale in
[research.md](../research.md) RB-03, RB-05, RB-06, RB-14.

## 0. Common rules

- Each script starts with `#!/bin/sh` and `set -eu` and uses POSIX `sh`, `awk`, `tar`, `cp`,
  `chmod`, `mktemp`, and `sha256sum` or `shasum` only. GNU and BSD variants both work.
- Scripts are invoked as `sh scripts/release/<name>.sh …`; the executable bit is not required.
- Missing or empty required arguments: a one-line `usage: …` on stderr, exit 2, nothing written.
- Failure messages use the three-line form of the oxherd binary:
  `error: …` / `unchanged: …` / `next: …`, each ending with LF, on stderr. Success messages go to
  stdout. No script uses the network or a credential.

## 1. `version.sh [CARGO_TOML]`

- Default `CARGO_TOML`: `Cargo.toml` in the current directory.
- Prints the `version` value of the `[package]` table and LF on stdout; exit 0.
- No `[package]` table, no `version` key in it, an empty value, or an unreadable file: stdout
  empty, exit 1, stderr:

  ```text
  error: the package version could not be read from <CARGO_TOML>
  unchanged: nothing was built or published
  next: set version = "<x.y.z>" in the [package] table of Cargo.toml
  ```

## 2. `version-guard.sh TAG [CARGO_TOML]`

- Reads the version with `version.sh`; on failure exits 1 with the §1 message.
- `TAG` must start with `v`; `want` is `TAG` with exactly one leading `v` removed.
- `want` equals the version exactly: stdout `tag <TAG> matches the package version <version>`,
  exit 0.
- Otherwise (`TAG` without `v`, `v` alone, `vv…`, `v0.1` vs `0.1.0`, …): exit 1, stderr:

  ```text
  error: the tag <TAG> does not match the package version <version> in Cargo.toml
  unchanged: nothing was built or published
  next: set version = "<want>" in Cargo.toml and tag that commit, or push the tag v<version>
  ```

  When `want` is empty (tag `v`), the `next:` line is
  `next: push a tag named v<version>`.

## 3. `checksum.sh ARCHIVE`

- Writes `ARCHIVE.sha256` next to `ARCHIVE` with one line `<64 lowercase hex>  <base name>` + LF
  (C-21). Uses `sha256sum`, or `shasum -a 256` when `sha256sum` is not on `PATH`; both run from
  the archive's directory on the base name.
- Prints the path of the checksum file on stdout; exit 0.
- `ARCHIVE` missing or neither tool found: exit 1, error message naming the archive or the tools.

## 4. `package.sh BINARY VERSION TRIPLE OUTDIR`

- Creates `OUTDIR` when missing.
- Writes `OUTDIR/oxherd-<VERSION>-<TRIPLE>.tar.gz` with members `oxherd` (copy of `BINARY`,
  mode 0755), `README.md`, `QUICKSTART.md` (from the repository root, two levels above the
  script), at the archive root, in that order, gzip-compressed, built with
  `COPYFILE_DISABLE=1 tar -czf <archive> -C <stage> oxherd README.md QUICKSTART.md`.
- Then runs `checksum.sh` on it.
- Prints the archive path and the checksum path, one per line, on stdout; exit 0.
- The staging directory is a `mktemp -d` directory removed on exit (trap), success or failure.
- `BINARY`, `README.md`, or `QUICKSTART.md` missing: exit 1, nothing left in `OUTDIR` for this
  archive.

## 5. `check-binary.sh BINARY VERSION`

- Runs `"BINARY" --version` with stdin from `/dev/null`.
- Passes (stdout `<BINARY> --version printed oxherd <VERSION>`, exit 0) only when the exit code is
  0 and stdout is exactly `oxherd <VERSION>` + one LF.
- Otherwise exit 1, stderr:

  ```text
  error: <BINARY> --version printed "<first line of output>" with exit code <n>, expected "oxherd <VERSION>"
  unchanged: nothing was packaged or published
  next: check the build of this target and the version in Cargo.toml
  ```
