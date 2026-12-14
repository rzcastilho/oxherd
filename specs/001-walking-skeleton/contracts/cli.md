# Contract: `oxherd` command line

Covers: FR-001, FR-004, FR-006, FR-007, FR-011, FR-015a, FR-017, FR-017a, FR-017b, SC-003, SC-009.

## Invocation

```text
oxherd
```

- No arguments are defined in this slice. Any arguments given are ignored.
- Environment variables read: `PATH`, `HOME`, `XDG_STATE_HOME` (Linux only). Nothing else.
- Requires standard input and standard output to be terminals (checked at step 4).

## Exit status

| Status | When |
|---|---|
| `0` | The user quit from the main screen (`q` or `Ctrl+C`) |
| `1` | Any launch-time failure (steps 1–5), or a terminal I/O failure while the screen is open |

No other status is produced by oxherd itself. A panic restores the terminal and ends with Rust's
default panic status (101); that path is a defect, not a contract outcome.

## Launch order

Fixed, stop at first failure: (1) session-host probe → (2) state directory → (3) instance guard →
(4) interactive terminal → (5) saved state → (6) agent tools → (7) main screen.
Before step 1 passes, nothing on disk is read, created, or changed.

## Error message format (standard error)

Every launch-time failure writes exactly this shape to standard error, as plain text, before the
terminal is taken over, and then exits with status 1:

```text
error: <what failed>
unchanged: <what was left unchanged>
next: <what to do next>
```

When there is an underlying system or probe message, two more parts follow:

```text
detail:
<underlying message, verbatim, possibly several lines>
```

Rules:

- The three lines `error:`, `unchanged:`, `next:` always appear, in that order (SC-009).
- The `detail:` text is copied byte-for-byte from the OS error's `Display` or the probe's output,
  with one trailing newline trimmed.
- Nothing is written to standard output on a launch failure.

## Messages by failure

`<dir>`, `<path>`, `<lock>` are absolute paths. `<os error>` is the `io::Error` `Display`.

| Step | Variant | `error:` | `unchanged:` | `next:` | `detail:` |
|---|---|---|---|---|---|
| 1 | not found | `tmux (the session host) was not found on PATH` | `saved state was left unchanged` | `install tmux, check that "tmux -V" works, then run oxherd again` | none |
| 1 | spawn failed | `tmux (the session host) could not be run` | same | same | `<os error>` |
| 1 | non-zero exit | `tmux (the session host) is not working: "tmux -V" exited with status <code>` (or `was ended by a signal`) | same | same | probe stderr; if empty, probe stdout; if both empty, omitted |
| 1 | timeout | `tmux (the session host) is not working: "tmux -V" did not finish within 2 seconds` | same | same | none |
| 2 | undetermined | `cannot determine the per-user state directory` | `nothing was created or changed` | `set HOME to your home directory (an absolute path), then run oxherd again` | which variable was unset, empty, or relative |
| 2 | unusable | `cannot use the state directory <dir>` | `nothing else was created or changed` | `check that the directory can be created and written by your user, then run oxherd again` | `<os error>` |
| 3 | already running | `another oxherd is already running for this user (lock <lock>)` | `nothing was changed` | `switch to the running oxherd, or quit it and run oxherd again` | none |
| 3 | guard failed | `cannot check whether another oxherd is running (lock <lock>)` | `nothing was changed` | `check that <lock> can be opened by your user, then run oxherd again` | `<os error>` |
| 4 | not a terminal | `oxherd needs an interactive terminal` | `saved state was not read or changed` | `run oxherd directly in a terminal, without redirecting its input or output` | `standard input is not a terminal` and/or `standard output is not a terminal`, one per line |
| 5 | newer version | `saved state was written by a newer oxherd version (format <found>, this build supports <supported>)` | `saved state left unchanged at <path>` | `run the newer oxherd or upgrade` | none |
| 5 | state unusable | `cannot prepare saved state at <path>` | `the existing state file, if any, was left in place` | `check free disk space and permissions on <dir>, then run oxherd again` | `<os error>` |

## Runtime terminal failure (after step 7 started)

The terminal is restored first, then:

```text
error: the terminal stopped responding
unchanged: saved state was left unchanged
next: run oxherd again
detail:
<os error>
```

Exit status 1.

## Testability

Steps 1–4 are verified by running the built binary (`CARGO_BIN_EXE_oxherd`) with `env_clear()`,
a controlled `PATH`, temp `HOME` / `XDG_STATE_HOME`, and piped stdin/stdout. Step 5 messages are
verified in-process through `launch::run_launch` with an injected terminal probe, and the
rendering of every message is unit-tested from `LaunchError::user_message`.
