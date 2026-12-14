# 01 — Personas and Jobs

## Persona P-1 — The solo parallel developer (only persona)

| Aspect | Description |
|---|---|
| Who | An experienced software developer working alone on a Linux workstation or a macOS laptop, sometimes both |
| Context | Lives in the terminal. Works on two to five repositories. Hands routine or well-specified tasks to coding agents while doing design, review, and other work personally |
| Tools | Has Claude Code and Antigravity installed, authenticated, and configured to taste |
| Habits | Keyboard first, uses the mouse occasionally. Switches between light and dark terminal themes depending on time of day |
| Volume | Typically 3 to 6 agents active, peaks near 10 |
| Frustrations | Losing track of which agent needs an answer; agents idling unnoticed; agents stepping on each other's files; setting up a branch and a folder by hand for every task |
| Goals | Keep every agent busy, answer blocked agents quickly, keep each task's changes separate and easy to merge or discard |
| Non-goals | Does not want the manager to replace or reinterpret the agent tools, and does not want another configuration surface to maintain |

There are no secondary personas. The manager has no administrator, operator, or support role.

### Edge variants of P-1

| Variant | Consideration |
|---|---|
| Occasional use | Returns after days away; must understand the list at a glance without re-learning keys. The main screen always shows the key hints |
| Keyboard only | Every action is available without a mouse |
| Mouse leaning | Selecting, folding, and opening sessions work by click and scroll |
| Reduced color perception | Status never depends on color alone; each status has a distinct symbol and text label |
| Laptop use | Closes the lid with agents running; expects an accurate list on wake, without a burst of bells |
| Small terminal | The list stays usable in a narrow or short terminal window |

## Jobs to be done

| ID | Priority | Job |
|---|---|---|
| JTBD-1 | Must | When several agents are running, I want to see the state of all of them at once, so I know where my attention is needed |
| JTBD-2 | Must | When an agent stops to ask something or finishes, I want to be alerted without watching the screen, so the agent does not sit idle |
| JTBD-3 | Must | When I have a new task, I want to start an agent on it in seconds with its own branch and folder, so tasks never mix |
| JTBD-4 | Must | When an agent needs a short answer or a follow-up instruction, I want to send it from the list, so I do not lose my place |
| JTBD-5 | Must | When an agent needs real interaction, I want to step into its full interface and step back out, so I get the tool's complete experience |
| JTBD-6 | Should | When I close my terminal or the manager, I want the agents to keep working, so long tasks are not tied to one window |
| JTBD-7 | Should | When a task is finished, I want to remove the session and its workspace safely, so I do not lose unmerged work by accident |
| JTBD-8 | Could | When I work at different times of day or on different keyboards, I want to adjust theme and keys, so the tool fits my setup |

## Key scenarios

1. **Morning start.** The user opens the manager. Three sessions from yesterday are still listed: two idle, one waiting for input. The user answers the waiting one from the list and gives the idle ones new instructions.
2. **Fan-out.** The user has four independent tickets in one repository. The user spawns four sessions, each with a prompt and its own workspace, then goes back to their own work.
3. **Bell interrupt.** While the user writes code elsewhere, the bell sounds. The user glances at the manager, sees which session is waiting, attaches, approves the request, and detaches.
4. **Cleanup.** A task is merged. The user deletes the session; the manager removes the workspace and branch after confirming nothing unmerged remains.
