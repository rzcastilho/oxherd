# Quickstart: Register and Organize Projects (002) validation guide

Runnable checks that prove the slice works end to end. Exact texts and formats live in
[contracts/](./contracts/); entity rules in [data-model.md](./data-model.md). Nothing here needs a
person: every check ends with an exit code.

## Prerequisites

- The `autonomous` container (or a Linux/macOS host) with `mise`, `tmux`, `git`, and `/bin/sh`
  (all declared in `.autonomous.toml`; `git` ships in the base image).
- Toolchain from `mise.toml` (Rust 1.100.1 with `rustfmt` and `clippy`): `mise install`.
- No network beyond the first `cargo` dependency fetch; no new crates in this slice.
- No real Claude Code or Antigravity; tests use the 001 fake tool scripts.

## 1. Mandatory gates (constitution)

From the repository root:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Expected: all four exit 0. Tests create and remove their own temp directories, git repositories,
and tmux servers; afterwards `ls "${TMPDIR:-/tmp}" | grep oxherd-test` shows nothing new.

## 2. Test map (what proves which requirement)

| Scenario | Test location (planned) | Decided by |
|---|---|---|
| US1 1: add `~/code/api` → unfolded `api` at the bottom, hint gone | `tests/projects.rs` (temp `HOME`), `src/ui/render.rs` snapshot | buffer equality, saved JSON |
| US1 2: nonexistent path → inline error, input open, text intact, nothing added | `tests/projects.rs`; `src/projects/path.rs` unit | buffer, mode, file bytes unchanged |
| US1 3: same path / trailing `/` / symlink / case variant → select existing, M-DUP, no write | `tests/projects.rs` | selection, notice text, file bytes unchanged |
| US1 4: non-repository → `no isolation` | `tests/projects.rs` (plain temp dir vs `git init` vs `git worktree add` vs repo subdirectory) | header text, saved `repository` |
| US1 5: `Esc` → nothing added or written | `src/ui/mod.rs` unit; `tests/projects.rs` | state equality, file bytes |
| US1 6: A then B survive restart in order | `tests/projects.rs` (second `run_launch` on same env) | list equality |
| US2 1–4: header content, fold toggle persisted, restored folded | `src/ui/render.rs` snapshots; `tests/projects.rs` | buffer, saved `folded` |
| US2 5: no wrap at either end | `src/ui/mod.rs` unit | selection index |
| US2 6: long name truncated with `…`, never wrapped | `src/ui/render.rs` snapshots (110 and 80 columns) | buffer equality |
| US3 1–2, 7: rename, invalid names, `Esc` | `src/projects/name.rs` unit; `tests/projects.rs` | header, inline text, saved name |
| US3 3, 5, 6: remove with `y`; cancel with `n`/`Enter`/`Esc`; last removal shows hint and `a Add project  q Quit` | `tests/projects.rs` | list, summary row, file bytes |
| US3 4: 3 sessions → no confirmation, M-REFUSE with `3 sessions`; `1 session` singular | `tests/projects.rs` (fake `SessionCounts`) | notice text, mode, file bytes |
| FR-004 path pipeline (each rejection, `~other`, `$HOME`, quotes, relative, `/`, control chars, non-UTF-8, 1 MiB input) | `src/projects/path.rs` unit (scripted `DirProbe`); `tests/projects.rs` (real dirs) | `PathError` variant and text |
| Permission denied (mode `000`), root-aware | `tests/projects.rs` + injected-error unit test | text, or accepted when root |
| FR-017 save failure: add/rename keep input + inline M-SAVE; fold/remove show M-SAVE notice; memory unchanged | `src/ui/mod.rs` unit (failing sink); `tests/projects.rs` (temp file replaced by a directory) | mode, list equality, text |
| FR-018 launch re-check: flag change written once; missing dir keeps flag; write failure → notice, launch continues | `src/launch.rs` unit; `tests/projects.rs` | saved flags, notice text, write count |
| FR-020 key summary per mode; `Ctrl+C` from input and confirmation writes nothing; `q` is text in input | `src/ui/keys.rs`, `src/ui/mod.rs` unit | exact strings, file bytes |
| Bracketed paste on/off order | `src/ui/terminal.rs` unit (fake control) | call order |
| End to end: type a path, paste a path, quit, relaunch, both headers shown | `tests/tui_e2e.rs` (throwaway tmux, `paste-buffer -p`) | captured pane text |
| v1 file loads as empty list, not rewritten; v2 default content; v2 validation → damaged copy; `version: 3` → newer | `src/store/mod.rs` unit; `tests/state_store.rs` | outcome, bytes, file names |
| SC-002: the four stated acceptance scenarios | named tests in `tests/projects.rs` (`nonexistent_path_*`, `duplicate_path_*`, `adding_tilde_code_api_*`, `three_sessions_refuse_*`) | exit code |
| SC-003: add/rename/fold/remove sequence + restart = identical list | `tests/projects.rs` | `ProjectList` equality |
| SC-004: every operation × every `WriteStep` interruption leaves a valid state | `tests/projects.rs` (`FileSink::with_hook`) | load outcome `Valid` (old before `Renamed`, new from it) |
| SC-005 / FR-016 / FR-022: project directories byte-for-byte unchanged after add, re-check, remove | `tests/projects.rs` (`snapshot_dir`); `tests/architecture.rs` (deletion calls only in `src/store/`) | snapshot equality |
| SC-006: 50 projects interactive ≤ 1 s; key feedback ≤ 100 ms | `tests/budgets.rs` | measured upper bound |
| SC-007: every inline error/refusal has failed / unchanged / next | unit tests asserting each M-* and path error text exactly | string equality |
| SC-008: Linux and macOS | `.github/workflows/ci.yml` matrix (existing) | CI result (operator observes) |

## 3. Manual-free smoke run (optional, in the container)

Runs the real binary in a throwaway tmux server; every step is scripted.

```sh
cargo build
T=$(mktemp -d); mkdir -p "$T/home/code/api" "$T/state"; git -C "$T/home/code/api" init -q
S=oxherd-smoke-$$
tmux -L "$S" -f /dev/null new-session -d -x 110 -y 8 \
  "HOME=$T/home XDG_STATE_HOME=$T/state $PWD/target/debug/oxherd"
tmux -L "$S" send-keys a '~/code/api' Enter
sleep 1; tmux -L "$S" capture-pane -p | grep -q '▾ api  Starting 0' && echo OK-ADD
tmux -L "$S" send-keys q
grep -q '"name": "api"' "$T/state/oxherd/state.json" && echo OK-SAVED
tmux -L "$S" kill-server; rm -rf "$T"
```

Expected output: `OK-ADD` and `OK-SAVED`. (The automated version of this flow, without `sleep`,
is in `tests/tui_e2e.rs`, which polls the pane with `wait_for_screen`.)

## 4. Expected saved state after the smoke run

```json
{
  "version": 2,
  "next_project_id": 2,
  "projects": [
    {
      "id": 1,
      "name": "api",
      "path": "<T>/home/code/api",
      "repository": true,
      "folded": false
    }
  ]
}
```

`<T>` is the canonical temp path (on macOS `/var/…` canonicalizes to `/private/var/…`; tests
compare against `fs::canonicalize` of their temp root, never a literal).
