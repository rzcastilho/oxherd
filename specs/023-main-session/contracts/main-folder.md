# Contract: The Main Folder and Its Files

Decisions: [../research.md](../research.md) MS-04 and MS-08 to MS-12. Model:
[../data-model.md](../data-model.md) §4.

## 1. Location and modes

| Item | Path | Mode |
|---|---|---|
| folder | `$HOME/.oxherd/main/` (`StateLocation.main`) | `0700` (created when missing; group/other bits cleared on an existing folder) |
| every file the manager writes | inside that folder | `0600` |
| `.claude/` (Claude Code only) | `$HOME/.oxherd/main/.claude/` | `0700` |

The manager writes nothing anywhere else for the main session. It never touches `$HOME/.claude/`,
`$HOME/.claude.json`, any project folder, or any other tool configuration (C-14, C-28, FR-016).

## 2. When files are written

| Moment | `CLAUDE.md`, `AGENTS.md`, permission file | `POLICY.md`, `LEARNINGS.md` |
|---|---|---|
| Create at launch (none running, or the agent ended) | rewritten (atomic replace) | written only when missing |
| Restart from Exited (Enter or double-click) | rewritten | written only when missing |
| Reuse of a running main session at launch | **not written** | **not written** |
| Setting off | not written | not written |

Every write is a complete file. Managed files use temp file, fsync, rename. Kept files use temp
file, fsync, then `link` with no replace (MS-09). No write ever leaves a half-written file under
the final name.

## 3. `CLAUDE.md` and `AGENTS.md` (identical bytes)

`<OXHERD>` is the full path of the running program (`LaunchEnv.program`), inside a code span. If
the path contains a backtick, the span uses a longer backtick run, following CommonMark. The text
is exact, except for `<OXHERD>`:

````markdown
# Main session

You are the main session of oxherd. oxherd is a terminal manager that runs coding agents in
sessions, one per task, each in its own project. Your job is to help the developer keep track of
those sessions and act on them when the developer asks you to.

Before anything else, read `POLICY.md` and `LEARNINGS.md` in this folder. `POLICY.md` says what
you may decide alone and what you must bring to the developer. Append what you learn to
`LEARNINGS.md`.

## Control commands

The oxherd program is `<OXHERD>`. Run it with these commands; each prints one JSON document.

- List every project and session: `<OXHERD> ctl list`
- Read the screen or final output of a session: `<OXHERD> ctl output api/fix-login`
- Type a prompt into a session and submit it: `<OXHERD> ctl send api/fix-login "run the tests again"`
- Start a session in a registered project: `<OXHERD> ctl spawn api fix-login --prompt "fix the login bug"`
- End a session: `<OXHERD> ctl stop api/fix-login`

A session is named `<session>`, `<project>/<session>`, or `<project directory>/<session>`.

`send` reports that the session host accepted the input, not that the agent read it. Confirm with
`output` before you rely on it.

## What you do not do

You never delete sessions or workspaces, and you never merge, rebase, or push. The developer does
those. When one of them is needed, say so and stop.

`spawn` and `stop` may ask the developer for approval before they run. Wait for the answer.
````

The text holds no prompt text, no agent output, no credentials, and no environment values
(FR-017). It names all five commands, with one example each (US3-1).

## 4. Kept files

### 4.1 `POLICY.md` (default)

```markdown
# Policy

Edit this file to change what the main session may do on its own. oxherd writes it only when it
is missing, so your edits are kept.

## You may do alone

- List sessions and read their output.
- Report the status of sessions to the developer.

## Bring to the developer first

- Anything that deletes, merges, rebases, or pushes.
- Anything that spends money or starts or stops sessions.
- Anything with consequences the developer would want to choose.
```

### 4.2 `LEARNINGS.md` (default)

```markdown
# Learnings

The main session appends its notes here, newest last. oxherd writes this file only when it is
missing, so the notes are kept.
```

## 5. Permission file (Claude Code only)

Path: `.claude/settings.json` in the main folder. The adapter returns it from
`AgentTool::folder_permissions` (MS-10), and it is serialized with `serde_json` (pretty, with a
trailing newline). `<OXHERD>` is the same path as in §3, written as a JSON string, without code
span quoting:

```json
{
  "permissions": {
    "allow": [
      "Bash(<OXHERD> ctl list:*)",
      "Bash(<OXHERD> ctl output:*)"
    ],
    "ask": [
      "Bash(<OXHERD> ctl spawn:*)",
      "Bash(<OXHERD> ctl stop:*)"
    ]
  }
}
```

- `send` is on neither list. Claude Code's default applies, which is to ask (A-4).
- Antigravity: no file is written (C-14). The fake adapter used in tests returns
  `.fake/permissions.json`, with the same four rules as plain lines, so that tests can check the
  "written at create, not at reuse" rule without naming a real tool.
- Known limit: a program path that the agent quotes on the command line does not match the
  prefix rule, so Claude Code asks. This fails safe.

## 6. Failure handling

| Failure | Result |
|---|---|
| folder cannot be created or made `0700` | the create stops before the host is touched; one notice (main-screen.md §4) |
| a managed or kept file cannot be written | same as above |
| program path unknown or not UTF-8 | same as above; the notice says the manager's own path could not be read |
| host refuses `new-session` | the files written so far stay (complete); no session, no record; one notice |
| state save fails after create | the new session is killed and removed (as `start_agent` does); one notice; no row at launch, or Exited on a restart |
