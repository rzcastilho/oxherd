# Quickstart: validating Tab completion in the Add project input

**Feature**: `specs/027-complete-directory-paths-in-the` | **Plan**: [plan.md](./plan.md)

Every check below is automated and decided by an exit code. No person, real terminal, real agent
tool, or network is needed (Constitution I, II).

## 1. Prerequisites and gates

Toolchain from `mise.toml` (Rust 1.100.1); tmux and git as declared in `.autonomous.toml`.

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four MUST pass. `tests/architecture.rs` MUST stay green unchanged (no new crate, no
`cfg(target_os)` outside `src/platform.rs`, no process spawn outside `src/process.rs`, no file
deletion outside the allowed modules).

## 2. Focused runs

```bash
cargo test --lib projects::probe        # read_entries on a real temp dir + fakes
cargo test --lib projects::complete     # pure parsing, filter, order, prefix, marker, messages
cargo test --lib projects::reader       # ThreadDirReader on a real temp dir; HeldReader
cargo test --lib ui::                   # key, render snapshot, summary, help, mouse tests
cargo test --test budgets tab_over_5000 # wall-clock key budget with the real reader
```

## 3. Scenario → test map

| Spec item | Test shape | Expected |
|---|---|---|
| US1-1, SC-001 | App rig, `HeldReader` immediate with `code`, `docs` dirs and `config.toml` file under `/home/dev`; type `~/co`, Tab | text `~/code/`, cursor at end, errors empty |
| US1-2 | listing `code-a`, `code-b`; `~/co` Tab | text `~/code-`, `Listing` with 2 candidates |
| US1-3 | `~/zz` Tab | text unchanged; `No directory in /home/dev starts with "zz". The text was not changed.` |
| US1-4 | `src/` Tab, launch `/work` | request dir `/work/src`; text unchanged; list shown |
| US1-5 | file `notes.txt` + dir `notes`; `notes` Tab | text `notes/` |
| US1-6, SC-005 | complete then Enter vs typed then Enter, `ScriptedProbe` | identical `ProjectList`, errors, notices |
| US2-1..3, SC-002 | 3 candidates; Tab ×4, Shift+Tab, Up, Down | selection and text after each key; wraps |
| US2-4, US2-6, C-6 | select, type `x` / press Right, Tab | list ended; new request built from new text (`<home>/code-a` after Right) |
| US2-5 | list shown, Esc | `Mode::Browse`, project list unchanged |
| US3-1, SC-004 | `HeldReader` answers `Err("Permission denied (os error 13)")` | read-failed lines; input open; next char inserted |
| US3-2, SC-006, C-12 | `HeldReader` holds; `FakeTimer` advance 1.9 s, keys answered; advance to 2 s, `tick` | timeout line without key; `answer(..)` later changes nothing; Tab while busy starts no request |
| SC-006, FR-012 (wall clock) | `tests/budgets.rs`, real `ThreadDirReader`, temp dir with 5,000 subdirectories; `a`, type `big/`, Tab, `tick` until `Listing` | Tab press and listing frame each under 100 ms (`assert_key_budget`) |
| US3-3, C-9 | registered `/home/dev/Code`, canonical `/home/dev`, candidate `code` | row ends ` · added`; selectable; Enter gives the duplicate notice of today |
| US3-4, C-16 | mouse on: press second candidate row; mouse off: same press | selected / unchanged |
| US3-5..7, C-3, SC-007 | 12 candidates, snapshots 80×24, 30×6, 30×3, 30×2; long name | `+N more`, `N candidates`, label `Add project path (12): `; cut with `…`, no wrap |
| C-1, C-2 | 80×24, 3 candidates, Mono depth snapshot | rows between input row and summary; `> code-b/`, `  code-a/` |
| C-4 | names `b`, `B`, `a`; `héa`, `héb` | order `B`, `a`, `b`; prefix `hé` |
| C-5 | `~/co`, no list: Shift+Tab, Up, Down | app unchanged |
| C-7 | cursor at 0 of `~/co`, Tab | `~/code/`, cursor at end |
| C-8 | `..` Tab; `~bob/` Tab | `../` and zero requests; request `/work/~bob` |
| C-10 | `Code` and `code`, `~/co` | only `code` |
| C-11 | each message, exact string | equality asserts |
| C-13 | real temp dir: file, dir, link to dir, broken link | `is_dir` by name: file `false`, dir `true`, link to dir `true`, broken link `false` |
| C-14 | summary strings and help note | exact equality; Rename summary unchanged |
| C-15 | bind an action to Tab, open input, Tab | completion runs; action does not |
| FR-011 | `limit` 5,000 with `more: true` | partial-list line shown |
| FR-013, SC-003 | entries with non-UTF-8 name (`OsStringExt::from_vec`), control char, hidden, file | none offered; hidden offered for segment `.` |
| FR-016 | Rename input: Tab, Up, Down | unchanged as today |
| FR-017 | `tests/architecture.rs` | green |

## 4. Residue

Tests that touch the file system use `tempfile::tempdir()` and remove it on drop. No test spawns
tmux or git for this feature. `ThreadDirReader` tests read a real temp dir and take the outcome
through a test-only `wait_outcome(limit)` that uses `Receiver::recv_timeout` with a generous
10 s ceiling: the assertion never depends on how fast the thread runs, only on it finishing.
