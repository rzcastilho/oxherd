# Quickstart: Validate "Activate A Session With A Mouse Click On The Bottom Bar"

A validation guide for feature 028 (`specs/027-activate-a-session-with-a`). The design lives in [plan.md](./plan.md), [data-model.md](./data-model.md) and [contracts/](./contracts/). Every check is automated and needs no person (Constitution I).

## 0. Prerequisites

- Toolchain from `mise.toml` (Rust 1.100.1) and tmux on `PATH`. The container has tmux 3.3a; CI has 3.4 (ubuntu-latest) and ≥ 3.5 (macOS).
- Check the host version: `tmux -V`. Below 3.4, the click checks run their fallback branch (§3.4).

## 1. Mandatory gates

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

Expected result: every command exits 0.

## 2. Focused runs

```bash
cargo test --lib session_host::config      # MOUSE_SLOT, click binding, quote_word
cargo test --lib session_host::bar         # range markup per depth, hit areas
cargo test --lib session_host              # HostVersion::parse, probe keeps -V output
cargo test --lib ui::session_bar           # RegionToken / RegionTokens
cargo test --lib ui::                      # attached rigs: click switch, Mouse on/off per attach
cargo test --test architecture             # new mouse/click rule; terminal-mode rule unchanged
cargo test --test sessions                 # private host: list-keys, mouse option, token→handle
cargo test --test tui_e2e                  # real click (≥3.4) or fallback (<3.4)
cargo test --test budgets                  # attached idle CPU with Mouse on
```

## 3. Scenario map

### 3.1 Click switches (US1, FR-001, FR-002, FR-008, FR-012)

- **Unit**: the attached rig has three sessions and Mouse on. After the scripted client is switched to the third handle (the effect of the bound command), `App.attached` is the third session, no main-list frame was drawn, and Detach selects it.
- **Unit**: a render at Rgb, Indexed256 and Mono places `#[range=user|<tok>]` around entries 2 and 3 and not around entry 1 (the attached one).
- **Unit**: duplicate names get different tokens, each mapped to its own handle.
- **Real host, tmux ≥ 3.4**: the `tui_e2e` test sends `click_bytes(col, row)` on the third entry of the status row and waits until the status row shows the third session as the pill. It also checks that no main-list frame appeared in between.

### 3.2 Mouse off (US2, FR-005, FR-006, FR-007, SC-003)

- **Unit**: `host_config(.., HostMouse::Off)` equals the feature-026 chain, and `session_key_table(.., Off, clicks)` equals the feature-026 table.
- **Unit (ScriptedHost)**: attach with On, then with Off. `host_mouse()` records `[On, Off]`, and the last recorded table has no `MouseDown1Status`.
- **Real host**: after an attach with Off, `show -gv mouse` prints `off`, and `list-keys` has no `MouseDown1Status`.
- **State**: `tests/state_store.rs` passes unchanged (format v17).

### 3.3 Inert clicks (US3, FR-003, FR-004, SC-002)

- **Unit**: no range around the hints, the counters, the gaps, the attached entry, Exited, stopping, or non-Working Unassigned entries.
- **Real host, tmux ≥ 3.4**: clicks on the hints, the gap, a right button, a release, and Ctrl/Alt presses leave the attached session unchanged. Next session, Previous session and Detach still work afterwards.
- **Real host**: a binding whose token is not in the current bar does nothing. Run the bound command with a literal token in place of `#{mouse_status_range}` for a removed handle, and expect an unchanged session and no message in `show-messages`.

### 3.4 Version gate (FR-014, C-22)

- **Unit**: `HostVersion::parse` gives `3.3a` → (3,3), not clickable; `3.4` → clickable; `next-3.6` → clickable; `master`, `openbsd-7.5` and empty → `None`.
- **Unit (ScriptedRunner)**: when the probe output is `tmux 3.3a` and Mouse is on, the attach carries `HostMouse::Off` and the bars have no ranges.
- **Real host, tmux < 3.4 (the container)**: the `tui_e2e` click test asserts `mouse off`, no `MouseDown1Status`, and an unchanged attached session.

### 3.5 Pane and names (US4, FR-009, FR-010, FR-011, SC-004, SC-006)

- **Real host**: in `list-keys` output, the only mouse key in any table is `MouseDown1Status`, and only in `oxherd-*` tables.
- **Real host, tmux ≥ 3.4**: a fake agent enables mouse mode (writes `\e[?1000h\e[?1006h`) and records its input. A scripted press inside the pane reaches it. A fake agent without mouse mode receives nothing.
- **Unit and real host**: sessions named `a#b`, `#{x}`, `#[bg=red]` and `x;`, and an Unassigned host name with `|`, `]`, `,` and a space, all render as text. Their tokens are alphanumeric, and `has-session` through the quoted bound target succeeds for each.

### 3.6 Architecture and docs (FR-015, FR-016)

- `cargo test --test architecture` checks the new rule and the unchanged terminal-mode rule.
- The help-overlay snapshot shows the "Attached session" line about the click.
- `tests/release_docs.rs`, or a README check, finds the updated Mouse row.

## 4. Residue check

```bash
pgrep -af 'tmux -L' || echo "no private tmux servers left"
```

Expected result: no server left from the test run (Constitution: tests leave no residue).
