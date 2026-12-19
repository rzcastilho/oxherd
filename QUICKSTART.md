# Quickstart

This guide takes you from nothing to two agents working side by side in about ten minutes. For
the full picture, read the [README](README.md).

## 1. Check the requirements

oxherd runs on Linux and macOS. You need:

| Tool | Check | Install |
|---|---|---|
| tmux | `tmux -V` | `sudo apt install tmux` or `brew install tmux` |
| git | `git --version` | `sudo apt install git` or `brew install git` |
| Rust 1.100 or newer (source install only) | `cargo --version` | [rustup.rs](https://rustup.rs), or `mise install` inside the repository |
| An agent tool | `claude --version` or `agy --version` | Install Claude Code or Antigravity and sign in |

oxherd starts the agent tools exactly as you would. Make sure the one you want works by itself in
a terminal before you continue.

## 2. Install

Pick one way. tmux and git (step 1) are required at run time for both.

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

Download the archive and its `.sha256` file, then verify it. On Linux:

```bash
sha256sum --check oxherd-<version>-<triple>.tar.gz.sha256
```

On macOS:

```bash
shasum -a 256 --check oxherd-<version>-<triple>.tar.gz.sha256
```

Unpack it and put `oxherd` on your `PATH`:

```bash
tar -xzf oxherd-<version>-<triple>.tar.gz
```

```bash
install -m 0755 oxherd ~/.local/bin/
```

The Linux archives are glibc builds made on the Ubuntu runners of GitHub Actions. On an older
distribution, build from source instead. Windows is not supported.

### Build from source

```bash
git clone https://github.com/rzcastilho/oxherd
```

```bash
cd oxherd
```

```bash
cargo install --path . --locked
```

This puts `oxherd` in `~/.cargo/bin`. To try it without installing, run `cargo run --release`
instead.

## 3. Open the manager

```bash
oxherd
```

You see an empty **Sessions** list with one row, **Main**. That is the
[main session](README.md#main-session), an agent that can manage the others for you. Leave it
alone for now.

> The first time, Claude Code asks whether it trusts the folder `~/.oxherd/main`. Main shows
> **Waiting** until you answer: select it, press `Enter`, answer, and come back with `Ctrl+]`.

The last row of the screen always lists the keys that work right now. Press `?` for the full list.

## 4. Add a project

1. Press `a`.
2. Type the path of a git repository, for example `~/src/web`, and press `Enter`.

The project appears in the list. In a terminal 100 columns wide or more, the screen splits into a
**Projects** pane and a **Sessions** pane.

## 5. Start your first session

1. With the project selected, press `n`.
2. Choose the **Tool**, type a **Name** (for example `fix-login`), and leave
   **Isolated workspace** on. `Tab` moves between fields and `Space` toggles isolation.
3. Optionally type an initial prompt.
4. Press `Enter`.

oxherd creates a git worktree under `~/.oxherd/worktrees` on a new `oxherd/fix-login-…` branch,
starts the agent there, and shows the session as **Starting**, then **Idle** or **Working**. The
**Preview** box shows the last lines of the agent's screen.

Isolation needs a repository with at least one commit, and the project directory must be the top
folder of that repository. When it is not available, the session runs in the project directory.
Uncommitted changes in your checkout are not carried into the worktree.

## 6. Talk to the agent

- **Attach:** press `Enter` on the session. You are now inside the agent, as if you had started
  it yourself.
- **Detach:** press `Ctrl+]` to return to the list. The agent keeps running.
- **Switch:** while attached, a status bar at the bottom lists every session with its status and
  highlights the current one. Press `Alt+.` for the next session and `Alt+,` for the previous one,
  without detaching. Both keys, and Detach, can be changed in Settings.
- **Quick prompt:** press `p` on a session, type a prompt, and send it without attaching.

## 7. Run a second agent

Press `n` again and start another session, for example `docs`, with a different task. Both agents
now work in separate worktrees and cannot overwrite each other's files.

Watch the statuses change:

| Symbol | Status | What to do |
|---|---|---|
| `●` | Working | Nothing; the agent is busy |
| `◆` | Waiting | The agent asked something. The bell rings; press `w` to jump to it, then `Enter` |
| `◇` | Idle | The agent finished. Review the work or send the next prompt |
| `○` | Exited | The agent ended. Press `Enter` to read its final output |

## 8. Quit and come back

Press `q`. The manager closes, and the sessions keep running in a private tmux server. Run
`oxherd` again and they are back in the list, with their current status.

## 9. Control sessions from a shell

While the manager is open, any other terminal can ask it to act. Every answer is JSON.

```bash
oxherd ctl list
```

```bash
oxherd ctl send fix-login "run the tests again"
```

```bash
oxherd ctl output fix-login
```

```bash
oxherd ctl spawn web review --prompt "review the changes on oxherd/fix-login"
```

```bash
oxherd ctl stop review
```

These are the same commands the main session uses. Attach to **Main** and ask it, in plain words,
to start a session or to tell you what the others are doing.

## 10. Clean up

- **Stop** a session with `S`. The agent ends and the session stays in the list as Exited.
- **Delete** a session with `X`. If its worktree has changed files or commits that exist nowhere
  else, oxherd tells you how many and lets you keep the workspace and branch, delete everything,
  or cancel. It never commits, merges or pushes for you.
- **Remove** an empty project with `X` on its row. The directory itself is not touched.

To merge an agent's work, use git as usual from your own checkout:

```bash
git merge oxherd/fix-login-873780b3
```

The exact branch name is shown on the session's row and in `oxherd ctl list`.

## Make it yours

Press `s` for Settings: theme, mouse, bell, default tool, default isolation, session limit, key
bindings, and the main session options. The [README](README.md#settings) describes each one.

## Troubleshooting

| What you see | What to do |
|---|---|
| `tmux (the session host) was not found on PATH` | Install tmux and run `oxherd` again |
| `Could not ask the session host which agents are running` on every refresh | Your locale is not UTF-8. Set one, for example `export LANG=C.UTF-8`, quit, and start oxherd again |
| `the executable "claude" was not found on PATH` | Install the agent tool, or fix your `PATH`, then press `Enter` again |
| **Isolated workspace** is off and cannot be toggled | The project is not the top folder of a git repository, the repository has no commits, or git is not installed |
| `oxherd ctl` fails | The manager is not running. Open `oxherd` in another terminal first |
| Some key combinations do nothing on macOS | Modifier keys such as Option need terminal configuration before they reach oxherd, or remap the action in Settings |
| Something else looks wrong | Press `i` for the diagnostics view, and read `~/.oxherd/state/activity.log` |
