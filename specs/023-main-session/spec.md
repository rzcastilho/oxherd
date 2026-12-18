# Feature Specification: Main Session — An Always-On Agent That Manages the Others

**Feature Branch**: `feature/023-main-session`

**Created**: 2026-12-18

**Status**: Draft

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/007-main-session/001-main-session.md (id 001, main-session). Use SPECIFY_FEATURE_DIRECTORY=specs/023-main-session. Use GIT_BRANCH_NAME=feature/023-main-session — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-18 (specify)

Each item is tagged **[derived: source]** when an authoritative source settles it, or **[default]** when it is a conventional or conservative choice recorded as an assumption (Constitution I). The three open questions of the source feature file are settled here (C-6, C-11, C-16); none needs a human. The control interface of `specs/021-control-read-verbs/spec.md` and `specs/022-control-acting-verbs/spec.md` is used unchanged except where an item below says otherwise.

- **C-1 One global main session** [derived: breakdown]: there is at most one main session in the manager, for all projects. It is an ordinary agent running in the session host, started with the same tool adapters as any other session. It belongs to no project, has no workspace or branch, and runs in a folder of its own (C-9). There is no chat bridge and no second main session.
- **C-2 Ensured at launch** [derived: breakdown]: at every launch, unless the setting of C-15 is off, the manager makes sure the main session exists. A main session that is running from an earlier launch is reused as it is: its agent is not restarted, and its tool is not compared with the current default. A main session that is not running, whether it never existed, its agent ended while the manager was closed (C-24), or the host lost it, is started again. After launch there is exactly one.
- **C-3 Reuse also after lost state** [derived: Constitution III; breakdown 002-resilience/001]: the host is the source of truth for what runs. When saved state is unreadable or lacks the main session record, a running main session is found in the host by its fixed handle `oxherd-main` and reused. It is never shown as Unassigned, and no second one is started.
- **C-4 Not counted, not listed as a project session** [derived: breakdown + `main-session.md` § 2]: the main session does not count against the session limit: it starts when the limit is reached, and it does not take a place that `oxherd ctl spawn` or the new-session form would use. It is not part of the project session counts or of the Waiting flag of any project. The `list` document of 021 does not hold it (A-9), so an agent that lists sessions does not see itself.
- **C-5 Tool choice** [derived: breakdown; 022 C-9]: the main session uses the default tool from settings. When none is chosen, or the chosen tool is not installed, it uses the first installed tool. When no tool is installed, there is no main session, no "Main" row, and exactly one notice; the manager opens as usual.
- **C-6 No separate tool setting** [derived: breakdown open question; default]: the main session's tool does not get its own setting. The default tool is reused. A separate setting is a later change if the need shows up.
- **C-7 Start failure is a notice** [derived: `main-session.md` § 2; Constitution VII]: when the main session cannot be started, for example because its folder or files cannot be written or the host refuses to create it, the manager opens anyway with exactly one notice that says what happened and what to do next. Nothing partial is left: no session in the host, no saved record, no half-written file. A failed start never fails the launch. No "Main" row is shown after a failed start at launch (C-31).
- **C-8 The row** [derived: breakdown]: the main session is one pinned row named "Main", above all projects, with live status (Starting, Working, Waiting, Idle, Exited) from the same detection as other sessions. Folding or unfolding projects does not hide it. Up and down keys reach it like any row; the initial selection at launch is unchanged from today [default]. Enter or a double-click attaches to it as to any session; Starting does not block attaching [default].
- **C-9 Own folder** [derived: breakdown]: the main session runs in the folder `~/.oxherd/main/`, the folder `main` inside the manager's own data folder `~/.oxherd` (C-22). The folder is created when missing and is readable only by the owning user [default; Constitution VI]. It is not a project, not a repository, and not registered anywhere.
- **C-10 Instruction files** [derived: breakdown]: the manager writes `CLAUDE.md` and `AGENTS.md` in that folder, with the same text, because the two tools read different names. The text holds: the role of the agent; every control command (`list`, `output`, `send`, `spawn`, `stop`) with one example each; the full path of the running `oxherd` program; the instruction to read `POLICY.md` and `LEARNINGS.md` first; the statement that `send` means "accepted by the host", to be confirmed with `output` (022 C-6); the statement that deleting sessions and workspaces, merging, rebasing, and pushing are not done by the agent but by the developer; and the statement that `spawn` and `stop` may need the developer's approval. Both files are rewritten each time a main session is created: at launch when none is running, and at each restart of its agent (C-12). A main session reused at launch is not refreshed (C-23). The files hold no prompt text, no agent output, and no credentials.
- **C-11 Kept files** [derived: breakdown]: `POLICY.md` and `LEARNINGS.md` are written only when missing, so the developer's edits and the agent's notes survive every restart. A deleted file is written again at the next start. `POLICY.md` has two parts: what the agent may answer alone, and what it must bring to the developer. Its default is conservative: routine reads and status reports alone; anything that deletes, merges, pushes, spends, or has consequences the developer would want to choose always goes to the developer [default]. `LEARNINGS.md` starts with a short header that says the agent appends notes there.
- **C-12 Exited and restart** [derived: breakdown]: when the main session's agent ends while the manager runs, the row shows Exited. Enter (or a double-click) on it starts the agent again in the same folder, with the tool chosen as in C-5 at that moment, after the instruction files are rewritten (C-10). The row goes to Starting. A failed restart gives one notice, and the row stays Exited.
- **C-13 Stop and delete do nothing** [derived: breakdown]: the stop key and the delete key on the Main row change nothing, open no confirmation, and make the status line say why: it is the main session, and it ends by the agent exiting or by turning the setting off (C-15). The same holds with the mouse.
- **C-14 Permission list** [derived: breakdown; Constitution V]: for Claude Code, the manager writes a permission list in the main session's folder only: `oxherd ctl list` and `oxherd ctl output` run without asking, and `oxherd ctl spawn` and `oxherd ctl stop` ask the developer first. The list names the running `oxherd` program by its full path, so it is rewritten at each create together with the instruction files (C-10, C-23). `oxherd ctl send` is on neither list, so the tool's own default applies and it asks [default: conservative; the source names only read, `spawn` and `stop`]. The developer's own tool configuration is never created, changed, or deleted: nothing in the developer's home folder, in any project, or in any other folder. For Antigravity no per-folder permission list is known, so none is written, and the agent may ask before each control command; this is a known limit, not a defect.
- **C-15 Setting** [derived: breakdown; `main-session.md` § 4]: a setting `main_session`, on by default, in the settings screen, saved with the other settings. When off, the manager neither starts nor shows the main session at the next launch. A main session that already runs is not stopped, because the manager never ends a session on its own (Constitution III); it stays out of the list and is not shown as Unassigned (C-3). When its agent is live, one notice at that launch says how to end it (C-32). The setting applies at the next launch, and the settings screen says so [default].
- **C-16 Control commands refuse it** [derived: breakdown open question; 022 A-7]: `oxherd ctl send` and `oxherd ctl stop` refuse a session named by the handle `oxherd-main`: exit 1, a message that says the main session cannot be sent to or stopped through the control interface, and nothing happens. The activity log gets the usual control entry, failed, with the fixed reason code `main_session`. Whether another session may send a prompt to the main session is decided **no**: it stays refused, and a later feature may change it. `list` and `spawn` are unchanged. `output` is not offered for the main session: the handle is not that of an Unassigned session, so 021 C-6 reports it as an unknown session [default].
- **C-17 Nothing automatic** [derived: breakdown scope boundary]: the manager sends nothing to the main session on its own: no initial prompt, no events, no heartbeat, no cue. It acts only when the developer talks to it. Events, heartbeat, and the escalation cue are `007-main-session/002-events-and-heartbeat.md`; its text will extend the instruction files of C-10.
- **C-18 Saved state** [derived: breakdown]: the main session is recorded in the saved state, outside the list of project sessions. State saved by the previous format opens without loss: every project, session, and setting is present, and the main session is simply started as in C-2. State from a newer format is handled as today (008): the launch fails and the file is left unchanged. Writes stay atomic (Constitution III). The format goes from version 14 to 15 (C-25).
- **C-19 Sessions outlive the manager** [derived: Constitution III]: closing, crashing, or killing the manager leaves the main session running in the host. The next launch reuses it (C-2).
- **C-20 Interface surfaces** [derived: `main-session.md` § 4; default]: the help overlay describes the Main row (Enter or double-click attaches; stop and delete do nothing). The row works under every layout that shows sessions, including the narrow one, and under mouse input. The Quick prompt on the Main row behaves as on any session, because it is the developer talking to it [default]. The bell rules and the Waiting flag are not changed by this feature for any row; whether Main rings the bell belongs to 002 [default].
- **C-21 Test strategy** [derived: Constitution I and II]: every scenario is verified with a fake session host, fake agent tools, a temporary manager folder and home folder, and an injected clock. No real agent tool, terminal, or network is needed.

