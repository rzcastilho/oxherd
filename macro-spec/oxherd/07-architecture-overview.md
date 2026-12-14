# 07 — Architecture Overview

Logical components only. The manager is one local program; the components below are responsibilities inside it, plus three external collaborators.

```mermaid
flowchart LR
    U[User] --> UI[Interface]
    UI --> SM[Session manager]
    UI --> CFG[Settings and state store]
    SM --> WM[Workspace manager]
    SM --> HG[Session host gateway]
    SM --> CFG
    SD[Status detector] --> SM
    SD --> TA[Tool adapters]
    HG --> SD
    SM --> AT[Attention notifier]
    AT --> UI
    WM --> VC[(Version control)]
    HG --> SH[(Session host)]
    SH --> A1[(Agent tool A)]
    SH --> A2[(Agent tool B)]
```

## Components

| Component | Responsibility |
|---|---|
| **Interface** | Renders the list, forms, settings, and help. Translates keys and mouse events into actions through the key-binding map. Hands the terminal to a session on attach and reclaims it on detach. Applies the theme |
| **Session manager** | Owns projects and sessions. Enforces the session limit and naming rules. Orchestrates create, stop, and delete by calling the workspace manager and the host gateway in the right order and undoing partial work on failure. Holds pending prompts |
| **Workspace manager** | Creates and removes branch-plus-worktree pairs. Answers "is it safe to delete?" Never performs integration operations |
| **Session host gateway** | The only component that talks to the session host: start, list, read output, send input, attach, end. Keeps everything inside a private namespace |
| **Status detector** | Periodically examines each live session's recent output and liveness, asks the matching tool adapter to classify it, smooths out flicker, and reports transitions |
| **Tool adapters** | One per supported agent tool. Each knows how to launch its tool, when it is ready, and how to recognize Working, Waiting, and Idle. All adapters satisfy the same contract |
| **Attention notifier** | Receives transitions, applies the bell rules (which transitions, not the attached session, coalescing, on/off) |
| **Settings and state store** | Durable local storage for projects, session records, settings, and key bindings. Safe against interrupted writes |

## Communication patterns

| Interaction | Pattern |
|---|---|
| User action → session manager | Synchronous request/response; the interface shows the result or error |
| Status detector → session manager → interface | Event-driven: the detector emits a transition, the list re-renders |
| Status detector ↔ session host | Periodic pull of recent output and liveness, at an interval short enough for the 2-second requirement |
| Session manager → workspace manager → version control | Synchronous, with explicit rollback on failure |
| Attach | The interface suspends itself and gives the terminal to the session host; detach reverses this |

## Key design decisions

| ID | Decision | Reason |
|---|---|---|
| AD-1 | Sessions live in an external session host, not inside the manager | Sessions survive manager exit and crash (FR-7.1, NFR-3.1) |
| AD-2 | Status is inferred from observable terminal output | Works with the tools as installed; no dependency on private tool interfaces. Accepts that detection can lag tool changes |
| AD-3 | Unknown status resolves to Working | A false "Waiting" costs attention; a false "Working" is corrected by a glance or by attaching |
| AD-4 | The manager holds no agent content | Keeps the tool thin, private, and small |
| AD-5 | One manager instance at a time | Avoids conflicting writes to state and duplicate bells |
| AD-6 | Tool-specific knowledge is confined to adapters | Two tools today; adding or fixing one does not touch the rest |

## What stays outside

No server, no background service owned by the manager, no database server, no network component. When the manager is closed, nothing of it runs; only the session host and the agents do.
