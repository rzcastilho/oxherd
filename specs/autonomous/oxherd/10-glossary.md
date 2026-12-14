# 10 — Glossary

| Term | Definition |
|---|---|
| **Agent tool** | A command-line AI coding assistant the user has installed. The manager supports two: Claude Code and Antigravity |
| **Attach** | Opening a session's full agent interface inside the manager's terminal |
| **Bell** | The terminal's audible alert, used as the attention cue |
| **Branch prefix** | The fixed leading part of every branch name the manager creates: `oxherd/` |
| **Detach** | Leaving an attached session and returning to the list while the agent keeps running |
| **Exited** | Session status: the agent process has ended. Terminal state |
| **Fold** | Collapsing a project group so its sessions are hidden and only the header with status counts shows |
| **Idle** | Session status: the agent finished its turn and accepts a new prompt |
| **Isolated workspace** | A branch plus worktree created for one session so its changes stay separate |
| **Manager** | oxherd, the product specified here |
| **oxherd** | The product name and its launch command |
| **Pending prompt** | A prompt held for a Starting session until it is ready |
| **Project** | A directory registered by the user, normally a git repository; the grouping unit of the list |
| **Project directory** | The project's original checkout, as opposed to a session's worktree |
| **Quick prompt** | Sending text to a session, or spawning a session with text, from the list without attaching |
| **Reconcile** | At launch, matching saved session records against sessions actually running |
| **Session** | One running instance of an agent tool, belonging to a project |
| **Session host** | The local service that keeps agent terminals alive independently of the manager |
| **Session limit** | The maximum number of non-Exited sessions; default 10 |
| **Spawn** | Creating a new session, usually with an initial prompt |
| **Starting** | Session status: the agent tool is launching and not yet ready for input |
| **Status** | One of Starting, Working, Waiting, Idle, Exited |
| **Stop** | Ending a session's agent process without removing the session or its workspace |
| **Tool adapter** | The part of the manager that knows how to launch one agent tool and recognize its states |
| **Unassigned** | List group for running sessions the manager owns but has no saved record for |
| **Waiting** | Session status: the agent is blocked on a permission request, question, or choice from the user |
| **Working** | Session status: the agent is producing output or performing actions |
| **Worktree** | An additional checkout of a repository in its own folder, tied to its own branch |
