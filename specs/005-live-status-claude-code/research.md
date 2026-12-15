# Research: Live Status for Claude Code Sessions

**Feature**: `005-live-status-claude-code` | **Date**: 2026-12-14 | **Plan**: [plan.md](./plan.md)

Each decision is numbered `L-xx` so tasks, contracts, and code comments can cite it. Facts marked
**verified** were checked in the build container (tmux 3.3a, Linux) while writing this plan.

Technical Context carried no `NEEDS CLARIFICATION` after the spec's clarification session; the
items below settle the choices the spec delegates to the plan ("Cues", "Marker text", glyphs,
column order, session host calls, sample format) and record best-practice decisions for each
integration (tmux screen capture, text sanitizing, display width).

---

## L-01 — How the visible screen is read from tmux

**Decision**: One new gateway method, `SessionGateway::screens(&self, handles: &[Handle]) ->
Screens`, runs **one** tmux client invocation that chains, for each handle,
`display-message -p -t =<handle>: '#{session_name} #{pane_height}'` followed by
`capture-pane -p -t =<handle>:` (separated by tmux's `;` argument). No `-e` (no escape
sequences), no `-S`/`-E` (visible screen only, never scrollback), no `-J` (screen rows as shown).

**Rationale**:

- **Verified**: `capture-pane -p` prints exactly `pane_height` lines, trailing empty rows
  included, so the output is framed by the preceding `display-message` line. The framing is
  forgery-proof: a screen row can never contain a newline, so agent output cannot fake a frame
  header or shift the next pane's lines.
- **Verified**: in tmux 3.3a a failing command in the chain (`can't find session`) stops the
  chain and the client exits 1. The call is therefore made only for handles the same tick's
  listing showed alive (L-02); a pane that ends in between makes the whole capture fail, which is
  a failed observation (FR-009) and is retried 500 ms later.
- The visible screen is bounded by the pane size, so retained data cannot grow with output volume
  (FR-023, SC-008). The parser additionally caps rows (`MAX_ROWS = 500`) and characters per row
  (`MAX_COLUMNS = 1000`) so a misbehaving host cannot make it allocate without bound.

**Alternatives considered**:

- One `capture-pane` process per session: host calls grow with the session count, contradicting
  FR-023's bounded-calls rule.
- `pipe-pane` streaming output to a file or FIFO: writes agent output to disk (FR-024 forbids it)
  and requires a terminal emulator inside oxherd to rebuild the screen.
- `capture-pane -e` and our own rendering: needs a VT parser; plain capture already gives the
  rendered text.
- A unique sentinel line between panes: needs randomness (no new crate) and is still forgeable
  in principle; the height-framed format is not.

## L-02 — Observation tick and its host-call budget

**Decision**: The 003 poll becomes the observation tick. `SessionTiming.poll` changes from 1 s to
**500 ms** (FR-009, Assumptions "Observation window"). Each tick makes:

1. `liveness()` — the 003 `list-panes -a` call, unchanged (one call);
2. `screens(alive)` — L-01, only when at least one non-Exited session is alive (one call).

