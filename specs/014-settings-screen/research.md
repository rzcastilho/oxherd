# Research: Settings Screen and Themes

**Feature**: `014-settings-screen` | **Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

The spec's clarification session settled the key, the value cycles, the saved-state format, the
limit text, and the "system" timing. The Technical Context of the plan had no `NEEDS
CLARIFICATION` left. This file records what the code already does, the design decisions (ST-01
to ST-16), and the assumptions taken in planning (A-ST1 to A-ST7). Each decision gives the choice,
the reason, and the alternatives that were rejected.

## What already holds today (read from the code on this branch)

| Fact | Where | Consequence for this feature |
|---|---|---|
| `Settings { bell_enabled }` is the only setting; `App.settings` is carried unchanged by every write of saved state. | `src/settings.rs`, `src/ui/mod.rs` (`App.settings`) | Extend the same struct with four fields; every existing write already carries it. |
| Saved state is version 8. Files of version 1 to 5 load with `{"bell_enabled": true}` inserted; version 6 to 8 must hold `settings.bell_enabled`. A newer version is `Newer` and left untouched. | `src/store/mod.rs` (`CURRENT_VERSION`, `load`, `StoredSettings`) | Bump to 9 and fill the four new fields with defaults for files of version 1 to 8 (ST-09). |
| Every write goes through `StateSink::save` → `write_atomic` (temp file, fsync, rename, owner-only mode). A `SaveError` says whether the rename committed. | `src/store/sink.rs`, `src/store/atomic.rs` | A settings change reuses the `commit` pattern: applied only when the save committed (ST-06). |
| `App::commit` / `commit_sessions` apply a change only on `Ok` or `committed`; otherwise `NotApplied(SaveError)`. | `src/ui/mod.rs` | `commit_settings` is the third copy of the same pattern. |
| The bell reads `self.settings.bell_enabled` at the moment `ring_bell` decides. | `src/ui/mod.rs` `ring_bell`, `src/status/bell.rs` | FR-010 holds as soon as `App.settings` holds the new value; no bell code changes. |
| The session limit is `Services.limit`, set from `const SESSION_LIMIT: usize = 10` in launch; compared with `sessions.live_count()` when the form opens and again on confirm. | `src/launch.rs`, `src/ui/mod.rs` `open_session_form`, `start_session` | Both comparisons read `App.settings.session_limit` instead; `Services.limit` and `SESSION_LIMIT` go (ST-11). |
| The limit text ends "…Stop or delete a session first; the limit will be adjustable in Settings in a later release." | `src/ui/mod.rs` `limit_line` | Replaced by the FR-016 text. |
| Main-screen keys come from `KeyBindings` (`Action` → `KeyChord`); `s` is free; `S` and Shift+`S` are Stop. | `src/ui/keys.rs` | Add `Action::Settings` on plain `s`. |
| The key summary is built per `SummaryState` by `KeyBindings::summary_for`. | `src/ui/keys.rs`, `src/ui/render.rs` `summary_state` | Add `s Settings` to the six browse summaries and two Settings states. |
| `Mode` is the single "what the keyboard does" enum; every key goes through `handle_key`; `Ctrl+C` force-quits from every mode before the mode match. | `src/ui/mod.rs` | Add `Mode::Settings(SettingsView)`; Ctrl+C is ignored in that mode (ST-04). |
| The run loop ticks (observation, bell, liveness) independently of the mode. | `src/ui/mod.rs` `run_with_screen` | FR-017 holds: Settings is only a mode. |
| `SessionForm::new` opens with `tool = 0` (the first installed session tool, `SESSION_TOOLS` order); `with_isolation` sets `isolated = available`. | `src/ui/form.rs`, `src/ui/mod.rs` `open_session_form`, `tool_choices` | Preselect the default tool's index; isolation starts at `available && default_isolation` (ST-12, ST-13). |
| `render` draws plain text with no colors; 65 snapshot assertions (`assert_buffer_lines`) compare symbols **and styles** of `render`'s output. | `src/ui/render.rs` tests, `src/launch.rs` and `src/ui/mod.rs` one each | Colors are painted by a separate pass after `render` (ST-02), so `render`'s snapshots stay as they are. |
| Rows already carry a selection marker (`> `) and status symbol + label (`◌ Starting`, `● Working`, `◆ Waiting`, `◇ Idle`, `○ Exited`). | `src/ui/render.rs` `session_line` | FR-009 holds without color; colors only reinforce. |
| `ToolLookup::installed()` scans `PATH` on every call. | `src/adapters/mod.rs` | Settings looks tools up when it opens and after a default-tool change, never per draw (ST-14). |
| `LaunchEnv.agent_env` already holds the whole process environment, captured once by `LaunchEnv::from_process`. | `src/launch.rs` | The terminal theme signal is read from it; no new `std::env` read (ST-03). |
| Architecture rules: no tool names (`ClaudeCode`, `Antigravity`, `claude_code`, `antigravity`) in production code outside `src/adapters/` and `src/sessions/mod.rs`; dependency set fixed to `ratatui`, `rustix`, `serde`, `serde_json`; `cfg(target_os` only in `platform.rs`. | `tests/architecture.rs` | Tool cycling goes through `SESSION_TOOLS` and `ToolId::parse`; no new crate; no platform code. |

