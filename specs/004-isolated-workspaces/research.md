# Research: Isolated Workspaces with Safe Cleanup

Phase 0 output for [plan.md](./plan.md). Each decision is numbered `W-xx` and gives the decision,
the rationale, and the alternatives that were rejected. Decisions marked **verified** were tried
against git 2.39.5 (the container's git) in throwaway repositories under `/tmp` while writing
this plan; the exact commands are in the decision.

The Technical Context of the plan had no open unknown left after the spec's clarify session: the spec fixes the behavior, so the open questions were all *how* questions
(which git commands, which module, which order). They are answered below.

---

## W-01 Where git lives: one gateway module, `src/workspace/`

**Decision**: All git use goes through a new module `src/workspace/`, mirroring how
`src/session_host/` owns tmux. It exposes a `WorkspaceGateway` trait (production `GitWorkspaces`,
test `ScriptedWorkspaces`) and is the only module that names the `"git"` program. The git
subprocess runs through the existing `ProcessRunner` (`src/process.rs` stays the only place with
`Command::new`). An architecture test fences `"git"` to `src/workspace/`.

**Rationale**: Constitution III already fences tmux to one gateway; the same shape makes the
"never run commit/merge/…" rule checkable at one boundary (W-17) and lets every `App` test use a
scripted fake instead of real repositories.

**Alternatives rejected**: putting git calls in `src/projects/` (projects only probe directories
read-only today, and the architecture test that limits file deletion would have to open up a
module that has nothing to delete); a `git2`/`gix` crate (new dependency, constitution VI; the
constitution names "git worktrees via the git CLI" as the stack).

## W-02 Finding git: looked up on every use, nothing cached

**Decision**: `GitWorkspaces` holds the `PATH` value captured at launch (as `ToolLookup` does) and
calls `search_path::find_executable("git", path)` at the start of every operation: availability
(form open and confirm), the uncommitted-changes check, creation, inspection at Delete, removal,
and the automatic removal. `None` yields `GitMissing` and the exact reason line of the spec.

**Rationale**: Spec clarification "The lookup runs like the 003 tool lookup … nothing cached".
Launch does not look git up at all, so a missing git never blocks launch (FR-002).

**Alternatives rejected**: a launch-time check (forbidden by the spec); caching the path for the
session of the manager (a git installed after launch would stay invisible).

## W-03 The manager's git environment

**Decision**: Every git command runs with `ChildEnv::Exactly(env)` where `env` is the launch
environment snapshot (the one 003 captured in `main` as `LaunchEnv`) minus `GIT_DIR`,
`GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
`GIT_COMMON_DIR`, and `GIT_CEILING_DIRECTORIES`. The target is always explicit with
`-C <dir>`. Read commands that could refresh the index (`status`) pass `--no-optional-locks`, so
inspecting the project directory or a worktree never writes to its index. The agent's environment
is untouched (003 FR-008).

**Rationale**: Spec FR-024a. `-C` plus a scrubbed environment means a stray `GIT_DIR` cannot
redirect a `branch` or `worktree remove` into another repository (tested by launching with
`GIT_DIR` pointing at a second repository, W-18). `--no-optional-locks` keeps "leave the
repository as it was" true even for the read-only checks.

**Alternatives rejected**: `ChildEnv::Inherit` (inherits the variables the spec names); clearing
the whole environment (loses `HOME`, so the user's global git config, `safe.directory`, and
identity used by hooks would vary from what the user sees in their own shell); setting `LC_ALL=C`
(the spec wants git's text verbatim in the user's language; decisions use exit codes and
machine-readable output, W-05).

## W-04 Isolation availability: the live check

**Decision**: `availability(project_dir)` returns `Available { base }` or `Unavailable(reason)`,
first failing check wins, in the spec's order:

1. `find_executable("git")` is `None` → `GitMissing`.
2. `git -C <dir> rev-parse --show-toplevel` exits non-zero, or its output (one line, trailing
   newline removed) does not name the same directory as `<dir>` → `NotTopFolder`. "Same
   directory" is decided by comparing device and inode of both paths
   (`std::os::unix::fs::MetadataExt`), not by string, so a case-insensitive macOS volume or a
   symlinked parent cannot cause a false mismatch.
3. `git -C <dir> rev-parse --verify --quiet HEAD^{commit}` exits non-zero → `NoCommits`;
   otherwise its output is the full object id of the checked-out commit (40 hex characters for
   SHA-1 repositories, 64 for SHA-256) and becomes `base`.
4. `Path::new(dir).parent()` is `None` → `NoParent`.

The result is computed when the form opens (and when it reopens after "different name") and
again on confirm. The 002 stored `repository` flag is not consulted.

**Verified**: `rev-parse --show-toplevel` in a subdirectory prints the top folder (so a
subdirectory project fails step 2); in a repository with no commits it prints the folder and
`rev-parse --verify --quiet 'HEAD^{commit}'` exits 1 with no output.

**Rationale**: Spec FR-002 and its clarification fix the four reasons, their order, and their
texts. Exit codes and paths are machine-readable; no message text is matched.

**Alternatives rejected**: `rev-parse --is-inside-work-tree` (true in a subdirectory); string
comparison of paths (fails on case-insensitive volumes and symlinked parents); using the 002
`.git` entry probe (stale, and a `.git` entry says nothing about commits).

Known limit (recorded assumption): when git refuses the directory for another reason (for example
git's "dubious ownership" check), step 2 exits non-zero and the line says "is not the top folder of
a git repository". The reason list is fixed by the spec, and the conservative outcome (switch
disabled) is the same.

## W-05 Machine-readable output only

**Decision**: Every decision uses an exit code or one of these formats; message text is only
carried verbatim into the user's message:

| Need | Command (after `git -C <dir>`) | Parsed as |
|---|---|---|
| top folder | `rev-parse --show-toplevel` | one path line |
| checked-out commit | `rev-parse --verify --quiet HEAD^{commit}` | one object id line |
| local branches | `for-each-ref --format=%(objectname) %(refname) refs/heads` | `<oid> SP <refname>` per line |
| worktrees | `worktree list --porcelain -z` | NUL-separated records, blank field ends a record |
| changes | `--no-optional-locks status --porcelain=v2 -z --untracked-files=all` | porcelain v2 entries (W-08) |
| unmerged commits | `rev-list --count <tips> --not --exclude=oxherd/<name> --branches --remotes` | one integer line |

**Rationale**: Spec clarification "Decisions … MUST be made from git's machine-readable output,
never by matching message text, so they do not depend on the user's language".

**Alternatives rejected**: `git branch --list` (human format, decorated with `*`/`+`);
`git worktree list` without `--porcelain` (column layout); `status --short` (quoting rules vary
with `core.quotePath`; `-z` disables quoting).

Minimum git: `worktree list --porcelain -z` needs git 2.36 (2022). Recorded assumption: an older
git fails that command; creation then fails under FR-009 with git's own message, and Delete's
check fails under FR-023 (workspace kept). Nothing unsafe happens on an old git, it only refuses.

**Matching a worktree record to a path**: git records each worktree under its real path (symlinks
resolved; on macOS a temporary folder under `/var/…` is recorded as `/private/var/…`), while
oxherd derives `<target>` and stores `Workspace.path` from the project path as given. So a record
is "at" a path when both sides are equal after `WorkspaceFs::canonical_location` (W-14) and then
Unicode lower-casing. `canonical_location(p)` canonicalizes the longest existing ancestor of `p`
(`std::fs::canonicalize`) and appends the remaining components unchanged, because the compared
path itself may not exist (the collision target before creation, a folder already gone); with no
existing ancestor, `p` is used as written. This one rule serves the collision pre-check (W-06
rule 6), rollback (W-07), `inspect`'s `registered`, and the stale-registration removal and
`checked_out_at` path of `remove` (W-10). Commands that name a registered worktree pass the
record's path as git listed it. Rejected: comparing lower-cased path strings (misses symlinked
parents and `/var` → `/private/var`, so the pre-check misses, FR-021's stale-registration removal
is skipped and `branch -D` then fails); device and inode (the compared path often does not exist).

## W-06 Collision pre-check: pure function over four listings

**Decision**: Before anything is created, the gateway gathers (a) the local branch list (W-05),
(b) the worktree list, (c) the file-system state of `<root> = <parent>/<dirname>-oxherd`
(absent, a folder, or something else) and the names of its entries, and (d) the names of the
entries of `<parent>`. A pure function
`find_collision(name, branches, worktrees, root_state, parent_entries, entries, target)` returns
the first collision, compared after Unicode lower-casing (`str::to_lowercase`), in this order:

1. a local branch whose short name (refname without `refs/heads/`) equals `oxherd` →
   `branch <existing> already exists`;
2. one that equals `oxherd/<name>` or starts with `oxherd/<name>/` → same text;
3. `<root>` exists and is not a folder → `folder <root> already exists`;
4. an entry of `<parent>` equal to `<dirname>-oxherd` that is not `<root>` itself →
   `folder <parent>/<sibling> already exists` (first such entry in byte order). When `<root>` is
   absent, every such entry counts. When `<root>` exists, the entry spelled exactly
   `<dirname>-oxherd` is `<root>`; if no entry is spelled exactly so and only one matches, that
   one is `<root>` (a case-insensitive volume lists the stored spelling). So on Linux an existing
   `API-oxherd` blocks project `api` instead of a second root `api-oxherd` being created, and on
   macOS the same folder is reused (spec edge case "Project folder names that differ only by
   case"); the stored path stays exactly `<parent>/<dirname>-oxherd/<name>` (FR-024) on both;
5. an entry of `<root>` equal to `<name>` → `folder <root>/<entry> already exists`;
6. a worktree record at `<target>` (canonical-location match, W-05) →
   `git already has a worktree registered at <path>` (`<path>` as git listed it).

`find_collision` stays pure: the gateway passes `<target>` and every record path already through
`canonical_location`.

`<existing>`, `<sibling>` and `<entry>` are the spellings found, so `oxherd/Fix-Login` is reported
as such when the new name is `fix-login`.

**Verified**: on Linux, git creates `Oxherd` next to an existing `oxherd/a` without complaint, and
refuses `oxherd` with "cannot lock ref" — so case-only collisions must be found by oxherd itself,
and finding them first gives the spec's own summary instead of a git message.

**Rationale**: Spec FR-008 and its clarification. A pure function is unit-tested per rule without
repositories; the gathering is integration-tested once per rule.

**Alternatives rejected**: relying on `git branch` / `git worktree add` to fail (case-only
collisions succeed on Linux, and the failure text is localized); checking only the exact target;
checking `<root>` only by its exact path (on Linux a case-only sibling would be ignored and a second
shared folder created); reusing a case-only sibling on Linux (its path would not be exactly the
derived one that FR-024 requires).

## W-07 Creation order and rollback ledger

**Decision**: `GitWorkspaces::create(plan)` runs these steps and records each effect in a
`Ledger` as soon as it happens:

1. availability re-check (W-04) → `base`;
2. collision pre-check (W-06; rule 4 has already refused a sibling that differs from
   `<dirname>-oxherd` only by letter case);
3. if `<root>` is absent: `create_dir(<root>)` → ledger `CreatedRoot`;
4. `git -C <project> branch --no-track oxherd/<name> <base>` → ledger `CreatedBranch`;
5. `git -C <project> worktree add <target> oxherd/<name>` → ledger `CreatedWorktree`.

Any failure stops the sequence and calls `rollback(ledger)`, which undoes in reverse:

- worktree: if the worktree list (W-05) shows a record at `<target>` (canonical-location match),
  `git -C <project> worktree remove --force <record path>`;
- partial folder: if `<target>` exists now and did not exist before step 5, remove it
  (`WorkspaceFs::remove_created_tree`, W-14);
- branch: `git -C <project> branch -D oxherd/<name>` when `CreatedBranch`;
- root: `WorkspaceFs::remove_empty_dir(<root>)` when `CreatedRoot` (fails harmlessly if the
  folder is not empty, which cannot happen after the steps above unless something else wrote
  into it — then it is left, as it is not ours alone).

The `App` then starts the agent (003 steps: host query, `create`, save). A failure there kills the
agent as in 003 and calls the same `rollback` with the complete ledger.

**Rationale**: FR-005, FR-007, FR-009 and the clarification on which failures get which message.
A ledger makes "everything this attempt created, nothing that existed before" a property of the
data, testable step by step with injected faults.

**Alternatives rejected**: `git worktree add -b <branch> <path> <base>` in one step (one command
creates two things; if it fails half-way, which of them exists has to be read back anyway, and the
spec orders branch then worktree); `worktree prune` during rollback (prunes every stale
registration of the repository, not only ours — forbidden by FR-021's "and no other
registration").

## W-08 Counting changed files

**Decision**: `git -C <worktree> --no-optional-locks status --porcelain=v2 -z
--untracked-files=all` and count entries: each `1 …` (ordinary change), `2 …` (rename or copy;
its following NUL field is the original path and is skipped, so a rename counts once by its new
path), `u …` (unmerged) and `? …` (untracked, already expanded to files by
`--untracked-files=all`) is one path; `! …` (ignored) never appears because `--ignored` is not
passed; `#` headers are not requested. Paths are deduplicated (a staged-and-modified file is one
`1 MM` entry anyway).