So a tick makes **at most 2** host calls whatever the session count (FR-023; asserted with the
fake host for 1 and 10 sessions). The schedule runs while any session is non-Exited or a stop is
in progress (003's `has_live_work` widened from "Working" to "not Exited").

**Rationale**: liveness stays definitive for Exited (US3-7) and keeps its 003 parser; the capture
call never needs to guess which panes exist. Two short tmux client runs per 500 ms is the cheapest
bounded design that still uses only the public tmux CLI.

**Alternatives considered**: folding the listing into the capture chain (one call) — a pane
ending between ticks would fail the whole chain and lose liveness for that tick too; keeping a
1 s poll with a 1-observation hold — violates the spec's two-observation hold.

## L-03 — Unchanged screens are not re-classified

**Decision**: Per session the observer keeps a 64-bit hash (`std::hash::DefaultHasher`) of the
sanitized screen rows. An equal hash reuses the previous verdict and counts as an observation
toward the hold (FR-009, clarification on observation cost).

**Rationale**: classification is the only per-session CPU cost besides parsing; idle sessions
have static screens. A hash keeps per-session memory constant.

**Alternatives considered**: tmux `#{window_activity}` to skip captures — one-second resolution
and per-window, so a change could be missed; keeping the whole previous screen for comparison —
more memory for the same answer.

## L-04 — Hold (debounce) and lifecycle filter

**Decision**: A pure state machine in `src/status/` per session (data-model "Status tracker"):

- `pending: Option<(Verdict, count)>`. A verdict different from the displayed one starts
  `count = 1`; the next equal verdict makes `count = 2` and the change is applied. A different
  verdict replaces the pending one with `count = 1`.
- Exited from liveness applies at once, with no hold, and is terminal.
- `Undecidable` maps to: Starting stays Starting; otherwise Working with `low_confidence = true`.
- Nothing returns to Starting; a decided Idle/Working/Waiting leaves Starting.
- A failed observation (liveness `Unknown`, or capture failure) clears `pending` for the affected
  sessions and changes nothing displayed.
- A gap between ticks longer than 5 observation intervals on the wall clock (machine sleep, L-12)
  also clears `pending`.
- Displayed `since` (wall-clock seconds) changes only when the displayed **status** changes;
  gaining or losing the low-confidence marker keeps it (FR-010).

**Rationale**: counting observations instead of measuring time makes the hold deterministic under
the injected `PollTimer` and makes "two consecutive observations 500 ms apart" literal. Worst-case
delay: change just after a tick → seen at +0.5 s, confirmed at +1.0 s, drawn on the same loop
iteration → within FR-004's 2 s.

**Alternatives considered**: time-based hold (`now - first_seen >= 1 s`) — depends on tick jitter
and needs a second clock in tests; asymmetric holds (instant Waiting) — the spec fixes one hold
for every verdict.

## L-05 — Tool adapter contract (classification and readiness)

**Decision**: Extend the existing `AgentTool` trait (`src/adapters/mod.rs`) with one method:

```rust
fn classify(&self, screen: &ScreenText) -> Option<Classification>;
```

`None` means "this tool has no detection" (Antigravity in this slice): the tracker shows Working
with `?` from the first observation (FR-012). `Classification { verdict, confidence, question }`
where `verdict` is `Detected(Working | Waiting | Idle)` or `Undecidable`, `confidence` is
`Confident` or `Low`, and `question` is the row index of a Waiting dialog's question line.
Readiness is the Idle verdict (Claude Code is ready for input exactly when its empty input frame
shows with no activity and no dialog). Launch stays `command()`. Exited is never produced by
`classify`: it comes from liveness, which is common to every tool.

`ToolId::adapter(self) -> &'static dyn AgentTool` maps a stored tool id to its adapter, so the
tracker never names a concrete tool. A `ScriptedTool` fake (`#[cfg(test)]`, plus a public
`FakeDetection` used by integration tests) answers from a map of screen text to classification
(FR-008).

**Rationale**: one trait, one place per tool (Constitution V); adding Antigravity later means
implementing `classify` in `antigravity.rs` and nothing else.

**Alternatives considered**: a second trait `StatusDetector` — two traits per tool contradict
"single shared Rust trait"; regex-based cue tables in data files — needs the `regex` crate and
moves logic out of the adapter.

## L-06 — Claude Code cues

**Decision**: The Claude Code adapter (`src/adapters/claude_code.rs`) decides from the sanitized
visible rows only, looking at the **bottom zone** (the last 14 non-empty rows; transcript text
above it is ignored so old dialogs or quoted text cannot trigger a cue). Three cues, defined in
[contracts/tool-adapter.md](./contracts/tool-adapter.md):

| Cue | Shape (plain text after sanitizing) |
|---|---|
| **Activity** (Working) | A row containing `esc to interrupt` (ASCII case-insensitive), or a row whose first non-space character is a spinner glyph (`·` `✢` `✳` `✶` `✻` `✽` `*`) followed by one space, a word, and `…` |
| **Dialog** (Waiting) | ≥ 2 consecutive option rows `N. text` numbered 1, 2, … (optional `│` border, optional `❯` pointer), exactly one carrying `❯`, with a **question line** ending in `?` among the 4 non-empty rows above the first option |
| **Ready frame** (readiness / Idle) | An empty prompt row — `>` or `❯` followed by nothing or by the placeholder `Try "…"`, optional `│` borders — directly between two frame rows (rows made only of box-drawing characters and spaces, at least 10 box characters), within the last 8 non-empty rows |

Verdict: Activity and Dialog together → **Undecidable** (conflicting cues, US3-3). Dialog and
Ready frame together → Undecidable (Claude Code replaces the input with the dialog, so both at
once is an unknown shape). Activity alone or with Ready frame → **Working** (Claude Code keeps
the input frame visible while it works). Dialog alone → **Waiting**, question row recorded.
Ready frame alone → **Idle**. Nothing → **Undecidable**. Every decided verdict is `Confident`;
`Undecidable` is `Low`.

The ready frame is a readiness signal, not a competing status cue: Claude Code shows its input
frame while working, so treating it as an Idle cue would make every working screen "conflicting".
This is how the spec's Assumption "Confidence: exactly one status's cues" is applied (recorded in
Complexity Tracking).

