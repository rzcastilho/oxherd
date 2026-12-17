# Implementation Plan: Modern, Colorful Interface

**Branch**: `feature/020-modern-interface` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/020-modern-interface/spec.md`

## Summary

The terminal interface moves from four gray pairs to thirteen semantic color roles drawn at full
RGB, at the nearest xterm-256 index, or as today's grays (`NO_COLOR`). Statuses, project names,
metadata, flags and keycaps take roles (Story 1, text unchanged). From 60×12 the screen gains a
header bar with status chips and the version, a rounded list pane, a footer mode pill, centered
rounded modals over the dimmed list, and toast notices with level icons (Story 2). From 100
columns the list becomes a Projects sidebar and a Sessions pane of two-row cards with a preview box,
and a Starting session shows a braille spinner when the new `animation` setting is on (Story 3,
saved state v14).

Technical approach (research MI-01 … MI-20):

1. **Spans, not styled text** (`src/ui/theme.rs`, MI-01): `render` keeps drawing plain text and
   adds `StyledSpan`s to `PaintPlan`; `paint` applies the depth. Contract 014 P2 holds, so text
   snapshots stay the SC-002 proof.
2. **Roles and depth** (MI-02, MI-03, MI-06): `Role` (13), `RolePalette` RGB constants per theme,
   `ColorDepth::detect` from `LaunchEnv.agent_env` once at launch, `ResolvedPalette` built per
   theme change with nearest-256 indices; `Mono` reuses the 014 four-pair painting unchanged.
3. **Keycap ink** (MI-04): keycaps and the mode pill draw `Background` on `Accent` (see A-MI1).
4. **Tiers** (MI-07): `TooSmall` / `Compact` / `Framed` / `TwoPane` from the size on each draw;
   `render` = tier chrome around `render_content` (today's layout on any `Rect`).
5. **Chrome** (MI-08 … MI-12): header, rounded pane with `▌` edge, modals (short / long sizes,
   danger border for delete/stop), footer pill from `summary_segments`, toasts with icons from
   `NoticeKind::level()`.
6. **Two panes** (MI-13): same selection model and tree order; per-pane offsets; preview box in
   `AltSurface`.
7. **Mouse** (MI-14): hits by column and row on drawn content rects; per-pane wheel; modals
   swallow every mouse event (unchanged rule).
8. **Spinner** (MI-16): frame from the injected `PollTimer`; no new wake-up.
9. **Animation setting** (MI-17): `Settings.animation`, Settings item, store v14.
10. **tmux status line** (MI-18): `status_style(theme, depth)`.

No new crate, no `unsafe`, no new `cfg`, no network, no new log content.

Assumptions taken in planning (conservative options; alternatives in [research.md](./research.md)):

- **A-MI1**: keycap and mode-pill text use the `Background` role on `Accent`, not the `Text` role
  the spec first named in FR-008 and FR-013 (spec amended after `/speckit-analyze`). FR-005 (4.5:1 everywhere) and FR-007 (accent names on the
  background) cannot both hold with text-role ink in either theme (proof in MI-04). The spec now
  says "background role"; the plan follows FR-005, which every acceptance check measures.
- **A-MI2**: tests construct `App` with `ColorDepth::Mono`; production uses the detected depth.
  Existing 014 themed tests stay valid as the monochrome proof (MI-15).
- **A-MI3**: existing text-snapshot helpers in `render.rs` move to `render_content`, so their
  expected text is untouched; tests that assert screen rows through the full `render` or mouse
  rows through `run_with_screen` are updated in Story 2 to the framed geometry, or sized below
  60×12 where chrome is not their subject (MI-15).
- **A-MI4**: mode pill labels are the fixed table of data-model §6 (`INPUT`, `CONFIRM`, …); the
  spec lists only `BROWSE`, `NEW SESSION`, `SETTINGS` as examples.
- **A-MI5**: Sessions-pane scrolling is in rows (3 per notch, as the spec says); a card is
  "visible" only with both rows in the window.
- **A-MI6**: `animation` is required in a version-14 file (absent → damaged), following the
  precedent that each version requires its settings fields; versions 1–13 load with `true`.
- **A-MI7**: the Animation item sits between Bell and Default tool in Settings.
- **A-MI8**: Starting chips in the header and the Projects counts keep the static `◌`; only status
  rows and cards animate (recorded in spec Clarifications).

## Technical Context

**Language/Version**: Rust 1.100.1 (stable, pinned in `mise.toml`), edition 2024,
`rust-version = "1.100"`

**Primary Dependencies**: ratatui 0.30 (crossterm backend; `Block`, `BorderType::Rounded`,
`Clear`, `Color::Rgb`, `Modifier`, `TestBackend`), serde / serde_json, rustix. No new crate.

**Storage**: `~/.oxherd/state.json`, saved-state format v13 → v14 (`settings.animation`), atomic
write unchanged.

**Testing**: `cargo test --all-targets`: unit tests with ratatui `TestBackend`, `FakeTimer`,
`ScriptedSignal`, `ScriptedHost`; integration tests in `tests/` with private tmux sockets and temp
dirs; `tests/budgets.rs` for SC-008.

**Target Platform**: Linux and macOS terminals (macOS through CI only).

**Project Type**: single-binary terminal application (library crate + `main.rs`).

**Performance Goals**: constitution budgets unchanged: key feedback ≤ 100 ms, interactive ≤ 1 s with
10 sessions, idle CPU < 2 %; no added draw or wake-up (SC-008).

**Constraints**: color never carries meaning (FR-010); one launch-time env read (FR-002); every
acceptance criterion automated (Principle I); deterministic time through injected timers.

**Scale/Scope**: about 10 sessions typical; one 13-role palette per theme; 13 modal modes (11 screens; the 5 `Confirm*` modes share one look);
three tiers; ~3 new test modules in `render.rs`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Autonomous-executable | Every FR and SC maps to a unit or integration test (contracts §Tests). The visual review is listed under Out of autonomous scope, not as a task. | Pass |
| II. Test-first, deterministic | Rendering checked on `TestBackend`; spinner from `FakeTimer`; depth from injected env; contrast computed, not judged. | Pass |
| III. Sessions outlive the manager | Only `session_host` sends the status-style push (unchanged path). State v14 written atomically by the existing sink. | Pass |
| IV. Isolated, safe workspaces | Not touched. | Pass |
| V. Self-contained adapters | Not touched; status values unchanged. | Pass |
| VI. Local, private, minimal | No network, no telemetry, no new crate; env values only read for depth, never logged. Scope fenced by the spec. | Pass |
| VII. Portable, disciplined Rust | No `unsafe`, no `unwrap`/`expect` in library code, no platform `cfg`; glyphs one column on both OSes (spec assumption). | Pass |
| Gates | `cargo fmt --check`, clippy `-D warnings`, `cargo test --all-targets`, `cargo build --release` (quickstart §1). | Pass |

Post-design re-check (after Phase 1): unchanged, all pass. A-MI1 was a spec wording deviation, not a
constitution deviation; the spec was amended after `/speckit-analyze`.

## Project Structure

### Documentation (this feature)

```text
specs/020-modern-interface/
├── plan.md              # This file
├── research.md          # MI-01 … MI-20
├── data-model.md        # Types, fields, saved state v14
├── quickstart.md        # Validation run
├── contracts/
│   ├── theme-roles.md   # Roles, depth, painting, status line (amends 014 theme.md)
│   ├── chrome.md        # Tiers, header, pane, modals, toasts, footer, hit geometry
│   ├── two-pane.md      # Projects/Sessions panes, cards, preview, wheel, spinner
│   └── state-store.md   # Version 14, animation setting
├── checklists/
└── tasks.md             # /speckit-tasks output (not created here)
```

### Source Code (repository root)

```text
src/
├── settings.rs              # + Settings.animation
├── launch.rs                # ColorDepth::detect wired from LaunchEnv; App.depth
├── store/mod.rs             # CURRENT_VERSION 14, StoredSettings.animation, load table
├── session_host/config.rs   # status_style(theme, depth)
└── ui/
    ├── theme.rs             # Role, RolePalette, ColorDepth, ResolvedPalette, StyledSpan, paint
    ├── render.rs            # Tier, render_content split, header, panes, modals, toasts,
    │                        # footer pill, two-pane, cards, spinner; mod roles/chrome/two_pane
    ├── keys.rs              # SummarySegment, summary_segments (summary_for joins them)
    ├── mouse.rs             # column-aware intents, DrawnList left/width, DrawnPanes, per-pane scroll
    ├── settings_screen.rs   # SettingsItem::Animation
    ├── testing.rs           # assert_contrast, depth-aware themed draw helper
    └── mod.rs               # App fields (depth, palette, pane offsets), NoticeKind::level,
                             # mouse routing, theme-change palette rebuild
tests/
├── tui_e2e.rs               # framed screen + click through a private tmux server
├── state_store.rs           # v13 → v14
├── settings.rs              # animation persisted
└── budgets.rs               # two-pane draw budget
```

**Structure Decision**: single crate, as today. All drawing stays in `src/ui/render.rs`, all color
in `src/ui/theme.rs`, hit geometry in `src/ui/mouse.rs`; no new module except test helpers in
`testing.rs`. Delivery order follows the stories: P1 (theme.rs, spans, keys segments, launch,
config, roles tests) → P2 (tiers, chrome, mouse geometry, test migration) → P3 (two-pane, spinner,
setting, store v14).

## Out of autonomous scope

- A person's look at the new design in a real truecolor terminal and a 256-color terminal, in both
  themes (quickstart §5). No task waits on it.

## Complexity Tracking

No constitution violation; table empty.
