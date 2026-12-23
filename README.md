<p align="center">
  <img src="docs/assets/logo.svg" alt="oxherd logo" width="128" height="128">
</p>

<h1 align="center">oxherd</h1>

<p align="center">
  One terminal screen to start, watch and answer several AI coding agents,<br>
  each working in its own git worktree.
</p>

<p align="center">
  <a href="https://github.com/rzcastilho/oxherd/actions/workflows/ci.yml"><img src="https://github.com/rzcastilho/oxherd/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

<p align="center">
  <a href="https://rzcastilho.github.io/oxherd/">Website</a> ·
  <a href="QUICKSTART.md">Quickstart</a> ·
  <a href="#control-commands">Control commands</a> ·
  <a href="#development">Development</a>
</p>

```text
 oxherd  ● 3 working  ◆ 1 waiting  ○ 1 exited                                              v0.1.0
╭ Projects ───────────────────╮╭ Sessions · web ─────────────────────────────────────────────────╮
│   Main  ◌0 ●0 ◆0 ◇1 ○0      ││  ● Working  fix-login                                           │
│▌▾ web  ◌0 ●2 ◆1 ◇0 ○0       ││    Claude Code  oxherd/fix-login-873780b3  4m                   │
│ ▾ api  ◌0 ●1 ◆0 ◇0 ○1       ││▌ ◆ Waiting  checkout-flow                                       │
│ ▸ infra  ◌0 ●0 ◆0 ◇0 ○0     ││    Claude Code  oxherd/checkout-flow-873780b3  38s              │
│                             ││  ● Working  docs                                                │
│                             ││    Antigravity  project dir  12m                                │
│                             ││╭ Preview ──────────────────────────────────────────────────────╮│
│                             │││Do you want to run `npm test`?                                 ││
│                             │││❯ 1. Yes                                                       ││
│                             ││╰───────────────────────────────────────────────────────────────╯│
╰─────────────────────────────╯╰─────────────────────────────────────────────────────────────────╯
 BROWSE  ? Help  n New session  p Quick prompt  Enter Attach  S Stop  X Delete  ↑↓ Select  f Fold
```

*An illustration of the main screen. Session names and output are examples.*

## Why

A developer who runs several coding agents in parallel usually keeps each one in its own terminal
tab. Three problems follow:

| Problem | What oxherd does |
|---|---|
| **No overview.** You visit every tab to learn which agent finished and which is stuck. | One list shows every session with its live status and a preview of its screen. |
| **Idle agents.** An agent that asked a question stays blocked until you happen to look. | A session that starts waiting rings the terminal bell. `w` jumps to it. |
| **Colliding changes.** Agents that share a working directory overwrite each other's files. | Each session gets its own git worktree and branch. |

oxherd is a personal tool for one developer on one machine. It wraps the agent tools you already
have installed and signed in to. It never handles their credentials or configuration, and it opens
no network service.

## Features