### Session 2026-12-18 (clarify)

The clarify pass checked the spec against the constitution, the source `specs/autonomous/main-session.md` (§ 2, § 4, § Known risks), the breakdown file, and the code. No material question remains. The items below settle the remaining gaps, and the body text is aligned with them.

- **C-22 Folder path** [derived: `main-session.md` § 2; `src/platform.rs`]: the main folder is `~/.oxherd/main/`. It uses the same `$HOME/.oxherd` root as `state/`, `worktrees/`, and `control/`, and the same root on Linux and macOS.
- **C-23 When the files are written** [derived: `main-session.md` § 2 "rewritten at each create"]: `CLAUDE.md`, `AGENTS.md`, and the permission list are written each time a main session is **created**. A create happens at launch when no main session is running (C-2, C-24), and at a restart from Exited (C-12). At launch, a running main session that is reused is not refreshed: none of the files in its folder is written. Known limit: if the `oxherd` program moved, a reused agent keeps the old path until its next restart. `POLICY.md` and `LEARNINGS.md` are checked at the same moments and written only when missing (C-11).
- **C-24 Ended agent in the host** [derived: the host keeps ended panes (`remain-on-exit`), feature 011]: a host session `oxherd-main` whose agent has ended counts as not running. At launch it is replaced by a new session with the same handle, and its old final output is discarded. There is at most one automatic create per launch. If the new agent exits at once, the row shows Exited and nothing retries on its own.
- **C-25 State version** [derived: `main-session.md` § 2; `src/store/mod.rs`]: the saved-state format goes from version 14 to 15. "Previous format" means version 14. Older versions migrate through the existing chain. A file from a newer version fails the launch as it does today (008), and the file is left unchanged.
- **C-26 Control naming** [derived: `src/control/resolve.rs`; 022 A-7]: `oxherd ctl send` and `oxherd ctl stop` check whether the session argument is `oxherd-main`, ignoring ASCII case, the same rule as bare session names in 022 (Constitution IV), so `OXHERD-MAIN` is refused too. The check runs before name resolution, and it applies whether or not the main session runs. A project session that the developer named `oxherd-main` is still reachable as `<project>/oxherd-main`. "Main" is only a row label; it is not a name for the control interface. `oxherd ctl output oxherd-main` fails with `unknown_session` (C-16).
- **C-27 Tool of a reused session without a record** [default; Constitution V]: when a running `oxherd-main` is reused and the saved state holds no record of it (C-3), its tool is chosen as in C-5 at that moment and is recorded. Output that the tool's adapter does not recognize resolves to Working, never to Waiting.
- **C-28 First-run question of the tool** [derived: Constitution V; C-14]: the manager does not answer an agent tool's first-run question for a new folder, for example the folder-trust question of Claude Code. It also does not write the tool's global state (for example `~/.claude.json`). Until the developer answers that question once, the row shows Waiting, as for any session. "Reaches Idle" in this spec means that the agent reaches its ready state; the fake tool used in tests becomes Idle with no question.
- **C-29 Reading of the constitution** [derived: Constitution IV and V; default]: the instruction files and the permission list are files in a folder that the manager creates and owns. They are not the tools' own configuration (Principle V), which stays untouched (C-14). The main session has no worktree, but no other agent shares its folder (Principle IV). The plan records both points in its Complexity Tracking table.
- **C-30 Activity log** [default: conservative; Constitution VI]: this feature writes no activity entry for the main session: no `session_created`, `status_changed`, `prompt_sent`, or `session_stopped`. The only entry is the failed control entry of C-16. Feature `007-main-session/002-events-and-heartbeat.md` may extend this.
- **C-31 Row after a failed start** [default]: when the create at launch fails (C-7), no "Main" row is shown, and the notice says what failed and that the developer fixes the cause and opens the manager again. When a restart fails, the row stays Exited (C-12). Enter or a double-click on an Exited Main row restarts it; unlike project sessions (011), it does not show the final output.
- **C-32 Setting off while a main session runs** [default; Constitution VII]: when `main_session` is off and the host runs a live `oxherd-main`, the manager shows exactly one notice at that launch. The notice says that a main session still runs, and that the developer ends it by turning `main_session` on, attaching, and exiting the agent. An `oxherd-main` whose agent has ended gives no notice. In both cases it is not shown as Unassigned and is not stopped.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The main session is there when the manager opens (Priority: P1)

