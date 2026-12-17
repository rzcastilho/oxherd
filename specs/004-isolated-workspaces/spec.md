# Feature Specification: Isolated Workspaces with Safe Cleanup

**Feature Branch**: `feature/004-isolated-workspaces`

**Created**: 2026-12-14

**Status**: Draft

> **Superseded by 019 (2026-12-17)**: the worktree layout, the branch name, and the "project has no parent
> folder" reason below no longer hold. Since [019](../019-workspaces-worktrees-under-oxherd-worktr/spec.md): the worktree is
> `<user home>/.oxherd/worktrees/<project folder name>-<project hash>/<session name>`; the branch is
> `oxherd/<session name>-<project hash>` (`<project hash>` = first 8 lower-case hex characters of the
> SHA-256 of the project's canonical absolute path, lower-cased); both are computed once at creation and
> saved; nothing is created beside the project folder, so isolation no longer depends on a parent folder
> (the `NoParent` reason and its text are removed). Collision rules 1 and 2 apply to the full branch name
> with the hash; rules 3 and 4 apply inside `~/.oxherd/worktrees`. Sessions saved in the layout below keep
> loading and working (saved path and branch are used). The text below is kept as history.

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/004-isolated-workspaces.md (id 004, isolated-workspaces). Use SPECIFY_FEATURE_DIRECTORY=specs/004-isolated-workspaces. Use GIT_BRANCH_NAME=feature/004-isolated-workspaces — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

Resolved by the clarify reviewer. "Source" items come from the constitution, the macro-spec, the breakdown file, or the specs and code of 001–003. "Default" items are conventional choices recorded under constitution Principle I ("settle ambiguity by an explicit assumption and proceed with the conservative option"). No item needed a human decision. The requirement text below has been realigned to these answers.

- Q: Constitution IV says "Each session gets its own git worktree and branch. Agents never share a working directory", yet this spec keeps sessions that run in the project directory (switch off, or isolation unavailable). Which wins? → A (source: macro-spec FR-5.7 and FR-5.8, breakdown prompt "defaulting to on, and stays disabled for projects that are not git repositories", 003 shipped behavior; constitution Governance "Any deviation MUST be recorded in the plan's Complexity Tracking table"): Isolation is the default whenever it is possible, and a session runs in the project directory only by the user's explicit choice or because isolation is impossible, always with the shared-files warning of FR-004 when another project-directory session is live. The plan MUST record this as a deviation from constitution IV in its Complexity Tracking table (rejected simpler alternative: refusing sessions in non-repository projects, which removes 003 behavior that the macro-spec requires). Test: FR-001 default-on and FR-004 warning tests.
- Q: What does "the project is a git repository" mean for the switch? → A (source: 002 FR-003 "its top level, not a subdirectory of one"; default for the live check): Isolation is available only when all hold, checked when the form opens and again on confirm (never from the stored 002 flag alone): git is found on the search path; the project directory is the top level of a git working tree; that repository has a checked-out commit; the project directory has a parent folder. Otherwise the switch is off and disabled with exactly one reason line, checked in this order: `Isolation unavailable: git was not found on the search path.` · `Isolation unavailable: <path> is not the top folder of a git repository.` · `Isolation unavailable: the repository has no commits yet.` · `Isolation unavailable: <path> has no parent folder for the workspace folder.` A project directory that is a subdirectory of a repository is reported as not the top folder. Test: one fixture per reason, assert switch state and exact line.
- Q: 001 deferred the git check to this slice. Does a missing git block launch? → A (source: 001 clarification "That slice adds the git check"; default): No. Git is needed only for isolation, so a missing git disables the switch (reason above) and leaves every other feature working. The lookup runs like the 003 tool lookup: each time New session is triggered and again on confirm, nothing cached. Delete of an isolated session with git missing is a check that cannot be completed (FR-023).
- Q: Which environment do the manager's own git commands use? → A (default; protects the "leave the repository as it was" rule): The manager's own git commands run with the project directory (or the worktree folder) as the explicit target and with the repository-location variables `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_COMMON_DIR`, and `GIT_CEILING_DIRECTORIES` removed, so a stray value in the manager's environment cannot redirect them to another repository. The agent's environment stays exactly as 003 FR-008 defines. Decisions (collisions, counts, availability) MUST be made from git's machine-readable output, never by matching message text, so they do not depend on the user's language; message text is only shown verbatim. Test: launch with `GIT_DIR` pointing at a second temporary repository and assert it is untouched.
- Q: How exactly is a name collision detected before creating anything? → A (source: constitution IV, EC-3.9; default for the exact rule): Comparing without regard to letter case (Unicode lower-casing, as in 002), creation is a collision failure when any of these exists: a local branch equal to `oxherd`, to `oxherd/<name>`, or starting with `oxherd/<name>/`; a file (not a folder) at `<project>-oxherd`; an entry in `<project>-oxherd` equal to `<name>`; a worktree registered by git at the target path, even if its folder is gone. The summary names which one: `branch <existing> already exists`, `folder <existing path> already exists`, or `git already has a worktree registered at <path>`. Test: one fixture per rule, including `oxherd/Fix-Login` vs `fix-login` and a branch named `Oxherd`, on Linux.
- Q: Which failures get the three-choice dialog of FR-009, and which get the 003 error? → A (source: breakdown "on failure (existing branch or folder, repository error, full disk) the manager shows the underlying git message"; default for the split): Failures of a workspace step (availability re-check on confirm, collision pre-check, creating the shared folder, creating the branch, creating the worktree) show the FR-009 dialog with its three choices. Failures after the workspace exists (the session host refuses the terminal, the agent cannot be started, the record cannot be saved) first roll back the workspace under FR-007, then show the 003 FR-009 error with ` The isolated workspace was removed again.` appended to its summary; "run in project directory" is not offered because the cause is not the workspace. Test: inject each failure, assert the dialog or error and the unchanged repository.
- Q: Which keys act in the creation-failure dialog? → A (default; mirrors FR-016): `n` = different name, `p` = run in project directory; `Enter`, `Esc`, and every other key cancel.
- Q: What counts as one changed file? → A (default; source "each file counted once" in FR-014): One path in git's status of the worktree, with untracked folders expanded to their individual files, ignored files excluded, and a rename or copy counted once (by its new path). A file both staged and modified counts once. Test: fixture with one modified, one staged-and-modified, one deleted, one renamed, an untracked folder holding 2 files, and one ignored file ⇒ 6.
- Q: Which refs make a commit "contained in another branch"? → A (source: macro-spec FR-5.4 "commits not contained in any other branch"; default for the edges): Only local branches other than the workspace's own branch, and remote-tracking branches (as last fetched by the user; the manager never fetches). Tags, the project directory's detached commit, other worktrees' detached commits, and the reflog do not protect a commit, because deleting the branch can make it unreachable in the user's view. The count is the number of distinct commits reachable from the workspace's branch or the worktree's current commit and from none of those branches. Test: fixtures for a commit protected only by a tag (counted), only by `origin/<x>` (not counted), and only by another `oxherd/*` branch (not counted).
- Q: What does "untouched" mean for the automatic removal of FR-012? → A (source: EC-3.6; default for the test): All hold: the changed-file count of FR-014 is 0; the branch still points at its recorded starting commit; the worktree's current commit is the starting commit. Ignored files inside the worktree do not make it touched and are removed with it. Removal failures are reported as in FR-022 and the row keeps the branch name. EC-3.6's "last output is viewable" is not part of this slice (003 has no output view). Test: fake agent that exits at once, with injected clock and a scripted first liveness poll.
- Q: How does Delete treat a session whose workspace was removed automatically? → A (default): Like a non-isolated session: the 003 confirmation `Delete "<name>"? Files are not touched.`, only `y` confirms, and no git command or file removal runs, even if a branch or folder with the old name exists again.
- Q: In which order does Delete save the state and remove the workspace? → A (source: 003 edge case "Delete is not applied (record stays)" when state cannot be written; default for the order): (1) End the agent if running (003), then repeat the check (FR-018). (2) Save the state without the session; if saving fails, nothing is removed, the record stays, and the 003 error is shown. (3) Remove the worktree, then the branch, reporting any failure under FR-022. A crash between (2) and (3) leaves an untracked leftover, never lost work; the next session with that name meets a collision (Story 4). If the agent cannot be ended (003 Story 5 scenario 6), the record is kept and the workspace is not touched.
- Q: What does Delete report when the folder is gone and the branch is gone too? → A (default; extends FR-021): `Deleted "<name>". Its workspace folder <path> and branch oxherd/<name> were already gone; removed the stale registration.` (the clause `removed the stale registration` is dropped when git has none). A clean Delete where everything was present shows no report beyond the row leaving the list.
- Q: Where is the uncommitted-changes note computed, and is it live? → A (default): The note's check runs once when the form opens (with the availability check) and is not refreshed while the form is open; toggling the switch only shows or hides the stored result. A failure of that check shows no note and does not block creation.
- Q: Which saved-state version does this slice write? → A (source: 003 clarification "The format version becomes 3"; default for the step): Version 4. Version 3 loads as valid with every session non-isolated; versions 1 and 2 load as in 003 (zero sessions); none of them is rewritten until the first change; a version above 4 is treated as written by a newer build (001 behavior). A workspace record holds the absolute folder path, which MUST equal `<parent of project path>/<final component of project path>-oxherd/<session name>` exactly, the branch name `oxherd/<session name>` exactly, the starting commit as a full hexadecimal object id, and the automatic-removal flag; any mismatch is damaged state (001 preserve-aside path).
- Q: Are submodules and git hooks handled? → A (default; INT-3 allowed operations): The manager runs only the operations of INT-3. Submodules are not initialized in the workspace, and repository hooks run as git runs them during worktree creation; a hook that fails makes creation fail with its message verbatim (FR-009) and is rolled back.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start an agent in its own workspace (Priority: P1)

A developer opens the New session form on a project that is a git repository with at least one commit. The isolated-workspace switch is on by default. They confirm. The manager creates the branch `oxherd/<session-name>` from the project's currently checked-out commit, creates a worktree for it in a folder named `<project>-oxherd` beside the project directory (one subfolder per session), and starts the agent in that worktree. The new row shows the branch name where it used to show "project dir". Two agents started this way in the same project never see each other's files.

**Why this priority**: Colliding changes between parallel agents are one of the three problems the product exists to solve. This is the smallest slice that removes that problem: one switch, one branch, one worktree, one running agent.

**Independent Test**: Create a temporary git repository with one commit and a fake agent executable that records its working directory. Launch the manager against a private session host and a temporary state directory. Feed New session and Enter as key events. Assert the branch exists at the project's commit, the worktree folder is at the expected sibling path, the fake agent runs in that folder, the row shows the branch name, and saved state records the workspace. Repeat for a second session and assert the two working directories differ.

**Acceptance Scenarios**:

1. **Given** a project that is a git repository with at least one commit, **When** the user opens the New session form, **Then** the isolated-workspace switch is shown on, and the user can toggle it with the keyboard.
2. **Given** the form with the switch on and the name `fix-login`, **When** the user confirms, **Then** branch `oxherd/fix-login` exists pointing at the commit that was checked out in the project directory, a worktree for it exists in `<project>-oxherd/fix-login` beside the project directory, and the agent is running with that worktree as its working directory.
3. **Given** the session was created with isolation, **Then** its row shows the branch name `oxherd/fix-login` in place of "project dir", and the project directory's files, branch, and checked-out commit are unchanged.
4. **Given** the project directory has uncommitted changes, **When** the form is open with the switch on, **Then** the form shows a note that uncommitted changes are not carried into the workspace, and the new workspace contains none of them.
5. **Given** the project directory is on a detached commit, **When** the user confirms an isolated session, **Then** the branch starts from that commit.
6. **Given** two isolated sessions in the same project, **When** the agents change files in their own workspaces, **Then** neither change appears in the other workspace or in the project directory.
7. **Given** the agent exits immediately after starting and the workspace is untouched (no changes, no commits), **When** the manager observes the exit, **Then** the session becomes Exited, the worktree folder and the branch are removed automatically, the row says the workspace was removed, and only Delete remains available.
8. **Given** the agent exits and the workspace has changes or commits, **Then** the workspace is kept, the session becomes Exited, and the row still shows the branch name.

---

### User Story 2 - Delete a finished session without losing work (Priority: P1)

The developer selects a session and triggers **Delete**. The manager inspects the workspace for uncommitted changes and for commits contained in no other branch. If there is nothing to lose, one confirmation removes the worktree and the branch and takes the session off the list. If there is something to lose, the manager says how many files are changed and how many commits are unmerged and offers three choices: keep workspace and branch, delete everything, or cancel. Cancel is the default. The manager never commits, merges, rebases, pushes, pulls, fetches, stashes, or resets on the developer's behalf.

**Why this priority**: Destroying unmerged work is the worst failure the product can have. Creation without safe deletion is not shippable.

**Independent Test**: In temporary repositories, create isolated sessions and prepare each workspace: untouched; with an uncommitted edit; with an untracked file; with a commit not in any other branch; with a commit that was merged into the project's branch. Drive Delete and assert the dialog, the counts, the default, and the filesystem and branch state after each choice. Wrap the git executable to record every subcommand and assert none of the forbidden ones was run.

**Acceptance Scenarios**:

1. **Given** an isolated session whose workspace has no uncommitted changes and whose branch holds no commit that is missing from another branch, **When** the user triggers Delete, **Then** a single confirmation appears; on confirm the worktree folder and the branch `oxherd/<name>` are removed and the row leaves the list.
2. **Given** a workspace with 3 changed files (modified, staged, or untracked and not ignored), **When** the user triggers Delete, **Then** the dialog states 3 changed files, offers keep workspace and branch, delete everything, and cancel, and the default (Enter, Esc, or any other key) is cancel with nothing changed.
3. **Given** a workspace whose branch has 2 commits contained in no other branch, **When** the user triggers Delete, **Then** the dialog states 2 unmerged commits with the same three choices and the same default.
4. **Given** a workspace with both kinds of work, **Then** the dialog states both counts in one message.
5. **Given** the dialog is open, **When** the user chooses keep workspace and branch, **Then** the session leaves the list, the worktree folder, its files, and the branch remain exactly as they were, and the manager no longer tracks them.
6. **Given** the dialog is open, **When** the user chooses delete everything, **Then** the worktree folder and the branch are removed, even with uncommitted changes or unmerged commits, and the session leaves the list.
7. **Given** the session's agent is still running, **When** the user confirms or chooses a deleting option, **Then** the agent is ended first as in Stop, the workspace is checked again once the agent has ended, and if the check now finds changes or commits the user had not been told about, the dialog is shown again with the new counts instead of deleting.
8. **Given** a non-isolated session, **When** the user triggers Delete, **Then** it behaves as before this feature: one confirmation, no file is removed.
9. **Given** any sequence of create, stop, and delete operations, **Then** the manager never ran commit, merge, rebase, push, pull, fetch, stash, or reset, and never removed a file outside a workspace it created.

---

### User Story 3 - Choose isolation, with clear limits (Priority: P2)

The developer can turn isolation off for a session, and the form explains when isolation is not possible. For a project that is not a git repository, or a repository with no commits yet, the switch is shown off and disabled with a reason, and the session can still run in the project directory. With the switch off, the session runs in the project directory exactly as in the previous slice.

**Why this priority**: Not every project is a repository and not every task needs a branch. This keeps the product usable everywhere, but it is secondary to the isolation itself.

**Independent Test**: Register three temporary projects (a plain directory, a repository with no commits, a repository with commits). Open the form for each and assert the switch state and reason line. Confirm with the switch off in the repository and assert no branch and no worktree appear and the agent runs in the project directory.

**Acceptance Scenarios**:

1. **Given** a project that is not a git repository, **When** the form opens, **Then** the switch is off and disabled (never focused, not toggleable) and a line states that isolation is unavailable because the directory is not a git repository.
2. **Given** a git repository with no commits, **When** the form opens, **Then** the switch is off and disabled and a line states that isolation is unavailable because the repository has no commits yet.
3. **Given** git is not found on the search path, or the project directory is a subdirectory of a repository rather than its top folder, **When** the form opens, **Then** the switch is off and disabled with the matching reason line from Clarifications, and a session can still be created in the project directory.
4. **Given** a repository project, **When** the user turns the switch off and confirms, **Then** the session runs in the project directory, the row shows "project dir", and no branch or worktree is created.
5. **Given** a project that already has a non-Exited non-isolated session, **When** the form opens with the switch off, **Then** the form warns that two agents will share files in the project directory; **When** the switch is on, **Then** that warning is not shown (isolated agents do not share files with it).
6. **Given** the form with the switch on, **When** the user turns it off, **Then** the uncommitted-changes note disappears; turning it on again shows it again when the project directory has uncommitted changes.

---

### User Story 4 - Recover when the workspace cannot be created (Priority: P2)

Creating a workspace fails: the branch or folder already exists, the repository reports an error, or the disk is full. The manager shows its own summary and, beneath it, the underlying git message verbatim. The repository is left as it was and nothing is half-created. The developer chooses one of three ways forward: a different name, run in the project directory, or cancel.

**Why this priority**: Failures are normal (a branch from a kept workspace, a read-only parent folder). Without a clean recovery path, the developer is left to repair a half-made repository by hand.

**Independent Test**: With temporary repositories, provoke each failure: pre-create the branch, pre-create the folder, make the parent folder read-only, and inject a disk-full failure at each step of creation. Assert after each that the branch list, worktree list, and folder tree equal what they were before, that the summary and verbatim message are shown, and that each of the three choices behaves as described.

**Acceptance Scenarios**:

1. **Given** branch `oxherd/fix-login` already exists (for example from a workspace kept earlier), **When** the user confirms an isolated session named `fix-login`, **Then** the manager's collision pre-check shows the summary naming the existing branch, offers the three choices, and has created nothing (a pre-check collision has no underlying git message to show).
2. **Given** the folder `<project>-oxherd/fix-login` already exists, **Then** the same happens.
3. **Given** a failure after the branch was created but before the agent started (for example the worktree step fails or the disk is full), **Then** the branch and any partial folder this attempt created are removed, and the repository and folder tree equal their state before the attempt.
4. **Given** the failure dialog, **When** the user chooses a different name, **Then** the form reopens with the entered values and the focus on the name field, and nothing is created until the user confirms again.
5. **Given** the failure dialog, **When** the user chooses run in the project directory, **Then** a non-isolated session is created with the same name and tool, and its row shows "project dir".
6. **Given** the failure dialog, **When** the user cancels (or presses Esc), **Then** nothing is created and no record is written.
7. **Given** an existing branch `oxherd/Fix-Login` (differing from the new name only by letter case), **When** the user confirms the name `fix-login`, **Then** the same collision dialog appears on both Linux and macOS and nothing is created.

---

### User Story 5 - Delete when parts of the workspace are already gone (Priority: P3)

The developer removed a worktree folder by hand, or the branch cannot be deleted because it is checked out somewhere else. Delete still takes the session off the list, removes whatever it safely can, and reports exactly what it did and what remains for manual cleanup.

**Why this priority**: These are rare but real states. The user must not end up with a session that can never be deleted, nor with silent leftovers.

**Independent Test**: Create an isolated session, remove the worktree folder with an ordinary file removal, and drive Delete. Then create another, check its branch out in a second worktree the test makes, and drive Delete. Assert the list, the report text, and the leftovers in each case.

**Acceptance Scenarios**:

1. **Given** the worktree folder was removed by hand, **When** the user triggers Delete and confirms, **Then** the session record is removed, the stale worktree registration and the leftover branch are cleaned, and a message reports what was done.
2. **Given** the worktree folder was removed by hand and the leftover branch holds commits contained in no other branch, **When** the user triggers Delete, **Then** the three-choice dialog of Story 2 appears with the unmerged-commit count, and nothing is removed until the user chooses.
3. **Given** the branch is checked out in another worktree, **When** the user deletes with everything removed, **Then** the worktree folder is removed, the branch deletion fails, the session still leaves the list, and a message states exactly what remains (the branch name and where it is checked out) with the underlying git message verbatim.
4. **Given** the worktree folder cannot be removed (for example permissions), **Then** the session leaves the list, what could be removed is removed, and a message states exactly which folder and branch remain, with the underlying message verbatim.
5. **Given** the check of the workspace cannot be completed at all (for example the repository is no longer readable), **When** the user triggers Delete, **Then** the manager shows the underlying message, states that it could not verify the workspace, never deletes the workspace's files or branch, and offers only to remove the session and keep the workspace, or cancel (default cancel).

---

### Edge Cases

- **Name collision beyond the form's own check**: session names are already unique within a project without regard to letter case; branches and folders can also pre-exist from kept workspaces or from the user's own work. Any collision, compared without regard to letter case, is a creation failure (Story 4), never an overwrite.
- **Project folder names that differ only by case**: two projects whose directories sit in the same parent and differ only by letter case would share one `<project>-oxherd` folder on a case-insensitive file system. Creation treats the existing folder as the same folder; a session-name collision inside it is a collision failure. On a case-sensitive file system, a sibling folder whose name differs from `<project>-oxherd` only by letter case is a collision failure (`folder <path> already exists`), never a second shared folder.
- **A branch named `oxherd`** (any letter case) blocks every `oxherd/<name>` branch. The collision pre-check (FR-008) reports it and offers the three recovery choices; nothing is created.
- **Base commit contained in no other branch** (project directory on a detached commit): the new branch is counted as having unmerged commits at Delete, since losing the branch could lose that commit. This is the conservative reading.
- **Detached HEAD inside the workspace**: commits made there that no branch contains count as unmerged commits at Delete.
- **Agent exits immediately but left traces** (changes or commits): the workspace is kept (Story 1, scenario 8).
- **Session limit reached**: refused before any workspace is created; nothing to roll back.
- **Stop**: ends the agent only; the workspace is unchanged.
- **Manager quits during creation or Delete**: next launch shows the saved state as written; a workspace whose session record was never saved is a leftover created by an interrupted attempt and is handled as described in Assumptions.
- **Project directory deleted while sessions run**: the workspace check cannot run; Delete follows Story 5, scenario 5.
- **Workspace changes while Delete's dialog is open**: the dialog is not live; the check is repeated after the agent ends (Story 2, scenario 7).

## Requirements *(mandatory)*

### Functional Requirements

**Form**

- **FR-001**: The isolated-workspace switch in the New session form MUST become active. It is the third focusable field after tool and name (`Tab` and `Shift+Tab` cycle through the enabled fields) and toggles with `Space`. It defaults to on whenever it is enabled.
- **FR-002** *(the "no parent folder" reason is removed by 019)*: The switch MUST be shown off, disabled, and never focused when git is not found on the search path, when the project directory is not the top folder of a git repository (including a subdirectory of one), when the repository has no commits yet, or when the project directory has no parent folder. One line beside it MUST state the first applicable reason, with the exact texts listed in Clarifications. The check MUST run live (git lookup and repository inspection, not the stored 002 flag) when the form opens and again on confirm; if isolation is no longer possible on confirm, creation fails under FR-009 and otherwise proceeds as chosen. A missing git MUST NOT block launch or any non-isolated feature.
- **FR-003**: When the switch is on and the project directory has uncommitted changes (modified, staged, deleted, or untracked and not ignored files), the form MUST show a note that uncommitted changes are not carried into the workspace. The check runs once when the form opens and is not refreshed while the form stays open; if it fails, no note is shown. The note MUST NOT block creation and MUST NOT show when the switch is off.
- **FR-004**: The shared-files warning from the previous slice MUST show only when the new session will run in the project directory (switch off or disabled) and the project already has at least one non-Exited session that runs in the project directory. Isolated sessions do not count.

**Workspace creation**

- **FR-005** *(layout and branch name superseded by 019, see the note at the top)*: With the switch on, confirm MUST create, in this order of user-visible effect, a branch named `oxherd/<session-name>` starting at the commit currently checked out in the project directory, and a worktree for that branch at `<parent of project directory>/<project directory name>-oxherd/<session-name>`. The agent MUST then start in that worktree folder, with the same command and environment rules as for a session in the project directory. The project directory's files, checked-out branch, and checked-out commit MUST NOT change.
- **FR-006**: The worktree location and the branch prefix MUST be fixed: no setting, option, or form field changes them in this slice. The base is always the currently checked-out commit; there is no base-branch choice.
- **FR-007**: Creation MUST be all-or-nothing. If any step fails (an existing branch or folder, a repository error, a full disk, a record that cannot be saved, an agent that cannot be started), everything this attempt created (branch, worktree registration, folders, session record) MUST be removed, and the repository and the folder tree beside the project MUST equal their state before the attempt. Folders that existed before the attempt MUST NOT be removed.
- **FR-008** *(rules apply to the 019 names; see the note at the top)*: Before creating anything, the manager MUST detect, comparing without regard to letter case, any of: a local branch equal to `oxherd`, to `oxherd/<name>`, or starting with `oxherd/<name>/`; a file at `<project>-oxherd`; an entry beside it whose name differs from `<project>-oxherd` only by letter case and that is not that same folder; an entry in `<project>-oxherd` equal to `<name>`; a git worktree registration at the target path (even with its folder gone). Each is a creation failure under FR-009 whose summary names the colliding branch, folder, or registration. Decisions MUST use git's machine-readable output, never message text.
- **FR-009**: On a failure of a workspace step (availability re-check, collision pre-check, creating the shared folder, the branch, or the worktree) the manager MUST show its own summary, then the underlying git (or operating-system) message verbatim beneath it, and offer three choices: **different name** (`n`), **run in project directory** (`p`), **cancel**. The summary MUST say what failed, that nothing was created and the repository is unchanged, and what the choices do. Exact text: `Could not create an isolated workspace for "<name>": <what failed>. Nothing was created and the repository is unchanged.`, then the verbatim message on the following lines. Cancel is the default: `Enter`, `Esc`, and every other key cancel. A failure after the workspace exists (session host refuses the terminal, agent cannot start, record cannot be saved) MUST roll the workspace back under FR-007 and then show the 003 creation error with ` The isolated workspace was removed again.` appended to its summary, without the three choices.
- **FR-010**: **Different name** MUST reopen the New session form with the previous tool and name and switch state, focus on the name field, and create nothing yet. **Run in project directory** MUST create a non-isolated session with the same name and tool as in the previous slice. **Cancel** MUST create nothing and write nothing.
- **FR-011**: After a successful creation the session MUST be selected, its row MUST show the branch name `oxherd/<session-name>` in place of "project dir", and saved state MUST be written before the session is shown as created. The row drops, in order as the width narrows: the tool column, then the branch column, then the name is truncated with an ellipsis.
- **FR-012**: If the agent ends before the manager first observes it running (within the 2-second detection bound of the previous slice) and the workspace has no uncommitted changes and no commits beyond its starting commit, the manager MUST remove the worktree and the branch automatically. "Untouched" means: changed-file count of FR-014 is 0, the branch still points at the recorded starting commit, and the worktree's current commit is that commit; ignored files do not count and are removed with the worktree. The session MUST still become Exited, its row MUST say `workspace removed` instead of the branch name, and only Delete remains available; that Delete behaves as for a non-isolated session (003 confirmation, no git command, no file removal). If the workspace is not untouched it MUST be kept and the row keeps the branch name. If an automatic removal step fails, the row keeps the branch name and a notice reports what remains as in FR-022.
- **FR-013**: The existing session limit, name rules, tool detection, and all-or-nothing handling of the previous slice MUST continue to apply unchanged. The limit is checked before any workspace is created.

**Safe delete**

- **FR-014**: On Delete of an isolated session whose workspace still exists, the manager MUST determine (a) the number of changed files in the worktree (modified, staged, deleted, renamed, or untracked and not ignored; each path counted once, untracked folders expanded to their files, a rename counted once by its new path) and (b) the number of distinct commits reachable from the workspace's branch or from the worktree's current commit that are reachable from no other local branch and no remote-tracking branch. Tags, detached commits elsewhere, and the reflog do not protect a commit.
- **FR-015**: If both numbers are zero, Delete MUST show one confirmation (`Delete "<name>"? Its workspace and branch oxherd/<name> will be removed.`; for a non-Exited session the text adds that the agent is still running and will be ended first). Only `y` confirms; every other key cancels. On confirm the manager MUST remove the worktree and the branch and remove the session from the list.
- **FR-016**: If either number is non-zero, Delete MUST state both counts (`"<name>" has <n> changed files and <m> unmerged commits that exist nowhere else.`, singular forms for 1, a clause omitted when its count is zero) and offer: **keep workspace and branch**, **delete everything**, **cancel**. Cancel MUST be the default: `Enter`, `Esc`, and every key other than the two named choices cancel, and nothing changes. The choice keys are `k` (keep) and `d` (delete everything).
- **FR-017**: **Keep workspace and branch** MUST remove only the session from the list (ending the agent first when running) and MUST leave the worktree folder, its files, and the branch exactly as they were. The manager MUST NOT track or touch them afterwards. **Delete everything** MUST remove the worktree folder, the branch, and the session, regardless of the counts.
- **FR-018**: When the agent is running, the manager MUST end it as in Stop before removing or releasing anything, and MUST repeat the check of FR-014 after the agent has ended. If the repeated check finds more changed files or unmerged commits than the user was told, the dialog MUST be shown again with the new counts and nothing is removed until the user chooses. If the agent cannot be ended, the record is kept and the workspace is not touched (003). After the agent has ended and the check passed, the manager MUST save state without the session before removing anything; if that save fails, nothing is removed, the record stays, and the 003 error is shown. Removal then runs worktree first, branch second.
- **FR-019**: The manager MUST NEVER run, in any flow, git operations that commit, merge, rebase, push, pull, fetch, stash, or reset, and MUST NEVER delete a file outside a workspace it created. The only files removed are inside a session's worktree folder and the worktree folder itself; the shared `<project>-oxherd` folder is left in place.
- **FR-020**: Delete of a non-isolated session, and Stop of any session, MUST behave as in the previous slice; neither touches files.

**Partial and failed cleanup**

- **FR-021**: If the worktree folder no longer exists, Delete MUST remove the session record, remove that workspace's stale worktree registration (and no other registration) and the leftover branch, and report what it did (`Deleted "<name>". Its workspace folder <path> was already gone; removed the stale registration and the leftover branch oxherd/<name>.`; when the branch is also gone: `Deleted "<name>". Its workspace folder <path> and branch oxherd/<name> were already gone; removed the stale registration.`; the clause about the stale registration is dropped when git has none). If the leftover branch holds commits contained in no other branch, the three-choice dialog of FR-016 applies with only the commit count.
- **FR-022**: If a removal step fails (the branch is checked out elsewhere, the folder cannot be removed, anything else), the manager MUST still remove the session from the list, MUST remove everything that can be removed, and MUST report exactly what remains: each remaining path or branch name, and the underlying message verbatim. It MUST NOT retry or force beyond the choice the user made.
- **FR-023**: If the workspace check itself cannot be completed (including git not found, or the project directory missing), Delete MUST show the underlying message, state that the workspace could not be verified, and offer only **remove session, keep workspace** and **cancel** (default cancel). It MUST NOT remove the workspace's files or branch.

**Saved state and visibility**

- **FR-024**: A session record MUST additionally hold its workspace: absolute folder path, branch name, the full hexadecimal id of the commit the branch started from, and whether the workspace was removed automatically (FR-012). The saved-state format version becomes 4. Version 3 loads as valid with every session non-isolated; versions 1 and 2 load as in 003; none is rewritten until the first change; a version above 4 is treated as written by a newer build (001). A record that breaks a rule (isolated without a workspace, folder path not exactly `<parent of project path>/<final component of project path>-oxherd/<session name>`, branch not exactly `oxherd/<session name>`, starting commit not a full hexadecimal id) is treated like other damaged state.
- **FR-024a**: The manager's own git commands MUST target the project directory or worktree folder explicitly and MUST run with `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_COMMON_DIR`, and `GIT_CEILING_DIRECTORIES` removed from their environment. The agent's environment stays as 003 FR-008 defines. The manager MUST NOT initialize submodules.
- **FR-025**: Whether a workspace has uncommitted changes or unmerged commits is derived on demand and MUST NOT be stored.
- **FR-026**: Every message in this feature MUST say what happened, what was left unchanged, and what the user can do next, and MUST show underlying git or operating-system text verbatim and unmodified.

### Key Entities *(include if feature involves data)*

- **Workspace**: The isolated copy of the project for one session. Attributes: session, folder path (under `<project>-oxherd`, one subfolder per session), branch name (`oxherd/<session-name>`), starting commit, and whether it was removed automatically. Exists only for isolated sessions, one per session. Outlives its session only when the user chooses "keep workspace and branch"; from then on the manager no longer tracks it.
- **Session (extended)**: Gains the workspace and the isolated flag turning on. Rows show the branch name, or `workspace removed`, or "project dir".
- **Isolation availability**: Derived per project when the form opens: available, or unavailable because the directory is not a git repository, or because the repository has no commits.
- **Workspace inspection**: The derived result of the safety check: changed-file count and unmerged-commit count (or "could not be determined"). Never stored.
- **Creation failure**: The transient state after a failed creation: the summary, the verbatim underlying message, and the three choices.
- **Delete decision**: The transient state of Delete: the counts, the choices offered, and the default (cancel).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Two isolated sessions started in one project never share files: after each agent writes a different file, 0 of those files appear in the other workspace or in the project directory.
- **SC-002**: A new isolated session is running in its own workspace within 3 seconds of confirming, on a repository of ordinary size (under 10,000 files).
- **SC-003**: Across every failure the tests provoke (existing branch, existing folder, case-only collision, read-only parent, disk full at each step), 100% leave the repository's branches, worktree list, and the folder tree beside the project identical to their state before the attempt.
- **SC-004**: 100% of workspace-step failure dialogs offer exactly the three recovery choices, and 100% of failures reported by git or the operating system show that text verbatim (collision pre-check failures name the colliding branch, folder, or registration instead).
- **SC-005**: In every scenario where a workspace has uncommitted changes or unmerged commits, Delete deletes nothing unless the user explicitly chooses "delete everything"; 0 deletions happen on default, `Esc`, or unrelated keys.
- **SC-006**: Reported counts are exact: changed-file and unmerged-commit counts match the number the test prepared in 100% of fixtures, including the untracked-file, staged-file, merged-commit, and detached-commit cases.
- **SC-007**: Across the whole test suite, every recorded git invocation falls in the allowed set (detect repository, read current commit, list branches and worktrees for the collision pre-check, create branch, create worktree, check for changes, check for unmerged commits, remove worktree, delete branch); 0 invocations of commit, merge, rebase, push, pull, fetch, stash, or reset.
- **SC-008**: After Delete on a clean workspace, 0 files remain in the worktree folder and 0 branches named `oxherd/<name>` remain; after Delete with "keep", 100% of the workspace's files and its branch are unchanged.
- **SC-009**: After each Delete in which a removal step fails, the report lists every remaining path and branch name, and the list matches what is actually left on disk in 100% of fixtures.
- **SC-010**: A developer can go from New session to a running isolated agent, and later from Delete to a clean repository, using the keyboard alone, with no manual git commands in the normal case.

## Assumptions

- **Scope**: This slice adds isolated workspaces and safe cleanup. It does not add a base-branch choice (breakdown open question Q-2: the base is the current commit), a changed-files or diff view (Q-1), or a configurable worktree location or branch prefix (Q-6: fixed). It adds no initial prompt (007), no status detection beyond running/Exited (005), and no bell (006).
- **Folder name**: `<project>` in `<project>-oxherd` is the name of the project's directory on disk, not its editable display name, so the folder name is always a valid file name and does not change when the project is renamed.
- **Location**: The workspace folder sits in the parent directory of the project directory. If that parent is not writable the creation fails under FR-009.
- **Uncommitted changes**: "Uncommitted changes" means modified, staged, deleted, and untracked files that are not ignored. Ignored files are not counted and not carried over.
- **Unmerged commits**: "Contained in no other branch" counts a commit as safe if any local or remote-tracking branch other than the workspace's own contains it. Other `oxherd/*` branches count as other branches.
- **Choice keys**: `y` confirms the single clean-delete confirmation (as in the previous slice). The three-choice dialogs use `k`, `d`, and cancel (default) for Delete, and `n`, `p`, and cancel (default) for creation failure (`n` different name, `p` run in project directory). The wording and the keys are an assumption under the constitution's rule to settle ambiguity conservatively; a plan may change the letters if it keeps cancel as the default.
- **Shared folder**: The `<project>-oxherd` folder is created on demand and left in place after the last workspace is deleted, because the manager cannot know whether the user started using it. A creation that made the folder and then fails removes it again (FR-007).
- **Interrupted operations**: If the manager is killed between creating a workspace and saving the session record, the leftover branch and folder are not tracked. They are never deleted automatically (the manager deletes only workspaces it tracks); the next attempt to use the same name fails with a collision (Story 4), which is the recovery path.
- **Immediate exit**: "Immediately" means the agent ended before the manager's first liveness observation after creation, which is at most 2 seconds. An agent that ends later keeps its workspace.
- **Verification**: All checks run against temporary git repositories and a fake agent executable on a private session host (constitution I and II). Disk-full and permission failures are provoked by injecting failures at the git and file-system boundary, not by filling a disk. Recording every git invocation is how the "never run" rule is verified.
- **Platforms**: Behavior is identical on Linux and macOS. Letter-case collisions are detected by comparing names without regard to case, so the result does not depend on the file system.
- **Dependencies**: Builds on 003 (sessions, Delete, Stop, the form, saved state, the session limit), 002 (projects and their repository flag), and 001 (private session host, atomic saved state, error message standard).
