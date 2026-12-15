# Contract: Launch After a Machine Restart

**Feature**: 009 | **Extends**: `specs/008-state-recovery-and-unassigned/contracts/recovery.md` (launch sequence)

A restart is not detected and has no message (FR-017, FR-019). This contract pins what the
existing launch reconciliation already does when the private session host has nothing running.
After a reboot the host is either absent ("no server") or present and empty. Both cases must
behave the same.

## §1 Input state

The saved state lists records with any status. Their workspaces and branches exist on disk. The
private tmux socket (`-L oxherd`, or the test's throwaway socket) has no server, or has a server
with no sessions.

## §2 Launch result

| Saved record | Shown after launch | `status_since` after launch |
|---|---|---|
| Starting, Working, Waiting, or Idle; host does not list it | Exited | launch wall second (`launched_at`) |
| Exited | Exited | unchanged (saved value, `None` stays `None`) |
| any status; host lists it Alive (a host restored by the user) | live, as at any launch | unchanged until a status decision |

For every record:

- project, name, branch, tool, and workspace path are unchanged;
- the record is not dropped;
- no preview is shown for an Exited row;
- the key summary is the existing Exited summary, which offers Delete only.

Side effects:

- At most one atomic save, and only when at least one record changed to Exited.
- No bell is rung.
- No notice is shown. The host-lost message is **not** shown, because nothing was live at a
  previous check of this run.
- No file, directory, worktree, or branch is created, moved, changed, or removed. A
  `snapshot_dir` taken before and after the launch is equal, except for the state file itself.
- A record whose workspace folder was removed by hand still launches as Exited. The launch does
  not fail.

A second launch with no action in between shows the same rows. It makes no save, because nothing
changed.

## §3 After launch

- **Stop** on an Exited row shows the existing notice `"<name>" has exited; only Delete (X) is
  available.` Nothing else happens.
- **Delete** on an Exited row runs the existing flow (004/008):
  - **keep workspace**: the record is removed, and the folder and branch stay;
  - **remove workspace**: the existing uncommitted-work and unmerged-commit warnings show, and the
    workspace is removed only after confirmation.
- **New session** in the same project: the next free name and branch, skipping names held by kept
  workspaces (existing collision rules).
- No action starts a session in an Exited session's workspace. There is no revive, restart, or
  fork.
