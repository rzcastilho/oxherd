# Research: Run Antigravity Sessions

**Feature**: `012-antigravity-sessions` | **Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

The Technical Context of the plan had no `NEEDS CLARIFICATION` left after the spec's clarification
session. This file records what the code already does, the design decisions (AG-01 to AG-16),
and the assumptions taken in planning (A-AG1 to A-AG6). Each decision gives the choice, the
reason, and the alternatives that were rejected.

## What already holds today (read from the code on this branch)

| Fact | Where | Consequence for this feature |
|---|---|---|
| `Antigravity` adapter exists: id/command `antigravity`, display name `Antigravity`, `classify` → `None`, `is_selection_dialog` → `false`. | `src/adapters/antigravity.rs` | Keep the struct; add readiness and capabilities. |
| `SUPPORTED_TOOLS = [ClaudeCode, Antigravity]`, `SESSION_TOOLS = [ClaudeCode]`. | `src/adapters/mod.rs` | `SESSION_TOOLS` becomes both tools (FR-021). |
| `ToolId` has only `ClaudeCode`; `parse("antigravity") == None`. | `src/sessions/mod.rs` | Add the `Antigravity` variant. |
| Saved state is version 7; an unparsable tool id is "damaged"; a newer version is left untouched. | `src/store/mod.rs` (`CURRENT_VERSION`, `validate`, `LoadOutcome::Newer`) | Bump to 8, accept `antigravity` only from version 8. |
| Every session is created `Starting`. A tool whose `classify` is `None` becomes `Observed::NoDetection`, which `status::step` shows as Working `?` at once, with no hold. | `src/ui/mod.rs` `start_agent`, `observe`; `src/status/mod.rs` `target`, `step` | Antigravity must get a readiness path instead of `NoDetection`. |
| A Quick prompt to a `Starting` session is held; to any other live session it is sent at once. | `src/ui/mod.rs` `confirm_quick_prompt`, `hold_quick_prompt` | Unchanged: holding already keys on the displayed status, not the tool. |
| A held prompt is due only when the displayed status is `Idle`. | `src/ui/mod.rs` `due_prompts`; 007 `contracts/delivery.md` §1 | The condition becomes capability-based (AG-06). |
| The tool field is the first field of the form; Left/Right cycle `tools`; the form opens with focus on the name and `tool = 0`. | `src/ui/form.rs` | Reused as is (spec clarification on the tool field). |
| The form's options come from `ToolLookup::installed()` filtered by `ToolId::parse(presence.command)`; the lookup runs on `n` and again on confirm. | `src/ui/mod.rs` `tool_choices`, `start_session` | Works for Antigravity once `ToolId` parses it and `SESSION_TOOLS` lists it. |
| `CreateRequest` has no argument field: the agent runs as `program` alone, in `dir`, with the manager's environment minus host variables. | `src/session_host/mod.rs`, `src/ui/mod.rs` `start_agent` | FR-004 and FR-005 hold by construction for any tool. |
| The launch "not found" notice already names Antigravity when its executable is missing. | `src/launch.rs` (`SUPPORTED_TOOLS`), `tests/tui_e2e.rs` | Unchanged (FR-017). |
| `tests/architecture.rs::adapters_named_only_where_allowed` forbids the words `ClaudeCode`/`Antigravity` in production code outside `src/adapters/`, `src/sessions/mod.rs`, `src/ui/testing.rs`. | `tests/architecture.rs` | Already enforces FR-008 at the source level. |
| `detection_reads_only_screens` forbids `std::fs`, `std::env`, `File`, `read_to_string` in `src/adapters/` and `src/status/`. | `tests/architecture.rs` | Covers the purity rule of readiness too. |
| Status is observed every 500 ms (`POLL`); an unchanged screen counts as one more observation. | `src/ui/mod.rs`; `status::tests::hold_unchanged_hash_observation_counts` | Readiness on `HOLD` = 2 observations is shown within about 1 s (FR-016). |

## Decisions

### AG-01 — Readiness is a new pure trait method, `is_ready`

- **Decision**: add `fn is_ready(&self, screen: &ScreenText) -> bool` to `AgentTool`. It is pure,
  reads only the sanitized visible screen, and never sends input, like `classify` and
  `is_selection_dialog`.
- **Rationale**: constitution V lists "readiness" in the adapter contract. FR-009 asks for a
  per-screen yes/no answer. A separate method keeps `Classification` unchanged, so no Claude Code
  check changes (SC-009).
