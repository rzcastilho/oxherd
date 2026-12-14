# 08 — Edge Cases and Error Handling

## EC-1 — Startup and environment

| ID | Situation | Behavior |
|---|---|---|
| EC-1.1 | No supported agent tool installed | The manager opens, explains that no sessions can be created, and lists which tools it looks for. Existing records remain visible |
| EC-1.2 | Only one of the two tools installed | The new-session form offers only that tool. Existing sessions of the missing tool show as Exited |
| EC-1.3 | Session host unavailable | The manager explains what is missing and exits without changing saved state |
| EC-1.4 | Saved state unreadable | Start with defaults, keep the damaged copy aside, tell the user once, list rediscovered sessions under "Unassigned" |
| EC-1.5 | Second manager instance launched | The second instance explains that one is already running and exits |
| EC-1.6 | After machine restart | All recorded sessions show Exited; workspaces remain on disk |
| EC-1.7 | Machine sleeps and wakes (laptop lid) | Sessions resume; statuses refresh on wake; at most one bell; "time in status" counts wall-clock time including sleep |
| EC-1.8 | Agent lost its network connection during sleep | The agent tool reports its own error; the session shows whatever state the tool lands in, usually Idle or Waiting |

## EC-2 — Empty, loading, and layout states

| ID | Situation | Behavior |
|---|---|---|
| EC-2.1 | No projects | Centered hint with the Add project key |
| EC-2.2 | Project with no sessions | Header with "no sessions" and the New session key |
| EC-2.3 | All projects folded | Headers still show status counts and Waiting flags |
| EC-2.4 | Session Starting for a long time | After 30 seconds the row adds "slow start"; the user can attach to see why (first-run prompts, login required) |
| EC-2.5 | Terminal too small for the list | Columns drop in priority order; below a minimum size, a single message asks the user to enlarge the window |
| EC-2.6 | Terminal resized while attached | The agent tool receives the new size; the list re-lays out on detach |
| EC-2.7 | Very long names or preview lines | Truncated with an ellipsis; never wrapped |

## EC-3 — Session creation

| ID | Situation | Behavior |
|---|---|---|
| EC-3.1 | Session limit reached | Refuse, state the limit and the count, point to settings |
| EC-3.2 | Duplicate session name in the project | Inline error on the name field; the form stays open |
| EC-3.9 | New session or branch name differs from an existing one only by letter case | Treated as a duplicate (EC-3.2) on both platforms |
| EC-3.3 | Branch or worktree folder already exists | Show the collision; offer a different name, run in project directory, or cancel |
| EC-3.4 | Repository has no commits yet | Isolation unavailable; explain and offer project directory |
| EC-3.5 | Project directory has uncommitted changes | Isolation still starts from the last commit; the form notes that uncommitted changes are not carried into the workspace |
| EC-3.6 | Agent tool exits immediately | Session becomes Exited; last output is viewable; the workspace just created is removed automatically because it is untouched |
| EC-3.7 | Agent tool asks for login or first-run setup | The session shows Waiting or stays Starting with "slow start"; the pending prompt is held, not typed into the setup screen |
| EC-3.8 | Disk full during workspace creation | Roll back, show the reason, create nothing |

## EC-4 — Prompts and status

| ID | Situation | Behavior |
|---|---|---|
| EC-4.1 | Quick prompt to an Exited session | Refused with a message; text is kept in the input so the user can copy it |
| EC-4.2 | Quick prompt while the agent shows a choice dialog rather than a text field | The manager warns that the session is asking for a selection and suggests Attach; the user may still send *[Assumption A-7]* |
| EC-4.3 | Session exits between opening the input and confirming | Same as EC-4.1 |
| EC-4.4 | Empty prompt confirmed | Nothing is sent; the input closes |
| EC-4.5 | Status flickers rapidly between Working and Idle | Transitions are smoothed; a status must hold briefly before it is displayed or rings the bell |
| EC-4.6 | Agent output is in an unrecognized shape after a tool update | Status shows Working; a subtle marker indicates low confidence; Attach works normally |
| EC-4.7 | Many sessions finish at once | One bell; each row updates individually |
| EC-4.8 | Session becomes Waiting while manager is closed | No bell. On next launch the row shows Waiting with the correct time in status where it can be determined, otherwise time since launch |

## EC-5 — Stop and delete

| ID | Situation | Behavior |
|---|---|---|
| EC-5.1 | Delete a Working session | Confirmation states the agent is mid-task and will be stopped |
| EC-5.2 | Workspace has uncommitted changes | List the changed file count; offer keep / delete everything / cancel; default cancel |
| EC-5.3 | Workspace has unmerged commits | List the commit count; same three choices |
| EC-5.4 | Workspace folder was removed by hand | Delete the session record, attempt to clean the leftover branch reference, report what was done |
| EC-5.5 | Branch is checked out elsewhere or deletion fails | Remove what can be removed, keep the session out of the list, and report exactly what remains for manual cleanup |
| EC-5.6 | Agent does not end on Stop | Escalate to a forced end after a short grace period; report if even that fails |
| EC-5.7 | Remove a project that still has sessions | Refused; the message names the count |
| EC-5.8 | Project directory deleted while sessions run | Project marked "missing"; sessions continue or exit on their own; Delete skips workspace checks that can no longer run and says so |

## EC-6 — Settings

| ID | Situation | Behavior |
|---|---|---|
| EC-6.1 | Key binding conflict | Rejected; the message names the action currently using the key |
| EC-6.6 | User binds a key combination that the macOS terminal or system intercepts | Same as EC-6.2; the help overlay notes that some modifier keys need terminal configuration on macOS |
| EC-6.2 | Binding a key the terminal cannot deliver | The capture step times out with an explanation; the old binding stays |
| EC-6.3 | User unbinds Quit or Detach | Not allowed; these actions always have a binding |
| EC-6.4 | Session limit set below current count | Accepted; nothing stops; new sessions are blocked until the count falls |
| EC-6.5 | Theme "system" with no detectable preference | Uses dark |

## Error message standard

Every error states: what failed, what was left unchanged, and the next available action. Underlying messages from version control or the agent tool are shown verbatim beneath the manager's own summary.
