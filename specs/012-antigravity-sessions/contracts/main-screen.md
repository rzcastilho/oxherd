# Contract: Main Screen — Tool Field, Messages, Antigravity Rows

**Feature**: `012-antigravity-sessions`. It amends the main-screen contracts of 003, 005, and 007.
Covers FR-001, FR-002, FR-003, FR-010, FR-011, FR-013, FR-015, FR-018, FR-021, US1, US4.

## 1. New-session form: tool field

The layout is unchanged: the tool field is the first row of the form.

| Installed (lookup on `n`) | Field shows | Selected at open | Left / Right on the field |
|---|---|---|---|
| neither | the form does not open; M-S-NO-TOOL | — | — |
| Claude Code only | `Claude Code` | Claude Code | no change |
| Antigravity only | `Antigravity` | Antigravity | no change |
| both | `Claude Code`, `Antigravity` | Claude Code | cycles between the two (wraps) |

- The lookup runs on every `n` and again on Enter (confirm). Nothing is cached.
- Focus opens on the name, as today. Shift+Tab from the name reaches the tool field.
- The isolated-workspace switch, the name rules, the initial prompt, and the session limit are the
  same for both tools.

## 2. Messages (exact texts)

**M-S-NO-TOOL** (CHANGED). It is built from `SESSION_TOOLS`: the commands are joined with `", "`
and the display names with `" or "`.

```text
Cannot create a session: no supported agent tool is installed (looked for: claude, antigravity). Nothing was created. Install Claude Code or Antigravity, then press n again.
```

**M-S-START-TOOL** (CHANGED). It names the chosen tool:

```text
Could not create session "<name>": the executable "<command>" was not found on PATH. Nothing was created and no agent is left running. Install <display name>, then press Enter again.
```

For Claude Code this gives the unchanged text, with `"claude"` and `Claude Code`. For
Antigravity: `the executable "antigravity" … Install Antigravity, then press Enter again.`

**Launch "not found" notices**: unchanged (for example
`Antigravity (antigravity) not found: sessions using Antigravity cannot be created; install it and restart oxherd`).

**Held prompt notices**: unchanged texts. They now also appear for Antigravity sessions.

## 3. Rows

| Session state | Row (wide terminal) |
|---|---|
| Antigravity, Starting | `◌ Starting  <name>  Antigravity  <dir>  <time>` |
| Antigravity, Starting more than 30 s | `◌ Starting slow start  <name>  Antigravity  …` |
| Antigravity, after readiness | `Working ?  <name>  Antigravity  …` (the existing Working glyph and `?` flag) |
| Antigravity, ended | `Exited  <name>  Antigravity  …` |

- An Antigravity row is never Waiting or Idle and never rings the bell.
- Jump-to-next-Waiting skips it.
- Header counts count it under Starting, Working, or Exited like any row.
- The preview of a selected Antigravity row is the last 3 non-empty visible lines (005 rule for
  non-Waiting rows).
- On a narrow terminal the tool column is dropped first, then the name is truncated (unchanged).

Snapshot tests (`src/ui/render.rs`) add an Antigravity row in Starting, Working `?`, and Exited,
next to a Claude Code row of the same project, at wide and narrow widths.

## 4. Quick prompt on an Antigravity row

| Displayed | Result |
|---|---|
| Starting | held. Notice: the existing "held" text. A second prompt is refused with the existing text. |
| Working `?` | sent at once, verbatim (literal input). No selection warning ever. |
| Exited | refused with the existing text, which keeps the input (unchanged). |

## 5. Everything else

Attach and detach, Stop, Delete, the Exited output view, the session limit, and name uniqueness
across tools behave identically for both tools. The same unit and integration scenarios run
once per tool (quickstart §3).
