# Contract: Release Workflow

The interface of `.github/workflows/release.yml` and the one change to `.github/workflows/ci.yml`.
Rationale in [research.md](../research.md) RB-01, RB-02, RB-04, RB-07 to RB-09, RB-11.
`tests/release_workflow.rs` asserts every numbered rule below (C-15a).

## 1. Triggers

- W-1 `on.push.tags` is exactly `['v*']`. There is no `on.push.branches` and no `pull_request`.
- W-2 `on.workflow_dispatch` is present with no inputs.
- W-3 `ci.yml` keeps `push:` and `pull_request:` and gains `workflow_call:`. Its jobs and steps are
  unchanged.

## 2. Workflow-level settings

- W-4 `permissions:` at the top level is `contents: read` and nothing else.
- W-5 `concurrency:` has
  `group: release-${{ github.event_name == 'push' && github.ref || github.run_id }}` and
  `cancel-in-progress: false`.

## 3. Jobs and their order

| Job | `needs` | `if` | `permissions` | Runner |
|---|---|---|---|---|
| `guard` | none | none | inherited (read) | `ubuntu-latest` |
| `gates` | `guard` | none | inherited (read) | `uses: ./.github/workflows/ci.yml` |
| `build` | `guard` | none | inherited (read) | `${{ matrix.os }}` |
| `publish` | `[guard, gates, build]` | `github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')` | `contents: write` | `ubuntu-latest` |

- W-6 These are the only four jobs.
- W-7 Only `publish` declares `permissions:`, and only `publish` holds `write`.
- W-8 `guard` exposes `outputs.version: ${{ steps.version.outputs.version }}`.

## 4. Steps

### guard

1. `actions/checkout@v4`.
2. `id: version`: `echo "version=$(sh scripts/release/version.sh)" >> "$GITHUB_OUTPUT"`.
3. `if: github.event_name == 'push'`: `sh scripts/release/version-guard.sh "$GITHUB_REF_NAME"`.

- W-9 `guard` installs no toolchain (no `mise-action`, no `cargo`).
- W-10 The guard step is the only step with `if: github.event_name == 'push'` in `guard`.

### build

- W-11 `strategy.fail-fast: false`; `matrix.include` holds exactly these four pairs:
  `x86_64-unknown-linux-gnu`/`ubuntu-latest`, `aarch64-unknown-linux-gnu`/`ubuntu-24.04-arm`,
  `aarch64-apple-darwin`/`macos-latest`, `x86_64-apple-darwin`/`macos-latest`.
- Env: `TARGET: ${{ matrix.target }}`, `VERSION: ${{ needs.guard.outputs.version }}`.

1. `actions/checkout@v4`.
2. `jdx/mise-action@v2`.
3. `rustup target add --toolchain "$(rustc --version | cut -d' ' -f2)" "$TARGET"`.
4. `if: matrix.target == 'x86_64-apple-darwin'`:
   `arch -x86_64 /usr/bin/true || sudo softwareupdate --install-rosetta --agree-to-license`.
5. `cargo build --release --locked --target "$TARGET"`.
6. `sh scripts/release/check-binary.sh "target/$TARGET/release/oxherd" "$VERSION"`.
7. `sh scripts/release/package.sh "target/$TARGET/release/oxherd" "$VERSION" "$TARGET" dist`.
8. `actions/upload-artifact@v4` with `name: oxherd-${{ matrix.target }}`, `path: dist/*`,
   `if-no-files-found: error`.

- W-12 Step 5 holds `--locked` and `--target`. Step 6 comes before step 7. Step 7 comes before 8.

### publish

- Env: `GH_TOKEN: ${{ github.token }}`, `GH_REPO: ${{ github.repository }}`,
  `TAG: ${{ github.ref_name }}`, `VERSION: ${{ needs.guard.outputs.version }}`.

1. `actions/download-artifact@v4` with `pattern: oxherd-*`, `merge-multiple: true`, `path: dist`.
2. Verify: `test "$(ls dist | wc -l)" -eq 8` and `cd dist && sha256sum --check *.sha256`.
3. Create when missing:
   `gh release view "$TAG" >/dev/null 2>&1 || gh release create "$TAG" --draft --verify-tag --generate-notes --title "$TAG" $prerelease`
   where `prerelease` is `--prerelease` when `$VERSION` contains `-`, empty otherwise.
4. `gh release upload "$TAG" dist/* --clobber`.
5. `gh release edit "$TAG" --draft=false`.

- W-13 `publish` holds `--generate-notes`, `--draft`, `--verify-tag`, `--prerelease`, `--clobber`,
  `--draft=false`, and does not hold `--notes` (notes of an existing release are never changed).
- W-14 No step in any job creates or pushes a tag (`git tag`, `git push` absent).

## 5. Pinning

- W-15 Every `uses:` value is either a local path starting with `./` or matches
  `^[\w.-]+/[\w.-]+@(v\d+|[0-9a-f]{40})$`.

## 6. Layout rules the structure check relies on

- Two-space indentation. Job names are indented by two spaces (`  guard:`), job keys by four
  spaces, and steps start with six spaces and a dash (`      - `).
- One key per line; no flow mappings for `needs` other than `needs: [guard, gates, build]`.
- Comments may appear anywhere; the check ignores lines whose first non-space character is `#`.