A developer opens the manager. Without pressing a key, a "Main" row appears and an agent starts behind it. When they close and open the manager again, the same agent is still there, and there is still exactly one. The main session never takes a place from the session limit and never shows up under Unassigned.

**Why this priority**: Everything else in this feature, and the use of the control interface by an agent, depends on the main session existing at every launch exactly once.

**Independent Test**: With a fake host and one fake tool installed, start the manager with an empty state. Assert the Main row is shown and reaches Idle with no key press. Close and start the manager again, and assert the host holds one main session and its agent was not restarted.

**Acceptance Scenarios**:

1. **Given** one tool is installed and no main session exists, **When** the manager starts, **Then** the "Main" row appears and reaches Idle without any key press (with the fake tool; a real tool's first-run question shows Waiting, C-28).
2. **Given** the main session is running, **When** the manager is closed and started again, **Then** there is exactly one main session, and its agent was not restarted.
3. **Given** ten sessions run and the session limit is ten, **When** the manager starts and the main session does not exist, **Then** the main session starts, and `oxherd ctl spawn` is still refused for the limit.
4. **Given** no tool is installed, **When** the manager starts, **Then** it opens with exactly one notice, shows no "Main" row, and starts nothing in the host.
5. **Given** a default tool that is installed, **When** the main session starts, **Then** it uses that tool. **Given** a default tool that is not installed, or none chosen, **Then** it uses the first installed tool (C-5).
6. **Given** the main session's agent ended while the manager was closed, **When** the manager starts, **Then** the ended host session is replaced by a new one with the handle `oxherd-main`, and there is exactly one (C-24). **Given** the new agent also exits at once, **Then** the row shows Exited and no further create happens on its own.
7. **Given** the saved state is unreadable or has no main session record, and the host runs a session with the handle `oxherd-main`, **When** the manager starts, **Then** that session is reused as the main session, is not under Unassigned, no second one is started, and its tool is recorded as chosen by C-5 (C-3, C-27).
8. **Given** the host refuses to create the main session, or its folder cannot be written, **When** the manager starts, **Then** the manager opens with exactly one notice that says what happened and what to do next, no "Main" row is shown, and nothing partial is left (C-7, C-31).
9. **Given** the main session runs, **When** the sessions of projects are counted for the session limit, the project counts, and the Waiting flags, **Then** the main session is not part of any of them (C-4).
10. **Given** any start, **When** the main session starts and runs, **Then** the manager sends it no input of its own (C-17), and the activity log holds no entry for it (C-30).

---

### User Story 2 - The developer attaches to Main and talks to it (Priority: P1)

The developer sees one pinned "Main" row above all projects with its live status. Enter or a double-click attaches to it, and they type what they want in plain language. They cannot stop or delete it by accident: those keys explain why they do nothing. If its agent ends, the row shows Exited, and Enter starts it again.

**Why this priority**: This is how the developer reaches the agent. Without a safe, always-there entry point the feature has no user-facing value.

**Independent Test**: With a fake host and three registered projects, one of them folded, assert the Main row is first and shows the live status. Press Enter and assert attach. Press the stop key and the delete key and assert nothing changes and the status line explains. End the fake agent, assert Exited, press Enter, and assert the agent starts again.

**Acceptance Scenarios**:

1. **Given** several projects, folded or unfolded, **When** the main screen is shown, **Then** one row named "Main" is above all projects, with live status, and folding does not hide it.
2. **Given** the Main row is selected, **When** Enter is pressed or the row is double-clicked, **Then** the developer attaches to the main session as to any session, and detaching returns to the list.
3. **Given** the Main row is selected, **When** the stop key or the delete key is pressed (or the same action is made with the mouse), **Then** nothing changes, no confirmation opens, and the status line says why (C-13).
4. **Given** the main session's agent ends while the manager runs, **When** the row is shown, **Then** it shows Exited. **When** Enter is pressed, **Then** the agent starts again in the same folder and the row goes to Starting and then Idle; no final output is shown (C-12, C-31).
5. **Given** a restart that cannot happen (for example no tool is installed any more), **When** Enter is pressed on the Exited row, **Then** one notice says what happened and the row stays Exited.
6. **Given** the narrow layout, or mouse use, **When** the main screen is shown, **Then** the Main row is reachable and attaches (C-20).
7. **Given** the help overlay, **When** it is opened, **Then** it describes the Main row (C-20).

---

### User Story 3 - The agent knows how to manage the others, and asks before it acts (Priority: P1)

The main session starts in a folder where the manager has already written what the agent needs: its role, every control command with an example, and the full path of the running `oxherd`. The developer can shape what the agent may decide alone by editing `POLICY.md`, and those edits survive. For Claude Code, reading commands run without asking and `spawn` and `stop` ask. The developer's own tool configuration is never touched.

**Why this priority**: The instructions and the permission list turn an ordinary agent into a safe manager of the others. Without them the agent cannot use the control interface, or uses it without limits.

**Independent Test**: With a temporary manager folder and a temporary home folder holding a sentinel tool configuration, start the main session. Assert the four files and the permission list exist in the main folder, `CLAUDE.md` and `AGENTS.md` are identical and hold the five commands and the program path, and the sentinel configuration is unchanged. Edit `POLICY.md`, restart, and assert the edit stays.

**Acceptance Scenarios**:

1. **Given** the main session starts, **When** its folder is read, **Then** `CLAUDE.md` and `AGENTS.md` exist with the same text, each command of the control interface has an example, and the full path of the running `oxherd` is there (C-10).
2. **Given** `CLAUDE.md` or `AGENTS.md` was edited or deleted, **When** a main session is created again (restart from Exited, or a launch with none running), **Then** both are written again with the current text. **When** instead a running main session is reused at launch, **Then** no file in the main folder is written (C-23).
3. **Given** `POLICY.md` was edited, **When** the manager restarts, **Then** the edit is kept. **Given** `LEARNINGS.md` has notes the agent appended, **Then** they are kept.
4. **Given** `POLICY.md` or `LEARNINGS.md` was deleted, **When** the main session starts again, **Then** it is written again with its default text (C-11).
5. **Given** Claude Code is the tool, **When** the main session starts, **Then** a permission list exists in the main folder, `list` and `output` run without asking, and `spawn` and `stop` ask (C-14).
6. **Given** any tool, **When** the main session starts, **Then** nothing in the developer's home folder, in any project, or in any folder other than the main folder and the manager's own data was created, changed, or deleted (C-14).
7. **Given** Antigravity is the tool, **When** the main session starts, **Then** the instruction files exist and no permission list is written (C-14).
8. **Given** the `oxherd` program moved since the last create, **When** a main session is created, **Then** the instruction files and the permission list name the new path (C-23).
9. **Given** any file the manager writes there, **When** it is read, **Then** it holds no prompt text, no agent output, and no credentials (C-10).

---

### User Story 4 - The control commands refuse the main session (Priority: P2)

An agent in another session, or a script, runs `oxherd ctl send` or `oxherd ctl stop` with the handle of the main session. The command refuses, so the main session cannot be talked over or stopped by another session.

**Why this priority**: It closes a gap named in feature 022: the main session must not be steered or ended through the control interface. It is a safety rule, and the main value of the feature does not depend on it.

**Independent Test**: With a fake host and a running main session, run `oxherd ctl send oxherd-main "hi"` and `oxherd ctl stop oxherd-main`. Assert exit 1 for both, nothing delivered, the main session unchanged, and a failed control entry with the reason `main_session` for each.

**Acceptance Scenarios**:

1. **Given** the main session runs, **When** `oxherd ctl send oxherd-main <prompt>` runs, **Then** it exits with 1, says the main session cannot be sent to through the control interface, and delivers nothing.
2. **Given** the main session runs, **When** `oxherd ctl stop oxherd-main` runs, **Then** it exits with 1, says the main session cannot be stopped through the control interface, and starts no stop.
3. **Given** either refusal, **When** the activity log is read, **Then** it holds one control entry, failed, with the reason `main_session`, and no prompt text.
4. **Given** the main session runs, **When** `oxherd ctl list` runs, **Then** the document does not hold it (C-4).
5. **Given** a project `api` with a session the developer named `oxherd-main`, **When** `oxherd ctl send oxherd-main <prompt>` runs, **Then** it is refused as in scenario 1; **When** `oxherd ctl send api/oxherd-main <prompt>` runs, **Then** it is served as in 022 (C-26).
6. **Given** no main session runs, **When** `oxherd ctl send oxherd-main <prompt>` or `oxherd ctl stop oxherd-main` runs, **Then** it is refused with the reason `main_session` (C-26).

---

### User Story 5 - The developer turns the main session off (Priority: P2)

A developer who does not want the agent opens the settings screen, turns `main_session` off, and from the next launch the manager neither starts nor shows it.

**Why this priority**: An always-on agent costs tokens and attention. A way out keeps the feature optional, but the default flow does not need it.

**Independent Test**: Save the setting off, start the manager with a fake host, and assert no "Main" row, no session created in the host, and no notice. Start it with the setting on and assert the row appears.

**Acceptance Scenarios**:

1. **Given** the settings screen, **When** it is shown, **Then** it offers `main_session`, on by default, and says the change applies at the next launch.
2. **Given** the setting is off, **When** the manager starts, **Then** there is no "Main" row, no main session is started, and no notice is shown.
3. **Given** the setting is off and a main session still runs in the host from before, **When** the manager starts, **Then** that session is not stopped, is not listed, is not shown as Unassigned, and exactly one notice says that it still runs and how to end it (C-15, C-32). **Given** that session's agent has ended, **Then** no notice is shown.
4. **Given** the setting is turned back on, **When** the manager starts, **Then** the main session is ensured as in C-2.

---

### User Story 6 - State saved by the previous format still opens (Priority: P2)

A developer upgrades the manager. Their saved state, from the format without a main session, opens with every project, session, and setting intact, and the main session appears.

**Why this priority**: Persistence is the product's core promise (Constitution III). The upgrade must not cost the developer any data, but it affects only those who already use the manager.

**Independent Test**: Load a recorded sample of the previous state format that holds projects, sessions, and settings. Assert all are present, the main session is started, and the state is saved in the new format.

**Acceptance Scenarios**:

1. **Given** a saved state of the previous format (version 14), **When** the manager starts, **Then** it opens with every project, session, and setting present and no notice about loss.
2. **Given** that start, **When** the state is saved, **Then** it holds the main session, has version 15, and is written atomically (C-18, C-25).
3. **Given** a saved state of a newer format (version 16 or later), **When** the manager starts, **Then** it behaves as before this feature: the launch fails with the existing message and the file is left unchanged (C-18, C-25).

---

### Edge Cases

- The main folder, or a file in it, cannot be written (read-only disk, permission): files are written only when a main session is created, so the create stops, one notice is shown, no main session is started, and no "Main" row is shown (C-7, C-23, C-31). A running main session that is reused is not affected, because its files are not written.
- The `oxherd` program moved while a main session kept running: the reused agent keeps the old path until its next restart; this is a known limit (C-23).
- The real tool asks its first-run question in the new main folder: the row shows Waiting until the developer answers once; the manager answers nothing and writes no global tool state (C-28).
- The host already holds a session with the handle `oxherd-main` while the saved state has none, or the saved state holds a record while the host does not: the host decides (C-3); never two main sessions.
- The main session runs with a tool that is no longer the default: it is reused as it is (C-2). A restart after Exited uses the current default (C-12).
- The developer edits `CLAUDE.md` or `AGENTS.md`: the edit is replaced at the next start, because both are managed files (C-10). Changes belong in `POLICY.md`.
- The developer deletes `POLICY.md` or `LEARNINGS.md` while the manager runs: nothing happens until the next start, which writes it again (C-11).
- The setting is turned off while the manager runs: nothing changes until the next launch (C-15).
- The session limit is 1 and one project session runs: the main session still starts (C-4).
- No projects are registered: the Main row is shown alone, and the main screen still offers how to add a project.
- Starting a new session or deleting a project does not change, hide, or reorder the Main row.
- The main session is Waiting (for example on a permission question): the row shows Waiting. Bell behavior is unchanged by this feature (C-20).
- The agent in the main session calls `oxherd ctl spawn` while the developer is attached to it: served as in 022; the user stays attached.
- Two managers cannot run at once (existing exclusive lock), so two main sessions cannot be started by two launches.
- The main session's agent exits at once after start (broken tool): the row shows Exited; Enter retries; no restart loop happens by itself (C-24).
- A project session is named `oxherd-main` by the developer: the bare name is reserved for the refusal of C-16; the session is reached as `<project>/oxherd-main` (C-26).
- Path text in the instruction files holds spaces or non-ASCII characters: the files stay valid and the path reads back identically.
- The manager is killed while the instruction files are written: no file is left half-written, and the next start rewrites them (C-10).

## Requirements *(mandatory)*

### Functional Requirements

**Presence**

- **FR-001**: At every launch, unless `main_session` is off, the manager MUST make sure the main session exists, without any key press, and the "Main" row MUST appear and reach Idle when the agent is ready. The manager MUST NOT answer a tool's first-run question or write a tool's global state (C-2, C-28).
- **FR-002**: A main session running from an earlier launch MUST be reused without restarting its agent; one that is not running, including a host session `oxherd-main` whose agent has ended, MUST be replaced by a new one with the same handle, at most once per launch. After launch there MUST be exactly one main session, also when the saved state is unreadable or lacks the record; a reused session without a record gets its tool from C-5 (C-2, C-3, C-24, C-27).
- **FR-003**: The tool MUST be the default tool from settings, else the first installed tool. With no tool installed, the manager MUST open with exactly one notice, no "Main" row, and nothing started (C-5).
- **FR-004**: The main session MUST belong to no project, have no workspace, not count against the session limit, not count in project session counts or Waiting flags, never be listed as Unassigned, and not appear in the `list` document of `oxherd ctl` (C-1, C-4).
- **FR-005**: A failure to start the main session MUST give exactly one notice that says what happened and what to do next, leave nothing partial, and never fail the launch. After a failed start at launch no "Main" row MUST be shown (C-7, C-31).
- **FR-006**: The manager MUST NOT send any input to the main session on its own (C-17), and MUST NOT write an activity entry for it other than the failed control entry of FR-018 (C-30).

**Row and interface**

- **FR-007**: The main session MUST be shown as one pinned row named "Main" above all projects, with live status, not hidden by folding, reachable by keyboard and mouse, and shown in every layout that shows sessions (C-8, C-20).
- **FR-008**: Enter or a double-click on the Main row MUST attach to the main session as to any session (C-8).
- **FR-009**: The stop key and the delete key on the Main row MUST change nothing, open no confirmation, and make the status line say why (C-13).
- **FR-010**: When the main session's agent ends, the row MUST show Exited, and Enter or a double-click MUST start the agent again in the same folder after the instruction files are rewritten, or give one notice and stay Exited. It MUST NOT show the final output instead (C-12, C-31).
- **FR-011**: The help overlay MUST describe the Main row (C-20).

**Folder, instructions, permissions**

- **FR-012**: The main session MUST run in the folder `~/.oxherd/main/`, created when missing, readable only by the owning user (C-9, C-22).
- **FR-013**: `CLAUDE.md` and `AGENTS.md` MUST be written with identical text each time a main session is created (at launch when none runs, and at each restart), and MUST NOT be written when a running main session is reused (C-23). They hold the role, every control command with an example, the full path of the running `oxherd`, the instruction to read `POLICY.md` and `LEARNINGS.md` first, the meaning of `send`, the division of work with the developer, and the approval note for `spawn` and `stop` (C-10).
- **FR-014**: `POLICY.md` and `LEARNINGS.md` MUST be written only when missing, with the default texts of C-11, and MUST never be overwritten.
- **FR-015**: For Claude Code the manager MUST write a permission list in the main folder only, where `list` and `output` run without asking and `spawn` and `stop` ask; `send` MUST be on neither list. It MUST be rewritten each time a main session is created, as in FR-013. For Antigravity no permission list MUST be written (C-14, C-23).
- **FR-016**: The manager MUST NOT create, change, or delete any file of the developer's own tool configuration, or any file outside the main folder and its own data folder, for the main session (C-14).
- **FR-017**: No file written for the main session MUST hold prompt text, agent output, or credentials, and no write MUST leave a half-written file (C-10).

**Control commands**

- **FR-018**: `oxherd ctl send` and `oxherd ctl stop` MUST refuse the session argument `oxherd-main` (ignoring ASCII case, checked before name resolution, whether or not the main session runs): exit 1, a message that says what was refused, nothing sent or stopped, and one failed control entry with the reason `main_session`. `<project>/oxherd-main` MUST still resolve as in 021 and 022. No other session may send a prompt to the main session (C-16, C-26).

**Setting and saved state**

- **FR-019**: The settings screen MUST offer `main_session`, on by default, saved with the other settings, applying at the next launch and saying so. When off, the manager MUST neither start nor show the main session, MUST NOT stop one that runs, and MUST show exactly one notice at launch when a live `oxherd-main` still runs (C-15, C-32).
- **FR-020**: The saved state MUST record the main session outside the project session list, in format version 15. State saved by version 14 or older MUST open without loss; saves MUST stay atomic; a newer format MUST fail the launch and leave the file unchanged, as before (C-18, C-25).
- **FR-021**: The main session MUST keep running when the manager closes, crashes, or is killed (C-19).

**General**

- **FR-022**: The feature MUST NOT open a network service or a socket, MUST NOT add a dependency without justification in the plan, and MUST work on Linux and macOS (Constitution VI and VII).
- **FR-023**: The manager MUST stay interactive within its existing time budgets (about one second with ten sessions) while the main session starts; starting it MUST NOT block the first screen (Constitution, performance budgets).

### Key Entities

- **Main session**: The one global agent that manages the others. Has a fixed handle (`oxherd-main`), a tool, a status, and no project, workspace, or limit place. Recorded in the saved state outside the project sessions.
- **Main folder**: The folder `~/.oxherd/main/`, where the main session runs and where its instruction files and permission list live.
- **Instruction files**: `CLAUDE.md` and `AGENTS.md` (managed, rewritten each time a main session is created), and `POLICY.md` and `LEARNINGS.md` (kept, written only when missing).
- **Permission list**: The per-folder list for Claude Code that lets read commands run without asking and makes `spawn` and `stop` ask. Lives in the main folder only.
- **Main setting**: The `main_session` switch in settings, on by default.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With one fake tool installed, 100% of launches without a main session show the "Main" row and reach Idle with zero key presses (C-28).
- **SC-002**: After five consecutive close-and-open cycles there is exactly one main session in every cycle, and its agent is restarted in none.
- **SC-003**: When the session limit is reached, the main session starts in 100% of launches, and `spawn` still refuses in 100% of attempts.
- **SC-004**: With no tool installed, 100% of launches open the manager with exactly one notice, no "Main" row, and no started session.
- **SC-005**: Developer edits to `POLICY.md` and notes in `LEARNINGS.md` survive 100% of restarts; after every create `CLAUDE.md` and `AGENTS.md` are identical and match the current text and program path; after every reuse at launch no file in the main folder was written (C-23).
- **SC-006**: Across all tested starts, zero files of the developer's own tool configuration, and zero files outside the main folder and the manager's own data, are created, changed, or deleted.
- **SC-007**: A saved state of version 14 opens with 100% of its projects, sessions, and settings present, and is saved again as version 15.
- **SC-008**: The stop key, the delete key, and their mouse forms change nothing and explain why in 100% of attempts on the Main row.
- **SC-009**: `oxherd ctl send` and `oxherd ctl stop` naming the main session are refused in 100% of attempts, deliver or stop nothing, and each leave one failed control entry without prompt text.
- **SC-010**: In all tested flows the manager sends the main session zero inputs of its own.
- **SC-011**: With ten sessions and the main session, the manager meets its existing time budgets for the first interactive screen and for key feedback.
- **SC-012**: The main session is shown under Unassigned in zero tested cases, including after unreadable state.

## Assumptions

- **A-1 (testing)**: Every scenario is verified without a terminal, a real agent tool, or the network, with a fake host, fake tools, a temporary manager folder and home folder, and an injected clock (Constitution I and II; C-21).
- **A-2 (product spec amendment)**: The product specification lists agent-to-agent orchestration as out of scope. A main session that manages other sessions is exactly that. As in 021 A-3 and 022 A-2, this feature does not edit the product spec; the amendment is a dependency of the release, not a blocker of the work.
- **A-3 (open questions settled)**: The three open questions of the source are settled by the conservative option: no sending to the main session by other sessions (C-16), the default tool is reused (C-6), and Antigravity may ask before each control command (C-14).
- **A-4 (`send` is asked)**: The source names only read commands, `spawn`, and `stop` for the permission list. `send` is left to the tool's default, which asks. This is conservative and can be relaxed later (C-14).
- **A-5 (privacy, Constitution VI)**: The instruction files hold fixed text and the program path only. No prompt text, agent output, or credentials are written for the main session. The activity log is not extended by this feature except through the failed control entry of C-16; the main session gets no other entry (C-30).
- **A-6 (setting timing)**: Turning `main_session` off or on applies at the next launch; the manager never ends a session on its own (C-15).
- **A-7 (bell and counts)**: This feature does not change the bell rules or the Waiting flag for any row. The escalation cue and whether Main rings the bell are decided in `007-main-session/002-events-and-heartbeat.md` (C-20).
- **A-8 (callers of control)**: The main session's agent calls the control interface as any other caller (021, 022): same machine, same user. It is the first caller that is an agent started by the manager itself.
- **A-9 (list)**: The `list` document of 021 is unchanged. The main session is not in it, and `output` is not offered for it (C-4, C-16).
- **A-10 (initial selection)**: The initial selection at launch is unchanged from before this feature; the developer reaches the Main row by navigation (C-8).
- **A-11 (versions)**: The saved-state format goes from version 14 to 15 (C-25). The exact name and shape of the permission-list file are plan details; the spec states only the behavior (C-14).
- **A-12 (constitution reading)**: Files in `~/.oxherd/main/` are owned by the manager and are not the tools' own configuration (Principle V). The main session has no worktree but shares its folder with no other agent (Principle IV). The plan records both in Complexity Tracking (C-29).

## Scope Boundary

The main session acts only when the developer talks to it: no automatic events, no heartbeat, no escalation cue (`007-main-session/002-events-and-heartbeat.md`). One global main session only; no chat bridge, no second main session, no profiles. No separate tool setting for the main session. Also out of scope: editing the product spec, network or socket transport, and any change to the control verbs beyond the refusal of C-16.

## Dependencies

- `006-control-interface/001-control-read-verbs.md` (feature 021) and `006-control-interface/002-control-acting-verbs.md` (feature 022): the control commands the agent uses, session naming, and the activity-log kind.
- Settings screen (014): the `main_session` setting.
- State recovery and Unassigned sessions (008): unreadable state, rediscovery from the host, and the Unassigned listing.
- Sessions and the session limit (003), live status (005, 012, 013), attach, mouse support (015), help overlay (017), and adaptive layout (018).