## Decisions

### ST-01 — Two themes as xterm-256 indexed color pairs

- **Decision**: a theme is a fixed `Palette` of four roles, each one foreground/background pair of
  `ratatui::style::Color::Indexed(n)` with `n` in 16..=255 (the 6×6×6 cube and the grayscale ramp,
  whose RGB values are fixed by the xterm formula). Roles: `base` (all text), `selected` (the
  selected row of the list and of Settings), `summary` (the key summary row), `notice` (the notice
  rows). Values are in [contracts/theme.md](./contracts/theme.md) §1. Each pair is at least
  4.5:1 by the WCAG 2.x relative-luminance formula, computed by a unit test from the xterm RGB
  values.
- **Rationale**: FR-008 needs a contrast figure that a test can compute. Indices 16..=255 have
  known RGB values in every xterm-compatible terminal. 256-color support is near universal in
  terminals that run tmux.
- **Alternatives rejected**:
  - ANSI 16 colors (indices 0..=15, `Color::White` etc.). The user's terminal profile redefines
    them, so no contrast figure is knowable and SC-002 cannot be checked.
  - 24-bit `Color::Rgb`. Older macOS Terminal.app versions do not render it and fall back
    unpredictably; the indexed cube gives the same control over contrast.
  - Per-status colors. FR-009 allows them but does not ask for them; four roles keep the set
    small and every pair checkable (constitution VI, YAGNI).

### ST-02 — Colors are painted after `render`, not inside it

- **Decision**: `render::render` keeps drawing plain text and now returns a `PaintPlan` (which
  rows are the selected row, notice rows, and the summary row). A new pure function
  `theme::paint(buffer, area, &plan, palette)` sets `base` on every cell, then the role pair on
  the role rows. The run loop draws with `render` then `paint` inside one `terminal.draw`
  closure.
- **Rationale**: one pass guarantees that every cell holds a pair of the active palette
  (FR-008 "no pair outside the set") and that the agent's own styles never leak in. Keeping
  `render` plain keeps the 63 `render.rs` buffer snapshots unchanged; only two run-loop
  snapshots see colors (Changed checks in the plan).
- **Alternatives rejected**:
  - Styling each `Paragraph`/`Span` inside `render`. Every one of the 65 snapshots would change,
    and a missed widget would draw a default-style cell outside the palette.
  - A "no theme" palette for tests. It would be a third color set that production never uses,
    and tests would not check what users see.

### ST-03 — The terminal theme signal is `COLORFGBG`, read through an injectable source

- **Decision**: `trait ThemeSignal { fn read(&self) -> Option<Brightness> }` in
  `src/ui/theme.rs`. Production `ColorFgBg` holds the value of `COLORFGBG` taken from
  `LaunchEnv.agent_env` at launch. Parsing: take the last `;`-separated field; `0`–`6` or `8` →
  `Dark`; `7` or `9`–`15` → `Light`; anything else (absent, empty, non-numeric, `default`, above
  15) → `None`. `None` resolves to dark (FR-007, SC-006). The test fake `ScriptedSignal` returns
  a scripted answer and counts reads.
- **Rationale**: `COLORFGBG` is the light/dark signal that terminals expose without a round
  trip (rxvt, Konsole, iTerm2, and others set it). Reading it is pure, deterministic, and needs
  no tty I/O (constitution II). The `0–6, 8 = dark` rule is the one Vim and other terminal
  programs use.
- **Alternatives rejected**:
  - OSC 11 background-color query. It needs a write to the tty and a timed raw read. While the
    crossterm event reader runs (re-selecting "system"), the reply arrives as key events and would
    be typed into inputs. A timeout on a terminal that does not answer delays launch. Neither is
    deterministic in tests.
  - The OS appearance setting (`defaults read -g AppleInterfaceStyle`, desktop portals). It is
    the OS's preference, not the terminal's (INT-4), needs a process or D-Bus per platform, and
    adds `cfg` code.
