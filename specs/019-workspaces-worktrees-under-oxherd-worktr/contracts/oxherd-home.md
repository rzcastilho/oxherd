# Contract: The `~/.oxherd` Folder, Launch, Copy of Old State, Errors, and Diagnostics

This contract supersedes 001 `contracts/state-store.md` "Location" and the state-folder messages of
001 `contracts/cli.md`, and it extends 015 `contracts/diagnostics-view.md` §2 (files).

## 1. Layout

```text
$HOME/.oxherd/                 0700 (created at launch, or group/other bits removed)
├── state/                     0700 (same rule)
│   ├── state.json             0600 (atomic write)
│   ├── state.json.tmp         0600 (only during a write)
│   ├── oxherd.lock            0600 (instance guard)
│   ├── activity.log           0600 (once written)
│   └── state.json.damaged-*   preserved damaged copies
└── worktrees/                 default mode, created by the first isolated creation
    └── <dirname>-<hash>/      default mode, created by the first creation in that project
        └── <session name>/    the git worktree
```

- `$HOME` is the `HOME` text as given. It must be non-empty and absolute. It is not canonicalized.
- The location is the same on Linux and macOS. `XDG_STATE_HOME` does not affect it. No other
  variable is read for it.
- Resolution happens in `src/platform.rs::oxherd_home`. `StateLocation::new(root)` joins `state`,
  `worktrees`, and the file names.

## 2. Launch order (FR-016)

1. Probe the session host (unchanged).
2. Resolve `$HOME/.oxherd`. A failure is `StateDirUndetermined`, and nothing is created.
3. Prepare `$HOME/.oxherd`, then `$HOME/.oxherd/state`. A failure is `StateDirUnusable` naming
   the folder that failed.
4. Acquire the guard `$HOME/.oxherd/state/oxherd.lock`. If it is held, the launch is
   `AlreadyRunning`, and nothing is copied.
5. Require an interactive terminal (unchanged).
6. Copy old state if needed (§3).
7. Load or create (unchanged classification, with the load check of
   [state-store.md](./state-store.md)).

## 3. One-time copy of old state

**Old location** (`legacy_state_dir`), with exactly the old rules:

| OS | Old folder |
|----|------------|
| Linux | `$XDG_STATE_HOME/oxherd` if `XDG_STATE_HOME` is set, non-empty, and absolute; else `$HOME/.local/state/oxherd` |
| macOS | `$HOME/Library/Application Support/oxherd` |

**Rule**:

| New `state.json` | Old `state.json` | Action |
|------------------|------------------|--------|
| exists (any kind of entry) | any | nothing; the old folder is not read |
| absent | absent, or not a regular file | nothing; the normal "Missing" path writes the default state |
| absent | a regular file | read its bytes, `write_atomic(new state dir, "state.json", bytes)`, then load |

- The bytes are copied as they are. They are not parsed before the load. A damaged copy then goes
  through the damaged-state path, and a newer version through the "newer version" stop.
- Old files are opened read-only. They are never renamed, rewritten, or deleted. The old
  `activity.log`, `oxherd.lock`, and `state.json.damaged-*` are never read or copied.
- On failure, a leftover `state.json.tmp` in the new folder is removed (best effort). No
  `state.json` is left in the new folder. The error of §4 is reported.
- After a successful copy, or whenever the new `state.json` exists, no later launch reads the old
  folder.

## 4. Launch error messages (three-part form of 001)

```text
error: cannot determine the oxherd folder ~/.oxherd
unchanged: nothing was created or changed
next: set HOME to your home directory (an absolute path), then run oxherd again
detail: HOME is not set | HOME is empty | HOME is not an absolute path: <value>
```

```text
error: cannot use the oxherd folder <$HOME/.oxherd or $HOME/.oxherd/state>
unchanged: nothing else was created or changed
next: check that the directory can be created and written by your user, then run oxherd again
detail: <OS error>
```

```text
error: cannot copy the saved state from <old state.json> to <$HOME/.oxherd/state>
unchanged: <old state.json> was not changed and no saved state was written to <$HOME/.oxherd/state>
next: check that <$HOME/.oxherd/state> can be written and has free space, then run oxherd again
detail: <OS error>
```

Each of these exits with status 1. No message contains `XDG_STATE_HOME`.

## 5. Diagnostics view, file lines (FR-019)

Exactly three lines, in this order, under the existing files heading:

```text
  saved state: $HOME/.oxherd/state/state.json
  activity log: $HOME/.oxherd/state/activity.log
  worktrees: $HOME/.oxherd/worktrees
```

They are built from `StateLocation` (`state_file`, `log_path(dir)`, `worktrees`). Nothing is
opened, created, or checked, and the `worktrees` line is shown even when the folder does not
exist.
