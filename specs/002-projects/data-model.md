# Data Model: Register and Organize Projects (002)

Phase 1 output for [plan.md](./plan.md). Entities come from the spec's Key Entities section and
DM-1 of the macro-spec. Type names are the intended Rust names. The on-disk format is fixed in
[contracts/state-store.md](./contracts/state-store.md); screen texts in
[contracts/main-screen.md](./contracts/main-screen.md). Entities of the walking skeleton
([../001-walking-skeleton/data-model.md](../001-walking-skeleton/data-model.md)) not listed here are
unchanged.

## ProjectId

`ProjectId(u64)`, `Copy`, `Eq`, `Hash`, `Ord`. Allocated from `ProjectList::next_id`; never 0,
never reused (research P-02).

## Project

| Field | Type | Rules |
|---|---|---|
| `id` | `ProjectId` | Unique; `1 ≤ id < next_id` |
| `name` | `String` | Display name. Trimmed, non-empty, no Unicode Cc character, ≤ 255 Unicode scalar values. Not unique |
| `path` | `String` | Canonical absolute path as returned by the OS at first registration, valid UTF-8. Unique by `PathKey` |
| `repository` | `bool` | `dir/.git` is a directory or file (P-08). Set on add; re-checked at launch |
| `folded` | `bool` | `false` on add; toggled by Fold; persisted |

Derived, not stored:

| Name | Derivation |
|---|---|
| position | Index in `ProjectList::projects` (order of addition, P-03) |
| `PathKey` | `path.to_lowercase()` (P-07) |
| available | Whether the directory exists now. Not computed in this slice (used by the resilience slice) |
| removable | `SessionCounts::counts(id).total() == 0` |

## ProjectList

| Field | Type | Rules |
|---|---|---|
| `projects` | `Vec<Project>` | Order of addition, oldest first. Unique `id`, unique `PathKey` |
| `next_id` | `u64` | `≥ 1`; greater than every `id` |

Operations (pure: each returns a new `ProjectList` or an error, never mutates in place; the App
applies the result only after the sink commits, see "Change protocol"):

| Operation | Precondition | Result |
|---|---|---|
| `find_by_key(key)` | — | Index of the project whose `PathKey` equals `key` |
| `with_added(valid_path, repository)` | No project has the same `PathKey` (else `Duplicate { index }`) | New project appended: `id = next_id`, `name = default_name(path)`, `folded = false`; `next_id + 1` |
| `with_renamed(id, name)` | `name` already validated | Same list, that project's name replaced |
| `with_toggled_fold(id)` | — | That project's `folded` negated |
| `without(id)` | Caller checked zero sessions | Project removed; others keep their relative order; `next_id` unchanged |
| `with_rechecked_flags(probe)` | — | `(list, changed: bool)`: each inspectable project directory's `repository` recomputed |

`default_name(path)`: final component of the canonical path, or `/` for the root.

## StatusCounts and SessionCounts

```text
StatusCounts { starting: u32, working: u32, waiting: u32, idle: u32, exited: u32 }
  total() -> u64              // sum, no overflow
trait SessionCounts { fn counts(&self, project: ProjectId) -> StatusCounts; }
NoSessions                    // production in this slice: all zero for every project
```

Never stored (FR-006). Read when drawing headers, when Remove is pressed, and again when `y`
confirms (P-10). Contract: [contracts/session-count-provider.md](./contracts/session-count-provider.md).

## SavedState (extended)

| Field | Type | Rules |
|---|---|---|
| `version` | `u32` | `2` when written by this build. `1` accepted on load (P-01) |
| `next_project_id` | `u64` | Mirrors `ProjectList::next_id` |
| `projects` | `Vec<StoredProject>` | Mirrors `ProjectList::projects`, same order |

`StoredProject` = `{ id: u64, name: String, path: String, repository: bool, folded: bool }`.
Conversion `SavedState ⇄ ProjectList` is lossless. Load validation rules: P-04.

### LoadOutcome (changed)

| Input | Outcome |
|---|---|
| `version == 1` | `Valid` with zero projects, `next_project_id = 1`; other fields ignored; file not rewritten |
| `version == 2` and body deserializes and validates | `Valid` |
| `version == 2` and body fails to deserialize or validate | `Damaged { error }` (error names the entry) |
| `version > 2` | `Newer` |
| All other 001 rows | unchanged |

## PathContext

