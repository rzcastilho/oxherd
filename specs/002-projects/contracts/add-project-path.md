# Contract: Add project path interpretation and repository detection

Covers: FR-002, FR-003, FR-004, FR-007, FR-008, FR-011, FR-022, FR-023, US1, edge cases on paths.

Function: `interpret_path(text: &str, ctx: &PathContext, dirs: &dyn DirProbe) -> Result<ValidPath, PathError>`
(research P-05, P-06, P-08). Pure apart from read-only `DirProbe` calls. Never panics on any input,
including very long text, control characters, and non-UTF-8 results.

## Steps (in order; the first failure wins)

| # | Step | Failure → `PathError` |
|---|---|---|
| 1 | `trimmed = text.trim()` (Unicode whitespace; removes a pasted trailing newline) | — |
| 2 | `trimmed` is empty | `Empty` |
| 3 | `trimmed` contains a `char::is_control()` character (Unicode Cc) | `ControlCharacters` |
| 4 | `trimmed == "~"` → `home`; `trimmed` starts with `~/` → `home.join(rest)`; `home` is `None` | `HomeUnavailable` |
| 5 | Result is relative → `launch_dir.join(result)`; `launch_dir` is `None` | `LaunchDirUnavailable` |
| 6 | `canonical = dirs.canonicalize(attempted)` fails | `Unresolvable { attempted, os }` |
| 7a | `dirs.metadata_is_dir(canonical)` is `false` (or fails) | `NotADirectory` (or `Unlistable` with the OS message on error) |
| 7b | `dirs.list(canonical)` fails | `Unlistable { canonical, os }` |
| 8 | `canonical.to_str()` is `None` | `NotUtf8 { lossy }` |
| 9 | `repository = dirs.git_entry(canonical)` (error → `false`) | never fails |

Not expanded or stripped: `~user`, `$HOME`, `${X}`, globs (`*`, `?`, `[`), quotes. They are part
of the path and usually fail at step 6.

`os` is `io::Error::to_string()`, verbatim (for example `No such file or directory (os error 2)`).

## After a valid path

| Condition | Result |
|---|---|
| `canonical.to_lowercase()` equals the `PathKey` of project `j` | Duplicate: input closes, selection → `j`, list scrolls to it, fold state unchanged, notice M-DUP, **no write** |
| otherwise | `with_added` → save → on commit: input closes, new unfolded project at the bottom, selected, scrolled into view |

A directory that disappears between step 7 and the save is still added (the add stores what was
validated). The resilience slice handles directories that later disappear.

## Repository detection (`git_entry`)

| `dir/.git` | Result |
|---|---|
| directory | `true` |
| regular file (linked worktree, submodule checkout) | `true` |
| symlink to a directory or file | `true` |
| absent | `false` |
| anything else (fifo, dangling symlink), or a metadata error | `false` at add; at launch re-check the stored flag is kept |

A subdirectory of a repository has no `.git` entry of its own and is `false` ("no isolation").
Detection runs no process and writes nothing.

## Display name on add

`Path::file_name(canonical)` as text; `/` for the filesystem root. Duplicate display names are
allowed (two different `…/api` directories both default to `api`).

## Error texts

Shown inline above the input line, first line = summary, following lines = OS message verbatim
(one line per line). Each states what failed, what was left unchanged, and the next action
(FR-021). `<…>` placeholders use `Path::display()`.

| `PathError` | Summary line | Detail |
|---|---|---|
| `Empty` | `No path entered. No project was added. Type a directory path and press Enter, or press Esc to cancel.` | — |
| `ControlCharacters` | `The path contains control characters. No project was added. Remove them and press Enter, or press Esc to cancel.` | — |
| `HomeUnavailable` | `~ cannot be expanded: HOME is not set to an absolute path. No project was added. Type the full path, or press Esc to cancel.` | — |
| `LaunchDirUnavailable` | `<entered> is a relative path, but the directory oxherd was started from is unavailable. No project was added. Type an absolute path, or press Esc to cancel.` | — |
| `Unresolvable` | `Cannot open <attempted>. No project was added. Check the path and press Enter, or press Esc to cancel.` | `<os>` |
| `NotADirectory` | `<canonical> is not a directory. No project was added. Enter a directory path, or press Esc to cancel.` | — |
| `Unlistable` | `Cannot list the contents of <canonical>. No project was added. Fix its permissions and press Enter, or press Esc to cancel.` | `<os>` |
| `NotUtf8` | `The path cannot be stored: <lossy> is not valid UTF-8. No project was added. Rename the directory or choose another, or press Esc to cancel.` | — |

## Test obligations

| Case | Where | Note |
|---|---|---|
| Each step's failure and text | `src/projects/path.rs` unit tests with a scripted `DirProbe` | permission-denied text verified on every runner (P-06) |
| `~`, `~/x`, `~other`, `$HOME/x`, quoted, relative, `.`/`..`, trailing `/`, symlink, case variant | unit + `tests/projects.rs` (real temp dirs) | duplicates select the existing group |
| Mode `000` directory | `tests/projects.rs` | as root: asserts it is accepted (root bypass) |
| Non-UTF-8 directory name | `tests/projects.rs` | skipped when the file system refuses the name (macOS APFS) |
| `/` | unit (fake) + `tests/projects.rs` | name `/` |
| 1 MiB of text, embedded NUL, lone surrogate-free but odd Unicode | unit | no panic; inline error |
| `git init` repo, `git worktree add` worktree, subdirectory of a repo, plain dir | `tests/projects.rs` | `true`, `true`, `false`, `false` |