**Verified**: the spec's fixture (one modified, one staged-and-modified, one deleted, one renamed
with `git mv`, an untracked folder holding 2 files, one ignored file) prints exactly 6 entries:
`1 .D d`, `1 .M m`, `2 R. r2` + `r`, `1 MM s`, `? u/a`, `? u/b`.

**Rationale**: Spec clarification "What counts as one changed file". The same parser decides the
form's uncommitted-changes note (non-zero means "has changes") on the project directory.

**Alternatives rejected**: `git diff --name-only` plus `ls-files --others` (two commands, renames
counted twice); porcelain v1 (`R  new\0old` needs the same skip, v2 is self-describing).

## W-09 Counting unmerged commits

**Decision**: tips = the branch's object id (from the branch listing, when the branch exists) and
the worktree's current commit (`git -C <worktree> rev-parse --verify --quiet HEAD^{commit}`, when
the folder exists). Count = `git -C <project> rev-list --count <tips…> --not
--exclude=oxherd/<name> --branches --remotes`. With no tip (branch gone and folder gone) the count
is 0 without running git.

**Verified**: with `--branches`, `--exclude` patterns match the ref name *without* `refs/heads/`:
`--exclude=refs/heads/oxherd/w --branches` still counted the workspace's own branch (result 0
for a new commit), `--exclude=oxherd/w --branches` excluded it (result 1). A commit protected
only by a tag still counts (tags are not passed). A detached commit made in the worktree is
counted through the worktree tip.