- **Alternatives rejected**:
  - A new `Verdict::Ready` inside `Classification`. This changes a type that every Claude Code
    test and sample matches on, and "ready" is not a status.
  - Readiness as `classify` returning `Detected(Working)`. That makes Antigravity look Confident
    and drops the `?` marker (FR-011).

### AG-02 — Capabilities are declared, not inferred

- **Decision**: add `fn capabilities(&self) -> Capabilities`, where
  `Capabilities { readiness: bool, idle: bool }` is a `Copy` struct. Claude Code declares
  `{ readiness: false, idle: true }`. Antigravity declares `{ readiness: true, idle: false }`.
  `FakeDetection` is scriptable, and `WITHOUT_DETECTION` declares `{ false, false }`.
- **Rationale**: the spec says the status and prompt code read only capabilities, never the tool's
  identity (FR-008, FR-014). Declaring them makes the rule testable with fakes.
- **Alternatives rejected**:
  - Inferring "has Idle" from `classify(&ScreenText::default())`. That is not a declaration, and
    it depends on what a blank screen classifies as.
  - Branching on `ToolId::Antigravity` in `ui/mod.rs`. That violates FR-008 and the architecture
    test.

### AG-03 — Claude Code declares no readiness

- **Decision**: `ClaudeCode::is_ready` returns `false` for every screen, and its `readiness`
  capability is `false`.
- **Rationale**: the spec says "Claude Code's status path is unchanged; readiness is not used for
  it". Its Starting already leaves on any detected status that holds (005).
- **Alternative rejected**: reusing its "ready frame" cue as readiness. That adds a second way to
  leave Starting, which would change existing Claude Code checks.

### AG-04 — Two new observation kinds: `Ready` and `NotReady`

- **Decision**: `status::Observed` gains `Ready` and `NotReady`. `App::observe` maps one screen
  as follows:
  - `classify` is `Some(..)`: as today.
  - `classify` is `None` and `capabilities().readiness` is true: `Ready` when `is_ready(screen)`,
    otherwise `NotReady`.
  - Otherwise: `NoDetection`, as today.

  `status::target` and `status::step` treat them like this:

  | Displayed | Observed | Target | Hold |
  |---|---|---|---|
  | Starting | `Ready` | Working `?` | yes, `HOLD` (2) observations |
  | Starting | `NotReady` | Starting (no change, and any pending count is cleared) | — |
  | any other live status | `Ready` or `NotReady` | Working `?` | no, applied at once |
  | Exited | anything | Exited (terminal) | — |

- **Rationale**: this is the spec clarification on readiness, item for item. The test
  `[ready, startup, ready]` stays Starting because `NotReady` targets the displayed status, and the
  existing `step` clears `pending` when the target equals the displayed status.
- **Alternatives rejected**:
  - A separate readiness state machine in `ui/mod.rs`. It would duplicate the hold logic of
    FR-016.
  - Treating `Ready` like `NoDetection`, that is at once with no hold. The spec requires `HOLD`
    observations.

### AG-05 — The observation cache stores the readiness answer

- **Decision**: `Observation` gains `ready: bool`. It is set together with `last` and `selection`
  whenever the screen hash changes, and is reused while the hash stays the same. It is never
  saved.
- **Rationale**: today an unchanged screen reuses `last`. Readiness must follow the same caching,
  so a still ready screen counts as the second observation (005 hold rule).
- **Alternative rejected**: recomputing `is_ready` every tick. This is harmless but differs from
  how `classify` is cached, and the tests assert on cached behavior.

### AG-06 — Delivery status follows the Idle capability