- **Projects.** Register a directory once. Each project is a foldable group of sessions.
- **Sessions.** Create, attach to, detach from, stop and delete agent sessions for
  [Claude Code](https://claude.com/claude-code) (`claude`) and Antigravity (`agy`).
- **Live status.** Every session shows one of five statuses, read from the agent's own screen:

  | Symbol | Status | Meaning |
  |---|---|---|
  | `◌` | Starting | The agent tool is launching |
  | `●` | Working | The agent is busy |
  | `◆` | Waiting | The agent asked something and needs you |
  | `◇` | Idle | The agent finished and is ready for a prompt |
  | `○` | Exited | The agent ended; its final output stays readable |

- **Attention bell.** The terminal bell rings when a session needs input. It stays quiet while you
  are attached to that session.
- **Isolated workspaces.** A new session can run in its own git worktree under
  `~/.oxherd/worktrees`, on its own `oxherd/<name>-<id>` branch. oxherd never commits, merges,
  pushes or resets. On delete, it tells you about changed files and unmerged commits before it
  removes anything.
- **Quick prompt.** Send a prompt to a running session, or start a session with a prompt, without
  attaching.
- **Persistence.** Sessions run in a private tmux server. They keep running after oxherd closes and
  reappear when it opens again, including after sleep or a damaged state file.
- **Main session.** An always-on agent, pinned above all projects, that manages the other sessions
  for you. See [Main session](#main-session).
- **Control commands.** `oxherd ctl` lets a script or an agent list, read, prompt, start and stop
  sessions. See [Control commands](#control-commands).
- **Personalization.** Light and dark themes, mouse support, a layout that adapts to the terminal
  size, and remappable key bindings.
- **Observability.** A diagnostics view (`i`) and an activity log in `~/.oxherd/state/activity.log`.

## Requirements

- Linux or macOS
- [tmux](https://github.com/tmux/tmux) on your `PATH` (developed and tested with tmux 3.4)
- git, for isolated workspaces
- Rust 1.100 or newer, to build from source only (the exact version is pinned in
  [`mise.toml`](mise.toml))
- At least one agent tool, installed and signed in: `claude` or `agy`
- A UTF-8 locale

## Install

### Download a release (no Rust needed)

Get the archive for your platform from the
[releases page](https://github.com/rzcastilho/oxherd/releases). It is named
`oxherd-<version>-<triple>.tar.gz`:

| Platform | `<triple>` |
|---|---|
| Linux x86_64 | `x86_64-unknown-linux-gnu` |
| Linux arm64 | `aarch64-unknown-linux-gnu` |
| macOS Apple Silicon | `aarch64-apple-darwin` |
| macOS Intel | `x86_64-apple-darwin` |

Each archive has a `.sha256` file next to it. Download both, then verify the archive:

```bash
# Linux
sha256sum --check oxherd-<version>-<triple>.tar.gz.sha256
# macOS
shasum -a 256 --check oxherd-<version>-<triple>.tar.gz.sha256
```

Unpack it and put `oxherd` on your `PATH`:

```bash
tar -xzf oxherd-<version>-<triple>.tar.gz
install -m 0755 oxherd ~/.local/bin/
```

The Linux archives are glibc builds made on the Ubuntu runners of GitHub Actions. On an older
distribution, build from source instead. Windows is not supported.

### Build from source

```bash
git clone https://github.com/rzcastilho/oxherd
cd oxherd
cargo install --path . --locked
```

Then run `oxherd`. The [Quickstart](QUICKSTART.md) walks through the first project and the first
sessions.

## Keys

These are the defaults. Every key can be changed in Settings (`s`, then **Key bindings**), and `?`
shows the current ones.

| Key | Action |
|---|---|
| `↑` / `k`, `↓` / `j` | Move the selection |
| `a` | Add a project from a directory |
| `n` | Start a session in the selected project |
| `p` | Quick prompt: start a session with a prompt, or send a prompt to the selected session |
| `Enter` | Attach to the selected session |
| `Ctrl+]` | Detach: leave the attached session and return to the list |
| `Alt+.` / `Alt+,` | Next or previous session: switch while attached, without detaching |
| `w` | Jump to the next session that is waiting for you |
| `f` / `r` | Fold or rename the selected project |
| `S` | Stop the selected session (asks first) |
| `X` | Delete the selected session, or remove an empty project (asks first) |
| `i` | Show or hide the diagnostics view |
| `s` | Open Settings |
| `?` | Show or hide the help |
| `q` | Quit the manager; sessions keep running |

While you are attached, a status bar at the bottom lists every session with its status and highlights
the current one, next to the Detach, Prev and Next key hints. Detach, Next session and Previous
session are remappable in Settings. On macOS, some modifier keys (for example Option as Alt) need
terminal configuration before they reach oxherd.

## Settings

Press `s` in the list.

| Setting | Default | What it does |
|---|---|---|
| Theme | system | `system`, `light` or `dark`; `system` follows the terminal |
| Mouse | on | Click to select, double-click to attach, wheel to scroll; while attached, click a session in the bottom bar to switch to it (tmux 3.4 or newer). With Mouse on, hold your terminal's bypass modifier (usually Shift) to select text in a session, and the mouse does nothing in a session whose tool does not use it |
| Bell | on | Ring the terminal bell when a session needs input |
| Animation | on | Show a spinner on Starting sessions |
| Default tool | automatic | The tool the New session form preselects |
| Default isolation | on | Whether new sessions start with an isolated workspace |
| Session limit | 10 | The most sessions that may be live at once |
| Key bindings | | Remap any action |
| Main session | on | Keep the main session (applies at next launch) |
| Main events | on | Tell the main session when a session stops working |
| Heartbeat | 15 min | Minutes between heartbeats to the main session; 0 turns it off |

## Control commands

`oxherd ctl` talks to the running manager and prints JSON. The manager must be open.

```text
oxherd ctl list                         print every project and session
oxherd ctl output <session>             print the screen or final output of a session
oxherd ctl send <session> <prompt>      type a prompt into a session and submit it
oxherd ctl spawn <project> <name> [--tool <claude|antigravity>] [--no-isolation] [--prompt <text>]
                                        start a session in a registered project
oxherd ctl stop <session>               end a session (polite first, forced after a grace period)
```

`<session>` is a session name, `<project>/<session>`, or `<project directory>/<session>`.
`<project>` is a project name or a project directory.

```console
$ oxherd ctl spawn web docs --tool antigravity --no-isolation --prompt "update the README"
{"location":{"kind":"directory","path":"/home/u/src/web"},"project":"web",
 "project_path":"/home/u/src/web","prompt_pending":true,"session":"web/docs",
 "tool":"antigravity","version":1}

$ oxherd ctl stop docs
{"outcome":"stopping","session":"web/docs","version":1}
```

A command exits with 0 on success and 1 on failure, with the reason on standard error. `send`
answers when the session host accepted the input, not when the agent read it; confirm with
`oxherd ctl output <session>`.

## Main session

When oxherd starts, it starts one **main session**: an ordinary Claude Code or Antigravity agent
that runs in `~/.oxherd/main` and manages the other sessions through `oxherd ctl`. It appears as
**Main**, above all projects. `Enter` attaches to it.

- `~/.oxherd/main/` holds its instruction files. `CLAUDE.md` and `AGENTS.md` are managed by
  oxherd. `POLICY.md` (what it may answer by itself) and `LEARNINGS.md` are yours: oxherd writes
  them once and keeps your edits.
- When a session goes from Working to Waiting, Idle or Exited, the main session receives one
  line: `[EVENT] web/fix-login: working -> waiting`.
- On an interval (15 minutes by default) it receives a `[HEARTBEAT]` message with the sessions
  that started, ended, or are still waiting. An empty heartbeat is not sent.
- Messages are delivered only while the main session is Idle and you are not attached to it.
- When the main session needs you, it ends its reply with a line that starts with `NEED:`. The
  Main row then shows Waiting and the bell rings. This cue is read for Claude Code only.

The main session does not count against the session limit, and Stop and Delete do nothing on it.
Turn it off in Settings if you do not want it.

## Where oxherd keeps its files

Everything is under `~/.oxherd`:

| Path | Contents |
|---|---|
| `state/state.json` | Projects, sessions and settings |
| `state/activity.log` | The activity log, one JSON object per line |
| `worktrees/` | The isolated workspaces, grouped by project |
| `main/` | The folder and instruction files of the main session |
| `control/` | Requests and answers of `oxherd ctl` |

## Development

The toolchain is pinned with [mise](https://mise.jdx.dev): `mise install` installs the Rust
version in `mise.toml`. CI runs the same four gates on Linux and macOS:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --no-fail-fast
cargo build --release
```

The integration tests need tmux on `PATH`. They start their own private tmux server and fake agent
tools, so they need no real agent, no network and no terminal.

oxherd is built spec-first. [`macro-spec/oxherd`](macro-spec/oxherd) holds the product
specification, and each folder in [`specs/`](specs) holds the spec, plan, contracts and tasks of
one feature.

| Path | Contents |
|---|---|
| `src/ui` | The main screen, forms, settings, help, themes, keys and mouse |
| `src/session_host` | The private tmux server: sessions, screens, input |
| `src/adapters` | What is specific to each agent tool (Claude Code, Antigravity) |
| `src/status` | Status detection, the bell, previews, wake after sleep |
| `src/workspace` | Git worktrees and branches |
| `src/store` | Saved state, atomic writes, the instance lock |
| `src/control` | The `oxherd ctl` client and its JSON documents |
| `src/main_session.rs`, `src/main_feed.rs` | The main session, its events and heartbeat |
| `tests/` | End-to-end tests against a real tmux |
| `docs/` | The [website](https://rzcastilho.github.io/oxherd/), served by GitHub Pages |
