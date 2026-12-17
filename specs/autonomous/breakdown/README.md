# oxherd — Wave Breakdown

## Summary

oxherd is a terminal manager for one developer on Linux or macOS who runs up to about ten AI coding agents (Claude Code and Antigravity) in parallel. It shows every agent's live status in one list, rings the terminal bell when an agent waits or finishes, sends quick prompts without attaching, gives each agent its own git branch and worktree, and keeps agents running in tmux after the manager closes. It is built in Rust with tmux as the session host.

## Sources

| Source | Waves | Covers |
|---|---|---|
| [oxherd/](../oxherd/) (macro-spec) | 001–005 | Full product spec: projects, sessions, live status, quick prompt, isolated workspaces, persistence, attention bell, personalization |
| [main-session.md](../main-session.md) | 006–007 | Main session that manages the other sessions, built on the Agent Deck "conductor" model: control interface, always-on main session, events and heartbeat (plan of 2026-12-17) |

## Wave sequence

### 001 — MVP

The smallest product that does the primary job — see every agent's state at once and react — end to end, with Claude Code only. It covers launch and environment checks, projects, sessions with attach/detach/stop/delete, isolated workspaces with a safe delete, live status, the bell, and quick prompt. Isolation is in the MVP because colliding changes is one of the three problems the product exists to solve. Antigravity, settings, mouse, and recovery edge cases are deferred: the MVP works with the default settings and the keyboard.

1. [001 — Walking skeleton: launch, environment check, empty list](001-mvp/001-walking-skeleton.md) — `oxherd` launches on both platforms, checks tmux and tools, enforces a single instance, sets up the state store.
2. [002 — Register and organize projects](001-mvp/002-projects.md) — add, fold, and remove projects; persisted.
3. [003 — Create, attach, detach, stop, and delete sessions](001-mvp/003-sessions.md) — Claude Code sessions in the project dir; basic reconcile on relaunch.
4. [004 — Isolated workspaces with safe cleanup](001-mvp/004-isolated-workspaces.md) — branch + worktree per session; delete checks for unmerged work.
5. [005 — Live status for Claude Code sessions](001-mvp/005-live-status-claude-code.md) — five statuses, adapter contract, preview, jump to next Waiting.
6. [006 — Attention bell](001-mvp/006-attention-bell.md) — one coalesced bell on Working→Waiting or Working→Idle.
7. [007 — Quick prompt and spawn with prompt](001-mvp/007-quick-prompt.md) — send text from the list; initial prompt in the form; pending prompts.

### 002 — Resilience

Makes the list trustworthy over days of real use: crashes, damaged state, laptop sleep, reboots, vanished directories, and agents that died. It comes right after the MVP because a status list that lies after a lid close or a crash defeats the product's purpose. These behaviors only matter once people use the MVP daily.

