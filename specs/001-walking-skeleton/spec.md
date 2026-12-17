# Feature Specification: Walking Skeleton — Launch, Environment Check, Empty List

**Feature Branch**: `feature/001-walking-skeleton`

**Created**: 2026-12-14

**Status**: Draft

> **Superseded by 019 (2026-12-17)**: the saved-state location below (FR-013, the 2026-12-14 location
> clarification, User Story 4 scenario 1, and the "conventional per-user location" assumption) no longer
> holds. Since [019](../019-workspaces-worktrees-under-oxherd-worktr/spec.md) the manager uses
> `<user home>/.oxherd/state` on Linux and macOS (`HOME` only; `XDG_STATE_HOME` is read once, to find the
> old location for the copy at upgrade). The directory and file modes (`0700` / `0600`) and the rule that
> path resolution lives in the single platform module are unchanged. The old text is kept below as history.

**Input**: User description: "Implement the feature specified in specs/autonomous/breakdown/001-mvp/001-walking-skeleton.md (id 001, walking-skeleton). Use SPECIFY_FEATURE_DIRECTORY=specs/001-walking-skeleton. Use GIT_BRANCH_NAME=feature/001-walking-skeleton — that branch already exists and is checked out: reuse it (allow existing branch); never create or switch to another branch. Follow the constitution."

## Clarifications

### Session 2026-12-14

Resolved by the clarify reviewer. "Source" items come from the constitution or macro-spec. "Default" items are conventional choices recorded under constitution Principle I ("settle ambiguity by an explicit assumption and proceed with the conservative option"). No item needed a human decision.

