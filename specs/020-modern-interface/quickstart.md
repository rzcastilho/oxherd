# Quickstart: Validate the Modern, Colorful Interface

**Feature**: `020-modern-interface`. Runs in the `autonomous` container (Linux, tmux, git, mise
toolchain from `.autonomous.toml`). Every step ends with an exit code; nothing needs a person.

## Prerequisites

```bash
mise install            # Rust 1.100.1 with rustfmt and clippy
tmux -V                 # tmux present (session tests use a private socket)
```

## 1. Gates (constitution, all stories)

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Expected: all four exit 0.

## 2. Story 1 — color roles (P1)

```bash
cargo test --lib ui::theme            # roles C1–C6, nearest-256, depth detection table
cargo test --lib ui::render::tests::roles
cargo test --lib launch               # depth wired from LaunchEnv, read once
cargo test --lib session_host::config # status-style per depth (FR-011)
```

Expected outcomes:

- Contrast guarantees of [contracts/theme-roles.md](./contracts/theme-roles.md) §1 pass at both
  depths and both themes.
- Five statuses take their roles; Waiting bold, Exited dim (US1-1); 256 depth draws only nearest
  indices (US1-2); `NO_COLOR` gives the four 014 pairs and no modifier (US1-3, SC-004).
- Every existing text-snapshot test is unchanged (SC-002): `git diff --stat main -- src/ui/render.rs`
  shows no edited expected-text literal in pre-existing tests (review aid; the gate is the test
  run itself).

## 3. Story 2 — chrome (P2)

```bash
cargo test --lib ui::render::tests::chrome
cargo test --lib ui::tests            # mouse hits after framed draws, modal swallows mouse
cargo test --test tui_e2e             # framed screen and click in a real private tmux server
```

Expected: [contracts/chrome.md](./contracts/chrome.md) §9 cases pass: header chips, rounded
corners, footer pill `BROWSE`, centered modals with `Danger` border on delete/stop, toast icons,
no chrome at 59×20, enlarge message below 30×6, clicks select the drawn row at 80×24 and 60×12.

## 4. Story 3 — two panes, cards, spinner (P3)

```bash
cargo test --lib ui::render::tests::two_pane
cargo test --lib store                # v14 load table and writes
cargo test --test state_store
cargo test --test settings            # animation toggled, saved, reloaded off
cargo test --test budgets             # SC-008: draw and attach budgets incl. two-pane 200×60
```

Expected: [contracts/two-pane.md](./contracts/two-pane.md) §8 and
[contracts/state-store.md](./contracts/state-store.md) §4 cases pass; spinner frames for 10 clock
values 100 ms apart match (SC-006).

## 5. Manual look (out of autonomous scope)

Optional, for an operator outside the run: start `COLORTERM=truecolor cargo run --release` and
`TERM=xterm-256color COLORTERM= cargo run --release`, in a dark and a light terminal. No task waits
on this step.

## Residue check

```bash
pgrep -f '[t]mux -L oxherd-t' && exit 1   # no test tmux server left behind
```
