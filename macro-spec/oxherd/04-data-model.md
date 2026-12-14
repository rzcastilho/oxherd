# 04 — Data Model

Logical model only. Types are descriptive, not storage types.

```mermaid
erDiagram
    PROJECT ||--o{ SESSION : contains
    SESSION ||--o| WORKSPACE : "runs in"
    SETTINGS ||--o{ KEY_BINDING : holds
```

## DM-1 — Project

| Attribute | Type | Notes |
|---|---|---|
| id | identifier | Stable, internal |
| name | short text | Display name, editable |
| path | directory path | Unique across projects |
| is_repository | yes/no | Detected on add and re-checked at launch |
| folded | yes/no | UI state, persisted |
| position | ordinal | Order of addition |
| available | yes/no | Derived: directory currently exists |

Rules: a project is removable only when it has zero sessions.

## DM-2 — Session

| Attribute | Type | Notes |
|---|---|---|
| id | identifier | Stable, internal |
| project | reference to Project | Required |
| name | short text | Unique within the project; letters, digits, hyphens |
| tool | enumerated value | One of the two supported tools |
| isolated | yes/no | Whether it has its own workspace |
| host_handle | identifier | Links the record to the running process in the session host |
| status | enumerated value | Starting, Working, Waiting, Idle, Exited. Derived at runtime, last value persisted |
| status_since | timestamp | When the current status began |
| created_at | timestamp | |
| pending_prompt | free text, optional | Held while Starting, cleared on delivery |

### Lifecycle

```mermaid
stateDiagram-v2
    [*] --> Starting: create
    Starting --> Idle: ready, no prompt
    Starting --> Working: ready, prompt delivered
    Working --> Waiting: agent asks user
    Working --> Idle: turn finished
    Waiting --> Working: user answers
    Idle --> Working: user prompts
    Starting --> Exited: launch fails
    Working --> Exited: stop or crash
    Waiting --> Exited: stop or crash
    Idle --> Exited: stop or user ends tool
    Exited --> [*]: delete
```

Exited is terminal. Bell-triggering transitions are Working → Waiting and Working → Idle.

## DM-3 — Workspace

Exists only for isolated sessions; one per session.

| Attribute | Type | Notes |
|---|---|---|
| session | reference to Session | Required, unique |
| path | directory path | Under the project's worktree folder |
| branch | short text | Manager prefix plus session name |
| base_commit | commit reference | Commit the branch started from |
| has_uncommitted_changes | yes/no | Derived on demand |
| has_unmerged_commits | yes/no | Derived on demand |

A workspace outlives its session when the user chooses "keep workspace and branch" on delete; from then on the manager no longer tracks it.

## DM-4 — Settings

Single record.

| Attribute | Type | Default |
|---|---|---|
| theme | enumerated: light, dark, system | system |
| mouse_enabled | yes/no | yes |
| bell_enabled | yes/no | yes |
| default_tool | enumerated value | First installed supported tool |
| default_isolation | yes/no | yes |
| session_limit | whole number, minimum 1 | 10 |

## DM-5 — Key binding

| Attribute | Type | Notes |
|---|---|---|
| action | enumerated value | One per action in FR-10 |
| key | key or key combination | Unique across actions in the same scope |

## Data not stored

The manager stores no prompt history, no agent conversation content, no credentials, and no usage or cost figures. Conversation history belongs to the agent tools.
