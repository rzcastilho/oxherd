# Quickstart: Walking Skeleton (001) validation guide

Runnable checks that prove the slice works end to end. Expected texts and formats are defined in
[contracts/](./contracts/); entity rules in [data-model.md](./data-model.md). Nothing here needs a
person: every check ends with an exit code.

## Prerequisites

- The `autonomous` container (or any Linux/macOS host) with `mise`, `tmux`, `git`, and `/bin/sh`.
- Toolchain from `mise.toml` (Rust 1.100.1 with `rustfmt` and `clippy`): `mise install`.
- No network beyond the first `cargo` dependency fetch. No real Claude Code or Antigravity.

## 1. Mandatory gates (constitution)

Run from the repository root:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Expected: all four exit 0. `cargo test` creates and removes its own temp directories and tmux
servers; afterwards `ls "${TMPDIR:-/tmp}" | grep oxherd-test` shows nothing new.

## 2. Test map (what proves which requirement)

| Scenario | Test file (planned) | Decided by |
|---|---|---|
| Empty screen, centered hint, `q Quit` line, resize (US1 1–2) | `src/ui/render.rs` unit tests (`TestBackend`) | buffer equality |
| Quit with `q` / `Ctrl+C`, no confirmation, exit 0 (US1 3, SC-002) | `src/ui/mod.rs` unit tests; `tests/tui_e2e.rs` | loop result; exit file `exit=0` |
| Terminal restored on quit and on panic (FR-004) | `src/ui/terminal.rs` unit tests (fake control); `tests/tui_e2e.rs` | call order; `#{alternate_on}`=0, `#{cursor_flag}`=1 |
| Identical bindings on both platforms (US1 4) | `src/ui/keys.rs` unit test (no `cfg` in bindings) | assertion |
| tmux missing / not executable / failing / slow (US2 1, SC-004) | `tests/launch_cli.rs` | exit 1, stderr parts, byte-identical state dir |
| Tool detection matrix (US2 2–4) | `src/adapters/mod.rs` unit tests; `src/ui/render.rs` notice snapshots | assertion |
| Only `-V` or `-L oxherd` tmux calls (US2 5) | `tests/launch_cli.rs` (fake tmux log); `tests/architecture.rs` | assertion |
| Second instance refused, first unaffected (US3 1, SC-003) | `tests/launch_cli.rs` (lock held by test); `tests/tui_e2e.rs` (live first instance) | exit 1, stderr, pane alive |
| Leftover lock file does not block (US3 2) | `tests/launch_cli.rs` | exit 1 from step 4, not step 3 |
| Dir `0700`, files `0600`, default `version: 1` (US4 1, 5, SC-006) | `tests/state_store.rs` | mode bits, content |
| Interruption at every write step (US4 2, SC-005) | `src/store/atomic.rs` unit tests | loader result per step |
| Damaged copy preserved, notice once (US4 3) | `tests/state_store.rs`; `src/ui/mod.rs` | file names, notice dismissal |
| Newer version left unchanged, exit 1 (US4 4) | `tests/state_store.rs` | bytes, error variant |
| No listeners, no credentials (US4 6, FR-016) | `tests/tui_e2e.rs` (Linux `/proc`); `tests/architecture.rs` | assertion |
| Budgets: interactive ≤ 1 s, idle CPU < 2% (SC-001, NFR) | `tests/budgets.rs` | measured bound |
| Every message has three parts (SC-009) | `src/error.rs` unit tests over all variants; `tests/launch_cli.rs` | line prefixes |

## 3. Manual-free smoke checks with the built binary

Use a scratch environment. These commands are what `tests/launch_cli.rs` automates.

```sh
BIN="$PWD/target/release/oxherd"     # or $CARGO_TARGET_DIR/release/oxherd in the container
T="$(mktemp -d)"; mkdir -p "$T/bin" "$T/home"
```

### 3a. Session host missing → exit 1, nothing on disk

```sh
env -i PATH="$T/bin" HOME="$T/home" "$BIN" </dev/null >/dev/null 2>"$T/err"; echo "status=$?"
cat "$T/err"; find "$T/home" -mindepth 1 | wc -l
```

Expected: `status=1`; stderr has `error: tmux (the session host) was not found on PATH`, an
`unchanged:` line, and a `next:` line; `0` entries under `$T/home`.

### 3b. Session host present, no terminal → exit 1 after preparing the directory

```sh
ln -s "$(command -v tmux)" "$T/bin/tmux"
env -i PATH="$T/bin" HOME="$T/home" "$BIN" </dev/null >/dev/null 2>"$T/err"; echo "status=$?"
cat "$T/err"; stat -c '%a %n' "$T/home/.local/state/oxherd" "$T/home/.local/state/oxherd"/*
```

Expected: `status=1`; `error: oxherd needs an interactive terminal`; directory mode `700`;
`oxherd.lock` mode `600`; no `state.json` (step 4 stops before step 5). On macOS use
`stat -f '%Lp %N'` and the path `$T/home/Library/Application Support/oxherd`.

### 3c. Second instance → exit 1 "already running"

```sh
( exec 9>"$T/home/.local/state/oxherd/oxherd.lock"; flock -n 9 && sleep 5 ) &
sleep 0.5
env -i PATH="$T/bin" HOME="$T/home" "$BIN" </dev/null >/dev/null 2>"$T/err"; echo "status=$?"
grep '^error:' "$T/err"; wait
```

Expected: `status=1`; `error: another oxherd is already running for this user (lock …/oxherd.lock)`.
(`flock(1)` is Linux util-linux; the automated test holds the lock with `File::try_lock` instead,
which works on both platforms.)

### 3d. Full screen in a throwaway tmux server (what `tests/tui_e2e.rs` automates)

```sh
export TMUX_TMPDIR="$T"; S="oxherd-test-$$"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/claude"; chmod +x "$T/bin/claude"
tmux -L "$S" -f /dev/null new-session -d -x 60 -y 8 \
  "env -i PATH=$T/bin HOME=$T/home TERM=xterm-256color $BIN; echo exit=\$? > $T/exit; sleep 30"
sleep 1; tmux -L "$S" capture-pane -p
tmux -L "$S" send-keys q; sleep 0.5; cat "$T/exit"
tmux -L "$S" display -p '#{alternate_on} #{cursor_flag}'
tmux -L "$S" kill-server; rm -rf "$T"
```

Expected: the capture matches the "60×8, Antigravity missing" example in
[contracts/main-screen.md](./contracts/main-screen.md); `exit=0`; display prints `0 1`;
`state.json` was created with `"version": 1` before quit.

## 4. Out of autonomous scope (operator only)

- Confirm the macOS job of `.github/workflows/ci.yml` is green on the CI provider.
- Subjective look-and-feel review of the main screen.