- Q: What does "session host is available" mean, and how is it checked? → A (source: C-7, INT-2, constitution III): The session host is tmux. It is available when an executable `tmux` is found on the user's command search path (`PATH`) and `tmux -V` exits with status 0 within 2 seconds. Any other outcome (not found, not executable, non-zero exit, timeout) counts as unavailable, and the probe's own error output is shown verbatim under the manager's summary. This slice enforces no minimum tmux version; a later slice that needs a specific tmux feature adds a version floor. (Default for the probe command and timeout.)
- Q: How is the private `oxherd` namespace realized, and does this slice touch tmux beyond the check? → A (source: constitution III, A-15): The namespace is a dedicated tmux server reached with the socket name `oxherd` (`tmux -L oxherd`). In this slice the only tmux invocation is the `tmux -V` probe; the manager starts no tmux server and creates no session. Every future tmux invocation passes the dedicated socket, and only the session host gateway module invokes tmux. Tests verify this with a fake `tmux` that records its arguments.
- Q: In which order do the launch checks run? → A (default; chosen so every failure path is testable without a terminal and the host-missing path touches nothing on disk): (1) session-host check; (2) resolve and prepare the per-user state directory; (3) acquire the instance guard; (4) interactive-terminal check; (5) load or create saved state; (6) detect agent tools; (7) open the main screen. A failure at a step stops the sequence; later steps do not run.
- Q: What exit status does each outcome use? → A (default): Exit 0 when the user quits. Exit 1 for every launch-time failure (session host unavailable, per-user directory unusable, already running, instance guard error, no interactive terminal, saved state from a newer version). Launch-time failure messages are written as plain text to standard error before the screen is taken over, so the terminal is never left in an altered state.
- Q: Where is the saved-state location on each platform? → A (source: NFR-9.3, constitution VII; default for the exact directory): Linux: `$XDG_STATE_HOME/oxherd`, falling back to `~/.local/state/oxherd` when `XDG_STATE_HOME` is unset, empty, or not an absolute path. macOS: `~/Library/Application Support/oxherd`. One directory holds the saved state, the instance guard, and preserved damaged copies. Later slices add the log and settings in the same directory. Path resolution lives in the single platform module. Tests redirect the location by setting `HOME` / `XDG_STATE_HOME` to a temporary directory.
- Q: What does "accessible only by the owning user" mean concretely? → A (source: NFR-4.3; default for the modes): The directory has mode `0700` and every file the manager writes in it has mode `0600`. If the directory already exists with group or other permission bits set, the manager removes those bits at launch and continues.
- Q: How is the instance guard implemented so it never survives a crash? → A (source: FR-7.5, AD-5; default mechanism): The guard is an exclusive, non-blocking, operating-system-level advisory lock on the file `oxherd.lock` in the state directory. The operating system releases the lock when the process ends for any reason, including crash or kill. The lock file may remain on disk, but its presence alone never means "already running"; only a held lock does. The guard's scope is one per-user state directory, so different users on one machine each run their own instance.
- Q: How does "launched without an interactive terminal" get decided? → A (default): The manager needs both standard input and standard output to be terminals. If either is not, it writes the three-part message to standard error and exits 1 without reading or writing the saved-state file.
- Q: Which commands mean "Claude Code installed" and "Antigravity installed"? → A (default; the names live in each tool's adapter and can change in one place): Claude Code is installed when an executable `claude` is on `PATH`. Antigravity is installed when an executable `antigravity` is on `PATH`. Detection is a search-path lookup only (symbolic links followed, a regular file with execute permission for the current user); the manager never runs the agent tools to detect them.
- Q: What exactly do the missing-tool messages say, where do they appear, and how long? → A (default): They appear in a notice area on the main screen, above the key summary line, and stay visible for the whole run (tools are detected only at launch). They never hide the empty-list hint. One tool missing: the notice names the missing tool and its command (for example "Antigravity (`antigravity`) not found"), states the effect ("sessions using Antigravity cannot be created"), and the next action ("install it and restart oxherd"). Neither tool found: the notice states "No supported agent tool found", names both tools with their commands, states "no sessions can be created", and gives the next action ("install Claude Code or Antigravity and restart oxherd"). Both found: no notice.
- Q: What is the default Quit key and what does the key summary show? → A (source: FR-9.8; default for the key): Quit is the lowercase letter `q` with no modifier. On the main screen `Ctrl+C` also quits, because raw terminal mode turns it into a key press and users expect it to end a terminal program; `Ctrl+C` is not shown in the summary and is not remappable. The key summary line in this slice reads exactly `q Quit`.
- Q: What does "restore the terminal to its prior state" cover? → A (default): On Quit, and also when the program panics, the manager leaves the alternate screen, turns raw mode off, and shows the cursor before exiting. Restoring the terminal after an external kill signal is out of scope for this slice.
- Q: What does the saved-state file contain in this slice, and when is it written? → A (source: constitution III; default for content): The file holds a format version marker (integer, `1` in this slice) and empty default content. The file format and name are internal and chosen in the plan. On the first successful launch the manager writes the default file. It also writes the default file after it preserves a damaged copy. It writes nothing else in this slice.
- Q: How exactly is a write made safe against interruption? → A (source: constitution III): Write to a temporary file in the same directory (mode `0600`), flush it to disk, rename it over the state file, then flush the directory. A leftover temporary file from an interrupted write is ignored on load and replaced by the next write.
- Q: What counts as "unreadable or damaged" saved state, and how is the damaged copy kept? → A (default): The state file is damaged when it cannot be read, is empty, cannot be parsed, or has no version marker. The manager renames it within the state directory to `<state-file-name>.damaged-<UTC time as YYYYMMDDTHHMMSSZ>`, adding `-2`, `-3`, … if that name exists, so an earlier damaged copy is never overwritten. It then writes default state and shows a notice on the main screen. The notice says saved state could not be read, that defaults were loaded, and the full path of the preserved copy, with the underlying error verbatim beneath. The notice disappears at the next key press other than Quit. It does not appear on the next launch, because the state file is valid again.
- Q: What if the state file carries a version marker newer than this build understands? → A (default, conservative: never discard data written by a newer version): The manager does not modify or move the file. It writes the three-part message to standard error ("saved state was written by a newer oxherd version", "saved state left unchanged", "run the newer oxherd or upgrade") and exits 1.
- Q: What if the per-user state directory cannot be determined, created, or written? → A (default): The manager writes the three-part message to standard error, with the path it tried and the operating system error verbatim, and exits 1. It never panics.
- Q: Does this slice check for git? → A (default): No. Git is needed only for isolated workspaces, which arrive in a later slice. That slice adds the git check.
- Q: Which platforms and versions form the build and test matrix (open question Q-10)? → A (default per constitution "macOS verification runs in CI"): Linux in the `autonomous` build container and the CI provider's current default macOS runner. The code enforces no minimum operating-system version. An operator may narrow this later without changing behavior.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Launch the manager and see the empty main screen (Priority: P1)

A solo developer who runs several AI coding agents in parallel types `oxherd` in any terminal on Linux or macOS. The manager opens its main screen: a single list, empty for now, with a centered hint "Add a project to begin" and a one-line summary of the primary keys that is always visible. The same program, with the same behavior, runs on both platforms.

**Why this priority**: This is the thinnest slice that proves the product can be built, installed as one self-contained program, launched, and quit. Every later slice builds on this shell.

**Independent Test**: Launch the manager against an environment where the session host and at least one supported agent tool are present (fake executables). Render the main screen to an in-memory terminal and assert the empty-list hint and the key summary line are present.

**Acceptance Scenarios**:

1. **Given** the session host and at least one supported agent tool are installed, **When** the user launches `oxherd`, **Then** the main screen shows an empty list, the centered hint "Add a project to begin", and a one-line summary of the primary keys.
2. **Given** the main screen is showing, **When** the terminal is resized or time passes with no input, **Then** the hint stays centered and the key summary line stays visible.
3. **Given** the main screen is showing, **When** the user presses the Quit key (`q`) or `Ctrl+C`, **Then** the manager exits immediately with status 0, with no confirmation prompt, and the terminal is restored to its prior state.
4. **Given** the same default keys on Linux and macOS, **When** the key bindings are inspected, **Then** they are identical on both platforms and use only keys that common terminals on both deliver without extra configuration.

---

### User Story 2 - Environment check at launch (Priority: P1)

On every launch the manager checks its environment before showing anything else. It confirms the session host is available, works only inside its own private namespace named `oxherd` (so it never lists or disturbs terminals the user created for other purposes), and detects which of the two supported agent tools — Claude Code and Antigravity — are installed. Missing items are reported with how the absence limits the manager.

**Why this priority**: The manager cannot do anything useful without a session host, and users need to learn immediately which tools are unavailable instead of failing later.

**Independent Test**: Run the launch sequence with combinations of present/absent session host and agent tools (fake or absent executables on a controlled search path). Assert the message, the exit behavior, and that saved state is byte-for-byte unchanged when the host is missing.

**Acceptance Scenarios**:

1. **Given** the session host is not installed, **When** the user launches `oxherd`, **Then** the manager states on standard error what is missing, states that saved state was left unchanged, tells the user what to do next, and exits with status 1. Nothing is created or changed on disk.
2. **Given** neither supported agent tool is installed, **When** the user launches `oxherd`, **Then** the manager opens the main screen and shows a notice that explains that no sessions can be created and names the tools it looks for (Claude Code `claude`, Antigravity `antigravity`).
3. **Given** exactly one supported agent tool is installed, **When** the user launches `oxherd`, **Then** the manager opens normally and shows a notice that names the missing tool and says how that limits the manager.
4. **Given** both supported agent tools are installed, **When** the user launches `oxherd`, **Then** no missing-tool message is shown.
5. **Given** the user has other terminals in the session host created for other purposes, **When** the manager runs its checks, **Then** none of those terminals is listed, modified, or ended, and every session-host invocation is either the `tmux -V` probe or targets the dedicated `oxherd` socket.

---

### User Story 3 - Only one manager controls the session set (Priority: P2)

If the user launches `oxherd` while another instance is already running, the second instance explains that one is already running and exits, leaving the first undisturbed.

**Why this priority**: Two managers controlling the same session set would corrupt saved state and produce conflicting actions. It protects the persistence promise, but the product is usable by one instance without it.

**Independent Test**: Hold the instance guard on a temporary state directory (a running instance or the test itself holding the lock on `oxherd.lock`), then start a second instance against the same directory without a terminal attached; assert it writes the "already running" explanation to standard error, exits with status 1, and the holder is still running and unchanged.

**Acceptance Scenarios**:

1. **Given** one manager instance holds the instance guard, **When** a second `oxherd` is launched against the same state directory, **Then** the second explains on standard error that one is already running, says nothing was changed and what to do next, and exits with status 1, and the first keeps running unaffected.
2. **Given** a previous instance exited or crashed and left `oxherd.lock` on disk, **When** `oxherd` is launched, **Then** it starts normally; a leftover lock file from the dead instance never blocks launch.

---

### User Story 4 - Safe, private saved-state location (Priority: P2)

On first launch the manager creates its saved-state location in the conventional per-user place for each platform, readable only by the owning user. State is written so that an interrupted write always leaves the previous valid state readable. The manager stores no credentials and opens no network listener.

**Why this priority**: Crash-safe, private persistence is the product's core promise; establishing it in the skeleton prevents later slices from building on an unsafe base.

**Independent Test**: Launch with an empty per-user location and assert the location and its contents exist with owner-only permissions. Simulate interruption at each step of a write and assert the previous state still loads. Assert no listening sockets are opened by the process.

**Acceptance Scenarios**:

1. **Given** no saved state exists, **When** the manager launches successfully, **Then** the saved-state directory is created at the platform location (Linux `$XDG_STATE_HOME/oxherd` or `~/.local/state/oxherd`; macOS `~/Library/Application Support/oxherd`) with mode `0700`, and it contains a default state file with mode `0600` and version marker `1`.
2. **Given** valid saved state exists, **When** a write is interrupted at any step (temporary file created, written, flushed, renamed, directory flushed), **Then** the previous valid state is still readable on next launch.
3. **Given** saved state is unreadable or damaged, **When** the manager launches, **Then** it renames the damaged copy to `<state-file-name>.damaged-<UTC timestamp>` in the same directory, writes default state, and shows a notice once with the full path of the damaged copy; the next launch shows no such notice.
4. **Given** the state file has a version marker newer than this build supports, **When** the manager launches, **Then** it leaves the file unchanged, explains on standard error, and exits with status 1.
5. **Given** the saved-state directory exists with group or other permission bits, **When** the manager launches, **Then** it removes those bits and continues.
6. **Given** the manager is running, **When** its open network endpoints are inspected, **Then** it has none, and no credentials appear in saved state.

---

### Edge Cases

- Session host missing, not executable, `tmux -V` exits non-zero, or `tmux -V` takes longer than 2 seconds: treated as unavailable. Nothing on disk is created, modified, or moved, because the check runs first (EC-1.3). The probe's error output is shown verbatim beneath the summary.
- Saved-state location cannot be determined, created, or written (no home directory, permissions, full disk): the manager writes to standard error what failed (with the path tried and the operating-system error verbatim), what was left unchanged, and what to do next, then exits with status 1. It does not panic.
- Launched without an interactive terminal (standard input or standard output is not a terminal): the manager explains on standard error that it needs an interactive terminal and exits with status 1 without reading or writing the saved-state file. The state directory and lock file may already exist, because they are prepared in earlier steps.
- Lock file left behind by a crashed or killed instance: the operating system has already released the lock, so a new instance acquires it and starts (no manual cleanup required).
- Instance guard cannot be established for a reason other than "already held" (for example, the lock file cannot be opened): reported as an error with the operating-system error verbatim and what to do next, not as "already running"; exit status 1.
- Agent tool present on the search path but not executable by the current user: treated as not installed.
- Leftover temporary state file from an interrupted write: ignored on load and replaced by the next write.
- A damaged copy with the same timestamped name already exists: a numeric suffix (`-2`, `-3`, …) is added; an earlier damaged copy is never overwritten.
- State file has a newer version marker: left unchanged; the manager exits with status 1 (no data written by a newer version is discarded).
- Quit key pressed while a notice is shown: still exits immediately.
- The manager panics while the main screen is showing: the terminal is restored before the process ends; the instance guard is released by the operating system.
- Launched from inside another tmux session (`TMUX` set): allowed; this slice does not treat it specially.
- Terminal very small: handling of undersized terminals is out of scope for this slice and arrives with the list layout work.
- Terminal restore after an external kill signal: out of scope for this slice.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Running `oxherd` in a terminal on Linux or macOS MUST open the manager's main screen, with identical behavior on both platforms.
- **FR-002**: The main screen MUST show one list, empty in this slice, with the centered hint "Add a project to begin".
- **FR-003**: The main screen MUST always display a one-line summary of the primary keys, as the bottom line of the screen. In this slice it reads exactly `q Quit`.
- **FR-004**: Pressing the Quit key (`q`, no modifier) or `Ctrl+C` on the main screen MUST exit the manager immediately with status 0 and without any confirmation. It MUST restore the terminal to its prior state first (leave the alternate screen, turn raw mode off, show the cursor). The terminal MUST also be restored when the program panics.
- **FR-005**: Default key bindings MUST be identical on Linux and macOS and MUST use only keys that the common terminals of both platforms deliver without extra configuration.
- **FR-006**: On every launch the manager MUST run its checks in this order, and MUST stop at the first failure: (1) session-host check, (2) prepare the per-user state directory, (3) acquire the instance guard, (4) interactive-terminal check, (5) load or create saved state, (6) detect agent tools, (7) open the main screen. Nothing on disk is created or modified before step 1 passes.
- **FR-007**: The session host is available only when an executable `tmux` is on `PATH` and `tmux -V` exits with status 0 within 2 seconds. When it is unavailable, the manager MUST write to standard error what is missing, that saved state was left unchanged, and what the user can do next (install tmux and retry), with the probe's own error output verbatim beneath, and MUST exit with status 1.
- **FR-008**: The manager MUST operate only inside its own private session-host namespace, the dedicated tmux socket named `oxherd` (`tmux -L oxherd`), and MUST NOT list, modify, or end terminals that exist outside it. In this slice the only tmux invocation is the `tmux -V` probe; the manager starts no tmux server and creates no session.
- **FR-009**: The manager MUST detect which of the two supported agent tools are installed by search-path lookup only: Claude Code is installed when an executable `claude` is on `PATH`, Antigravity when an executable `antigravity` is on `PATH`. It MUST NOT run the tools to detect them. For each missing tool, a notice on the main screen MUST name the tool and its command, state the effect ("sessions using <tool> cannot be created"), and give the next action ("install it and restart oxherd").
- **FR-010**: When neither supported agent tool is installed, the manager MUST still open the main screen. A notice MUST state "No supported agent tool found", name both tools with their commands, state "no sessions can be created", and give the next action. When both are installed, no tool notice is shown.
- **FR-011**: The manager MUST ensure only one instance controls the session set per per-user state directory. A second instance MUST write to standard error that one is already running, that nothing was changed, and what to do next, then exit with status 1 without affecting the first.
- **FR-012**: The single-instance guard MUST be an exclusive, non-blocking, operating-system-level advisory lock on `oxherd.lock` in the state directory. It MUST be released automatically when the owning process ends for any reason. A leftover lock file without a held lock MUST NOT block launch. A failure to establish the guard for any reason other than "already held" MUST be reported as its own error, not as "already running".
- **FR-013** *(location superseded by 019, 2026-12-17: now `<user home>/.oxherd/state`; modes and single platform module unchanged)*: The manager MUST use the saved-state directory `$XDG_STATE_HOME/oxherd` on Linux (falling back to `~/.local/state/oxherd` when `XDG_STATE_HOME` is unset, empty, or not absolute) and `~/Library/Application Support/oxherd` on macOS. It MUST create the directory with mode `0700` and every file it writes there with mode `0600`. It MUST remove group and other permission bits from an existing directory. Path resolution MUST live in the single platform module.
- **FR-014**: Saved state MUST be written atomically: write a temporary file in the same directory, flush it to disk, rename it over the state file, then flush the directory. An interrupted write MUST always leave the previous valid state readable. A leftover temporary file MUST be ignored on load.
- **FR-015**: When the state file cannot be read, is empty, cannot be parsed, or has no version marker, the manager MUST rename it to `<state-file-name>.damaged-<UTC YYYYMMDDTHHMMSSZ>` in the same directory, adding `-2`, `-3`, … if needed, so no earlier damaged copy is overwritten. It MUST then write default state and show a notice on the main screen once. The notice states that saved state could not be read and that defaults were loaded, gives the full path of the preserved copy, and shows the underlying error verbatim beneath. The notice disappears at the next key press other than Quit.
- **FR-015a**: When the state file's version marker is newer than this build supports, the manager MUST leave the file unchanged, write the three-part message to standard error, and exit with status 1.
- **FR-015b**: In this slice the saved-state file MUST contain a version marker (`1`) and empty default content, and MUST be written only on first launch and after a damaged copy is preserved. Its format and file name are internal and chosen in the plan.
- **FR-016**: The manager MUST NOT store credentials, MUST NOT open any network listener, and MUST NOT send data off the machine.
- **FR-017**: Every user-facing error MUST state what failed, what was left unchanged, and the next available action; underlying system messages are shown verbatim beneath the manager's own summary. Launch-time failures (FR-006 steps 1–5) MUST be written as plain text to standard error before the screen is taken over, and MUST exit with status 1.
- **FR-017a**: When standard input or standard output is not a terminal, the manager MUST say that it needs an interactive terminal and exit with status 1 without reading or writing the saved-state file.
- **FR-017b**: When the per-user state directory cannot be determined, created, or written, the manager MUST report the path it tried and the operating-system error verbatim, and exit with status 1 without panicking.
- **FR-018**: The manager MUST ship as a single self-contained program; beyond the session host, git, and the agent tools it MUST require no other runtime dependency. This slice does not check for git.
- **FR-019**: All behaviors above MUST be verifiable by automated checks that need no person, no real terminal attached to a person, no real or authenticated agent tool, and no network beyond dependency fetching; agent tools and the session host are replaced by fakes or throwaway instances in tests. Tests redirect the state location by setting `HOME` / `XDG_STATE_HOME` to a temporary directory and control `PATH` to present or hide fake executables.

### Key Entities *(include if feature involves data)*

- **Environment report**: Result of the launch check — session host available or not (with the probe's error output when not), and for each supported agent tool (Claude Code `claude`, Antigravity `antigravity`) installed or missing, with the user-facing effect of each absence.
- **Saved state**: The per-user persisted record of the manager, stored in the platform state directory (FR-013). In this slice it holds only empty default content plus a version marker (`1`); projects, sessions, and settings arrive in later slices. Has a current valid copy and, when damaged, zero or more timestamped preserved-aside copies.
- **Instance guard**: An operating-system advisory lock on `oxherd.lock` in the state directory that establishes which single manager instance currently controls the session set; released automatically when that instance ends. The lock file's presence alone means nothing.
- **Key bindings**: The mapping from user key presses to main-screen actions. In this slice the Quit action (`q`) is the only one; the one-line key summary (`q Quit`) is derived from this mapping. `Ctrl+C` is a fixed, non-remappable quit on the main screen and is not part of the mapping.
- **Notice**: A message shown on the main screen above the key summary line. Missing-tool notices persist for the run; the damaged-state notice disappears at the next non-Quit key press.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With the environment satisfied, the main screen is interactive within 1 second of launch.
- **SC-002**: Pressing the Quit key ends the manager within 100 milliseconds, with no confirmation, in 100% of attempts.
- **SC-003**: All four stated acceptance scenarios (session host missing, no agent tool installed, second instance, Quit) pass as automated checks decided by exit code: status 1 for session host missing and for second instance, status 0 for Quit.
- **SC-004**: With the session host missing, saved state is byte-for-byte identical before and after launch in 100% of automated runs.
- **SC-005**: An interruption injected at every step of a state write leaves the previous valid state readable in 100% of automated runs.
- **SC-006**: The saved-state directory has mode `0700` and every file the manager writes in it has mode `0600` in 100% of automated runs, and the running manager exposes zero network listeners.
- **SC-007**: The same automated checks pass on Linux in the `autonomous` build container and on the CI provider's current default macOS runner, with no platform-specific expected outputs for user-visible behavior (the state directory path is the only platform-specific value).
- **SC-008**: A fresh build produces one self-contained program that runs on a machine having only the session host, git, and the agent tools installed.
- **SC-009**: Every launch-time error message in the stated scenarios contains the three parts: what failed, what was left unchanged, what to do next.

## Assumptions

- Target user is a single developer on Linux or macOS who already has the agent tools installed and authenticated; the manager never handles their credentials or configuration.
- Open question Q-10 (minimum supported OS versions) is settled conservatively: the build and test matrix is Linux in the `autonomous` build container plus the CI provider's current default macOS runner, and the code enforces no minimum operating-system version. This does not block the work.
- The default Quit key is the plain lowercase letter `q`, so that it behaves the same on both platforms; `Ctrl+C` also quits on the main screen. Remapping keys is a later slice.
- The key summary line in this slice lists only keys for actions that work in this slice and reads exactly `q Quit`; later slices extend it. The hint "Add a project to begin" is shown as specified even though the Add project action itself arrives in the next slice.
- "Installed" for an agent tool means its launch command (`claude` for Claude Code, `antigravity` for Antigravity) is found and executable in the user's `PATH`. The names live in each tool's adapter, so a later correction touches one place; tests use fake executables.
- "Conventional per-user location" means the XDG state directory on Linux and `~/Library/Application Support` on macOS (FR-013), not a dotfile invented by this product.
- No minimum tmux version is enforced in this slice; a later slice that depends on a specific tmux feature adds the version floor to the session-host check.
- The saved-state format is internal and not required to be portable between machines or platforms.
- A running session host with no `oxherd` namespace yet is a valid environment; the manager neither requires nor creates sessions in this slice.
- Launch diagnostics beyond these checks (diagnostic view, log file) and undersized-terminal handling are out of scope for this slice.
- Out of scope: projects, sessions, status detection, workspaces, settings screen, mouse, themes, bell, quick prompt.
- Dependencies: none on earlier slices. This slice is the base for all later MVP slices.
- Implementation language (Rust) and the concrete session host (tmux) are fixed by the project constitution and hard constraint C-7 of the product overview. The spec names tmux only where a testable check needs it (the `tmux -V` probe and the `oxherd` socket); everything else is applied in the plan.
