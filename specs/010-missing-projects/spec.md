# Feature Specification: Missing Project Directories

**Feature Branch**: `feature/010-missing-projects`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/002-resilience/003-missing-projects.md (id 003, missing-projects). Use SPECIFY_FEATURE_DIRECTORY=specs/010-missing-projects. Use GIT_BRANCH_NAME=feature/010-missing-projects — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-15

Resolved by the clarify reviewer. "Derived" items cite their source; "Default" items are assumed conventional choices, recorded so plan, tasks, and tests can rely on them. No item needed a human decision.

- **C-1 (Derived: code, `DirProbe::metadata_is_dir` and `ProjectList::with_rechecked_flags` in `src/projects/`)** Q: What exactly makes a project "missing", and what is "inconclusive"? → A: The check uses the existing read-only directory probe, the same one the launch re-check uses. The project is *missing* when `metadata_is_dir(path)` returns `Ok(false)` (a file is there) or fails with "not found" or "not a directory" (this covers a removed or renamed directory, a missing parent, and a link whose target is gone, because the probe follows links). Any other error (for example permission denied) is *inconclusive*. Tests: each of the three missing cases marks the project; a permission-denied fault from the fake probe changes nothing.
- **C-2 (Default)** Q: What availability does a project have when the launch check is inconclusive (there is no previous value)? → A: *Available* (no mark). The manager never marks "missing" on a failure it cannot interpret (FR-005). New session then opens the form, and the existing directory check at confirmation refuses creation with the operating system's error shown under the summary (C-9). Test: a launch with a permission-denied probe shows no mark.
- **C-3 (Default; constitution II, macro-spec status budget)** Q: How often does the availability check run, and on which clock? → A: Every 2 seconds of the injected poll timer, as its own schedule. It does not depend on the status poll, which stops when nothing is live (`App::has_live_work`). The interval is a field of the injected timing, so tests set and advance it. One pass checks every project in list order: one `metadata_is_dir` call, then, only for a directory, one `git_entry` call. Tests: on the fake timer, a directory removed at time T shows the mark at or before T + 2 s and never later than T + 5 s; with zero live sessions the check still runs; with zero projects no check is scheduled.
- **C-4 (Default)** Q: Does the check run while a session is attached? → A: No. While the agent has the whole terminal, the manager draws nothing, so no check runs. The first tick after a detach runs a check before the list is drawn again (the same moment the status poll already restarts). Test: change the directory while attached; the list shown right after the detach already has the right mark.
- **C-5 (Default; follows the launch re-check, `Notice::recheck_save_failed`)** Q: How are repository-flag changes found by the running check saved, and what happens if the save fails? → A: All flags changed in one pass are saved with one atomic write. A pass with no flag change writes nothing. A mark change alone never writes. If the write fails, the new flags are still used in memory, and the existing launch notice ("Could not save updated repository flags to … Saved state was left unchanged; the updated flags are used for this run only. …") is raised once. Later passes do not raise it again unless another flag changes. Tests: a flag change produces exactly one write; a failed write produces exactly one notice over several passes.
- **C-6 (Derived: FR-1.7, FR-4.2; code, `App::open_quick_prompt` calls `open_session_form` with `check_dir`)** Q: Does Quick prompt on a missing project's header also count as New session? → A: Yes. With a project header selected, Quick prompt opens the new-session form (FR-4.2), so it gets the same refusal as New session, with the same message. The current "does not exist or is not a directory" notice used by that path is replaced by the FR-010 message. Quick prompt *sent* to a running session of a missing project works normally (FR-008). Tests: `p` on a missing header opens no form and shows the FR-010 message; `p` on a running session row of that project opens the input.
- **C-7 (Default)** Q: When a missing project also hits another refusal (no supported tool installed, session limit reached), which message is shown? → A: The "missing" refusal comes first. It is specific to the project, and freeing a slot or installing a tool would only lead to a second refusal. All other refusals keep their existing order after it. Test: with the session limit reached and the project missing, New session shows only the FR-010 message.
- **C-8 (Default; constitution VII error standard)** Q: What is the exact refusal text? → A: One line, the same whatever the session count: `Cannot create a session in "<project name>": its directory <path> no longer exists. Nothing was created. Restore or rename the directory back to <path> and the "missing" mark clears, or, once the project has no sessions, remove it from the list and add it again at its new location.` Tests assert that text, including the path.
- **C-9 (Derived: code, `App::start_session` directory check and the form's inline error lines from feature 003)** Q: How is the refusal shown when the directory disappears after the form was opened? → A: Confirmation keeps its existing directory check before any workspace or host action. If the directory is missing at that moment, the form stays open with every field kept (the typed prompt is not lost) and shows the FR-010 line inline, like other creation failures. That observation also marks the project "missing" at once. If the check at confirmation is inconclusive, the existing behavior is kept: creation is refused with the operating system's error under the summary, and availability is not changed. In every case nothing is created (no workspace, no host session, no record). Tests: remove the directory after the form opens, press Enter, and assert the inline line, the mark, zero host requests, zero workspace calls, and zero writes.
- **C-10 (Default; follows the existing `DeleteDecision::Unverified` question of feature 004)** Q: What does the Delete confirmation look like in a missing project, and which key confirms it? → A: Two cases.
  - (a) A session with an isolated workspace that is not recorded as removed. No inspection is attempted (no git call). The question says that the uncommitted-changes and unmerged-commits checks could not run because the project directory `<path>` is missing. It also says that deleting removes the session from the list and leaves the workspace folder and branch in place. It shows no counts. It offers only "delete the record, keep workspace and branch" on `k`, as the existing unverified question does. Any other key cancels.
  - (b) A session without a workspace (non-isolated), or whose workspace is already recorded as removed. The existing plain question (`y` to delete) is used, with one added line: `The project directory <path> is missing; Delete removes no files.` The two checks are not named, because they never apply to such a session.
  
  In both cases the existing "agent is mid-task and will be stopped" line is added for a Working session (EC-5.1). Tests: both variants, Working and not Working, snapshot the question and assert zero workspace-service calls.
- **C-11 (Derived: feature 004 removal-time re-inspection in `App::finish_delete` and `DeleteDecision::exceeds`)** Q: What happens when availability changes between the Delete question and the removal? → A: If the user answered the missing-project question, the record is removed and nothing on disk is touched, even if the directory came back. "Keep" never touches the disk. If the user answered a normal question with a choice that removes the workspace and the project goes missing before the removal, the existing re-inspection cannot run. Nothing is removed, and the question is asked again, now in the missing-project form (C-10 a). Tests cover both orders.
- **C-12 (Derived: A-4, FR-016; code, `App::remove_untouched_workspaces` needs `Inspection::Present`)** Q: Can the automatic removal of an untouched workspace (a session that ended before doing anything) run for a missing project? → A: No. It MUST NOT run, and no git command is sent for a missing project. Test: an isolated session of a missing project that exits early keeps its workspace record, and no workspace removal is requested.
- **C-13 (Default)** Q: What does the result of deleting an isolated session in a missing project say? → A: After the record is removed, the manager shows one notice in the notice area: `Deleted session "<name>". Its workspace folder <folder> and branch oxherd/<name> were not cleaned up because the project directory <path> is missing; remove them yourself if you no longer need them.` A session without a workspace gets the existing completion behavior, with no extra notice. Test: assert the notice text after confirming case (a) of C-10.
- **C-14 (Default; derived wording from FR-1.7)** Q: How is the mark shown? → A: The group header shows the literal lowercase word `missing` after the project name, unfolded and folded, next to the status counts. Styling is a planning choice. Session rows of the project are drawn unchanged. Tests: snapshot of an unfolded and a folded missing header.
- **C-15 (Default)** Q: Is the Unassigned group (feature 008) checked or marked? → A: No. It has no directory, so it is never checked and never marked.
- **C-16 (Default)** Q: Do the key hints change for a missing project? → A: No. The key summary is unchanged and keeps offering New session and Quick prompt, so the refusal can explain itself (FR-012 is decided as "unchanged").
- **C-17 (Derived: FR-1.5, EC-5.7, FR-013)** Q: How does Remove behave on a missing project? → A: Exactly as today. With zero sessions it asks the existing question and never touches the disk. With sessions it is refused with the existing message naming the count.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See that a project's directory is gone (Priority: P1)

A developer has two agents running in `~/code/api`. They rename the folder outside the manager (a tidy-up, a failed checkout, a drive that was unmounted). Within a few seconds the "api" group in the list is marked "missing". The group stays where it was, both sessions stay under it, and both keep showing their live status. The developer is not surprised later by a failure that the list could have warned about.

**Why this priority**: A list that silently keeps presenting a vanished directory as healthy is the root of every other problem in this feature. Without the mark, nothing else (refusal, delete wording, recovery) can be triggered or explained.

**Independent Test**: With a fake session host holding two running sessions in a project backed by a temporary directory, launch the manager, then rename that directory and advance the injected clock by one availability check. Assert the project group shows the "missing" mark, both sessions remain under it with unchanged statuses, no session was sent input or ended, and no file was created, removed, or rewritten.

**Acceptance Scenarios**:

1. **Given** a project whose directory exists and has two running sessions, **When** the directory is renamed outside the manager, **Then** the project group shows a "missing" mark within 5 seconds, stays in its place in the list, and both sessions keep their status and time in status.
2. **Given** a project whose directory is already missing when the manager launches, **When** the list first appears, **Then** the group is already marked "missing" (no waiting for a later check).
3. **Given** a project is marked "missing", **When** the project group is folded, **Then** the folded header still shows the "missing" mark together with its status counts.
4. **Given** a project is marked "missing", **When** one of its sessions ends on its own, **Then** the row changes to Exited as for any project and the group stays marked "missing".
5. **Given** a project's directory exists but is no longer a git repository (its `.git` entry is gone), **When** the next check runs, **Then** the project's repository flag reflects that, and the project is not marked "missing" (its directory still exists).
6. **Given** a check cannot determine whether the directory exists (for example a permission failure reading its parent), **When** it runs, **Then** the project keeps its previous availability and no "missing" mark is added or cleared by that check.

---

### User Story 2 - Refuse new sessions in a missing project, with a reason (Priority: P1)

The developer, not having noticed the mark, presses New session on a project whose directory is gone. The manager does not open the creation form and does not try to create anything. It says why it refused (the project's directory no longer exists), names the path it expected, says nothing was changed, and tells them what they can do: restore or rename the directory back so the mark clears, or, once no sessions remain in the project, remove the project from the list and add it again at the new location.

**Why this priority**: This is the safety promise of the feature: the developer is never misled into creating a session (and a workspace) in a directory that does not exist. It is as important as the mark itself.

**Independent Test**: Launch with a project whose directory does not exist, select the project, feed the New session key, and assert no creation form opens, no session or workspace is created, the session host received no request to create a session, and one message appears that contains the missing path, states that nothing was changed, and states the two next steps.

**Acceptance Scenarios**:

1. **Given** a missing project is selected, **When** the user triggers New session, **Then** the manager refuses without opening any form, creates nothing, and shows one message that states what happened (the directory does not exist), the path, that nothing was changed, and what the user can do next.
2. **Given** a session of a missing project is selected, **When** the user triggers New session, **Then** the same refusal applies (New session always targets the session's project).
3. **Given** the missing project has no sessions, **When** the user triggers New session, **Then** the same refusal applies, and removing the project is still allowed as today.
4. **Given** the user opens the creation form on an available project and the directory disappears before they confirm, **When** they confirm, **Then** creation is refused with the same message shown inline in the still-open form (every field kept), the project is marked "missing" at once, and nothing is left behind (no partial workspace, no host session, no record) (C-9).
7. **Given** a missing project's header is selected, **When** the user triggers Quick prompt, **Then** the same refusal applies, because Quick prompt on a header opens the new-session form (C-6).
5. **Given** the missing project's sessions are running, **When** the user attaches, stops, or sends a quick prompt to one of them, **Then** those actions behave exactly as for any session, because the sessions never depended on the manager seeing the directory.
6. **Given** the message was shown, **When** the user presses the next key that is not Quit, **Then** the message is dismissed, like other one-time notices.

---

### User Story 3 - Delete a session of a missing project without being blocked (Priority: P2)

The developer wants to clean up a session whose project directory is gone. The workspace checks that normally protect their work (uncommitted changes, unmerged commits) can no longer run. The manager does not fail or hang: the Delete confirmation says plainly that those two checks could not run because the project directory is missing, and then, on confirmation, ends the agent if it is still running and removes the session record from the list.

**Why this priority**: Without this, a missing directory makes its sessions undeletable (the checks error out) and the project can never be removed (a project is removable only with zero sessions). It is secondary to detection and refusal because it only matters once the developer decides to clean up.

**Independent Test**: With a missing project holding one recorded session, feed Delete. For the isolated variant, assert the confirmation states that the uncommitted-changes and unmerged-commits checks could not run and why, offers no workspace-state counts, makes no workspace-service call, and is confirmed only by `k`. For the non-isolated variant, assert the plain question carries the "project directory is missing; Delete removes no files" line. In both, any other key cancels, and confirming removes the record, ends the agent if running, and touches no file on disk (C-10).

**Acceptance Scenarios**:

1. **Given** a session with an isolated workspace in a missing project, **When** the user triggers Delete, **Then** the confirmation states that the uncommitted-changes and unmerged-commits checks could not run because the project directory is missing, shows no counts, and defaults to the non-destructive choice (any key other than `k` cancels).
1a. **Given** a non-isolated session in a missing project, **When** the user triggers Delete, **Then** the existing plain question is shown with the added line `The project directory <path> is missing; Delete removes no files.` (C-10 b).
2. **Given** that confirmation, **When** the user confirms, **Then** the session is ended if it is still running, its record is removed from the list and from saved state, and no file, directory, worktree, or branch is removed by the manager.
3. **Given** the session is isolated and its workspace folder still exists elsewhere on disk, **When** the user confirms Delete, **Then** the record is removed, the workspace folder is left untouched, and the confirmation result says the workspace and branch were not cleaned up and where the workspace folder was (so the user can handle it).
4. **Given** the session is Working, **When** the user triggers Delete, **Then** the existing "agent is mid-task and will be stopped" statement is still shown together with the skipped-checks statement.
5. **Given** the last session of a missing project is deleted, **When** the list refreshes, **Then** the project remains in the list, still marked "missing", and can now be removed (the existing zero-session rule).
6. **Given** a session in a project that is available (not missing), **When** the user triggers Delete, **Then** the existing workspace checks and wording apply unchanged.

---

### User Story 4 - The mark clears when the directory returns (Priority: P2)

The developer notices the mark, realises the folder was only renamed, and renames it back (or remounts the drive, or restores it from a backup). Within a few seconds the "missing" mark disappears, the group looks like any other, and New session works again without restarting the manager.

**Why this priority**: Recovery without a restart is what makes the mark trustworthy rather than a one-way trap. It builds on Story 1 and is cheap once detection exists.

**Independent Test**: Starting from a project marked "missing", recreate the directory (with a `.git` entry) in the test, advance the injected clock by one availability check, and assert the mark is gone, the repository flag is correct, New session opens the form normally, and nothing was written to disk by the manager.

**Acceptance Scenarios**:

1. **Given** a project marked "missing", **When** its directory reappears at the same path, **Then** the mark disappears within 5 seconds and the group shows no trace of the earlier state.
2. **Given** the mark cleared, **When** the user triggers New session on that project, **Then** the creation form opens as for any available project.
3. **Given** a "missing" refusal message is currently on screen, **When** the directory returns, **Then** the message stays until dismissed by the user (the manager does not take back what it told them), but the next New session attempt succeeds.
4. **Given** the directory returned but is no longer a git repository, **When** the check runs, **Then** the mark clears and the repository flag is updated, so isolated-workspace rules for non-repositories apply as for any such project.

---

### Edge Cases

- **A path that exists but is a file, not a directory**: treated as missing (there is no directory), with the same marks and refusals. Detection of this case is the same check that already gates re-checking a project's repository flag.
- **A directory that exists but cannot be read**: the check cannot tell, so availability is unchanged (Story 1, scenario 6). The manager never marks "missing" on a failure it cannot interpret.
- **A path replaced by a symbolic link whose target is gone**: counts as missing, because the directory cannot be used.
- **A flapping directory (appears and disappears repeatedly)**: the mark follows the latest check; it never accumulates messages. No refusal message is queued by the mark itself, only by a New session attempt.
- **Several projects go missing at once** (for example an unmounted drive): each is marked independently; one refusal message is shown per New session attempt, not per project.
- **Manager is closed while a directory is missing, then relaunched**: the mark is derived, not saved; the first check at launch decides it (Story 1, scenario 2). Nothing about "missing" is written to saved state.
- **A project's directory is missing and all its sessions were already Exited**: the group stays listed and marked; Delete on each session follows Story 3; the project can then be removed.
- **Delete is triggered, then the directory returns before the user confirms**: the confirmation that was already shown is not rewritten. Confirming the missing-project question removes the record and touches nothing on disk (C-11). In the opposite order (a normal question answered with a removing choice, then the directory disappears), nothing is removed and the question is asked again in the missing-project form (C-11).
- **The launch check is inconclusive**: the project starts *available* (no mark); confirmation-time checking still prevents any creation in a directory that cannot be verified (C-2, C-9).
- **A session is attached when the directory disappears**: no check runs while attached; the list drawn after the detach already shows the mark (C-4).
- **The Unassigned group**: never checked, never marked (C-15).
- **Two projects share a parent that disappears**: each project is independent; both are marked.
- **The session host is lost at the same time as a directory** (EC-5.8 combined with host loss): the two features act independently; the host-lost message and the "missing" mark can both be present.
- **A session's own workspace folder is missing while the project directory exists**: out of scope here; the existing "workspace folder removed by hand" handling applies unchanged.

## Requirements *(mandatory)*

### Functional Requirements

#### Availability

- **FR-001**: Each project MUST carry a derived availability value: *available* when its directory currently exists and is a directory, *missing* when the probe reports a non-directory, "not found", or "not a directory" (C-1). Availability MUST NOT be saved; it is recomputed on every launch and every check.
- **FR-002**: Availability MUST be determined at launch, before the list is first shown, so a project whose directory is already gone is marked from the first frame. A project whose launch check is inconclusive starts *available* (C-2).
- **FR-003**: While the manager runs, availability MUST be re-checked every 2 seconds of the injected poll timer, on a schedule of its own, so that a change (either direction) appears in the list within 5 seconds of the directory changing (C-3). The re-check MUST keep running while any project exists, regardless of session activity, and MUST NOT be scheduled when there are no projects. No check runs while a session is attached; the first tick after a detach runs one before the list is drawn (C-4).
- **FR-004**: The same re-check MUST also keep each available project's "is a git repository" flag current (it is already determined at add time and re-checked at launch; this feature extends the re-check to while the manager runs). All flags changed in one pass MUST be saved with one atomic write; a pass with no flag change, or with only mark changes, MUST NOT write. A failed write keeps the new flags in memory and raises the existing launch re-check notice once (C-5). The flag of a missing project, and of a project whose directory cannot be inspected, MUST NOT change.
- **FR-005**: A check that cannot tell whether a directory exists (C-1 "inconclusive") MUST leave that project's availability and repository flag unchanged and MUST NOT raise a message.
- **FR-006**: A check MUST NOT create, modify, or remove anything on disk, and MUST NOT send input to or resize any session.

#### Presentation

- **FR-007**: A missing project MUST stay in the list in its original position (order of addition) with all its sessions listed under it. Its group header MUST show the literal lowercase word `missing` after the project name, also when the group is folded (C-14). The Unassigned group is never checked or marked (C-15).
- **FR-008**: Sessions already running in a missing project MUST continue unchanged: their status, time in status, bell behavior, attach, stop, and quick prompt MUST work as for any session. Sessions that exit on their own MUST be shown as Exited as usual. The manager MUST NOT stop, end, or detach a session because its project directory is missing.
- **FR-009**: When a missing project's directory reappears, the "missing" mark MUST clear on the next check and no trace of the mark remains.

#### Refusing new sessions

- **FR-010**: New session on a missing project (whether the project header or one of its sessions is selected), and Quick prompt on a missing project's header (C-6), MUST be refused before any form opens and before anything is created. This refusal MUST be checked before the no-tool and session-limit refusals (C-7). The refusal MUST be one message, shown in the existing notice area and dismissed by the next key that is not Quit, with the exact text of C-8: what happened (the project's directory no longer exists, with the path), what was left unchanged (nothing was created), and what the user can do next (restore or rename the directory back and the mark clears; or, once the project has no sessions, remove it and add it again at its new location).
- **FR-011**: The directory MUST be checked again at the moment the user confirms a new session, before any workspace or host action. If the directory is missing at that moment, creation MUST be refused with the FR-010 text shown inline in the still-open form (all fields kept), the project MUST be marked "missing" at once, and no partial result may remain (no workspace, no host session, no record). An inconclusive check at that moment keeps the existing refusal with the operating system's error and does not change availability (C-9).
- **FR-012**: The key summary shown for a selected missing project or one of its sessions MUST stay unchanged and keep offering New session and Quick prompt, so the refusal explains itself (C-16).
- **FR-013**: Removing a missing project MUST remain governed by the existing rule: allowed only with zero sessions, and it never touches files on disk. Re-pointing a project to a new path is out of scope (source slice's scope boundary).

#### Deleting sessions in a missing project

- **FR-014**: Deleting a session whose project is missing MUST NOT attempt the workspace checks that need the project directory (uncommitted changes, unmerged commits), and MUST NOT call the workspace service. For a session with an isolated workspace not recorded as removed, the Delete confirmation MUST say that those two checks could not run and why (the project directory is missing), MUST NOT show change or commit counts, MUST be confirmed only by `k` (delete the record, keep workspace and branch), and every other key MUST cancel. For a session without a workspace, or whose workspace is already recorded as removed, the existing plain question MUST be shown with the added line `The project directory <path> is missing; Delete removes no files.` (C-10).
- **FR-015**: On confirmation, Delete MUST end the agent if it is still running and MUST remove the session record from the list and from saved state, even though the checks could not run. The same confirmation MUST still state when the agent is mid-task and will be stopped (EC-5.1).
- **FR-016**: Deleting a session of a missing project MUST NOT remove any file, directory, worktree, or branch, because the manager cannot verify what is inside them. When the session had an isolated workspace, the result MUST be the one notice of C-13, which says that the workspace and branch were not cleaned up and names the workspace folder and branch so the user can handle them. The automatic removal of an untouched workspace (a session that ended before doing anything) MUST NOT run for a missing project (C-12).
- **FR-017**: A project that is not missing MUST keep the existing Delete behavior, wording, and checks unchanged.
- **FR-018**: If availability changes between the Delete confirmation being shown and the removal: an answered missing-project question removes the record and touches nothing on disk even if the directory came back; an answered normal question whose choice removes the workspace, when the project is missing at removal time, MUST remove nothing and ask again in the missing-project form (the existing removal-time re-inspection of feature 004). Anything that could not be checked MUST be reported, never assumed clean (C-11).

#### Cross-cutting

- **FR-019**: Every user-facing refusal, notice, and confirmation of this feature MUST say what happened, what was left unchanged, and what the user can do next, and MUST NOT contain prompt text or agent output.
- **FR-020**: All behavior MUST be available from the keyboard alone and behave identically on Linux and macOS (path existence and "is a directory" semantics are the platform's).
- **FR-021**: The mark, refusal, and delete wording MUST be covered by automated checks that run without a real terminal, real agent tools, or network (fake session host, fake clock, temporary directories).

### Key Entities *(include if feature involves data)*

- **Project**: A registered directory shown as a group. Gains a derived *available* attribute (not saved): true when the directory currently exists and is a directory. Name, path, repository flag, folded state, and position are unchanged; the repository flag is now also kept current while the manager runs.
- **Missing mark**: The visible indication on a project group header (also when folded) that its directory is currently gone. Derived, never saved.
- **Refusal message**: One-time notice produced when New session is refused for a missing project; names the path, states nothing was changed, and gives next steps.
- **Skipped-checks statement**: The portion of the Delete confirmation that names the two workspace checks that could not run and why.
- **Session**: Unchanged. A session in a missing project keeps its record, status, and actions; only Delete's checks and New session's availability depend on the project's availability.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: When a project's directory is renamed or removed while two sessions run, the project group shows the "missing" mark within 5 seconds in 100% of runs, and both sessions keep their status and time in status with zero input sent to them.
- **SC-002**: When a missing project's directory is restored, the mark disappears within 5 seconds in 100% of runs and New session works again without restarting the manager.
- **SC-003**: In 100% of New session attempts on a missing project, the manager creates nothing (no form, record, workspace, or host session) and shows one message containing the missing path, a statement that nothing changed, and at least one concrete next step.
- **SC-004**: In 100% of Delete attempts on an isolated session of a missing project, the confirmation names both skipped checks (uncommitted changes, unmerged commits); for every session of a missing project, confirming removes the record and ends a running agent with zero files, directories, worktrees, or branches removed by the manager and zero workspace-service calls.
- **SC-005**: A user can complete the refusal (press New session, read, dismiss) and the delete (select, Delete, confirm) with no more than 3 key presses each, without using the mouse.
- **SC-006**: Launch with 10 sessions across any mix of available and missing projects stays interactive within 1 second, and the availability re-check does not raise idle CPU above the existing 2%-of-one-core budget.
- **SC-007**: An inconclusive check (permission failure) changes no mark in 100% of runs and raises no message.

## Assumptions

- **A-1**: "Available" means the project's directory currently exists and is a directory. A path that is now a file, or a link whose target is gone, is missing. Whether the directory is still a git repository is a separate, existing flag (kept current by this feature) and does not affect "missing".
- **A-2**: "Within a few seconds" in the source slice is fixed at 5 seconds, a conservative value consistent with the existing 2-second status budget while keeping the periodic check cheap. The check interval is 2 seconds of the injected poll timer (C-3); the 5-second bound is the user-facing contract.
- **A-3**: Availability is derived and never saved. Saved state keeps only what it keeps today (including the repository flag), so a launch always decides availability from the disk.
- **A-4**: The manager never touches files on a missing project's behalf: no workspace cleanup, no branch deletion, no recreation of the directory. Cleanup of leftovers after Delete is left to the user, who is told exactly what remains (constitution IV; EC-5.4 and EC-5.5 style reporting).
- **A-5**: Re-pointing a project to a new path is out of scope (source slice scope boundary). The user's way forward after a permanent move is: remove the project (once it has no sessions) and add the new path; this is stated in the refusal message.
- **A-6**: Sessions already running in a missing project are left alone; whether their agents keep working is the agent's concern (an agent working in a deleted folder may fail on its own, as the source slice states).
- **A-7**: The refusal message uses the existing notice area and dismissal rule (dismissed by the next non-Quit key); its exact text is fixed by C-8, and the delete wording by C-10 and C-13.
- **A-8**: Platform behavior of "exists" and "is a directory" is the operating system's; both Linux and macOS (including case-insensitive volumes) apply the same rule, with path comparison already handled by the existing project registry.
- **A-9**: The periodic availability check reuses the manager's existing idle timing and injected clock, so tests decide when a check runs and nothing depends on wall-clock sleeps (constitution II).
- **A-10**: Depends on isolated workspaces (feature 004) for the Delete flow and its workspace checks, and on the project list and notice area built earlier. No new project management action (re-point, rename path, auto-remove) is introduced.