- **Consequence**: the environment of a running process does not change, so re-reading on
  "system" returns the launch value. The spec's re-read rule is honored (the source is asked
  again), and a later, richer source can replace `ColorFgBg` behind the same trait.

### ST-04 — Settings is a full-screen `Mode`, keys handled by a pure view

- **Decision**: `Mode::Settings(SettingsView)`. `SettingsView { selected: SettingsItem, entry:
  Option<TextInput>, error: Option<String>, installed: Vec<ToolId> }`. `SettingsView::key(&mut self,
  key, &Settings) -> SettingsKey` handles movement and entry editing itself and returns an intent:
  `Close`, `Change(Settings)` (the next value to save), or `Nothing`. `App` applies `Change` through
  `commit_settings`. Ctrl+C does nothing while Settings is open (the spec says no key there quits;
  A-ST3).
- **Rationale**: same split as `SessionForm` (state and keys in `src/ui/form.rs`, drawing in
  `render.rs`). A pure view is unit-testable by feeding keys.
- **Alternatives rejected**: an overlay over the list. The clarification fixes "a full screen that
  replaces the list"; an overlay also fights for rows at 80×24.

### ST-05 — Key map of Settings

- **Decision** (FR-003): Up/`k`, Down/`j` move, no wrap. Enter or Space change the selected item:
  theme `system → light → dark → system`; bell and default isolation toggle; default tool steps
  through `SESSION_TOOLS` order (ST-10); session limit opens an entry prefilled with the current
  limit. In the entry: any printable character inserts (validated on Enter), Backspace deletes,
  Enter confirms, Esc cancels. Esc with no entry closes Settings. Every other key, including
  Ctrl+C and the main-screen letters, does nothing. Keys are matched with no modifiers except
  Shift for printable characters, like the existing text input.
- **Rationale**: FR-003 lists the keys exactly. Accepting any character into the entry and
  rejecting on Enter is what US3 scenario 5 tests ("abc" is rejected with a message), rather than
  silently dropping letters.

### ST-06 — A change takes effect only with its save

- **Decision**: `App::commit_settings(services, next: Settings) -> CommitOutcome`, the same shape
  as `commit`. `Applied` / `AppliedUnconfirmed`: `App.settings = next`, and when the theme changed,
  `App.theme` is re-resolved. `NotApplied(error)`: nothing changes; a `StateWrite` notice
  M-SET-SAVE says what failed, what was left unchanged, and what to do next
  ([contracts/settings-screen.md](./contracts/settings-screen.md) §5). Settings stays open on the
  old value.
- **Rationale**: FR-004 and the clarification "a change takes effect at once only together with
  its save". Reusing `SaveError.committed` keeps the existing rule that a renamed file is in force.

### ST-07 — "system" resolution timing

- **Decision**: `theme::resolve(choice, signal) -> Theme` is called at launch and in
  `commit_settings` when the committed theme is `System` (so on every selection of "system").
  Never on a timer. Settings shows the chosen value (`system`), never the resolved one.
- **Rationale**: FR-007 and clarification 3.

### ST-08 — Settings domain types live in `src/settings.rs`

- **Decision**: `Settings { theme: ThemeChoice, bell_enabled: bool, default_tool: Option<ToolId>,
  default_isolation: bool, session_limit: SessionLimit }`. `ThemeChoice { System, Light, Dark }`
  with `as_str`/`parse` and `next()`. `SessionLimit(u16)` with `parse(&str) -> Result<_,
  LimitError>` (1..=9999), `get() -> usize`, default 10. Defaults: system, on, `None`, on, 10.
- **Rationale**: the module already holds "what the user can configure"; the store keeps its own
  serde mirror (`StoredSettings`) as today.

### ST-09 — Saved-state format 9

- **Decision**: `CURRENT_VERSION = 9`. `StoredSettings` gains `theme: String`, `default_tool:
  Option<String>` (`present_or_null`, so an absent field is an error, not `None`),
  `default_isolation: bool`, `session_limit: u64`; all required in version 9. `validate` rejects
  an unknown theme, a tool id that `ToolId::parse` refuses, and a limit outside 1..=9999, with the
  messages in [contracts/state-store.md](./contracts/state-store.md) §2. Loading a version 1 to 8
  file writes the defaults of the four new fields into the `settings` object before
  deserializing (version 6 to 8 keep their `bell_enabled`). No rewrite on load.