**Rationale**: Spec FR-014(b) and its clarification: other local branches and remote-tracking
branches protect a commit; tags, other detached commits, and the reflog do not. Session names are
`[A-Za-z0-9-]` (003), so the exclude pattern has no glob characters.

**Alternatives rejected**: `git branch --contains` per commit (one call per commit);
`merge-base --is-ancestor` against each branch (one call per branch); counting from the stored
starting commit (wrong when the branch was moved, and the base itself may be unprotected — the
spec counts it, edge case "Base commit contained in no other branch").

## W-10 Removal commands

**Decision**:

| Situation | Command (after `git -C <project>`) |
|---|---|
| clean Delete (both counts 0) and automatic removal | `worktree remove <path>` |
| "delete everything" | `worktree remove --force <path>` |
| folder already gone, registration listed | `worktree remove <path>` |
| branch | `branch -D oxherd/<name>` |

Worktree first, branch second. A locked worktree is not force-removed twice (`-f -f`); its
failure is reported (FR-022, "MUST NOT retry or force beyond the choice the user made").

**Verified**: `worktree remove <path>` succeeds on a worktree whose only extra file is ignored
(the ignored file is removed with it); `worktree remove <path>` on a registered worktree whose
folder was deleted by hand succeeds and drops only that registration; `worktree remove --force`
on a path that is no longer registered fails with `fatal: '<path>' is not a working tree`
(exit 128) — so the gateway runs the stale-registration removal only when the worktree list shows
the record (canonical-location match, W-05), naming the record's path as git listed it.