- **Decision**: add `pub fn delivery_status(capabilities: Capabilities) -> SessionStatus` in
  `src/status/mod.rs`. It returns `Idle` when `capabilities.idle` is true, otherwise `Working`.
  `App::due_prompts` replaces `session.status == SessionStatus::Idle` with
  `session.status == delivery_status((services.adapter)(session.tool).capabilities())`. The other
  three conditions (alive in this tick's listing, not stopping, not being deleted) and the 007
  delivery order are unchanged.
- **Rationale**: FR-014 and the spec clarification. Delivery at "displayed Working" fires exactly
  once the session has left Starting through readiness. It also fires after a relaunch whose
  saved status is `working`, and on the tick after a failed send.
- **Alternatives rejected**:
  - Delivering at the first `Ready` observation, before the hold. That is not "once the tool is
    ready" as the status shows it, and it is not idempotent across restarts.
  - Delivering only on the Starting→Working transition. A prompt restored after a failed send
    would then never be retried (FR-014).

### AG-07 — Antigravity's ready cue (the only positive cue)

- **Decision**: a screen is ready when **one of the last 8 non-blank rows** is an **input prompt
  row**. An input prompt row is a row whose text, after removing surrounding spaces, one leading
  box border (`│` or `┃`) and one trailing box border, and surrounding spaces again, is exactly
  `>` or starts with `> ` (a greater-than sign and a space). Every other screen is not ready:
  blank, login, first-run, trust, loading, `❯ 1.` menus, `>` inside text such as `a > b` or
  `>>`, and unknown shapes. The constants (`READY_ROWS = 8`, the border set, the prompt marker)
  live in `src/adapters/antigravity.rs` only.
- **Rationale**: the real screens are unverified (macro-spec A-5 and Q-7, spec A-3). A
  terminal agent that is ready for text shows an input line at the bottom of the screen, and the
  `> ` marker in a bordered box is the common form of that line in terminal agents. Requiring the
  row to start with the marker, near the bottom, rejects menus (`❯`), quoted text, and progress
  lines. A user who attaches during Starting and types into the box keeps the cue (`> text`), so
  readiness still holds. The spec asks for one specific cue, conservative by default. If the real
  tool differs, the fix is this file and its samples (FR-008). Checking the real tool is operator
  work ("Out of autonomous scope" in the plan).
- **Alternatives rejected**:
  - "Any non-blank screen that is not a login screen". This is a negative cue, and the spec allows
    only a positive one.
  - Matching a product banner text. Banners show during loading too, so they say nothing about
    input readiness.
  - Matching a placeholder sentence such as "Type your message". This is unverified wording and
    breaks as soon as the user types.

### AG-08 — Antigravity screen samples in the repository

- **Decision**: add a new directory, `tests/samples/antigravity/`, with authored `.screen` files.
  They use the Claude Code sample format: a header, a `---` line, then the rows. The header fields
  are `antigravity-version: unverified (authored reproduction)` and `ready: yes|no`. A new
  integration test, `tests/antigravity_samples.rs`, checks every file against
  `Antigravity::is_ready`, `classify == None`, and `is_selection_dialog == false`, and checks that
  the required set is present. The required set is in
  [contracts/tool-adapter.md](./contracts/tool-adapter.md) §4.
- **Rationale**: constitution II and FR-020 require at least blank, login/first-run, loading,
  ready, ready with extra lines, and unknown shape. A separate test file leaves
  `tests/detection_samples.rs` unchanged (SC-009).
- **Alternative rejected**: adding the samples to `detection_samples.rs`. That changes a Claude
  Code check and its `REQUIRED` array.

### AG-09 — One shared adapter contract suite

- **Decision**: add a new integration test, `tests/adapter_contract.rs`. It runs one generic
  function, `check_contract(tool: &dyn AgentTool, screens: &[ScreenText])`, against `FakeDetection`
  (several scripts), `ClaudeCode` (every Claude Code sample), and `Antigravity` (every Antigravity
  sample plus the Claude Code ones). It asserts:
  1. Purity: calling `classify`, `is_ready`, and `is_selection_dialog` twice on the same screen
     gives the same answers.
  2. Every `classify` answer is `is_valid_for(screen)`.
  3. A tool without the `idle` capability never answers `Detected(Idle)`.
  4. A tool without the `readiness` capability answers `is_ready == false`.
  5. A tool whose `classify` is `None` for a screen never reports that screen as a selection
     dialog.
  6. `id() == command()` for every session tool. The form maps presence to `ToolId` through the
     command.

  Starting and Exited cannot be returned, because `DetectedStatus` has no such variants (a
  type-level guarantee, noted in the suite). "Never sends input" is already enforced by
  `tests/architecture.rs` (`input_is_sent_only_by_session_host_send`, `detection_reads_only_screens`).
- **Rationale**: SC-008 and US5 scenario 1.
- **Alternative rejected**: one contract test per adapter. These drift apart, and SC-008 asks for
  one suite.

### AG-10 — `ToolId::Antigravity`

- **Decision**: add the variant. `as_str` is `"antigravity"`, `display_name` is `"Antigravity"`,
  `adapter` is `&Antigravity`, and `parse("antigravity")` is `Some(Antigravity)`.
- **Rationale**: FR-003 and FR-006. `ToolId` and `src/adapters/` are the only places allowed to
  name the tool (FR-008).

### AG-11 — Session tools are the supported tools

- **Decision**: `SESSION_TOOLS` becomes `SUPPORTED_TOOLS`, that is `[ClaudeCode, Antigravity]` in
  that order. The constant stays, so its call sites do not change.
- **Rationale**: FR-021 and the spec clarification. The order gives "Claude Code first when
  installed" (FR-002).

### AG-12 — Saved-state format version 8, tool ids gated by version

- **Decision**: `CURRENT_VERSION = 8`. Validation accepts `antigravity` only when the file's
  `version >= 8`. A file of version 1 to 7 keeps exactly its old rule, so `antigravity` in a
  version-7 file is still damaged. Every write is version 8. Loading a version 1 to 7 file does
  not rewrite it. This is the existing "no write until first change" behavior.
- **Rationale**: the spec clarification on the format version: "version 8 accepts the tool ids
  `claude` and `antigravity` and has no other change", and "files of version 1 to 7 load as
  before". Gating by version keeps `tests/state_store.rs`'s existing damaged-tool case valid
  unchanged (SC-009). An older oxherd sees a version-8 file as `Newer` and leaves it untouched, so
  downgrading never moves Antigravity records aside.
- **Alternative rejected**: accepting `antigravity` in every version. No version-7 file can
  legitimately hold it, and it would weaken the old validation for nothing.

### AG-13 — Message texts come from the tool list

- **Decision**:
  - `Notice::no_tool(commands, names)`: `looked for: <commands joined ", ">` and
    `Install <display names joined " or ">`.
  - `start_tool_lines(name, command, display_name)` names the chosen tool.
  - `ToolLookup` gains `display_names()`.
  - When `form.chosen_tool()` is `None` (unreachable, because the form never opens without a
    tool), the message falls back to the first session tool.
- **Rationale**: the exact texts are in the spec clarification on messages. Deriving them from the
  list keeps `ui/mod.rs` free of tool names (architecture test). With `[claude, antigravity]` they
  give exactly the spec's texts, and with Claude Code chosen the M-S-START-TOOL text is unchanged.
- **Alternative rejected**: hard-coding the new sentence. It would name `Antigravity` in
  `src/ui/mod.rs` and fail `adapters_named_only_where_allowed`.

### AG-14 — Launch is unchanged for both tools

- **Decision**: no change to `CreateRequest`, `TmuxGateway::create`, or the environment handling.
  Antigravity runs as the found executable path, with no argument, in the workspace or project
  directory, with the manager's environment minus the host's own variables.
- **Rationale**: FR-004 and FR-005 already hold for any tool (see "What already holds"). An
  integration test asserts them for Antigravity: a fake `antigravity` writes its `$#`, `pwd`, and
  the presence of a marker variable to a file in the test's temp directory, and the test asserts
  that `state.json` and the process arguments hold no environment value.

### AG-15 — Liveness is the host's alone

- **Decision**: no adapter method about liveness. A recorded Antigravity session becomes Exited
  only through `Liveness` (`AgentState::Ended`) or the existing launch rules (008/010). The
  executable's absence never changes a status.
- **Rationale**: constitution III, FR-017, and spec A-6.

### AG-16 — No new crate, no platform code, no `unsafe`

- **Decision**: the feature is pure Rust over existing modules.
- **Rationale**: constitution VI and VII. `tests/architecture.rs::dependencies_are_exactly_the_planned_set`
  stays green unchanged.

## Assumptions taken in planning

| Id | Assumption | Conservative because | Rejected alternative |
|---|---|---|---|
| A-AG1 | The ready cue is the `> ` input prompt row in the last 8 non-blank rows (AG-07). | Only a positive cue counts. Anything else keeps Starting, and the session stays usable by Attach. | A banner or placeholder text, or a negative "not login" rule. |
| A-AG2 | Claude Code declares no readiness (AG-03). | It leaves the Claude Code status path byte-for-byte unchanged. | Reusing its ready frame as readiness. |
| A-AG3 | A session whose tool declares readiness and is displayed in any live status other than Starting (for example `idle` or `waiting` from a hand-edited file) shows Working `?` at the first observation, with no hold. | This is the spec rule "once it has left Starting, every observation shows Working `?` at once". | Holding first. That shows a status the tool cannot detect for one more tick. |
| A-AG4 | A version 1 to 7 file holding `antigravity` stays damaged (AG-12). | Old validation is kept exactly. | Accepting it in every version. |
| A-AG5 | The fake without readiness and without Idle (`WITHOUT_DETECTION`) delivers a held prompt at Working, the first observation after creation. | It follows the capability rule (no Idle means delivery at Working). Only test fakes have this shape. | A special case "never deliver". That would add a tool-shape branch the spec does not ask for. |
| A-AG6 | The tool field keeps the form's opening focus on the name. The tool field is reached with Shift+Tab, as today. | It is the existing form behavior. The spec calls the tool field "the first field" by position. | Moving the initial focus to the tool field. That would change existing form checks. |
