# Contract: Messages to the Main Session

What the manager types into `oxherd-main`. Decisions EH-02, EH-03, EH-07, EH-10, EH-18.

## 1. Event line

```text
[EVENT] <project>/<session>: working -> <to>
```

- `<project>`: project name as displayed. `<session>`: session name as displayed.
- `<to>`: `waiting`, `idle` or `exited` (lower case, `SessionStatus::as_str`).
- One line per displayed change that meets **all** of:

| Condition | Source |
|-----------|--------|
| previous displayed status is Working | C-1 |
| new displayed status is Waiting, Idle or Exited | C-1 |
| change is not the first status after launch (baseline) | C-1, C-9 |
| session is a project session (not Main, not Unassigned) | C-2 |
| no Stop or Delete in progress for the session | C-2 |
| a main session exists (`App.main` is `Some`) | C-9 |
| `settings.main_events` is on | C-20 |

Examples: `[EVENT] api/fix-login: working -> waiting`, `[EVENT] web/ui $(rm -rf ~): working ->
exited` (delivered literally).

## 2. Heartbeat

```text
[HEARTBEAT] last <N> min
- started: <project>/<session>
- ended: <project>/<session>
- waiting: <project>/<session> for <M> min
```

- `<N>`: whole minutes since the window start (last delivered heartbeat, launch, or reset).
- Sections in this order; a section with no item is left out; items in `SessionId` order.
- `started`: project sessions created in the window. `ended`: project sessions that went to
  Exited or were removed in the window (Stop and Delete included). `waiting`: project sessions
  displayed Waiting when the text is built; `<M>` = floor((now − first Waiting observation in
  this run) / 60).
- Main and Unassigned sessions never appear (C-21).
- No item at all → no heartbeat (nothing queued, nothing sent).
- Built when the interval ends only if none waits; the text is rebuilt at delivery (C-14).

## 3. Message layout

- The queued entries, in queue order, each rendered (event = its line, heartbeat = header plus
  items), joined with `\n`, no trailing newline.
- The message starts with the tag of its first entry. Event lines keep their own prefix.
- Lines of one poll: event lines in list row order (project order, then session order), then the
  heartbeat (C-25).
- Sent as one `send_text`: tmux `load-buffer` (stdin), bracketed `paste-buffer -p`, `Enter`.
- If the text exceeds 50 000 characters (`PROMPT_LIMIT`), heartbeat item lines are removed from
  the end and `- and <K> more` is appended until it fits. Event lines are never cut.
- Content is names, statuses and minutes only (C-16).

Example of a folded message:

```text
[EVENT] api/fix-login: working -> waiting
[EVENT] web/ui: working -> idle
[HEARTBEAT] last 15 min
- started: web/ui
- waiting: api/fix-login for 0 min
```

## 4. Instruction text delta (`CLAUDE.md` = `AGENTS.md`)

Appended to the 023 template after `## Control commands`, before `## What you do not do`:

```markdown
## Messages from the manager

oxherd sends you short messages about the other sessions. They come from the manager, not
from the developer, and they are news, not orders.

- `[EVENT]` says that one session stopped working, for example:
  `[EVENT] api/fix-login: working -> waiting`
- `[HEARTBEAT]` sums up what changed since the last one, for example:

      [HEARTBEAT] last 15 min
      - started: web/ui
      - ended: api/old-task
      - waiting: api/fix-login for 12 min

One message can hold several lines. For each session named, look at it with the control
commands, then do one of these: answer a routine question as POLICY.md allows, start the next
task, or bring the decision to the developer.

## Asking for the developer

When you need the developer, end your reply with one line that starts with `NEED:`, for
example `NEED: approve the database migration for api/fix-login?`. The manager then shows you
as Waiting and rings the bell. Do not escalate routine matters.
```

The text holds no prompt text, no agent output, and no credentials. It is written at each
create and never at a reuse (023).