**Rationale**: Without `--force`, git itself refuses to remove a worktree that gained changes
between the check and the removal — a second safety net for the clean path and the automatic
removal. `-D` is needed because `-d` uses git's own "merged into upstream or HEAD" rule, which
differs from the spec's rule; it runs only after oxherd's own check passed or the user chose
"delete everything".

**Alternatives rejected**: deleting the folder with `remove_dir_all` and pruning (bypasses git's
dirty check and prunes other registrations); `branch -d` (false refusals, see above).

## W-11 Delete: check, ask, end the agent, re-check, save, remove

**Decision**: `X` on an isolated session whose workspace was not removed automatically runs
`inspect(workspace)` at once and opens the matching decision (data-model `DeleteDecision`):

- `Clean` → one confirmation (`y` only);
- `Dirty { changed, unmerged }` → three choices `k` / `d` / cancel;
- `FolderGone { branch_present, unmerged }` → clean confirmation if `unmerged == 0`, else the
  three choices with only the commit count;
- `Unverified { detail }` → `k` (remove session, keep workspace) / cancel.

On a deleting choice (`y`, `d`) or keep (`k`): if the agent is alive, the 003 stop runs with
`StopThen::Delete` and the choice is kept in `App.pending_delete`; when the stop ends (or at once
when the agent is gone), `finish_delete`:

1. for a deleting choice, inspects again; if `changed` or `unmerged` exceed what the user was
   shown (or the check now fails), the decision is reopened with the new result and nothing is
   removed;
2. saves state without the session (on failure: 003 M-S-SAVE-DELETE, nothing removed);
3. removes worktree then branch (W-10) and turns the outcome into a `RemovalReport`; a non-empty
   report becomes a notice (FR-021, FR-022).

The re-check of step 1 runs for every deleting choice, not only when an agent was running.

**Rationale**: Spec FR-014…FR-018, FR-021…FR-023 and the clarification on the order "save, then
remove": a crash between 2 and 3 leaves an untracked leftover, never lost work. Re-checking every
time is stricter than the spec (which requires it after ending a running agent) and costs two
git calls.

**Alternatives rejected**: removing first and saving after (a crash would leave a record pointing
at a deleted workspace whose branch held commits — fine for the data but contrary to the
clarification); keeping the dialog live (the spec says it is not live).

## W-12 Automatic removal of an untouched workspace

**Decision**: `App.unobserved: BTreeSet<SessionId>` holds isolated sessions created in this run
that no successful listing has yet shown alive. In `poll_host`, a listing that shows a session
alive removes it from the set. A session in the set that the listing shows ended is checked with
`inspect` plus the branch tip and worktree tip: untouched means `changed == 0`, branch oid ==
`base`, worktree HEAD == `base`. Untouched → `worktree remove <path>` (no `--force`) then
`branch -D`; on full success the workspace's `removed` flag is set. The Exited status and the flag
go out in the same single write as the poll's other status changes. A failed removal step keeps
`removed = false` (row keeps the branch name) and raises a `Session` notice in the FR-022 form. A
failed query (`Unknown`) leaves the set as it is; the next successful listing decides. The set is
not saved: after a restart no workspace is ever removed automatically.

**Rationale**: FR-012 and its clarification. The first poll comes one poll interval (1 s, 003)
after creation, inside the 2-second bound; tests drive it with the virtual timer and
`ScriptedHost` (constitution II).

**Alternatives rejected**: a time window from `created_at` (wall clock, nondeterministic);
removing at launch for sessions found ended (the manager did not observe their start; keeping is
the conservative choice).

## W-13 Saved state version 4

**Decision**: `CURRENT_VERSION = 4`. Each session gains `"workspace"`: `null` for a
non-isolated session, otherwise `{ "path", "branch", "base", "removed" }`. `isolated` stays and
must equal `workspace != null`. Version 3 files load as valid (their sessions are all
non-isolated, 003 already enforced `isolated: false`) and are not rewritten until the first
change; versions 1 and 2 load as in 003; a version above 4 is "written by a newer build" with
`supported: 4`. Damaged rules: see [contracts/state-store.md](./contracts/state-store.md).