1. [001 — State recovery and Unassigned sessions](002-resilience/001-state-recovery-and-unassigned.md) — unreadable state, orphaned sessions, host lost while running.
2. [002 — Sleep, wake, and machine restart](002-resilience/002-sleep-wake-and-reboot.md) — refresh on wake, one bell, Exited after reboot.
3. [003 — Missing project directories](002-resilience/003-missing-projects.md) — "missing" mark, refuse new sessions, degraded delete.
4. [004 — View an Exited session's last output](002-resilience/004-exited-session-output.md) — read-only final output, no revive.

### 003 — Antigravity

Adds the second pinned tool. It is a separate wave because Antigravity status detection is unverified (Q-7): sessions run first, and full or reduced detection follows. It comes after resilience because adding a tool to an unreliable list adds less value than making the list reliable.

1. [001 — Run Antigravity sessions](003-antigravity/001-antigravity-sessions.md) — launch, tool field, second adapter behind the same contract.
2. [002 — Live status for Antigravity sessions](003-antigravity/002-antigravity-status.md) — full detection, or reduced Working/Exited if cues are unreliable.

### 004 — Personalization

Fits the tool to the user (a Could job): settings screen and themes, mouse, remappable keys, help overlay, and narrow-window layout. It comes late because the defaults already work. It comes after Antigravity because the default-tool setting needs two tools to be meaningful.

1. [001 — Settings screen and themes](004-personalization/001-settings-screen.md) — theme, bell, default tool/isolation, session limit.
2. [002 — Mouse support](004-personalization/002-mouse-support.md) — click, fold, double-click attach, wheel; on/off.
3. [003 — Remappable key bindings](004-personalization/003-key-bindings.md) — remap, conflicts, reset; Quit/Detach always bound.
4. [004 — Help overlay](004-personalization/004-help-overlay.md) — every action with its current key.
5. [005 — Adaptive layout for small terminals](004-personalization/005-adaptive-layout.md) — column dropping, enlarge message, wide characters.

### 005 — Observability

The manager's own log and a diagnostics view. It comes last because no job-to-be-done asks for it. It is a support aid for the cases where status detection or git cleanup surprises the user.

1. [001 — Local activity log](005-observability/001-activity-log.md) — size-bounded log of actions and transitions; no prompt text.
2. [002 — Diagnostics view](005-observability/002-diagnostics-view.md) — tools, adapter modes, host, terminal capabilities, file paths.

### 006 — Control interface

Gives the manager a second, non-interactive entry point: `oxherd ctl` asks the running manager to list sessions, read output, send a prompt, start a session, or stop one. It comes before the main session because the main session is an agent that uses exactly these commands. It ships on its own as a scripting interface for the developer. It reverses two rules of the product spec (no scripting interface, arguments ignored), so it is a separate wave that can be reviewed alone.

1. [001 — Control interface: list sessions and read output](006-control-interface/001-control-read-verbs.md) — `oxherd ctl list` and `output`; requests served by the running manager; read-only.
2. [002 — Control interface: send prompts, start and stop sessions](006-control-interface/002-control-acting-verbs.md) — `oxherd ctl send`, `spawn`, `stop`, with the same rules as the main screen.

### 007 — Main session

One agent that is always there and manages the other agents, as the Agent Deck "conductor" does. The first file gives a working main session that acts when the developer talks to it. The second makes it react by itself to what the other sessions do. It comes after wave 006 because it needs every control command.

1. [001 — Main session: an always-on agent that manages the others](007-main-session/001-main-session.md) — started at launch, pinned "Main" row, own folder with instructions, policy, learnings and permission list.
2. [002 — Events and heartbeat for the main session](007-main-session/002-events-and-heartbeat.md) — status-change events, delta-only heartbeat, `NEED:` escalation cue.

## How to use this folder

Work through waves in order, and files in order within a wave. Open a file, copy the block under **Prompt**, and paste it after `/speckit.specify`. Each wave is shippable on its own — finish one before starting the next.

## Coverage map

### oxherd/ (macro-spec)

| Source section | Covered by |
|---|---|
| `00-overview.md` § Vision, Problem, Target user, In scope, Out of scope, Success metrics, Context | Not sliced — framing; the scope boundary of each file enforces Out of scope; SM-1 is in 001-mvp/006-attention-bell.md |
| `00-overview.md` § Hard constraints | 001-mvp/001-walking-skeleton.md, 003-antigravity/001-antigravity-sessions.md |
| `01-personas-and-jobs.md` § Persona P-1 | Not sliced — persona context; it shapes every prompt |
| `01-personas-and-jobs.md` § Edge variants of P-1 | 002-resilience/002-sleep-wake-and-reboot.md, 004-personalization/002-mouse-support.md, 004-personalization/004-help-overlay.md, 004-personalization/005-adaptive-layout.md |
| `01-personas-and-jobs.md` § Jobs to be done | Not sliced — sets the wave order (JTBD-1 to JTBD-5 in the MVP, JTBD-8 in 004) |
| `01-personas-and-jobs.md` § Key scenarios | Not sliced — the scenarios are covered by J-1 to J-7 |
| `02-user-journeys.md` § J-1 First run and first project | 001-mvp/001-walking-skeleton.md, 001-mvp/002-projects.md |
| `02-user-journeys.md` § J-2 Spawn a session with a prompt | 001-mvp/004-isolated-workspaces.md, 001-mvp/007-quick-prompt.md |
| `02-user-journeys.md` § J-3 Notice and answer a waiting agent | 001-mvp/005-live-status-claude-code.md, 001-mvp/006-attention-bell.md, 001-mvp/007-quick-prompt.md |
| `02-user-journeys.md` § J-4 Close and reopen the manager | 001-mvp/003-sessions.md, 002-resilience/001-state-recovery-and-unassigned.md, 002-resilience/002-sleep-wake-and-reboot.md |
| `02-user-journeys.md` § J-5 Finish and clean up | 001-mvp/004-isolated-workspaces.md |
| `02-user-journeys.md` § J-6 Stop a running agent | 001-mvp/003-sessions.md |
| `02-user-journeys.md` § J-7 Adjust settings | 004-personalization/001-settings-screen.md, 004-personalization/003-key-bindings.md |
| `03-functional-requirements.md` § FR-1 Projects | 001-mvp/002-projects.md (missing-directory handling: 002-resilience/003-missing-projects.md; counts and Waiting flag: 001-mvp/005-live-status-claude-code.md) |
| `03-functional-requirements.md` § FR-2 Sessions — Creation | 001-mvp/003-sessions.md (initial prompt: 001-mvp/007-quick-prompt.md; tool choice: 003-antigravity/001-antigravity-sessions.md) |
| `03-functional-requirements.md` § FR-2 Sessions — Interaction | 001-mvp/003-sessions.md (Exited output: 002-resilience/004-exited-session-output.md) |
| `03-functional-requirements.md` § FR-3 Session list and live status | 001-mvp/005-live-status-claude-code.md, 003-antigravity/002-antigravity-status.md (key hint line: 001-mvp/001-walking-skeleton.md) |
| `03-functional-requirements.md` § FR-4 Quick prompt | 001-mvp/007-quick-prompt.md |
| `03-functional-requirements.md` § FR-5 Isolated workspaces | 001-mvp/004-isolated-workspaces.md (non-isolated sessions and shared-files warning: 001-mvp/003-sessions.md) |
| `03-functional-requirements.md` § FR-6 Attention cue | 001-mvp/006-attention-bell.md |
| `03-functional-requirements.md` § FR-7 Persistence | 001-mvp/001-walking-skeleton.md, 001-mvp/003-sessions.md, 002-resilience/001-state-recovery-and-unassigned.md, 002-resilience/002-sleep-wake-and-reboot.md |
| `03-functional-requirements.md` § FR-8 Supported agent tools | 001-mvp/001-walking-skeleton.md, 001-mvp/005-live-status-claude-code.md, 003-antigravity/001-antigravity-sessions.md, 003-antigravity/002-antigravity-status.md |
| `03-functional-requirements.md` § FR-9 Settings and personalization | 004-personalization/001-settings-screen.md, 004-personalization/002-mouse-support.md, 004-personalization/003-key-bindings.md (cross-platform default keys: 001-mvp/001-walking-skeleton.md) |
| `03-functional-requirements.md` § FR-10 Input (incl. Default actions) | 001-mvp/003-sessions.md, 004-personalization/002-mouse-support.md, 004-personalization/003-key-bindings.md, 004-personalization/004-help-overlay.md |
| `04-data-model.md` § DM-1 Project | 001-mvp/002-projects.md, 002-resilience/003-missing-projects.md |
| `04-data-model.md` § DM-2 Session (incl. Lifecycle) | 001-mvp/003-sessions.md, 001-mvp/005-live-status-claude-code.md, 001-mvp/007-quick-prompt.md |
| `04-data-model.md` § DM-3 Workspace | 001-mvp/004-isolated-workspaces.md |
| `04-data-model.md` § DM-4 Settings | 004-personalization/001-settings-screen.md |
| `04-data-model.md` § DM-5 Key binding | 004-personalization/003-key-bindings.md |
| `04-data-model.md` § Data not stored | 001-mvp/007-quick-prompt.md, 002-resilience/004-exited-session-output.md |
| `05-integrations.md` § INT-1 Agent tools | 001-mvp/003-sessions.md, 001-mvp/005-live-status-claude-code.md, 003-antigravity/001-antigravity-sessions.md, 003-antigravity/002-antigravity-status.md |
| `05-integrations.md` § INT-2 Session host | 001-mvp/001-walking-skeleton.md, 002-resilience/001-state-recovery-and-unassigned.md, 005-observability/002-diagnostics-view.md |
| `05-integrations.md` § INT-3 Version control (git) | 001-mvp/004-isolated-workspaces.md |
| `05-integrations.md` § INT-4 Terminal | 001-mvp/001-walking-skeleton.md, 001-mvp/006-attention-bell.md, 004-personalization/001-settings-screen.md, 004-personalization/002-mouse-support.md, 005-observability/002-diagnostics-view.md |
| `05-integrations.md` § Explicitly absent integrations | Not sliced — exclusions; 001-mvp/001-walking-skeleton.md states "no network listener" |
| `06-non-functional-requirements.md` § Performance | 001-mvp/005-live-status-claude-code.md (constraints stated in that prompt) |
| `06-non-functional-requirements.md` § Scale | 001-mvp/005-live-status-claude-code.md; session limit in 001-mvp/003-sessions.md |
| `06-non-functional-requirements.md` § Reliability | 001-mvp/001-walking-skeleton.md, 001-mvp/004-isolated-workspaces.md, 002-resilience/001-state-recovery-and-unassigned.md |
| `06-non-functional-requirements.md` § Security and privacy | 001-mvp/001-walking-skeleton.md, 001-mvp/007-quick-prompt.md, 005-observability/001-activity-log.md |
| `06-non-functional-requirements.md` § Usability and accessibility | 001-mvp/005-live-status-claude-code.md, 004-personalization/001-settings-screen.md, 004-personalization/005-adaptive-layout.md |
| `06-non-functional-requirements.md` § Internationalization | 001-mvp/005-live-status-claude-code.md, 004-personalization/005-adaptive-layout.md |
| `06-non-functional-requirements.md` § Observability | 005-observability/001-activity-log.md, 005-observability/002-diagnostics-view.md |
| `06-non-functional-requirements.md` § Maintainability | 001-mvp/001-walking-skeleton.md, 001-mvp/005-live-status-claude-code.md, 003-antigravity/002-antigravity-status.md |
| `06-non-functional-requirements.md` § Portability | 001-mvp/001-walking-skeleton.md, 001-mvp/004-isolated-workspaces.md, 005-observability/001-activity-log.md |
| `06-non-functional-requirements.md` § Compliance | Not sliced — not applicable to a single-user local tool |
| `07-architecture-overview.md` (whole file) | Not sliced — logical components, not features; used for dependency order (adapter contract in 001-mvp/005) |
| `08-edge-cases-and-error-handling.md` § EC-1 Startup and environment | 001-mvp/001-walking-skeleton.md, 002-resilience/001-state-recovery-and-unassigned.md, 002-resilience/002-sleep-wake-and-reboot.md, 003-antigravity/001-antigravity-sessions.md |
| `08-edge-cases-and-error-handling.md` § EC-2 Empty, loading, and layout states | 001-mvp/001-walking-skeleton.md, 001-mvp/002-projects.md, 001-mvp/005-live-status-claude-code.md, 004-personalization/005-adaptive-layout.md |
| `08-edge-cases-and-error-handling.md` § EC-3 Session creation | 001-mvp/003-sessions.md, 001-mvp/004-isolated-workspaces.md, 001-mvp/007-quick-prompt.md, 002-resilience/004-exited-session-output.md |
| `08-edge-cases-and-error-handling.md` § EC-4 Prompts and status | 001-mvp/005-live-status-claude-code.md, 001-mvp/006-attention-bell.md, 001-mvp/007-quick-prompt.md, 002-resilience/001-state-recovery-and-unassigned.md, 003-antigravity/002-antigravity-status.md |
| `08-edge-cases-and-error-handling.md` § EC-5 Stop and delete | 001-mvp/002-projects.md, 001-mvp/003-sessions.md, 001-mvp/004-isolated-workspaces.md, 002-resilience/003-missing-projects.md |
| `08-edge-cases-and-error-handling.md` § EC-6 Settings | 004-personalization/001-settings-screen.md, 004-personalization/003-key-bindings.md, 004-personalization/004-help-overlay.md |
| `08-edge-cases-and-error-handling.md` § Error message standard | 001-mvp/001-walking-skeleton.md (it applies to all later files) |
| `09-assumptions-and-open-questions.md` § Assumptions | Not sliced — each assumption is stated in the prompt it affects (A-3 and A-5 in 001-mvp/005 and 003-antigravity/002; A-10 in 001-mvp/004; A-11 in 001-mvp/006) |
| `09-assumptions-and-open-questions.md` § Open questions | Not sliced — listed below and in the files they gate |
| `10-glossary.md` (whole file) | Not sliced — reference material; its terms are used verbatim in the prompts |

### main-session.md

| Source section | Covered by |
|---|---|
| § Context | 006-control-interface/001-control-read-verbs.md, 006-control-interface/002-control-acting-verbs.md, 007-main-session/001-main-session.md |
| § How Agent Deck does it | 007-main-session/001-main-session.md (session, folder, instruction files, permission list), 007-main-session/002-events-and-heartbeat.md (notifier, heartbeat, reply tiers). Bridge: not sliced — left out, it needs a network service |
| § Mapping to oxherd | 006-control-interface/001-control-read-verbs.md, 007-main-session/001-main-session.md, 007-main-session/002-events-and-heartbeat.md. Several conductors and profiles: not sliced — one global main session by decision |
| § Design (heading only) | Not sliced — container for the four sections below |
| § 1. Control channel | 006-control-interface/001-control-read-verbs.md (`list`, `output`, request handling, arguments), 006-control-interface/002-control-acting-verbs.md (`send`, `spawn`, `stop`) |
| § 2. Main session | 007-main-session/001-main-session.md |
| § 3. Events to the main session (notifier and heartbeat) | 007-main-session/002-events-and-heartbeat.md |
| § 4. Interface | 007-main-session/001-main-session.md (pinned row, keys, `main_session` setting), 007-main-session/002-events-and-heartbeat.md (`NEED:` cue, event and heartbeat settings) |
| § Known risks | 006-control-interface/002-control-acting-verbs.md (unsubmitted prompt, session limit), 007-main-session/001-main-session.md (`spawn` and `stop` ask), 007-main-session/002-events-and-heartbeat.md (token cost). Size of `src/ui/mod.rs`: not sliced — implementation guidance for `/speckit.plan` |
| § Delivery: wave breakdown | Not sliced — instructions for producing this breakdown |
| § Verification | Folded into the acceptance scenarios of all four files; the named test files and code paths are not sliced — implementation guidance for `/speckit.plan` |

## Open questions

1. **Q-7** — Does Antigravity expose reliable visible cues for Waiting? This gates 003-antigravity/002-antigravity-status.md (full or reduced detection).
2. **Q-10** — What are the minimum supported macOS and Linux versions? This gates the build and test matrix in 001-mvp/001-walking-skeleton.md.
3. **Q-2** — Should the user choose a base branch? This affects 001-mvp/004-isolated-workspaces.md. The current choice is to start from the checked-out commit.
4. **Q-1** — Should a minimal changed-files summary per session exist? This affects 001-mvp/004-isolated-workspaces.md. If yes, it becomes a new wave.
5. **Q-6** — Should the worktree location and branch prefix be configurable? This affects 001-mvp/004-isolated-workspaces.md. The current choice is fixed values.
6. **Q-4** — Should the bell distinguish Waiting from Idle? This affects 001-mvp/006-attention-bell.md.
7. **Q-3** — Should the manager offer to start a new session in an Exited session's workspace? This affects 002-resilience/002-sleep-wake-and-reboot.md.
8. **Q-9** — Should old Exited sessions be cleaned up automatically? This affects 002-resilience/004-exited-session-output.md.
9. **Q-5** — Should each project have its own default tool? This affects 004-personalization/001-settings-screen.md.
10. **Q-8** — Should one key open the workspace in an editor or a shell? This gates no file. If yes, it becomes a new slice.
11. **Scope reversal** — The product spec excludes "Agent-to-agent orchestration" and "Scripting interface" (A-2) and states that arguments are ignored. Waves 006 and 007 reverse all three; the product spec in `macro-spec/oxherd/` needs an amendment. This gates 006-control-interface/001-control-read-verbs.md.
12. **Session naming on the command line** — `<project>/<session>` is assumed. This affects 006-control-interface/001-control-read-verbs.md.
13. **Delivery check for sent prompts** — Should `send` report a prompt that stayed unsubmitted? This affects 006-control-interface/002-control-acting-verbs.md. The current choice is to report acceptance only.
14. **Prompts to the main session from other sessions** — The current choice is to refuse them. This affects 007-main-session/001-main-session.md.
15. **Own tool setting for the main session** — The current choice is to reuse the default tool. This affects 007-main-session/001-main-session.md.
16. **Permission list for Antigravity** — No per-folder equivalent is known. This affects 007-main-session/001-main-session.md.
17. **Which transitions produce events** — The current choice is Waiting, Idle and Exited. This affects 007-main-session/002-events-and-heartbeat.md.
18. **`NEED:` detection for Antigravity** — It depends on Q-7. This affects 007-main-session/002-events-and-heartbeat.md.
