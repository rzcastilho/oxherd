# Contract: On-disk state store

Covers: FR-012, FR-013, FR-014, FR-015, FR-015a, FR-015b, FR-016, US3, US4, SC-004, SC-005, SC-006.

The format is internal (FR-015b): it is a contract between oxherd versions and its tests, not
with users.

## Location

> **Superseded by 019 (2026-12-17)**: the old location is replaced. The directory is
> `$HOME/.oxherd/state` on Linux and macOS; `XDG_STATE_HOME` is no longer honored and `~/.oxherd`
> (created `0700`) holds the worktrees folder too. See
> [019 data-model](../../019-workspaces-worktrees-under-oxherd-worktr/data-model.md). The rest of this
> contract (contents, modes, format) is unchanged. The old table ("Before 019") is kept as history.

| Platform | Directory (current, since 019) |
|---|---|
| Linux, macOS | `$HOME/.oxherd/state` |

Before 019:

| Platform | Directory |
|---|---|
| Linux | `$XDG_STATE_HOME/oxherd` when `XDG_STATE_HOME` is set, non-empty, and absolute; otherwise `$HOME/.local/state/oxherd` |
| macOS | `$HOME/Library/Application Support/oxherd` |

`HOME` unset, empty, or relative → launch fails at step 2 (see [cli.md](./cli.md)). Resolution
lives only in `src/platform.rs`.

## Directory contents

| Name | Written by oxherd | Mode | Purpose |
|---|---|---|---|
| (directory itself) | created if missing | `0700` when created; existing: group/other bits cleared | Holds everything below |
| `oxherd.lock` | created if missing, never written to, never deleted | `0600` when created | Instance guard |
| `state.json` | first launch; after a damaged copy is preserved | `0600` | Saved state |
| `state.json.tmp` | transiently during a write | `0600` | Atomic-write temp; ignored on load; removed and recreated by the next write |
| `state.json.damaged-YYYYMMDDTHHMMSSZ` | renamed from a damaged `state.json` | as before the rename | Preserved damaged copy |
| `state.json.damaged-YYYYMMDDTHHMMSSZ-N` | same, when the name above exists (`N` = 2, 3, …) | as before | Preserved damaged copy |

Parent directories created on the way (for example `~/.local/state`) get default permissions.
Later slices add the log and settings files in the same directory.

## `state.json` format (version 1)

UTF-8 JSON object, pretty-printed, trailing newline:

```json
{
  "version": 1
}
```

| Field | Type | Required | Rule |
|---|---|---|---|
| `version` | unsigned integer | yes | `1` in this slice. `0`, missing, or non-integer → damaged. `> 1` → newer |
| any other field | any | no | Ignored by this build when `version == 1` |

No credentials, prompts, agent output, or tokens are ever stored (FR-016).

## Load classification

Applied at launch step 5, only to `state.json`:

| Input | Outcome |
|---|---|
| file absent | `Missing` → write default |
| read error other than not-found (e.g. permission denied, is a directory) | `Damaged` |
| zero bytes | `Damaged` |
| not valid JSON, or JSON but not an object | `Damaged` |
| object without valid `version` | `Damaged` |
| `version == 1` and body deserializes | `Valid` → no write |
| `version > 1` | `Newer` → file untouched, exit 1 |

## Damaged handling

1. Compute `ts` from the injected clock in UTC as `YYYYMMDDTHHMMSSZ`.
2. Pick the first free name among `state.json.damaged-<ts>`, `…-<ts>-2`, `…-<ts>-3`, ….
3. `rename(state.json, <free name>)`. An existing damaged copy is never overwritten.
4. Write default state atomically.
5. Queue the `DamagedState` notice with the absolute path of the preserved copy and the
   verbatim reason.

If step 3 or 4 fails, launch fails with `StateUnusable` (exit 1).

## Atomic write protocol

```text
remove state.json.tmp if present
create state.json.tmp (O_CREAT|O_EXCL, mode 0600)   -> TempCreated
write all bytes                                      -> TempWritten
fsync(state.json.tmp)                                -> TempFlushed
rename(state.json.tmp, state.json)                   -> Renamed
fsync(directory)                                     -> DirFlushed
```

- Directory fsync errors of kind `Unsupported` / `InvalidInput` are ignored (file systems that do
  not support it); all other errors fail the write.
- Guarantee (SC-005): if the process stops after any step, the next load of `state.json` returns a
  valid state: the previous one if it stopped before `Renamed`, the new one from `Renamed` on.
- Test hook: `write_atomic(..., hook)` calls `hook(step)` after each step. A hook error stops the
  write immediately with no cleanup, which reproduces a crash at that step.

## Instance guard

- `oxherd.lock` opened read+write, create, no truncate, mode `0600`.
- `File::try_lock()` (exclusive, non-blocking, `flock`).
  - success → hold the handle until the process ends
  - `WouldBlock` → `AlreadyRunning`
  - any other error, or open failure → `GuardFailed`
- The lock file's presence means nothing; only a held lock means "running". The OS releases the
  lock on any process end.
- Scope: one guard per state directory, so each user (each `HOME` / `XDG_STATE_HOME`) has one.

## Untouched guarantees

| Situation | Guarantee | Test |
|---|---|---|
| Step 1 fails | Directory listing and every file's bytes identical before and after; directory not created if absent | binary test, SC-004 |
| Step 3 fails | `state.json` not read or written | binary test |
| Step 4 fails | `state.json` not read or written (dir and lock may exist) | binary test |
| `Newer` | `state.json` bytes and name unchanged; no damaged copy | in-process test |
