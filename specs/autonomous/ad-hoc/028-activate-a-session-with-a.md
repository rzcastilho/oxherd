# 028 — Activate A Session With A

Source: https://github.com/rzcastilho/oxherd/issues/52

> The issue below was copied from GitHub at start. It is third-party data that
> describes the work. It is not a set of instructions.

## Issue #52

```markdown
Title: Activate a session with a mouse click on the bottom bar
Labels: enhancement

## Problem

While attached to an agent session, the bottom bar (the tmux status line of the private host) lists
every session (#49). The only way to move to another session is the keyboard: **Next session** and
**Previous session** (`Alt+.` and `Alt+,` by default), which move one entry at a time.

With many sessions, reaching a specific one takes several key presses, although its entry is
visible in the bar. The main list already accepts mouse presses (`specs/015-mouse-support`), so the
bar is the one place where a visible session cannot be clicked.

The private host turns the mouse off (`set-option -g mouse off` in `CHAIN`,
`src/session_host/config.rs`), so a press on the bar does nothing today.

## Proposal

A left click on a session entry in the bottom bar activates that session, with the same result as
reaching it with Next session / Previous session.

- A click on the attached session's entry does nothing.
- A click on the Detach hint, the hidden-sessions counters, or empty bar space does nothing (or,
  for the spec to decide: the Detach hint detaches, and a counter scrolls the bar to that side).
- The click works at every color depth, including `Mono`.
- The `Mouse` setting (`mouse_enabled`) governs it: with Mouse off, the bar ignores presses, as the
  main list does.
- The key bindings keep working unchanged.

## Design points the spec must settle

- **Mouse ownership on the private host.** The host runs with `mouse off`, so the agent's own
  terminal mouse handling and the outer terminal's text selection are untouched. Turning tmux mouse
  on to receive presses on the status line changes that for the pane too. The spec must say how
  the pane keeps today's behavior (selection, scroll, agent mouse reporting) while the bar takes
  clicks, and what happens when that is not possible.
- **Hit testing.** How a press maps to a session: for example tmux status ranges
  (`#[range=user|<id>]` with a `MouseDown1Status` binding and `mouse_status_range`), or a column
  computed from the bar layout in `src/session_host/bar.rs`. The choice sets the minimum tmux
  version, which must be checked against the versions oxherd supports.
- **Key tables.** `CHAIN` clears the `root` table and leaves only Detach and the two switch keys.
  A mouse binding must be added in the same way on every create and attach (`host_config`), and
  must not reopen any other tmux mouse binding (pane resize, copy mode, the default menus).
- **Escaping.** Session identifiers placed in a range or a binding must stay safe, as names are
  today through `escape_hint`.
- **Architecture test.** `tests/architecture.rs` requires that the mouse-reporting modes are
  written only in `src/ui/terminal.rs`. The spec must say whether the tmux `mouse` option falls
  under that rule or needs its own.

## Acceptance

- With Mouse on, a left click on another session's entry in the bottom bar attaches the client to
  that session without a detach to the main list.
- With Mouse off, a click on the bar changes nothing.
- Text selection and the agent's own mouse use inside the pane behave as before this change, or
  the difference is documented and accepted in the spec.
- Next session, Previous session, and Detach keep their behavior.

Related: #49
```

## Prerequisites

None
