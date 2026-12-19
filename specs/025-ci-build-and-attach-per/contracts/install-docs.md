# Contract: Install Documentation

What `README.md` (section `## Install`) and `QUICKSTART.md` (section `## 2. Build and install`,
renamed `## 2. Install`) must say (C-12, C-27, FR-016). Rationale in
[research.md](../research.md) RB-13. `tests/release_docs.rs` asserts every string in §2 in both
files (C-15c).

## 1. Content, in this order

1. **Download a release (no Rust needed)**:
   - Link to `https://github.com/rzcastilho/oxherd/releases`.
   - Archive pattern `oxherd-<version>-<triple>.tar.gz` and the table of the four triples:
     Linux x86_64 `x86_64-unknown-linux-gnu`, Linux arm64 `aarch64-unknown-linux-gnu`,
     macOS Apple Silicon `aarch64-apple-darwin`, macOS Intel `x86_64-apple-darwin`.
   - Verify: `sha256sum --check oxherd-<version>-<triple>.tar.gz.sha256` on Linux,
     `shasum -a 256 --check oxherd-<version>-<triple>.tar.gz.sha256` on macOS.
   - Unpack with `tar -xzf` and put `oxherd` on the `PATH`
     (for example `install -m 0755 oxherd ~/.local/bin/`).
   - Note: the Linux archives are glibc builds made on the Ubuntu runners of GitHub Actions; on
     an older distribution, use `cargo install`.
   - Note: Windows is not supported.
2. **Build from source**: the existing `git clone` + `cargo install --path . --locked` lines,
   unchanged. The Rust toolchain requirement is stated here only.
3. tmux and git are required at run time for both ways (QUICKSTART keeps its requirements table;
   the Rust row says "source install only").

## 2. Required strings (each in both files)

| Id | String |
|---|---|
| D-1 | `https://github.com/rzcastilho/oxherd/releases` |
| D-2 | `oxherd-<version>-<triple>.tar.gz` |
| D-3 | `x86_64-unknown-linux-gnu` |
| D-4 | `aarch64-unknown-linux-gnu` |
| D-5 | `aarch64-apple-darwin` |
| D-6 | `x86_64-apple-darwin` |
| D-7 | `sha256sum --check` |
| D-8 | `shasum -a 256 --check` |
| D-9 | `glibc` |
| D-10 | `Windows is not supported` |
| D-11 | `cargo install --path . --locked` |
| D-12 | `PATH` |
| D-13 | `tmux` |
| D-14 | `git` |
