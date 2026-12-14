# 02 — User Journeys

Requirement IDs in parentheses refer to `03-functional-requirements.md`.

## J-1 — First run and first project

1. The user launches the manager for the first time.
2. The manager checks that the session host and at least one supported agent tool are available (FR-8.1). If something is missing, it names the missing item and how the absence affects the manager.
3. The manager shows an empty list with a hint: "Add a project to begin".
4. The user triggers **Add project** and enters or pastes a directory path.
5. The manager validates the path (FR-1.2) and adds the project as an empty, unfolded group.

**Alternate paths**

- The path is not a repository: the manager adds the project but marks it "no isolation"; sessions in it always run in the project directory (FR-5.7).
- The path does not exist: the manager shows an inline error and keeps the input open.
- The project is already registered: the manager selects the existing group instead of adding a duplicate.

## J-2 — Spawn a session with a prompt

```mermaid
flowchart TD
    A[User selects a project and triggers New session] --> B[Form: tool, name, isolated workspace, initial prompt]
    B --> C{Session limit reached?}
    C -- yes --> D[Show limit message, nothing created]
    C -- no --> E{Isolated workspace on?}
    E -- yes --> F[Create branch and worktree]
    F -- fails --> G[Show reason, offer: run in project directory or cancel]
    F -- ok --> H[Start agent tool in workspace]
    E -- no --> H
    H --> I[Session appears as Starting]
    I --> J{Initial prompt given?}
    J -- yes --> K[Deliver prompt when agent is ready] --> L[Status: Working]
    J -- no --> M[Status: Idle]
```

1. The user selects a project (or any session in it) and triggers **New session**.
2. The form opens pre-filled: the default tool, a generated name, isolated workspace on, empty prompt (FR-2.1 to FR-2.4).
3. The user adjusts what they want, optionally types a prompt, and confirms.
4. The manager creates the workspace (FR-5.1), starts the agent, and shows the new session under the project.
5. When the agent is ready, the manager delivers the prompt (FR-4.4). Focus stays on the list.

## J-3 — Notice and answer a waiting agent

1. A session changes from Working to Waiting. The manager updates the list and rings the bell (FR-6.1).
2. The user looks at the list. Waiting sessions stand out by symbol, label, and color (FR-3.3). A one-line preview shows what the agent is asking (FR-3.5).
3. The user chooses one of two paths:
   - **Quick answer:** select the session, trigger **Quick prompt**, type the answer, confirm (FR-4.1). The user stays in the list.
   - **Full interaction:** trigger **Attach** (FR-2.6). The agent tool's own interface fills the terminal. The user interacts, then triggers **Detach** to return to the list (FR-2.7).
4. The session returns to Working, then to Idle when the agent finishes its turn.

**Alternate path:** the waiting agent shows a selection dialog that a typed prompt cannot answer. The preview makes this visible; the user attaches instead. See EC-4.2.

## J-4 — Close and reopen the manager

1. The user quits the manager. No confirmation is asked because nothing stops (FR-7.1).
2. All sessions keep running in the session host.
3. Later the user launches the manager again.
4. The manager reconciles its saved records with what is actually running (FR-7.3) and shows every session with its current status.
5. Sessions whose process ended in the meantime show as Exited.

**Alternate path:** the machine rebooted. Every session shows as Exited; workspaces and branches are intact on disk. The user deletes the sessions (keeping or removing workspaces) and spawns new ones.

## J-5 — Finish and clean up

1. The agent's work is complete and the user has merged it with their own tools.
2. The user selects the session and triggers **Delete**.
3. The manager inspects the workspace (FR-5.4):
   - **Clean and merged:** one confirmation, then the manager stops the agent if needed, removes the workspace and the branch, and removes the session from the list.
   - **Uncommitted changes or unmerged commits:** the manager states exactly what would be lost and offers three choices: *delete session, keep workspace and branch*; *delete everything*; *cancel*.
4. The list updates.

## J-6 — Stop a running agent

1. An agent goes off track or the user wants to free machine resources.
2. The user selects the session and triggers **Stop**; the manager asks for confirmation (FR-2.8).
3. The manager ends the agent process. The session shows as Exited. Its workspace is untouched.
4. The user later deletes the session (J-5). There is no restart or revive.

## J-7 — Adjust settings

1. The user triggers **Settings** from the main screen.
2. The settings screen lists: theme, mouse, bell, default tool, default isolation, session limit, key bindings (FR-9).
3. Each change applies immediately and persists.
4. For key bindings, the user selects an action, presses the new key, and the manager rejects conflicts with a clear message (FR-9.6).
5. The user closes settings and returns to the list.
