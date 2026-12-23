# Data Model: Complete Directory Paths In The Add Project Input

**Feature**: `specs/027-complete-directory-paths-in-the` | **Date**: 2026-12-23 | **Plan**: [plan.md](./plan.md)

Nothing in this feature is saved. The state format stays as it is (no version bump, no migration).
Every type below lives in memory only, for the life of one Add project input.

## 1. Probe types (`src/projects/probe.rs`)

### `RawEntry`
| Field | Type | Meaning |
|---|---|---|
| `name` | `OsString` | The entry name as the OS returned it, not decoded. |
| `is_dir` | `bool` | Whether the entry is a directory after following links. A broken link, a vanished entry, a file, or a link to a file is `false`. |

### `DirListing`
| Field | Type | Meaning |
|---|---|---|
| `entries` | `Vec<RawEntry>` | At most `limit` raw items read, in OS order (files included). |
| `more` | `bool` | `true` when the directory has at least one item past `limit`. |

Validation: `entries.len() ≤ limit`. Items the iterator returned as errors count toward `limit` and
are not in `entries`. Derives `Debug, Clone, Default, PartialEq, Eq`.

## 2. Reader types (`src/projects/reader.rs`)

### `ReadRequest`
| Field | Type | Meaning |
|---|---|---|
| `id` | `u64` | Unique per read, from a counter on `App` (`completion_seq`). |
| `dir` | `PathBuf` | The resolved absolute directory to list (C-8). |
| `limit` | `usize` | `READ_LIMIT = 5_000`. |

### `ReadAnswer`
| Field | Type | Meaning |
|---|---|---|
| `canonical` | `Option<PathBuf>` | `dir` canonicalized once through the probe; `None` when that failed (no candidate is marked). |
| `listing` | `DirListing` | What `read_entries` returned. |

### `ReadOutcome`
| Field | Type | Meaning |
|---|---|---|
| `id` | `u64` | The `id` of the request it answers. |
| `result` | `Result<ReadAnswer, String>` | `Err` holds the OS error text of `read_entries`, verbatim. |

### `DirReader` (trait) state
- `start(request)`: only called when `busy()` is `false`.
- `busy()`: `true` from `start` until the outcome has been taken by `poll`, or the thread ended.
  It stays `true` after the app's deadline while the read is still blocked (C-12).
- `poll()`: returns the outcome once, then `busy()` is `false`.

## 3. Pure completion types (`src/projects/complete.rs`)

### `TabPlan`
- `Append` — the text gets `/` with no read (text is `~` after leading-space trim, or segment is `..`).
- `Refuse(PathError)` — control characters, or the directory part cannot be resolved; the lines
  are `PathError::lines` (same as Enter).
- `Read { dir: PathBuf, dir_part: String, segment: String }` — list `dir`; `dir_part` is written
  back unchanged.

### `Candidate`
| Field | Type | Meaning |
|---|---|---|
| `name` | `String` | Valid UTF-8, no control character; written into the text as is. |
| `added` | `bool` | `PathKey::of(canonical/name)` is a registered project key (case-insensitive, C-9). |

Ordering: ascending `String` order of `name` (code-point order, case-sensitive; C-4).

### `TabResult`
- `NoMatch` — the text is unchanged; message per C-11 (two forms: empty / non-empty segment).
- `Single(String)` — text becomes `dir_part + name + "/"`; no list.
- `Several { prefix: String, candidates: Vec<Candidate> }` — text becomes `dir_part + prefix`;
  list shown, nothing selected.

## 4. UI state (`src/ui/mod.rs`)

### `Prompt` (existing, extended)
`{ kind: PromptKind, input: TextInput, errors: Vec<String>, completion: Completion }`.
`completion` is always `Idle` for `PromptKind::Rename`. `errors` keeps its role: the inline lines
above the input row; completion messages are written there too (C-11).

### `Completion`
- `Idle` — no list, no read waited on.
- `Pending { id: u64, dir: PathBuf, dir_part: String, segment: String, deadline: Duration }` —
  a read was started; `errors` reads `Reading <dir>…`.
- `Listing(CompletionList)` — candidates are shown.

### `CompletionList`
| Field | Type | Meaning |
|---|---|---|
| `dir_part` | `String` | The directory part of the text at the first Tab. |
| `candidates` | `Vec<Candidate>` | Non-empty, ≥ 2 entries, sorted. |
| `selected` | `Option<usize>` | `None` right after the list is built; then the index of the candidate written in the text. |
| `partial` | `bool` | The listing hit `READ_LIMIT` (`DirListing.more`). |

### `App` additions
| Field | Type | Meaning |
|---|---|---|
| `completion_seq` | `u64` | Next read `id`. |
| `timed_out_dir` | `Option<PathBuf>` | The directory of the last read that passed its deadline; used to repeat the timeout message while `reader.busy()` (C-12). Cleared when a read completes. |
| `drawn_candidates` | `Option<DrawnCandidates>` | Rows of the drawn candidate lines from the last frame, for mouse hits (C-16). Refilled every frame. |

`App` derives `Clone, PartialEq, Eq, Default`; every new field is a plain value.

### `Services` addition
`reader: Box<dyn DirReader>` — injected; production `ThreadDirReader`, tests `HeldReader`.

## 5. State transitions of `Completion`

```text
Idle --Tab, plan=Append------------------------------> Idle      (text += "/", cursor at end)
Idle --Tab, plan=Refuse(e)---------------------------> Idle      (errors = e.lines())
Idle --Tab, reader.busy() && timed_out_dir=Some(d)---> Idle      (errors = timeout message for d)
Idle --Tab, plan=Read--------------------------------> Pending   (reader.start, errors = "Reading <dir>…", poll once)
Pending --outcome id matches, before deadline:
           Err(os)  ----------------------------------> Idle      (read-failed message)
           NoMatch  ----------------------------------> Idle      (no-match message)
           Single   ----------------------------------> Idle      (text completed, errors cleared or partial message)
           Several  ----------------------------------> Listing   (text = dir_part+prefix, errors cleared or partial message)
Pending --tick, now >= deadline----------------------> Idle      (timeout message, timed_out_dir = dir)
Pending --Tab----------------------------------------> Pending   (nothing)
Listing --Tab/Down / Shift+Tab/Up / candidate click--> Listing   (selected moves, wraps; text = dir_part+name+"/")
any     --char, Backspace, paste, Left, Right--------> Idle      (edit applied; pending id forgotten)
any     --Enter / Esc--------------------------------> (input closes or Enter error shown; completion Idle)
```

A late outcome (id ≠ pending id, or arriving after Idle) is taken from the reader by `poll` and
dropped; it changes neither the text nor the messages.
