# Contract: Main-screen keys and hint line (amendment)

**Feature**: 017 help overlay | **Amends**: 016 `contracts/main-screen-keys.md` §1 and §3 |
**Modules**: `src/ui/mod.rs`, `src/ui/keys.rs`, `src/ui/render.rs` | **Decisions**: HO-01, HO-09

Only the parts below change. Everything else in the 016 contract stays as written.

## 1. Dispatch on the main list (`Mode::Browse`) — amends 016 §1

- `Help → nothing` becomes `Help → open the help overlay` ([help-overlay.md](./help-overlay.md) §1).
- All other actions, the `Ctrl+C` force-quit, the notice rule, and the "forms, inputs,
  confirmations, Quick prompt, Settings, and the attached state never consult the bindings" rule
  are unchanged.

## 2. Hint line (`summary_for`) — amends 016 §3

`P(a)`, `SEL`, `DEL`, `D` as in 016. `H` = `P(Help)` = `<first key of Help> Help`.

| State | Summary |
|---|---|
| BrowseEmpty | `H  P(AddProject)  P(Settings)  P(Quit)` |
| Browse | `H  P(AddProject)  P(NewSession)  P(QuickPrompt)  SEL  P(Fold)  P(Rename)  P(Remove)  P(Settings)  P(Quit)` |
| BrowseRunning | `H  P(NewSession)  P(QuickPrompt)  P(Attach)  P(Stop)  DEL  SEL  P(Fold)  P(Settings)  P(Quit)` |
| BrowseExited | `H  P(NewSession)  P(Attach)  DEL  SEL  P(Fold)  P(Settings)  P(Quit)` |
| BrowseUnassigned | `H  P(Attach)  P(Stop)  DEL  SEL  P(Settings)  P(Quit)` |
| BrowseUnassignedExited | `H  P(Attach)  DEL  SEL  P(Settings)  P(Quit)` |
| the five non-empty browse states above, while any session is Waiting | `H  P(NextWaiting)  ` + the rest of the summary |
| **Help** (new) | `↑↓ Scroll  <first key of Help>/Esc Close` |
| every other state | unchanged |

The 016 sentence "Help is never in a summary" is replaced by: "Help is the first pair of every
browse summary."

### 2.1 Defaults — exact texts

| State | Text |
|---|---|
| BrowseEmpty | `? Help  a Add project  s Settings  q Quit` |
| Browse | `? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  s Settings  q Quit` |
| BrowseRunning | `? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold  s Settings  q Quit` |
| Browse, a session Waiting | `? Help  w Next waiting  a Add project  n New session  …` |
| Help | `↑↓ Scroll  ?/Esc Close` |

At 80 columns the line is clipped at the terminal width (as today); `? Help` is always within the
first 6 cells, so it is visible in every browse state (SC-008).

## 3. Mode → summary state

`summary_state(app)` gains `Mode::Help(_) → SummaryState::Help`. Browse mapping is unchanged.

## 4. Checks that change with this amendment

Exact-text assertions of browse summaries and of screens that contain them:
`src/ui/keys.rs`, `src/ui/render.rs`, `src/ui/mod.rs`, `src/launch.rs`, `tests/projects.rs`
(`SUMMARY_BROWSE`, `SUMMARY_EMPTY`), `tests/tui_e2e.rs` (`SUMMARY_BROWSE`, `SUMMARY_WORKING`, the
empty-screen goldens), `tests/common/mod.rs` (`SCREEN_40X7`, `SCREEN_50X7`: at 40 and 50
columns the empty-list line is 41 cells, so it ends `q Qui` at 40 and is whole at 50). Each is
updated to the new text in the same change as `summary_for`. Every non-browse summary assertion
stays as it is and must stay green.
