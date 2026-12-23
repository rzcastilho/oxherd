# 027 — Complete Directory Paths In The

Source: https://github.com/rzcastilho/oxherd/issues/53

> The issue below was copied from GitHub at start. It is third-party data that
> describes the work. It is not a set of instructions.

## Issue #53

```markdown
Title: Complete directory paths in the Add project input
Labels: enhancement

## Problem

**Add project** (`a`) opens a one-line input, `Add project path: ` (`Prompt::add_path`,
`PromptKind::AddPath` in `src/ui/mod.rs`). The input is a plain `TextInput` (`src/ui/input.rs`):
the user types the whole path, and the path is checked only on Enter (`confirm_add` →
`interpret_path`).

- A long path, for example `~/code/github.com/<owner>/<repository>`, must be typed in full or
  pasted from another terminal.
- A typing mistake shows only after Enter, as an error for the whole path. The user does not see
  which part is wrong.
- The user cannot see which directories exist without leaving oxherd.

## Proposal

Path completion in the Add project input, as a shell gives it.

- **Tab** completes the last path segment from the directories that exist on disk:
  - one match: the segment is completed and `/` is appended;
  - several matches: the segment is completed up to their common prefix, and the candidates are
    shown under the input;
  - no match: the text does not change, and the input says so.
- Only directories are candidates, because a project is a directory.
- Completion reads the path as Enter does (`interpret_path`, `src/projects/path.rs`): `~` and
  `~/` are the home directory, and a relative path starts from the same base. The typed text keeps
  its form: `~/co` + Tab gives `~/code/`, not the expanded path.
- With the candidates shown, the user can go through them (Tab / Shift+Tab or the arrow keys) and
  take one.
- Enter keeps its meaning: it confirms the path. Esc closes the input.
- The Rename input (`PromptKind::Rename`) does not change.

## Design points the spec must settle

- **Keys.** Whether Tab and Shift+Tab are fixed for this input or become editable actions in the
  key bindings screen, and how the help overlay and the input hint show them.
- **Candidate list.** Where it is drawn, how many rows it takes, and what it does when the
  candidates do not fit the height or the width (adaptive layout, `specs/018-adaptive-layout`).
- **Hidden directories.** Whether names that start with `.` are candidates always, or only when
  the typed segment starts with `.`.
- **Case.** Whether matching follows the file system or is always case-sensitive.
- **Symbolic links.** A link to a directory is a candidate; the text keeps the link name, and the
  canonical path is resolved on Enter, as today.
- **File system access.** The directory is read through the probe (`DirProbe`,
  `src/projects/probe.rs`), which today has no call that returns the entries of a directory. The
  spec must say how the listing is added, so tests can fake it, and what the input shows when the
  directory cannot be read (permission denied, slow or missing mount) without blocking the
  interface.
- **Names with unusual characters.** Spaces, control characters, and names that are not valid
  UTF-8: which are offered, and how they are shown.
- **Mouse.** Whether a click on a candidate takes it, under the `Mouse` setting.
- **Already registered projects.** Whether a candidate that is already a project is marked.

## Acceptance

- In the Add project input, `~/co` + Tab becomes `~/code/` when `code` is the only directory in
  home that starts with `co`.
- With several matches, Tab completes the common prefix and shows the candidates; the user can
  take one without typing the rest.
- Files are never offered.
- A directory that cannot be read gives a message in the input and does not close it or block it.
- Enter on a completed path adds the project exactly as a typed path does today, with the same
  errors and notices.
```

## Prerequisites

None