**Rationale**: Spec FR-024 and clarification. Storing `removed` lets the row say
`workspace removed` after a restart and lets Delete skip git for such a session.

**Alternatives rejected**: deriving the path and branch at load instead of storing them (a
renamed project directory would point at the wrong folder silently; storing and validating makes
a moved project "damaged state" that is preserved aside, per the spec); a separate workspaces
array (two places to keep consistent).

## W-14 File-system boundary: `WorkspaceFs`

**Decision**: The gateway touches the file system only through a `WorkspaceFs` trait in
`src/workspace/fs.rs`: `entry_kind(path)` (absent / folder / other), `entries(dir)` (names),
`create_dir(path)` (single level, fails if present), `canonical_location(path)` (read-only, W-05),
`remove_empty_dir(path)` (`fs::remove_dir`),
and `remove_created_tree(path)` (`fs::remove_dir_all`, called only by rollback for a target that
the ledger proves did not exist before the attempt). The architecture test that limits file
deletion to `src/store/` is widened to `src/store/` and `src/workspace/fs.rs` only.

**Rationale**: Constitution IV ("never delete files outside the workspaces it created") stays
mechanically checked: two call sites, both under one file, both justified. Fault injection for
"read-only parent" and "disk full at each step" (SC-003) uses a `FaultyFs` and a faulty git runner
in unit tests, and a `git` shim in integration tests (W-18).

**Alternatives rejected**: letting rollback leave a partial folder (violates FR-007); calling
`git worktree remove --force` on an unregistered partial folder (fails, W-10).

## W-15 Form behavior

**Decision**: `SessionForm` gains `isolation: Isolation` (the availability result plus the
uncommitted flag) and `isolated: bool`. `FormFocus` gains `Isolated`; `Tab`/`Shift+Tab` cycle the
enabled fields Tool → Name → Isolated; `Space` toggles while the switch is focused. The switch
defaults to on when available. The uncommitted check runs once at open, only when available;
`Err` → no note. `shared_warning` becomes "the project has a non-Exited session without a
workspace" and is shown only when the new session would run in the project directory. Lines and
texts: [contracts/main-screen.md](./contracts/main-screen.md).

**Rationale**: FR-001…FR-004, US3 scenarios.

**Alternatives rejected**: refreshing the note on toggle (spec: not refreshed while open).

## W-16 Creation failure dialog and "run in project directory"

**Decision**: A workspace-step failure closes the form into `Mode::CreateFailed(CreateFailure)`
holding the form, the summary's "what failed" clause, and the verbatim detail. `n` reopens the
form with its tool, name, and switch state, focus on the name, and the availability re-run; `p`
runs the 003 creation with `isolated = false` for the same name and tool (its own failures reopen
the form with the 003 inline lines, switch off); every other key cancels. A failure after the
workspace exists rolls back (W-07) and shows the 003 inline lines in the form with
` The isolated workspace was removed again.` appended to the summary line. If the rollback itself
fails, the dialog or inline text uses M-W-ROLLBACK, which lists what remains instead of claiming
that nothing was created.

**Rationale**: FR-009, FR-010 and the clarification on keys. Rollback failure is not covered by
the spec; the plan adds the only honest message (FR-026: say what happened and what remains).