Login, theme, and onboarding pickers end their prompt with `:` (for example `Select login method:`)
and therefore are not dialogs: they stay Undecidable, so a launching session stays Starting and
gets `slow start` (US4-4). The folder-trust question ends with `?` and is a dialog: Waiting at
startup (US4-3).

**Rationale**: the cues use text Claude Code renders in plain capture and that has been stable
across releases (the interrupt hint, numbered option lists with the `❯` pointer, the framed input
row). Requiring a `?` question line and a contiguous numbered list makes a false Waiting need
several coincidences. The bottom-zone limit keeps transcript text out of classification.

**Uncertainty (flagged)**: the exact glyphs and texts of the Claude Code release the user runs
cannot be checked in the container (no real Claude Code, constitution I). The samples are authored
reproductions; if Claude Code changes its screens, the conservative fallback is Working `?`
(FR-010) and the fix is confined to `claude_code.rs` plus its samples. Re-recording against a real
installation is listed under "Out of autonomous scope".

**Alternatives considered**: reading Claude Code's hooks, transcript files, or `--output-format`
streams — forbidden by FR-007; detecting Idle from "no output change for N seconds" — confuses a
long-thinking agent with a finished one.

## L-07 — Recorded samples: location and format

**Decision**: `tests/samples/claude_code/<name>.screen` (plain visible screen) and
`<name>.raw` (same screen with escape sequences, for sanitizing). Each file starts with a header,
then a `---` line, then the screen rows:

```text
claude-code-version: 2.0 (authored reproduction)
expect: waiting
confidence: confident
question: Do you want to proceed?
---
<screen rows>
```

`question:` is required when `expect: waiting` and forbidden otherwise. In `.raw` files, escape
and control bytes are written as `\x1b`, `\x07`, `\r`, `\t`, `\\` and decoded by the test loader,
so samples stay reviewable text. The test `tests/detection_samples.rs` loads every sample, fails
on a missing header field, classifies it with the real `ClaudeCode` adapter, and compares
verdict, confidence, and (Waiting) question text. Set: starting-blank, starting-welcome-loading,
starting-login, starting-trust (expect waiting), working-thinking, working-tool, working-with-input,
waiting-permission-bash, waiting-permission-edit, waiting-question, waiting-choice-plan, idle-empty,
idle-placeholder, unrecognized-updated-layout, conflicting-activity-and-dialog, blank-redraw, and
a `.raw` twin for at least working, waiting, and idle.

**Rationale**: matches the spec's clarification (three required fields, plain + raw variants,
authored captures); text files diff and review well; escape notation avoids invisible bytes in
the repository.

**Alternatives considered**: storing raw bytes — invisible in review and editors; embedding
samples as Rust string literals — the spec requires samples "stored in the repository" as
evidence, and separate files are easier to re-record.

## L-08 — Sanitizing agent text (FR-016)

**Decision**: `src/status/sanitize.rs` — a small state machine applied to every captured row
before hashing, classification, and preview: removes `ESC` sequences (CSI `ESC [ … final`, OSC
`ESC ] … BEL|ST`, DCS/SOS/PM/APC `ESC P|X|^|_ … ST`, two-byte `ESC x`), C1 controls
U+0080–U+009F (including 8-bit CSI U+009B and OSC U+009D with their bodies), C0 controls
U+0000–U+001F, and DEL U+007F. TAB becomes one space. Nothing else changes (printable Unicode,
including wide and combining characters, passes through).

**Rationale**: plain `capture-pane` output should already be free of sequences, but the preview
is the only place agent text reaches the manager's terminal, so it is cleaned unconditionally
(defense in depth) and verified with the `.raw` samples and injected sequences (SC-009).

**Alternatives considered**: the `strip-ansi-escapes`/`vte` crates — a new dependency for ~80
lines of code (Constitution VI); relying on ratatui to drop control characters — not a documented
guarantee.

## L-09 — Display width and grapheme-safe truncation

**Decision**: Widths come from ratatui's `Span::width` (unicode-width, already used by 001–004).
Truncation walks **grapheme clusters** via ratatui's `Span::styled_graphemes`, which segments with
unicode-segmentation internally, so a wide character, a combining sequence, or an emoji ZWJ
sequence is never split (FR-021). The existing `truncate_name` in `src/ui/render.rs` is rewritten
on graphemes and reused for names, branches, and preview lines.