| Field | Type | Source |
|---|---|---|
| `home` | `Option<PathBuf>` | `LaunchEnv::home` when non-empty and absolute |
| `launch_dir` | `Option<PathBuf>` | `LaunchEnv::launch_dir` (`current_dir()` in `main`, P-19) |

## DirProbe

```text
trait DirProbe {
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn metadata_is_dir(&self, path: &Path) -> io::Result<bool>;
    fn list(&self, path: &Path) -> io::Result<()>;          // open + read first entry
    fn git_entry(&self, dir: &Path) -> io::Result<bool>;    // dir/.git is a dir or file
}
StdDirProbe   // production, std::fs only, read-only
```

## Path interpretation result

```text
ValidPath { canonical: String, repository: bool }
PathError =
  | Empty
  | ControlCharacters
  | HomeUnavailable
  | LaunchDirUnavailable { entered: String }
  | Unresolvable { attempted: PathBuf, os: String }
  | NotADirectory { canonical: PathBuf }
  | Unlistable { canonical: PathBuf, os: String }
  | NotUtf8 { lossy: String }
```

Order of checks and exact texts: [contracts/add-project-path.md](./contracts/add-project-path.md).

## Display-name result

```text
NameError = Empty | ControlCharacters | TooLong { length: usize }
```

## StateSink and SaveError

```text
trait StateSink { fn save(&mut self, state: &SavedState) -> Result<(), SaveError>; }
SaveError { committed: bool, source: io::Error }
FileSink { location: StateLocation, hook: Box<dyn FnMut(WriteStep) -> io::Result<()>> }
```

`committed` is true when the hook saw `WriteStep::Renamed` before the failure (P-11).

## App (extended)

| Field | Type | Notes |
|---|---|---|
| `notices` | `Vec<Notice>` | 001, with new kinds below |
| `bindings` | `KeyBindings` | 001, with new actions |
| `should_quit` | `bool` | 001 |
| `projects` | `ProjectList` | Loaded at launch |
| `selected` | `Option<usize>` | `Some(0)` at launch when non-empty; `None` when empty. Not persisted |
| `offset` | `usize` | First visible list row (P-13) |
| `mode` | `Mode` | See state machine |

`Services { sink, counts, dirs, paths, location }` holds the injected collaborators (P-12).

### Mode state machine

```text
                 a                         Enter + valid + saved (or duplicate)
  Browse ───────────────▶ Input(AddPath) ─────────────────────────────────────▶ Browse
    │  ▲                     │  ▲   │ Esc ──────────────────────────────────────▶ Browse
    │  │                     │  └───┘ Enter + invalid, or save not committed (error shown)
    │  │  r (has selection)
    ├──┼─────────────────▶ Input(Rename(id)) ── Enter + valid + (saved or unchanged) ─▶ Browse
    │  │                      Esc ─▶ Browse;  Enter + invalid / not committed ─▶ stays
    │  │  X, zero sessions
    ├──┼─────────────────▶ ConfirmRemove(id) ── y, still zero sessions ─▶ save ─▶ Browse
    │  │                      any other key ─▶ Browse (nothing changed)
    │  │  X, ≥ 1 session: refusal notice, stays in Browse
    │  └── f / ↑ ↓ k j: stays in Browse
    └── q / Ctrl+C: quit.   Ctrl+C quits from every mode, writing nothing.
```

### Notice kinds (extended)

| Kind | Dismiss | Raised by |
|---|---|---|
| `DamagedState` | next non-Quit key | 001 |
| `StateWrite` | next non-Quit key | fold/remove save failure; unconfirmed save; launch re-check save failure |
| `Project` | next non-Quit key | duplicate add; refused removal |
| `MissingTools` | never | 001 |

Display order: `DamagedState`, `StateWrite`, `Project`, `MissingTools`. A key press first
dismisses the dismissible notices, then performs its action (which may raise a new notice).

## Selection rules

| Event | Selection after |
|---|---|
| Launch, ≥ 1 project | 0 |
| Launch / last removal, 0 projects | `None` |
| Add (new) | index of the new (last) project |
| Add (duplicate) | index of the existing project |
| Rename, Fold, refused Remove, cancelled Remove | unchanged |
| Remove at index `i` | `i` if a project now exists there, else `i - 1` |
| `↓`/`j` at last, `↑`/`k` at first | unchanged (no wrap) |
