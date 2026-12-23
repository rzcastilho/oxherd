# Contract: Completion rules (pure, `src/projects/complete.rs`)

Every rule here is a pure function, table-tested without a file system. Types: [data-model.md](../data-model.md) §3.

## 1. Parsing the text (C-7, C-8)

1. Tab acts on the whole text, wherever the cursor is.
2. Any `char::is_control` in the text → `Refuse(PathError::ControlCharacters)`.
3. `text.trim_start() == "~"` → `Append` (text gets `/`, no read).
4. Split at the last `/`: `dir_part` = up to and including it (empty when no `/`); `segment` = the
   rest. Trailing spaces stay in `segment`.
5. `segment == ".."` → `Append`.
6. Resolve `dir_part` with `expand_path` (shared with `interpret_path`):
   - leading spaces ignored;
   - empty → `ctx.launch_dir`, else `LaunchDirUnavailable { entered }`;
   - `~/…` → `ctx.home` joined, else `HomeUnavailable`;
   - absolute → as is; relative → `ctx.launch_dir` joined, else `LaunchDirUnavailable`.
   - `~user/` is relative (`<launch>/~user`).
   On error → `Refuse(error)`; the lines shown are `error.lines()` (same as Enter).
7. Otherwise → `Read { dir, dir_part, segment }`.

| Text | `ctx` (home `/home/dev`, launch `/work`) | Plan |
|---|---|---|
| `~/co` | | `Read { dir: /home/dev, dir_part: "~/", segment: "co" }` |
| `~` / `  ~` | | `Append` → `~/` / `  ~/` |
| `..` | | `Append` → `../`, zero probe calls |
| `../` | | `Read { dir: /work/.., segment: "" }` |
| `src/` | | `Read { dir: /work/src, segment: "" }` |
| `` (empty) | | `Read { dir: /work, segment: "" }` |
| `~bob/` | | `Read { dir: /work/~bob, segment: "" }` |
| `~/a` | home `None` | `Refuse(HomeUnavailable)` |
| `co` | launch `None` | `Refuse(LaunchDirUnavailable)` |
| `a\u{7}b` | | `Refuse(ControlCharacters)` |

## 2. Filtering and order (C-4, C-10, FR-002, FR-004, FR-005, FR-013)

An entry is a candidate when all hold:
- `is_dir` is `true`;
- `name.to_str()` is `Some` (valid UTF-8);
- no `char::is_control` in the name;
- the name does not start with `.`, unless `segment` starts with `.`;
- `name.starts_with(segment)` (case-sensitive, on every platform).

Order: ascending `String` order (`B` < `a` < `b`). Names with spaces are kept and never escaped.

## 3. Outcome (FR-001)

| Candidates | Result | New text |
|---|---|---|
| 0 | `NoMatch` | unchanged |
| 1 | `Single(name)` | `dir_part + name + "/"` |
| ≥ 2 | `Several { prefix, candidates }` | `dir_part + prefix` (prefix may equal `segment`) |

`common_prefix` is computed on `char`s: `héa`, `héb` → `hé`. The cursor goes to the end of the
text after every completion (C-7).

## 4. Marker (C-9, FR-014)

`added = registered.contains(&PathKey::of(canonical.join(name)))`, where `registered` is the
`PathKey` set of the current project list and `canonical` is `ReadAnswer.canonical`. Links among
candidates are not resolved. `canonical == None` → no candidate is marked. Example: registered
`/home/dev/Code`, canonical `/home/dev`, candidate `code` → `added`.

## 5. Messages (C-11, exact text)

`<dir>` is `dir.display()` (the resolved absolute directory).

| Situation | Lines |
|---|---|
| No match, segment not empty | `No directory in <dir> starts with "<segment>". The text was not changed.` |
| No match, segment empty | `No directories in <dir>. The text was not changed.` |
| Read failed | `Cannot read <dir>. The text was not changed. Check the path, or press Esc to cancel.` then each line of the OS text |
| No answer in 2 s | `<dir> did not answer within 2 seconds. The text was not changed. Press Tab to try again, or press Esc to cancel.` |
| Partial list (`more`) | `Only the first 5,000 entries of <dir> were read; the list may be incomplete.` |
| Read pending | `Reading <dir>…` |
| Cannot resolve | `PathError::lines()` of the refusing error |

A Tab that completes or lists clears the lines (or replaces them with the partial-list line).
Edits do not clear them.