- **Rationale**: FR-005 and clarification 10; the same insertion technique as the 3..=6 branch.
- **Alternatives rejected**: `#[serde(default)]` on the new fields. A version-9 file missing a
  field would load silently instead of being kept aside, against FR-005.

### ST-10 — Default tool cycle and display

- **Decision**: the cycle is `SESSION_TOOLS` order (Claude Code, Antigravity), wrapping. From
  `None` the first change stores the tool after the one shown as "(automatic)"; with no tool
  installed it stores the first supported tool. Display: `<name> (automatic)` while `None` and a
  tool is installed; `unavailable (no supported tool is installed)` while `None` and none is;
  `<name>` for an installed chosen tool; `<name> (not installed)` otherwise.
- **Rationale**: FR-011 and clarifications 5 and 9. Using `SESSION_TOOLS` and `ToolId` keeps tool
  names out of `src/ui/` (architecture rule).

### ST-11 — The limit moves from `Services` to `Settings`

- **Decision**: remove `Services.limit` and `SESSION_LIMIT`. `open_session_form` and
  `start_session` compare `live_count()` with `self.settings.session_limit.get()`. The M-S-LIMIT
  text is the FR-016 sentence.
- **Rationale**: FR-014; one source of truth. A lower limit only blocks the form (FR-015); no code
  path stops sessions on a limit change.

### ST-12 — Default tool preselection in the form

- **Decision**: `SessionForm::with_tool(id: Option<ToolId>)` sets `tool` to the index of `id` in
  `tools` when present, else keeps 0 (the first installed tool). The form never writes settings.
- **Rationale**: FR-011, US4 scenarios 1, 2, 6, 7.

### ST-13 — Default isolation at form open

- **Decision**: `SessionForm::with_isolated_default(on: bool)`: `isolated = isolation_enabled() &&
  on`, applied only when the form opens (`open_session_form`), not on the reopen path after a
  creation failure (that keeps what the user set).
- **Rationale**: FR-012 and US4 scenarios 3 to 5.

### ST-14 — Tool presence in Settings is looked up on open and after a tool change

- **Decision**: `SettingsView.installed` holds the installed session tools found when Settings opens,
  refreshed after each default-tool change. No lookup during draw.
- **Rationale**: `ToolLookup::installed()` scans `PATH`; per-draw scans would cost key budget
  (SC-009).

### ST-15 — Messages

- **Decision**: M-S-LIMIT (FR-016 exact text), M-SET-LIMIT (invalid entry, inline in Settings),
  M-SET-SAVE (save failed, notice). Texts in
  [contracts/settings-screen.md](./contracts/settings-screen.md) §5.
- **Rationale**: NFR-5.6 / constitution VII three-part messages.

### ST-16 — Layout at 80×24 and below

- **Decision**: Settings replaces the list area. Lines: a title `Settings`, a blank line, five
  item lines (`> ` marker, label padded to 18 columns, value), a blank line, the entry error line
  when present. Notices and the key summary keep their rows. Lines are clipped at the width,
  never wrapped; when rows are short the selected item is kept visible by scrolling the five
  items.
- **Rationale**: FR-018; 10 rows of content fit in 24 rows with room for notices.

## Assumptions taken in planning

- **A-ST1 — Signal source**: `COLORFGBG` is the only terminal signal read; terminals that do not
  set it resolve "system" to dark. Whether a given real terminal sets it is operator work (Out of
  autonomous scope).
- **A-ST2 — Colors**: the palette values in [contracts/theme.md](./contracts/theme.md) are the
  plan's design choice (spec A-3). Only contrast, the symbol-and-label rule, and the dark fallback
  are fixed by the spec.
- **A-ST3 — Ctrl+C in Settings**: does nothing (the clarification "no key there quits the
  manager"). Esc then `q` quits. Rejected: keeping the global force-quit, which contradicts the
  clarification.
- **A-ST4 — Notices on Settings**: a notice stays on its existing dismissal rule; the `s` key
  dismisses next-key notices exactly as every browse key does today.
- **A-ST5 — Entry contents**: any printable character may be typed; validation happens on Enter
  (US3 scenario 5). Leading zeros are accepted (`007` is 7).
- **A-ST6 — Summary placement**: `s Settings` is placed just before `q Quit` in each browse
  summary. Summaries that are wider than the terminal are clipped as today.
- **A-ST7 — No `NO_COLOR` handling**: not in the spec (FR-019 fences scope). Status stays readable
  without color either way.
