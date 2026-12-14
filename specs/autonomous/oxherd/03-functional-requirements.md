# 03 — Functional Requirements

Priority: **M** must, **S** should, **C** could.

## FR-1 — Projects

| ID | P | Requirement |
|---|---|---|
| FR-1.1 | M | The user adds a project by supplying a directory path. The project's display name defaults to the directory name and is editable. |
| FR-1.2 | M | On add, the manager verifies the directory exists and is readable, and detects whether it is a git repository. |
| FR-1.3 | M | Each project appears in the main list as a group header showing its name and a count of sessions per status. |
| FR-1.4 | M | The user folds and unfolds a project group. A folded group still shows its status counts, and visibly flags that it contains a Waiting session. |
| FR-1.5 | M | The user removes a project only when it has no sessions. Removing a project never touches files on disk. |
| FR-1.6 | S | Projects appear in the order they were added. Manual reordering is not provided. |
| FR-1.7 | S | If a project's directory disappears, the group remains, is marked "missing", and refuses new sessions. |

## FR-2 — Sessions

### Creation

| ID | P | Requirement |
|---|---|---|
| FR-2.1 | M | The user creates a session inside a project through a single form with four fields: tool, name, isolated workspace (on/off), initial prompt (optional). |
| FR-2.2 | M | The tool field offers only the supported tools that are installed. The default comes from settings. |
| FR-2.3 | M | The manager proposes a unique short name. The user may replace it. Names are unique within a project, compared without regard to letter case, and limited to letters, digits, and hyphens. |
| FR-2.4 | M | Isolated workspace defaults to the setting value. It is disabled and off for projects that are not git repositories. |
| FR-2.5 | M | The manager refuses to create a session when the number of non-Exited sessions equals the session limit, and states the limit and where to change it. |

### Interaction

| ID | P | Requirement |
|---|---|---|
| FR-2.6 | M | **Attach:** the user opens a session's full agent interface. The agent tool receives all keyboard and mouse input except the detach key. |
| FR-2.7 | M | **Detach:** one key returns the user to the main list with the same session selected. The agent keeps running. |
| FR-2.8 | M | **Stop:** after confirmation, the manager ends the agent process. The session becomes Exited. The workspace is unchanged. |
| FR-2.9 | M | **Delete:** removes the session from the list, stopping it first if needed, and applies the workspace rules in FR-5.4. |
| FR-2.10 | M | An Exited session supports only viewing its last output and Delete. It cannot be restarted, revived, or forked. |
| FR-2.11 | S | Attaching to an Exited session shows its final captured output read-only, when still available. |

## FR-3 — Session list and live status

| ID | P | Requirement |
|---|---|---|
| FR-3.1 | M | The main screen is a single list of projects with their sessions nested beneath. |
| FR-3.2 | M | Each session row shows: status symbol and label, name, tool, branch (or "project dir"), and time in the current status. |
| FR-3.3 | M | The manager shows one of five statuses per session: |

| Status | Meaning |
|---|---|
| Starting | The agent tool is launching and not yet ready for input |
| Working | The agent is producing output or running actions |
| Waiting | The agent is blocked on the user: a permission request, a question, or a choice |
| Idle | The agent finished its turn and accepts a new prompt |
| Exited | The agent process has ended |

| ID | P | Requirement |
|---|---|---|
| FR-3.4 | M | The list reflects a status change within 2 seconds of it occurring, without user action. |
| FR-3.5 | S | The selected session shows a short preview of its most recent output lines, so the user can see what a Waiting agent is asking. |
| FR-3.6 | M | Status is conveyed by symbol and text as well as color. |
| FR-3.7 | S | Within a project, sessions are ordered by creation time. A one-key action jumps the selection to the next Waiting session across all projects. |
| FR-3.8 | M | When the manager cannot determine a status with confidence, it shows Working rather than guessing Waiting or Idle. *[Assumption A-3]* |
| FR-3.9 | M | The main screen always displays a one-line summary of the primary keys. |

## FR-4 — Quick prompt

| ID | P | Requirement |
|---|---|---|
| FR-4.1 | M | With a session selected, **Quick prompt** opens a text input. On confirm, the manager delivers the text to that session as if the user had typed and submitted it there. |
| FR-4.2 | M | With a project header selected, **Quick prompt** opens the new-session form with the cursor in the prompt field (spawn with prompt). |
| FR-4.3 | M | The input supports multi-line text and paste. Cancel discards the text without sending. |
| FR-4.4 | M | A prompt sent to a Starting session is held and delivered once the session is ready. A prompt to an Exited session is refused with a message. |
| FR-4.5 | S | A prompt sent to a Working session is delivered immediately; the agent tool decides how to queue or handle it. |
| FR-4.6 | M | After sending, focus returns to the list and the session's status updates normally. |

## FR-5 — Isolated workspaces