**Rationale**: no new crate (the architecture test `dependencies_are_exactly_the_planned_set`
stays as is); width measurement does not depend on the platform.

**Alternatives considered**: adding `unicode-segmentation` as a direct dependency — the same code
is reachable through ratatui; char-by-char truncation (current code) — splits combining and ZWJ
sequences.

## L-10 — Status glyphs and row layout

**Decision**: Symbols (all single-column, distinct, from the Geometric Shapes block, readable in a
plain terminal): Starting `◌` U+25CC, Working `●` U+25CF (003), Waiting `◆` U+25C6, Idle `◇`
U+25C7, Exited `○` U+25CB (003). Row:

```text
<marker>    <symbol> <label>[ ?| slow start]  <name>  <tool>  <location>[  stopping…]  <time>
```

Narrowing (FR-020) for every row: drop `  <time>`, then `  <tool>`, then `  <location>`; then cut
the name down to `…`; then the paragraph clips. Status, label, `?`/`slow start`, name, and
`stopping…` are never dropped. This replaces 004's two narrowing orders (research W-20) with the
spec's single order.

**Rationale**: the time column is last because it is dropped first; `stopping…` stays next to the
location as in 003/004. One order for all rows is what FR-020 states.

**Alternatives considered**: colored dots — FR-002 forbids color-only signals (rendering stays
plain text); emoji — double width and platform-dependent fonts.

## L-11 — Preview placement and size

**Decision**: The preview rows are drawn directly under the selected session row, indented 8
spaces, each line cut with `…` to the list width. Height = `min(wanted, free)` where `wanted` is
the preview's line count (≤ 3, or ≤ 5 for Waiting) and `free = list_height − visible_rows`
(rows of headers and sessions). When `free = 0`, no preview is drawn. Lines are dropped from the
bottom first, so a Waiting question line stays (FR-017). The selected row stays on screen because
the preview only uses free rows; scrolling is unchanged.

The preview text is computed at observation time and kept per live session (≤ 5 lines, each ≤
1000 characters): `tail` = last 3 non-empty rows; `question` = from the adapter's question row,
it and the following non-empty rows up to 5. Which one is shown depends on the **displayed**
status (Waiting uses `question` when present, otherwise `tail`). Rows made only of spaces and
box-drawing characters count as empty. Previews are kept for every live session so a selection
change draws at once (edge case "selected session changes quickly").

**Rationale**: the literal reading of FR-017 ("shrinks … before any row is hidden"); at 80×24 with
10 sessions the preview still gets its rows (SC-005, SC-006).

**Alternatives considered**: letting the preview push rows off screen — contradicts FR-017;
capturing only the selected session — preview would lag a selection change by up to 500 ms.

## L-12 — Clocks, time in status, sleep

**Decision**: Time in status uses the injected wall `Clock` (`services.clock`, seconds since the
epoch, as `created_at` does): `elapsed = now.saturating_sub(since)`, so a clock moving backward
shows `0s` (edge case). Format: `<n>s` < 60 s, `<n>m` < 3600 s, `<n>h` < 86 400 s, else `<n>d`,
integer division. The observation schedule uses the injected monotonic `PollTimer` (003). The
tracker keeps the wall time of the last tick; a gap of more than 5 intervals (2.5 s) clears every
pending hold (machine sleep, FR-026). `slow start` = displayed Starting and `now − since > 30 s`.

Time in status is redrawn every tick (the loop already redraws after a tick), so `45s` advances
at the observation rate; no extra timer.

**Rationale**: `Instant` does not advance during suspend on Linux or macOS, so the wall clock is
the only one that sees a sleep; using it only to clear holds is safe under clock jumps.

**Alternatives considered**: a third "suspend-aware" clock — platform-specific code for little
gain.

## L-13 — Saved state version 5

**Decision**: `CURRENT_VERSION = 5`. Each session gains `status_since` (unsigned integer seconds
or `null`; required in v5, like `workspace` in v4). `status` accepts `starting`, `working`,
`waiting`, `idle`, `exited` for every version ≥ 3 (one validation rule). Version 3 and 4 files
load with `status_since = null` and are not rewritten until the first change. The low-confidence
flag, previews, hashes, and screens are never saved. Writes: at most one per tick, and only when
some displayed status changed (Exited from liveness and detected changes share the write). A
failed write keeps statuses in memory and raises the 003 `StateWrite` notice M-S-SAVE-STATUS.