**Alternatives rejected**: showing the dialog for host and save failures too (spec: "run in
project directory" is not offered there).

## W-17 "Never run" rule: allow-list at the gateway

**Decision**: `src/workspace/git.rs` builds argv only from an enum `GitOp` whose variants are the
allowed operations of SC-007 (`TopLevel`, `HeadCommit`, `Branches`, `Worktrees`, `Status`,
`UnmergedCount`, `CreateBranch`, `AddWorktree`, `RemoveWorktree { force }`, `DeleteBranch`). There
is no generic "run any git argv" function. Checks: an architecture test asserts that none of the
string literals `"commit"`, `"merge"`, `"rebase"`, `"push"`, `"pull"`, `"fetch"`, `"stash"`,
`"reset"`, `"prune"`, `"clean"`, `"checkout"`, `"submodule"` appears in `src/workspace/`
production code; a unit test maps every `GitOp` to its exact argv; integration tests run with a
recording `git` shim and assert every recorded subcommand is in the allowed set.

**Rationale**: FR-019, SC-007, US2 scenario 9. Three layers: the type system, a source scan, and
a runtime record.

**Alternatives rejected**: only the runtime record (would not cover untested paths).

## W-18 Test strategy

**Decision**:

- **Unit (`src/workspace/`)**: parsers (porcelain v2, worktree list, branch list, rev-list count),
  `find_collision` per rule, `GitOp` argv, `Ledger` rollback with a `ScriptedGitRunner` (a
  `ProcessRunner` returning scripted outputs per call) and `FaultyFs` — one test per injected
  failure step.
- **Unit (`src/ui/`)**: form, dialogs, keys, rows, Delete decision flow, automatic removal, all
  against `ScriptedWorkspaces` (a `WorkspaceGateway` fake recording calls) with `ScriptedHost`,
  the virtual timer, and `MemorySink`; `TestBackend` snapshots for every new screen state.
- **Integration (`tests/workspaces.rs`, new)**: real git in `TempDir` repositories, a real
  throwaway tmux server per test (`HostGuard`, 003), fake `claude` scripts that record their
  working directory or write a file, and a recording `git` shim (`tests/common/` writes a script
  that appends its argv to a log and `exec`s the real git found on `PATH` before the shim was
  prepended; with `OXHERD_TEST_GIT_FAIL=<subcommand>` it prints a fixed `fatal: … No space left on
  device` line and exits 128 for that subcommand, to inject disk-full per step). Every test
  snapshots branches (`for-each-ref`), worktrees (`worktree list --porcelain`), and the sibling
  folder tree before and after a failure and asserts equality (SC-003).
- **Environment test**: launch the in-process app with `GIT_DIR` (and the other six names) set in
  its launch snapshot to a second repository; assert that repository is byte-for-byte unchanged.
- **Budgets (`tests/budgets.rs`)**: confirm → agent running ≤ 3 s on a 9,000-file repository
  (SC-002); form open with the git checks inside the 100 ms key-feedback budget on a small
  repository.
- No residue: `TempDir` holds the project's *parent* folder so `<project>-oxherd` is inside it
  and removed with it.

**Rationale**: Constitution II (deterministic, injected, private host, temporary repositories)
and the spec's "Verification" assumption.

**Alternatives rejected**: filling a real disk or using a loop device (needs privileges, not
deterministic).

## W-19 Timeouts

**Decision**: Every git command gets a 30-second deadline through `ProcessRunner::run`. A timed-out
command is a failure of its step with the detail `git <subcommand> did not finish within 30
seconds and was stopped.` (no git text exists to show). A timed-out creation step is rolled back
like any other failure.

**Rationale**: A hook (spec: hooks run as git runs them) or a network file system could hang;
the manager must stay usable. 30 s is far above the 3 s creation budget, so it never fires in
normal use.

**Alternatives rejected**: no deadline (one hanging hook freezes the manager); a short deadline
(could kill a legitimate checkout on a slow disk and turn it into a rollback).

## W-20 Row layout

**Decision**: The location column of a session row shows `project dir` (no workspace),
`oxherd/<name>` (workspace present), or `workspace removed`. For the branch and
`workspace removed` texts, narrowing drops the tool column, then the location column, then
truncates the name with `…` (FR-011). Rows of non-isolated sessions keep the 003 order (tool,
then name truncation, `project dir` kept) so 003 snapshots stay valid.

**Rationale**: FR-011 names the branch column specifically; changing 003's `project dir` rows is
not asked for.

**Alternatives rejected**: one order for all rows (breaks shipped 003 behavior without a
requirement).

## W-21 No new dependencies

**Decision**: No new crate. git is a runtime dependency already named by the constitution and
present in the container base image. `std::os::unix::fs::MetadataExt` (device and inode
comparison) is available on Linux and macOS without a `cfg(target_os)`.

**Rationale**: Constitution VI and VII; the architecture test `dependencies_are_exactly_the_planned_set`
stays unchanged.

**Alternatives rejected**: `git2` (C library, build dependencies, second implementation of
behaviors the user's git defines — hooks, config, `safe.directory`); `gix` (large, and its
worktree support differs from git's CLI).