| ID | P | Requirement |
|---|---|---|
| FR-5.1 | M | When isolation is on, the manager creates a new branch from the project's currently checked-out commit and a worktree for it, then starts the agent there. |
| FR-5.2 | M | Worktrees live in one predictable location beside the project directory, in a folder named `<project>-oxherd`, with one subfolder per session name. |
| FR-5.3 | M | Branch names follow the fixed pattern `oxherd/<session-name>`. |
| FR-5.4 | M | On Delete, the manager checks the workspace for uncommitted changes and for commits not contained in any other branch. If neither exists, it removes worktree and branch after one confirmation. If either exists, it lists what would be lost and offers: keep workspace and branch, delete everything, or cancel. |
| FR-5.5 | M | The manager never merges, rebases, pushes, or commits. Integration is the user's job. |
| FR-5.6 | M | If workspace creation fails (name collision, repository error), the manager shows the underlying reason and offers to run the session in the project directory or cancel. Nothing is left half-created. |
| FR-5.7 | M | With isolation off, the session runs in the project directory, the row shows "project dir", and Delete never removes files. |
| FR-5.8 | S | The manager warns when a second non-isolated session is created in the same project, since the two agents share files. |

## FR-6 — Attention cue

| ID | P | Requirement |
|---|---|---|
| FR-6.1 | M | The manager emits one terminal bell when a session changes from Working to Waiting or from Working to Idle. |
| FR-6.2 | M | No bell sounds for the session the user is currently attached to. |
| FR-6.3 | S | Several transitions within a short interval produce a single bell. |
| FR-6.4 | M | The bell is on by default and can be turned off in settings. |
| FR-6.5 | M | The bell only sounds while the manager is running. Transitions that happen while it is closed are visible in the list on next launch, without a bell. |

## FR-7 — Persistence

| ID | P | Requirement |
|---|---|---|
| FR-7.1 | M | Quitting the manager does not stop any session and requires no confirmation. |
| FR-7.2 | M | Projects, session records, and settings persist across manager restarts. |
| FR-7.3 | M | On launch, the manager reconciles saved records with the sessions actually running: running sessions resume live status; recorded sessions with no process show as Exited. |
| FR-7.4 | S | A running session that the manager owns but has no record of is listed under an "Unassigned" group so it can be attached or stopped. |
| FR-7.5 | M | Only one instance of the manager controls the session set at a time. A second instance explains this and exits. *[Assumption A-4]* |
| FR-7.6 | M | Sessions do not survive a machine restart; they appear as Exited afterward. |
| FR-7.7 | M | Sessions survive machine sleep. On wake the manager refreshes every status and rings at most one bell for transitions that completed during sleep. |

## FR-8 — Supported agent tools

| ID | P | Requirement |
|---|---|---|
| FR-8.1 | M | At launch the manager detects which of the two supported tools are installed and reports any that are missing. |
| FR-8.2 | M | The manager starts each tool exactly as the user would by hand, in the session's workspace, with the user's existing environment, login, and configuration. |
| FR-8.3 | M | The manager recognizes the Starting, Working, Waiting, and Idle states for each supported tool. |
| FR-8.4 | M | The manager passes no credentials and stores none. |
| FR-8.5 | S | If a tool's interface changes so that status detection fails, the session remains fully usable through Attach and shows Working (FR-3.8). |

## FR-9 — Settings and personalization

| ID | P | Requirement |
|---|---|---|
| FR-9.1 | M | Theme: light, dark, or follow the system preference. Changes apply immediately. |
| FR-9.2 | M | Mouse support: on by default; can be turned off. |
| FR-9.3 | M | Bell: on/off. |
| FR-9.4 | M | Default tool and default isolation (on/off) for new sessions. |
| FR-9.5 | M | Session limit: default 10, minimum 1. Lowering it below the current count stops nothing; it only blocks new sessions. |
| FR-9.6 | M | Key bindings: every main-screen action and the detach key are remappable. The manager rejects a binding already in use and offers a reset to defaults. |
| FR-9.8 | M | Default key bindings are identical on Linux and macOS and use only keys that terminals on both platforms deliver without extra configuration. |
| FR-9.7 | M | Settings are edited in a settings screen inside the manager and take effect without restart. |

## FR-10 — Input

| ID | P | Requirement |
|---|---|---|
| FR-10.1 | M | Every action is available from the keyboard. |
| FR-10.2 | M | With mouse support on: click selects a row, click on a project header folds or unfolds it, double-click attaches, the wheel scrolls the list. |
| FR-10.3 | M | Destructive actions (Stop, Delete) always require confirmation and default to the non-destructive choice. |
| FR-10.4 | S | A help overlay lists all actions with their current bindings. |

### Default actions

| Action | Scope |
|---|---|
| Move selection up / down | List |
| Fold / unfold project | Project header |
| Add project | List |
| New session | Project or session |
| Quick prompt | Project (spawn) or session (send) |
| Attach | Session |
| Detach | Attached session |
| Jump to next Waiting | List |
| Stop | Session |
| Delete | Session, or empty project |
| Settings | List |
| Help | List |
| Quit | List |