On launch, each session shows its saved status and `status_since` (or `created_at` for Starting
when absent; otherwise the first observation) until a verdict holds; Exited from the launch
reconciliation (003 step 5b) is applied at once. When the first held verdict equals the saved
status, `since` stays the saved one (US6-2); otherwise it becomes the wall second at which the
new status was first observed (data-model "Status tracker").

**Rationale**: FR-025 and the clarification on saved-state format; mirrors the 004 version bump.

**Alternatives considered**: saving the monotonic instant — meaningless after relaunch; saving
the preview for a faster first draw — FR-024/FR-025 forbid it.

## L-14 — The jump key `w`

**Decision**: `Action::NextWaiting` bound to plain `w`, label `Next waiting`. Search order is
`App::list_order()` — every session in list order regardless of folding (headers then sessions,
the order `visible_rows` uses with all groups unfolded). Start after the current selection (a
header starts before its first session; nothing selected starts at the top), wrap once, take the
first Waiting session; unfold its project (saved through the 002 fold commit, like `f`) and
select it. Only Waiting session already selected → nothing, no notice. No Waiting session →
notice `No session is waiting.` (kind `Session`, cleared at the next key other than Quit).
Summaries `Browse`, `BrowseWorking` (renamed `BrowseRunning`), `BrowseExited` get the prefix
`w Next waiting  ` while any session is Waiting.

**Rationale**: FR-018/FR-019; unfolding persists like every fold change (002).

**Alternatives considered**: unfolding without saving — the next save would silently persist it
anyway and 002 saves every fold change.

## L-15 — Antigravity and unknown tool ids

**Decision**: `Antigravity::classify` returns `None` (no detection). `SESSION_TOOLS` stays Claude
Code only, so no Antigravity session can be created. An unsupported tool string in saved state
keeps 003's rule (the file is damaged and set aside); the "unknown tool" edge case is therefore
reached in this build only through a tool whose adapter has no detection, and is tested with the
fake no-detection tool in the status-tracker unit tests and through `App` with that fake injected
as `Services.adapter`. Spec FR-012 and its "Unknown tool id" edge case state the same rule.

**Rationale**: reopening the 003 load-classification contract for an unreachable case would
change damaged-state behavior other slices test; the spec's required behavior (Working `?`, never
Starting, liveness decides Exited) is implemented once in the tracker for any tool without
detection. Recorded in Complexity Tracking.

**Alternatives considered**: a `ToolId::Unknown(String)` variant loaded from state — changes 003
validation and the session creation paths for no reachable benefit.

## L-16 — Processor and memory budget verification

**Decision**: Extend `tests/budgets.rs` `ten_sessions_idle_cpu_under_two_percent` to run with the
500 ms observation tick and 10 live fake-agent sessions showing an idle screen on a real
throwaway tmux server, measuring the manager thread's CPU ticks over the window (existing method,
`/proc`, Linux only; skipped with a message elsewhere). Deterministic stand-ins that always run:
host calls per tick equal for 1 and 10 sessions (fake host), and `retained_bytes()` of the
observer equal after a 1 MB and a 100 MB capture (SC-008). tmux child-process CPU is not the
manager's own CPU and is not counted (FR-023 says "the manager's own processor use").

**Rationale**: reuses the 003 budget approach the spec points to ("existing budget-test
approach"); the bounded-work assertions stand in where timing is noisy.

**Alternatives considered**: a `getrusage(RUSAGE_CHILDREN)` budget including tmux clients — not
what FR-023 measures and noisy in containers.

## L-17 — Fake agents for end-to-end tests

**Decision**: `tests/common/mod.rs` gains `fake_agent_with_screens(env, name)`: a `/bin/sh`
script installed as `claude` that prints a screen file (`$SCREEN_DIR/current`, a copy of a
`tests/samples/claude_code/*.screen` body) after `ESC[H ESC[2J`, then polls the file's
modification every 100 ms and redraws when it changes; it exits when `$SCREEN_DIR/exit` appears.
Tests switch screens by atomically replacing `current`. A sentinel string in a screen proves
FR-024 (it never appears under the state directory).

**Rationale**: drives the real adapter through real tmux capture with no real Claude Code
(Constitution I/II); the screens are the same authored samples the unit test classifies.

**Alternatives considered**: a Rust fake-agent binary — needs a second binary target; reading
stdin for commands — the session host gives no stdin channel from tests without `send-keys`.

## L-18 — No new crate

**Decision**: No dependency is added. Sanitizing (L-08), grapheme truncation (L-09 via ratatui),
hashing (`std`), and time formatting are written in the crate.

**Rationale**: Constitution VI; `tests/architecture.rs::dependencies_are_exactly_the_planned_set`
stays unchanged.
