# 00 — Overview

**Product:** oxherd (referred to as "the manager")
**Launch command:** `oxherd`
**Reference:** inspired by `wainmann/agent-manager`, deliberately reduced in scope.

## Vision

One terminal screen where a single developer starts, watches, and answers several AI coding agents, each working in its own isolated copy of a repository.

## Problem

A developer who runs several coding agents in parallel keeps each one in a separate terminal tab. This causes three recurring problems:

1. **No overview.** Finding out which agent finished, which one is blocked on a question, and which one is still working requires visiting every tab.
2. **Idle agents.** An agent that waits for input stays blocked until the developer happens to look at it.
3. **Colliding changes.** Agents that share one working directory overwrite each other's files and mix unrelated changes in one branch.

The reference product solves these and adds many more capabilities (agent-to-agent orchestration, diff review, forks, environment profiles, saved prompts, a dozen supported tools). That breadth is unnecessary for a personal tool and raises the cost of building and maintaining it.

## Target user

A single developer on a Linux or macOS machine who already has the supported agent tools installed and authenticated, and who runs up to about ten agents at once across a handful of repositories. There are no other user types: no administrators, no teammates, no remote users.

## In scope

| Area | Summary |
|---|---|
| Projects | Register repositories; each one is a foldable group in the session list |
| Sessions | Create, attach to, detach from, stop, and delete agent sessions |
| Live status | One list showing every session's current status, updated continuously |
| Quick prompt | Send a prompt to a session, or spawn a new session with a prompt, without attaching |
| Isolated workspaces | One version-control worktree and branch per session |
| Persistence | Sessions keep running after the manager closes and reappear when it reopens |
| Attention cue | Status in the list plus an audible terminal bell |
| Personalization | Light/dark theme, mouse support, remappable key bindings |

## Out of scope

| Excluded | Note |
|---|---|
| Agent-to-agent orchestration | Agents do not spawn, message, or wait for other agents |
| Diff review and line comments | The user reviews changes with their own tools *[Assumption A-1]* |
| Fork, revive, restart | A session that exits can only be deleted |
| Environment profiles | Sessions inherit the manager's environment unchanged |
| Saved prompt library | Prompts are typed each time |
| Per-session model / reasoning selection | The agent tool's own defaults and commands apply |
| Embedded shell panes | The user opens their own terminal |
| Desktop notifications | Only the list and the bell signal attention |
| Cost or token tracking | Not shown |
| Other platforms, other agent tools | Linux and macOS only (no Windows); two tools only |
| Multi-user, remote, or networked use | Single machine, single user |
| Scripting interface | The manager has one interactive entry point only *[Assumption A-2]* |

## Success metrics

| ID | Signal | Target |
|---|---|---|
| SM-1 | Time from an agent needing input to the user noticing | Under 10 seconds while the manager is visible or audible |
| SM-2 | Tab switching | The user runs a full working day without opening agent tools in separate terminal tabs |
| SM-3 | Cross-agent file collisions | Zero when isolated workspaces are enabled |
| SM-4 | Status accuracy | The displayed status matches the real agent state in at least 95% of observations |
| SM-5 | Learnability | Every primary action is reachable from the main screen in at most two key presses |

## Hard constraints

| ID | Constraint |
|---|---|
| C-1 | Runs on Linux and macOS, inside a terminal, with the same features and behavior on both |
| C-2 | Supports exactly two agent tools: **Claude Code** and **Antigravity** (pinned by the user) |
| C-3 | Workspace isolation uses **git** worktrees and branches (pinned by the user) |
| C-4 | The manager wraps the tools as installed: it never handles their credentials, subscriptions, or configuration |
| C-5 | Single user, single machine, no network service of its own |
| C-6 | Default limit of 10 concurrent sessions, adjustable by the user |
| C-7 | Implemented in **Rust**, with **tmux** as the session host (pinned by the user). The rest of this spec stays technology-agnostic and refers to "the session host" |

## Context

Greenfield personal tool. It replaces nothing; it sits in front of agent tools the user already runs by hand.
